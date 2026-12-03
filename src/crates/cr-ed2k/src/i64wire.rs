//! P0-08: standard eMule 0.60d >4 GiB I64 packets and `FileIdentifier` /
//! multipacket-ext2 framing, decoded 1:1 from the read-only source baseline at
//! `D:/Source/eMule0.60d-Sources/srchybrid/`. This file is self-contained
//! (std-only, no `lib.rs` wiring) so it can be checked with
//! `rustc --edition 2021 --test -D warnings i64wire.rs`.
//!
//! # Source evidence
//!
//! - `Opcodes.h`: `OP_SENDINGPART=0x46`, `OP_REQUESTPARTS=0x47`,
//!   `OP_COMPRESSEDPART=0x40`, `OP_COMPRESSEDPART_I64=0xA1`,
//!   `OP_SENDINGPART_I64=0xA2`, `OP_REQUESTPARTS_I64=0xA3`,
//!   `OP_MULTIPACKET_EXT=0xA4` (deprecated), `OP_MULTIPACKET_EXT2=0xA9`,
//!   `OP_MULTIPACKETANSWER_EXT2=0xB0`, and
//!   `OLD_MAX_EMULE_FILE_SIZE 4290048000ui64`.
//! - `DownloadClient.cpp::SendBlockRequests`: I64 request body is
//!   `16 + 3*8 + 3*8 = 64` bytes; writes MD4, three `WriteUInt64` starts,
//!   then three `WriteUInt64` ends (`block->EndOffset + 1`, i.e. exclusive).
//!   Empty slots are padded with eight zero bytes. `bI64Offsets` is set when
//!   `StartOffset > _UI32_MAX || EndOffset >= _UI32_MAX`
//!   (`_UI32_MAX = 0xffffffff`); without it the 32-bit `OP_REQUESTPARTS`
//!   body is `16 + 3*4 + 3*4 = 40` bytes.
//! - `UploadDiskIOThread.cpp::CreateStandardPackets` /
//!   `CreatePackedPackets`: `OP_SENDINGPART_I64` body is
//!   `<HASH 16><statpos u64><endpos u64><data>` (32-byte header, end
//!   exclusive) and `OP_COMPRESSEDPART_I64` body is
//!   `<HASH 16><statpos u64><size u32><data>` (28-byte header). The `size`
//!   field is the *total uncompressed block size* (`newsize`) written by
//!   `PokeUInt32(&pBuffer[24], newsize)`; it is not the packet payload
//!   length, because a compressed block may be split over several packets.
//!   I64 is chosen when `statpos > _UI32_MAX || endpos > _UI32_MAX` (plain)
//!   or `uStartOffset > UINT32_MAX || uEndOffset > UINT32_MAX` (packed).
//! - `ListenSocket.cpp::ProcessExtPacket`: cases `OP_REQUESTPARTS_I64`
//!   (reads MD4 + 3 u64 starts + 3 u64 ends), `OP_SENDINGPART_I64` /
//!   `OP_COMPRESSEDPART_I64` (dispatch to `ProcessBlockPacket` with
//!   `bI64Offsets = true`), and cases `OP_MULTIPACKET_EXT2` /
//!   `OP_MULTIPACKETANSWER_EXT2` (start with `CFileIdentifierSA::
//!   ReadIdentifier`, then loop over sub-opcode bytes).
//! - `DownloadClient.cpp::ProcessBlockPacket`: reads MD4, `ReadUInt64` start,
//!   and either `ReadUInt64` end (plain, header 32) or a discarded `u32`
//!   size (packed, header 28), then enforces
//!   `size == (end - start) + header_size`; for packed data the local end is
//!   `start + (packet_size - header_size)`.
//! - `FileIdentifier.cpp::CFileIdentifierBase::WriteIdentifier` and
//!   `CFileIdentifierSA::ReadIdentifier`: descriptor byte =
//!   `options<<5 | mandatory_options<<3 | AICH<<2 | size<<1 | MD4`;
//!   mandatory options (bits 3..4) must be zero, option bits 5..7 are
//!   warning-only, MD4 is mandatory except for Kad. Body order is
//!   `<desc u8>[<MD4 16>][<size u64>][<AICH 20>]`, size emitted only when
//!   non-zero, AICH via `CAICHHash::Write` (`SHAHashSet.cpp`, `HASHSIZE=20`).
//! - `SafeFile.cpp::CFileDataIO/CSafeMemFile` `ReadUInt64` / `WriteUInt64`
//!   and `SafeFile.h::PokeUInt64` write raw host little-endian integers;
//!   `ReadHash16` / `WriteHash16` copy 16 bytes verbatim.
//! - `DownloadClient.cpp::SendFileRequest` and
//!   `ListenSocket.cpp::ProcessExtPacket`: the multipacket-ext2 body is
//!   `<FileIdentifier><subopcode u8><subpayload>...` with *no* per-subpacket
//!   length prefix; each sub-opcode handler consumes its own payload. The
//!   outer opcode is `0xA9` for a request, `0xB0` for the answer (legacy:
//!   `0xA4` / `0x93` with `<HASH 16><size u64>` instead of the identifier).
//!
//! # API shape
//!
//! Builders return packet *bodies* only; the caller supplies the outer
//! opcode (constants and selectors are provided). Parsers borrow input where
//! possible and report all malformed input through [`WireError`].

use std::fmt;

/// Structured error for malformed wire data. The public API returns
/// `Result<T, WireError>`; this is layout-compatible in spirit with the
/// string errors used by other `cr-ed2k` wire modules and implements
/// `Display` for easy conversion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireError(String);

impl WireError {
    pub fn new(message: impl Into<String>) -> Self {
        WireError(message.into())
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WireError {}

/// Convenience alias; `WireError` implements `Display`, so it can be
/// converted with `.map_err(|e| e.to_string())` when a `String` is wanted.
pub type WireResult<T> = Result<T, WireError>;

pub const MD4_LEN: usize = 16;
pub const AICH_LEN: usize = 20;
pub const REQUESTPARTS_I64_BODY_LEN: usize = 16 + 3 * 8 + 3 * 8;
pub const SENDINGPART_I64_HEADER_LEN: usize = 16 + 8 + 8;
pub const COMPRESSEDPART_I64_HEADER_LEN: usize = 16 + 8 + 4;
/// `Opcodes.h::OLD_MAX_EMULE_FILE_SIZE` (not `u32::MAX`).
pub const OLD_MAX_EMULE_FILE_SIZE: u64 = 4_290_048_000;

pub const OP_SENDINGPART: u8 = 0x46;
pub const OP_REQUESTPARTS: u8 = 0x47;
pub const OP_COMPRESSEDPART: u8 = 0x40;
pub const OP_COMPRESSEDPART_I64: u8 = 0xA1;
pub const OP_SENDINGPART_I64: u8 = 0xA2;
pub const OP_REQUESTPARTS_I64: u8 = 0xA3;
pub const OP_MULTIPACKET: u8 = 0x92;
pub const OP_MULTIPACKETANSWER: u8 = 0x93;
pub const OP_MULTIPACKET_EXT: u8 = 0xA4;
pub const OP_MULTIPACKET_EXT2: u8 = 0xA9;
pub const OP_MULTIPACKETANSWER_EXT2: u8 = 0xB0;

/// Sub-opcodes used inside multipacket request/answer bodies (`Opcodes.h`).
pub mod sub_opcode {
    pub const OP_SETREQFILEID: u8 = 0x4F;
    pub const OP_REQUESTFILENAME: u8 = 0x58;
    pub const OP_REQFILENAMEANSWER: u8 = 0x59;
    pub const OP_FILESTATUS: u8 = 0x50;
    pub const OP_REQUESTSOURCES: u8 = 0x81;
    pub const OP_REQUESTSOURCES2: u8 = 0x83;
    pub const OP_AICHFILEHASHANS: u8 = 0x9D;
    pub const OP_AICHFILEHASHREQ: u8 = 0x9E;
}

fn take<'a>(bytes: &'a [u8], pos: usize, len: usize) -> WireResult<&'a [u8]> {
    bytes
        .get(pos..)
        .and_then(|rest| rest.get(..len))
        .ok_or_else(|| {
            WireError::new(format!(
                "short packet: need {len} bytes at offset {pos}, have {}",
                bytes.len().saturating_sub(pos)
            ))
        })
}

fn read_u64(bytes: &[u8], pos: usize) -> WireResult<u64> {
    let mut buf = [0u8; 8];
    buf.copy_from_slice(take(bytes, pos, 8)?);
    Ok(u64::from_le_bytes(buf))
}

fn read_u32(bytes: &[u8], pos: usize) -> WireResult<u32> {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(take(bytes, pos, 4)?);
    Ok(u32::from_le_bytes(buf))
}

fn read_hash(bytes: &[u8], pos: usize) -> WireResult<[u8; MD4_LEN]> {
    let mut buf = [0u8; MD4_LEN];
    buf.copy_from_slice(take(bytes, pos, MD4_LEN)?);
    Ok(buf)
}

fn exact_len(bytes: &[u8], expected: usize, what: &str) -> WireResult<()> {
    if bytes.len() != expected {
        return Err(WireError::new(format!(
            "{what}: bad length {} (expected {expected})",
            bytes.len()
        )));
    }
    Ok(())
}

/// `AbstractFile.h::IsLargeFile`: `size > OLD_MAX_EMULE_FILE_SIZE`.
pub fn is_large_file(size: u64) -> bool {
    size > OLD_MAX_EMULE_FILE_SIZE
}

/// `DownloadClient.cpp::SendBlockRequests` condition for `bI64Offsets`.
/// `end` is the inclusive block end there (the wire end is `end + 1`).
pub fn request_needs_i64(start: u64, end: u64) -> bool {
    start > u32::MAX as u64 || end >= u32::MAX as u64
}

/// `UploadDiskIOThread.cpp` condition for the I64 part opcodes (both plain
/// and compressed use strict `>` against `UINT32_MAX`).
pub fn part_needs_i64(start: u64, end: u64) -> bool {
    start > u32::MAX as u64 || end > u32::MAX as u64
}

/// Outer opcode for a `OP_REQUESTPARTS` body built from these ranges.
pub fn request_parts_opcode(start: u64, end: u64) -> u8 {
    if request_needs_i64(start, end) {
        OP_REQUESTPARTS_I64
    } else {
        OP_REQUESTPARTS
    }
}

/// Outer opcode for a plain part body (`CreateStandardPackets`).
pub fn sending_part_opcode(start: u64, end: u64) -> u8 {
    if part_needs_i64(start, end) {
        OP_SENDINGPART_I64
    } else {
        OP_SENDINGPART
    }
}

/// Outer opcode for a compressed part body (`CreatePackedPackets`).
pub fn compressed_part_opcode(start: u64, end: u64) -> u8 {
    if part_needs_i64(start, end) {
        OP_COMPRESSEDPART_I64
    } else {
        OP_COMPRESSEDPART
    }
}

/// `DownloadClient.cpp::SendFileRequest` / `ListenSocket.cpp` opcode choice.
pub fn multipacket_opcode(supports_file_identifiers: bool, supports_ext_multipacket: bool, answer: bool) -> u8 {
    if answer {
        if supports_file_identifiers {
            OP_MULTIPACKETANSWER_EXT2
        } else {
            OP_MULTIPACKETANSWER
        }
    } else if supports_file_identifiers {
        OP_MULTIPACKET_EXT2
    } else if supports_ext_multipacket {
        OP_MULTIPACKET_EXT
    } else {
        OP_MULTIPACKET
    }
}

/// One of the three grouped block ranges in `OP_REQUESTPARTS[_I64]`.
/// `start` is inclusive; `end` is the exclusive wire end (eMule writes
/// `block->EndOffset + 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartRange {
    pub start: u64,
    pub end: u64,
}

/// Decoded `OP_REQUESTPARTS_I64` body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestPartsI64 {
    pub file_hash: [u8; MD4_LEN],
    pub ranges: [PartRange; 3],
}

/// Build `OP_REQUESTPARTS_I64` body: `<HASH 16><start[3] u64><end[3] u64>`.
/// All three slots are always present; unused slots are zero-filled, exactly
/// as `SendBlockRequests` does.
pub fn build_request_parts_i64(file_hash: &[u8; MD4_LEN], offsets: &[PartRange; 3]) -> WireResult<Vec<u8>> {
    let mut out = Vec::with_capacity(REQUESTPARTS_I64_BODY_LEN);
    out.extend_from_slice(file_hash);
    for r in offsets {
        out.extend_from_slice(&r.start.to_le_bytes());
    }
    for r in offsets {
        out.extend_from_slice(&r.end.to_le_bytes());
    }
    Ok(out)
}

/// Parse `OP_REQUESTPARTS_I64`. Empty (`0,0`) slots are returned unchanged;
/// `ListenSocket.cpp` ignores ranges with `end <= start`.
pub fn parse_request_parts_i64(payload: &[u8]) -> WireResult<RequestPartsI64> {
    exact_len(payload, REQUESTPARTS_I64_BODY_LEN, "OP_REQUESTPARTS_I64")?;
    let mut ranges = [PartRange { start: 0, end: 0 }; 3];
    for (i, r) in ranges.iter_mut().enumerate() {
        r.start = read_u64(payload, 16 + i * 8)?;
    }
    for (i, r) in ranges.iter_mut().enumerate() {
        r.end = read_u64(payload, 40 + i * 8)?;
    }
    Ok(RequestPartsI64 { file_hash: read_hash(payload, 0)?, ranges })
}

/// Decoded `OP_SENDINGPART_I64` body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendingPartI64 {
    pub file_hash: [u8; MD4_LEN],
    pub start: u64,
    pub end: u64,
    pub data: Vec<u8>,
}

/// Build `OP_SENDINGPART_I64`: `<HASH 16><von u64><bis u64><data>`, with
/// `end` exclusive as in `CreateStandardPackets`.
pub fn build_sending_part_i64(file_hash: &[u8; MD4_LEN], start: u64, end: u64, data: &[u8]) -> WireResult<Vec<u8>> {
    let span = end.checked_sub(start).ok_or_else(|| WireError::new("OP_SENDINGPART_I64: end < start"))?;
    if span != data.len() as u64 {
        return Err(WireError::new(format!(
            "OP_SENDINGPART_I64: end-start {span} != payload len {}",
            data.len()
        )));
    }
    let mut out = Vec::with_capacity(SENDINGPART_I64_HEADER_LEN + data.len());
    out.extend_from_slice(file_hash);
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&end.to_le_bytes());
    out.extend_from_slice(data);
    Ok(out)
}

/// Parse `OP_SENDINGPART_I64`, enforcing the `ProcessBlockPacket` check
/// `size == (end - start) + 32` and `end > start`.
pub fn parse_sending_part_i64(payload: &[u8]) -> WireResult<SendingPartI64> {
    if payload.len() < SENDINGPART_I64_HEADER_LEN {
        return Err(WireError::new(format!(
            "OP_SENDINGPART_I64: short header {} (need {})",
            payload.len(),
            SENDINGPART_I64_HEADER_LEN
        )));
    }
    let start = read_u64(payload, 16)?;
    let end = read_u64(payload, 24)?;
    let data = &payload[SENDINGPART_I64_HEADER_LEN..];
    if end <= start || end - start != data.len() as u64 {
        return Err(WireError::new(format!(
            "OP_SENDINGPART_I64: bad data block (start {start}, end {end}, payload {})",
            data.len()
        )));
    }
    Ok(SendingPartI64 {
        file_hash: read_hash(payload, 0)?,
        start,
        end,
        data: data.to_vec(),
    })
}

/// Decoded `OP_COMPRESSEDPART_I64` body. `declared_size` is the u32 `newsize`
/// field (total uncompressed block size), not the length of `data`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompressedPartI64 {
    pub file_hash: [u8; MD4_LEN],
    pub start: u64,
    pub declared_size: u32,
    pub data: Vec<u8>,
}

impl CompressedPartI64 {
    /// Local end computed by `ProcessBlockPacket`: `start + payload_len`.
    pub fn end(&self) -> u64 {
        self.start + self.data.len() as u64
    }
}

/// Build `OP_COMPRESSEDPART_I64`: `<HASH 16><von u64><size u32><data>`, where
/// `declared_size` is the source's `newsize` (may exceed `data.len()`).
pub fn build_compressed_part_i64(
    file_hash: &[u8; MD4_LEN],
    start: u64,
    declared_size: u32,
    data: &[u8],
) -> WireResult<Vec<u8>> {
    let mut out = Vec::with_capacity(COMPRESSEDPART_I64_HEADER_LEN + data.len());
    out.extend_from_slice(file_hash);
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&declared_size.to_le_bytes());
    out.extend_from_slice(data);
    Ok(out)
}

/// Parse `OP_COMPRESSEDPART_I64`. The `size` field is consumed and kept but
/// intentionally not checked against the payload length (eMule discards it
/// and derives the end from the packet size).
pub fn parse_compressed_part_i64(payload: &[u8]) -> WireResult<CompressedPartI64> {
    if payload.len() <= COMPRESSEDPART_I64_HEADER_LEN {
        return Err(WireError::new(format!(
            "OP_COMPRESSEDPART_I64: bad length {} (need > {})",
            payload.len(),
            COMPRESSEDPART_I64_HEADER_LEN
        )));
    }
    Ok(CompressedPartI64 {
        file_hash: read_hash(payload, 0)?,
        start: read_u64(payload, 16)?,
        declared_size: read_u32(payload, 24)?,
        data: payload[COMPRESSEDPART_I64_HEADER_LEN..].to_vec(),
    })
}

/// Wire-level `CFileIdentifierBase` / `CFileIdentifierSA` payload.
/// `size == 0` means "not included" (matching `WriteIdentifier`), and `aich`
/// holds the 20 raw `CAICHHash` bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileIdentifier {
    pub md4: [u8; MD4_LEN],
    pub size: u64,
    pub aich: Option<[u8; AICH_LEN]>,
}

impl FileIdentifier {
    /// `WriteIdentifier`: `<desc u8>[<MD4 16>][<size u64>][<AICH 20>]` with
    /// descriptor `MD4<<0 | (size!=0)<<1 | AICH<<2`; options bits are zero.
    pub fn encode(&self) -> WireResult<Vec<u8>> {
        let mut desc = 1u8; // MD4 always present on the eD2k client path.
        if self.size != 0 {
            desc |= 1 << 1;
        }
        if self.aich.is_some() {
            desc |= 1 << 2;
        }
        let mut out = Vec::with_capacity(1 + MD4_LEN + 8 + AICH_LEN);
        out.push(desc);
        out.extend_from_slice(&self.md4);
        if self.size != 0 {
            out.extend_from_slice(&self.size.to_le_bytes());
        }
        if let Some(aich) = &self.aich {
            out.extend_from_slice(aich);
        }
        Ok(out)
    }

    /// `CFileIdentifierSA::ReadIdentifier`, returning the undecoded tail so
    /// that a multipacket body can be split at the identifier boundary.
    /// Unknown mandatory option bits are an error; unknown optional bits are
    /// ignored (eMule only logs a warning for those).
    pub fn decode_prefix(bytes: &[u8], kad_valid_without_md4: bool) -> WireResult<(Self, &[u8])> {
        let desc = *take(bytes, 0, 1)?.first().ok_or_else(|| WireError::new("empty identifier"))?;
        let has_md4 = desc & 0x01 != 0;
        let has_size = desc & 0x02 != 0;
        let has_aich = desc & 0x04 != 0;
        let mandatory = (desc >> 3) & 0x03;
        if mandatory != 0 {
            return Err(WireError::new(format!(
                "FileIdentifier: unknown mandatory options {mandatory}"
            )));
        }
        if !has_md4 && !kad_valid_without_md4 {
            return Err(WireError::new("FileIdentifier: MD4 hash missing"));
        }
        let mut pos = 1;
        let md4 = if has_md4 {
            let value = read_hash(bytes, pos)?;
            pos += MD4_LEN;
            value
        } else {
            [0u8; MD4_LEN]
        };
        let size = if has_size {
            let value = read_u64(bytes, pos)?;
            pos += 8;
            value
        } else {
            0
        };
        let aich = if has_aich {
            let mut buf = [0u8; AICH_LEN];
            buf.copy_from_slice(take(bytes, pos, AICH_LEN)?);
            pos += AICH_LEN;
            Some(buf)
        } else {
            None
        };
        Ok((FileIdentifier { md4, size, aich }, &bytes[pos..]))
    }

    /// Standalone decode: rejects trailing bytes.
    pub fn decode(bytes: &[u8]) -> WireResult<Self> {
        let (ident, tail) = Self::decode_prefix(bytes, false)?;
        if !tail.is_empty() {
            return Err(WireError::new(format!(
                "FileIdentifier: {} trailing bytes",
                tail.len()
            )));
        }
        Ok(ident)
    }
}

/// Build a standalone `FileIdentifier` body.
pub fn build_file_identifier(ident: &FileIdentifier) -> WireResult<Vec<u8>> {
    ident.encode()
}

/// Parse a standalone `FileIdentifier` body (no trailing bytes allowed).
pub fn parse_file_identifier(payload: &[u8]) -> WireResult<FileIdentifier> {
    FileIdentifier::decode(payload)
}

/// One sub-packet inside a multipacket body: `<opcode u8><payload>`.
/// There is no length field in the source wire format; the payload length is
/// supplied by the caller when splitting (each eMule sub-opcode handler
/// consumes its own known amount of data).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubPacket<'a> {
    pub opcode: u8,
    pub payload: &'a [u8],
}

/// Build an `OP_MULTIPACKET_EXT2` (or `OP_MULTIPACKETANSWER_EXT2`) *body*.
/// The outer opcode is `0xA9` / `0xB0`; ext2 puts the file identifier first,
/// then raw `<subopcode u8><subpayload>` pairs.
pub fn build_multipacket_ext2(ident: &FileIdentifier, subs: &[SubPacket<'_>]) -> WireResult<Vec<u8>> {
    let mut out = ident.encode()?;
    for sub in subs {
        out.push(sub.opcode);
        out.extend_from_slice(sub.payload);
    }
    Ok(out)
}

/// Alias making answer-side intent explicit; the body framing is identical.
pub fn build_multipacket_answer_ext2(ident: &FileIdentifier, subs: &[SubPacket<'_>]) -> WireResult<Vec<u8>> {
    build_multipacket_ext2(ident, subs)
}

/// Split a multipacket-ext2 body into the file identifier and the raw
/// sub-packet stream. The stream is not self-delimiting; use
/// [`split_multipacket_subpackets`] with caller-known payload lengths.
pub fn parse_multipacket_ext2(payload: &[u8]) -> WireResult<(FileIdentifier, &[u8])> {
    FileIdentifier::decode_prefix(payload, false)
}

/// Answer-side alias of [`parse_multipacket_ext2`].
pub fn parse_multipacket_answer_ext2(payload: &[u8]) -> WireResult<(FileIdentifier, &[u8])> {
    parse_multipacket_ext2(payload)
}

/// Split the sub-packet stream using one payload length per sub-packet.
/// Rejects truncation and any leftover bytes, matching eMule's strict
/// "invalid sub opcode" handling for unparsed tails.
pub fn split_multipacket_subpackets<'a>(
    stream: &'a [u8],
    payload_lengths: &[usize],
) -> WireResult<Vec<SubPacket<'a>>> {
    let mut out = Vec::with_capacity(payload_lengths.len());
    let mut pos = 0;
    for &len in payload_lengths {
        let opcode = take(stream, pos, 1)?[0];
        pos += 1;
        let body = take(stream, pos, len)?;
        pos += len;
        out.push(SubPacket { opcode, payload: body });
    }
    if pos != stream.len() {
        return Err(WireError::new(format!(
            "multipacket: {} unconsumed bytes after {} subpackets",
            stream.len() - pos,
            payload_lengths.len()
        )));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_hash() -> [u8; MD4_LEN] {
        [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32, 0x10]
    }

    fn sample_aich() -> [u8; AICH_LEN] {
        [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9,
         0xB0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9]
    }

    #[test]
    fn grouped_three_offsets_roundtrip() {
        let hash = sample_hash();
        let offsets = [
            PartRange { start: 0, end: 9_283_200 },
            PartRange { start: 9_283_200, end: 18_566_400 },
            PartRange { start: 0, end: 0 }, // empty slot, zero padded
        ];
        let body = build_request_parts_i64(&hash, &offsets).unwrap();
        assert_eq!(body.len(), REQUESTPARTS_I64_BODY_LEN);
        assert_eq!(&body[0..16], &hash);
        assert_eq!(&body[16..24], &0u64.to_le_bytes());
        assert_eq!(&body[24..32], &9_283_200u64.to_le_bytes());
        assert_eq!(&body[40..48], &9_283_200u64.to_le_bytes());
        assert!(body[56..64].iter().all(|&b| b == 0));
        assert_eq!(parse_request_parts_i64(&body).unwrap(), RequestPartsI64 { file_hash: hash, ranges: offsets });
    }

    #[test]
    fn u64_boundaries_are_encoded_le_and_roundtrip() {
        let hash = sample_hash();
        let offsets = [
            PartRange { start: 0xFFFF_FFFF, end: 0x1_0000_0000 },
            PartRange { start: 0x1_0000_0000, end: 0x1_0000_1000 },
            PartRange { start: 0, end: 0 },
        ];
        let body = build_request_parts_i64(&hash, &offsets).unwrap();
        assert_eq!(&body[16..24], &[0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]);
        assert_eq!(&body[40..48], &[0, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(parse_request_parts_i64(&body).unwrap().ranges, offsets);

        let part = build_sending_part_i64(&hash, 0x1_0000_0000, 0x1_0000_0003, b"abc").unwrap();
        assert_eq!(&part[16..24], &[0, 0, 0, 0, 1, 0, 0, 0]);
        let parsed = parse_sending_part_i64(&part).unwrap();
        assert_eq!(parsed.start, 0x1_0000_0000);
        assert_eq!(parsed.end, 0x1_0000_0003);
        assert_eq!(parsed.data, b"abc");
    }

    #[test]
    fn compressed_part_keeps_declared_uncompressed_size() {
        let hash = sample_hash();
        let chunk = [0x78, 0x9C, 0x01, 0x02];
        let body = build_compressed_part_i64(&hash, 0x1_0000_0000, 100_000, &chunk).unwrap();
        assert_eq!(body.len(), COMPRESSEDPART_I64_HEADER_LEN + chunk.len());
        assert_eq!(&body[24..28], &100_000u32.to_le_bytes());
        let parsed = parse_compressed_part_i64(&body).unwrap();
        assert_eq!(parsed.declared_size, 100_000);
        assert_eq!(parsed.data, chunk);
        assert_eq!(parsed.end(), 0x1_0000_0000 + chunk.len() as u64);
    }

    #[test]
    fn file_identifier_with_and_without_aich() {
        let ident = FileIdentifier { md4: sample_hash(), size: 5_000_000_000, aich: None };
        let body = build_file_identifier(&ident).unwrap();
        assert_eq!(body.len(), 1 + 16 + 8);
        assert_eq!(body[0], 0b011);
        assert_eq!(&body[17..25], &5_000_000_000u64.to_le_bytes());
        assert_eq!(parse_file_identifier(&body).unwrap(), ident);

        let with_aich = FileIdentifier { aich: Some(sample_aich()), ..ident.clone() };
        let body = with_aich.encode().unwrap();
        assert_eq!(body.len(), 1 + 16 + 8 + 20);
        assert_eq!(body[0], 0b111);
        assert_eq!(&body[25..45], &sample_aich());
        assert_eq!(FileIdentifier::decode(&body).unwrap(), with_aich);

        let no_size = FileIdentifier { md4: sample_hash(), size: 0, aich: None };
        let body = no_size.encode().unwrap();
        assert_eq!(body[0], 0b001);
        assert_eq!(body.len(), 17);
        assert_eq!(parse_file_identifier(&body).unwrap(), no_size);
    }

    #[test]
    fn multipacket_multiple_subpackets_roundtrip_both_directions() {
        use sub_opcode::*;
        let ident = FileIdentifier { md4: sample_hash(), size: 0x1_0000_0000, aich: Some(sample_aich()) };
        let subs = [
            SubPacket { opcode: OP_REQUESTFILENAME, payload: &[0x01, 0x02][..] },
            SubPacket { opcode: OP_SETREQFILEID, payload: &[][..] },
            SubPacket { opcode: OP_REQUESTSOURCES2, payload: &[4, 0, 0][..] },
        ];
        for answer in [false, true] {
            let body = if answer {
                build_multipacket_answer_ext2(&ident, &subs).unwrap()
            } else {
                build_multipacket_ext2(&ident, &subs).unwrap()
            };
            let (parsed_ident, stream) = if answer {
                parse_multipacket_answer_ext2(&body).unwrap()
            } else {
                parse_multipacket_ext2(&body).unwrap()
            };
            assert_eq!(parsed_ident, ident);
            let parsed_subs = split_multipacket_subpackets(stream, &[2, 0, 3]).unwrap();
            assert_eq!(parsed_subs, subs);
        }
        assert_eq!(multipacket_opcode(true, true, false), OP_MULTIPACKET_EXT2);
        assert_eq!(multipacket_opcode(true, true, true), OP_MULTIPACKETANSWER_EXT2);
        assert_eq!(multipacket_opcode(false, true, false), OP_MULTIPACKET_EXT);
        assert_eq!(multipacket_opcode(false, false, false), OP_MULTIPACKET);
        assert_eq!(multipacket_opcode(false, false, true), OP_MULTIPACKETANSWER);
    }

    #[test]
    fn truncated_and_bad_lengths_are_errors() {
        let hash = sample_hash();
        let req = build_request_parts_i64(&hash, &[PartRange { start: 0, end: 1 }; 3]).unwrap();
        assert!(parse_request_parts_i64(&req[..req.len() - 1]).is_err());
        assert!(parse_request_parts_i64(&[req, vec![0]].concat()).is_err());

        let part = build_sending_part_i64(&hash, 0x1_0000_0000, 0x1_0000_0004, b"abcd").unwrap();
        assert!(parse_sending_part_i64(&part[..31]).is_err());
        let mut bad = part.clone();
        bad[31] = 0xFF; // end != start + payload len
        assert!(parse_sending_part_i64(&bad).is_err());
        assert!(build_sending_part_i64(&hash, 10, 9, b"x").is_err());
        assert!(build_sending_part_i64(&hash, 0, 4, b"xx").is_err());

        let compressed = build_compressed_part_i64(&hash, 0x1_0000_0000, 16, b"zz").unwrap();
        assert!(parse_compressed_part_i64(&compressed[..28]).is_err());
        assert!(parse_compressed_part_i64(&compressed[..27]).is_err());

        let ident = FileIdentifier { md4: hash, size: 1, aich: Some(sample_aich()) };
        let ident_bytes = ident.encode().unwrap();
        for cut in 0..ident_bytes.len() {
            assert!(FileIdentifier::decode(&ident_bytes[..cut]).is_err(), "cut {cut}");
        }
        let mut bad_mandatory = ident_bytes.clone();
        bad_mandatory[0] |= 1 << 3;
        assert!(FileIdentifier::decode(&bad_mandatory).is_err());
        let (_, tail) = FileIdentifier::decode_prefix(&ident_bytes, false).unwrap();
        assert!(tail.is_empty());

        let multipacket_body = [ident_bytes, vec![0x58, 1, 2]].concat();
        let (_, stream) = parse_multipacket_ext2(&multipacket_body).unwrap();
        assert!(split_multipacket_subpackets(stream, &[3]).is_err()); // short payload
        assert!(split_multipacket_subpackets(stream, &[1]).is_err()); // trailing byte
        assert!(split_multipacket_subpackets(stream, &[2]).unwrap().len() == 1);
    }

    #[test]
    fn opcode_selection_matches_source_conditions() {
        // AbstractFile.h uses a strict `>` comparison.
        assert!(!is_large_file(OLD_MAX_EMULE_FILE_SIZE));
        assert!(is_large_file(OLD_MAX_EMULE_FILE_SIZE + 1));
        assert!(!is_large_file(OLD_MAX_EMULE_FILE_SIZE - 1));

        // SendBlockRequests: start > _UI32_MAX || end >= _UI32_MAX.
        assert!(!request_needs_i64(0xFFFF_FFFE, 0xFFFF_FFFE));
        assert!(request_needs_i64(0xFFFF_FFFE, 0xFFFF_FFFF));
        assert!(request_needs_i64(0xFFFF_FFFF, 0xFFFF_FFFF));
        assert!(request_needs_i64(0x1_0000_0000, 0x1_0000_0000));

        // UploadDiskIOThread: strict > on both ends.
        assert!(!part_needs_i64(0xFFFF_FFFF, 0xFFFF_FFFF));
        assert!(part_needs_i64(0xFFFF_FFFF, 0x1_0000_0000));
        assert_eq!(request_parts_opcode(0, 1), OP_REQUESTPARTS);
        assert_eq!(request_parts_opcode(0xFFFF_FFFE, 0xFFFF_FFFF), OP_REQUESTPARTS_I64);
        assert_eq!(sending_part_opcode(0xFFFF_FFFF, 0xFFFF_FFFF), OP_SENDINGPART);
        assert_eq!(sending_part_opcode(0xFFFF_FFFF, 0x1_0000_0000), OP_SENDINGPART_I64);
        assert_eq!(compressed_part_opcode(0, 0xFFFF_FFFF), OP_COMPRESSEDPART);
        assert_eq!(compressed_part_opcode(0, 0x1_0000_0000), OP_COMPRESSEDPART_I64);

        // Kad decode path allows a body without MD4.
        let (kad_ident, _) = FileIdentifier::decode_prefix(&[0x02, 1, 0, 0, 0, 0, 0, 0, 0], true).unwrap();
        assert_eq!(kad_ident.md4, [0u8; MD4_LEN]);
        assert_eq!(kad_ident.size, 1);
        assert!(FileIdentifier::decode_prefix(&[0x02, 1, 0, 0, 0, 0, 0, 0, 0], false).is_err());
    }
}
