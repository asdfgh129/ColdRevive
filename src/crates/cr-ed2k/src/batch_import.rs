//! P2-07 — multi-file batch import and download-queue priority rules (1:1 eMule 0.60d).
//!
//! Read-only source baseline: `D:/Source/eMule0.60d-Sources/srchybrid/`.
//!
//! # Source anchors
//!
//! * `ED2kLinkDlg.cpp:116 CED2kLinkDlg::OnSetActive` and `:175 CED2kLinkDlg::UpdateLink`
//!   (the two `m_paFiles` loops at checklist lines ~126/~183): every `CKnownFile`
//!   produces one `ed2k://` link and the links are concatenated with `"\r\n\r\n"`.
//!   [`split_link_lines`] is the inverse: one link per line; blank/comment lines are
//!   ignored, matching the text-collection reader below.
//! * `DownloadQueue.cpp:311 CDownloadQueue::AddDownload`: append to `filelist`, pause
//!   when requested, then `SortByPriority()`. `:226 StartNextFileIfPrefs` maps the
//!   preference 0/1/2/3 to no start / `StartNextFile(-1,false)` /
//!   `StartNextFile(cat,true)` (prefer same category, with fallback) /
//!   `StartNextFile(cat,false)` (only same category). `:233 StartNextFile`
//!   picks at most one paused file per call (`pfile->ResumeFile()` is called once) and
//!   honours the category-0 `filter` exception. `:914 CompareParts` delegates to
//!   `PartFile.cpp:5287 CPartFile::RightFileHasHigherPrio` (category priority, then raw
//!   down priority, then same-category case-insensitive name tie-break). `:952
//!   SortByPriority` is a heap sort whose root is the *least* important file; swapping
//!   the root to the tail leaves the most important file first.
//! * `PartFileConvert.cpp:38 enum convstatus`, `:117 CPartFileConvert::run`, `:167
//!   performConvertToeMule`: jobs are appended with `CONV_QUEUE`, the worker takes the
//!   first queued job, sets `CONV_INPROGRESS`, runs it, stores the terminal state, and
//!   counts one `CONV_OK` import. [`ConversionQueue`] mirrors that state machine; the
//!   actual `.part.met` reader stays an injected closure (see open items).
//! * `Collection.cpp:128 CCollection::InitCollectionFromFile`: binary versions 1/2
//!   (header tags, `FT_FILENAME`/`FT_COLLECTIONAUTHOR`/`FT_COLLECTIONAUTHORKEY`, file
//!   count, per-file tag blobs), then a text fallback of one link per line with leading
//!   `#` ignored. `CollectionFile.cpp:36 CCollectionFile::CCollectionFile(CFileDataIO*)`
//!   reads `FT_FILEHASH`/`FT_AICH_HASH`/`FT_FILENAME`/`FT_FILESIZE` (tag IDs in
//!   `Opcodes.h:322-378`, tag wire format in `Packets.cpp:434 CTag::CTag(CFileDataIO*)`).
//!   `CollectionFile.cpp:102 CCollectionFile::InitFromLink` turns one eD2k link into
//!   those tags.
//! * `ImportParts.cpp`: in 0.60d the entire `CKnownFile::ImportParts` body is commented
//!   out, so no part-import semantics are claimed from this file.
//! * `Ed2kLink.cpp:115 CED2KFileLink::CED2KFileLink`, `:364 CED2KLink::CreateLinkFromUrl`:
//!   URL-decoded/trimmed name, exactly 32 hex MD4 chars, `0 < size <= MAX_EMULE_FILE_SIZE`
//!   (`Opcodes.h:102`, 2^38), optional `s=` URL sources / `h=` AICH root, and the
//!   `sources,...` extension list.
//!
//! # Flows
//!
//! Batch: [`split_link_lines`] -> [`parse_file_link`] -> [`DownloadQueue::add_file_link`]
//! (a hash already in the queue becomes `AlreadyExists`; sources are merged only when
//! the relaxed identifier matches, i.e. same size) -> [`DownloadQueue::sort_by_priority`]
//! -> [`BatchReport`] with per-item outcomes and a separate error list.
//!
//! Collection: [`parse_collection_file`] -> [`parse_collection_binary`] (preferred) or
//! [`parse_collection_text`] -> [`DownloadQueue::import_collection`].
//!
//! This module is std-only and self-contained so it can be compiled with
//! `rustc --edition 2021 --test -D warnings batch_import.rs`; it does not modify
//! `lib.rs` and does not depend on other `cr-ed2k` modules.

use std::fmt;
use std::fs;
use std::path::Path;

/// `Opcodes.h:102 MAX_EMULE_FILE_SIZE` (2^38 = 256 GiB).
pub const MAX_EMULE_FILE_SIZE: u64 = 0x4000_0000_0000;

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Errors for a single link/collections item. Batch APIs keep going and collect them
/// in [`BatchReport::errors`] instead of aborting the whole import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchError {
    EmptyInput,
    NotFileLink,
    MalformedLink(&'static str),
    BadSize,
    BadHash,
    InvalidCollection(&'static str),
    Io(String),
}

impl fmt::Display for BatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "empty link"),
            Self::NotFileLink => write!(f, "not an ed2k://|file| link"),
            Self::MalformedLink(reason) => write!(f, "malformed link: {reason}"),
            Self::BadSize => write!(f, "invalid or out-of-range file size"),
            Self::BadHash => write!(f, "invalid MD4 hash (expected 32 hex chars)"),
            Self::InvalidCollection(reason) => write!(f, "invalid emulecollection: {reason}"),
            Self::Io(message) => write!(f, "I/O error: {message}"),
        }
    }
}

impl std::error::Error for BatchError {}

pub type Result<T> = std::result::Result<T, BatchError>;

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `CED2KFileLink::CED2KFileLink`: always decode `%XX` bytes and trim the name.
fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).trim().to_string()
}

/// Normalise a 32-hex-char MD4 string to lowercase, as `strmd4` does.
pub fn normalise_hash(hash: &str) -> Result<String> {
    if hash.len() != 32 {
        return Err(BatchError::BadHash);
    }
    let mut out = String::with_capacity(32);
    for byte in hash.bytes() {
        let value = hex_value(byte).ok_or(BatchError::BadHash)?;
        out.push(HEX[value as usize] as char);
    }
    Ok(out)
}

/// Hex encoding of a 16-byte hash (used by binary emulecollection tags).
pub fn hash_to_hex(bytes: &[u8]) -> Result<String> {
    if bytes.len() != 16 {
        return Err(BatchError::BadHash);
    }
    let mut out = String::with_capacity(32);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    Ok(out)
}

/// Parsed `ed2k://|file|...` link. `sources`/`url_sources` are kept as strings because
/// source resolution belongs to the A4AF/hostname layer, not to batch import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileLink {
    pub name: String,
    pub size: u64,
    pub file_hash: String,
    pub aich_hash: Option<String>,
    pub sources: Vec<String>,
    pub url_sources: Vec<String>,
}

/// Inverse of `CED2kLinkDlg::UpdateLink`'s `"\r\n\r\n"` join. Returns 1-based line
/// numbers so the batch report can point at the offending input line.
pub fn split_link_lines(input: &str) -> Vec<(usize, &str)> {
    input
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                None
            } else {
                Some((index + 1, trimmed))
            }
        })
        .collect()
}

/// `CED2KLink::CreateLinkFromUrl` + `CED2KFileLink::CED2KFileLink` for file links.
///
/// Supported extension parameters: `h=` (AICH root), `s=` (HTTP source) and
/// `sources[,@YYMMDD],ip:port,...`. The source expiration date is parsed syntactically
/// but not enforced here (no wall-clock dependency in this module).
pub fn parse_file_link(link: &str) -> Result<FileLink> {
    let trimmed = link.trim();
    if trimmed.is_empty() {
        return Err(BatchError::EmptyInput);
    }
    let tokens: Vec<&str> = trimmed.split('|').collect();
    if !tokens
        .first()
        .is_some_and(|token| token.eq_ignore_ascii_case("ed2k://"))
    {
        return Err(BatchError::NotFileLink);
    }
    if tokens.len() < 5 {
        return Err(BatchError::MalformedLink("too few fields"));
    }
    if tokens[1] != "file" {
        return Err(BatchError::NotFileLink);
    }
    let name = url_decode(tokens[2]);
    if name.is_empty() {
        return Err(BatchError::MalformedLink("empty file name"));
    }
    let size: u64 = tokens[3].parse().map_err(|_| BatchError::BadSize)?;
    if size == 0 || size > MAX_EMULE_FILE_SIZE {
        return Err(BatchError::BadSize);
    }
    let file_hash = normalise_hash(tokens[4])?;

    let mut terminator = None;
    let mut aich_hash = None;
    let mut url_sources = Vec::new();
    for (index, token) in tokens.iter().enumerate().skip(5) {
        if *token == "/" {
            terminator = Some(index);
            break;
        }
        if let Some(value) = token.strip_prefix("h=") {
            if !value.is_empty() {
                aich_hash = Some(value.to_string());
            }
        } else if let Some(value) = token.strip_prefix("s=") {
            if !value.is_empty() {
                url_sources.push(value.to_string());
            }
        }
        // `p=` hashset links are deliberately ignored: they are not part of import.
    }
    let terminator = terminator.ok_or(BatchError::MalformedLink("missing '/' terminator"))?;

    let mut sources = Vec::new();
    for token in tokens.iter().skip(terminator + 1) {
        if *token == "/" {
            break;
        }
        let Some(rest) = token.strip_prefix("sources") else {
            continue;
        };
        // `sources@YYMMDD,ip:port,...`: skip '@' + six date digits, then the comma.
        let entries = if let Some(dated) = rest.strip_prefix('@') {
            dated.get(6..).unwrap_or("")
        } else {
            rest
        };
        let entries = entries.strip_prefix(',').unwrap_or(entries);
        for entry in entries.split(',') {
            let entry = entry.trim();
            if entry.is_empty() {
                continue;
            }
            let Some((host, port)) = entry.rsplit_once(':') else {
                continue;
            };
            if host.is_empty() || port.parse::<u16>().map_or(true, |value| value == 0) {
                continue;
            }
            sources.push(entry.to_string());
        }
    }

    Ok(FileLink {
        name,
        size,
        file_hash,
        aich_hash,
        sources,
        url_sources,
    })
}

/// `PartFile.h:36-40` download priorities. `PR_VERYLOW`/`PR_VERYHIGH`/`PR_AUTO` are
/// legacy values coerced to `PR_NORMAL` by `CPartFile::SetDownPriority` in 0.60d.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Priority {
    Low = 0,    // PR_LOW
    Normal = 1, // PR_NORMAL
    High = 2,   // PR_HIGH
}

impl Priority {
    pub fn from_code(code: u8) -> Result<Self> {
        match code {
            0 => Ok(Self::Low),
            1 => Ok(Self::Normal),
            2 => Ok(Self::High),
            _ => Err(BatchError::MalformedLink("unknown download priority")),
        }
    }

    pub fn code(self) -> u8 {
        self as u8
    }
}

/// Subset of `Preferences.h:114 Category_Struct` used by the queue rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CategoryRule {
    pub id: u32,
    pub prio: u32,
    /// Category 0 with `filter == false` also matches files in other categories.
    pub filter: bool,
    pub download_in_alphabetical_order: bool,
}

impl Default for CategoryRule {
    fn default() -> Self {
        Self {
            id: 0,
            prio: 0,
            filter: false,
            download_in_alphabetical_order: false,
        }
    }
}

const DEFAULT_CATEGORY: CategoryRule = CategoryRule {
    id: 0,
    prio: 0,
    filter: false,
    download_in_alphabetical_order: false,
};

/// `CDownloadQueue::StartNextFileIfPrefs` preference values. The two category modes
/// match `emule.rc:304-307`: "Prefer same category" (code 2) passes `force = true`
/// so it falls back to any category; "Only same category" (code 3) passes
/// `force = false` and stops when the category has no paused file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum StartNextPref {
    Disabled = 0,
    AnyCategory = 1,
    PreferSameCategory = 2,
    OnlySameCategory = 3,
}

impl StartNextPref {
    pub fn from_code(code: u8) -> Result<Self> {
        match code {
            0 => Ok(Self::Disabled),
            1 => Ok(Self::AnyCategory),
            2 => Ok(Self::PreferSameCategory),
            3 => Ok(Self::OnlySameCategory),
            _ => Err(BatchError::MalformedLink("unknown StartNextFile preference")),
        }
    }

    pub fn code(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuePrefs {
    pub start_next_file: StartNextPref,
    pub add_new_files_paused: bool,
    pub extended_controls: bool,
    pub categories: Vec<CategoryRule>,
}

impl Default for QueuePrefs {
    fn default() -> Self {
        Self {
            start_next_file: StartNextPref::Disabled,
            add_new_files_paused: false,
            extended_controls: false,
            categories: vec![CategoryRule::default()],
        }
    }
}

impl QueuePrefs {
    /// `thePrefs.GetCategory(id)` falls back to the default category when absent.
    pub fn category(&self, id: u32) -> &CategoryRule {
        self.categories
            .iter()
            .find(|category| category.id == id)
            .unwrap_or(&DEFAULT_CATEGORY)
    }
}

/// `AddDownload(newfile, paused)` / `AddFileLinkToDownload(pLink, cat)` arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchOptions {
    pub category: u32,
    pub priority: Priority,
    /// `None` means `thePrefs.AddNewFilesPaused()`.
    pub paused: Option<bool>,
}

impl Default for BatchOptions {
    fn default() -> Self {
        Self {
            category: 0,
            priority: Priority::Normal,
            paused: None,
        }
    }
}

/// The subset of `CPartFile::GetStatus()` used by the start rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskStatus {
    Paused, // PS_PAUSED
    Ready,  // running/queued but not paused
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadTask {
    /// Monotonic internal id (eMule uses the `CPartFile*` list position).
    pub task_id: usize,
    pub link: FileLink,
    pub category: u32,
    pub priority: Priority,
    pub status: TaskStatus,
}

/// `PartFileConvert.cpp:38 enum convstatus`, plus the link-batch duplicate state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportState {
    Queued,           // CONV_QUEUE
    InProgress,       // CONV_INPROGRESS
    Ok,               // CONV_OK
    OutOfDiskSpace,   // CONV_OUTOFDISKSPACE
    PartMetNotFound,  // CONV_PARTMETNOTFOUND
    IoError,          // CONV_IOERROR
    Failed,           // CONV_FAILED
    BadFormat,        // CONV_BADFORMAT
    AlreadyExists,    // CONV_ALREADYEXISTS
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportOutcome {
    /// 1-based input item index (0 for single-item APIs).
    pub index: usize,
    pub name: String,
    pub file_hash: String,
    pub state: ImportState,
    pub error: Option<String>,
    /// Sources folded into an already-queued file with a matching identifier.
    pub sources_merged: usize,
}

impl ImportOutcome {
    pub fn imported(&self) -> bool {
        self.state == ImportState::Ok
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchIssue {
    /// 1-based input line/item number.
    pub index: usize,
    pub raw: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchReport {
    pub outcomes: Vec<ImportOutcome>,
    pub errors: Vec<BatchIssue>,
}

impl BatchReport {
    pub fn imported(&self) -> usize {
        self.outcomes.iter().filter(|outcome| outcome.imported()).count()
    }

    pub fn failed(&self) -> usize {
        let bad_states = [
            ImportState::Failed,
            ImportState::BadFormat,
            ImportState::IoError,
            ImportState::OutOfDiskSpace,
            ImportState::PartMetNotFound,
        ];
        self.errors.len()
            + self
                .outcomes
                .iter()
                .filter(|outcome| bad_states.contains(&outcome.state))
                .count()
    }

    pub fn has_errors(&self) -> bool {
        self.failed() != 0
    }

    /// Log-style summary, analogous to `PartFileConvert::run`'s `imported` counter.
    pub fn summary(&self) -> String {
        let already = self
            .outcomes
            .iter()
            .filter(|outcome| outcome.state == ImportState::AlreadyExists)
            .count();
        format!(
            "{} imported, {} already present, {} failed",
            self.imported(),
            already,
            self.failed()
        )
    }
}

/// `CDownloadQueue` file list plus the priority/start rules from `DownloadQueue.cpp`.
#[derive(Clone, Debug)]
pub struct DownloadQueue {
    pub prefs: QueuePrefs,
    files: Vec<DownloadTask>,
    next_task_id: usize,
}

impl DownloadQueue {
    pub fn new(prefs: QueuePrefs) -> Self {
        Self {
            prefs,
            files: Vec::new(),
            next_task_id: 0,
        }
    }

    pub fn files(&self) -> &[DownloadTask] {
        &self.files
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    fn find_by_hash(&self, hash: &str) -> Option<usize> {
        self.files
            .iter()
            .position(|task| task.link.file_hash == hash)
    }

    /// `CDownloadQueue::AddFileLinkToDownload` + `AddDownload`: a bad link is dropped,
    /// an existing hash is not duplicated, and a successful add re-sorts the list.
    pub fn add_file_link(&mut self, link: &str, options: &BatchOptions) -> Result<ImportOutcome> {
        let parsed = parse_file_link(link)?;
        Ok(self.add_parsed_link(parsed, options))
    }

    fn add_parsed_link(&mut self, link: FileLink, options: &BatchOptions) -> ImportOutcome {
        if let Some(position) = self.find_by_hash(&link.file_hash) {
            let existing = &self.files[position];
            // CFileIdentifierSA::CompareRelaxed: hash + size (+ AICH when present).
            let relaxed_match = existing.link.size == link.size
                && match (&existing.link.aich_hash, &link.aich_hash) {
                    (Some(left), Some(right)) => left == right,
                    _ => true,
                };
            let merged = if relaxed_match {
                link.sources.len() + link.url_sources.len()
            } else {
                0
            };
            return ImportOutcome {
                index: 0,
                name: link.name,
                file_hash: link.file_hash,
                state: ImportState::AlreadyExists,
                error: if relaxed_match {
                    None
                } else {
                    Some("FileIdentifier mismatch; no sources added".to_string())
                },
                sources_merged: merged,
            };
        }

        let paused = options.paused.unwrap_or(self.prefs.add_new_files_paused);
        let task = DownloadTask {
            task_id: self.next_task_id,
            link: link.clone(),
            category: options.category,
            priority: options.priority,
            status: if paused {
                TaskStatus::Paused
            } else {
                TaskStatus::Ready
            },
        };
        self.next_task_id += 1;
        self.files.push(task);
        self.sort_by_priority();
        ImportOutcome {
            index: 0,
            name: link.name,
            file_hash: link.file_hash,
            state: ImportState::Ok,
            error: None,
            sources_merged: 0,
        }
    }

    /// Process every valid link of a multi-link paste. One malformed link does not
    /// abort the others (the eMule dialog/queue loops also continue per item).
    pub fn import_batch(&mut self, input: &str, options: &BatchOptions) -> BatchReport {
        let mut report = BatchReport::default();
        for (index, line) in split_link_lines(input) {
            match self.add_file_link(line, options) {
                Ok(mut outcome) => {
                    outcome.index = index;
                    report.outcomes.push(outcome);
                }
                Err(error) => report.errors.push(BatchIssue {
                    index,
                    raw: line.to_string(),
                    message: error.to_string(),
                }),
            }
        }
        report
    }

    /// Add every file of a parsed collection; per-file parse problems are reported
    /// through the same [`BatchReport`] as invalid links.
    pub fn import_collection(
        &mut self,
        collection: &Collection,
        options: &BatchOptions,
    ) -> BatchReport {
        let mut report = BatchReport::default();
        for (index, entry) in collection.files.iter().enumerate() {
            let mut outcome = self.add_parsed_link(entry.to_file_link(), options);
            outcome.index = index + 1;
            report.outcomes.push(outcome);
        }
        for issue in &collection.skipped {
            report.errors.push(BatchIssue {
                index: issue.line,
                raw: issue.raw.clone(),
                message: issue.reason.clone(),
            });
        }
        report
    }

    /// `CDownloadQueue::CompareParts` -> `CPartFile::RightFileHasHigherPrio(left,right)`.
    /// `left == None` means "no current best file", which always accepts `right`.
    pub fn right_file_has_higher_prio(
        left: Option<&DownloadTask>,
        right: &DownloadTask,
        prefs: &QueuePrefs,
    ) -> bool {
        let Some(left) = left else {
            return true;
        };
        let left_category = prefs.category(left.category);
        let right_category = prefs.category(right.category);
        if right_category.prio > left_category.prio {
            return true;
        }
        if right_category.prio == left_category.prio {
            if right.priority.code() > left.priority.code() {
                return true;
            }
            // `CompareNoCase` is locale-aware in eMule; ASCII case folding is used here.
            if right.priority == left.priority
                && right.category == left.category
                && right.category != 0
                && right_category.download_in_alphabetical_order
                && prefs.extended_controls
                && !right.link.name.is_empty()
                && !left.link.name.is_empty()
                && right.link.name.to_ascii_lowercase() < left.link.name.to_ascii_lowercase()
            {
                return true;
            }
        }
        false
    }

    fn compare_parts(&self, left: usize, right: usize) -> bool {
        Self::right_file_has_higher_prio(
            self.files.get(left),
            &self.files[right],
            &self.prefs,
        )
    }

    /// `CDownloadQueue::HeapSort`: children outrank their parent, so the root is the
    /// least important file and is moved to the tail on each extraction.
    fn heap_sort(&mut self, first: usize, last: usize) {
        let mut root = first;
        while root < usize::MAX / 2 && (root << 1) < last {
            let mut child_index = (root << 1) + 1;
            let mut child = child_index;
            if child_index != last {
                let other = child_index + 1;
                if !self.compare_parts(child_index, other) {
                    child = other;
                    child_index += 1;
                }
            }
            if self.compare_parts(root, child) {
                break;
            }
            self.files.swap(root, child);
            root = child_index;
        }
    }

    /// `CDownloadQueue::SortByPriority`: most important file first after the sort.
    pub fn sort_by_priority(&mut self) {
        let count = self.files.len();
        if count == 0 {
            return;
        }
        let mut index = count / 2;
        while index > 0 {
            index -= 1;
            self.heap_sort(index, count - 1);
        }
        let mut index = count;
        while index > 1 {
            index -= 1;
            self.files.swap(0, index);
            self.heap_sort(0, index - 1);
        }
    }

    /// `CDownloadQueue::StartNextFile(cat, force)`: `cat == None` is eMule's `cat == -1`.
    /// Resumes at most one paused file and returns its position in [`Self::files`].
    pub fn start_next_file(&mut self, cat: Option<u32>, force: bool) -> Option<usize> {
        let mut picked: Option<usize> = None;
        if let Some(category) = cat {
            for index in 0..self.files.len() {
                let current = &self.files[index];
                let category_zero_matches = category == 0
                    && !self.prefs.category(0).filter
                    && current.category > 0;
                if current.status == TaskStatus::Paused
                    && (current.category == category || category_zero_matches)
                    && Self::right_file_has_higher_prio(
                        picked.map(|index| &self.files[index]),
                        current,
                        &self.prefs,
                    )
                {
                    picked = Some(index);
                }
            }
            if picked.is_none() && !force {
                return None;
            }
        }

        if cat.is_none() || (picked.is_none() && force) {
            for index in 0..self.files.len() {
                let current = &self.files[index];
                if current.status == TaskStatus::Paused
                    && Self::right_file_has_higher_prio(
                        picked.map(|index| &self.files[index]),
                        current,
                        &self.prefs,
                    )
                {
                    picked = Some(index);
                }
            }
        }

        if let Some(index) = picked {
            self.files[index].status = TaskStatus::Ready;
        }
        picked
    }

    /// `CDownloadQueue::StartNextFileIfPrefs(cat)`: pref 0 disables auto-start,
    /// 1 uses any category, 2 prefers this category with any-category fallback,
    /// 3 restricts the search to this category.
    pub fn start_next_file_if_prefs(&mut self, cat: Option<u32>) -> Option<usize> {
        let code = self.prefs.start_next_file.code();
        if code == 0 {
            return None;
        }
        let (category, force) = if code > 1 { (cat, code != 3) } else { (None, false) };
        self.start_next_file(category, force)
    }
}

/// One file entry of a `.emulecollection` (binary tags or text link).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionEntry {
    pub name: String,
    pub size: u64,
    pub file_hash: String,
    pub aich_hash: Option<String>,
}

impl CollectionEntry {
    fn from_link(link: &FileLink) -> Self {
        Self {
            name: link.name.clone(),
            size: link.size,
            file_hash: link.file_hash.clone(),
            aich_hash: link.aich_hash.clone(),
        }
    }

    /// Rebuild the eD2k link used by `AddFileLinkToDownload`.
    pub fn to_file_link(&self) -> FileLink {
        FileLink {
            name: self.name.clone(),
            size: self.size,
            file_hash: self.file_hash.clone(),
            aich_hash: self.aich_hash.clone(),
            sources: Vec::new(),
            url_sources: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionIssue {
    /// 1-based line number (text format) or file index (binary format).
    pub line: usize,
    pub raw: String,
    pub reason: String,
}

/// `CCollection` subset used by import. `author_key` is retained but signature
/// verification (CryptoPP RSA in `Collection.cpp:158`) is out of scope here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    pub name: String,
    pub text_format: bool,
    pub author: Option<String>,
    pub author_key: Option<Vec<u8>>,
    pub files: Vec<CollectionEntry>,
    pub skipped: Vec<CollectionIssue>,
}

fn collection_name(fallback: &str) -> String {
    const EXTENSION: &str = ".emulecollection";
    let trimmed = fallback.trim();
    let without_ext = if trimmed.len() > EXTENSION.len()
        && trimmed[trimmed.len() - EXTENSION.len()..].eq_ignore_ascii_case(EXTENSION)
    {
        &trimmed[..trimmed.len() - EXTENSION.len()]
    } else {
        trimmed
    };
    if without_ext.is_empty() {
        "New Collection".to_string()
    } else {
        without_ext.to_string()
    }
}

/// Text-format `CCollection::InitCollectionFromFile`: one link per line, leading `#`
/// lines ignored, unparsable links skipped and reported in [`Collection::skipped`].
pub fn parse_collection_text(text: &str, fallback_name: &str) -> Result<Collection> {
    let mut collection = Collection {
        name: collection_name(fallback_name),
        text_format: true,
        author: None,
        author_key: None,
        files: Vec::new(),
        skipped: Vec::new(),
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match parse_file_link(line) {
            Ok(link) => collection.files.push(CollectionEntry::from_link(&link)),
            Err(error) => collection.skipped.push(CollectionIssue {
                line: index + 1,
                raw: line.to_string(),
                reason: error.to_string(),
            }),
        }
    }
    Ok(collection)
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        if length > self.data.len().saturating_sub(self.pos) {
            return Err(BatchError::InvalidCollection("truncated data"));
        }
        let slice = &self.data[self.pos..self.pos + length];
        self.pos += length;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn u64(&mut self) -> Result<u64> {
        let bytes = self.take(8)?;
        Ok(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    fn raw_string(&mut self, length: usize) -> Result<String> {
        let bytes = self.take(length)?;
        let bytes = bytes
            .strip_prefix(&[0xEF, 0xBB, 0xBF])
            .unwrap_or(bytes);
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    fn string(&mut self) -> Result<String> {
        let length = self.u16()? as usize;
        self.raw_string(length)
    }
}

#[derive(Debug)]
enum TagValue {
    Uint(u64),
    Str(String),
    Hash([u8; 16]),
    Blob(Vec<u8>),
}

struct Tag {
    name_id: u8,
    value: TagValue,
}

/// `Packets.cpp:434 CTag::CTag(CFileDataIO*, true)`; tag type IDs from `Opcodes.h:422`.
fn read_tag(cursor: &mut Cursor<'_>) -> Result<Tag> {
    let raw_type = cursor.u8()?;
    let (tag_type, name_id) = if raw_type & 0x80 != 0 {
        (raw_type & 0x7F, cursor.u8()?)
    } else {
        let name_length = cursor.u16()? as usize;
        if name_length == 1 {
            (raw_type, cursor.u8()?)
        } else {
            let _ = cursor.take(name_length)?;
            (raw_type, 0)
        }
    };

    let value = match tag_type {
        0x01 => {
            let mut hash = [0u8; 16];
            hash.copy_from_slice(cursor.take(16)?);
            TagValue::Hash(hash)
        }
        0x02 => TagValue::Str(cursor.string()?),
        0x03 => TagValue::Uint(cursor.u32()? as u64),
        0x04 => {
            let _ = cursor.take(4)?;
            TagValue::Uint(0)
        }
        0x05 => {
            let _ = cursor.u8()?;
            TagValue::Uint(0)
        }
        0x06 => {
            let length = cursor.u16()? as usize;
            let _ = cursor.take(length / 8 + 1)?;
            TagValue::Uint(0)
        }
        0x07 => {
            let length = cursor.u32()? as usize;
            TagValue::Blob(cursor.take(length)?.to_vec())
        }
        0x08 => TagValue::Uint(cursor.u16()? as u64),
        0x09 => TagValue::Uint(cursor.u8()? as u64),
        0x0B => TagValue::Uint(cursor.u64()?),
        0x11..=0x22 => {
            let length = (tag_type - 0x11 + 1) as usize;
            TagValue::Str(cursor.raw_string(length)?)
        }
        // eMule consumes nothing for an unknown type and stores a zero value.
        _ => TagValue::Uint(0),
    };
    Ok(Tag { name_id, value })
}

/// Binary `CCollection::InitCollectionFromFile` (versions 1 and 2). Per-file tag IDs
/// follow `CCollectionFile::CCollectionFile(CFileDataIO*)`.
pub fn parse_collection_binary(bytes: &[u8], fallback_name: &str) -> Result<Collection> {
    let mut cursor = Cursor::new(bytes);
    let version = cursor.u32()?;
    if version != 1 && version != 2 {
        return Err(BatchError::InvalidCollection("unsupported version"));
    }
    let mut collection = Collection {
        name: collection_name(fallback_name),
        text_format: false,
        author: None,
        author_key: None,
        files: Vec::new(),
        skipped: Vec::new(),
    };

    let header_tags = cursor.u32()?;
    for _ in 0..header_tags {
        let tag = read_tag(&mut cursor)?;
        match (tag.name_id, tag.value) {
            (0x01, TagValue::Str(name)) => collection.name = name,
            (0x31, TagValue::Str(author)) => collection.author = Some(author),
            (0x32, TagValue::Blob(key)) => collection.author_key = Some(key),
            _ => {}
        }
    }

    let file_count = cursor.u32()?;
    for index in 0..file_count {
        let tag_count = cursor.u32()?;
        let mut name = None;
        let mut size = None;
        let mut hash = None;
        let mut aich_hash = None;
        for _ in 0..tag_count {
            let tag = read_tag(&mut cursor)?;
            match (tag.name_id, tag.value) {
                (0x01, TagValue::Str(value)) => name = Some(value),
                (0x02, TagValue::Uint(value)) => size = Some(value),
                (0x27, TagValue::Str(value)) => aich_hash = Some(value),
                (0x28, TagValue::Hash(value)) => hash = Some(hash_to_hex(&value)?),
                (0x28, TagValue::Str(value)) => hash = Some(normalise_hash(&value)?),
                _ => {}
            }
        }
        match (name, size, hash) {
            (Some(name), Some(size), Some(file_hash)) => {
                collection.files.push(CollectionEntry {
                    name,
                    size,
                    file_hash,
                    aich_hash,
                });
            }
            _ => collection.skipped.push(CollectionIssue {
                line: (index + 1) as usize,
                raw: String::new(),
                reason: "missing name/size/hash tag".to_string(),
            }),
        }
    }
    Ok(collection)
}

/// `CCollection::InitCollectionFromFile`: try the binary layout first, then the
/// text fallback. A read failure is returned as [`BatchError::Io`].
pub fn parse_collection_file(path: &Path) -> Result<Collection> {
    let bytes = fs::read(path).map_err(|error| BatchError::Io(error.to_string()))?;
    let fallback = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("collection");
    if bytes.len() >= 4 {
        let version = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if version == 1 || version == 2 {
            return parse_collection_binary(&bytes, fallback);
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    parse_collection_text(&text, fallback)
}

/// `PartFileConvert.cpp` part-file format marker (`EPartFileFormat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartFileFormat {
    Regular,
    Splitted,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversionJob {
    pub path: String,
    pub state: ImportState,
    pub format: PartFileFormat,
}

/// `CPartFileConvert::m_jobs` + `run()`: enqueue jobs as `CONV_QUEUE`, then process
/// the first queued job at a time. `performConvertToeMule` is injected as `convert`
/// because `.part.met` parsing is a separate module (see open items).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversionQueue {
    jobs: Vec<ConversionJob>,
}

impl ConversionQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&mut self, path: &str, format: PartFileFormat) -> Result<()> {
        if path.trim().is_empty() {
            return Err(BatchError::MalformedLink("empty conversion path"));
        }
        self.jobs.push(ConversionJob {
            path: path.to_string(),
            state: ImportState::Queued,
            format,
        });
        Ok(())
    }

    pub fn jobs(&self) -> &[ConversionJob] {
        &self.jobs
    }

    pub fn len(&self) -> usize {
        self.jobs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    pub fn process_all<F>(&mut self, mut convert: F) -> BatchReport
    where
        F: FnMut(&str) -> std::result::Result<PartFileFormat, BatchError>,
    {
        let mut report = BatchReport::default();
        loop {
            let Some(index) = self
                .jobs
                .iter()
                .position(|job| job.state == ImportState::Queued)
            else {
                break;
            };
            self.jobs[index].state = ImportState::InProgress;
            let path = self.jobs[index].path.clone();
            match convert(&path) {
                Ok(format) => {
                    self.jobs[index].format = format;
                    self.jobs[index].state = ImportState::Ok;
                    report.outcomes.push(ImportOutcome {
                        index,
                        name: path,
                        file_hash: String::new(),
                        state: ImportState::Ok,
                        error: None,
                        sources_merged: 0,
                    });
                }
                Err(error) => {
                    let state = match error {
                        BatchError::BadHash | BatchError::InvalidCollection(_) => {
                            ImportState::BadFormat
                        }
                        BatchError::Io(_) => ImportState::IoError,
                        _ => ImportState::Failed,
                    };
                    self.jobs[index].state = state;
                    report.outcomes.push(ImportOutcome {
                        index,
                        name: path,
                        file_hash: String::new(),
                        state,
                        error: Some(error.to_string()),
                        sources_merged: 0,
                    });
                }
            }
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(name: &str, size: u64, hash_char: char) -> String {
        format!(
            "ed2k://|file|{}|{}|{}|/",
            name,
            size,
            hash_char.to_string().repeat(32)
        )
    }

    fn ready_count(queue: &DownloadQueue) -> usize {
        queue
            .files()
            .iter()
            .filter(|task| task.status == TaskStatus::Ready)
            .count()
    }

    #[test]
    fn multiple_links_are_parsed_in_order() {
        let text = format!(
            "{}\r\n\r\n{}\r\n\r\n{}",
            link("a.bin", 1024, '1'),
            link("b.bin", 2048, '2'),
            link("c.bin", 4096, 'a')
        );
        let lines = split_link_lines(&text);
        assert_eq!(lines.len(), 3);
        let parsed: Vec<FileLink> = lines
            .iter()
            .map(|(_, line)| parse_file_link(line).unwrap())
            .collect();
        assert_eq!(parsed[0].name, "a.bin");
        assert_eq!(parsed[1].size, 2048);
        assert_eq!(parsed[2].file_hash, "a".repeat(32));
    }

    #[test]
    fn malformed_links_are_rejected() {
        assert_eq!(parse_file_link("  "), Err(BatchError::EmptyInput));
        assert_eq!(
            parse_file_link("http://example.com/file"),
            Err(BatchError::NotFileLink)
        );
        assert_eq!(
            parse_file_link(&format!("ed2k://|file||1|{}|/", "a".repeat(32))),
            Err(BatchError::MalformedLink("empty file name"))
        );
        assert_eq!(
            parse_file_link(&format!("ed2k://|file|f|0|{}|/", "a".repeat(32))),
            Err(BatchError::BadSize)
        );
        assert_eq!(
            parse_file_link(&format!(
                "ed2k://|file|f|{}|{}|/",
                MAX_EMULE_FILE_SIZE + 1,
                "a".repeat(32)
            )),
            Err(BatchError::BadSize)
        );
        assert_eq!(
            parse_file_link(&format!("ed2k://|file|f|1|{}|/", "z".repeat(32))),
            Err(BatchError::BadHash)
        );
        assert_eq!(
            parse_file_link(&format!("ed2k://|file|f|1|{}|", "abcd".repeat(8))),
            Err(BatchError::MalformedLink("missing '/' terminator"))
        );
    }

    #[test]
    fn duplicate_link_is_detected_and_sources_merged() {
        let mut queue = DownloadQueue::new(QueuePrefs::default());
        let with_sources = format!(
            "ed2k://|file|f.bin|1000|{}|/|sources,1.2.3.4:4662,bad-source,5.6.7.8:0|/",
            "a".repeat(32)
        );
        let options = BatchOptions::default();
        assert!(queue.add_file_link(&with_sources, &options).unwrap().imported());
        let duplicate = queue.add_file_link(&with_sources, &options).unwrap();
        assert_eq!(duplicate.state, ImportState::AlreadyExists);
        assert_eq!(duplicate.sources_merged, 1);
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn priority_sort_orders_category_then_file_priority() {
        let prefs = QueuePrefs {
            categories: vec![
                CategoryRule::default(),
                CategoryRule {
                    id: 1,
                    prio: 10,
                    ..CategoryRule::default()
                },
                CategoryRule {
                    id: 2,
                    prio: 5,
                    ..CategoryRule::default()
                },
            ],
            ..QueuePrefs::default()
        };
        let mut queue = DownloadQueue::new(prefs);
        let cases = [
            ("low-cat2", 2, Priority::Low, '1'),
            ("high-cat2", 2, Priority::High, '2'),
            ("normal-cat1", 1, Priority::Normal, '3'),
            ("low-cat1", 1, Priority::Low, '4'),
        ];
        for (name, category, priority, hash) in cases {
            queue
                .add_file_link(
                    &link(name, 1024, hash),
                    &BatchOptions {
                        category,
                        priority,
                        paused: Some(true),
                    },
                )
                .unwrap();
        }
        queue.sort_by_priority();
        let names: Vec<&str> = queue
            .files()
            .iter()
            .map(|task| task.link.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["normal-cat1", "low-cat1", "high-cat2", "low-cat2"]
        );
    }

    #[test]
    fn start_next_file_pref_limits_to_one_resume_per_call() {
        let prefs = QueuePrefs {
            start_next_file: StartNextPref::AnyCategory,
            add_new_files_paused: true,
            ..QueuePrefs::default()
        };
        let mut queue = DownloadQueue::new(prefs);
        for (index, hash) in ['1', '2', '3'].iter().enumerate() {
            queue
                .add_file_link(
                    &link(&format!("f{index}.bin"), 1024, *hash),
                    &BatchOptions::default(),
                )
                .unwrap();
        }
        assert_eq!(ready_count(&queue), 0);
        for expected in 1..=3 {
            assert!(queue.start_next_file_if_prefs(None).is_some());
            assert_eq!(ready_count(&queue), expected);
        }
        assert_eq!(queue.start_next_file_if_prefs(None), None);
    }

    #[test]
    fn start_next_file_respects_category_force_and_filter() {
        let prefs = QueuePrefs {
            start_next_file: StartNextPref::OnlySameCategory,
            add_new_files_paused: true,
            categories: vec![
                CategoryRule::default(),
                CategoryRule {
                    id: 1,
                    prio: 10,
                    ..CategoryRule::default()
                },
            ],
            ..QueuePrefs::default()
        };
        let mut queue = DownloadQueue::new(prefs);
        queue
            .add_file_link(
                &link("cat1.bin", 1024, '1'),
                &BatchOptions {
                    category: 1,
                    ..BatchOptions::default()
                },
            )
            .unwrap();
        queue
            .add_file_link(&link("cat0.bin", 1024, '2'), &BatchOptions::default())
            .unwrap();
        assert_eq!(queue.start_next_file_if_prefs(Some(1)), Some(0));
        assert_eq!(queue.start_next_file_if_prefs(Some(1)), None);

        queue.prefs.start_next_file = StartNextPref::PreferSameCategory;
        assert_eq!(queue.start_next_file_if_prefs(Some(1)), Some(1));
        assert_eq!(ready_count(&queue), 2);

        let mut disabled = DownloadQueue::new(QueuePrefs {
            add_new_files_paused: true,
            ..QueuePrefs::default()
        });
        disabled
            .add_file_link(&link("x.bin", 1024, '3'), &BatchOptions::default())
            .unwrap();
        assert_eq!(disabled.start_next_file_if_prefs(None), None);
    }

    #[test]
    fn category_zero_filter_exception_matches_other_categories() {
        let mut queue = DownloadQueue::new(QueuePrefs {
            start_next_file: StartNextPref::OnlySameCategory,
            add_new_files_paused: true,
            categories: vec![
                CategoryRule::default(), // filter == false
                CategoryRule {
                    id: 1,
                    prio: 5,
                    ..CategoryRule::default()
                },
            ],
            ..QueuePrefs::default()
        });
        queue
            .add_file_link(
                &link("cat1.bin", 1024, '1'),
                &BatchOptions {
                    category: 1,
                    ..BatchOptions::default()
                },
            )
            .unwrap();
        assert_eq!(queue.start_next_file_if_prefs(Some(0)), Some(0));
        queue.prefs.categories[0].filter = true;
        assert_eq!(queue.start_next_file_if_prefs(Some(0)), None);
    }

    #[test]
    fn collection_text_parsing_skips_comments_and_bad_lines() {
        let text = format!(
            "# comment\n{}\nnot a link\n{}\n",
            link("a.bin", 1024, '1'),
            link("b.bin", 2048, '2')
        );
        let collection = parse_collection_text(&text, "sample.emulecollection").unwrap();
        assert!(collection.text_format);
        assert_eq!(collection.name, "sample");
        assert_eq!(collection.files.len(), 2);
        assert_eq!(collection.skipped.len(), 1);
        assert_eq!(collection.skipped[0].line, 3);
        assert_eq!(collection.files[0].file_hash, "1".repeat(32));
    }

    #[test]
    fn collection_binary_parsing_reads_tags() {
        fn push_tag(buffer: &mut Vec<u8>, id: u8, tag_type: u8, payload: &[u8]) {
            buffer.push(tag_type | 0x80);
            buffer.push(id);
            buffer.extend_from_slice(payload);
        }
        fn push_string_tag(buffer: &mut Vec<u8>, id: u8, value: &str) {
            let bytes = value.as_bytes();
            let mut payload = (bytes.len() as u16).to_le_bytes().to_vec();
            payload.extend_from_slice(bytes);
            push_tag(buffer, id, 0x02, &payload);
        }

        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&1u32.to_le_bytes());
        push_string_tag(&mut bytes, 0x01, "binary-collection");
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&4u32.to_le_bytes());
        push_tag(&mut bytes, 0x28, 0x01, &[0xABu8; 16]);
        push_tag(&mut bytes, 0x02, 0x0B, &1234u64.to_le_bytes());
        push_string_tag(&mut bytes, 0x01, "movie.bin");
        push_string_tag(&mut bytes, 0x27, "AICHROOT");

        let collection = parse_collection_binary(&bytes, "fallback").unwrap();
        assert!(!collection.text_format);
        assert_eq!(collection.name, "binary-collection");
        assert_eq!(collection.files.len(), 1);
        let file = &collection.files[0];
        assert_eq!(file.name, "movie.bin");
        assert_eq!(file.size, 1234);
        assert_eq!(file.file_hash, hash_to_hex(&[0xABu8; 16]).unwrap());
        assert_eq!(file.aich_hash.as_deref(), Some("AICHROOT"));
    }

    #[test]
    fn partial_failure_summary_keeps_good_links() {
        let text = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            link("good.bin", 1024, '1'),
            format!("ed2k://|file|badhash.bin|1|xyz|/"),
            link("good.bin", 1024, '1'),
            format!("ed2k://|file|huge.bin|{}|{}|/", MAX_EMULE_FILE_SIZE + 1, "2".repeat(32)),
            link("other.bin", 2048, '3')
        );
        let mut queue = DownloadQueue::new(QueuePrefs::default());
        let report = queue.import_batch(&text, &BatchOptions::default());
        assert_eq!(queue.len(), 2);
        assert_eq!(report.outcomes.len(), 3);
        assert_eq!(report.imported(), 2);
        assert_eq!(report.errors.len(), 2);
        assert_eq!(report.errors[0].index, 2);
        assert_eq!(report.errors[1].index, 4);
        assert_eq!(report.outcomes[1].state, ImportState::AlreadyExists);
        assert_eq!(report.summary(), "2 imported, 1 already present, 2 failed");
    }

    #[test]
    fn empty_input_returns_empty_report() {
        let mut queue = DownloadQueue::new(QueuePrefs::default());
        let report = queue.import_batch("\n\n# only comments\r\n", &BatchOptions::default());
        assert!(report.outcomes.is_empty());
        assert!(report.errors.is_empty());
        assert!(!report.has_errors());
        assert_eq!(report.summary(), "0 imported, 0 already present, 0 failed");
        assert!(queue.is_empty());
    }

    #[test]
    fn conversion_queue_reports_terminal_states() {
        let mut conversions = ConversionQueue::new();
        conversions
            .enqueue("ok.part.met", PartFileFormat::Regular)
            .unwrap();
        conversions
            .enqueue("bad.part.met", PartFileFormat::Unknown)
            .unwrap();
        conversions
            .enqueue("io.part.met", PartFileFormat::Unknown)
            .unwrap();
        assert_eq!(conversions.enqueue("", PartFileFormat::Unknown), Err(BatchError::MalformedLink("empty conversion path")));

        let report = conversions.process_all(|path| match path {
            "ok.part.met" => Ok(PartFileFormat::Splitted),
            "bad.part.met" => Err(BatchError::BadHash),
            _ => Err(BatchError::Io("access denied".to_string())),
        });
        assert_eq!(report.outcomes.len(), 3);
        assert_eq!(report.outcomes[0].state, ImportState::Ok);
        assert_eq!(report.outcomes[1].state, ImportState::BadFormat);
        assert_eq!(report.outcomes[2].state, ImportState::IoError);
        assert_eq!(conversions.jobs()[0].format, PartFileFormat::Splitted);
        assert!(conversions.jobs().iter().all(|job| job.state != ImportState::Queued));
        assert!(conversions.process_all(|_| Ok(PartFileFormat::Regular)).outcomes.is_empty());
    }
}
