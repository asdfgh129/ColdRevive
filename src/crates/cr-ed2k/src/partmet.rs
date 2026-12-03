//! eMule 0.60d `.part.met` metadata codec (P2-01, 1:1 byte format).
//!
//! # Source basis (read-only baseline: `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! | Source | Function / symbols | What this module pins |
//! |---|---|---|
//! | `PartFile.cpp` | `CPartFile::CreatePartFile` (line 391), `LoadPartFile` (720), `SavePartFile` (1190), `CompleteFile` (2711) | header layout, version choice, tag order, gap pair convention, completion semantics |
//! | `Opcodes.h` | `PARTFILE_VERSION=0xe0`, `PARTFILE_SPLITTEDVERSION=0xe1`, `PARTFILE_VERSION_LARGEFILE=0xe2` (34-36); `PARTSIZE=9728000` (101), `OLD_MAX_EMULE_FILE_SIZE=4290048000` (103), `MAX_EMULE_FILE_SIZE=0x4000000000` (102); `FT_*` (322-389); `TAGTYPE_*` (421-456) | version bytes, tag IDs, tag types, size limits |
//! | `Packets.h` / `Packets.cpp` | `class CTag` (Packets.h:105-150); `CTag::CTag(CFileDataIO*, bool)` (Packets.cpp:434), `CTag::WriteTagToFile` (643) | `<type u8><name_len u16><name><value>` read/write rules, `UINT16`/`UINT8` promotion to `UINT32`, `STR1..16` promotion to `STRING`, BLOB size prefix |
//! | `SafeFile.cpp` | `ReadString`/`WriteString` (72, 112, 171) | `u16 byte length + raw bytes`; BOM `EF BB BF` forces UTF-8, `UTF8strOptBOM` emits BOM only when needed |
//! | `FileIdentifier.cpp` | `LoadMD4HashsetFromFile` (174), `WriteMD4HashsetToFile` (237) | `<file hash 16><u16 part count><part hash 16>...` |
//! | `KnownFile.cpp` | `LoadDateFromFile` (785), `UpdatePartsInfo` (625) | `<u32 unix date>`; `GetPartCount() = ceil(size / PARTSIZE)` |
//!
//! # On-disk byte format (all integers little-endian, as eMule `CFileDataIO`)
//!
//! **Version 0xe0 / 0xe2, standard ("default old")** — `SavePartFile`:
//!
//! ```text
//! u8  version                 // 0xe0 normally; 0xe2 iff IsLargeFile() (size > 4290048000)
//! u32 m_tUtcLastModified      // Unix seconds
//! 16  MD4 file hash
//! u16 part-hash count
//! 16*count MD4 part hashes
//! u32 tag count
//! <tag count * tag>
//! ```
//!
//! **Version 0xe1 (splitted) and PMT_NEWOLD** — `LoadPartFile` read paths:
//!
//! - after the version byte eMule reads a `u32 temp` at absolute offset 1.
//! - `temp == 0` ("0.48 partmets"): the MD4 hashset follows immediately at offset 5
//!   (`<hash16><u16 count><hashes>`); no date field is read.
//! - `temp != 0`: eMule seeks back to absolute offset 2, reads `<u32 date>` (2..6)
//!   and `<hash16>` (6..22); part hashes are **appended after the tag block**:
//!   one options byte, then `GetPartCount()` 16-byte hashes. The source loop
//!   condition is `pos + 16 < length` (strict `<`), so a final hash needs one
//!   extra trailing byte to be consumed — this quirk is reproduced.
//! - PMT_NEWOLD: for 0xe0/0xe2 files eMule also peeks a `u32` at absolute
//!   offset 24; if it equals `0x01020000` (which is the first bytes of an
//!   `FT_FILENAME` tag: `02 01 00 01`) the file is "edonkey's old part style"
//!   and is read through the same newstyle branch.
//!
//! **Tag byte format** (`CTag::WriteTagToFile`, the old eD2K form used by met files):
//!
//! ```text
//! u8   type                   // STRING=02, UINT32=03, BLOB=07, UINT64=0B, HASH=01, FLOAT=04, STRn=11..20
//! u16  name_len
//! name_len bytes              // name_len==1 means numeric tag ID; >1 means raw name
//! value                       // STRING: <u16 len><raw bytes>; UINT32/64: LE int;
//!                             // BLOB: <u32 len><bytes>; FLOAT: 4 bytes; HASH: 16 bytes
//! ```
//!
//! On read a type with bit `0x80` set is the "new ed2k compact name" form:
//! `type &= 0x7f`, then one `u8` numeric name. `UINT16`/`UINT8` are promoted to
//! `UINT32` and `STR1..STR16` to `STRING`, exactly as the source does.
//!
//! **SavePartFile tag order** (only tags present in the object are written):
//! `FT_FILENAME` (UTF8strOptBOM), `FT_FILESIZE`, `FT_TRANSFERRED`, `FT_COMPRESSION`,
//! `FT_CORRUPTED`, `FT_STATUS` (only when paused), `FT_DLPRIORITY`, `FT_ULPRIORITY`,
//! `FT_LASTSEENCOMPLETE`, `FT_CATEGORY`, `FT_KADLASTPUBLISHSRC`,
//! `FT_KADLASTPUBLISHNOTES`, `FT_DL_ACTIVE_TIME`, `FT_DL_PREVIEW`,
//! `FT_ATTRANSFERRED`, `FT_ATTRANSFERREDHI`, `FT_ATREQUESTED`, `FT_ATACCEPTED`,
//! `FT_MAXSOURCES`, `FT_CORRUPTEDPARTS`, `FT_AICH_HASH`, `FT_AICHHASHSET`,
//! then preserved `m_taglist` tags, then gaps. All tags parsed here are kept in
//! file order in [`PartMet::tags`], so parse→serialize preserves that order.
//!
//! **Gap pair convention** (`PartFile.cpp:979-992` read, `1405-1425` write):
//! each gap is two numeric-name tags whose names are
//! `[FT_GAPSTART|FT_GAPEND] + decimal index` (e.g. `\x09` `0` and `\x0A` `0`).
//! The value is UINT32 unless `IsLargeFile()` (then UINT64). On disk
//! `FT_GAPSTART = gap.start`, `FT_GAPEND = gap.end + 1` (half-open); on load
//! eMule stores `end = tag - 1` (inclusive) and drops pairs with
//! `start > end`, `start >= file_size`, clamping `end` to `file_size - 1`.
//!
//! **String encoding**: strings are `<u16 byte length><raw bytes>`. Parsed
//! string bytes are kept verbatim; `ReadString` decodes UTF-8 only when a
//! `EF BB BF` BOM is present (or when the caller opts into UTF-8 —
//! `LoadPartFile` constructs tags with `bOptUTF8 = false`, so it does not).
//! For strings created here, ASCII is written as-is (identical to the local
//! ANSI code page); non-ASCII is written as BOM-prefixed UTF-8 so eMule's BOM
//! path decodes it. std-only Rust cannot access the Windows ANSI code page,
//! so no other code-page conversion is attempted; raw bytes round-trip.
//!
//! # Boundaries
//!
//! - eMule 0.60d **never writes** `PARTFILE_SPLITTEDVERSION`; 0xe1 support is a
//!   read-compatible minimal subset of the two 0.48-style layouts above plus
//!   the trailing part-hashset. The split `.part`/`.met` storage itself (where
//!   hash bytes live outside the met file) is not reconstructed here.
//! - `FT_FILESIZE_HI` (0x3A), `FT_FILEHASH` (0x28) and `FT_SOURCES` (0x15) have
//!   no `LoadPartFile` case in 0.60d; they are preserved as ordinary tags
//!   rather than interpreted. `FT_AICH_HASH` (0x27) and `FT_AICHHASHSET`
//!   (0x35) are recognised but their AICH tree validation is out of scope
//!   (see `aich.rs`).
//! - Atomic save (`.tmp` + rename + `.bak`) and the `.part` file rename in
//!   `CompleteFile` are filesystem operations, deliberately not in this
//!   byte-codec module.
//! - Unknown tag types are rejected instead of silently misparsing: eMule's
//!   `CTag` constructor leaves the stream position unread for an unknown
//!   type, which would corrupt the following tags in the same file.
//!
//! Test vectors below are hand-built from these byte rules, not from this
//! module's own output.

use std::fmt;

pub const PARTFILE_VERSION: u8 = 0xe0;
pub const PARTFILE_SPLITTEDVERSION: u8 = 0xe1;
pub const PARTFILE_VERSION_LARGEFILE: u8 = 0xe2;

pub const FT_FILENAME: u8 = 0x01;
pub const FT_FILESIZE: u8 = 0x02;
pub const FT_FILETYPE: u8 = 0x03;
pub const FT_FILEFORMAT: u8 = 0x04;
pub const FT_LASTSEENCOMPLETE: u8 = 0x05;
pub const FT_TRANSFERRED: u8 = 0x08;
pub const FT_GAPSTART: u8 = 0x09;
pub const FT_GAPEND: u8 = 0x0a;
pub const FT_DESCRIPTION: u8 = 0x0b;
pub const FT_PARTFILENAME: u8 = 0x12;
pub const FT_STATUS: u8 = 0x14;
pub const FT_SOURCES: u8 = 0x15;
pub const FT_ULPRIORITY: u8 = 0x19;
pub const FT_COMPRESSION: u8 = 0x1a;
pub const FT_CORRUPTED: u8 = 0x1b;
pub const FT_AICH_HASH: u8 = 0x27;
pub const FT_FILEHASH: u8 = 0x28;
pub const FT_COMPLETE_SOURCES: u8 = 0x30;
pub const FT_FILESIZE_HI: u8 = 0x3a;
pub const FT_AICHHASHSET: u8 = 0x35;
pub const FT_DL_ACTIVE_TIME: u8 = 0x23;
pub const FT_CORRUPTEDPARTS: u8 = 0x24;
pub const FT_DL_PREVIEW: u8 = 0x25;
pub const FT_ATTRANSFERRED: u8 = 0x50;
pub const FT_ATREQUESTED: u8 = 0x51;
pub const FT_ATACCEPTED: u8 = 0x52;
pub const FT_CATEGORY: u8 = 0x53;
pub const FT_ATTRANSFERREDHI: u8 = 0x54;
pub const FT_MAXSOURCES: u8 = 0x55;
pub const FT_DLPRIORITY: u8 = 0x18;

pub const TAGTYPE_HASH: u8 = 0x01;
pub const TAGTYPE_STRING: u8 = 0x02;
pub const TAGTYPE_UINT32: u8 = 0x03;
pub const TAGTYPE_FLOAT32: u8 = 0x04;
pub const TAGTYPE_BOOL: u8 = 0x05;
pub const TAGTYPE_BOOLARRAY: u8 = 0x06;
pub const TAGTYPE_BLOB: u8 = 0x07;
pub const TAGTYPE_UINT16: u8 = 0x08;
pub const TAGTYPE_UINT8: u8 = 0x09;
pub const TAGTYPE_BSOB: u8 = 0x0a;
pub const TAGTYPE_UINT64: u8 = 0x0b;
pub const TAGTYPE_STR1: u8 = 0x11;
pub const TAGTYPE_STR16: u8 = 0x20;

/// `PartFile.cpp:393,1045` / `Opcodes.h:102-103`.
pub const PARTSIZE: u64 = 9_728_000;
pub const OLD_MAX_EMULE_FILE_SIZE: u64 = 4_290_048_000;
pub const MAX_EMULE_FILE_SIZE: u64 = 0x4000_0000_0000;
/// `PartFile.cpp:766`: bytes `00 00 02 01` at offset 24 => PMT_NEWOLD.
const NEWOLD_MAGIC: u32 = 0x0102_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartMetError {
    UnsupportedVersion(u8),
    Truncated { field: &'static str },
    InvalidField(&'static str),
    UnsupportedTagType(u8),
    TagCountTooLarge(u32),
    GapMismatch(u32),
}

impl fmt::Display for PartMetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PartMetError::UnsupportedVersion(v) => write!(f, "bad part.met version 0x{v:02x}"),
            PartMetError::Truncated { field } => write!(f, "truncated part.met at {field}"),
            PartMetError::InvalidField(what) => write!(f, "invalid part.met field: {what}"),
            PartMetError::UnsupportedTagType(t) => write!(f, "unsupported eD2K tag type 0x{t:02x}"),
            PartMetError::TagCountTooLarge(n) => write!(f, "part.met tag count {n} exceeds file size"),
            PartMetError::GapMismatch(key) => write!(f, "unpaired gap tags for index {key}"),
        }
    }
}

impl std::error::Error for PartMetError {}

pub type PartMetResult<T> = Result<T, PartMetError>;

#[derive(Debug)]
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn len(&self) -> usize {
        self.bytes.len()
    }

    fn pos(&self) -> usize {
        self.pos
    }

    fn seek(&mut self, pos: usize, field: &'static str) -> PartMetResult<()> {
        if pos > self.bytes.len() {
            return Err(PartMetError::Truncated { field });
        }
        self.pos = pos;
        Ok(())
    }

    fn take(&mut self, n: usize, field: &'static str) -> PartMetResult<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or(PartMetError::Truncated { field })?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or(PartMetError::Truncated { field })?;
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self, field: &'static str) -> PartMetResult<u8> {
        Ok(self.take(1, field)?[0])
    }

    fn u16(&mut self, field: &'static str) -> PartMetResult<u16> {
        let b = self.take(2, field)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self, field: &'static str) -> PartMetResult<u32> {
        let b = self.take(4, field)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self, field: &'static str) -> PartMetResult<u64> {
        let b = self.take(8, field)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    fn rest(&mut self) -> &'a [u8] {
        let out = &self.bytes[self.pos..];
        self.pos = self.bytes.len();
        out
    }
}

/// A met-file tag name: `name_len == 1` stores a numeric `FT_*` ID; a longer
/// name keeps its raw bytes (gap tags use `[FT_GAPSTART|FT_GAPEND][digits]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagName {
    Numeric(u8),
    Named(Vec<u8>),
}

/// Values exactly as `CTag` holds them after `ReadTagFromFile`.
#[derive(Debug, Clone, PartialEq)]
pub enum TagValue {
    /// Raw bytes on disk (including a possible `EF BB BF` BOM).
    Str(Vec<u8>),
    UInt32(u32),
    UInt64(u64),
    Float(f32),
    Blob(Vec<u8>),
    Hash([u8; 16]),
    /// Value bytes of types eMule skips or that are unknown to this codec.
    Raw(Vec<u8>),
}

impl TagValue {
    /// `CTag::IsInt64(true)`: accepts both `UINT32` and `UINT64`.
    pub fn as_int64(&self) -> Option<u64> {
        match *self {
            TagValue::UInt32(v) => Some(v as u64),
            TagValue::UInt64(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    /// Type byte after the source's in-place promotions (`UINT16`/`UINT8` ->
    /// `UINT32`, `STRn` -> `STRING`).
    pub type_id: u8,
    pub name: TagName,
    pub value: TagValue,
    /// Preserved only for inputs using the `type | 0x80` compact-name form;
    /// eMule's `WriteTagToFile` never emits it.
    pub compact_name: bool,
}

impl Tag {
    pub fn uint32(id: u8, value: u32) -> Self {
        Self {
            type_id: TAGTYPE_UINT32,
            name: TagName::Numeric(id),
            value: TagValue::UInt32(value),
            compact_name: false,
        }
    }

    pub fn uint64(id: u8, value: u64) -> Self {
        Self {
            type_id: TAGTYPE_UINT64,
            name: TagName::Numeric(id),
            value: TagValue::UInt64(value),
            compact_name: false,
        }
    }

    /// Mirrors `CTag(uint8, uint64, bool bInt64)` used by `SavePartFile`:
    /// `large == true` always writes a UINT64 tag, otherwise UINT32.
    pub fn sized_uint(id: u8, value: u64, large: bool) -> Self {
        if large {
            Self::uint64(id, value)
        } else {
            Self::uint32(id, value as u32)
        }
    }

    /// `UTF8strOptBOM` semantics for a newly created string (see module docs).
    pub fn string(id: u8, text: &str) -> Self {
        let mut raw = Vec::new();
        if !text.is_ascii() {
            raw.extend_from_slice(&[0xef, 0xbb, 0xbf]);
        }
        raw.extend_from_slice(text.as_bytes());
        Self {
            type_id: TAGTYPE_STRING,
            name: TagName::Numeric(id),
            value: TagValue::Str(raw),
            compact_name: false,
        }
    }

    fn gap(kind: u8, index: u32, value: u64, large: bool) -> Self {
        let mut name = vec![kind];
        name.extend_from_slice(index.to_string().as_bytes());
        Self {
            type_id: if large { TAGTYPE_UINT64 } else { TAGTYPE_UINT32 },
            name: TagName::Named(name),
            value: if large {
                TagValue::UInt64(value)
            } else {
                TagValue::UInt32(value as u32)
            },
            compact_name: false,
        }
    }

    pub fn numeric_id(&self) -> Option<u8> {
        match self.name {
            TagName::Numeric(id) => Some(id),
            TagName::Named(_) => None,
        }
    }

    pub fn str_bytes(&self) -> Option<&[u8]> {
        match &self.value {
            TagValue::Str(b) => Some(b),
            _ => None,
        }
    }
}

/// Which header variant of the three version bytes / PMT_NEWOLD paths was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderKind {
    /// `SavePartFile`: date, MD4 hashset in the header.
    Default,
    /// `temp == 0`: MD4 hashset in the header, no date (`LoadPartFile:776-777`).
    SplitHashset,
    /// `temp != 0`: date/hash in the header, part hashes after the tags
    /// (`LoadPartFile:779-784,1012-1023`).
    SplitDateHash,
}

/// Inclusive `[start, end]` pair, as eMule's `Gap_Struct` keeps it in memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Gap {
    pub start: u64,
    pub end: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PartMet {
    pub version: u8,
    pub header_kind: HeaderKind,
    /// Byte at offset 1 when that byte is not part of the date field
    /// (split/newstyle layouts). Preserved for byte-exact round-trips.
    pub header_pad: u8,
    pub last_modified_utc: u32,
    pub file_hash: [u8; 16],
    /// Header hashset for `Default`/`SplitHashset`; trailing hashset for
    /// `SplitDateHash` (plus any trailing hashes appended to `SplitHashset`).
    pub part_hashes: Vec<[u8; 16]>,
    /// Every tag in on-disk order, including gaps and unknown tags.
    pub tags: Vec<Tag>,
    /// Raw bytes after the tag block (eMule ignores these for non-newstyle
    /// files; preserved so parse/serialize is lossless).
    pub trailing: Vec<u8>,
}

impl PartMet {
    /// Version eMule writes: 0xe2 iff `IsLargeFile()` (`AbstractFile.h:76`).
    pub fn version_for_size(size: u64) -> u8 {
        if size > OLD_MAX_EMULE_FILE_SIZE {
            PARTFILE_VERSION_LARGEFILE
        } else {
            PARTFILE_VERSION
        }
    }

    /// Fresh part.met mirroring `CreatePartFile` + `SavePartFile`: mandatory
    /// filename/size/priority tags and one full-file gap.
    pub fn new(filename: &str, file_size: u64, file_hash: [u8; 16]) -> PartMetResult<Self> {
        if file_size > MAX_EMULE_FILE_SIZE {
            return Err(PartMetError::InvalidField("file size > MAX_EMULE_FILE_SIZE"));
        }
        let version = Self::version_for_size(file_size);
        let large = version == PARTFILE_VERSION_LARGEFILE;
        let mut met = Self {
            version,
            header_kind: HeaderKind::Default,
            header_pad: 0,
            last_modified_utc: 0,
            file_hash,
            part_hashes: Vec::new(),
            tags: vec![
                Tag::string(FT_FILENAME, filename),
                Tag::sized_uint(FT_FILESIZE, file_size, large),
                Tag::uint32(FT_DLPRIORITY, 1), // PR_NORMAL, PartFile.h:37
                Tag::uint32(FT_ULPRIORITY, 1),
            ],
            trailing: Vec::new(),
        };
        if file_size > 0 {
            met.set_gaps(&[Gap { start: 0, end: file_size - 1 }]);
        }
        Ok(met)
    }

    pub fn file_size(&self) -> u64 {
        self.find_tag(FT_FILESIZE)
            .and_then(|t| t.value.as_int64())
            .unwrap_or(0)
    }

    pub fn is_large_file(&self) -> bool {
        self.file_size() > OLD_MAX_EMULE_FILE_SIZE
    }

    pub fn filename_bytes(&self) -> Option<&[u8]> {
        self.find_tag(FT_FILENAME).and_then(Tag::str_bytes)
    }

    pub fn is_paused(&self) -> bool {
        self.find_tag(FT_STATUS)
            .and_then(|t| t.value.as_int64())
            .map(|v| v != 0)
            .unwrap_or(false)
    }

    pub fn find_tag(&self, id: u8) -> Option<&Tag> {
        self.tags.iter().find(|t| t.numeric_id() == Some(id))
    }

    pub fn find_tag_mut(&mut self, id: u8) -> Option<&mut Tag> {
        self.tags.iter_mut().find(|t| t.numeric_id() == Some(id))
    }

    fn uint_tag(&self, id: u8) -> Option<u64> {
        self.find_tag(id).and_then(|t| t.value.as_int64())
    }

    pub fn transferred(&self) -> u64 {
        self.uint_tag(FT_TRANSFERRED).unwrap_or(0)
    }

    pub fn category(&self) -> Option<u32> {
        self.uint_tag(FT_CATEGORY).map(|v| v as u32)
    }

    pub fn sources(&self) -> Option<u32> {
        self.uint_tag(FT_SOURCES).map(|v| v as u32)
    }

    /// `LoadPartFile:979-992,1056-1069`: pair gap tags by their decimal index,
    /// validate against the file size and sort with `AddGap`.
    pub fn gaps(&self) -> Vec<Gap> {
        use std::collections::BTreeMap;

        let mut pending: BTreeMap<u32, (Option<u64>, Option<u64>)> = BTreeMap::new();
        for tag in &self.tags {
            let (kind, index) = match &tag.name {
                TagName::Named(name)
                    if name.len() >= 2
                        && (name[0] == FT_GAPSTART || name[0] == FT_GAPEND) =>
                {
                    let digits: Vec<u8> = name[1..]
                        .iter()
                        .take_while(|b| b.is_ascii_digit())
                        .copied()
                        .collect();
                    if digits.is_empty() {
                        continue;
                    }
                    let key = std::str::from_utf8(&digits)
                        .ok()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(u32::MAX);
                    (name[0], key)
                }
                _ => continue,
            };
            let Some(value) = tag.value.as_int64() else { continue };
            let entry = pending.entry(index).or_insert((None, None));
            if kind == FT_GAPSTART {
                entry.0 = Some(value);
            } else {
                // CTag::GetInt64() - 1: on-disk end is exclusive.
                entry.1 = Some(value.saturating_sub(1));
            }
        }

        let size = self.file_size();
        let mut gaps = Vec::new();
        for (key, (start, end)) in pending {
            match (start, end) {
                (Some(s), Some(e))
                    if s != u64::MAX
                        && e != u64::MAX
                        && s <= e
                        && s < size =>
                {
                    gaps.push(Gap { start: s, end: e.min(size - 1) });
                }
                (Some(_), Some(_)) => {} // dropped by eMule's safety filter
                _ => {
                    let _ = key; // an unpaired index is silently dropped, as in eMule
                }
            }
        }
        gaps.sort_unstable_by_key(|g| g.start);
        gaps
    }

    /// Replaces all gap tags with `gap.start` / `gap.end + 1` pairs appended
    /// after the other tags, in the order `SavePartFile` writes them.
    pub fn set_gaps(&mut self, gaps: &[Gap]) {
        self.tags.retain(|t| !is_gap_tag(t));
        let large = self.is_large_file();
        for (i, gap) in gaps.iter().enumerate() {
            self.tags.push(Tag::gap(FT_GAPSTART, i as u32, gap.start, large));
            self.tags
                .push(Tag::gap(FT_GAPEND, i as u32, gap.end.saturating_add(1), large));
        }
    }

    /// Serialise in the exact `SavePartFile` header/tag layout in use.
    pub fn to_bytes(&self) -> PartMetResult<Vec<u8>> {
        if self.part_hashes.len() > u16::MAX as usize {
            return Err(PartMetError::InvalidField("too many part hashes"));
        }
        if self.tags.len() > u32::MAX as usize {
            return Err(PartMetError::InvalidField("too many tags"));
        }

        let mut out = Vec::new();
        out.push(self.version);
        match self.header_kind {
            HeaderKind::Default => {
                out.extend_from_slice(&self.last_modified_utc.to_le_bytes());
                out.extend_from_slice(&self.file_hash);
                out.extend_from_slice(&(self.part_hashes.len() as u16).to_le_bytes());
                for h in &self.part_hashes {
                    out.extend_from_slice(h);
                }
            }
            HeaderKind::SplitHashset => {
                // temp == 0 at offset 1; MD4 hashset starts at offset 5.
                out.extend_from_slice(&0u32.to_le_bytes());
                out.extend_from_slice(&self.file_hash);
                out.extend_from_slice(&(self.part_hashes.len() as u16).to_le_bytes());
                for h in &self.part_hashes {
                    out.extend_from_slice(h);
                }
            }
            HeaderKind::SplitDateHash => {
                out.push(self.header_pad);
                out.extend_from_slice(&self.last_modified_utc.to_le_bytes());
                out.extend_from_slice(&self.file_hash);
            }
        }
        out.extend_from_slice(&(self.tags.len() as u32).to_le_bytes());
        for tag in &self.tags {
            write_tag(tag, &mut out)?;
        }
        out.extend_from_slice(&self.trailing);
        Ok(out)
    }
}

fn is_gap_tag(tag: &Tag) -> bool {
    matches!(&tag.name, TagName::Named(name) if name.len() >= 2 && (name[0] == FT_GAPSTART || name[0] == FT_GAPEND))
}

/// `CTag(CFileDataIO*, false)` (`Packets.cpp:434-512`).
fn read_tag(r: &mut Reader<'_>) -> PartMetResult<Tag> {
    let mut type_id = r.u8("tag type")?;
    let compact_name = type_id & 0x80 != 0;
    if compact_name {
        type_id &= 0x7f;
    }
    let name = if compact_name {
        TagName::Numeric(r.u8("compact tag name")?)
    } else {
        let len = r.u16("tag name length")? as usize;
        if len == 0 {
            return Err(PartMetError::InvalidField("zero tag name length"));
        }
        let bytes = r.take(len, "tag name")?;
        if len == 1 {
            TagName::Numeric(bytes[0])
        } else {
            TagName::Named(bytes.to_vec())
        }
    };

    let value = match type_id {
        TAGTYPE_STRING => {
            let len = r.u16("string length")? as usize;
            TagValue::Str(r.take(len, "string value")?.to_vec())
        }
        TAGTYPE_UINT32 => TagValue::UInt32(r.u32("uint32 tag")?),
        TAGTYPE_UINT64 => TagValue::UInt64(r.u64("uint64 tag")?),
        TAGTYPE_UINT16 => {
            let v = r.u16("uint16 tag")?;
            type_id = TAGTYPE_UINT32;
            TagValue::UInt32(v as u32)
        }
        TAGTYPE_UINT8 => {
            let v = r.u8("uint8 tag")?;
            type_id = TAGTYPE_UINT32;
            TagValue::UInt32(v as u32)
        }
        TAGTYPE_FLOAT32 => {
            let b = r.take(4, "float tag")?;
            TagValue::Float(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        TAGTYPE_STR1..=TAGTYPE_STR16 => {
            let len = (type_id - TAGTYPE_STR1 + 1) as usize;
            let bytes = r.take(len, "short string tag")?.to_vec();
            type_id = TAGTYPE_STRING;
            TagValue::Str(bytes)
        }
        TAGTYPE_HASH => {
            let b = r.take(16, "hash tag")?;
            let mut h = [0u8; 16];
            h.copy_from_slice(b);
            TagValue::Hash(h)
        }
        TAGTYPE_BOOL => TagValue::Raw(r.take(1, "bool tag")?.to_vec()),
        TAGTYPE_BOOLARRAY => {
            let len = r.u16("bool array length")?;
            let mut raw = Vec::with_capacity(len as usize / 8 + 3);
            raw.extend_from_slice(&len.to_le_bytes());
            raw.extend_from_slice(r.take(len as usize / 8 + 1, "bool array")?);
            TagValue::Raw(raw)
        }
        TAGTYPE_BLOB => {
            let len = r.u32("blob length")? as usize;
            if len > r.len() - r.pos() {
                return Err(PartMetError::Truncated { field: "blob value" });
            }
            TagValue::Blob(r.take(len, "blob value")?.to_vec())
        }
        other => return Err(PartMetError::UnsupportedTagType(other)),
    };
    Ok(Tag { type_id, name, value, compact_name })
}

/// `CTag::WriteTagToFile` (`Packets.cpp:643-684`), plus the compact-name form
/// on input tags that used it.
fn write_tag(tag: &Tag, out: &mut Vec<u8>) -> PartMetResult<()> {
    let type_byte = if tag.compact_name {
        tag.type_id | 0x80
    } else {
        tag.type_id
    };
    out.push(type_byte);
    match &tag.name {
        TagName::Numeric(id) => {
            if tag.compact_name {
                out.push(*id);
            } else {
                out.extend_from_slice(&1u16.to_le_bytes());
                out.push(*id);
            }
        }
        TagName::Named(name) => {
            if name.len() > u16::MAX as usize {
                return Err(PartMetError::InvalidField("tag name too long"));
            }
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(name);
        }
    }
    match &tag.value {
        TagValue::Str(bytes) => {
            if bytes.len() > u16::MAX as usize {
                return Err(PartMetError::InvalidField("string tag too long"));
            }
            out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        TagValue::UInt32(v) => out.extend_from_slice(&v.to_le_bytes()),
        TagValue::UInt64(v) => out.extend_from_slice(&v.to_le_bytes()),
        TagValue::Float(v) => out.extend_from_slice(&v.to_le_bytes()),
        TagValue::Blob(bytes) => {
            if bytes.len() > u32::MAX as usize {
                return Err(PartMetError::InvalidField("blob tag too long"));
            }
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        TagValue::Hash(h) => out.extend_from_slice(h),
        TagValue::Raw(bytes) => out.extend_from_slice(bytes),
    }
    Ok(())
}

fn read_hashset(r: &mut Reader<'_>) -> PartMetResult<([u8; 16], Vec<[u8; 16]>)> {
    let mut file_hash = [0u8; 16];
    file_hash.copy_from_slice(r.take(16, "file hash")?);
    let parts = r.u16("part hash count")? as usize;
    if parts > r.len() / 16 {
        return Err(PartMetError::Truncated { field: "part hashes" });
    }
    let mut hashes = Vec::with_capacity(parts);
    for _ in 0..parts {
        let mut h = [0u8; 16];
        h.copy_from_slice(r.take(16, "part hash")?);
        hashes.push(h);
    }
    Ok((file_hash, hashes))
}

/// `LoadPartFile:720-1025`, including the `PMT_NEWOLD` detection at offset 24.
pub fn parse_part_met(bytes: &[u8]) -> PartMetResult<PartMet> {
    let mut r = Reader::new(bytes);
    let version = r.u8("version")?;
    if version != PARTFILE_VERSION
        && version != PARTFILE_SPLITTEDVERSION
        && version != PARTFILE_VERSION_LARGEFILE
    {
        return Err(PartMetError::UnsupportedVersion(version));
    }

    // `PartFile.cpp:759-770`: peek at offset 24 for edonkey's old part style.
    let mut newstyle = version == PARTFILE_SPLITTEDVERSION;
    if !newstyle {
        let magic_bytes = r
            .bytes
            .get(24..28)
            .ok_or(PartMetError::Truncated { field: "newold magic @24" })?;
        let magic = u32::from_le_bytes([magic_bytes[0], magic_bytes[1], magic_bytes[2], magic_bytes[3]]);
        newstyle = magic == NEWOLD_MAGIC;
    }

    r.seek(1, "header temp")?;
    let header_pad = *bytes.get(1).ok_or(PartMetError::Truncated { field: "header pad" })?;
    let (header_kind, last_modified_utc, file_hash, part_hashes) = if newstyle {
        let temp = r.u32("header temp")?;
        if temp == 0 {
            // 0.48 partmets: hashset directly after the temp dword.
            let (hash, hashes) = read_hashset(&mut r)?;
            (HeaderKind::SplitHashset, 0, hash, hashes)
        } else {
            r.seek(2, "header date")?;
            let date = r.u32("header date")?;
            let mut hash = [0u8; 16];
            hash.copy_from_slice(r.take(16, "file hash")?);
            (HeaderKind::SplitDateHash, date, hash, Vec::new())
        }
    } else {
        let date = r.u32("header date")?;
        let (hash, hashes) = read_hashset(&mut r)?;
        (HeaderKind::Default, date, hash, hashes)
    };

    let tag_count = r.u32("tag count")?;
    if tag_count as usize > r.len() / 4 {
        return Err(PartMetError::TagCountTooLarge(tag_count));
    }
    let mut tags = Vec::with_capacity(tag_count as usize);
    for _ in 0..tag_count {
        tags.push(read_tag(&mut r)?);
    }

    let trailing = r.rest().to_vec();
    let mut met = PartMet {
        version,
        header_kind,
        header_pad,
        last_modified_utc,
        file_hash,
        part_hashes,
        tags,
        trailing,
    };

    // `PartFile.cpp:1045-1048`: same file-size limit as load.
    if met.file_size() > MAX_EMULE_FILE_SIZE {
        return Err(PartMetError::InvalidField("file size > MAX_EMULE_FILE_SIZE"));
    }
    // `PartFile.cpp:795-800`: a non-string FT_FILENAME is a corrupt met file.
    if let Some(tag) = met.find_tag(FT_FILENAME) {
        if tag.type_id != TAGTYPE_STRING && tag.str_bytes().is_none() {
            return Err(PartMetError::InvalidField("FT_FILENAME is not a string"));
        }
    }

    // `PartFile.cpp:1012-1023`: trailing part hashset in newstyle files.
    if matches!(met.header_kind, HeaderKind::SplitHashset | HeaderKind::SplitDateHash)
        && !met.trailing.is_empty()
    {
        let mut tr = Reader::new(&met.trailing);
        let _options = tr.u8("hashset options")?;
        let expected = part_count(met.file_size());
        let mut i = 0usize;
        while i < expected && tr.pos() + 16 < met.trailing.len() {
            let mut h = [0u8; 16];
            h.copy_from_slice(tr.take(16, "trailing part hash")?);
            met.part_hashes.push(h);
            i += 1;
        }
    }
    Ok(met)
}

/// `CKnownFile::GetPartCount()` (`KnownFile.cpp:632`): ceil(size / PARTSIZE).
fn part_count(size: u64) -> usize {
    let count = size / PARTSIZE + u64::from(size % PARTSIZE != 0);
    count.min(u16::MAX as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- vectors built directly from the source byte rules ----------------

    fn raw_tag(type_id: u8, name: &[u8], value: &[u8]) -> Vec<u8> {
        let mut out = vec![type_id];
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(value);
        out
    }

    /// Numeric-name tag: `<type><01 00><id><value>`.
    fn num_tag(type_id: u8, id: u8, value: &[u8]) -> Vec<u8> {
        raw_tag(type_id, &[id], value)
    }

    fn u32_tag(id: u8, value: u32) -> Vec<u8> {
        num_tag(TAGTYPE_UINT32, id, &value.to_le_bytes())
    }

    fn u64_tag(id: u8, value: u64) -> Vec<u8> {
        num_tag(TAGTYPE_UINT64, id, &value.to_le_bytes())
    }

    fn str_tag(id: u8, text: &[u8]) -> Vec<u8> {
        let mut value = (text.len() as u16).to_le_bytes().to_vec();
        value.extend_from_slice(text);
        num_tag(TAGTYPE_STRING, id, &value)
    }

    /// Gap name: `[FT_GAPSTART|FT_GAPEND] + decimal index`, source `namebuffer`.
    fn gap_tag(kind: u8, index: u32, value: u64, large: bool) -> Vec<u8> {
        let mut name = vec![kind];
        name.extend_from_slice(index.to_string().as_bytes());
        let type_id = if large { TAGTYPE_UINT64 } else { TAGTYPE_UINT32 };
        let bytes = if large {
            value.to_le_bytes().to_vec()
        } else {
            (value as u32).to_le_bytes().to_vec()
        };
        raw_tag(type_id, &name, &bytes)
    }

    /// Standard header: version, date, file hash, part hash count/hashes, tags.
    fn met(version: u8, date: u32, hash: [u8; 16], parts: &[[u8; 16]], tags: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![version];
        out.extend_from_slice(&date.to_le_bytes());
        out.extend_from_slice(&hash);
        out.extend_from_slice(&(parts.len() as u16).to_le_bytes());
        for p in parts {
            out.extend_from_slice(p);
        }
        out.extend_from_slice(&(tags.len() as u32).to_le_bytes());
        for t in tags {
            out.extend_from_slice(t);
        }
        out
    }

    fn h(byte: u8) -> [u8; 16] {
        [byte; 16]
    }

    // ---- tests ------------------------------------------------------------

    #[test]
    fn minimal_roundtrip() {
        let hash = h(0x11);
        let tags = vec![
            str_tag(FT_FILENAME, b"test.bin"),
            u32_tag(FT_FILESIZE, 1000),
            u32_tag(FT_DLPRIORITY, 1),
            u32_tag(FT_ULPRIORITY, 1),
            gap_tag(FT_GAPSTART, 0, 0, false),
            // eMule writes end = gap.end + 1; full-file gap [0,999] -> 1000
            gap_tag(FT_GAPEND, 0, 1000, false),
        ];
        let bytes = met(PARTFILE_VERSION, 1_700_000_000, hash, &[], &tags);
        let parsed = parse_part_met(&bytes).unwrap();
        assert_eq!(parsed.version, PARTFILE_VERSION);
        assert_eq!(parsed.header_kind, HeaderKind::Default);
        assert_eq!(parsed.last_modified_utc, 1_700_000_000);
        assert_eq!(parsed.file_hash, hash);
        assert_eq!(parsed.file_size(), 1000);
        assert_eq!(parsed.filename_bytes(), Some(&b"test.bin"[..]));
        assert_eq!(parsed.gaps(), vec![Gap { start: 0, end: 999 }]);
        assert_eq!(parsed.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn multiple_gaps_and_set_gaps() {
        let tags = vec![
            str_tag(FT_FILENAME, b"multi.bin"),
            u32_tag(FT_FILESIZE, 2_000_000),
            gap_tag(FT_GAPSTART, 0, 0, false),
            gap_tag(FT_GAPEND, 0, 100, false),
            gap_tag(FT_GAPSTART, 1, 1000, false),
            gap_tag(FT_GAPEND, 1, 2000, false),
        ];
        let bytes = met(PARTFILE_VERSION, 42, h(0x22), &[], &tags);
        let mut parsed = parse_part_met(&bytes).unwrap();
        assert_eq!(
            parsed.gaps(),
            vec![Gap { start: 0, end: 99 }, Gap { start: 1000, end: 1999 }]
        );
        parsed.set_gaps(&[Gap { start: 10, end: 19 }, Gap { start: 500, end: 501 }]);
        let rewritten = parse_part_met(&parsed.to_bytes().unwrap()).unwrap();
        assert_eq!(
            rewritten.gaps(),
            vec![Gap { start: 10, end: 19 }, Gap { start: 500, end: 501 }]
        );
        // Unknown/known tags keep their order; only gaps are replaced.
        assert_eq!(rewritten.tags[0].numeric_id(), Some(FT_FILENAME));
        assert_eq!(rewritten.tags[2].numeric_id(), None); // gap tag has raw name
    }

    #[test]
    fn unknown_tags_are_preserved() {
        let mut tags = vec![
            str_tag(FT_FILENAME, b"u.bin"),
            u32_tag(FT_FILESIZE, 500),
            u32_tag(FT_SOURCES, 7),
            u32_tag(FT_FILESIZE_HI, 0),
            u32_tag(FT_FILEHASH, 0x28),
        ];
        // A named string tag with an unrecognised name and a BOM-prefixed value.
        let mut bom = vec![0xef, 0xbb, 0xbf];
        bom.extend_from_slice("naïve".as_bytes());
        let mut value = (bom.len() as u16).to_le_bytes().to_vec();
        value.extend_from_slice(&bom);
        tags.push(raw_tag(TAGTYPE_STRING, b"custom-name", &value));
        // Also preserve a UINT16 tag: eMule promotes it to UINT32 on read.
        tags.push(num_tag(TAGTYPE_UINT16, 0x7e, &123u16.to_le_bytes()));

        let bytes = met(PARTFILE_VERSION, 7, h(0x33), &[], &tags);
        let parsed = parse_part_met(&bytes).unwrap();
        assert_eq!(parsed.sources(), Some(7));
        assert!(parsed.find_tag(FT_FILESIZE_HI).is_some());
        assert!(parsed.find_tag(FT_FILEHASH).is_some());
        let out = parsed.to_bytes().unwrap();
        let reparsed = parse_part_met(&out).unwrap();
        assert_eq!(reparsed.tags.len(), parsed.tags.len());
        assert_eq!(reparsed.find_tag(0x7e).unwrap().value, TagValue::UInt32(123));
        assert_eq!(
            reparsed
                .tags
                .iter()
                .find(|t| t.name == TagName::Named(b"custom-name".to_vec()))
                .and_then(Tag::str_bytes),
            Some(&bom[..])
        );
    }

    #[test]
    fn large_file_uses_64bit_tags() {
        let size = 5_000_000_000u64; // > OLD_MAX_EMULE_FILE_SIZE
        let tags = vec![
            str_tag(FT_FILENAME, b"large.bin"),
            u64_tag(FT_FILESIZE, size),
            u64_tag(FT_TRANSFERRED, 4_000_000_000),
            gap_tag(FT_GAPSTART, 0, 0, true),
            gap_tag(FT_GAPEND, 0, size, true),
        ];
        let bytes = met(PARTFILE_VERSION_LARGEFILE, 99, h(0x44), &[], &tags);
        let parsed = parse_part_met(&bytes).unwrap();
        assert_eq!(parsed.version, PARTFILE_VERSION_LARGEFILE);
        assert!(parsed.is_large_file());
        assert_eq!(parsed.file_size(), size);
        assert_eq!(parsed.transferred(), 4_000_000_000);
        assert_eq!(parsed.gaps(), vec![Gap { start: 0, end: size - 1 }]);
        assert_eq!(parsed.to_bytes().unwrap(), bytes);
        assert_eq!(PartMet::version_for_size(size), PARTFILE_VERSION_LARGEFILE);
    }

    #[test]
    fn truncated_packet_is_rejected() {
        let tags = vec![str_tag(FT_FILENAME, b"t.bin"), u32_tag(FT_FILESIZE, 10)];
        let bytes = met(PARTFILE_VERSION, 1, h(0x55), &[], &tags);
        // Cut in the middle of the final tag's value.
        assert!(matches!(
            parse_part_met(&bytes[..bytes.len() - 2]),
            Err(PartMetError::Truncated { .. })
        ));
        // Too short for the PMT_NEWOLD magic peek at offset 24.
        assert!(matches!(
            parse_part_met(&[PARTFILE_VERSION, 1, 2, 3]),
            Err(PartMetError::Truncated { .. })
        ));
        // Declared blob length exceeds the remaining bytes.
        let mut blob = num_tag(TAGTYPE_BLOB, 0x7f, &500u32.to_le_bytes());
        blob.extend_from_slice(&[1, 2, 3]);
        let mut tags2 = vec![str_tag(FT_FILENAME, b"t.bin"), u32_tag(FT_FILESIZE, 10)];
        tags2.push(blob);
        let bytes2 = met(PARTFILE_VERSION, 1, h(0x55), &[], &tags2);
        assert!(matches!(
            parse_part_met(&bytes2),
            Err(PartMetError::Truncated { .. })
        ));
    }

    #[test]
    fn wrong_version_is_rejected() {
        for bad in [0u8, 0x83, 0xe3, 0xff] {
            assert_eq!(parse_part_met(&[bad]), Err(PartMetError::UnsupportedVersion(bad)));
        }
        // 83 is Shareaza's import marker in eMule, not a part.met version.
        assert!(matches!(
            parse_part_met(&[83]),
            Err(PartMetError::UnsupportedVersion(83))
        ));
    }

    #[test]
    fn splitted_temp_zero_header_hashset() {
        // version, temp u32 = 0, hashset at offset 5, tags, trailing unused.
        let mut bytes = vec![PARTFILE_SPLITTEDVERSION];
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&h(0x66));
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&(1u32).to_le_bytes());
        bytes.extend_from_slice(&str_tag(FT_FILENAME, b"split0.bin"));
        let parsed = parse_part_met(&bytes).unwrap();
        assert_eq!(parsed.version, PARTFILE_SPLITTEDVERSION);
        assert_eq!(parsed.header_kind, HeaderKind::SplitHashset);
        assert_eq!(parsed.file_hash, h(0x66));
        assert_eq!(parsed.filename_bytes(), Some(&b"split0.bin"[..]));
        assert_eq!(parsed.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn splitted_temp_nonzero_date_hash_and_trailing_hashes() {
        let size = PARTSIZE + 1; // GetPartCount() == 2
        let tags = vec![
            str_tag(FT_FILENAME, b"split1.bin"),
            u32_tag(FT_FILESIZE, size as u32),
        ];
        let mut bytes = vec![PARTFILE_SPLITTEDVERSION, 0x01];
        bytes.extend_from_slice(&1_700_000_001u32.to_le_bytes()); // 2..6
        bytes.extend_from_slice(&h(0x77)); // 6..22
        bytes.extend_from_slice(&(tags.len() as u32).to_le_bytes()); // 22..26
        for t in &tags {
            bytes.extend_from_slice(t);
        }
        bytes.push(0x00); // options byte after tags
        bytes.extend_from_slice(&h(0x88));
        bytes.extend_from_slice(&h(0x99));
        bytes.push(0x00); // eMule's `pos + 16 < length` needs one spare byte

        let parsed = parse_part_met(&bytes).unwrap();
        assert_eq!(parsed.header_kind, HeaderKind::SplitDateHash);
        assert_eq!(parsed.last_modified_utc, 1_700_000_001);
        assert_eq!(parsed.file_hash, h(0x77));
        assert_eq!(parsed.part_hashes, vec![h(0x88), h(0x99)]);
        assert_eq!(parsed.file_size(), size);
        assert_eq!(parsed.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn newold_magic_detected_at_offset_24() {
        // PMT_NEWOLD header is 22 bytes; the FT_FILENAME tag starting at 26
        // puts 00 00 02 01 at offsets 24..28 == NEWOLD_MAGIC.
        let mut bytes = vec![PARTFILE_VERSION, 0x00];
        bytes.extend_from_slice(&1_700_000_002u32.to_le_bytes()); // 2..6
        bytes.extend_from_slice(&h(0xaa)); // 6..22
        bytes.extend_from_slice(&1u32.to_le_bytes()); // tag count at 22..26
        bytes.extend_from_slice(&str_tag(FT_FILENAME, b"old.bin"));
        assert_eq!(&bytes[24..28], &[0x00, 0x00, 0x02, 0x01]);

        let parsed = parse_part_met(&bytes).unwrap();
        assert_eq!(parsed.version, PARTFILE_VERSION);
        assert_eq!(parsed.header_kind, HeaderKind::SplitDateHash);
        assert_eq!(parsed.last_modified_utc, 1_700_000_002);
        assert_eq!(parsed.file_hash, h(0xaa));
        assert_eq!(parsed.filename_bytes(), Some(&b"old.bin"[..]));
        // to_bytes normalises to the same PMT_NEWOLD header.
        assert_eq!(parsed.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn new_partmet_matches_create_part_file() {
        let met = PartMet::new("fresh.bin", 4096, h(0xbb)).unwrap();
        let bytes = met.to_bytes().unwrap();
        let parsed = parse_part_met(&bytes).unwrap();
        assert_eq!(parsed.version, PARTFILE_VERSION);
        assert_eq!(parsed.file_size(), 4096);
        assert_eq!(parsed.filename_bytes(), Some(&b"fresh.bin"[..]));
        assert_eq!(parsed.gaps(), vec![Gap { start: 0, end: 4095 }]);
        assert_eq!(parsed.uint_tag(FT_DLPRIORITY), Some(1));
        assert_eq!(parsed.uint_tag(FT_ULPRIORITY), Some(1));
    }
}
