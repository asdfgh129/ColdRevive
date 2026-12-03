//! P1-03 — eMule 0.60d file comments, ratings and KAD notes (1:1, std-only).
//!
//! # Source basis (read-only baseline `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! - `KnownFile.cpp:171-198` `CKnownFile::UpdateFileRatingCommentAvail`:
//!   walk `m_kadNotes`; `m_bHasComment` becomes true on any non-empty
//!   `TAG_DESCRIPTION`; count only nonzero `TAG_FILERATING` entries and set
//!   `m_uUserRating = ROUND(sum / count)`, else 0. `ROUND(x)` is
//!   `floor((float)x + 0.5f)` (`OtherFunctions.h:80`).
//! - `KnownFile.cpp:1198-1209 / 1211-1222` `SetFileComment` / `SetFileRating`:
//!   only when the value actually changes, reset `m_lastPublishTimeKadNotes`
//!   to 0, persist (UTF-8 `Comment` / int `Rate` in `filecomments.ini`) and mark
//!   every upload client comment-dirty.
//! - `KnownFile.cpp:1620-1630` `PublishNotes`: publish when
//!   `now >= last_publish` **and** (`comment` non-empty **or** `rating != 0`);
//!   next publish is `now + KADEMLIAREPUBLISHTIMEN` (`Opcodes.h:78` = 24 h).
//! - `SearchFile.cpp:203-215` `CSearchFile` ED2K tag conversion: the packed
//!   rating tag is a `uint16`. **HIBYTE = percent of clients that rated the
//!   file** (related to `Availability`); **LOBYTE = average rating** on a
//!   0..255 scale. eMule computes `m_uUserRating = LOBYTE / (255 / 5)`, i.e.
//!   `/ 51`, producing the 0..5 eMule rating.
//! - `SearchFile.cpp:297-317` `StoreToFile`: the local side writes
//!   `(rating * (255 / 5)) & 0xFF` — i.e. only LOBYTE, HIBYTE = 0 (percent is
//!   not known locally). `pack_rating_local` reproduces this form.
//! - `SearchFile.cpp:319-346` `CSearchFile::UpdateFileRatingCommentAvail`:
//!   same aggregation as `KnownFile`, but when no KAD rating is found the
//!   existing server rating is **kept** (`aggregate_notes_search`).
//! - `SearchFile.cpp:394-397` `IsConsideredSpam`: `spam_rating >= 60`, where
//!   `SEARCH_SPAM_THRESHOLD = 60` (`Opcodes.h:129`). The individual hit
//!   weights are `SearchList.cpp:803-823` (`SPAM_FILEHASH_HIT=100`,
//!   `SPAM_FULLNAME_HIT=80`, `SPAM_SMALLFULLNAME_HIT=50`,
//!   `SPAM_SIMILARNAME_HIT=60`, `SPAM_SMALLSIMILARNAME_HIT=40`,
//!   `SPAM_SIMILARNAME_NEARHIT=50`, `SPAM_SIMILARNAME_FARHIT=40`,
//!   `SPAM_SIMILARSIZE_HIT=10`, `SPAM_UDPSERVERRES_HIT=21/15/10`,
//!   `SPAM_ONLYUDPSPAMSERVERS_HIT=30`, `SPAM_SOURCE_HIT=39`,
//!   `SPAM_HEURISTIC_BASEHIT=39`, `SPAM_HEURISTIC_MAXHIT=60`).
//! - `kademlia/kademlia/Search.cpp:764-814` `STORENOTES` (KADEMLIA2 publish)
//!   writes target UInt128 + publisher UInt128 + a tag list. **Notes tag
//!   order (must stay exactly this way):**
//!   1. `TAG_FILENAME` (`0x01`, string) — always present;
//!   2. `TAG_FILERATING` (`0xF7`, uint) — only when rating != 0;
//!   3. `TAG_DESCRIPTION` (`0x0B`, string) — only when comment non-empty;
//!   4. `TAG_FILESIZE` (`0x02`, uint) — only when Kad version >= 2.47a.
//!   Wire opcode is `KADEMLIA2_PUBLISH_NOTES_REQ = 0x45`
//!   (`Opcodes.h:601`; deprecated forms: `0x42` req / `0x4A` res).
//! - `kademlia/net/KademliaUDPListener.cpp:1520-1585`
//!   `Process_KADEMLIA2_PUBLISH_NOTES_REQ` reads the same layout: UInt128
//!   target, UInt128 source, uint8 tag count, then `CByteIO::ReadTag` per tag.
//! - `kademlia/kademlia/Search.cpp:975-1032` note read path: `TAG_SOURCEIP`
//!   (`0xFE`) / `TAG_SOURCEPORT` (`0xFD`) are consumed; `TAG_FILENAME` and
//!   `TAG_DESCRIPTION` are matched against the pipe-separated comment filter
//!   (lower-cased, substring match), `TAG_DESCRIPTION` is truncated to
//!   `MAXFILECOMMENTLEN`, `TAG_FILERATING` is kept, and every other tag is
//!   dropped. A filter hit discards the whole note.
//! - `CommentDialog.cpp:140,166-183,215-221` + `CommentDialog.h:20`:
//!   comment edit limit is `MAXFILECOMMENTLEN = 128` (`Opcodes.h:100`), and
//!   the rating list is 0..5 = NotRated / Fake / Poor / Fair / Good / Excellent.
//! - `Opcodes.h:342-343,408-411`: `FT_DESCRIPTION/TAG_DESCRIPTION = 0x0B`,
//!   `FT_FILECOMMENT/TAG_FILECOMMENT = 0xF6`, `FT_FILERATING/TAG_FILERATING = 0xF7`.
//! - `kademlia/io/DataIO.cpp:143-230,286-379` tag wire format: `[type:u8]
//!   [name_len:u16 LE][name bytes][value]`; string value is `[len:u16 LE][UTF-8]`;
//!   `TAGTYPE_UINT` (`0xFE`) is serialized as the smallest fitting concrete
//!   type (UINT8=0x09, UINT16=0x08, UINT32=0x03, UINT64=0x0B). `ReadTag`
//!   rejects any other type (including raw `0xFE`).
//!
//! # Boundaries / deliberate deviations (documented, not silent)
//!
//! - `CStringW::GetLength/Left` count UTF-16 code units; truncation here uses
//!   128 UTF-16 units but always stops on a UTF-8 character boundary, so a
//!   surrogate pair is never split. Rust's `to_lowercase` is Unicode-aware and
//!   replaces eMule's locale-dependent `CString::MakeLower`.
//! - Malformed UTF-8 on the wire is rejected (`InvalidUtf8`); eMule's
//!   `CUnicodeToUTF8` converter is lenient.
//! - eMule deletes unrecognized note tags; we keep them in
//!   `NotesPublishPayload::unknown_tags` for observability, but they never
//!   influence rating/comment calculation.
//! - The full stateful `CSearchList::DoSpamRating` learning loop (known hash /
//!   size / server / source maps) is not reproduced; the threshold, all hit
//!   weights and the note comment filter are, since those are the parts that
//!   belong to this module's wire/aggregation path.
//!
//! This file is intentionally self-contained (no `use crate::...`) so it can be
//! self-tested with `rustc --edition 2021 --test -D warnings comments.rs`.

use std::fmt;

// ---------------------------------------------------------------- constants --

/// `MAXFILECOMMENTLEN` (`Opcodes.h:100`) and the comment edit limit in
/// `CommentDialog.cpp:140`.
pub const MAX_FILE_COMMENT_LEN: usize = 128;
/// `SEARCH_SPAM_THRESHOLD` (`Opcodes.h:129`).
pub const SEARCH_SPAM_THRESHOLD: u32 = 60;
/// `255 / 5` from `SearchFile.cpp:213` — LOBYTE scale -> 0..5 rating.
pub const RATING_SCALE: u8 = 255 / 5;
/// `KADEMLIAREPUBLISHTIMEN` (`Opcodes.h:78`) = 24 h in seconds.
pub const NOTES_REPUBLISH_INTERVAL_SECS: i64 = 24 * 60 * 60;

/// `KADEMLIA2_PUBLISH_NOTES_REQ` (`Opcodes.h:601`).
pub const KADEMLIA2_PUBLISH_NOTES_REQ: u8 = 0x45;
/// `KADEMLIA_PUBLISH_NOTES_REQ_DEPRECATED` (`Opcodes.h:598`).
pub const KADEMLIA_PUBLISH_NOTES_REQ_DEPRECATED: u8 = 0x42;
/// `KADEMLIA_PUBLISH_NOTES_RES_DEPRECATED` (`Opcodes.h:605`).
pub const KADEMLIA_PUBLISH_NOTES_RES_DEPRECATED: u8 = 0x4A;

pub const FT_FILENAME: u8 = 0x01;
pub const FT_FILESIZE: u8 = 0x02;
pub const FT_DESCRIPTION: u8 = 0x0B;
pub const FT_FILECOMMENT: u8 = 0xF6;
pub const FT_FILERATING: u8 = 0xF7;
pub const TAG_SOURCEPORT: u8 = 0xFD;
pub const TAG_SOURCEIP: u8 = 0xFE;

pub const TAGTYPE_HASH: u8 = 0x01;
pub const TAGTYPE_STRING: u8 = 0x02;
pub const TAGTYPE_UINT32: u8 = 0x03;
pub const TAGTYPE_UINT16: u8 = 0x08;
pub const TAGTYPE_UINT8: u8 = 0x09;
pub const TAGTYPE_BSOB: u8 = 0x0A;
pub const TAGTYPE_UINT64: u8 = 0x0B;
pub const TAGTYPE_UINT: u8 = 0xFE;

// Spam hit weights from `SearchList.cpp:803-823`.
pub const SPAM_FILEHASH_HIT: u32 = 100;
pub const SPAM_FULLNAME_HIT: u32 = 80;
pub const SPAM_SMALLFULLNAME_HIT: u32 = 50;
pub const SPAM_SIMILARNAME_HIT: u32 = 60;
pub const SPAM_SMALLSIMILARNAME_HIT: u32 = 40;
pub const SPAM_SIMILARNAME_NEARHIT: u32 = 50;
pub const SPAM_SIMILARNAME_FARHIT: u32 = 40;
pub const SPAM_SIMILARSIZE_HIT: u32 = 10;
pub const SPAM_UDPSERVERRES_HIT: u32 = 21;
pub const SPAM_UDPSERVERRES_NEARHIT: u32 = 15;
pub const SPAM_UDPSERVERRES_FARHIT: u32 = 10;
pub const SPAM_ONLYUDPSPAMSERVERS_HIT: u32 = 30;
pub const SPAM_SOURCE_HIT: u32 = 39;
pub const SPAM_HEURISTIC_BASEHIT: u32 = 39;
pub const SPAM_HEURISTIC_MAXHIT: u32 = 60;

// ------------------------------------------------------------------- error --

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentsError {
    /// Payload did not match the pinned eMule layout.
    Malformed(String),
    /// Needed `need` bytes at some position, only `have` remained.
    Truncated { need: usize, have: usize },
    /// Rating outside eMule's 0..5 list (`CommentDialog.cpp:216-221`).
    InvalidRating(u8),
    /// Comment longer than `MAXFILECOMMENTLEN` UTF-16 units (strict path).
    CommentTooLong { len: usize, max: usize },
    /// Wire string was not valid UTF-8.
    InvalidUtf8,
    /// A Kad tag type `CDataIO::ReadTag` does not understand.
    UnsupportedTagType(u8),
}

impl fmt::Display for CommentsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommentsError::Malformed(msg) => write!(f, "malformed comments/notes payload: {msg}"),
            CommentsError::Truncated { need, have } => {
                write!(f, "truncated payload: need {need} B, have {have} B")
            }
            CommentsError::InvalidRating(v) => write!(f, "invalid eMule rating {v} (expected 0..=5)"),
            CommentsError::CommentTooLong { len, max } => {
                write!(f, "comment has {len} UTF-16 units, limit is {max}")
            }
            CommentsError::InvalidUtf8 => write!(f, "invalid UTF-8 in comments/notes payload"),
            CommentsError::UnsupportedTagType(t) => write!(f, "unsupported Kad tag type 0x{t:02X}"),
        }
    }
}

impl std::error::Error for CommentsError {}

pub type Result<T> = std::result::Result<T, CommentsError>;

fn malformed(msg: impl Into<String>) -> CommentsError {
    CommentsError::Malformed(msg.into())
}

// ------------------------------------------------------------------ rating --

/// eMule's 0..5 rating (`CommentDialog.cpp:216-221`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileRating(u8);

impl FileRating {
    pub const NONE: Self = FileRating(0); // IDS_CMT_NOTRATED
    pub const FAKE: Self = FileRating(1);
    pub const POOR: Self = FileRating(2);
    pub const FAIR: Self = FileRating(3);
    pub const GOOD: Self = FileRating(4);
    pub const EXCELLENT: Self = FileRating(5);

    pub fn new(value: u8) -> Result<Self> {
        if value <= 5 {
            Ok(Self(value))
        } else {
            Err(CommentsError::InvalidRating(value))
        }
    }

    pub fn get(self) -> u8 {
        self.0
    }

    /// `rating != 0` is the gate used in `UpdateFileRatingCommentAvail` and
    /// `PublishNotes`/`STORENOTES`.
    pub fn is_none(self) -> bool {
        self.0 == 0
    }

    pub fn label(self) -> &'static str {
        match self.0 {
            0 => "NotRated",
            1 => "Fake",
            2 => "Poor",
            3 => "Fair",
            4 => "Good",
            _ => "Excellent",
        }
    }
}

impl Default for FileRating {
    fn default() -> Self {
        Self::NONE
    }
}

/// `SearchFile.cpp:205-213`: HIBYTE = rating percentage, LOBYTE = average on
/// the 0..255 scale. Pack them into the `uint16` `FT_FILERATING` tag.
pub fn pack_rating(rating: FileRating, percent: u8) -> u16 {
    let average = rating.0.wrapping_mul(RATING_SCALE) as u16 & 0x00FF;
    ((percent as u16) << 8) | average
}

/// `SearchFile.cpp:308-310` `StoreToFile`: locally only the average byte is
/// written (`(rating * 51) & 0xFF`), the percent byte stays 0.
pub fn pack_rating_local(rating: FileRating) -> u16 {
    pack_rating(rating, 0)
}

/// Unpack a received `FT_FILERATING` `uint16` into `(percent, rating)`.
/// `LOBYTE / 51` maps 0..255 onto 0..5 exactly (`SearchFile.cpp:213`).
pub fn unpack_rating(packed: u16) -> (u8, FileRating) {
    let percent = (packed >> 8) as u8; // HIBYTE
    let average = (packed & 0x00FF) as u8; // LOBYTE
    let value = average / RATING_SCALE;
    (percent, FileRating(value.min(5)))
}

// ----------------------------------------------------------------- comment --

fn utf16_units(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// Truncate to at most `max_units` UTF-16 code units, never splitting a
/// surrogate pair / UTF-8 character (mirrors `CStringW::Left(128)` safely).
fn truncate_utf16(text: &str, max_units: usize) -> &str {
    let mut units = 0usize;
    let mut end = 0usize;
    for ch in text.chars() {
        let width = ch.len_utf16();
        if units + width > max_units {
            break;
        }
        units += width;
        end += ch.len_utf8();
    }
    &text[..end]
}

/// A file comment: UTF-8 text limited to `MAXFILECOMMENTLEN`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comment(String);

impl Comment {
    /// Truncating constructor, matching `CommentDialog.cpp:140` and the
    /// `Search.cpp:1014-1018` receive-side truncation.
    pub fn new(text: &str) -> Self {
        Self(truncate_utf16(text, MAX_FILE_COMMENT_LEN).to_owned())
    }

    /// Strict constructor for trusted/local input: reports oversize instead of
    /// silently truncating.
    pub fn checked(text: &str) -> Result<Self> {
        let len = utf16_units(text);
        if len > MAX_FILE_COMMENT_LEN {
            Err(CommentsError::CommentTooLong {
                len,
                max: MAX_FILE_COMMENT_LEN,
            })
        } else {
            Ok(Self(text.to_owned()))
        }
    }

    /// Decode a Kad `TAGTYPE_STRING` value; validates UTF-8 before truncating.
    pub fn from_tag_bytes(bytes: &[u8]) -> Result<Self> {
        let text = std::str::from_utf8(bytes).map_err(|_| CommentsError::InvalidUtf8)?;
        Ok(Self::new(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for Comment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

// ------------------------------------------------------------- Kad tag wire --

/// Value of a generic Kad tag as understood by `CDataIO::ReadTag/WriteTag`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KadTagValue {
    Str(String),
    /// `TAGTYPE_UINT8/16/32/64` all normalize to this value.
    UInt(u64),
    Hash([u8; 16]),
    Blob(Vec<u8>),
}

/// A Kad tag with a (usually single-byte) name. `name_id` returns the byte
/// name used by the eMule file/notes tag namespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KadTag {
    pub name: Vec<u8>,
    pub value: KadTagValue,
}

impl KadTag {
    pub fn str_tag(name: u8, value: &str) -> Self {
        Self {
            name: vec![name],
            value: KadTagValue::Str(value.to_owned()),
        }
    }

    /// Type is resolved at encode time like `CDataIO::WriteTag` does for a
    /// `TAGTYPE_UINT`: smallest of UINT8/UINT16/UINT32/UINT64 that fits.
    pub fn uint_tag(name: u8, value: u64) -> Self {
        Self {
            name: vec![name],
            value: KadTagValue::UInt(value),
        }
    }

    pub fn name_id(&self) -> Option<u8> {
        if self.name.len() == 1 {
            Some(self.name[0])
        } else {
            None
        }
    }

    fn type_byte(&self) -> u8 {
        match &self.value {
            KadTagValue::Str(_) => TAGTYPE_STRING,
            KadTagValue::UInt(v) => {
                if *v <= 0xFF {
                    TAGTYPE_UINT8
                } else if *v <= 0xFFFF {
                    TAGTYPE_UINT16
                } else if *v <= 0xFFFF_FFFF {
                    TAGTYPE_UINT32
                } else {
                    TAGTYPE_UINT64
                }
            }
            KadTagValue::Hash(_) => TAGTYPE_HASH,
            KadTagValue::Blob(_) => TAGTYPE_BSOB,
        }
    }

    /// `[type:u8][name_len:u16 LE][name][value]`.
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<()> {
        out.push(self.type_byte());
        let name_len = u16::try_from(self.name.len())
            .map_err(|_| malformed("Kad tag name longer than u16"))?;
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&self.name);
        match &self.value {
            KadTagValue::Str(s) => {
                let bytes = s.as_bytes();
                let len = u16::try_from(bytes.len())
                    .map_err(|_| malformed("Kad string tag longer than u16"))?;
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(bytes);
            }
            KadTagValue::UInt(v) => match self.type_byte() {
                TAGTYPE_UINT8 => out.push(*v as u8),
                TAGTYPE_UINT16 => out.extend_from_slice(&(*v as u16).to_le_bytes()),
                TAGTYPE_UINT32 => out.extend_from_slice(&(*v as u32).to_le_bytes()),
                TAGTYPE_UINT64 => out.extend_from_slice(&v.to_le_bytes()),
                _ => return Err(malformed("invalid uint tag type")),
            },
            KadTagValue::Hash(h) => out.extend_from_slice(h),
            KadTagValue::Blob(b) => {
                let len = u8::try_from(b.len())
                    .map_err(|_| malformed("Kad BSOB longer than u8"))?;
                out.push(len);
                out.extend_from_slice(b);
            }
        }
        Ok(())
    }

    /// Standalone decode of exactly one tag (no trailing bytes allowed).
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        let tag = Self::read_from(&mut reader)?;
        if reader.remaining() != 0 {
            return Err(malformed("trailing bytes after Kad tag"));
        }
        Ok(tag)
    }

    fn read_from(reader: &mut Reader<'_>) -> Result<Self> {
        let tag_type = reader.u8()?;
        let name_len = reader.u16()? as usize;
        let name = reader.take(name_len)?.to_vec();
        let value = match tag_type {
            TAGTYPE_STRING => {
                let len = reader.u16()? as usize;
                let bytes = reader.take(len)?;
                KadTagValue::Str(
                    std::str::from_utf8(bytes)
                        .map_err(|_| CommentsError::InvalidUtf8)?
                        .to_owned(),
                )
            }
            TAGTYPE_UINT8 => KadTagValue::UInt(reader.u8()? as u64),
            TAGTYPE_UINT16 => KadTagValue::UInt(reader.u16()? as u64),
            TAGTYPE_UINT32 => KadTagValue::UInt(reader.u32()? as u64),
            TAGTYPE_UINT64 => KadTagValue::UInt(reader.u64()?),
            TAGTYPE_HASH => {
                let mut hash = [0u8; 16];
                hash.copy_from_slice(reader.take(16)?);
                KadTagValue::Hash(hash)
            }
            TAGTYPE_BSOB => {
                let len = reader.u8()? as usize;
                KadTagValue::Blob(reader.take(len)?.to_vec())
            }
            // `CDataIO::ReadTag` throws CNotSupportedException for these,
            // including a raw TAGTYPE_UINT (0xFE) that WriteTag never emits.
            other => return Err(CommentsError::UnsupportedTagType(other)),
        };
        Ok(Self { name, value })
    }
}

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
            return Err(CommentsError::Truncated {
                need: n,
                have: self.remaining(),
            });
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
}

// --------------------------------------------------------------- KAD notes --

/// The tag subset of one KAD note (`Search.cpp:764-814` / `Search.cpp:984-1025`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KadNote {
    /// `TAG_FILENAME` (`0x01`), first one wins.
    pub file_name: String,
    /// `TAG_FILERATING` (`0xF7`), first one wins; out-of-range values clamp.
    pub rating: Option<FileRating>,
    /// `TAG_DESCRIPTION` (`0x0B`), truncated to 128 UTF-16 units.
    pub description: Option<Comment>,
    /// `TAG_FILESIZE` (`0x02`), first nonzero one wins.
    pub file_size: u64,
    /// `TAG_SOURCEIP` (`0xFE`) from the search-result note path.
    pub source_ip: Option<u32>,
    /// `TAG_SOURCEPORT` (`0xFD`) from the search-result note path.
    pub source_tcp_port: Option<u16>,
}

/// Payload published via `KADEMLIA2_PUBLISH_NOTES_REQ` (`Search.cpp:774-791`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotesPublish {
    pub file_name: String,
    /// Omitted from the wire when `is_none()`.
    pub rating: FileRating,
    /// Omitted from the wire when empty.
    pub comment: Comment,
    /// Only written when `include_file_size` is true (Kad >= 2.47a).
    pub file_size: u64,
}

/// Decoded publish payload: 16-byte target + 16-byte source + tag list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotesPublishPayload {
    pub target: [u8; 16],
    pub source: [u8; 16],
    pub notes: NotesPublish,
    pub source_ip: Option<u32>,
    pub source_tcp_port: Option<u16>,
    /// Unrecognized tags are retained for inspection but never change the
    /// rating/comment (eMule drops them in `Search.cpp:1023-1024`).
    pub unknown_tags: Vec<KadTag>,
}

/// Encode the `STORENOTES` payload in the exact eMule tag order documented at
/// the top of this module: FILENAME, FILERATING?, DESCRIPTION?, FILESIZE?.
pub fn encode_notes_publish_payload(
    target: [u8; 16],
    source: [u8; 16],
    notes: &NotesPublish,
    include_file_size: bool,
) -> Result<Vec<u8>> {
    let mut tags = Vec::with_capacity(4);
    tags.push(KadTag::str_tag(FT_FILENAME, &notes.file_name));
    if !notes.rating.is_none() {
        tags.push(KadTag::uint_tag(FT_FILERATING, notes.rating.get() as u64));
    }
    if !notes.comment.is_empty() {
        tags.push(KadTag::str_tag(FT_DESCRIPTION, notes.comment.as_str()));
    }
    if include_file_size {
        tags.push(KadTag::uint_tag(FT_FILESIZE, notes.file_size));
    }

    let mut out = Vec::with_capacity(32 + 1 + tags.len() * 8);
    out.extend_from_slice(&target);
    out.extend_from_slice(&source);
    out.push(u8::try_from(tags.len()).map_err(|_| malformed("too many notes tags"))?);
    for tag in &tags {
        tag.encode(&mut out)?;
    }
    Ok(out)
}

/// Decode a `KADEMLIA2_PUBLISH_NOTES_REQ` body (after the opcode byte).
pub fn decode_notes_publish_payload(bytes: &[u8]) -> Result<NotesPublishPayload> {
    let mut reader = Reader::new(bytes);
    let mut target = [0u8; 16];
    target.copy_from_slice(reader.take(16)?);
    let mut source = [0u8; 16];
    source.copy_from_slice(reader.take(16)?);
    let count = reader.u8()?;

    let mut result = NotesPublishPayload {
        target,
        source,
        ..Default::default()
    };
    for _ in 0..count {
        let tag = KadTag::read_from(&mut reader)?;
        let id = tag.name_id();
        match id {
            Some(FT_FILENAME) => {
                if let KadTagValue::Str(name) = &tag.value {
                    if result.notes.file_name.is_empty() {
                        result.notes.file_name = name.clone();
                    }
                } else {
                    return Err(malformed("TAG_FILENAME is not a string"));
                }
            }
            Some(FT_FILESIZE) => {
                if let KadTagValue::UInt(size) = tag.value {
                    if result.notes.file_size == 0 {
                        result.notes.file_size = size;
                    }
                } else {
                    return Err(malformed("TAG_FILESIZE is not an integer"));
                }
            }
            Some(FT_FILERATING) => {
                if let KadTagValue::UInt(rating) = tag.value {
                    if result.notes.rating.is_none() {
                        result.notes.rating = FileRating(rating.min(5) as u8);
                    }
                } else {
                    return Err(malformed("TAG_FILERATING is not an integer"));
                }
            }
            Some(FT_DESCRIPTION) => {
                if let KadTagValue::Str(text) = &tag.value {
                    if result.notes.comment.is_empty() {
                        result.notes.comment = Comment::new(text);
                    }
                } else {
                    return Err(malformed("TAG_DESCRIPTION is not a string"));
                }
            }
            Some(TAG_SOURCEIP) => {
                if let KadTagValue::UInt(ip) = tag.value {
                    if result.source_ip.is_none() {
                        result.source_ip = Some(ip as u32);
                    }
                }
            }
            Some(TAG_SOURCEPORT) => {
                if let KadTagValue::UInt(port) = tag.value {
                    if result.source_tcp_port.is_none() {
                        result.source_tcp_port = Some(port as u16);
                    }
                }
            }
            _ => result.unknown_tags.push(tag),
        }
    }
    Ok(result)
}

/// Decode a full `TAG_DESCRIPTION` (0x0B) / `FT_FILECOMMENT` (0xF6) Kad tag
/// (the inverse of `encode_comment_tag`).
pub fn decode_comment_tag(bytes: &[u8]) -> Result<Comment> {
    let tag = KadTag::decode(bytes)?;
    match tag.name_id() {
        Some(FT_DESCRIPTION) | Some(FT_FILECOMMENT) => match tag.value {
            KadTagValue::Str(text) => Ok(Comment::new(&text)),
            _ => Err(malformed("comment tag is not a string")),
        },
        _ => Err(malformed("not a comment tag")),
    }
}

/// Encode a comment as a `TAG_DESCRIPTION` (0x0B) Kad string tag.
pub fn encode_comment_tag(comment: &Comment) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    KadTag::str_tag(FT_DESCRIPTION, comment.as_str()).encode(&mut out)?;
    Ok(out)
}

// ------------------------------------------------------------- spam filter --

/// `CSearchFile::IsConsideredSpam` (`SearchFile.cpp:394-397`).
pub fn is_considered_spam(spam_rating: u32) -> bool {
    spam_rating >= SEARCH_SPAM_THRESHOLD
}

/// One token of `thePrefs.GetCommentFilter()` (`Search.cpp:993-1007`): tokens
/// are pipe-separated and already lower-case in eMule; both sides are folded
/// here. Empty tokens are ignored, matching the `!strFilter.IsEmpty()` guard.
pub fn comment_filtered(text: &str, filter: &str) -> bool {
    if filter.is_empty() {
        return false;
    }
    let folded = text.to_lowercase();
    filter.split('|').any(|token| {
        !token.is_empty() && folded.contains(&token.to_lowercase())
    })
}

/// `Search.cpp:981-1031`: a filter hit on either the file name or the
/// description discards the whole note.
pub fn filter_note(note: &KadNote, filter: &str) -> Option<KadNote> {
    let mut kept = note.clone();
    let name_hit = comment_filtered(&note.file_name, filter);
    let desc_hit = note
        .description
        .as_ref()
        .is_some_and(|d| comment_filtered(d.as_str(), filter));
    if name_hit || desc_hit {
        return None;
    }
    if let Some(desc) = kept.description.take() {
        kept.description = Some(Comment::new(desc.as_str()));
    }
    Some(kept)
}

// ------------------------------------------------------------- aggregation --

/// Result of `UpdateFileRatingCommentAvail`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AggregatedRating {
    /// Any note carried a non-empty `TAG_DESCRIPTION`.
    pub has_comment: bool,
    /// `ROUND(sum / rated_count)` over nonzero ratings.
    pub user_rating: FileRating,
    /// Number of notes with a nonzero rating.
    pub rated_count: usize,
}

fn aggregate_inner(notes: &[KadNote]) -> (bool, usize, u64) {
    let mut has_comment = false;
    let mut rated_count = 0usize;
    let mut sum = 0u64;
    for note in notes {
        if !has_comment {
            has_comment = note
                .description
                .as_ref()
                .is_some_and(|d| !d.is_empty());
        }
        if let Some(rating) = note.rating {
            if !rating.is_none() {
                rated_count += 1;
                sum += rating.get() as u64;
            }
        }
    }
    (has_comment, rated_count, sum)
}

/// `CKnownFile::UpdateFileRatingCommentAvail` (`KnownFile.cpp:171-198`):
/// no KAD ratings means the rating becomes 0.
pub fn aggregate_notes(notes: &[KadNote]) -> AggregatedRating {
    let (has_comment, rated_count, sum) = aggregate_inner(notes);
    let rating = if rated_count > 0 {
        rounded_average(sum, rated_count)
    } else {
        FileRating::NONE
    };
    AggregatedRating {
        has_comment,
        user_rating: rating,
        rated_count,
    }
}

/// `CSearchFile::UpdateFileRatingCommentAvail` (`SearchFile.cpp:319-346`):
/// a search result may already have a server rating; keep it when no KAD
/// rating was found.
pub fn aggregate_notes_search(notes: &[KadNote], previous: FileRating) -> AggregatedRating {
    let (has_comment, rated_count, sum) = aggregate_inner(notes);
    let rating = if rated_count > 0 {
        rounded_average(sum, rated_count)
    } else {
        previous
    };
    AggregatedRating {
        has_comment,
        user_rating: rating,
        rated_count,
    }
}

fn rounded_average(sum: u64, count: usize) -> FileRating {
    let average = sum as f32 / count as f32;
    let rounded = (average + 0.5f32).floor() as u8;
    FileRating(rounded.min(5))
}

// ------------------------------------------------------------ local review --

/// The user's own comment/rating for a shared file, mirroring
/// `CKnownFile::SetFileComment/SetFileRating` change detection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalFileReview {
    comment: Comment,
    rating: FileRating,
}

impl LocalFileReview {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn comment(&self) -> &Comment {
        &self.comment
    }

    pub fn rating(&self) -> FileRating {
        self.rating
    }

    /// Returns `true` when the value changed (i.e. eMule would reset the
    /// publish timer, write the ini and mark upload clients dirty).
    pub fn set_comment(&mut self, text: &str) -> bool {
        let next = Comment::new(text);
        if next == self.comment {
            return false;
        }
        self.comment = next;
        true
    }

    pub fn set_rating(&mut self, rating: FileRating) -> bool {
        if rating == self.rating {
            return false;
        }
        self.rating = rating;
        true
    }

    /// `CKnownFile::PublishNotes` (`KnownFile.cpp:1620-1630`).
    pub fn should_publish(&self, now: i64, last_publish: i64) -> bool {
        now >= last_publish && (!self.comment.is_empty() || !self.rating.is_none())
    }
}

// -------------------------------------------------------------------- tests --

#[cfg(test)]
mod tests {
    use super::*;

    const HASH_A: [u8; 16] = [0x11; 16];
    const HASH_B: [u8; 16] = [0x22; 16];

    fn tag_names(payload: &[u8]) -> Vec<u8> {
        assert!(payload.len() >= 33);
        let mut reader = Reader::new(&payload[32..]);
        let count = reader.u8().unwrap();
        (0..count)
            .map(|_| KadTag::read_from(&mut reader).unwrap().name_id().unwrap())
            .collect()
    }

    #[test]
    fn rating_pack_unpack_hibyte_percent_lobyte_average() {
        let packed = pack_rating(FileRating::GOOD, 42);
        assert_eq!(packed.to_be_bytes(), [42, 204]); // HIBYTE=percent, LOBYTE=avg(4*51)
        let (percent, rating) = unpack_rating(packed);
        assert_eq!(percent, 42);
        assert_eq!(rating, FileRating::GOOD);

        // StoreToFile form: LOBYTE = rating * 51, HIBYTE = 0.
        assert_eq!(pack_rating_local(FileRating::EXCELLENT), 0x00FF);
        assert_eq!(pack_rating_local(FileRating::GOOD), 0x00CC);
        assert_eq!(unpack_rating(pack_rating_local(FileRating::POOR)).1, FileRating::POOR);
        assert_eq!(unpack_rating(pack_rating_local(FileRating::POOR)).0, 0);
    }

    #[test]
    fn rating_zero_to_five_boundaries() {
        let cases: [(u8, u8); 11] = [
            (0, 0),
            (50, 0),
            (51, 1),
            (101, 1),
            (102, 2),
            (152, 2),
            (153, 3),
            (203, 3),
            (204, 4),
            (254, 4),
            (255, 5),
        ];
        for (average, expected) in cases {
            let (percent, rating) = unpack_rating(average as u16);
            assert_eq!(percent, 0);
            assert_eq!(rating.get(), expected, "average {average}");
        }
        assert!(FileRating::new(6).is_err());
        assert!(FileRating::new(0).is_ok());
        assert_eq!(FileRating::new(5).unwrap().label(), "Excellent");
        assert_eq!(RATING_SCALE, 51);
    }

    #[test]
    fn spam_threshold_and_comment_filter() {
        assert!(!is_considered_spam(59));
        assert!(is_considered_spam(60));
        assert!(is_considered_spam(61));
        assert!(is_considered_spam(100));
        assert_eq!(SEARCH_SPAM_THRESHOLD, 60);

        assert!(comment_filtered("Cheap Viagra pills", "viagra|cialis"));
        assert!(comment_filtered("BEST OFFER here", "best|offer"));
        assert!(!comment_filtered("a clean filename.avi", "viagra|cialis"));
        assert!(!comment_filtered("anything", ""));
        assert!(!comment_filtered("anything", "||"));

        let note = KadNote {
            file_name: "spam-movie.avi".to_owned(),
            description: Some(Comment::new("Buy now")),
            ..Default::default()
        };
        assert!(filter_note(&note, "buy now").is_none());
        assert!(filter_note(&note, "buy|now").is_none());
        assert!(filter_note(&note, "spam-movie").is_none()); // filename is filtered too
        assert!(filter_note(&note, "clean").is_some());
    }

    #[test]
    fn comment_utf8_and_truncation() {
        let c = Comment::new("一路顺风 🚀");
        assert_eq!(c.as_str(), "一路顺风 🚀");
        assert_eq!(decode_comment_tag(encode_comment_tag(&c).unwrap().as_slice()).unwrap(), c);

        let exact = "a".repeat(MAX_FILE_COMMENT_LEN);
        assert_eq!(Comment::new(&exact).as_str().len(), 128);
        assert_eq!(Comment::checked(&exact).unwrap().as_str().len(), 128);

        let long = "a".repeat(MAX_FILE_COMMENT_LEN + 1);
        assert_eq!(Comment::new(&long).as_str().len(), 128);
        assert!(Comment::checked(&long).is_err());

        // One rocket is 2 UTF-16 units: 64 fit, the 65th is dropped whole.
        let rockets = "🚀".repeat(65);
        let truncated = Comment::new(&rockets);
        assert_eq!(truncated.as_str().chars().count(), 64);
        assert_eq!(utf16_units(truncated.as_str()), 128);
        assert!(Comment::new("").is_empty());
    }

    #[test]
    fn notes_payload_roundtrip_and_tag_order() {
        let notes = NotesPublish {
            file_name: "movie.avi".to_owned(),
            rating: FileRating::GOOD,
            comment: Comment::new("great quality"),
            file_size: 1_234_567,
        };
        let bytes = encode_notes_publish_payload(HASH_A, HASH_B, &notes, true).unwrap();
        assert_eq!(&bytes[0..16], &HASH_A);
        assert_eq!(&bytes[16..32], &HASH_B);
        assert_eq!(bytes[32], 4);
        // First tag: [STRING][name_len=1][FT_FILENAME][str_len=9]["movie.avi"].
        assert_eq!(bytes[33], TAGTYPE_STRING);
        assert_eq!(&bytes[34..36], &1u16.to_le_bytes());
        assert_eq!(bytes[36], FT_FILENAME);
        assert_eq!(&bytes[37..39], &9u16.to_le_bytes());
        assert_eq!(&bytes[39..48], b"movie.avi");
        assert_eq!(
            tag_names(&bytes),
            vec![FT_FILENAME, FT_FILERATING, FT_DESCRIPTION, FT_FILESIZE]
        );

        let decoded = decode_notes_publish_payload(&bytes).unwrap();
        assert_eq!(decoded.target, HASH_A);
        assert_eq!(decoded.source, HASH_B);
        assert_eq!(decoded.notes.file_name, "movie.avi");
        assert_eq!(decoded.notes.rating, FileRating::GOOD);
        assert_eq!(decoded.notes.comment.as_str(), "great quality");
        assert_eq!(decoded.notes.file_size, 1_234_567);
        assert!(decoded.unknown_tags.is_empty());
        assert_eq!(
            encode_notes_publish_payload(decoded.target, decoded.source, &decoded.notes, true)
                .unwrap(),
            bytes
        );
    }

    #[test]
    fn notes_payload_omits_empty_tags() {
        let notes = NotesPublish {
            file_name: "x".to_owned(),
            ..Default::default()
        };
        let bytes = encode_notes_publish_payload(HASH_A, HASH_B, &notes, false).unwrap();
        assert_eq!(bytes[32], 1);
        assert_eq!(tag_names(&bytes), vec![FT_FILENAME]);
        let decoded = decode_notes_publish_payload(&bytes).unwrap();
        assert!(decoded.notes.rating.is_none());
        assert!(decoded.notes.comment.is_empty());
        assert_eq!(decoded.notes.file_size, 0);
    }

    #[test]
    fn notes_payload_unknown_tag_is_inert_and_bad_type_rejected() {
        let mut bytes = encode_notes_publish_payload(
            HASH_A,
            HASH_B,
            &NotesPublish {
                file_name: "f.bin".to_owned(),
                rating: FileRating::FAIR,
                comment: Comment::new("ok"),
                file_size: 99,
            },
            true,
        )
        .unwrap();
        KadTag::uint_tag(0x42, 7).encode(&mut bytes).unwrap();
        bytes[32] += 1;

        let decoded = decode_notes_publish_payload(&bytes).unwrap();
        assert_eq!(decoded.unknown_tags.len(), 1);
        assert_eq!(decoded.unknown_tags[0].name_id(), Some(0x42));
        assert_eq!(decoded.unknown_tags[0].value, KadTagValue::UInt(7));
        assert_eq!(decoded.notes.rating, FileRating::FAIR);
        assert_eq!(decoded.notes.comment.as_str(), "ok");
        assert_eq!(decoded.notes.file_size, 99);

        // CDataIO::ReadTag rejects TAGTYPE_UINT (0xFE) and unknown types.
        let mut bad = Vec::new();
        bad.extend_from_slice(&HASH_A);
        bad.extend_from_slice(&HASH_B);
        bad.push(1);
        bad.push(TAGTYPE_UINT);
        bad.extend_from_slice(&1u16.to_le_bytes());
        bad.push(0x42);
        bad.extend_from_slice(&7u64.to_le_bytes());
        assert_eq!(
            decode_notes_publish_payload(&bad),
            Err(CommentsError::UnsupportedTagType(TAGTYPE_UINT))
        );
    }

    #[test]
    fn notes_payload_truncates_remote_description() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&HASH_A);
        bytes.extend_from_slice(&HASH_B);
        bytes.push(1);
        KadTag::str_tag(FT_DESCRIPTION, &"x".repeat(200))
            .encode(&mut bytes)
            .unwrap();
        let decoded = decode_notes_publish_payload(&bytes).unwrap();
        assert_eq!(decoded.notes.comment.as_str().len(), MAX_FILE_COMMENT_LEN);
    }

    #[test]
    fn notes_payload_reads_source_ip_port_and_consumes_malformed_utf8() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&HASH_A);
        bytes.extend_from_slice(&HASH_B);
        bytes.push(2);
        KadTag::uint_tag(TAG_SOURCEIP, 0x0102_0304)
            .encode(&mut bytes)
            .unwrap();
        KadTag::uint_tag(TAG_SOURCEPORT, 4662)
            .encode(&mut bytes)
            .unwrap();
        let decoded = decode_notes_publish_payload(&bytes).unwrap();
        assert_eq!(decoded.source_ip, Some(0x0102_0304));
        assert_eq!(decoded.source_tcp_port, Some(4662));

        // Invalid UTF-8 in a TAG_DESCRIPTION is rejected by from_tag_bytes.
        assert_eq!(
            KadTag::decode(&[TAGTYPE_STRING, 1, 0, FT_DESCRIPTION, 1, 0, 0xFF]),
            Err(CommentsError::InvalidUtf8)
        );
    }

    #[test]
    fn malformed_payloads_return_errors() {
        assert!(decode_notes_publish_payload(&[]).is_err());
        assert!(decode_notes_publish_payload(&[0u8; 31]).is_err());
        let mut bad = Vec::new();
        bad.extend_from_slice(&HASH_A);
        bad.extend_from_slice(&HASH_B);
        bad.push(1);
        bad.push(TAGTYPE_STRING);
        bad.extend_from_slice(&1u16.to_le_bytes());
        bad.push(FT_DESCRIPTION);
        bad.extend_from_slice(&100u16.to_le_bytes()); // claims 100 bytes
        assert_eq!(
            decode_notes_publish_payload(&bad),
            Err(CommentsError::Truncated { need: 100, have: 0 })
        );
    }

    #[test]
    fn aggregate_rating_comment_avail_knownfile_and_searchfile() {
        let notes = vec![
            KadNote {
                description: Some(Comment::new("nice")),
                rating: Some(FileRating::GOOD),
                ..Default::default()
            },
            KadNote {
                rating: Some(FileRating::EXCELLENT),
                ..Default::default()
            },
            KadNote {
                rating: Some(FileRating::NONE), // not counted
                ..Default::default()
            },
        ];
        let agg = aggregate_notes(&notes);
        assert!(agg.has_comment);
        assert_eq!(agg.rated_count, 2);
        assert_eq!(agg.user_rating, FileRating::EXCELLENT); // ROUND(4.5) = 5

        let empty: [KadNote; 0] = [];
        assert_eq!(aggregate_notes(&empty).user_rating, FileRating::NONE);
        assert!(!aggregate_notes(&empty).has_comment);
        assert_eq!(
            aggregate_notes_search(&empty, FileRating::GOOD).user_rating,
            FileRating::GOOD
        );
    }

    #[test]
    fn local_review_change_detection_and_publish_gate() {
        let mut review = LocalFileReview::new();
        assert!(review.set_comment("hello"));
        assert!(!review.set_comment("hello"));
        assert!(review.set_rating(FileRating::GOOD));
        assert!(!review.set_rating(FileRating::GOOD));
        assert_eq!(review.comment().as_str(), "hello");
        assert_eq!(review.rating(), FileRating::GOOD);

        assert!(review.should_publish(1000, 0));
        assert!(!review.should_publish(999, 1000));
        let next = 1000 + NOTES_REPUBLISH_INTERVAL_SECS; // caller sets next publish time
        assert!(!review.should_publish(next - 1, next));
        assert!(review.should_publish(next, next));

        let empty = LocalFileReview::new();
        assert!(!empty.should_publish(1000, 0));
    }
}
