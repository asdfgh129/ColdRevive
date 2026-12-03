//! P2-06 — eMule 0.60d preview: `previewapps.dat` registry, `CanPreview`, the
//! `OP_REQUESTPREVIEW`/`OP_PREVIEWANSWER` payloads and the network frame-grab
//! state machine.
//!
//! A 1:1, std-only **data/state layer**: this module performs no file I/O, no
//! socket I/O, no `ShellExecute` and no DirectShow decoding. The caller owns
//! the part file, the TCP connection, the external process and the image
//! decoder; it feeds this module the bytes it already has.
//!
//! # Source basis (read-only baseline `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! - `Preview.cpp:44-47,56-143,145-150` — `CPreviewThread`: `Run()` builds
//!   `<temp><first5>_preview<ext>`, copies a head span and a tail span of the
//!   part file, sets `m_bPreviewing = false`, launches the player (default verb
//!   when no command, `"open"` otherwise), waits for the process and removes
//!   the temporary file; `SetValues()` stores the part file, command and args.
//!   `bFullSized` is false only for `.mpg`/`.mpeg` (case-insensitive).
//! - `Preview.cpp:156-172,174-247,249-254` — `CPreviewApps`: config path is
//!   `<mule config dir>/PreviewApps.dat`, `ReadAllApps()` parses it and records
//!   its mtime, `UpdateApps()` reloads when the registry is empty or the mtime
//!   advanced.
//! - `Preview.cpp:256-264,266-270,272-348` — `GetAllMenuEntries()` caps at
//!   `MP_PREVIEW_APP_MAX - MP_PREVIEW_APP_MIN + 1` (50, `MenuCmds.h:186-187`)
//!   and grays entries unless completed size >= 16 KiB; `RunApp()` selects
//!   `m_aApps[uMenuID - MP_PREVIEW_APP_MIN]`; `ExecutePartFile()` derives the
//!   working directory from the last `\\`, appends the (space-quoted) part file
//!   path to the args, uses verb `NULL` when the command is empty and `"open"`
//!   otherwise.
//! - `Preview.cpp:350-363,365-382,384-391` — `GetPreviewApp()` scans the
//!   registry **backwards**, matching `PathFindExtension()` case-insensitively;
//!   `CanPreview()` returns `NotHandled`/`No`/`Yes`; `Preview()` maps the found
//!   app to a menu id and calls `RunApp()`.
//! - `Preview.h:60-65,71-96` — `ECanPreviewRes` and `SPreviewApp` field order
//!   (`ullMinStartOfFile`, `ullMinCompletedSize`, title, command, args, exts).
//! - `PartFile.cpp:3560-3585` — `PreviewFile()`: external app first, then
//!   archive recovery, then `IsReadyForPreview()`, then backup-thread or direct
//!   `ExecutePartFile()`.
//! - `PartFile.cpp:3587-3621` — `IsReadyForPreview()`: a `CanPreview` result
//!   other than `NotHandled` decides immediately; archives additionally need
//!   size > 1024 bytes, a non-complete state and no running recovery.
//! - `PartFile.cpp:5086-5100,5109-5127` — `GrabImage()` requires status
//!   `PS_READY`/`PS_PAUSED`, `!m_bPreviewing`, `GetPartCount() >= 2` and
//!   `IsComplete(0, true)`; `GrabbingFinished()` unlocks the complete mutex,
//!   reopens the part file, clears `m_bPreviewing`, then delegates upward.
//! - `KnownFile.cpp:1662-1688` and `FrameGrabThread.cpp:92-108,110-240,242-251`
//!   — `GrabImage()` starts `CFrameGrabThread`; `GrabFrames()` uses DirectShow
//!   `MediaDet`, grabs at `dStartTime + i * TIMEBETWEENFRAMES` (`50.0`),
//!   decodes BMP via CxImage, optionally resamples to `nMaxWidth` and reduces
//!   to 8 bpp, keeps the contiguous successful frames, breaks on first failure,
//!   and posts `TM_FRAMEGRABFINISHED` with `nImagesGrabbed` as `uint8`.
//! - `EmuleDlg.cpp:2698-2712` — `OnFrameGrabFinished()` validates the owner and
//!   calls `pOwner->GrabbingFinished(result->imgResults, nImagesGrabbed, sender)`.
//! - `BaseClient.cpp:2109-2121,2123-2162,2164-2180,2182-2216` —
//!   `SendPreviewRequest()` writes a 16-byte hash; `SendPreviewAnswer()` writes
//!   hash, `uint8` count and PNG frames with `uint32` lengths;
//!   `ProcessPreviewReq()` rejects short packets, checks pending/share
//!   visibility, answers with a zero hash and count 0 when unknown, else calls
//!   `GrabImage(4, 0, true, 450, this)`; `ProcessPreviewAnswer()` ignores unsolicited
//!   answers, treats count 0 as failure and rejects an image size larger than
//!   the whole packet.
//! - `ListenSocket.cpp:1385-1407` — dispatch of `OP_REQUESTPREVIEW`/`OP_PREVIEWANSWER`.
//! - `Opcodes.h:101,260-261` — `PARTSIZE = 9728000`, `OP_REQUESTPREVIEW = 0x90`
//!   `<HASH 16>`, `OP_PREVIEWANSWER = 0x91` `<HASH 16><frames 1>{frames * <len 4><frame len>}`.
//!
//! # `previewapps.dat` byte format
//!
//! Text file, one app per line (eMule reads at most 1023 bytes per line with
//! `_fgetts`), trailing `\r`, `\n` and `\t` are trimmed. A `#` or `/` in the
//! **first column** starts a comment, as does any line shorter than 5
//! characters after trimming. The grammar is:
//!
//! ```text
//! Title=Command [args][;ext=EXT]...[;minsize=DECIMAL][;minstart=DECIMAL]
//! ```
//!
//! `=` separates title from the rest; `;` separates the command from the
//! parameters; the first argument is split off the command with `PathGetArgs`
//! (a leading quoted program path stays part of the command). The command is
//! rejected if it is empty after trimming spaces/tabs/quotes. Parameter keys
//! are case-insensitive; `ext` values get a leading `.` when missing;
//! `minsize`/`minstart` are parsed with `%I64u` (a malformed value leaves 0).
//! Both thresholds of 0 mean "unrestricted". `minsize` is compared against
//! `GetCompletedSize()`; `minstart` against `IsComplete(0, value, false)`.
//!
//! # Wire payload bytes
//!
//! The opcode is TCP packet framing, not part of the payload. The payload of
//! `0x90` is exactly 16 raw hash bytes (eMule accepts longer packets and uses
//! the first 16). The payload of `0x91` is 16 hash bytes, one `uint8` frame
//! count, then for every frame a little-endian `uint32` length and that many
//! PNG bytes (`CSafeMemFile` is little-endian). A failed request answers with
//! 16 zero hash bytes and count 0. This module offers both payload-only and
//! opcode-prefixed helpers; trailing bytes after the decoded answer are
//! tolerated, matching eMule.
//!
//! # Network preview frame grab flow
//!
//! Request: `OP_REQUESTPREVIEW` gateway checks share visibility, then
//! `ProcessPreviewReq` rejects `nSize < 16`, refuses a second pending answer,
//! looks up the shared file by hash and either answers `(zero hash, 0 frames)`
//! or calls `GrabImage(4, 0.0, true, 450, client)`. `CPartFile::GrabImage`
//! guards the part-file state and takes the complete mutex; `CKnownFile`
//! spawns `CFrameGrabThread`. `GrabFrames` fills a `uint8`-bounded array with
//! up to `nFramesToGrab` PNG images, stopping at the first failure, and the
//! completion message calls `GrabbingFinished`: unlock/reopen the part file,
//! clear `m_bPreviewing`, then `SendPreviewAnswer` on the requesting client
//! and free the images. [`FrameGrab`] models exactly this accepted/partial/
//! failed state sequence; the caller supplies the image bytes.
//!
//! # Honest boundaries
//!
//! PNG validation is structural (signature and IEND chunk), not a full decode;
//! the caller owns real image validation. Environment-variable expansion is a
//! caller-supplied resolver ([`LaunchSpec::expand_environment_with`]) instead
//! of process-global `%VAR%` lookup, so the module stays pure and testable.
//! The head/tail copy of `CPreviewThread::Run` is represented as a
//! [`PreviewCopyPlan`], not performed here.

use std::error::Error;
use std::fmt;

/// `Opcodes.h:260-261`.
pub const OP_REQUESTPREVIEW: u8 = 0x90;
/// `Opcodes.h:260-261`.
pub const OP_PREVIEWANSWER: u8 = 0x91;
/// `MenuCmds.h:186-187` (50 entries reserved for preview apps).
pub const MP_PREVIEW_APP_MIN: u32 = 11200;
/// `MenuCmds.h:186-187`.
pub const MP_PREVIEW_APP_MAX: u32 = MP_PREVIEW_APP_MIN + 49;
/// `Preview.cpp:259` — at most 50 menu entries are emitted.
pub const MAX_MENU_ENTRIES: usize = (MP_PREVIEW_APP_MAX - MP_PREVIEW_APP_MIN + 1) as usize;
/// `Preview.cpp:260` — minimum completed size for an enabled menu entry.
pub const MENU_MIN_COMPLETED_SIZE: u64 = 16 * 1024;
/// `Opcodes.h:101` — 9.28 MiB eD2k part size.
pub const PART_SIZE: u64 = 9_728_000;
/// `Preview.cpp:75-80` — copy buffer size used by `CPreviewThread::Run`.
pub const PREVIEW_COPY_CHUNK: u64 = 4096;
/// `Preview.cpp:77` — the head loop stops before `2 * PARTSIZE`; with 4096-byte
/// chunks this is 4749 copies = 19_451_904 bytes.
pub const PREVIEW_HEAD_LIMIT: u64 = 19_451_904;
/// `BaseClient.cpp:2168` — `GrabImage(4, 0, true, 450, this)`.
pub const REMOTE_FRAMES_TO_GRAB: u8 = 4;
/// `FrameGrabThread.cpp:112` — `TIMEBETWEENFRAMES`.
pub const TIMEBETWEENFRAMES: f64 = 50.0;
/// `BaseClient.cpp:2168` — `nMaxWidth` of a remote preview request.
pub const REMOTE_MAX_WIDTH: u16 = 450;
/// `BaseClient.cpp:2168` — `bReduceColor` of a remote preview request.
pub const REMOTE_REDUCE_COLOR: bool = true;
/// `Opcodes.h:260-261` — hash payload length of both preview opcodes.
pub const HASH_LEN: usize = 16;
/// `FrameGrabThread.cpp:214-221` — CQuantizer palette size.
pub const GRAB_PALETTE_COLORS: u8 = 8;

/// Errors returned by this module. Everything recoverable in eMule (bad lines,
/// unknown extensions, partial grabs) is represented as data, not an error;
/// these variants cover malformed payloads and caller misuse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewError {
    /// Invalid configuration text or field.
    Config(String),
    /// A payload ended before a required field.
    Truncated {
        what: &'static str,
        expected: usize,
        actual: usize,
    },
    /// A payload is structurally invalid.
    InvalidPacket(&'static str),
    /// Menu id outside `MP_PREVIEW_APP_MIN..=MP_PREVIEW_APP_MAX` or no app.
    InvalidMenuId(u32),
    /// An operation was attempted in the wrong grab phase.
    InvalidState(&'static str),
    /// More frames were supplied than `nFramesToGrab`.
    TooManyFrames { requested: u8, accepted: usize },
    /// eMule's `nImgSize > nSize` guard (`BaseClient.cpp:2191-2193`).
    FrameTooLarge { len: u32, packet: usize },
}

impl fmt::Display for PreviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(msg) => write!(f, "invalid preview configuration: {msg}"),
            Self::Truncated {
                what,
                expected,
                actual,
            } => write!(f, "truncated {what}: expected {expected} bytes, got {actual}"),
            Self::InvalidPacket(msg) => write!(f, "invalid preview packet: {msg}"),
            Self::InvalidMenuId(id) => write!(f, "no preview app for menu id {id}"),
            Self::InvalidState(msg) => write!(f, "invalid frame-grab state: {msg}"),
            Self::TooManyFrames { requested, accepted } => {
                write!(f, "frame grab accepted {accepted} frames, limit is {requested}")
            }
            Self::FrameTooLarge { len, packet } => {
                write!(f, "frame length {len} exceeds packet size {packet}")
            }
        }
    }
}

impl Error for PreviewError {}

/// Result alias used by all fallible operations in this module.
pub type PreviewResult<T> = Result<T, PreviewError>;

/// One `SPreviewApp` (`Preview.h:71-96`, parsed at `Preview.cpp:229-236`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewApp {
    /// `strTitle` — menu text.
    pub title: String,
    /// `strCommand` — executable or document, before args splitting.
    pub command: String,
    /// `strCommandArgs` — text after `PathGetArgs()`, trimmed.
    pub args: String,
    /// `astrExtensions` — dot-prefixed, compared case-insensitively.
    pub extensions: Vec<String>,
    /// `ullMinStartOfFile` — `IsComplete(0, value, false)` requirement.
    pub min_start_of_file: u64,
    /// `ullMinCompletedSize` — `GetCompletedSize() >= value` requirement.
    pub min_completed_size: u64,
}

impl PreviewApp {
    /// Builds an app with no restrictions (`minsize`/`minstart` = 0).
    pub fn new(
        title: impl Into<String>,
        command: impl Into<String>,
        args: impl Into<String>,
        extensions: &[&str],
    ) -> Self {
        Self {
            title: title.into(),
            command: command.into(),
            args: args.into(),
            extensions: extensions
                .iter()
                .map(|ext| normalize_extension(ext))
                .collect(),
            min_start_of_file: 0,
            min_completed_size: 0,
        }
    }

    /// Serializes one canonical `previewapps.dat` line
    /// (`Title=Command args;ext=...;minsize=N;minstart=N`).
    pub fn to_config_line(&self) -> PreviewResult<String> {
        if self.title.contains(['\n', '\r']) || self.command.contains(['\n', '\r']) || self.args.contains(['\n', '\r']) {
            return Err(PreviewError::Config("a field contains a line break".into()));
        }
        let mut line = format!(
            "{}={}{}",
            self.title,
            quote_command_if_needed(&self.command),
            if self.args.is_empty() {
                String::new()
            } else {
                format!(" {}", self.args)
            }
        );
        for ext in &self.extensions {
            line.push_str(";ext=");
            line.push_str(&normalize_extension(ext));
        }
        if self.min_completed_size != 0 {
            line.push_str(&format!(";minsize={}", self.min_completed_size));
        }
        if self.min_start_of_file != 0 {
            line.push_str(&format!(";minstart={}", self.min_start_of_file));
        }
        Ok(line)
    }
}

/// `CPreviewApps::ECanPreviewRes` (`Preview.h:60-65`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanPreview {
    /// No app matched the file extension.
    NotHandled,
    /// An app matched but a threshold was not met.
    No,
    /// An app matched and all configured thresholds were met.
    Yes,
}

/// `GetAllMenuEntries()` output (`Preview.cpp:256-264`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    /// `MP_PREVIEW_APP_MIN + index`.
    pub id: u32,
    /// `SPreviewApp::strTitle`.
    pub title: String,
    /// False when the part file is absent or completed size < 16 KiB.
    pub enabled: bool,
}

/// `ExecutePartFile()` result (`Preview.cpp:272-321`) before `ShellExecute`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchSpec {
    /// `strCommand` (or the part file path when the configured command is empty).
    pub command: String,
    /// `strArgs` — configured args plus the (possibly quoted) part file path.
    pub args: String,
    /// `strCommandDir` — directory before the last `\\`, without a trailing slash.
    pub working_dir: String,
    /// `Some("open")` for an explicit command; `None` for the shell default verb.
    pub verb: Option<&'static str>,
}

impl LaunchSpec {
    /// Expands `%NAME%` in command, args and directory using the caller's
    /// resolver (`ExpandEnvironmentStrings`, `Preview.cpp:300-303`). Unknown
    /// variables are left verbatim.
    pub fn expand_environment_with<F>(&self, mut resolver: F) -> Self
    where
        F: FnMut(&str) -> Option<String>,
    {
        Self {
            command: expand_environment(&self.command, &mut resolver),
            args: expand_environment(&self.args, &mut resolver),
            working_dir: expand_environment(&self.working_dir, &mut resolver),
            verb: self.verb,
        }
    }
}

/// `CPreviewApps` (`Preview.h:48-104`).
#[derive(Clone, Debug, Default)]
pub struct PreviewApps {
    apps: Vec<PreviewApp>,
    config_mtime: Option<u64>,
}

impl PreviewApps {
    /// Empty registry, as before the first `UpdateApps()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses a `PreviewApps.dat` text as `ReadAllApps()` would.
    pub fn from_config(text: &str) -> PreviewResult<Self> {
        Ok(Self {
            apps: parse_previewapps(text)?,
            config_mtime: None,
        })
    }

    /// `ReadAllApps()`: removes all apps, then re-parses `text`.
    pub fn read_all_apps(&mut self, text: &str) -> PreviewResult<usize> {
        self.apps = parse_previewapps(text)?;
        self.config_mtime = None;
        Ok(self.apps.len())
    }

    /// `UpdateApps()`: reload only when the registry is empty or the supplied
    /// mtime is newer than the cached one; returns whether a reload happened.
    pub fn update_apps(&mut self, text: &str, mtime: u64) -> PreviewResult<bool> {
        if self.apps.is_empty() || self.config_mtime.map_or(true, |old| mtime > old) {
            self.read_all_apps(text)?;
            self.config_mtime = Some(mtime);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// The parsed registry in registration order.
    pub fn apps(&self) -> &[PreviewApp] {
        &self.apps
    }

    /// Serializes the whole registry back into a `PreviewApps.dat` text.
    pub fn serialize_config(&self) -> PreviewResult<String> {
        let mut out = String::new();
        for app in &self.apps {
            out.push_str(&app.to_config_line()?);
            out.push('\n');
        }
        Ok(out)
    }

    /// `GetPreviewApp()`: backwards, case-insensitive extension match.
    pub fn get_preview_app(&self, file_name: &str) -> Option<usize> {
        let ext = path_find_extension(file_name);
        if ext.is_empty() {
            return None;
        }
        self.apps
            .iter()
            .enumerate()
            .rev()
            .find(|(_, app)| {
                app.extensions
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(ext))
            })
            .map(|(index, _)| index)
    }

    /// `CanPreview()`: thresholds of the last matching app decide.
    ///
    /// `is_complete(start, end)` must mirror `CPartFile::IsComplete` with
    /// `bIgnoreBufferedData = false`: `[start, end]` is inclusive and the
    /// caller clamps `end` to `file_size - 1`.
    pub fn can_preview<F>(&self, file_name: &str, completed_size: u64, is_complete: F) -> CanPreview
    where
        F: Fn(u64, u64) -> bool,
    {
        let Some(index) = self.get_preview_app(file_name) else {
            return CanPreview::NotHandled;
        };
        let app = &self.apps[index];
        if app.min_completed_size != 0 && completed_size < app.min_completed_size {
            return CanPreview::No;
        }
        if app.min_start_of_file != 0 && !is_complete(0, app.min_start_of_file) {
            return CanPreview::No;
        }
        CanPreview::Yes
    }

    /// `GetAllMenuEntries()`: at most 50 entries, grayed out below 16 KiB.
    pub fn menu_entries(&self, file: Option<(&str, u64)>) -> Vec<MenuEntry> {
        let count = self.apps.len().min(MAX_MENU_ENTRIES);
        let enabled = file.is_some_and(|(_, completed)| completed >= MENU_MIN_COMPLETED_SIZE);
        (0..count)
            .map(|i| MenuEntry {
                id: MP_PREVIEW_APP_MIN + i as u32,
                title: self.apps[i].title.clone(),
                enabled,
            })
            .collect()
    }

    /// `RunApp()`: menu id to app index, then `ExecutePartFile()` mapping.
    pub fn run_app(&self, menu_id: u32, file_path: &str) -> PreviewResult<LaunchSpec> {
        let index = menu_id
            .checked_sub(MP_PREVIEW_APP_MIN)
            .filter(|index| (*index as usize) < self.apps.len())
            .ok_or(PreviewError::InvalidMenuId(menu_id))?;
        Ok(build_launch_spec(&self.apps[index as usize], file_path))
    }

    /// `Preview()`: find the app for `file_name` and build the launch spec for
    /// `file_path`; `Ok(None)` means `GetPreviewApp()` returned -1. This does
    /// not apply `CanPreview` — eMule's `Preview()` does not either.
    pub fn preview(&self, file_name: &str, file_path: &str) -> PreviewResult<Option<LaunchSpec>> {
        match self.get_preview_app(file_name) {
            Some(index) => Ok(Some(build_launch_spec(&self.apps[index], file_path))),
            None => Ok(None),
        }
    }
}

/// `PathFindExtension()`: the last `.` in the file name, or "".
pub fn path_find_extension(file_name: &str) -> &str {
    match file_name.rfind('.') {
        Some(index) => &file_name[index..],
        None => "",
    }
}

fn normalize_extension(ext: &str) -> String {
    if ext.starts_with('.') {
        ext.to_string()
    } else {
        format!(".{ext}")
    }
}

/// Emulates `CString::Tokenize`: skip leading delimiters, return the next
/// token and leave `pos` after its delimiter.
fn next_token<'a>(text: &'a str, pos: &mut usize, delimiters: &[char]) -> Option<&'a str> {
    let chars: Vec<char> = text.chars().collect();
    while *pos < chars.len() && delimiters.contains(&chars[*pos]) {
        *pos += 1;
    }
    if *pos >= chars.len() {
        return None;
    }
    let start = *pos;
    while *pos < chars.len() && !delimiters.contains(&chars[*pos]) {
        *pos += 1;
    }
    let end = *pos;
    if *pos < chars.len() {
        *pos += 1;
    }
    Some(&text[char_index(&chars, start)..char_index(&chars, end)])
}

// Converts a character index into a UTF-8 byte index.
fn char_index(chars: &[char], char_pos: usize) -> usize {
    chars[..char_pos].iter().map(|c| c.len_utf8()).sum()
}

/// `PathGetArgs()`: byte offset of the separating whitespace after the
/// program path. A quoted program path is skipped to its closing quote first.
/// eMule truncates the command at this pointer and trims the leading space off
/// the args, so neither field keeps the separator.
pub fn path_get_args_offset(command: &str) -> usize {
    let bytes = command.as_bytes();
    let mut i = 0;
    if bytes.first() == Some(&b'"') {
        i = 1;
        while i < bytes.len() && bytes[i] != b'"' {
            i += 1;
        }
        if i < bytes.len() {
            i += 1;
        }
    }
    while i < bytes.len() && bytes[i] != b' ' && bytes[i] != b'\t' {
        i += 1;
    }
    i
}

fn parse_u64_loose(value: &str) -> u64 {
    let digits: String = value
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().unwrap_or(0)
}

/// Parses `previewapps.dat` content (`Preview.cpp:174-247`).
pub fn parse_previewapps(text: &str) -> PreviewResult<Vec<PreviewApp>> {
    let mut apps = Vec::new();
    for raw_line in text.lines() {
        // eMule checks buffer[0] before trimming and trims only \r, \n and \t.
        let trimmed = raw_line.trim_end_matches(['\r', '\n', '\t']);
        let first = raw_line.chars().next();
        if first == Some('#') || first == Some('/') || trimmed.chars().count() < 5 {
            continue;
        }
        let mut pos = 0;
        let Some(title) = next_token(trimmed, &mut pos, &['=']) else {
            continue;
        };
        let title = title.trim();
        if title.is_empty() {
            continue;
        }
        let mut command = next_token(trimmed, &mut pos, &[';']).unwrap_or("").to_string();
        let args_offset = path_get_args_offset(&command);
        let args = command[args_offset..].trim().to_string();
        command.truncate(args_offset);
        if command.trim_matches([' ', '\t', '"']).is_empty() {
            continue;
        }

        let mut app = PreviewApp::new(title, command, args, &[]);
        while let Some(params) = next_token(trimmed, &mut pos, &[';']) {
            if params.is_empty() {
                break;
            }
            let mut param_pos = 0;
            let Some(id) = next_token(params, &mut param_pos, &['=']) else {
                continue;
            };
            if id.is_empty() {
                continue;
            }
            let Some(value) = next_token(params, &mut param_pos, &['=']) else {
                continue;
            };
            if value.is_empty() {
                continue;
            }
            match id.to_ascii_lowercase().as_str() {
                "ext" => app.extensions.push(normalize_extension(value)),
                "minsize" => app.min_completed_size = parse_u64_loose(value),
                "minstart" => app.min_start_of_file = parse_u64_loose(value),
                _ => {}
            }
        }
        apps.push(app);
    }
    Ok(apps)
}

fn quote_command_if_needed(command: &str) -> String {
    if command.contains(' ') && !(command.starts_with('"') && command.ends_with('"')) {
        format!("\"{command}\"")
    } else {
        command.to_string()
    }
}

fn build_launch_spec(app: &PreviewApp, file_path: &str) -> LaunchSpec {
    let mut working_dir = String::new();
    if let Some(index) = app.command.rfind('\\') {
        working_dir = app.command[..index].to_string();
    }
    let mut args = app.args.clone();
    if !args.is_empty() {
        args.push(' ');
    }
    if file_path.contains(' ') {
        args.push('"');
        args.push_str(file_path);
        args.push('"');
    } else {
        args.push_str(file_path);
    }
    if app.command.is_empty() {
        // Backward compatibility: ShellExecute(NULL, NULL, partfile, ...).
        LaunchSpec {
            command: file_path.to_string(),
            args: String::new(),
            working_dir: String::new(),
            verb: None,
        }
    } else {
        LaunchSpec {
            command: app.command.clone(),
            args,
            working_dir,
            verb: Some("open"),
        }
    }
}

/// `%NAME%` expansion with a caller-supplied resolver.
pub fn expand_environment<F>(input: &str, resolver: &mut F) -> String
where
    F: FnMut(&str) -> Option<String>,
{
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let name = &after[..end];
            if !name.is_empty() {
                if let Some(value) = resolver(name) {
                    out.push_str(&value);
                } else {
                    out.push('%');
                    out.push_str(name);
                    out.push('%');
                }
            } else {
                out.push_str("%%");
            }
            rest = &after[end + 1..];
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// `CPreviewThread::Run()` copy plan (`Preview.cpp:56-93`). No I/O is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewCopyPlan {
    /// `<temp path><first five file-name chars>_preview<extension>`.
    pub preview_name: String,
    /// Bytes copied from the beginning of the part file.
    pub head_bytes: u64,
    /// Offset of the tail span in the part file.
    pub tail_offset: u64,
    /// Bytes copied from `2 * PARTSIZE` before EOF.
    pub tail_bytes: u64,
    /// False for `.mpg`/`.mpeg`; then the destination is pre-sized to the full
    /// file size instead of being sparsely grown.
    pub full_sized: bool,
}

/// Builds a [`PreviewCopyPlan`] for the backup preview path.
pub fn preview_copy_plan(temp_dir: &str, file_name: &str, file_size: u64) -> PreviewResult<PreviewCopyPlan> {
    let first_five: String = file_name.chars().take(5).collect();
    if first_five.is_empty() {
        return Err(PreviewError::Config("empty file name".into()));
    }
    let ext = path_find_extension(file_name);
    let preview_name = format!("{temp_dir}{first_five}_preview{ext}");
    let full_sized = !(ext.eq_ignore_ascii_case(".mpg") || ext.eq_ignore_ascii_case(".mpeg"));
    let tail_bytes = file_size.min(2 * PART_SIZE);
    Ok(PreviewCopyPlan {
        preview_name,
        head_bytes: file_size.min(PREVIEW_HEAD_LIMIT),
        tail_offset: file_size - tail_bytes,
        tail_bytes,
        full_sized,
    })
}

/// `OP_REQUESTPREVIEW` payload: 16 raw hash bytes (`BaseClient.cpp:2113-2115`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewRequest {
    pub file_hash: [u8; HASH_LEN],
}

impl PreviewRequest {
    pub fn new(file_hash: [u8; HASH_LEN]) -> Self {
        Self { file_hash }
    }

    /// Payload only, exactly 16 bytes.
    pub fn to_payload(&self) -> Vec<u8> {
        self.file_hash.to_vec()
    }

    /// Full TCP packet: opcode `0x90` followed by the payload.
    pub fn to_packet(&self) -> Vec<u8> {
        let mut out = vec![OP_REQUESTPREVIEW];
        out.extend_from_slice(&self.to_payload());
        out
    }

    /// Accepts `nSize >= 16` like `ProcessPreviewReq` (`BaseClient.cpp:2166-2168`).
    pub fn from_payload(bytes: &[u8]) -> PreviewResult<Self> {
        if bytes.len() < HASH_LEN {
            return Err(PreviewError::Truncated {
                what: "OP_REQUESTPREVIEW hash",
                expected: HASH_LEN,
                actual: bytes.len(),
            });
        }
        let mut file_hash = [0u8; HASH_LEN];
        file_hash.copy_from_slice(&bytes[..HASH_LEN]);
        Ok(Self { file_hash })
    }

    /// Decodes an opcode-prefixed packet.
    pub fn from_packet(packet: &[u8]) -> PreviewResult<Self> {
        match packet.first() {
            Some(&OP_REQUESTPREVIEW) => Self::from_payload(&packet[1..]),
            Some(_) => Err(PreviewError::InvalidPacket("wrong request opcode")),
            None => Err(PreviewError::Truncated {
                what: "OP_REQUESTPREVIEW opcode",
                expected: 1,
                actual: 0,
            }),
        }
    }
}

/// `OP_PREVIEWANSWER` payload (`BaseClient.cpp:2123-2156`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewAnswer {
    pub file_hash: [u8; HASH_LEN],
    /// PNG frames in grab order; an empty vector is the failure answer.
    pub frames: Vec<Vec<u8>>,
}

impl PreviewAnswer {
    /// Failure answer: zero hash and count 0 (`BaseClient.cpp:2142-2146`).
    pub fn failure() -> Self {
        Self {
            file_hash: [0u8; HASH_LEN],
            frames: Vec::new(),
        }
    }

    /// Encodes hash + `uint8` count + little-endian lengths + PNG bytes.
    pub fn to_payload(&self) -> PreviewResult<Vec<u8>> {
        if self.frames.len() > u8::MAX as usize {
            return Err(PreviewError::InvalidPacket("frame count exceeds uint8"));
        }
        let mut out = Vec::with_capacity(HASH_LEN + 1 + self.frames.len() * 4);
        out.extend_from_slice(&self.file_hash);
        out.push(self.frames.len() as u8);
        for frame in &self.frames {
            let len = u32::try_from(frame.len())
                .map_err(|_| PreviewError::InvalidPacket("frame length exceeds uint32"))?;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(frame);
        }
        Ok(out)
    }

    /// Opcode `0x91` followed by the payload.
    pub fn to_packet(&self) -> PreviewResult<Vec<u8>> {
        let mut out = vec![OP_PREVIEWANSWER];
        out.extend_from_slice(&self.to_payload()?);
        Ok(out)
    }

    /// Decodes `ProcessPreviewAnswer`'s format; trailing bytes are ignored.
    pub fn from_payload(bytes: &[u8]) -> PreviewResult<Self> {
        if bytes.len() < HASH_LEN + 1 {
            return Err(PreviewError::Truncated {
                what: "OP_PREVIEWANSWER header",
                expected: HASH_LEN + 1,
                actual: bytes.len(),
            });
        }
        let mut file_hash = [0u8; HASH_LEN];
        file_hash.copy_from_slice(&bytes[..HASH_LEN]);
        let count = bytes[HASH_LEN] as usize;
        let mut frames = Vec::with_capacity(count);
        let mut offset = HASH_LEN + 1;
        for _ in 0..count {
            if bytes.len() - offset < 4 {
                return Err(PreviewError::Truncated {
                    what: "OP_PREVIEWANSWER frame length",
                    expected: 4,
                    actual: bytes.len() - offset,
                });
            }
            let len = u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]) as usize;
            offset += 4;
            // eMule compares the declared size against the whole packet.
            if len > bytes.len() {
                return Err(PreviewError::FrameTooLarge {
                    len: len as u32,
                    packet: bytes.len(),
                });
            }
            if bytes.len() - offset < len {
                return Err(PreviewError::Truncated {
                    what: "OP_PREVIEWANSWER frame",
                    expected: len,
                    actual: bytes.len() - offset,
                });
            }
            frames.push(bytes[offset..offset + len].to_vec());
            offset += len;
        }
        Ok(Self { file_hash, frames })
    }

    /// Decodes an opcode-prefixed packet.
    pub fn from_packet(packet: &[u8]) -> PreviewResult<Self> {
        match packet.first() {
            Some(&OP_PREVIEWANSWER) => Self::from_payload(&packet[1..]),
            _ => Err(PreviewError::InvalidPacket("wrong answer opcode")),
        }
    }
}

/// Structural PNG check (signature and IEND chunk), not a full decode.
pub fn validate_png(bytes: &[u8]) -> PreviewResult<()> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < SIGNATURE.len() || bytes[..SIGNATURE.len()] != SIGNATURE {
        return Err(PreviewError::InvalidPacket("invalid PNG signature"));
    }
    if bytes.len() < 20 || &bytes[bytes.len() - 8..bytes.len() - 4] != b"IEND" {
        return Err(PreviewError::InvalidPacket("PNG missing IEND chunk"));
    }
    Ok(())
}

/// `CFrameGrabThread::SetValues()` input (`FrameGrabThread.cpp:242-251`).
#[derive(Clone, Debug, PartialEq)]
pub struct GrabConfig {
    pub file_hash: [u8; HASH_LEN],
    /// `nFramesToGrab` (`uint8` in the source).
    pub frames_to_grab: u8,
    /// `dStartTime`.
    pub start_time: f64,
    /// `bReduceColor`.
    pub reduce_color: bool,
    /// `nMaxWidth`.
    pub max_width: u16,
    /// `pSender`, represented as a caller-owned token.
    pub sender: u64,
}

impl GrabConfig {
    /// The exact parameters of `ProcessPreviewReq`'s `GrabImage` call.
    pub fn remote_preview(file_hash: [u8; HASH_LEN], sender: u64) -> Self {
        Self {
            file_hash,
            frames_to_grab: REMOTE_FRAMES_TO_GRAB,
            start_time: 0.0,
            reduce_color: REMOTE_REDUCE_COLOR,
            max_width: REMOTE_MAX_WIDTH,
            sender,
        }
    }

    /// Media time of frame `index` (`FrameGrabThread.cpp:176`).
    pub fn frame_time(&self, index: u8) -> f64 {
        self.start_time + f64::from(index) * TIMEBETWEENFRAMES
    }
}

/// Public view of the grab phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrabPhase {
    /// Before `start()` or after `reset()`.
    Idle,
    /// Frames may still be supplied; carries the accepted count.
    Grabbing(u8),
    /// `finish()` produced an answer.
    Finished(u8),
    /// The grab stopped early (eMule's `break`); a partial answer is possible.
    Failed(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum GrabState {
    Idle,
    Grabbing(Vec<Vec<u8>>),
    Finished(Vec<Vec<u8>>),
    Failed(Vec<Vec<u8>>),
}

/// Output of a finished grab, ready for `SendPreviewAnswer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrabResult {
    pub file_hash: [u8; HASH_LEN],
    pub sender: u64,
    /// Contiguous successful frames, in grab order.
    pub frames: Vec<Vec<u8>>,
    /// `nImagesGrabbed` as sent in `uint8`.
    pub count: u8,
}

impl GrabResult {
    pub fn to_answer(&self) -> PreviewAnswer {
        PreviewAnswer {
            file_hash: self.file_hash,
            frames: self.frames.clone(),
        }
    }
}

/// Frame-grab state machine. All image data is supplied by the caller.
///
/// Sequence: `start()` → `push_frame()` × n (optionally `fail()`) → `finish()`
/// → `reset()`. A failed grab still finishes with the frames accepted so far,
/// just as eMule sends a partial `uint8` count.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameGrab {
    config: GrabConfig,
    state: GrabState,
}

impl FrameGrab {
    pub fn new(config: GrabConfig) -> Self {
        Self {
            config,
            state: GrabState::Idle,
        }
    }

    pub fn config(&self) -> &GrabConfig {
        &self.config
    }

    pub fn phase(&self) -> GrabPhase {
        match &self.state {
            GrabState::Idle => GrabPhase::Idle,
            GrabState::Grabbing(frames) => GrabPhase::Grabbing(frames.len() as u8),
            GrabState::Finished(frames) => GrabPhase::Finished(frames.len() as u8),
            GrabState::Failed(frames) => GrabPhase::Failed(frames.len() as u8),
        }
    }

    /// Allocates the `imgResults[nFramesToGrab]` array with NULL slots.
    pub fn start(&mut self) -> PreviewResult<()> {
        match self.state {
            GrabState::Idle => {
                self.state = GrabState::Grabbing(Vec::with_capacity(self.config.frames_to_grab as usize));
                Ok(())
            }
            _ => Err(PreviewError::InvalidState("grab already started")),
        }
    }

    /// Supplies one caller-decoded PNG frame. Validates PNG framing first.
    pub fn push_frame(&mut self, frame: &[u8]) -> PreviewResult<()> {
        validate_png(frame)?;
        self.push_frame_unchecked(frame)
    }

    /// Supplies one frame without PNG validation (caller guarantees validity).
    pub fn push_frame_unchecked(&mut self, frame: &[u8]) -> PreviewResult<()> {
        let GrabState::Grabbing(frames) = &mut self.state else {
            return Err(PreviewError::InvalidState("grab is not accepting frames"));
        };
        let limit = self.config.frames_to_grab as usize;
        if frames.len() >= limit {
            return Err(PreviewError::TooManyFrames {
                requested: self.config.frames_to_grab,
                accepted: frames.len(),
            });
        }
        frames.push(frame.to_vec());
        Ok(())
    }

    /// Records the first failed frame (`break` in `GrabFrames`).
    pub fn fail(&mut self) -> PreviewResult<()> {
        match &self.state {
            GrabState::Grabbing(frames) => {
                let frames = frames.clone();
                self.state = GrabState::Failed(frames);
                Ok(())
            }
            _ => Err(PreviewError::InvalidState("grab is not accepting frames")),
        }
    }

    /// Completes the grab and produces the (possibly partial) answer payload.
    pub fn finish(&mut self) -> PreviewResult<GrabResult> {
        let frames = match &self.state {
            GrabState::Grabbing(frames) | GrabState::Failed(frames) => frames.clone(),
            _ => return Err(PreviewError::InvalidState("grab is not active")),
        };
        let result = GrabResult {
            file_hash: self.config.file_hash,
            sender: self.config.sender,
            count: frames.len() as u8,
            frames,
        };
        self.state = GrabState::Finished(result.frames.clone());
        Ok(result)
    }

    /// Returns to `Idle` so a new grab can be started (eMule spawns a new
    /// `CFrameGrabThread` for every request).
    pub fn reset(&mut self) {
        self.state = GrabState::Idle;
    }

    /// Frames accepted so far, independent of phase.
    pub fn accepted_frames(&self) -> &[Vec<u8>] {
        match &self.state {
            GrabState::Grabbing(frames) | GrabState::Finished(frames) | GrabState::Failed(frames) => frames,
            GrabState::Idle => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 8-byte PNG signature + a minimal, structurally valid IEND chunk.
    fn png(tag: u8) -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, tag];
        bytes.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
        bytes
    }

    const CONFIG: &str = concat!(
        "# comment line\n",
        "/ another comment\n",
        "short\n",
        "VLC=\"C:\\Program Files\\VideoLAN\\vlc.exe\" --fullscreen;ext=avi;ext=.MPG;minsize=1048576;minstart=500\n",
        "WMP=wmplayer.exe;ext=wmv\n",
        "bad= ;ext=avi\n"
    );

    #[test]
    fn config_roundtrip_preserves_fields_and_skips_bad_lines() {
        let apps = PreviewApps::from_config(CONFIG).unwrap();
        assert_eq!(apps.apps().len(), 2);
        let vlc = &apps.apps()[0];
        assert_eq!(vlc.title, "VLC");
        assert_eq!(vlc.command, "\"C:\\Program Files\\VideoLAN\\vlc.exe\"");
        assert_eq!(vlc.args, "--fullscreen");
        assert_eq!(vlc.extensions, vec![".avi", ".MPG"]);
        assert_eq!(vlc.min_completed_size, 1_048_576);
        assert_eq!(vlc.min_start_of_file, 500);
        let wmp = &apps.apps()[1];
        assert_eq!(wmp.command, "wmplayer.exe");
        assert_eq!(wmp.args, "");

        let serialized = apps.serialize_config().unwrap();
        assert_eq!(
            serialized,
            "VLC=\"C:\\Program Files\\VideoLAN\\vlc.exe\" --fullscreen;ext=.avi;ext=.MPG;minsize=1048576;minstart=500\n\
             WMP=wmplayer.exe;ext=.wmv\n"
        );
        let reparsed = PreviewApps::from_config(&serialized).unwrap();
        assert_eq!(reparsed.apps(), apps.apps());
    }

    #[test]
    fn config_update_reloads_only_when_empty_or_newer() {
        let mut apps = PreviewApps::from_config("WMP=wmplayer.exe;ext=wmv").unwrap();
        assert!(apps.update_apps("VLC=vlc.exe;ext=avi", 10).unwrap());
        assert!(!apps.update_apps("X=x.exe;ext=x", 10).unwrap());
        assert!(apps.update_apps("VLC=vlc.exe;ext=avi", 11).unwrap());
        assert_eq!(apps.apps()[0].title, "VLC");
        assert_eq!(apps.read_all_apps("X=x.exe;ext=x").unwrap(), 1);
        assert_eq!(apps.config_mtime, None);
    }

    #[test]
    fn extension_mapping_is_case_insensitive_and_last_match_wins() {
        let apps = PreviewApps::from_config(CONFIG).unwrap();
        assert_eq!(apps.get_preview_app("movie.AVI"), Some(0));
        assert_eq!(apps.get_preview_app("film.mpg"), Some(0));
        assert_eq!(apps.get_preview_app("clip.wmv"), Some(1));
        assert_eq!(apps.get_preview_app("no_extension"), None);
        assert_eq!(path_find_extension("a.b.avi"), ".avi");
        assert_eq!(path_find_extension("hidden"), "");

        let overlap = PreviewApps::from_config("A=a.exe;ext=avi\nB=b.exe;ext=AVI").unwrap();
        assert_eq!(overlap.get_preview_app("x.avi"), Some(1));
    }

    #[test]
    fn can_preview_boundaries_match_source_conditions() {
        let apps = PreviewApps::from_config(
            "VLC=vlc.exe;ext=avi;minsize=1024;minstart=64\nFree=free.exe;ext=txt\n",
        )
        .unwrap();
        // Unhandled extension short-circuits both thresholds.
        assert_eq!(
            apps.can_preview("x.mkv", 0, |_, _| false),
            CanPreview::NotHandled
        );
        // minsize is inclusive; minstart asks IsComplete(0, 64, false).
        assert_eq!(apps.can_preview("x.avi", 1023, |_, _| true), CanPreview::No);
        assert_eq!(apps.can_preview("x.avi", 1024, |_, _| false), CanPreview::No);
        assert_eq!(apps.can_preview("x.avi", 1024, |s, e| s == 0 && e == 64), CanPreview::Yes);
        assert_eq!(apps.can_preview("x.avi", u64::MAX, |_, _| true), CanPreview::Yes);
        // A zero threshold means no restriction for that attribute.
        assert_eq!(apps.can_preview("x.txt", 0, |_, _| false), CanPreview::Yes);
    }

    #[test]
    fn menu_entries_and_external_app_mapping() {
        let apps = PreviewApps::from_config(CONFIG).unwrap();
        let menu = apps.menu_entries(Some(("x.avi", 16 * 1024)));
        assert_eq!(menu.len(), 2);
        assert_eq!(menu[0].id, MP_PREVIEW_APP_MIN);
        assert_eq!(menu[1].id, MP_PREVIEW_APP_MIN + 1);
        assert!(menu.iter().all(|entry| entry.enabled));
        assert!(apps
            .menu_entries(Some(("x.avi", 16 * 1024 - 1)))
            .iter()
            .all(|entry| !entry.enabled));
        assert!(apps.menu_entries(None).iter().all(|entry| !entry.enabled));

        let launch = apps.run_app(MP_PREVIEW_APP_MIN, "D:\\my movies\\clip.avi").unwrap();
        assert_eq!(launch.command, "\"C:\\Program Files\\VideoLAN\\vlc.exe\"");
        assert_eq!(launch.args, "--fullscreen \"D:\\my movies\\clip.avi\"");
        // eMule derives the dir from the raw quoted command, so the leading
        // quote stays in strCommandDir.
        assert_eq!(launch.working_dir, "\"C:\\Program Files\\VideoLAN");
        assert_eq!(launch.verb, Some("open"));
        assert!(apps.run_app(MP_PREVIEW_APP_MIN - 1, "x").is_err());
        assert!(apps.run_app(MP_PREVIEW_APP_MAX, "x").is_err());

        let templated = LaunchSpec {
            command: "\"%Program Files%\\VideoLAN\\vlc.exe\"".into(),
            args: "%EXTRA%".into(),
            working_dir: "%Program Files%\\VideoLAN".into(),
            verb: Some("open"),
        };
        let expanded = templated.expand_environment_with(|name| {
            if name == "Program Files" {
                Some("C:\\PF".into())
            } else {
                None
            }
        });
        assert_eq!(expanded.command, "\"C:\\PF\\VideoLAN\\vlc.exe\"");
        assert_eq!(expanded.args, "%EXTRA%");
        assert_eq!(expanded.working_dir, "C:\\PF\\VideoLAN");
        assert_eq!(expand_environment("%MISSING%/%ProgramFiles%", &mut |_| None), "%MISSING%/%ProgramFiles%");

        let empty_command = PreviewApps::from_config("Def= ;ext=avi\n").unwrap();
        assert_eq!(empty_command.apps().len(), 0);
        let auto = PreviewApp::new("Default", "", "", &["avi"]);
        let auto_spec = build_launch_spec(&auto, "C:\\a.avi");
        assert_eq!(auto_spec.command, "C:\\a.avi");
        assert_eq!(auto_spec.args, "");
        assert_eq!(auto_spec.working_dir, "");
        assert_eq!(auto_spec.verb, None);
    }

    #[test]
    fn menu_entry_count_is_capped_at_fifty() {
        let text: String = (0..60)
            .map(|i| format!("App{i}=player.exe;ext=e{i}\n"))
            .collect();
        let apps = PreviewApps::from_config(&text).unwrap();
        let menu = apps.menu_entries(Some(("a.e59", 0)));
        assert_eq!(menu.len(), MAX_MENU_ENTRIES);
        assert_eq!(menu.last().unwrap().id, MP_PREVIEW_APP_MAX);
        assert_eq!(apps.get_preview_app("a.e59"), Some(59));
        // Menu entries stop at 50, but GetPreviewApp still scans all apps and
        // RunApp (which has no menu-cap check in the source) reaches id + 60.
        assert_eq!(apps.run_app(MP_PREVIEW_APP_MIN + 59, "a.e59").unwrap().command, "player.exe");
        assert!(apps.run_app(MP_PREVIEW_APP_MIN + 60, "a.e60").is_err());
    }

    #[test]
    fn request_wire_bytes_are_a_bare_hash() {
        let hash = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D,
            0x0E, 0x0F,
        ];
        let request = PreviewRequest::new(hash);
        assert_eq!(request.to_payload(), hash);
        assert_eq!(request.to_packet()[0], OP_REQUESTPREVIEW);
        assert_eq!(&request.to_packet()[1..], &hash);
        assert_eq!(PreviewRequest::from_payload(&hash).unwrap(), request);
        assert_eq!(PreviewRequest::from_packet(&request.to_packet()).unwrap(), request);
        // eMule accepts nSize >= 16 and reads only the first 16 bytes.
        let mut oversized = hash.to_vec();
        oversized.push(0xFF);
        assert_eq!(PreviewRequest::from_payload(&oversized).unwrap(), request);
    }

    #[test]
    fn answer_wire_bytes_match_opcodes_header() {
        let hash = [0x11u8; 16];
        let frames = vec![vec![1, 2, 3], vec![4, 5]];
        let answer = PreviewAnswer {
            file_hash: hash,
            frames: frames.clone(),
        };
        let expected = vec![
            0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11,
            0x11, 0x11, // hash
            0x02, // frame count
            0x03, 0x00, 0x00, 0x00, 1, 2, 3, // little-endian length + PNG bytes
            0x02, 0x00, 0x00, 0x00, 4, 5,
        ];
        assert_eq!(answer.to_payload().unwrap(), expected);
        assert_eq!(PreviewAnswer::from_payload(&expected).unwrap(), answer);
        assert_eq!(answer.to_packet().unwrap()[0], OP_PREVIEWANSWER);
        assert_eq!(PreviewAnswer::from_packet(&answer.to_packet().unwrap()).unwrap(), answer);

        let failure = PreviewAnswer::failure();
        let expected_failure = vec![0u8; 17];
        assert_eq!(failure.to_payload().unwrap(), expected_failure);
        assert_eq!(PreviewAnswer::from_payload(&expected_failure).unwrap(), failure);
    }

    #[test]
    fn truncated_and_malformed_answers_are_rejected() {
        // 15 bytes: below the 16-byte hash required by ProcessPreviewReq.
        assert!(matches!(
            PreviewRequest::from_payload(&[0u8; 15]),
            Err(PreviewError::Truncated { .. })
        ));
        assert!(matches!(
            PreviewRequest::from_packet(&[]),
            Err(PreviewError::Truncated { .. })
        ));
        assert!(matches!(
            PreviewRequest::from_packet(&[0x91, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Err(PreviewError::InvalidPacket(_))
        ));
        // 16 bytes: hash present but the uint8 frame count is missing.
        assert!(matches!(
            PreviewAnswer::from_payload(&[0u8; 16]),
            Err(PreviewError::Truncated { .. })
        ));
        // Count 1, but only two of the four length bytes are present.
        let mut short_len = vec![0u8; 17];
        short_len[16] = 1;
        short_len.extend_from_slice(&[0x10, 0x00]);
        assert!(matches!(
            PreviewAnswer::from_payload(&short_len),
            Err(PreviewError::Truncated { .. })
        ));
        // Declared frame length exceeds the remaining bytes.
        let mut short_frame = vec![0u8; 17];
        short_frame[16] = 1;
        short_frame.extend_from_slice(&10u32.to_le_bytes());
        short_frame.extend_from_slice(&[1, 2, 3]);
        assert!(matches!(
            PreviewAnswer::from_payload(&short_frame),
            Err(PreviewError::Truncated { .. })
        ));
        // eMule's `nImgSize > nSize` guard: 100 > whole packet length.
        let mut huge = vec![0u8; 17];
        huge[16] = 1;
        huge.extend_from_slice(&100u32.to_le_bytes());
        assert_eq!(
            PreviewAnswer::from_payload(&huge),
            Err(PreviewError::FrameTooLarge {
                len: 100,
                packet: 21
            })
        );
        // Trailing bytes are tolerated by ProcessPreviewAnswer.
        let mut trailing = vec![0u8; 17];
        trailing[16] = 0;
        trailing.push(0xAB);
        assert_eq!(PreviewAnswer::from_payload(&trailing).unwrap(), PreviewAnswer::failure());
        assert!(PreviewAnswer::from_packet(&[0x90, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_err());
    }

    #[test]
    fn invalid_png_frames_are_rejected_without_decoding() {
        assert!(validate_png(&png(1)).is_ok());
        assert!(validate_png(b"not a png").is_err());
        let mut missing_iend = png(2);
        missing_iend.truncate(12);
        assert!(validate_png(&missing_iend).is_err());
    }

    #[test]
    fn frame_grab_state_machine_tracks_partial_and_failed_grabs() {
        let config = GrabConfig::remote_preview([0x42; 16], 7);
        assert_eq!(config.frames_to_grab, 4);
        assert_eq!(config.frame_time(0), 0.0);
        assert_eq!(config.frame_time(3), 150.0);
        let mut grab = FrameGrab::new(config);
        assert_eq!(grab.phase(), GrabPhase::Idle);
        assert!(grab.push_frame(&png(1)).is_err());
        assert!(grab.finish().is_err());

        grab.start().unwrap();
        assert!(grab.start().is_err());
        grab.push_frame(&png(1)).unwrap();
        assert!(grab.push_frame(b"broken png").is_err());
        assert_eq!(grab.phase(), GrabPhase::Grabbing(1));
        grab.push_frame(&png(2)).unwrap();
        grab.fail().unwrap();
        assert_eq!(grab.phase(), GrabPhase::Failed(2));
        assert!(grab.push_frame(&png(3)).is_err());
        assert!(grab.fail().is_err());

        let result = grab.finish().unwrap();
        assert_eq!(result.count, 2);
        assert_eq!(result.sender, 7);
        assert_eq!(result.file_hash, [0x42; 16]);
        assert_eq!(result.frames, vec![png(1), png(2)]);
        let answer = result.to_answer();
        assert_eq!(answer.frames.len(), 2);
        assert!(PreviewAnswer::from_payload(&answer.to_payload().unwrap()).is_ok());
        assert_eq!(grab.phase(), GrabPhase::Finished(2));
        assert!(grab.finish().is_err());

        grab.reset();
        assert_eq!(grab.phase(), GrabPhase::Idle);
        grab.start().unwrap();
        for i in 0..4 {
            grab.push_frame_unchecked(&[i]).unwrap();
        }
        assert_eq!(
            grab.push_frame_unchecked(&[9]),
            Err(PreviewError::TooManyFrames {
                requested: 4,
                accepted: 4
            })
        );
        assert_eq!(grab.finish().unwrap().count, 4);
    }

    #[test]
    fn zero_frame_grab_produces_failure_answer() {
        let mut config = GrabConfig::remote_preview([1; 16], 0);
        config.frames_to_grab = 0;
        let mut grab = FrameGrab::new(config);
        grab.start().unwrap();
        let result = grab.finish().unwrap();
        assert_eq!(result.count, 0);
        assert_eq!(result.to_answer(), PreviewAnswer { file_hash: [1; 16], frames: vec![] });
    }

    #[test]
    fn preview_copy_plan_follows_head_tail_geometry() {
        let large = preview_copy_plan("C:\\temp\\", "01234_movie.avi", 50_000_000).unwrap();
        assert_eq!(large.preview_name, "C:\\temp\\01234_preview.avi");
        assert!(large.full_sized);
        assert_eq!(large.head_bytes, PREVIEW_HEAD_LIMIT);
        assert_eq!(large.tail_offset, 50_000_000 - 2 * PART_SIZE);
        assert_eq!(large.tail_bytes, 2 * PART_SIZE);

        let mpeg = preview_copy_plan("/tmp/", "abcdefg.mpg", 1_000).unwrap();
        assert_eq!(mpeg.preview_name, "/tmp/abcde_preview.mpg");
        assert!(!mpeg.full_sized);
        assert_eq!(mpeg.head_bytes, 1_000);
        assert_eq!(mpeg.tail_bytes, 1_000);
        assert_eq!(mpeg.tail_offset, 0);
        assert!(preview_copy_plan("/tmp/", "", 1).is_err());
    }
}
