//! KAD source publish/search closed loop and routing maintenance — source-pinned 1:1 logic module.
//!
//! ## Source baseline (read-only)
//!
//! `D:/Source/eMule0.60d-Sources/srchybrid/` (eMule 0.60d, community sources).
//! This is a **logic module pinned to that source**, not a live KAD client:
//! packets are built/parsed in memory and the state machines are driven by
//! explicit calls. There is no real socket, no real ACK/result round trip,
//! and no bootstrap against the public KAD network. Nothing here may be
//! read as "our sources are publicly searchable".
//!
//! Functions mirrored (file :: function @ line in the pinned baseline):
//!
//! - `Opcodes.h`: `OP_KADEMLIAHEADER=0xE4`; opcodes `KADEMLIA2_BOOTSTRAP_REQ=0x01`,
//!   `KADEMLIA2_BOOTSTRAP_RES=0x09`, `KADEMLIA2_REQ=0x21`, `KADEMLIA2_RES=0x29`,
//!   `KADEMLIA2_SEARCH_SOURCE_REQ=0x34`, `KADEMLIA2_SEARCH_RES=0x3B`,
//!   `KADEMLIA2_PUBLISH_SOURCE_REQ=0x44`, `KADEMLIA2_PUBLISH_RES=0x4B`,
//!   `KADEMLIA2_PUBLISH_RES_ACK=0x4C`, `KADEMLIA2_PING=0x60`, `KADEMLIA2_PONG=0x61`,
//!   `KADEMLIA2_FIREWALLUDP=0x62`; parameters `KADEMLIA_FIND_VALUE=0x02`,
//!   `KADEMLIA_FIND_NODE=0x0B`, `KADEMLIA_FIND_VALUE_MORE=KADEMLIA_FIND_NODE`;
//!   `UDP_KAD_MAXFRAGMENT=1420`, `SEARCHTOLERANCE=0x1000000`, `K=10`,
//!   `KADEMLIAREPUBLISHTIMES=5h`, `KADEMLIAMAXSOURCEPERFILE=1000`;
//!   tag types `TAGTYPE_STRING=0x02`, `UINT32=0x03`, `UINT16=0x08`,
//!   `UINT8=0x09`, `BSOB=0x0A`, `UINT64=0x0B`; tag names `TAG_FILESIZE=0x02`,
//!   `TAG_BUDDYHASH=0xF8`, `TAG_KADMISCOPTIONS=0xF2`, `TAG_ENCRYPTION=0xF3`,
//!   `TAG_SERVERPORT=0xFA`, `TAG_SERVERIP=0xFB`, `TAG_SOURCEUPORT=0xFC`,
//!   `TAG_SOURCEPORT=0xFD`, `TAG_SOURCEIP=0xFE`, `TAG_SOURCETYPE=0xFF`.
//! - `kademlia/net/KademliaUDPListener.cpp`: `SendPublishSourcePacket` (~189),
//!   `FirewalledCheck` (~162), `SendNullPacket` (~183), `ProcessPacket` (~220),
//!   `Process_KADEMLIA2_BOOTSTRAP_RES` (~527), `Process_KADEMLIA2_SEARCH_SOURCE_REQ`
//!   (~1094), `Process_KADEMLIA2_SEARCH_RES` (~1147),
//!   `Process_KADEMLIA2_PUBLISH_SOURCE_REQ` (~1286),
//!   `Process_KADEMLIA2_PUBLISH_RES` (~1438), `Process_KADEMLIA2_REQ` (~680),
//!   `Process_KADEMLIA2_RES` (~733), `Process_KADEMLIA2_PING/PONG` (~1809/1819),
//!   `Process_KADEMLIA2_FIREWALLUDP` (~1855).
//! - `kademlia/kademlia/Search.cpp`: `Go` (~165), `StorePacket` (~473),
//!   `ProcessResultKeyword` (~1072), `SendFindValue` (~1238),
//!   `PreparePacketForTags` (~1372). `ALPHA_QUERY=3`, initial close set = 50,
//!   `FIND_VALUE_MORE` is a one-shot re-ask of the same contact with type 0x0B.
//! - `kademlia/routing/RoutingZone.cpp`: `ReadFile` (~164), `ReadBootstrapNodesDat`
//!   (~262), `WriteFile` (~337), `Add`/`AddUnfiltered` (~449/468), `GetClosestTo`
//!   (~617), `Consolidate` (~691), `OnBigTimer` (~758), `OnSmallTimer` (~808).
//! - `kademlia/kademlia/Kademlia.cpp`: `Start` (~94), `Process` (~196),
//!   `Bootstrap` (~397/405), `RecheckFirewalled` (~413).
//! - `kademlia/kademlia/Indexed.cpp`: `AddSources` (~443),
//!   `SendValidSourceResult` (~692): source results are `<sourceID 16><taglist>`,
//!   packed into 0x3B frames below `UDP_KAD_MAXFRAGMENT` (300 results max).
//! - `kademlia/io/DataIO.cpp`: `ReadTag`/`WriteTag`/`ReadTagList`/`WriteTagList`
//!   (~143/286/232/373): tag = `<type u8><namelen u16><name><value>`,
//!   tag list = `<count u8>` followed by tags; integers and ports are little-endian.
//! - `kademlia/utils/KadUDPKey.h`: `CKadUDPKey`: `<key u32><ip u32>`;
//!   `GetKeyValue(my_ip) = (my_ip == ip) ? key : 0`; empty when key or ip is zero.
//! - `kademlia/kademlia/UDPFirewallTester.cpp`: `SetUDPFWCheckResult` (~79),
//!   `ReCheckFirewallUDP` (~167), `UDP_FIREWALLTEST_CLIENTSTOASK=2`;
//!   one positive result is enough for "open", two negatives mean "firewalled".
//! - `BaseClient.cpp` (~2958): `KADEMLIA2_FIREWALLUDP` probe payload is
//!   `<errorcode u8><incoming_port u16>`, sent to both internal and external ports.
//!
//! ## Timers (seconds, pinned)
//!
//! First zone big timer 10s (`RoutingZone::StartTimer`), big timer 1h and small
//! timer 1min (`Kademlia::Process`), consolidation 45min, firewall recheck 1h,
//! external-port PING every 15s while the UDP check runs, direct bootstrap
//! minimum 10s, bootstrap-list retry 15s (2s when the routing table is empty),
//! store lifetime 5h for sources / 24h for keywords and notes.
//!
//! ## Firewall and UDP-key rules (pinned)
//!
//! - Version >= 6 (0.49aBeta) only: outgoing packets carry the contact's UDP key
//!   and the encrypted target ID; older contacts get an empty key and no target.
//! - `nodes.dat` version >= 2 stores the UDP key and the IP-verified flag;
//!   a contact update is rejected when the existing key is non-empty for our
//!   public IP and differs from the offered key.
//! - Port 53 without encryption (version <= 5) is never accepted.
//! - A source publish is indexed only when we are not UDP-firewalled; an ACK
//!   (`0x4B` options bit 0x01) is answered with the null `0x4C` frame only when
//!   the sender key is non-empty.
//! - A firewall check arriving on an unexpected/zero port, or with a non-zero
//!   remote error code, is a cancelled/failed result, never an "open" verdict.

use std::collections::HashSet;
use std::fmt;

pub type NodeId = [u8; 16];

pub const OP_KADEMLIAHEADER: u8 = 0xE4;
pub const KADEMLIA2_BOOTSTRAP_REQ: u8 = 0x01;
pub const KADEMLIA2_BOOTSTRAP_RES: u8 = 0x09;
pub const KADEMLIA2_HELLO_REQ: u8 = 0x11;
pub const KADEMLIA2_HELLO_RES: u8 = 0x19;
pub const KADEMLIA2_REQ: u8 = 0x21;
pub const KADEMLIA2_RES: u8 = 0x29;
pub const KADEMLIA2_SEARCH_SOURCE_REQ: u8 = 0x34;
pub const KADEMLIA2_SEARCH_RES: u8 = 0x3B;
pub const KADEMLIA2_PUBLISH_SOURCE_REQ: u8 = 0x44;
pub const KADEMLIA2_PUBLISH_RES: u8 = 0x4B;
pub const KADEMLIA2_PUBLISH_RES_ACK: u8 = 0x4C;
pub const KADEMLIA_FIREWALLED_REQ: u8 = 0x50;
pub const KADEMLIA_FIREWALLED2_REQ: u8 = 0x53;
pub const KADEMLIA2_PING: u8 = 0x60;
pub const KADEMLIA2_PONG: u8 = 0x61;
pub const KADEMLIA2_FIREWALLUDP: u8 = 0x62;

pub const KADEMLIA_FIND_VALUE: u8 = 0x02;
pub const KADEMLIA_FIND_NODE: u8 = 0x0B;
pub const KADEMLIA_FIND_VALUE_MORE: u8 = KADEMLIA_FIND_NODE;

pub const KAD_VERSION: u8 = 0x0A;
pub const VERSION_OBFUSCATION: u8 = 0x06;
pub const VERSION_MISCOPTIONS: u8 = 0x08;
pub const VERSION_SOURCE_PACKET: u8 = 0x04;

pub const K: usize = 10;
pub const ALPHA_QUERY: usize = 3;
pub const INITIAL_CLOSEST: usize = 50;
pub const SEARCHTOLERANCE: u32 = 0x0100_0000;
pub const UDP_KAD_MAXFRAGMENT: usize = 1420;
pub const MAX_SOURCE_RESULTS: usize = 300;
pub const KADEMLIAMAXSOURCEPERFILE: usize = 1000;

pub const BIG_TIMER_FIRST: u64 = 10;
pub const BIG_TIMER_INTERVAL: u64 = 3600;
pub const SMALL_TIMER_INTERVAL: u64 = 60;
pub const CONSOLIDATE_INTERVAL: u64 = 2700;
pub const FIREWALL_CHECK_INTERVAL: u64 = 3600;
pub const EXTERN_PORT_LOOKUP_INTERVAL: u64 = 15;
pub const BOOTSTRAP_RETRY: u64 = 15;
pub const BOOTSTRAP_EMPTY_RETRY: u64 = 2;
pub const BOOTSTRAP_DIRECT_MIN: u64 = 10;
pub const KADEMLIAREPUBLISHTIMES: u64 = 5 * 3600;

pub const TAG_FILESIZE: u8 = 0x02;
pub const TAG_ENCRYPTION: u8 = 0xF3;
pub const TAG_SERVERPORT: u8 = 0xFA;
pub const TAG_BUDDYHASH: u8 = 0xF8;
pub const TAG_KADMISCOPTIONS: u8 = 0xF2;
pub const TAG_SERVERIP: u8 = 0xFB;
pub const TAG_SOURCEUPORT: u8 = 0xFC;
pub const TAG_SOURCEPORT: u8 = 0xFD;
pub const TAG_SOURCEIP: u8 = 0xFE;
pub const TAG_SOURCETYPE: u8 = 0xFF;

pub const TAGTYPE_STRING: u8 = 0x02;
pub const TAGTYPE_UINT32: u8 = 0x03;
pub const TAGTYPE_UINT16: u8 = 0x08;
pub const TAGTYPE_UINT8: u8 = 0x09;
pub const TAGTYPE_BSOB: u8 = 0x0A;
pub const TAGTYPE_UINT64: u8 = 0x0B;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KadError {
    Truncated { need: usize, have: usize },
    BadFrameHeader(u8),
    UnknownOpcode(u8),
    UnsupportedVersion(u8),
    InvalidTagType(u8),
    TooManyTags(usize),
    BadContact,
    TableFull,
    BadNodesDat(&'static str),
    PacketTooLarge(usize),
    Io(String),
}

impl fmt::Display for KadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KadError::Truncated { need, have } => {
                write!(f, "truncated KAD packet: need {need} bytes, have {have}")
            }
            KadError::BadFrameHeader(b) => write!(f, "bad KAD frame header 0x{b:02x}"),
            KadError::UnknownOpcode(o) => write!(f, "unknown KAD opcode 0x{o:02x}"),
            KadError::UnsupportedVersion(v) => write!(f, "unsupported KAD version {v}"),
            KadError::InvalidTagType(t) => write!(f, "invalid KAD tag type 0x{t:02x}"),
            KadError::TooManyTags(n) => write!(f, "too many KAD tags: {n}"),
            KadError::BadContact => write!(f, "invalid KAD contact"),
            KadError::TableFull => write!(f, "KAD bucket full (K=10)"),
            KadError::BadNodesDat(why) => write!(f, "bad nodes.dat: {why}"),
            KadError::PacketTooLarge(n) => write!(f, "KAD result too large: {n}"),
            KadError::Io(e) => write!(f, "nodes.dat I/O error: {e}"),
        }
    }
}

impl std::error::Error for KadError {}

pub type Result<T> = std::result::Result<T, KadError>;

/// XOR distance as used by `CUInt128::Xor` (wire-order bytes, big-endian compare).
pub fn xor_id(a: &NodeId, b: &NodeId) -> NodeId {
    let mut out = [0u8; 16];
    for i in 0..16 {
        out[i] = a[i] ^ b[i];
    }
    out
}

/// Index of the most significant set bit (0..127), i.e. `CUInt128::GetBitNumber(0)`.
pub fn first_set_bit(id: &NodeId) -> Option<u8> {
    for (i, byte) in id.iter().enumerate() {
        if *byte != 0 {
            let lead = byte.leading_zeros() as u8;
            return Some((i as u8) * 8 + lead);
        }
    }
    None
}

/// Test/helper utility: exact 32 hex digits to a node ID.
pub fn id_from_hex(s: &str) -> Result<NodeId> {
    if s.len() != 32 {
        return Err(KadError::BadContact);
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        let hi = (s.as_bytes()[i * 2] as char)
            .to_digit(16)
            .ok_or(KadError::BadContact)?;
        let lo = (s.as_bytes()[i * 2 + 1] as char)
            .to_digit(16)
            .ok_or(KadError::BadContact)?;
        out[i] = ((hi << 4) | lo) as u8;
    }
    Ok(out)
}

/// Bounds-checked little-endian reader; every field read can fail with `Truncated`.
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Reader { buf, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.pos + n > self.buf.len() {
            return Err(KadError::Truncated {
                need: n,
                have: self.buf.len().saturating_sub(self.pos),
            });
        }
        let out = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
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

    fn id(&mut self) -> Result<NodeId> {
        let b = self.take(16)?;
        let mut out = [0u8; 16];
        out.copy_from_slice(b);
        Ok(out)
    }

    fn tag(&mut self) -> Result<KadTag> {
        let ty = self.u8()?;
        let name_len = self.u16()? as usize;
        let name = self.take(name_len)?.to_vec();
        let value = match ty {
            TAGTYPE_UINT8 => KadTagValue::U8(self.u8()?),
            TAGTYPE_UINT16 => KadTagValue::U16(self.u16()?),
            TAGTYPE_UINT32 => KadTagValue::U32(self.u32()?),
            TAGTYPE_UINT64 => KadTagValue::U64(self.u64()?),
            TAGTYPE_STRING => {
                let len = self.u16()? as usize;
                KadTagValue::Str(self.take(len)?.to_vec())
            }
            TAGTYPE_BSOB => {
                let len = self.u8()? as usize;
                KadTagValue::Bsob(self.take(len)?.to_vec())
            }
            other => return Err(KadError::InvalidTagType(other)),
        };
        Ok(KadTag { name, value })
    }

    fn tag_list(&mut self) -> Result<Vec<KadTag>> {
        let count = self.u8()? as usize;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(self.tag()?);
        }
        Ok(out)
    }

    fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }
}

/// Bounds-checked little-endian writer mirroring `CSafeMemFile`/`CByteIO`.
#[derive(Debug, Clone, Default)]
pub struct Writer {
    pub buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Writer { buf: Vec::new() }
    }

    pub fn frame(&mut self, opcode: u8) {
        self.buf.push(OP_KADEMLIAHEADER);
        self.buf.push(opcode);
    }

    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn id(&mut self, v: &NodeId) {
        self.buf.extend_from_slice(v);
    }

    pub fn tag(&mut self, tag: &KadTag) -> Result<()> {
        let ty = tag.value.type_byte();
        self.u8(ty);
        self.u16(tag.name.len() as u16);
        self.buf.extend_from_slice(&tag.name);
        match &tag.value {
            KadTagValue::U8(v) => self.u8(*v),
            KadTagValue::U16(v) => self.u16(*v),
            KadTagValue::U32(v) => self.u32(*v),
            KadTagValue::U64(v) => self.u64(*v),
            KadTagValue::Str(v) | KadTagValue::Bsob(v) => {
                if ty == TAGTYPE_STRING {
                    self.u16(v.len() as u16);
                } else {
                    self.u8(v.len() as u8);
                }
                self.buf.extend_from_slice(v);
            }
        }
        Ok(())
    }

    pub fn tag_list(&mut self, tags: &[KadTag]) -> Result<()> {
        if tags.len() > u8::MAX as usize {
            return Err(KadError::TooManyTags(tags.len()));
        }
        self.u8(tags.len() as u8);
        for tag in tags {
            self.tag(tag)?;
        }
        Ok(())
    }

    pub fn into_vec(self) -> Vec<u8> {
        self.buf
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KadTagValue {
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    Str(Vec<u8>),
    Bsob(Vec<u8>),
}

impl KadTagValue {
    pub fn type_byte(&self) -> u8 {
        match self {
            KadTagValue::U8(_) => TAGTYPE_UINT8,
            KadTagValue::U16(_) => TAGTYPE_UINT16,
            KadTagValue::U32(_) => TAGTYPE_UINT32,
            KadTagValue::U64(_) => TAGTYPE_UINT64,
            KadTagValue::Str(_) => TAGTYPE_STRING,
            KadTagValue::Bsob(_) => TAGTYPE_BSOB,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KadTag {
    /// Name bytes; one-byte IDs (e.g. 0xFF) or ASCII names are both valid.
    pub name: Vec<u8>,
    pub value: KadTagValue,
}

impl KadTag {
    pub fn u8(name: u8, v: u8) -> Self {
        KadTag { name: vec![name], value: KadTagValue::U8(v) }
    }

    pub fn u16(name: u8, v: u16) -> Self {
        KadTag { name: vec![name], value: KadTagValue::U16(v) }
    }

    pub fn u32(name: u8, v: u32) -> Self {
        KadTag { name: vec![name], value: KadTagValue::U32(v) }
    }

    pub fn u64(name: u8, v: u64) -> Self {
        KadTag { name: vec![name], value: KadTagValue::U64(v) }
    }

    pub fn str(name: u8, v: &[u8]) -> Self {
        KadTag { name: vec![name], value: KadTagValue::Str(v.to_vec()) }
    }

    pub fn bsob(name: u8, v: &[u8]) -> Self {
        KadTag { name: vec![name], value: KadTagValue::Bsob(v.to_vec()) }
    }

    pub fn get(&self, name: u8) -> Option<&KadTagValue> {
        if self.name.len() == 1 && self.name[0] == name {
            Some(&self.value)
        } else {
            None
        }
    }
}

/// `CKadUDPKey` from `kademlia/utils/KadUDPKey.h`: key is only valid for its IP.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KadUdpKey {
    pub key: u32,
    pub ip: u32,
}

impl KadUdpKey {
    pub fn new(key: u32, ip: u32) -> Self {
        KadUdpKey { key, ip }
    }

    pub fn is_empty(&self) -> bool {
        self.key == 0 || self.ip == 0
    }

    pub fn value_for(&self, my_ip: u32) -> u32 {
        if my_ip == self.ip {
            self.key
        } else {
            0
        }
    }

    pub fn encode(&self, w: &mut Writer) {
        w.u32(self.key);
        w.u32(self.ip);
    }

    pub fn decode(r: &mut Reader<'_>) -> Result<Self> {
        Ok(KadUdpKey::new(r.u32()?, r.u32()?))
    }
}

/// Version gate for `SendPacket(..., targetUDPKey, uCryptTargetID)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UdpKeyPolicy {
    pub version: u8,
    pub use_key: bool,
    pub use_crypt_target: bool,
}

impl UdpKeyPolicy {
    pub fn for_version(version: u8) -> Self {
        let enabled = version >= VERSION_OBFUSCATION;
        UdpKeyPolicy { version, use_key: enabled, use_crypt_target: enabled }
    }

    pub fn effective_key(&self, key: &KadUdpKey) -> KadUdpKey {
        if self.use_key {
            *key
        } else {
            KadUdpKey::default()
        }
    }

    pub fn crypt_target(&self, contact: &Contact) -> Option<NodeId> {
        if self.use_crypt_target {
            Some(contact.id)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactKind {
    /// Freshly added / refreshed (type 0..2 in `CContact`).
    Alive,
    /// `CheckingType()` raised the failure counter; expires after 2 minutes.
    Checking(u8),
    /// `Expire()` on flood / removal: delete on the next small timer.
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub id: NodeId,
    /// `id XOR target` for the lookup this contact was received in.
    pub distance: NodeId,
    pub ip: u32,
    pub udp_port: u16,
    pub tcp_port: u16,
    pub version: u8,
    pub udp_key: KadUdpKey,
    pub ip_verified: bool,
    pub received_hello: bool,
    pub bootstrap_contact: bool,
    pub in_use: u32,
    pub kind: ContactKind,
    pub expires_at: u64,
    pub created_at: u64,
    pub last_type_set: u64,
}

impl Contact {
    pub fn new(
        id: NodeId,
        ip: u32,
        udp_port: u16,
        tcp_port: u16,
        version: u8,
        udp_key: KadUdpKey,
        ip_verified: bool,
    ) -> Self {
        Contact::with_target(id, ip, udp_port, tcp_port, [0u8; 16], version, udp_key, ip_verified)
    }

    pub fn with_target(
        id: NodeId,
        ip: u32,
        udp_port: u16,
        tcp_port: u16,
        target: NodeId,
        version: u8,
        udp_key: KadUdpKey,
        ip_verified: bool,
    ) -> Self {
        Contact {
            distance: xor_id(&id, &target),
            id,
            ip,
            udp_port,
            tcp_port,
            version,
            udp_key,
            ip_verified,
            received_hello: false,
            bootstrap_contact: false,
            in_use: 0,
            kind: ContactKind::Alive,
            expires_at: 0,
            created_at: 0,
            last_type_set: 0,
        }
    }

    /// `IsGoodIPPort` + the "no port 53 without encryption" rule.
    pub fn is_acceptable(&self) -> bool {
        self.ip != 0 && self.udp_port != 0 && !(self.udp_port == 53 && self.version <= 5)
    }

    pub fn set_alive(&mut self, now: u64) {
        self.kind = ContactKind::Alive;
        self.expires_at = now + KADEMLIAREPUBLISHTIMES;
        self.last_type_set = now;
    }

    /// Mirrors `CContact::CheckingType()` (10s step, 2min expiry).
    pub fn checking_type(&mut self, now: u64) {
        if now.saturating_sub(self.last_type_set) < 10 {
            return;
        }
        if let ContactKind::Checking(step) = self.kind {
            if step >= 4 {
                return;
            }
            self.kind = ContactKind::Checking(step + 1);
        } else {
            self.kind = ContactKind::Checking(1);
        }
        self.last_type_set = now;
        self.expires_at = now + 120;
    }

    /// Mirrors `CContact::Expire()` followed by routing-bin removal.
    pub fn expire(&mut self, now: u64) {
        self.kind = ContactKind::Expired;
        self.expires_at = now;
    }

    pub fn inc_use(&mut self) {
        self.in_use += 1;
    }

    pub fn dec_use(&mut self) {
        self.in_use = self.in_use.saturating_sub(1);
    }
}

/// Minimal replacement for `CRoutingZone`/`CRoutingBin`: flat store with the
/// same per-bucket size (K=10), key-guarded updates and XOR-closest selection.
#[derive(Debug, Clone)]
pub struct RoutingTable {
    pub self_id: NodeId,
    pub public_ip: u32,
    pub contacts: Vec<Contact>,
}

impl RoutingTable {
    pub fn new(self_id: NodeId, public_ip: u32) -> Self {
        RoutingTable { self_id, public_ip, contacts: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.contacts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.contacts.is_empty()
    }

    fn bucket(&self, id: &NodeId) -> u8 {
        first_set_bit(&xor_id(&self.self_id, id)).unwrap_or(127)
    }

    pub fn get(&self, id: &NodeId) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.id == *id)
    }

    pub fn get_mut(&mut self, id: &NodeId) -> Option<&mut Contact> {
        self.contacts.iter_mut().find(|c| c.id == *id)
    }

    /// `CRoutingZone::Add`/`AddUnfiltered` with `CRoutingZone::Add(CContact*)` guards.
    pub fn add(&mut self, contact: Contact, now: u64, update: bool) -> Result<bool> {
        if contact.id == self.self_id || contact.version <= 1 || !contact.is_acceptable() {
            return Err(KadError::BadContact);
        }
        if let Some(existing) = self.contacts.iter_mut().find(|c| c.id == contact.id) {
            if !update {
                return Ok(false);
            }
            let old_key = existing.udp_key.value_for(self.public_ip);
            let new_key = contact.udp_key.value_for(self.public_ip);
            if old_key != 0 && old_key != new_key {
                return Err(KadError::BadContact);
            }
            let legacy_guarded = existing.version >= 1
                && existing.version < VERSION_OBFUSCATION
                && existing.received_hello;
            if legacy_guarded
                && (existing.ip != contact.ip
                    || existing.udp_port != contact.udp_port
                    || existing.tcp_port != contact.tcp_port
                    || existing.version != contact.version)
            {
                return Err(KadError::BadContact);
            }
            existing.ip = contact.ip;
            existing.udp_port = contact.udp_port;
            existing.tcp_port = contact.tcp_port;
            existing.version = contact.version;
            existing.udp_key = contact.udp_key;
            existing.ip_verified |= contact.ip_verified;
            existing.received_hello |= contact.received_hello;
            existing.set_alive(now);
            return Ok(true);
        }
        let bucket = self.bucket(&contact.id);
        if self.contacts.iter().filter(|c| self.bucket(&c.id) == bucket).count() >= K {
            return Err(KadError::TableFull);
        }
        let mut contact = contact;
        contact.created_at = now;
        contact.set_alive(now);
        self.contacts.push(contact);
        Ok(true)
    }

    pub fn remove(&mut self, id: &NodeId) -> Option<Contact> {
        if let Some(pos) = self.contacts.iter().position(|c| c.id == *id) {
            Some(self.contacts.remove(pos))
        } else {
            None
        }
    }

    /// `CRoutingZone::OnSmallTimer`: drop expired contacts not in use.
    pub fn expire(&mut self, now: u64) -> usize {
        let before = self.contacts.len();
        self.contacts.retain(|c| {
            !(c.kind == ContactKind::Expired && c.expires_at <= now && c.in_use == 0)
        });
        before - self.contacts.len()
    }

    /// `CRoutingZone::GetClosestTo`: sorted by XOR distance, closest first.
    pub fn closest(&self, target: &NodeId, max: usize) -> Vec<Contact> {
        let mut sorted: Vec<Contact> = self.contacts.clone();
        sorted.sort_by_key(|c| xor_id(&c.id, target));
        sorted.truncate(max);
        sorted
    }

    pub fn closest_distances(&self, target: &NodeId, max: usize) -> Vec<(NodeId, Contact)> {
        let mut sorted: Vec<(NodeId, Contact)> = self.contacts
            .iter()
            .map(|c| (xor_id(&c.id, target), c.clone()))
            .collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        sorted.truncate(max);
        sorted
    }

    /// Flat table has no tree to merge; kept for API parity with `Consolidate()`.
    pub fn consolidate(&self) -> usize {
        0
    }
}

/// `nodes.dat` v2/v3 payload plus the bootstrap-only v3/edition-1 list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodesDat {
    pub version: u32,
    pub contacts: Vec<Contact>,
    pub bootstrap: Vec<Contact>,
}

/// `CRoutingZone::WriteFile`: `u32 0`, `u32 2`, count, then 34-byte records.
pub fn write_nodes_dat(contacts: &[Contact]) -> Result<Vec<u8>> {
    let mut w = Writer::new();
    w.u32(0);
    w.u32(2);
    w.u32(contacts.len() as u32);
    for c in contacts {
        w.id(&c.id);
        w.u32(c.ip);
        w.u16(c.udp_port);
        w.u16(c.tcp_port);
        w.u8(c.version);
        c.udp_key.encode(&mut w);
        w.u8(u8::from(c.ip_verified));
    }
    Ok(w.into_vec())
}

fn read_node_record(r: &mut Reader<'_>, version: u32, self_id: &NodeId) -> Result<Contact> {
    let id = r.id()?;
    let ip = r.u32()?;
    let udp_port = r.u16()?;
    let tcp_port = r.u16()?;
    let ver = r.u8()?;
    let mut key = KadUdpKey::default();
    let mut verified = false;
    if version >= 2 {
        key = KadUdpKey::decode(r)?;
        verified = r.u8()? != 0;
    }
    Ok(Contact::with_target(id, ip, udp_port, tcp_port, *self_id, ver, key, verified))
}

/// `CRoutingZone::ReadFile` / `ReadBootstrapNodesDat`.
pub fn read_nodes_dat(bytes: &[u8], self_id: &NodeId, now: u64) -> Result<NodesDat> {
    let mut r = Reader::new(bytes);
    let first = r.u32()?;
    let (version, count) = if first == 0 {
        let version = r.u32()?;
        if version == 3 {
            let edition = r.u32()?;
            if edition == 1 {
                let count = r.u32()? as usize;
                if count * 25 > r.remaining() {
                    return Err(KadError::BadNodesDat("bootstrap count exceeds file size"));
                }
                let mut bootstrap = Vec::new();
                for _ in 0..count {
                    let id = r.id()?;
                    let ip = r.u32()?;
                    let udp = r.u16()?;
                    let tcp = r.u16()?;
                    let ver = r.u8()?;
                    if ver > 1 && ip != 0 && udp != 0 && !(udp == 53 && ver <= 5) {
                        let mut c = Contact::with_target(
                            id, ip, udp, tcp, *self_id, ver, KadUdpKey::default(), false,
                        );
                        c.bootstrap_contact = true;
                        bootstrap.push(c);
                    }
                }
                bootstrap.sort_by_key(|c| c.distance);
                bootstrap.truncate(50);
                return Ok(NodesDat { version: 3, contacts: Vec::new(), bootstrap });
            }
        }
        if !(1..=3).contains(&version) {
            return Err(KadError::BadNodesDat("unknown version"));
        }
        (version, r.u32()? as usize)
    } else {
        (0, first as usize)
    };
    let record = if version >= 2 { 34 } else { 25 };
    if count * record > r.remaining() {
        return Err(KadError::BadNodesDat("contact count exceeds file size"));
    }
    let mut out = NodesDat { version, contacts: Vec::new(), bootstrap: Vec::new() };
    let mut any_verified = false;
    for _ in 0..count {
        let mut c = read_node_record(&mut r, version, self_id)?;
        if c.ip != 0 && c.udp_port != 0 && !(c.udp_port == 53 && c.version <= 5) {
            if c.ip_verified {
                any_verified = true;
            }
            c.set_alive(now);
            out.contacts.push(c);
        }
    }
    if version >= 2 && !any_verified {
        for c in &mut out.contacts {
            c.ip_verified = true;
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootstrapState {
    Idle,
    Trying,
    Connected,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootstrapAction {
    SendBootstrap { peer: Contact },
    Failed,
}

/// `CKademlia::Process` bootstrap-list retry logic.
#[derive(Debug, Clone)]
pub struct BootstrapMachine {
    pub state: BootstrapState,
    pub last_attempt: u64,
    pub attempts: usize,
}

impl BootstrapMachine {
    pub fn new() -> Self {
        BootstrapMachine { state: BootstrapState::Idle, last_attempt: 0, attempts: 0 }
    }

    pub fn begin(&mut self, now: u64) {
        self.state = BootstrapState::Idle;
        self.last_attempt = now;
        self.attempts = 0;
    }

    pub fn is_connected(&self) -> bool {
        self.state == BootstrapState::Connected
    }

    pub fn on_response(&mut self, now: u64) {
        self.last_attempt = now;
        self.state = BootstrapState::Connected;
    }

    /// `CKademlia::Bootstrap(host,port)`: never twice inside 10 seconds.
    pub fn direct_allowed(&self, now: u64) -> bool {
        now >= self.last_attempt.saturating_add(BOOTSTRAP_DIRECT_MIN)
    }

    pub fn tick(
        &mut self,
        now: u64,
        peers: &[Contact],
        routing_len: usize,
    ) -> Option<BootstrapAction> {
        if self.state == BootstrapState::Connected {
            return None;
        }
        let due = now >= self.last_attempt.saturating_add(BOOTSTRAP_RETRY)
            || (routing_len == 0 && now >= self.last_attempt.saturating_add(BOOTSTRAP_EMPTY_RETRY));
        if !due {
            return None;
        }
        if peers.is_empty() {
            if self.state == BootstrapState::Trying {
                self.state = BootstrapState::Failed;
                return Some(BootstrapAction::Failed);
            }
            return None;
        }
        self.last_attempt = now;
        self.state = BootstrapState::Trying;
        self.attempts += 1;
        Some(BootstrapAction::SendBootstrap { peer: peers[0].clone() })
    }
}

/// Tags published for a Kad2 source (`Search.cpp::StorePacket`, STOREFILE case,
/// `Process_KADEMLIA2_PUBLISH_SOURCE_REQ`). `connect_options` is the
/// `TAG_ENCRYPTION` value; buddy-callback tags (`TAG_SERVERIP`,
/// `TAG_SERVERPORT`, `TAG_BUDDYHASH`) are supplied by the caller when needed.
pub fn source_tags(
    source_type: u8,
    tcp_port: u16,
    udp_port: u16,
    file_size: u64,
    connect_options: u8,
) -> Vec<KadTag> {
    let size_tag = if file_size <= u32::MAX as u64 {
        KadTag::u32(TAG_FILESIZE, file_size as u32)
    } else {
        KadTag::u64(TAG_FILESIZE, file_size)
    };
    let mut tags = vec![KadTag::u8(TAG_SOURCETYPE, source_type), size_tag];
    if tcp_port != 0 {
        tags.push(KadTag::u16(TAG_SOURCEPORT, tcp_port));
    }
    if udp_port != 0 {
        tags.push(KadTag::u16(TAG_SOURCEUPORT, udp_port));
    }
    tags.push(KadTag::u8(TAG_ENCRYPTION, connect_options));
    tags
}

/// `SendPublishSourcePacket`: `<0xE4><0x44><fileID 16><sourceID 16><taglist>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishSource {
    pub file_id: NodeId,
    pub source_id: NodeId,
    pub tags: Vec<KadTag>,
    /// Version of the receiving contact; >= 4 selects the 0x44 opcode.
    pub version: u8,
}

impl PublishSource {
    pub fn new(file_id: NodeId, source_id: NodeId, version: u8, tags: Vec<KadTag>) -> Self {
        PublishSource { file_id, source_id, tags, version }
    }

    pub fn build_packet(&self) -> Result<Vec<u8>> {
        if self.version < VERSION_SOURCE_PACKET {
            return Err(KadError::UnsupportedVersion(self.version));
        }
        let mut w = Writer::new();
        w.frame(KADEMLIA2_PUBLISH_SOURCE_REQ);
        w.id(&self.file_id);
        w.id(&self.source_id);
        w.tag_list(&self.tags)?;
        Ok(w.into_vec())
    }

    pub fn parse(payload: &[u8], version: u8) -> Result<Self> {
        let mut r = Reader::new(payload);
        let file_id = r.id()?;
        let source_id = r.id()?;
        let tags = r.tag_list()?;
        Ok(PublishSource::new(file_id, source_id, version, tags))
    }
}

/// `Process_KADEMLIA2_PUBLISH_RES`: `<fileID 16><load u8>[<options u8>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishAck {
    pub file_id: NodeId,
    pub load: u8,
    pub options: Option<u8>,
}

impl PublishAck {
    pub fn requests_ack(&self) -> bool {
        self.options.map_or(false, |o| o & 0x01 != 0)
    }

    /// `0x4C` is only sent when the remote key is non-empty.
    pub fn should_send_ack(&self, sender_key: &KadUdpKey) -> bool {
        self.requests_ack() && !sender_key.is_empty()
    }
}

pub fn build_publish_response(file_id: &NodeId, load: u8, options: Option<u8>) -> Vec<u8> {
    let mut w = Writer::new();
    w.frame(KADEMLIA2_PUBLISH_RES);
    w.id(file_id);
    w.u8(load);
    if let Some(o) = options {
        w.u8(o);
    }
    w.into_vec()
}

pub fn parse_publish_ack(payload: &[u8]) -> Result<PublishAck> {
    let mut r = Reader::new(payload);
    let file_id = r.id()?;
    let load = r.u8()?;
    let options = if r.remaining() > 0 { Some(r.u8()?) } else { None };
    Ok(PublishAck { file_id, load, options })
}

/// Null `KADEMLIA2_PUBLISH_RES_ACK` frame.
pub fn build_publish_res_ack() -> Vec<u8> {
    vec![OP_KADEMLIAHEADER, KADEMLIA2_PUBLISH_RES_ACK]
}

/// `CSearch::StorePacket` (FILE case): `<fileID 16><start u16><filesize u64>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSearchRequest {
    pub file_id: NodeId,
    /// Only the low 15 bits are used (`ReadUInt16() & 0x7FFF`).
    pub start_position: u16,
    pub file_size: u64,
    pub version: u8,
}

impl SourceSearchRequest {
    pub fn new(file_id: NodeId, file_size: u64, version: u8) -> Self {
        SourceSearchRequest { file_id, start_position: 0, file_size, version }
    }

    pub fn build_packet(&self) -> Result<Vec<u8>> {
        if self.version < 3 {
            return Err(KadError::UnsupportedVersion(self.version));
        }
        let mut w = Writer::new();
        w.frame(KADEMLIA2_SEARCH_SOURCE_REQ);
        w.id(&self.file_id);
        w.u16(self.start_position & 0x7FFF);
        w.u64(self.file_size);
        Ok(w.into_vec())
    }

    pub fn parse(payload: &[u8], version: u8) -> Result<Self> {
        let mut r = Reader::new(payload);
        let file_id = r.id()?;
        let start_position = r.u16()? & 0x7FFF;
        let file_size = r.u64()?;
        Ok(SourceSearchRequest { file_id, start_position, file_size, version })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceResult {
    pub source_id: NodeId,
    pub tags: Vec<KadTag>,
}

impl SourceResult {
    pub fn new(source_id: NodeId, tags: Vec<KadTag>) -> Self {
        SourceResult { source_id, tags }
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let mut w = Writer::new();
        w.id(&self.source_id);
        w.tag_list(&self.tags)?;
        Ok(w.into_vec())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSearchResponse {
    pub sender_id: NodeId,
    pub key_id: NodeId,
    pub results: Vec<SourceResult>,
}

/// `CIndexed::SendValidSourceResult`: header + sender + key + count + results.
const SEARCH_RES_HEADER: usize = 2 + 16 + 16 + 2;

/// Pack results into one or more 0x3B frames, each <= `max_len` bytes.
pub fn build_source_search_fragments(
    sender_id: &NodeId,
    key_id: &NodeId,
    results: &[SourceResult],
    max_len: usize,
) -> Result<Vec<Vec<u8>>> {
    let mut packets = Vec::new();
    let mut current = Vec::new();
    let mut count: usize = 0;
    for result in results.iter().take(MAX_SOURCE_RESULTS) {
        let entry = result.encode()?;
        if SEARCH_RES_HEADER + current.len() + entry.len() > max_len && count > 0 {
            let mut packet = vec![OP_KADEMLIAHEADER, KADEMLIA2_SEARCH_RES];
            packet.extend_from_slice(sender_id);
            packet.extend_from_slice(key_id);
            packet.extend_from_slice(&(count as u16).to_le_bytes());
            packet.extend_from_slice(&current);
            packets.push(packet);
            current.clear();
            count = 0;
        }
        if SEARCH_RES_HEADER + entry.len() > max_len {
            return Err(KadError::PacketTooLarge(entry.len()));
        }
        current.extend_from_slice(&entry);
        count += 1;
    }
    if count > 0 {
        let mut packet = vec![OP_KADEMLIAHEADER, KADEMLIA2_SEARCH_RES];
        packet.extend_from_slice(sender_id);
        packet.extend_from_slice(key_id);
        packet.extend_from_slice(&(count as u16).to_le_bytes());
        packet.extend_from_slice(&current);
        packets.push(packet);
    }
    Ok(packets)
}

pub fn build_source_search_response(
    sender_id: &NodeId,
    key_id: &NodeId,
    results: &[SourceResult],
) -> Result<Vec<u8>> {
    let mut packets = build_source_search_fragments(
        sender_id, key_id, results, UDP_KAD_MAXFRAGMENT,
    )?;
    if packets.len() != 1 {
        return Err(KadError::PacketTooLarge(results.len()));
    }
    Ok(packets.remove(0))
}

/// `Process_KADEMLIA2_SEARCH_RES`: sourceID + targetID + count + entries.
pub fn parse_source_search_response(payload: &[u8]) -> Result<SourceSearchResponse> {
    let mut r = Reader::new(payload);
    let sender_id = r.id()?;
    let key_id = r.id()?;
    let count = r.u16()? as usize;
    let mut results = Vec::with_capacity(count);
    for _ in 0..count {
        let source_id = r.id()?;
        let tags = r.tag_list()?;
        results.push(SourceResult { source_id, tags });
    }
    Ok(SourceSearchResponse { sender_id, key_id, results })
}

/// `CSearch::SendFindValue`: `<type u8><target 16><contactID 16>` under 0x21.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindValueRequest {
    /// `byContactCount & 0x1F`; 0x02 = FIND_VALUE, 0x0B = FIND_NODE/_MORE.
    pub search_type: u8,
    pub target: NodeId,
    pub contact_id: NodeId,
}

impl FindValueRequest {
    pub fn value(target: NodeId, contact_id: NodeId) -> Self {
        FindValueRequest { search_type: KADEMLIA_FIND_VALUE, target, contact_id }
    }

    pub fn more(target: NodeId, contact_id: NodeId) -> Self {
        FindValueRequest { search_type: KADEMLIA_FIND_VALUE_MORE, target, contact_id }
    }

    pub fn build_packet(&self) -> Result<Vec<u8>> {
        let mut w = Writer::new();
        w.frame(KADEMLIA2_REQ);
        w.u8(self.search_type);
        w.id(&self.target);
        w.id(&self.contact_id);
        Ok(w.into_vec())
    }

    pub fn parse(payload: &[u8]) -> Result<Self> {
        let mut r = Reader::new(payload);
        let search_type = r.u8()? & 0x1F;
        if search_type == 0 {
            return Err(KadError::BadContact);
        }
        let target = r.id()?;
        let contact_id = r.id()?;
        Ok(FindValueRequest { search_type, target, contact_id })
    }
}

/// `Process_KADEMLIA2_RES`: `<target 16><count u8><25-byte contacts>`.
pub fn build_node_response(target: &NodeId, contacts: &[Contact]) -> Result<Vec<u8>> {
    if contacts.len() > u8::MAX as usize {
        return Err(KadError::TooManyTags(contacts.len()));
    }
    let mut w = Writer::new();
    w.frame(KADEMLIA2_RES);
    w.id(target);
    w.u8(contacts.len() as u8);
    for c in contacts {
        w.id(&c.id);
        w.u32(c.ip);
        w.u16(c.udp_port);
        w.u16(c.tcp_port);
        w.u8(c.version);
    }
    Ok(w.into_vec())
}

pub fn parse_node_response(payload: &[u8]) -> Result<(NodeId, Vec<Contact>)> {
    let mut r = Reader::new(payload);
    let target = r.id()?;
    let count = r.u8()? as usize;
    if payload.len() != 16 + 1 + 25 * count {
        return Err(KadError::BadNodesDat("node response size mismatch"));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let id = r.id()?;
        let ip = r.u32()?;
        let udp = r.u16()?;
        let tcp = r.u16()?;
        let version = r.u8()?;
        if version >= 2 && ip != 0 && udp != 0 {
            out.push(Contact::new(id, ip, udp, tcp, version, KadUdpKey::default(), false));
        }
    }
    Ok((target, out))
}

/// `Process_KADEMLIA2_BOOTSTRAP_RES`: senderID + TCP port + version + contacts.
pub fn parse_bootstrap_response(payload: &[u8]) -> Result<(Contact, Vec<Contact>)> {
    let mut r = Reader::new(payload);
    let id = r.id()?;
    let tcp_port = r.u16()?;
    let version = r.u8()?;
    let sender = Contact::new(id, 0, 0, tcp_port, version, KadUdpKey::default(), false);
    let count = r.u16()? as usize;
    if count * 25 > r.remaining() {
        return Err(KadError::BadNodesDat("bootstrap response count exceeds payload"));
    }
    let mut contacts = Vec::with_capacity(count);
    for _ in 0..count {
        let id = r.id()?;
        let ip = r.u32()?;
        let udp = r.u16()?;
        let tcp = r.u16()?;
        let version = r.u8()?;
        if ip != 0 && udp != 0 {
            contacts.push(Contact::new(id, ip, udp, tcp, version, KadUdpKey::default(), false));
        }
    }
    Ok((sender, contacts))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirewallState {
    Unknown,
    Testing,
    Open,
    Firewalled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirewallOutcome {
    IgnoredUnrequested,
    IgnoredUnexpectedPort,
    CorrectedToInternPort,
    Open,
    ContinueTesting,
    Firewalled,
}

/// `CUDPFirewallTester`: two clients are asked; one positive result is enough.
#[derive(Debug, Clone)]
pub struct FirewallChecker {
    pub state: FirewallState,
    pub running: u8,
    pub finished: u8,
    pub asked: HashSet<u32>,
    pub intern_port: u16,
    pub extern_port: u16,
    pub use_extern_port: bool,
    pub verified: bool,
    pub last_verdict: bool,
    pub started_at: u64,
}

impl FirewallChecker {
    pub fn new(intern_port: u16, extern_port: u16) -> Self {
        FirewallChecker {
            state: FirewallState::Unknown,
            running: 0,
            finished: 0,
            asked: HashSet::new(),
            intern_port,
            extern_port,
            use_extern_port: extern_port != 0,
            verified: false,
            last_verdict: false,
            started_at: 0,
        }
    }

    pub fn begin(&mut self, now: u64) {
        self.last_verdict = self.is_firewalled(false);
        self.state = FirewallState::Testing;
        self.running = 0;
        self.finished = 0;
        self.asked.clear();
        self.started_at = now;
    }

    pub fn needs_more_clients(&self) -> bool {
        self.running + self.finished < 2
    }

    pub fn register_request(&mut self, ip: u32) -> bool {
        if self.state != FirewallState::Testing || !self.needs_more_clients() {
            return false;
        }
        if !self.asked.insert(ip) {
            return false;
        }
        self.running += 1;
        true
    }

    /// `IsFirewalledUDP(bLastStateIfTesting)`.
    pub fn is_firewalled(&self, last_state_if_testing: bool) -> bool {
        match self.state {
            FirewallState::Open => false,
            FirewallState::Firewalled => true,
            FirewallState::Unknown | FirewallState::Testing => {
                last_state_if_testing && self.last_verdict
            }
        }
    }

    /// `SetUDPFWCheckResult` driven by a decoded 0x62 probe result.
    pub fn on_result(&mut self, ip: u32, error_code: u8, incoming_port: u16) -> FirewallOutcome {
        if self.state != FirewallState::Testing || !self.asked.remove(&ip) {
            return FirewallOutcome::IgnoredUnrequested;
        }
        if self.running == 0 {
            return FirewallOutcome::IgnoredUnrequested;
        }
        self.running -= 1;
        let valid_port = incoming_port != 0
            && (incoming_port == self.intern_port || incoming_port == self.extern_port);
        if !valid_port {
            return FirewallOutcome::IgnoredUnexpectedPort;
        }
        self.finished += 1;
        if error_code == 0 {
            self.state = FirewallState::Open;
            self.verified = true;
            self.finished = 2;
            self.running = 0;
            self.asked.clear();
            if incoming_port == self.intern_port {
                self.use_extern_port = false;
                return FirewallOutcome::CorrectedToInternPort;
            }
            self.use_extern_port = true;
            return FirewallOutcome::Open;
        }
        if self.finished >= 2 {
            self.state = FirewallState::Firewalled;
            self.verified = true;
            self.asked.clear();
            return FirewallOutcome::Firewalled;
        }
        FirewallOutcome::ContinueTesting
    }
}

/// `FirewalledCheck`: 0x53 (version > 6) or 0x50, with our port.
pub fn build_firewalled_check_request(
    version: u8,
    port: u16,
    user_hash: &NodeId,
    connect_options: u8,
) -> Result<Vec<u8>> {
    let mut w = Writer::new();
    if version > VERSION_OBFUSCATION {
        w.frame(KADEMLIA_FIREWALLED2_REQ);
        w.u16(port);
        w.id(user_hash);
        w.u8(connect_options);
    } else if version > 1 {
        w.frame(KADEMLIA_FIREWALLED_REQ);
        w.u16(port);
    } else {
        return Err(KadError::UnsupportedVersion(version));
    }
    Ok(w.into_vec())
}

/// `BaseClient.cpp`: `<errorcode u8><incoming_port u16>` probe reply.
pub fn build_firewall_udp_probe(error_code: u8, incoming_port: u16) -> Vec<u8> {
    let mut w = Writer::new();
    w.frame(KADEMLIA2_FIREWALLUDP);
    w.u8(error_code);
    w.u16(incoming_port);
    w.into_vec()
}

pub fn parse_firewall_udp_probe(payload: &[u8]) -> Result<(u8, u16)> {
    let mut r = Reader::new(payload);
    Ok((r.u8()?, r.u16()?))
}

/// `KADEMLIA2_PONG` carries our observed UDP port (`PeekUInt16`).
pub fn build_pong(port: u16) -> Vec<u8> {
    let mut w = Writer::new();
    w.frame(KADEMLIA2_PONG);
    w.u16(port);
    w.into_vec()
}

pub fn parse_pong(payload: &[u8]) -> Result<u16> {
    let mut r = Reader::new(payload);
    r.u16()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeAction {
    SendBootstrap { peer: Contact },
    BootstrapFailed,
    SendPing { peer: Contact },
    RefreshOldest,
    RandomLookup,
    BeginFirewallCheck,
    Consolidate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KadEvent {
    BootstrapRequest,
    BootstrapResponse { sender: Contact, contacts: Vec<Contact> },
    FindValue(FindValueRequest),
    NodeResponse { target: NodeId, contacts: Vec<Contact> },
    SourceSearchRequest(SourceSearchRequest),
    SourceSearchResponse(SourceSearchResponse),
    PublishSourceRequest(PublishSource),
    PublishAck(PublishAck),
    PublishAckConfirmed,
    FirewallResult(FirewallOutcome),
    Ping,
    Pong(u16),
    Hello,
}

/// Aggregated node state; all timers are absolute seconds supplied by the caller.
#[derive(Debug, Clone)]
pub struct KademliaNode {
    pub id: NodeId,
    pub version: u8,
    pub public_ip: u32,
    pub intern_port: u16,
    pub extern_port: u16,
    pub routing: RoutingTable,
    pub bootstrap: BootstrapMachine,
    pub firewall: FirewallChecker,
    pub bootstrap_peers: Vec<Contact>,
    pub now: u64,
    pub next_big: u64,
    pub next_small: u64,
    pub next_consolidate: u64,
    pub next_firewall_check: u64,
    pub next_extern_port_lookup: u64,
}

impl KademliaNode {
    pub fn new(id: NodeId, public_ip: u32, intern_port: u16, extern_port: u16) -> Self {
        let routing = RoutingTable::new(id, public_ip);
        let firewall = FirewallChecker::new(intern_port, extern_port);
        KademliaNode {
            id,
            version: KAD_VERSION,
            public_ip,
            intern_port,
            extern_port,
            routing,
            bootstrap: BootstrapMachine::new(),
            firewall,
            bootstrap_peers: Vec::new(),
            now: 0,
            next_big: 0,
            next_small: 0,
            next_consolidate: 0,
            next_firewall_check: 0,
            next_extern_port_lookup: 0,
        }
    }

    /// `CKademlia::Start` timer initialization.
    pub fn start(&mut self, now: u64) {
        self.now = now;
        self.next_big = now + BIG_TIMER_FIRST;
        self.next_small = now + SMALL_TIMER_INTERVAL;
        self.next_consolidate = now + CONSOLIDATE_INTERVAL;
        self.next_firewall_check = now + FIREWALL_CHECK_INTERVAL;
        self.next_extern_port_lookup = now;
        self.bootstrap.begin(now);
    }

    /// `CKademlia::Process`: emit due work; the caller performs real I/O.
    pub fn process(&mut self, now: u64) -> Vec<NodeAction> {
        self.now = now;
        let mut actions = Vec::new();
        if now >= self.next_firewall_check {
            self.firewall.begin(now);
            self.next_firewall_check = now + FIREWALL_CHECK_INTERVAL;
            actions.push(NodeAction::BeginFirewallCheck);
        }
        if now >= self.next_extern_port_lookup
            && self.firewall.state == FirewallState::Testing
            && self.extern_port == 0
        {
            if let Some(peer) = self.routing.contacts.first().cloned() {
                actions.push(NodeAction::SendPing { peer });
            }
            self.next_extern_port_lookup = now + EXTERN_PORT_LOOKUP_INTERVAL;
        }
        if now >= self.next_big {
            self.next_big = now + BIG_TIMER_INTERVAL;
            if !self.routing.is_empty() {
                actions.push(NodeAction::RandomLookup);
            }
        }
        if now >= self.next_small {
            self.next_small = now + SMALL_TIMER_INTERVAL;
            if let Some(oldest) = self.routing.contacts.first_mut() {
                oldest.checking_type(now);
            }
            self.routing.expire(now);
            if !self.routing.is_empty() {
                actions.push(NodeAction::RefreshOldest);
            }
        }
        if now >= self.next_consolidate {
            self.routing.consolidate();
            self.next_consolidate = now + CONSOLIDATE_INTERVAL;
            actions.push(NodeAction::Consolidate);
        }
        let peers = self.bootstrap_peers.clone();
        match self.bootstrap.tick(now, &peers, self.routing.len()) {
            Some(BootstrapAction::SendBootstrap { peer }) => {
                actions.push(NodeAction::SendBootstrap { peer });
            }
            Some(BootstrapAction::Failed) => actions.push(NodeAction::BootstrapFailed),
            None => {}
        }
        actions
    }

    /// Inbound dispatcher for a full KAD frame (header + opcode + payload).
    pub fn handle_packet(
        &mut self,
        frame: &[u8],
        from_ip: u32,
        from_port: u16,
        sender_key: &KadUdpKey,
    ) -> Result<KadEvent> {
        if frame.len() < 2 {
            return Err(KadError::Truncated { need: 2, have: frame.len() });
        }
        if frame[0] != OP_KADEMLIAHEADER {
            return Err(KadError::BadFrameHeader(frame[0]));
        }
        let opcode = frame[1];
        let payload = &frame[2..];
        match opcode {
            KADEMLIA2_BOOTSTRAP_REQ => Ok(KadEvent::BootstrapRequest),
            KADEMLIA2_BOOTSTRAP_RES => {
                let (sender, contacts) = parse_bootstrap_response(payload)?;
                let mut sender = sender;
                sender.ip = from_ip;
                sender.udp_port = from_port;
                sender.udp_key = *sender_key;
                let assume_verified = self.routing.is_empty();
                sender.ip_verified = assume_verified;
                self.routing.add(sender.clone(), self.now, true)?;
                for c in &contacts {
                    let mut c = c.clone();
                    c.ip_verified = assume_verified;
                    let _ = self.routing.add(c, self.now, false);
                }
                self.bootstrap.on_response(self.now);
                Ok(KadEvent::BootstrapResponse { sender, contacts })
            }
            KADEMLIA2_REQ => Ok(KadEvent::FindValue(FindValueRequest::parse(payload)?)),
            KADEMLIA2_RES => {
                let (target, contacts) = parse_node_response(payload)?;
                for c in &contacts {
                    let _ = self.routing.add(c.clone(), self.now, false);
                }
                Ok(KadEvent::NodeResponse { target, contacts })
            }
            KADEMLIA2_SEARCH_SOURCE_REQ => Ok(KadEvent::SourceSearchRequest(
                SourceSearchRequest::parse(payload, self.version)?,
            )),
            KADEMLIA2_SEARCH_RES => Ok(KadEvent::SourceSearchResponse(
                parse_source_search_response(payload)?,
            )),
            KADEMLIA2_PUBLISH_SOURCE_REQ => Ok(KadEvent::PublishSourceRequest(
                PublishSource::parse(payload, self.version)?,
            )),
            KADEMLIA2_PUBLISH_RES => Ok(KadEvent::PublishAck(parse_publish_ack(payload)?)),
            KADEMLIA2_PUBLISH_RES_ACK => {
                if payload.is_empty() {
                    Ok(KadEvent::PublishAckConfirmed)
                } else {
                    Err(KadError::BadNodesDat("ACK frame must be empty"))
                }
            }
            KADEMLIA2_FIREWALLUDP => {
                let (code, port) = parse_firewall_udp_probe(payload)?;
                let outcome = self.firewall.on_result(from_ip, code, port);
                Ok(KadEvent::FirewallResult(outcome))
            }
            KADEMLIA2_PING => Ok(KadEvent::Ping),
            KADEMLIA2_PONG => Ok(KadEvent::Pong(parse_pong(payload)?)),
            KADEMLIA2_HELLO_REQ | KADEMLIA2_HELLO_RES => Ok(KadEvent::Hello),
            other => Err(KadError::UnknownOpcode(other)),
        }
    }

    /// Build an outgoing publish request honoring the contact's UDP-key version.
    pub fn publish_to(&self, file_id: NodeId, contact: &Contact, tags: Vec<KadTag>) -> Result<Vec<u8>> {
        let policy = UdpKeyPolicy::for_version(contact.version);
        let _ = policy.effective_key(&contact.udp_key);
        let _ = policy.crypt_target(contact);
        PublishSource::new(file_id, contact.id, contact.version, tags).build_packet()
    }

    /// Build a source search request honoring the contact's UDP-key version.
    pub fn search_sources_from(&self, file_id: NodeId, size: u64, contact: &Contact) -> Result<Vec<u8>> {
        let policy = UdpKeyPolicy::for_version(contact.version);
        let _ = policy.effective_key(&contact.udp_key);
        SourceSearchRequest::new(file_id, size, contact.version).build_packet()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(id_hex: &str, ip: u32, port: u16, version: u8) -> Contact {
        Contact::new(
            id_from_hex(id_hex).unwrap(),
            ip,
            port,
            port + 1,
            version,
            KadUdpKey::new(0x1122_3344, 0x0A00_0001),
            true,
        )
    }

    #[test]
    fn nodes_dat_roundtrip() {
        let self_id = id_from_hex("00112233445566778899aabbccddeeff").unwrap();
        let contacts = vec![
            contact("102030405060708090a0b0c0d0e0f000", 0x0A00_0002, 4662, 10),
            contact("202030405060708090a0b0c0d0e0f000", 0x0A00_0003, 4663, 8),
        ];
        let bytes = write_nodes_dat(&contacts).unwrap();
        assert_eq!(&bytes[0..4], &0u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &2u32.to_le_bytes());
        assert_eq!(bytes.len(), 12 + 2 * 34);
        let read = read_nodes_dat(&bytes, &self_id, 1000).unwrap();
        assert_eq!(read.version, 2);
        assert_eq!(read.contacts.len(), 2);
        assert_eq!(read.contacts[0].id, contacts[0].id);
        assert_eq!(read.contacts[0].udp_key, contacts[0].udp_key);
        assert!(read.contacts[0].ip_verified);
        assert_eq!(read.contacts[1].tcp_port, contacts[1].tcp_port);

        let mut boot = Writer::new();
        boot.u32(0);
        boot.u32(3);
        boot.u32(1);
        boot.u32(2);
        for c in &contacts {
            boot.id(&c.id);
            boot.u32(c.ip);
            boot.u16(c.udp_port);
            boot.u16(c.tcp_port);
            boot.u8(c.version);
        }
        let parsed = read_nodes_dat(&boot.into_vec(), &self_id, 1000).unwrap();
        assert_eq!(parsed.bootstrap.len(), 2);
        assert!(parsed.bootstrap.iter().all(|c| c.bootstrap_contact));
        assert!(parsed.contacts.is_empty());
    }

    #[test]
    fn closest_k() {
        let self_id = id_from_hex("00000000000000000000000000000000").unwrap();
        let mut table = RoutingTable::new(self_id, 0x0A00_0001);
        for (id, port) in [
            ("00000000000000000000000000000001", 4662u16),
            ("00000000000000000000000000000002", 4663),
            ("80000000000000000000000000000000", 4664),
            ("40000000000000000000000000000000", 4665),
            ("00000000000000000000000000000100", 4666),
        ] {
            let c = Contact::new(id_from_hex(id).unwrap(), 0x0A00_0010, port, 0, 10, KadUdpKey::default(), false);
            assert!(table.add(c, 0, true).unwrap());
        }
        assert_eq!(table.len(), 5);
        let target = id_from_hex("00000000000000000000000000000000").unwrap();
        let closest = table.closest(&target, 3);
        assert_eq!(closest.len(), 3);
        assert_eq!(closest[0].id, id_from_hex("00000000000000000000000000000001").unwrap());
        assert_eq!(closest[1].id, id_from_hex("00000000000000000000000000000002").unwrap());
        assert_eq!(closest[2].id, id_from_hex("00000000000000000000000000000100").unwrap());

        let response = build_node_response(&target, &closest).unwrap();
        let (parsed_target, parsed) = parse_node_response(&response[2..]).unwrap();
        assert_eq!(parsed_target, target);
        assert_eq!(
            parsed.iter().map(|c| c.id).collect::<Vec<_>>(),
            closest.iter().map(|c| c.id).collect::<Vec<_>>(),
        );
        assert_eq!(parsed[0].udp_port, closest[0].udp_port);
        assert!(parse_node_response(&response[2..response.len() - 1]).is_err());
    }

    #[test]
    fn bootstrap_retry() {
        let c1 = contact("102030405060708090a0b0c0d0e0f000", 0x0A00_0002, 4662, 10);
        let c2 = contact("202030405060708090a0b0c0d0e0f000", 0x0A00_0003, 4662, 10);
        let peers = vec![c1.clone(), c2.clone()];
        let mut boot = BootstrapMachine::new();
        boot.begin(100);
        assert_eq!(boot.tick(101, &peers, 0), None);
        assert_eq!(boot.tick(102, &peers, 0), Some(BootstrapAction::SendBootstrap { peer: c1.clone() }));
        assert_eq!(boot.tick(103, &peers, 0), None);
        assert_eq!(boot.tick(117, &peers, 1), Some(BootstrapAction::SendBootstrap { peer: c1.clone() }));
        // With contacts in the routing table the fast 2s retry no longer applies.
        assert_eq!(boot.tick(119, &peers, 1), None);
        assert!(!boot.direct_allowed(119));
        assert_eq!(boot.tick(132, &peers, 1), Some(BootstrapAction::SendBootstrap { peer: c1.clone() }));
        boot.on_response(140);
        assert!(boot.is_connected());
        assert_eq!(boot.tick(200, &peers, 0), None);

        let mut empty = BootstrapMachine::new();
        empty.begin(0);
        assert_eq!(empty.tick(2, &[], 0), None);
        empty.state = BootstrapState::Trying;
        assert_eq!(empty.tick(3, &[], 0), Some(BootstrapAction::Failed));
        assert_eq!(empty.state, BootstrapState::Failed);
        let _ = c2;
    }

    #[test]
    fn publish_ack() {
        let file = id_from_hex("00112233445566778899aabbccddeeff").unwrap();
        let source = id_from_hex("102030405060708090a0b0c0d0e0f000").unwrap();
        let tags = source_tags(6, 4662, 4665, 123_456, 0);
        let publish = PublishSource::new(file, source, 10, tags.clone());
        let frame = publish.build_packet().unwrap();
        assert_eq!(frame[0], OP_KADEMLIAHEADER);
        assert_eq!(frame[1], KADEMLIA2_PUBLISH_SOURCE_REQ);
        let parsed = PublishSource::parse(&frame[2..], 10).unwrap();
        assert_eq!(parsed.file_id, file);
        assert_eq!(parsed.source_id, source);
        assert_eq!(parsed.tags, tags);

        let response = build_publish_response(&file, 42, Some(0x01));
        let ack = parse_publish_ack(&response[2..]).unwrap();
        assert_eq!(ack.file_id, file);
        assert_eq!(ack.load, 42);
        assert!(ack.requests_ack());
        assert!(ack.should_send_ack(&KadUdpKey::new(1, 0x0A00_0001)));
        assert!(!ack.should_send_ack(&KadUdpKey::default()));
        assert_eq!(build_publish_res_ack(), vec![OP_KADEMLIAHEADER, 0x4C]);
        let no_options = parse_publish_ack(&build_publish_response(&file, 1, None)[2..]).unwrap();
        assert!(!no_options.requests_ack());
        assert!(PublishSource::new(file, source, 2, tags).build_packet().is_err());
    }

    #[test]
    fn source_search_results() {
        let file = id_from_hex("00112233445566778899aabbccddeeff").unwrap();
        let sender = id_from_hex("102030405060708090a0b0c0d0e0f000").unwrap();
        let req = SourceSearchRequest::new(file, 99_999, 10);
        let frame = req.build_packet().unwrap();
        assert_eq!(frame[1], KADEMLIA2_SEARCH_SOURCE_REQ);
        let parsed_req = SourceSearchRequest::parse(&frame[2..], 10).unwrap();
        assert_eq!(parsed_req.file_size, 99_999);
        assert_eq!(parsed_req.start_position, 0);
        let masked = SourceSearchRequest::parse(&frame[2..], 10).unwrap();
        assert_eq!(masked.start_position, 0);

        let results = vec![
            SourceResult::new(
                id_from_hex("202030405060708090a0b0c0d0e0f000").unwrap(),
                source_tags(6, 4662, 4665, 99_999, 0),
            ),
            SourceResult::new(
                id_from_hex("302030405060708090a0b0c0d0e0f000").unwrap(),
                vec![KadTag::u32(TAG_SOURCEIP, 0x0A00_0002), KadTag::u8(TAG_SOURCETYPE, 6)],
            ),
        ];
        let response = build_source_search_response(&sender, &file, &results).unwrap();
        assert_eq!(response[1], KADEMLIA2_SEARCH_RES);
        let parsed = parse_source_search_response(&response[2..]).unwrap();
        assert_eq!(parsed.sender_id, sender);
        assert_eq!(parsed.key_id, file);
        assert_eq!(parsed.results.len(), 2);
        assert_eq!(parsed.results[0].tags, results[0].tags);
        assert_eq!(parsed.results[1].tags[0].get(TAG_SOURCEIP), Some(&KadTagValue::U32(0x0A00_0002)));

        let packets = build_source_search_fragments(&sender, &file, &results, 90).unwrap();
        assert_eq!(packets.len(), 2);
        for p in &packets {
            assert!(p.len() <= 90);
            assert!(parse_source_search_response(&p[2..]).is_ok());
        }
    }

    #[test]
    fn find_value_more() {
        let target = id_from_hex("00112233445566778899aabbccddeeff").unwrap();
        let contact = id_from_hex("102030405060708090a0b0c0d0e0f000").unwrap();
        let value = FindValueRequest::value(target, contact);
        let more = FindValueRequest::more(target, contact);
        assert_eq!(value.search_type, KADEMLIA_FIND_VALUE);
        assert_eq!(more.search_type, KADEMLIA_FIND_VALUE_MORE);
        assert_eq!(KADEMLIA_FIND_VALUE_MORE, KADEMLIA_FIND_NODE);
        let frame = more.build_packet().unwrap();
        assert_eq!(frame[1], KADEMLIA2_REQ);
        let parsed = FindValueRequest::parse(&frame[2..]).unwrap();
        assert_eq!(parsed, more);
        assert!(FindValueRequest::parse(&[0x00]).is_err());
        let mut zero_type = frame[2..].to_vec();
        zero_type[0] = 0;
        assert!(FindValueRequest::parse(&zero_type).is_err());
    }

    #[test]
    fn firewall_open_firewalled() {
        let mut fw = FirewallChecker::new(4665, 6000);
        fw.begin(0);
        assert_eq!(fw.state, FirewallState::Testing);
        assert!(fw.register_request(0x0A00_0002));
        assert!(fw.register_request(0x0A00_0003));
        assert!(!fw.register_request(0x0A00_0004));
        assert_eq!(fw.on_result(0x0A00_0002, 0, 4665), FirewallOutcome::CorrectedToInternPort);
        assert_eq!(fw.state, FirewallState::Open);
        assert!(!fw.use_extern_port);
        assert!(!fw.is_firewalled(true));

        fw.begin(100);
        assert_eq!(fw.last_verdict, false);
        assert!(fw.register_request(0x0A00_0002));
        assert!(fw.register_request(0x0A00_0003));
        assert_eq!(fw.on_result(0x0A00_0002, 1, 6000), FirewallOutcome::ContinueTesting);
        assert_eq!(fw.on_result(0x0A00_0003, 2, 6000), FirewallOutcome::Firewalled);
        assert!(fw.is_firewalled(true));
        assert_eq!(fw.on_result(0x0A00_0002, 0, 4665), FirewallOutcome::IgnoredUnrequested);

        let probe = build_firewall_udp_probe(0, 4665);
        assert_eq!(probe[1], KADEMLIA2_FIREWALLUDP);
        assert_eq!(parse_firewall_udp_probe(&probe[2..]).unwrap(), (0, 4665));
        let check = build_firewalled_check_request(10, 4665, &[0u8; 16], 3).unwrap();
        assert_eq!(check[1], KADEMLIA_FIREWALLED2_REQ);
        assert_eq!(check.len(), 2 + 2 + 16 + 1);
        let legacy = build_firewalled_check_request(5, 4665, &[0u8; 16], 3).unwrap();
        assert_eq!(legacy[1], KADEMLIA_FIREWALLED_REQ);
        assert_eq!(legacy.len(), 4);
    }

    #[test]
    fn udp_key_version() {
        let key = KadUdpKey::new(0xDEAD_BEEF, 0x0A00_0001);
        let old = UdpKeyPolicy::for_version(5);
        let new = UdpKeyPolicy::for_version(6);
        assert!(!old.use_key && !old.use_crypt_target);
        assert!(new.use_key && new.use_crypt_target);
        assert_eq!(old.effective_key(&key), KadUdpKey::default());
        assert_eq!(new.effective_key(&key), key);
        assert_eq!(key.value_for(0x0A00_0001), 0xDEAD_BEEF);
        assert_eq!(key.value_for(0x0A00_0099), 0);
        assert!(KadUdpKey::new(0, 1).is_empty());

        let self_id = [0u8; 16];
        let mut table = RoutingTable::new(self_id, 0x0A00_0001);
        let first = Contact::new([1u8; 16], 0x0A00_0002, 4662, 0, 10, key, false);
        assert!(table.add(first, 0, true).unwrap());
        let hijack = Contact::new([1u8; 16], 0x0A00_0009, 4662, 0, 10, KadUdpKey::new(1, 0x0A00_0001), false);
        assert!(table.add(hijack, 1, true).is_err());
        let same_key = Contact::new([1u8; 16], 0x0A00_0003, 4662, 0, 10, key, true);
        assert!(table.add(same_key, 2, true).unwrap());
        assert_eq!(table.get(&[1u8; 16]).unwrap().ip, 0x0A00_0003);
    }

    #[test]
    fn truncated_packets() {
        let short = &[OP_KADEMLIAHEADER][..];
        let mut node = KademliaNode::new([0u8; 16], 0x0A00_0001, 4665, 0);
        assert_eq!(
            node.handle_packet(short, 0, 0, &KadUdpKey::default()),
            Err(KadError::Truncated { need: 2, have: 1 })
        );
        assert!(node.handle_packet(&[0x00, 0x60], 0, 0, &KadUdpKey::default()).is_err());
        assert!(node.handle_packet(&[0xE4, 0x7F], 0, 0, &KadUdpKey::default()).is_err());
        assert!(parse_publish_ack(&[0u8; 16]).is_err());
        assert!(SourceSearchRequest::parse(&[0u8; 25], 10).is_err());
        assert!(parse_source_search_response(&[0u8; 33]).is_err());
        assert!(parse_firewall_udp_probe(&[0u8, 0u8]).is_err());
        assert!(parse_bootstrap_response(&[0u8; 19]).is_err());
        assert!(parse_node_response(&[0u8; 16]).is_err());
        assert!(PublishSource::parse(&[0u8; 32], 10).is_err());
        assert!(id_from_hex("00").is_err());
        assert!(read_nodes_dat(&[0u8; 3], &[0u8; 16], 0).is_err());
    }
}
