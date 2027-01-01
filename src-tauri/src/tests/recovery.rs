//! Run the full resolver against a synthetic router, DHT node and peers.
use super::*;
use crate::{discovery::tests::respond, peer::Failure};
use tokio::net::UdpSocket;

struct Dht {
    router: UdpSocket,
    node: UdpSocket,
    seed: String,
}

impl Dht {
    async fn new() -> Self {
        let router = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        Self {
            seed: router.local_addr().unwrap().to_string(),
            router,
            node: UdpSocket::bind("127.0.0.2:0").await.unwrap(),
        }
    }

    async fn refer(&self, listeners: &[&TcpListener]) {
        let mut values = b"6:valuesl".to_vec();
        for listener in listeners {
            values.extend_from_slice(b"6:\x7f\0\0\x01");
            values.extend_from_slice(&listener.local_addr().unwrap().port().to_be_bytes());
        }
        values.push(b'e');
        respond(&self.router, &self.node, &values).await;
    }
}

#[tokio::test]
async fn only_failed_first_round_candidates_trigger_new_discovery_before_direct() {
    for first in ["valid", "disconnected", "wrong hash"] {
        let dht = Dht::new().await;
        let (good, link, hash, info) = fixture().await;
        let bad = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let link = link.split('&').next().unwrap();
        let rounds = Mutex::new(Vec::new());
        let seeds = [dht.seed.as_str()];
        let client = magnet::resolve_with(
            link,
            true,
            |p| {
                assert!(!p.direct);
                if p.phase == "discovering" && p.dht_round > 0 {
                    rounds.lock().unwrap().push(p.dht_round);
                }
            },
            never_direct,
            &seeds,
        );
        let remote = async {
            if first != "valid" {
                dht.refer(&[&bad]).await;
                if first == "disconnected" {
                    reject_handshake(&bad).await;
                } else {
                    let mut corrupt = info.clone();
                    corrupt[120] ^= 1;
                    serve(&bad, hash, &corrupt, corrupt.len()).await;
                }
                dht.refer(&[&bad, &good]).await;
            } else {
                dht.refer(&[&good]).await;
            }
            tokio::select! {
                biased;
                _ = bad.accept() => panic!("system route retried a stale address"),
                _ = serve(&good, hash, &info, info.len()) => {},
            }
        };
        let (result, ()) = timeout(Duration::from_secs(5), async {
            tokio::join!(client, remote)
        })
        .await
        .unwrap();
        assert_eq!(result.unwrap(), info);
        let mut rounds = rounds.into_inner().unwrap();
        rounds.dedup();
        assert_eq!(
            rounds,
            if first == "valid" {
                vec![1]
            } else {
                vec![1, 2]
            }
        );
    }
}

#[tokio::test]
async fn repeated_address_is_attempted_once_and_tracker_is_not_reannounced() {
    let dht = Dht::new().await;
    let (bad, link, _, _) = fixture().await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let link = format!(
        "{}&tr=http://{}/announce?key=synthetic",
        link.split('&').next().unwrap(),
        tracker.local_addr().unwrap()
    );
    let seeds = [dht.seed.as_str()];
    let client = magnet::resolve_with(&link, false, |_| {}, never_direct, &seeds);
    let announce = async {
        let (mut conn, _) = tracker.accept().await.unwrap();
        let mut lines = BufReader::new(&mut conn).lines();
        while !lines.next_line().await.unwrap().unwrap().is_empty() {}
        conn.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nd5:peers0:e")
            .await
            .unwrap();
    };
    let remote = async {
        dht.refer(&[&bad]).await;
        reject_handshake(&bad).await;
        dht.refer(&[&bad]).await;
    };
    let (result, (), ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(client, announce, remote)
    })
    .await
    .unwrap();
    let error = result.unwrap_err();
    // Validate the actual Tauri error payload, including its privacy boundary.
    let payload = tauri::ipc::InvokeError::from(error).0;
    let json = payload.to_string();
    assert!(!json.contains("synthetic") && !json.contains("127.0.0."));
    assert!(!json.contains(
        link.split('&')
            .next()
            .unwrap()
            .split(':')
            .next_back()
            .unwrap()
    ));
    let data = &payload["diagnostics"];
    assert_eq!(data["dhtRound"], 2);
    assert_eq!(data["dhtReplies"], 2);
    assert_eq!(data["peers"], 1);
    assert_eq!(data["trackers"], 1);
    assert_eq!(data["trackerReplies"], 1);
    assert_eq!(data["system"][Failure::HandshakeInterrupted.label()], 1);
    assert!(data["direct"].as_object().unwrap().is_empty());
}

#[tokio::test]
async fn cancelling_second_discovery_does_not_start_direct_connections() {
    let dht = Dht::new().await;
    let (bad, link, _, _) = fixture().await;
    let link = link.split('&').next().unwrap();
    let seeds = [dht.seed.as_str()];
    let active = Active::default();
    let cancel = active.start(1);
    let client = async {
        tokio::select! {
            biased;
            _ = cancel => {},
            _ = magnet::resolve_with(link, true, |_| {}, never_direct, &seeds) => panic!("expected cancellation"),
        }
    };
    let remote = async {
        dht.refer(&[&bad]).await;
        reject_handshake(&bad).await;
        dht.router.recv_from(&mut [0; 128]).await.unwrap();
        active.clear(1);
    };
    timeout(Duration::from_secs(4), async {
        tokio::join!(client, remote)
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn direct_uses_both_rounds_once_after_all_system_peers_fail() {
    let dht = Dht::new().await;
    let (first, link, _, _) = fixture().await;
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let seeds = [dht.seed.as_str()];
    let client = magnet::resolve_with(
        link.split('&').next().unwrap(),
        true,
        |p| {
            if p.direct {
                assert_eq!(p.dht_round, 2)
            }
        },
        || Ok(PeerRoute::System),
        &seeds,
    );
    let remote = async {
        dht.refer(&[&first]).await;
        reject_handshake(&first).await;
        dht.refer(&[&first, &second]).await;
        reject_handshake(&second).await;
        tokio::join!(reject_handshake(&first), reject_handshake(&second));
    };
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(client, remote)
    })
    .await
    .unwrap();
    let data = result.unwrap_err().diagnostics.unwrap();
    assert_eq!((data.dht_round, data.dht_replies, data.peers), (2, 2, 2));
    assert_eq!(data.system.count(Failure::HandshakeInterrupted), 2);
    assert_eq!(data.direct.count(Failure::HandshakeInterrupted), 2);
}

#[tokio::test]
async fn direct_retries_only_the_missing_metadata_block_on_the_same_socket() {
    let dht = Dht::new().await;
    let (listener, link, hash, info) = fixture().await;
    let seeds = [dht.seed.as_str()];
    let direct = Mutex::new(false);
    let client = magnet::resolve_with(
        link.split('&').next().unwrap(),
        true,
        |p| {
            if p.direct {
                assert_eq!(p.dht_round, 2);
                *direct.lock().unwrap() = true;
            }
        },
        || Ok(PeerRoute::System), // The fallback socket also stays on loopback.
        &seeds,
    );
    let remote = async {
        dht.refer(&[&listener]).await;
        reject_handshake(&listener).await;
        dht.refer(&[&listener]).await;
        let mut socket = handshake(&listener, hash, info.len()).await;
        assert!(*direct.lock().unwrap());
        expect_metadata_requests(&mut socket).await;

        // Deliver block 1 first and ignore the initial request for block 0.
        let size = info.len();
        for index in [1, 0] {
            if index == 0 {
                let idle = std::time::Instant::now();
                assert_eq!(
                    frame(&mut socket).await,
                    b"\x14\x2ad8:msg_typei0e5:piecei0ee"
                );
                assert!(idle.elapsed() >= Duration::from_secs(3));
            }
            let mut msg =
                format!("d8:msg_typei1e5:piecei{index}e10:total_sizei{size}ee").into_bytes();
            msg.extend_from_slice(&info[index * 16384..size.min((index + 1) * 16384)]);
            reply(&mut socket, 1, &msg).await;
        }
        assert_eq!(socket.read(&mut [0; 1]).await.unwrap(), 0);
    };
    let (result, ()) = timeout(Duration::from_secs(12), async {
        tokio::join!(client, remote)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap(), info);
}

// Capture the client's peer ID and negotiate a different extension ID on
// reconnect. A new socket must not reuse the old socket's extension mapping.
async fn metadata_socket(
    listener: &TcpListener,
    hash: [u8; 20],
    size: usize,
    extension: u8,
) -> (TcpStream, [u8; 20]) {
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut hello = [0; 68];
    socket.read_exact(&mut hello).await.unwrap();
    assert_eq!(&hello[28..48], &hash);
    let peer_id = hello[48..].try_into().unwrap();
    hello[48..].fill(0x22);
    socket.write_all(&hello).await.unwrap();
    assert_eq!(
        frame(&mut socket).await,
        b"\x14\x00d1:md11:ut_metadatai1eee"
    );
    let ext = format!("d1:md11:ut_metadatai{extension}ee13:metadata_sizei{size}ee");
    reply(&mut socket, 0, ext.as_bytes()).await;
    (socket, peer_id)
}

async fn reconnect(
    listener: &TcpListener,
    hash: [u8; 20],
    info: &[u8],
    send_last: bool,
    new_size: usize,
) -> TcpStream {
    let (mut first, peer_id) = metadata_socket(listener, hash, info.len(), 42).await;
    expect_metadata_requests(&mut first).await;
    if send_last {
        let mut msg =
            format!("d8:msg_typei1e5:piecei1e10:total_sizei{}ee", info.len()).into_bytes();
        msg.extend_from_slice(&info[16384..]);
        reply(&mut first, 1, &msg).await;
    }
    let lost = std::time::Instant::now();
    drop(first);
    let (second, same_id) = metadata_socket(listener, hash, new_size, 43).await;
    assert_eq!(same_id, peer_id);
    assert!(lost.elapsed() >= Duration::from_millis(400));
    second
}

#[tokio::test]
async fn interrupted_transfer_resumes_only_the_gap_before_fallback() {
    let (listener, link, hash, info) = fixture().await;
    let client = magnet::resolve_with(&link, true, |p| assert!(!p.direct), never_direct, &[]);
    let remote = async {
        let mut s = reconnect(&listener, hash, &info, true, info.len()).await;
        assert_eq!(frame(&mut s).await, b"\x14\x2bd8:msg_typei0e5:piecei0ee");
        let mut msg =
            format!("d8:msg_typei1e5:piecei0e10:total_sizei{}ee", info.len()).into_bytes();
        msg.extend_from_slice(&info[..16384]);
        reply(&mut s, 1, &msg).await;
        assert_eq!(s.read(&mut [0; 1]).await.unwrap(), 0);
    };
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(client, remote)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap(), info);
}

#[tokio::test]
async fn interrupted_before_first_block_reconnects_once_without_pipelining() {
    let (listener, link, hash, info) = fixture().await;
    let client = magnet::resolve_with(&link, false, |_| {}, never_direct, &[]);
    let remote = async {
        let mut s = reconnect(&listener, hash, &info, false, info.len()).await;
        assert_eq!(frame(&mut s).await, b"\x14\x2bd8:msg_typei0e5:piecei0ee");
        // Half-close so a speculative request for block 1 would be observable.
        s.shutdown().await.unwrap();
        assert_eq!(s.read(&mut [0; 1]).await.unwrap(), 0);
    };
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(client, remote)
    })
    .await
    .unwrap();
    let data = result.unwrap_err().diagnostics.unwrap();
    assert_eq!(data.peers, 1);
    assert_eq!(data.reconnect_blocks, Some(0));
    assert!(timeout(Duration::from_millis(100), listener.accept())
        .await
        .is_err());
}

#[tokio::test]
async fn reconnect_rejects_changed_size_before_requesting_a_missing_block() {
    let (listener, link, hash, info) = fixture().await;
    let client = magnet::resolve_with(&link, false, |_| {}, never_direct, &[]);
    let remote = async {
        let mut s = reconnect(&listener, hash, &info, true, info.len() + 1).await;
        assert_eq!(s.read(&mut [0; 1]).await.unwrap(), 0);
    };
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(client, remote)
    })
    .await
    .unwrap();
    let data = result.unwrap_err().diagnostics.unwrap();
    assert_eq!(data.reconnect_blocks, Some(1));
    assert_eq!(data.system.count(Failure::InvalidSize), 1);
}

#[tokio::test]
async fn cancelling_during_reconnect_delay_prevents_new_connections() {
    let (listener, link, hash, info) = fixture().await;
    let active = Active::default();
    let cancel = active.start(1);
    let client = async {
        tokio::select! {
            biased;
            _ = cancel => {},
            _ = magnet::resolve_with(&link, true, |_| {}, never_direct, &[]) => panic!("expected cancellation"),
        }
    };
    let remote = async {
        let mut s = handshake(&listener, hash, info.len()).await;
        expect_metadata_requests(&mut s).await;
        s.shutdown().await.unwrap();
        // The resolver has seen EOF and dropped its first socket.
        assert_eq!(s.read(&mut [0; 1]).await.unwrap(), 0);
        active.clear(1);
        assert!(timeout(Duration::from_millis(750), listener.accept())
            .await
            .is_err());
    };
    timeout(Duration::from_secs(5), async {
        tokio::join!(client, remote);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn both_routes_share_a_single_reconnect_budget() {
    let (listener, link, hash, info) = fixture().await;
    let client = magnet::resolve_with(&link, true, |_| {}, || Ok(PeerRoute::System), &[]);
    let remote = async {
        let mut retry = reconnect(&listener, hash, &info, false, info.len()).await;
        assert_eq!(
            frame(&mut retry).await,
            b"\x14\x2bd8:msg_typei0e5:piecei0ee"
        );
        drop(retry);
        // The direct phase may attempt this candidate, but may not reconnect again.
        let mut fallback = handshake(&listener, hash, info.len()).await;
        expect_metadata_requests(&mut fallback).await;
        drop(fallback);
    };
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(client, remote)
    })
    .await
    .unwrap();
    let data = result.unwrap_err().diagnostics.unwrap();
    assert_eq!(data.reconnect_blocks, Some(0));
    assert_eq!(data.system.count(Failure::ReceiveInterrupted), 1);
    assert_eq!(data.direct.count(Failure::ReceiveInterrupted), 1);
}
