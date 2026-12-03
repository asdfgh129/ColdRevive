//! P0-01: 1:1 codec for classic eD2k *server* file-source discovery.
//!
//! Source baseline (read-only): `D:/Source/eMule0.60d-Sources/srchybrid/`
//! (eMule v0.60d-community / `033762b`). Every constant and field order below
//! is transcribed from that tree; nothing here is guessed.
//!
//! - `Opcodes.h:164,184,186-187`: `OP_GETSOURCES = 0x19` (`<HASH 16>` in the
//!   comment, actual request body is hash + file size, see below),
//!   `OP_FOUNDSOURCES = 0x42` = `<HASH 16><count 1>(<ID 4><PORT 2>)[count]`,
//!   `OP_GETSOURCES_OBFU = 0x23`,
//!   `OP_FOUNDSOURCES_OBFU = 0x44` = `<HASH 16><count 1>` +
//!   `(<ID 4><PORT 2><obf settings 1>(UserHash16 if obf&0x08))[count]`.
//!   NOTE: the `0x08` in that *comment* contradicts the implementation:
//!   `PartFile.cpp:2490-2492` tests `byCryptOptions & 0x80` before reading the
//!   userhash. This module follows the code (bit 7 = `0x80`), not the comment.
//! - `DownloadQueue.cpp:1376-1392` (`CDownloadQueue::SendLocalServerRequests`):
//!   request body written by `CSafeMemFile` is `WriteHash16(filehash)` then
//!   `WriteUInt32(filesize)`, or `WriteUInt32(0)` + `WriteUInt64(filesize)`
//!   when `IsLargeFile()`. The SAME body is used for `0x19` and `0x23`; only
//!   the opcode changes. A `0x23` client request carries **no** userhash and
//!   **no** crypt-option byte. `Server.h:163-164` shows the opcode is chosen
//!   from `SRV_TCPFLG_TCPOBFUSCATION`; crypt settings live on the *response*.
//! - `ServerSocket.cpp:368-381` (`CServerSocket::ProcessPacket`): for both
//!   `0x42` and `0x44` the packet body is wrapped in `CSafeMemFile`, the first
//!   16 bytes are consumed by `ReadHash16`, then `CPartFile::AddSources` is
//!   called with `bWithObfuscationAndHash = (opcode == OP_FOUNDSOURCES_OBFU)`.
//!   `packet[16]` is used as the source count in the debug line, confirming
//!   count is byte 16 (one byte, u8).
//! - `PartFile.cpp:2476-2546` (`CPartFile::AddSources`): `ReadUInt8` count,
//!   then per source `ReadUInt32` id, `ReadUInt16` port; for `0x44` also
//!   `ReadUInt8` crypt options and `ReadHash16` userhash iff bit `0x80` is set.
//!   Bits `0x01/0x02/0x04/0x08` mean supported/requested/required/direct-UDP-
//!   callback (`BaseClient.cpp:2989-2995`, `CUpDownClient::SetConnectOptions`).
//! - `SafeFile.cpp:34-70`: `ReadUInt8/16/32/64` are native-order reads on the
//!   x86 build (little endian); `ReadHash16` is a raw 16-byte copy. Hence all
//!   integer fields here are LE and the hash keeps its byte order verbatim.
//! - `Packets.cpp:434-500` (`CTag::CTag(CFileDataIO*)`): tags are length/typed
//!   values used by `OP_OFFERFILES`/`OP_SEARCHRESULT`. Neither `0x42` nor
//!   `0x44` reads a tag set on the eMule path (see `AddSources` above), so
//!   this codec deliberately has no tag reader; trailing bytes are ignored
//!   exactly as eMule ignores them.
//! - `OtherFunctions.h:453` (`IsLowID`): `id < 0x01000000`. Filtering
//!   (low-ID, `IsGoodIP`, IP filter, ban list, own IP, max-source cap) happens
//!   *after* wire decoding in `CPartFile::AddSources`; this module returns raw
//!   wire candidates and leaves those stateful checks to the caller.
//!
//! Equivalence boundary with eMule 0.60d:
//! * 16-byte hashes, 1-byte count, LE `u32` id + LE `u16` port, and the
//!   optional 1-byte options + 16-byte userhash are byte-for-byte equivalent.
//! * A truncated body (including a body with no count, or a `0x44` record
//!   whose userhash is missing) is an error here; eMule's `CSafeMemFile`
//!   throws `CFileException`, caught in `ServerSocket.cpp:585-600`, which
//!   drops the packet and keeps the connection. Both mean "do not use".
//! * `count == 0` is a valid empty result; eMule accepts it and adds nothing.
//! * `count` smaller than the available bytes is accepted and trailing bytes
//!   are ignored (eMule never checks `GetPosition() == GetLength()`).
//! * No TCP framing, no protocol/obfuscation encryption, no secure
//!   identification, no tag parsing, no large-file variant of the *response*
//!   (count stays one byte). Source IPs are unverified server claims.
//!
//! The module is self-contained (`Hash16` has the same representation as
//! `crate::wire::Hash16`) so it can be compiled/tested standalone while
//! `lib.rs` remains untouched.

use std::fmt;

/// Representation of an eD2k MD4 file hash / userhash (16 raw bytes).
pub type Hash16 = [u8; 16];

pub const OP_GETSOURCES: u8 = 0x19;
pub const OP_GETSOURCES_OBFU: u8 = 0x23;
pub const OP_FOUNDSOURCES: u8 = 0x42;
pub const OP_FOUNDSOURCES_OBFU: u8 = 0x44;

/// `byCryptOptions` bit assigned by eMule 0.60d (`PartFile.cpp`, `SetConnectOptions`).
pub const OBFU_SUPPORTED: u8 = 0x01;
pub const OBFU_REQUESTED: u8 = 0x02;
pub const OBFU_REQUIRED: u8 = 0x04;
pub const OBFU_DIRECT_UDP_CALLBACK: u8 = 0x08;
/// Bit 7 signals a following 16-byte userhash (`PartFile.cpp:2490-2492`).
pub const OBFU_USERHASH_PRESENT: u8 = 0x80;

/// Failure to read a required wire field. Mirrors eMule dropping the packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceCodecError {
    Truncated {
        field: &'static str,
        need: usize,
        have: usize,
    },
}

impl fmt::Display for SourceCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SourceCodecError::Truncated { field, need, have } => {
                write!(f, "truncated {field}: need {need} bytes, have {have}")
            }
        }
    }
}

impl std::error::Error for SourceCodecError {}

/// `CDownloadQueue::SendLocalServerRequests` writes either a plain `u32`
/// file size or (for `IsLargeFile()`) `u32 0` followed by a `u64` size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestFileSize {
    Small(u32),
    Large(u64),
}

/// Decoded crypt options of a single `0x44` source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObfuscationSettings {
    pub supports_crypt: bool,
    pub requests_crypt: bool,
    pub requires_crypt: bool,
    pub direct_udp_callback: bool,
    /// Present only when wire bit `0x80` was set.
    pub user_hash: Option<Hash16>,
}

impl ObfuscationSettings {
    /// Decode the options byte plus the conditionally present userhash.
    pub fn from_wire(options: u8, user_hash: Option<Hash16>) -> Self {
        ObfuscationSettings {
            supports_crypt: options & OBFU_SUPPORTED != 0,
            requests_crypt: options & OBFU_REQUESTED != 0,
            requires_crypt: options & OBFU_REQUIRED != 0,
            direct_udp_callback: options & OBFU_DIRECT_UDP_CALLBACK != 0,
            user_hash,
        }
    }

    /// Re-encode as the single `byCryptOptions` byte of a `0x44` record.
    pub fn to_wire(&self) -> u8 {
        let mut byte = 0u8;
        if self.supports_crypt {
            byte |= OBFU_SUPPORTED;
        }
        if self.requests_crypt {
            byte |= OBFU_REQUESTED;
        }
        if self.requires_crypt {
            byte |= OBFU_REQUIRED;
        }
        if self.direct_udp_callback {
            byte |= OBFU_DIRECT_UDP_CALLBACK;
        }
        if self.user_hash.is_some() {
            byte |= OBFU_USERHASH_PRESENT;
        }
        byte
    }
}

/// One source as advertised by the server. `crypt_options`/`user_hash` are
/// zero/`None` for `0x42`; the 6-byte record is otherwise identical.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSource {
    /// `ReadUInt32` id: a high ID is the dotted IP as a host-order integer.
    pub client_id: u32,
    pub port: u16,
    pub crypt_options: u8,
    pub user_hash: Option<Hash16>,
}

impl ServerSource {
    /// Dotted-quad form of a high ID, or `None` for a low ID (see `IsLowID`).
    pub fn ip_bytes(&self) -> Option<[u8; 4]> {
        if is_low_id(self.client_id) {
            None
        } else {
            Some(self.client_id.to_be_bytes())
        }
    }
}

/// Decoded `OP_FOUNDSOURCES[_OBFU]` body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundSources {
    pub file_hash: Hash16,
    pub sources: Vec<ServerSource>,
    pub obfuscated: bool,
}

/// `OtherFunctions.h:453`: eMule considers IDs below `0x01000000` firewalled.
pub fn is_low_id(id: u32) -> bool {
    id < 0x0100_0000
}

fn take<'a>(
    buf: &'a [u8],
    pos: &mut usize,
    n: usize,
    field: &'static str,
) -> Result<&'a [u8], SourceCodecError> {
    let have = buf.len().saturating_sub(*pos);
    if have < n {
        return Err(SourceCodecError::Truncated { field, need: n, have });
    }
    let out = &buf[*pos..*pos + n];
    *pos += n;
    Ok(out)
}

fn take_u16(buf: &[u8], pos: &mut usize, field: &'static str) -> Result<u16, SourceCodecError> {
    let bytes = take(buf, pos, 2, field)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn take_u32(buf: &[u8], pos: &mut usize, field: &'static str) -> Result<u32, SourceCodecError> {
    let bytes = take(buf, pos, 4, field)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn take_hash(buf: &[u8], pos: &mut usize, field: &'static str) -> Result<Hash16, SourceCodecError> {
    let bytes = take(buf, pos, 16, field)?;
    let mut hash = [0u8; 16];
    hash.copy_from_slice(bytes);
    Ok(hash)
}

fn common_request_payload(hash: &Hash16, size: RequestFileSize) -> Vec<u8> {
    let mut out = Vec::with_capacity(28);
    out.extend_from_slice(hash);
    match size {
        RequestFileSize::Small(n) => out.extend_from_slice(&n.to_le_bytes()),
        RequestFileSize::Large(n) => {
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&n.to_le_bytes());
        }
    }
    out
}

/// `OP_GETSOURCES` (0x19) body: `<HASH 16><file size u32 LE>`; large files
/// use `<HASH 16><0 u32 LE><file size u64 LE>`.
///
/// Infallible in practice (the body is at most 28 bytes); `Result` keeps the
/// public API non-panicking and uniform with the parsers.
pub fn get_sources_payload(
    hash: &Hash16,
    size: RequestFileSize,
) -> Result<Vec<u8>, SourceCodecError> {
    Ok(common_request_payload(hash, size))
}

/// `OP_GETSOURCES_OBFU` (0x23) body.
///
/// `DownloadQueue.cpp:1376-1392` emits exactly the same bytes as `0x19`: the
/// opcode alone selects the obfuscated response. `settings` is therefore NOT
/// serialized — it is accepted so callers can keep the expected crypt
/// settings (including their own userhash) next to the request; compare it
/// with `ObfuscationSettings::from_wire` on the response. Encoding a userhash
/// or options byte into this request would disagree with eMule 0.60d.
pub fn get_sources_obfu_payload(
    hash: &Hash16,
    size: RequestFileSize,
    settings: &ObfuscationSettings,
) -> Result<Vec<u8>, SourceCodecError> {
    let _ = settings;
    Ok(common_request_payload(hash, size))
}

fn parse_body(
    payload: &[u8],
    obfuscated: bool,
) -> Result<FoundSources, SourceCodecError> {
    let mut pos = 0;
    let file_hash = take_hash(payload, &mut pos, "file_hash")?;
    let count = take(payload, &mut pos, 1, "count")?[0] as usize;
    // eMule loops exactly `count` times; extra trailing bytes are never read.
    let mut sources = Vec::with_capacity(count);
    for _ in 0..count {
        let client_id = take_u32(payload, &mut pos, "source_id")?;
        let port = take_u16(payload, &mut pos, "source_port")?;
        let (crypt_options, user_hash) = if obfuscated {
            let options = take(payload, &mut pos, 1, "crypt_options")?[0];
            let hash = if options & OBFU_USERHASH_PRESENT != 0 {
                Some(take_hash(payload, &mut pos, "source_userhash")?)
            } else {
                None
            };
            (options, hash)
        } else {
            (0u8, None)
        };
        sources.push(ServerSource { client_id, port, crypt_options, user_hash });
    }
    Ok(FoundSources { file_hash, sources, obfuscated })
}

/// Parse `OP_FOUNDSOURCES` (0x42): `<HASH 16><count u8>(<id u32 LE><port u16 LE>)*`.
pub fn parse_found_sources(payload: &[u8]) -> Result<FoundSources, SourceCodecError> {
    parse_body(payload, false)
}

/// Parse `OP_FOUNDSOURCES_OBFU` (0x44): each record additionally has
/// `<crypt_options u8>` and, when bit `0x80` is set, `<userhash 16>`.
pub fn parse_found_sources_obfu(payload: &[u8]) -> Result<FoundSources, SourceCodecError> {
    parse_body(payload, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    // All vectors below are hand-written from the eMule byte layout, never
    // produced by get_*_payload / answer builders under test.

    fn file_hash() -> Hash16 {
        [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c,
            0x0d, 0x0e, 0x0f,
        ]
    }

    // 192.168.1.10 -> WriteUInt32 host order -> LE bytes 0a 01 a8 c0.
    const ID_A: [u8; 4] = [0x0a, 0x01, 0xa8, 0xc0];
    // port 4662 = 0x1236 -> LE bytes 36 12.
    const PORT_A: [u8; 2] = [0x36, 0x12];
    // 203.0.113.7 -> LE bytes 07 71 00 cb; port 18888 = 0x49c8 -> c8 49.
    const ID_B: [u8; 4] = [0x07, 0x71, 0x00, 0xcb];
    const PORT_B: [u8; 2] = [0xc8, 0x49];

    fn plain_body(count: u8, records: &[u8]) -> Vec<u8> {
        let mut body = file_hash().to_vec();
        body.push(count);
        body.extend_from_slice(records);
        body
    }

    #[test]
    fn get_sources_payload_matches_downloadqueue_byte_order() {
        let hash = file_hash();
        // WriteHash16 + WriteUInt32(0x0002_1e39 = 138809) on a little-endian host.
        let expected = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c,
            0x0d, 0x0e, 0x0f, 0x39, 0x1e, 0x02, 0x00,
        ];
        assert_eq!(get_sources_payload(&hash, RequestFileSize::Small(138_809)).unwrap(), expected);

        // IsLargeFile branch: u32 0 marker followed by u64 LE size.
        let mut large_expected = hash.to_vec();
        large_expected.extend_from_slice(&[0, 0, 0, 0]);
        large_expected.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00]);
        assert_eq!(
            get_sources_payload(&hash, RequestFileSize::Large(0x1_0000_0000)).unwrap(),
            large_expected
        );
    }

    #[test]
    fn obfuscated_request_is_byte_identical_to_plain_request() {
        let hash = file_hash();
        let settings = ObfuscationSettings {
            supports_crypt: true,
            requests_crypt: true,
            user_hash: Some([0xaa; 16]),
            ..ObfuscationSettings::default()
        };
        let plain = get_sources_payload(&hash, RequestFileSize::Small(42)).unwrap();
        let obfu = get_sources_obfu_payload(&hash, RequestFileSize::Small(42), &settings).unwrap();
        assert_eq!(plain, obfu);
        assert_eq!(plain.len(), 20);
    }

    #[test]
    fn plain_found_sources_decodes_multiple_records() {
        let mut records = Vec::new();
        records.extend_from_slice(&ID_A);
        records.extend_from_slice(&PORT_A);
        records.extend_from_slice(&ID_B);
        records.extend_from_slice(&PORT_B);
        let body = plain_body(2, &records);

        let parsed = parse_found_sources(&body).unwrap();
        assert_eq!(parsed.file_hash, file_hash());
        assert!(!parsed.obfuscated);
        assert_eq!(parsed.sources.len(), 2);
        assert_eq!(parsed.sources[0].client_id, 0xc0a8_010a);
        assert_eq!(parsed.sources[0].port, 4662);
        assert_eq!(parsed.sources[0].ip_bytes(), Some([192, 168, 1, 10]));
        assert_eq!(parsed.sources[0].crypt_options, 0);
        assert_eq!(parsed.sources[0].user_hash, None);
        assert_eq!(parsed.sources[1].client_id, 0xcb00_7107);
        assert_eq!(parsed.sources[1].port, 18888);
    }

    #[test]
    fn obfuscated_found_sources_only_reads_hash_for_bit_0x80() {
        let mut body = file_hash().to_vec();
        body.push(2);
        // Source 1: options 0x03 (supported|requested), no userhash follows.
        body.extend_from_slice(&ID_A);
        body.extend_from_slice(&PORT_A);
        body.push(0x03);
        // Source 2: options 0x81 (supported|userhash present) then raw hash.
        body.extend_from_slice(&ID_B);
        body.extend_from_slice(&PORT_B);
        body.push(0x81);
        body.extend_from_slice(&[0xf0u8; 16]);

        let parsed = parse_found_sources_obfu(&body).unwrap();
        assert!(parsed.obfuscated);
        assert_eq!(parsed.sources.len(), 2);
        assert_eq!(
            parsed.sources[0],
            ServerSource {
                client_id: 0xc0a8_010a,
                port: 4662,
                crypt_options: 0x03,
                user_hash: None,
            }
        );
        assert_eq!(
            parsed.sources[1],
            ServerSource {
                client_id: 0xcb00_7107,
                port: 18888,
                crypt_options: 0x81,
                user_hash: Some([0xf0; 16]),
            }
        );
        let settings = ObfuscationSettings::from_wire(
            parsed.sources[1].crypt_options,
            parsed.sources[1].user_hash,
        );
        assert!(settings.supports_crypt);
        assert!(settings.user_hash.is_some());
        assert_eq!(settings.to_wire(), 0x81);

        // A 0x08-only options byte is NOT a userhash marker in the code path.
        let mut decoy = file_hash().to_vec();
        decoy.extend_from_slice(&[1]);
        decoy.extend_from_slice(&ID_A);
        decoy.extend_from_slice(&PORT_A);
        decoy.push(0x08);
        let decoy_parsed = parse_found_sources_obfu(&decoy).unwrap();
        assert_eq!(decoy_parsed.sources[0].user_hash, None);
    }

    #[test]
    fn zero_count_is_a_valid_empty_result() {
        let body = plain_body(0, &[]);
        let parsed = parse_found_sources(&body).unwrap();
        assert!(parsed.sources.is_empty());
        assert_eq!(parsed.file_hash, file_hash());

        let obfu_body = {
            let mut b = file_hash().to_vec();
            b.push(0);
            b
        };
        assert!(parse_found_sources_obfu(&obfu_body).unwrap().sources.is_empty());
    }

    #[test]
    fn truncated_packets_are_dropped_like_emule_cfileexception() {
        let mut body = file_hash().to_vec();
        body.push(2);
        body.extend_from_slice(&ID_A);
        body.extend_from_slice(&PORT_A);
        body.extend_from_slice(&ID_B);
        body.extend_from_slice(&PORT_A[..1]); // port is 1 byte short
        assert!(matches!(
            parse_found_sources(&body),
            Err(SourceCodecError::Truncated { field: "source_port", need: 2, have: 1 })
        ));

        assert_eq!(
            parse_found_sources(&file_hash()[..15]),
            Err(SourceCodecError::Truncated { field: "file_hash", need: 16, have: 15 })
        );
        assert_eq!(
            parse_found_sources(&file_hash()),
            Err(SourceCodecError::Truncated { field: "count", need: 1, have: 0 })
        );

        // 0x44 record with bit 0x80 set but no userhash bytes.
        let mut obfu = file_hash().to_vec();
        obfu.push(1);
        obfu.extend_from_slice(&ID_A);
        obfu.extend_from_slice(&PORT_A);
        obfu.push(0x80);
        obfu.extend_from_slice(&[0x99; 15]);
        assert_eq!(
            parse_found_sources_obfu(&obfu),
            Err(SourceCodecError::Truncated { field: "source_userhash", need: 16, have: 15 })
        );
    }

    #[test]
    fn count_larger_than_available_bytes_is_dropped() {
        let mut records = Vec::new();
        records.extend_from_slice(&ID_A);
        records.extend_from_slice(&PORT_A);
        let body = plain_body(3, &records); // claims 3, carries 1
        assert!(matches!(
            parse_found_sources(&body),
            Err(SourceCodecError::Truncated { field: "source_id", .. })
        ));
    }

    #[test]
    fn count_smaller_than_payload_ignores_trailing_bytes_as_emule_does() {
        let mut records = Vec::new();
        records.extend_from_slice(&ID_A);
        records.extend_from_slice(&PORT_A);
        records.extend_from_slice(&ID_B);
        records.extend_from_slice(&PORT_B);
        let body = plain_body(1, &records); // claims 1, carries 2
        let parsed = parse_found_sources(&body).unwrap();
        assert_eq!(parsed.sources.len(), 1);
        assert_eq!(parsed.sources[0].client_id, 0xc0a8_010a);

        // Even count=0 with trailing bytes is accepted; eMule consumes none.
        assert!(parse_found_sources(&plain_body(0, &records)).unwrap().sources.is_empty());
    }

    #[test]
    fn low_id_is_reported_but_not_dropped_by_the_wire_parser() {
        // Host-order id 1 (0.0.0.1 in dotted form) is < 0x01000000: a low ID.
        let mut body = file_hash().to_vec();
        body.push(1);
        body.extend_from_slice(&[0x01, 0x00, 0x00, 0x00]);
        body.extend_from_slice(&PORT_A);
        let parsed = parse_found_sources(&body).unwrap();
        assert_eq!(parsed.sources[0].client_id, 1);
        assert!(is_low_id(parsed.sources[0].client_id));
        assert_eq!(parsed.sources[0].ip_bytes(), None);
    }
}
