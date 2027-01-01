use crate::{
    diagnostics::{Diagnostics, Failure},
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
use std::{
    collections::HashSet,
    net::SocketAddrV4,
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tokio::{
    sync::{mpsc, Semaphore},
    time::{sleep_until, timeout, timeout_at, Instant},
};
use url::Url;

const INVALID: &str = "未找到有效的 BT 资源标识，请检查磁力链接";
const V2: &str = "暂不支持纯 BT v2 磁力链接，请改用 .torrent 文件或含 btih 的链接";
const MAX_PEERS: usize = 128;
const CONNECTIONS: usize = 8;
const TRANSFERS: usize = 2;
const LOOKUP_LIMIT: Duration = Duration::from_secs(60);
const FALLBACK_LIMIT: Duration = Duration::from_secs(15);

fn new_peer_id() -> [u8; 20] {
    let mut id: [u8; 20] = rand::random();
    id[..8].copy_from_slice(b"-FP0204-");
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
    pub(crate) phase: &'static str,
    pub(crate) direct: bool,
    peers: usize,
    pub(crate) dht_round: u8,
    dht_replies: usize,
    received: usize,
    total: usize,
}

async fn discover(
    input: &mut Magnet,
    peer_id: [u8; 20],
    tx: mpsc::Sender<SocketAddrV4>,
    routers: &[&str],
    stats: discovery::Stats,
    report: impl Fn(discovery::Stats),
    tracker_replies: &mut usize,
) -> discovery::Stats {
    let hash = input.hash;
    // Drain both sources exactly once. Only DHT has a second round.
    for addr in input.direct.drain(..) {
        if tx.send(addr).await.is_err() {
            return stats;
        }
    }
    let dht = discovery::search(stats, hash, &tx, routers, discovery::ROUND_TIMEOUT, report);
    let trackers = async {
        let mut jobs = stream::iter(input.trackers.drain(..))
            .map(|url| {
                timeout(
                    Duration::from_secs(10),
                    tracker::announce(url, hash, peer_id, tx.clone()),
                )
            })
            .buffer_unordered(4);
        while let Some(result) = jobs.next().await {
            if matches!(result, Ok(Ok(()))) {
                *tracker_replies += 1;
            }
        }
    };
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
) -> Result<Vec<u8>, Failure> {
    resolve_with(
        input,
        fallback,
        notify,
        PeerRoute::direct,
        discovery::routers(),
    )
    .await
}

// A selector allows loopback tests to exercise both phases without ever
// enumerating adapters or permitting non-loopback traffic.
pub(crate) async fn resolve_with(
    input: &str,
    fallback: bool,
    notify: impl Fn(Progress) + Sync,
    select_direct: impl FnOnce() -> Result<PeerRoute, &'static str>,
    routers: &[&str],
) -> Result<Vec<u8>, Failure> {
    let mut input = parse(input)?;
    let hash = input.hash;
    let peer_id = new_peer_id();
    let mut diagnosis = Diagnostics {
        trackers: input.trackers.len(),
        ..Default::default()
    };
    let mut stats = discovery::Stats::default();
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    let slots = Semaphore::new(TRANSFERS);
    let reconnect = OnceLock::new();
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
    let report_dht = |stats: discovery::Stats| {
        let mut p = status.lock().unwrap();
        p.dht_round = stats.round;
        p.dht_replies = stats.replies;
        if p.phase == "discovering" {
            notify(*p);
        }
    };
    let report = |n: usize, total: usize| {
        let mut p = status.lock().unwrap();
        // Show the probe and first complete block even on small torrents.
        // Only the verified result may report completion.
        let probing = total == 0 && p.phase != "metadata";
        let first_block = n > 0 && p.received == 0;
        if probing || (n < total && (p.total == 0 || first_block || n >= p.received + 64 * 1024)) {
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
    let end = Instant::now() + LOOKUP_LIMIT;
    let deadline = sleep_until(end);
    let reserve = sleep_until(end - FALLBACK_LIMIT);
    tokio::pin!(deadline, reserve);
    'system: loop {
        let (tx, mut rx) = mpsc::channel(MAX_PEERS);
        let discovery = discover(
            &mut input,
            peer_id,
            tx,
            routers,
            stats,
            report_dht,
            &mut diagnosis.tracker_replies,
        );
        tokio::pin!(discovery);
        let mut discovering = true;
        let mut more_peers = true;
        let mut pending = FuturesUnordered::new();
        while more_peers || !pending.is_empty() {
            tokio::select! {
                _ = &mut deadline => {
                    diagnosis.system.expired(pending.len());
                    break 'system;
                }
                // Don't interrupt an active metadata transfer to reserve time for fallback.
                _ = &mut reserve, if !candidates.is_empty() && slots.available_permits() == TRANSFERS => {
                    // A peer may have acquired a slot during this select poll.
                    if slots.available_permits() == TRANSFERS {
                        diagnosis.system.expired(pending.len());
                        break 'system;
                    }
                }
                responded = &mut discovery, if discovering => {
                    discovering = false;
                    stats = responded;
                }
                candidate = rx.recv(), if more_peers && pending.len() < CONNECTIONS => {
                    let Some(addr) = candidate else {
                        more_peers = false;
                        continue;
                    };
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
                    if p.phase != "metadata" {
                        p.phase = "connecting";
                        notify(*p);
                    }
                    pending.push(peer::fetch(PeerRoute::System, addr, hash, peer_id, &slots, &reconnect, report));
                }
                Some(result) = pending.next(), if !pending.is_empty() => {
                    match result {
                        Ok(bytes) => return complete(bytes),
                        Err(reason) => diagnosis.system.record(reason),
                    }
                }
            }
        }
        // A valid DHT address isn't necessarily a working metadata source.
        // At this point discovery, the address queue and all peer attempts
        // have drained. Resume DHT only if the first round left one unused.
        let cutoff = if fallback { end - FALLBACK_LIMIT } else { end };
        if stats.round != 1 || seen.len() >= MAX_PEERS || Instant::now() >= cutoff {
            break;
        }
        tokio::task::yield_now().await;
        let mut p = status.lock().unwrap();
        p.phase = "discovering";
        p.received = 0;
        p.total = 0;
    }
    let last = *status.lock().unwrap();
    diagnosis.dht_round = last.dht_round;
    diagnosis.dht_replies = last.dht_replies;
    diagnosis.peers = seen.len();
    diagnosis.reconnect_blocks = reconnect.get().copied();
    if Instant::now() >= end {
        return Err(diagnosis.failure("解析已达到 60 秒上限，请重试或改用 .torrent 文件。"));
    }
    if seen.is_empty() {
        let message = no_peers(stats, diagnosis.trackers != 0);
        return Err(diagnosis.failure(message));
    }
    if !candidates.is_empty() {
        // All system sockets have been dropped. Never repeat discovery or
        // start another route if cancellation is pending.
        tokio::task::yield_now().await;
        let route = match select_direct() {
            Ok(route) => route,
            Err(reason) => {
                return Err(diagnosis.failure(format!(
                    "系统路由未能从 {} 个候选分享者获取目录。{reason}。",
                    seen.len()
                )))
            }
        };
        let peer_id = new_peer_id();
        {
            let mut p = status.lock().unwrap();
            p.direct = true;
            p.phase = "connecting";
            p.received = 0;
            p.total = 0;
            notify(*p);
        }
        let mut retries = stream::iter(candidates)
            .map(|addr| peer::fetch(route, addr, hash, peer_id, &slots, &reconnect, report))
            .buffer_unordered(CONNECTIONS);
        let retry_end = end.min(Instant::now() + FALLBACK_LIMIT);
        let mut remaining = seen.len();
        loop {
            match timeout_at(retry_end, retries.next()).await {
                Ok(Some(Ok(bytes))) => return complete(bytes),
                Ok(Some(Err(reason))) => {
                    remaining -= 1;
                    diagnosis.direct.record(reason);
                }
                Ok(None) => break,
                Err(_) => {
                    diagnosis.direct.expired(remaining.min(CONNECTIONS));
                    break;
                }
            }
        }
        diagnosis.reconnect_blocks = reconnect.get().copied();
        return Err(diagnosis.failure(format!(
            "发现 {} 个候选分享者，系统路由和直连均未取得校验通过的目录。请稍后重试或改用 .torrent 文件。",
            seen.len()
        )));
    }
    Err(diagnosis.failure(format!(
        "已尝试 {} 个候选分享者，未能取得校验通过的目录。请稍后重试或改用 .torrent 文件。",
        seen.len()
    )))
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
