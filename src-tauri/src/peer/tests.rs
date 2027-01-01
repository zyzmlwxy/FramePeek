//! Scripted loopback peers. Check every outgoing request, including EOF.
use super::*;
use crate::net::PeerRoute;
use tokio::net::TcpListener;

const NO_SIZE: &[u8] = b"d1:md11:ut_metadatai42eee";

async fn exchange(info: &[u8], reply: impl AsyncFnOnce(&mut TcpStream)) -> Result<Vec<u8>> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = SocketAddrV4::new(
        std::net::Ipv4Addr::LOCALHOST,
        listener.local_addr().unwrap().port(),
    );
    let server = async {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut hello = [0; 68];
        socket.read_exact(&mut hello).await.unwrap();
        hello[48..].fill(2);
        socket.write_all(&hello).await.unwrap();
        expect(&mut socket, 0, b"d1:md11:ut_metadatai1eee").await;
        reply(&mut socket).await;
        assert_eq!(socket.read(&mut [0; 1]).await.unwrap(), 0);
    };
    let slots = Semaphore::new(1);
    let client = fetch(
        PeerRoute::System,
        addr,
        Sha1::digest(info).into(),
        [1; 20],
        &slots,
        |_, _| {},
    );
    let ((), result) = timeout(Duration::from_secs(4), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
    result
}

async fn expect(s: &mut TcpStream, id: u8, payload: &[u8]) {
    assert_eq!(s.read_u32().await.unwrap() as usize, payload.len() + 2);
    let mut frame = vec![0; payload.len() + 2];
    s.read_exact(&mut frame).await.unwrap();
    assert_eq!(&frame[..2], &[20, id]);
    assert_eq!(&frame[2..], payload);
}

async fn send(s: &mut TcpStream, id: u8, payload: &[u8]) {
    s.write_u32(payload.len() as u32 + 2).await.unwrap();
    s.write_all(&[20, id]).await.unwrap();
    s.write_all(payload).await.unwrap();
}

async fn probe(s: &mut TcpStream) {
    send(s, 0, NO_SIZE).await;
    expect(s, 42, b"d8:msg_typei0e5:piecei0ee").await;
}

async fn block(s: &mut TcpStream, info: &[u8], index: usize) {
    let mut data = format!(
        "d8:msg_typei1e5:piecei{index}e10:total_sizei{}ee",
        info.len()
    )
    .into_bytes();
    data.extend_from_slice(&info[index * BLOCK..info.len().min((index + 1) * BLOCK)]);
    send(s, 1, &data).await;
}

#[tokio::test]
async fn first_block_supplies_size_and_still_requires_the_correct_hash() {
    let info = b"d6:lengthi1e4:name1:ae";
    for expected in [info.as_slice(), b"different"] {
        let result = exchange(expected, async |s| {
            probe(s).await;
            block(s, info, 0).await;
        })
        .await;
        if expected == info {
            assert_eq!(result.unwrap(), info);
        } else {
            assert_eq!(result, Err(Failure::HashMismatch));
        }
    }
}

#[tokio::test]
async fn probe_is_reused_with_updated_extension_id_and_out_of_order_replies() {
    let info = vec![0x55; 5 * BLOCK + 7];
    let result = exchange(&info, async |s| {
        probe(s).await;
        send(s, 0, b"d1:md11:ut_metadatai43eee").await;
        block(s, &info, 0).await;
        for i in 1..=4 {
            expect(s, 43, format!("d8:msg_typei0e5:piecei{i}ee").as_bytes()).await;
        }
        block(s, &info, 4).await;
        expect(s, 43, b"d8:msg_typei0e5:piecei5ee").await;
        for i in [1, 3, 2, 5] {
            block(s, &info, i).await;
        }
    })
    .await;
    assert_eq!(result.unwrap(), info);
}

#[tokio::test]
async fn do_not_probe_disabled_extensions_or_malformed_sizes() {
    for (hello, failure) in [
        (b"d1:mdee".as_slice(), Failure::NoMetadata),
        (b"d1:md11:ut_metadatai0eee", Failure::NoMetadata),
        (b"d1:md11:ut_metadatai256eee", Failure::InvalidHandshake),
        (
            b"d1:md11:ut_metadatai3ee13:metadata_sizei0ee",
            Failure::InvalidSize,
        ),
        (
            b"d1:md11:ut_metadatai3ee13:metadata_size1:xe",
            Failure::InvalidSize,
        ),
    ] {
        let result = exchange(b"", async |s| send(s, 0, hello).await).await;
        assert_eq!(result, Err(failure));
    }
}

#[tokio::test]
async fn reject_invalid_probe_responses_before_requesting_any_other_block() {
    for (packet, failure) in [
        (b"d8:msg_typei2e5:piecei0ee".as_slice(), Failure::Rejected),
        (b"d8:msg_typei1e5:piecei0eex", Failure::InvalidSize),
        (
            b"d8:msg_typei1e5:piecei0e10:total_sizei0ee",
            Failure::InvalidSize,
        ),
        (
            b"d8:msg_typei1e5:piecei0e10:total_sizei8388609eex",
            Failure::InvalidSize,
        ),
        (
            b"d8:msg_typei1e5:piecei1e10:total_sizei16385eex",
            Failure::InvalidData,
        ),
        (
            b"d8:msg_typei1e5:piecei0e10:total_sizei16385eex",
            Failure::InvalidData,
        ),
    ] {
        let result = exchange(b"", async |s| {
            probe(s).await;
            send(s, 1, packet).await;
        })
        .await;
        assert_eq!(result, Err(failure));
    }
}

#[tokio::test]
async fn stop_on_disable_size_conflict_or_excessive_updates() {
    let disabled = exchange(b"", async |s| {
        probe(s).await;
        send(s, 0, b"d1:md11:ut_metadatai0eee").await;
    })
    .await;
    assert_eq!(disabled, Err(Failure::NoMetadata));
    let conflict = exchange(b"", async |s| {
        probe(s).await;
        send(s, 0, b"d13:metadata_sizei3ee").await;
        block(s, b"abcd", 0).await;
    })
    .await;
    assert_eq!(conflict, Err(Failure::InvalidSize));
    let repeated = exchange(b"", async |s| {
        probe(s).await;
        for _ in 0..3 {
            send(s, 0, NO_SIZE).await;
        }
    })
    .await;
    assert_eq!(repeated, Err(Failure::InvalidHandshake));
}

#[tokio::test]
async fn bound_control_traffic_across_metadata_responses() {
    let result = exchange(b"", async |s| {
        probe(s).await;
        for _ in 0..2 {
            send(s, 17, &vec![0; MAX_FRAME - 2]).await;
        }
        // The length alone must fail before trying to read the third body.
        s.write_u32(MAX_FRAME as u32).await.unwrap();
    })
    .await;
    assert_eq!(result, Err(Failure::InvalidData));
}
