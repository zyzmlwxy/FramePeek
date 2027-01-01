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
    time::{sleep_until, timeout, timeout_at, Instant},
};
use url::Url;

const INVALID: &str = "未找到有效的 BT 资源标识，请检查磁力链接";
const V2: &str = "暂不支持纯 BT v2 磁力链接，请改用 .torrent 文件或含 btih 的链接";
const MAX_PEERS: usize = 128;
const LOOKUP_LIMIT: Duration = Duration::from_secs(60);
const FALLBACK_LIMIT: Duration = Duration::from_secs(15);

fn new_peer_id() -> [u8; 20] {
    let mut id: [u8; 20] = rand::random();
    id[..8].copy_from_slice(b"-FP0201-");
    id
}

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
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    phase: &'static str,
    pub(crate) direct: bool,
    peers: usize,
    dht_round: u8,
    dht_replies: usize,
    received: usize,
    total: usize,
}

async fn discover(
    input: Magnet,
    peer_id: [u8; 20],
    tx: mpsc::Sender<SocketAddrV4>,
    report: impl Fn(discovery::Stats),
) -> discovery::Stats {
    let hash = input.hash;
    for addr in input.direct {
        if tx.send(addr).await.is_err() {
            return discovery::Stats::default();
        }
    }
    let dht = discovery::dht(hash, tx.clone(), report);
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
    dht_result
}

fn no_peers(stats: discovery::Stats, trackers: bool) -> String {
    if stats.round == 0 {
        return "未发现可用节点。请稍后重试或改用 .torrent 文件。".into();
    }
    let reason = if stats.routers == 0 {
        "DHT 引导节点未响应，请检查网络是否允许 UDP。".to_owned()
    } else if stats.replies == 0 {
        "已联系到 DHT 引导节点，但后续查询没有收到有效回复。".to_owned()
    } else {
        format!(
            "已查找 {} 轮，收到 {} 次 DHT 回复，未找到可用的分享者地址。",
            stats.round, stats.replies
        )
    };
    if trackers {
        format!("{reason}链接中的 Tracker 也未提供可用地址。请稍后重试或打开 .torrent 文件。")
    } else {
        format!("{reason}链接未附可用的 Tracker。可稍后重试，或向发布者索取带 Tracker 的链接或 .torrent 文件。")
    }
}

// All socket futures are owned by this call. Dropping it on completion,
// cancellation or timeout also tears down competing searches and connections.
pub(crate) async fn resolve(
    input: &str,
    fallback: bool,
    notify: impl Fn(Progress) + Sync,
) -> Result<Vec<u8>, String> {
    resolve_with(input, fallback, notify, PeerRoute::direct).await
}

// A selector allows loopback tests to exercise both phases without ever
// enumerating adapters or permitting non-loopback traffic.
pub(crate) async fn resolve_with(
    input: &str,
    fallback: bool,
    notify: impl Fn(Progress) + Sync,
    select_direct: impl FnOnce() -> Result<PeerRoute, &'static str>,
) -> Result<Vec<u8>, String> {
    let input = parse(input)?;
    let hash = input.hash;
    let peer_id = new_peer_id();
    let (tx, mut rx) = mpsc::channel(128);
    let has_trackers = !input.trackers.is_empty();
    let mut discovering = true;
    let mut stats = discovery::Stats::default();
    let mut more_peers = true;
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    let slots = Semaphore::new(2);
    let status = Mutex::new(Progress {
        phase: "discovering",
        direct: false,
        peers: 0,
        dht_round: 0,
        dht_replies: 0,
        received: 0,
        total: 0,
    });
    notify(*status.lock().unwrap());
    let discovery = discover(input, peer_id, tx, |stats| {
        let mut p = status.lock().unwrap();
        if p.phase == "discovering" {
            p.dht_round = stats.round;
            p.dht_replies = stats.replies;
            notify(*p);
        }
    });
    tokio::pin!(discovery);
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
    let complete = |bytes: Vec<u8>| {
        // Only show 100% after verifying the info hash.
        notify(Progress {
            phase: "metadata",
            received: bytes.len(),
            total: bytes.len(),
            ..*status.lock().unwrap()
        });
        Ok(bytes)
    };
    let mut pending = FuturesUnordered::new();
    let end = Instant::now() + LOOKUP_LIMIT;
    let deadline = sleep_until(end);
    let reserve = sleep_until(end - FALLBACK_LIMIT);
    tokio::pin!(deadline, reserve);
    loop {
        tokio::select! {
            // Reserve a bounded second phase only if no metadata transfer
            // has started. Don't interrupt a slow but working connection.
            _ = &mut reserve, if !candidates.is_empty()
                && status.lock().unwrap().total == 0 => break,
            _ = &mut deadline => {
                return Err(if seen.is_empty() {
                    "查找节点超时，请检查网络或改用 .torrent 文件"
                } else {
                    "已找到节点，但 60 秒内未取得校验通过的目录。请重试或改用 .torrent 文件"
                }.to_owned());
            }
            responded = &mut discovery, if discovering => {
                discovering = false;
                stats = responded;
            },
            candidate = rx.recv(), if more_peers && pending.len() < 8 => {
                if let Some(addr) = candidate {
                    if !allowed(addr) || !seen.insert(addr) {
                        continue;
                    }
                    if fallback {
                        candidates.push(addr);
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
                    pending.push(peer::fetch(PeerRoute::System, addr, hash, peer_id, &slots, report));
                } else {
                    more_peers = false;
                }
            }
            Some(result) = pending.next(), if !pending.is_empty() => {
                if let Ok(bytes) = result {
                    return complete(bytes);
                }
            }
        }
        if !more_peers && pending.is_empty() {
            break;
        }
    }
    if seen.is_empty() {
        return Err(no_peers(stats, has_trackers));
    }
    if !candidates.is_empty() {
        // Drop competing system sockets before switching. Never run DHT or
        // trackers again, and give a pending cancellation priority.
        drop(pending);
        drop(rx);
        tokio::task::yield_now().await;
        let route = select_direct().map_err(|reason| {
            format!(
                "系统路由未能从 {} 个候选分享者获取目录。{reason}。",
                candidates.len()
            )
        })?;
        let peer_id = new_peer_id();
        {
            let mut p = status.lock().unwrap();
            p.direct = true;
            p.phase = "connecting";
            p.received = 0;
            p.total = 0;
            notify(*p);
        }
        let retries = stream::iter(candidates)
            .map(|addr| peer::fetch(route, addr, hash, peer_id, &slots, report))
            .buffer_unordered(8);
        let retry = async {
            tokio::pin!(retries);
            while let Some(result) = retries.next().await {
                if let Ok(bytes) = result {
                    return Some(bytes);
                }
            }
            None
        };
        if let Ok(Some(bytes)) = timeout_at(end.min(Instant::now() + FALLBACK_LIMIT), retry).await {
            return complete(bytes);
        }
        return Err(format!(
            "发现 {} 个候选分享者，系统路由和直连均未取得校验通过的目录。请稍后重试或改用 .torrent 文件。",
            seen.len()
        ));
    }
    Err(if status.lock().unwrap().total == 0 {
        format!(
            "尝试连接了 {} 个候选分享者，但没有建立元数据连接。请稍后重试或改用 .torrent 文件。",
            seen.len()
        )
    } else {
        "未能获取完整且校验通过的元数据。请重试或改用 .torrent 文件".into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hash_only_link_and_dht_failures() {
        let link = format!("magnet:?xt=urn:btih:{}", "ab".repeat(20));
        let input = parse(&link).unwrap();
        assert_eq!(input.hash, [0xab; 20]);
        assert!(input.trackers.is_empty() && input.direct.is_empty());

        let mut stats = discovery::Stats::default();
        stats.round = 2;
        assert!(no_peers(stats, false).contains("引导节点未响应"));
        stats.routers = 1;
        assert!(no_peers(stats, false).contains("后续查询"));
        stats.replies = 12;
        let message = no_peers(stats, false);
        assert!(message.contains("12 次 DHT 回复"));
        assert!(message.contains("未附可用的 Tracker"));
        assert!(!no_peers(stats, true).contains("未附可用的 Tracker"));
    }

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
