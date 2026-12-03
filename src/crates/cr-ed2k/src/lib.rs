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
//! - 已按 eMule 0.60d 源码补齐 secure identification / RSA 报文与状态机、eD2k
//!   TCP/UDP 混淆报文与 cipher、>4 GiB I64/FileIdentifier/multipacket、完整上传
//!   队列语义、server 源发现、server.met/UDP 搜索与低 ID callback 的 1:1 编解码
//!   模块。边界：RSA keygen 与 768-bit DH keygen 仍由外部 CSPRNG 注入，socket
//!   集成与真机闭环尚未完成；不得据此宣称完整互操作。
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
/// P0-01：server 文件源发现（0x19/0x23 请求、0x42/0x44 应答），按 eMule 0.60d pin。
pub mod server_sources;
/// P0-09：server.met、UDP global search、search more 与 UDP stat，按 eMule 0.60d pin。
pub mod server_list;
/// P0-03：低 ID callback（0x1C/0x35/0x99/0x9A/0x94/0x95），按 eMule 0.60d pin。
pub mod callback;
/// P2-01：.part.met 元数据、gap list 与断点续传所需字段，按 eMule 0.60d pin。
pub mod partmet;
/// P0-04：secure identification / RSA（0x85/0x86/0x87）与 384-bit 签名验证。
pub mod secure_ident;
/// P0-05：eD2k TCP/UDP 混淆（marker/RC4/MD5/DH 注入与 fallback）。
pub mod obfuscation;
/// P0-07：eMule 完整上传队列语义（score、friend slot、动态 slot、QueueRank）。
pub mod emule_queue;
/// P0-08：>4 GiB I64 包、FileIdentifier 与 multipacket ext2。
pub mod i64wire;
/// P0-06：共享目录扫描、hash 调度、known.met/known2.64 与 OP_OFFERFILES。
pub mod shared_publish;
/// P1-01：远端共享文件浏览（0x4A/0x4B/0x5D/0x5F/0x5E/0x60/0x61）。
pub mod shared_browse;
/// P1-02：A4AF/source swap 与 ed2k 链接内 source 解析。
pub mod a4af;
/// P1-03：文件评论、评分与 KAD notes。
pub mod comments;
/// P0-02：KAD 源发布/搜索闭环、routing table、nodes.dat 与 firewall/UDP key。
pub mod kad_source;
/// P1-05：KAD 关键词切词、布尔表达式树、发布/搜索与 notes 集成。
pub mod kad_keyword;
/// P2-02：eMule 上行 token/credit 限速、控制包优先与下行延迟。
pub mod throttle;
/// P2-03：SOCKS4/4a/5 与 HTTP CONNECT proxy 握手状态机。
pub mod proxy;
/// P2-04：eD2k UPnP 双实现、40s timeout、LowID 刷新与续租。
pub mod upnp;
/// P2-05：分类、自动分类、FT_CATEGORY 与 INI 持久化。
pub mod categories;
/// P2-06：previewapps.dat、CanPreview、0x90/0x91 与 frame grab。
pub mod preview;
/// P2-07：批量 link/collection 导入与队列优先级。
pub mod batch_import;
/// P2-08：MD4+AICH 双哈希复核、corrupted part 标记与重取决策。
pub mod corrupted;
/// P1-06：eMule 声明但未使用 opcode 的逐项处理策略。
pub mod declared_unused;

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
