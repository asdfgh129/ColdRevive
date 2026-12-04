//! Minimal eD2k download/upload state machines (ADR-011 L2 spike).
//!
//! This is ONE stack serving both directions, as ADR-011 requires: `download()`
//! is capability ② (we fetch from eMule) and `serve()` is capability ④ (eMule
//! fetches from us). Both speak only standard eD2k packets -- P1 zero protocol
//! intrusion is unchanged.
//!
//! Extended eD2k capabilities wired into this crate: local credit accounting
//! and queue ranking, SX2 v1-v4 source exchange, AICH recovery and TCP
//! LoginServer search. Source-pinned codec/state modules for RSA secure
//! identification, TCP/UDP obfuscation, low-ID callback, server source
//! discovery, server.met/UDP search, >4 GiB I64 packets and the full eMule
//! upload queue also exist in sibling modules; they are NOT yet integrated
//! into this state machine. Credit here remains local-only, source records are
//! peer-claimed candidates, and server search results are not verified
//! downloadable sources.
//! `OP_COMPRESSEDPART` is supported on both sides (stock aMule uploaders).
//! Downloading from a bare `ed2k://` link is supported via [`RemoteFile`]: the
//! fileID is taken from the link, never invented, and final bytes must still
//! satisfy `ed2k_hash(link.fileID)`.

#![allow(dead_code)]

use std::collections::{HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::aich::{self, AichHashSet};
use crate::callback as cb;
use crate::credit::CreditLedger;
use crate::emule_queue::{self as qmod, EmuleUploadQueue};
use crate::kad::{ed2k_hash, ed2k_part_hashes, ED2K_PART_SIZE};
use crate::obfuscation as obf;
use crate::secure_ident as si;
use crate::shared_browse as sb;
use crate::source_exchange::{self as sx, SourceRecord};
use crate::wire::{self as w, Hash16, Hello};

// ------------------------------------------------------------- shared file --

#[derive(Clone)]
pub struct SharedFile {
    pub name: String,
    pub data: Arc<Vec<u8>>,
}

impl SharedFile {
    pub fn new(name: impl Into<String>, data: Vec<u8>) -> Self {
        SharedFile { name: name.into(), data: Arc::new(data) }
    }
    pub fn hash(&self) -> Hash16 {
        ed2k_hash(&self.data)
    }
    /// aMule's `m_iED2KPartHashCount`: includes the empty part hash when the
    /// file size is an exact multiple of PARTSIZE (Red rule, v2.4.31).
    pub fn part_hashes(&self) -> Vec<Hash16> {
        ed2k_part_hashes(&self.data)
    }
    pub fn needs_hashset(&self) -> bool {
        self.data.len() >= ED2K_PART_SIZE
    }
    pub fn link(&self) -> String {
        format!("ed2k://|file|{}|{}|{}|/", self.name, self.data.len(), crate::sha1::hex(&self.hash()))
    }
    pub fn blocks(&self) -> Vec<(u32, u32)> {
        blocks_for_len(self.data.len())
    }
}

/// 固定的 eD2k 请求块切分。下载端与 `RemoteFile` 共用，避免两套粒度漂移。
fn blocks_for_len(len: usize) -> Vec<(u32, u32)> {
    let len = len as u32;
    let mut out = Vec::new();
    let mut start = 0u32;
    while start < len {
        let end = (start + w::BLOCKSIZE).min(len);
        out.push((start, end));
        start = end;
    }
    out
}

/// 一条下载任务的输入。本地有参考文件时由 [`SharedFile`] 实现；只有
/// `ed2k://` 链接时用 [`RemoteFile`]，hash 从链接读取且必须被最终字节验证。
pub trait DownloadTarget {
    fn name(&self) -> &str;
    fn size(&self) -> usize;
    fn hash(&self) -> Hash16;
    /// 已 pin 的分块 hash（本地参考文件可算；裸链接只能从对端 hashset 读取）。
    fn expected_part_hashes(&self) -> Option<Vec<Hash16>>;
    fn blocks(&self) -> Vec<(u32, u32)> {
        blocks_for_len(self.size())
    }
    /// 有本地参考文件时用于逐字节对账；盲下载返回 `None`。
    fn reference_data(&self) -> Option<&[u8]>;
}

impl DownloadTarget for SharedFile {
    fn name(&self) -> &str { &self.name }
    fn size(&self) -> usize { self.data.len() }
    fn hash(&self) -> Hash16 { SharedFile::hash(self) }
    fn expected_part_hashes(&self) -> Option<Vec<Hash16>> { Some(self.part_hashes()) }
    fn blocks(&self) -> Vec<(u32, u32)> { SharedFile::blocks(self) }
    fn reference_data(&self) -> Option<&[u8]> { Some(&self.data) }
}

/// 从标准 `ed2k://|file|name|size|hash|/` 链接构造的下载目标，不需要本地副本。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFile {
    pub name: String,
    pub size: usize,
    pub file_id: Hash16,
}

impl RemoteFile {
    pub fn new(name: impl Into<String>, size: usize, file_id: Hash16) -> Self {
        RemoteFile { name: name.into(), size, file_id }
    }
    pub fn link(&self) -> String {
        format!("ed2k://|file|{}|{}|{}|/",
                percent_encode_name(&self.name), self.size, crate::sha1::hex(&self.file_id))
    }
}

impl DownloadTarget for RemoteFile {
    fn name(&self) -> &str { &self.name }
    fn size(&self) -> usize { self.size }
    fn hash(&self) -> Hash16 { self.file_id }
    fn expected_part_hashes(&self) -> Option<Vec<Hash16>> { None }
    fn reference_data(&self) -> Option<&[u8]> { None }
}

/// eD2k 文件名的最小百分号解码：未转义的 `|` 是字段分隔符，必须拒绝；
/// `%XX` 解码成 UTF-8，其他字节原样保留。
fn percent_decode_name(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.contains('|') || raw.contains('/') {
        return Err("ed2k 链接文件名非法（空或含未转义的 | /）".into());
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes.get(i + 1).and_then(|b| (*b as char).to_digit(16))
                .ok_or_else(|| format!("ed2k 链接文件名 % 转义非法: {}", &raw[i..]))?;
            let lo = bytes.get(i + 2).and_then(|b| (*b as char).to_digit(16))
                .ok_or_else(|| format!("ed2k 链接文件名 % 转义非法: {}", &raw[i..]))?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|e| format!("ed2k 链接文件名不是 UTF-8: {e}"))
}

fn percent_encode_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-' | b'~' => out.push(*b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// 解析 `ed2k://|file|...`。额外段（如 `h=` AICH root、`sources,...`）合法但
/// 本栈不消费：它们不会冒充已实现的 AICH/源交换能力。
pub fn parse_ed2k_file_link(link: &str) -> Result<RemoteFile, String> {
    let rest = link.strip_prefix("ed2k://|file|")
        .ok_or("只支持 ed2k://|file| 文件链接")?;
    let fields: Vec<&str> = rest.split('|').collect();
    if fields.len() < 4 {
        return Err("ed2k 链接缺 name/size/fileID 字段".into());
    }
    let name = percent_decode_name(fields[0])?;
    let size: usize = fields[1].parse().map_err(|_| format!("ed2k 链接 size 非法: {}", fields[1]))?;
    if size == 0 {
        return Err("ed2k 链接 size 不能为 0".into());
    }
    let file_id = cr_hash_unhex16(fields[2])
        .ok_or_else(|| format!("ed2k 链接 fileID 非法: {}", fields[2]))?;
    Ok(RemoteFile::new(name, size, file_id))
}

fn cr_hash_unhex16(s: &str) -> Option<Hash16> {
    if s.len() != 32 { return None; }
    let b = s.as_bytes();
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = (b[2 * i] as char).to_digit(16)?;
        let lo = (b[2 * i + 1] as char).to_digit(16)?;
        *slot = ((hi << 4) | lo) as u8;
    }
    Some(out)
}

// ------------------------------------------------------------ upload queue --

/// Upload queue. `acquire` keeps the old FIFO/rank API; `acquire_with_credit`
/// additionally sorts by eMule 0.60d `wait_secs × score_ratio`.
#[derive(Clone, Copy, Debug)]
struct WaitingPeer {
    id: u64,
    user_hash: Hash16,
    since: Instant,
}

pub struct UploadQueue {
    pub max_slots: usize,
    active: HashSet<u64>,
    waiting: Vec<WaitingPeer>,
    next_id: u64,
}

impl UploadQueue {
    pub fn new(max_slots: usize) -> Self {
        UploadQueue { max_slots, active: HashSet::new(), waiting: Vec::new(), next_id: 1 }
    }
    pub fn new_peer(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// 旧 FIFO 口径：没有 userhash/账本时 ratio=1，与 credit 未启用等价。
    pub fn acquire(&mut self, id: u64) -> Option<u16> {
        self.acquire_with_credit(id, &[0u8; 16], None)
    }

    /// eMule 0.60d `GetScore` 的最小口径：等待秒数 × credit ratio（文件优先级按 normal）。
    /// ratio 只影响排队顺序，不给任何 peer 免排队/插队特权。
    pub fn acquire_with_credit(
        &mut self,
        id: u64,
        user_hash: &Hash16,
        credits: Option<&CreditLedger>,
    ) -> Option<u16> {
        if self.active.len() < self.max_slots && !self.active.contains(&id) {
            self.active.insert(id);
            self.waiting.retain(|p| p.id != id);
            return None;
        }
        if let Some(pos) = self.waiting.iter().position(|p| p.id == id) {
            self.waiting[pos].user_hash = *user_hash;
            self.waiting[pos].since = self.waiting[pos].since.min(Instant::now());
        } else {
            self.waiting.push(WaitingPeer { id, user_hash: *user_hash, since: Instant::now() });
        }
        let now = Instant::now();
        let score = |p: &WaitingPeer| -> (f32, Instant) {
            let waited = now.saturating_duration_since(p.since).as_secs_f32().max(1e-6);
            let ratio = credits.map(|c| c.wait_score(&p.user_hash, waited) / waited)
                .unwrap_or(1.0);
            (waited * ratio, p.since)
        };
        // 高分在前；同分按更早进入队列者优先。
        self.waiting.sort_by(|a, b| {
            score(b).0.total_cmp(&score(a).0).then_with(|| score(a).1.cmp(&score(b).1))
        });
        let pos = self.waiting.iter().position(|p| p.id == id).unwrap_or(0);
        Some((pos + 1) as u16)
    }

    pub fn release(&mut self, id: u64) {
        self.active.remove(&id);
    }
    pub fn queued(&self) -> usize {
        self.waiting.len()
    }
}

/// P0-03: a connection-level view of a low-ID callback event.
///
/// This is deliberately a *hint*, not a claim that `TryToConnect()` succeeded:
/// eMule still checks the transfer state, file hash, buddy verification and
/// connect options before it opens a socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallbackConnectionHint {
    /// Which eMule callback branch produced this hint.
    pub kind: &'static str,
    /// Peer TCP address carried by the frame. `None` for `0x95`, where the
    /// peer IP must be supplied by the UDP socket that received the request.
    pub ip: Option<[u8; 4]>,
    pub port: u16,
    /// Requested file, when the callback frame names one.
    pub file_hash: Option<Hash16>,
    /// Peer userhash / client ID hash, for `0x95` where no file is named.
    pub identity: Option<Hash16>,
}

/// Runtime adapter that turns callback wire frames into connection hints.
///
/// [`cb::CallbackSession`] owns the wire decode/state transition; this wrapper
/// adds the stack-level decision surface used by the CLI socket probes. It is
/// intentionally separate from [`serve`]/[`download`]: server `0x35/0x36` and
/// buddy `0x99/0x9A/0x94/0x95` arrive on different sockets and are driven by
/// the CLI probe paths, not by the upload/download loop.
#[derive(Debug, Clone)]
pub struct CallbackController {
    session: cb::CallbackSession,
    our_kad_id: Option<Hash16>,
}

impl CallbackController {
    pub fn new(low_id: u32) -> Self {
        Self { session: cb::CallbackSession::new(low_id), our_kad_id: None }
    }

    /// A `0x99` buddy callback is only actionable after the `check_hash` XOR
    /// check; callers that know their Kad ID should supply it here.
    pub fn with_kad_id(low_id: u32, our_kad_id: Hash16) -> Self {
        Self { session: cb::CallbackSession::new(low_id), our_kad_id: Some(our_kad_id) }
    }

    pub fn session(&self) -> &cb::CallbackSession {
        &self.session
    }

    pub fn state(&self) -> &cb::CallbackState {
        self.session.state()
    }

    pub fn events(&self) -> &[cb::CallbackEvent] {
        self.session.events()
    }

    /// `0x1C` payload; the caller adds the eD2k TCP frame header.
    pub fn request_payload(&mut self) -> Vec<u8> {
        self.session.request_payload()
    }

    /// Complete `0xE3 1C <len> <body>` frame for socket-level probes.
    pub fn request_frame(&mut self) -> Vec<u8> {
        let payload = self.request_payload();
        w::frame(w::PROT_EDONKEY, cb::OP_CALLBACKREQUEST, &payload)
    }

    /// Feed one already-framed eD2k packet into the callback state machine.
    /// Unrelated opcodes are recorded as `Ignored` rather than treated as
    /// callback success.
    pub fn observe(&mut self, packet: &w::Packet) -> Result<cb::CallbackEvent, String> {
        self.session
            .on_frame(packet.opcode, &packet.payload)
            .map_err(|e| e.to_string())
    }

    /// Translate the latest state into the connection attempt eMule would
    /// consider. `None` means there is no actionable callback yet.
    pub fn connection_hint(&self) -> Option<CallbackConnectionHint> {
        match self.state() {
            cb::CallbackState::ServerCallbackRequested(req) => {
                Some(CallbackConnectionHint {
                    kind: "server-callback",
                    ip: Some(req.ip),
                    port: req.port,
                    file_hash: None,
                    identity: None,
                })
            }
            cb::CallbackState::BuddyCallback(c) => {
                let verified = match self.our_kad_id {
                    Some(id) => cb::check_hash_matches_kad_id(&c.check_hash, &id),
                    None => false,
                };
                if !verified {
                    return Some(CallbackConnectionHint {
                        kind: "buddy-callback-check-hash-unverified",
                        ip: Some(c.ip),
                        port: c.tcp_port,
                        file_hash: Some(c.file_hash),
                        identity: None,
                    });
                }
                Some(CallbackConnectionHint {
                    kind: "kad-buddy-callback",
                    ip: Some(c.ip),
                    port: c.tcp_port,
                    file_hash: Some(c.file_hash),
                    identity: None,
                })
            }
            cb::CallbackState::BuddyReaskTcp(r) => Some(CallbackConnectionHint {
                kind: "buddy-reask-tcp",
                ip: Some(r.dest_ip),
                port: r.dest_port,
                file_hash: Some(r.file_hash),
                identity: None,
            }),
            cb::CallbackState::DirectCallback(d) => Some(CallbackConnectionHint {
                kind: "direct-callback-udp",
                ip: None,
                port: d.tcp_port,
                file_hash: None,
                identity: Some(d.userhash),
            }),
            cb::CallbackState::Idle
            | cb::CallbackState::LowIdRequestSent { .. }
            | cb::CallbackState::ServerCallbackFailed
            | cb::CallbackState::BuddyReaskUdp(_) => None,
        }
    }
}

// ------------------------------------------------------------------ link --

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub at_ms: u64,
    pub direction: &'static str,
    pub protocol: u8,
    pub opcode: u8,
    pub opcode_name: String,
    pub payload_len: usize,
}

pub struct Link {
    pub stream: TcpStream,
    pub log: Vec<LogEntry>,
    pending: Vec<u8>,
    /// P0-05: `Some` only after a completed obfuscated inbound handshake.
    /// Plaintext links keep `None` and preserve the audited byte path.
    cipher: Option<obf::TcpStreamCipher>,
}

/// `Read` adapter that decrypts bytes before the audited wire parser sees them.
/// Handshake bytes must already be consumed by `accept_server_handshake`; if
/// the cipher is not encrypting here we fail closed instead of returning a
/// misleading EOF.
struct CipherRead<'a> {
    stream: &'a mut TcpStream,
    cipher: &'a mut obf::TcpStreamCipher,
}

impl Read for CipherRead<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let n = self.stream.read(buf)?;
        if n == 0 {
            return Ok(0);
        }
        if !self.cipher.is_encrypting() {
            return Err(io::Error::new(io::ErrorKind::Other,
                                      "obfuscation handshake not complete"));
        }
        let out = self.cipher.push(&buf[..n]).map_err(|e| {
            io::Error::new(io::ErrorKind::Other, format!("obfuscation decrypt: {e:?}"))
        })?;
        if out.response.is_some() {
            return Err(io::Error::new(io::ErrorKind::Other,
                                      "unexpected handshake response during payload"));
        }
        let len = out.payload.len().min(buf.len());
        buf[..len].copy_from_slice(&out.payload[..len]);
        Ok(len)
    }
}

impl Link {
    pub fn new(stream: TcpStream) -> Self {
        Link { stream, log: Vec::new(), pending: Vec::new(), cipher: None }
    }

    /// P0-05: wrap a socket whose obfuscated server handshake is complete.
    pub fn new_obfuscated(stream: TcpStream, cipher: obf::TcpStreamCipher) -> Self {
        Link { stream, log: Vec::new(), pending: Vec::new(), cipher: Some(cipher) }
    }

    pub fn send(&mut self, protocol: u8, opcode: u8, payload: &[u8]) -> Result<(), String> {
        self.log.push(LogEntry {
            at_ms: 0,
            direction: "send",
            protocol,
            opcode,
            opcode_name: w::opcode_name(opcode).into(),
            payload_len: payload.len(),
        });
        let mut wire = w::frame(protocol, opcode, payload);
        if let Some(cipher) = self.cipher.as_mut() {
            cipher.prepare_send(&mut wire)
                .map_err(|e| format!("obfuscation encrypt: {e:?}"))?;
        }
        self.stream.write_all(&wire)
            .map_err(|e| format!("write eD2k frame (peer stopped reading?): {e}"))?;
        Ok(())
    }
    pub fn send_frame(&mut self, f: &[u8]) -> Result<(), String> {
        let p = w::parse_frame(f).map_err(|e| format!("internal frame: {e}"))?;
        self.send(p.protocol, p.opcode, &p.payload)
    }
    pub fn recv(&mut self) -> Result<w::Packet, String> {
        let p = if let Some(cipher) = self.cipher.as_mut() {
            let mut reader = CipherRead { stream: &mut self.stream, cipher };
            w::read_packet_pending(&mut reader, &mut self.pending)?
        } else {
            w::read_packet_pending(&mut self.stream, &mut self.pending)?
        };
        self.log.push(LogEntry {
            at_ms: 0,
            direction: "recv",
            protocol: p.protocol,
            opcode: p.opcode,
            opcode_name: w::opcode_name(p.opcode).into(),
            payload_len: p.payload.len(),
        });
        Ok(p)
    }
}

// --------------------------------------------------------------- download --

#[derive(Default, Debug)]
pub struct DownloadResult {
    pub peer_hello: Option<Hello>,
    pub peer_filename: Option<String>,
    /// 对端 0x51/0x52 分块 hashset 是否与本地已知/已收字节算出的 hashset 一致。
    pub hashset_verified: bool,
    /// 对端确实回过 HASHSETANSWER（盲下载时还没有本地参照，不能等同 verified）。
    pub peer_hashset_answered: bool,
    pub peer_hashset: Option<Vec<Hash16>>,
    /// 是否有本地参考文件可做逐字节对账；盲下载只看 ed2k_hash。
    pub reference_available: bool,
    pub queue_rank_seen: Option<u32>,
    pub bytes_received: usize,
    pub blocks_received: usize,
    pub hash_matches: bool,
    pub content_matches: bool,
    pub data: Vec<u8>,
    pub log: Vec<LogEntry>,
    pub error: Option<String>,
    pub completed: bool,
}

/// Standard eD2k download handshake and block transfer against any conforming
/// uploader. `expected` supplies the file hash (from the eD2k link / KAD
/// keyword entry) so every returned block and the final content can be checked.
/// 把一段已经解析/解压出来的字节落进缓冲区并推进请求窗口。
/// `OP_SENDINGPART(0x46)` 与 `OP_COMPRESSEDPART(0x40)` 共用这段判据，
/// 避免压缩帧只走一半逻辑（v2.4.116 公网实测踩到）。
fn land_part(
    link: &mut Link,
    hash: &Hash16,
    start: u32,
    end: u32,
    data: &[u8],
    buffer: &mut Vec<u8>,
    received: &mut Vec<(u32, u32)>,
    in_flight: &mut Vec<(u32, u32)>,
    pending: &mut Vec<(u32, u32)>,
    out: &mut DownloadResult,
    reference: Option<&[u8]>,
) -> Result<(), String> {
    let s = start as usize;
    let e = end as usize;
    if e > buffer.len() || e <= s || e - s != data.len() {
        return Err(format!("part range {start}..{end} invalid for {} bytes", buffer.len()));
    }
    buffer[s..e].copy_from_slice(data);
    out.bytes_received += data.len();
    out.blocks_received += 1;
    // aMule 会把一个 184320 的请求拆成多条 10240 字节回帧，必须按区间覆盖清 in_flight。
    merge_interval(received, start, end);
    let done = |r: &(u32, u32)| covered_by(received, r.0, r.1);
    in_flight.retain(|r| !done(r));
    pending.retain(|r| !done(r));
    if covered_by(received, 0, buffer.len() as u32) {
        out.hash_matches = ed2k_hash(buffer) == *hash;
        // 有本地参考时逐字节对账；盲下载没有参考字节，hash 一致就是内容一致。
        out.content_matches = match reference {
            Some(expected) => buffer.as_slice() == expected,
            None => out.hash_matches,
        };
        if let Some(peer_parts) = out.peer_hashset.as_ref() {
            out.hashset_verified = ed2k_part_hashes(buffer) == *peer_parts;
        }
        out.data = buffer.clone();
        link.send_frame(&w::end_of_download(hash))?;
        out.completed = out.hash_matches && out.content_matches;
        if !out.completed {
            return Err("downloaded bytes failed ed2k_hash / content check".into());
        }
    } else if in_flight.is_empty() {
        send_next_batch(link, pending, in_flight, hash)?;
    }
    Ok(())
}

pub fn download<T: DownloadTarget + ?Sized>(
    stream: TcpStream, target: &T, our_hello: &Hello, timeout: Duration,
) -> DownloadResult {
    download_with_credits(stream, target, our_hello, timeout, None)
}

/// 与 [`download`] 相同，但在完成后按 peer userhash 累计「我们下载到的字节」，
/// 供本地 credit 账本评分。未提供账本时行为与旧版完全一致。
pub fn download_with_credits<T: DownloadTarget + ?Sized>(
    stream: TcpStream,
    target: &T,
    our_hello: &Hello,
    timeout: Duration,
    credits: Option<Arc<Mutex<CreditLedger>>>,
) -> DownloadResult {
    let mut out = DownloadResult::default();
    out.reference_available = target.reference_data().is_some();
    let deadline = Instant::now() + timeout;
    // 读超时只用于轮询上传队列；半帧由 Link.pending 保留，不会再错位。
    // 5s 足够宽松，避免对真实 aMule 的慢速应答发重复 REQUESTPARTS。
    let mut link = match stream.set_read_timeout(Some(Duration::from_secs(5))) {
        Ok(()) => Link::new(stream),
        Err(e) => {
            out.error = Some(format!("set read timeout: {e}"));
            return out;
        }
    };

    let hash = target.hash();
    let expected_parts = target.expected_part_hashes();
    let reference = target.reference_data();
    let size = target.size();
    let mut buffer = vec![0u8; size];
    let mut pending = target.blocks();
    let mut in_flight: Vec<(u32, u32)> = Vec::new();
    // 已收到的字节区间（合并后）。真实客户端的回帧粒度与请求粒度不一致，
    // 只能用「请求区间是否已被已收区间完全覆盖」来判断进度。
    let mut received: Vec<(u32, u32)> = Vec::new();
    let mut handshake_done = false;
    let mut upload_accepted = false;
    let mut last_progress = Instant::now();

    let run = (|| -> Result<(), String> {
        link.send_frame(&w::hello_frame(our_hello))?;
        while Instant::now() < deadline && !out.completed {
            let packet = match link.recv() {
                Ok(p) => p,
                Err(e) => {
                    // Read timeouts are normal while waiting in an upload queue
                    // (rank can be held for minutes). The outer `deadline`
                    // bounds the spin; a clean peer close looks the same here,
                    // so report it as a timeout rather than inventing a cause.
                    if e.contains("read eD2k") && Instant::now() < deadline {
                        // 上传端可能只发送本批请求的一部分（aMule 的流水线会
                        // 边收边追加请求，真实 eMule 也会因磁盘 I/O 拆回应）。
                        // 静默等待会永远卡住已 in_flight 的区间；按批重发。
                        if !in_flight.is_empty() && last_progress.elapsed() >= Duration::from_secs(4) {
                            link.send_frame(&w::request_parts(&hash, &in_flight))?;
                            last_progress = Instant::now();
                        }
                        continue;
                    }
                    return Err(e);
                }
            };
            match packet.opcode {
                w::op::HELLOANSWER => {
                    let h = w::parse_hello(&packet.payload, false)?;
                    out.peer_hello = Some(h);
                    handshake_done = true;
                    link.send_frame(&w::file_request(&hash))?;
                }
                w::op::REQFILENAMEANSWER => {
                    let (h, name) = w::parse_file_name_answer(&packet.payload)?;
                    if h != hash {
                        return Err("REQFILENAMEANSWER carried a different fileID".into());
                    }
                    out.peer_filename = Some(name);
                    // 裸链接没有本地参考 hashset，但同样向对端索取：收齐字节后
                    // 用 ed2k_part_hashes 逐块对账，避免只信最后一条整文件 hash。
                    if size >= ED2K_PART_SIZE {
                        link.send_frame(&w::hashset_request(&hash))?;
                    } else {
                        link.send_frame(&w::start_upload_req(&hash))?;
                    }
                }
                w::op::HASHSETANSWER => {
                    let (h, got) = w::parse_hashset_answer(&packet.payload)?;
                    if h != hash {
                        return Err("HASHSETANSWER carried a different fileID".into());
                    }
                    if let Some(parts) = expected_parts.as_ref() {
                        if got != *parts {
                            return Err(format!(
                                "hashset mismatch: got {} parts, expected {} (exact-PARTSIZE Red rule)",
                                got.len(), parts.len()
                            ));
                        }
                        out.hashset_verified = true;
                    }
                    out.peer_hashset_answered = true;
                    out.peer_hashset = Some(got);
                    link.send_frame(&w::start_upload_req(&hash))?;
                }
                w::op::ACCEPTUPLOADREQ => {
                    upload_accepted = true;
                    send_next_batch(&mut link, &mut pending, &mut in_flight, &hash)?;
                }
                w::op::QUEUERANKING | w::op::QUEUERANK => {
                    let rank = if packet.payload.len() >= 4 {
                        u32::from_le_bytes([packet.payload[0], packet.payload[1], packet.payload[2], packet.payload[3]])
                    } else if packet.payload.len() >= 2 {
                        u16::from_le_bytes([packet.payload[0], packet.payload[1]]) as u32
                    } else {
                        0
                    };
                    out.queue_rank_seen = Some(rank);
                }
                w::op::SENDINGPART => {
                    let (h, start, end, data) = w::parse_sending_part(&packet.payload)?;
                    if h != hash {
                        return Err("SENDINGPART carried a different fileID".into());
                    }
                    last_progress = Instant::now();
                    land_part(&mut link, &hash, start, end, &data, &mut buffer,
                              &mut received, &mut in_flight, &mut pending, &mut out,
                              reference)?;
                }
                w::op::COMPRESSEDPART => {
                    // stock aMule / 我们的 `--compressed-parts` 上传端：
                    // hash(16) | start(u32 LE) | compressed_len(u32 LE) | zlib。
                    let p = &packet.payload;
                    if p.len() < 24 {
                        return Err("COMPRESSEDPART 太短".into());
                    }
                    let mut h = [0u8; 16];
                    h.copy_from_slice(&p[..16]);
                    if h != hash {
                        return Err("COMPRESSEDPART carried a different fileID".into());
                    }
                    let start = u32::from_le_bytes([p[16], p[17], p[18], p[19]]) as usize;
                    let clen = u32::from_le_bytes([p[20], p[21], p[22], p[23]]) as usize;
                    if start > buffer.len() || p.len() < 24 + clen {
                        return Err("COMPRESSEDPART 长度/起点非法".into());
                    }
                    let data = crate::inflate::inflate_zlib(
                        &p[24..24 + clen], buffer.len() - start,
                    )?;
                    last_progress = Instant::now();
                    land_part(&mut link, &hash, start as u32,
                              (start + data.len()) as u32, &data, &mut buffer,
                              &mut received, &mut in_flight, &mut pending, &mut out,
                              reference)?;
                }
                w::op::FILEREQANSNOFIL => return Err("peer does not have the file (OP_FILEREQANSNOFIL)".into()),
                w::op::CANCELTRANSFER => return Err("peer cancelled the transfer".into()),
                w::op::OUTOFPARTREQS => return Err("peer reported out-of-part-reqs".into()),
                _ => {
                    // Extended-protocol packets (EMULEINFO, comments, source
                    // exchange, ...) are legal from real clients. Our minimal
                    // stack can safely ignore ones it did not ask for.
                }
            }
        }
        if !out.completed {
            return Err(format!(
                "timeout: handshake={handshake_done} accepted={upload_accepted} pending={} in_flight={}",
                pending.len(), in_flight.len()
            ));
        }
        Ok(())
    })();

    if let Err(e) = run {
        out.error = Some(e);
    }
    if let (Some(hello), Some(ledger)) = (out.peer_hello.as_ref(), credits.as_ref()) {
        if out.bytes_received > 0 {
            if let Ok(mut ledger) = ledger.lock() {
                ledger.add_downloaded(hello.user_hash, out.bytes_received as u64);
            }
        }
    }
    out.log = link.log;
    out
}

/// Per-requested-range upload bookkeeping for one connection.
/// 单帧写入的上限。对端不读时不能无限阻塞：见 `serve` 里的说明。
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// 对端静默多久之后认为「上一批数据被困住了」，触发一次自愈重发。
/// 取 3 s：远小于 aMule 自己的 `DOWNLOADTIMEOUT`(100 s)，也大于 LAN 上一个
/// 180 KiB 块的传输时间，不会把正常的流水线停顿误判成丢包。
const IDLE_RESEND: Duration = Duration::from_secs(3);

/// Split one requested block into wire frames of `chunk` bytes. Real eMule/aMule
/// uploaders send 10 KiB frames even when the peer requested a whole 180 KiB
/// block, so a compliant client must accept that granularity.
fn chunk_range(start: u32, end: u32, chunk: u32) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut at = start;
    while at < end {
        let stop = (at + chunk).min(end);
        out.push((at, stop));
        at = stop;
    }
    out
}

/// Insert `[start,end)` and coalesce with neighbours so coverage checks stay O(n)
/// on a merged list instead of a growing pile of fragments.
fn merge_interval(list: &mut Vec<(u32, u32)>, start: u32, end: u32) {
    if end <= start {
        return;
    }
    list.push((start, end));
    list.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(list.len());
    for (s, e) in list.drain(..) {
        match merged.last_mut() {
            Some(last) if s <= last.1 => {
                if e > last.1 {
                    last.1 = e;
                }
            }
            _ => merged.push((s, e)),
        }
    }
    *list = merged;
}

/// True when `[start,end)` is fully inside one merged received interval.
fn covered_by(list: &[(u32, u32)], start: u32, end: u32) -> bool {
    if end <= start {
        return true;
    }
    list.iter().any(|&(s, e)| s <= start && end <= e)
}

fn send_next_batch(link: &mut Link, pending: &mut Vec<(u32, u32)>, in_flight: &mut Vec<(u32, u32)>, hash: &Hash16) -> Result<(), String> {
    if !in_flight.is_empty() || pending.is_empty() {
        return Ok(());
    }
    let take = pending.len().min(w::WIRE_BLOCKS);
    let batch: Vec<(u32, u32)> = pending[..take].to_vec();
    in_flight.extend_from_slice(&batch);
    link.send_frame(&w::request_parts(hash, &batch))
}

/// 客户端主动索取 SX2 源列表（0.60d `SendBlockRequests` 的 OP_REQUESTSOURCES2）。
#[derive(Default, Debug)]
pub struct SourceExchangeResult {
    pub peer_hello: bool,
    pub request_sent: bool,
    pub file_id: Option<Hash16>,
    pub version: Option<u8>,
    pub sources: Vec<SourceRecord>,
    pub error: Option<String>,
    pub log: Vec<LogEntry>,
}

pub fn request_sources(
    stream: TcpStream,
    file_id: &Hash16,
    our_hello: &Hello,
    timeout: Duration,
) -> SourceExchangeResult {
    let mut out = SourceExchangeResult::default();
    let deadline = Instant::now() + timeout;
    let mut link = match stream.set_read_timeout(Some(Duration::from_secs(5))) {
        Ok(()) => Link::new(stream),
        Err(e) => {
            out.error = Some(format!("set read timeout: {e}"));
            return out;
        }
    };
    let run = (|| -> Result<(), String> {
        link.send_frame(&w::hello_frame(our_hello))?;
        while Instant::now() < deadline {
            let packet = match link.recv() {
                Ok(p) => p,
                Err(e) if e.contains("read eD2k") && Instant::now() < deadline => continue,
                Err(e) => return Err(e),
            };
            if packet.opcode != w::op::HELLOANSWER { continue; }
            w::parse_hello(&packet.payload, false)?;
            out.peer_hello = true;
            break;
        }
        if !out.peer_hello {
            return Err("SX2 request timed out before HELLOANSWER".into());
        }
        let payload = sx::request_payload(file_id, sx::VERSION, 0);
        link.send(w::PROT_EMULE, w::op::REQUESTSOURCES2, &payload)?;
        out.request_sent = true;
        while Instant::now() < deadline {
            let packet = match link.recv() {
                Ok(p) => p,
                Err(e) if e.contains("read eD2k") && Instant::now() < deadline => continue,
                Err(e) => return Err(e),
            };
            if packet.opcode != w::op::ANSWERSOURCES2 { continue; }
            let answer = sx::parse_answer(&packet.payload)?;
            if answer.file_id != *file_id {
                return Err("SX2 answer carried a different fileID".into());
            }
            out.file_id = Some(answer.file_id);
            out.version = Some(answer.version);
            out.sources = answer.sources;
            return Ok(());
        }
        Err("SX2 request timed out before 0x84 answer".into())
    })();
    if let Err(e) = run {
        out.error = Some(e);
    }
    out.log = link.log;
    out
}

/// 客户端主动索取并校验一个 part 的 AICH 恢复数据（0.60d `SendAICHRequest`）。
#[derive(Default, Debug)]
pub struct AichRecoveryResult {
    pub peer_hello: bool,
    pub request_sent: bool,
    pub answered: bool,
    pub verification: Option<aich::AichVerification>,
    pub error: Option<String>,
    pub log: Vec<LogEntry>,
}

/// 对已选文件的一个 part 发 `OP_AICHREQUEST(0x9B)`，用 0x9C 应答恢复数据
/// 校验 `master hash` 与逐块 SHA-1。`part_data` 必须是该 part 的完整字节。
pub fn request_aich_recovery(
    stream: TcpStream,
    file_id: &Hash16,
    file_size: u64,
    part: u32,
    master: &[u8; aich::HASH_SIZE],
    part_data: &[u8],
    our_hello: &Hello,
    timeout: Duration,
) -> AichRecoveryResult {
    let mut out = AichRecoveryResult::default();
    let deadline = Instant::now() + timeout;
    let mut link = match stream.set_read_timeout(Some(Duration::from_secs(5))) {
        Ok(()) => Link::new(stream),
        Err(e) => {
            out.error = Some(format!("set read timeout: {e}"));
            return out;
        }
    };
    let run = (|| -> Result<(), String> {
        link.send_frame(&w::hello_frame(our_hello))?;
        while Instant::now() < deadline {
            let packet = match link.recv() {
                Ok(p) => p,
                Err(e) if e.contains("read eD2k") && Instant::now() < deadline => continue,
                Err(e) => return Err(e),
            };
            if packet.opcode != w::op::HELLOANSWER {
                continue;
            }
            w::parse_hello(&packet.payload, false)?;
            out.peer_hello = true;
            break;
        }
        if !out.peer_hello {
            return Err("AICH request timed out before HELLOANSWER".into());
        }
        if part > u16::MAX as u32 {
            return Err("AICH part number does not fit u16".into());
        }
        let payload = aich::aich_request_payload(file_id, part as u16, master);
        link.send(w::PROT_EMULE, w::op::AICHREQUEST, &payload)?;
        out.request_sent = true;
        while Instant::now() < deadline {
            let packet = match link.recv() {
                Ok(p) => p,
                Err(e) if e.contains("read eD2k") && Instant::now() < deadline => continue,
                Err(e) => return Err(e),
            };
            if packet.opcode != w::op::AICHANSWER {
                continue;
            }
            let answer = aich::parse_aich_answer(&packet.payload)?;
            if answer.file_id != *file_id {
                return Err("AICH answer carried a different fileID".into());
            }
            if answer.part.is_none() {
                return Err("peer denied AICH request (16-byte fileID only)".into());
            }
            if answer.part != Some(part as u16) || answer.master != Some(*master) {
                return Err("AICH answer part/master mismatch".into());
            }
            out.answered = true;
            let set = AichHashSet::from_size(file_size);
            out.verification = Some(set.verify_part_recovery(part, part_data, &answer.recovery, master)?);
            return Ok(());
        }
        Err("AICH request timed out before 0x9C answer".into())
    })();
    if let Err(e) = run {
        out.error = Some(e);
    }
    out.log = link.log;
    out
}

// ----------------------------------------------------------------- upload --

#[derive(Default, Debug)]
pub struct UploadResult {
    pub peer_hello: Option<Hello>,
    pub blocks_sent: usize,
    pub bytes_sent: usize,
    /// 对端停手后触发的自愈重发次数（见 `serve` 的 idle watchdog）。
    /// 这些字节会计入 `bytes_sent`，所以「发送量 > 文件大小」不一定是 bug。
    pub idle_resends: usize,
    pub queue_granted: bool,
    pub queue_rank_sent: Option<u16>,
    /// 单个请求回合内实际送出的最大字节数（即窗口峰值）。这是「有界在途」的
    /// 可观测证据，不是对端已落地的字节数。
    pub max_in_flight_bytes: usize,
    /// 会话结束时仍排队、尚未送出的请求字节数。对端停请求时该值 > 0 是预期行为。
    pub deferred_bytes: usize,
    /// 收到的 0x9B AICH 恢复请求数（0.60d 线格式）。
    pub aich_requests: usize,
    /// 成功回送 0x9C 恢复数据的次数；拒绝请求不计入。
    pub aich_answers_sent: usize,
    /// 收到的 0x83 SX2 源请求 / 实际回送 0x84 的次数。
    pub sx2_requests: usize,
    pub sx2_answers_sent: usize,
    /// P0-04: last `m_SecureIdentState` reached by the production serve path.
    pub secure_ident_state: Option<String>,
    /// P0-04: whether a received `0x86` signature verified.
    pub secure_ident_verified: Option<bool>,
    /// P0-04: peer public-key length stored during identification.
    pub secure_ident_peer_key_len: Option<u8>,
    /// P0-07: production serve used full EmuleUploadQueue ranking.
    pub emule_queue_used: bool,
    /// P1-01: `0x4A`/`0x5D`/`0x5E` requests seen by the production serve path.
    pub browse_requests: usize,
    /// P0-05: whether the production serve path completed an obfuscated inbound handshake.
    pub obfuscation_handshake_complete: bool,
    /// P1-01: answers actually written for each browse opcode.
    pub browse_files_answers: usize,
    pub browse_dirs_answers: usize,
    pub browse_dir_files_answers: usize,
    pub browse_denied_answers: usize,
    pub log: Vec<LogEntry>,
    pub error: Option<String>,
}

/// Runtime secure-identification identity for the upload side.
/// The private key is normally loaded from eMule-compatible `cryptkey.dat`.
#[derive(Clone, Debug)]
pub struct SecureIdentConfig {
    pub key: Arc<si::RsaKeyPair>,
    /// `theApp.serverconnect->GetClientID()`.
    pub local_client_id: u32,
    /// `theApp.serverconnect->IsLowID()`.
    pub local_is_low_id: bool,
    /// `theApp.serverconnect->GetLocalIP()`.
    pub local_ip: u32,
}

impl SecureIdentConfig {
    pub fn new(key: si::RsaKeyPair, local_client_id: u32, local_is_low_id: bool, local_ip: u32) -> Self {
        Self {
            key: Arc::new(key),
            local_client_id,
            local_is_low_id,
            local_ip,
        }
    }
}

/// Upload pacing controls for [`serve_with_config`].
///
/// eD2k 没有块级 ACK：对端唯一的「我还在消费」信号就是它继续发
/// `OP_REQUESTPARTS`。因此窗口按**请求回合**计，而不是按帧 ACK 计。
#[derive(Clone, Debug)]
pub struct ServeConfig {
    /// 单个请求回合允许送出的最大 payload 字节数（滑窗上界）。
    /// `None` = 关闭上限（旧行为，仅用于兼容对比）。
    ///
    /// 默认 `3 * BLOCKSIZE`：经典 `OP_REQUESTPARTS` 最多带 3 个 184320 字节的块，
    /// 所以默认值不改变合规回环客户端的字节数，但对「只请求一次就停读」的对端
    /// 给出硬上界，后续字节留在 `deferred_bytes` 里直到新请求到来。
    pub max_in_flight_bytes: Option<usize>,

    /// Opt-in：针对 W25-daemon 观察到的 aMule 2.3.3「收几块后停止读自己 socket」
    /// 的**假说**，不是已验证的修复。开启后：
    ///   ① 每个请求回合最多送一个块（`BLOCKSIZE`），把发送节奏绑在对端的
    ///      `SendBlockRequests`（每完成一块才补一块并重发请求）上；
    ///   ② 3 s idle-resend watchdog 不再主动灌字节——对端不请求时不往它已经
    ///      停滞的内核 Recv-Q 里再塞重传帧。
    /// 默认 `false`：默认路径保留已修好的 watchdog 与写超时，不把未验证的假说
    /// 当成默认行为。真实 aMule 是否有效必须由外部 e2e 判定，本 crate 不宣称。
    pub request_gated_pacing: bool,

    /// Opt-in：用 stock aMule 同构的 `OP_COMPRESSEDPART(0x40)/PROT_EMULE(0xC5)`
    /// 每块一帧回送，而不是 `OP_SENDINGPART(0x46)/0xE3` 10 KiB 分片。
    /// 2026-11-24 反向 A/B 实测同一下载端能完整消费 stock 上传端、却停在我们
    /// 的 0x46 分片上；该开关用于同一 A/B 验证帧形态是否是根因。
    /// 使用 std-only 的 stored-DEFLATE zlib 流，不宣称压缩率。
    pub compressed_parts: bool,

    /// 客户端间 SX2 应答可分享的高 ID 源；空列表时对 0x83 不回源记录。
    /// 这些候选必须来自已验证的连接，不把 KAD 源字典的未验证候选混进来。
    pub source_records: Vec<SourceRecord>,
    /// 应答的 SX 版本，上限 4（eMule 0.60d `SOURCEEXCHANGE2_VERSION`）。
    pub source_exchange_version: u8,
    /// credit 账本：拿到 peer userhash 后用于排队评分；会话结束时累计实际上行字节。
    /// None = 旧 FIFO 行为。
    pub credit_ledger: Option<Arc<Mutex<CreditLedger>>>,
    /// P0-04：真实 `cryptkey.dat` 身份。设置后生产 serve 路径会应答
    /// `0x87/0x85/0x86`，让真 eMule 按 userhash 持久化 credit。
    pub secure_ident: Option<SecureIdentConfig>,
    /// P0-07：设置后生产 serve 的 STARTUPLOADREQ 由完整
    /// `EmuleUploadQueue` 评分/排序，而不是简化 FIFO/rank。
    pub emule_queue: Option<EmuleUploadQueue>,
    /// P1-01：设置后生产 serve 应答 `0x4A/0x5D/0x5E`。`None` 与
    /// `ShareVisibility::Nobody` 都按 209 eMule 默认 `SeeShare=2` 的线格式拒绝。
    pub shared_browse: Option<sb::SharedBrowseConfig>,
    /// P0-05：设置为 `true` 时，`serve_with_config` 在读取任何 eD2k 帧之前
    /// 必须先完成 client→server 混淆握手；握手失败的连接不进入下载状态机。
    /// 默认 `false` 保持明文路径逐字节不变。
    pub require_obfuscation: bool,
}

impl Default for ServeConfig {
    fn default() -> Self {
        ServeConfig {
            max_in_flight_bytes: Some(3 * w::BLOCKSIZE as usize),
            request_gated_pacing: false,
            compressed_parts: false,
            source_records: Vec::new(),
            source_exchange_version: sx::VERSION,
            credit_ledger: None,
            secure_ident: None,
            emule_queue: None,
            shared_browse: None,
            require_obfuscation: false,
        }
    }
}

/// One requested range that has not been fully handed to the wire yet.
/// `next` is the exclusive byte offset within the file; a range may be
/// partially drained when the per-turn budget runs out, so partial progress
/// is preserved instead of being dropped or double-counted.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingSend {
    start: u32,
    end: u32,
    next: u32,
    first_req: u64,
    last_req: u64,
}

/// `Link::recv` flattens `io::Error` into a string, so error-kind matching has
/// to be textual. Windows renders `WouldBlock` as "A non-blocking socket
/// operation could not be completed immediately", which the original three
/// patterns missed -- there a 1 s poll timeout was read as "peer closed" and
/// `serve` returned immediately, so the idle watchdog never ran on Windows.
/// Keep the peer-close branch strict: only known timeout wordings match.
fn is_read_timeout(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("timed out")
        || e.contains("timedout")
        || e.contains("wouldblock")
        || e.contains("would block")
        || e.contains("resource temporarily unavailable")
        || e.contains("non-blocking socket operation")
        || e.contains("os error 10035")
        || e.contains("os error 10060")
}

/// Max bytes we may emit in one request turn.
fn turn_budget(config: &ServeConfig) -> usize {
    let base = config.max_in_flight_bytes.unwrap_or(usize::MAX);
    if config.request_gated_pacing {
        base.min(w::BLOCKSIZE as usize)
    } else {
        base
    }
}

/// Queue a requested range for sending. Returns true when a new entry was
/// added; a re-request only refreshes `last_req` so the caller can decide
/// whether to rewind it for a resend.
fn queue_range(pending: &mut VecDeque<PendingSend>, start: u32, end: u32, seq: u64) -> bool {
    if end <= start {
        return false;
    }
    if let Some(p) = pending.iter_mut().find(|p| p.start == start && p.end == end) {
        p.last_req = seq;
        return false;
    }
    pending.push_back(PendingSend { start, end, next: start, first_req: seq, last_req: seq });
    true
}

/// Rewind an already queued range to its start so it can be re-sent.
fn rewind_range(pending: &mut VecDeque<PendingSend>, start: u32, end: u32) {
    if let Some(p) = pending.iter_mut().find(|p| p.start == start && p.end == end) {
        p.next = start;
    }
}

/// Split queued ranges into wire frames under `budget`, keeping the existing
/// `UPLOAD_CHUNK` granularity. A partially consumed range is pushed back at
/// the front with `next` advanced; no byte is lost and none is sent twice in
/// the same turn.
fn plan_sends(pending: &mut VecDeque<PendingSend>, budget: usize, chunk: u32) -> (Vec<(u32, u32)>, usize) {
    let mut frames = Vec::new();
    let mut used = 0usize;
    while used < budget {
        let Some(mut p) = pending.pop_front() else { break };
        if p.next >= p.end {
            continue; // already fully drained
        }
        while p.next < p.end {
            let want = (p.next + chunk).min(p.end) - p.next;
            if want as usize > budget - used {
                break;
            }
            frames.push((p.next, p.next + want));
            p.next += want;
            used += want as usize;
        }
        if p.next < p.end {
            pending.push_front(p);
            break; // budget exhausted mid-range
        }
    }
    (frames, used)
}

/// Emit planned frames through `link` and update the honest byte counters.
fn emit_planned(
    link: &mut Link,
    frames: &[(u32, u32)],
    hash: &Hash16,
    file: &SharedFile,
    out: &mut UploadResult,
    compressed: bool,
) -> Result<usize, String> {
    let mut bytes = 0usize;
    for &(cs, ce) in frames {
        let (s, e) = (cs as usize, ce as usize);
        let frame = if compressed {
            // Stock aMule expects one complete compressed stream per requested
            // block, not 10 KiB fragments of a plain SENDINGPART stream.
            w::compressed_part(hash, cs, &file.data[s..e])
        } else {
            w::sending_part(hash, cs, ce, &file.data[s..e])
        };
        link.send_frame(&frame)?;
        out.blocks_sent += 1;
        // Honest counters: uncompressed payload bytes accepted by our stack.
        out.bytes_sent += e - s;
        bytes += e - s;
    }
    Ok(bytes)
}

/// Standard eD2k upload side. `files` is the whole (public, per ADR-011 D1)
/// shared directory; lookup is by real ed2k fileID. A slot is held for the
/// connection's lifetime and released on exit.
///
fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn send_ident_actions(
    link: &mut Link,
    session: &mut si::SecureIdentSession,
    credits: &mut si::ClientCredits,
    key: &si::RsaKeyPair,
    ctx: &si::ChallengeContext,
    actions: Vec<si::IdentAction>,
) -> Result<(), String> {
    for action in actions {
        match action {
            si::IdentAction::SendPublicKey => {
                let payload = session
                    .make_public_key_packet(key)
                    .map_err(|e| format!("secure ident public key: {e}"))?;
                link.send(w::PROT_EMULE, w::op::PUBLICKEY, &payload)?;
            }
            si::IdentAction::SendSignature => {
                let payload = session
                    .make_signature_packet(credits, key, ctx)
                    .map_err(|e| format!("secure ident signature: {e}"))?;
                link.send(w::PROT_EMULE, w::op::SIGNATURE, &payload)?;
            }
        }
    }
    Ok(())
}

/// P1-01: turn the locally served files into the `0x4B`/`0x60` entry layout
/// pinned from `SharedFileList.cpp::CreateOfferedFilePacket`.
fn browse_entries(files: &[SharedFile], cfg: &sb::SharedBrowseConfig) -> Vec<sb::SharedFileEntry> {
    files
        .iter()
        .filter_map(|f| {
            sb::local_file_entry(
                f.hash(),
                cfg.local_client_id,
                cfg.local_tcp_port,
                f.name.as_bytes(),
                f.data.len() as u64,
            )
            .ok()
        })
        .collect()
}

/// P1-01: directory answer order follows the 209 eMule 0.60d observation
/// (`incoming`, then `!Incomplete Files`). Real directories are deduplicated in
/// first-seen order; the pseudo directory is protocol-level, not a real path.
fn browse_directories(files: &[SharedFile]) -> Vec<Vec<u8>> {
    let mut dirs: Vec<Vec<u8>> = Vec::new();
    for f in files {
        let dir = sb::directory_of(f.name.as_bytes());
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs.push(sb::OP_INCOMPLETE_SHARED_FILES.as_bytes().to_vec());
    dirs
}

/// P1-01 answer builder used by the production serve loop. Every branch has a
/// wire-level counterpart in the 2026-12-03 eMule A/B evidence; `Nobody` files
/// is count 0 rather than `0x61`, matching `SeeShare=2`.
fn browse_answer(
    opcode: u8,
    payload: &[u8],
    files: &[SharedFile],
    cfg: Option<&sb::SharedBrowseConfig>,
) -> Result<(u8, Vec<u8>, bool), String> {
    let denied = cfg.map(|c| c.visibility == sb::ShareVisibility::Nobody).unwrap_or(true);
    if denied {
        return match opcode {
            sb::OP_ASKSHAREDFILES => Ok((
                sb::OP_ASKSHAREDFILESANSWER,
                sb::shared_files_answer(&[]).map_err(|e| format!("empty browse answer: {e}"))?,
                false,
            )),
            sb::OP_ASKSHAREDDIRS | sb::OP_ASKSHAREDFILESDIR => {
                Ok((sb::OP_ASKSHAREDDENIEDANS, sb::denied_answer(), true))
            }
            _ => Err(format!("unexpected browse opcode 0x{opcode:02x}")),
        };
    }
    let cfg = cfg.ok_or("shared browse config missing")?;
    match opcode {
        sb::OP_ASKSHAREDFILES => Ok((
            sb::OP_ASKSHAREDFILESANSWER,
            sb::shared_files_answer(&browse_entries(files, cfg))
                .map_err(|e| format!("browse files answer: {e}"))?,
            false,
        )),
        sb::OP_ASKSHAREDDIRS => Ok((
            sb::OP_ASKSHAREDDIRSANS,
            sb::shared_dirs_answer(&browse_directories(files))
                .map_err(|e| format!("browse dirs answer: {e}"))?,
            false,
        )),
        sb::OP_ASKSHAREDFILESDIR => {
            let raw_dir = sb::parse_ask_shared_files_dir(payload)
                .map_err(|e| format!("browse dir request: {e}"))?;
            let mut dir = raw_dir.clone();
            sb::remove_trailing_separator(&mut dir);
            let entries = if dir == sb::OP_INCOMPLETE_SHARED_FILES.as_bytes() {
                Vec::new()
            } else {
                browse_entries(files, cfg)
                    .into_iter()
                    .filter(|e| {
                        e.file_name()
                            .map(|n| sb::directory_of(n) == dir)
                            .unwrap_or(false)
                    })
                    .collect()
            };
            Ok((
                sb::OP_ASKSHAREDFILESDIRANS,
                sb::shared_files_dir_answer(&raw_dir, &entries)
                    .map_err(|e| format!("browse dir files answer: {e}"))?,
                false,
            ))
        }
        _ => Err(format!("unexpected browse opcode 0x{opcode:02x}")),
    }
}

/// Uses [`ServeConfig::default`]; call [`serve_with_config`] to opt into the
/// experimental pacing hypothesis.
pub fn serve(stream: TcpStream, files: &[SharedFile], our_hello: &Hello, queue: &Arc<Mutex<UploadQueue>>, timeout: Duration) -> UploadResult {
    serve_with_config(stream, files, our_hello, queue, timeout, ServeConfig::default())
}

/// [`serve`] with explicit pacing controls. See [`ServeConfig`].
pub fn serve_with_config(
    stream: TcpStream,
    files: &[SharedFile],
    our_hello: &Hello,
    queue: &Arc<Mutex<UploadQueue>>,
    timeout: Duration,
    mut config: ServeConfig,
) -> UploadResult {
    let mut out = UploadResult::default();
    let mut stream = stream;
    let peer_ip = match stream.peer_addr() {
        Ok(std::net::SocketAddr::V4(addr)) => u32::from(*addr.ip()),
        _ => 0,
    };
    let deadline = Instant::now() + timeout;
    // 写操作也必须有上限。W25 实测：aMule 2.3.3 在 6%–38% 之间会**停止读取自己的
    // socket**（内核 Recv-Q 里留着几百 KB 不动，客户端状态仍是 Downloading），
    // 这时我们会在 `send_frame` 里阻塞写，连 idle 重传的看门狗都轮不到执行，
    // 线程与连接一起被钉死。宁可 10s 后如实报错、让客户端重连换一条连接。
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let mut link = if config.require_obfuscation {
        // P0-05: no eD2k frame is read or written until the obfuscated
        // client→server handshake is complete. Failure returns an honest
        // observation; it never falls back to plaintext.
        match obf::accept_server_handshake(&mut stream, timeout.min(Duration::from_secs(10))) {
            Ok(cipher) => {
                out.obfuscation_handshake_complete = true;
                Link::new_obfuscated(stream, cipher)
            }
            Err(e) => {
                out.error = Some(format!("obfuscation handshake: {e:?}"));
                return out;
            }
        }
    } else {
        Link::new(stream)
    };
    // 真实客户端在多条连接之间可能短暂停顿；5s 会把仍有用的连接误关。
    // 但仍受整次任务 timeout 约束，不能无限等。
    // 1 s 的读超时不是为了「判定断开」，而是给 idle watchdog 一个时间刻度：
    // `wire::read_packet_pending` 会把半帧留在 pending 里，超时本身不丢字节。
    let _ = link.stream.set_read_timeout(Some(timeout.min(Duration::from_secs(1))));
    let peer_id = queue.lock().map(|mut q| q.new_peer()).unwrap_or(0);
    let mut held_slot = false;
    let mut current_file: Option<SharedFile> = None;
    let mut peer_hash: Option<Hash16> = None;
    let mut ident_session: Option<si::SecureIdentSession> = None;
    let mut ident_credits: Option<si::ClientCredits> = None;
    let mut ident_ctx: Option<si::ChallengeContext> = None;
    // 注意（2026-11-24 反向 A/B 更正）：真 aMule 上传端发的是
    // OP_COMPRESSEDPART(0x40)/protocol 0xC5，约 1,070 B 的 zlib 帧对应
    // 184,320 B 块；不是 10,240 B 的 OP_SENDINGPART(0x46)。当前实现仍用
    // 0x46/10,240 B，aMule 下载端会在接近完成时停止请求（97.6% 停住）。
    // 旧注释「aMule 按 10240 字节一帧」是误判，保留此更正以防再次走偏。
    // 2026-11-24 第二次反向 A/B 更正：eD2k 没有块级 ACK，**对端重复请求就是
    // 唯一的丢包信号**。旧实现的「3 轮 + 2 s 才允许重传」会让 aMule 反复
    // 请求同一批块却永久饿死（89.1% 停住）；stock aMule 是「请求即重发」。
    let mut request_seq: u64 = 0;
    // 对端停手时的自愈（W25 实测 aMule 2.3.3 停在 10.1% 不动：窗口填满后
    // 既不确认也不再请求，eD2k 又没有块级 ACK）。读超时不再意味着「没事发生」，
    // 而是检查「上一批请求的数据是不是被困住了」。
    let mut last_request_at = Instant::now();
    let mut last_ranges: Vec<(u32, u32)> = Vec::new();
    let mut idle_resend_bytes: usize = 0;
    // 请求驱动窗口：对端请求但未送完的区间留在这里，只有新的 REQUESTPARTS
    // （或默认配置下的 idle watchdog）才授权继续送出。这是我们的「有界在途」。
    let mut pending_sends: VecDeque<PendingSend> = VecDeque::new();
    // 0x40 sends one whole requested block per frame; 0x46 keeps the audited
    // 10 KiB granularity. A requested range is never larger than BLOCKSIZE,
    // so passing BLOCKSIZE as the chunk yields exactly one frame per block.
    let send_chunk = if config.compressed_parts { w::BLOCKSIZE } else { w::UPLOAD_CHUNK };

    let run = (|| -> Result<(), String> {
        while Instant::now() < deadline {
            let packet =                 match link.recv() {
                    Ok(p) => p,
                    // 读超时只表示「本轮没凑齐」，pending 里已有字节要留着；
                    // 不能当作对端关闭，也不能 fallthrough 去解半帧。
                    Err(e) if is_read_timeout(&e) => {
                        // 对端静默 ≥IDLE_RESEND：把它最后请求过的区间再发一遍。
                        // 只发「最后一批请求」，且总重发量封顶 2× 文件大小，
                        // 这样重传是自愈手段，不会退化成灌包。
                        if last_request_at.elapsed() >= IDLE_RESEND && !last_ranges.is_empty() {
                            // Opt-in 假说：对端停读时不主动灌字节，等它下一次请求。
                            // 默认配置保持原有 watchdog，不撤销已修好的自愈。
                            if !config.request_gated_pacing {
                                if let Some(f) = current_file.clone() {
                                    let cap = f.data.len().saturating_mul(2);
                                    if idle_resend_bytes < cap {
                                        let budget = turn_budget(&config).min(cap - idle_resend_bytes);
                                        for (start, end) in last_ranges.clone() {
                                            if end <= start || end as usize > f.data.len() {
                                                continue;
                                            }
                                            if !queue_range(&mut pending_sends, start, end, request_seq) {
                                                rewind_range(&mut pending_sends, start, end);
                                            }
                                        }
                                        let (frames, used) = plan_sends(&mut pending_sends, budget, send_chunk);
                                        let bytes = emit_planned(&mut link, &frames, &f.hash(), &f, &mut out, config.compressed_parts)?;
                                        idle_resend_bytes += bytes;
                                        if bytes > 0 {
                                            out.idle_resends += 1;
                                        }
                                        out.max_in_flight_bytes = out.max_in_flight_bytes.max(used);
                                    }
                                }
                            }
                            last_request_at = Instant::now();
                        }
                        continue;
                    }
                    Err(e) if e.contains("read eD2k") => return Ok(()), // peer closed
                    Err(e) => return Err(e),
                };
            match packet.opcode {
                w::op::HELLO => {
                    let h = w::parse_hello(&packet.payload, true)?;
                    peer_hash = Some(h.user_hash);
                    let peer_client_id = h.client_id;
                    if let Some(cfg) = config.secure_ident.as_ref() {
                        let support = w::secure_ident_support_flags(&h);
                        ident_session = Some(si::SecureIdentSession::new(support));
                        ident_credits = Some(si::ClientCredits::new(h.user_hash));
                        ident_ctx = Some(si::ChallengeContext {
                            support_flags: support,
                            local_client_id: cfg.local_client_id,
                            local_is_low_id: cfg.local_is_low_id,
                            local_ip: cfg.local_ip,
                            remote_ip: peer_ip,
                            peer_client_id,
                        });
                    }
                    out.peer_hello = Some(h);
                    link.send_frame(&w::hello_answer_frame(our_hello))?;
                }
                sb::OP_ASKSHAREDFILES | sb::OP_ASKSHAREDDIRS | sb::OP_ASKSHAREDFILESDIR => {
                    // P1-01: eMule sends these only after HELLO; answer from the
                    // same `files` slice the upload side serves. A peer that
                    // asks before HELLO still gets the configured policy, but
                    // no identity is inferred from the request.
                    out.browse_requests += 1;
                    let (answer_op, payload, _) = browse_answer(
                        packet.opcode,
                        &packet.payload,
                        files,
                        config.shared_browse.as_ref(),
                    )?;
                    match answer_op {
                        sb::OP_ASKSHAREDFILESANSWER => out.browse_files_answers += 1,
                        sb::OP_ASKSHAREDDIRSANS => out.browse_dirs_answers += 1,
                        sb::OP_ASKSHAREDFILESDIRANS => out.browse_dir_files_answers += 1,
                        sb::OP_ASKSHAREDDENIEDANS => out.browse_denied_answers += 1,
                        _ => {}
                    }
                    // `0x61` carries a null payload; all answers use the
                    // standard eD2k TCP envelope, same as the eMule sender.
                    link.send(w::PROT_EDONKEY, answer_op, &payload)?;
                }
                w::op::REQUESTFILENAME => {
                    if packet.payload.len() < 16 {
                        return Err("short OP_REQUESTFILENAME".into());
                    }
                    let mut h = [0u8; 16];
                    h.copy_from_slice(&packet.payload[..16]);
                    match files.iter().find(|f| f.hash() == h) {
                        Some(f) => {
                            current_file = Some(f.clone());
                            link.send_frame(&w::file_name_answer(&h, &f.name))?;
                        }
                        None => link.send_frame(&w::no_such_file(&h))?,
                    }
                }
                w::op::SETREQFILEID => {
                    // 真实 aMule 对 >= PARTSIZE 的文件用 0x4F 选文件并等 0x50。
                    // 缺这一支时它收到 REQFILENAMEANSWER 后就停住，不继续
                    // HASHSETREQUEST / STARTUPLOADREQ（W25-daemon 实测）。
                    if packet.payload.len() < 16 {
                        return Err("short OP_SETREQFILEID".into());
                    }
                    let mut h = [0u8; 16];
                    h.copy_from_slice(&packet.payload[..16]);
                    match files.iter().find(|f| f.hash() == h) {
                        Some(f) => {
                            current_file = Some(f.clone());
                            link.send_frame(&w::file_status(&h))?;
                        }
                        None => link.send_frame(&w::no_such_file(&h))?,
                    }
                }
                w::op::HASHSETREQUEST => {
                    if packet.payload.len() < 16 {
                        return Err("short OP_HASHSETREQUEST".into());
                    }
                    let mut h = [0u8; 16];
                    h.copy_from_slice(&packet.payload[..16]);
                    if let Some(f) = files.iter().find(|f| f.hash() == h) {
                        link.send_frame(&w::hashset_answer(&h, &f.part_hashes()))?;
                    }
                }
                w::op::AICHREQUEST => {
                    // eMule 0.60d DownloadClient.cpp::ProcessAICHRequest。
                    // 只有 shared file 的 master hash 与请求一致、且该 part 有
                    // 足够字节时才回恢复数据；其余情况按 stock 行为只回 fileID。
                    out.aich_requests += 1;
                    let req = aich::parse_aich_request(&packet.payload)?;
                    let deny = aich::aich_deny_payload(&req.file_id);
                    let answer = files.iter().find(|f| f.hash() == req.file_id).and_then(|f| {
                        if f.data.len() <= (aich::EMBLOCK_SIZE as usize) * (req.part as usize) + aich::EMBLOCK_SIZE as usize {
                            return None;
                        }
                        let set = AichHashSet::new(&f.data).ok()?;
                        let master = set.master_hash().ok()?;
                        if master != req.master || u32::from(req.part) >= set.part_count() {
                            return None;
                        }
                        let recovery = set.part_recovery_data(u32::from(req.part)).ok()?;
                        Some(aich::aich_answer_payload(&req.file_id, req.part, &master, &recovery))
                    });
                    match answer {
                        Some(payload) => {
                            link.send(w::PROT_EMULE, w::op::AICHANSWER, &payload)?;
                            out.aich_answers_sent += 1;
                        }
                        None => link.send(w::PROT_EMULE, w::op::AICHANSWER, &deny)?,
                    }
                }
                w::op::REQUESTSOURCES2 => {
                    // eMule 0.60d ListenSocket.cpp::OP_REQUESTSOURCES2：只对已知
                    // 文件、且有可分享高 ID 源时回 0x84；否则静默（stock 行为）。
                    out.sx2_requests += 1;
                    let req = sx::parse_request(&packet.payload)?;
                    let known = files.iter().any(|f| f.hash() == req.file_id);
                    if known && !config.source_records.is_empty() {
                        let version = req.version.min(config.source_exchange_version);
                        let payload = sx::answer_payload(&req.file_id, &config.source_records, version)?;
                        link.send(w::PROT_EMULE, w::op::ANSWERSOURCES2, &payload)?;
                        out.sx2_answers_sent += 1;
                    }
                }
                w::op::STARTUPLOADREQ => {
                    let rank = if let Some(q) = config.emule_queue.as_mut() {
                        out.emule_queue_used = true;
                        let now = unix_now_ms();
                        let hash = peer_hash.unwrap_or([0u8; 16]);
                        let mut client = qmod::QueueClient::new(
                            peer_id as u64,
                            Some(qmod::FilePriority::Normal),
                            now,
                        );
                        client.user_hash = hash;
                        client.ip = peer_ip;
                        client.connected = true;
                        client.use_credit_system = q.config.use_credit_system;
                        if let Some(ledger) = config.credit_ledger.as_ref().and_then(|m| m.lock().ok()) {
                            client.credit_ratio = ledger.score_ratio(&hash);
                        }
                        if let Some(credits) = ident_credits.as_ref() {
                            let state = credits.get_current_ident_state(peer_ip);
                            client.ident = if state == si::IdentState::Identified {
                                qmod::IdentState::Identified
                            } else {
                                qmod::IdentState::NotAvailable
                            };
                        }
                        let added = q
                            .add_client_to_queue(client, false, now)
                            .map_err(|e| format!("emule queue add: {e}"))?;
                        match added {
                            qmod::AddResult::DirectUpload => None,
                            qmod::AddResult::Queued(pos) => Some(qmod::QueueRank::from_rank(pos).rank()),
                            qmod::AddResult::Duplicate => Some(q
                                .queue_rank(peer_id as u64, now)
                                .map(|r| r.rank())
                                .unwrap_or(0)),
                        }
                    } else {
                        let mut q = queue.lock().map_err(|_| "upload queue poisoned".to_string())?;
                        let ledger = config.credit_ledger.as_ref().and_then(|m| m.lock().ok());
                        let rank = match (peer_hash.as_ref(), ledger.as_deref()) {
                            (Some(hash), Some(ledger)) => q.acquire_with_credit(peer_id, hash, Some(ledger)),
                            _ => q.acquire(peer_id),
                        };
                        drop(ledger);
                        rank
                    };
                    match rank {
                        None => {
                            out.queue_granted = true;
                            held_slot = true;
                            link.send_frame(&w::accept_upload_req())?;
                        }
                        Some(rank) => {
                            out.queue_rank_sent = Some(rank);
                            link.send_frame(&w::queue_ranking(rank))?;
                        }
                    }
                }
                w::op::REQUESTPARTS => {
                    let (h, ranges) = w::parse_request_parts(&packet.payload)?;
                    let f = current_file.clone().ok_or("REQUESTPARTS before file selection")?;
                    if f.hash() != h {
                        return Err("REQUESTPARTS carried a different fileID".into());
                    }
                    request_seq += 1;
                    last_request_at = Instant::now();
                    last_ranges = ranges.clone();
                    for (start, end) in &ranges {
                        if *end <= *start || *end as usize > f.data.len() {
                            continue;
                        }
                        // 请求即授权：重复请求说明对端没收到那一块，立即从头
                        // 重发。aMule 的 WriteToBuffer 会忽略已经完整的区间，
                        // 重复帧不会破坏文件；不重发才会永久饿死。
                        if !queue_range(&mut pending_sends, *start, *end, request_seq) {
                            rewind_range(&mut pending_sends, *start, *end);
                        }
                    }
                    // 新请求是本回合唯一「对端仍在消费」的信号：按窗口预算放字节。
                    // 超出预算的部分留在 pending_sends 里，等下一次请求再送。
                    let budget = turn_budget(&config);
                    let (frames, used) = plan_sends(&mut pending_sends, budget, send_chunk);
                    emit_planned(&mut link, &frames, &h, &f, &mut out, config.compressed_parts)?;
                    out.max_in_flight_bytes = out.max_in_flight_bytes.max(used);
                }
                w::op::SECIDENTSTATE | w::op::PUBLICKEY | w::op::SIGNATURE => {
                    let cfg = match config.secure_ident.as_ref() {
                        Some(cfg) => cfg,
                        None => continue,
                    };
                    let session = ident_session.as_mut().ok_or("secure ident before HELLO")?;
                    let credits = ident_credits.as_mut().ok_or("secure ident credits missing")?;
                    let ctx = ident_ctx.as_ref().ok_or("secure ident context missing")?;
                    match packet.opcode {
                        w::op::SECIDENTSTATE => {
                            let actions = session
                                .on_sec_ident_state(credits, &packet.payload)
                                .map_err(|e| format!("secure ident state: {e}"))?;
                            out.secure_ident_state = Some(format!("{:?}", session.state()));
                            send_ident_actions(&mut link, session, credits, &cfg.key, ctx, actions)?;
                        }
                        w::op::PUBLICKEY => {
                            let actions = session
                                .on_public_key(credits, &packet.payload)
                                .map_err(|e| format!("secure ident public key: {e}"))?;
                            out.secure_ident_peer_key_len = Some(credits.secure_ident_len());
                            send_ident_actions(&mut link, session, credits, &cfg.key, ctx, actions)?;
                        }
                        w::op::SIGNATURE => {
                            let verified = session
                                .on_signature(credits, &cfg.key, &packet.payload, peer_ip, ctx)
                                .map_err(|e| format!("secure ident signature: {e}"))?;
                            out.secure_ident_verified = Some(verified);
                        }
                        _ => unreachable!(),
                    }
                }
                w::op::END_OF_DOWNLOAD | w::op::CANCELTRANSFER | w::op::OUTOFPARTREQS => return Ok(()),
                _ => {}
            }
        }
        Err("upload session deadline reached".into())
    })();

    if let Err(e) = run {
        out.error = Some(e);
    }
    if let (Some(hash), Some(ledger)) = (peer_hash.as_ref(), config.credit_ledger.as_ref()) {
        if out.bytes_sent > 0 {
            if let Ok(mut ledger) = ledger.lock() {
                ledger.add_uploaded(*hash, out.bytes_sent as u64);
            }
        }
    }
    if held_slot {
        if let Ok(mut q) = queue.lock() {
            q.release(peer_id);
        }
    }
    out.deferred_bytes = pending_sends.iter().map(|p| (p.end - p.next) as usize).sum();
    out.log = link.log;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn exact_part_boundary_has_extra_part_hash() {
        // The L2 correction: a 1*PARTSIZE file has TWO part hashes, the second
        // being MD4 of empty input. Feeding the wrong hashset to an old client
        // makes it reject the whole file.
        let f = SharedFile::new("exact.bin", vec![0x5a; ED2K_PART_SIZE]);
        assert_eq!(f.part_hashes().len(), 2);
        assert_eq!(f.part_hashes()[1], crate::kad::md4(&[]));
        assert_eq!(f.hash(), ed2k_hash(&f.data));
        assert!(f.needs_hashset());
    }

    #[test]
    fn small_file_has_no_hashset() {
        let f = SharedFile::new("small.txt", b"hello".to_vec());
        assert!(f.part_hashes().is_empty());
        assert_eq!(f.hash(), crate::kad::md4(b"hello"));
        assert!(!f.needs_hashset());
        assert_eq!(f.blocks(), vec![(0, 5)]);
    }

    #[test]
    fn obfuscated_link_roundtrips_ed2k_frames_after_server_handshake() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let cipher = obf::accept_server_handshake(&mut stream, Duration::from_secs(3))
                .expect("server obfuscation handshake");
            let mut link = Link::new_obfuscated(stream, cipher);
            let packet = link.recv().expect("decrypted inbound frame");
            link.send(packet.protocol, packet.opcode, b"answer")
                .expect("encrypted outbound frame");
            packet
        });

        let mut stream = TcpStream::connect(addr).unwrap();
        let dh = obf::generate_dh768().unwrap();
        let mut client = obf::TcpStreamCipher::client_to_server_generated(
            dh, 0x42, vec![], vec![0x11],
        ).unwrap();
        let first = client.first_frame().unwrap();
        stream.write_all(&first).unwrap();

        let mut server_public = [0u8; obf::PRIMESIZE_BYTES];
        stream.read_exact(&mut server_public).unwrap();
        let dh_step = client.push(&server_public).unwrap();
        assert!(dh_step.response.is_none());
        while !client.is_encrypting() {
            let want = client.bytes_wanted().unwrap();
            let mut chunk = vec![0u8; want];
            stream.read_exact(&mut chunk).unwrap();
            let step = client.push(&chunk).unwrap();
            assert!(step.response.is_none());
        }
        let delayed = client.take_delayed_response().unwrap();
        stream.write_all(&delayed).unwrap();
        assert!(client.is_encrypting());

        let mut query = w::frame(w::PROT_EMULE, 0x4A, b"query");
        client.prepare_send(&mut query).unwrap();
        stream.write_all(&query).unwrap();

        let mut answer = [0u8; 128];
        let n = stream.read(&mut answer).unwrap();
        let plain = client.push(&answer[..n]).unwrap().payload;
        let packet = w::parse_frame(&plain).unwrap();
        assert_eq!(packet.protocol, w::PROT_EMULE);
        assert_eq!(packet.opcode, 0x4A);
        assert_eq!(packet.payload, b"answer");

        let observed = server.join().unwrap();
        assert_eq!(observed.protocol, w::PROT_EMULE);
        assert_eq!(observed.opcode, 0x4A);
        assert_eq!(observed.payload, b"query");
    }

    #[test]
    fn upload_queue_ranks_overflow_fifo() {
        let mut q = UploadQueue::new(1);
        let a = q.new_peer();
        let b = q.new_peer();
        let c = q.new_peer();
        assert_eq!(q.acquire(a), None); // slot granted
        assert_eq!(q.acquire(b), Some(1));
        assert_eq!(q.acquire(c), Some(2));
        assert_eq!(q.queued(), 2);
        q.release(a);
        assert_eq!(q.acquire(b), None); // FIFO: b, not c
        assert_eq!(q.acquire(c), Some(1));
    }

    #[test]
    fn upload_queue_credit_ratio_beats_fifo() {
        use crate::credit::CreditLedger;
        let ledger = Arc::new(Mutex::new(CreditLedger::new()));
        let high = [0x11u8; 16];
        let low = [0x22u8; 16];
        {
            let mut l = ledger.lock().unwrap();
            l.add_downloaded(high, 20 * 1_048_576);
            l.add_uploaded(high, 2 * 1_048_576);
            l.add_downloaded(low, 1_048_576);
            l.add_uploaded(low, 8 * 1_048_576);
        }
        let (high_ratio, low_ratio) = {
            let l = ledger.lock().unwrap();
            (l.score_ratio(&high), l.score_ratio(&low))
        };
        assert!(high_ratio > low_ratio);

        let mut q = UploadQueue::new(1);
        let holder = q.new_peer();
        let low_peer = q.new_peer();
        let high_peer = q.new_peer();
        assert_eq!(q.acquire(holder), None);
        let _first_low_rank = q.acquire_with_credit(low_peer, &low, Some(&ledger.lock().unwrap()));
        let _first_high_rank = q.acquire_with_credit(high_peer, &high, Some(&ledger.lock().unwrap()));
        // eMule 的分数含等待时间；让两者等待时间足够接近，再比较 credit 倍率。
        std::thread::sleep(std::time::Duration::from_millis(20));
        let high_rank = q.acquire_with_credit(high_peer, &high, Some(&ledger.lock().unwrap()));
        let low_rank = q.acquire_with_credit(low_peer, &low, Some(&ledger.lock().unwrap()));
        assert!(high_rank < low_rank, "credit ratio 高的 peer 应排前面");
    }

    #[test]
    fn upload_frames_follow_real_client_chunking() {
        // aMule 请求 184320 的一整块，自己上传时却按 10240 一帧发。
        let chunks = chunk_range(0, w::BLOCKSIZE, w::UPLOAD_CHUNK);
        assert_eq!(chunks.len(), 18);
        assert_eq!(chunks.first().unwrap(), &(0, 10_240));
        assert_eq!(chunks.last().unwrap(), &(174_080, 184_320));
        let mut at = 0;
        for (s, e) in &chunks {
            assert_eq!(*s, at);
            assert!(e > s);
            at = *e;
        }
        assert_eq!(chunk_range(5, 7, w::UPLOAD_CHUNK), vec![(5, 7)]);
    }

    #[test]
    fn blocks_cover_file_exactly() {
        let f = SharedFile::new("multi.bin", vec![7u8; w::BLOCKSIZE as usize * 2 + 17]);
        let blocks = f.blocks();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].0, 0);
        assert_eq!(blocks.last().unwrap().1 as usize, f.data.len());
        let mut last_end = 0;
        for (s, e) in blocks {
            assert_eq!(s, last_end);
            assert!(e > s);
            last_end = e;
        }
    }

    #[test]
    fn window_plan_respects_budget_and_preserves_partial_progress() {
        let mut q = VecDeque::new();
        assert!(queue_range(&mut q, 0, 30_720, 1));
        // 预算小于一帧：一字节也不送，区间原样留在队首。
        let (frames, used) = plan_sends(&mut q, 10_000, w::UPLOAD_CHUNK);
        assert!(frames.is_empty());
        assert_eq!(used, 0);
        assert_eq!(q.front().unwrap().next, 0);

        // 一个整帧预算：只送 10_240，剩余留在队首，下次接着送。
        let (frames, used) = plan_sends(&mut q, 10_240, w::UPLOAD_CHUNK);
        assert_eq!(frames, vec![(0, 10_240)]);
        assert_eq!(used, 10_240);
        assert_eq!(q.front().unwrap().next, 10_240);

        let (f2, u2) = plan_sends(&mut q, 10_240, w::UPLOAD_CHUNK);
        assert_eq!(f2, vec![(10_240, 20_480)]);
        let (f3, u3) = plan_sends(&mut q, 20_480, w::UPLOAD_CHUNK);
        assert_eq!(f3, vec![(20_480, 30_720)]);
        assert_eq!(u2 + u3, 20_480);
        assert!(q.is_empty(), "窗口清空后不应留下幽灵区间");
    }

    #[test]
    fn window_plan_never_exceeds_budget_across_ranges() {
        let mut q = VecDeque::new();
        queue_range(&mut q, 0, 10_240, 1);
        queue_range(&mut q, 10_240, 20_480, 1);
        queue_range(&mut q, 20_480, 30_720, 1);
        let (frames, used) = plan_sends(&mut q, 15_000, w::UPLOAD_CHUNK);
        assert_eq!(frames, vec![(0, 10_240)]);
        assert_eq!(used, 10_240);
        assert_eq!(q.len(), 2, "第二个区间只被部分授权，不能整帧越界");
    }

    #[test]
    fn request_rewind_is_scoped_to_one_range() {
        let mut q = VecDeque::new();
        queue_range(&mut q, 0, 100, 1);
        queue_range(&mut q, 100, 200, 1);
        assert!(!queue_range(&mut q, 0, 100, 2)); // 重复请求只刷新 last_req
        // 测试用小 chunk 才能观察「区间内部的部分进度」；真实路径用 UPLOAD_CHUNK。
        let (frames, used) = plan_sends(&mut q, 50, 40);
        assert_eq!(frames, vec![(0, 40)]);
        assert_eq!(used, 40);
        assert_eq!(q[0].next, 40);
        rewind_range(&mut q, 0, 100);
        assert_eq!(q[0].next, 0);
        assert_eq!(q[1].next, 100);
    }

    #[test]
    fn read_timeout_classification_covers_windows() {
        assert!(is_read_timeout("read eD2k header: resource temporarily unavailable (os error 11)"));
        assert!(is_read_timeout("read eD2k header: A non-blocking socket operation could not be completed immediately (os error 10035)"));
        assert!(is_read_timeout("read eD2k body: connection timed out"));
        // A clean close must still be distinguishable from a poll timeout.
        assert!(!is_read_timeout("read eD2k header: connection closed"));
        assert!(!is_read_timeout("write eD2k frame (peer stopped reading?): broken pipe"));
    }

    #[test]
    fn serve_config_budget_defaults_and_opt_in() {
        let d = ServeConfig::default();
        // 默认仍是「经典请求最多 3 块」，不改变合规回环客户端的字节数。
        assert_eq!(turn_budget(&d), 3 * w::BLOCKSIZE as usize);
        assert!(!d.request_gated_pacing);
        let gated = ServeConfig { request_gated_pacing: true, ..d.clone() };
        assert_eq!(turn_budget(&gated), w::BLOCKSIZE as usize);
        let unlimited = ServeConfig { max_in_flight_bytes: None, ..d };
        assert_eq!(turn_budget(&unlimited), usize::MAX);
    }

    #[test]
    fn callback_controller_turns_server_requested_into_connection_hint() {
        let mut c = CallbackController::new(0x001a_6850);
        let frame = c.request_frame();
        let parsed = w::parse_frame(&frame).unwrap();
        assert_eq!(parsed.protocol, w::PROT_EDONKEY);
        assert_eq!(parsed.opcode, cb::OP_CALLBACKREQUEST);
        assert_eq!(cb::parse_callback_request(&parsed.payload).unwrap(), 0x001a_6850);

        let body = cb::build_callback_requested([192, 168, 1, 209], 4662, None, None).unwrap();
        let event = c
            .observe(&w::Packet {
                protocol: w::PROT_EDONKEY,
                opcode: cb::OP_CALLBACKREQUESTED,
                payload: body,
            })
            .unwrap();
        assert!(matches!(event, cb::CallbackEvent::ServerCallbackRequested(_)));
        let hint = c.connection_hint().unwrap();
        assert_eq!(hint.kind, "server-callback");
        assert_eq!(hint.ip, Some([192, 168, 1, 209]));
        assert_eq!(hint.port, 4662);
        assert_eq!(hint.file_hash, None);
    }

    #[test]
    fn callback_controller_rejects_failed_and_unverified_buddy_hints() {
        let mut failed = CallbackController::new(0x001a_6850);
        failed
            .observe(&w::Packet {
                protocol: w::PROT_EDONKEY,
                opcode: cb::OP_CALLBACK_FAIL,
                payload: Vec::new(),
            })
            .unwrap();
        assert!(failed.connection_hint().is_none());

        let kad_id = [0x11u8; 16];
        let check_hash = kad_id.map(|b| b ^ 0xff);
        let file_hash = [0x22u8; 16];
        let body = cb::build_callback(&check_hash, &file_hash, [192, 168, 1, 209], 4662);
        let verified = CallbackController::with_kad_id(0x001a_6850, kad_id);
        let mut verified = verified;
        verified
            .observe(&w::Packet {
                protocol: w::PROT_EDONKEY,
                opcode: cb::OP_CALLBACK,
                payload: body.clone(),
            })
            .unwrap();
        assert_eq!(verified.connection_hint().unwrap().kind, "kad-buddy-callback");

        let mut unverified = CallbackController::new(0x001a_6850);
        unverified
            .observe(&w::Packet {
                protocol: w::PROT_EDONKEY,
                opcode: cb::OP_CALLBACK,
                payload: body,
            })
            .unwrap();
        assert_eq!(
            unverified.connection_hint().unwrap().kind,
            "buddy-callback-check-hash-unverified"
        );
    }

    #[test]
    fn callback_controller_keeps_reask_and_direct_callback_distinct() {
        let mut c = CallbackController::new(0x001a_6850);
        let file_hash = [0x33u8; 16];
        let reask = cb::build_reask_callback_tcp([192, 168, 1, 210], 4663, &file_hash, &[]);
        c.observe(&w::Packet {
            protocol: w::PROT_EDONKEY,
            opcode: cb::OP_REASKCALLBACKTCP,
            payload: reask,
        })
        .unwrap();
        let hint = c.connection_hint().unwrap();
        assert_eq!(hint.kind, "buddy-reask-tcp");
        assert_eq!(hint.ip, Some([192, 168, 1, 210]));
        assert_eq!(hint.file_hash, Some(file_hash));

        let userhash = [0x44u8; 16];
        let direct = cb::build_direct_callback_req(4664, &userhash, cb::DIRECT_UDP_CALLBACK);
        c.observe(&w::Packet {
            protocol: w::PROT_EDONKEY,
            opcode: cb::OP_DIRECTCALLBACKREQ,
            payload: direct,
        })
        .unwrap();
        let hint = c.connection_hint().unwrap();
        assert_eq!(hint.kind, "direct-callback-udp");
        assert_eq!(hint.ip, None);
        assert_eq!(hint.port, 4664);
        assert_eq!(hint.identity, Some(userhash));
    }

    #[test]
    fn browse_answer_nobody_matches_emule_seeshare2() {
        let files = [SharedFile::new("incoming/a.bin", vec![1, 2, 3])];
        let (op, payload, denied) =
            browse_answer(sb::OP_ASKSHAREDFILES, &[], &files, None).unwrap();
        assert_eq!(op, sb::OP_ASKSHAREDFILESANSWER);
        assert_eq!(payload, vec![0, 0, 0, 0]);
        assert!(!denied);
        for req_op in [sb::OP_ASKSHAREDDIRS, sb::OP_ASKSHAREDFILESDIR] {
            let req = if req_op == sb::OP_ASKSHAREDFILESDIR {
                sb::ask_shared_files_dir_request(b"incoming").unwrap()
            } else {
                Vec::new()
            };
            let (op, payload, denied) = browse_answer(req_op, &req, &files, None).unwrap();
            assert_eq!(op, sb::OP_ASKSHAREDDENIEDANS);
            assert!(payload.is_empty());
            assert!(denied);
        }
    }

    #[test]
    fn browse_answer_everybody_decodes_back_to_served_files() {
        let files = [
            SharedFile::new("incoming/a.bin", vec![1, 2, 3]),
            SharedFile::new("incoming/b.bin", vec![4, 5, 6, 7]),
        ];
        let cfg = sb::SharedBrowseConfig::new(sb::ShareVisibility::Everybody, 71042416, 31969);
        let (op, payload, _) =
            browse_answer(sb::OP_ASKSHAREDFILES, &[], &files, Some(&cfg)).unwrap();
        assert_eq!(op, sb::OP_ASKSHAREDFILESANSWER);
        let entries = sb::parse_shared_files_answer(&payload).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].file_name(), Some(&b"incoming/a.bin"[..]));
        assert_eq!(entries[0].client_id, 71042416);
        assert_eq!(entries[0].port, 31969);

        let (op, payload, _) =
            browse_answer(sb::OP_ASKSHAREDDIRS, &[], &files, Some(&cfg)).unwrap();
        assert_eq!(op, sb::OP_ASKSHAREDDIRSANS);
        assert_eq!(
            sb::parse_shared_dirs_answer(&payload).unwrap(),
            vec![
                b"incoming".to_vec(),
                sb::OP_INCOMPLETE_SHARED_FILES.as_bytes().to_vec()
            ]
        );

        let req = sb::ask_shared_files_dir_request(b"incoming").unwrap();
        let (op, payload, _) =
            browse_answer(sb::OP_ASKSHAREDFILESDIR, &req, &files, Some(&cfg)).unwrap();
        assert_eq!(op, sb::OP_ASKSHAREDFILESDIRANS);
        let answer = sb::parse_shared_files_dir_answer(&payload).unwrap();
        assert_eq!(answer.directory, b"incoming".to_vec());
        assert_eq!(answer.entries.len(), 2);

        let req =
            sb::ask_shared_files_dir_request(sb::OP_INCOMPLETE_SHARED_FILES.as_bytes()).unwrap();
        let (_, payload, _) =
            browse_answer(sb::OP_ASKSHAREDFILESDIR, &req, &files, Some(&cfg)).unwrap();
        assert!(sb::parse_shared_files_dir_answer(&payload)
            .unwrap()
            .entries
            .is_empty());
    }
}
