use crate::{
    discovery,
    net::{allowed, PeerRoute},
    peer, tracker,
};
use data_encoding::{BASE32, HEXLOWER_PERMISSIVE};
use futures_util::{
    stream::{self, FuturesUnordered},
    StreamExt,
};
use serde::Serialize;
use std::{collections::HashSet, net::SocketAddrV4, sync::Mutex, time::Duration};
use tokio::{
    sync::{mpsc, Semaphore},
    time::timeout,
};
use url::Url;

const INVALID: &str = "未找到有效的 BT 资源标识，请检查磁力链接";
const V2: &str = "暂不支持纯 BT v2 磁力链接，请改用 .torrent 文件或含 btih 的链接";
const MAX_PEERS: usize = 128;

struct Magnet {
    hash: [u8; 20],
    trackers: Vec<Url>,
    direct: Vec<SocketAddrV4>,
}

fn parse_hash(xt: &str) -> Option<[u8; 20]> {
    let upper = xt.to_ascii_uppercase();
    let raw = upper.strip_prefix("URN:BTIH:")?.as_bytes();
    let bytes = match raw.len() {
        40 => HEXLOWER_PERMISSIVE.decode(raw),
        32 => BASE32.decode(raw),
        _ => return None,
    }
    .ok()?;
    bytes.try_into().ok()
}

fn parse(input: &str) -> Result<Magnet, &'static str> {
    let input = input.trim();
    if input.len() > 16384
        || !input
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("magnet:?"))
    {
        return Err(INVALID);
    }
    let url = Url::parse(input).map_err(|_| INVALID)?;
    let mut hash = None;
    let mut v2 = false;
    let mut direct = Vec::new();
    let mut trackers = Vec::new();
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "xt" => {
                v2 |= value.to_ascii_lowercase().starts_with("urn:btmh:");
                if hash.is_none() {
                    hash = parse_hash(&value);
                }
            }
            "tr" if trackers.len() < 12 => {
                if let Ok(t) = Url::parse(&value) {
                    if matches!(t.scheme(), "http" | "https" | "udp")
                        && t.has_host()
                        && !trackers.contains(&t)
                    {
                        trackers.push(t);
                    }
                }
            }
            "x.pe" if direct.len() < 8 => {
                if let Ok(addr) = value.parse() {
                    if allowed(addr) && !direct.contains(&addr) {
                        direct.push(addr);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(Magnet {
        hash: hash.ok_or(if v2 { V2 } else { INVALID })?,
        trackers,
        direct,
    })
}

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Progress {
    phase: &'static str,
    peers: usize,
    received: usize,
    total: usize,
}

async fn discover(input: Magnet, peer_id: [u8; 20], tx: mpsc::Sender<SocketAddrV4>) -> bool {
    let hash = input.hash;
    for addr in input.direct {
        if tx.send(addr).await.is_err() {
            return false;
        }
    }
    let dht = discovery::dht(hash, tx.clone());
    let trackers = stream::iter(input.trackers).for_each_concurrent(4, |url| {
        let sender = tx.clone();
        async move {
            let _ = timeout(
                Duration::from_secs(10),
                tracker::announce(url, hash, peer_id, sender),
            )
            .await;
        }
    });
    let (dht_result, _) = tokio::join!(dht, trackers);
    dht_result.is_ok()
}

// All socket futures are owned by this call. Dropping it on completion,
// cancellation or timeout also tears down competing searches and connections.
pub(crate) async fn resolve(
    input: &str,
    direct_peers: bool,
    notify: impl Fn(Progress) + Sync,
) -> Result<Vec<u8>, &'static str> {
    let input = parse(input)?;
    let route = PeerRoute::select(direct_peers)?;
    let hash = input.hash;
    let mut peer_id: [u8; 20] = rand::random();
    peer_id[..8].copy_from_slice(b"-FP0200-");
    let (tx, mut rx) = mpsc::channel(128);
    let discovery = discover(input, peer_id, tx);
    tokio::pin!(discovery);
    let mut discovering = true;
    let mut dht_responded = true;
    let mut more_peers = true;
    let mut seen = HashSet::new();
    let slots = Semaphore::new(2);
    let status = Mutex::new(Progress {
        phase: "discovering",
        peers: 0,
        received: 0,
        total: 0,
    });
    notify(*status.lock().unwrap());
    let report = |n: usize, total: usize| {
        let mut p = status.lock().unwrap();
        // Avoid dozens of IPC calls per second on a large torrent.
        if n < total && (p.total == 0 || n >= p.received + 64 * 1024) {
            p.phase = "metadata";
            p.received = n;
            p.total = total;
            notify(*p);
        }
    };
    let mut pending = FuturesUnordered::new();
    let deadline = tokio::time::sleep(Duration::from_secs(60));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => {
                return Err(if seen.is_empty() {
                    "查找节点超时，请检查网络或改用 .torrent 文件"
                } else {
                    "已找到节点，但 60 秒内未取得校验通过的目录。请重试或改用 .torrent 文件"
                });
            }
            responded = &mut discovery, if discovering => {
                discovering = false;
                dht_responded = responded;
            },
            candidate = rx.recv(), if more_peers && pending.len() < 8 => {
                if let Some(addr) = candidate {
                    if !allowed(addr) || !seen.insert(addr) {
                        continue;
                    }
                    if seen.len() == MAX_PEERS {
                        more_peers = false;
                        rx.close();
                    }
                    let mut p = status.lock().unwrap();
                    p.peers = seen.len();
                    if p.total == 0 {
                        p.phase = "connecting";
                        notify(*p);
                    }
                    pending.push(peer::fetch(route, addr, hash, peer_id, &slots, report));
                } else {
                    more_peers = false;
                }
            }
            Some(result) = pending.next(), if !pending.is_empty() => {
                if let Ok(bytes) = result {
                    // Only show 100% after verifying the info hash.
                    notify(Progress {
                        phase: "metadata",
                        peers: seen.len(),
                        received: bytes.len(),
                        total: bytes.len(),
                    });
                    return Ok(bytes);
                }
            }
        }
        if !more_peers && pending.is_empty() {
            break;
        }
    }
    Err(if seen.is_empty() && !dht_responded {
        "未收到 DHT 节点的有效响应。请检查网络是否支持 UDP，或改用 .torrent 文件"
    } else if seen.is_empty() {
        "未发现可用节点。请检查网络、稍后重试，或改用 .torrent 文件"
    } else if status.lock().unwrap().total == 0 {
        "已发现节点，但未能建立元数据连接。请稍后重试"
    } else {
        "未能获取完整且校验通过的元数据。请重试或改用 .torrent 文件"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_base32_hybrid_and_unsupported() {
        let hash = [0xab; 20];
        let encoded = BASE32.encode(&hash).to_ascii_lowercase();
        let hex = data_encoding::HEXLOWER.encode(&hash);
        let v2 = format!("magnet:?xt=urn:btmh:1220{}", "0".repeat(64));
        assert_eq!(parse(&v2).err(), Some(V2));
        for raw in [encoded, hex] {
            let parsed = parse(&format!(
                "{v2}&xt=urn%3Abtih%3A{raw}&tr=udp%3A%2F%2Fa.example%3A80&tr=file:///x"
            ))
            .unwrap();
            assert_eq!(parsed.hash, hash);
            assert_eq!(parsed.trackers.len(), 1);
        }
        assert!(parse("magnet:?xt=urn:btih:xyz").is_err());
        assert!(parse(&"a".repeat(16385)).is_err());
    }
}
