//! Metadata-only TCP peer. There is deliberately no bitfield, interested,
//! piece request, upload or disk storage path in this protocol client.
use crate::bencode::{self, Value};
use anyhow::{bail, ensure, Context, Result};
use sha1::{Digest, Sha1};
use std::{net::SocketAddrV4, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Semaphore,
    time::timeout,
};

const PROTOCOL: &[u8] = b"\x13BitTorrent protocol";
const EXTENDED: u8 = 20;
const OUR_METADATA_ID: u8 = 1;
const BLOCK: usize = 16 * 1024;
const MAX_SIZE: usize = 8 * 1024 * 1024;
const PIPELINE: usize = 4;

pub(crate) async fn fetch(
    addr: SocketAddrV4,
    hash: [u8; 20],
    peer_id: [u8; 20],
    slots: &Semaphore,
    progress: impl FnMut(usize, usize),
) -> Result<Vec<u8>> {
    ensure!(crate::net::allowed(addr), "blocked destination");
    let (mut socket, remote_id, size) = timeout(Duration::from_secs(9), async {
        let mut s = TcpStream::connect(addr).await?;
        s.set_nodelay(true)?;
        let (id, size) = handshake(&mut s, &hash, &peer_id).await?;
        Ok::<_, anyhow::Error>((s, id, size))
    })
    .await??;
    // Race a small number of independent sources so a stalling or dishonest
    // peer cannot block the entire search or mix its data with another peer.
    let _permit = slots.acquire().await?;
    let data = download(&mut socket, remote_id, size, progress).await?;
    ensure!(Sha1::digest(&data)[..] == hash, "metadata hash mismatch");
    Ok(data)
}

async fn handshake(s: &mut TcpStream, hash: &[u8; 20], peer_id: &[u8; 20]) -> Result<(u8, usize)> {
    let mut greeting = [0u8; 68];
    greeting[..20].copy_from_slice(PROTOCOL);
    greeting[25] = 0x10; // BEP 10 extension protocol
    greeting[28..48].copy_from_slice(hash);
    greeting[48..].copy_from_slice(peer_id);
    s.write_all(&greeting).await?;
    s.read_exact(&mut greeting).await?;
    ensure!(
        &greeting[..20] == PROTOCOL && &greeting[28..48] == hash,
        "wrong torrent"
    );
    ensure!(greeting[25] & 0x10 != 0, "no extension protocol");
    send(s, 0, b"d1:md11:ut_metadatai1eee").await?;
    let response = read_extended(s, 0).await?;
    let dict = bencode::parse(&response[2..])?;
    let remote = number(dict.get(b"m").context("no extensions")?, b"ut_metadata")?;
    let size = number(&dict, b"metadata_size")?;
    ensure!((1..=255).contains(&remote), "no metadata support");
    ensure!((1..=MAX_SIZE).contains(&size), "metadata size out of range");
    Ok((remote as u8, size))
}

fn number(dict: &Value<'_>, key: &[u8]) -> Result<usize> {
    let n = dict
        .get(key)
        .and_then(Value::int)
        .context("expected field")?;
    Ok(usize::try_from(n)?)
}

async fn send(s: &mut TcpStream, extension: u8, payload: &[u8]) -> Result<()> {
    let mut packet = Vec::with_capacity(payload.len() + 6);
    packet.extend_from_slice(&((payload.len() + 2) as u32).to_be_bytes());
    packet.extend_from_slice(&[EXTENDED, extension]);
    packet.extend_from_slice(payload);
    s.write_all(&packet).await?;
    Ok(())
}

async fn read_extended(s: &mut TcpStream, extension: u8) -> Result<Vec<u8>> {
    // Ignore a bounded amount of unrelated chatter (keepalive, bitfield, etc).
    for _ in 0..32 {
        let len = s.read_u32().await? as usize;
        ensure!(len <= 128 * 1024, "oversize packet");
        if len == 0 {
            continue;
        }
        let mut frame = vec![0; len];
        s.read_exact(&mut frame).await?;
        ensure!(frame[0] != 7, "unsolicited media");
        if frame.starts_with(&[EXTENDED, extension]) {
            return Ok(frame);
        }
    }
    bail!("too many unrelated messages")
}

async fn download(
    s: &mut TcpStream,
    remote_id: u8,
    size: usize,
    mut progress: impl FnMut(usize, usize),
) -> Result<Vec<u8>> {
    let mut data = vec![0; size];
    let count = size.div_ceil(BLOCK);
    let mut seen = vec![false; count];
    let mut received = 0;
    let mut next = 0;
    progress(0, size);
    for completed in 0..count {
        while next < count.min(completed + PIPELINE) {
            let request = format!("d8:msg_typei0e5:piecei{next}ee");
            send(s, remote_id, request.as_bytes()).await?;
            next += 1;
        }
        let packet = timeout(Duration::from_secs(8), read_extended(s, OUR_METADATA_ID)).await??;
        let (header, block) = bencode::prefix(&packet[2..])?;
        ensure!(number(&header, b"msg_type")? == 1, "metadata rejected");
        ensure!(
            number(&header, b"total_size")? == size,
            "metadata size changed"
        );
        let index = number(&header, b"piece")?;
        ensure!(index < next && !seen[index], "unexpected metadata block");
        let start = index * BLOCK;
        let end = (start + BLOCK).min(size);
        ensure!(block.len() == end - start, "wrong block length");
        data[start..end].copy_from_slice(block);
        seen[index] = true;
        received += block.len();
        progress(received, size);
    }
    Ok(data)
}
