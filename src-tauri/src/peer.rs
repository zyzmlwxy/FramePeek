//! Metadata-only TCP peer. There is deliberately no bitfield, interested,
//! piece request, upload or disk storage path in this protocol client.
use crate::bencode::{self, Value};
use sha1::{Digest, Sha1};
use std::{io, net::SocketAddrV4, sync::OnceLock, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{Semaphore, SemaphorePermit},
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
const MAX_REJECTIONS: usize = 8;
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
    BothSeeking,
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
            Self::BothSeeking => "对方也在请求目录，拒绝了本次请求",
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

// The same eight outstanding request slots cover both probes and
// pipelined downloads. Two silent probes must not starve a ready peer.
const REQUESTS: usize = 2 * PIPELINE;
const PROBES: usize = 2;

pub(crate) struct Budget {
    requests: Semaphore,
    probes: Semaphore,
    pub reconnect: OnceLock<usize>,
}

impl Budget {
    pub fn new() -> Self {
        Self {
            requests: Semaphore::new(REQUESTS),
            probes: Semaphore::new(PROBES),
            reconnect: OnceLock::new(),
        }
    }

    pub fn idle(&self) -> bool {
        self.requests.available_permits() == REQUESTS && self.probes.available_permits() == PROBES
    }
}

pub(crate) async fn fetch(
    route: crate::net::PeerRoute,
    addr: SocketAddrV4,
    hash: [u8; 20],
    peer_id: [u8; 20],
    budget: &Budget,
    mut progress: impl FnMut(usize, usize),
) -> Result<Vec<u8>> {
    let mut peer = Peer::open(route, addr, hash, peer_id, None).await?;
    let mut transfer = Transfer::new(budget);
    let result = peer.download(&mut transfer, PIPELINE, &mut progress).await;
    if let Err(reason) = result {
        // Only an interrupted, negotiated transfer is eligible. There is a
        // single reconnect budget across both routes and all candidates.
        if reason != Failure::ReceiveInterrupted || budget.reconnect.get().is_some() {
            return Err(reason);
        }
        let size = peer.size;
        drop(peer);
        tokio::time::sleep(Duration::from_millis(500)).await;
        budget
            .reconnect
            .set(transfer.completed)
            .map_err(|_| reason)?;
        let mut resumed = Peer::open(route, addr, hash, peer_id, size).await?;
        resumed.download(&mut transfer, 1, &mut progress).await?;
    }
    if Sha1::digest(&transfer.data)[..] != hash {
        return Err(Failure::HashMismatch);
    }
    Ok(transfer.data)
}

// Only fully validated blocks survive a reconnect. The partially read frame,
// negotiated extension ID and pending requests belong to the old socket.
struct Transfer<'a> {
    budget: &'a Budget,
    reservation: Option<SemaphorePermit<'a>>,
    data: Vec<u8>,
    seen: Vec<bool>,
    received: usize,
    completed: usize,
}

impl<'a> Transfer<'a> {
    fn new(budget: &'a Budget) -> Self {
        Self {
            budget,
            reservation: None,
            data: Vec::new(),
            seen: vec![false],
            received: 0,
            completed: 0,
        }
    }

    async fn reserve(&mut self, size: usize) -> Result<()> {
        if self.reservation.is_none() {
            let permit = self
                .budget
                .requests
                .acquire_many(PIPELINE as u32)
                .await
                .map_err(|_| Failure::ReceiveInterrupted)?;
            self.reservation = Some(permit);
            self.data.resize(size, 0);
            self.seen.resize(size.div_ceil(BLOCK), false);
        }
        Ok(())
    }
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
    rejections: usize,
}

impl Peer {
    async fn open(
        route: crate::net::PeerRoute,
        addr: SocketAddrV4,
        hash: [u8; 20],
        peer_id: [u8; 20],
        expected_size: Option<usize>,
    ) -> Result<Self> {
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
            size: expected_size,
            updates_left: 2,
            wire_budget: MAX_OVERHEAD + BLOCK,
            retry: Retry::Available,
            rejections: 0,
        };
        timeout_at(deadline, peer.handshake(&hash, &peer_id))
            .await
            .map_err(|_| Failure::HandshakeTimeout)??;
        Ok(peer)
    }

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

    async fn download(
        &mut self,
        transfer: &mut Transfer<'_>,
        window: usize,
        progress: &mut impl FnMut(usize, usize),
    ) -> Result<()> {
        let mut probe = None;
        if let Some(size) = self.size {
            transfer.reserve(size).await?;
        } else {
            let budget = transfer.budget;
            let admission = budget
                .probes
                .acquire()
                .await
                .map_err(|_| Failure::ReceiveInterrupted)?;
            let request = budget
                .requests
                .acquire()
                .await
                .map_err(|_| Failure::ReceiveInterrupted)?;
            probe = Some((admission, request));
        }
        let (mut next, mut outstanding) = (0, 0);
        progress(transfer.received, transfer.data.len());
        let mut last_progress = Instant::now();
        while transfer.completed < transfer.seen.len() {
            while next < transfer.seen.len() && outstanding < window {
                if !transfer.seen[next] {
                    self.request(next).await?;
                    outstanding += 1;
                }
                next += 1;
            }
            // A peer gets one extra request, for the oldest outstanding
            // block only. Keep the same deadline across control messages.
            let retry = if self.retry == Retry::Available {
                let missing = transfer.seen[..next]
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
                .map_err(|_| match (transfer.completed, self.size) {
                    (0, None) => Failure::ProbeTimeout,
                    (0, Some(_)) => Failure::FirstBlockTimeout,
                    _ => Failure::TransferStalled,
                })??;
            let (header, block) =
                bencode::prefix(&packet[2..]).map_err(|_| Failure::InvalidData)?;
            let kind = header
                .get(b"msg_type")
                .and_then(Value::int)
                .ok_or(Failure::InvalidData)?;
            // BEP 9 reserves other message types for future extensions.
            // Skipping a frame never restarts the progress deadline.
            if kind > 2 {
                continue;
            }
            let index = header
                .get(b"piece")
                .and_then(Value::int)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(Failure::InvalidData)?;
            // Both sides may be looking for metadata. Requests from the peer
            // have their own block numbers, unrelated to our pending requests.
            if kind == 0 {
                if !block.is_empty()
                    || index >= MAX_SIZE.div_ceil(BLOCK)
                    || self.rejections >= MAX_REJECTIONS
                {
                    return Err(Failure::InvalidData);
                }
                self.rejections += 1;
                let reject = format!("d8:msg_typei2e5:piecei{index}ee");
                self.send(self.remote_id, reject.as_bytes())
                    .await
                    .map_err(|_| Failure::ReceiveInterrupted)?;
                continue;
            }
            if index >= next {
                return Err(Failure::InvalidData);
            }
            match kind {
                1 => {}
                2 if block.is_empty() && self.rejections > 0 => return Err(Failure::BothSeeking),
                2 if block.is_empty() => return Err(Failure::Rejected),
                _ => return Err(Failure::InvalidData),
            }
            let size = self.accept_size(header.get(b"total_size").ok_or(Failure::InvalidSize)?)?;
            let start = index * BLOCK;
            let end = (start + BLOCK).min(size);
            if block.len() != end - start {
                return Err(Failure::InvalidData);
            }
            if transfer.seen[index] {
                // One late copy is possible after a retry. Charge it to the
                // wire budget and never count it as fresh progress.
                if self.retry != Retry::Sent(index) || block != &transfer.data[start..end] {
                    return Err(Failure::InvalidData);
                }
                self.retry = Retry::DuplicateSeen;
                continue;
            }
            if transfer.data.is_empty() {
                // Release the single request before waiting for a full window.
                // Otherwise simultaneous promotions could deadlock.
                drop(probe.take());
                transfer.reserve(size).await?;
                progress(0, size);
            }
            transfer.data[start..end].copy_from_slice(block);
            self.wire_budget += block.len();
            transfer.seen[index] = true;
            transfer.received += block.len();
            transfer.completed += 1;
            outstanding -= 1;
            last_progress = Instant::now();
            progress(transfer.received, size);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
