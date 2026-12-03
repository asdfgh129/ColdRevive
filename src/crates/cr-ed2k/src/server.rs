//! eD2k LoginServer（经典 server）TCP 登录与关键词搜索，按 eMule 0.60d 线格式实现。
//!
//! 源码基线：`irwir/eMule` @ `033762b`（v0.60d），与 209 上运行的 eMule 0.60d 一致。
//! - `srchybrid/Opcodes.h`: `OP_LOGINREQUEST=0x01`, `OP_SEARCHREQUEST=0x16`,
//!   `OP_SEARCHRESULT=0x33`, `OP_IDCHANGE=0x40`, `EDONKEYVERSION=0x3C`。
//! - `srchybrid/ServerConnect.cpp::ConnectionEstablished`: 登录负载 =
//!   `<userhash16><clientid u32><port u16><tagcount u32>` + 4 个旧式 tag：
//!   `CT_NAME(0x01)` 字符串、`CT_VERSION(0x11)` u32、`CT_SERVER_FLAGS(0x20)` u32、
//!   `CT_EMULE_VERSION(0xFB)` u32。emule version 值为
//!   `(mjr<<17)|(min<<10)|(upd<<7)`；0.60d 为 `0 | 60<<10 | 3<<7 = 0xF180`。
//! - `srchybrid/Packets.cpp::CTag::WriteTagToFile`: 旧式 tag 的名字是
//!   `<u16 name_len><name bytes>`；特殊 ID 写成 `<u16 1><u8 id>`。字符串值是
//!   `<u16 byte_len><UTF-8 bytes>`，**不含 NUL**。
//! - `srchybrid/ServerSocket.cpp::OP_IDCHANGE`: 应答至少 4 B client id；
//!   扩展字段依次是 server flags u32、aux port u32、client IP u32。
//! - `srchybrid/SearchResultsWnd.cpp::CSearchExprTarget`: 本实现的单关键词
//!   查询树是 `<0x01 string-param><u16 byte_len><UTF-8 bytes>`。
//! - `srchybrid/SearchList.cpp::ProcessSearchAnswer` / `SearchFile.cpp`:
//!   `OP_SEARCHRESULT` 是 `<count u32>(<hash16><clientid u32><port u16>
//!   <tagcount u32><tag>...)[count]`，末尾可跟 1 B `more` 标志。
//!
//! 边界：不做 TCP 混淆、secure identification、server 文件源发现（0x19/0x42）；
//! 搜索结果里的 `client_id/port` 只是服务器声称的源候选，不是已验证可下载源。

use crate::inflate::inflate_zlib;
use crate::source_exchange::is_low_id;
use crate::wire::Hash16;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

pub const PROT_EDONKEY: u8 = 0xE3;
/// eMule `OP_PACKEDPROT`：帧头仍带 opcode，只有 payload 被 zlib 压缩。
pub const PROT_ZLIB: u8 = 0xD4;
pub const OP_LOGINREQUEST: u8 = 0x01;
pub const OP_SEARCHREQUEST: u8 = 0x16;
pub const OP_SEARCHRESULT: u8 = 0x33;
pub const OP_IDCHANGE: u8 = 0x40;

pub const EDONKEYVERSION: u32 = 0x3C;
pub const SRVCAP_ZLIB: u32 = 0x0001;
pub const SRVCAP_NEWTAGS: u32 = 0x0008;
pub const SRVCAP_UNICODE: u32 = 0x0010;
pub const SRVCAP_LARGEFILES: u32 = 0x0100;
/// eMule 0.60d 默认不启用 crypt 时的四个能力位。
pub const DEFAULT_SERVER_FLAGS: u32 =
    SRVCAP_ZLIB | SRVCAP_NEWTAGS | SRVCAP_UNICODE | SRVCAP_LARGEFILES;
/// `(0 << 17) | (60 << 10) | (3 << 7)` = eMule 0.60d。
pub const DEFAULT_EMULE_VERSION: u32 = 0xF180;

pub const CT_NAME: u8 = 0x01;
pub const CT_VERSION: u8 = 0x11;
pub const CT_SERVER_FLAGS: u8 = 0x20;
pub const CT_EMULE_VERSION: u8 = 0xFB;

pub const FT_FILENAME: u8 = 0x01;
pub const FT_FILESIZE: u8 = 0x02;
pub const FT_FILETYPE: u8 = 0x03;
pub const FT_FILEFORMAT: u8 = 0x04;
pub const FT_SOURCES: u8 = 0x15;
pub const FT_AICH_HASH: u8 = 0x27;
pub const FT_FILESIZE_HI: u8 = 0x3A;
pub const FT_COMPLETE_SOURCES: u8 = 0x30;

const TAGTYPE_HASH: u8 = 0x01;
const TAGTYPE_STRING: u8 = 0x02;
const TAGTYPE_UINT32: u8 = 0x03;
const TAGTYPE_FLOAT32: u8 = 0x04;
const TAGTYPE_BOOL: u8 = 0x05;
const TAGTYPE_BOOLARRAY: u8 = 0x06;
const TAGTYPE_BLOB: u8 = 0x07;
const TAGTYPE_UINT16: u8 = 0x08;
const TAGTYPE_UINT8: u8 = 0x09;
const TAGTYPE_BSOB: u8 = 0x0A;
const TAGTYPE_UINT64: u8 = 0x0B;
const TAGTYPE_STR1: u8 = 0x11;
const TAGTYPE_STR16: u8 = 0x20;

const MAX_FRAME: usize = 16 * 1024 * 1024;
const MAX_TAGS: usize = 4096;
const MAX_RESULTS: usize = 10_000;
const MAX_FRAMES: usize = 64;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerHello {
    pub user_hash: Hash16,
    /// 连接前本机已知 ID；没有 IP 时填 0，登录后以 `IDCHANGE` 为准。
    pub client_id: u32,
    /// 对外 TCP 端口；与登录包里声明的端口一致。
    pub tcp_port: u16,
    pub nick: String,
    pub version: u32,
    pub server_flags: u32,
    pub emule_version: u32,
}

impl ServerHello {
    pub fn new(user_hash: Hash16, client_id: u32, tcp_port: u16, nick: &str) -> Self {
        ServerHello {
            user_hash,
            client_id,
            tcp_port,
            nick: nick.to_owned(),
            version: EDONKEYVERSION,
            server_flags: DEFAULT_SERVER_FLAGS,
            emule_version: DEFAULT_EMULE_VERSION,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerFrame {
    pub protocol: u8,
    pub opcode: u8,
    pub payload: Vec<u8>,
}

/// eD2k TCP 包：`<0xE3><payload_len+1 u32 LE><opcode><payload>`。
pub fn frame(opcode: u8, payload: &[u8]) -> Result<Vec<u8>, String> {
    let wire_len = payload.len().checked_add(1).ok_or("packet length overflow")?;
    if wire_len > u32::MAX as usize {
        return Err("packet length exceeds u32".into());
    }
    let mut out = Vec::with_capacity(6 + payload.len());
    out.push(PROT_EDONKEY);
    out.extend_from_slice(&(wire_len as u32).to_le_bytes());
    out.push(opcode);
    out.extend_from_slice(payload);
    Ok(out)
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_tag_id_str(out: &mut Vec<u8>, id: u8, value: &str) -> Result<(), String> {
    let bytes = value.as_bytes();
    if bytes.len() > u16::MAX as usize {
        return Err(format!("tag 0x{id:02x} 字符串过长: {} B", bytes.len()));
    }
    out.push(TAGTYPE_STRING);
    push_u16(out, 1);
    out.push(id);
    push_u16(out, bytes.len() as u16);
    out.extend_from_slice(bytes);
    Ok(())
}

fn push_tag_id_u32(out: &mut Vec<u8>, id: u8, value: u32) {
    out.push(TAGTYPE_UINT32);
    push_u16(out, 1);
    out.push(id);
    push_u32(out, value);
}

/// `OP_LOGINREQUEST` 负载；4 个旧式 tag 的顺序与 0.60d 完全一致。
pub fn login_payload(hello: &ServerHello) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&hello.user_hash);
    push_u32(&mut out, hello.client_id);
    push_u16(&mut out, hello.tcp_port);
    push_u32(&mut out, 4);
    push_tag_id_str(&mut out, CT_NAME, &hello.nick)?;
    push_tag_id_u32(&mut out, CT_VERSION, hello.version);
    push_tag_id_u32(&mut out, CT_SERVER_FLAGS, hello.server_flags);
    push_tag_id_u32(&mut out, CT_EMULE_VERSION, hello.emule_version);
    Ok(out)
}

pub fn login_frame(hello: &ServerHello) -> Result<Vec<u8>, String> {
    frame(OP_LOGINREQUEST, &login_payload(hello)?)
}

/// `OP_SEARCHREQUEST` 的单关键词查询树。eMule 用 UTF-8 原始字节且不带 NUL。
pub fn search_payload(term: &str) -> Result<Vec<u8>, String> {
    let bytes = term.as_bytes();
    if bytes.is_empty() {
        return Err("搜索关键词不能为空".into());
    }
    if bytes.len() > u16::MAX as usize {
        return Err(format!("搜索关键词过长: {} B", bytes.len()));
    }
    let mut out = Vec::with_capacity(3 + bytes.len());
    out.push(0x01); // PARAM_STRING
    push_u16(&mut out, bytes.len() as u16);
    out.extend_from_slice(bytes);
    Ok(out)
}

pub fn search_frame(term: &str) -> Result<Vec<u8>, String> {
    frame(OP_SEARCHREQUEST, &search_payload(term)?)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdChange {
    pub client_id: u32,
    pub server_flags: Option<u32>,
    pub aux_port: Option<u32>,
    pub client_ip: Option<u32>,
    pub raw_len: usize,
}

impl IdChange {
    pub fn is_high_id(&self) -> bool {
        !is_low_id(self.client_id)
    }

    /// 扩展 IP 字段是 `inet_addr` 形式；小端写出即人类点分顺序。
    pub fn client_ip_octets(&self) -> Option<[u8; 4]> {
        self.client_ip.map(|v| v.to_le_bytes())
    }
}

pub fn parse_id_change(payload: &[u8]) -> Result<IdChange, String> {
    if payload.len() < 4 {
        return Err(format!("OP_IDCHANGE 负载 {} B < 4", payload.len()));
    }
    Ok(IdChange {
        client_id: u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]),
        server_flags: payload.get(4..8)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        aux_port: payload.get(8..12)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        client_ip: payload.get(12..16)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        raw_len: payload.len(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum TagValue {
    Str(String),
    U32(u32),
    U64(u64),
    Hash(Hash16),
    Blob(Vec<u8>),
    Float32(f32),
}

impl TagValue {
    pub fn as_str(&self) -> Option<&str> {
        match self { TagValue::Str(s) => Some(s), _ => None }
    }
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            TagValue::U32(v) => Some(*v as u64),
            TagValue::U64(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_hash(&self) -> Option<&Hash16> {
        match self { TagValue::Hash(h) => Some(h), _ => None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServerTag {
    pub type_byte: u8,
    pub id: Option<u8>,
    pub name: Option<String>,
    pub value: TagValue,
}

impl ServerTag {
    pub fn id(&self) -> Option<u8> { self.id }
    pub fn as_str(&self) -> Option<&str> { self.value.as_str() }
    pub fn as_u64(&self) -> Option<u64> { self.value.as_u64() }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self { Reader { bytes, pos: 0 } }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(n).ok_or("read length overflow")?;
        if end > self.bytes.len() {
            return Err(format!("tag/search 数据截断: 需要 {n} B，剩余 {}", self.bytes.len() - self.pos));
        }
        let part = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(part)
    }

    fn u8(&mut self) -> Result<u8, String> { Ok(self.take(1)?[0]) }

    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    fn str16(&mut self) -> Result<String, String> {
        let len = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.take(len)?).into_owned())
    }

    fn hash16(&mut self) -> Result<Hash16, String> {
        let b = self.take(16)?;
        let mut h = [0u8; 16];
        h.copy_from_slice(b);
        Ok(h)
    }
}

/// eMule 0.60d `CTag(CFileDataIO*)` 的旧式 + 新式 tag 读取。未知类型直接报错，
/// 不静默吞字节，避免把一个字段错位成另一个字段。
fn parse_tag(r: &mut Reader<'_>) -> Result<ServerTag, String> {
    let raw = r.u8()?;
    let (id, name) = if raw & 0x80 != 0 {
        // 新式 tag：类型字节高位表示「名字是单字节特殊 ID」。
        (Some(r.u8()?), None)
    } else {
        // 旧式 tag 也用 `<u16 1><u8 id>` 表示特殊 ID（Packets.cpp::WriteTagToFile）。
        let len = r.u16()? as usize;
        if len == 1 {
            (Some(r.u8()?), None)
        } else if len == 0 || len > 256 {
            return Err(format!("tag name len {len} 非法"));
        } else {
            let b = r.take(len)?;
            (None, Some(String::from_utf8_lossy(b).into_owned()))
        }
    };
    let t = raw & 0x7F;
    let value = match t {
        TAGTYPE_STRING => TagValue::Str(r.str16()?),
        TAGTYPE_UINT32 => TagValue::U32(r.u32()?),
        TAGTYPE_UINT16 => TagValue::U32(r.u16()? as u32),
        TAGTYPE_UINT8 => TagValue::U32(r.u8()? as u32),
        TAGTYPE_UINT64 => TagValue::U64(r.u64()?),
        TAGTYPE_HASH => TagValue::Hash(r.hash16()?),
        TAGTYPE_BLOB => {
            let len = r.u32()? as usize;
            if len > MAX_FRAME { return Err(format!("tag blob {len} 过大")); }
            TagValue::Blob(r.take(len)?.to_vec())
        }
        TAGTYPE_FLOAT32 => {
            let b = r.take(4)?;
            TagValue::Float32(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        TAGTYPE_BOOL => TagValue::U32(r.u8()? as u32),
        TAGTYPE_BOOLARRAY => {
            let bits = r.u16()? as usize;
            let _ = r.take(bits / 8 + 1)?;
            TagValue::Blob(Vec::new())
        }
        TAGTYPE_BSOB => {
            let len = r.u16()? as usize;
            TagValue::Blob(r.take(len)?.to_vec())
        }
        TAGTYPE_STR1..=TAGTYPE_STR16 => {
            let len = (t - TAGTYPE_STR1 + 1) as usize;
            TagValue::Str(String::from_utf8_lossy(r.take(len)?).into_owned())
        }
        _ => return Err(format!("未知 eD2k tag 类型 0x{t:02x}")),
    };
    Ok(ServerTag { type_byte: raw, id, name, value })
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchFile {
    pub file_id: Hash16,
    pub client_id: u32,
    pub port: u16,
    pub tags: Vec<ServerTag>,
}

impl SearchFile {
    fn tag(&self, id: u8) -> Option<&ServerTag> {
        self.tags.iter().find(|t| t.id == Some(id))
    }

    pub fn name(&self) -> Option<&str> {
        self.tag(FT_FILENAME).and_then(|t| t.as_str())
    }

    pub fn size(&self) -> Option<u64> {
        let lo = self.tag(FT_FILESIZE).and_then(|t| t.as_u64())?;
        // eserver 大文件会补 FT_FILESIZE_HI；低 32 位仍由 FT_FILESIZE 提供。
        let hi = self.tag(FT_FILESIZE_HI).and_then(|t| t.as_u64()).unwrap_or(0);
        Some(lo | (hi << 32))
    }

    pub fn sources(&self) -> Option<u32> {
        self.tag(FT_SOURCES).and_then(|t| t.as_u64()).map(|v| v as u32)
    }

    pub fn complete_sources(&self) -> Option<u32> {
        self.tag(FT_COMPLETE_SOURCES).and_then(|t| t.as_u64()).map(|v| v as u32)
    }

    pub fn aich_hash(&self) -> Option<&str> {
        self.tag(FT_AICH_HASH).and_then(|t| t.as_str())
    }

    pub fn client_is_high_id(&self) -> bool {
        !is_low_id(self.client_id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchResults {
    pub files: Vec<SearchFile>,
    /// 服务器明确带回的 `more` 标志；没有该字节时为 None。
    pub more: Option<bool>,
    pub trailing: Vec<u8>,
}

pub fn parse_search_result_payload(payload: &[u8]) -> Result<SearchResults, String> {
    let mut r = Reader::new(payload);
    let count = r.u32()? as usize;
    if count > MAX_RESULTS {
        return Err(format!("搜索结果 {count} 条超过上限 {MAX_RESULTS}"));
    }
    let mut files = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let file_id = r.hash16()?;
        let client_id = r.u32()?;
        let port = r.u16()?;
        let tag_count = r.u32()? as usize;
        if tag_count > MAX_TAGS {
            return Err(format!("单条搜索结果 tag {tag_count} 超过上限 {MAX_TAGS}"));
        }
        let mut tags = Vec::with_capacity(tag_count.min(64));
        for _ in 0..tag_count {
            tags.push(parse_tag(&mut r)?);
        }
        files.push(SearchFile { file_id, client_id, port, tags });
    }
    let trailing = payload[r.pos..].to_vec();
    let more = if trailing.len() == 1 && trailing[0] <= 1 {
        Some(trailing[0] == 1)
    } else {
        None
    };
    Ok(SearchResults { files, more, trailing })
}

pub fn read_frame<R: Read>(r: &mut R) -> io::Result<ServerFrame> {
    let mut header = [0u8; 6];
    r.read_exact(&mut header)?;
    if header[0] != PROT_EDONKEY && header[0] != PROT_ZLIB {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("非法 eD2k server 协议字节 0x{:02x}", header[0]),
        ));
    }
    let wire_len = u32::from_le_bytes([header[1], header[2], header[3], header[4]]) as usize;
    if wire_len == 0 || wire_len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("非法 eD2k server 帧长 {wire_len}"),
        ));
    }
    let opcode = header[5];
    let mut wire_payload = vec![0u8; wire_len - 1];
    r.read_exact(&mut wire_payload)?;
    let payload = if header[0] == PROT_ZLIB {
        // eMule `Packet::PackPacket` 只压缩 pBuffer，opcode 留在 6 B 帧头里；
        // `UnPackPacket` 解压后再把 prot 当作 OP_EMULEPROT 处理。
        inflate_zlib(&wire_payload, MAX_FRAME).map_err(|e| {
            io::Error::new(io::ErrorKind::InvalidData, format!("zlib server 帧解压失败: {e}"))
        })?
    } else {
        wire_payload
    };
    Ok(ServerFrame { protocol: header[0], opcode, payload })
}

#[derive(Clone, Debug, Default)]
pub struct ServerSessionResult {
    pub connected: bool,
    pub client_id: Option<u32>,
    pub high_id: Option<bool>,
    pub server_flags: Option<u32>,
    pub client_ip: Option<[u8; 4]>,
    pub search_frames: usize,
    pub files: Vec<SearchFile>,
    pub more: Option<bool>,
    pub log: Vec<String>,
    pub error: Option<String>,
}

/// 登录 + 单次关键词搜索。只记录服务器实际返回的帧，不把 candidate 当已验证源。
pub fn login_and_search(
    addr: SocketAddr,
    hello: &ServerHello,
    term: &str,
    timeout: Duration,
) -> ServerSessionResult {
    let mut out = ServerSessionResult::default();
    let started = Instant::now();
    let connect = TcpStream::connect_timeout(&addr, timeout.min(CONNECT_TIMEOUT));
    let mut stream = match connect {
        Ok(s) => s,
        Err(e) => {
            out.error = Some(format!("连接 {addr}: {e}"));
            return out;
        }
    };
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let login = match login_frame(hello) {
        Ok(f) => f,
        Err(e) => { out.error = Some(e); return out; }
    };
    if let Err(e) = stream.write_all(&login) {
        out.error = Some(format!("发送 OP_LOGINREQUEST: {e}"));
        return out;
    }
    out.log.push(format!("sent OP_LOGINREQUEST {}B", login.len()));

    let mut id_change = None;
    for _ in 0..MAX_FRAMES {
        match read_frame(&mut stream) {
            Ok(f) if f.opcode == OP_IDCHANGE => {
                match parse_id_change(&f.payload) {
                    Ok(id) => {
                        out.log.push(format!(
                            "OP_IDCHANGE id={} flags={:?} raw={}B",
                            id.client_id, id.server_flags, id.raw_len
                        ));
                        id_change = Some(id);
                        break;
                    }
                    Err(e) => { out.error = Some(e); return out; }
                }
            }
            Ok(f) => out.log.push(format!("ignored server frame 0x{:02x} {}B", f.opcode, f.payload.len())),
            Err(e) if e.kind() == io::ErrorKind::TimedOut || e.kind() == io::ErrorKind::WouldBlock => {
                out.error = Some(format!("{}ms 内未收到 OP_IDCHANGE", timeout.as_millis()));
                return out;
            }
            Err(e) => { out.error = Some(format!("读取登录应答: {e}")); return out; }
        }
    }
    let id = match id_change {
        Some(v) => v,
        None => {
            out.error = Some(format!("连续 {MAX_FRAMES} 帧仍未见 OP_IDCHANGE"));
            return out;
        }
    };
    out.connected = true;
    out.client_id = Some(id.client_id);
    out.high_id = Some(id.is_high_id());
    out.server_flags = id.server_flags;
    out.client_ip = id.client_ip_octets();

    let search = match search_frame(term) {
        Ok(f) => f,
        Err(e) => { out.error = Some(e); return out; }
    };
    if let Err(e) = stream.write_all(&search) {
        out.error = Some(format!("发送 OP_SEARCHREQUEST: {e}"));
        return out;
    }
    out.log.push(format!("sent OP_SEARCHREQUEST {}B", search.len()));

    let remaining = timeout.saturating_sub(started.elapsed());
    let _ = stream.set_read_timeout(Some(remaining.max(Duration::from_millis(1))));
    for _ in 0..MAX_FRAMES {
        match read_frame(&mut stream) {
            Ok(f) if f.opcode == OP_SEARCHRESULT => {
                match parse_search_result_payload(&f.payload) {
                    Ok(results) => {
                        out.log.push(format!("OP_SEARCHRESULT {} 条 {}B", results.files.len(), f.payload.len()));
                        out.search_frames += 1;
                        out.files = results.files;
                        out.more = results.more;
                        return out;
                    }
                    Err(e) => { out.error = Some(e); return out; }
                }
            }
            Ok(f) => out.log.push(format!("ignored server frame 0x{:02x} {}B", f.opcode, f.payload.len())),
            Err(e) if e.kind() == io::ErrorKind::TimedOut || e.kind() == io::ErrorKind::WouldBlock => {
                out.error = Some(format!("{}ms 内未收到 OP_SEARCHRESULT", timeout.as_millis()));
                return out;
            }
            Err(e) => { out.error = Some(format!("读取搜索应答: {e}")); return out; }
        }
    }
    out.error = Some(format!("连续 {MAX_FRAMES} 帧仍未见 OP_SEARCHRESULT"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn hello() -> ServerHello {
        ServerHello::new([0x11; 16], 0x0100_007F, 4662, "cr-eD")
    }

    #[test]
    fn login_frame_matches_emule_060d_byte_for_byte() {
        let wire = login_frame(&hello()).unwrap();
        let mut expected = vec![
            0xE3, 0x00, 0x00, 0x00, 0x00, 0x01, // header + OP_LOGINREQUEST
        ];
        // userhash
        expected.extend_from_slice(&[0x11; 16]);
        // client id 0x0100007F, port 4662, tagcount 4
        expected.extend_from_slice(&[0x7F, 0x00, 0x00, 0x01]);
        expected.extend_from_slice(&[0x36, 0x12]);
        expected.extend_from_slice(&[0x04, 0x00, 0x00, 0x00]);
        // CT_NAME string "cr-eD"
        expected.extend_from_slice(&[
            0x02, 0x01, 0x00, 0x01, 0x05, 0x00, b'c', b'r', b'-', b'e', b'D',
        ]);
        // CT_VERSION 0x3C
        expected.extend_from_slice(&[0x03, 0x01, 0x00, 0x11, 0x3C, 0x00, 0x00, 0x00]);
        // CT_SERVER_FLAGS 0x0119
        expected.extend_from_slice(&[0x03, 0x01, 0x00, 0x20, 0x19, 0x01, 0x00, 0x00]);
        // CT_EMULE_VERSION 0xF180
        expected.extend_from_slice(&[0x03, 0x01, 0x00, 0xFB, 0x80, 0xF1, 0x00, 0x00]);
        // header 的 packetlength = payload + opcode = 6 字节头之后的全部字节 + 1。
        let wire_len = (expected.len() - 5) as u32;
        expected[1..5].copy_from_slice(&wire_len.to_le_bytes());
        assert_eq!(wire, expected);
        assert_eq!(wire[6 + 16 + 4 + 2 + 4], 0x02); // first tag is a string
    }

    #[test]
    fn search_request_is_plain_utf8_string_param_without_nul() {
        let payload = search_payload("needle").unwrap();
        assert_eq!(payload, vec![0x01, 0x06, 0x00, b'n', b'e', b'e', b'd', b'l', b'e']);
        assert!(search_payload("").is_err());
    }

    #[test]
    fn id_change_reads_extended_fields() {
        let mut p = Vec::new();
        push_u32(&mut p, 0x0A00_0001);
        push_u32(&mut p, 0x0000_0119);
        push_u32(&mut p, 4662);
        push_u32(&mut p, 0x0100_007F);
        let id = parse_id_change(&p).unwrap();
        assert!(id.is_high_id());
        assert_eq!(id.server_flags, Some(0x119));
        assert_eq!(id.aux_port, Some(4662));
        assert_eq!(id.client_ip_octets(), Some([127, 0, 0, 1]));
        assert!(parse_id_change(&p[..3]).is_err());
    }

    #[test]
    fn search_result_parses_old_style_tags_and_more_flag() {
        let mut p = Vec::new();
        push_u32(&mut p, 1);
        p.extend_from_slice(&[0xAA; 16]);
        push_u32(&mut p, 0x0A00_0001);
        push_u16(&mut p, 4662);
        push_u32(&mut p, 3);
        push_tag_id_str(&mut p, FT_FILENAME, "needle.bin").unwrap();
        push_tag_id_u32(&mut p, FT_FILESIZE, 123_456);
        push_tag_id_u32(&mut p, FT_SOURCES, 7);
        p.push(0x01);
        let r = parse_search_result_payload(&p).unwrap();
        assert_eq!(r.files.len(), 1);
        assert_eq!(r.files[0].file_id, [0xAA; 16]);
        assert_eq!(r.files[0].name(), Some("needle.bin"));
        assert_eq!(r.files[0].size(), Some(123_456));
        assert_eq!(r.files[0].sources(), Some(7));
        assert!(r.files[0].client_is_high_id());
        assert_eq!(r.more, Some(true));
    }

    #[test]
    fn server_session_logs_in_and_searches_against_fake_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let h = hello();
        let expected_login = login_frame(&h).unwrap();
        let expected_search = search_frame("needle").unwrap();

        let mut id_payload = Vec::new();
        push_u32(&mut id_payload, 0x0A00_0001);
        push_u32(&mut id_payload, DEFAULT_SERVER_FLAGS);
        push_u32(&mut id_payload, 4662);
        push_u32(&mut id_payload, 0x0100_007F);

        let mut result_payload = Vec::new();
        push_u32(&mut result_payload, 1);
        result_payload.extend_from_slice(&[0x42; 16]);
        push_u32(&mut result_payload, 0x0A00_0002);
        push_u16(&mut result_payload, 4662);
        push_u32(&mut result_payload, 1);
        push_tag_id_str(&mut result_payload, FT_FILENAME, "needle.bin").unwrap();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let login = read_frame(&mut stream).unwrap();
            assert_eq!(login.opcode, OP_LOGINREQUEST);
            assert_eq!(login.payload, expected_login[6..]);
            stream.write_all(&frame(OP_IDCHANGE, &id_payload).unwrap()).unwrap();
            let search = read_frame(&mut stream).unwrap();
            assert_eq!(search.opcode, OP_SEARCHREQUEST);
            assert_eq!(search.payload, expected_search[6..]);
            stream.write_all(&frame(OP_SEARCHRESULT, &result_payload).unwrap()).unwrap();
        });

        let out = login_and_search(addr, &h, "needle", Duration::from_secs(3));
        server.join().unwrap();
        assert!(out.error.is_none(), "session error: {:?}", out.error);
        assert!(out.connected);
        assert_eq!(out.client_id, Some(0x0A00_0001));
        assert_eq!(out.high_id, Some(true));
        assert_eq!(out.client_ip, Some([127, 0, 0, 1]));
        assert_eq!(out.search_frames, 1);
        assert_eq!(out.files.len(), 1);
        assert_eq!(out.files[0].name(), Some("needle.bin"));
    }

    #[test]
    fn reads_zlib_packed_server_frame() {
        // eMule `Packet::PackPacket`：0xD4 帧头保留 opcode，只压缩 payload。
        let z = include_bytes!("../tests/fixtures/inflate-dynamic.z");
        let mut wire = vec![PROT_ZLIB];
        wire.extend_from_slice(&((z.len() + 1) as u32).to_le_bytes());
        wire.push(OP_SEARCHRESULT);
        wire.extend_from_slice(z);
        let got = read_frame(&mut wire.as_slice()).unwrap();
        assert_eq!(got.protocol, PROT_ZLIB);
        assert_eq!(got.opcode, OP_SEARCHRESULT);
        let want: Vec<u8> = (0..4096).map(|i| ((i * 37 + 11) % 256) as u8).collect();
        assert_eq!(got.payload, want);
    }
}
