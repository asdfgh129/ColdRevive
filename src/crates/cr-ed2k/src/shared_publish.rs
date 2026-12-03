//! P0-06 — shared-directory scan, single-flight hashing, hash-library persistence and
//! `OP_OFFERFILES` publishing, pinned 1:1 to the eMule 0.60d source baseline.
//!
//! # Source baseline (read-only)
//! `D:/Source/eMule0.60d-Sources/srchybrid/`:
//! - `SharedFileList.cpp:292-467` — `CAddFileThread::SetPartToImport`,
//!   `CAddFileThread::ImportParts` (326), `InitInstance`, `Run` (412). `Run` takes
//!   `CSingleLock(&theApp.hashing_mut, TRUE)` at line 430, so **one file is hashed at a
//!   time**; on success it posts `TM_FINISHEDHASHING` and on failure `TM_HASHFAILED`
//!   (452-458). `ImportParts` takes the same lock before reading a chunk (356).
//! - `SharedFileList.cpp:472-483,610-631,659-690,701-751,753-786,788-803` —
//!   `AddDirectory` (dedup by lowered path), `AddFilesFromDirectory` (single-level
//!   `CFileFind` loop), `CheckAndAddSingleFile`, `SafeAddKFile`, `AddFile` (duplicate
//!   hash rejected via `m_Files_map.Lookup`), `FileHashingFinished` (753: re-check
//!   `ShouldBeShared`, add to shared + known list, or delete), `RemoveFile` (788:
//!   remove from map, move hash into `m_UnsharedFiles_map`).
//! - `SharedFileList.cpp:1215-1279` — `HashNextFile` (1215: return if
//!   `currentlyhashing_list` is non-empty = "one hash at a time"; pop
//!   `waitingforhash_list` head into `currentlyhashing_list`), `IsHashing` (1237:
//!   case-insensitive name + directory check over both queues), `RemoveFromHashing`
//!   (1252), `HashFailed` (1266: clear current then start the next hash).
//! - `SharedFileList.cpp:826-895,918-1115` — `SendListToServer`: writes `<count u32>`
//!   then `CreateOfferedFilePacket` per file, caps at 200 files, opcode `OP_OFFERFILES`.
//!   `CreateOfferedFilePacket` (918) writes `<hash16><client id u32><port u16>`, then
//!   tags in source order: `FT_FILENAME` (963), `FT_FILESIZE` (965-985; servers get
//!   `FT_FILESIZE` + `FT_FILESIZE_HI` for >4 GiB), optional `FT_FILERATING` (990),
//!   optional `FT_FILETYPE` (1002-1019), optional `FT_FILEFORMAT` (only non-eMule
//!   clients, 1023), media tags (1036), then `<tag count u32><tags>` (1105-1114).
//!   With `SRV_TCPFLG_NEWTAGS` / eMule >= 0.42.7 tags use `WriteNewEd2kTag`.
//!   The user-supplied "SendPublishSrc ~1377" anchor is the `PublishSrc()` call inside
//!   `CSharedFileList::Publish` (SharedFileList.cpp:1371-1385); there is no function
//!   literally named `SendPublishSrc` in this baseline.
//! - `KnownFile.cpp:348-495` — `CreateFromFile`: opens `rbS`/`_SH_DENYNO`, rejects
//!   size > `MAX_EMULE_FILE_SIZE`, hashes PARTSIZE chunks with `CreateHash`, computes
//!   the final partial chunk, derives the MD4 file hash from the part hash set and
//!   only then builds/saves the AICH set. `KnownFile.cpp:497-560` —
//!   `CreateAICHHashSetOnly`: **lazy** AICH generation, part hashes are computed but
//!   MD4 output is explicitly `NULL` (516, 531). `KnownFile.cpp:943-1018` —
//!   `CreateHash`: MD4 over 64-byte blocks with `EMBLOCKSIZE=184320` SHA-1 sub-blocks.
//! - `KnownFile.cpp:791-799,802-940` — `LoadFromFile` / `WriteToFile`: known.met record
//!   = `<date u32><MD4 hash set><tag count u32><tags>`; MD4 hash set from
//!   `FileIdentifier.cpp:237-245` is `<file hash 16><part count u16><part hash 16>...`.
//!   Tag order in `WriteToFile`: `FT_FILENAME` (UTF8strOptBOM), `FT_FILESIZE`,
//!   optional `FT_AICH_HASH`, `FT_LASTSHARED`, optional `FT_AICHHASHSET`, optional
//!   statistics/priority tags.
//! - `KnownFileList.cpp:44-45,76-130,208-260,327-387,389-422` — `known.met` /
//!   `cancelled.met` names; `LoadKnownFiles` accepts header `MET_HEADER` (0x0E) or
//!   `MET_HEADER_I64TAGS` (0x0F) then `<count u32>`; `Save` writes header 0x0F iff
//!   any large file is present; `SafeAddKFile` (330) replaces by `CCKey(file hash)`;
//!   `FindKnownFileByID` (413) looks up by the 16-byte MD4 hash.
//! - `AICHSyncThread.cpp:48-314` — `Run`: known2 file is guarded by
//!   `m_mutKnown2File`; format `<header u8=0x02><master hash 20><count u32><hashes 20>...`
//!   (78-95); shared files whose AICH master is missing are put into `m_liToHash`
//!   (119-166) and lazily generated with `CreateAICHHashSetOnly` (278-304) **after**
//!   waiting for normal hashing and taking the same `hashing_mut` (282-288).
//! - `Opcodes.h:144-145,161,315-456` — `MET_HEADER=0x0E`, `MET_HEADER_I64TAGS=0x0F`,
//!   `OP_OFFERFILES=0x15`, `FT_*` special tag ids and `TAGTYPE_*` values.
//! - `Packets.cpp:434-512,550-641,643-684` — `CTag` read, `WriteNewEd2kTag` and
//!   `WriteTagToFile`. `FileIdentifier.cpp:388-397` — AICH hash-set blob is
//!   `<master 20><count u16><part hash 20>...`.
//!
//! # Hash-thread contract (modelled, no OS threads spawned here)
//! `hashing_mut` is represented by [`HashScheduler`]: `begin()` uses `try_lock` and
//! refuses a second hash while a job is in flight (`HashBusy`), mirroring
//! `HashNextFile`'s `currentlyhashing_list` guard plus `CAddFileThread::Run`'s lock.
//! `finish()` / `fail()` release exactly one in-flight job and mirror
//! `FileHashingFinished` / `RemoveFromHashing` / `HashFailed`. AICH part-hash sets are
//! **lazy**: a freshly hashed [`KnownFileRecord`] has `aich_hashset == None` and is
//! only filled by `SharedPublish::ensure_aich`, which also takes the single hash lock.
//!
//! # Persistence formats
//! `known.met` (this module emits the byte-compatible subset of eMule's layout):
//! ```text
//! <header u8: 0x0E | 0x0F> <count u32>
//! (<date u32><file hash 16><part count u16><part hash 16>...
//!  <tag count u32><classic tag>...)[count]
//! ```
//! Classic tag = `<type u8><name len u16 = 1><special id u8><value>`; strings are
//! `<len u16><UTF-8 bytes>`, integers are little-endian, blobs are `<len u32><bytes>`.
//! `known2_64.met` / "known2.64" (`AICHSyncThread.cpp:78-95`):
//! ```text
//! <header u8 = 0x02>(<master 20><count u32><hash 20>...)[...]
//! ```
#![allow(clippy::needless_return)]
// NOTE (scope / honesty): the module pins source logic and byte layouts only. It never
// opens a socket and never claims a real server accepted an OP_OFFERFILES packet.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// eMule MD4 file hash / 16-byte identifier.
pub type Hash16 = [u8; 16];
/// eMule AICH SHA-1 master/part hash (`CAICHHash::GetHashSize() == 20`).
pub type Sha1Hash = [u8; 20];

pub const OP_OFFERFILES: u8 = 0x15;
pub const PROT_EDONKEY: u8 = 0xE3;
pub const MET_HEADER: u8 = 0x0E;
pub const MET_HEADER_I64TAGS: u8 = 0x0F;
pub const KNOWN2_MET_VERSION: u8 = 0x02;
pub const PARTSIZE: u64 = 9_728_000; // Opcodes.h:101
pub const EMBLOCKSIZE: u64 = 184_320; // Opcodes.h:134
pub const MAX_OFFER_FILES: usize = 1024; // eMule publishes at most 200 per packet

// Opcodes.h special tag names.
pub const FT_FILENAME: u8 = 0x01;
pub const FT_FILESIZE: u8 = 0x02;
pub const FT_FILETYPE: u8 = 0x03;
pub const FT_FILESIZE_HI: u8 = 0x3A;
pub const FT_AICH_HASH: u8 = 0x27;
pub const FT_FILEHASH: u8 = 0x28;
pub const FT_FILERATING: u8 = 0xF7;
pub const FT_LASTSHARED: u8 = 0x34;
pub const FT_AICHHASHSET: u8 = 0x35;

// Opcodes.h tag types.
pub const TAGTYPE_HASH: u8 = 0x01;
pub const TAGTYPE_STRING: u8 = 0x02;
pub const TAGTYPE_UINT32: u8 = 0x03;
pub const TAGTYPE_FLOAT32: u8 = 0x04;
pub const TAGTYPE_BLOB: u8 = 0x07;
pub const TAGTYPE_UINT16: u8 = 0x08;
pub const TAGTYPE_UINT8: u8 = 0x09;
pub const TAGTYPE_UINT64: u8 = 0x0B;
pub const TAGTYPE_STR1: u8 = 0x11;
pub const TAGTYPE_STR16: u8 = 0x20;

/// Synthetic ID/port used by newer servers to signal complete/incomplete files
/// (`SharedFileList.cpp:934-943`).
pub const SERVER_COMPLETE_ID: u32 = 0xFBFB_FBFB;
pub const SERVER_COMPLETE_PORT: u16 = 0xFBFB;
pub const SERVER_INCOMPLETE_ID: u32 = 0xFCFC_FCFC;
pub const SERVER_INCOMPLETE_PORT: u16 = 0xFCFC;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Truncated(&'static str),
    TrailingBytes(usize),
    InvalidData(String),
    CountOverflow,
    StringTooLong { len: usize, max: usize },
    UnknownTagType(u8),
    HashBusy,
    NoHashJob,
    HashFailure(String),
    DuplicatePath,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Truncated(field) => write!(f, "truncated while reading {field}"),
            Error::TrailingBytes(n) => write!(f, "{n} trailing bytes"),
            Error::InvalidData(s) => write!(f, "invalid data: {s}"),
            Error::CountOverflow => write!(f, "count exceeds u32"),
            Error::StringTooLong { len, max } => write!(f, "string len {len} exceeds {max}"),
            Error::UnknownTagType(t) => write!(f, "unknown tag type 0x{t:02x}"),
            Error::HashBusy => write!(f, "hashing mutex held by another job"),
            Error::NoHashJob => write!(f, "no hash job in flight"),
            Error::HashFailure(s) => write!(f, "hash failed: {s}"),
            Error::DuplicatePath => write!(f, "duplicate shared path"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

// ---------------------------------------------------------------------------
// Byte reader (mirrors the sibling shared_browse.rs Cursor, kept local so this
// module can be compiled with a bare `rustc --test`).
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Cursor { buf, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    fn take(&mut self, n: usize, field: &'static str) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(Error::Truncated(field))?;
        let s = self.buf.get(self.pos..end).ok_or(Error::Truncated(field))?;
        self.pos = end;
        Ok(s)
    }

    fn u8(&mut self, field: &'static str) -> Result<u8> {
        Ok(self.take(1, field)?[0])
    }

    fn u16(&mut self, field: &'static str) -> Result<u16> {
        let b = self.take(2, field)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self, field: &'static str) -> Result<u32> {
        let b = self.take(4, field)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self, field: &'static str) -> Result<u64> {
        let b = self.take(8, field)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    fn hash16(&mut self, field: &'static str) -> Result<Hash16> {
        let mut h = [0u8; 16];
        h.copy_from_slice(self.take(16, field)?);
        Ok(h)
    }

    fn sha1(&mut self, field: &'static str) -> Result<Sha1Hash> {
        let mut h = [0u8; 20];
        h.copy_from_slice(self.take(20, field)?);
        Ok(h)
    }

    fn finish(self) -> Result<()> {
        if self.remaining() == 0 {
            Ok(())
        } else {
            Err(Error::TrailingBytes(self.remaining()))
        }
    }
}

fn write_string(out: &mut Vec<u8>, s: &[u8]) -> Result<()> {
    if s.len() > u16::MAX as usize {
        return Err(Error::StringTooLong { len: s.len(), max: u16::MAX as usize });
    }
    out.extend_from_slice(&(s.len() as u16).to_le_bytes());
    out.extend_from_slice(s);
    Ok(())
}

fn read_string(c: &mut Cursor<'_>) -> Result<Vec<u8>> {
    let len = c.u16("string length")? as usize;
    Ok(c.take(len, "string")?.to_vec())
}

fn hex(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 0x0F) as usize] as char);
    }
    s
}

fn parse_hex(s: &[u8]) -> Option<Sha1Hash> {
    fn nib(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    if s.len() != 40 {
        return None;
    }
    let mut h = [0u8; 20];
    for (i, byte) in h.iter_mut().enumerate() {
        *byte = (nib(s[2 * i])? << 4) | nib(s[2 * i + 1])?;
    }
    Some(h)
}

// ---------------------------------------------------------------------------
// MD4 / SHA-1 — std-only implementations used by the hash state machine.
// MD4 follows KnownFile.cpp::CreateHash (64-byte chunks, md4.Finish); SHA-1
// follows SHAHashSet.cpp leaf/internal rules pinned in crate::aich.
// ---------------------------------------------------------------------------

pub fn md4(data: &[u8]) -> Hash16 {
    let mut msg = data.to_vec();
    let bits = (msg.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_le_bytes());

    let mut state = [0x6745_2301u32, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476];
    let s1 = [3u32, 7, 11, 19];
    let s2 = [3u32, 5, 9, 13];
    let s3 = [3u32, 9, 11, 15];
    let r2 = [0usize, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15];
    let r3 = [0usize, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15];
    for chunk in msg.chunks_exact(64) {
        let mut x = [0u32; 16];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            x[i] = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
        }
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..16 {
            let f = (b & c) | (!b & d);
            let t = a.wrapping_add(f).wrapping_add(x[i]).rotate_left(s1[i % 4]);
            a = d;
            d = c;
            c = b;
            b = t;
        }
        for i in 0..16 {
            let f = (b & c) | (b & d) | (c & d);
            let t = a
                .wrapping_add(f)
                .wrapping_add(x[r2[i]])
                .wrapping_add(0x5A82_7999)
                .rotate_left(s2[i % 4]);
            a = d;
            d = c;
            c = b;
            b = t;
        }
        for i in 0..16 {
            let f = b ^ c ^ d;
            let t = a
                .wrapping_add(f)
                .wrapping_add(x[r3[i]])
                .wrapping_add(0x6ED9_EBA1)
                .rotate_left(s3[i % 4]);
            a = d;
            d = c;
            c = b;
            b = t;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, w) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

pub fn sha1(data: &[u8]) -> Sha1Hash {
    let mut msg = data.to_vec();
    let bits = (msg.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    let mut h = [
        0x6745_2301u32,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// eD2K file hash + ordered part hashes. For an exact multiple of PARTSIZE eMule
/// appends the special MD4 hash of the empty block (`KnownFile.cpp:575-580`).
pub fn ed2k_hash(data: &[u8]) -> (Hash16, Vec<Hash16>) {
    let mut parts = Vec::new();
    let mut off = 0usize;
    while data.len() - off >= PARTSIZE as usize {
        parts.push(md4(&data[off..off + PARTSIZE as usize]));
        off += PARTSIZE as usize;
    }
    if off < data.len() {
        parts.push(md4(&data[off..]));
    } else if off > 0 {
        parts.push(md4(b""));
    }
    let hash = if parts.len() <= 1 {
        md4(data)
    } else {
        let mut concat = Vec::with_capacity(parts.len() * 16);
        for p in &parts {
            concat.extend_from_slice(p);
        }
        md4(&concat)
    };
    (hash, parts)
}

fn aich_node(data: &[u8], start: u64, size: u64, is_left: bool, base: u64) -> Sha1Hash {
    if size <= base {
        let s = start as usize;
        let e = (start + size) as usize;
        return sha1(&data[s..e]);
    }
    let blocks = size / base + u64::from(size % base != 0);
    let left_size = ((blocks + u64::from(is_left)) / 2) * base;
    let left = aich_node(data, start, left_size, true, base);
    let right = aich_node(data, start + left_size, size - left_size, false, base);
    let mut both = [0u8; 40];
    both[..20].copy_from_slice(&left);
    both[20..].copy_from_slice(&right);
    sha1(&both)
}

/// AICH master hash and the per-PARTSIZE part hashes (`CreateAICHHashSetOnly`).
pub fn aich_hashes(data: &[u8]) -> (Sha1Hash, Vec<Sha1Hash>) {
    if data.is_empty() {
        return ([0u8; 20], Vec::new());
    }
    let len = data.len() as u64;
    let base = if len <= PARTSIZE { EMBLOCKSIZE } else { PARTSIZE };
    let master = aich_node(data, 0, len, true, base);
    let parts = if len <= PARTSIZE {
        Vec::new()
    } else {
        let n = (len + PARTSIZE - 1) / PARTSIZE;
        (0..n)
            .map(|i| {
                let start = i * PARTSIZE;
                let size = std::cmp::min(PARTSIZE, len - start);
                aich_node(data, start, size, true, EMBLOCKSIZE)
            })
            .collect()
    };
    (master, parts)
}

// ---------------------------------------------------------------------------
// Tags (same wire shapes as the sibling shared_browse.rs, local copy)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagName {
    Special(u8),
    Text(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagValue {
    String(Vec<u8>),
    Uint8(u8),
    Uint16(u16),
    Uint32(u32),
    /// Narrowed to the smallest fitting width by `WriteNewEd2kTag`.
    Uint64(u64),
    Float32(u32),
    Hash16(Hash16),
    Blob(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: TagName,
    pub value: TagValue,
}

impl Tag {
    pub fn special(id: u8, value: TagValue) -> Self {
        Tag { name: TagName::Special(id), value }
    }

    pub fn filename(name: &[u8]) -> Self {
        Self::special(FT_FILENAME, TagValue::String(name.to_vec()))
    }

    pub fn filesize_u32(size: u32) -> Self {
        Self::special(FT_FILESIZE, TagValue::Uint32(size))
    }

    pub fn size_hi(hi: u32) -> Self {
        Self::special(FT_FILESIZE_HI, TagValue::Uint32(hi))
    }

    fn wire_value(&self) -> (u8, Vec<u8>) {
        match &self.value {
            TagValue::String(s) if (1..=16).contains(&s.len()) => {
                (TAGTYPE_STR1 + s.len() as u8 - 1, s.clone())
            }
            TagValue::String(s) => {
                let mut body = Vec::with_capacity(2 + s.len());
                body.extend_from_slice(&(s.len().min(u16::MAX as usize) as u16).to_le_bytes());
                body.extend_from_slice(s);
                (TAGTYPE_STRING, body)
            }
            TagValue::Uint8(v) => (TAGTYPE_UINT8, vec![*v]),
            TagValue::Uint16(v) => (TAGTYPE_UINT16, v.to_le_bytes().to_vec()),
            TagValue::Uint32(v) => (TAGTYPE_UINT32, v.to_le_bytes().to_vec()),
            TagValue::Uint64(v) => {
                if *v <= u8::MAX as u64 {
                    (TAGTYPE_UINT8, vec![*v as u8])
                } else if *v <= u16::MAX as u64 {
                    (TAGTYPE_UINT16, (*v as u16).to_le_bytes().to_vec())
                } else if *v <= u32::MAX as u64 {
                    (TAGTYPE_UINT32, (*v as u32).to_le_bytes().to_vec())
                } else {
                    (TAGTYPE_UINT64, v.to_le_bytes().to_vec())
                }
            }
            TagValue::Float32(bits) => (TAGTYPE_FLOAT32, bits.to_le_bytes().to_vec()),
            TagValue::Hash16(h) => (TAGTYPE_HASH, h.to_vec()),
            TagValue::Blob(b) => {
                let mut body = Vec::with_capacity(4 + b.len());
                let len = u32::try_from(b.len()).map_err(|_| Error::CountOverflow).unwrap_or(u32::MAX);
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(b);
                (TAGTYPE_BLOB, body)
            }
        }
    }

    /// `CTag::WriteNewEd2kTag` — used for `OP_OFFERFILES` with NEWTAGS servers.
    pub fn encode_new(&self, out: &mut Vec<u8>) -> Result<()> {
        let (ty, body) = self.wire_value();
        match &self.name {
            TagName::Special(id) => {
                out.push(ty | 0x80);
                out.push(*id);
            }
            TagName::Text(name) => {
                out.push(ty);
                write_string(out, name)?;
            }
        }
        out.extend_from_slice(&body);
        Ok(())
    }

    /// `CTag::WriteTagToFile` — used for `known.met` records.
    pub fn encode_met(&self, out: &mut Vec<u8>) -> Result<()> {
        let (ty, body) = self.wire_value();
        out.push(ty);
        match &self.name {
            TagName::Special(id) => {
                out.extend_from_slice(&1u16.to_le_bytes());
                out.push(*id);
            }
            TagName::Text(name) => write_string(out, name)?,
        }
        out.extend_from_slice(&body);
        Ok(())
    }

    /// Read one tag. Returns `None` when the tag has a known length but an unused
    /// type (e.g. `TAGTYPE_FLOAT32`): the bytes are still consumed, exactly like
    /// `CTag::CTag`'s "read the entire packet" rule in `Packets.cpp:458-460`.
    fn decode(c: &mut Cursor<'_>) -> Result<Option<Tag>> {
        let first = c.u8("tag type")?;
        let (ty, name) = if first & 0x80 != 0 {
            (first & 0x7F, TagName::Special(c.u8("tag special name")?))
        } else {
            let len = c.u16("tag name length")? as usize;
            if len == 1 {
                (first, TagName::Special(c.u8("tag name")?))
            } else {
                (first, TagName::Text(c.take(len, "tag name")?.to_vec()))
            }
        };
        let value = match ty {
            TAGTYPE_STRING => TagValue::String(read_string(c)?),
            TAGTYPE_UINT8 => TagValue::Uint8(c.u8("tag uint8")?),
            TAGTYPE_UINT16 => TagValue::Uint16(c.u16("tag uint16")?),
            TAGTYPE_UINT32 => TagValue::Uint32(c.u32("tag uint32")?),
            TAGTYPE_UINT64 => TagValue::Uint64(c.u64("tag uint64")?),
            TAGTYPE_HASH => TagValue::Hash16(c.hash16("tag hash16")?),
            TAGTYPE_BLOB => {
                let len = c.u32("tag blob length")? as usize;
                TagValue::Blob(c.take(len, "tag blob")?.to_vec())
            }
            TAGTYPE_STR1..=TAGTYPE_STR16 => {
                let len = (ty - TAGTYPE_STR1 + 1) as usize;
                TagValue::String(c.take(len, "tag inline string")?.to_vec())
            }
            TAGTYPE_FLOAT32 => {
                let _ = c.u32("tag float32")?;
                return Ok(None);
            }
            other => return Err(Error::UnknownTagType(other)),
        };
        Ok(Some(Tag { name, value }))
    }
}

/// Decode exactly one tag (new-ed2k or classic form), for callers that already
/// sliced a single tag out of a packet.
pub fn decode_tag(bytes: &[u8]) -> Result<Option<Tag>> {
    let mut c = Cursor::new(bytes);
    let tag = Tag::decode(&mut c)?;
    c.finish()?;
    Ok(tag)
}

// ---------------------------------------------------------------------------
// Shared-directory configuration and caller-provided scan
// ---------------------------------------------------------------------------

fn norm_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/');
    s.to_ascii_lowercase()
}

/// Mirrors `thePrefs.shareddir_list`, `m_liSingleSharedFiles` and
/// `m_liSingleExcludedFiles` (`SharedFileList.cpp:472-483,633-657`).
#[derive(Clone, Debug, Default)]
pub struct SharedDirConfig {
    pub dirs: Vec<PathBuf>,
    pub single_files: Vec<PathBuf>,
    pub excluded: Vec<PathBuf>,
    /// `AddFilesFromDirectory` (610-631) scans one level; recursive descent is
    /// opt-in and must be performed by the caller's iterator.
    pub recursive: bool,
}

impl SharedDirConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// `AddDirectory`: deduplicate on the lowered path.
    pub fn add_dir(&mut self, dir: impl Into<PathBuf>) -> bool {
        let dir = dir.into();
        let key = norm_path(&dir);
        if self.dirs.iter().any(|d| norm_path(d) == key) {
            return false;
        }
        self.dirs.push(dir);
        true
    }

    pub fn remove_dir(&mut self, dir: &Path) -> bool {
        let key = norm_path(dir);
        let before = self.dirs.len();
        self.dirs.retain(|d| norm_path(d) != key);
        self.dirs.len() != before
    }

    /// `AddSingleSharedFile`: an excluded file is removed from the exclusion list
    /// and not added; otherwise it becomes a single-shared entry.
    pub fn add_single_file(&mut self, path: impl Into<PathBuf>) -> bool {
        let path = path.into();
        let key = norm_path(&path);
        if let Some(pos) = self.excluded.iter().position(|p| norm_path(p) == key) {
            self.excluded.remove(pos);
            return false;
        }
        if self.single_files.iter().any(|p| norm_path(p) == key) {
            return false;
        }
        self.single_files.push(path);
        true
    }

    pub fn exclude_file(&mut self, path: impl Into<PathBuf>) {
        let path = path.into();
        let key = norm_path(&path);
        self.single_files.retain(|p| norm_path(p) != key);
        if !self.excluded.iter().any(|p| norm_path(p) == key) {
            self.excluded.push(path);
        }
    }

    /// Removes a configured directory or single-file entry.
    pub fn remove_file(&mut self, path: &Path) -> bool {
        let key = norm_path(path);
        let before = self.dirs.len() + self.single_files.len();
        self.dirs.retain(|d| norm_path(d) != key);
        self.single_files.retain(|p| norm_path(p) != key);
        before != self.dirs.len() + self.single_files.len()
    }

    pub fn is_excluded(&self, path: &Path) -> bool {
        let key = norm_path(path);
        self.excluded.iter().any(|p| norm_path(p) == key)
    }

    /// `ShouldBeShared` equivalent for the configured policy.
    pub fn should_share(&self, path: &Path) -> bool {
        if self.is_excluded(path) {
            return false;
        }
        let pkey = norm_path(path);
        if self.single_files.iter().any(|p| norm_path(p) == pkey) {
            return true;
        }
        let parent = path.parent().map(norm_path).unwrap_or_default();
        self.dirs.iter().any(|d| {
            let dkey = norm_path(d);
            if self.recursive {
                pkey == dkey || pkey.starts_with(&(dkey.clone() + "/"))
            } else {
                parent == dkey
            }
        })
    }
}

/// One candidate supplied by the caller's iterator. The module performs no
/// recursive filesystem IO; the caller opens/enumerates files and fills this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedFile {
    /// Shared directory the file was found in (`CAddFileThread::m_strSharedDir`).
    pub directory: String,
    /// Bare file name (`CAddFileThread::m_strFilename`).
    pub name: String,
    /// Full path (`CKnownFile::SetFilePath`).
    pub path: String,
    pub size: u64,
    /// UTC mtime, used by `KnownFileList::FindKnownFile(name, date, size)`.
    pub last_modified: u32,
}

impl ScannedFile {
    pub fn new(directory: impl Into<String>, name: impl Into<String>, path: impl Into<String>, size: u64, last_modified: u32) -> Self {
        ScannedFile { directory: directory.into(), name: name.into(), path: path.into(), size, last_modified }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub queued: usize,
    pub already_known: usize,
    pub already_hashing: usize,
    pub unshared: usize,
    pub removed: usize,
}

// ---------------------------------------------------------------------------
// Single hash queue / mutex state machine
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashJob {
    pub directory: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub last_modified: u32,
}

impl From<ScannedFile> for HashJob {
    fn from(f: ScannedFile) -> Self {
        HashJob { directory: f.directory, name: f.name, path: f.path, size: f.size, last_modified: f.last_modified }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashFailure {
    pub directory: String,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Default)]
struct HashState {
    waiting: VecDeque<HashJob>,
    current: Option<HashJob>,
    /// Logical `theApp.hashing_mut` holder; `try_lock` supplies the OS-level guard.
    busy: bool,
    failures: Vec<HashFailure>,
}

/// `HashNextFile` / `IsHashing` / `HashFailed` / `RemoveFromHashing` state machine.
/// The `Mutex` is the `hashing_mut` equivalent; `begin()` uses `try_lock`, so a
/// second concurrent hash is rejected instead of queued twice.
#[derive(Debug, Default)]
pub struct HashScheduler {
    inner: Mutex<HashState>,
}

impl HashScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashState>> {
        self.inner.try_lock().map_err(|_| Error::HashBusy)
    }

    /// `IsHashing` (1237): case-insensitive name + directory over both queues.
    pub fn is_hashing(&self, directory: &str, name: &str) -> bool {
        let st = match self.lock() {
            Ok(st) => st,
            Err(_) => return true, // a live hash lock means the file may be hashing
        };
        let same = |j: &HashJob| {
            j.name.eq_ignore_ascii_case(name) && norm_path(Path::new(&j.directory)) == norm_path(Path::new(directory))
        };
        st.current.as_ref().is_some_and(same) || st.waiting.iter().any(same)
    }

    /// Enqueue a job. Returns `false` when `IsHashing` already knows it.
    pub fn enqueue(&self, job: HashJob) -> Result<bool> {
        let mut st = self.lock()?;
        let same = |j: &HashJob| {
            j.name.eq_ignore_ascii_case(&job.name)
                && norm_path(Path::new(&j.directory)) == norm_path(Path::new(&job.directory))
        };
        if st.current.as_ref().is_some_and(same) || st.waiting.iter().any(same) {
            return Ok(false);
        }
        st.waiting.push_back(job);
        Ok(true)
    }

    /// `HashNextFile`: no second job may start while `busy`/`current` is set.
    pub fn begin(&self) -> Result<Option<HashJob>> {
        let mut st = self.lock()?;
        if st.busy || st.current.is_some() {
            return Err(Error::HashBusy);
        }
        let Some(job) = st.waiting.pop_front() else {
            return Ok(None);
        };
        st.current = Some(job.clone());
        st.busy = true;
        Ok(Some(job))
    }

    pub fn current(&self) -> Result<Option<HashJob>> {
        Ok(self.lock()?.current.clone())
    }

    pub fn waiting_len(&self) -> Result<usize> {
        Ok(self.lock()?.waiting.len())
    }

    pub fn is_busy(&self) -> bool {
        self.lock().map(|st| st.busy).unwrap_or(true)
    }

    /// `FileHashingFinished` / `RemoveFromHashing`: release the single in-flight job.
    pub fn finish(&self) -> Result<HashJob> {
        let mut st = self.lock()?;
        let job = st.current.take().ok_or(Error::NoHashJob)?;
        st.busy = false;
        Ok(job)
    }

    /// `HashFailed`: record the failure, release the lock and allow the next hash.
    pub fn fail(&self, reason: impl Into<String>) -> Result<HashFailure> {
        let mut st = self.lock()?;
        let job = st.current.take().ok_or(Error::NoHashJob)?;
        st.busy = false;
        let failure = HashFailure { directory: job.directory, name: job.name, reason: reason.into() };
        st.failures.push(failure.clone());
        Ok(failure)
    }

    pub fn failures(&self) -> Vec<HashFailure> {
        self.lock().map(|st| st.failures.clone()).unwrap_or_default()
    }

    /// Take `hashing_mut` for a non-queue operation (lazy AICH generation), as
    /// `AICHSyncThread::Run:282-288` does before `CreateAICHHashSetOnly`.
    pub fn with_hash_lock<T>(&self, f: impl FnOnce() -> T) -> Result<T> {
        let st = self.lock()?;
        if st.busy {
            return Err(Error::HashBusy);
        }
        Ok(f())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HashOutcome {
    Idle,
    Hashed(Hash16),
    Duplicate(Hash16),
    Unshared(String),
    Failed(HashFailure),
}

// ---------------------------------------------------------------------------
// Hash library (known.met / known2_64.met)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AichHashSet {
    pub master: Sha1Hash,
    /// `FileIdentifier.cpp:388-397`: one AICH part hash per PARTSIZE block.
    pub part_hashes: Vec<Sha1Hash>,
}

impl AichHashSet {
    fn to_blob(&self) -> Result<Vec<u8>> {
        if self.part_hashes.len() > u16::MAX as usize {
            return Err(Error::CountOverflow);
        }
        let mut b = Vec::with_capacity(22 + 20 * self.part_hashes.len());
        b.extend_from_slice(&self.master);
        b.extend_from_slice(&(self.part_hashes.len() as u16).to_le_bytes());
        for h in &self.part_hashes {
            b.extend_from_slice(h);
        }
        Ok(b)
    }

    fn from_blob(b: &[u8]) -> Result<Self> {
        let mut c = Cursor::new(b);
        let master = c.sha1("AICH master hash")?;
        let count = c.u16("AICH part hash count")? as usize;
        let mut part_hashes = Vec::with_capacity(count);
        for _ in 0..count {
            part_hashes.push(c.sha1("AICH part hash")?);
        }
        c.finish()?;
        Ok(AichHashSet { master, part_hashes })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownFileRecord {
    pub hash: Hash16,
    pub size: u64,
    pub name: String,
    /// Runtime-only: eMule recovers the path by rescanning shared directories.
    pub path: String,
    pub shared_dir: String,
    pub part_hashes: Vec<Hash16>,
    pub last_modified: u32,
    pub last_shared: u32,
    pub published_ed2k: bool,
    /// Lazy: filled only by `SharedPublish::ensure_aich`.
    pub aich_hashset: Option<AichHashSet>,
}

impl KnownFileRecord {
    pub fn from_hash(job: &HashJob, hash: Hash16, part_hashes: Vec<Hash16>) -> Self {
        KnownFileRecord {
            hash,
            size: job.size,
            name: job.name.clone(),
            path: job.path.clone(),
            shared_dir: job.directory.clone(),
            part_hashes,
            last_modified: job.last_modified,
            last_shared: 0,
            published_ed2k: false,
            aich_hashset: None,
        }
    }

    pub fn touch(&mut self, now: u32) {
        self.last_shared = now;
    }

    /// Build a publish entry with the exact tag order of
    /// `CreateOfferedFilePacket` (filename, size [+hi], rating, type).
    pub fn offer_entry(&self, client_id: u32, port: u16) -> OfferFileEntry {
        let name = self.name.as_bytes();
        let mut tags = vec![Tag::filename(name)];
        if self.size <= u32::MAX as u64 {
            tags.push(Tag::filesize_u32(self.size as u32));
        } else {
            tags.push(Tag::filesize_u32(self.size as u32));
            tags.push(Tag::size_hi((self.size >> 32) as u32));
        }
        OfferFileEntry { file_hash: self.hash, client_id, port, tags }
    }
}

/// In-memory `known.met` table, keyed by MD4 file hash (`CKnownFileList::m_Files_map`).
#[derive(Debug, Default)]
pub struct KnownFileLibrary {
    files: BTreeMap<Hash16, KnownFileRecord>,
}

impl KnownFileLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    /// `CKnownFileList::SafeAddKFile` (330): replace on equal file hash.
    pub fn insert(&mut self, record: KnownFileRecord) -> bool {
        self.files.insert(record.hash, record).is_some()
    }

    pub fn remove(&mut self, hash: &Hash16) -> bool {
        self.files.remove(hash).is_some()
    }

    pub fn remove_by_path(&mut self, path: &str) -> bool {
        let key = norm_path(Path::new(path));
        let found = self.files.values().find(|r| norm_path(Path::new(&r.path)) == key).map(|r| r.hash);
        match found {
            Some(h) => self.remove(&h),
            None => false,
        }
    }

    /// `FindKnownFileByID` (413).
    pub fn get(&self, hash: &Hash16) -> Option<&KnownFileRecord> {
        self.files.get(hash)
    }

    pub fn get_mut(&mut self, hash: &Hash16) -> Option<&mut KnownFileRecord> {
        self.files.get_mut(hash)
    }

    /// `FindKnownFileByPath` (401).
    pub fn find_by_path(&self, path: &str) -> Option<&KnownFileRecord> {
        let key = norm_path(Path::new(path));
        self.files.values().find(|r| norm_path(Path::new(&r.path)) == key)
    }

    /// `FindKnownFile` (389): name + UTC date + size.
    pub fn find_by_name_date_size(&self, name: &str, date: u32, size: u64) -> Option<&KnownFileRecord> {
        self.files.values().find(|r| r.name == name && r.last_modified == date && r.size == size)
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &KnownFileRecord> {
        self.files.values()
    }

    fn record_tags(r: &KnownFileRecord) -> Result<Vec<Tag>> {
        let mut tags = vec![Tag::filename(r.name.as_bytes())];
        if r.size <= u32::MAX as u64 {
            tags.push(Tag::special(FT_FILESIZE, TagValue::Uint32(r.size as u32)));
        } else {
            tags.push(Tag::special(FT_FILESIZE, TagValue::Uint64(r.size)));
        }
        if let Some(set) = &r.aich_hashset {
            tags.push(Tag::special(FT_AICH_HASH, TagValue::String(hex(&set.master).into_bytes())));
        }
        tags.push(Tag::special(FT_LASTSHARED, TagValue::Uint32(r.last_shared)));
        if let Some(set) = &r.aich_hashset {
            tags.push(Tag::special(FT_AICHHASHSET, TagValue::Blob(set.to_blob()?)));
        }
        Ok(tags)
    }

    /// `CKnownFileList::Save` + `CKnownFile::WriteToFile` subset.
    ///
    /// Compatibility note: the container and every emitted tag use eMule's exact
    /// byte layout, but runtime-only fields (`path`, `shared_dir`,
    /// `published_ed2k`) and the optional statistics/priority tag block are not
    /// persisted. Non-ASCII file names are written as raw UTF-8 rather than
    /// `UTF8strOptBOM`, so this is a byte-compatible *subset*, not a full
    /// round-trip of every stock eMule known.met tag.
    pub fn to_met_bytes(&self) -> Result<Vec<u8>> {
        if self.files.len() > u32::MAX as usize {
            return Err(Error::CountOverflow);
        }
        let large = self.files.values().any(|r| r.size > u32::MAX as u64);
        let mut out = Vec::new();
        out.push(if large { MET_HEADER_I64TAGS } else { MET_HEADER });
        out.extend_from_slice(&(self.files.len() as u32).to_le_bytes());
        for r in self.files.values() {
            if r.part_hashes.len() > u16::MAX as usize {
                return Err(Error::CountOverflow);
            }
            out.extend_from_slice(&r.last_modified.to_le_bytes());
            out.extend_from_slice(&r.hash);
            out.extend_from_slice(&(r.part_hashes.len() as u16).to_le_bytes());
            for p in &r.part_hashes {
                out.extend_from_slice(p);
            }
            let tags = Self::record_tags(r)?;
            let count_pos = out.len();
            out.extend_from_slice(&0u32.to_le_bytes());
            for t in &tags {
                t.encode_met(&mut out)?;
            }
            out[count_pos..count_pos + 4].copy_from_slice(&(tags.len() as u32).to_le_bytes());
        }
        Ok(out)
    }

    /// `CKnownFileList::LoadKnownFiles` + `CKnownFile::LoadFromFile`.
    pub fn from_met_bytes(bytes: &[u8]) -> Result<Self> {
        let mut c = Cursor::new(bytes);
        let header = c.u8("known.met header")?;
        if header != MET_HEADER && header != MET_HEADER_I64TAGS {
            return Err(Error::InvalidData(format!("bad known.met header 0x{header:02x}")));
        }
        let count = c.u32("known.met record count")? as usize;
        let mut lib = KnownFileLibrary::new();
        for _ in 0..count {
            let date = c.u32("file date")?;
            let hash = c.hash16("file hash")?;
            let parts = c.u16("MD4 part count")? as usize;
            let mut part_hashes = Vec::with_capacity(parts);
            for _ in 0..parts {
                part_hashes.push(c.hash16("MD4 part hash")?);
            }
            let tag_count = c.u32("known.met tag count")? as usize;
            if tag_count > 4096 {
                return Err(Error::InvalidData("too many known.met tags".into()));
            }
            let mut size = 0u64;
            let mut name = String::new();
            let mut last_shared = 0u32;
            let mut aich = None;
            let mut aich_master = None;
            for _ in 0..tag_count {
                let Some(tag) = Tag::decode(&mut c)? else { continue };
                let TagName::Special(id) = tag.name else { continue };
                match (id, &tag.value) {
                    (FT_FILENAME, TagValue::String(s)) => {
                        name = String::from_utf8_lossy(s).into_owned();
                    }
                    (FT_FILESIZE, TagValue::Uint32(v)) => size = *v as u64,
                    (FT_FILESIZE, TagValue::Uint64(v)) => size = *v,
                    (FT_LASTSHARED, TagValue::Uint32(v)) => last_shared = *v,
                    (FT_AICH_HASH, TagValue::String(s)) => aich_master = parse_hex(s),
                    (FT_AICHHASHSET, TagValue::Blob(b)) => {
                        aich = Some(AichHashSet::from_blob(b)?);
                    }
                    _ => {} // unknown tag id: consumed and ignored
                }
            }
            if aich.is_none() {
                if let Some(master) = aich_master {
                    // eMule sync thread fills part hashes lazily from known2_64.met.
                    aich = Some(AichHashSet { master, part_hashes: Vec::new() });
                }
            }
            lib.insert(KnownFileRecord {
                hash,
                size,
                name,
                path: String::new(),
                shared_dir: String::new(),
                part_hashes,
                last_modified: date,
                last_shared,
                published_ed2k: false,
                aich_hashset: aich,
            });
        }
        c.finish()?;
        Ok(lib)
    }

    /// Simplified `known2_64.met` writer (`AICHSyncThread.cpp:78-95`).
    ///
    /// NOT interchangeable with stock eMule: the real file stores full AICH
    /// *recovery* hash sets; this emits only the master + per-PARTSIZE part hashes.
    pub fn to_known2_64_bytes(&self) -> Result<Vec<u8>> {
        let sets: Vec<&AichHashSet> = self.files.values().filter_map(|r| r.aich_hashset.as_ref()).collect();
        if sets.len() > u32::MAX as usize {
            return Err(Error::CountOverflow);
        }
        let mut out = vec![KNOWN2_MET_VERSION];
        for set in sets {
            out.extend_from_slice(&set.master);
            out.extend_from_slice(&(set.part_hashes.len() as u32).to_le_bytes());
            for h in &set.part_hashes {
                out.extend_from_slice(h);
            }
        }
        Ok(out)
    }

    pub fn from_known2_64_bytes(bytes: &[u8]) -> Result<Vec<AichHashSet>> {
        let mut c = Cursor::new(bytes);
        if c.u8("known2_64 header")? != KNOWN2_MET_VERSION {
            return Err(Error::InvalidData("bad known2_64 header".into()));
        }
        let mut sets = Vec::new();
        while c.remaining() > 0 {
            let master = c.sha1("known2_64 master hash")?;
            let count = c.u32("known2_64 hash count")? as usize;
            let mut part_hashes = Vec::with_capacity(count);
            for _ in 0..count {
                part_hashes.push(c.sha1("known2_64 hash")?);
            }
            sets.push(AichHashSet { master, part_hashes });
        }
        Ok(sets)
    }
}

// ---------------------------------------------------------------------------
// OP_OFFERFILES payload
// ---------------------------------------------------------------------------

/// One `<HASH 16><ID 4><PORT 2><tag count 4><tags...>` publish record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferFileEntry {
    pub file_hash: Hash16,
    /// `0xFBFBFBFB`/`0xFCFCFCFC` markers for newer servers, else the client's ID.
    pub client_id: u32,
    pub port: u16,
    /// Tags in wire order; [`KnownFileRecord::offer_entry`] follows source order.
    pub tags: Vec<Tag>,
}

impl OfferFileEntry {
    pub fn new(file_hash: Hash16, client_id: u32, port: u16, tags: Vec<Tag>) -> Self {
        OfferFileEntry { file_hash, client_id, port, tags }
    }

    fn first(&self, id: u8) -> Option<&Tag> {
        self.tags.iter().find(|t| t.name == TagName::Special(id))
    }

    pub fn file_name(&self) -> Option<&[u8]> {
        match &self.first(FT_FILENAME)?.value {
            TagValue::String(s) => Some(s),
            _ => None,
        }
    }

    /// Combines `FT_FILESIZE` with `FT_FILESIZE_HI` as `CSearchFile` does.
    pub fn file_size(&self) -> Option<u64> {
        let lo = match &self.first(FT_FILESIZE)?.value {
            TagValue::Uint8(v) => *v as u64,
            TagValue::Uint16(v) => *v as u64,
            TagValue::Uint32(v) => *v as u64,
            TagValue::Uint64(v) => *v,
            _ => return None,
        };
        let hi = match self.first(FT_FILESIZE_HI).map(|t| &t.value) {
            Some(TagValue::Uint8(v)) => *v as u64,
            Some(TagValue::Uint16(v)) => *v as u64,
            Some(TagValue::Uint32(v)) => *v as u64,
            Some(TagValue::Uint64(v)) => *v,
            _ => 0,
        };
        Some(lo | (hi << 32))
    }
}

/// `SendListToServer` payload: `<count u32>(<entry>)[count]`.
pub fn build_offer_files_packet(entries: &[OfferFileEntry]) -> Result<Vec<u8>> {
    if entries.len() > MAX_OFFER_FILES {
        return Err(Error::CountOverflow);
    }
    let mut out = Vec::with_capacity(4 + entries.len() * 64);
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for e in entries {
        if e.tags.len() > u32::MAX as usize {
            return Err(Error::CountOverflow);
        }
        out.extend_from_slice(&e.file_hash);
        out.extend_from_slice(&e.client_id.to_le_bytes());
        out.extend_from_slice(&e.port.to_le_bytes());
        out.extend_from_slice(&(e.tags.len() as u32).to_le_bytes());
        for tag in &e.tags {
            tag.encode_new(&mut out)?;
        }
    }
    Ok(out)
}

/// `OP_OFFERFILES` payload decoder. Unknown tag ids are kept in `tags` but ignored
/// by the accessors; known-length unused types (e.g. `TAGTYPE_FLOAT32`) are
/// consumed and skipped.
pub fn parse_offer_files_packet(bytes: &[u8]) -> Result<Vec<OfferFileEntry>> {
    let mut c = Cursor::new(bytes);
    let count = c.u32("OP_OFFERFILES count")? as usize;
    if count > MAX_OFFER_FILES {
        return Err(Error::CountOverflow);
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let file_hash = c.hash16("OP_OFFERFILES file hash")?;
        let client_id = c.u32("OP_OFFERFILES client id")?;
        let port = c.u16("OP_OFFERFILES port")?;
        let tag_count = c.u32("OP_OFFERFILES tag count")? as usize;
        if tag_count > 4096 {
            return Err(Error::InvalidData("too many offer tags".into()));
        }
        let mut tags = Vec::with_capacity(tag_count);
        for _ in 0..tag_count {
            if let Some(tag) = Tag::decode(&mut c)? {
                tags.push(tag);
            }
        }
        entries.push(OfferFileEntry { file_hash, client_id, port, tags });
    }
    c.finish()?;
    Ok(entries)
}

/// Full eD2k TCP frame: `<0xE3><payload len + 1 u32><0x15><payload>`.
pub fn offer_files_frame(entries: &[OfferFileEntry]) -> Result<Vec<u8>> {
    let payload = build_offer_files_packet(entries)?;
    let wire_len = payload.len().checked_add(1).ok_or(Error::CountOverflow)?;
    if wire_len > u32::MAX as usize {
        return Err(Error::CountOverflow);
    }
    let mut out = Vec::with_capacity(6 + payload.len());
    out.push(PROT_EDONKEY);
    out.extend_from_slice(&(wire_len as u32).to_le_bytes());
    out.push(OP_OFFERFILES);
    out.extend_from_slice(&payload);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Orchestrator
// ---------------------------------------------------------------------------

/// Ties the scan, hash queue, known library and publisher together. No sockets
/// and no filesystem traversal are performed here.
#[derive(Debug, Default)]
pub struct SharedPublish {
    pub config: SharedDirConfig,
    pub known: KnownFileLibrary,
    pub hashes: HashScheduler,
    active: BTreeSet<String>,
}

impl SharedPublish {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_config(config: SharedDirConfig) -> Self {
        SharedPublish { config, ..Self::default() }
    }

    /// Consume the caller-provided file iterator. No recursion is done here:
    /// `recursive` only tells `SharedDirConfig::should_share` how deep entries may be.
    pub fn scan<I>(&mut self, entries: I) -> Result<ScanReport>
    where
        I: IntoIterator<Item = ScannedFile>,
    {
        let mut report = ScanReport::default();
        let mut seen = BTreeSet::new();
        for file in entries {
            if !self.config.should_share(Path::new(&file.path)) {
                report.unshared += 1;
                continue;
            }
            let key = norm_path(Path::new(&file.path));
            seen.insert(key.clone());
            self.active.insert(key);
            if let Some(existing) = self.known.find_by_path(&file.path) {
                if existing.size == file.size && existing.last_modified == file.last_modified {
                    report.already_known += 1;
                    continue;
                }
                // Changed on disk: drop the stale known record and rehash it.
                let old_hash = existing.hash;
                self.known.remove(&old_hash);
            }
            if self.hashes.is_hashing(&file.directory, &file.name) {
                report.already_hashing += 1;
                continue;
            }
            if self.hashes.enqueue(HashJob::from(file))? {
                report.queued += 1;
            } else {
                report.already_hashing += 1;
            }
        }
        let gone: Vec<String> = self.active.difference(&seen).cloned().collect();
        for path in gone {
            if self.known.remove_by_path(&path) {
                report.removed += 1;
            }
            self.active.remove(&path);
        }
        Ok(report)
    }

    /// Run at most one hash job. `read` is caller-supplied IO: it receives the job
    /// and returns the file's bytes (or an error, which becomes a `HashFailure`).
    pub fn hash_next_with<F>(&mut self, mut read: F) -> Result<HashOutcome>
    where
        F: FnMut(&HashJob) -> std::result::Result<Vec<u8>, String>,
    {
        let Some(job) = self.hashes.begin()? else {
            return Ok(HashOutcome::Idle);
        };
        let data = match read(&job) {
            Ok(d) => d,
            Err(e) => {
                let failure = self.hashes.fail(e)?;
                return Ok(HashOutcome::Failed(failure));
            }
        };
        let (hash, parts) = ed2k_hash(&data);
        if !self.config.should_share(Path::new(&job.path)) {
            // FileHashingFinished: unshared while hashing -> discard.
            self.hashes.finish()?;
            return Ok(HashOutcome::Unshared(job.path));
        }
        if self.known.get(&hash).is_some() {
            self.hashes.finish()?;
            return Ok(HashOutcome::Duplicate(hash));
        }
        let record = KnownFileRecord::from_hash(&job, hash, parts);
        self.known.insert(record);
        self.hashes.finish()?;
        Ok(HashOutcome::Hashed(hash))
    }

    /// Drain the hash queue in order; mirrors repeated `HashNextFile` calls.
    pub fn hash_all_with<F>(&mut self, mut read: F) -> Result<Vec<HashOutcome>>
    where
        F: FnMut(&HashJob) -> std::result::Result<Vec<u8>, String>,
    {
        let mut out = Vec::new();
        loop {
            match self.hash_next_with(&mut read) {
                Ok(HashOutcome::Idle) => return Ok(out),
                Ok(other) => out.push(other),
                Err(e) => return Err(e),
            }
        }
    }

    /// Lazily create the AICH hash set for an already hashed file. Takes the same
    /// single hash lock as `AICHSyncThread::Run`; returns `true` when it was created.
    pub fn ensure_aich<F>(&mut self, hash: &Hash16, read: F) -> Result<bool>
    where
        F: FnOnce(&KnownFileRecord) -> std::result::Result<Vec<u8>, String>,
    {
        let hashes = &self.hashes;
        let known = &mut self.known;
        hashes.with_hash_lock(|| {
            let Some(record) = known.get_mut(hash) else {
                return Err(Error::InvalidData("unknown file hash".into()));
            };
            if record.aich_hashset.is_some() {
                return Ok(false);
            }
            let data = read(record).map_err(Error::HashFailure)?;
            let (master, part_hashes) = aich_hashes(&data);
            record.aich_hashset = Some(AichHashSet { master, part_hashes });
            Ok(true)
        })?
    }

    /// Publishable entries, deterministic (hash-key) order, following
    /// `CreateOfferedFilePacket`'s tag order.
    pub fn offer_entries(&self, client_id: u32, port: u16) -> Vec<OfferFileEntry> {
        self.known
            .iter()
            .filter(|r| self.active.contains(&norm_path(Path::new(&r.path))))
            .map(|r| r.offer_entry(client_id, port))
            .collect()
    }

    pub fn publish_packet(&self, client_id: u32, port: u16) -> Result<Vec<u8>> {
        build_offer_files_packet(&self.offer_entries(client_id, port))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(byte: u8) -> Hash16 {
        [byte; 16]
    }

    fn file(dir: &str, name: &str, size: u64) -> ScannedFile {
        ScannedFile::new(dir, name, format!("{dir}/{name}"), size, 1000)
    }

    fn ready() -> (SharedPublish, Vec<u8>) {
        let mut sp = SharedPublish::new();
        assert!(sp.config.add_dir("/shared"));
        let bytes = b"payload for hashing".to_vec();
        let report = sp.scan([file("/shared", "a.bin", bytes.len() as u64)]).unwrap();
        assert_eq!(report.queued, 1);
        (sp, bytes)
    }

    #[test]
    fn md4_and_sha1_known_answers() {
        assert_eq!(hex(&md4(b"")), "31d6cfe0d16ae931b73c59d7e0c089c0");
        assert_eq!(hex(&md4(b"abc")), "a448017aaf21d8525fc10ae87aa6729d");
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn directory_entries_add_remove() {
        let mut cfg = SharedDirConfig::new();
        assert!(cfg.add_dir("/shared"));
        assert!(!cfg.add_dir("/SHARED")); // AddDirectory dedups lowered paths
        assert!(cfg.should_share(Path::new("/shared/a.bin")));
        assert!(!cfg.should_share(Path::new("/other/a.bin")));

        cfg.add_single_file("/solo/b.bin");
        assert!(cfg.should_share(Path::new("/solo/b.bin")));
        cfg.exclude_file("/solo/b.bin");
        assert!(!cfg.should_share(Path::new("/solo/b.bin")));

        assert!(cfg.remove_file(Path::new("/shared")));
        assert!(!cfg.should_share(Path::new("/shared/a.bin")));
        assert!(cfg.add_dir("/second"));
        assert!(cfg.remove_dir(Path::new("/second")));
        assert!(cfg.dirs.is_empty());
    }

    #[test]
    fn scan_adds_and_removes_entries() {
        let (mut sp, bytes) = ready();
        let outcome = sp.hash_next_with(|_| Ok(bytes.clone())).unwrap();
        assert!(matches!(outcome, HashOutcome::Hashed(_)));
        assert_eq!(sp.known.len(), 1);
        let expected_hash = md4(&bytes);
        assert_eq!(sp.known.get(&expected_hash).unwrap().part_hashes, vec![md4(&bytes)]);

        // Rescan with the file gone -> RemoveFile path.
        let report = sp.scan(std::iter::empty()).unwrap();
        assert_eq!(report.removed, 1);
        assert!(sp.known.is_empty());
        assert!(sp.offer_entries(SERVER_COMPLETE_ID, SERVER_COMPLETE_PORT).is_empty());
    }

    #[test]
    fn scan_skips_duplicate_and_unshared() {
        let mut sp = SharedPublish::new();
        sp.config.add_dir("/shared");
        let report = sp
            .scan([
                file("/shared", "a.bin", 10),
                file("/shared", "A.BIN", 10), // IsHashing is case-insensitive
                file("/elsewhere", "b.bin", 20),
            ])
            .unwrap();
        assert_eq!(report.queued, 1);
        assert_eq!(report.already_hashing, 1);
        assert_eq!(report.unshared, 1);
        assert_eq!(sp.hashes.waiting_len().unwrap(), 1);
    }

    #[test]
    fn lazy_aich_hashset() {
        let (mut sp, bytes) = ready();
        let HashOutcome::Hashed(h) = sp.hash_next_with(|_| Ok(bytes.clone())).unwrap() else {
            panic!("hash should succeed");
        };
        assert!(sp.known.get(&h).unwrap().aich_hashset.is_none());
        let (master, parts) = aich_hashes(&bytes);
        assert!(parts.is_empty()); // single PARTSIZE block -> no AICH part hashes
        assert!(sp.ensure_aich(&h, |_| Ok(bytes.clone())).unwrap());
        let set = sp.known.get(&h).unwrap().aich_hashset.clone().unwrap();
        assert_eq!(set.master, master);
        assert!(set.part_hashes.is_empty());
        // Second call is a no-op: lazy generation happens once.
        assert!(!sp.ensure_aich(&h, |_| panic!("must not rehash")).unwrap());
    }

    #[test]
    fn single_hash_mutex() {
        let sp = HashScheduler::new();
        assert!(sp.enqueue(HashJob::from(file("/shared", "one.bin", 1))).unwrap());
        assert!(sp.enqueue(HashJob::from(file("/shared", "two.bin", 2))).unwrap());
        let first = sp.begin().unwrap().unwrap();
        assert_eq!(first.name, "one.bin");
        assert!(sp.is_hashing("/shared", "ONE.BIN"));
        assert!(matches!(sp.begin(), Err(Error::HashBusy))); // hashing_mut held
        assert!(sp.with_hash_lock(|| 1).is_err());
        let failure = sp.fail("bad cluster").unwrap();
        assert_eq!(failure.reason, "bad cluster");
        assert!(!sp.is_busy());
        assert_eq!(sp.failures().len(), 1);
        let second = sp.begin().unwrap().unwrap();
        assert_eq!(second.name, "two.bin");
        sp.finish().unwrap();
        assert!(matches!(sp.finish(), Err(Error::NoHashJob)));
        assert!(sp.begin().unwrap().is_none());
    }

    #[test]
    fn known_library_roundtrip() {
        let mut lib = KnownFileLibrary::new();
        let mut a = KnownFileRecord::from_hash(
            &HashJob::from(file("/shared", "small.bin", 7)),
            hash(0x11),
            vec![hash(0x21)],
        );
        a.name = "small.bin".into();
        a.last_modified = 1_700_000_000;
        a.touch(1_700_000_100);
        a.aich_hashset = Some(AichHashSet { master: [0x33; 20], part_hashes: vec![[0x44; 20]] });
        let mut b = KnownFileRecord::from_hash(
            &HashJob::from(file("/shared", "large.bin", (u32::MAX as u64) + 1)),
            hash(0x55),
            vec![hash(0x66), hash(0x67)],
        );
        b.name = "large.bin".into();
        lib.insert(a.clone());
        lib.insert(b.clone());

        let bytes = lib.to_met_bytes().unwrap();
        assert_eq!(bytes[0], MET_HEADER_I64TAGS); // large file -> 0x0F
        let back = KnownFileLibrary::from_met_bytes(&bytes).unwrap();
        assert_eq!(back.len(), 2);
        let ra = back.get(&a.hash).unwrap();
        assert_eq!(ra.name, a.name);
        assert_eq!(ra.size, a.size);
        assert_eq!(ra.part_hashes, a.part_hashes);
        assert_eq!(ra.last_modified, a.last_modified);
        assert_eq!(ra.last_shared, a.last_shared);
        assert_eq!(ra.aich_hashset, a.aich_hashset);
        let rb = back.get(&b.hash).unwrap();
        assert_eq!(rb.size, (u32::MAX as u64) + 1);
        assert_eq!(rb.part_hashes, b.part_hashes);

        let k2 = back.to_known2_64_bytes().unwrap();
        assert_eq!(k2[0], KNOWN2_MET_VERSION);
        let sets = KnownFileLibrary::from_known2_64_bytes(&k2).unwrap();
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].part_hashes, vec![[0x44; 20]]);

        assert!(KnownFileLibrary::from_met_bytes(&[0x7F, 0, 0, 0, 0]).is_err());
    }

    #[test]
    fn offer_files_multi_file_packet() {
        let entries: Vec<OfferFileEntry> = (1..=3u8)
            .map(|i| {
                OfferFileEntry::new(
                    hash(i),
                    SERVER_COMPLETE_ID,
                    SERVER_COMPLETE_PORT,
                    vec![
                        Tag::filename(format!("file{i}.bin").as_bytes()),
                        Tag::filesize_u32(1000 + u32::from(i)),
                    ],
                )
            })
            .collect();
        let payload = build_offer_files_packet(&entries).unwrap();
        assert_eq!(&payload[..4], &3u32.to_le_bytes()[..]);
        // First record: hash16, ID u32, port u16, tag count u32, then FT_FILENAME.
        assert_eq!(&payload[4..20], &hash(1)[..]);
        assert_eq!(&payload[20..24], &SERVER_COMPLETE_ID.to_le_bytes()[..]);
        assert_eq!(&payload[24..26], &SERVER_COMPLETE_PORT.to_le_bytes()[..]);
        assert_eq!(&payload[26..30], &2u32.to_le_bytes()[..]);
        let short = TAGTYPE_STR1 + b"file1.bin".len() as u8 - 1;
        assert_eq!(&payload[30..32], &[short | 0x80, FT_FILENAME]);

        let parsed = parse_offer_files_packet(&payload).unwrap();
        assert_eq!(parsed, entries);
        assert_eq!(parsed[2].file_size(), Some(1003));
        assert_eq!(parsed[1].file_name(), Some(b"file2.bin".as_ref()));

        let frame = offer_files_frame(&entries).unwrap();
        assert_eq!(frame[0], PROT_EDONKEY);
        assert_eq!(frame[5], OP_OFFERFILES);
        assert_eq!(frame.len(), 6 + payload.len());
    }

    #[test]
    fn unknown_tag_skip() {
        let mut entry = OfferFileEntry::new(
            hash(0x9A),
            SERVER_COMPLETE_ID,
            SERVER_COMPLETE_PORT,
            vec![
                Tag::filename(b"skip.bin"),
                Tag::filesize_u32(77),
                Tag::special(0xEE, TagValue::Uint32(1234)), // unknown id, known type
            ],
        );
        // Append a known-length but unused type (TAGTYPE_FLOAT32) directly.
        let mut payload = build_offer_files_packet(&[entry.clone()]).unwrap();
        let tag_count_pos = 4 + 16 + 4 + 2;
        payload[tag_count_pos..tag_count_pos + 4].copy_from_slice(&4u32.to_le_bytes());
        payload.extend_from_slice(&[TAGTYPE_FLOAT32 | 0x80, 0xEF]);
        payload.extend_from_slice(&123.5f32.to_le_bytes());

        let parsed = parse_offer_files_packet(&payload).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].file_name(), Some(b"skip.bin".as_ref()));
        assert_eq!(parsed[0].file_size(), Some(77));
        assert!(parsed[0].tags.iter().any(|t| t.name == TagName::Special(0xEE)));

        // A tag with an unknown wire type is rejected rather than desynced.
        let bad = [TAGTYPE_UINT64.wrapping_add(0x70) | 0x80, 0x01];
        assert!(decode_tag(&bad).is_err());

        // Re-encoding the parsed entry without unknown tags yields the clean packet.
        entry.tags.truncate(2);
        let clean = build_offer_files_packet(&[entry]).unwrap();
        assert_eq!(parse_offer_files_packet(&clean).unwrap()[0].tags.len(), 2);
    }

    #[test]
    fn hash_failure_state() {
        let mut sp = SharedPublish::new();
        sp.config.add_dir("/shared");
        sp.scan([file("/shared", "bad.bin", 5), file("/shared", "good.bin", 6)]).unwrap();
        let first = sp.hash_next_with(|_| Err("access denied".into())).unwrap();
        assert!(matches!(&first, HashOutcome::Failed(f) if f.reason == "access denied"));
        assert!(!sp.hashes.is_busy());
        assert_eq!(sp.hashes.failures().len(), 1);
        // The second job is still in the queue and can start after HashFailed.
        let second = sp.hash_next_with(|_| Ok(b"ok".to_vec())).unwrap();
        assert!(matches!(second, HashOutcome::Hashed(_)));
        assert!(sp.known.len() == 1);
    }

    #[test]
    fn publish_from_scanned_library() {
        let (mut sp, bytes) = ready();
        assert!(matches!(sp.hash_next_with(|_| Ok(bytes.clone())).unwrap(), HashOutcome::Hashed(_)));
        let h = md4(&bytes);
        sp.known.get_mut(&h).unwrap().touch(1_700_000_000);
        let entries = sp.offer_entries(SERVER_COMPLETE_ID, SERVER_COMPLETE_PORT);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].file_hash, h);
        assert_eq!(entries[0].file_name(), Some(b"a.bin".as_ref()));
        assert_eq!(entries[0].file_size(), Some(bytes.len() as u64));
        let packet = sp.publish_packet(SERVER_COMPLETE_ID, SERVER_COMPLETE_PORT).unwrap();
        assert_eq!(parse_offer_files_packet(&packet).unwrap().len(), 1);
    }
}
