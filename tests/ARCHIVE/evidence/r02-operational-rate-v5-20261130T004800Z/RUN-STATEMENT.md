# R-02 v5 公网双轨发布执行说明（2026-11-30）

- recorded_at: `2026-11-30T08:59:30+08:00`
- evidence_dir: `tests/ARCHIVE/evidence/r02-operational-rate-v5-20261130T004800Z/`
- criteria: `tests/fixtures/r02-operational-rate.toml` v5，sha256
  `4c8398387abe3d02693cca63c1bd0d2a50b8037f6a968ebbd915f11259141da0`
  （24 key × 双轨 × 3 目标 = 144 PUBLISH 上限；正向对照单列；采样前固定）
- probe git_commit: `20ca7805d81819c1aa6aa35b98f9d776b37cf30b`（已推送；二进制 sha 见 MANIFEST.json）
- wrapper verdict: `EXECUTED_NEEDS_HUMAN_VERDICT`
- probe verdict: **`no_rejection_warning`** —— 仅是「第二桶占比未触发 20% 预警」的
  机械布尔值，**不是** R-02 通过、**不是**「公网不拒绝」、**不是**索引层结论。
- 执行人观测结论：**不判 pass；R-02 未关闭**；不得写「公网可发现／公共 DHT 已发布／
  FR-25 公网侧已验证」。v2/v3/v4 结论一律不回写。

## 为什么要重采这一版

v4 的 135 条运营 PUBLISH 只拿到 2 条 ACK；逐包核对排除了 tag 编码和 `PUBLISH_RES`
解析缺陷（发出的帧与 LAN 真 aMule 已接受帧一致，回包均可解析）。aMule
`Process2PublishKeyRequest/SourceRequest` 在**接收端 UDP firewalled** 或**按当前
KadID 判 SEARCHTOLERANCE 越界**时静默返回，v4 既没有正向对照，也没有在发布前
复核 live KadID，因此无法把「探针不会解析」与「对端不索引」分开。

v5 在采样前修了三处探针能力并预注册新 sha：①发布前用 `BOOTSTRAP_RES.self_id`
刷新目标 live KadID 并复核在区性；②去混淆解码先试实际绑定的 `node_id("r02-live")`
（v4 硬编码 `live-probe`）；③新增固定公网 peer 的 0x43/0x44/0x33 正向对照闭环，
独立写入 `control.jsonl`，并把能力门槛改成对照阈值。v4 的 `max_protocol_ratio=0.50`
与 `min_success_samples=3` 仅作为观测字段写入 summary，**未参与 v5 判定**。

写判据之前做过少量 root-cause 校准包（2 条 BOOTSTRAP_REQ + 4 条 0x43/0x33 +
4 条 0x44），已在 v5 判据 `[pre_registration_calibration]` 逐条披露，不计入本轮三桶，
也不充当本轮对照证据。

## 实际执行

| 项 | 值 |
| --- | --- |
| 前置门禁 | 判据 sha、参数解析、bootstrap 35.74 h / 48 h、20 个公网节点、gate passed、对照参数全部 `ok=true`；dry-run 0 公网包 |
| 墙钟上限 / 实测 | 900 s / **680.4583 s**（`wall_clock_cap_reached=false`） |
| 完成 key | **24 / 24** |
| 运营三桶（机械枚举） | protocol_unparseable **24**、index_rejected **0**、success **0**；effective=24 |
| 第二桶占比 | 0/24 = 0（`warning_threshold_exceeded=false`；**不能**据此说「公网不拒绝」） |
| 第一桶占比 | 24/24 = 1.0（v4 的 0.50 上限已声明为观测字段，不用于解释 v5） |
| distinct_nodes（source_ip 去重） | 135；`precondition_distinct_nodes_ok=true` |
| 正向对照 | 2/2 peer：`live_id_refreshed=true`、`keyword_ack=true`、`source_ack=true`、`search_hit=true`；阈值 2/1/1 达成，`control_capability_met=true` |
| 运营期 ACK / 命中 | `keyword_ack`/`source_ack`/`keyword_hit` 全 0；4 条 `PUBLISH_RES` **全部来自 control 阶段** |
| live KadID 刷新 | 24 key 共丢弃 2 个 source 目标；说明 v4 的大量静默不能简单归因于快照 ID 过期 |
| 原始包 | 1012 行（bootstrap 37、control 16、key 959；`final` 0） |
| 外层 930 s 硬超时 | 未触发（`outer_timed_out=false`、probe exit 0） |

已发公网包不可撤回；本说明只记录事实。**不报成功率 / 可达率**（ADR-012），
不外推多 NAT 形态，也不把对照命中写成「索引层接纳」。

## 逐 key / 逐对照归档与字段落点

- `per_key.jsonl`：24 行，每 key 一行，完成即 `flush + sync_all`；含两轨收敛诊断、
  `keyword_live_id_drops` / `source_live_id_drops`、ACK 与命中布尔。
- `control.jsonl`：2 行（每个预注册 peer 一行），逐 peer `flush + sync_all`；
  含 `live_id_refreshed`、两轨 ACK、`search_hit`、live KadID。
- `raw_packets.jsonl`：1012 行逐条 send/recv（时间戳、peer、opcode、bytes、
  wire_hex、detail），按阶段追加并 fsync；`seq=-1` bootstrap、`-3` control。
- `summary.json`：v5 schema、判据 sha、`capability_gate_source=v5_positive_control`、
  `legacy_v4_gate_applied=false`、对照计数、三桶、门禁快照。
- `probe.stdout.txt` / `probe.stderr.txt`、`criteria.toml` / `bootstrap.targets.json`、
  `MANIFEST.json`：采样前原件与逐文件 sha256；MANIFEST **不写 pass**。

## 门禁边界（一个字段未动）

`g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、`auto_pass=false`、
`runtime_verified=false`、`counts_toward_nfr02=false`；EX-1 公平性 v1 FAIL 78/80 未改写。
`spikes.json.r02_operational_rate_review.status` 仍为 `prepared`；R-02 未关闭。
`no_rejection_warning` 只是第二桶机械布尔，不能替代实验执行人的结论，更不能关闭风险。
