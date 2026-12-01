//! cr-ed2k — ADR-011 L2 最小 eD2k 传输栈（下载/上传共用一份，std-only）。
//!
//! 生产化口径（2026-11-20）：把 S2 `kad-mini` / `ed2k-mini` 中**已审计**的
//! 编解码与状态机通过 `#[path]` 直接纳入本 crate，避免复制出第二份会漂移的实现。
//! 三份来源都是零依赖、含已知答案测试（S2 全量 31/31），源码路径固定在本仓库内，
//! 构建时展开编译，属生产 crate 的一部分而非「跑 spike 脚本」。
//!
//! **边界（照写，不许放宽）**：
//! - 已按 eMule 0.60d 源码实现 AICH 恢复（0x9B/0x9C）、SX2 v4 客户端源交换、
//!   本地 credit 计分/队列排序、LoginServer TCP 登录（0x01/0x40）与关键词搜索
//!   （0x16/0x33）；实现依据是 209 上同版本 eMule 的源码基线，不是猜包。
//! - 仍不做 TCP 混淆、secure identification / RSA 身份、>4 GiB I64 包、NAT 穿透。
//!   server 搜索结果里的 client id/port 只是服务器声称的候选源，不是已验证可下载源。
//! - KAD 源字典（0x44/0x34）已按 PROTO §2.2.1 的已 pin 字节格式接到
//!   `coldrevive-ed2k publish-source/search-source`；它不是客户端间 source exchange。
//! - `download --link` 支持裸 `ed2k://` 目标：fileID 来自链接，最终字节必须再过
//!   `ed2k_hash`；0x51/0x52 hashset 与已收字节算出的逐块 hash 对账。
//! - `fileID` 必须是真实内容导出的 `ed2k_hash`（MD4 over 9.28 MB 分块），不可伪造。
//! - **口径更新（v2.4.112/124，取代旧「daemon 未接线」表述）**：daemon 路径已由
//!   `coldrevived/src/ed2k_tasks.rs` 接上本 crate，公网 daemon A/B 与真实 aMule
//!   双向取片已有证据（`tests/e2e/w25-daemon/reports/public-daemon-ab-*.json`）。
//!   FR-25 双轨发布（v2.4.157）：A 轨 MD4 关键词 key 已由 `cr_kad::dual_track_frame_keys`
//!   并入 daemon 发出的 `KAD_PUBLISH` 帧，B 轨冻结口径不变；但 ACK 仍不是公网可检索证据，
//!   按运营速率的双轨发布量翻倍须按 R-02 在 M4 前复审（见 `docs/06-plan/M3-REMAINING-BLOCKERS-2026-11-27.md`）。

// 单一事实来源：复用 S2 审计过的 SHA-1 / MD4 / KAD tag 编解码与 eD2k TCP 状态机。
#[path = "../../../../tests/spikes/s2/kad-mini/src/sha1.rs"]
pub mod sha1;
#[path = "../../../../tests/spikes/s2/kad-mini/src/wire.rs"]
pub mod kad;
#[path = "../../../../tests/spikes/s2/ed2k-mini/src/wire.rs"]
pub mod wire;
// The stack is vendored into this crate (not `#[path]`-included from the S2
// spike) because FR-25 pacing work must live entirely under cr-ed2k/**. The
// vendored copy keeps the audited chunking/frame parsing byte-for-byte; only
// the upload pacing path is extended. `wire`/`kad`/`sha1` remain the single
// audited source of truth and are still path-included.
pub mod stack;
/// FR-25：接收 stock aMule 的 `OP_COMPRESSEDPART(0x40)` 所需的 std-only zlib 解压。
pub mod inflate;
/// Honest codecs for the eD2k features whose wire format is either pinned in
/// `docs/04-protocol/PROTO.md` (source exchange) or explicitly not verified in
/// this repo (server login / credit / AICH). The latter return `Unsupported`
/// rather than emitting plausible-looking bytes.
pub mod codecs;
/// eMule 0.60d AICH 哈希树与 0x9B/0x9C 恢复数据（按源码 pin，非猜测）。
pub mod aich;
/// 客户端间 source exchange（SX2 v1-v4），按 eMule 0.60d pin。
pub mod source_exchange;
/// 最小 credit 账本与 eMule 0.60d 评分公式（不含 secure identification）。
pub mod credit;
/// eD2k LoginServer 登录（0x01/0x40）与关键词搜索（0x16/0x33），按 eMule 0.60d pin。
pub mod server;

pub use stack::{Link, ServeConfig, SharedFile, UploadQueue};
pub use wire::{Hash16, Hello};

/// 里程碑标记保留但不再是「骨架」——生产 crate 已完成栈的纳入。
pub const MILESTONE: &str = "M2/FR-25 (L2 stack promoted from S2 spike)";
pub const ADR: &str = "ADR-011";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promoted_stack_exposes_both_directions() {
        // `download()` 与 `serve()` 共用一份栈（ADR-011 L2 硬要求）。
        let src = SharedFile::new("x.bin", b"hello".to_vec());
        assert_eq!(src.hash(), kad::md4(b"hello"));
        assert!(src.blocks().len() >= 1);
        let q = UploadQueue::new(1);
        assert_eq!(q.max_slots, 1);
    }

    #[test]
    fn ed2k_hash_matches_known_answer() {
        assert_eq!(sha1::hex(&kad::ed2k_hash(b"abc")), sha1::hex(&kad::md4(b"abc")));
    }
}
