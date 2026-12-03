//! 1:1 wire codecs for the classic eD2k server list and UDP server services.
//!
//! Source baseline (read-only): `D:/Source/eMule0.60d-Sources/srchybrid/`
//! (eMule 0.60d). Every constant, tag and byte layout below is taken from
//! that tree, not inferred from traffic captures.
//!
//! # Source files, functions and byte formats
//!
//! - `Opcodes.h`: `MET_HEADER=0x0E`, `MET_HEADER_I64TAGS=0x0F`,
//!   `OP_GETSERVERLIST=0x14`, `OP_QUERY_MORE_RESULT=0x21`,
//!   `OP_SERVERLIST=0x32`, `OP_SERVERIDENT=0x41`,
//!   `OP_GLOBSEARCHREQ=0x98`, `OP_GLOBSEARCHREQ2=0x92`,
//!   `OP_GLOBSEARCHREQ3=0x90`, `OP_GLOBSEARCHRES=0x99`,
//!   `OP_GLOBSERVSTATREQ=0x96`, `OP_GLOBSERVSTATRES=0x97`,
//!   `ST_*` server tag IDs, `TAGTYPE_*` tag types,
//!   `CT_SERVER_UDPSEARCH_FLAGS=0x0E`,
//!   `SRVCAP_UDP_NEWTAGS_LARGEFILES=0x01`, `MAX_MORE_SEARCH_REQ=5` (line 61).
//! - `Server.h::ServerMet_Struct` (lines 23-29, `#pragma pack(1)`):
//!   each entry starts with `<ip u32><port u16><tagcount u32>`.
//! - `ServerList.cpp::AddServerMetToList` (128-211) and
//!   `SaveServermetToFile` (599-776): file is `<version u8><count u32>` +
//!   `count` entries above + `tagcount` tags. `AddServerMetToList` accepts
//!   only `0xE0` and `0x0E` (`MET_HEADER`); `0x0F` (`MET_HEADER_I64TAGS`) is
//!   the uint64-tag header used by `KnownFileList.cpp`/`SearchList.cpp` and is
//!   additionally accepted here so its 8-byte integer tags can be decoded
//!   with the same reader (a deliberate extension, noted as an open item).
//!   A dynIP server
//!   is stored with IP 0; tags are `ST_SERVERNAME`, `ST_DYNIP`,
//!   `ST_DESCRIPTION`, `ST_FAIL`, `ST_PREFERENCE`, string `users`/`files`,
//!   `ST_PING`, `ST_LASTPING`, `ST_MAXUSERS`, `ST_SOFTFILES`, `ST_HARDFILES`,
//!   `ST_VERSION`, `ST_UDPFLAGS`, `ST_LOWIDUSERS`, `ST_UDPKEY`, `ST_UDPKEYIP`,
//!   `ST_TCPPORTOBFUSCATION`, `ST_UDPPORTOBFUSCATION`.
//! - `Server.cpp::AddTagFromFile` (112-247): `ST_DYNIP` must be a string and
//!   resets the in-memory IP to 0; UDP key / UDP-key-IP are uint32; both
//!   obfuscation ports are uint32 tag values truncated to uint16; unknown
//!   tags are logged and ignored. String `users`/`files` come from tags whose
//!   special ID is 0 and whose name matches `CmpED2KTagName`.
//! - `Packets.cpp::CTag::CTag(CFileDataIO*, bool)` (434-512):
//!   `<type u8>`; if bit 0x80 is set the name is one special-ID byte,
//!   otherwise `<name_len u16><name bytes>` with len==1 meaning a special ID.
//!   Values: `0x02` string = `<len u16><bytes>`, `0x03` u32, `0x08` u16,
//!   `0x09` u8, `0x0B` u64, `0x04` f32, `0x01` 16-byte hash, `0x07` blob
//!   `<len u32><bytes>`, `0x05` bool = 1 byte, `0x06` bool array =
//!   `<bitcount u16><bitcount/8+1 bytes>`, `0x11..=0x20` inline strings of
//!   1..16 bytes. Unknown types consume no value bytes (eMule sets 0 and
//!   continues), which is exactly how this decoder skips them.
//! - `Packets.cpp::CTag::WriteTagToFile` (643-684): server.met writes the old
//!   name form `01 00 <id>`; `WriteNewEd2kTag` (550-641) writes the compact
//!   `type|0x80 <id>` form and shrinks small integers to the minimal type.
//! - `SafeFile.cpp::CFileDataIO::ReadString` (72-116): strings carry a u16
//!   byte length (no NUL) and a leading UTF-8 BOM `EF BB BF` is stripped.
//! - `ServerSocket.cpp::ProcessPacket` `OP_SERVERIDENT` (408-473):
//!   `<hash16><ip u32><port u16><tagcount u32><tag>...`;
//!   `OP_SERVERLIST` (475-512): `<count u8>(<ip u32><port u16>)[count]`.
//! - `UDPSocket.cpp::ProcessPacket` `OP_GLOBSEARCHRES` (224-266): one
//!   `CSearchFile` per answer, optionally followed by another `<0xE3 0x99>`
//!   frame; `OP_GLOBSERVSTATRES` (314-405): `<challenge u32><users u32>
//!   <files u32>` plus optional `<maxusers u32>` (>=16 B),
//!   `<softfiles u32><hardfiles u32>` (>=24 B), `<udpflags u32>` (>=28 B),
//!   `<lowidusers u32>` (>=32 B), `<udp_obf_port u16><tcp_obf_port u16>
//!   <udpkey u32>` (>=40 B); the challenge must match the request.
//! - `ServerList.cpp::ServerStats` (around line 315): stat request is
//!   `new Packet(OP_GLOBSERVSTATREQ, 4)` with `challenge = 0x55AA0000 +
//!   random_u16` written little-endian.
//! - `SearchResultsWnd.cpp::OnTimer` (239-318): v3 = `<tagcount u32=1>`
//!   `<0x89 0x0E 0x01>` + serialized search tree for servers with both
//!   `SRV_UDPFLG_EXT_GETFILES` and `SRV_UDPFLG_LARGEFILES`; otherwise v2
//!   (`0x92`) if `SRV_UDPFLG_EXT_GETFILES` is set, else v1 (`0x98`).
//!   A 64-bit tree is only sent to large-file-capable servers.
//! - `SearchResultsWnd.cpp::DoNewEd2kSearch` (1216-1276) and `SearchMore`
//!   (1278-1294): `OP_QUERY_MORE_RESULT` is an empty packet; `m_iSentMoreReq`
//!   starts at 0 and is capped by `MAX_MORE_SEARCH_REQ` (5).
//! - `SearchList.cpp::ProcessUDPSearchAnswer` (272+) and
//!   `SearchFile.cpp::CSearchFile` (150-240): each result is
//!   `<hash16><client_id u32><port u16><tagcount u32><tag>...`.
//!
//! Boundaries: DNS for dynIP is deliberately not resolved (the hostname is
//! retained verbatim); TCP/UDP obfuscation encryption, RSA identification and
//! >4 GiB file-size tags are out of scope. All decoders are std-only,
//! allocation-bounded and return [`Result`] on malformed input.

use std::fmt;

// ------------------------------------------------------------ constants --

/// `servermet` legacy header accepted by `AddServerMetToList`.
pub const SERVERMET_LEGACY: u8 = 0xE0;
pub const MET_HEADER: u8 = 0x0E;
pub const MET_HEADER_I64TAGS: u8 = 0x0F;

pub const OP_GETSERVERLIST: u8 = 0x14;
pub const OP_QUERY_MORE_RESULT: u8 = 0x21;
pub const OP_SERVERLIST: u8 = 0x32;
pub const OP_SERVERIDENT: u8 = 0x41;
pub const OP_GLOBSEARCHREQ: u8 = 0x98;
pub const OP_GLOBSEARCHREQ2: u8 = 0x92;
pub const OP_GLOBSEARCHREQ3: u8 = 0x90;
pub const OP_GLOBSEARCHRES: u8 = 0x99;
pub const OP_GLOBSERVSTATREQ: u8 = 0x96;
pub const OP_GLOBSERVSTATRES: u8 = 0x97;
/// `OP_EDONKEYPROT` (`Opcodes.h`), used between concatenated UDP answers.
pub const PROT_EDONKEY: u8 = 0xE3;

pub const ST_SERVERNAME: u8 = 0x01;
pub const ST_DESCRIPTION: u8 = 0x0B;
pub const ST_PING: u8 = 0x0C;
pub const ST_FAIL: u8 = 0x0D;
pub const ST_PREFERENCE: u8 = 0x0E;
pub const ST_PORT: u8 = 0x0F;
pub const ST_IP: u8 = 0x10;
pub const ST_DYNIP: u8 = 0x85;
pub const ST_MAXUSERS: u8 = 0x87;
pub const ST_SOFTFILES: u8 = 0x88;
pub const ST_HARDFILES: u8 = 0x89;
pub const ST_LASTPING: u8 = 0x90;
pub const ST_VERSION: u8 = 0x91;
pub const ST_UDPFLAGS: u8 = 0x92;
pub const ST_LOWIDUSERS: u8 = 0x94;
pub const ST_UDPKEY: u8 = 0x95;
pub const ST_UDPKEYIP: u8 = 0x96;
pub const ST_TCPPORTOBFUSCATION: u8 = 0x97;
pub const ST_UDPPORTOBFUSCATION: u8 = 0x98;

pub const TAGTYPE_HASH: u8 = 0x01;
pub const TAGTYPE_STRING: u8 = 0x02;
pub const TAGTYPE_UINT32: u8 = 0x03;
pub const TAGTYPE_FLOAT32: u8 = 0x04;
pub const TAGTYPE_BOOL: u8 = 0x05;
pub const TAGTYPE_BOOLARRAY: u8 = 0x06;
pub const TAGTYPE_BLOB: u8 = 0x07;
pub const TAGTYPE_UINT16: u8 = 0x08;
pub const TAGTYPE_UINT8: u8 = 0x09;
pub const TAGTYPE_UINT64: u8 = 0x0B;
pub const TAGTYPE_STR1: u8 = 0x11;
pub const TAGTYPE_STR16: u8 = 0x20;

/// `Server.h`: UDP capability bits reported by `OP_GLOBSERVSTATRES`.
pub const SRV_UDPFLG_EXT_GETSOURCES: u32 = 0x0000_0001;
pub const SRV_UDPFLG_EXT_GETFILES: u32 = 0x0000_0002;
pub const SRV_UDPFLG_NEWTAGS: u32 = 0x0000_0008;
pub const SRV_UDPFLG_UNICODE: u32 = 0x0000_0010;
pub const SRV_UDPFLG_EXT_GETSOURCES2: u32 = 0x0000_0020;
pub const SRV_UDPFLG_LARGEFILES: u32 = 0x0000_0100;
pub const SRV_UDPFLG_UDPOBFUSCATION: u32 = 0x0000_0200;
pub const SRV_UDPFLG_TCPOBFUSCATION: u32 = 0x0000_0400;

/// `Opcodes.h::CT_SERVER_UDPSEARCH_FLAGS` and its only defined value.
pub const CT_SERVER_UDPSEARCH_FLAGS: u8 = 0x0E;
pub const SRVCAP_UDP_NEWTAGS_LARGEFILES: u8 = 0x01;
pub const MAX_MORE_SEARCH_REQ: u8 = 5;

const MAX_SERVERS: usize = 100_000;
const MAX_TAGS: usize = 4096;
const MAX_STRING: usize = 64 * 1024;
const MAX_NAME: usize = 256;
const MAX_BLOB: usize = 16 * 1024 * 1024;
const MAX_RESULTS: usize = 10_000;

// ---------------------------------------------------------------- error --

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerListError {
    /// The payload did not match the pinned eMule layout.
    Malformed(String),
    /// A format deliberately not implemented here (see module docs).
    Unsupported(&'static str),
}

impl fmt::Display for ServerListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServerListError::Malformed(msg) => write!(f, "malformed server-list payload: {msg}"),
            ServerListError::Unsupported(feature) => write!(f, "unsupported eD2k feature: {feature}"),
        }
    }
}

impl std::error::Error for ServerListError {}

pub type Result<T> = std::result::Result<T, ServerListError>;

fn malformed(msg: impl Into<String>) -> ServerListError {
    ServerListError::Malformed(msg.into())
}

// ---------------------------------------------------------------- reader --

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Reader { bytes, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or_else(|| malformed("length overflow"))?;
        if end > self.bytes.len() {
            return Err(malformed(format!(
                "truncated payload: need {n} B, have {}",
                self.remaining()
            )));
        }
        let part = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(part)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    fn hash16(&mut self) -> Result<[u8; 16]> {
        let b = self.take(16)?;
        let mut h = [0u8; 16];
        h.copy_from_slice(b);
        Ok(h)
    }

    /// `SafeFile.cpp::ReadString`: u16 byte length, no NUL, optional UTF-8 BOM.
    fn string(&mut self) -> Result<String> {
        let len = self.u16()? as usize;
        if len > MAX_STRING {
            return Err(malformed(format!("string length {len} exceeds {MAX_STRING}")));
        }
        Ok(decode_text(self.take(len)?))
    }

    fn fixed_string(&mut self, len: usize) -> Result<String> {
        Ok(decode_text(self.take(len)?))
    }

    fn starts_with(&self, prefix: &[u8]) -> bool {
        self.bytes[self.pos..].starts_with(prefix)
    }
}

fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}

// ------------------------------------------------------------------ tags --

#[derive(Clone, Debug, PartialEq)]
pub enum TagValue {
    Str(String),
    U32(u32),
    U64(u64),
    Float32(f32),
    Hash([u8; 16]),
    Blob(Vec<u8>),
    /// Unknown tag type: eMule's CTag ctor consumes no value bytes for it.
    Unknown(u8),
}

impl TagValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            TagValue::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            TagValue::U32(v) => Some(*v as u64),
            TagValue::U64(v) => Some(*v),
            _ => None,
        }
    }

    /// True for integer tags, mirroring `CTag::IsInt()`/`IsInt64()`.
    pub fn is_int(&self) -> bool {
        matches!(self, TagValue::U32(_) | TagValue::U64(_))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WireTag {
    /// Raw type byte as read from the wire (may include the 0x80 name flag).
    pub type_byte: u8,
    /// Special tag ID from `type|0x80 <id>` or `<u16 1><u8 id>`.
    pub id: Option<u8>,
    /// Textual tag name when the old form carried a multi-byte name.
    pub name: Option<String>,
    pub value: TagValue,
}

impl WireTag {
    pub fn id(&self) -> Option<u8> {
        self.id
    }

    pub fn as_str(&self) -> Option<&str> {
        self.value.as_str()
    }

    pub fn as_u64(&self) -> Option<u64> {
        self.value.as_u64()
    }
}

/// `CTag::CTag(CFileDataIO*, bool)`; accepts both the on-disk old name form
/// and the compact network form, and skips unknown types the way eMule does.
fn parse_tag(r: &mut Reader<'_>) -> Result<WireTag> {
    let raw = r.u8()?;
    let type_byte = raw & 0x7F;
    let (id, name) = if raw & 0x80 != 0 {
        (Some(r.u8()?), None)
    } else {
        let len = r.u16()? as usize;
        if len == 1 {
            (Some(r.u8()?), None)
        } else if len == 0 || len > MAX_NAME {
            return Err(malformed(format!("invalid tag name length {len}")));
        } else {
            (None, Some(decode_text(r.take(len)?)))
        }
    };

    let value = match type_byte {
        TAGTYPE_STRING => TagValue::Str(r.string()?),
        TAGTYPE_UINT32 => TagValue::U32(r.u32()?),
        TAGTYPE_UINT16 => TagValue::U32(r.u16()? as u32),
        TAGTYPE_UINT8 => TagValue::U32(r.u8()? as u32),
        TAGTYPE_UINT64 => TagValue::U64(r.u64()?),
        TAGTYPE_FLOAT32 => {
            let b = r.take(4)?;
            TagValue::Float32(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        TAGTYPE_HASH => TagValue::Hash(r.hash16()?),
        TAGTYPE_BLOB => {
            let len = r.u32()? as usize;
            if len > MAX_BLOB {
                return Err(malformed(format!("tag blob length {len} exceeds {MAX_BLOB}")));
            }
            TagValue::Blob(r.take(len)?.to_vec())
        }
        TAGTYPE_BOOL => TagValue::U32(r.u8()? as u32),
        TAGTYPE_BOOLARRAY => {
            let bit_count = r.u16()? as usize;
            let n = bit_count / 8 + 1;
            let _ = r.take(n)?;
            TagValue::Blob(Vec::new())
        }
        TAGTYPE_STR1..=TAGTYPE_STR16 => {
            let len = (type_byte - TAGTYPE_STR1 + 1) as usize;
            TagValue::Str(r.fixed_string(len)?)
        }
        // eMule 0.60d only accepts STR1..STR16 inline; higher STRn types and
        // every other type fall through to the "unknown" branch with no value
        // bytes consumed. Preserve that behaviour so the stream stays aligned.
        other => TagValue::Unknown(other),
    };
    Ok(WireTag { type_byte: raw, id, name, value })
}

// ----------------------------------------------------------- server.met --

#[derive(Clone, Debug, PartialEq)]
pub struct ServerEntry {
    /// Raw `ServerMet_Struct::ip`; use [`ServerEntry::effective_ip`] for the
    /// eMule in-memory view (dynIP servers are treated as IP 0).
    pub ip: u32,
    pub port: u16,
    pub tag_count: u32,
    pub name: Option<String>,
    /// DynIP hostname retained verbatim; DNS resolution is out of scope.
    pub dyn_ip: Option<String>,
    pub description: Option<String>,
    pub ping: Option<u32>,
    pub failed: Option<u32>,
    pub preference: Option<u32>,
    pub users: Option<u32>,
    pub files: Option<u32>,
    pub max_users: Option<u32>,
    pub soft_files: Option<u32>,
    pub hard_files: Option<u32>,
    pub last_ping: Option<u32>,
    pub version: Option<String>,
    pub udp_flags: Option<u32>,
    pub low_id_users: Option<u32>,
    pub udp_key: Option<u32>,
    pub udp_key_ip: Option<u32>,
    pub tcp_obfuscation_port: Option<u16>,
    pub udp_obfuscation_port: Option<u16>,
    /// Tags eMule would log and ignore.
    pub unknown_tags: Vec<WireTag>,
}

impl ServerEntry {
    fn new(ip: u32, port: u16) -> Self {
        ServerEntry {
            ip,
            port,
            tag_count: 0,
            name: None,
            dyn_ip: None,
            description: None,
            ping: None,
            failed: None,
            preference: None,
            users: None,
            files: None,
            max_users: None,
            soft_files: None,
            hard_files: None,
            last_ping: None,
            version: None,
            udp_flags: None,
            low_id_users: None,
            udp_key: None,
            udp_key_ip: None,
            tcp_obfuscation_port: None,
            udp_obfuscation_port: None,
            unknown_tags: Vec::new(),
        }
    }

    /// `CServer::AddTagFromFile`: `SetDynIP()` also calls `SetIP(0)`.
    pub fn effective_ip(&self) -> u32 {
        if self.dyn_ip.is_some() { 0 } else { self.ip }
    }

    pub fn has_dyn_ip(&self) -> bool {
        self.dyn_ip.is_some()
    }

    fn apply_tag(&mut self, tag: WireTag) {
        let id = tag.id();
        let value = &tag.value;
        match id {
            Some(ST_SERVERNAME) => {
                if self.name.is_none() {
                    self.name = value.as_str().map(str::to_owned);
                }
            }
            Some(ST_DESCRIPTION) => {
                if self.description.is_none() {
                    self.description = value.as_str().map(str::to_owned);
                }
            }
            Some(ST_DYNIP) => {
                if self.dyn_ip.is_none() {
                    self.dyn_ip = value.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
                }
            }
            Some(ST_PING) => self.ping = value.as_u64().map(|v| v as u32),
            Some(ST_FAIL) => self.failed = value.as_u64().map(|v| v as u32),
            Some(ST_PREFERENCE) => self.preference = value.as_u64().map(|v| v as u32),
            Some(ST_MAXUSERS) => self.max_users = value.as_u64().map(|v| v as u32),
            Some(ST_SOFTFILES) => self.soft_files = value.as_u64().map(|v| v as u32),
            Some(ST_HARDFILES) => self.hard_files = value.as_u64().map(|v| v as u32),
            Some(ST_LASTPING) => self.last_ping = value.as_u64().map(|v| v as u32),
            Some(ST_VERSION) => {
                if self.version.is_none() {
                    self.version = match &value {
                        TagValue::Str(s) => Some(s.clone()),
                        TagValue::U32(v) => Some(format!("{}.{:02}", *v >> 16, *v & 0xffff)),
                        _ => None,
                    };
                }
            }
            Some(ST_UDPFLAGS) => self.udp_flags = value.as_u64().map(|v| v as u32),
            Some(ST_LOWIDUSERS) => self.low_id_users = value.as_u64().map(|v| v as u32),
            Some(ST_UDPKEY) => self.udp_key = value.as_u64().map(|v| v as u32),
            Some(ST_UDPKEYIP) => self.udp_key_ip = value.as_u64().map(|v| v as u32),
            Some(ST_TCPPORTOBFUSCATION) => {
                self.tcp_obfuscation_port = value.as_u64().map(|v| v as u16);
            }
            Some(ST_UDPPORTOBFUSCATION) => {
                self.udp_obfuscation_port = value.as_u64().map(|v| v as u16);
            }
            // ST_PORT / ST_IP are asserted integer but never assigned in eMule.
            Some(ST_PORT) | Some(ST_IP) => {}
            _ => {
                // `CmpED2KTagName`: `GetNameID() == 0` also covers textual
                // names, because CTag sets `m_uName = 0` for those.
                if id.unwrap_or(0) == 0 {
                    let key = tag.name.as_deref().unwrap_or("");
                    let slot = if key.eq_ignore_ascii_case("users") {
                        Some(&mut self.users)
                    } else if key.eq_ignore_ascii_case("files") {
                        Some(&mut self.files)
                    } else {
                        None
                    };
                    if let Some(slot) = slot {
                        *slot = value.as_u64().map(|v| v as u32);
                        return;
                    }
                }
                self.unknown_tags.push(tag);
            }
        }
    }
}

/// `CServerList::AddServerMetToList`: `<version u8><count u32>` followed by
/// `count` packed `<ip u32><port u16><tagcount u32>` records and their tags.
pub fn parse_server_met(bytes: &[u8]) -> Result<Vec<ServerEntry>> {
    let mut r = Reader::new(bytes);
    let version = r.u8()?;
    match version {
        SERVERMET_LEGACY | MET_HEADER | MET_HEADER_I64TAGS => {}
        other => return Err(malformed(format!("unsupported server.met version 0x{other:02X}"))),
    }

    let count = r.u32()? as usize;
    if count > MAX_SERVERS {
        return Err(malformed(format!("server count {count} exceeds {MAX_SERVERS}")));
    }
    let mut servers = Vec::with_capacity(count.min(MAX_SERVERS));
    for _ in 0..count {
        let ip = r.u32()?;
        let port = r.u16()?;
        let tag_count = r.u32()? as usize;
        if tag_count > MAX_TAGS {
            return Err(malformed(format!("tag count {tag_count} exceeds {MAX_TAGS}")));
        }
        let mut entry = ServerEntry::new(ip, port);
        entry.tag_count = tag_count as u32;
        for _ in 0..tag_count {
            let tag = parse_tag(&mut r)?;
            entry.apply_tag(tag);
        }
        servers.push(entry);
    }
    // eMule ignores trailing bytes in a server.met file; do the same.
    Ok(servers)
}

// --------------------------------------------------------------- packets --

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub opcode: u8,
    pub payload: Vec<u8>,
}

impl Packet {
    pub fn new(opcode: u8, payload: Vec<u8>) -> Self {
        Packet { opcode, payload }
    }

    /// Complete eD2k frame: `<0xE3><opcode><payload>`.
    pub fn frame(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + self.payload.len());
        out.push(PROT_EDONKEY);
        out.push(self.opcode);
        out.extend_from_slice(&self.payload);
        out
    }
}

/// `OP_GETSERVERLIST` has an empty payload (`Opcodes.h:160`).
pub fn build_get_server_list() -> Packet {
    Packet::new(OP_GETSERVERLIST, Vec::new())
}

// --------------------------------------------------- global search (UDP) --

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalSearchVersion {
    V1,
    V2,
    V3,
}

impl GlobalSearchVersion {
    pub fn opcode(self) -> u8 {
        match self {
            GlobalSearchVersion::V1 => OP_GLOBSEARCHREQ,
            GlobalSearchVersion::V2 => OP_GLOBSEARCHREQ2,
            GlobalSearchVersion::V3 => OP_GLOBSEARCHREQ3,
        }
    }
}

/// `SearchResultsWnd.cpp::OnTimer` (lines 273-309): v3 needs both
/// `EXT_GETFILES` and `LARGEFILES`; otherwise v2 with `EXT_GETFILES`, else
/// v1. A 64-bit tree is only sent to `LARGEFILES` servers (`None` = skip).
pub fn select_global_search_version(udp_flags: u32, packet_uses_64bit: bool) -> Option<GlobalSearchVersion> {
    let large_files = udp_flags & SRV_UDPFLG_LARGEFILES != 0;
    let ext_get_files = udp_flags & SRV_UDPFLG_EXT_GETFILES != 0;
    if ext_get_files && large_files {
        Some(GlobalSearchVersion::V3)
    } else if packet_uses_64bit && !large_files {
        None
    } else if ext_get_files {
        Some(GlobalSearchVersion::V2)
    } else {
        Some(GlobalSearchVersion::V1)
    }
}

fn search_packet(opcode: u8, serialized_tree: &[u8]) -> Result<Packet> {
    // `DoNewEd2kSearch` rejects an empty search tree (`data.GetLength() == 0`).
    if serialized_tree.is_empty() {
        return Err(malformed("empty serialized search tree"));
    }
    Ok(Packet::new(opcode, serialized_tree.to_vec()))
}

/// `OP_GLOBSEARCHREQ (0x98)`: payload is the serialized search tree verbatim.
pub fn build_global_search_req_v1(serialized_tree: &[u8]) -> Result<Packet> {
    search_packet(OP_GLOBSEARCHREQ, serialized_tree)
}

/// `OP_GLOBSEARCHREQ2 (0x92)`: payload is the serialized search tree verbatim.
pub fn build_global_search_req_v2(serialized_tree: &[u8]) -> Result<Packet> {
    search_packet(OP_GLOBSEARCHREQ2, serialized_tree)
}

/// `OP_GLOBSEARCHREQ3 (0x90)`: `<u32 1><u8 0x89><u8 0x0E><u8 0x01>` + tree.
/// The tag is `CTag(CT_SERVER_UDPSEARCH_FLAGS, 1).WriteNewEd2kTag()`, whose
/// compact minimal encoding for value 1 is `TAGTYPE_UINT8|0x80, 0x0E, 0x01`.
pub fn build_global_search_req_v3(serialized_tree: &[u8]) -> Result<Packet> {
    if serialized_tree.is_empty() {
        return Err(malformed("empty serialized search tree"));
    }
    let mut payload = Vec::with_capacity(7 + serialized_tree.len());
    payload.extend_from_slice(&1u32.to_le_bytes());
    payload.push(TAGTYPE_UINT8 | 0x80);
    payload.push(CT_SERVER_UDPSEARCH_FLAGS);
    payload.push(SRVCAP_UDP_NEWTAGS_LARGEFILES);
    payload.extend_from_slice(serialized_tree);
    Ok(Packet::new(OP_GLOBSEARCHREQ3, payload))
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchResult {
    /// MD4 file hash from `CSearchFile::CSearchFile`.
    pub file_id: [u8; 16],
    /// Server-reported client ID (a candidate source, not verified).
    pub client_id: u32,
    pub port: u16,
    pub tags: Vec<WireTag>,
}

impl SearchResult {
    fn parse(r: &mut Reader<'_>) -> Result<Self> {
        let file_id = r.hash16()?;
        let client_id = r.u32()?;
        let port = r.u16()?;
        let tag_count = r.u32()? as usize;
        if tag_count > MAX_TAGS {
            return Err(malformed(format!("search result tag count {tag_count} exceeds {MAX_TAGS}")));
        }
        let mut tags = Vec::with_capacity(tag_count.min(MAX_TAGS));
        for _ in 0..tag_count {
            tags.push(parse_tag(r)?);
        }
        Ok(SearchResult { file_id, client_id, port, tags })
    }

    pub fn name(&self) -> Option<&str> {
        self.tags
            .iter()
            .find(|t| t.id() == Some(FT_FILENAME))
            .and_then(WireTag::as_str)
    }

    pub fn size(&self) -> Option<u64> {
        let lo = self
            .tags
            .iter()
            .find(|t| t.id() == Some(FT_FILESIZE))
            .and_then(WireTag::as_u64)?;
        let hi = self
            .tags
            .iter()
            .find(|t| t.id() == Some(FT_FILESIZE_HI))
            .and_then(WireTag::as_u64)
            .unwrap_or(0);
        Some(lo | (hi << 32))
    }

    pub fn sources(&self) -> Option<u32> {
        self.tags
            .iter()
            .find(|t| t.id() == Some(FT_SOURCES))
            .and_then(WireTag::as_u64)
            .map(|v| v as u32)
    }
}

const FT_FILENAME: u8 = 0x01;
const FT_FILESIZE: u8 = 0x02;
const FT_SOURCES: u8 = 0x15;
const FT_FILESIZE_HI: u8 = 0x3A;

#[derive(Clone, Debug, PartialEq)]
pub struct GlobalSearchResults {
    pub results: Vec<SearchResult>,
    /// Bytes after the last complete result (e.g. a trailing `more` flag).
    pub trailing: Vec<u8>,
}

/// Basic `OP_GLOBSEARCHRES (0x99)` decoder: back-to-back `CSearchFile`
/// records, optionally separated by another `<0xE3 0x99>` frame header.
pub fn parse_global_search_res(payload: &[u8]) -> Result<GlobalSearchResults> {
    let mut r = Reader::new(payload);
    let mut results = Vec::new();
    let mut expect_header = false;
    loop {
        if r.remaining() == 0 {
            break;
        }
        if expect_header {
            let protocol = r.u8()?;
            let opcode = r.u8()?;
            if protocol != PROT_EDONKEY || opcode != OP_GLOBSEARCHRES {
                // `UDPSocket.cpp` rewinds and stops on a foreign header.
                r.pos -= 2;
                break;
            }
        }
        if results.len() >= MAX_RESULTS {
            return Err(malformed(format!("result count exceeds {MAX_RESULTS}")));
        }
        results.push(SearchResult::parse(&mut r)?);
        if r.starts_with(&[PROT_EDONKEY, OP_GLOBSEARCHRES]) {
            expect_header = true;
        } else {
            break;
        }
    }
    let trailing = if r.remaining() == 0 {
        Vec::new()
    } else {
        r.take(r.remaining())?.to_vec()
    };
    Ok(GlobalSearchResults { results, trailing })
}

// ------------------------------------------------------- UDP stat (0x96) --

/// `0x55AA0000 + random_u16`; addition equals OR because the low half is the
/// random value and the high half is the fixed `0x55AA` prefix.
pub fn make_udp_challenge(random_u16: u16) -> u32 {
    0x55AA_0000 | u32::from(random_u16)
}

/// `new Packet(OP_GLOBSERVSTATREQ, 4)` + `PokeUInt32(challenge)`.
pub fn build_udp_stat_req(challenge: u32) -> Packet {
    Packet::new(OP_GLOBSERVSTATREQ, challenge.to_le_bytes().to_vec())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UdpStatResponse {
    pub challenge: u32,
    pub users: u32,
    pub files: u32,
    pub max_users: Option<u32>,
    pub soft_files: Option<u32>,
    pub hard_files: Option<u32>,
    pub udp_flags: u32,
    pub low_id_users: u32,
    pub udp_obfuscation_port: u16,
    pub tcp_obfuscation_port: u16,
    pub udp_key: u32,
    pub raw_len: usize,
}

impl UdpStatResponse {
    /// `UDPSocket.cpp`: answers with an unexpected ID are dropped.
    pub fn challenge_matches(&self, expected: u32) -> bool {
        self.challenge == expected
    }

    pub fn supports_ext_get_files(&self) -> bool {
        self.udp_flags & SRV_UDPFLG_EXT_GETFILES != 0
    }

    pub fn supports_large_files_udp(&self) -> bool {
        self.udp_flags & SRV_UDPFLG_LARGEFILES != 0
    }

    pub fn supports_udp_obfuscation(&self) -> bool {
        self.udp_flags & SRV_UDPFLG_UDPOBFUSCATION != 0
    }

    pub fn supports_tcp_obfuscation(&self) -> bool {
        self.udp_flags & SRV_UDPFLG_TCPOBFUSCATION != 0
    }
}

/// `UDPSocket.cpp::ProcessPacket`, `OP_GLOBSERVSTATRES` (lines 314-405).
/// Optional fields are present only when the payload reaches their offset;
/// absent flags/key/ports are zero, exactly as eMule initialises them.
pub fn parse_udp_stat_res(payload: &[u8]) -> Result<UdpStatResponse> {
    if payload.len() < 12 {
        return Err(malformed(format!(
            "OP_GLOBSERVSTATRES needs >= 12 B, got {}",
            payload.len()
        )));
    }
    let raw_len = payload.len();
    let mut r = Reader::new(payload);
    let challenge = r.u32()?;
    let users = r.u32()?;
    let files = r.u32()?;
    let max_users = if raw_len >= 16 { Some(r.u32()?) } else { None };
    let soft_files = if raw_len >= 24 { Some(r.u32()?) } else { None };
    let hard_files = if raw_len >= 24 { Some(r.u32()?) } else { None };
    let udp_flags = if raw_len >= 28 { r.u32()? } else { 0 };
    let low_id_users = if raw_len >= 32 { r.u32()? } else { 0 };
    let (udp_obfuscation_port, tcp_obfuscation_port, udp_key) = if raw_len >= 40 {
        (r.u16()?, r.u16()?, r.u32()?)
    } else {
        (0, 0, 0)
    };
    Ok(UdpStatResponse {
        challenge,
        users,
        files,
        max_users,
        soft_files,
        hard_files,
        udp_flags,
        low_id_users,
        udp_obfuscation_port,
        tcp_obfuscation_port,
        udp_key,
        raw_len,
    })
}

// ---------------------------------------------------- query more (0x21) --

/// `SearchResultsWnd.cpp::SearchMore`: empty `OP_QUERY_MORE_RESULT` packet.
pub fn build_query_more_result() -> Packet {
    Packet::new(OP_QUERY_MORE_RESULT, Vec::new())
}

/// `m_iSentMoreReq` from `SearchResultsWnd.cpp`: reset on each new search,
/// capped at `MAX_MORE_SEARCH_REQ` (5) by the "More" button in `OnTimer`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoreRequestTracker {
    sent: u8,
}

impl MoreRequestTracker {
    pub fn new() -> Self {
        MoreRequestTracker::default()
    }

    pub fn sent(&self) -> u8 {
        self.sent
    }

    pub fn can_request(&self) -> bool {
        self.sent < MAX_MORE_SEARCH_REQ
    }

    /// Returns `None` at the cap, without emitting an opcode.
    pub fn try_request(&mut self) -> Option<Packet> {
        if !self.can_request() {
            return None;
        }
        self.sent += 1;
        Some(build_query_more_result())
    }

    /// `m_iSentMoreReq = 0` in `DoNewEd2kSearch`.
    pub fn reset(&mut self) {
        self.sent = 0;
    }
}

// ------------------------------------------- server list / ident packets --

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpPort {
    pub ip: u32,
    pub port: u16,
}

/// `ServerSocket.cpp::OP_SERVERLIST`: `<count u8>(<ip u32><port u16>)*`.
pub fn parse_server_list_packet(payload: &[u8]) -> Result<Vec<IpPort>> {
    let mut r = Reader::new(payload);
    let count = r.u8()? as usize;
    if 1 + count * 6 > payload.len() {
        return Err(malformed("OP_SERVERLIST payload shorter than count"));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(IpPort { ip: r.u32()?, port: r.u16()? });
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServerIdent {
    pub hash: [u8; 16],
    pub ip: u32,
    pub port: u16,
    pub tags: Vec<WireTag>,
}

/// `ServerSocket.cpp::OP_SERVERIDENT`: `<hash16><ip u32><port u16>
/// <tagcount u32><tag>...` (minimum 26 bytes).
pub fn parse_server_ident(payload: &[u8]) -> Result<ServerIdent> {
    let mut r = Reader::new(payload);
    let hash = r.hash16()?;
    let ip = r.u32()?;
    let port = r.u16()?;
    let tag_count = r.u32()? as usize;
    if tag_count > MAX_TAGS {
        return Err(malformed(format!("ident tag count {tag_count} exceeds {MAX_TAGS}")));
    }
    let mut tags = Vec::with_capacity(tag_count.min(MAX_TAGS));
    for _ in 0..tag_count {
        tags.push(parse_tag(&mut r)?);
    }
    Ok(ServerIdent { hash, ip, port, tags })
}

// --------------------------------------------------------------- tests --

#[cfg(test)]
mod tests {
    use super::*;

    fn le16(v: u16) -> [u8; 2] {
        v.to_le_bytes()
    }

    fn le32(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    /// Old-style special-ID tag: `<type u8><u16 1><id u8>` + value bytes.
    fn old_tag(id: u8, value_type: u8, value: &[u8]) -> Vec<u8> {
        let mut out = vec![value_type];
        out.extend_from_slice(&le16(1));
        out.push(id);
        out.extend_from_slice(value);
        out
    }

    /// Compact new-style tag: `<type|0x80 u8><id u8>` + value bytes.
    fn new_tag(id: u8, value_type: u8, value: &[u8]) -> Vec<u8> {
        let mut out = vec![value_type | 0x80, id];
        out.extend_from_slice(value);
        out
    }

    fn string_tag_bytes(id: u8, value: &[u8]) -> Vec<u8> {
        let mut v = le16(value.len() as u16).to_vec();
        v.extend_from_slice(value);
        old_tag(id, TAGTYPE_STRING, &v)
    }

    #[test]
    fn met_header_0e_and_0f_are_both_accepted() {
        // Vector is hand-written from ServerMet_Struct + CTag::WriteTagToFile.
        let mut body = Vec::new();
        body.extend_from_slice(&le32(1)); // server count
        body.extend_from_slice(&le32(0x0A00_0001)); // ip 10.0.0.1
        body.extend_from_slice(&le16(4665)); // port
        body.extend_from_slice(&le32(1)); // tag count
        body.extend_from_slice(&string_tag_bytes(ST_SERVERNAME, b"test"));

        for header in [SERVERMET_LEGACY, MET_HEADER, MET_HEADER_I64TAGS] {
            let mut met = vec![header];
            met.extend_from_slice(&body);
            let servers = parse_server_met(&met).expect("valid server.met");
            assert_eq!(servers.len(), 1);
            assert_eq!(servers[0].ip, 0x0A00_0001);
            assert_eq!(servers[0].port, 4665);
            assert_eq!(servers[0].tag_count, 1);
            assert_eq!(servers[0].name.as_deref(), Some("test"));
        }

        let mut bad = vec![0x7F];
        bad.extend_from_slice(&body);
        assert!(parse_server_met(&bad).is_err());
    }

    #[test]
    fn dyn_ip_tag_is_kept_as_string_and_ip_is_zero() {
        // eMule writes IP 0 for dynIP servers and a ST_DYNIP string tag.
        let hostname = b"dyn.example";
        let mut met = vec![MET_HEADER];
        met.extend_from_slice(&le32(1));
        met.extend_from_slice(&le32(0)); // dynIP servers carry IP 0
        met.extend_from_slice(&le16(4712));
        met.extend_from_slice(&le32(2));
        met.extend_from_slice(&string_tag_bytes(ST_SERVERNAME, b"dynserv"));
        met.extend_from_slice(&string_tag_bytes(ST_DYNIP, hostname));

        let servers = parse_server_met(&met).unwrap();
        assert_eq!(servers[0].dyn_ip.as_deref(), Some("dyn.example"));
        assert!(servers[0].has_dyn_ip());
        assert_eq!(servers[0].effective_ip(), 0);
        assert_eq!(servers[0].name.as_deref(), Some("dynserv"));
    }

    #[test]
    fn udp_key_and_obfuscation_port_tags_are_parsed() {
        // WriteTagToFile emits UINT32 values even for the u16 obfuscation
        // ports; AddTagFromFile truncates them with (uint16)GetInt().
        let mut met = vec![MET_HEADER_I64TAGS];
        met.extend_from_slice(&le32(1));
        met.extend_from_slice(&le32(0x7F00_0001));
        met.extend_from_slice(&le16(4665));
        met.extend_from_slice(&le32(4));
        met.extend_from_slice(&new_tag(ST_UDPKEY, TAGTYPE_UINT32, &le32(0x1234_5678)));
        met.extend_from_slice(&new_tag(ST_UDPKEYIP, TAGTYPE_UINT32, &le32(0xABCD_0001)));
        met.extend_from_slice(&old_tag(ST_TCPPORTOBFUSCATION, TAGTYPE_UINT32, &le32(0x1AAA)));
        met.extend_from_slice(&old_tag(ST_UDPPORTOBFUSCATION, TAGTYPE_UINT32, &le32(0x1BBB)));

        let servers = parse_server_met(&met).unwrap();
        let s = &servers[0];
        assert_eq!(s.udp_key, Some(0x1234_5678));
        assert_eq!(s.udp_key_ip, Some(0xABCD_0001));
        assert_eq!(s.tcp_obfuscation_port, Some(0x1AAA));
        assert_eq!(s.udp_obfuscation_port, Some(0x1BBB));
        assert!(s.unknown_tags.is_empty());
    }

    #[test]
    fn unknown_tag_type_is_skipped_without_misaligning_following_tags() {
        // eMule's CTag ctor consumes no value for an unknown type; test that
        // the next tag still lands on its own bytes.
        let mut met = vec![MET_HEADER];
        met.extend_from_slice(&le32(1));
        met.extend_from_slice(&le32(1));
        met.extend_from_slice(&le16(1));
        met.extend_from_slice(&le32(2));
        met.extend_from_slice(&new_tag(0x77, 0x7E, &[])); // unknown type
        met.extend_from_slice(&new_tag(ST_UDPKEY, TAGTYPE_UINT32, &le32(0x55AA_1234)));
        let servers = parse_server_met(&met).unwrap();
        assert_eq!(servers[0].udp_key, Some(0x55AA_1234));
        assert_eq!(servers[0].unknown_tags.len(), 1);
    }

    #[test]
    fn inline_string_and_named_users_files_tags_are_decoded() {
        // TAGTYPE_STR3 (0x13) is an inline 3-byte string with no length field;
        // "users"/"files" are old-style named tags with special ID 0.
        let mut met = vec![MET_HEADER];
        met.extend_from_slice(&le32(1));
        met.extend_from_slice(&le32(0x0100_0001));
        met.extend_from_slice(&le16(80));
        met.extend_from_slice(&le32(3));
        met.extend_from_slice(&new_tag(ST_DESCRIPTION, TAGTYPE_STR1 + 2, b"abc"));
        let mut named = vec![TAGTYPE_UINT32];
        named.extend_from_slice(&le16(5));
        named.extend_from_slice(b"users");
        named.extend_from_slice(&le32(17));
        met.extend_from_slice(&named);
        let mut named = vec![TAGTYPE_UINT32];
        named.extend_from_slice(&le16(5));
        named.extend_from_slice(b"files");
        named.extend_from_slice(&le32(23));
        met.extend_from_slice(&named);

        let servers = parse_server_met(&met).unwrap();
        assert_eq!(servers[0].description.as_deref(), Some("abc"));
        assert_eq!(servers[0].users, Some(17));
        assert_eq!(servers[0].files, Some(23));
        assert!(servers[0].unknown_tags.is_empty());
    }

    #[test]
    fn global_search_builders_select_the_three_opcodes() {
        let tree = [0x01, 0x05, 0x00, b'h', b'e', b'l', b'l', b'o'];
        let v1 = build_global_search_req_v1(&tree).unwrap();
        let v2 = build_global_search_req_v2(&tree).unwrap();
        let v3 = build_global_search_req_v3(&tree).unwrap();
        assert_eq!(v1.opcode, OP_GLOBSEARCHREQ);
        assert_eq!(v2.opcode, OP_GLOBSEARCHREQ2);
        assert_eq!(v3.opcode, OP_GLOBSEARCHREQ3);
        assert_eq!(v1.payload, tree);
        assert_eq!(v2.payload, tree);
        assert_eq!(
            v3.payload,
            [&le32(1)[..], &[0x89, 0x0E, 0x01][..], &tree[..]].concat()
        );
        assert_eq!(v3.frame()[..2], [PROT_EDONKEY, OP_GLOBSEARCHREQ3]);

        assert!(build_global_search_req_v1(&[]).is_err());
        assert!(build_global_search_req_v3(&[]).is_err());

        let ext = SRV_UDPFLG_EXT_GETFILES;
        let large = SRV_UDPFLG_LARGEFILES;
        assert_eq!(select_global_search_version(ext | large, false), Some(GlobalSearchVersion::V3));
        assert_eq!(select_global_search_version(ext, false), Some(GlobalSearchVersion::V2));
        assert_eq!(select_global_search_version(0, false), Some(GlobalSearchVersion::V1));
        assert_eq!(select_global_search_version(0, true), None);
        assert_eq!(select_global_search_version(ext, false).unwrap().opcode(), 0x92);
    }

    #[test]
    fn global_search_res_parses_hash_client_and_tags() {
        // CSearchFile: hash16 + client_id u32 + port u16 + tagcount u32 + tags.
        let mut payload = vec![0x11u8; 16];
        payload.extend_from_slice(&le32(0x0A00_0002));
        payload.extend_from_slice(&le16(4665));
        payload.extend_from_slice(&le32(2));
        payload.extend_from_slice(&string_tag_bytes(FT_FILENAME, b"a.bin"));
        payload.extend_from_slice(&new_tag(FT_FILESIZE, TAGTYPE_UINT32, &le32(1234)));

        let parsed = parse_global_search_res(&payload).unwrap();
        assert_eq!(parsed.results.len(), 1);
        assert_eq!(parsed.results[0].file_id, [0x11; 16]);
        assert_eq!(parsed.results[0].client_id, 0x0A00_0002);
        assert_eq!(parsed.results[0].port, 4665);
        assert_eq!(parsed.results[0].name(), Some("a.bin"));
        assert_eq!(parsed.results[0].size(), Some(1234));
        assert!(parsed.trailing.is_empty());
    }

    #[test]
    fn udp_stat_request_and_response_match_source_layout() {
        let challenge = make_udp_challenge(0x1234);
        assert_eq!(challenge, 0x55AA_1234);
        let req = build_udp_stat_req(challenge);
        assert_eq!(req.opcode, OP_GLOBSERVSTATREQ);
        assert_eq!(req.payload, le32(challenge));

        // 40-byte response: challenge/users/files/maxusers/soft/hard/flags/
        // lowid/udp_obf/tcp_obf/udpkey.
        let mut res = le32(challenge).to_vec();
        res.extend_from_slice(&le32(30));
        res.extend_from_slice(&le32(400));
        res.extend_from_slice(&le32(50));
        res.extend_from_slice(&le32(11));
        res.extend_from_slice(&le32(22));
        let flags = SRV_UDPFLG_EXT_GETFILES | SRV_UDPFLG_LARGEFILES | SRV_UDPFLG_UDPOBFUSCATION;
        res.extend_from_slice(&le32(flags));
        res.extend_from_slice(&le32(7));
        res.extend_from_slice(&le16(0x1BBB));
        res.extend_from_slice(&le16(0x1AAA));
        res.extend_from_slice(&le32(0xDEAD_BEEF));

        let stat = parse_udp_stat_res(&res).unwrap();
        assert_eq!(stat.raw_len, 40);
        assert!(stat.challenge_matches(challenge));
        assert_eq!(stat.users, 30);
        assert_eq!(stat.files, 400);
        assert_eq!(stat.max_users, Some(50));
        assert_eq!(stat.soft_files, Some(11));
        assert_eq!(stat.hard_files, Some(22));
        assert_eq!(stat.udp_flags, flags);
        assert!(stat.supports_ext_get_files());
        assert!(stat.supports_large_files_udp());
        assert!(stat.supports_udp_obfuscation());
        assert!(!stat.supports_tcp_obfuscation());
        assert_eq!(stat.low_id_users, 7);
        assert_eq!(stat.udp_obfuscation_port, 0x1BBB);
        assert_eq!(stat.tcp_obfuscation_port, 0x1AAA);
        assert_eq!(stat.udp_key, 0xDEAD_BEEF);

        // Minimum 12-byte response leaves all optional fields zero.
        let short = parse_udp_stat_res(&res[..12]).unwrap();
        assert_eq!(short.max_users, None);
        assert_eq!(short.udp_flags, 0);
        assert_eq!(short.udp_key, 0);
        assert!(parse_udp_stat_res(&res[..11]).is_err());
        assert!(!short.challenge_matches(challenge + 1));
    }

    #[test]
    fn query_more_is_empty_and_capped_at_five() {
        let packet = build_query_more_result();
        assert_eq!(packet.opcode, OP_QUERY_MORE_RESULT);
        assert!(packet.payload.is_empty());
        assert_eq!(packet.frame(), vec![PROT_EDONKEY, OP_QUERY_MORE_RESULT]);

        let mut tracker = MoreRequestTracker::new();
        for i in 1..=MAX_MORE_SEARCH_REQ {
            let sent = tracker.try_request().unwrap();
            assert_eq!(sent.opcode, OP_QUERY_MORE_RESULT);
            assert_eq!(tracker.sent(), i);
        }
        assert!(!tracker.can_request());
        assert!(tracker.try_request().is_none());
        assert_eq!(tracker.sent(), 5);
        tracker.reset();
        assert_eq!(tracker.sent(), 0);
        assert!(tracker.can_request());
    }

    #[test]
    fn server_list_and_ident_packets_follow_opcode_layouts() {
        let mut list = vec![2u8];
        list.extend_from_slice(&le32(0x0102_0304));
        list.extend_from_slice(&le16(4665));
        list.extend_from_slice(&le32(0x0506_0708));
        list.extend_from_slice(&le16(4712));
        let peers = parse_server_list_packet(&list).unwrap();
        assert_eq!(peers.len(), 2);
        assert_eq!(peers[0], IpPort { ip: 0x0102_0304, port: 4665 });
        assert_eq!(peers[1], IpPort { ip: 0x0506_0708, port: 4712 });
        assert!(parse_server_list_packet(&list[..8]).is_err());

        let mut ident = vec![0x2Au8; 16];
        ident.extend_from_slice(&le32(0x7F00_0001));
        ident.extend_from_slice(&le16(4665));
        ident.extend_from_slice(&le32(1));
        ident.extend_from_slice(&string_tag_bytes(ST_DESCRIPTION, b"abc"));
        let parsed = parse_server_ident(&ident).unwrap();
        assert_eq!(parsed.hash, [0x2A; 16]);
        assert_eq!(parsed.port, 4665);
        assert_eq!(parsed.tags[0].id(), Some(ST_DESCRIPTION));
    }
}
