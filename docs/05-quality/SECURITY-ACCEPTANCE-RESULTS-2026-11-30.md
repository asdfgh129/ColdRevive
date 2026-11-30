---
doc_id: DOC-42
title: G4 安全验收结果（2026-11-30，判据 v2，3 轮已采）
category: 质量
version: 1.0
status: 有效（已采样；S-6 未闭合；不得据此宣布 G4 第一句通过）
owner: 架构组 / 项目所有者
updated: 2026-11-30
---

# G4 安全验收结果（2026-11-30）

> 判据见 [DOC-41](SECURITY-ACCEPTANCE-2026-11-30.md)（`tests/fixtures/security-acceptance.toml`
> v2，sha256 `a1ad7c18…80065`）。本文只做**结果回填**，不新增判据、不改阈值。
>
> **一句话结论：S-1/S-2/S-3/S-4/S-5/S-7/S-8 三条判据项 3/3 轮成立；S-6 只强制了五层中的
> 三层，按判据「五层各跑一次」不成立。因此 G4 第一句「安全测试全通过」仍不可宣布，
> 只差在补 `max_peers` 与 `max_upload_bytes_per_sec` 两层。**

## 1. 运行身份与证据

| 项 | 值 |
| :--- | :--- |
| 判据 | `g4-security-acceptance-v2`，sha256 `a1ad7c189586836ffb4c9c2d32cc74585076540253bc1c6933cdfdbb35880065` |
| harness | `tests/e2e/g4/security_accept.py`，sha256 `0dc0e3e6…4fd784f` |
| 二进制 | `coldrevived`（debug），sha256 `2e1dd800…23f2`，三轮一致 |
| 平台 | Windows 11 10.0.26200，Python 3.13.14；全部端口 127.0.0.1 |
| 轮次 | 3 轮 × S-1～S-8，任一轮失败即不成立 |
| 证据 | [`tests/ARCHIVE/evidence/g4-security-20261130T081919Z/`](../../tests/ARCHIVE/evidence/g4-security-20261130T081919Z/RUN-STATEMENT.md)（MANIFEST 逐文件 sha256） |

## 2. 判定表

| ID | 威胁 | 观测项（3 轮一致） | 判定 |
| :--- | :--- | :--- | :--- |
| S-1 | 伪造种子 / 哈希不符 | 9/9；`HASH_MISMATCH` + 拉黑 + 后续唤醒 `sent=false`；服务端 `REJECT_BLACKLISTED` 且状态机不推进 | **pass** |
| S-2 | 投毒后无代价 | 8/8；`minimal_model_v1`、分 100→60、`enforcement=false`、落盘可读回 | **pass** |
| S-3 | 索引污染（配额） | 11/11；未授权 `announce-on` 被拒、kill 立即生效、审计守恒、0 公网包 | **pass**（窗口/日上限为组件级） |
| S-4 | 唤醒重放 | 5/5；原样重放 / 换 hash 重算 challenge / 时间窗外 / 版本 2 全拒 | **pass** |
| S-5 | 唤醒洪泛 | 5/5；12 000 帧 / 60 s / 11 源，12/12 合法唤醒 OK，峰值 RSS 20.12 MiB | **pass** |
| S-6 | 内存 / 带宽越限 | 4/4 已测项；只强制 hot_seeds / rss / cpu 三层 + 幂等 | **不成立（partial）** |
| S-7 | 控制面暴露 / TLS 降级 | 6/6；三路径共用限流 429+`retry_after_ms`、非回环缺 secret 退出码 2 | **pass** |
| S-8 | 隐私 / 存在性泄露 | 7/7；`REJECT_NOT_FOUND` 字段恰 4 个、发布集合逐元素相等、日志 200 行无路径与文件名 | **pass** |

## 3. S-6 为什么不算过

判据原文要求「五个 limit 各跑一次」。本轮真实触发的只有三层：

| 层 | 结果 | 说明 |
| :--- | :--- | :--- |
| `max_hot_seeds` | 触发，`limit_name=max_hot_seeds`，`current=1` | 两个样本，第二个被拒；已 HOT 重复唤醒仍 `OK` |
| `max_rss_mb` | 触发，`limit_name=max_rss_mb` | 限 1 MiB，真实 RSS 约 20 MiB |
| `max_seeding_cpu_millipct` | 触发，`limit_name=max_seeding_cpu_millipct` | 需先制造真实负载（`current` 7.9k–15.6k 千分百分点） |
| `max_peers` | **未强制** | 回环手工 BT 握手未被引擎记为对端（`reply 0 B`，`peers` 恒 0） |
| `max_upload_bytes_per_sec` | **未强制** | 8 KiB 样本造不出稳定上传速率 |

补齐方式明确：在 221/222 双机（或真实下载会话）上让 A 侧出现真实对端与上传流量后，
重跑 `--case s6`。**在此之前不得把 S-6 写成 pass，也不得用「其余四层都过」代替。**

## 4. 判据 v1 → v2 的三处修订（采样前完成）

v1 写入时（同日 16:10）有三处与设计事实不符，在**采第一个样本之前**修正，阈值一律未动：

1. **S-1 obs2**：原文「服务端状态跃迁数不增加」对 `HASH_MISMATCH` 场景是错的——错在请求方
   （期望的 infohash 不同），持有者收到的是合法请求，按协议必须激活。改为「被拉黑拒绝的帧
   不得推进状态机」，并新增 `blacklist-clear` 后恢复服务的对照。
2. **S-3 obs5**：明确「审计条数 = 放行 + 拒绝」只统计 announce 决策；`kill` / `revive` /
   `revive_denied` 是 `action` 条目，单列且受 `AUDIT_CAP=16` 约束。
3. **S-5**：明确「11 个源」= 11 个独立源地址（回环 /8 内 1 真 + 10 伪造），不是同 IP 换端口。

三处都只改**表述的可判定性**，不改规模、时长、RSS 上限与重复次数。v1 原文留在 git 历史里。

## 5. 这一轮顺带补的实现（M4/W4.2）

| 变更 | 文件 | 说明 |
| :--- | :--- | :--- |
| 黑名单执行 | `coldrevived`（`handle_udp_frame`） | 按来源 IP 在 `validate_req` **之前**裁决，返回 `REJECT_BLACKLISTED`；`/health.security` 与 `/cli security` 可读 |
| 新拒绝码 | `cr-wake` + `PROTO` 2.7 | `REJECT_BLACKLISTED` 进 §3.4；报文形状不变，`PROTOCOL_VERSION` 仍为 1 |
| 信誉最小模型 | `cr-reputation` | 评分（hash_mismatch 40 / source_conflict 25 / verified_transfer −5）、7 天半衰期、逐行 TSV 持久化、`/health.reputation` 暴露；**不参与准入** |
| 请求方校验 | `coldrevived::wake` | ACK 的 magnet infohash 与请求不一致时拉黑 + 扣分，且不记 `last_ack` |
| 日志脱敏 | `coldrevived::logredact` | 路径 → `<path>` / `<dir>`，文件名 → `<file:xxxxxxxx>`（sha256 前 8 位） |
| 发布集合可核对 | `/cli inspect keys` | 新增只读子命令，S-8 用它做**逐元素**集合比较 |

## 6. 口径红线（本文遵守）

- 门禁机器字段零改动：`g2_claim`、`s6_status`、`evidence_valid_for_pass`、`auto_pass`、
  `runtime_verified`、`counts_toward_nfr02` 全部原样；
- 不写「安全测试全通过 / G4 已通过」；S-6 明确记为不成立；
- 不写「抗污染能力已验证」「信誉机制有效」——S-3 只证明配额与闸门，S-2 的评分不参与准入；
- 组件级（S-3 窗口/日上限、S-7 表满）已标层级，未与 e2e 混写；
- 回环洪泛不外推公网 DDoS，不报成功率类结论（ADR-012）。

## 相关文档

- 判据：[DOC-41](SECURITY-ACCEPTANCE-2026-11-30.md)
- 证据：[RUN-STATEMENT](../../tests/ARCHIVE/evidence/g4-security-20261130T081919Z/RUN-STATEMENT.md)
- 门禁原文：[TEST §5 / §6](TEST.md)
- M4 范围：[DOC-38 §3](../06-plan/M4-SCOPE-2026-11-28.md)
- 风险：[RISK R-02 / R-11 / R-14](RISK.md)
