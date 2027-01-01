//! Loopback-only protocol tests. Exercise the resolver rather than mocking
//! the command response, and inspect every outbound wire message.
use super::{magnet, Active};
use sha1::{Digest, Sha1};
use std::{sync::Mutex, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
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
            _ = magnet::resolve(&link, false, |_| {}) => panic!("expected cancellation"),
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
