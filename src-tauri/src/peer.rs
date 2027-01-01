//! Metadata-only TCP peer. There is deliberately no bitfield, interested,
//! piece request, upload or disk storage path in this protocol client.
use crate::bencode::{self, Value};
use sha1::{Digest, Sha1};
use std::{io, net::SocketAddrV4, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Semaphore,
    time::{timeout_at, Instant},
};

const PROTOCOL: &[u8] = b"\x13BitTorrent protocol";
const EXTENDED: u8 = 20;
const OUR_METADATA_ID: u8 = 1;
const BLOCK: usize = 16 * 1024;
const MAX_SIZE: usize = 8 * 1024 * 1024;
const PIPELINE: usize = 4;
const MAX_FRAME: usize = 128 * 1024;
const MAX_OVERHEAD: usize = 256 * 1024;
const RETRY_AFTER: Duration = Duration::from_secs(4);
const BLOCK_WAIT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Failure {
    ConnectTimeout,
    ConnectRefused,
    ConnectFailed,
    HandshakeTimeout,
    HandshakeInterrupted,
    InvalidHandshake,
    WrongTorrent,
    NoExtension,
    NoMetadata,
    InvalidSize,
    Rejected,
    ProbeTimeout,
    FirstBlockTimeout,
    TransferStalled,
    ReceiveInterrupted,
    InvalidData,
    HashMismatch,
}

impl Failure {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ConnectTimeout => "TCP 连接超时",
            Self::ConnectRefused => "TCP 连接被拒绝",
            Self::ConnectFailed => "TCP 连接失败",
            Self::HandshakeTimeout => "握手超时",
            Self::HandshakeInterrupted => "握手中断",
            Self::InvalidHandshake => "握手数据无效",
            Self::WrongTorrent => "握手资源标识不符",
            Self::NoExtension => "节点不支持扩展协议",
            Self::NoMetadata => "节点未提供元数据扩展",
            Self::InvalidSize => "元数据大小异常",
            Self::Rejected => "节点拒绝元数据请求",
            Self::ProbeTimeout => "大小未知，等待首块超时",
            Self::FirstBlockTimeout => "大小已知，等待首块超时",
            Self::TransferStalled => "已收到部分元数据，后续块超时",
            Self::ReceiveInterrupted => "接收元数据中断",
            Self::InvalidData => "元数据响应无效",
            Self::HashMismatch => "元数据哈希校验失败",
        }
    }
}

type Result<T> = std::result::Result<T, Failure>;

pub(crate) async fn fetch(
    route: crate::net::PeerRoute,
    addr: SocketAddrV4,
    hash: [u8; 20],
    peer_id: [u8; 20],
    slots: &Semaphore,
    progress: impl FnMut(usize, usize),
) -> Result<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_secs(9);
    let socket = timeout_at(deadline, route.connect(addr))
        .await
        .map_err(|_| Failure::ConnectTimeout)?
        .map_err(
            |err| match err.downcast_ref::<io::Error>().map(io::Error::kind) {
                Some(io::ErrorKind::ConnectionRefused) => Failure::ConnectRefused,
                Some(io::ErrorKind::TimedOut) => Failure::ConnectTimeout,
                _ => Failure::ConnectFailed,
            },
        )?;
    socket
        .set_nodelay(true)
        .map_err(|_| Failure::ConnectFailed)?;
    let mut peer = Peer {
        socket,
        remote_id: 0,
        size: None,
        updates_left: 2,
        wire_budget: MAX_OVERHEAD + BLOCK,
        retry: Retry::Available,
    };
    timeout_at(deadline, peer.handshake(&hash, &peer_id))
        .await
        .map_err(|_| Failure::HandshakeTimeout)??;
    // Even a single size probe counts as an active metadata transfer.
    let _permit = slots
        .acquire()
        .await
        .map_err(|_| Failure::ReceiveInterrupted)?;
    let data = peer.download(progress).await?;
    if Sha1::digest(&data)[..] != hash {
        return Err(Failure::HashMismatch);
    }
    Ok(data)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Retry {
    Available,
    Sent(usize),
    DuplicateSeen,
}

struct Peer {
    socket: TcpStream,
    remote_id: u8,
    size: Option<usize>,
    updates_left: u8,
    wire_budget: usize,
    retry: Retry,
}

impl Peer {
    async fn handshake(&mut self, hash: &[u8; 20], peer_id: &[u8; 20]) -> Result<()> {
        let mut greeting = [0u8; 68];
        greeting[..20].copy_from_slice(PROTOCOL);
        greeting[25] = 0x10; // BEP 10 extension protocol
        greeting[28..48].copy_from_slice(hash);
        greeting[48..].copy_from_slice(peer_id);
        self.socket
            .write_all(&greeting)
            .await
            .map_err(|_| Failure::HandshakeInterrupted)?;
        self.socket
            .read_exact(&mut greeting)
            .await
            .map_err(|_| Failure::HandshakeInterrupted)?;
        if &greeting[..20] != PROTOCOL {
            return Err(Failure::InvalidHandshake);
        }
        if &greeting[28..48] != hash {
            return Err(Failure::WrongTorrent);
        }
        if greeting[25] & 0x10 == 0 {
            return Err(Failure::NoExtension);
        }
        self.send(0, b"d1:md11:ut_metadatai1eee")
            .await
            .map_err(|_| Failure::HandshakeInterrupted)?;
        let response = self.read_extended(0, None).await?;
        self.apply_handshake(&response[2..])
    }

    // BEP 10 updates are additive. A missing mapping keeps the previous ID,
    // whereas an explicit zero disables ut_metadata immediately.
    fn apply_handshake(&mut self, bytes: &[u8]) -> Result<()> {
        let dict = bencode::parse(bytes).map_err(|_| Failure::InvalidHandshake)?;
        if !matches!(dict, Value::Dict(_)) {
            return Err(Failure::InvalidHandshake);
        }
        if let Some(mapping) = dict.get(b"m") {
            if !matches!(mapping, Value::Dict(_)) {
                return Err(Failure::InvalidHandshake);
            }
            if let Some(id) = mapping.get(b"ut_metadata") {
                self.remote_id = id
                    .int()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or(Failure::InvalidHandshake)?;
            }
        }
        if self.remote_id == 0 {
            return Err(Failure::NoMetadata);
        }
        if let Some(size) = dict.get(b"metadata_size") {
            self.accept_size(size)?;
        }
        Ok(())
    }

    fn accept_size(&mut self, field: &Value) -> Result<usize> {
        let size = field
            .int()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(Failure::InvalidSize)?;
        if !(1..=MAX_SIZE).contains(&size) || self.size.is_some_and(|known| known != size) {
            return Err(Failure::InvalidSize);
        }
        self.size = Some(size);
        Ok(size)
    }

    async fn send(&mut self, extension: u8, payload: &[u8]) -> io::Result<()> {
        let mut packet = Vec::with_capacity(payload.len() + 6);
        packet.extend_from_slice(&((payload.len() + 2) as u32).to_be_bytes());
        packet.extend_from_slice(&[EXTENDED, extension]);
        packet.extend_from_slice(payload);
        self.socket.write_all(&packet).await
    }

    async fn request(&mut self, index: usize) -> Result<()> {
        let request = format!("d8:msg_typei0e5:piecei{index}ee");
        self.send(self.remote_id, request.as_bytes())
            .await
            .map_err(|_| Failure::ReceiveInterrupted)
    }

    async fn read_extended(
        &mut self,
        extension: u8,
        retry: Option<(Instant, usize)>,
    ) -> Result<Vec<u8>> {
        let (interrupted, invalid) = if extension == 0 {
            (Failure::HandshakeInterrupted, Failure::InvalidHandshake)
        } else {
            (Failure::ReceiveInterrupted, Failure::InvalidData)
        };
        for _ in 0..32 {
            // Only time out the non-consuming peek. Cancelling a partial
            // read_u32/read_exact to resend would desynchronise the stream.
            if let (Retry::Available, Some((at, index))) = (self.retry, retry) {
                match timeout_at(at, self.socket.peek(&mut [0])).await {
                    Ok(Ok(0)) | Ok(Err(_)) => return Err(interrupted),
                    Ok(Ok(_)) => {}
                    Err(_) => {
                        self.request(index).await?;
                        self.retry = Retry::Sent(index);
                    }
                }
            }
            let len = self.socket.read_u32().await.map_err(|_| interrupted)? as usize;
            // Allow one outstanding block. Only valid metadata payload bytes
            // are exempt from the cumulative overhead budget across all reads.
            if len > MAX_FRAME {
                return Err(invalid);
            }
            self.wire_budget = self.wire_budget.checked_sub(len + 4).ok_or(invalid)?;
            if len == 0 {
                continue;
            }
            let mut frame = vec![0; len];
            self.socket
                .read_exact(&mut frame)
                .await
                .map_err(|_| interrupted)?;
            if frame[0] == 7 {
                return Err(invalid);
            }
            if frame.starts_with(&[EXTENDED, extension]) {
                return Ok(frame);
            }
            if frame.starts_with(&[EXTENDED, 0]) {
                self.updates_left = self
                    .updates_left
                    .checked_sub(1)
                    .ok_or(Failure::InvalidHandshake)?;
                self.apply_handshake(&frame[2..])?;
            }
        }
        Err(invalid)
    }

    async fn download(&mut self, mut progress: impl FnMut(usize, usize)) -> Result<Vec<u8>> {
        // If the extension was negotiated without metadata_size, request only
        // block zero until a valid BEP 9 data reply supplies total_size.
        let mut data = vec![0; self.size.unwrap_or(0)];
        let mut seen = vec![false; data.len().div_ceil(BLOCK).max(1)];
        let (mut received, mut completed, mut next) = (0, 0, 0);
        // A zero total means the peer has negotiated the extension, but
        // hasn't told us the size yet.
        progress(0, data.len());
        let mut last_progress = Instant::now();
        while completed < seen.len() {
            while next < seen.len().min(completed + PIPELINE) {
                self.request(next).await?;
                next += 1;
            }
            // A peer gets one extra request, for the oldest outstanding
            // block only. Keep the same deadline across control messages.
            let retry = if self.retry == Retry::Available {
                let missing = seen[..next]
                    .iter()
                    .position(|done| !done)
                    .ok_or(Failure::InvalidData)?;
                Some((last_progress + RETRY_AFTER, missing))
            } else {
                None
            };
            let deadline = retry.map_or(last_progress, |(at, _)| at) + BLOCK_WAIT;
            let packet = timeout_at(deadline, self.read_extended(OUR_METADATA_ID, retry))
                .await
                .map_err(|_| match (completed, self.size) {
                    (0, None) => Failure::ProbeTimeout,
                    (0, Some(_)) => Failure::FirstBlockTimeout,
                    _ => Failure::TransferStalled,
                })??;
            let (header, block) =
                bencode::prefix(&packet[2..]).map_err(|_| Failure::InvalidData)?;
            let index = header
                .get(b"piece")
                .and_then(Value::int)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(Failure::InvalidData)?;
            if index >= next {
                return Err(Failure::InvalidData);
            }
            match header.get(b"msg_type").and_then(Value::int) {
                Some(1) => {}
                Some(2) if block.is_empty() => return Err(Failure::Rejected),
                _ => return Err(Failure::InvalidData),
            }
            let size = self.accept_size(header.get(b"total_size").ok_or(Failure::InvalidSize)?)?;
            let start = index * BLOCK;
            let end = (start + BLOCK).min(size);
            if block.len() != end - start {
                return Err(Failure::InvalidData);
            }
            if seen[index] {
                // One late copy is possible after a retry. Charge it to the
                // wire budget and never count it as fresh progress.
                if self.retry != Retry::Sent(index) || block != &data[start..end] {
                    return Err(Failure::InvalidData);
                }
                self.retry = Retry::DuplicateSeen;
                continue;
            }
            if data.is_empty() {
                data.resize(size, 0);
                seen.resize(size.div_ceil(BLOCK), false);
                progress(0, size);
            }
            data[start..end].copy_from_slice(block);
            self.wire_budget += block.len();
            seen[index] = true;
            received += block.len();
            completed += 1;
            last_progress = Instant::now();
            progress(received, size);
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests;
