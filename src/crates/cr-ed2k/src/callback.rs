//! P0-03 — eMule 0.60d low-ID callback wire codec (pure functions, std-only).
//!
//! # Source baseline (read-only, checked byte-for-byte)
//!
//! All formats below were verified against `D:/Source/eMule0.60d-Sources/srchybrid/`
//! (eMule 0.60d). No field is synthesised; where the task's suggested signature
//! disagreed with the source, the source wins and the difference is recorded here.
//!
//! | Opcode | Name | Direction / builder or handler |
//! |---|---|---|
//! | `0x1C` | `OP_CALLBACKREQUEST` | client -> server; `BaseClient.cpp::CUpDownClient::TryToConnect` (lines 1471-1479) |
//! | `0x35` | `OP_CALLBACKREQUESTED` | server -> client; `ServerSocket.cpp::CServerSocket::ProcessPacket` (lines 513-567) |
//! | `0x36` | `OP_CALLBACK_FAIL` | server -> client; `ServerSocket.cpp::ProcessPacket` (lines 569-572) |
//! | `0x99` | `OP_CALLBACK` | buddy -> low-ID client (TCP); `kademlia/net/KademliaUDPListener.cpp::Process_KADEMLIA_CALLBACK_REQ` (lines 1774-1807) builds it, `ListenSocket.cpp::CClientReqSocket::ProcessPacket` (lines 1479-1513) consumes it |
//! | `0x9A` | `OP_REASKCALLBACKTCP` | buddy -> source (TCP); `ClientUDPSocket.cpp::CClientUDPSocket::ProcessPacket` (lines 202-223) builds it from a `0x94`, `ListenSocket.cpp` (lines 1547-1632) consumes it |
//! | `0x94` | `OP_REASKCALLBACKUDP` | low-ID client -> buddy (UDP); `DownloadClient.cpp::CUpDownClient::SendUDPReask` (lines 1445-1466) builds it |
//! | `0x95` | `OP_DIRECTCALLBACKREQ` | low-ID client -> UDP-open client; `BaseClient.cpp::TryToConnect` (lines 1445-1459) builds it, `ClientUDPSocket.cpp` (lines 367-398) consumes it |
//!
//! Opcode constants themselves are from `Opcodes.h` lines 166, 174-175,
//! 269-270 and 294-295. The integer helpers `PeekUInt16/32` and
//! `PokeUInt16/32` in `SafeFile.h` (lines 160-198) are raw unaligned little-endian
//! host loads/stores; `CSafeMemFile::{Read,Write}UInt32` (`SafeFile.cpp` lines 48-53,
//! 151-154) are equally raw 4-byte copies. `ReadHash16`/`WriteHash16`/
//! `ReadUInt128`/`WriteUInt128` (`SafeFile.cpp` lines 62-69, 161-169) are verbatim
//! 16-byte copies. All `u16` fields below are therefore little-endian; all 16-byte
//! hashes are copied verbatim; all IP fields are the raw four wire bytes.
//!
//! # Byte formats (payload = bytes after the 1-byte opcode)
//!
//! - `0x1C`: `<clientID u32 LE>` — exactly 4 bytes. `PokeUInt32(packet->pBuffer,
//!   m_nUserIDHybrid)`. **There is no userhash field in 0.60d**, so the suggested
//!   `build_callback_request(id, use_hash?)` is implemented as
//!   [`build_callback_request`]`(id)`; no hash bytes are invented.
//! - `0x35`: legacy 6-byte form `<IP 4><PORT 2 LE>`; extended 23-byte form
//!   `<IP 4><PORT 2 LE><crypt_options u8><userhash 16>` (`packet[6]` and
//!   `packet + 7`). Both forms exist in the source: `size >= 6` is accepted and
//!   `size >= 23` selects the crypt/hash branch. `crypt_options` bit layout comes
//!   from `BaseClient.cpp::SetConnectOptions` (lines 2989-2995) and
//!   `OtherFunctions.cpp::GetMyConnectOptions` (lines 3798-3814): bit 0 crypt
//!   supported, bit 1 crypt requested, bit 2 crypt required, bit 3 direct UDP
//!   callback. The 0x35 handler explicitly clears direct-UDP-callback support.
//! - `0x36`: empty payload (`ServerSocket.cpp` only debug-logs it).
//! - `0x99`: `<check_hash 16><file_hash 16><IP 4><tcp_port u16 LE>` — 38 bytes.
//!   `Opcodes.h`'s comment `<HASH 16><HASH 16><uint 16>` describes the *inbound*
//!   `KADEMLIA_CALLBACK_REQ` (34 bytes), not the emitted `0x99`: the buddy appends
//!   `WriteUInt32(uIP)` before `WriteUInt16(uTCP)` (`KademliaUDPListener.cpp`
//!   lines 1799-1800), and `ListenSocket.cpp` lines 1503-1504 reads the 4-byte IP
//!   before the 2-byte port. The suggested `build_callback(hash1, hash2, port)`
//!   is therefore [`build_callback`]`(hash1, hash2, ip, port)`.
//! - `0x9A`: `<dest_ip 4><dest_port 2 LE><file_hash 16>[extended UDP info...]`.
//! - `0x94`: `<buddy_id 16><file_hash 16>[part_status u16 if UDPVersion>3]
//!   [complete_sources u16 if UDPVersion>2]`. Version-dependent trailing fields
//!   are kept opaque in [`ReaskCallbackUdp::tail`] instead of being guessed.
//! - `0x95`: `<tcp_port u16 LE><userhash 16><connect_options u8>` — 19 bytes.
//!
//! # State-machine triggers (why these bytes exist)
//!
//! - Low ID is `id < 0x01000000` (`UpDownClient.h:110`, `HasLowID()`). Only then
//!   does `TryToConnect` take a callback path: direct callback (4), server
//!   callback (6) or Kad buddy callback (7).
//! - `0x1C` is sent only when `m_eConnectingState = CCS_SERVERCALLBACK` and the
//!   target is on our local server; the answer is a `0x35`, which calls
//!   `client->TryToConnect()`.
//! - `0x95` is sent only when `m_eConnectingState = CCS_DIRECTCALLBACK` and the
//!   peer supports direct UDP callback; the receiver only accepts it while Kad
//!   is running and firewalled, then calls `TryToConnect()`.
//! - `0x94` is sent by a low-ID client with a verified buddy; the buddy checks
//!   the first 16 bytes against its own buddy ID, overwrites bytes 10..13 with
//!   the observed source IP and bytes 14..15 with the source port, and forwards
//!   the tail as `0x9A` over TCP.
//! - `0x99` is emitted by the buddy after `KADEMLIA_CALLBACK_REQ` (which requires
//!   at least 34 bytes). The low-ID client XORs `check_hash` with `CUInt128(true)`
//!   (all 16 bytes `0xFF`, see `kademlia/utils/UInt128.cpp:53-60`) and requires it
//!   to equal its own Kad ID, then looks up the file and calls `TryToConnect(true)`.
//!
//! # Strictness
//!
//! Decoders reject any length that is not one of the source-defined forms.
//! eMule itself is lenient (e.g. `0x35` accepts every `size >= 6` and ignores
//! trailing bytes; `0x94` only guards `size < 17`), but a codec that returns
//! `Ok` for a truncated extended form would hide a malformed packet. Every
//! such deviation is deliberate and documented above.

use std::fmt;

/// `id < 0x01000000` — eMule `UpDownClient.h:110` (`HasLowID()`).
pub const LOW_ID_LIMIT: u32 = 0x0100_0000;

pub const OP_CALLBACKREQUEST: u8 = 0x1C;
pub const OP_CALLBACKREQUESTED: u8 = 0x35;
pub const OP_CALLBACK_FAIL: u8 = 0x36;
pub const OP_CALLBACK: u8 = 0x99;
pub const OP_REASKCALLBACKTCP: u8 = 0x9A;
pub const OP_REASKCALLBACKUDP: u8 = 0x94;
pub const OP_DIRECTCALLBACKREQ: u8 = 0x95;

/// Sizes of the two `OP_CALLBACKREQUESTED` forms (`ServerSocket.cpp:516,541`).
pub const CALLBACK_REQUESTED_LEGACY_LEN: usize = 6;
pub const CALLBACK_REQUESTED_EXTENDED_LEN: usize = 23;
pub const CALLBACK_BODY_LEN: usize = 38;
pub const REASK_CALLBACK_TCP_MIN_LEN: usize = 22;
pub const REASK_CALLBACK_UDP_MIN_LEN: usize = 32;
pub const DIRECT_CALLBACK_REQ_LEN: usize = 19;

/// Crypt/direct-callback option bits (`OtherFunctions.cpp:3798-3814`).
pub const CRYPT_SUPPORT: u8 = 0x01;
pub const CRYPT_REQUEST: u8 = 0x02;
pub const CRYPT_REQUIRE: u8 = 0x04;
pub const DIRECT_UDP_CALLBACK: u8 = 0x08;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackError {
    /// A required prefix was missing.
    TooShort { need: usize, got: usize },
    /// The length did not match any source-defined form.
    InvalidLength { expected: &'static str, got: usize },
    /// A field was present but invalid (e.g. a non-empty `0x36`).
    InvalidField(&'static str),
}

impl fmt::Display for CallbackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CallbackError::TooShort { need, got } => {
                write!(f, "callback payload too short: need {need} bytes, got {got}")
            }
            CallbackError::InvalidLength { expected, got } => {
                write!(f, "callback payload length {got}, expected {expected}")
            }
            CallbackError::InvalidField(what) => write!(f, "invalid callback field: {what}"),
        }
    }
}

impl std::error::Error for CallbackError {}

type Result<T> = std::result::Result<T, CallbackError>;

fn need(payload: &[u8], n: usize) -> Result<()> {
    if payload.len() < n {
        Err(CallbackError::TooShort { need: n, got: payload.len() })
    } else {
        Ok(())
    }
}

fn hash16(payload: &[u8], off: usize) -> [u8; 16] {
    let mut h = [0u8; 16];
    h.copy_from_slice(&payload[off..off + 16]);
    h
}

/// Prepend the eD2k opcode byte. The protocol header (`0xE3`, `0xE1`, ...)
/// is *not* included; builders in this module likewise return the body only.
pub fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + payload.len());
    out.push(opcode);
    out.extend_from_slice(payload);
    out
}

/// `UpDownClient.h:110` — `m_nUserIDHybrid < 0x01000000`.
pub fn is_low_id(id: u32) -> bool {
    id < LOW_ID_LIMIT
}

// ------------------------------------------------------------ 0x1C request --

/// `BaseClient.cpp:1473-1474`: `PokeUInt32(packet->pBuffer, m_nUserIDHybrid)`.
/// Returns the 4-byte body; wrap with [`frame`]`(OP_CALLBACKREQUEST, ...)`.
pub fn build_callback_request(id: u32) -> Vec<u8> {
    id.to_le_bytes().to_vec()
}

/// Server-side mirror of `0x1C` (4-byte `<ID u32 LE>`).
pub fn parse_callback_request(payload: &[u8]) -> Result<u32> {
    need(payload, 4)?;
    if payload.len() != 4 {
        return Err(CallbackError::InvalidLength { expected: "exactly 4 bytes", got: payload.len() });
    }
    Ok(u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]))
}

// ---------------------------------------------------------- 0x35 requested --

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallbackRequested {
    /// Raw four wire bytes; eMule stores them in `PeekUInt32(packet)`'s memory
    /// representation (network byte order as a dotted quad).
    pub ip: [u8; 4],
    /// Little-endian `PeekUInt16(packet + 4)`.
    pub port: u16,
    /// `Some` only for the 23-byte extended form (`packet[6]`).
    pub crypt_options: Option<u8>,
    /// `Some` only for the 23-byte extended form (`packet + 7`).
    pub userhash: Option<[u8; 16]>,
}

impl CallbackRequested {
    pub fn is_extended(&self) -> bool {
        self.crypt_options.is_some()
    }
}

/// Build either source-defined `0x35` form: 6 bytes when `crypt_options` and
/// `userhash` are both `None`, 23 bytes when both are `Some`. Any other
/// combination is rejected rather than emitting a half-written extended form.
pub fn build_callback_requested(
    ip: [u8; 4],
    port: u16,
    crypt_options: Option<u8>,
    userhash: Option<[u8; 16]>,
) -> Result<Vec<u8>> {
    match (crypt_options, userhash) {
        (None, None) => {
            let mut out = Vec::with_capacity(CALLBACK_REQUESTED_LEGACY_LEN);
            out.extend_from_slice(&ip);
            out.extend_from_slice(&port.to_le_bytes());
            Ok(out)
        }
        (Some(opts), Some(hash)) => {
            let mut out = Vec::with_capacity(CALLBACK_REQUESTED_EXTENDED_LEN);
            out.extend_from_slice(&ip);
            out.extend_from_slice(&port.to_le_bytes());
            out.push(opts);
            out.extend_from_slice(&hash);
            Ok(out)
        }
        _ => Err(CallbackError::InvalidField(
            "crypt_options and userhash must both be present or both absent",
        )),
    }
}

/// `ServerSocket.cpp:516-564`. Exactly 6 or 23 bytes are accepted; 7..=22 is a
/// truncated extended form and >23 has trailing garbage, both rejected.
pub fn parse_callback_requested(payload: &[u8]) -> Result<CallbackRequested> {
    need(payload, CALLBACK_REQUESTED_LEGACY_LEN)?;
    let mut ip = [0u8; 4];
    ip.copy_from_slice(&payload[0..4]);
    let port = u16::from_le_bytes([payload[4], payload[5]]);
    match payload.len() {
        CALLBACK_REQUESTED_LEGACY_LEN => Ok(CallbackRequested {
            ip,
            port,
            crypt_options: None,
            userhash: None,
        }),
        CALLBACK_REQUESTED_EXTENDED_LEN => Ok(CallbackRequested {
            ip,
            port,
            crypt_options: Some(payload[6]),
            userhash: Some(hash16(payload, 7)),
        }),
        7..=22 => Err(CallbackError::TooShort {
            need: CALLBACK_REQUESTED_EXTENDED_LEN,
            got: payload.len(),
        }),
        got => Err(CallbackError::InvalidLength {
            expected: "6 or 23 bytes",
            got,
        }),
    }
}

// ------------------------------------------------------------- 0x36 fail ----

/// `ServerSocket.cpp:569-572` — `OP_CALLBACK_FAIL` has no payload at all.
pub fn parse_callback_fail(payload: &[u8]) -> Result<()> {
    if payload.is_empty() {
        Ok(())
    } else {
        Err(CallbackError::InvalidLength {
            expected: "empty payload (0 bytes)",
            got: payload.len(),
        })
    }
}

// --------------------------------------------------------- 0x99 callback ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callback {
    /// First `WriteUInt128(&uCheck)` — opaque, copied verbatim.
    pub check_hash: [u8; 16],
    /// `WriteUInt128(&uFile)` — the requested file's hash.
    pub file_hash: [u8; 16],
    /// `WriteUInt32(uIP)` — raw four wire bytes of the source IP.
    pub ip: [u8; 4],
    /// `WriteUInt16(uTCP)` — little-endian TCP port of the source.
    pub tcp_port: u16,
}

/// `KademliaUDPListener.cpp:1797-1800`. `ip` must be the raw four wire bytes;
/// they are written verbatim by `CSafeMemFile::WriteUInt32`.
pub fn build_callback(
    hash1: &[u8; 16],
    hash2: &[u8; 16],
    ip: [u8; 4],
    port: u16,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(CALLBACK_BODY_LEN);
    out.extend_from_slice(hash1);
    out.extend_from_slice(hash2);
    out.extend_from_slice(&ip);
    out.extend_from_slice(&port.to_le_bytes());
    out
}

/// `ListenSocket.cpp:1487-1504`. The receiver applies the XOR check separately
/// via [`check_hash_matches_kad_id`].
pub fn parse_callback(payload: &[u8]) -> Result<Callback> {
    need(payload, CALLBACK_BODY_LEN)?;
    if payload.len() != CALLBACK_BODY_LEN {
        return Err(CallbackError::InvalidLength {
            expected: "exactly 38 bytes",
            got: payload.len(),
        });
    }
    let mut ip = [0u8; 4];
    ip.copy_from_slice(&payload[32..36]);
    Ok(Callback {
        check_hash: hash16(payload, 0),
        file_hash: hash16(payload, 16),
        ip,
        tcp_port: u16::from_le_bytes([payload[36], payload[37]]),
    })
}

/// `ListenSocket.cpp:1488-1491`: `check.Xor(CUInt128(true))` must equal our
/// Kad ID. `CUInt128(true)` is all 16 bytes `0xFF`
/// (`kademlia/utils/UInt128.cpp:53-60`), so this is a bytewise XOR with `0xFF`.
pub fn check_hash_matches_kad_id(check_hash: &[u8; 16], kad_id: &[u8; 16]) -> bool {
    check_hash.iter().zip(kad_id).all(|(a, b)| a ^ 0xFF == *b)
}

// --------------------------------------------- 0x9A reask callback (TCP) ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaskCallbackTcp {
    pub dest_ip: [u8; 4],
    pub dest_port: u16,
    pub file_hash: [u8; 16],
    /// Version-dependent UDP extended info, kept opaque.
    pub tail: Vec<u8>,
}

/// `ClientUDPSocket.cpp:212-218` builds this from a `0x94` by overwriting
/// bytes 10..13 with the observed IP and 14..15 with the port, then forwarding
/// from offset 10.
pub fn build_reask_callback_tcp(
    dest_ip: [u8; 4],
    dest_port: u16,
    file_hash: &[u8; 16],
    tail: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(REASK_CALLBACK_TCP_MIN_LEN + tail.len());
    out.extend_from_slice(&dest_ip);
    out.extend_from_slice(&dest_port.to_le_bytes());
    out.extend_from_slice(file_hash);
    out.extend_from_slice(tail);
    out
}

/// `ListenSocket.cpp:1557-1561` reads IP, port, then the 16-byte file hash.
pub fn parse_reask_callback_tcp(payload: &[u8]) -> Result<ReaskCallbackTcp> {
    need(payload, REASK_CALLBACK_TCP_MIN_LEN)?;
    let mut dest_ip = [0u8; 4];
    dest_ip.copy_from_slice(&payload[0..4]);
    Ok(ReaskCallbackTcp {
        dest_ip,
        dest_port: u16::from_le_bytes([payload[4], payload[5]]),
        file_hash: hash16(payload, 6),
        tail: payload[REASK_CALLBACK_TCP_MIN_LEN..].to_vec(),
    })
}

// --------------------------------------------- 0x94 reask callback (UDP) ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaskCallbackUdp {
    /// `WriteHash16(GetBuddyID())`; compared with `md4equ` by the buddy.
    pub buddy_id: [u8; 16],
    /// `WriteHash16(m_reqfile->GetFileHash())`.
    pub file_hash: [u8; 16],
    /// Part status / complete-sources fields, present per UDP version.
    pub tail: Vec<u8>,
}

/// `DownloadClient.cpp:1447-1457`: buddy ID, file hash, then optional
/// version-dependent fields supplied verbatim by the caller.
pub fn build_reask_callback_udp(
    buddy_id: &[u8; 16],
    file_hash: &[u8; 16],
    tail: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(REASK_CALLBACK_UDP_MIN_LEN + tail.len());
    out.extend_from_slice(buddy_id);
    out.extend_from_slice(file_hash);
    out.extend_from_slice(tail);
    out
}

/// `DownloadClient.cpp:1448-1449` always writes 32 bytes (buddy ID + file
/// hash). `ClientUDPSocket.cpp:209` only guards `size < 17`, but a payload
/// shorter than 32 cannot contain the file hash the forwarding path needs.
pub fn parse_reask_callback_udp(payload: &[u8]) -> Result<ReaskCallbackUdp> {
    need(payload, REASK_CALLBACK_UDP_MIN_LEN)?;
    Ok(ReaskCallbackUdp {
        buddy_id: hash16(payload, 0),
        file_hash: hash16(payload, 16),
        tail: payload[REASK_CALLBACK_UDP_MIN_LEN..].to_vec(),
    })
}

// ------------------------------------------------- 0x95 direct callback ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectCallbackReq {
    pub tcp_port: u16,
    pub userhash: [u8; 16],
    pub connect_options: u8,
}

impl DirectCallbackReq {
    pub fn crypt_support(&self) -> bool {
        self.connect_options & CRYPT_SUPPORT != 0
    }
    pub fn crypt_request(&self) -> bool {
        self.connect_options & CRYPT_REQUEST != 0
    }
    pub fn crypt_require(&self) -> bool {
        self.connect_options & CRYPT_REQUIRE != 0
    }
    pub fn direct_udp_callback(&self) -> bool {
        self.connect_options & DIRECT_UDP_CALLBACK != 0
    }
}

/// `BaseClient.cpp:1448-1452`: `WriteUInt16(GetPort())`, `WriteHash16(userhash)`,
/// `WriteUInt8(GetMyConnectOptions(true, false))`.
pub fn build_direct_callback_req(port: u16, userhash: &[u8; 16], connect_options: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(DIRECT_CALLBACK_REQ_LEN);
    out.extend_from_slice(&port.to_le_bytes());
    out.extend_from_slice(userhash);
    out.push(connect_options);
    out
}

/// `ClientUDPSocket.cpp:378-382` reads the same three fields in the same order.
pub fn parse_direct_callback_req(payload: &[u8]) -> Result<DirectCallbackReq> {
    need(payload, DIRECT_CALLBACK_REQ_LEN)?;
    if payload.len() != DIRECT_CALLBACK_REQ_LEN {
        return Err(CallbackError::InvalidLength {
            expected: "exactly 19 bytes",
            got: payload.len(),
        });
    }
    Ok(DirectCallbackReq {
        tcp_port: u16::from_le_bytes([payload[0], payload[1]]),
        userhash: hash16(payload, 2),
        connect_options: payload[18],
    })
}

// ------------------------------------------------------- runtime session ----

/// Observable callback state. This is deliberately a recording state machine:
/// receiving `0x35` means "server asked us to call back", not "callback worked".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackState {
    Idle,
    LowIdRequestSent { low_id: u32 },
    ServerCallbackRequested(CallbackRequested),
    ServerCallbackFailed,
    BuddyCallback(Callback),
    BuddyReaskTcp(ReaskCallbackTcp),
    BuddyReaskUdp(ReaskCallbackUdp),
    DirectCallback(DirectCallbackReq),
}

/// One parsed callback frame delivered to [`CallbackSession::on_frame`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackEvent {
    ServerCallbackRequested(CallbackRequested),
    ServerCallbackFailed,
    BuddyCallback(Callback),
    BuddyReaskTcp(ReaskCallbackTcp),
    BuddyReaskUdp(ReaskCallbackUdp),
    DirectCallback(DirectCallbackReq),
    Ignored { opcode: u8 },
}

/// Minimal runtime-facing callback state machine used by the CLI socket probes.
/// It never marks a callback "successful": eMule only reaches `TryToConnect()`
/// after the outer client/transfer state machine accepts the event.
#[derive(Debug, Clone)]
pub struct CallbackSession {
    low_id: u32,
    state: CallbackState,
    events: Vec<CallbackEvent>,
}

impl CallbackSession {
    pub fn new(low_id: u32) -> Self {
        Self { low_id, state: CallbackState::Idle, events: Vec::new() }
    }

    pub fn low_id(&self) -> u32 {
        self.low_id
    }

    pub fn state(&self) -> &CallbackState {
        &self.state
    }

    pub fn events(&self) -> &[CallbackEvent] {
        &self.events
    }

    /// `BaseClient.cpp::TryToConnect` server-callback branch, `0x1C` body.
    /// The eD2k `0xE3` header is added by the socket layer, not this codec.
    pub fn request_payload(&mut self) -> Vec<u8> {
        self.state = CallbackState::LowIdRequestSent { low_id: self.low_id };
        build_callback_request(self.low_id)
    }

    /// Feed one already-framed callback-family payload into the session.
    pub fn on_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<CallbackEvent> {
        let event = match opcode {
            OP_CALLBACKREQUEST => {
                let id = parse_callback_request(payload)?;
                CallbackEvent::Ignored { opcode: id_to_event_opcode(id) }
            }
            OP_CALLBACKREQUESTED => {
                let value = parse_callback_requested(payload)?;
                self.state = CallbackState::ServerCallbackRequested(value.clone());
                CallbackEvent::ServerCallbackRequested(value)
            }
            OP_CALLBACK_FAIL => {
                parse_callback_fail(payload)?;
                self.state = CallbackState::ServerCallbackFailed;
                CallbackEvent::ServerCallbackFailed
            }
            OP_CALLBACK => {
                let value = parse_callback(payload)?;
                self.state = CallbackState::BuddyCallback(value.clone());
                CallbackEvent::BuddyCallback(value)
            }
            OP_REASKCALLBACKTCP => {
                let value = parse_reask_callback_tcp(payload)?;
                self.state = CallbackState::BuddyReaskTcp(value.clone());
                CallbackEvent::BuddyReaskTcp(value)
            }
            OP_REASKCALLBACKUDP => {
                let value = parse_reask_callback_udp(payload)?;
                self.state = CallbackState::BuddyReaskUdp(value.clone());
                CallbackEvent::BuddyReaskUdp(value)
            }
            OP_DIRECTCALLBACKREQ => {
                let value = parse_direct_callback_req(payload)?;
                self.state = CallbackState::DirectCallback(value.clone());
                CallbackEvent::DirectCallback(value)
            }
            other => CallbackEvent::Ignored { opcode: other },
        };
        self.events.push(event.clone());
        Ok(event)
    }

    /// `DownloadClient.cpp::SendUDPReask`, payload only (UDP header added by caller).
    pub fn buddy_reask_payload(
        buddy_id: &[u8; 16],
        file_hash: &[u8; 16],
        tail: &[u8],
    ) -> Vec<u8> {
        build_reask_callback_udp(buddy_id, file_hash, tail)
    }

    /// `BaseClient.cpp::TryToConnect` direct-UDP-callback branch, payload only.
    pub fn direct_callback_payload(port: u16, userhash: &[u8; 16], connect_options: u8) -> Vec<u8> {
        build_direct_callback_req(port, userhash, connect_options)
    }
}

fn id_to_event_opcode(_id: u32) -> u8 {
    // Keep the parsed value observable without pretending a request is a reply.
    OP_CALLBACKREQUEST
}

#[cfg(test)]
mod tests {
    use super::*;

    const H1: [u8; 16] = [0xA0; 16];
    const H2: [u8; 16] = [0xB0; 16];
    const IP: [u8; 4] = [192, 168, 1, 2];
    const PORT: u16 = 4662; // 0x1236

    #[test]
    fn low_id_boundary_matches_updownclient_h() {
        assert!(is_low_id(0));
        assert!(is_low_id(0x00FF_FFFF));
        assert!(!is_low_id(LOW_ID_LIMIT)); // 0x01000000 is a high ID
        assert!(!is_low_id(0x0100_0001));
        assert!(!is_low_id(u32::MAX));
    }

    #[test]
    fn opcode_0x1c_legal_vector_and_truncation() {
        let id = 0x00BE_EF01; // low ID
        let body = build_callback_request(id);
        assert_eq!(body, vec![0x01, 0xEF, 0xBE, 0x00]);
        assert_eq!(frame(OP_CALLBACKREQUEST, &body), vec![0x1C, 0x01, 0xEF, 0xBE, 0x00]);
        assert_eq!(parse_callback_request(&body), Ok(id));

        assert!(matches!(
            parse_callback_request(&body[..3]),
            Err(CallbackError::TooShort { need: 4, got: 3 })
        ));
        assert!(matches!(
            parse_callback_request(&[0, 0, 0, 0, 0]),
            Err(CallbackError::InvalidLength { .. })
        ));
    }

    #[test]
    fn opcode_0x35_legacy_and_extended_forms_differ() {
        // Legacy: 6 bytes, no crypt options and no userhash.
        let old = build_callback_requested(IP, PORT, None, None).unwrap();
        assert_eq!(old, vec![192, 168, 1, 2, 0x36, 0x12]);
        assert_eq!(frame(OP_CALLBACKREQUESTED, &old)[0], 0x35);
        let parsed_old = parse_callback_requested(&old).unwrap();
        assert_eq!(parsed_old.ip, IP);
        assert_eq!(parsed_old.port, PORT);
        assert!(!parsed_old.is_extended());
        assert_eq!(parsed_old.crypt_options, None);
        assert_eq!(parsed_old.userhash, None);

        // Extended: 23 bytes, crypt flags + userhash.
        let hash = [0x10u8; 16];
        let opts = CRYPT_SUPPORT | CRYPT_REQUEST | CRYPT_REQUIRE; // 0x07
        let new = build_callback_requested(IP, PORT, Some(opts), Some(hash)).unwrap();
        assert_eq!(new.len(), 23);
        assert_eq!(&new[..6], &old[..]);
        assert_eq!(new[6], 0x07);
        assert_eq!(&new[7..], &hash[..]);
        let parsed_new = parse_callback_requested(&new).unwrap();
        assert!(parsed_new.is_extended());
        assert_eq!(parsed_new.crypt_options, Some(0x07));
        assert_eq!(parsed_new.userhash, Some(hash));
    }

    #[test]
    fn opcode_0x35_truncated_and_malformed() {
        assert!(matches!(
            parse_callback_requested(&[]),
            Err(CallbackError::TooShort { need: 6, .. })
        ));
        assert!(matches!(
            parse_callback_requested(&[1, 2, 3, 4, 5]),
            Err(CallbackError::TooShort { need: 6, got: 5 })
        ));
        // 7..=22 bytes is a truncated extended form.
        for n in 7..=22 {
            let buf = vec![0u8; n];
            assert!(parse_callback_requested(&buf).is_err(), "len {n} must fail");
        }
        // More than 23 bytes has trailing garbage.
        assert!(matches!(
            parse_callback_requested(&vec![0u8; 24]),
            Err(CallbackError::InvalidLength { .. })
        ));
        // A half-extended builder is rejected.
        assert!(build_callback_requested(IP, PORT, Some(0), None).is_err());
        assert!(build_callback_requested(IP, PORT, None, Some(H1)).is_err());
    }

    #[test]
    fn opcode_0x36_is_empty() {
        assert_eq!(frame(OP_CALLBACK_FAIL, &[]), vec![0x36]);
        assert_eq!(parse_callback_fail(&[]), Ok(()));
        assert!(parse_callback_fail(&[0x00]).is_err());
    }

    #[test]
    fn opcode_0x99_legal_vector_xor_check_and_truncation() {
        let ip = [203, 0, 113, 5];
        let port = 4712u16; // 0x1268
        let body = build_callback(&H1, &H2, ip, port);
        assert_eq!(body.len(), 38);
        assert_eq!(frame(OP_CALLBACK, &body)[0], 0x99);
        let parsed = parse_callback(&body).unwrap();
        assert_eq!(parsed.check_hash, H1);
        assert_eq!(parsed.file_hash, H2);
        assert_eq!(parsed.ip, ip);
        assert_eq!(parsed.tcp_port, port);

        // ListenSocket.cpp:1490 — check ^ 0xFF... == our Kad ID.
        let kad_id = [0x5Fu8; 16]; // 0xA0 ^ 0xFF
        assert!(check_hash_matches_kad_id(&parsed.check_hash, &kad_id));
        assert!(!check_hash_matches_kad_id(&parsed.check_hash, &H1));

        for n in [0usize, 16, 32, 34, 37] {
            assert!(parse_callback(&body[..n]).is_err(), "len {n} must fail");
        }
        assert!(parse_callback(&[0u8; 39]).is_err());
    }

    #[test]
    fn opcode_0x9a_legal_vector_and_truncation() {
        let dest_ip = [10, 0, 0, 7];
        let dest_port = PORT;
        let tail = [0x01, 0x02];
        let body = build_reask_callback_tcp(dest_ip, dest_port, &H2, &tail);
        assert_eq!(frame(OP_REASKCALLBACKTCP, &body)[0], 0x9A);
        let parsed = parse_reask_callback_tcp(&body).unwrap();
        assert_eq!(parsed.dest_ip, dest_ip);
        assert_eq!(parsed.dest_port, dest_port);
        assert_eq!(parsed.file_hash, H2);
        assert_eq!(parsed.tail, tail);

        // Minimal 22-byte form has an empty tail.
        let minimal = build_reask_callback_tcp(dest_ip, dest_port, &H2, &[]);
        assert_eq!(minimal.len(), 22);
        assert!(parse_reask_callback_tcp(&minimal).is_ok());
        assert!(parse_reask_callback_tcp(&minimal[..21]).is_err());
    }

    #[test]
    fn opcode_0x94_legal_vector_and_truncation() {
        let tail = [0x00, 0x10, 0x02, 0x00]; // part status + complete sources
        let body = build_reask_callback_udp(&H1, &H2, &tail);
        assert_eq!(body.len(), 36);
        assert_eq!(frame(OP_REASKCALLBACKUDP, &body)[0], 0x94);
        let parsed = parse_reask_callback_udp(&body).unwrap();
        assert_eq!(parsed.buddy_id, H1);
        assert_eq!(parsed.file_hash, H2);
        assert_eq!(parsed.tail, tail);

        // Source writes buddy ID + file hash unconditionally: 32 bytes minimum.
        let minimal = build_reask_callback_udp(&H1, &H2, &[]);
        assert!(parse_reask_callback_udp(&minimal).is_ok());
        for n in [0usize, 16, 17, 31] {
            assert!(parse_reask_callback_udp(&minimal[..n]).is_err(), "len {n} must fail");
        }
    }

    #[test]
    fn opcode_0x95_legal_vector_options_and_truncation() {
        let userhash = [0x77u8; 16];
        let opts = CRYPT_SUPPORT | CRYPT_REQUEST | CRYPT_REQUIRE | DIRECT_UDP_CALLBACK;
        let body = build_direct_callback_req(PORT, &userhash, opts);
        assert_eq!(body.len(), 19);
        assert_eq!(body[0], 0x36);
        assert_eq!(body[1], 0x12);
        assert_eq!(&body[2..18], &userhash[..]);
        assert_eq!(body[18], 0x0F);
        assert_eq!(frame(OP_DIRECTCALLBACKREQ, &body)[0], 0x95);

        let parsed = parse_direct_callback_req(&body).unwrap();
        assert_eq!(parsed.tcp_port, PORT);
        assert_eq!(parsed.userhash, userhash);
        assert_eq!(parsed.connect_options, 0x0F);
        assert!(parsed.crypt_support());
        assert!(parsed.crypt_request());
        assert!(parsed.crypt_require());
        assert!(parsed.direct_udp_callback());

        // GetMyConnectOptions(true, false) sets bit 3 to zero in practice.
        let no_cb = parse_direct_callback_req(&build_direct_callback_req(PORT, &userhash, 0x07))
            .unwrap();
        assert!(!no_cb.direct_udp_callback());

        assert!(matches!(
            parse_direct_callback_req(&body[..18]),
            Err(CallbackError::TooShort { need: 19, got: 18 })
        ));
        assert!(parse_direct_callback_req(&[0u8; 20]).is_err());
    }

    #[test]
    fn every_required_opcode_has_a_distinct_constant() {
        let ops = [
            OP_CALLBACKREQUEST,
            OP_CALLBACKREQUESTED,
            OP_CALLBACK_FAIL,
            OP_CALLBACK,
            OP_REASKCALLBACKTCP,
            OP_REASKCALLBACKUDP,
            OP_DIRECTCALLBACKREQ,
        ];
        assert_eq!(ops, [0x1C, 0x35, 0x36, 0x99, 0x9A, 0x94, 0x95]);
    }

    #[test]
    fn session_records_server_callback_and_failure_without_success_claim() {
        let mut session = CallbackSession::new(0x010203);
        assert_eq!(session.request_payload(), vec![0x03, 0x02, 0x01, 0x00]);
        assert_eq!(
            session.state(),
            &CallbackState::LowIdRequestSent { low_id: 0x010203 }
        );

        let requested = build_callback_requested(IP, PORT, Some(CRYPT_SUPPORT), Some(H1)).unwrap();
        let event = session.on_frame(OP_CALLBACKREQUESTED, &requested).unwrap();
        assert_eq!(event, CallbackEvent::ServerCallbackRequested(
            parse_callback_requested(&requested).unwrap()
        ));
        assert!(matches!(session.state(), CallbackState::ServerCallbackRequested(_)));

        session.on_frame(OP_CALLBACK_FAIL, &[]).unwrap();
        assert_eq!(session.state(), &CallbackState::ServerCallbackFailed);
        assert_eq!(session.events().len(), 2);
    }

    #[test]
    fn session_records_buddy_reask_and_direct_callback_payloads() {
        let mut session = CallbackSession::new(1);
        let reask = CallbackSession::buddy_reask_payload(&H1, &H2, &[0x07]);
        let event = session.on_frame(OP_REASKCALLBACKUDP, &reask).unwrap();
        assert!(matches!(event, CallbackEvent::BuddyReaskUdp(_)));
        assert!(matches!(session.state(), CallbackState::BuddyReaskUdp(_)));

        let direct = CallbackSession::direct_callback_payload(PORT, &H1, DIRECT_UDP_CALLBACK);
        let event = session.on_frame(OP_DIRECTCALLBACKREQ, &direct).unwrap();
        assert_eq!(event, CallbackEvent::DirectCallback(
            parse_direct_callback_req(&direct).unwrap()
        ));
        assert!(matches!(session.state(), CallbackState::DirectCallback(_)));
    }
}
