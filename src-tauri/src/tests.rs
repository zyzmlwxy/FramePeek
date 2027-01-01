//! Loopback-only protocol tests. Exercise the resolver rather than mocking
//! the command response, and inspect every outbound wire message.
use super::{magnet, net::PeerRoute, Active};
use sha1::{Digest, Sha1};
use std::{sync::Mutex, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

async fn frame(s: &mut TcpStream) -> Vec<u8> {
    let len = s.read_u32().await.unwrap() as usize;
    assert!(len < 1024);
    let mut buf = vec![0; len];
    s.read_exact(&mut buf).await.unwrap();
    buf
}

async fn reply(s: &mut TcpStream, id: u8, msg: &[u8]) {
    s.write_u32(msg.len() as u32 + 2).await.unwrap();
    s.write_all(&[20, id]).await.unwrap();
    s.write_all(msg).await.unwrap();
}

async fn handshake(listener: &TcpListener, hash: [u8; 20], advertised: usize) -> TcpStream {
    let (mut s, _) = listener.accept().await.unwrap();
    let mut hello = [0; 68];
    s.read_exact(&mut hello).await.unwrap();
    assert_eq!(&hello[..20], b"\x13BitTorrent protocol");
    assert_eq!(&hello[28..48], &hash);
    assert_ne!(hello[25] & 16, 0);
    hello[48..].fill(0x22);
    s.write_all(&hello).await.unwrap();
    assert_eq!(frame(&mut s).await, b"\x14\x00d1:md11:ut_metadatai1eee");
    // Some clients send a bitfield before negotiating extensions.
    s.write_all(&[0, 0, 0, 2, 5, 0]).await.unwrap();
    let ext = format!("d1:md11:ut_metadatai42ee13:metadata_sizei{advertised}ee");
    reply(&mut s, 0, ext.as_bytes()).await;
    s
}

async fn expect_metadata_requests(s: &mut TcpStream) {
    for i in 0..2 {
        let expected = format!("\x14\x2ad8:msg_typei0e5:piecei{i}ee");
        assert_eq!(frame(s).await, expected.as_bytes());
    }
}

async fn serve(listener: &TcpListener, hash: [u8; 20], info: &[u8], advertised: usize) {
    let mut s = handshake(listener, hash, advertised).await;
    if advertised == info.len() {
        expect_metadata_requests(&mut s).await;
        for i in [1, 0] {
            let mut msg =
                format!("d8:msg_typei1e5:piecei{i}e10:total_sizei{advertised}ee").into_bytes();
            msg.extend_from_slice(&info[i * 16384..advertised.min((i + 1) * 16384)]);
            reply(&mut s, 1, &msg).await;
        }
    }
    // Any extra packet (e.g. a media request) fails the test.
    let mut extra = [0; 1];
    assert_eq!(s.read(&mut extra).await.unwrap(), 0);
}

async fn fixture() -> (TcpListener, String, [u8; 20], Vec<u8>) {
    let mut info = b"d6:lengthi20000000e4:name5:a.mp412:piece lengthi16384e6:pieces24420:".to_vec();
    info.extend_from_slice(&[0; 24420]);
    info.push(b'e');
    let hash: [u8; 20] = Sha1::digest(&info).into();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let link = format!(
        "magnet:?xt=urn:btih:{}&x.pe={}",
        data_encoding::HEXLOWER.encode(&hash),
        listener.local_addr().unwrap()
    );
    (listener, link, hash, info)
}

async fn exchange(corrupt: bool, oversize: bool) {
    let (listener, link, hash, mut info) = fixture().await;
    let advertised = if oversize {
        8 * 1024 * 1024 + 1
    } else {
        info.len()
    };
    if corrupt {
        info[120] = 8;
    }
    let events = Mutex::new(Vec::new());
    let ((), result) = tokio::join!(
        serve(&listener, hash, &info, advertised),
        magnet::resolve(&link, false, |p| events.lock().unwrap().push(p))
    );
    if corrupt || oversize {
        assert!(result.is_err());
    } else {
        assert_eq!(result.unwrap(), info);
        assert!(events.into_inner().unwrap().len() >= 4);
    }
}

#[tokio::test]
async fn requests_only_metadata_and_verifies_out_of_order_blocks() {
    timeout(Duration::from_secs(4), exchange(false, false))
        .await
        .unwrap();
}

#[tokio::test]
async fn rejects_wrong_hash_and_oversize_metadata() {
    timeout(Duration::from_secs(4), exchange(true, false))
        .await
        .unwrap();
    timeout(Duration::from_secs(4), exchange(false, true))
        .await
        .unwrap();
}

#[tokio::test]
async fn cancelling_pending_metadata_requests_allows_retry_on_the_same_link() {
    let (listener, link, hash, info) = fixture().await;
    let active = Active::default();
    let cancelled = active.start(1);
    let client = async {
        tokio::select! {
            _ = cancelled => {},
            _ = magnet::resolve_with(&link, true, |_| {}, never_direct, &[]) => panic!("expected cancellation"),
        }
        let retry = active.start(2);
        active.clear(1); // Delayed cleanup of the first command.
        tokio::select! {
            _ = retry => panic!("stale cancellation reached the retry"),
            result = magnet::resolve(&link, false, |_| {}) => assert_eq!(result.unwrap(), info),
        }
        active.clear(2);
    };
    let remote = async {
        let mut first = handshake(&listener, hash, info.len()).await;
        // Cancel only once the downloader is waiting for metadata blocks.
        expect_metadata_requests(&mut first).await;
        active.clear(1);
        assert_eq!(first.read(&mut [0; 1]).await.unwrap(), 0);
        serve(&listener, hash, &info, info.len()).await;
    };
    timeout(Duration::from_secs(5), async {
        tokio::join!(client, remote);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cancellation_closes_tcp_and_stale_cancel_is_ignored() {
    let active = Active::default();
    let first = active.start(1);
    let mut second = active.start(2);
    first.await.unwrap_err();
    active.clear(1);
    assert!(matches!(
        second.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let link = format!(
        "magnet:?xt=urn:btih:{}&x.pe={}",
        "ab".repeat(20),
        listener.local_addr().unwrap()
    );
    let client = async {
        tokio::select! {
            _ = second => {},
            _ = magnet::resolve(&link, false, |_|{}) => panic!("expected cancellation"),
        }
    };
    let remote = async {
        let (mut s, _) = listener.accept().await.unwrap();
        s.read_exact(&mut [0; 68]).await.unwrap();
        active.clear(2);
        assert_eq!(s.read(&mut [0; 1]).await.unwrap(), 0);
    };
    timeout(Duration::from_secs(4), async {
        tokio::join!(client, remote);
    })
    .await
    .unwrap();
}

async fn reject_handshake(listener: &TcpListener) {
    let (mut socket, _) = listener.accept().await.unwrap();
    socket.read_exact(&mut [0; 68]).await.unwrap();
}

fn never_direct() -> Result<PeerRoute, &'static str> {
    panic!("unexpected attempt to select a direct network")
}

#[tokio::test]
async fn fallback_requires_consent_and_a_candidate() {
    let (listener, link, _, _) = fixture().await;
    for invalid in ["magnet:?xt=invalid", link.split('&').next().unwrap()] {
        let result = magnet::resolve_with(invalid, true, |_| {}, never_direct, &[]).await;
        assert!(result.is_err());
    }
    let client = magnet::resolve_with(&link, false, |p| assert!(!p.direct), never_direct, &[]);
    let ((), result) = timeout(Duration::from_secs(4), async {
        tokio::join!(reject_handshake(&listener), client)
    })
    .await
    .unwrap();
    let data = result.unwrap_err().diagnostics.unwrap();
    assert_eq!(data.peers, 1);
    assert_eq!(
        data.system
            .count(crate::peer::Failure::HandshakeInterrupted),
        1
    );
}

#[tokio::test]
async fn one_failed_candidate_does_not_switch_other_working_system_connections() {
    let (first, mut link, hash, info) = fixture().await;
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    link.push_str(&format!("&x.pe={}", second.local_addr().unwrap()));
    let client = magnet::resolve_with(&link, true, |p| assert!(!p.direct), never_direct, &[]);
    let remote = async {
        reject_handshake(&first).await;
        serve(&second, hash, &info, info.len()).await;
    };
    let ((), result) = timeout(Duration::from_secs(4), async {
        tokio::join!(remote, client)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap(), info);
}

#[tokio::test]
async fn fallback_reuses_tracker_candidate_for_verified_metadata_only() {
    let (listener, link, hash, info) = fixture().await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let link = format!(
        "{}&tr=http://{}/announce",
        link.split('&').next().unwrap(),
        tracker.local_addr().unwrap()
    );
    let events = Mutex::new(Vec::new());
    let client = magnet::resolve_with(
        &link,
        true,
        |p| events.lock().unwrap().push(p.direct),
        || Ok(PeerRoute::System), // Both passes must stay on loopback.
        &[],
    );
    let remote = async {
        let (mut http, _) = tracker.accept().await.unwrap();
        let mut lines = BufReader::new(&mut http).lines();
        while !lines.next_line().await.unwrap().unwrap().is_empty() {}
        let mut reply =
            b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nd5:peers6:\x7f\0\0\x01".to_vec();
        reply.extend_from_slice(&listener.local_addr().unwrap().port().to_be_bytes());
        reply.push(b'e');
        http.write_all(&reply).await.unwrap();
        drop(http);
        reject_handshake(&listener).await;
        tokio::select! {
            biased;
            _ = tracker.accept() => panic!("fallback announced twice"),
            _ = serve(&listener, hash, &info, info.len()) => {},
        }
    };
    let ((), result) = timeout(Duration::from_secs(4), async {
        tokio::join!(remote, client)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap(), info);
    let mut routes = events.into_inner().unwrap();
    routes.dedup();
    assert_eq!(routes, [false, true]);
}

#[tokio::test]
async fn unavailable_direct_network_stops_without_opening_another_socket() {
    let (listener, link, _, _) = fixture().await;
    let client = magnet::resolve_with(
        &link,
        true,
        |p| assert!(!p.direct),
        || Err("无可用网络"),
        &[],
    );
    let ((), result) = timeout(Duration::from_secs(4), async {
        tokio::join!(reject_handshake(&listener), client)
    })
    .await
    .unwrap();
    assert!(result.unwrap_err().message.contains("无可用网络"));
}

#[tokio::test]
async fn direct_retry_rejects_a_bad_hash_and_stops_after_one_pass() {
    let (listener, link, hash, mut info) = fixture().await;
    info[120] ^= 1;
    let client = magnet::resolve_with(&link, true, |_| {}, || Ok(PeerRoute::System), &[]);
    let remote = async {
        reject_handshake(&listener).await;
        serve(&listener, hash, &info, info.len()).await;
    };
    let ((), result) = timeout(Duration::from_secs(4), async {
        tokio::join!(remote, client)
    })
    .await
    .unwrap();
    let error = result.unwrap_err();
    assert!(error.message.contains("系统路由和直连均未取得"));
    let data = error.diagnostics.unwrap();
    assert_eq!(data.peers, 1);
    assert_eq!(
        data.system
            .count(crate::peer::Failure::HandshakeInterrupted),
        1
    );
    assert_eq!(data.direct.count(crate::peer::Failure::HashMismatch), 1);
}

#[tokio::test]
async fn cancelling_during_fallback_closes_the_retry_socket() {
    let (listener, link, _, _) = fixture().await;
    let active = Active::default();
    let cancelled = active.start(1);
    let client = async {
        tokio::select! {
            biased;
            _ = cancelled => {},
            _ = magnet::resolve_with(&link, true, |_| {}, || Ok(PeerRoute::System), &[]) => panic!("expected cancellation"),
        }
    };
    let remote = async {
        reject_handshake(&listener).await;
        let (mut s, _) = listener.accept().await.unwrap();
        s.read_exact(&mut [0; 68]).await.unwrap();
        active.clear(1);
        assert_eq!(s.read(&mut [0; 1]).await.unwrap(), 0);
    };
    timeout(Duration::from_secs(4), async {
        tokio::join!(client, remote)
    })
    .await
    .unwrap();
}

#[cfg(any(windows, target_os = "linux", target_os = "android"))]
mod recovery;

#[tokio::test]
async fn two_silent_size_probes_leave_room_for_a_ready_peer() {
    async fn wait_for_probe(listener: &TcpListener) -> TcpStream {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut hello = [0; 68];
        socket.read_exact(&mut hello).await.unwrap();
        hello[48..].fill(0x55);
        socket.write_all(&hello).await.unwrap();
        assert_eq!(frame(&mut socket).await, b"\x14\0d1:md11:ut_metadatai1eee");
        reply(&mut socket, 0, b"d1:md11:ut_metadatai42eee").await;
        assert_eq!(
            frame(&mut socket).await,
            b"\x14\x2ad8:msg_typei0e5:piecei0ee"
        );
        socket
    }
    let (ready, link, hash, info) = fixture().await;
    let a = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let link = format!(
        "{link}&x.pe={}&x.pe={}",
        a.local_addr().unwrap(),
        b.local_addr().unwrap()
    );
    let client = magnet::resolve_with(&link, true, |p| assert!(!p.direct), never_direct, &[]);
    let remote = async {
        let (mut a, mut b) = tokio::join!(wait_for_probe(&a), wait_for_probe(&b));
        // The third peer cannot finish the handshake until both probe
        // requests are in flight. It should not have to wait for a timeout.
        serve(&ready, hash, &info, info.len()).await;
        assert_eq!(a.read(&mut [0; 1]).await.unwrap(), 0);
        assert_eq!(b.read(&mut [0; 1]).await.unwrap(), 0);
    };
    let (result, ()) = timeout(Duration::from_secs(3), async {
        tokio::join!(client, remote)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap(), info);
}
