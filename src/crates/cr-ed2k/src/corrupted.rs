//! P2-08：完成文件双哈希复核与 `corrupted part` 标记（eMule 0.60d 1:1 移植）。
//!
//! # 源码依据（只读基线 `D:/Source/eMule0.60d-Sources/srchybrid/`）
//!
//! | 源码文件 | 函数 / 位置 | 本模块对应的语义 |
//! | --- | --- | --- |
//! | `PartFile.cpp` | `CPartFile::UpdatePartsInfo` ~2586 | 源可用性统计；不是哈希判定本身，但完成/重取依赖源计数 |
//! | `PartFile.cpp` | `CPartFile::CompleteFile` ~2711 | 完成入口：`bIsHashingDone=false` 时起 hashing 线程，`true` 时起 copying/complete 线程 |
//! | `PartFile.cpp` | `CPartFile::PerformFileCompleteEnd` ~3038 | `FILE_COMPLETION_THREAD_SUCCESS` 后才 `PS_COMPLETE` / `SafeAddKFile` / `RemoveFile` |
//! | `PartFile.cpp` | `CPartFile::HashSinglePart` ~3176（双哈希核心） | `CreateHash` 同时算 MD4 与 AICH part hash；`return !bMD4Error && !bAICHError` |
//! | `PartFile.cpp` | `CPartFile::IsCorruptedPart` ~3260 | `corrupted_list.Find((uint16)partnumber) != NULL` |
//! | `PartFile.cpp` | `CPartFile::FlushBuffer` ~4132（验证/标记发生在 4237-4317） | part 完整→`HashSinglePart`→失败则 `AddGap` + `corrupted_list.AddTail` + `RequestAICHRecovery`；成功则移除标记 |
//! | `PartFile.cpp` | `LoadPartFile` ~824 / ~940 / ~1071 | `FT_CORRUPTED` 读入 `m_uCorruptionLoss`；`FT_CORRUPTEDPARTS` 逗号串按 `%hu` 解析并过滤 `uPart < GetPartCount()` 且去重；加载后已完整 part 移除标记 |
//! | `PartFile.cpp` | `SavePartFile` ~1267 / ~1353 | 仅当 `m_uCorruptionLoss != 0` 写 `FT_CORRUPTED`；仅当列表非空写 `FT_CORRUPTEDPARTS` |
//! | `KnownFile.cpp` | `CKnownFile::CreateHash` ~943 / 1020 / 1032 | 单趟同时生成 MD4（16 字节）与 AICH SHA-1 树（每 `EMBLOCKSIZE` 叶子，内部 `SHA1(left||right)`，`ReCalculateHash` 得根） |
//! | `Opcodes.h` | `FT_CORRUPTED 0x1B`、`FT_CORRUPTEDPARTS 0x24`、~101 `PARTSIZE=9728000`、~134 `EMBLOCKSIZE=184320` | tag ID 与分块常量 |
//! | `Packets.cpp` | `CTag::WriteTagToFile` ~643 | `.part.met` 中的 tag：**不带** 0x80 紧凑标志，名字写成 `u16(1) + u8(id)`；字符串值 `u16(len) + bytes` |
//!
//! # MD4 + AICH 双哈希一致性判定（`HashSinglePart:3178-3257`）
//!
//! 源码原话："Right now we demand that AICH (if we have one) and MD4 agree on a
//! parthash, no matter what ... even if one or both of the hash algorithms were broken."
//! 判定不是「任一通过即可」，而是**两边都不报错**：
//!
//! - `bMD4Checked = HasExpectedMD4HashCount()`；多 part 比 `GetMD4PartHash(part)`，
//!   单 part 比 `GetMD4Hash()`（~3217-3225）。
//! - `bAICHChecked = HasAICHHash() && HasExpectedAICHHashCount() && pPartTree != NULL`；
//!   多 part 比 `GetRawAICHHashSet()[part]`，单 part 比 `GetAICHHash()`（~3232-3241）。
//! - 两边都 check 且 `bMD4Error != bAICHError` 时源码记
//!   `"AICH and MD4 HashSet disagree ..."`（~3249-3251），本模块记为
//!   [`VerdictKind::HashConflict`]；两边都 check 且都失败记
//!   [`VerdictKind::BothMismatch`]；只有一边 check 且失败记
//!   [`VerdictKind::Md4Mismatch`] / [`VerdictKind::AichMismatch`]。
//! - 两边都没有期望哈希时 ~3186-3191 置 `m_bMD4HashsetNeeded /
//!   m_bAICHPartHashsetNeeded = true` 并 `return true`；本模块记为
//!   [`VerdictKind::MissingHashes`]（接受但请求 hashset）。
//! - 最终接受条件恒等于 `(!md4_checked || md4_ok) && (!aich_checked || aich_ok)`，
//!   即源码的 `return !bMD4Error && !bAICHError`（~3257）。
//!
//! # corrupted part 标记与重取流程（`FlushBuffer:4237-4317`）
//!
//! 1. part 完整（`IsComplete`）→ `HashSinglePart(part, &bAICHAgreed)`。
//! 2. 失败：`IDS_ERR_PARTCORRUPT` 日志 → `AddGap(uStart,uEnd)` →
//!    `corrupted_list.AddTail(part)`（先 `IsCorruptedPart` 去重）→
//!    若 `!bNoAICH && !bAICHAgreed` 则 `RequestAICHRecovery(part)` →
//!    `m_uCorruptionLoss += partRange + 1`。本模块见
//!    [`PartVerification::mark_corrupted`] 与 [`PartVerification::decide`]。
//! 3. 成功：`VerifiedData` → 从 `corrupted_list` 移除 → `AddToSharedFiles`。
//! 4. 已标记但不完整的 part，在 ICH 启用时可 `HashSinglePart` 复验；
//!    通过则 `FillGap` + `RemoveBlockFromList` + 移除标记（~4280-4312）。
//!    本模块见 [`PartVerification::recover_with_ich`]。
//! 5. `gaplist.IsEmpty()` 才 `CompleteFile(false)`（~4324-4325），
//!    最终成功由 `PerformFileCompleteEnd` 提交（`PS_COMPLETE`）。
//!
//! 本模块是**纯逻辑/编解码层**：不打开 `.part` 文件、不发包、不持有 socket；
//! `data` 是调用方按 part 边界切好的字节切片。gap 以半开区间 `(start, end)`
//! 的字节范围保存，等价于 `AddGap/FillGap` 的净效果，不建模 eMule 的 `gap_map`。
//! 哈希原语自带实现（MD4/SHA-1），不新增依赖，也不依赖 `crate::sha1`，
//! 因而可以 `rustc --edition 2021 --test corrupted.rs` 独立编译自测。

use std::fmt;

/// `Opcodes.h:101` — eD2k part 大小。
pub const PARTSIZE: u64 = 9_728_000;
/// `Opcodes.h:134` — AICH 叶节点大小。
pub const EMBLOCKSIZE: u64 = 184_320;
/// eMule 旧版（非 large file）分界；`IsLargeFile()` 决定 tag 用 uint32 还是 uint64。
pub const OLD_MAX_EMULE_FILE_SIZE: u64 = 4_290_048_000;
/// `Opcodes.h:365` / `PartFile.cpp:1268` — 累计损坏字节数 tag。
pub const FT_CORRUPTED: u8 = 0x1b;
/// `Opcodes.h:370` / `PartFile.cpp:1362` — 逗号分隔损坏 part 列表 tag。
pub const FT_CORRUPTEDPARTS: u8 = 0x24;

const TAGTYPE_STRING: u8 = 0x02;
const TAGTYPE_UINT32: u8 = 0x03;
const TAGTYPE_UINT64: u8 = 0x0b;
const TAG_COMPACT_NAME: u8 = 0x80;

/// eD2k MD4 / `md4equ` 比较用的 16 字节摘要。
pub type Md4Hash = [u8; 16];
/// `CAICHHash` 的 20 字节 SHA-1 摘要。
pub type AichHash = [u8; 20];

/// 本模块所有公开操作的错误类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    /// `file_size` 为 0、超过 `usize`，或 part 数超过 eMule 的 `uint16` 上限。
    InvalidFileSize(u64),
    /// part 编号 >= `GetPartCount()`。
    InvalidPart { part: u16, part_count: u16 },
    /// 喂入的 part 字节数不足（源码按文件长度推算 `length`）。
    DataTooShort { part: u16, have: usize, need: usize },
    /// 喂入的 part 字节数超过该 part 应有的长度。
    DataTooLong { part: u16, have: usize, need: usize },
    /// hashset 长度与 part 数不符。
    InvalidHashCount { what: &'static str, have: usize, max: usize },
    /// tag 流提前结束（截断包）。
    Truncated(&'static str),
    /// tag 名字 ID 与本函数期望的 ID 不符。
    InvalidTagId(u8),
    /// 不支持的 eD2k tag 值类型。
    UnsupportedTagType(u8),
    /// tag 值本身非法（零长名字、非数字 CSV 等）。
    InvalidTagValue(&'static str),
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFileSize(n) => write!(f, "invalid eMule file size {n}"),
            Self::InvalidPart { part, part_count } => {
                write!(f, "part {part} out of range (count {part_count})")
            }
            Self::DataTooShort { part, have, need } => {
                write!(f, "part {part}: {have} bytes, expected {need}")
            }
            Self::DataTooLong { part, have, need } => {
                write!(f, "part {part}: {have} bytes exceeds {need}")
            }
            Self::InvalidHashCount { what, have, max } => {
                write!(f, "{what} hashset has {have} entries (max {max})")
            }
            Self::Truncated(field) => write!(f, "truncated tag at {field}"),
            Self::InvalidTagId(id) => write!(f, "unexpected tag id 0x{id:02x}"),
            Self::UnsupportedTagType(t) => write!(f, "unsupported tag type 0x{t:02x}"),
            Self::InvalidTagValue(what) => write!(f, "invalid tag value: {what}"),
        }
    }
}

impl std::error::Error for VerifyError {}

/// 本模块Result别名。
pub type Result<T> = std::result::Result<T, VerifyError>;

/// `HashSinglePart` 的分类结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerdictKind {
    /// 两边都没有期望哈希（~3186-3191）；源码仍返回 true，但要求补 hashset。
    MissingHashes,
    /// 所有已启用算法均通过。
    Verified,
    /// 仅 MD4 报错（AICH 未启用或通过）。
    Md4Mismatch,
    /// 仅 AICH 报错（MD4 未启用或通过）。
    AichMismatch,
    /// 两边都 check 且都报错（~3257 返回 false，但 ~3249 不记 disagreement）。
    BothMismatch,
    /// 两边都 check 且结论相反（~3249-3251 的 "disagree" 日志）。
    HashConflict,
}

/// 单个 part 的双哈希判定，字段与源码 `bMD4Checked/bMD4Error/bAICHChecked/bAICHError` 一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartVerdict {
    pub kind: VerdictKind,
    pub md4_checked: bool,
    pub md4_ok: bool,
    pub aich_checked: bool,
    pub aich_ok: bool,
}

impl PartVerdict {
    /// 对应 `HashSinglePart` 的 `return !bMD4Error && !bAICHError`（~3257）。
    pub fn accepted(&self) -> bool {
        (!self.md4_checked || self.md4_ok) && (!self.aich_checked || self.aich_ok)
    }

    /// 对应 `FlushBuffer` 的 `bAICHAgreed`（~4250-4261）：只有 AICH 真正检查过且通过才算。
    pub fn aich_agreed(&self) -> bool {
        self.aich_checked && self.aich_ok
    }
}

/// `FlushBuffer` 在验证失败后对该 part 的处理决策。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedownloadDecision {
    /// part 已接受，无需动作（并移除 corrupted 标记）。
    None,
    /// 缺少期望哈希：置 `m_bMD4HashsetNeeded/m_bAICHPartHashsetNeeded`，向源取 hashset。
    FetchHashsets,
    /// AICH 已同意或无 AICH：按 gap 重新请求该 part 的字节。
    RerequestPart(u16),
    /// `!bNoAICH && !bAICHAgreed`：`RequestAICHRecovery(part)`（~4260-4261）。
    AichRecovery(u16),
    /// 已标记 corrupted 但不完整的 part，ICH 复验通过：`FillGap` 并移除标记（~4280-4312）。
    FillGapFromIch(u16),
}

/// 整个文件复核后的结果快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecheck {
    /// 每个 part 的判定，顺序为 part 编号升序。
    pub part_verdicts: Vec<(u16, PartVerdict)>,
    /// 全文件 eD2k hash（单 part = MD4(data)，多 part = MD4(各 part MD4 串联)）。
    pub file_md4: Md4Hash,
    /// 有期望文件 MD4 时是否一致；无期望值时为 true（未检查）。
    pub file_md4_ok: bool,
    /// 全文件 AICH master hash。
    pub file_aich: AichHash,
    /// 有期望 AICH master 时是否一致；无期望值时为 true（未检查）。
    pub file_aich_ok: bool,
    /// 所有 part 接受、文件级 hash 一致、且 gap 为空 → 可进入 `CompleteFile`。
    pub ready_to_complete: bool,
}

/// 持有一个下载文件的双哈希状态与 corrupted part 集合。
#[derive(Debug, Clone)]
pub struct PartVerification {
    file_size: u64,
    part_count: u16,
    md4_file_hash: Option<Md4Hash>,
    md4_part_hashes: Option<Vec<Md4Hash>>,
    aich_file_hash: Option<AichHash>,
    aich_part_hashes: Option<Vec<AichHash>>,
    md4_hashset_needed: bool,
    aich_part_hashset_needed: bool,
    /// `corrupted_list` + `gaplist` 的净效果，按 part 顺序保存半开字节区间。
    gaps: Vec<(u64, u64)>,
    corrupted: Vec<u16>,
    corruption_loss: u64,
}

impl PartVerification {
    /// 由文件长度建立状态；part 数按 `GetPartCount()`（ceil 分块）导出。
    pub fn new(file_size: u64) -> Result<Self> {
        if file_size == 0 || file_size > usize::MAX as u64 {
            return Err(VerifyError::InvalidFileSize(file_size));
        }
        let parts = file_size / PARTSIZE + u64::from(file_size % PARTSIZE != 0);
        if parts == 0 || parts > u16::MAX as u64 {
            return Err(VerifyError::InvalidFileSize(file_size));
        }
        Ok(Self {
            file_size,
            part_count: parts as u16,
            md4_file_hash: None,
            md4_part_hashes: None,
            aich_file_hash: None,
            aich_part_hashes: None,
            md4_hashset_needed: true,
            aich_part_hashset_needed: true,
            gaps: Vec::new(),
            corrupted: Vec::new(),
            corruption_loss: 0,
        })
    }

    /// `GetFileSize()`。
    pub fn file_size(&self) -> u64 {
        self.file_size
    }

    /// `GetPartCount()`。
    pub fn part_count(&self) -> u16 {
        self.part_count
    }

    /// eMule `IsLargeFile()`：`FT_CORRUPTED` 用 uint64 tag 的判据。
    pub fn is_large_file(&self) -> bool {
        self.file_size > OLD_MAX_EMULE_FILE_SIZE
    }

    /// `m_bMD4HashsetNeeded`。
    pub fn md4_hashset_needed(&self) -> bool {
        self.md4_hashset_needed
    }

    /// `m_bAICHPartHashsetNeeded`。
    pub fn aich_part_hashset_needed(&self) -> bool {
        self.aich_part_hashset_needed
    }

    /// `m_uCorruptionLoss`（`FT_CORRUPTED` 的值）。
    pub fn corruption_loss(&self) -> u64 {
        self.corruption_loss
    }

    /// gap 字节区间（半开）的只读视图。
    pub fn gaps(&self) -> &[(u64, u64)] {
        &self.gaps
    }

    /// 单 part 的期望字节数，对应 `HashSinglePart:3193-3200` 的 `length`。
    pub fn part_len(&self, part: u16) -> Result<usize> {
        self.check_part(part)?;
        let start = u64::from(part) * PARTSIZE;
        let len = if self.file_size - start >= PARTSIZE {
            PARTSIZE
        } else {
            self.file_size - start
        };
        Ok(len as usize)
    }

    /// 设置单 part 文件的 `GetMD4Hash()`（~3225）。
    pub fn with_md4_file_hash(mut self, hash: Md4Hash) -> Self {
        self.md4_file_hash = Some(hash);
        self.md4_hashset_needed = false;
        self
    }

    /// 设置 `GetRawMD4HashSet()` / `GetMD4PartHash(part)`（~3219）。
    pub fn with_md4_part_hashes(mut self, hashes: Vec<Md4Hash>) -> Result<Self> {
        if hashes.len() > self.part_count as usize {
            return Err(VerifyError::InvalidHashCount {
                what: "MD4",
                have: hashes.len(),
                max: self.part_count as usize,
            });
        }
        self.md4_hashset_needed = false;
        self.md4_part_hashes = Some(hashes);
        Ok(self)
    }

    /// 设置 AICH master hash（~3241 单 part 分支、~3202 `HasAICHHash()`）。
    pub fn with_aich_file_hash(mut self, hash: AichHash) -> Self {
        self.aich_file_hash = Some(hash);
        self.aich_part_hashset_needed = false;
        self
    }

    /// 设置 `GetRawAICHHashSet()` / `GetAICHHashSet()[part]`（~3237）。
    pub fn with_aich_part_hashes(mut self, hashes: Vec<AichHash>) -> Result<Self> {
        if hashes.len() > self.part_count as usize {
            return Err(VerifyError::InvalidHashCount {
                what: "AICH",
                have: hashes.len(),
                max: self.part_count as usize,
            });
        }
        self.aich_part_hashset_needed = false;
        self.aich_part_hashes = Some(hashes);
        Ok(self)
    }

    fn check_part(&self, part: u16) -> Result<()> {
        if part >= self.part_count {
            Err(VerifyError::InvalidPart {
                part,
                part_count: self.part_count,
            })
        } else {
            Ok(())
        }
    }

    fn md4_expected(&self, part: u16) -> Option<Md4Hash> {
        if self.part_count > 1 {
            self.md4_part_hashes.as_ref()?.get(part as usize).copied()
        } else {
            self.md4_file_hash
                .or_else(|| self.md4_part_hashes.as_ref()?.first().copied())
        }
    }

    fn aich_expected(&self, part: u16) -> Option<AichHash> {
        if self.part_count > 1 {
            self.aich_part_hashes.as_ref()?.get(part as usize).copied()
        } else {
            self.aich_file_hash
                .or_else(|| self.aich_part_hashes.as_ref()?.first().copied())
        }
    }

    /// 复刻 `HashSinglePart`：对已切好的 part 字节同时算 MD4 与 AICH part hash 并比较。
    ///
    /// `data.len()` 必须等于 [`Self::part_len`]；源码用文件长度推算 `length` 后
    /// 传给 `CreateHash(&m_hpartfile, length, hashresult, phtAICHPartHash)`。
    pub fn verify_part(&self, part: u16, data: &[u8]) -> Result<PartVerdict> {
        self.check_part(part)?;
        let need = self.part_len(part)?;
        if data.len() < need {
            return Err(VerifyError::DataTooShort {
                part,
                have: data.len(),
                need,
            });
        }
        if data.len() > need {
            return Err(VerifyError::DataTooLong {
                part,
                have: data.len(),
                need,
            });
        }

        let (b_md4_checked, b_md4_ok) = match self.md4_expected(part) {
            Some(expected) => (true, md4(data) == expected),
            None => (false, false),
        };

        // `bAICHChecked` 还要求 HasAICHHash()，见 ~3202/3232。
        let (b_aich_checked, b_aich_ok) = if self.aich_file_hash.is_some() {
            match self.aich_expected(part) {
                Some(expected) => {
                    let is_left = if self.part_count > 1 {
                        aich_is_left_branch(part, self.part_count)
                    } else {
                        false
                    };
                    (true, aich_part_hash(data, is_left) == expected)
                }
                None => (false, false),
            }
        } else {
            (false, false)
        };

        let md4_bad = b_md4_checked && !b_md4_ok;
        let aich_bad = b_aich_checked && !b_aich_ok;
        let kind = match (md4_bad, aich_bad) {
            (false, false) => {
                if !b_md4_checked && !b_aich_checked {
                    VerdictKind::MissingHashes
                } else {
                    VerdictKind::Verified
                }
            }
            (true, true) => VerdictKind::BothMismatch,
            (true, false) => {
                if b_aich_checked {
                    VerdictKind::HashConflict
                } else {
                    VerdictKind::Md4Mismatch
                }
            }
            (false, true) => {
                if b_md4_checked {
                    VerdictKind::HashConflict
                } else {
                    VerdictKind::AichMismatch
                }
            }
        };

        Ok(PartVerdict {
            kind,
            md4_checked: b_md4_checked,
            md4_ok: b_md4_ok,
            aich_checked: b_aich_checked,
            aich_ok: b_aich_ok,
        })
    }

    /// `IsCorruptedPart(part)`（~3260-3263）。
    pub fn is_corrupted(&self, part: u16) -> bool {
        self.corrupted.contains(&part)
    }

    /// `corrupted_list` 的只读视图（保持 eMule 的插入顺序）。
    pub fn corrupted_parts(&self) -> &[u16] {
        &self.corrupted
    }

    /// `corrupted_list.AddTail + AddGap + m_uCorruptionLoss += partRange+1`（~4253-4264）。
    pub fn mark_corrupted(&mut self, part: u16) -> Result<()> {
        self.check_part(part)?;
        if !self.corrupted.contains(&part) {
            self.corrupted.push(part);
        }
        let start = u64::from(part) * PARTSIZE;
        let end = start + self.part_len(part)? as u64;
        if !self.gaps.contains(&(start, end)) {
            self.gaps.push((start, end));
            self.gaps.sort_unstable();
            self.corruption_loss = self.corruption_loss.saturating_add(end - start);
        }
        Ok(())
    }

    /// 从 `corrupted_list` 移除 + `FillGap` + 回退 `m_uCorruptionLoss`（~4274-4276）。
    pub fn unmark_corrupted(&mut self, part: u16) -> Result<()> {
        self.check_part(part)?;
        self.corrupted.retain(|&p| p != part);
        let start = u64::from(part) * PARTSIZE;
        let end = start + self.part_len(part)? as u64;
        let before = self.gaps.len();
        self.gaps.retain(|&(s, _)| s < start || s >= end);
        if self.gaps.len() < before {
            self.corruption_loss = self.corruption_loss.saturating_sub(end - start);
        }
        Ok(())
    }

    /// 已标记 part 在 ICH 启用时的复验：通过则 `FillGap` + 移除标记（~4280-4312）。
    pub fn recover_with_ich(&mut self, part: u16, data: &[u8]) -> Result<bool> {
        self.check_part(part)?;
        if !self.is_corrupted(part) {
            return Ok(false);
        }
        let verdict = self.verify_part(part, data)?;
        if !verdict.accepted() {
            return Ok(false);
        }
        self.unmark_corrupted(part)?;
        Ok(true)
    }

    /// 根据 part 判定与 AICH 开关给出重取动作（~4251-4261）。
    pub fn decide(
        &self,
        part: u16,
        verdict: &PartVerdict,
        aich_recovery_allowed: bool,
    ) -> Result<RedownloadDecision> {
        self.check_part(part)?;
        if verdict.kind == VerdictKind::MissingHashes {
            return Ok(RedownloadDecision::FetchHashsets);
        }
        if verdict.accepted() {
            return Ok(RedownloadDecision::None);
        }
        if aich_recovery_allowed && !verdict.aich_agreed() {
            Ok(RedownloadDecision::AichRecovery(part))
        } else {
            Ok(RedownloadDecision::RerequestPart(part))
        }
    }

    /// 完整文件复核：逐 part 跑 [`Self::verify_part`]，更新标记/gap/loss，
    /// 再算文件级 MD4+AICH master，给出是否可进入 `CompleteFile`。
    ///
    /// `data` 多于 `file_size` 时按 `FlushBuffer:4228-4232` 的 "last chance
    /// correction" 截断到 `file_size`；不足则报错。
    pub fn recheck_file(&mut self, data: &[u8]) -> Result<FileRecheck> {
        let size = self.file_size as usize;
        if data.len() < size {
            return Err(VerifyError::DataTooShort {
                part: 0,
                have: data.len(),
                need: size,
            });
        }
        let data = &data[..size];
        let mut verdicts = Vec::with_capacity(self.part_count as usize);
        for part in 0..self.part_count {
            let start = usize::from(part) * PARTSIZE as usize;
            let len = self.part_len(part)?;
            let verdict = self.verify_part(part, &data[start..start + len])?;
            if verdict.accepted() {
                self.unmark_corrupted(part)?;
            } else {
                self.mark_corrupted(part)?;
            }
            if !verdict.md4_checked {
                self.md4_hashset_needed = true;
            }
            if !verdict.aich_checked {
                self.aich_part_hashset_needed = true;
            }
            verdicts.push((part, verdict));
        }

        let file_md4 = ed2k_file_hash(data);
        let file_aich = aich_master_hash(data);
        let file_md4_ok = self.md4_file_hash.map_or(true, |h| h == file_md4);
        let file_aich_ok = self.aich_file_hash.map_or(true, |h| h == file_aich);
        let ready_to_complete = verdicts.iter().all(|(_, v)| v.accepted())
            && file_md4_ok
            && file_aich_ok
            && self.gaps.is_empty();

        Ok(FileRecheck {
            part_verdicts: verdicts,
            file_md4,
            file_md4_ok,
            file_aich,
            file_aich_ok,
            ready_to_complete,
        })
    }

    /// `SavePartFile:1356-1360` 的逗号串（无前导逗号）。
    pub fn corrupted_parts_csv(&self) -> String {
        csv_from_parts(&self.corrupted)
    }

    /// `FT_CORRUPTEDPARTS` tag 的完整字节（`.part.met` 格式）；列表空时源码不写该 tag。
    pub fn encode_corrupted_parts_tag(&self) -> Result<Option<Vec<u8>>> {
        if self.corrupted.is_empty() {
            return Ok(None);
        }
        Ok(Some(encode_corrupted_parts_csv(&self.corrupted_parts_csv())?))
    }

    /// 读入 `FT_CORRUPTEDPARTS` tag，按 ~945-955 过滤非法/越界/重复 part。
    pub fn apply_corrupted_parts_tag(&mut self, bytes: &[u8]) -> Result<()> {
        for part in decode_corrupted_parts_tag(bytes, self.part_count)? {
            if !self.is_corrupted(part) {
                self.corrupted.push(part);
            }
        }
        Ok(())
    }

    /// `FT_CORRUPTED` tag 的完整字节；`m_uCorruptionLoss == 0` 时源码不写。
    pub fn encode_corruption_loss_tag(&self) -> Option<Vec<u8>> {
        encode_corruption_loss_tag_value(self.corruption_loss, self.is_large_file())
    }

    /// 读入 `FT_CORRUPTED` tag 到 `m_uCorruptionLoss`（~824-828）。
    pub fn apply_corruption_loss_tag(&mut self, bytes: &[u8]) -> Result<()> {
        self.corruption_loss = decode_corruption_loss_tag(bytes)?;
        Ok(())
    }
}

/// `SavePartFile:1356-1360`：`",%u"` 只在列表非空时加前导逗号。
pub fn csv_from_parts(parts: &[u16]) -> String {
    parts
        .iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// `LoadPartFile:945-955`：按逗号 token 化，`%hu` 解析，过滤越界与重复。
pub fn parse_corrupted_parts_csv(csv: &[u8], part_count: u16) -> Vec<u16> {
    let mut out = Vec::new();
    for token in csv.split(|&b| b == b',') {
        if token.is_empty() {
            continue;
        }
        let mut value: u32 = 0;
        let mut ok = true;
        for &b in token {
            if !b.is_ascii_digit() {
                ok = false;
                break;
            }
            value = value.saturating_mul(10).saturating_add(u32::from(b - b'0'));
            if value > u32::from(u16::MAX) {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let part = value as u16;
        if part < part_count && !out.contains(&part) {
            out.push(part);
        }
    }
    out
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn u8(&mut self, field: &'static str) -> Result<u8> {
        let b = *self.bytes.get(self.pos).ok_or(VerifyError::Truncated(field))?;
        self.pos += 1;
        Ok(b)
    }

    fn u16(&mut self, field: &'static str) -> Result<u16> {
        let b = self.take(2, field)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn take(&mut self, n: usize, field: &'static str) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(VerifyError::Truncated(field))?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or(VerifyError::Truncated(field))?;
        self.pos = end;
        Ok(slice)
    }
}

/// 读 eD2k tag 头，返回去掉 0x80 标志后的类型字节；同时接受 `.part.met`
/// 的 `u16(1)+u8(id)` 名字形式与线格式的 0x80 紧凑名字形式。
fn read_tag_header(cur: &mut Cursor<'_>, expected_id: u8) -> Result<u8> {
    let mut type_id = cur.u8("tag type")?;
    let compact = type_id & TAG_COMPACT_NAME != 0;
    type_id &= !TAG_COMPACT_NAME;
    let name_id = if compact {
        cur.u8("compact tag name")?
    } else {
        let len = cur.u16("tag name length")?;
        if len == 0 {
            return Err(VerifyError::InvalidTagValue("zero tag name length"));
        }
        if len != 1 {
            return Err(VerifyError::InvalidTagValue("named tag has no numeric id"));
        }
        cur.u8("tag name")?
    };
    if name_id != expected_id {
        return Err(VerifyError::InvalidTagId(name_id));
    }
    Ok(type_id)
}

/// 构造 `FT_CORRUPTEDPARTS` tag 字节；字符串值即 `csv_from_parts` 的输出。
pub fn encode_corrupted_parts_csv(csv: &str) -> Result<Vec<u8>> {
    if csv.len() > u16::MAX as usize {
        return Err(VerifyError::InvalidTagValue("corrupted parts string too long"));
    }
    let mut out = Vec::with_capacity(5 + csv.len());
    out.push(TAGTYPE_STRING);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.push(FT_CORRUPTEDPARTS);
    out.extend_from_slice(&(csv.len() as u16).to_le_bytes());
    out.extend_from_slice(csv.as_bytes());
    Ok(out)
}

/// 解码 `FT_CORRUPTEDPARTS` tag（会校验 tag ID 与类型）。
pub fn decode_corrupted_parts_tag(bytes: &[u8], part_count: u16) -> Result<Vec<u16>> {
    let mut cur = Cursor::new(bytes);
    let type_id = read_tag_header(&mut cur, FT_CORRUPTEDPARTS)?;
    let value = match type_id {
        TAGTYPE_STRING => {
            let len = cur.u16("string length")? as usize;
            cur.take(len, "tag string value")?
        }
        0x11..=0x20 => {
            let len = (type_id - 0x11 + 1) as usize;
            cur.take(len, "short string tag")?
        }
        other => return Err(VerifyError::UnsupportedTagType(other)),
    };
    Ok(parse_corrupted_parts_csv(value, part_count))
}

/// 构造 `FT_CORRUPTED` tag 字节；`large` 对应 `IsLargeFile()`（uint64 vs uint32）。
pub fn encode_corruption_loss_tag_value(value: u64, large: bool) -> Option<Vec<u8>> {
    if value == 0 {
        return None;
    }
    let mut out = Vec::with_capacity(12);
    if large || value > u32::MAX as u64 {
        out.push(TAGTYPE_UINT64);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.push(FT_CORRUPTED);
        out.extend_from_slice(&value.to_le_bytes());
    } else {
        out.push(TAGTYPE_UINT32);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.push(FT_CORRUPTED);
        out.extend_from_slice(&(value as u32).to_le_bytes());
    }
    Some(out)
}

/// 解码 `FT_CORRUPTED` tag；源码 `GetInt64()` 同时接受 uint32 与 uint64 类型。
pub fn decode_corruption_loss_tag(bytes: &[u8]) -> Result<u64> {
    let mut cur = Cursor::new(bytes);
    let type_id = read_tag_header(&mut cur, FT_CORRUPTED)?;
    match type_id {
        TAGTYPE_UINT32 => Ok(u64::from(cur.u32("uint32 tag")?)),
        TAGTYPE_UINT64 => cur.u64("uint64 tag"),
        other => Err(VerifyError::UnsupportedTagType(other)),
    }
}

impl Cursor<'_> {
    fn u32(&mut self, field: &'static str) -> Result<u32> {
        let b = self.take(4, field)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self, field: &'static str) -> Result<u64> {
        let b = self.take(8, field)?;
        let mut out = [0u8; 8];
        out.copy_from_slice(b);
        Ok(u64::from_le_bytes(out))
    }
}

/// RFC 1320 MD4，对应 `CMD4` 在 `CreateHash:952,976-977,1011-1015` 的用法。
pub fn md4(data: &[u8]) -> Md4Hash {
    let mut state = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity((data.len() / 64 + 2) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());
    for block in msg.chunks_exact(64) {
        md4_transform(&mut state, block);
    }
    let mut out = [0u8; 16];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

fn md4_transform(state: &mut [u32; 4], block: &[u8]) {
    let mut x = [0u32; 16];
    for (i, chunk) in block.chunks_exact(4).enumerate() {
        x[i] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);

    // Round 1: F = (b & c) | (!b & d), K = 0.
    for (i, &s) in [3u32, 7, 11, 19].iter().cycle().take(16).enumerate() {
        let f = (b & c) | (!b & d);
        let t = a.wrapping_add(f).wrapping_add(x[i]).rotate_left(s);
        a = d;
        d = c;
        c = b;
        b = t;
    }
    // Round 2: G = (b & c) | (b & d) | (c & d), K = 0x5a827999.
    for i in 0..16 {
        let idx = [0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15][i];
        let s = [3u32, 5, 9, 13][i % 4];
        let g = (b & c) | (b & d) | (c & d);
        let t = a
            .wrapping_add(g)
            .wrapping_add(x[idx])
            .wrapping_add(0x5a82_7999)
            .rotate_left(s);
        a = d;
        d = c;
        c = b;
        b = t;
    }
    // Round 3: H = b ^ c ^ d, K = 0x6ed9eba1.
    for i in 0..16 {
        let idx = [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15][i];
        let s = [3u32, 9, 11, 15][i % 4];
        let h = b ^ c ^ d;
        let t = a
            .wrapping_add(h)
            .wrapping_add(x[idx])
            .wrapping_add(0x6ed9_eba1)
            .rotate_left(s);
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

/// FIPS 180-4 SHA-1，对应 `CAICHHashAlgo`（`KnownFile.cpp:953,1008`）。
pub fn sha1(data: &[u8]) -> AichHash {
    let mut state = [
        0x6745_2301u32,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity((data.len() / 64 + 2) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(64) {
        sha1_transform(&mut state, block);
    }
    let mut out = [0u8; 20];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn sha1_transform(state: &mut [u32; 5], block: &[u8]) {
    let mut w = [0u32; 80];
    for (i, chunk) in block.chunks_exact(4).enumerate() {
        w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    for i in 16..80 {
        w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
    }
    let (mut a, mut b, mut c, mut d, mut e) =
        (state[0], state[1], state[2], state[3], state[4]);
    for (i, &word) in w.iter().enumerate() {
        let (f, k) = match i {
            0..=19 => ((b & c) | (!b & d), 0x5a82_7999),
            20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
            40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
            _ => (b ^ c ^ d, 0xca62_c1d6),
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
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
}

/// 复刻 `CAICHHashTree` 的树形：base 为 `EMBLOCKSIZE`（part 内）或 `PARTSIZE`（文件级）；
/// 奇数块时左子树多拿一块当且仅当 `is_left_branch`（`aich.rs::Node::skeleton` 同源规则）。
fn aich_root(data: &[u8], start: usize, size: usize, is_left: bool) -> AichHash {
    let base = if size <= PARTSIZE as usize {
        EMBLOCKSIZE as usize
    } else {
        PARTSIZE as usize
    };
    if size <= base {
        return sha1(&data[start..start + size]);
    }
    let blocks = size / base + usize::from(size % base != 0);
    let left_size = ((blocks + usize::from(is_left)) / 2) * base;
    let left = aich_root(data, start, left_size, true);
    let right = aich_root(data, start + left_size, size - left_size, false);
    let mut joined = [0u8; 40];
    joined[..20].copy_from_slice(&left);
    joined[20..].copy_from_slice(&right);
    sha1(&joined)
}

/// 单个 part 的 AICH hash（`HashSinglePart:3206-3212` 传入的 part tree 根）。
pub fn aich_part_hash(data: &[u8], is_left_branch: bool) -> AichHash {
    aich_root(data, 0, data.len(), is_left_branch)
}

/// 全文件 AICH master hash（`CreateHash:1002-1009` 的 `ReCalculateHash` 根）。
pub fn aich_master_hash(data: &[u8]) -> AichHash {
    aich_root(data, 0, data.len(), false)
}

/// part 在文件级 AICH 树中的左右分支标志，对应 `FindPartHash(part)->m_bIsLeftBranch`。
fn aich_is_left_branch(part: u16, part_count: u16) -> bool {
    fn walk(start: u16, count: u16, target: u16, is_left: bool) -> bool {
        if count == 1 {
            return is_left;
        }
        let left_count = (count + u16::from(is_left)) / 2;
        if target < start + left_count {
            walk(start, left_count, target, true)
        } else {
            walk(start + left_count, count - left_count, target, false)
        }
    }
    walk(0, part_count, part, false)
}

/// 由 part MD4 hashset 合成文件 hash：`KnownFile.cpp:464-470`。
///
/// 单 part（非整块）文件直接把 `MD4(data)` 作为文件 hash；其余情况按
/// `CalculateMD4HashByHashSet` 串联全部 part hash。文件长度恰为 PARTSIZE
/// 整数倍时，`CreateHash(file, 0, lasthash)` 还会追加一个空 part 的 MD4
/// （`31d6cfe0...`），上游/aMule 的 "Red" 规则，不能省略。
pub fn ed2k_file_hash_from_part_hashes(hashes: &[Md4Hash]) -> Md4Hash {
    if hashes.len() == 1 {
        return hashes[0];
    }
    let mut joined = Vec::with_capacity(hashes.len() * 16);
    for hash in hashes {
        joined.extend_from_slice(hash);
    }
    md4(&joined)
}

/// 全文件 eD2k hash：按 `CreateHash` 的 part hashset 规则合成。
pub fn ed2k_file_hash(data: &[u8]) -> Md4Hash {
    let part_size = PARTSIZE as usize;
    let whole_parts = data.len() / part_size;
    if whole_parts == 0 {
        return md4(data);
    }
    let mut hashes = Vec::with_capacity(whole_parts + 1);
    for chunk in data.chunks(part_size) {
        hashes.push(md4(chunk));
    }
    if data.len() % part_size == 0 {
        hashes.push(md4(&[]));
    }
    ed2k_file_hash_from_part_hashes(&hashes)
}

#[cfg(test)]
mod tests {
    use super::*;

    // 已知答案向量（外部公布值，不来自本模块自身输出）。
    const MD4_ABC: &str = "a448017aaf21d8525fc10ae87aa6729d";
    const MD4_EMPTY: &str = "31d6cfe0d16ae931b73c59d7e0c089c0";
    const SHA1_ABC: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
    const SHA1_ABD: &str = "cb00753f45a35e8bb5a03d699ac65007272c32ab";

    fn h16(hex: &str) -> Md4Hash {
        let mut out = [0u8; 16];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap();
        }
        out
    }

    fn h20(hex: &str) -> AichHash {
        let mut out = [0u8; 20];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap();
        }
        out
    }

    fn abc_file() -> PartVerification {
        PartVerification::new(3)
            .unwrap()
            .with_md4_file_hash(h16(MD4_ABC))
            .with_aich_file_hash(h20(SHA1_ABC))
    }

    #[test]
    fn hash_primitives_match_known_answers() {
        assert_eq!(md4(b"abc"), h16(MD4_ABC));
        assert_eq!(md4(b""), h16(MD4_EMPTY));
        assert_eq!(sha1(b"abc"), h20(SHA1_ABC));
        assert_eq!(aich_part_hash(b"abc", false), h20(SHA1_ABC));
        assert_eq!(ed2k_file_hash(b"abc"), h16(MD4_ABC));

        // aMule 文档中的 1*PARTSIZE 文件：part hash + 空 part hash → 文件 hash。
        let part = h16("4891ed2e5c9c49f442145a3a5f608299");
        let empty = md4(b"");
        assert_eq!(empty, h16(MD4_EMPTY));
        assert_eq!(
            ed2k_file_hash_from_part_hashes(&[part, empty]),
            h16("a72ca8df7f07154e217c236c89c17619")
        );
    }

    #[test]
    fn all_checks_pass() {
        let mut v = abc_file();
        let verdict = v.verify_part(0, b"abc").unwrap();
        assert_eq!(verdict.kind, VerdictKind::Verified);
        assert!(verdict.accepted() && verdict.md4_ok && verdict.aich_ok);
        let recheck = v.recheck_file(b"abc").unwrap();
        assert!(recheck.file_md4_ok && recheck.file_aich_ok);
        assert!(recheck.ready_to_complete);
        assert!(v.corrupted_parts().is_empty());
        assert_eq!(v.corruption_loss(), 0);
        assert!(v.gaps().is_empty());
        assert!(!v.md4_hashset_needed() && !v.aich_part_hashset_needed());
    }

    #[test]
    fn single_part_md4_mismatch() {
        // 只装 MD4 期望值（且换成另一已知答案）→ 仅 MD4 报错；AICH 未启用。
        let v = PartVerification::new(3)
            .unwrap()
            .with_md4_file_hash(h16(MD4_EMPTY));
        let verdict = v.verify_part(0, b"abc").unwrap();
        assert_eq!(verdict.kind, VerdictKind::Md4Mismatch);
        assert!(!verdict.accepted());
        assert!(verdict.md4_checked && !verdict.md4_ok);
        assert!(!verdict.aich_checked);
        assert!(!verdict.aich_agreed());
    }

    #[test]
    fn single_part_aich_mismatch() {
        // 只装 AICH 期望值（且换成另一已知答案）→ 仅 AICH 报错；MD4 未启用。
        let v = PartVerification::new(3)
            .unwrap()
            .with_aich_file_hash(h20(SHA1_ABD));
        let verdict = v.verify_part(0, b"abc").unwrap();
        assert_eq!(verdict.kind, VerdictKind::AichMismatch);
        assert!(!verdict.accepted());
        assert!(!verdict.md4_checked);
        assert!(verdict.aich_checked && !verdict.aich_ok);
        assert!(!verdict.aich_agreed());
    }

    #[test]
    fn dual_hash_conflict_is_not_accepted() {
        // MD4 OK / AICH bad → disagreement（源码 ~3249 "disagree" 日志）。
        let bad_aich = PartVerification::new(3)
            .unwrap()
            .with_md4_file_hash(h16(MD4_ABC))
            .with_aich_file_hash(h20(SHA1_ABD));
        let v = bad_aich.verify_part(0, b"abc").unwrap();
        assert_eq!(v.kind, VerdictKind::HashConflict);
        assert!(!v.accepted());
        assert!(!v.aich_agreed());

        // 反向：MD4 bad / AICH OK 同样是 disagreement。
        let bad_md4 = PartVerification::new(3)
            .unwrap()
            .with_md4_file_hash(h16(MD4_EMPTY))
            .with_aich_file_hash(h20(SHA1_ABC));
        let v = bad_md4.verify_part(0, b"abc").unwrap();
        assert_eq!(v.kind, VerdictKind::HashConflict);
        assert!(!v.accepted());
        assert!(v.aich_agreed());
    }

    #[test]
    fn corrupted_tag_roundtrip() {
        let mut v = PartVerification::new(PARTSIZE * 4).unwrap();
        v.mark_corrupted(0).unwrap();
        v.mark_corrupted(3).unwrap();
        v.mark_corrupted(1).unwrap();
        assert_eq!(v.corrupted_parts(), &[0, 3, 1]);
        assert_eq!(v.corrupted_parts_csv(), "0,3,1");
        assert_eq!(v.corruption_loss(), PARTSIZE * 3);

        // 手搓字节（不取自本模块输出）：02 01 00 24 00 05 "0,3,1"。
        let hand_built = vec![
            TAGTYPE_STRING,
            0x01,
            0x00,
            FT_CORRUPTEDPARTS,
            0x05,
            0x00,
            b'0',
            b',',
            b'3',
            b',',
            b'1',
        ];
        assert_eq!(v.encode_corrupted_parts_tag().unwrap().unwrap(), hand_built);
        let mut w = PartVerification::new(PARTSIZE * 4).unwrap();
        w.apply_corrupted_parts_tag(&hand_built).unwrap();
        assert_eq!(w.corrupted_parts(), &[0, 3, 1]);

        // 紧凑名字形式（线格式 0x80|0x02, id）也应能读。
        let compact = [0x82, FT_CORRUPTEDPARTS, 0x03, 0x00, b'0', b',', b'3'];
        assert_eq!(decode_corrupted_parts_tag(&compact, 4).unwrap(), vec![0, 3]);

        // FT_CORRUPTED：小文件 uint32 tag，手搓 03 01 00 1b 03 00 00 00。
        let small = PartVerification::new(3).unwrap();
        let loss_tag = vec![TAGTYPE_UINT32, 1, 0, FT_CORRUPTED, 3, 0, 0, 0];
        let mut small = small;
        small.mark_corrupted(0).unwrap();
        assert_eq!(small.encode_corruption_loss_tag().unwrap(), loss_tag);
        assert_eq!(decode_corruption_loss_tag(&loss_tag).unwrap(), 3);
        let mut read_back = PartVerification::new(3).unwrap();
        read_back.apply_corruption_loss_tag(&loss_tag).unwrap();
        assert_eq!(read_back.corruption_loss(), 3);

        // 大文件 uint64 tag 往返。
        let big_tag = encode_corruption_loss_tag_value(PARTSIZE, true).unwrap();
        assert_eq!(big_tag[0], TAGTYPE_UINT64);
        assert_eq!(decode_corruption_loss_tag(&big_tag).unwrap(), PARTSIZE);
        assert_eq!(encode_corruption_loss_tag_value(0, true), None);
        assert!(v.encode_corrupted_parts_tag().unwrap().is_some());
        assert_eq!(
            PartVerification::new(3).unwrap().encode_corrupted_parts_tag().unwrap(),
            None
        );
    }

    #[test]
    fn csv_filters_invalid_out_of_range_and_duplicate_parts() {
        assert_eq!(
            parse_corrupted_parts_csv(b"0,3,3,4,65536,,x,1", 4),
            vec![0, 3, 1]
        );
    }

    #[test]
    fn redownload_decisions() {
        let base = abc_file();
        let ok = base.verify_part(0, b"abc").unwrap();
        assert_eq!(
            base.decide(0, &ok, true).unwrap(),
            RedownloadDecision::None
        );

        let missing = PartVerification::new(3).unwrap().verify_part(0, b"abc").unwrap();
        assert_eq!(missing.kind, VerdictKind::MissingHashes);
        assert_eq!(
            PartVerification::new(3).unwrap().decide(0, &missing, true).unwrap(),
            RedownloadDecision::FetchHashsets
        );

        let md4_bad = PartVerification::new(3)
            .unwrap()
            .with_md4_file_hash(h16(MD4_EMPTY))
            .with_aich_file_hash(h20(SHA1_ABC));
        let md4_bad = md4_bad.verify_part(0, b"abc").unwrap();
        assert_eq!(
            base.decide(0, &md4_bad, true).unwrap(),
            RedownloadDecision::RerequestPart(0)
        );

        let aich_bad = PartVerification::new(3)
            .unwrap()
            .with_md4_file_hash(h16(MD4_ABC))
            .with_aich_file_hash(h20(SHA1_ABD));
        let aich_bad = aich_bad.verify_part(0, b"abc").unwrap();
        assert_eq!(
            base.decide(0, &aich_bad, true).unwrap(),
            RedownloadDecision::AichRecovery(0)
        );
        assert_eq!(
            base.decide(0, &aich_bad, false).unwrap(),
            RedownloadDecision::RerequestPart(0)
        );
    }

    #[test]
    fn truncated_packets_are_errors() {
        assert_eq!(
            decode_corrupted_parts_tag(&[], 4),
            Err(VerifyError::Truncated("tag type"))
        );
        assert_eq!(
            decode_corrupted_parts_tag(&[TAGTYPE_STRING], 4),
            Err(VerifyError::Truncated("tag name length"))
        );
        // 头完整、长度声称 5 字节但只给 3 字节。
        let short = [TAGTYPE_STRING, 1, 0, FT_CORRUPTEDPARTS, 5, 0, b'0', b',', b'3'];
        assert_eq!(
            decode_corrupted_parts_tag(&short, 4),
            Err(VerifyError::Truncated("tag string value"))
        );
        assert_eq!(
            decode_corruption_loss_tag(&[TAGTYPE_UINT64, 1, 0, FT_CORRUPTED, 0, 0]),
            Err(VerifyError::Truncated("uint64 tag"))
        );
        assert_eq!(
            decode_corruption_loss_tag(&[TAGTYPE_UINT32, 1, 0, FT_CORRUPTED, 1, 0, 0]),
            Err(VerifyError::Truncated("uint32 tag"))
        );
        // 错误的 tag ID 与类型也拒绝。
        assert_eq!(
            decode_corrupted_parts_tag(&[TAGTYPE_STRING, 1, 0, 0x01, 0, 0], 4),
            Err(VerifyError::InvalidTagId(0x01))
        );
        assert_eq!(
            decode_corruption_loss_tag(&[TAGTYPE_STRING, 1, 0, FT_CORRUPTED, 0, 0]),
            Err(VerifyError::UnsupportedTagType(TAGTYPE_STRING))
        );
    }

    #[test]
    fn multi_part_recheck_marks_and_recovers() {
        let size = (PARTSIZE * 2) as usize;
        let mut data = vec![0x5au8; size];
        data[PARTSIZE as usize + 7] = 0xa5; // 故意把 part 1 弄坏
        let mut original = data.clone();
        original[PARTSIZE as usize + 7] = 0x5a;

        let p0 = &original[..PARTSIZE as usize];
        let p1 = &original[PARTSIZE as usize..];
        let v = PartVerification::new(PARTSIZE * 2)
            .unwrap()
            .with_md4_part_hashes(vec![md4(p0), md4(p1)])
            .unwrap()
            .with_aich_file_hash(aich_master_hash(&original))
            .with_aich_part_hashes(vec![
                aich_part_hash(p0, true),
                aich_part_hash(p1, false),
            ])
            .unwrap();

        let mut v = v;
        let recheck = v.recheck_file(&data).unwrap();
        assert_eq!(recheck.part_verdicts.len(), 2);
        assert_eq!(recheck.part_verdicts[0].1.kind, VerdictKind::Verified);
        assert_ne!(recheck.part_verdicts[1].1.kind, VerdictKind::Verified);
        assert_eq!(v.corrupted_parts(), &[1]);
        assert_eq!(v.corruption_loss(), PARTSIZE);
        assert_eq!(v.gaps(), &[(PARTSIZE, PARTSIZE * 2)]);
        assert!(!recheck.ready_to_complete);
        assert_eq!(
            v.decide(1, &recheck.part_verdicts[1].1, true).unwrap(),
            RedownloadDecision::AichRecovery(1)
        );

        // ICH 用正确字节复验：FillGap + 移除标记。
        assert!(v.recover_with_ich(1, p1).unwrap());
        assert!(v.corrupted_parts().is_empty());
        assert_eq!(v.corruption_loss(), 0);
        assert!(v.gaps().is_empty());
        let clean = v.recheck_file(&original).unwrap();
        assert!(clean.ready_to_complete);
        assert!(clean.file_md4_ok && clean.file_aich_ok);
        assert_eq!(clean.file_md4, ed2k_file_hash(&original));
    }

    #[test]
    fn bad_lengths_are_rejected() {
        let v = abc_file();
        assert_eq!(
            v.verify_part(0, b"ab"),
            Err(VerifyError::DataTooShort { part: 0, have: 2, need: 3 })
        );
        assert_eq!(
            v.verify_part(0, b"abcd"),
            Err(VerifyError::DataTooLong { part: 0, have: 4, need: 3 })
        );
        assert_eq!(
            v.verify_part(1, b"abc"),
            Err(VerifyError::InvalidPart { part: 1, part_count: 1 })
        );
        assert_eq!(
            PartVerification::new(0).unwrap_err(),
            VerifyError::InvalidFileSize(0)
        );
    }
}
