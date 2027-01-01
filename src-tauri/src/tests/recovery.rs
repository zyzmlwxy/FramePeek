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
