//! P1-05 — KAD keyword publish/search expression tree and KAD-notes integration
//! (1:1 with eMule 0.60d, std-only, self-contained).
//!
//! # Source basis (read-only baseline `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! - `kademlia/kademlia/SearchManager.cpp:116-175` `PrepareFindKeywords` —
//!   keyword search creation: `GetWords`, target = MD4 hash of the FIRST word,
//!   `SetSearchTermData` carries the serialized expression tree, search type
//!   `KEYWORD`; `:245-272` `GetWords` — the word splitter; `:274-365`
//!   `JumpStart` — keyword search lifetime/stop thresholds; `:454-466`
//!   `ProcessResult` — dispatch of incoming tag lists to the search object.
//! - `kademlia/kademlia/Search.cpp:165-201` `Go` — initial `SendFindValue` to
//!   ALPHA_QUERY closest contacts; `:319-471` `ProcessResponse` — routing
//!   response filtering (max contacts requested, unique IPs, <=2 per /24);
//!   `:473-577` `StorePacket` KEYWORD — builds the `KADEMLIA2_SEARCH_KEY_REQ`
//!   payload (UInt128 target + UInt16 start position where 0x8000 means
//!   "restrictive search" followed by the serialized expression tree);
//!   `:707-763` `StorePacket` STOREKEYWORD — builds `KADEMLIA2_PUBLISH_KEY_REQ`
//!   (UInt128 keyword hash + UInt16 file count + per file: UInt128 file hash +
//!   tag list), max 50 files/packet, 150 total; `:764-814` `StorePacket`
//!   STORENOTES — see notes tag order below; `:894-1070` `ProcessResult` /
//!   `ProcessResultNotes` — note tag ingestion, comment filter, truncation;
//!   `:1072-1236` `ProcessResultKeyword` — result filtering (filename+size,
//!   every search word present, optional expression tree); `:1238-1325`
//!   `SendFindValue` — `KADEMLIA2_REQ` layout (u8 contact count + UInt128
//!   target + UInt128 contacted client ID) and UDP key selection; `:1372-1476`
//!   `PreparePacketForTags` — exact keyword publish tag order.
//! - `kademlia/kademlia/Search.cpp` `STORENOTES` tag order (`:783-791`, must
//!   stay exactly this way): `TAG_FILENAME` (0x01, string, always),
//!   `TAG_FILERATING` (0xF7, uint, only if rating != 0), `TAG_DESCRIPTION`
//!   (0x0B, string, only if comment non-empty), `TAG_FILESIZE` (0x02, uint,
//!   only if Kad version >= 2.47a). Payload: UInt128 target + UInt128
//!   publisher KadID + tag list; opcode `KADEMLIA2_PUBLISH_NOTES_REQ` = 0x45.
//! - `kademlia/net/KademliaUDPListener.cpp:890-1057`
//!   `CreateSearchExpressionTree` — the expression-tree wire encoding and its
//!   depth limit of 24; `:855-886` `TokenizeOptQuotedSearchTerm` — quoted
//!   string tokenization; `:1060-1091` `Process_KADEMLIA2_SEARCH_KEY_REQ` —
//!   read target + start position (0x8000 restrictive flag) + tree;
//!   `:1147-1184` `Process_KADEMLIA2_SEARCH_RES` — read source ID, target ID,
//!   u16 answer count, per answer UInt128 file ID + tag list; `:1187-1283`
//!   `Process_KADEMLIA2_PUBLISH_KEY_REQ` — read keyword hash + count + per
//!   file (source ID + tag list), `SEARCHTOLERANCE` distance gate, publish
//!   response with node load; `:1409-1435` / `:1438-1461` publish response
//!   handlers (`KADEMLIA2_PUBLISH_RES` = 0x4B, optional ACK options byte).
//! - `kademlia/kademlia/Entry.cpp:235-328` `CKeyEntry::SearchTermsMatch` —
//!   evaluation semantics: `AND = L && R`, `OR = L || R`, **`NOT = L && !R`
//!   (binary, not unary)**, string terms = every token is a substring of the
//!   lowercased common filename, meta tag string = case-insensitive equality
//!   (FILEFORMAT = filename extension), numeric = comparison against tag ints.
//! - `kademlia/kademlia/Indexed.cpp:602-690` `SendValidKeywordResult` —
//!   response layout and 2-pass trusted-first result selection (trust >= 1.0
//!   first, then the rest), max 300 results, `UDP_KAD_MAXFRAGMENT` (1420)
//!   fragmentation, `startPosition` skip.
//! - `kademlia/io/DataIO.cpp:116-141,143-230,286-379` — wire string
//!   `[u16 LE len][UTF-8]` and tag `[u8 type][u16 LE name len][name][value]`;
//!   `TAGTYPE_UINT` is serialized as the smallest fitting concrete type
//!   (UINT8 0x09 / UINT16 0x08 / UINT32 0x03 / UINT64 0x0B).
//! - `kademlia/utils/KadUDPKey.h` — `CKadUDPKey::GetKeyValue(publicIP)` returns
//!   the key only when its stored IP matches our public IP, otherwise 0.
//!   `Search.cpp:558-572,745-755,794-803,1269-1278` select: Kad version >= 6
//!   uses the contact's UDP key plus a crypt-target client ID; version >= 2
//!   uses `CKadUDPKey()` (empty, asserted equal to the contact key); older
//!   nodes have no Kad2 packet support at all.
//! - `kademlia/kademlia/Kademlia.cpp:519-535` `KadGetKeywordHash` /
//!   `KadGetKeywordBytes` — MD4 over UTF-8 bytes of the keyword.
//!   This module keeps `KadId` as the raw 16 digest bytes, matching the
//!   repository's audited `kad::kad_keyword_hash` convention in
//!   `tests/spikes/s2/kad-mini/src/wire.rs` (inverse of eMule's
//!   `CUInt128::SetValueBE`/`ToByteArray` pair).
//! - `SearchFile.cpp:319-346` `UpdateFileRatingCommentAvail` — `has_comment`
//!   on any non-empty `TAG_DESCRIPTION`, average of nonzero `TAG_FILERATING`
//!   values with `ROUND(x) = floor(x + 0.5)`, keep previous rating if no Kad
//!   ratings; `:394-397` `IsConsideredSpam` uses `SEARCH_SPAM_THRESHOLD = 60`
//!   (`Opcodes.h:129`); `SearchList.cpp:829-870,803-823` documents the spam
//!   heuristic and its hit weights.
//! - `Opcodes.h`: `OP_KADEMLIAHEADER` 0xE4 (`:136`), `KADEMLIA_VERSION2_47a`
//!   0x02 / `3_47b` 0x03 / `6_49aBETA` 0x06 / `9_50a` 0x09 (`:24-31`),
//!   `KADEMLIA2_REQ` 0x21 (`:577`), `KADEMLIA2_SEARCH_KEY_REQ` 0x33 (`:587`),
//!   `KADEMLIA2_SEARCH_RES` 0x3B (`:594`), `KADEMLIA2_PUBLISH_KEY_REQ` 0x43
//!   (`:599`), `KADEMLIA2_PUBLISH_NOTES_REQ` 0x45 (`:601`),
//!   `KADEMLIA2_PUBLISH_RES` 0x4B (`:606`), `SEARCHTOLERANCE` 0x1000000
//!   (`Defines.h:41`), `UDP_KAD_MAXFRAGMENT` 1420 (`Opcodes.h:133`),
//!   `MAXFILECOMMENTLEN` 128 (`Opcodes.h:100`).
//!
//! # Keyword splitter rules (`GetWords`)
//!
//! Split on every character in `INVALID_KAD_KEYWORD_CHARS` = `" ()[]{}<>,._-!?:;\\/\""`,
//! skipping exactly one delimiter after each word (like the original
//! `wcscspn` + pointer advance). Keep a word only if its UTF-8 byte length is
//! >= 3, lower-case it, and de-duplicate by moving an existing entry to the
//! back. Finally, when more than one word remains and the last word was
//! exactly 3 characters / 3 UTF-8 bytes, drop it (filename extension
//! heuristic, `SearchManager.cpp:269-271`).
//!
//! # Expression tree encoding (`CreateSearchExpressionTree`)
//!
//! - `0x00` boolean op + `0x00` AND / `0x01` OR / `0x02` NOT, then **two**
//!   child trees (NOT is binary: left AND NOT right).
//! - `0x01` string: UTF-8 string value (u16 LE length + bytes). On decode it
//!   is lower-cased and quote-aware tokenized.
//! - `0x02` meta tag: UTF-8 string value, then u16 LE name length + name bytes.
//! - `0x03` numeric 32-bit / `0x08` numeric 64-bit: value (LE), u8 comparison
//!   operator (`0`=, `1`>, `2`<, `3`>=, `4`<=, `5`<>), u16 LE name len + name.
//! - Recursion depth limit: 24 (`iLevel >= 24` rejects the tree).
//!
//! # Tag order
//!
//! Keyword publish (`PreparePacketForTags`, `Search.cpp:1377-1463`):
//! `TAG_FILENAME`, `TAG_FILESIZE`, `TAG_SOURCES`, optional `TAG_KADAICHHASHPUB`
//! (version >= 9), optional `TAG_FILETYPE`, then media tags in fixed order
//! ARTIST, ALBUM, TITLE, LENGTH, BITRATE, CODEC (skip empty strings / zero
//! numbers / redundant artist-album-title strings).
//! Notes publish order is the STORENOTES order listed above.
//!
//! # Boundaries / deliberate deviations (documented, not silent)
//!
//! - This module is intentionally self-contained (no `use crate::...`) so it
//!   can be self-tested with `rustc --edition 2021 --test -D warnings
//!   kad_keyword.rs`. It carries its own std-only MD4 implementation.
//! - `KadId` is the raw MD4 digest bytes (repository convention). Wire
//!   helpers write/read these 16 bytes verbatim.
//! - Rust `to_lowercase` is Unicode-aware; eMule's `KadTagStrMakeLower` is
//!   locale dependent. Malformed UTF-8 on the wire is rejected.
//! - The full stateful `CSearchList::DoSpamRating` learning loop is reduced to
//!   its documented hit weights and threshold; the caller supplies the known
//!   hash/name/size tables. No network sockets, search-map or GUI state is
//!   reproduced: packet framing, filtering and note aggregation only.
//! - Fragmentation and the 2-byte KAD header are explicit APIs (`frame`,
//!   `build_fragments`) rather than being hidden inside the send path.

use std::fmt;

// ---------------------------------------------------------------- constants --

/// `OP_KADEMLIAHEADER` (`Opcodes.h:136`).
pub const OP_KADEMLIAHEADER: u8 = 0xE4;
pub const KADEMLIA2_REQ: u8 = 0x21;
pub const KADEMLIA2_SEARCH_KEY_REQ: u8 = 0x33;
pub const KADEMLIA2_SEARCH_RES: u8 = 0x3B;
pub const KADEMLIA2_PUBLISH_KEY_REQ: u8 = 0x43;
pub const KADEMLIA2_PUBLISH_NOTES_REQ: u8 = 0x45;
pub const KADEMLIA2_PUBLISH_RES: u8 = 0x4B;

pub const KAD_VERSION_2_47A: u8 = 0x02;
pub const KAD_VERSION_3_47B: u8 = 0x03;
pub const KAD_VERSION_6_49A_BETA: u8 = 0x06;
pub const KAD_VERSION_9_50A: u8 = 0x09;

pub const TAG_FILENAME: u8 = 0x01;
pub const TAG_FILESIZE: u8 = 0x02;
pub const TAG_FILETYPE: u8 = 0x03;
pub const TAG_FILEFORMAT: u8 = 0x04;
pub const TAG_DESCRIPTION: u8 = 0x0B;
pub const TAG_SOURCES: u8 = 0x15;
pub const TAG_PUBLISHINFO: u8 = 0x33;
pub const TAG_KADAICHHASHPUB: u8 = 0x36;
pub const TAG_KADAICHHASHRESULT: u8 = 0x37;
pub const TAG_MEDIA_ARTIST: u8 = 0xD0;
pub const TAG_MEDIA_ALBUM: u8 = 0xD1;
pub const TAG_MEDIA_TITLE: u8 = 0xD2;
pub const TAG_MEDIA_LENGTH: u8 = 0xD3;
pub const TAG_MEDIA_BITRATE: u8 = 0xD4;
pub const TAG_MEDIA_CODEC: u8 = 0xD5;
pub const TAG_FILERATING: u8 = 0xF7;
pub const TAG_SOURCEPORT: u8 = 0xFD;
pub const TAG_SOURCEIP: u8 = 0xFE;

pub const TAGTYPE_HASH: u8 = 0x01;
pub const TAGTYPE_STRING: u8 = 0x02;
pub const TAGTYPE_UINT32: u8 = 0x03;
pub const TAGTYPE_UINT16: u8 = 0x08;
pub const TAGTYPE_UINT8: u8 = 0x09;
pub const TAGTYPE_BSOB: u8 = 0x0A;
pub const TAGTYPE_UINT64: u8 = 0x0B;

/// `INV_KAD_KEYWORD_CHARS` (`SearchManager.h:34`).
pub const INVALID_KAD_KEYWORD_CHARS: &str = " ()[]{}<>,._-!?:;\\/\"";
pub const MIN_KEYWORD_UTF8_BYTES: usize = 3;
pub const MAX_EXPR_DEPTH: usize = 24;
pub const SEARCHTOLERANCE: u32 = 0x0100_0000;
pub const UDP_KAD_MAXFRAGMENT: usize = 1420;
pub const MAX_FILE_COMMENT_LEN: usize = 128;
pub const SEARCH_SPAM_THRESHOLD: u32 = 60;
pub const MAX_KEYWORD_FILES_PER_PACKET: usize = 50;
pub const MAX_KEYWORD_FILES_TOTAL: usize = 150;
pub const MAX_SEARCH_RESULTS: usize = 300;

// Spam hit weights (`SearchList.cpp:803-823`).
pub const SPAM_FILEHASH_HIT: u32 = 100;
pub const SPAM_FULLNAME_HIT: u32 = 80;
pub const SPAM_SIMILARNAME_HIT: u32 = 60;
pub const SPAM_SIMILARNAME_NEARHIT: u32 = 50;
pub const SPAM_SIMILARNAME_FARHIT: u32 = 40;
pub const SPAM_SIMILARSIZE_HIT: u32 = 10;
pub const SPAM_UDPSERVERRES_HIT: u32 = 21;
pub const SPAM_ONLYUDPSPAMSERVERS_HIT: u32 = 30;
pub const SPAM_SOURCE_HIT: u32 = 39;
pub const SPAM_HEURISTIC_BASEHIT: u32 = 39;
pub const SPAM_HEURISTIC_MAXHIT: u32 = 60;

// --------------------------------------------------------------------- error --

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KadKeywordError {
    /// Payload did not match the pinned eMule layout.
    Malformed(String),
    /// Needed `need` bytes at some position, only `have` remained.
    Truncated { need: usize, have: usize },
    /// Wire string was not valid UTF-8.
    InvalidUtf8,
    /// A Kad tag type `CDataIO::ReadTag` does not understand.
    UnsupportedTagType(u8),
    /// Unknown expression-tree op byte (`CreateSearchExpressionTree`).
    UnsupportedExpressionOp(u8),
    /// Unknown boolean/numeric operator byte.
    UnsupportedOperator(u8),
    /// `iLevel >= 24` in `CreateSearchExpressionTree`.
    ExpressionTooDeep { max: usize },
    /// Empty keyword list (`IDS_KAD_SEARCH_KEYWORD_TOO_SHORT`).
    EmptyKeyword,
    /// More than 255 tags in a tag list (`CDataIO::WriteTagList` assertion).
    TooManyTags(usize),
}

pub type Result<T> = std::result::Result<T, KadKeywordError>;

fn malformed(msg: impl Into<String>) -> KadKeywordError {
    KadKeywordError::Malformed(msg.into())
}

impl fmt::Display for KadKeywordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KadKeywordError::Malformed(s) => write!(f, "malformed KAD keyword packet: {s}"),
            KadKeywordError::Truncated { need, have } => {
                write!(f, "truncated KAD keyword packet: need {need} bytes, have {have}")
            }
            KadKeywordError::InvalidUtf8 => write!(f, "invalid UTF-8 in KAD keyword packet"),
            KadKeywordError::UnsupportedTagType(t) => write!(f, "unsupported Kad tag type 0x{t:02X}"),
            KadKeywordError::UnsupportedExpressionOp(op) => {
                write!(f, "unsupported search expression op 0x{op:02X}")
            }
            KadKeywordError::UnsupportedOperator(op) => write!(f, "unsupported operator 0x{op:02X}"),
            KadKeywordError::ExpressionTooDeep { max } => {
                write!(f, "search expression tree exceeds depth limit {max}")
            }
            KadKeywordError::EmptyKeyword => write!(f, "keyword too short"),
            KadKeywordError::TooManyTags(n) => write!(f, "too many Kad tags: {n}"),
        }
    }
}

impl std::error::Error for KadKeywordError {}

// ---------------------------------------------------------------------- reader --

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
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| malformed("length overflow"))?;
        if end > self.bytes.len() {
            return Err(KadKeywordError::Truncated {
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
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn id(&mut self) -> Result<KadId> {
        let mut v = [0u8; 16];
        v.copy_from_slice(self.take(16)?);
        Ok(KadId(v))
    }

    fn utf8(&mut self) -> Result<String> {
        let len = self.u16()? as usize;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| KadKeywordError::InvalidUtf8)
    }
}

// --------------------------------------------------------------------- MD4 / ID --

/// RFC 1320 MD4, std-only. Same digest as `kad::md4` in this repository.
pub fn md4(message: &[u8]) -> [u8; 16] {
    const S1: [u32; 4] = [3, 7, 11, 19];
    const S2: [u32; 4] = [3, 5, 9, 13];
    const S3: [u32; 4] = [3, 9, 11, 15];
    const K2: u32 = 0x5A82_7999;
    const K3: u32 = 0x6ED9_EBA1;
    const R2: [usize; 16] = [0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15];
    const R3: [usize; 16] = [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15];

    let mut msg = message.to_vec();
    let bit_len = (message.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut h = [0x6745_2301u32, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476];
    for chunk in msg.chunks(64) {
        let mut x = [0u32; 16];
        for (i, w) in x.iter_mut().enumerate() {
            *w = u32::from_le_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (h[0], h[1], h[2], h[3]);
        for i in 0..16 {
            let f = (b & c) | ((!b) & d);
            a = a
                .wrapping_add(f)
                .wrapping_add(x[i])
                .rotate_left(S1[i % 4]);
            let t = a;
            a = d;
            d = c;
            c = b;
            b = t;
        }
        for i in 0..16 {
            let g = (b & c) | (b & d) | (c & d);
            a = a
                .wrapping_add(g)
                .wrapping_add(x[R2[i]])
                .wrapping_add(K2)
                .rotate_left(S2[i % 4]);
            let t = a;
            a = d;
            d = c;
            c = b;
            b = t;
        }
        for i in 0..16 {
            let f = b ^ c ^ d;
            a = a
                .wrapping_add(f)
                .wrapping_add(x[R3[i]])
                .wrapping_add(K3)
                .rotate_left(S3[i % 4]);
            let t = a;
            a = d;
            d = c;
            c = b;
            b = t;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

/// A 128-bit KAD ID (keyword hash, file hash, node ID or source ID).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct KadId([u8; 16]);

impl KadId {
    pub fn new(bytes: [u8; 16]) -> Self {
        KadId(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    pub fn to_hex(self) -> String {
        let mut s = String::with_capacity(32);
        for b in self.0 {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    /// `CUInt128::Get32BitChunk(0)` in eMule's `SEARCHTOLERANCE` checks.
    pub fn top_chunk(self) -> u32 {
        u32::from_be_bytes([self.0[0], self.0[1], self.0[2], self.0[3]])
    }

    /// XOR distance as used by `RoutingZone::GetClosestTo`.
    pub fn xor_distance(self, other: KadId) -> KadId {
        let mut out = [0u8; 16];
        for i in 0..16 {
            out[i] = self.0[i] ^ other.0[i];
        }
        KadId(out)
    }
}

impl fmt::Debug for KadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KadId({})", self.to_hex())
    }
}

/// `KadGetKeywordHash` (`Kademlia.cpp:519-535`): MD4 of the UTF-8 keyword.
pub fn keyword_hash(word: &str) -> KadId {
    KadId(md4(word.as_bytes()))
}

// --------------------------------------------------------------- tokenization --

fn is_invalid_keyword_char(c: char) -> bool {
    INVALID_KAD_KEYWORD_CHARS.contains(c)
}

/// `CSearchManager::GetWords` (`SearchManager.cpp:245-272`), including the
/// >=3 UTF-8 byte rule, lowercasing, de-duplication and extension drop.
pub fn get_words(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut words: Vec<String> = Vec::new();
    let mut pos = 0usize;
    let mut last_chars = 0usize;
    let mut last_bytes = 0usize;

    while pos < chars.len() {
        let start = pos;
        while pos < chars.len() && !is_invalid_keyword_char(chars[pos]) {
            pos += 1;
        }
        let word: String = chars[start..pos].iter().collect();
        last_chars = pos - start;
        last_bytes = word.len();
        if last_bytes >= MIN_KEYWORD_UTF8_BYTES {
            let lower = word.to_lowercase();
            if let Some(existing) = words.iter().position(|w| *w == lower) {
                words.remove(existing);
            }
            words.push(lower);
        }
        // eMule: szS += uChars; szS += (uChars < wcslen(szS)) — skip ONE delimiter.
        if pos < chars.len() {
            pos += 1;
        }
    }

    if words.len() > 1 && last_chars == 3 && last_bytes == 3 {
        words.pop();
    }
    words
}

/// `TokenizeOptQuotedSearchTerm` (`KademliaUDPListener.cpp:855-886`): quote
/// aware tokenization used for string terms in the expression tree.
pub fn tokenize_opt_quoted(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < chars.len() {
        if chars[pos] == '"' {
            pos += 1;
            let start = pos;
            while pos < chars.len() && chars[pos] != '"' {
                pos += 1;
            }
            if pos > start {
                out.push(chars[start..pos].iter().collect());
            }
            if pos < chars.len() {
                pos += 1;
            }
        } else {
            let start = pos;
            while pos < chars.len() && !is_invalid_keyword_char(chars[pos]) && chars[pos] != '"' {
                pos += 1;
            }
            if pos > start {
                out.push(chars[start..pos].iter().collect());
                if pos >= chars.len() {
                    break;
                }
                if chars[pos] == '"' {
                    continue;
                }
            }
            pos += 1;
        }
    }
    out
}

// ----------------------------------------------------------------------- tags --

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KadTagValue {
    Str(String),
    /// `TAGTYPE_UINT8/16/32/64` all normalize to this value.
    UInt(u64),
    Hash([u8; 16]),
    Blob(Vec<u8>),
}

/// A Kad tag with a (usually single-byte) name.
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

    /// `TAGTYPE_UINT`: type is resolved at encode time as the smallest
    /// fitting concrete type (`CDataIO::WriteTag`, `DataIO.cpp:289-300`).
    pub fn uint_tag(name: u8, value: u64) -> Self {
        Self {
            name: vec![name],
            value: KadTagValue::UInt(value),
        }
    }

    pub fn blob_tag(name: u8, value: &[u8]) -> Self {
        Self {
            name: vec![name],
            value: KadTagValue::Blob(value.to_vec()),
        }
    }

    pub fn name_id(&self) -> Option<u8> {
        if self.name.len() == 1 {
            Some(self.name[0])
        } else {
            None
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match &self.value {
            KadTagValue::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_uint(&self) -> Option<u64> {
        match &self.value {
            KadTagValue::UInt(v) => Some(*v),
            _ => None,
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
        let name_len = u16::try_from(self.name.len()).map_err(|_| malformed("tag name too long"))?;
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&self.name);
        match &self.value {
            KadTagValue::Str(s) => {
                let bytes = s.as_bytes();
                let len =
                    u16::try_from(bytes.len()).map_err(|_| malformed("tag string too long"))?;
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
                let len = u8::try_from(b.len()).map_err(|_| malformed("BSOB longer than u8"))?;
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
            TAGTYPE_STRING => KadTagValue::Str(reader.utf8()?),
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
            // `CDataIO::ReadTag` throws for any other type.
            other => return Err(KadKeywordError::UnsupportedTagType(other)),
        };
        Ok(Self { name, value })
    }
}

/// `CDataIO::WriteTagList`: `[count:u8] tag*` (`DataIO.cpp:373-379`).
pub fn write_tag_list(out: &mut Vec<u8>, tags: &[KadTag]) -> Result<()> {
    if tags.len() > 0xFF {
        return Err(KadKeywordError::TooManyTags(tags.len()));
    }
    out.push(tags.len() as u8);
    for tag in tags {
        tag.encode(out)?;
    }
    Ok(())
}

/// `CDataIO::ReadTagList`: `[count:u8] tag*`.
fn read_tag_list(reader: &mut Reader<'_>) -> Result<Vec<KadTag>> {
    let count = reader.u8()? as usize;
    let mut tags = Vec::with_capacity(count);
    for _ in 0..count {
        tags.push(KadTag::read_from(reader)?);
    }
    Ok(tags)
}

/// Standalone public wrapper for `read_tag_list` (no trailing bytes allowed).
pub fn parse_tag_list(bytes: &[u8]) -> Result<Vec<KadTag>> {
    let mut reader = Reader::new(bytes);
    let tags = read_tag_list(&mut reader)?;
    if reader.remaining() != 0 {
        return Err(malformed("trailing bytes after Kad tag list"));
    }
    Ok(tags)
}

// ----------------------------------------------------------- expression tree --

/// Kad search comparison operator (`Opcodes.h:480-495`,
/// `CreateSearchExpressionTree` `_aOps` array).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumericOp {
    Equal,
    Greater,
    Less,
    GreaterEqual,
    LessEqual,
    NotEqual,
}

impl NumericOp {
    fn from_byte(op: u8) -> Result<Self> {
        match op {
            0 => Ok(NumericOp::Equal),
            1 => Ok(NumericOp::Greater),
            2 => Ok(NumericOp::Less),
            3 => Ok(NumericOp::GreaterEqual),
            4 => Ok(NumericOp::LessEqual),
            5 => Ok(NumericOp::NotEqual),
            _ => Err(KadKeywordError::UnsupportedOperator(op)),
        }
    }

    fn to_byte(self) -> u8 {
        match self {
            NumericOp::Equal => 0,
            NumericOp::Greater => 1,
            NumericOp::Less => 2,
            NumericOp::GreaterEqual => 3,
            NumericOp::LessEqual => 4,
            NumericOp::NotEqual => 5,
        }
    }

    fn compare(self, left: u64, right: u64) -> bool {
        match self {
            NumericOp::Equal => left == right,
            NumericOp::Greater => left > right,
            NumericOp::Less => left < right,
            NumericOp::GreaterEqual => left >= right,
            NumericOp::LessEqual => left <= right,
            NumericOp::NotEqual => left != right,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumericValue {
    U32(u32),
    U64(u64),
}

impl NumericValue {
    fn value(self) -> u64 {
        match self {
            NumericValue::U32(v) => v as u64,
            NumericValue::U64(v) => v,
        }
    }
}

/// One node of a KAD restrictive-search expression tree. `Not` is binary:
/// `NOT = left AND NOT right` (`Entry.cpp:243-244`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExprNode {
    And(Box<ExprNode>, Box<ExprNode>),
    Or(Box<ExprNode>, Box<ExprNode>),
    Not(Box<ExprNode>, Box<ExprNode>),
    String(String),
    MetaTag { name: Vec<u8>, value: String },
    Numeric { name: Vec<u8>, op: NumericOp, value: NumericValue },
}

impl ExprNode {
    /// Serialize the tree exactly as `CSearchManager::GetSearchPacket` does
    /// (the format `CreateSearchExpressionTree` reads).
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<()> {
        self.encode_at(out, 0)
    }

    fn encode_at(&self, out: &mut Vec<u8>, level: usize) -> Result<()> {
        if level >= MAX_EXPR_DEPTH {
            return Err(KadKeywordError::ExpressionTooDeep { max: MAX_EXPR_DEPTH });
        }
        let next = level + 1;
        match self {
            ExprNode::And(left, right) => {
                out.extend_from_slice(&[0x00, 0x00]);
                left.encode_at(out, next)?;
                right.encode_at(out, next)?;
            }
            ExprNode::Or(left, right) => {
                out.extend_from_slice(&[0x00, 0x01]);
                left.encode_at(out, next)?;
                right.encode_at(out, next)?;
            }
            ExprNode::Not(left, right) => {
                out.extend_from_slice(&[0x00, 0x02]);
                left.encode_at(out, next)?;
                right.encode_at(out, next)?;
            }
            ExprNode::String(s) => {
                out.push(0x01);
                write_utf8_string(out, s)?;
            }
            ExprNode::MetaTag { name, value } => {
                out.push(0x02);
                write_utf8_string(out, value)?;
                write_name(out, name)?;
            }
            ExprNode::Numeric { name, op, value } => {
                match value {
                    NumericValue::U32(v) => {
                        out.push(0x03);
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                    NumericValue::U64(v) => {
                        out.push(0x08);
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                }
                out.push(op.to_byte());
                write_name(out, name)?;
            }
        }
        Ok(())
    }

    /// Decode one tree; trailing bytes are rejected.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        let node = Self::decode_at(&mut reader, 0)?;
        if reader.remaining() != 0 {
            return Err(malformed("trailing bytes after expression tree"));
        }
        Ok(node)
    }

    fn decode_at(reader: &mut Reader<'_>, level: usize) -> Result<Self> {
        if level >= MAX_EXPR_DEPTH {
            return Err(KadKeywordError::ExpressionTooDeep { max: MAX_EXPR_DEPTH });
        }
        let next = level + 1;
        let op = reader.u8()?;
        match op {
            0x00 => {
                let bool_op = reader.u8()?;
                if bool_op > 0x02 {
                    return Err(KadKeywordError::UnsupportedOperator(bool_op));
                }
                let left = Box::new(Self::decode_at(reader, next)?);
                let right = Box::new(Self::decode_at(reader, next)?);
                Ok(match bool_op {
                    0x00 => ExprNode::And(left, right),
                    0x01 => ExprNode::Or(left, right),
                    0x02 => ExprNode::Not(left, right), // left AND NOT right
                    _ => unreachable!(),
                })
            }
            0x01 => {
                // `KadTagStrMakeLower(str)` on decode.
                let s = reader.utf8()?.to_lowercase();
                Ok(ExprNode::String(s))
            }
            0x02 => {
                let value = reader.utf8()?.to_lowercase();
                let name = read_name(reader)?;
                Ok(ExprNode::MetaTag { name, value })
            }
            0x03 | 0x08 => {
                let value = if op == 0x03 {
                    NumericValue::U32(reader.u32()?)
                } else {
                    NumericValue::U64(reader.u64()?)
                };
                let cmp = NumericOp::from_byte(reader.u8()?)?;
                let name = read_name(reader)?;
                Ok(ExprNode::Numeric { name, op: cmp, value })
            }
            other => Err(KadKeywordError::UnsupportedExpressionOp(other)),
        }
    }

    /// `CKeyEntry::SearchTermsMatch` (`Entry.cpp:235-328`).
    pub fn matches(&self, file: &FileMeta) -> bool {
        match self {
            ExprNode::And(left, right) => left.matches(file) && right.matches(file),
            ExprNode::Or(left, right) => left.matches(file) || right.matches(file),
            ExprNode::Not(left, right) => left.matches(file) && !right.matches(file),
            ExprNode::String(s) => {
                let tokens = tokenize_opt_quoted(&s.to_lowercase());
                if tokens.is_empty() {
                    return false;
                }
                let name = file.file_name.to_lowercase();
                // wcsstr on the cached lowercased common filename: all tokens
                // must be substrings of it (AND semantics).
                tokens.iter().all(|token| name.contains(token.as_str()))
            }
            ExprNode::MetaTag { name, value } => {
                if name.as_slice() == [TAG_FILEFORMAT] {
                    let lower = file.file_name.to_lowercase();
                    return match lower.rfind('.') {
                        Some(i) => lower[i + 1..] == *value,
                        None => false,
                    };
                }
                file.tags.iter().any(|tag| {
                    tag.name == *name && tag.as_str().map(|s| s.to_lowercase() == *value) == Some(true)
                })
            }
            ExprNode::Numeric { name, op, value } => file
                .int_tag_value(name)
                .map(|actual| op.compare(actual, value.value()))
                .unwrap_or(false),
        }
    }
}

fn write_utf8_string(out: &mut Vec<u8>, s: &str) -> Result<()> {
    let bytes = s.as_bytes();
    let len = u16::try_from(bytes.len()).map_err(|_| malformed("string longer than u16"))?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

fn write_name(out: &mut Vec<u8>, name: &[u8]) -> Result<()> {
    let len = u16::try_from(name.len()).map_err(|_| malformed("tag name longer than u16"))?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(name);
    Ok(())
}

fn read_name(reader: &mut Reader<'_>) -> Result<Vec<u8>> {
    let len = reader.u16()? as usize;
    Ok(reader.take(len)?.to_vec())
}

// ------------------------------------------------------------------ file meta --

/// Media fields published by `PreparePacketForTags` (`Search.cpp:1416-1462`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaMeta {
    pub artist: String,
    pub album: String,
    pub title: String,
    pub length: u32,
    pub bitrate: u32,
    pub codec: String,
}

/// The file data carried in a keyword publish / search result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileMeta {
    pub file_name: String,
    pub file_size: u64,
    pub sources: u32,
    pub aich_hash: Option<[u8; 16]>,
    pub file_type: String,
    pub media: MediaMeta,
    /// Tags not consumed into the fields above (kept for observability).
    pub tags: Vec<KadTag>,
}

impl FileMeta {
    /// Exact tag order of `CSearch::PreparePacketForTags`
    /// (`Search.cpp:1372-1476`).
    pub fn publish_tags(&self, kad_version: u8) -> Result<Vec<KadTag>> {
        let mut tags = Vec::new();
        tags.push(KadTag::str_tag(TAG_FILENAME, &self.file_name));
        tags.push(KadTag::uint_tag(TAG_FILESIZE, self.file_size));
        tags.push(KadTag::uint_tag(TAG_SOURCES, self.sources as u64));
        if kad_version >= KAD_VERSION_9_50A {
            if let Some(hash) = self.aich_hash {
                tags.push(KadTag::blob_tag(TAG_KADAICHHASHPUB, &hash));
            }
        }
        if !self.file_type.is_empty() {
            tags.push(KadTag::str_tag(TAG_FILETYPE, &self.file_type));
        }
        if !self.media.artist.is_empty()
            || !self.media.album.is_empty()
            || !self.media.title.is_empty()
            || self.media.length != 0
            || self.media.bitrate != 0
            || !self.media.codec.is_empty()
        {
            let filename_words = get_words(&self.file_name);
            for (id, value) in [
                (TAG_MEDIA_ARTIST, self.media.artist.as_str()),
                (TAG_MEDIA_ALBUM, self.media.album.as_str()),
                (TAG_MEDIA_TITLE, self.media.title.as_str()),
            ] {
                if value.is_empty() || is_redundant_metadata(&filename_words, value) {
                    continue;
                }
                tags.push(KadTag::str_tag(id, value));
            }
            if self.media.length != 0 {
                tags.push(KadTag::uint_tag(TAG_MEDIA_LENGTH, self.media.length as u64));
            }
            if self.media.bitrate != 0 {
                tags.push(KadTag::uint_tag(TAG_MEDIA_BITRATE, self.media.bitrate as u64));
            }
            if !self.media.codec.is_empty() {
                tags.push(KadTag::str_tag(TAG_MEDIA_CODEC, &self.media.codec));
            }
        }
        Ok(tags)
    }

    /// Rebuild a `FileMeta` from the tags of a search/publish answer, mirroring
    /// `ProcessResultKeyword` (`Search.cpp:1113-1188`).
    pub fn from_tags(tags: Vec<KadTag>) -> Self {
        let mut file = FileMeta {
            tags,
            ..Default::default()
        };
        for tag in &file.tags {
            match tag.name_id() {
                Some(TAG_FILENAME) => {
                    if file.file_name.is_empty() {
                        if let Some(s) = tag.as_str() {
                            file.file_name = s.to_owned();
                        }
                    }
                }
                Some(TAG_FILESIZE) => {
                    if file.file_size == 0 {
                        match &tag.value {
                            KadTagValue::Blob(b) if b.len() == 8 => {
                                let mut v = [0u8; 8];
                                v.copy_from_slice(b);
                                file.file_size = u64::from_le_bytes(v);
                            }
                            _ => {
                                if let Some(v) = tag.as_uint() {
                                    file.file_size = v;
                                }
                            }
                        }
                    }
                }
                Some(TAG_SOURCES) => {
                    if let Some(v) = tag.as_uint() {
                        file.sources = v as u32;
                    }
                }
                Some(TAG_FILETYPE) => {
                    if let Some(s) = tag.as_str() {
                        file.file_type = s.to_owned();
                    }
                }
                Some(TAG_KADAICHHASHPUB) => {
                    if let KadTagValue::Blob(b) = &tag.value {
                        if b.len() == 16 {
                            let mut v = [0u8; 16];
                            v.copy_from_slice(b);
                            file.aich_hash = Some(v);
                        }
                    }
                }
                Some(TAG_MEDIA_ARTIST) => {
                    if let Some(s) = tag.as_str() {
                        file.media.artist = s.to_owned();
                    }
                }
                Some(TAG_MEDIA_ALBUM) => {
                    if let Some(s) = tag.as_str() {
                        file.media.album = s.to_owned();
                    }
                }
                Some(TAG_MEDIA_TITLE) => {
                    if let Some(s) = tag.as_str() {
                        file.media.title = s.to_owned();
                    }
                }
                Some(TAG_MEDIA_LENGTH) => {
                    if let Some(v) = tag.as_uint() {
                        file.media.length = v as u32;
                    }
                }
                Some(TAG_MEDIA_BITRATE) => {
                    if let Some(v) = tag.as_uint() {
                        file.media.bitrate = v as u32;
                    }
                }
                Some(TAG_MEDIA_CODEC) => {
                    if let Some(s) = tag.as_str() {
                        file.media.codec = s.to_owned();
                    }
                }
                _ => {}
            }
        }
        file
    }

    /// `CKeyEntry::GetIntTagValue` for the numeric expression terms.
    pub fn int_tag_value(&self, name: &[u8]) -> Option<u64> {
        if name.len() == 1 {
            match name[0] {
                TAG_FILESIZE => return Some(self.file_size),
                TAG_SOURCES => return Some(self.sources as u64),
                TAG_MEDIA_LENGTH => return Some(self.media.length as u64),
                TAG_MEDIA_BITRATE => return Some(self.media.bitrate as u64),
                _ => {}
            }
        }
        self.tags
            .iter()
            .find(|tag| tag.name == name)
            .and_then(|tag| tag.as_uint())
    }
}

/// `IsRedundantMetaData` (`Search.cpp:1346-1370`): all words of the metadata
/// string are already present in the filename words.
fn is_redundant_metadata(filename_words: &[String], metadata: &str) -> bool {
    let meta_words: Vec<String> = metadata
        .split(|c: char| is_invalid_keyword_char(c))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect();
    if meta_words.is_empty() {
        return true;
    }
    meta_words.iter().all(|word| {
        filename_words
            .iter()
            .any(|name_word| name_word.eq_ignore_ascii_case(word))
    })
}

// --------------------------------------------------------------- KAD framing --

/// Prepend the 2-byte KAD header (`OP_KADEMLIAHEADER`, opcode). The UDP layer
/// strips these before the handlers in `KademliaUDPListener.cpp` see the data.
pub fn frame(opcode: u8, payload: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(payload.len() + 2);
    out.push(OP_KADEMLIAHEADER);
    out.push(opcode);
    out.extend_from_slice(payload);
    Ok(out)
}

/// Strip a KAD frame and return (opcode, payload).
pub fn strip_frame(bytes: &[u8]) -> Result<(u8, &[u8])> {
    if bytes.len() < 2 {
        return Err(KadKeywordError::Truncated {
            need: 2,
            have: bytes.len(),
        });
    }
    if bytes[0] != OP_KADEMLIAHEADER {
        return Err(malformed("bad KAD header byte"));
    }
    Ok((bytes[1], &bytes[2..]))
}

// ------------------------------------------------------------- publish/search --

/// One file entry of `KADEMLIA2_PUBLISH_KEY_REQ` (`Search.cpp:719-736`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeywordPublishEntry {
    pub file_id: KadId,
    pub tags: Vec<KadTag>,
}

/// `KADEMLIA2_PUBLISH_KEY_REQ` payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeywordPublishPacket {
    pub key: KadId,
    pub entries: Vec<KeywordPublishEntry>,
}

impl KeywordPublishPacket {
    /// UInt128 keyword hash + UInt16 file count + per file (UInt128 file hash
    /// + tag list). Max 50 files per packet (`Search.cpp:716-726`); the caller
    /// enforces the 150-file total across packets.
    pub fn build(key: KadId, entries: &[KeywordPublishEntry]) -> Result<Vec<u8>> {
        if entries.len() > MAX_KEYWORD_FILES_PER_PACKET {
            return Err(malformed("more than 50 keyword files in one packet"));
        }
        let mut out = Vec::new();
        out.extend_from_slice(key.as_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for entry in entries {
            out.extend_from_slice(entry.file_id.as_bytes());
            write_tag_list(&mut out, &entry.tags)?;
        }
        Ok(out)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        let key = reader.id()?;
        let count = reader.u16()? as usize;
        let mut entries = Vec::with_capacity(count.min(MAX_KEYWORD_FILES_TOTAL));
        for _ in 0..count {
            let file_id = reader.id()?;
            let tags = read_tag_list(&mut reader)?;
            entries.push(KeywordPublishEntry { file_id, tags });
        }
        if reader.remaining() != 0 {
            return Err(malformed("trailing bytes after publish packet"));
        }
        Ok(Self { key, entries })
    }
}

/// `SEARCHTOLERANCE` distance gate used by `Process_KADEMLIA2_PUBLISH_KEY_REQ`
/// (`KademliaUDPListener.cpp:1198-1203`).
pub fn is_responsible_for_key(key: KadId, own_id: KadId, peer_is_lan: bool) -> bool {
    let distance = own_id.xor_distance(key);
    distance.top_chunk() <= SEARCHTOLERANCE || peer_is_lan
}

/// `KADEMLIA2_SEARCH_KEY_REQ` payload. `start_position` is the lower 15 bits;
/// the 0x8000 flag marks a restrictive search carrying an expression tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeywordSearchRequest {
    pub key: KadId,
    pub start_position: u16,
    pub expression: Option<ExprNode>,
}

impl KeywordSearchRequest {
    /// `Search.cpp:529-556` — Kad >= 3 uses a u16 start position (with the
    /// 0x8000 flag); older clients use u8 `0`/`2` plus a large-file flag byte.
    pub fn build(&self, kad_version: u8) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        out.extend_from_slice(self.key.as_bytes());
        if kad_version >= KAD_VERSION_3_47B {
            let mut start = self.start_position & 0x7FFF;
            if self.expression.is_some() {
                start |= 0x8000;
            }
            out.extend_from_slice(&start.to_le_bytes());
            if let Some(expr) = &self.expression {
                expr.encode(&mut out)?;
            }
        } else {
            out.push(if self.expression.is_some() { 2 } else { 0 });
            out.push(0); // flags we handle large files
            if let Some(expr) = &self.expression {
                expr.encode(&mut out)?;
            }
        }
        Ok(out)
    }

    pub fn parse(bytes: &[u8], kad_version: u8) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        let key = reader.id()?;
        let (start_position, expression) = if kad_version >= KAD_VERSION_3_47B {
            let raw = reader.u16()?;
            let restrictive = (raw & 0x8000) != 0;
            let expr = if restrictive {
                let remaining = reader.remaining();
                let tree = ExprNode::decode(&reader.take(remaining)?)?;
                Some(tree)
            } else {
                None
            };
            (raw & 0x7FFF, expr)
        } else {
            let flag = reader.u8()?;
            let _large_file_flag = reader.u8()?;
            let expr = if flag == 2 {
                let remaining = reader.remaining();
                Some(ExprNode::decode(&reader.take(remaining)?)?)
            } else {
                None
            };
            (0u16, expr)
        };
        if reader.remaining() != 0 {
            return Err(malformed("trailing bytes after keyword search request"));
        }
        Ok(Self {
            key,
            start_position,
            expression,
        })
    }
}

/// One answer of `KADEMLIA2_SEARCH_RES` (`KademliaUDPListener.cpp:1160-1182`).
#[derive(Clone, Debug, PartialEq)]
pub struct KeywordAnswer {
    pub file_id: KadId,
    pub file: FileMeta,
    /// Trust value used by `Indexed.cpp::SendValidKeywordResult` 2-pass filter.
    pub trust: f32,
    /// Optional `TAG_PUBLISHINFO` (`Search.cpp:1149-1165`).
    pub publish_info: Option<u32>,
    pub availability: u32,
}

/// `KADEMLIA2_SEARCH_RES` payload (without the 2-byte KAD header).
#[derive(Clone, Debug, PartialEq)]
pub struct KeywordSearchResult {
    pub source: KadId,
    pub key: KadId,
    pub answers: Vec<KeywordAnswer>,
}

impl KeywordSearchResult {
    /// `Indexed.cpp:615-669`: source ID + key ID + u16 count + per answer
    /// (source ID + tag list). Max 300 results.
    pub fn build(source: KadId, key: KadId, answers: &[KeywordAnswer]) -> Result<Vec<u8>> {
        if answers.len() > MAX_SEARCH_RESULTS {
            return Err(malformed("more than 300 keyword results"));
        }
        let mut out = Vec::new();
        out.extend_from_slice(source.as_bytes());
        out.extend_from_slice(key.as_bytes());
        out.extend_from_slice(&(answers.len() as u16).to_le_bytes());
        for answer in answers {
            out.extend_from_slice(answer.file_id.as_bytes());
            let tags = answer.file.publish_tags(KAD_VERSION_6_49A_BETA)?;
            write_tag_list(&mut out, &tags)?;
        }
        Ok(out)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        let source = reader.id()?;
        let key = reader.id()?;
        let count = reader.u16()? as usize;
        let mut answers = Vec::with_capacity(count.min(MAX_SEARCH_RESULTS));
        for _ in 0..count {
            let file_id = reader.id()?;
            let tags = read_tag_list(&mut reader)?;
            let mut availability = 0;
            let mut publish_info = None;
            for tag in &tags {
                if let Some(id) = tag.name_id() {
                    if id == TAG_SOURCES {
                        availability = tag.as_uint().unwrap_or(0) as u32;
                    } else if id == TAG_PUBLISHINFO {
                        publish_info = tag.as_uint().map(|v| v as u32);
                    }
                }
            }
            let file = FileMeta::from_tags(tags);
            answers.push(KeywordAnswer {
                file_id,
                file,
                trust: 0.0,
                publish_info,
                availability,
            });
        }
        if reader.remaining() != 0 {
            return Err(malformed("trailing bytes after keyword search result"));
        }
        Ok(Self {
            source,
            key,
            answers,
        })
    }

    /// Split answers into fragments no larger than `UDP_KAD_MAXFRAGMENT`,
    /// patching the u16 count of each fragment (`Indexed.cpp:651-684`).
    pub fn build_fragments(
        source: KadId,
        key: KadId,
        answers: &[KeywordAnswer],
        max_fragment: usize,
        kad_version: u8,
    ) -> Result<Vec<Vec<u8>>> {
        let mut fragments = Vec::new();
        let mut current: Vec<KeywordAnswer> = Vec::new();
        for answer in answers {
            let mut candidate = current.clone();
            candidate.push(answer.clone());
            let size = fragment_size(source, key, &candidate, kad_version)?;
            if size > max_fragment && !current.is_empty() {
                fragments.push(encode_fragment(source, key, &current, kad_version)?);
                current.clear();
                current.push(answer.clone());
            } else {
                current = candidate;
            }
        }
        if !current.is_empty() {
            fragments.push(encode_fragment(source, key, &current, kad_version)?);
        }
        Ok(fragments)
    }
}

fn encode_fragment(
    source: KadId,
    key: KadId,
    answers: &[KeywordAnswer],
    kad_version: u8,
) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(source.as_bytes());
    out.extend_from_slice(key.as_bytes());
    out.extend_from_slice(&(answers.len() as u16).to_le_bytes());
    for answer in answers {
        out.extend_from_slice(answer.file_id.as_bytes());
        write_tag_list(&mut out, &answer.file.publish_tags(kad_version)?)?;
    }
    Ok(out)
}

fn fragment_size(source: KadId, key: KadId, answers: &[KeywordAnswer], kad_version: u8) -> Result<usize> {
    Ok(encode_fragment(source, key, answers, kad_version)?.len())
}

/// `CSearch::ProcessResultKeyword` (`Search.cpp:1191-1210`): keep only results
/// with a filename and a nonzero size, where every requested word appears in
/// the result's filename words, and the optional restrictive expression
/// matches. `max_results` implements the trusted-first cap of
/// `SendValidKeywordResult` (`Indexed.cpp:627-676`).
pub fn filter_keyword_answers(
    answers: &[KeywordAnswer],
    search_words: &[String],
    expression: Option<&ExprNode>,
    max_results: usize,
) -> Vec<KeywordAnswer> {
    let mut matched = Vec::new();
    for answer in answers {
        if answer.file.file_name.is_empty() || answer.file.file_size == 0 {
            continue;
        }
        let test_words = get_words(&answer.file.file_name);
        if !search_words
            .iter()
            .all(|word| test_words.iter().any(|test| test.eq_ignore_ascii_case(word)))
        {
            continue;
        }
        if let Some(expr) = expression {
            if !expr.matches(&answer.file) {
                continue;
            }
        }
        matched.push(answer.clone());
    }

    // First pass: trust >= 1.0 only. Second pass: the rest.
    let mut out: Vec<KeywordAnswer> = matched
        .iter()
        .filter(|a| a.trust >= 1.0)
        .take(max_results)
        .cloned()
        .collect();
    if out.len() < max_results {
        for answer in matched.iter().filter(|a| a.trust < 1.0) {
            if out.len() >= max_results {
                break;
            }
            out.push(answer.clone());
        }
    }
    out
}

// ------------------------------------------------------------------- UDP key --

/// `CKadUDPKey` (`KadUDPKey.h`): the key is only valid for the IP it was
/// learned from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UdpKey {
    pub key: u32,
    pub ip: u32,
}

impl UdpKey {
    pub fn new(key: u32, ip: u32) -> Self {
        UdpKey { key, ip }
    }

    pub fn empty() -> Self {
        UdpKey { key: 0, ip: 0 }
    }

    pub fn is_empty(self) -> bool {
        self.key == 0 || self.ip == 0
    }

    /// `GetKeyValue(publicIP)`: 0 unless the stored IP matches our public IP.
    pub fn key_value(self, public_ip: u32) -> u32 {
        if self.ip == public_ip {
            self.key
        } else {
            0
        }
    }

    /// Kad >= 6 sends the contact's UDP key and a crypt-target client ID;
    /// Kad >= 2 uses an empty key, older nodes have no Kad2 packets.
    pub fn required_for_version(kad_version: u8) -> bool {
        kad_version >= KAD_VERSION_6_49A_BETA
    }

    pub fn supported_for_version(kad_version: u8) -> bool {
        kad_version >= KAD_VERSION_2_47A
    }
}

// ---------------------------------------------------------------------- notes --

/// Note payload tags from `Search.cpp:783-791` / `:983-1025`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Note {
    pub file_name: String,
    pub rating: Option<u8>,
    pub description: Option<String>,
    pub file_size: u64,
    pub source_ip: Option<u32>,
    pub source_port: Option<u16>,
}

/// `KADEMLIA2_PUBLISH_NOTES_REQ` payload: UInt128 target + UInt128 publisher
/// KadID + tags in the exact STORENOTES order.
pub fn build_notes_publish(target: KadId, publisher: KadId, note: &Note, kad_version: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(target.as_bytes());
    out.extend_from_slice(publisher.as_bytes());
    let mut tags = vec![KadTag::str_tag(TAG_FILENAME, &note.file_name)];
    if let Some(rating) = note.rating {
        if rating != 0 {
            tags.push(KadTag::uint_tag(TAG_FILERATING, rating as u64));
        }
    }
    if let Some(description) = &note.description {
        if !description.is_empty() {
            tags.push(KadTag::str_tag(TAG_DESCRIPTION, description));
        }
    }
    if kad_version >= KAD_VERSION_2_47A {
        tags.push(KadTag::uint_tag(TAG_FILESIZE, note.file_size));
    }
    write_tag_list(&mut out, &tags)?;
    Ok(out)
}

/// Parse a notes publish payload. Tag order is accepted as received (the
/// writer pins it); unknown tags are kept in `note.description` only when
/// they are recognized.
pub fn parse_notes_publish(bytes: &[u8]) -> Result<(KadId, KadId, Note)> {
    let mut reader = Reader::new(bytes);
    let target = reader.id()?;
    let publisher = reader.id()?;
    let tags = read_tag_list(&mut reader)?;
    if reader.remaining() != 0 {
        return Err(malformed("trailing bytes after notes publish packet"));
    }
    let mut note = Note::default();
    for tag in tags {
        match tag.name_id() {
            Some(TAG_FILENAME) => {
                if note.file_name.is_empty() {
                    note.file_name = tag.as_str().unwrap_or("").to_owned();
                }
            }
            Some(TAG_FILERATING) => {
                if let Some(v) = tag.as_uint() {
                    note.rating = Some(v as u8);
                }
            }
            Some(TAG_DESCRIPTION) => {
                if let Some(s) = tag.as_str() {
                    note.description = Some(truncate_utf16(s, MAX_FILE_COMMENT_LEN));
                }
            }
            Some(TAG_FILESIZE) => {
                if let Some(v) = tag.as_uint() {
                    note.file_size = v;
                }
            }
            Some(TAG_SOURCEIP) => {
                if let Some(v) = tag.as_uint() {
                    note.source_ip = Some(v as u32);
                }
            }
            Some(TAG_SOURCEPORT) => {
                if let Some(v) = tag.as_uint() {
                    note.source_port = Some(v as u16);
                }
            }
            _ => {}
        }
    }
    Ok((target, publisher, note))
}

/// `utf16_units`/`truncate_utf16` from `comments.rs`: `CString::Left(128)`
/// counts UTF-16 code units, never splitting a surrogate pair.
fn utf16_units(text: &str) -> usize {
    text.chars().map(|c| c.len_utf16()).sum()
}

fn truncate_utf16(text: &str, max_units: usize) -> String {
    if utf16_units(text) <= max_units {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let units = ch.len_utf16();
        if used + units > max_units {
            break;
        }
        out.push(ch);
        used += units;
    }
    out
}

/// `ProcessResultNotes` comment filter (`Search.cpp:993-1008`): the pipe
/// separated filters are lower-case and tested as substrings of both the
/// filename and the description. A hit discards the whole note.
pub fn comment_filtered(file_name: &str, description: Option<&str>, filter: &str) -> bool {
    if filter.is_empty() {
        return false;
    }
    let lower_name = file_name.to_lowercase();
    let lower_desc = description.map(|s| s.to_lowercase()).unwrap_or_default();
    filter.split('|').any(|term| {
        !term.is_empty()
            && (lower_name.contains(term) || lower_desc.contains(term))
    })
}

/// Apply the note filter of `ProcessResultNotes`: truncate the description to
/// `MAXFILECOMMENTLEN` and drop the note on a filter hit.
pub fn filter_note(note: Note, filter: &str) -> Option<Note> {
    if comment_filtered(&note.file_name, note.description.as_deref(), filter) {
        return None;
    }
    let mut note = note;
    note.description = note.description.map(|d| truncate_utf16(&d, MAX_FILE_COMMENT_LEN));
    Some(note)
}

/// `CSearchFile::UpdateFileRatingCommentAvail` (`SearchFile.cpp:319-346`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RatingAggregate {
    pub has_comment: bool,
    pub ratings: usize,
    /// 0..5 eMule rating (ROUND = floor(x + 0.5)).
    pub average: u8,
}

pub fn aggregate_notes(notes: &[Note], previous_rating: u8) -> RatingAggregate {
    let mut has_comment = false;
    let mut count = 0usize;
    let mut sum = 0u64;
    for note in notes {
        if note
            .description
            .as_ref()
            .map(|s| !s.is_empty())
            .unwrap_or(false)
        {
            has_comment = true;
        }
        if let Some(rating) = note.rating {
            if rating != 0 {
                count += 1;
                sum += rating as u64;
            }
        }
    }
    let average = if count == 0 {
        previous_rating
    } else {
        ((sum as f64 / count as f64).floor() as u64 + (((sum as f64 / count as f64).fract()) >= 0.5) as u64) as u8
    };
    RatingAggregate {
        has_comment,
        ratings: count,
        average,
    }
}

// ---------------------------------------------------------------------- spam --

/// Inputs of `CSearchList::DoSpamRating` (`SearchList.cpp:829-1111`) that this
/// module can evaluate without persistent search-list state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpamCandidate {
    pub file_id: KadId,
    pub file_name: String,
    pub file_size: u64,
    pub sources: u32,
    pub complete_sources: u32,
    pub availability: u32,
    pub file_type: String,
    /// True when the result came only from servers already known as spam.
    pub only_spam_servers: bool,
    /// True when the initial source client is a known spam source.
    pub known_spam_source: bool,
}

/// Learned characteristics kept by the caller (the persistent part of
/// `CSearchList::DoSpamRating`).
#[derive(Clone, Debug, Default)]
pub struct SpamFilter {
    pub known_hashes: Vec<KadId>,
    pub known_names: Vec<String>,
    pub known_sizes: Vec<u64>,
    pub spam_servers: Vec<u32>,
}

impl SpamFilter {
    /// Sum of the eMule hit weights (`SearchList.cpp:803-823`).
    pub fn score(&self, candidate: &SpamCandidate) -> u32 {
        let mut score = 0u32;
        let name = candidate.file_name.to_lowercase();
        if self.known_hashes.contains(&candidate.file_id) {
            score += SPAM_FILEHASH_HIT;
        }
        if self
            .known_names
            .iter()
            .any(|known| known.to_lowercase() == name)
        {
            score += SPAM_FULLNAME_HIT;
        } else if self.known_names.iter().any(|known| {
            let known = known.to_lowercase();
            !known.is_empty() && (name.contains(&known) || known.contains(&name))
        }) {
            let similar = self.known_names.iter().any(|known| {
                let known = known.to_lowercase();
                known.len() >= 5 && name.len() >= 5 && name.contains(&known)
            });
            score += if similar {
                SPAM_SIMILARNAME_HIT
            } else if name.len() >= 4 {
                SPAM_SIMILARNAME_NEARHIT
            } else {
                SPAM_SIMILARNAME_FARHIT
            };
        }
        // Similar size: +-5% but at most 5 MB.
        if self.known_sizes.iter().any(|known| {
            let diff = known.abs_diff(candidate.file_size);
            diff <= (known / 20).max(1) && diff <= 5 * 1024 * 1024
        }) {
            score += SPAM_SIMILARSIZE_HIT;
        }
        if candidate.availability > 100 && candidate.sources > 0 {
            score += SPAM_UDPSERVERRES_HIT;
            if candidate.complete_sources >= candidate.sources {
                score += SPAM_HEURISTIC_BASEHIT;
            }
            if self.spam_servers.is_empty() {
                score += SPAM_UDPSERVERRES_HIT; // high availability from one server, none from others
            }
        }
        if candidate.only_spam_servers {
            score += SPAM_ONLYUDPSPAMSERVERS_HIT;
        }
        if candidate.known_spam_source {
            score += SPAM_SOURCE_HIT;
        }
        // Heuristic: archive/program with a size between 0.1 and 10 MB.
        let archive_or_program = matches!(candidate.file_type.as_str(), "Pro" | "Arc" | "Iso")
            || {
                let lower = candidate.file_name.to_lowercase();
                lower.ends_with(".zip")
                    || lower.ends_with(".rar")
                    || lower.ends_with(".exe")
                    || lower.ends_with(".iso")
            };
        if archive_or_program && (100 * 1024..=10 * 1024 * 1024).contains(&candidate.file_size) {
            score = score.saturating_add(SPAM_HEURISTIC_MAXHIT);
        }
        score
    }
}

/// `CSearchFile::IsConsideredSpam` (`SearchFile.cpp:394-397`).
pub fn is_considered_spam(score: u32) -> bool {
    score >= SEARCH_SPAM_THRESHOLD
}

// ---------------------------------------------------------------------- tests --

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_hash_is_unnamespaced_md4() {
        assert_eq!(keyword_hash("abc").as_bytes(), &md4(b"abc"));
        assert_eq!(
            keyword_hash("abc").to_hex(),
            "a448017aaf21d8525fc10ae87aa6729d"
        );
        assert_ne!(keyword_hash("ABC"), keyword_hash("abc"));
    }

    #[test]
    fn tokenization_get_words_rules() {
        let words = get_words("The Quick Brown Fox Movie.mp4");
        assert_eq!(words, vec!["the", "quick", "brown", "fox", "movie"]);
        // "mp4" is the trailing 3-char/3-byte extension and gets dropped.
        let words = get_words("alpha beta gamma");
        assert_eq!(words, vec!["alpha", "beta", "gamma"]);
        // < 3 UTF-8 bytes is dropped; de-duplication moves the word to the back.
        let words = get_words("alpha beta ab alpha gamma");
        assert_eq!(words, vec!["beta", "alpha", "gamma"]);
        assert!(get_words(" ()[]{} ").is_empty());
        // Multi-byte characters count UTF-8 bytes, not characters.
        assert_eq!(get_words("冷 冷"), vec!["冷"]);
    }

    #[test]
    fn expression_tree_bytes_and_decode() {
        let expr = ExprNode::And(
            Box::new(ExprNode::String("hello world".to_owned())),
            Box::new(ExprNode::Numeric {
                name: vec![TAG_FILESIZE],
                op: NumericOp::GreaterEqual,
                value: NumericValue::U32(1024),
            }),
        );
        let mut out = Vec::new();
        expr.encode(&mut out).unwrap();
        let mut expected = vec![0x00, 0x00, 0x01];
        expected.extend_from_slice(&11u16.to_le_bytes());
        expected.extend_from_slice(b"hello world");
        expected.extend_from_slice(&[0x03]);
        expected.extend_from_slice(&1024u32.to_le_bytes());
        expected.extend_from_slice(&[0x03]);
        expected.extend_from_slice(&1u16.to_le_bytes());
        expected.extend_from_slice(&[TAG_FILESIZE]);
        assert_eq!(out, expected);
        assert_eq!(ExprNode::decode(&out).unwrap(), expr);

        // NOT is binary: left AND NOT right.
        let not_expr = ExprNode::Not(
            Box::new(ExprNode::String("a".to_owned())),
            Box::new(ExprNode::String("b".to_owned())),
        );
        let mut bytes = Vec::new();
        not_expr.encode(&mut bytes).unwrap();
        assert_eq!(bytes[..2], [0x00, 0x02]);
        assert_eq!(ExprNode::decode(&bytes).unwrap(), not_expr);

        let file = FileMeta {
            file_name: "hello world 2020.iso".to_owned(),
            file_size: 4096,
            ..Default::default()
        };
        assert!(expr.matches(&file));
        assert!(!ExprNode::String("gamma".to_owned()).matches(&file));

        // `iLevel >= 24` rejection of `CreateSearchExpressionTree`.
        let mut deep = ExprNode::String("x".to_owned());
        for _ in 0..MAX_EXPR_DEPTH {
            deep = ExprNode::And(Box::new(deep), Box::new(ExprNode::String("y".to_owned())));
        }
        let mut deep_bytes = Vec::new();
        assert!(matches!(
            deep.encode(&mut deep_bytes),
            Err(KadKeywordError::ExpressionTooDeep { .. })
        ));
    }

    #[test]
    fn publish_and_search_roundtrip() {
        let key = keyword_hash("movie");
        let file_id = keyword_hash("file.iso");
        let file = FileMeta {
            file_name: "Cool Movie.iso".to_owned(),
            file_size: 700_000_000,
            sources: 3,
            aich_hash: None,
            file_type: "Iso".to_owned(),
            media: MediaMeta::default(),
            tags: Vec::new(),
        };
        let tags = file.publish_tags(KAD_VERSION_6_49A_BETA).unwrap();
        assert_eq!(tags[0].name_id(), Some(TAG_FILENAME));
        assert_eq!(tags[1].name_id(), Some(TAG_FILESIZE));
        assert_eq!(tags[2].name_id(), Some(TAG_SOURCES));

        let payload = KeywordPublishPacket::build(
            key,
            &[KeywordPublishEntry {
                file_id,
                tags: tags.clone(),
            }],
        )
        .unwrap();
        let parsed = KeywordPublishPacket::parse(&payload).unwrap();
        assert_eq!(parsed.key, key);
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].file_id, file_id);
        assert_eq!(parsed.entries[0].tags, tags);
        let framed = frame(KADEMLIA2_PUBLISH_KEY_REQ, &payload).unwrap();
        assert_eq!(strip_frame(&framed).unwrap(), (KADEMLIA2_PUBLISH_KEY_REQ, payload.as_slice()));

        let request = KeywordSearchRequest {
            key,
            start_position: 5,
            expression: Some(ExprNode::String("movie".to_owned())),
        };
        let bytes = request.build(KAD_VERSION_6_49A_BETA).unwrap();
        // u16 start position is little-endian: 0x8005 -> [0x05, 0x80].
        assert_eq!(bytes[17] & 0x80, 0x80);
        assert_eq!(bytes[16] & 0x7F, 0x05);
        assert_eq!(KeywordSearchRequest::parse(&bytes, KAD_VERSION_6_49A_BETA).unwrap(), request);

        let legacy = KeywordSearchRequest {
            key,
            start_position: 0,
            expression: None,
        };
        let legacy_bytes = legacy.build(KAD_VERSION_2_47A).unwrap();
        assert_eq!(legacy_bytes[16], 0);
        assert_eq!(
            KeywordSearchRequest::parse(&legacy_bytes, KAD_VERSION_2_47A).unwrap(),
            legacy
        );
    }

    #[test]
    fn udp_key_version_semantics() {
        let key = UdpKey::new(0xDEAD_BEEF, 0x0A00_0001);
        assert_eq!(key.key_value(0x0A00_0001), 0xDEAD_BEEF);
        assert_eq!(key.key_value(0x0A00_0002), 0);
        assert!(!key.is_empty());
        assert!(UdpKey::empty().is_empty());
        assert!(UdpKey::required_for_version(KAD_VERSION_6_49A_BETA));
        assert!(!UdpKey::required_for_version(KAD_VERSION_3_47B));
        assert!(UdpKey::supported_for_version(KAD_VERSION_2_47A));
        assert!(!UdpKey::supported_for_version(1));
        assert!(is_responsible_for_key(keyword_hash("x"), keyword_hash("x"), false));
    }

    #[test]
    fn result_match_and_mismatch() {
        let good = KeywordAnswer {
            file_id: keyword_hash("a"),
            file: FileMeta {
                file_name: "Cool Movie 2020.iso".to_owned(),
                file_size: 4096,
                ..Default::default()
            },
            trust: 1.5,
            publish_info: None,
            availability: 4,
        };
        let bad_size = KeywordAnswer {
            file_id: keyword_hash("b"),
            file: FileMeta {
                file_name: "Cool Movie 2021.iso".to_owned(),
                file_size: 0,
                ..Default::default()
            },
            trust: 1.5,
            publish_info: None,
            availability: 4,
        };
        let bad_word = KeywordAnswer {
            file_id: keyword_hash("c"),
            file: FileMeta {
                file_name: "Unrelated file.iso".to_owned(),
                file_size: 4096,
                ..Default::default()
            },
            trust: 0.5,
            publish_info: None,
            availability: 4,
        };
        let words = get_words("cool movie");
        let matched = filter_keyword_answers(&[good.clone(), bad_size, bad_word], &words, None, 300);
        assert_eq!(matched, vec![good.clone()]);

        let expr = ExprNode::String("2020".to_owned());
        assert_eq!(
            filter_keyword_answers(&[good.clone()], &words, Some(&expr), 300).len(),
            1
        );
        let no_match = ExprNode::String("1999".to_owned());
        assert!(filter_keyword_answers(&[good], &words, Some(&no_match), 300).is_empty());
    }

    #[test]
    fn notes_integration_and_spam_filter() {
        let target = keyword_hash("file.iso");
        let publisher = keyword_hash("publisher");
        let note = Note {
            file_name: "Cool Movie.iso".to_owned(),
            rating: Some(4),
            description: Some("Great quality".to_owned()),
            file_size: 100_000,
            ..Default::default()
        };
        let bytes = build_notes_publish(target, publisher, &note, KAD_VERSION_3_47B).unwrap();
        let (t, p, parsed) = parse_notes_publish(&bytes).unwrap();
        assert_eq!(t, target);
        assert_eq!(p, publisher);
        assert_eq!(parsed, note);
        // STORENOTES tag order: FILENAME, FILERATING, DESCRIPTION, FILESIZE.
        let count = bytes[32];
        assert_eq!(count, 4);
        let mut cursor = 33usize;
        for expected in [TAG_FILENAME, TAG_FILERATING, TAG_DESCRIPTION, TAG_FILESIZE] {
            let expected_type = match expected {
                TAG_FILENAME | TAG_DESCRIPTION => TAGTYPE_STRING,
                TAG_FILERATING => TAGTYPE_UINT8,
                TAG_FILESIZE => TAGTYPE_UINT32,
                _ => unreachable!(),
            };
            assert_eq!(bytes[cursor], expected_type);
            cursor += 1;
            let name_len = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]) as usize;
            cursor += 2;
            assert_eq!(bytes[cursor..cursor + name_len], [expected]);
            cursor += name_len;
            match expected {
                TAG_FILENAME | TAG_DESCRIPTION => {
                    let value_len = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]) as usize;
                    cursor += 2 + value_len;
                }
                TAG_FILERATING => cursor += 1,
                TAG_FILESIZE => cursor += 4,
                _ => unreachable!(),
            }
        }

        assert!(comment_filtered("spam movie", Some("bad"), "good|bad"));
        assert!(filter_note(note.clone(), "great").is_none());
        let aggregated = aggregate_notes(&[parsed.clone()], 0);
        assert_eq!(aggregated.ratings, 1);
        assert_eq!(aggregated.average, 4);
        assert!(aggregated.has_comment);
        let no_ratings = aggregate_notes(
            &[Note {
                rating: None,
                ..parsed.clone()
            }],
            3,
        );
        assert_eq!(no_ratings.average, 3);

        let filter = SpamFilter {
            known_hashes: vec![keyword_hash("known")],
            known_names: vec!["Fake Movie".to_owned()],
            known_sizes: vec![2 * 1024 * 1024],
            spam_servers: Vec::new(),
        };
        let candidate = SpamCandidate {
            file_id: keyword_hash("known"),
            file_name: "Fake Movie.exe".to_owned(),
            file_size: 2 * 1024 * 1024,
            sources: 50,
            complete_sources: 50,
            availability: 500,
            file_type: "Pro".to_owned(),
            only_spam_servers: false,
            known_spam_source: false,
        };
        let score = filter.score(&candidate);
        assert!(is_considered_spam(score));
        assert!(!is_considered_spam(0));
    }

    #[test]
    fn truncated_packets_are_rejected() {
        assert!(matches!(
            KeywordPublishPacket::parse(&[0u8; 17]),
            Err(KadKeywordError::Truncated { .. })
        ));
        assert!(matches!(
            KeywordSearchRequest::parse(&[0u8; 17], KAD_VERSION_6_49A_BETA),
            Err(KadKeywordError::Truncated { .. })
        ));
        assert!(matches!(
            ExprNode::decode(&[0x00, 0x00]),
            Err(KadKeywordError::Truncated { .. })
        ));
        let mut note_bytes = build_notes_publish(
            keyword_hash("a"),
            keyword_hash("b"),
            &Note {
                file_name: "name".to_owned(),
                ..Default::default()
            },
            KAD_VERSION_2_47A,
        )
        .unwrap();
        note_bytes.truncate(34); // count + type but no name
        assert!(matches!(
            parse_notes_publish(&note_bytes),
            Err(KadKeywordError::Truncated { .. })
        ));
    }

    #[test]
    fn search_result_roundtrip_and_fragments() {
        let source = keyword_hash("source");
        let key = keyword_hash("movie");
        let answer = KeywordAnswer {
            file_id: keyword_hash("file"),
            file: FileMeta {
                file_name: "Movie.iso".to_owned(),
                file_size: 1024,
                ..Default::default()
            },
            trust: 1.0,
            publish_info: None,
            availability: 1,
        };
        let payload = KeywordSearchResult::build(source, key, &[answer.clone()]).unwrap();
        let parsed = KeywordSearchResult::parse(&payload).unwrap();
        assert_eq!(parsed.source, source);
        assert_eq!(parsed.key, key);
        assert_eq!(parsed.answers[0].file_id, answer.file_id);
        let fragments = KeywordSearchResult::build_fragments(
            source,
            key,
            &[answer],
            UDP_KAD_MAXFRAGMENT,
            KAD_VERSION_6_49A_BETA,
        )
        .unwrap();
        assert_eq!(fragments.len(), 1);
        assert_eq!(fragments[0], payload);
    }
}
