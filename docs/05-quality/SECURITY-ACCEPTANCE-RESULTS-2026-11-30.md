---
doc_id: DOC-42
title: G4 安全验收结果（2026-11-30，判据 v2，3 轮已采）
category: 质量
version: 1.1
status: 有效（判据 v2 已采样；S-6 五层经双机补采齐全；G4 整体三句仍不可宣布通过）
owner: 架构组 / 项目所有者
updated: 2026-11-30
---

# G4 安全验收结果（2026-11-30）

> 判据见 [DOC-41](SECURITY-ACCEPTANCE-2026-11-30.md)（`tests/fixtures/security-acceptance.toml`
> v2，sha256 `a1ad7c18…80065`）。本文只做**结果回填**，不新增判据、不改阈值。
>
> **一句话结论：S-1～S-8 八条判据项均按判据 v2（同一 sha）成立。S-6 早先只强制三层，
> 2026-11-30 晚在 221/222 双机补采 `max_peers` 与 `max_upload_bytes_per_sec` 各 3 轮，
> 五层现已齐全；G4 第一句的**测试证据已齐**。公测 KPI 口径已签（DOC-43 v1.0），
> 法务分句按所有者 2026-11-30 22:01 决定以其书面陈述结案（非第三方意见）；
> 但 KPI 采样未完成，**G4 整体仍不可宣布通过**。**

## 1. 运行身份与证据

| 项 | 值 |
| :--- | :--- |
| 判据 | `g4-security-acceptance-v2`，sha256 `a1ad7c189586836ffb4c9c2d32cc74585076540253bc1c6933cdfdbb35880065` |
| harness | `tests/e2e/g4/security_accept.py`，sha256 `0dc0e3e6…4fd784f` |
| 二进制 | `coldrevived`（debug），sha256 `2e1dd800…23f2`，三轮一致 |
| 平台 | Windows 11 10.0.26200，Python 3.13.14；全部端口 127.0.0.1 |
| 轮次 | 3 轮 × S-1～S-8，任一轮失败即不成立 |
| 证据 | [`tests/ARCHIVE/evidence/g4-security-20261130T081919Z/`](../../tests/ARCHIVE/evidence/g4-security-20261130T081919Z/RUN-STATEMENT.md)（S-1～S-8 首轮，MANIFEST 逐文件 sha256） |
| S-6 补采证据 | [`tests/ARCHIVE/evidence/g4-s6-lan-20261130T110243Z/`](../../tests/ARCHIVE/evidence/g4-s6-lan-20261130T110243Z/RUN-STATEMENT.md)（221/222 双机，两层 ×3 轮；同一判据 sha） |
| S-6 补采二进制 | Linux `coldrevived`，sha256 `8c50995c…5524`，六轮一致；harness `tests/e2e/g4/s6_lan.py` sha256 `ca1cfc24…eb3c` |

## 2. 判定表

| ID | 威胁 | 观测项（3 轮一致） | 判定 |
| :--- | :--- | :--- | :--- |
| S-1 | 伪造种子 / 哈希不符 | 9/9；`HASH_MISMATCH` + 拉黑 + 后续唤醒 `sent=false`；服务端 `REJECT_BLACKLISTED` 且状态机不推进 | **pass** |
| S-2 | 投毒后无代价 | 8/8；`minimal_model_v1`、分 100→60、`enforcement=false`、落盘可读回 | **pass** |
| S-3 | 索引污染（配额） | 11/11；未授权 `announce-on` 被拒、kill 立即生效、审计守恒、0 公网包 | **pass**（窗口/日上限为组件级） |
| S-4 | 唤醒重放 | 5/5；原样重放 / 换 hash 重算 challenge / 时间窗外 / 版本 2 全拒 | **pass** |
| S-5 | 唤醒洪泛 | 5/5；12 000 帧 / 60 s / 11 源，12/12 合法唤醒 OK，峰值 RSS 20.12 MiB | **pass** |
| S-6 | 内存 / 带宽越限 | 五层各 3 轮：hot_seeds / rss / cpu + 幂等（回环）、peers / upload（双机真实 BT） | **成立（合并两份证据）** |
| S-7 | 控制面暴露 / TLS 降级 | 6/6；三路径共用限流 429+`retry_after_ms`、非回环缺 secret 退出码 2 | **pass** |
| S-8 | 隐私 / 存在性泄露 | 7/7；`REJECT_NOT_FOUND` 字段恰 4 个、发布集合逐元素相等、日志 200 行无路径与文件名 | **pass** |

## 3. S-6 如何闭合（2026-11-30 双机补采）

早先证据 `g4-security-20261130T081919Z` 按判据 v2 跑 3 轮，只强制三层：

| 层 | 结果 | 早先环境 |
| :--- | :--- | :--- |
| `max_hot_seeds` | 触发，`limit_name=max_hot_seeds`，`current=1` | 回环；两个样本，第二个被拒；已 HOT 重复唤醒仍 `OK` |
| `max_rss_mb` | 触发，`limit_name=max_rss_mb` | 回环；限 1 MiB，真实 RSS 约 20 MiB |
| `max_seeding_cpu_millipct` | 触发，`limit_name=max_seeding_cpu_millipct` | 回环；需先制造真实负载（`current` 7.9k–15.6k 千分百分点） |

缺的两层由 [`g4-s6-lan-20261130T110243Z`](../../tests/ARCHIVE/evidence/g4-s6-lan-20261130T110243Z/RUN-STATEMENT.md)
在同一判据 sha 下各补 3 轮：A（221）设阈值 1，B（222）用 `transmission-cli` 经内置
tracker 真实连接并取片；读到 `/health.limits.<layer>.current ≥ 1` 后立刻唤醒第二个样本。

| 层 | 3 轮触发读数 | 第二次唤醒 | 判定 |
| :--- | :--- | :--- | :--- |
| `max_peers` | `peers.current=1`（3/3） | `REJECT_RESOURCE_LIMIT` / `limit_name=max_peers` / `current=1` | 成立 |
| `max_upload_bytes_per_sec` | `up_bps=65508 / 65498 / 65497`，`uploaded_bytes=65536` | `REJECT_RESOURCE_LIMIT` / `limit_name=max_upload_bytes_per_sec` / `current` 与读数一致 | 成立 |

六轮逐项 9/9（启动、两个不同 infohash、首次唤醒 `OK`、`.torrent` 送达、下载器启动、
真实读数达阈值、第二次唤醒被拒、`limit_name` 正确、拒绝帧带四个理由字段）。
**合并口径**：两份证据互不回写，早先报告里的 `not_forced` 原样保留；本轮只补两层，
不修改早先报告，也不把「五层都有样本」写成工具自动 pass。

边界：`max_peers` / `max_upload_bytes_per_sec` 触发的是**准入拒绝**，不是引擎限速生效的
证明；双机 LAN 一次观测不外推公网、其他 NAT 形态或成功率（ADR-012）。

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
- 可写「按判据 v2，S-1～S-8 判据项全部成立 / 第一句测试证据已齐」；**不得**写
  「G4 已通过 / 公测 KPI 达标 / 已取得外部律师书面意见」——KPI 采样未完；法务分句只按所有者
  22:01 书面决定结案，非第三方意见（[LEGAL-REVIEW §5.1](../07-operations/LEGAL-REVIEW.md)）；
- 不写「抗污染能力已验证」「信誉机制有效」——S-3 只证明配额与闸门，S-2 的评分不参与准入；
- 组件级（S-3 窗口/日上限、S-7 表满）已标层级，未与 e2e 混写；
- 回环洪泛不外推公网 DDoS，不报成功率类结论（ADR-012）。

## 相关文档

- 判据：[DOC-41](SECURITY-ACCEPTANCE-2026-11-30.md)
- 首轮证据：[RUN-STATEMENT](../../tests/ARCHIVE/evidence/g4-security-20261130T081919Z/RUN-STATEMENT.md)
- S-6 双机补采：[RUN-STATEMENT](../../tests/ARCHIVE/evidence/g4-s6-lan-20261130T110243Z/RUN-STATEMENT.md)
- 门禁原文：[TEST §5 / §6](TEST.md)
- M4 范围：[DOC-38 §3](../06-plan/M4-SCOPE-2026-11-28.md)
- 风险：[RISK R-02 / R-11 / R-14](RISK.md)
