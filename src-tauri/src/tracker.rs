//! One-shot tracker discovery (BEP 3, 15, 23 and 41). The caller owns the
//! overall deadline. No spawned tasks, persistent client, or periodic announces.

use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

use anyhow::{anyhow, bail, ensure, Result};
use tokio::net::{lookup_host, UdpSocket};
use tokio::sync::mpsc;
use url::{Position, Url};

use crate::{bencode, net::allowed};

const MAX_RESPONSE: usize = 64 * 1024;
const NUM_WANT: usize = 64;
const UDP_PROTOCOL_ID: u64 = 0x41727101980;

pub(crate) async fn announce(
    mut url: Url,
    hash: [u8; 20],
    peer_id: [u8; 20],
    peers: mpsc::Sender<SocketAddrV4>,
) -> Result<()> {
    url.set_fragment(None);
    ensure!(
        matches!(url.scheme(), "http" | "https" | "udp")
            && url.username().is_empty()
            && url.password().is_none()
            && !matches!(url.host(), Some(url::Host::Ipv6(_)))
            && url.as_str().len() <= 4096,
        "Unsupported tracker URL"
    );
    // A nested tracker query must not override the selected torrent, report
    // false transfer statistics, or announce an address on somebody's behalf.
    ensure!(
        !url.query_pairs().any(|(key, _)| matches!(
            key.to_ascii_lowercase().as_str(),
            "info_hash"
                | "peer_id"
                | "ip"
                | "ipv4"
                | "ipv6"
                | "port"
                | "uploaded"
                | "downloaded"
                | "left"
                | "event"
                | "compact"
                | "numwant"
        )),
        "Conflicting tracker parameters"
    );
    let port = url
        .port_or_known_default()
        .filter(|p| *p != 0)
        .ok_or_else(|| anyhow!("Missing tracker port"))?;
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("Missing tracker host"))?;
    let addr = if let Ok(ip) = host.parse::<Ipv4Addr>() {
        let addr = SocketAddrV4::new(ip, port);
        ensure!(allowed(addr), "Disallowed tracker address");
        addr
    } else {
        // Test builds never make DNS requests, even for "localhost".
        ensure!(
            !cfg!(any(test, feature = "local-fixtures")),
            "Tracker DNS disabled for fixtures"
        );
        // UDP URLs can contain alternate numeric IP spellings. Restrict the
        // DNS-only proxy mapping to names with a proper domain suffix.
        ensure!(
            matches!(url::Host::parse(host), Ok(url::Host::Domain(_)))
                && host.trim_end_matches('.').contains('.'),
            "Invalid tracker hostname"
        );
        lookup_host((host, port))
            .await
            .map_err(|_| anyhow!("Tracker DNS failed"))?
            .find_map(|addr| match addr {
                SocketAddr::V4(v4) if crate::net::dns_destination(v4) => Some(v4),
                _ => None,
            })
            .ok_or_else(|| anyhow!("No permitted IPv4 tracker address"))?
    };

    // Some trackers reject port 0. Keep a stable high port per session without
    // opening an inbound listener. Metadata is unknown, so left=1 (not a seed).
    let peer_port = u16::from_be_bytes([peer_id[18], peer_id[19]]) | 0xc000;
    let found = tokio::select! {
        biased;
        _ = peers.closed() => bail!("Tracker lookup cancelled"),
        result = async {
            if url.scheme() == "udp" {
                udp(&url, addr, hash, peer_id, peer_port).await
            } else {
                http(url, addr, hash, peer_id, peer_port).await
            }
        } => result?,
    };
    for addr in found {
        if peers.send(addr).await.is_err() {
            break;
        }
    }
    Ok(())
}

// Hash and peer ID are binary, not Unicode form values. Preserve a tracker's
// existing query (e.g. signed passkeys) without decoding and re-encoding it.
fn escaped(bytes: [u8; 20]) -> String {
    use std::fmt::Write;
    let mut encoded = String::with_capacity(60);
    for b in bytes {
        write!(encoded, "%{b:02X}").expect("writing to a String cannot fail");
    }
    encoded
}

async fn http(
    mut url: Url,
    addr: SocketAddrV4,
    hash: [u8; 20],
    peer_id: [u8; 20],
    peer_port: u16,
) -> Result<Vec<SocketAddrV4>> {
    let mut query = url.query().unwrap_or_default().to_owned();
    if !query.is_empty() && !query.ends_with('&') {
        query.push('&');
    }
    query.push_str(&format!(
        "info_hash={}&peer_id={}&port={peer_port}&uploaded=0&downloaded=0&left=1&compact=1&numwant={NUM_WANT}",
        escaped(hash),
        escaped(peer_id)
    ));
    url.set_query(Some(&query));

    // Pin the validated address while retaining the original Host and TLS SNI.
    // Do not propagate reqwest errors containing the tracker URL or its secrets.
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("Missing tracker host"))?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .resolve(host, addr.into())
        .build()
        .map_err(|_| anyhow!("Tracker HTTP client unavailable"))?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| anyhow!("Tracker HTTP request failed"))?;
    ensure!(
        response.status().is_success(),
        "Tracker HTTP request rejected"
    );
    ensure!(
        response.content_length().unwrap_or(0) <= MAX_RESPONSE as u64,
        "Tracker response too large"
    );
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow!("Tracker HTTP response failed"))?
    {
        ensure!(
            chunk.len() <= MAX_RESPONSE - body.len(),
            "Tracker response too large"
        );
        body.extend_from_slice(&chunk);
    }
    parse_http(&body)
}

fn parse_http(body: &[u8]) -> Result<Vec<SocketAddrV4>> {
    let reply = bencode::parse(body).map_err(|_| anyhow!("Malformed tracker response"))?;
    ensure!(
        reply.get(b"failure reason").is_none(),
        "Tracker rejected the announce"
    );
    let peers = reply
        .get(b"peers")
        .ok_or_else(|| anyhow!("Missing tracker peers"))?;
    if let Some(bytes) = peers.bytes() {
        return compact(bytes);
    }
    // BEP 23 makes compact=1 advisory. Do not resolve arbitrary names supplied
    // by a tracker in the dictionary form.
    let entries = peers
        .list()
        .ok_or_else(|| anyhow!("Invalid tracker peers"))?;
    Ok(filter_peers(entries.iter().filter_map(|item| {
        let ip = std::str::from_utf8(item.get(b"ip")?.bytes()?)
            .ok()?
            .parse()
            .ok()?;
        let port = u16::try_from(item.get(b"port")?.int()?).ok()?;
        Some(SocketAddrV4::new(ip, port))
    })))
}

fn compact(bytes: &[u8]) -> Result<Vec<SocketAddrV4>> {
    let (chunks, remainder) = bytes.as_chunks::<6>();
    ensure!(remainder.is_empty(), "Truncated compact tracker peers");
    Ok(filter_peers(chunks.iter().map(|p| {
        SocketAddrV4::new(
            Ipv4Addr::new(p[0], p[1], p[2], p[3]),
            u16::from_be_bytes([p[4], p[5]]),
        )
    })))
}

fn filter_peers(peers: impl Iterator<Item = SocketAddrV4>) -> Vec<SocketAddrV4> {
    let mut seen = HashSet::new();
    peers
        .filter(|addr| allowed(*addr) && seen.insert(*addr))
        .take(NUM_WANT)
        .collect()
}

async fn udp(
    url: &Url,
    addr: SocketAddrV4,
    hash: [u8; 20],
    peer_id: [u8; 20],
    peer_port: u16,
) -> Result<Vec<SocketAddrV4>> {
    let path = &url[Position::BeforePath..Position::AfterQuery];
    ensure!(path.len() <= 1024, "Tracker URL data too long");
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    // A connected UDP socket only receives replies from the selected tracker.
    socket.connect(addr).await?;
    let mut connect = [0u8; 16];
    connect[..8].copy_from_slice(&UDP_PROTOCOL_ID.to_be_bytes());
    connect[12..16].copy_from_slice(&rand::random::<[u8; 4]>());
    let mut response = vec![0u8; MAX_RESPONSE];
    let n = exchange(&socket, &connect, &mut response).await?;
    ensure!(n >= 16, "Truncated tracker connection ID");

    let mut request = vec![0u8; 98];
    request[..8].copy_from_slice(&response[8..16]);
    request[8..12].copy_from_slice(&1u32.to_be_bytes()); // announce
    request[12..16].copy_from_slice(&rand::random::<[u8; 4]>());
    request[16..36].copy_from_slice(&hash);
    request[36..56].copy_from_slice(&peer_id);
    // downloaded, uploaded, event and IP are zero.
    request[64..72].copy_from_slice(&1u64.to_be_bytes()); // left
    request[88..92].copy_from_slice(&rand::random::<[u8; 4]>()); // key
    request[92..96].copy_from_slice(&(NUM_WANT as u32).to_be_bytes());
    request[96..98].copy_from_slice(&peer_port.to_be_bytes());
    // BEP 41 URLData, only when needed for a nonstandard path or query.
    if !matches!(path, "" | "/" | "/announce") {
        for part in path.as_bytes().chunks(255) {
            request.extend_from_slice(&[2, part.len() as u8]);
            request.extend_from_slice(part);
        }
    }
    let n = exchange(&socket, &request, &mut response).await?;
    ensure!(n >= 20, "Truncated tracker announce");
    compact(&response[20..n])
}

async fn exchange(socket: &UdpSocket, request: &[u8], response: &mut [u8]) -> Result<usize> {
    socket.send(request).await?;
    // A duplicated reply to connect can arrive while waiting for announce.
    for _ in 0..16 {
        let n = socket.recv(response).await?;
        if n < 8 || response[4..8] != request[12..16] {
            continue;
        }
        ensure!(
            response[..4] == request[8..12],
            "Tracker UDP request rejected"
        );
        return Ok(n);
    }
    bail!("No matching tracker datagram")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    use tokio::time::timeout;

    const HASH: [u8; 20] = [0xff; 20];
    const ID: [u8; 20] = [b'+'; 20];
    const DEADLINE: Duration = Duration::from_secs(5);
    const PEER: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 6881);

    #[test]
    fn both_peer_encodings_filter_untrusted_entries() {
        let entries = b"d5:peersld2:ip9:127.0.0.14:porti6881eed2:ip9:localhost4:porti6881eed2:ip9:127.0.0.14:porti65536eeee";
        assert_eq!(parse_http(entries).unwrap(), [PEER]);
        let bytes = [
            127, 0, 0, 1, 0x1a, 0xe1, 127, 0, 0, 1, 0x1a, 0xe1, 127, 0, 0, 1, 0, 0, 10, 0, 0, 1,
            0x1a, 0xe1,
        ];
        assert_eq!(compact(&bytes).unwrap(), [PEER]);
        assert!(compact(&bytes[..5]).is_err());
        assert!(parse_http(b"d5:peers0:14:failure reason6:secrete").is_err());
        assert!(parse_http(b"d5:peers0:etrailing").is_err());
    }

    async fn http_mock(reply: &[u8]) -> (Result<()>, mpsc::Receiver<SocketAddrV4>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = Url::parse(&format!("http://127.0.0.1:{port}/a?k=opaque%2Bvalue#omit")).unwrap();
        let (send, receive) = mpsc::channel(4);
        let server = async {
            let (mut conn, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut conn).lines();
            let request = lines.next_line().await.unwrap().unwrap();
            assert!(request.starts_with("GET /a?k=opaque%2Bvalue&info_hash="));
            assert!(request.contains(&"%FF".repeat(20)));
            assert!(request.contains(&format!("peer_id={}", "%2B".repeat(20))));
            assert!(request.contains("&uploaded=0&downloaded=0&left=1&compact=1"));
            assert!(!request.contains("omit"));
            while !lines.next_line().await.unwrap().unwrap().is_empty() {}
            conn.write_all(reply).await.unwrap();
        };
        let (result, _) = timeout(DEADLINE, async {
            tokio::join!(announce(url, HASH, ID, send), server)
        })
        .await
        .unwrap();
        (result, receive)
    }

    #[tokio::test]
    async fn fixtures_reject_hostnames_before_dns() {
        let (send, _rx) = mpsc::channel(1);
        let url = Url::parse("udp://localhost:4242/announce").unwrap();
        let err = announce(url, HASH, ID, send).await.unwrap_err();
        assert_eq!(err.to_string(), "Tracker DNS disabled for fixtures");
    }

    #[tokio::test]
    async fn tracker_cannot_override_announce_fields() {
        let (send, _rx) = mpsc::channel(1);
        let url = Url::parse("https://127.0.0.1/announce?info%5Fhash=other").unwrap();
        let err = announce(url, HASH, ID, send).await.unwrap_err();
        assert_eq!(err.to_string(), "Conflicting tracker parameters");
    }

    #[tokio::test]
    async fn http_uses_binary_query_and_returns_compact_peers() {
        let (result, mut peers) = http_mock(
            b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nd5:peers6:\x7f\0\0\x01\x1a\xe1e",
        )
        .await;
        result.unwrap();
        assert_eq!(peers.recv().await, Some(PEER));
        assert_eq!(peers.recv().await, None);
    }

    #[tokio::test]
    async fn http_rejects_redirects_and_unbounded_bodies_without_leaking_url() {
        let (result, _) =
            http_mock(b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n").await;
        assert_eq!(
            result.unwrap_err().to_string(),
            "Tracker HTTP request rejected"
        );
        let mut oversized = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        oversized.resize(oversized.len() + MAX_RESPONSE + 1, 0);
        let (result, _) = http_mock(&oversized).await;
        assert_eq!(
            result.unwrap_err().to_string(),
            "Tracker response too large"
        );
    }

    #[tokio::test]
    async fn udp_checks_transaction_id_and_encodes_url_data() {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let url = Url::parse(&format!("udp://{}/p?k=x", socket.local_addr().unwrap())).unwrap();
        let (send, mut receive) = mpsc::channel(4);
        let server = async {
            let mut buf = [0u8; 256];
            let (n, from) = socket.recv_from(&mut buf).await.unwrap();
            assert_eq!(n, 16);
            assert_eq!(buf[..8], UDP_PROTOCOL_ID.to_be_bytes());
            assert_eq!(buf[8..12], [0; 4]);
            let mut reply = [0u8; 16];
            reply[4..8].copy_from_slice(&buf[12..16]);
            reply[8..].copy_from_slice(b"test-key");
            reply[4] ^= 1;
            socket.send_to(&reply, from).await.unwrap();
            reply[4] ^= 1;
            socket.send_to(&reply, from).await.unwrap();

            let (n, source) = socket.recv_from(&mut buf).await.unwrap();
            assert_eq!(from, source);
            assert_eq!(&buf[..8], b"test-key");
            assert_eq!(buf[8..12], 1u32.to_be_bytes());
            assert_eq!(buf[16..36], HASH);
            assert_eq!(buf[36..56], ID);
            assert_eq!(buf[56..64], [0; 8]);
            assert_eq!(buf[64..72], 1u64.to_be_bytes());
            assert_eq!(buf[72..88], [0; 16]);
            assert_eq!(&buf[98..n], b"\x02\x06/p?k=x");
            let mut peers = [0u8; 26];
            peers[..8].copy_from_slice(&buf[8..16]);
            peers[20..].copy_from_slice(&[127, 0, 0, 1, 0x1a, 0xe1]);
            socket.send_to(&peers, from).await.unwrap();
        };
        let (result, _) = timeout(DEADLINE, async {
            tokio::join!(announce(url, HASH, ID, send), server)
        })
        .await
        .unwrap();
        result.unwrap();
        assert_eq!(receive.recv().await, Some(PEER));
        assert_eq!(receive.recv().await, None);
    }
}
