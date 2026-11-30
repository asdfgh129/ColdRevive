//! cr-reputation — W4.2 限流 / 黑名单 / 信誉（M4 最小模型 v1）。
//!
//! 与 M1 骨架的区别：这里**真的算分**。骨架阶段 `score()` 恒 `None`，因为「没有模型
//! 却返回一个像分的数字」是假实现；本版给出可解释、可复算、可持久化的评分规则，
//! 因此 `status` 变为 `minimal_model_v1`。
//!
//! 规则（写入即判据，采样后不得改，要改就新版本 + 新 sha）：
//!
//! ```text
//! weight(hash_mismatch)    = +40   （对端用错误 infohash 应答：最强负证据）
//! weight(source_conflict)  = +25   （同一内容声称不同来源）
//! weight(verified_transfer)= -5    （真实落地字节的弱正证据，封顶抵扣）
//! decay(t)                 = 0.5 ^ ((now - t) / 7 天)
//! score                    = clamp(100 - Σ weight × decay, 0, 100)
//! ```
//!
//! 几个刻意的选择：
//! - **只在读分数时衰减**，不后台改数据：同一份事件在任意时刻可复算，归档里能对上；
//! - 未知对端返回 `DEFAULT_SCORE`（中性先验），不返回 `None`——`None` 只能表示
//!   「模型不存在」，不能再用来表示「没见过这个对端」；
//! - **不参与准入**：`ENFORCEMENT` 恒 `false`。S-2 只要求「可读分且投毒后下降」，
//!   把分数接进拒绝链是另一条产品决策，不能顺手做掉。
//! - 持久化用逐行 TSV（`peer \t kind \t ts`）。没有 serde 依赖，写入失败也不影响
//!   内存里的分数；读回时坏行跳过并保留 `load_errors` 计数，不静默清零。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const MILESTONE: &str = "M4/W4.2";
pub const DEFAULT_WAKE_RATE_PER_MIN: usize = 5;

/// 信誉模型状态。`minimal_model_v1` = 有评分规则、有衰减、有持久化，**不参与准入**。
pub const REPUTATION_STATUS: &str = "minimal_model_v1";
/// 分数是否参与唤醒准入。S-2 不要求，故恒 false；改动需新 ADR + 新判据。
pub const ENFORCEMENT: bool = false;
pub const DEFAULT_SCORE: f64 = 100.0;
/// 负证据的半衰期：7 天。
pub const DECAY_HALFLIFE_SEC: i64 = 7 * 24 * 3600;
/// 每个对端最多保留的事件数（超了丢最旧的），防止本地表被灌大。
pub const MAX_EVENTS_PER_PEER: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceKind {
    HashMismatch,
    SourceConflict,
    VerifiedTransfer,
}

impl EvidenceKind {
    pub fn label(self) -> &'static str {
        match self {
            EvidenceKind::HashMismatch => "hash_mismatch",
            EvidenceKind::SourceConflict => "source_conflict",
            EvidenceKind::VerifiedTransfer => "verified_transfer",
        }
    }

    pub fn from_label(s: &str) -> Option<Self> {
        match s {
            "hash_mismatch" => Some(EvidenceKind::HashMismatch),
            "source_conflict" => Some(EvidenceKind::SourceConflict),
            "verified_transfer" => Some(EvidenceKind::VerifiedTransfer),
            _ => None,
        }
    }

    /// 正数=扣分，负数=加分。数值本身是判据的一部分，改数值等于改判据。
    pub fn weight(self) -> f64 {
        match self {
            EvidenceKind::HashMismatch => 40.0,
            EvidenceKind::SourceConflict => 25.0,
            EvidenceKind::VerifiedTransfer => -5.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub kind: EvidenceKind,
    pub at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct PeerRecord {
    pub events: Vec<Event>,
}

impl PeerRecord {
    /// 真实分数：Σ 权重 × 衰减，截断到 [0, 100]。
    pub fn score_at(&self, now: i64) -> f64 {
        let mut penalty = 0.0;
        for e in &self.events {
            let age = (now - e.at).max(0) as f64;
            let w = 0.5_f64.powf(age / DECAY_HALFLIFE_SEC as f64);
            penalty += e.kind.weight() * w;
        }
        (DEFAULT_SCORE - penalty).clamp(0.0, DEFAULT_SCORE)
    }

    pub fn observe_at(&mut self, kind: EvidenceKind, at: i64) {
        self.events.push(Event { kind, at });
        if self.events.len() > MAX_EVENTS_PER_PEER {
            self.events.remove(0);
        }
    }

    pub fn last_event_at(&self) -> Option<i64> {
        self.events.last().map(|e| e.at)
    }
}

/// 逐对端记账 + 可复算评分。
#[derive(Debug, Default)]
pub struct ReputationLedger {
    peers: BTreeMap<String, PeerRecord>,
    /// 持久化文件（`None` = 只在内存里，测试与只读进程用）。
    path: Option<PathBuf>,
    /// 上次 load 时跳过的坏行数：非 0 必须报出来，不能当「文件是空的」。
    pub load_errors: u64,
    /// 上次 save 失败原因（成功则 None）。`/health` 会把它显式暴露。
    pub save_error: Option<String>,
}

impl ReputationLedger {
    pub fn new() -> Self {
        Self { peers: BTreeMap::new(), path: None, load_errors: 0, save_error: None }
    }

    /// 绑定落盘路径并尝试读回。文件不存在 = 全新账本（不是错误）。
    pub fn with_store(path: &Path) -> Self {
        let mut this = Self { path: Some(path.to_path_buf()), ..Self::new() };
        this.load();
        this
    }

    pub fn path(&self) -> Option<&Path> { self.path.as_deref() }

    pub fn observe(&mut self, peer: &str, kind: EvidenceKind, now: i64) {
        self.peers.entry(peer.to_string()).or_default().observe_at(kind, now);
        self.save();
    }

    /// 未知对端返回中性先验分，**不返回 None**——None 只表示模型不存在。
    pub fn score(&self, peer: &str, now: i64) -> Option<f64> {
        Some(self.peers.get(peer).map(|p| p.score_at(now)).unwrap_or(DEFAULT_SCORE))
    }

    pub fn count(&self, peer: &str, kind: EvidenceKind) -> u64 {
        self.peers.get(peer).map(|p| p.events.iter().filter(|e| e.kind == kind).count() as u64)
            .unwrap_or(0)
    }

    /// 全账本事件总数（与「几个对端」分开报，一个对端可贡献多条）。
    pub fn total(&self) -> u64 {
        self.peers.values().map(|p| p.events.len() as u64).sum()
    }

    pub fn peers(&self) -> usize { self.peers.len() }

    pub fn status(&self) -> &'static str { REPUTATION_STATUS }
    /// 模型存在。注意这与「参与准入」是两件事，见 `ENFORCEMENT`。
    pub fn enabled(&self) -> bool { true }

    /// 按分数升序（最低分在前）快照，供 `/health` 与 `/cli security` 读取。
    pub fn snapshot(&self, now: i64, limit: usize) -> Vec<(String, f64, u64)> {
        let mut all: Vec<(String, f64, u64)> = self.peers.iter()
            .map(|(p, r)| (p.clone(), r.score_at(now), r.events.len() as u64))
            .collect();
        all.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        all.truncate(limit);
        all
    }

    /// 逐行 `<peer>\t<kind>\t<ts>`。写临时文件再 rename：半截文件会把上一份真数据顶掉。
    pub fn save(&mut self) {
        let Some(path) = self.path.clone() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut body = String::from("# coldrevive-reputation-v1\n");
        for (peer, rec) in &self.peers {
            for e in &rec.events {
                body.push_str(&format!("{}\t{}\t{}\n", peer, e.kind.label(), e.at));
            }
        }
        let tmp = path.with_extension("tmp");
        let res = std::fs::write(&tmp, body).and_then(|_| std::fs::rename(&tmp, &path));
        match res {
            Ok(()) => self.save_error = None,
            Err(e) => self.save_error = Some(e.to_string()),
        }
    }

    pub fn load(&mut self) {
        let Some(path) = self.path.clone() else { return };
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        self.peers.clear();
        self.load_errors = 0;
        for line in text.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let mut it = line.split('\t');
            let (Some(peer), Some(kind), Some(ts)) = (it.next(), it.next(), it.next()) else {
                self.load_errors += 1;
                continue;
            };
            let (Some(kind), Ok(ts)) = (EvidenceKind::from_label(kind), ts.parse::<i64>()) else {
                self.load_errors += 1;
                continue;
            };
            self.peers.entry(peer.to_string()).or_default()
                .observe_at(kind, ts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("cr-rep-{}-{}.tsv", name, std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn milestone_and_status_are_explicit() {
        assert_eq!(MILESTONE, "M4/W4.2");
        let led = ReputationLedger::new();
        assert_eq!(led.status(), "minimal_model_v1");
        assert!(led.enabled());
        assert!(!ENFORCEMENT, "评分不参与准入，这是刻意的");
    }

    #[test]
    fn unknown_peer_is_neutral_not_none() {
        let led = ReputationLedger::new();
        assert_eq!(led.score("10.0.0.9", 1_000_000), Some(DEFAULT_SCORE));
    }

    #[test]
    fn hash_mismatch_drops_score_and_is_recomputable() {
        let mut led = ReputationLedger::new();
        let now = 1_800_000_000;
        assert_eq!(led.score("10.0.0.7", now), Some(100.0));
        led.observe("10.0.0.7", EvidenceKind::HashMismatch, now);
        assert_eq!(led.score("10.0.0.7", now), Some(60.0));
        // 同一条事件在 now 与 now+半衰期 两处必须分别复算，不能缓存「最后一次结果」
        let half = led.score("10.0.0.7", now + DECAY_HALFLIFE_SEC).unwrap();
        assert!((half - 80.0).abs() < 1e-6, "半衰期后扣分应减半，实际 {half}");
        assert_eq!(led.count("10.0.0.7", EvidenceKind::HashMismatch), 1);
        assert_eq!(led.total(), 1);
    }

    #[test]
    fn score_is_clamped_and_credit_is_capped_by_clamp() {
        let mut led = ReputationLedger::new();
        let now = 1_800_000_000;
        for _ in 0..5 {
            led.observe("10.0.0.8", EvidenceKind::HashMismatch, now);
        }
        assert_eq!(led.score("10.0.0.8", now), Some(0.0), "多条负证据不得把分数压成负数");
        for _ in 0..10 {
            led.observe("10.0.0.9", EvidenceKind::VerifiedTransfer, now);
        }
        assert_eq!(led.score("10.0.0.9", now), Some(100.0), "正证据不得把分数抬过 100");
    }

    #[test]
    fn event_list_is_bounded() {
        let mut rec = PeerRecord::default();
        let now = 1_800_000_000;
        for i in 0..(MAX_EVENTS_PER_PEER + 10) {
            rec.observe_at(EvidenceKind::SourceConflict, now + i as i64);
        }
        assert_eq!(rec.events.len(), MAX_EVENTS_PER_PEER);
        assert_eq!(rec.last_event_at(), Some(now + (MAX_EVENTS_PER_PEER as i64 + 9)));
    }

    #[test]
    fn persistence_roundtrip_keeps_scores() {
        let path = tmp("roundtrip");
        let mut led = ReputationLedger::with_store(&path);
        let now = 1_800_000_000;
        led.observe("10.0.0.7", EvidenceKind::HashMismatch, now);
        // 正证据只在已有扣分时可见：满分再加分仍被 clamp 在 100。
        led.observe("10.0.0.7", EvidenceKind::VerifiedTransfer, now);
        led.observe("10.0.0.11", EvidenceKind::VerifiedTransfer, now);
        assert!(led.save_error.is_none(), "{:?}", led.save_error);

        let back = ReputationLedger::with_store(&path);
        assert_eq!(back.load_errors, 0);
        assert_eq!(back.peers(), 2);
        assert_eq!(back.score("10.0.0.7", now), Some(65.0));
        assert_eq!(back.score("10.0.0.11", now), Some(100.0));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bad_lines_are_counted_not_silently_dropped() {
        let path = tmp("badlines");
        std::fs::write(&path, "# hdr\n10.0.0.1\thash_mismatch\t1800000000\nnot-a-line\n").unwrap();
        let led = ReputationLedger::with_store(&path);
        assert_eq!(led.load_errors, 1);
        assert_eq!(led.peers(), 1);
        let _ = std::fs::remove_file(&path);
    }
}
