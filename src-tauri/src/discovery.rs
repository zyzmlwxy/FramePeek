//! One read-only IPv4 lookup (BEP 5 / BEP 43). No routing table survives the call.

use crate::{
    bencode::parse,
    net::{allowed, dns_destination},
};
use anyhow::Result;
use futures_util::{stream::FuturesUnordered, StreamExt};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    time::Duration,
};
use tokio::{
    net::{lookup_host, UdpSocket},
    sync::mpsc::Sender,
    time::{sleep_until, timeout, Instant},
};

type Id = [u8; 20];
type Tx = [u8; 2];
type Addr = SocketAddrV4;

const ROUTERS: [&str; 4] = [
    "dht.transmissionbt.com:6881",
    "dht.libtorrent.org:25401",
    "router.bittorrent.com:6881",
    "router.bt.ouinet.work:6881",
];
const PARALLEL: usize = 8;
const MAX_QUERIES: usize = 72;
const MAX_PEERS: usize = 128;
const MAX_PACKET: usize = 2048;
const RPC_TIMEOUT: Duration = Duration::from_millis(2300);
pub(crate) const ROUND_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Default)]
pub(crate) struct Stats {
    pub round: u8,
    pub routers: usize,
    pub replies: usize,
    found: bool,
    // Private to this lookup. Never report node addresses to the UI.
    deferred: [Option<(Id, Addr)>; PARALLEL],
}

pub(crate) fn routers() -> &'static [&'static str] {
    if cfg!(any(test, feature = "local-fixtures")) {
        &[]
    } else {
        &ROUTERS
    }
}

// Return after the first round that supplied candidates. The resolver can
// resume the remaining round after exhausting those candidates. Preserve
// cumulative reply counts across both attempts, including partial rounds.
pub(crate) async fn search(
    mut stats: Stats,
    hash: Id,
    peers: &Sender<Addr>,
    seeds: &[&str],
    budget: Duration,
    report: impl Fn(Stats),
) -> Stats {
    for round in stats.round + 1..=2 {
        if peers.is_closed() || seeds.is_empty() {
            break;
        }
        stats.round = round;
        let mut queue = Frontier {
            deferred: std::mem::take(&mut stats.deferred),
            ..Frontier::default()
        };
        report(stats);
        // Seed replies can be stale or empty. A new socket, node ID and
        // random find_node targets give a second independent starting point.
        tokio::select! {
            biased;
            _ = peers.closed() => break,
            _ = timeout(budget, lookup(hash, peers, seeds, &mut stats, &mut queue, &report)) => {}
        }
        if round == 1 {
            // Carry only the nearest unsent referrals across a round timeout
            // or query limit. Never replay pending requests from the old socket.
            let mut remaining = queue
                .todo
                .into_iter()
                .filter_map(|(key, addr)| Some((key?, addr)));
            stats.deferred = std::array::from_fn(|_| remaining.next());
        }
        if stats.found {
            break;
        }
    }
    stats
}

#[derive(Default)]
struct Frontier {
    // None is a bootstrap router and sorts before all XOR distances.
    todo: BTreeSet<(Option<Id>, Addr)>,
    seen: HashSet<Ipv4Addr>,
    deferred: [Option<(Id, Addr)>; PARALLEL],
}

impl Frontier {
    fn add(&mut self, addr: Addr, distance: Option<Id>) {
        // A referral cannot direct multiple probes to different ports of one IP.
        let permitted = if distance.is_none() {
            dns_destination(addr)
        } else {
            allowed(addr)
        };
        if !permitted {
            return;
        }
        if self.seen.insert(*addr.ip()) {
            self.todo.insert((distance, addr));
        } else if distance.is_none() {
            // A late DNS answer takes priority over an unsent referral.
            let old = self
                .todo
                .iter()
                .find(|(key, node)| key.is_some() && node.ip() == addr.ip())
                .copied();
            if let Some(item) = old {
                self.todo.remove(&item);
                self.todo.insert((None, addr));
            }
        }
    }
}

fn distance(mut id: Id, hash: Id) -> Id {
    for (byte, target) in id.iter_mut().zip(hash) {
        *byte ^= target;
    }
    id
}

struct Request {
    tx: Tx,
    expires: Instant,
    bootstrap: bool,
}

async fn lookup(
    hash: Id,
    peers: &Sender<Addr>,
    seeds: &[&str],
    stats: &mut Stats,
    queue: &mut Frontier,
    report: &impl Fn(Stats),
) -> Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    let mut routers = seeds
        .iter()
        .map(|&host| timeout(Duration::from_secs(4), lookup_host(host)))
        .collect::<FuturesUnordered<_>>();
    let local: Id = rand::random();
    let mut pending = HashMap::<Addr, Request>::new();
    let mut found = HashSet::new();
    let mut sent = 0;
    let mut received = 0;
    // One extra byte distinguishes a truncated datagram from an exact fit.
    let mut buffer = [0u8; MAX_PACKET + 1];
    loop {
        let now = Instant::now();
        pending.retain(|_, request| request.expires > now);
        while sent < MAX_QUERIES && pending.len() < PARALLEL {
            let Some((key, addr)) = queue.todo.pop_first() else {
                break;
            };
            let tx = rand::random();
            let packet = query(local, key.map(|_| hash), tx);
            sent += 1;
            if socket.send_to(&packet, addr).await.is_ok() {
                pending.insert(
                    addr,
                    Request {
                        tx,
                        expires: Instant::now() + RPC_TIMEOUT,
                        bootstrap: key.is_none(),
                    },
                );
            }
        }
        if pending.is_empty() && (routers.is_empty() || sent == MAX_QUERIES) {
            return Ok(());
        }
        let wake = pending.values().map(|req| req.expires).min();
        tokio::select! {
            result = routers.next(), if !routers.is_empty() => {
                if let Some(Ok(Ok(addrs))) = result {
                    for addr in addrs.filter_map(|a| match a {
                        SocketAddr::V4(a) if dns_destination(a) => Some(a),
                        _ => None,
                    }).take(2) {
                        queue.add(addr, None);
                    }
                }
                // Don't stall normal discovery on slow DNS. Only release
                // deferred nodes once all new bootstrap IPs are reserved.
                if routers.is_empty() {
                    for (key, addr) in queue.deferred.into_iter().flatten() {
                        queue.add(addr, Some(key));
                    }
                }
            }
            _ = sleep_until(wake.unwrap_or(now)), if wake.is_some() => {}
            incoming = socket.recv_from(&mut buffer), if !pending.is_empty() => {
                // Bound work even on a noisy socket, including Windows UDP errors.
                received += 1;
                if received > MAX_QUERIES * 4 {
                    return Ok(());
                }
                let Ok((len, SocketAddr::V4(from))) = incoming else { continue };
                let Some(request) = pending.get(&from) else { continue };
                let Some(reply) = decode(&buffer[..len], request.tx) else { continue };
                let bootstrap = request.bootstrap;
                pending.remove(&from);
                for (id, addr) in reply.nodes {
                    queue.add(addr, Some(distance(id, hash)));
                }
                if bootstrap {
                    stats.routers += 1;
                    continue;
                }
                stats.replies += 1;
                report(*stats);
                // Apply the peer cap after filtering and deduplication over
                // all replies. MAX_PACKET already bounds each decoded list.
                for addr in reply.peers {
                    if !allowed(addr) || !found.insert(addr) {
                        continue;
                    }
                    stats.found = true;
                    if peers.send(addr).await.is_err() || found.len() >= MAX_PEERS {
                        return Ok(());
                    }
                }
            }
        }
    }
}

// Bootstrap with a random target so routers don't receive the requested
// info hash. Only send queries, always with the top-level read-only flag.
fn query(local: Id, hash: Option<Id>, tx: Tx) -> Vec<u8> {
    let mut out = Vec::with_capacity(120);
    out.extend_from_slice(b"d1:ad2:id20:");
    out.extend_from_slice(&local);
    if let Some(hash) = hash {
        out.extend_from_slice(b"9:info_hash20:");
        out.extend_from_slice(&hash);
        out.extend_from_slice(b"e1:q9:get_peers");
    } else {
        out.extend_from_slice(b"6:target20:");
        out.extend_from_slice(&rand::random::<Id>());
        out.extend_from_slice(b"e1:q9:find_node");
    }
    out.extend_from_slice(b"2:roi1e1:t2:");
    out.extend_from_slice(&tx);
    out.extend_from_slice(b"1:y1:qe");
    out
}

#[derive(Default)]
struct Reply {
    nodes: Vec<(Id, Addr)>,
    peers: Vec<Addr>,
}

fn compact(bytes: &[u8]) -> Option<Addr> {
    let &[a, b, c, d, hi, lo] = bytes else {
        return None;
    };
    Some(Addr::new(
        Ipv4Addr::new(a, b, c, d),
        u16::from_be_bytes([hi, lo]),
    ))
}

fn decode(packet: &[u8], tx: Tx) -> Option<Reply> {
    if packet.len() > MAX_PACKET {
        return None;
    }
    let msg = parse(packet).ok()?;
    if msg.get(b"y")?.bytes()? != b"r" || msg.get(b"t")?.bytes()? != tx || msg.get(b"q").is_some() {
        return None;
    }
    let body = msg.get(b"r")?;
    if body.get(b"id")?.bytes()?.len() != 20 {
        return None;
    }
    // An ID by itself is a ping reply, not a lookup result.
    if body.get(b"nodes").is_none()
        && body.get(b"values").is_none()
        && body.get(b"nodes6").is_none()
    {
        return None;
    }
    if let Some(nodes) = body.get(b"nodes6") {
        if !nodes.bytes()?.as_chunks::<38>().1.is_empty() {
            return None;
        }
    }
    let mut reply = Reply::default();
    if let Some(nodes) = body.get(b"nodes") {
        let (nodes, remainder) = nodes.bytes()?.as_chunks::<26>();
        if !remainder.is_empty() {
            return None;
        }
        for node in nodes {
            reply
                .nodes
                .push((node[..20].try_into().ok()?, compact(&node[20..])?));
        }
    }
    if let Some(values) = body.get(b"values") {
        let values = values.list()?;
        if let [value] = values {
            // Some Mainline replies pack all endpoints into one list item.
            // Never split a possible IPv6 sequence or a truncated address.
            let bytes = value.bytes()?;
            let (endpoints, rest) = bytes.as_chunks::<6>();
            if rest.is_empty() && !bytes.len().is_multiple_of(18) {
                for endpoint in endpoints {
                    reply.peers.push(compact(endpoint)?);
                }
            }
        } else {
            // BEP 5 / 32: one endpoint per item, possibly mixed IPv4/IPv6.
            for value in values {
                if let Some(addr) = compact(value.bytes()?) {
                    reply.peers.push(addr);
                }
            }
        }
    }
    Some(reply)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn response(tx: Tx, payload: &[u8]) -> Vec<u8> {
        [
            b"d1:rd2:id20:abcdefghijklmnopqrst",
            payload,
            b"e1:t2:",
            &tx,
            b"1:y1:re",
        ]
        .concat()
    }

    #[test]
    fn only_read_only_queries_and_no_hash_at_bootstrap() {
        for target in [None, Some([255; 20])] {
            let bytes = query([0; 20], target, *b"ab");
            let msg = parse(&bytes).unwrap();
            assert_eq!(msg.get(b"ro").unwrap().int(), Some(1));
            assert_eq!(msg.get(b"y").unwrap().bytes().unwrap(), b"q");
            assert_eq!(msg.get(b"t").unwrap().bytes().unwrap(), b"ab");
            let method = msg.get(b"q").unwrap().bytes().unwrap();
            let args = msg.get(b"a").unwrap();
            if let Some(hash) = target {
                assert_eq!(method, b"get_peers");
                assert_eq!(args.get(b"info_hash").unwrap().bytes().unwrap(), hash);
            } else {
                assert_eq!(method, b"find_node");
                assert_eq!(args.get(b"target").unwrap().bytes().unwrap().len(), 20);
                assert!(args.get(b"info_hash").is_none());
            }
        }
    }

    #[test]
    fn validates_framing_and_transaction_before_accepting_addresses() {
        let tx = *b"ab";
        let packet = response(tx, b"6:valuesl18:abcdefghijklmnopqr6:\x7f\0\0\x01\x1a\xe1e");
        let result = decode(&packet, tx).unwrap();
        assert_eq!(result.peers, [Addr::new(Ipv4Addr::LOCALHOST, 6881)]);
        assert!(decode(&packet, *b"ba").is_none());
        for cut in 0..packet.len() {
            assert!(decode(&packet[..cut], tx).is_none());
        }
        assert!(decode(&response(tx, b""), tx).is_none());
        assert!(decode(&response(tx, b"6:nodes6i1e"), tx).is_none());
        assert!(decode(&response(tx, b"5:nodes3:bad"), tx).is_none());
        assert!(decode(&[b'l'; MAX_PACKET + 1], tx).is_none());
        assert!(decode(&query([0; 20], None, tx), tx).is_none());
    }

    #[test]
    fn unpack_single_ipv4_values_item_without_guessing_ambiguous_lengths() {
        let tx = *b"ab";
        let peers = |bytes: &[u8]| {
            let mut payload = format!("6:valuesl{}:", bytes.len()).into_bytes();
            payload.extend_from_slice(bytes);
            payload.push(b'e');
            decode(&response(tx, &payload), tx).unwrap().peers
        };
        let pair = b"\x7f\0\0\x01\x1a\xe1\x7f\0\0\x02\x1a\xe2";
        let first = Addr::new(Ipv4Addr::LOCALHOST, 6881);
        let second = Addr::new(Ipv4Addr::new(127, 0, 0, 2), 6882);
        assert_eq!(peers(&pair[..6]), [first]);
        assert_eq!(peers(pair), [first, second]);
        let packed = pair.repeat(MAX_PEERS / 2 + 1);
        for len in [0, 5, 7, 13, 18, 36] {
            assert!(peers(&packed[..len]).is_empty());
        }
        // The wire parser is packet-bounded. The lookup applies MAX_PEERS
        // after filtering out duplicates and forbidden endpoints.
        assert_eq!(peers(&packed).last(), Some(&second));

        // A packed string inside a multi-item list must not yield extra peers.
        let mixed = b"6:valuesl12:abcdefghijkl6:\x7f\0\0\x01\x1a\xe1e";
        assert_eq!(decode(&response(tx, mixed), tx).unwrap().peers, [first]);
    }

    #[test]
    fn nearest_first_with_one_probe_per_allowed_ip() {
        let mut queue = Frontier::default();
        let hash = [255; 20];
        let near = Addr::new(Ipv4Addr::LOCALHOST, 6881);
        queue.add(
            "127.0.0.2:6881".parse().unwrap(),
            Some(distance([1; 20], hash)),
        );
        queue.add(near, Some(distance([254; 20], hash)));
        // A second referral for the same IP cannot change its port.
        queue.add("127.0.0.1:8888".parse().unwrap(), Some([0; 20]));
        queue.add("192.168.1.1:6881".parse().unwrap(), None);
        assert_eq!(queue.todo.len(), 2);
        assert_eq!(queue.todo.pop_first().unwrap().1, near);
    }

    #[test]
    fn a_late_bootstrap_address_replaces_an_unsent_referral() {
        let mut queue = Frontier::default();
        let seed = Addr::new(Ipv4Addr::LOCALHOST, 6881);
        queue.add(Addr::new(Ipv4Addr::LOCALHOST, 4444), Some([0; 20]));
        queue.add(seed, None);
        queue.add(seed, Some([1; 20]));
        assert_eq!(queue.todo.pop_first(), Some((None, seed)));
        assert!(queue.todo.is_empty());
    }

    #[tokio::test]
    async fn cancelling_an_outstanding_lookup_releases_its_port() {
        let router = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let seed = router.local_addr().unwrap().to_string();
        let seeds = [seed.as_str()];
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        let mut lookup = Box::pin(search(
            Stats::default(),
            [0; 20],
            &tx,
            &seeds,
            ROUND_TIMEOUT,
            |_| {},
        ));
        let mut buf = [0; 128];
        let client = tokio::select! {
            addr = timeout(RPC_TIMEOUT, router.recv_from(&mut buf)) => addr.unwrap().unwrap().1,
            _ = &mut lookup => panic!("the query must wait for a reply"),
        };
        drop(lookup);
        UdpSocket::bind(client).await.unwrap();
    }

    #[tokio::test]
    async fn silent_routers_do_not_count_as_empty_replies() {
        let router = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let seed = router.local_addr().unwrap().to_string();
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        let result = search(
            Stats::default(),
            [1; 20],
            &tx,
            &[&seed],
            Duration::from_millis(40),
            |_| {},
        )
        .await;
        assert_eq!((result.round, result.routers, result.replies), (2, 0, 0));
        assert!(!result.found);
        // A local socket failure must not pass as two unanswered queries.
        for _ in 0..2 {
            timeout(RPC_TIMEOUT, request(&router, b"find_node"))
                .await
                .expect("missing loopback bootstrap query");
        }
    }

    async fn request(socket: &UdpSocket, method: &[u8]) -> (SocketAddr, Tx) {
        let mut buf = [0; 128];
        let (n, client) = socket.recv_from(&mut buf).await.unwrap();
        let msg = parse(&buf[..n]).unwrap();
        assert_eq!(msg.get(b"q").unwrap().bytes().unwrap(), method);
        (
            client,
            msg.get(b"t").unwrap().bytes().unwrap().try_into().unwrap(),
        )
    }

    #[cfg(any(windows, target_os = "linux", target_os = "android"))]
    pub(crate) async fn respond(router: &UdpSocket, node: &UdpSocket, payload: &[u8]) {
        let (addr, tid) = request(router, b"find_node").await;
        let mut nodes = b"5:nodes26:01234567890123456789\x7f\0\0\x02".to_vec();
        nodes.extend_from_slice(&node.local_addr().unwrap().port().to_be_bytes());
        router.send_to(&response(tid, &nodes), addr).await.unwrap();
        let (addr, tid) = request(node, b"get_peers").await;
        node.send_to(&response(tid, payload), addr).await.unwrap();
    }

    #[cfg(any(windows, target_os = "linux", target_os = "android"))]
    #[tokio::test]
    async fn useful_entries_after_invalid_prefixes_reach_the_resolver() {
        let router = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let node = UdpSocket::bind("127.0.0.2:0").await.unwrap();
        let seed = router.local_addr().unwrap().to_string();
        for packed in [false, true] {
            let (tx, mut rx) = tokio::sync::mpsc::channel(MAX_PEERS + 1);
            let remote = async {
                let (client, tid) = request(&router, b"find_node").await;
                // 16 unusable nodes, then one usable one.
                let mut nodes = b"5:nodes442:".to_vec();
                nodes.extend_from_slice(&[0; 16 * 26]);
                nodes.extend_from_slice(b"01234567890123456789\x7f\0\0\x02");
                nodes.extend_from_slice(&node.local_addr().unwrap().port().to_be_bytes());
                router
                    .send_to(&response(tid, &nodes), client)
                    .await
                    .unwrap();

                let (client, tid) = request(&node, b"get_peers").await;
                let mut values = b"6:valuesl".to_vec();
                if packed {
                    // 128 duplicates, then 129 different addresses. Only
                    // the first 128 unique addresses may reach the receiver.
                    values.extend_from_slice(b"1542:");
                    for port in std::iter::repeat_n(1u16, 128).chain(2..=130) {
                        values.extend_from_slice(b"\x7f\0\0\x01");
                        values.extend_from_slice(&port.to_be_bytes());
                    }
                } else {
                    values.extend_from_slice(&b"6:\x7f\0\0\x01\0\0".repeat(MAX_PEERS));
                    values.extend_from_slice(b"6:\x7f\0\0\x01\0\x01");
                }
                values.push(b'e');
                node.send_to(&response(tid, &values), client).await.unwrap();
            };
            let seeds = [seed.as_str()];
            let lookup = search(
                Stats::default(),
                [0; 20],
                &tx,
                &seeds,
                ROUND_TIMEOUT,
                |_| {},
            );
            let (stats, ()) = timeout(Duration::from_secs(4), async {
                tokio::join!(lookup, remote)
            })
            .await
            .unwrap();
            assert_eq!((stats.round, stats.replies), (1, 1));
            let count = if packed { MAX_PEERS } else { 1 };
            for port in 1..=count {
                assert_eq!(rx.try_recv().unwrap().port() as usize, port);
            }
            assert!(rx.try_recv().is_err());
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "android"))]
    #[tokio::test]
    async fn second_round_keeps_unsent_referrals_alongside_fresh_bootstrap() {
        let router = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let seed = router.local_addr().unwrap().to_string();
        let mut nodes = Vec::new();
        for octet in 2..=10 {
            nodes.push(
                UdpSocket::bind((Ipv4Addr::new(127, 0, 0, octet), 0))
                    .await
                    .unwrap(),
            );
        }
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let remote = async {
            let (client, tid) = request(&router, b"find_node").await;
            let mut referrals = b"5:nodes234:".to_vec();
            // Keep the eight nearest sockets silent until the round expires.
            for (i, node) in nodes.iter().enumerate().rev() {
                referrals.extend_from_slice(&[i as u8; 20]);
                referrals.extend_from_slice(&[127, 0, 0, i as u8 + 2]);
                referrals.extend_from_slice(&node.local_addr().unwrap().port().to_be_bytes());
            }
            router
                .send_to(&response(tid, &referrals), client)
                .await
                .unwrap();
            for node in &nodes[..PARALLEL] {
                request(node, b"get_peers").await;
            }
            let (client, tid) = request(&router, b"find_node").await;
            router
                .send_to(&response(tid, b"5:nodes0:"), client)
                .await
                .unwrap();
            let last = nodes.last().unwrap();
            let (client, tid) = request(last, b"get_peers").await;
            let peers = b"6:valuesl6:\x7f\0\0\x01\x1a\xe1e";
            last.send_to(&response(tid, peers), client).await.unwrap();
        };
        let seeds = [seed.as_str()];
        let lookup = search(
            Stats::default(),
            [0; 20],
            &tx,
            &seeds,
            Duration::from_millis(500),
            |_| {},
        );
        let (stats, ()) = timeout(Duration::from_secs(4), async {
            tokio::join!(lookup, remote)
        })
        .await
        .unwrap();
        assert_eq!((stats.round, stats.routers, stats.replies), (2, 2, 1));
        assert_eq!(rx.try_recv().unwrap().port(), 6881);
    }

    // These platforms route the entire loopback block without adding aliases.
    #[cfg(any(windows, target_os = "linux", target_os = "android"))]
    #[tokio::test]
    async fn loopback_bootstrap_and_get_peers() {
        let router = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let node = UdpSocket::bind("127.0.0.2:0").await.unwrap();
        let seed = router.local_addr().unwrap().to_string();
        let seeds = [seed.as_str()];
        for success_round in [1u8, 2, 3] {
            let rounds = success_round.min(2);
            let (tx, mut rx) = tokio::sync::mpsc::channel(2);
            let responder = async {
                // A valid response with nodes but no peers must not suppress retry.
                for round in 1..=rounds {
                    if round < success_round {
                        respond(&router, &node, b"5:nodes0:").await;
                    } else if round == 2 {
                        // Packed endpoints pass through the same duplicate,
                        // private-address and zero-port filters.
                        let values = b"6:valuesl24:\x7f\0\0\x01\x1a\xe1\x7f\0\0\x01\x1a\xe1\x0a\0\0\x01\x1a\xe1\x7f\0\0\x01\0\0e";
                        respond(&router, &node, values).await;
                    } else {
                        let values = b"6:valuesl6:\x7f\0\0\x01\x1a\xe16:\x7f\0\0\x01\x1a\xe16:\x0a\0\0\x01\x1a\xe1e";
                        respond(&router, &node, values).await;
                    }
                }
            };
            timeout(Duration::from_secs(5), async {
                let (result, _) = tokio::join!(
                    search(
                        Stats::default(),
                        [7; 20],
                        &tx,
                        &seeds,
                        ROUND_TIMEOUT,
                        |_| {}
                    ),
                    responder
                );
                let n = usize::from(rounds);
                assert_eq!(
                    (result.round, result.routers, result.replies),
                    (rounds, n, n)
                );
                assert_eq!(result.found, success_round <= 2);
            })
            .await
            .unwrap();
            if success_round <= 2 {
                assert_eq!(rx.try_recv().unwrap(), Addr::new(Ipv4Addr::LOCALHOST, 6881));
            }
            assert!(rx.try_recv().is_err());
        }
    }
}
