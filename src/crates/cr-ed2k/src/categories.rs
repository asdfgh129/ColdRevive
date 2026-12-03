//! eMule 0.60d download categories and auto-categorisation (P2-05, 1:1 behaviour).
//!
//! # Source basis (read-only baseline: `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! | Source | Function / symbol | What this module pins |
//! |---|---|---|
//! | `Preferences.h` | `struct Category_Struct` (114-128); `AddCat`/`GetCatCount`/`GetCatFilter`/`GetCatFilterNeg`/`GetCategory`/`GetCatPath` (1196-1205); `catMap` (1441) | registry fields, index validity (`0 <= index < count`), index-0 = "All" |
//! | `Preferences.cpp` | `SaveCats` (2492-2519), `LoadCats` (2521-2558), `RemoveCat` (2560), `SetCatFilter` (2569), `MoveCat` (2598-2613), `GetCatColor` (2615) | `Category.ini` sections/keys and defaults, `Count = count - 1` off-by-one, path fallback, category reordering |
//! | `CatDialog.cpp` | `UpdateData` (91-108), `Localize`/priority combo (117-141), `OnBnClickedOk` (151-206) | `prio` = combo index 0/1/2 (low/normal/high), regexp activation via `filter == 18`, `autocat` regex validation |
//! | `DownloadQueue.cpp` | `ResetCatParts` (1129), `SetCatPrio` (1141), `RemoveAutoPrioInCat` (1160), `SetCatStatus` (1175), `MoveCat` (1226), `SetAutoCat` (1265) | bulk category operations, `cat == 0`/`(UINT)-1`/`(UINT)-2` scopes, reverse-order auto-cat |
//! | `PartFile.cpp` | `GetCategory` (4549), `HasDefaultCategory` (4556), `SetCategory` (4635), `FT_CATEGORY` read (834-838) / write (1293-1297), `CheckShowItemInGivenCat` (5174-5242) | out-of-range category -> 0, tag codec, filter switch and negator |
//! | `PartFile.h` | `PR_LOW=0`, `PR_NORMAL=1`, `PR_HIGH=2`, `PR_AUTO=5` (35-40); `EPartFileStatus` (21-33) | priority and status values |
//! | `Opcodes.h` | `FT_CATEGORY 0x53` (389); `TAGTYPE_UINT32 0x03` (424) | tag id and type |
//! | `Packets.cpp` | `CTag::WriteTagToFile` (643-684); `CTag` reader (434) | `<type u8><name_len u16><name><u32 LE>` tag bytes |
//! | `OtherFunctions.cpp` | `RegularExpressionMatch` / `IsRegExpValid` (3323-3346), `PathMatchSpec` call site (`DownloadQueue.cpp:1288`), `MakeFoldername` (1168-1174) | full-string regex matching, wildcard rules, path normalisation |
//! | `TransferWnd.cpp` | `AddCategory` (1123-1145), `OnInitDialog` cat-0 setup (187-190) | new-category defaults and the special "All" category |
//!
//! # `Category_Struct` fields (all mirrored by [`Category`])
//!
//! `strIncomingPath`, `strTitle`, `strComment`, `color` (COLORREF), `prio` (A4AF
//! start priority), `autocat` (extension/wildcard list or regex source), `regexp`
//! (category view filter), `filter` (int filter id), `filterNeg`, `care4all`,
//! `ac_regexpeval`, `downloadInAlphabeticalOrder`.
//!
//! # Filter rules (`CheckShowItemInGivenCat`, `PartFile.cpp:5174-5242`)
//!
//! ```text
//! 0 all                1 all not assigned      2 not completed     3 completed
//! 4 waiting            5 transferring          6 erroneous         7 paused
//! 8 stopped            10 Video                11 Audio            12 Archive
//! 13 CDImage           14 Doc                  15 Pic              16 Program
//! 18 regexp (uses Category::regexp)            20 EmuleCollection
//! ```
//!
//! Early exits are reproduced exactly: `inCategory >= count` -> false;
//! `(category == inCategory && filter == 0)` -> true *before* negation;
//! `inCategory > 0` with a different file category and `care4all == false` ->
//! false. Filters 4..8 only apply to part files. The last step negates the
//! result when `filterNeg` is set.
//!
//! # Auto-cat rules (`DownloadQueue.cpp:1265-1301`)
//!
//! Categories are scanned **from the highest index down to 1**; the first
//! match wins. Category 0 is never a target and files already in a category
//! (>0) are skipped. When `ac_regexpeval` is set, `autocat` is a full-string
//! (`regex_match`) regex, case-sensitive. Otherwise the string is lowercased,
//! split on `|`, and each token is matched as a wildcard (`PathMatchSpec`) or
//! case-insensitive substring of the file name.
//!
//! **Source quirk:** 0.60d's token loop contains `if (!cmpExt.IsEmpty()) break;`
//! (line 1284), so with ATL `CString::Tokenize` it breaks on the *first*
//! non-empty token and the wildcard/substring test below is skipped. The
//! literal behaviour is available as [`CategoryRegistry::auto_cat_index`]
//! (and [`CategoryRegistry::set_auto_cat`]); for a usable `|` list,
//! [`CategoryRegistry::auto_cat_index_all_tokens`] applies the same test to
//! every token. Both retain the other 0.60d quirk: a wildcard at index 0 of a
//! token is *not* treated as a wildcard (`FindOneOf("*?")` returns 0), only as
//! a literal substring.
//!
//! # Persistence
//!
//! `Category.ini` (`SaveCats`/`LoadCats`): section `[General]`, key `Count`
//! holding `catCount - 1`; sections `[Cat#i]` with keys `Title`, `Incoming`,
//! `Comment`, `RegularExpression`, `Color` (int COLORREF), `a4afPriority`,
//! `AutoCat`, `Filter`, `FilterNegator`, `AutoCatAsRegularExpression`,
//! `downloadInAlphabeticalOrder`, `Care4All`. 0.60d *writes* `AutoCat` but
//! *reads* `Autocat`; lookup here is ASCII-case-insensitive, so both spellings
//! are accepted. Missing keys use the source defaults; a `Count` larger than
//! the number of present sections creates default-initialized categories.
//!
//! `FT_CATEGORY (0x53)` is a `TAGTYPE_UINT32 (0x03)` old-style eD2K tag in
//! `.part.met`: `03 01 00 53 <u32 LE>`; eMule writes it only for a non-zero
//! category. Decoding also accepts the compact-name form (`83 53 <u32 LE>`).
//!
//! # Boundaries
//!
//! - The regex engine here is a small backtracking subset: literals, `.`,
//!   character classes/ranges with `^` negation, `^`/`$` anchors, grouping,
//!   `|`, and `*`/`+`/`?` greedy quantifiers, with **full-string match**
//!   semantics. It is **not** full PCRE/std::regex: no `{m,n}`, lazy
//!   quantifiers, backreferences, look-around, word boundaries, Unicode
//!   properties or case-insensitive flags. Invalid patterns return
//!   [`CategoriesError::InvalidRegex`].
//! - Wildcard matching implements the `*` / `?` subset of `PathMatchSpec`,
//!   case-insensitively; the Windows-specific `<`, `>`, `"` constructs are not
//!   reproduced.
//! - Filesystem work in the source (`CreateDirectory`, `IsShareableDirectory`,
//!   `sharedfiles->Reload`, part-file saving) is outside this pure codec;
//!   [`normalize_incoming_path`] only performs the `MakeFoldername` string part.
//! - `GetED2KFileTypeID`'s ~193-entry extension table lives in
//!   `OtherFunctions.cpp:1348-1575` and belongs to the file-type module, not
//!   to categories. Callers pass an [`Ed2kFileType`]; a small helper for the
//!   common extensions is provided for convenience.
//! - Priority/status application mutates the supplied [`CategoryFileState`]
//!   slice; sorting, disk-space checks and UI notification are not done here.

use std::collections::HashMap;
use std::fmt;

/// `Opcodes.h:389`.
pub const FT_CATEGORY: u8 = 0x53;
/// `Opcodes.h:424`.
pub const TAGTYPE_UINT32: u8 = 0x03;
/// `PartFile.h:36-40`.
pub const PR_LOW: u8 = 0;
pub const PR_NORMAL: u8 = 1;
pub const PR_HIGH: u8 = 2;
pub const PR_AUTO: u8 = 5;
/// `CLR_NONE` (COLORREF `-1`), written by `SaveCats`.
pub const CLR_NONE: u32 = 0xffff_ffff;

/// Index 0, the "All" category (`TransferWnd.cpp:187-190`).
pub const CATEGORY_ALL: usize = 0;
/// `(UINT)-1` in `SetCatStatus`: apply to every file.
pub const SCOPE_ALL: usize = usize::MAX;
/// `(UINT)-2` in `SetCatStatus`: apply to unassigned files only.
pub const SCOPE_ALL_NOT_ASSIGNED: usize = usize::MAX - 1;

/// Filter ids used by `CheckShowItemInGivenCat`.
pub const FILTER_ALL: i32 = 0;
pub const FILTER_NOT_ASSIGNED: i32 = 1;
pub const FILTER_NOT_COMPLETED: i32 = 2;
pub const FILTER_COMPLETED: i32 = 3;
pub const FILTER_WAITING: i32 = 4;
pub const FILTER_TRANSFERRING: i32 = 5;
pub const FILTER_ERRONEOUS: i32 = 6;
pub const FILTER_PAUSED: i32 = 7;
pub const FILTER_STOPPED: i32 = 8;
pub const FILTER_VIDEO: i32 = 10;
pub const FILTER_AUDIO: i32 = 11;
pub const FILTER_ARCHIVE: i32 = 12;
pub const FILTER_CDIMAGE: i32 = 13;
pub const FILTER_DOCUMENT: i32 = 14;
pub const FILTER_IMAGE: i32 = 15;
pub const FILTER_PROGRAM: i32 = 16;
pub const FILTER_REGEXP: i32 = 18;
pub const FILTER_EMULE_COLLECTION: i32 = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CategoriesError {
    InvalidCategory(usize),
    Truncated(&'static str),
    InvalidTag(&'static str),
    InvalidPriority(u8),
    InvalidRegex(String),
    MalformedIni { line: usize },
    InvalidInteger { key: String, line: usize },
}

impl fmt::Display for CategoriesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CategoriesError::InvalidCategory(i) => write!(f, "invalid category index {i}"),
            CategoriesError::Truncated(what) => write!(f, "truncated {what}"),
            CategoriesError::InvalidTag(what) => write!(f, "invalid eD2K tag: {what}"),
            CategoriesError::InvalidPriority(p) => write!(f, "invalid category priority {p}"),
            CategoriesError::InvalidRegex(p) => write!(f, "invalid regular expression {p:?}"),
            CategoriesError::MalformedIni { line } => write!(f, "malformed Category.ini line {line}"),
            CategoriesError::InvalidInteger { key, line } => {
                write!(f, "invalid integer for {key} on Category.ini line {line}")
            }
        }
    }
}

impl std::error::Error for CategoriesError {}

pub type CategoriesResult<T> = Result<T, CategoriesError>;

/// 1:1 mirror of `Category_Struct` (`Preferences.h:114-128`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    pub incoming_path: String,
    pub title: String,
    pub comment: String,
    pub color: u32,
    pub prio: u8,
    pub autocat: String,
    pub regexp: String,
    pub filter: i32,
    pub filter_neg: bool,
    pub care4all: bool,
    pub ac_regexpeval: bool,
    pub download_in_alphabetical_order: bool,
}

impl Default for Category {
    /// Defaults from `TransferWnd.cpp:1125-1137` and `LoadCats`.
    fn default() -> Self {
        Self {
            incoming_path: String::new(),
            title: String::new(),
            comment: String::new(),
            color: CLR_NONE,
            prio: PR_NORMAL,
            autocat: String::new(),
            regexp: String::new(),
            filter: FILTER_ALL,
            filter_neg: false,
            care4all: false,
            ac_regexpeval: false,
            download_in_alphabetical_order: false,
        }
    }
}

impl Category {
    /// Validate the two regex-bearing fields as `CatDialog.cpp:183-193` does.
    pub fn validate(&self) -> CategoriesResult<()> {
        if self.ac_regexpeval && !self.autocat.is_empty() {
            compile_regex(&self.autocat)?;
        }
        if self.filter == FILTER_REGEXP && !self.regexp.is_empty() {
            compile_regex(&self.regexp)?;
        }
        Ok(())
    }
}

/// `EPartFileStatus` (`PartFile.h:21-33`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartFileStatus {
    Ready,
    Empty,
    WaitingForHash,
    Hashing,
    Error,
    Insufficient,
    Unknown,
    Paused,
    Completing,
    Complete,
}

/// The subset of `EED2KFileType` relevant to filters 10-16/20.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ed2kFileType {
    Any,
    Audio,
    Video,
    Image,
    Program,
    Archive,
    CdImage,
    Document,
    EmuleCollection,
}

/// Minimal part-file state needed by the category operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryFileState {
    pub file_name: String,
    pub category: usize,
    pub file_type: Ed2kFileType,
    pub is_part_file: bool,
    pub status: PartFileStatus,
    pub is_stopped: bool,
    pub can_resume: bool,
    pub transferring_sources: u32,
    pub last_seen_complete: bool,
    pub auto_down_priority: bool,
    pub down_priority: u8,
}

impl CategoryFileState {
    /// A file state with sane defaults for the non-category fields.
    pub fn new(file_name: &str, category: usize) -> Self {
        Self {
            file_name: file_name.to_owned(),
            category,
            file_type: ed2k_file_type_from_name(file_name),
            is_part_file: true,
            status: PartFileStatus::Ready,
            is_stopped: false,
            can_resume: true,
            transferring_sources: 0,
            last_seen_complete: false,
            auto_down_priority: false,
            down_priority: PR_NORMAL,
        }
    }
}

/// `MP_CANCEL`/`MP_PAUSE`/`MP_STOP`/`MP_RESUME` branches of `SetCatStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatStatus {
    Cancel,
    Pause,
    Stop,
    Resume,
}

/// `catMap` + its operations (`Preferences.h:1196-1205`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryRegistry {
    categories: Vec<Category>,
}

impl Default for CategoryRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl CategoryRegistry {
    /// A fresh registry containing the single "All" category (index 0).
    pub fn new() -> Self {
        let mut all = Category {
            title: "All".to_owned(),
            care4all: true,
            ..Category::default()
        };
        all.incoming_path.clear();
        Self { categories: vec![all] }
    }

    pub fn len(&self) -> usize {
        self.categories.len()
    }

    pub fn is_empty(&self) -> bool {
        self.categories.is_empty()
    }

    /// `AddCat`: append and return the new index (`Preferences.h:1196`).
    pub fn add_category(&mut self, category: Category) -> CategoriesResult<usize> {
        category.validate()?;
        self.categories.push(category);
        Ok(self.categories.len() - 1)
    }

    /// `GetCategory`: `NULL` outside `0 <= index < count` (`Preferences.h:1204`).
    pub fn get_category(&self, index: usize) -> CategoriesResult<&Category> {
        self.categories.get(index).ok_or(CategoriesError::InvalidCategory(index))
    }

    pub fn get_category_mut(&mut self, index: usize) -> CategoriesResult<&mut Category> {
        self.categories
            .get_mut(index)
            .ok_or(CategoriesError::InvalidCategory(index))
    }

    pub fn categories(&self) -> &[Category] {
        &self.categories
    }

    /// `GetCatPath` (`Preferences.h:1205`).
    pub fn get_cat_path(&self, index: usize) -> CategoriesResult<&str> {
        Ok(&self.get_category(index)?.incoming_path)
    }

    /// `GetCatFilter`: out-of-range yields 0 (`Preferences.cpp:2578-2583`).
    pub fn filter_for(&self, index: usize) -> i32 {
        self.categories.get(index).map_or(FILTER_ALL, |c| c.filter)
    }

    /// `GetCatFilterNeg`: out-of-range yields false (`Preferences.cpp:2585`).
    pub fn filter_neg_for(&self, index: usize) -> bool {
        self.categories.get(index).map_or(false, |c| c.filter_neg)
    }

    /// `SetCatFilter` (`Preferences.cpp:2569`).
    pub fn set_cat_filter(&mut self, index: usize, filter: i32) -> CategoriesResult<()> {
        self.get_category_mut(index)?.filter = filter;
        Ok(())
    }

    /// `SetCatFilterNeg` (`Preferences.cpp:2592`).
    pub fn set_cat_filter_neg(&mut self, index: usize, value: bool) -> CategoriesResult<()> {
        self.get_category_mut(index)?.filter_neg = value;
        Ok(())
    }

    /// CatDialog/AddCategory priority (`CatDialog.cpp:181`, `TransferWnd.cpp:1127`).
    pub fn set_prio(&mut self, index: usize, prio: u8) -> CategoriesResult<()> {
        if !matches!(prio, PR_LOW | PR_NORMAL | PR_HIGH) {
            return Err(CategoriesError::InvalidPriority(prio));
        }
        self.get_category_mut(index)?.prio = prio;
        Ok(())
    }

    /// Path setter; `MakeFoldername` is applied to the string (`CatDialog.cpp:164`).
    pub fn set_incoming_path(&mut self, index: usize, path: &str) -> CategoriesResult<()> {
        let normalized = normalize_incoming_path(path);
        self.get_category_mut(index)?.incoming_path = normalized;
        Ok(())
    }

    /// `CPreferences::RemoveCat` (`Preferences.cpp:2560`); callers should also
    /// reassign files via [`CategoryRegistry::reset_cat_parts`].
    pub fn remove_cat(&mut self, index: usize) -> CategoriesResult<()> {
        if index >= self.categories.len() {
            return Err(CategoriesError::InvalidCategory(index));
        }
        self.categories.remove(index);
        Ok(())
    }

    /// `CPreferences::MoveCat` (`Preferences.cpp:2598-2613`).
    pub fn move_cat(&mut self, from: usize, to: usize) -> CategoriesResult<()> {
        if from >= self.categories.len() || to > self.categories.len() || from == to {
            return Err(CategoriesError::InvalidCategory(from.max(to)));
        }
        let cat = self.categories.remove(from);
        let insert_at = if from < to { to - 1 } else { to };
        self.categories.insert(insert_at, cat);
        Ok(())
    }

    /// `CPartFile::GetCategory` (`PartFile.cpp:4549`): an out-of-range index
    /// reads back as 0.
    pub fn normalized_category(&self, category: usize) -> usize {
        if category >= self.categories.len() {
            CATEGORY_ALL
        } else {
            category
        }
    }

    /// `CPartFile::HasDefaultCategory` (`PartFile.cpp:4556`).
    pub fn has_default_category(&self, file: &CategoryFileState) -> bool {
        self.normalized_category(file.category) == CATEGORY_ALL
    }

    /// `CPartFile::SetCategory` (`PartFile.cpp:4635`); the source save step is
    /// out of scope, only the assignment is reproduced.
    pub fn set_category(&self, file: &mut CategoryFileState, category: usize) {
        file.category = self.normalized_category(category);
    }

    /// `CDownloadQueue::ResetCatParts` (`DownloadQueue.cpp:1129-1139`).
    pub fn reset_cat_parts(&self, files: &mut [CategoryFileState], cat: usize) {
        for file in files {
            if file.category == cat {
                file.category = CATEGORY_ALL;
            } else if file.category > cat {
                file.category -= 1;
            }
        }
    }

    /// `CDownloadQueue::SetCatPrio` (`DownloadQueue.cpp:1141-1157`); `cat == 0`
    /// means all files, `PR_AUTO` means auto priority with a `PR_HIGH` seed.
    pub fn apply_category_priority(
        &self,
        files: &mut [CategoryFileState],
        cat: usize,
        new_prio: u8,
    ) -> CategoriesResult<()> {
        if !matches!(new_prio, PR_LOW | PR_NORMAL | PR_HIGH | PR_AUTO) {
            return Err(CategoriesError::InvalidPriority(new_prio));
        }
        for file in files {
            if cat == CATEGORY_ALL || file.category == cat {
                if new_prio == PR_AUTO {
                    file.auto_down_priority = true;
                    file.down_priority = PR_HIGH;
                } else {
                    file.auto_down_priority = false;
                    file.down_priority = new_prio;
                }
            }
        }
        Ok(())
    }

    /// `CDownloadQueue::RemoveAutoPrioInCat` (`DownloadQueue.cpp:1160-1172`).
    pub fn remove_auto_priority_in_cat(
        &self,
        files: &mut [CategoryFileState],
        cat: usize,
        new_prio: u8,
    ) -> CategoriesResult<()> {
        if !matches!(new_prio, PR_LOW | PR_NORMAL | PR_HIGH) {
            return Err(CategoriesError::InvalidPriority(new_prio));
        }
        for file in files {
            if file.auto_down_priority && (cat == CATEGORY_ALL || file.category == cat) {
                file.auto_down_priority = false;
                file.down_priority = new_prio;
            }
        }
        Ok(())
    }

    /// `CDownloadQueue::SetCatStatus` (`DownloadQueue.cpp:1175-1224`).
    /// `SCOPE_ALL` covers every file, `SCOPE_ALL_NOT_ASSIGNED` only category 0,
    /// and 0 uses the category view filter (`CheckShowItemInGivenCat`).
    pub fn apply_category_status(
        &self,
        files: &mut Vec<CategoryFileState>,
        scope: usize,
        status: CatStatus,
    ) {
        let mut i = 0;
        while i < files.len() {
            let selected = if scope == SCOPE_ALL {
                true
            } else if scope == SCOPE_ALL_NOT_ASSIGNED {
                files[i].category == CATEGORY_ALL
            } else if scope == CATEGORY_ALL {
                self.check_show_item_in_given_cat(&files[i], CATEGORY_ALL)
            } else {
                scope == files[i].category
            };
            if !selected {
                i += 1;
                continue;
            }
            match status {
                CatStatus::Cancel => {
                    files.remove(i);
                }
                CatStatus::Pause => {
                    files[i].status = PartFileStatus::Paused;
                    i += 1;
                }
                CatStatus::Stop => {
                    files[i].is_stopped = true;
                    i += 1;
                }
                CatStatus::Resume => {
                    if files[i].can_resume {
                        if files[i].status == PartFileStatus::Insufficient {
                            // ResumeFileInsufficient: stays non-paused.
                            files[i].is_stopped = false;
                        } else {
                            files[i].status = PartFileStatus::Ready;
                            files[i].is_stopped = false;
                        }
                    }
                    i += 1;
                }
            }
        }
    }

    /// `CDownloadQueue::MoveCat` (`DownloadQueue.cpp:1226-1243`), including the
    /// `to -= (from < to)` adjustment. Registry order must be updated with
    /// [`CategoryRegistry::move_cat`] separately.
    pub fn remap_file_categories(
        &self,
        files: &mut [CategoryFileState],
        from: usize,
        to: usize,
    ) -> CategoriesResult<()> {
        if from >= self.categories.len() || to > self.categories.len() {
            return Err(CategoriesError::InvalidCategory(from.max(to)));
        }
        let to = to - usize::from(from < to);
        let cmin = from.min(to);
        let cmax = from.max(to);
        for file in files {
            let mut mycat = file.category;
            if (cmin..=cmax).contains(&mycat) {
                if mycat == from {
                    mycat = to;
                } else if from < to {
                    mycat -= 1;
                } else {
                    mycat += 1;
                }
            }
            file.category = mycat;
        }
        Ok(())
    }

    /// `CPartFile::CheckShowItemInGivenCat` (`PartFile.cpp:5174-5242`).
    pub fn check_show_item_in_given_cat(
        &self,
        file: &CategoryFileState,
        in_category: usize,
    ) -> bool {
        if in_category >= self.categories.len() {
            return false;
        }
        let myfilter = self.filter_for(in_category);
        if in_category == self.normalized_category(file.category) && myfilter == FILTER_ALL {
            return true;
        }
        if in_category > CATEGORY_ALL
            && self.normalized_category(file.category) != in_category
            && !self.categories[in_category].care4all
        {
            return false;
        }

        let mut ret = myfilter <= 0;
        if !ret && (myfilter < 4 || myfilter > 8 || file.is_part_file) {
            ret = match myfilter {
                FILTER_NOT_ASSIGNED => self.normalized_category(file.category) == CATEGORY_ALL,
                FILTER_NOT_COMPLETED => file.is_part_file,
                FILTER_COMPLETED => !file.is_part_file,
                FILTER_WAITING => {
                    matches!(file.status, PartFileStatus::Ready | PartFileStatus::Empty)
                        && file.transferring_sources == 0
                }
                FILTER_TRANSFERRING => {
                    matches!(file.status, PartFileStatus::Ready | PartFileStatus::Empty)
                        && file.transferring_sources > 0
                }
                FILTER_ERRONEOUS => file.status == PartFileStatus::Error,
                FILTER_PAUSED => file.status == PartFileStatus::Paused || file.is_stopped,
                FILTER_STOPPED => file.last_seen_complete,
                FILTER_VIDEO => file.file_type == Ed2kFileType::Video,
                FILTER_AUDIO => file.file_type == Ed2kFileType::Audio,
                FILTER_ARCHIVE => file.file_type == Ed2kFileType::Archive,
                FILTER_CDIMAGE => file.file_type == Ed2kFileType::CdImage,
                FILTER_DOCUMENT => file.file_type == Ed2kFileType::Document,
                FILTER_IMAGE => file.file_type == Ed2kFileType::Image,
                FILTER_PROGRAM => file.file_type == Ed2kFileType::Program,
                FILTER_REGEXP => match compile_regex(&self.categories[in_category].regexp) {
                    Ok(re) => regex_full_match(&re, &file.file_name),
                    Err(_) => false,
                },
                FILTER_EMULE_COLLECTION => file.file_type == Ed2kFileType::EmuleCollection,
                _ => false,
            };
        }
        if self.filter_neg_for(in_category) {
            !ret
        } else {
            ret
        }
    }

    /// `SetAutoCat` matching with the literal 0.60d token-loop quirk.
    pub fn auto_cat_index(
        &self,
        file_name: &str,
        current_category: usize,
    ) -> CategoriesResult<Option<usize>> {
        self.auto_cat_index_impl(file_name, current_category, true)
    }

    /// Same rules, but tests every `|` token (the intended behaviour of the
    /// loop at `DownloadQueue.cpp:1282-1294`; see module docs).
    pub fn auto_cat_index_all_tokens(
        &self,
        file_name: &str,
        current_category: usize,
    ) -> CategoriesResult<Option<usize>> {
        self.auto_cat_index_impl(file_name, current_category, false)
    }

    fn auto_cat_index_impl(
        &self,
        file_name: &str,
        current_category: usize,
        source_quirks: bool,
    ) -> CategoriesResult<Option<usize>> {
        if self.categories.len() < 2 || current_category > CATEGORY_ALL {
            return Ok(None);
        }
        for index in (1..self.categories.len()).rev() {
            let cat = &self.categories[index];
            if cat.autocat.is_empty() {
                continue;
            }
            let found = if cat.ac_regexpeval {
                let re = compile_regex(&cat.autocat)?;
                regex_full_match(&re, file_name)
            } else {
                let fullname = file_name.to_lowercase();
                let catex = cat.autocat.to_lowercase();
                let mut found = false;
                let mut start = 0;
                // ATL Tokenize: skip leading delimiters, return each token,
                // then an empty token when the input is exhausted.
                loop {
                    let rest = &catex[start..];
                    let token = if let Some(off) = rest.find('|') {
                        let token = &rest[..off];
                        start += off + 1;
                        token
                    } else {
                        let token = rest;
                        start = catex.len();
                        token
                    };
                    let is_empty = token.is_empty();
                    if source_quirks && !is_empty {
                        break;
                    }
                    if !is_empty || source_quirks {
                        let wildcard_at = token.find(['*', '?']);
                        if wildcard_at.is_some_and(|at| at > 0)
                            && path_match_spec(&fullname, token)
                        {
                            found = true;
                        }
                        if fullname.contains(token) {
                            found = true;
                        }
                    }
                    if found || start >= catex.len() {
                        break;
                    }
                }
                found
            };
            if found {
                return Ok(Some(index));
            }
        }
        Ok(None)
    }

    /// `CDownloadQueue::SetAutoCat` applied to a file state (uses the literal
    /// 0.60d token-loop behaviour; see [`Self::auto_cat_index`]).
    pub fn set_auto_cat(&self, file: &mut CategoryFileState) -> CategoriesResult<()> {
        if let Some(index) = self.auto_cat_index(&file.file_name, file.category)? {
            file.category = index;
        }
        Ok(())
    }

    /// `CPreferences::SaveCats` as a `Category.ini` string.
    pub fn to_ini_string(&self) -> String {
        let mut out = format!("[General]\nCount={}\n", self.categories.len().saturating_sub(1));
        for (index, cat) in self.categories.iter().enumerate() {
            out.push_str(&format!(
                "\n[Cat#{}]\nTitle={}\nIncoming={}\nComment={}\nRegularExpression={}\n\
                 Color={}\na4afPriority={}\nAutoCat={}\nFilter={}\nFilterNegator={}\n\
                 AutoCatAsRegularExpression={}\ndownloadInAlphabeticalOrder={}\nCare4All={}\n",
                index,
                cat.title,
                cat.incoming_path,
                cat.comment,
                cat.regexp,
                cat.color as i32,
                cat.prio,
                cat.autocat,
                cat.filter,
                ini_bool(cat.filter_neg),
                ini_bool(cat.ac_regexpeval),
                ini_bool(cat.download_in_alphabetical_order),
                ini_bool(cat.care4all),
            ));
        }
        out
    }

    /// `CPreferences::LoadCats` from a `Category.ini` string.
    pub fn from_ini_str(input: &str) -> CategoriesResult<Self> {
        let mut values: HashMap<String, IniValue> = HashMap::new();
        let mut section = "General".to_owned();
        for (line_idx, raw) in input.lines().enumerate() {
            let line_no = line_idx + 1;
            let line = raw.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(inner) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = inner.trim().to_owned();
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or(CategoriesError::MalformedIni { line: line_no })?;
            let key = key.trim();
            if key.is_empty() {
                return Err(CategoriesError::MalformedIni { line: line_no });
            }
            let composite = format!("{}\0{}", section.to_ascii_lowercase(), key.to_ascii_lowercase());
            values.insert(
                composite,
                IniValue {
                    value: value.trim().to_owned(),
                    line: line_no,
                },
            );
        }

        let count = ini_get_int(&values, "General", "Count", 0)?.max(0) as usize;
        let mut categories = Vec::with_capacity(count.saturating_add(1));
        for index in 0..=count {
            let sec = format!("Cat#{index}");
            let mut cat = Category::default();
            cat.title = ini_get_str(&values, &sec, "Title").unwrap_or_default();
            cat.comment = ini_get_str(&values, &sec, "Comment").unwrap_or_default();
            cat.regexp = ini_get_str(&values, &sec, "RegularExpression").unwrap_or_default();
            cat.autocat = ini_get_str(&values, &sec, "AutoCat").unwrap_or_default();
            cat.color = ini_get_int(&values, &sec, "Color", -1)? as i32 as u32;
            cat.prio = ini_get_int(&values, &sec, "a4afPriority", PR_NORMAL as i64)?
                .clamp(0, u8::MAX as i64) as u8;
            cat.filter = ini_get_int(&values, &sec, "Filter", FILTER_ALL as i64)? as i32;
            cat.filter_neg = ini_get_bool(&values, &sec, "FilterNegator");
            cat.ac_regexpeval = ini_get_bool(&values, &sec, "AutoCatAsRegularExpression");
            cat.care4all = ini_get_bool(&values, &sec, "Care4All");
            cat.download_in_alphabetical_order =
                ini_get_bool(&values, &sec, "downloadInAlphabeticalOrder");
            if index == CATEGORY_ALL {
                // LoadCats: index 0 never gets an incoming path here.
                cat.incoming_path.clear();
            } else {
                cat.incoming_path =
                    normalize_incoming_path(&ini_get_str(&values, &sec, "Incoming").unwrap_or_default());
            }
            cat.validate()?;
            categories.push(cat);
        }
        Ok(Self { categories })
    }
}

struct IniValue {
    value: String,
    line: usize,
}

fn ini_key(section: &str, key: &str) -> String {
    format!("{}\0{}", section.to_ascii_lowercase(), key.to_ascii_lowercase())
}

fn ini_get_str(values: &HashMap<String, IniValue>, section: &str, key: &str) -> Option<String> {
    // 0.60d writes "AutoCat" but reads "Autocat"; keys are case-insensitive here.
    values.get(&ini_key(section, key)).map(|v| v.value.clone())
}

fn ini_get_int(
    values: &HashMap<String, IniValue>,
    section: &str,
    key: &str,
    default: i64,
) -> CategoriesResult<i64> {
    match values.get(&ini_key(section, key)) {
        None => Ok(default),
        Some(value) => value.value.parse::<i64>().map_err(|_| CategoriesError::InvalidInteger {
            key: key.to_owned(),
            line: value.line,
        }),
    }
}

fn ini_get_bool(values: &HashMap<String, IniValue>, section: &str, key: &str) -> bool {
    values
        .get(&ini_key(section, key))
        .is_some_and(|v| matches!(v.value.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

fn ini_bool(value: bool) -> &'static str {
    if value { "1" } else { "0" }
}

/// The string part of `MakeFoldername` (`OtherFunctions.cpp:1168-1174`):
/// remove trailing separators; leave an empty path empty. The source's
/// canonicalisation, shareability check and directory creation are not done.
pub fn normalize_incoming_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let stripped = trimmed.trim_end_matches(['\\', '/']);
    if stripped.is_empty() {
        trimmed.chars().next().unwrap().to_string()
    } else {
        stripped.to_owned()
    }
}

/// Encode `CTag(FT_CATEGORY, value)` in the old eD2K met-file form written by
/// `CTag::WriteTagToFile` (`PartFile.cpp:1293-1297`).
pub fn encode_ft_category(category: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(8);
    out.push(TAGTYPE_UINT32);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.push(FT_CATEGORY);
    out.extend_from_slice(&category.to_le_bytes());
    out
}

/// Decode an `FT_CATEGORY` tag (`PartFile.cpp:834-838`): the tag must be
/// UINT32 with numeric name 0x53; compact-name tags are accepted on input.
pub fn decode_ft_category(bytes: &[u8]) -> CategoriesResult<u32> {
    let (type_id, name, value_at) = if bytes.first().is_some_and(|t| t & 0x80 != 0) {
        let bytes = bytes.get(..6).ok_or(CategoriesError::Truncated("FT_CATEGORY tag"))?;
        (bytes[0] & 0x7f, bytes[1], 2)
    } else {
        let bytes = bytes.get(..8).ok_or(CategoriesError::Truncated("FT_CATEGORY tag"))?;
        let name_len = u16::from_le_bytes([bytes[1], bytes[2]]);
        if name_len != 1 {
            return Err(CategoriesError::InvalidTag("FT_CATEGORY name length"));
        }
        (bytes[0], bytes[3], 4)
    };
    if type_id != TAGTYPE_UINT32 {
        return Err(CategoriesError::InvalidTag("FT_CATEGORY type is not UINT32"));
    }
    if name != FT_CATEGORY {
        return Err(CategoriesError::InvalidTag("tag is not FT_CATEGORY"));
    }
    let tail = bytes.get(value_at..value_at + 4).ok_or(CategoriesError::Truncated("FT_CATEGORY value"))?;
    Ok(u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]))
}

/// Common extension classification; the authoritative full table is in
/// `OtherFunctions.cpp:1348-1575` (out of scope for this module).
pub fn ed2k_file_type_from_name(file_name: &str) -> Ed2kFileType {
    let Some(dot) = file_name.rfind('.') else {
        return Ed2kFileType::Any;
    };
    let ext = file_name[dot..].to_ascii_lowercase();
    match ext.as_str() {
        ".aac" | ".ac3" | ".flac" | ".m4a" | ".mp3" | ".ogg" | ".wav" | ".wma" => Ed2kFileType::Audio,
        ".avi" | ".divx" | ".flv" | ".m4v" | ".mkv" | ".mov" | ".mp4" | ".wmv" => Ed2kFileType::Video,
        ".bmp" | ".gif" | ".jpeg" | ".jpg" | ".png" | ".tif" => Ed2kFileType::Image,
        ".zip" | ".rar" | ".7z" | ".tar" | ".gz" => Ed2kFileType::Archive,
        ".iso" | ".bin" | ".cue" | ".nrg" | ".mdf" => Ed2kFileType::CdImage,
        ".doc" | ".docx" | ".odt" | ".pdf" | ".rtf" | ".txt" => Ed2kFileType::Document,
        ".exe" | ".msi" | ".rpm" | ".deb" => Ed2kFileType::Program,
        ".emulecollection" => Ed2kFileType::EmuleCollection,
        _ => Ed2kFileType::Any,
    }
}

// --- Small regex subset (full-string match, like std::regex_match) ----------

#[derive(Debug, Clone)]
enum ClassItem {
    Ch(char),
    Range(char, char),
}

#[derive(Debug, Clone)]
enum ReNode {
    Lit(char),
    Any,
    Class { negated: bool, items: Vec<ClassItem> },
    Repeat { node: Box<ReNode>, min: usize, max: Option<usize> },
    Alt(Vec<Vec<ReNode>>),
    Start,
    End,
}

type RePattern = Vec<Vec<ReNode>>;

fn compile_regex(pattern: &str) -> CategoriesResult<RePattern> {
    let mut parser = ReParser {
        chars: pattern.chars().collect(),
        pos: 0,
    };
    let parsed = parser.parse_alternatives()?;
    if parser.pos != parser.chars.len() {
        return Err(CategoriesError::InvalidRegex(pattern.to_owned()));
    }
    Ok(parsed)
}

struct ReParser {
    chars: Vec<char>,
    pos: usize,
}

impl ReParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn parse_alternatives(&mut self) -> CategoriesResult<RePattern> {
        let mut alternatives = vec![self.parse_sequence()?];
        while self.peek() == Some('|') {
            self.pos += 1;
            alternatives.push(self.parse_sequence()?);
        }
        Ok(alternatives)
    }

    fn parse_sequence(&mut self) -> CategoriesResult<Vec<ReNode>> {
        let mut seq = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.parse_atom()?;
            let node = match self.peek() {
                Some('*') => {
                    self.pos += 1;
                    ReNode::Repeat { node: Box::new(atom), min: 0, max: None }
                }
                Some('+') => {
                    self.pos += 1;
                    ReNode::Repeat { node: Box::new(atom), min: 1, max: None }
                }
                Some('?') => {
                    self.pos += 1;
                    ReNode::Repeat { node: Box::new(atom), min: 0, max: Some(1) }
                }
                _ => atom,
            };
            seq.push(node);
        }
        Ok(seq)
    }

    fn parse_atom(&mut self) -> CategoriesResult<ReNode> {
        let c = self.chars[self.pos];
        self.pos += 1;
        match c {
            '^' => Ok(ReNode::Start),
            '$' => Ok(ReNode::End),
            '.' => Ok(ReNode::Any),
            '*' | '+' | '?' => Err(CategoriesError::InvalidRegex("nothing to repeat".to_owned())),
            '\\' => {
                let escaped = self
                    .peek()
                    .ok_or_else(|| CategoriesError::InvalidRegex("dangling escape".to_owned()))?;
                self.pos += 1;
                Ok(ReNode::Lit(escaped))
            }
            '[' => self.parse_class(),
            '(' => {
                let alternatives = self.parse_alternatives()?;
                if self.peek() != Some(')') {
                    return Err(CategoriesError::InvalidRegex("unclosed group".to_owned()));
                }
                self.pos += 1;
                Ok(ReNode::Alt(alternatives))
            }
            ')' | '|' => Err(CategoriesError::InvalidRegex("unexpected delimiter".to_owned())),
            other => Ok(ReNode::Lit(other)),
        }
    }

    fn parse_class(&mut self) -> CategoriesResult<ReNode> {
        let negated = self.peek() == Some('^');
        if negated {
            self.pos += 1;
        }
        let mut items = Vec::new();
        let mut closed = false;
        while let Some(c) = self.peek() {
            self.pos += 1;
            if c == ']' {
                closed = true;
                break;
            }
            let first = if c == '\\' {
                let escaped = self
                    .peek()
                    .ok_or_else(|| CategoriesError::InvalidRegex("dangling class escape".to_owned()))?;
                self.pos += 1;
                escaped
            } else {
                c
            };
            if self.peek() == Some('-') && self.chars.get(self.pos + 1).is_some_and(|&n| n != ']') {
                self.pos += 1;
                let last = self.chars[self.pos];
                self.pos += 1;
                let last = if last == '\\' {
                    let escaped = self.peek().ok_or_else(|| {
                        CategoriesError::InvalidRegex("dangling class escape".to_owned())
                    })?;
                    self.pos += 1;
                    escaped
                } else {
                    last
                };
                if first > last {
                    return Err(CategoriesError::InvalidRegex("reversed class range".to_owned()));
                }
                items.push(ClassItem::Range(first, last));
            } else {
                items.push(ClassItem::Ch(first));
            }
        }
        if !closed || items.is_empty() {
            return Err(CategoriesError::InvalidRegex("invalid character class".to_owned()));
        }
        Ok(ReNode::Class { negated, items })
    }
}

fn regex_full_match(pattern: &RePattern, text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    pattern
        .iter()
        .any(|seq| match_sequence(seq, 0, &chars, 0).contains(&chars.len()))
}

fn node_matches(node: &ReNode, c: char) -> bool {
    match node {
        ReNode::Lit(expected) => *expected == c,
        ReNode::Any => true,
        ReNode::Class { negated, items } => {
            let inside = items.iter().any(|item| match item {
                ClassItem::Ch(ch) => *ch == c,
                ClassItem::Range(first, last) => *first <= c && c <= *last,
            });
            inside != *negated
        }
        ReNode::Start | ReNode::End | ReNode::Alt(_) | ReNode::Repeat { .. } => false,
    }
}

/// All positions reachable after matching `seq[idx..]` from `pos`.
fn match_sequence(seq: &[ReNode], idx: usize, text: &[char], pos: usize) -> Vec<usize> {
    if idx == seq.len() {
        return vec![pos];
    }
    match &seq[idx] {
        ReNode::Start => {
            if pos == 0 {
                match_sequence(seq, idx + 1, text, pos)
            } else {
                Vec::new()
            }
        }
        ReNode::End => {
            if pos == text.len() {
                match_sequence(seq, idx + 1, text, pos)
            } else {
                Vec::new()
            }
        }
        ReNode::Lit(_) | ReNode::Any | ReNode::Class { .. } => {
            if pos < text.len() && node_matches(&seq[idx], text[pos]) {
                match_sequence(seq, idx + 1, text, pos + 1)
            } else {
                Vec::new()
            }
        }
        ReNode::Alt(alternatives) => {
            let mut ends = Vec::new();
            for alt in alternatives {
                for end in match_sequence(alt, 0, text, pos) {
                    ends.extend(match_sequence(seq, idx + 1, text, end));
                }
            }
            ends
        }
        ReNode::Repeat { node, min, max } => {
            let mut ends = Vec::new();
            if *min == 0 {
                ends.extend(match_sequence(seq, idx + 1, text, pos));
            }
            let limit = max.unwrap_or(text.len() + 1);
            let mut frontier = vec![pos];
            for count in 1..=limit {
                let mut next = Vec::new();
                for &p in &frontier {
                    let node_slice = std::slice::from_ref(node.as_ref());
                    for end in match_sequence(node_slice, 0, text, p) {
                        if !next.contains(&end) {
                            next.push(end);
                        }
                    }
                }
                if next.is_empty() {
                    break;
                }
                frontier = next;
                if count >= *min {
                    for &p in &frontier {
                        ends.extend(match_sequence(seq, idx + 1, text, p));
                    }
                }
                if max.is_none() && frontier.iter().all(|&p| p == pos) {
                    break;
                }
            }
            ends
        }
    }
}

/// `PathMatchSpec` subset: full-string, case-insensitive `*` / `?` matching.
fn path_match_spec(name: &str, pattern: &str) -> bool {
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    fn go(name: &[char], pattern: &[char], ni: usize, pi: usize) -> bool {
        if pi == pattern.len() {
            return ni == name.len();
        }
        match pattern[pi] {
            '*' => go(name, pattern, ni, pi + 1) || (ni < name.len() && go(name, pattern, ni + 1, pi)),
            '?' => ni < name.len() && go(name, pattern, ni + 1, pi + 1),
            c => ni < name.len() && name[ni] == c && go(name, pattern, ni + 1, pi + 1),
        }
    }
    go(&name, &pattern, 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg_with_two() -> CategoryRegistry {
        let mut reg = CategoryRegistry::new();
        let mut cat = Category {
            title: "Video".to_owned(),
            incoming_path: "D:\\eMule\\Incoming\\Video\\".to_owned(),
            comment: "movies".to_owned(),
            color: 0x00ff_0000,
            prio: PR_HIGH,
            autocat: "mkv|avi".to_owned(),
            regexp: ".*\\.mkv".to_owned(),
            filter: FILTER_ALL,
            filter_neg: false,
            care4all: true,
            ac_regexpeval: false,
            download_in_alphabetical_order: true,
        };
        reg.add_category(cat.clone()).unwrap();
        let index = reg.len() - 1;
        reg.set_incoming_path(index, &cat.incoming_path).unwrap();
        cat.incoming_path = normalize_incoming_path(&cat.incoming_path);
        *reg.get_category_mut(index).unwrap() = cat;
        reg
    }

    #[test]
    fn field_roundtrip() {
        let reg = reg_with_two();
        let ini = reg.to_ini_string();
        let decoded = CategoryRegistry::from_ini_str(&ini).unwrap();
        assert_eq!(decoded, reg);
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded.get_category(1).unwrap().color, 0x00ff_0000);
        assert_eq!(decoded.get_category(1).unwrap().comment, "movies");
        assert_eq!(decoded.get_category(0).unwrap().incoming_path, "");
    }

    #[test]
    fn extension_match() {
        let mut reg = CategoryRegistry::new();
        let mut cat = Category::default();
        cat.title = "MP3".to_owned();
        cat.autocat = "mp3".to_owned();
        reg.add_category(cat).unwrap();
        let mut cat = Category::default();
        cat.title = "AVI".to_owned();
        cat.autocat = "mkv|avi".to_owned();
        reg.add_category(cat).unwrap();

        assert_eq!(
            reg.auto_cat_index_all_tokens("SONG.MP3", CATEGORY_ALL).unwrap(),
            Some(1)
        );
        assert_eq!(
            reg.auto_cat_index_all_tokens("film.avi", CATEGORY_ALL).unwrap(),
            Some(2)
        );
        // 0.60d's `!IsEmpty()` break skips the test for a normal first token.
        assert_eq!(reg.auto_cat_index("SONG.MP3", CATEGORY_ALL).unwrap(), None);
        // Already assigned files are never re-categorised.
        assert_eq!(reg.auto_cat_index_all_tokens("SONG.MP3", 1).unwrap(), None);

        let mut file = CategoryFileState::new("film.avi", CATEGORY_ALL);
        reg.set_auto_cat(&mut file).unwrap();
        assert_eq!(file.category, CATEGORY_ALL);
    }

    #[test]
    fn regex_and_wildcard_autocat() {
        let mut reg = CategoryRegistry::new();
        let mut cat = Category::default();
        cat.autocat = ".*\\.mkv$".to_owned();
        cat.ac_regexpeval = true;
        reg.add_category(cat).unwrap();
        assert_eq!(
            reg.auto_cat_index("episode.mkv", CATEGORY_ALL).unwrap(),
            Some(1)
        );
        assert_eq!(reg.auto_cat_index("episode.mkv.bak", CATEGORY_ALL).unwrap(), None);

        let mut cat = Category::default();
        cat.autocat = "show*s01*".to_owned();
        reg.add_category(cat).unwrap();
        assert_eq!(
            reg.auto_cat_index_all_tokens("show_name_s01e02.avi", CATEGORY_ALL).unwrap(),
            Some(2)
        );
    }

    #[test]
    fn filter_and_filter_neg() {
        let mut reg = reg_with_two();
        let file = CategoryFileState::new("movie.mkv", CATEGORY_ALL);
        // Direct membership with filter 0 is true even when negated.
        reg.set_cat_filter_neg(CATEGORY_ALL, true).unwrap();
        assert!(reg.check_show_item_in_given_cat(&file, CATEGORY_ALL));
        // Filter 1 (unassigned) is inverted by filterNeg.
        reg.set_cat_filter(1, FILTER_NOT_ASSIGNED).unwrap();
        reg.set_cat_filter_neg(1, true).unwrap();
        assert!(!reg.check_show_item_in_given_cat(&file, 1));
        reg.set_cat_filter_neg(1, false).unwrap();
        assert!(reg.check_show_item_in_given_cat(&file, 1));
        // Without care4all a file assigned elsewhere is excluded from a
        // non-All category; with care4all it is shown (subject to the filter).
        reg.add_category(Category::default()).unwrap();
        let other = CategoryFileState::new("movie.mkv", 1);
        assert!(!reg.check_show_item_in_given_cat(&other, 2));
        reg.get_category_mut(2).unwrap().care4all = true;
        assert!(reg.check_show_item_in_given_cat(&other, 2));
        // Regexp filter: full match and negation.
        reg.set_cat_filter(1, FILTER_REGEXP).unwrap();
        reg.get_category_mut(1).unwrap().regexp = ".*\\.mkv".to_owned();
        assert!(reg.check_show_item_in_given_cat(&file, 1));
        reg.set_cat_filter_neg(1, true).unwrap();
        assert!(!reg.check_show_item_in_given_cat(&file, 1));
        // Out-of-range category never matches.
        assert!(!reg.check_show_item_in_given_cat(&file, 99));
    }

    #[test]
    fn priority_override() {
        let reg = reg_with_two();
        let mut files = vec![
            CategoryFileState::new("a.mkv", CATEGORY_ALL),
            CategoryFileState::new("b.mkv", 1),
            CategoryFileState::new("c.mkv", 1),
        ];
        reg.apply_category_priority(&mut files, 1, PR_HIGH).unwrap();
        assert_eq!(files[0].down_priority, PR_NORMAL);
        assert_eq!(files[1].down_priority, PR_HIGH);
        assert_eq!(files[2].down_priority, PR_HIGH);
        reg.apply_category_priority(&mut files, 0, PR_AUTO).unwrap();
        assert!(files.iter().all(|f| f.auto_down_priority && f.down_priority == PR_HIGH));
        reg.remove_auto_priority_in_cat(&mut files, 0, PR_LOW).unwrap();
        assert!(files.iter().all(|f| !f.auto_down_priority && f.down_priority == PR_LOW));
        assert!(reg.apply_category_priority(&mut files, 1, 99).is_err());
    }

    #[test]
    fn path_and_category_moves() {
        let mut reg = reg_with_two();
        assert_eq!(reg.get_cat_path(1).unwrap(), "D:\\eMule\\Incoming\\Video");
        reg.set_incoming_path(1, "C:/Downloads/Music/").unwrap();
        assert_eq!(reg.get_cat_path(1).unwrap(), "C:/Downloads/Music");
        assert_eq!(normalize_incoming_path(""), "");
        assert_eq!(normalize_incoming_path("\\"), "\\");

        let mut files = vec![
            CategoryFileState::new("a", 0),
            CategoryFileState::new("b", 1),
            CategoryFileState::new("c", 2),
        ];
        reg.add_category(Category::default()).unwrap();
        reg.move_cat(1, 3).unwrap();
        assert_eq!(reg.get_category(2).unwrap().title, "Video");
        reg.remap_file_categories(&mut files, 1, 3).unwrap();
        assert_eq!(files.iter().map(|f| f.category).collect::<Vec<_>>(), vec![0, 2, 1]);
        reg.reset_cat_parts(&mut files, 2);
        assert_eq!(files.iter().map(|f| f.category).collect::<Vec<_>>(), vec![0, 0, 1]);
    }

    #[test]
    fn tag_roundtrip() {
        let bytes = encode_ft_category(7);
        assert_eq!(bytes, vec![0x03, 0x01, 0x00, 0x53, 7, 0, 0, 0]);
        assert_eq!(decode_ft_category(&bytes).unwrap(), 7);
        assert_eq!(decode_ft_category(&[0x83, 0x53, 9, 0, 0, 0]).unwrap(), 9);
        assert_eq!(decode_ft_category(&encode_ft_category(u32::MAX)).unwrap(), u32::MAX);
        assert_eq!(
            decode_ft_category(&[0x02, 0x01, 0x00, 0x53, 1, 0, 0, 0]),
            Err(CategoriesError::InvalidTag("FT_CATEGORY type is not UINT32"))
        );
        assert_eq!(
            decode_ft_category(&[0x03, 0x01, 0x00, 0x01, 1, 0, 0, 0]),
            Err(CategoriesError::InvalidTag("tag is not FT_CATEGORY"))
        );
    }

    #[test]
    fn unknown_category() {
        let reg = reg_with_two();
        assert_eq!(
            reg.get_category(9),
            Err(CategoriesError::InvalidCategory(9))
        );
        assert_eq!(reg.filter_for(9), FILTER_ALL);
        assert!(!reg.filter_neg_for(9));
        assert_eq!(reg.normalized_category(9), CATEGORY_ALL);
        let file = CategoryFileState::new("a", 9);
        assert!(reg.has_default_category(&file));
        assert_eq!(reg.auto_cat_index_all_tokens("film.avi", 9).unwrap(), None);
        let empty = CategoryRegistry { categories: Vec::new() };
        assert!(empty.auto_cat_index_all_tokens("a.mp3", 0).unwrap().is_none());
        assert!(!empty.check_show_item_in_given_cat(&file, 0));
    }

    #[test]
    fn truncated_config() {
        let ini = "[General]\nCount=2\n[Cat#0]\nTitle=All\nCare4All=1\n[Cat#1]\nTitle=Video\n";
        let reg = CategoryRegistry::from_ini_str(ini).unwrap();
        // Source creates default-initialised categories for missing sections.
        assert_eq!(reg.len(), 3);
        assert_eq!(reg.get_category(2).unwrap(), &Category::default());
        assert_eq!(reg.get_category(1).unwrap().title, "Video");

        assert!(matches!(
            CategoryRegistry::from_ini_str("[General]\nCount\n"),
            Err(CategoriesError::MalformedIni { line: 2 })
        ));
        assert!(matches!(
            CategoryRegistry::from_ini_str("[General]\nCount=abc\n"),
            Err(CategoriesError::InvalidInteger { .. })
        ));
        assert_eq!(
            decode_ft_category(&[0x03, 0x01, 0x00, 0x53, 1, 0]),
            Err(CategoriesError::Truncated("FT_CATEGORY tag"))
        );
    }

    #[test]
    fn status_scope_and_validation() {
        let mut reg = reg_with_two();
        reg.set_cat_filter(1, FILTER_ALL).unwrap();
        let mut files = vec![
            CategoryFileState::new("a.mkv", CATEGORY_ALL),
            CategoryFileState::new("b.mkv", 1),
        ];
        reg.apply_category_status(&mut files, SCOPE_ALL_NOT_ASSIGNED, CatStatus::Pause);
        assert_eq!(files[0].status, PartFileStatus::Paused);
        assert_eq!(files[1].status, PartFileStatus::Ready);
        reg.apply_category_status(&mut files, SCOPE_ALL, CatStatus::Cancel);
        assert!(files.is_empty());

        let mut bad = Category::default();
        bad.ac_regexpeval = true;
        bad.autocat = "[".to_owned();
        assert!(reg.add_category(bad).is_err());
    }
}
