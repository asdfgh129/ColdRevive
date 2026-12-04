//! P1-01 — remote shared-file browsing codec, 1:1 with eMule 0.60d.
//!
//! # Source baseline (read-only)
//! `D:/Source/eMule0.60d-Sources/srchybrid/`:
//! - `Opcodes.h:215-241` — `OP_ASKSHAREDFILES 0x4A`, `OP_ASKSHAREDFILESANSWER 0x4B`,
//!   `OP_ASKSHAREDDIRS 0x5D`, `OP_ASKSHAREDFILESDIR 0x5E`, `OP_ASKSHAREDDIRSANS 0x5F`,
//!   `OP_ASKSHAREDFILESDIRANS 0x60`, `OP_ASKSHAREDDENIEDANS 0x61`, and the two
//!   pseudo-directory strings.
//! - `Opcodes.h:322-456` — `FT_*` special tag names and `TAGTYPE_*` values.
//! - `ListenSocket.cpp:703-888` — receive/send switch: null requests, `WriteUInt32(count)`,
//!   `WriteString(directory, unicode)`, denied answer, and the accept/deny gate.
//! - `BaseClient.cpp::SendSharedDirectories (2997-3035)` — directory answer layout and
//!   insertion order of pseudo directories.
//! - `BaseClient.cpp::ProcessSharedFileList (1840-1846)` — answer payload is handed to
//!   `CSearchList::ProcessSearchAnswer` after the directory string is consumed.
//! - `SharedFileList.cpp::CreateOfferedFilePacket (918-1115)` — per-file layout:
//!   `WriteHash16`, `WriteUInt32(client ID)`, `WriteUInt16(port)`, `WriteUInt32(tag count)`,
//!   then tags in source order (filename, size, rating, type, format, media).
//! - `SharedFileList.cpp::GetPseudoDirName / GetDirNameByPseudo (1760-1828)` — client-side
//!   directory names are pseudonyms; the requester must echo them verbatim.
//! - `Packets.cpp::CTag::CTag(CFileDataIO*, bool) (434-512)`,
//!   `CTag::WriteNewEd2kTag (550-641)`, `CTag::WriteTagToFile (643-680)` — tag read/write.
//! - `SafeFile.cpp::CFileDataIO::ReadString / WriteString (72-116, 171-194)` — strings are
//!   `<len u16><raw bytes>`; bytes are UTF-8 when the peer supports Unicode.
//!
//! # Wire formats (payload only; the opcode is frame byte 0)
//! ```text
//! 0x4A AskSharedFiles          = (null)
//! 0x4B AskSharedFilesAnswer    = <count u32>(<hash16><client id u32><port u16><tag count u32><tag>...)[count]
//! 0x5D AskSharedDirs           = (null)
//! 0x5E AskSharedFilesDir       = <len u16><directory bytes>
//! 0x5F AskSharedDirsAnswer     = <count u32>(<len u16><directory bytes>)[count]
//! 0x60 AskSharedFilesDirAnswer = <len u16><directory bytes><count u32>(<file entry>)[count]
//! 0x61 AskSharedDeniedAnswer   = (null)
//! ```
//! All integers are little-endian (eMule `WriteUInt*` on x86). Strings are raw bytes:
//! callers supply the peer's encoding (UTF-8 when Unicode support was negotiated).
//!
//! # Tags
//! `WriteNewEd2kTag` writes `<type u8><name>` then the value. A special (numeric)
//! name is `type | 0x80` followed by one name byte; a textual name is the plain
//! type followed by `<name len u16><name bytes>`. String values of 1..=16 bytes use
//! `TAGTYPE_STR1..TAGTYPE_STR16` (0x11..0x20) with no length prefix; longer values
//! use `TAGTYPE_STRING` (0x02) with `<len u16>`. `TAGTYPE_UINT64` values are narrowed
//! to the smallest fitting 8/16/32/64-bit type; fixed `Uint8/16/32` values keep their
//! width. `WriteTagToFile` (classic) always writes the declared type and a u16 name
//! length; both forms are accepted by the decoder, as in `CTag::CTag(CFileDataIO*, bool)`.
//!
//! # Pseudo directories
//! `!Incomplete Files` (`OP_INCOMPLETE_SHARED_FILES`) selects part files from the
//! download queue; `!Other` (`OP_OTHER_SHARED_FILES`) selects single shared files
//! outside any shared directory. They are protocol identifiers, not paths. Ordinary
//! directories are pseudonyms produced by `GetPseudoDirName`: only the path below the
//! highest shared directory is revealed, with `_2`, `_3`, ... appended for uniqueness.
//! `GetDirNameByPseudo` maps an incoming pseudonym back locally; the answering side
//! echoes the *received* string unchanged (`ListenSocket.cpp:811`), and the receiving
//! side strips one trailing separator (`PathRemoveBackslash`, line 870).
//!
//! # Scope
//! Pure payload codec plus a passive serve-side policy value object: no sockets and
//! no local filesystem. [`SharedBrowseConfig`] only describes what an owning stack
//! should answer; this module never opens a connection. The denial response is
//! decoded as a typed marker, not as a list.

use std::fmt;

pub type Hash16 = [u8; 16];

pub const OP_ASKSHAREDFILES: u8 = 0x4A;
pub const OP_ASKSHAREDFILESANSWER: u8 = 0x4B;
pub const OP_ASKSHAREDDIRS: u8 = 0x5D;
pub const OP_ASKSHAREDFILESDIR: u8 = 0x5E;
pub const OP_ASKSHAREDDIRSANS: u8 = 0x5F;
pub const OP_ASKSHAREDFILESDIRANS: u8 = 0x60;
pub const OP_ASKSHAREDDENIEDANS: u8 = 0x61;

pub const OP_INCOMPLETE_SHARED_FILES: &str = "!Incomplete Files";
pub const OP_OTHER_SHARED_FILES: &str = "!Other";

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

pub const FT_FILENAME: u8 = 0x01;
pub const FT_FILESIZE: u8 = 0x02;
pub const FT_FILETYPE: u8 = 0x03;
pub const FT_FILEFORMAT: u8 = 0x04;
pub const FT_FILESIZE_HI: u8 = 0x3A;
pub const FT_MEDIA_LENGTH: u8 = 0xD3;
pub const FT_MEDIA_BITRATE: u8 = 0xD4;
pub const FT_MEDIA_CODEC: u8 = 0xD5;
pub const FT_FILERATING: u8 = 0xF7;

/// eMule `Preferences.h:21-25` `ViewShareFiles` (`SeeShare`) values.
///
/// Only the two arms that were actually observed on 209 eMule 0.60d are modelled
/// here. `vsfaFriends` is deliberately absent: without a real friend list it
/// cannot be honoured, and pretending it were `Everybody` would leak shares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareVisibility {
    /// `SeeShare=2` (`vsfaNobody`). On the wire: `0x4A -> 0x4B` with count 0,
    /// `0x5D/0x5E -> 0x61`. This asymmetry is taken from the 2026-12-03 A/B.
    Nobody = 2,
    /// `SeeShare=0` (`vsfaEverybody`): answer with the real share list.
    Everybody = 0,
}

/// Passive serve-side answer policy for `OP_ASKSHARED*`.
///
/// The owning stack decides when a connection is allowed; this value only
/// carries the preference and the identity fields that eMule writes into every
/// `0x4B`/`0x60` file entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedBrowseConfig {
    pub visibility: ShareVisibility,
    /// Client ID written into offered-file entries (not the server's LowID
    /// marker unless the caller explicitly chooses that value).
    pub local_client_id: u32,
    pub local_tcp_port: u16,
}

impl SharedBrowseConfig {
    pub fn new(visibility: ShareVisibility, local_client_id: u32, local_tcp_port: u16) -> Self {
        Self {
            visibility,
            local_client_id,
            local_tcp_port,
        }
    }
}

impl Default for SharedBrowseConfig {
    fn default() -> Self {
        Self::new(ShareVisibility::Nobody, 0, 0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A fixed field or a length-prefixed field ran past the end of the payload.
    Truncated(&'static str),
    /// The declared count cannot fit in the bytes that remain.
    CountMismatch { declared: u32, remaining: usize },
    /// More bytes remained after the last counted element.
    TrailingBytes(usize),
    /// A string/tag name/value exceeded the u16 length field.
    StringTooLong { len: usize, max: usize },
    /// An element count exceeded u32.
    CountOverflow,
    /// Null (zero-length) payload carried bytes.
    UnexpectedPayload(usize),
    /// Tag type is not one of the eMule 0.60d types handled by `CTag`.
    UnknownTagType(u8),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Truncated(field) => write!(f, "truncated payload while reading {field}"),
            Error::CountMismatch { declared, remaining } => {
                write!(f, "declared count {declared} exceeds {remaining} remaining bytes")
            }
            Error::TrailingBytes(n) => write!(f, "{n} trailing bytes after counted elements"),
            Error::StringTooLong { len, max } => write!(f, "string length {len} exceeds {max}"),
            Error::CountOverflow => write!(f, "element count exceeds u32"),
            Error::UnexpectedPayload(n) => write!(f, "null payload carried {n} bytes"),
            Error::UnknownTagType(t) => write!(f, "unknown tag type 0x{t:02X}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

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
        let slice = self.buf.get(self.pos..end).ok_or(Error::Truncated(field))?;
        self.pos = end;
        Ok(slice)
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

    fn finish(self) -> Result<()> {
        if self.remaining() == 0 {
            Ok(())
        } else {
            Err(Error::TrailingBytes(self.remaining()))
        }
    }
}

fn u32_len(n: usize) -> Result<u32> {
    u32::try_from(n).map_err(|_| Error::CountOverflow)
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

/// `CTag::m_uName`: either a special one-byte name (0x80 flag on the type byte) or a
/// textual name with a u16 length prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagName {
    Special(u8),
    Text(Vec<u8>),
}

/// Payload of an eMule tag. Integer widths are the widths actually written on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagValue {
    String(Vec<u8>),
    Uint8(u8),
    Uint16(u16),
    Uint32(u32),
    /// Narrowed to the smallest fitting width by `WriteNewEd2kTag`.
    Uint64(u64),
    /// Raw IEEE-754 bits; `CTag` reads four bytes without interpreting them.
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
    pub fn special(name: u8, value: TagValue) -> Self {
        Tag { name: TagName::Special(name), value }
    }

    pub fn named(name: &[u8], value: TagValue) -> Self {
        Tag { name: TagName::Text(name.to_vec()), value }
    }

    pub fn filename(name: &[u8]) -> Self {
        Self::special(FT_FILENAME, TagValue::String(name.to_vec()))
    }

    /// `CTag(FT_FILESIZE, uint32)` — non-large-file form.
    pub fn filesize_u32(size: u32) -> Self {
        Self::special(FT_FILESIZE, TagValue::Uint32(size))
    }

    /// `CTag(FT_FILESIZE, uint64, true)` — large-file form; narrowed on write.
    pub fn filesize_u64(size: u64) -> Self {
        Self::special(FT_FILESIZE, TagValue::Uint64(size))
    }

    pub fn filetype(name: &[u8]) -> Self {
        Self::special(FT_FILETYPE, TagValue::String(name.to_vec()))
    }

    pub fn fileformat(name: &[u8]) -> Self {
        Self::special(FT_FILEFORMAT, TagValue::String(name.to_vec()))
    }

    /// eMule scales the rating by `255 / 5` before putting it into a `uint32` tag.
    pub fn filerating(scaled: u32) -> Self {
        Self::special(FT_FILERATING, TagValue::Uint32(scaled))
    }

    fn wire_value(&self) -> Result<(u8, Vec<u8>)> {
        match &self.value {
            TagValue::String(s) if (1..=16).contains(&s.len()) => {
                Ok((TAGTYPE_STR1 + s.len() as u8 - 1, s.clone()))
            }
            TagValue::String(s) => {
                if s.len() > u16::MAX as usize {
                    return Err(Error::StringTooLong { len: s.len(), max: u16::MAX as usize });
                }
                let mut body = Vec::with_capacity(2 + s.len());
                body.extend_from_slice(&(s.len() as u16).to_le_bytes());
                body.extend_from_slice(s);
                Ok((TAGTYPE_STRING, body))
            }
            TagValue::Uint8(v) => Ok((TAGTYPE_UINT8, vec![*v])),
            TagValue::Uint16(v) => Ok((TAGTYPE_UINT16, v.to_le_bytes().to_vec())),
            TagValue::Uint32(v) => Ok((TAGTYPE_UINT32, v.to_le_bytes().to_vec())),
            TagValue::Uint64(v) => {
                if *v <= u8::MAX as u64 {
                    Ok((TAGTYPE_UINT8, vec![*v as u8]))
                } else if *v <= u16::MAX as u64 {
                    Ok((TAGTYPE_UINT16, (*v as u16).to_le_bytes().to_vec()))
                } else if *v <= u32::MAX as u64 {
                    Ok((TAGTYPE_UINT32, (*v as u32).to_le_bytes().to_vec()))
                } else {
                    Ok((TAGTYPE_UINT64, v.to_le_bytes().to_vec()))
                }
            }
            TagValue::Float32(bits) => Ok((TAGTYPE_FLOAT32, bits.to_le_bytes().to_vec())),
            TagValue::Hash16(h) => Ok((TAGTYPE_HASH, h.to_vec())),
            TagValue::Blob(b) => {
                let mut body = Vec::with_capacity(4 + b.len());
                body.extend_from_slice(&u32_len(b.len())?.to_le_bytes());
                body.extend_from_slice(b);
                Ok((TAGTYPE_BLOB, body))
            }
        }
    }

    /// `CTag::WriteNewEd2kTag` — used for client-to-client shares since eMule 0.42.7.
    pub fn encode_new(&self, out: &mut Vec<u8>) -> Result<()> {
        let (ty, body) = self.wire_value()?;
        match &self.name {
            TagName::Special(id) => {
                out.push(ty | 0x80);
                out.push(*id);
            }
            TagName::Text(name) => {
                if name.len() > u16::MAX as usize {
                    return Err(Error::StringTooLong { len: name.len(), max: u16::MAX as usize });
                }
                out.push(ty);
                out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                out.extend_from_slice(name);
            }
        }
        out.extend_from_slice(&body);
        Ok(())
    }

    /// `CTag::WriteTagToFile` — classic form kept for old peers.
    pub fn encode_classic(&self, out: &mut Vec<u8>) -> Result<()> {
        let (ty, body) = self.wire_value()?;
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

    pub fn encode_new_bytes(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.encode_new(&mut out)?;
        Ok(out)
    }

    fn decode(c: &mut Cursor<'_>) -> Result<Self> {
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
            TAGTYPE_FLOAT32 => TagValue::Float32(c.u32("tag float32")?),
            TAGTYPE_HASH => TagValue::Hash16({
                let mut h = [0u8; 16];
                h.copy_from_slice(c.take(16, "tag hash16")?);
                h
            }),
            TAGTYPE_BLOB => {
                let len = c.u32("tag blob length")? as usize;
                TagValue::Blob(c.take(len, "tag blob")?.to_vec())
            }
            TAGTYPE_STR1..=TAGTYPE_STR16 => {
                let len = (ty - TAGTYPE_STR1 + 1) as usize;
                TagValue::String(c.take(len, "tag inline string")?.to_vec())
            }
            other => return Err(Error::UnknownTagType(other)),
        };
        Ok(Tag { name, value })
    }
}

/// Decode exactly one tag (new-ed2k or classic form); trailing bytes are an error.
pub fn decode_tag(bytes: &[u8]) -> Result<Tag> {
    let mut c = Cursor::new(bytes);
    let tag = Tag::decode(&mut c)?;
    c.finish()?;
    Ok(tag)
}

/// One `<HASH 16><ID 4><PORT 2><tag count 4><tags...>` record from
/// `CreateOfferedFilePacket`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedFileEntry {
    pub hash: Hash16,
    /// Client ID as written by `WriteUInt32`; `0xFBFBFBFB`/`0xFCFCFCFC` are the
    /// server-published complete/incomplete markers, otherwise the peer's ID.
    pub client_id: u32,
    pub port: u16,
    pub tags: Vec<Tag>,
}

impl SharedFileEntry {
    pub fn new(hash: Hash16, client_id: u32, port: u16, tags: Vec<Tag>) -> Self {
        SharedFileEntry { hash, client_id, port, tags }
    }

    /// Minimal entry with the mandatory `FT_FILENAME` and `FT_FILESIZE` tags.
    pub fn with_name(hash: Hash16, client_id: u32, port: u16, name: &[u8], size: u32) -> Self {
        Self::new(hash, client_id, port, vec![Tag::filename(name), Tag::filesize_u32(size)])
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

    /// Combines `FT_FILESIZE` with `FT_FILESIZE_HI` when both are present.
    pub fn file_size(&self) -> Option<u64> {
        let lo = match &self.first(FT_FILESIZE)?.value {
            TagValue::Uint8(v) => *v as u64,
            TagValue::Uint16(v) => *v as u64,
            TagValue::Uint32(v) => *v as u64,
            TagValue::Uint64(v) => *v,
            _ => return None,
        };
        let hi = match self.first(FT_FILESIZE_HI).map(|t| &t.value) {
            Some(TagValue::Uint32(v)) => *v as u64,
            Some(TagValue::Uint16(v)) => *v as u64,
            Some(TagValue::Uint8(v)) => *v as u64,
            _ => 0,
        };
        Some(lo | (hi << 32))
    }

    fn encode(&self, out: &mut Vec<u8>) -> Result<()> {
        out.extend_from_slice(&self.hash);
        out.extend_from_slice(&self.client_id.to_le_bytes());
        out.extend_from_slice(&self.port.to_le_bytes());
        out.extend_from_slice(&u32_len(self.tags.len())?.to_le_bytes());
        for tag in &self.tags {
            tag.encode_new(out)?;
        }
        Ok(())
    }

    /// Minimum bytes of an entry: hash16 + id4 + port2 + tag count4.
    const MIN_LEN: usize = 26;

    fn decode(c: &mut Cursor<'_>) -> Result<Self> {
        let hash = {
            let mut h = [0u8; 16];
            h.copy_from_slice(c.take(16, "file hash")?);
            h
        };
        let client_id = c.u32("file client id")?;
        let port = c.u16("file port")?;
        let count = c.u32("file tag count")?;
        let tags = parse_tags(c, count)?;
        Ok(SharedFileEntry { hash, client_id, port, tags })
    }
}

fn parse_tags(c: &mut Cursor<'_>, count: u32) -> Result<Vec<Tag>> {
    if count as usize > c.remaining() / 3 {
        return Err(Error::CountMismatch { declared: count, remaining: c.remaining() });
    }
    let mut tags = Vec::with_capacity(count as usize);
    for _ in 0..count {
        tags.push(Tag::decode(c)?);
    }
    Ok(tags)
}

fn parse_entries(c: &mut Cursor<'_>, count: u32) -> Result<Vec<SharedFileEntry>> {
    if count as usize > c.remaining() / SharedFileEntry::MIN_LEN {
        return Err(Error::CountMismatch { declared: count, remaining: c.remaining() });
    }
    let mut entries = Vec::with_capacity(count as usize);
    for _ in 0..count {
        entries.push(SharedFileEntry::decode(c)?);
    }
    Ok(entries)
}

fn parse_dirs(c: &mut Cursor<'_>, count: u32) -> Result<Vec<Vec<u8>>> {
    if count as usize > c.remaining() / 2 {
        return Err(Error::CountMismatch { declared: count, remaining: c.remaining() });
    }
    let mut dirs = Vec::with_capacity(count as usize);
    for _ in 0..count {
        dirs.push(read_string(c)?);
    }
    Ok(dirs)
}

/// Frame helper: eMule packets begin with a one-byte opcode.
pub fn wrap_packet(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + payload.len());
    out.push(opcode);
    out.extend_from_slice(payload);
    out
}

/// `OP_ASKSHAREDFILES` / `OP_ASKSHAREDDIRS` / `OP_ASKSHAREDDENIEDANS` payload: null.
pub fn ask_shared_files_request() -> Vec<u8> {
    Vec::new()
}

pub fn ask_shared_dirs_request() -> Vec<u8> {
    Vec::new()
}

/// `OP_ASKSHAREDFILESDIR` payload: `<len u16><directory bytes>`.
pub fn ask_shared_files_dir_request(directory: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(2 + directory.len());
    write_string(&mut out, directory)?;
    Ok(out)
}

/// Answering side of [`ask_shared_files_dir_request`]: the raw directory bytes
/// as received, without the trailing-separator normalisation the requester may
/// apply later (`ListenSocket.cpp:811` echoes the incoming string unchanged).
pub fn parse_ask_shared_files_dir(payload: &[u8]) -> Result<Vec<u8>> {
    let mut c = Cursor::new(payload);
    let dir = read_string(&mut c)?;
    c.finish()?;
    Ok(dir)
}

/// `OP_ASKSHAREDDENIEDANS` payload: null.
pub fn denied_answer() -> Vec<u8> {
    Vec::new()
}

pub fn parse_denied_answer(payload: &[u8]) -> Result<()> {
    if payload.is_empty() {
        Ok(())
    } else {
        Err(Error::UnexpectedPayload(payload.len()))
    }
}

/// `OP_ASKSHAREDFILESANSWER` payload.
pub fn shared_files_answer(entries: &[SharedFileEntry]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(&u32_len(entries.len())?.to_le_bytes());
    for entry in entries {
        entry.encode(&mut out)?;
    }
    Ok(out)
}

pub fn parse_shared_files_answer(payload: &[u8]) -> Result<Vec<SharedFileEntry>> {
    let mut c = Cursor::new(payload);
    let count = c.u32("file count")?;
    let entries = parse_entries(&mut c, count)?;
    c.finish()?;
    Ok(entries)
}

/// `OP_ASKSHAREDDIRSANS` payload.
pub fn shared_dirs_answer(directories: &[Vec<u8>]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(&u32_len(directories.len())?.to_le_bytes());
    for dir in directories {
        write_string(&mut out, dir)?;
    }
    Ok(out)
}

pub fn parse_shared_dirs_answer(payload: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut c = Cursor::new(payload);
    let count = c.u32("directory count")?;
    let dirs = parse_dirs(&mut c, count)?;
    c.finish()?;
    Ok(dirs)
}

/// Parsed `OP_ASKSHAREDFILESDIRANS` payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedFilesInDir {
    /// The directory string as sent by the peer (echoed verbatim by the sender).
    pub directory: Vec<u8>,
    pub entries: Vec<SharedFileEntry>,
}

/// `OP_ASKSHAREDFILESDIRANS` payload.
pub fn shared_files_dir_answer(directory: &[u8], entries: &[SharedFileEntry]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(2 + directory.len() + 4);
    write_string(&mut out, directory)?;
    out.extend_from_slice(&u32_len(entries.len())?.to_le_bytes());
    for entry in entries {
        entry.encode(&mut out)?;
    }
    Ok(out)
}

pub fn parse_shared_files_dir_answer(payload: &[u8]) -> Result<SharedFilesInDir> {
    let mut c = Cursor::new(payload);
    let directory = read_string(&mut c)?;
    let count = c.u32("file count")?;
    let entries = parse_entries(&mut c, count)?;
    c.finish()?;
    Ok(SharedFilesInDir { directory, entries })
}

/// True for the two protocol pseudo directories, never for a real path.
pub fn is_pseudo_dir(directory: &[u8]) -> bool {
    directory == OP_INCOMPLETE_SHARED_FILES.as_bytes()
        || directory == OP_OTHER_SHARED_FILES.as_bytes()
}

/// `PathRemoveBackslash` (`ListenSocket.cpp:870`) applied to a received directory.
pub fn remove_trailing_separator(directory: &mut Vec<u8>) {
    if matches!(directory.last(), Some(b'\\' | b'/')) {
        directory.pop();
    }
}

/// `Path::parent` equivalent on the raw path bytes eMule puts in `FT_FILENAME`.
/// A file with no separator belongs to the single "incoming" bucket used by
/// the serve harness; it is not a claim about the real local filesystem.
pub fn directory_of(name: &[u8]) -> Vec<u8> {
    let cut = name
        .iter()
        .rposition(|b| matches!(b, b'\\' | b'/'))
        .map(|i| i + 1);
    match cut {
        Some(end) if end > 1 && end < name.len() => name[..end - 1].to_vec(),
        _ => b"incoming".to_vec(),
    }
}

/// Build one `0x4B`/`0x60` file entry for a locally served file.
///
/// eMule writes `FT_FILESIZE` as u32 plus `FT_FILESIZE_HI` for >4 GiB files
/// (`SharedFileList.cpp::CreateOfferedFilePacket`). Emitting both for large
/// sizes keeps this codec consistent with the I64 work without pretending
/// the size fits in 32 bits.
pub fn local_file_entry(
    hash: Hash16,
    client_id: u32,
    port: u16,
    name: &[u8],
    size: u64,
) -> Result<SharedFileEntry> {
    let mut tags = vec![Tag::filename(name)];
    tags.push(Tag::filesize_u32(size as u32));
    if size > u32::MAX as u64 {
        tags.push(Tag::special(FT_FILESIZE_HI, TagValue::Uint32((size >> 32) as u32)));
    }
    Ok(SharedFileEntry::new(hash, client_id, port, tags))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(seed: u8, name: &[u8], size: u32) -> SharedFileEntry {
        SharedFileEntry::with_name(
            [seed; 16],
            0x0A00_0001 + seed as u32,
            4662 + seed as u16,
            name,
            size,
        )
    }

    fn tag_count(entry: &SharedFileEntry) -> u32 {
        entry.tags.len() as u32
    }

    #[test]
    fn empty_directory_answer_has_u32_zero_count() {
        let dir = b"Movies";
        let payload = shared_files_dir_answer(dir, &[]).unwrap();
        let mut expected = 6u16.to_le_bytes().to_vec();
        expected.extend_from_slice(dir);
        expected.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(payload, expected);

        let parsed = parse_shared_files_dir_answer(&payload).unwrap();
        assert_eq!(parsed.directory, dir);
        assert!(parsed.entries.is_empty());

        // Empty directory list is equally valid (count u32 = 0).
        let dirs = shared_dirs_answer(&[]).unwrap();
        assert_eq!(dirs, 0u32.to_le_bytes());
        assert!(parse_shared_dirs_answer(&dirs).unwrap().is_empty());
    }

    #[test]
    fn multiple_files_roundtrip_with_source_tag_order() {
        let files = vec![
            entry(1, b"alpha.iso", 1_234),
            entry(2, b"beta.bin", 9_999),
            entry(3, b"gamma.mp3", 0),
        ];
        let payload = shared_files_answer(&files).unwrap();
        assert_eq!(&payload[..4], &3u32.to_le_bytes());

        let parsed = parse_shared_files_answer(&payload).unwrap();
        assert_eq!(parsed, files);
        assert_eq!(parsed[0].file_name(), Some(&b"alpha.iso"[..]));
        assert_eq!(parsed[0].file_size(), Some(1_234));
        assert_eq!(parsed[1].client_id, 0x0A00_0001 + 2);
        assert_eq!(parsed[1].port, 4664);
        assert_eq!(tag_count(&parsed[2]), 2);

        // Tag count sits at 22..26 of the first entry (after hash16 + id4 + port2).
        assert_eq!(&payload[4 + 22..4 + 26], &2u32.to_le_bytes());
        // Source order: FT_FILENAME first, FT_FILESIZE second.
        let str_type = TAGTYPE_STR1 + b"alpha.iso".len() as u8 - 1;
        assert_eq!(&payload[4 + 26..4 + 28], &[str_type | 0x80, FT_FILENAME]);
    }

    #[test]
    fn pseudo_directory_requests_and_answers() {
        let incomplete = ask_shared_files_dir_request(OP_INCOMPLETE_SHARED_FILES.as_bytes()).unwrap();
        let mut expected = 17u16.to_le_bytes().to_vec();
        expected.extend_from_slice(OP_INCOMPLETE_SHARED_FILES.as_bytes());
        assert_eq!(incomplete, expected);

        let other = ask_shared_files_dir_request(OP_OTHER_SHARED_FILES.as_bytes()).unwrap();
        assert_eq!(&other[..2], &6u16.to_le_bytes());
        assert_eq!(&other[2..], OP_OTHER_SHARED_FILES.as_bytes());
        assert!(is_pseudo_dir(&other[2..]));
        assert!(is_pseudo_dir(&incomplete[2..]));
        assert!(!is_pseudo_dir(b"Movies"));

        // The directory string is echoed byte-for-byte, even for pseudo dirs.
        let dirs = vec![
            b"Movies".to_vec(),
            OP_INCOMPLETE_SHARED_FILES.as_bytes().to_vec(),
            OP_OTHER_SHARED_FILES.as_bytes().to_vec(),
        ];
        let answer = shared_dirs_answer(&dirs).unwrap();
        assert_eq!(parse_shared_dirs_answer(&answer).unwrap(), dirs);

        let in_dir = shared_files_dir_answer(OP_INCOMPLETE_SHARED_FILES.as_bytes(), &[entry(9, b"part.dat", 7)]).unwrap();
        let parsed = parse_shared_files_dir_answer(&in_dir).unwrap();
        assert_eq!(parsed.directory, OP_INCOMPLETE_SHARED_FILES.as_bytes());
        assert_eq!(parsed.entries.len(), 1);

        let mut with_slash = b"Movies\\".to_vec();
        remove_trailing_separator(&mut with_slash);
        assert_eq!(with_slash, b"Movies");
    }

    #[test]
    fn denied_answer_is_null_payload() {
        assert!(denied_answer().is_empty());
        assert!(ask_shared_files_request().is_empty());
        assert!(ask_shared_dirs_request().is_empty());
        assert_eq!(wrap_packet(OP_ASKSHAREDDENIEDANS, &[]), vec![0x61]);
        assert!(parse_denied_answer(&[]).is_ok());
        assert_eq!(parse_denied_answer(&[0]), Err(Error::UnexpectedPayload(1)));
    }

    #[test]
    fn truncated_payloads_are_rejected() {
        let files = [entry(1, b"alpha.iso", 1_234)];
        let full = shared_files_dir_answer(b"Movies", &files).unwrap();
        for n in 0..full.len() {
            let err = parse_shared_files_dir_answer(&full[..n]).unwrap_err();
            assert!(
                matches!(err, Error::Truncated(_) | Error::CountMismatch { .. }),
                "prefix of length {n} gave {err:?}"
            );
        }
        let dirs = shared_dirs_answer(&[b"a".to_vec(), b"b".to_vec()]).unwrap();
        assert!(parse_shared_dirs_answer(&dirs[..5]).is_err());
        assert_eq!(
            ask_shared_files_dir_request(&[0u8; u16::MAX as usize + 1]),
            Err(Error::StringTooLong { len: 65_536, max: 65_535 })
        );
    }

    #[test]
    fn count_and_payload_mismatch_are_rejected() {
        let files = [entry(1, b"alpha.iso", 1_234)];
        let mut answer = shared_files_answer(&files).unwrap();

        // Declared file count too high: cannot fit in the remaining bytes.
        answer[..4].copy_from_slice(&2u32.to_le_bytes());
        assert!(matches!(
            parse_shared_files_answer(&answer),
            Err(Error::CountMismatch { declared: 2, .. })
        ));

        // Declared file count too low: leftover bytes must be reported.
        let mut answer = shared_files_answer(&files).unwrap();
        answer[..4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(parse_shared_files_answer(&answer), Err(Error::TrailingBytes(answer.len() - 4)));

        // Same checks for the directory list.
        let mut dirs = shared_dirs_answer(&[b"one".to_vec()]).unwrap();
        dirs[..4].copy_from_slice(&3u32.to_le_bytes());
        assert!(matches!(parse_shared_dirs_answer(&dirs), Err(Error::CountMismatch { declared: 3, .. })));
        let mut dirs = shared_dirs_answer(&[b"one".to_vec(), b"two".to_vec()]).unwrap();
        dirs[..4].copy_from_slice(&1u32.to_le_bytes());
        assert!(matches!(parse_shared_dirs_answer(&dirs), Err(Error::TrailingBytes(_))));

        // Corrupt the per-file tag count: 4-byte list count + hash16 + id4 + port2 = 26.
        let mut answer = shared_files_answer(&files).unwrap();
        answer[26..30].copy_from_slice(&99u32.to_le_bytes());
        assert!(matches!(
            parse_shared_files_answer(&answer),
            Err(Error::CountMismatch { declared: 99, .. })
        ));
    }

    #[test]
    fn unknown_tag_type_is_rejected() {
        // New-ed2k special name 0x42 with an unsupported tag type 0x7F.
        let bytes = [0x7F | 0x80, 0x42];
        assert_eq!(decode_tag(&bytes), Err(Error::UnknownTagType(0x7F)));

        // Same failure through a full file list; one padding byte keeps the
        // count sanity check from firing before the tag is decoded.
        let mut payload = 1u32.to_le_bytes().to_vec();
        payload.extend_from_slice(&[7u8; 16]);
        payload.extend_from_slice(&1u32.to_le_bytes());
        payload.extend_from_slice(&4662u16.to_le_bytes());
        payload.extend_from_slice(&1u32.to_le_bytes());
        payload.extend_from_slice(&bytes);
        payload.push(0);
        assert_eq!(parse_shared_files_answer(&payload), Err(Error::UnknownTagType(0x7F)));
    }

    #[test]
    fn new_ed2k_tag_encoding_matches_packets_cpp() {
        // "abc.bin" is 7 bytes -> TAGTYPE_STR7 (0x17), no length prefix.
        let filename = Tag::filename(b"abc.bin").encode_new_bytes().unwrap();
        let mut expected = vec![0x17 | 0x80, FT_FILENAME];
        expected.extend_from_slice(b"abc.bin");
        assert_eq!(filename, expected);
        assert_eq!(decode_tag(&filename).unwrap(), Tag::filename(b"abc.bin"));

        // Long string -> TAGTYPE_STRING with u16 length.
        let long = Tag::filename(b"0123456789abcdefg").encode_new_bytes().unwrap();
        assert_eq!(long[0], 0x02 | 0x80);
        assert_eq!(&long[2..4], &17u16.to_le_bytes());
        assert_eq!(decode_tag(&long).unwrap(), Tag::filename(b"0123456789abcdefg"));

        // UINT64 is narrowed to the smallest fitting width.
        assert_eq!(Tag::filesize_u64(0x100).encode_new_bytes().unwrap(), vec![0x08 | 0x80, FT_FILESIZE, 0, 1]);
        assert_eq!(Tag::filesize_u64(u64::MAX).encode_new_bytes().unwrap()[0], TAGTYPE_UINT64 | 0x80);
        assert_eq!(Tag::filesize_u32(1).encode_new_bytes().unwrap(), vec![0x03 | 0x80, FT_FILESIZE, 1, 0, 0, 0]);
        assert_eq!(Tag::filerating(51).encode_new_bytes().unwrap(), vec![0x03 | 0x80, FT_FILERATING, 51, 0, 0, 0]);

        // Textual tag name and classic form round-trip through the same decoder.
        let named = Tag::named(b"custom", TagValue::Uint32(7));
        let mut classic = Vec::new();
        named.encode_classic(&mut classic).unwrap();
        let mut classic_expected = vec![TAGTYPE_UINT32, 6, 0];
        classic_expected.extend_from_slice(b"custom");
        classic_expected.extend_from_slice(&7u32.to_le_bytes());
        assert_eq!(classic, classic_expected);
        assert_eq!(decode_tag(&classic).unwrap(), named);
    }

    #[test]
    fn file_size_uses_high_tag_when_present() {
        let entry = SharedFileEntry::new(
            [0; 16],
            1,
            4662,
            vec![Tag::filesize_u32(42), Tag::special(FT_FILESIZE_HI, TagValue::Uint32(1))],
        );
        assert_eq!(entry.file_size(), Some(1 << 32 | 42));
        assert_eq!(entry.file_name(), None);
    }

    #[test]
    fn serve_policy_defaults_to_nobody_without_leaking_identity() {
        let cfg = SharedBrowseConfig::default();
        assert_eq!(cfg.visibility, ShareVisibility::Nobody);
        assert_eq!(cfg.local_client_id, 0);
        assert_eq!(cfg.local_tcp_port, 0);
    }

    #[test]
    fn directory_of_uses_parent_or_incoming_bucket() {
        assert_eq!(directory_of(b"incoming/a.bin"), b"incoming".to_vec());
        assert_eq!(directory_of(b"a\\b\\c.bin"), b"a\\b".to_vec());
        assert_eq!(directory_of(b"loose.bin"), b"incoming".to_vec());
        assert_eq!(directory_of(b"/rooted.bin"), b"incoming".to_vec());
    }

    #[test]
    fn ask_shared_files_dir_round_trips_raw_bytes() {
        let req = ask_shared_files_dir_request(b"incoming").unwrap();
        assert_eq!(
            parse_ask_shared_files_dir(&req).unwrap(),
            b"incoming".to_vec()
        );
        assert_eq!(req[..2], [8, 0]);
    }

    #[test]
    fn local_file_entry_round_trips_large_size() {
        let entry =
            local_file_entry([0x33; 16], 71042416, 31969, b"big.bin", 0x1_0000_0001).unwrap();
        assert_eq!(entry.file_size(), Some(0x1_0000_0001));
        assert_eq!(entry.file_name(), Some(&b"big.bin"[..]));
        assert_eq!(entry.client_id, 71042416);
        assert_eq!(entry.port, 31969);
        let payload = shared_files_answer(&[entry.clone()]).unwrap();
        assert_eq!(parse_shared_files_answer(&payload).unwrap(), vec![entry]);
    }
}
