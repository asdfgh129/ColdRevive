//! eMule 0.60d 兼容的最小 credit 账本（按 userhash，不做 secure identification）。
//!
//! 字节/公式依据 `srchybrid/ClientCredits.cpp @ eMule_v0.60d-community / 033762b`：
//! - `AddUploaded/AddDownloaded`：按 userhash 累计上传/下载字节。
//! - `GetScoreRatio`：下载 <1 MiB 返回 1.0；否则取
//!   `downloaded*2/uploaded`、`sqrt(downloaded/1MiB+2)`、
//!   `(downloaded-1MiB)/8598323*2.34+1` 三者最小，并夹到 [1, 10]。
//! - `UploadClient.cpp::GetScore`：等待分 = 等待秒数 × ratio × 文件优先级/10。
//!   这里文件优先级一律按 normal（1.0）处理，不伪造未知优先级。
//!
//! **边界**：不实现 OP_PUBLICKEY / RSA 签名 / `IS_IDENTIFIED`。所有记录都是
//! `NotAvailable`（未验证身份），只能用于本地队列排序，不能声称 eMule 已认可积分。
//! 真正的 secure identification 需要 CryptoAPI/RSA 与真实私钥，当前 crate 仍 std-only。

use crate::wire::Hash16;
use std::collections::HashMap;

pub const CREDIT_THRESHOLD: u64 = 1_048_576;
pub const CREDIT_RAMP_END: u64 = 9_646_899;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentState {
    /// 未收到 secure identification；eMule 仍会按 userhash 记流量，但不算已验证。
    NotAvailable,
    Needed,
    Identified,
    Failed,
    BadGuy,
}

impl Default for IdentState {
    fn default() -> Self { IdentState::NotAvailable }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreditEntry {
    pub user_hash: Hash16,
    /// 我们上传到该 peer 的字节数。
    pub uploaded: u64,
    /// 我们从该 peer 下载的字节数。
    pub downloaded: u64,
    pub ident: IdentState,
}

impl CreditEntry {
    pub fn new(user_hash: Hash16) -> Self {
        CreditEntry { user_hash, uploaded: 0, downloaded: 0, ident: IdentState::NotAvailable }
    }

    /// 0.60d `CClientCredits::GetScoreRatio`。
    pub fn score_ratio(&self) -> f32 {
        if matches!(self.ident, IdentState::Failed | IdentState::BadGuy | IdentState::Needed) {
            return 1.0;
        }
        if self.downloaded < CREDIT_THRESHOLD {
            return 1.0;
        }
        let d = self.downloaded as f32;
        let result = if self.uploaded > 0 {
            d * 2.0 / self.uploaded as f32
        } else {
            10.0
        };
        let result2 = (d / CREDIT_THRESHOLD as f32 + 2.0).sqrt();
        let result3 = if self.downloaded < CREDIT_RAMP_END {
            (self.downloaded - CREDIT_THRESHOLD) as f32 / 8_598_323.0 * 2.34 + 1.0
        } else {
            10.0
        };
        result.min(result2).min(result3).max(1.0).min(10.0)
    }

    /// 等待分（文件优先级按 normal 处理，不含好友槽等特殊规则）。
    pub fn wait_score(&self, waited_secs: f32) -> f32 {
        waited_secs.max(0.0) * self.score_ratio()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreditLedger {
    entries: HashMap<Hash16, CreditEntry>,
}

impl CreditLedger {
    pub fn new() -> Self { Self::default() }

    pub fn ensure(&mut self, user_hash: Hash16) -> &mut CreditEntry {
        self.entries.entry(user_hash).or_insert_with(|| CreditEntry::new(user_hash))
    }

    pub fn add_uploaded(&mut self, user_hash: Hash16, bytes: u64) {
        if bytes == 0 { return; }
        let entry = self.ensure(user_hash);
        entry.uploaded = entry.uploaded.saturating_add(bytes);
    }

    pub fn add_downloaded(&mut self, user_hash: Hash16, bytes: u64) {
        if bytes == 0 { return; }
        let entry = self.ensure(user_hash);
        entry.downloaded = entry.downloaded.saturating_add(bytes);
    }

    pub fn set_ident(&mut self, user_hash: Hash16, ident: IdentState) {
        self.ensure(user_hash).ident = ident;
    }

    pub fn get(&self, user_hash: &Hash16) -> Option<&CreditEntry> {
        self.entries.get(user_hash)
    }

    pub fn score_ratio(&self, user_hash: &Hash16) -> f32 {
        self.entries.get(user_hash).map(CreditEntry::score_ratio).unwrap_or(1.0)
    }

    pub fn wait_score(&self, user_hash: &Hash16, waited_secs: f32) -> f32 {
        self.entries.get(user_hash)
            .map(|e| e.wait_score(waited_secs))
            .unwrap_or_else(|| waited_secs.max(0.0))
    }

    pub fn entries(&self) -> impl Iterator<Item = &CreditEntry> {
        self.entries.values()
    }

    pub fn len(&self) -> usize { self.entries.len() }

    /// 稳定文本快照（TSV）：`userhash_hex \t uploaded \t downloaded \t ident`。
    pub fn to_lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.entries.values().map(|e| {
            format!("{}\t{}\t{}\t{:?}",
                cr_hash::hex(&e.user_hash), e.uploaded, e.downloaded, e.ident)
        }).collect();
        out.sort();
        out
    }

    pub fn from_lines(lines: &str) -> Result<Self, String> {
        let mut ledger = CreditLedger::new();
        for (i, line) in lines.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') { continue; }
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() != 4 {
                return Err(format!("credit line {} has {} fields", i + 1, parts.len()));
            }
            let hash = cr_hash::unhex16(parts[0])
                .ok_or_else(|| format!("credit line {} bad hash", i + 1))?;
            let uploaded = parts[1].parse::<u64>().map_err(|_| format!("credit line {} bad uploaded", i + 1))?;
            let downloaded = parts[2].parse::<u64>().map_err(|_| format!("credit line {} bad downloaded", i + 1))?;
            let ident = match parts[3] {
                "NotAvailable" => IdentState::NotAvailable,
                "Needed" => IdentState::Needed,
                "Identified" => IdentState::Identified,
                "Failed" => IdentState::Failed,
                "BadGuy" => IdentState::BadGuy,
                other => return Err(format!("credit line {} bad ident {other}", i + 1)),
            };
            ledger.entries.insert(hash, CreditEntry { user_hash: hash, uploaded, downloaded, ident });
        }
        Ok(ledger)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_matches_emule_thresholds() {
        let mut e = CreditEntry::new([1u8; 16]);
        assert_eq!(e.score_ratio(), 1.0); // < 1 MiB
        // 恰好 1 MiB 时 eMule 的线性档 result3 = 1，因此仍是 1.0。
        e.downloaded = CREDIT_THRESHOLD;
        e.uploaded = 0;
        assert_eq!(e.score_ratio(), 1.0);
        e.downloaded = 2 * CREDIT_THRESHOLD;
        let expected = (e.downloaded as f32 / CREDIT_THRESHOLD as f32 + 2.0).sqrt()
            .min(CREDIT_THRESHOLD as f32 / 8_598_323.0 * 2.34 + 1.0);
        assert!((e.score_ratio() - expected).abs() < 1e-6);
        e.downloaded = CREDIT_RAMP_END;
        e.uploaded = 1;
        // 这里 result3=10、result2=sqrt(10.2)，取更小者。
        assert!((e.score_ratio() - (e.downloaded as f32 / CREDIT_THRESHOLD as f32 + 2.0).sqrt()).abs() < 1e-6);
    }

    #[test]
    fn ident_states_disable_untrusted_credit() {
        let mut e = CreditEntry::new([2u8; 16]);
        e.downloaded = 100 * CREDIT_THRESHOLD;
        e.uploaded = 1;
        assert!(e.score_ratio() > 1.0);
        for state in [IdentState::Needed, IdentState::Failed, IdentState::BadGuy] {
            e.ident = state;
            assert_eq!(e.score_ratio(), 1.0);
        }
    }

    #[test]
    fn ledger_persists_stably() {
        let mut ledger = CreditLedger::new();
        ledger.add_uploaded([9u8; 16], 123);
        ledger.add_downloaded([9u8; 16], 456);
        let lines = ledger.to_lines();
        let restored = CreditLedger::from_lines(&lines.join("\n")).unwrap();
        assert_eq!(restored, ledger);
    }
}
