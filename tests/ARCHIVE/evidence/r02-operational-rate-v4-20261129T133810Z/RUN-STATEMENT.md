# R-02 v4 公网双轨发布执行说明（2026-11-29）

- recorded_at: `2026-11-29T21:49:54+08:00`
- evidence_dir: `tests/ARCHIVE/evidence/r02-operational-rate-v4-20261129T133810Z/`
- criteria: `tests/fixtures/r02-operational-rate.toml` v4，sha256
  `0ec153f8d1ad70f3f076f335ed1ba337862596c31a18a3f714d6080fc03e6483`
  （24 key / 144 PUBLISH 上限；`max_protocol_ratio=0.50`、
  `min_success_samples=3`；采样前固定，阈值与证据要求未降）
- probe git_commit: `fa63da6211f2257f2430a5a5a70b87d7a181465c`（执行前已推送；二进制 sha 见 MANIFEST.json）
- wrapper verdict: `EXECUTED_NEEDS_HUMAN_VERDICT`
- probe verdict: **`inconclusive_probe_capability`**（工具按预注册能力门槛得出，**不是**
  R-02 通过结论，也**不是**「索引层拒绝」结论）
- 执行人结论: **未判 pass；R-02 未关闭；须依本证据人工回填**。不得把自动布尔值写成
  「R-02 已关闭 / 预警通过 / 公平性达标 / 公网可发现」。

## 执行依据与修复

按 [DOC-39 决定 9](../docs/06-plan/OWNER-DECISIONS-2026-11-29.md) 已签 A：不关闭 R-02，
先补探针协议能力再以新判据重采。v3 的第一桶 29/32、成功桶 0 触发 RISK §2
「先补协议实现」的要求，不能用来关闭风险。

v4 在采样前修了三处能力缺陷并预注册新 sha：

1. `0x43 PUBLISH_KEY_REQ` 按 keyword key 收敛，`0x44 PUBLISH_SOURCE_REQ` 按 **fileID**
   各自收敛到自己的 `SEARCHTOLERANCE` 邻域。PROTO §2.2.1 / aMule
   `Process2PublishSourceRequest` 的源轨距离判据用 fileID；v3 把源轨发往 keyword-zone
   目标，绝大多数源轨发布被静默丢弃。
2. `PUBLISH_RES` 必须解析且回显 Key 与本次发布目标一致才计入 ACK；
   迟到 `0x4B` 不再被 peer filter 直接丢弃，但只有在 Key 回显匹配时才归属本 key。
3. 新增能力门槛：第一桶占比 > 0.50 或成功样本 < 3 即 `inconclusive_probe_capability`；
   不自动 pass、不自动关闭 R-02。

## 实际执行

| 项 | 值 |
| --- | --- |
| 前置门禁 6 步 | 全部 `ok=true`（v4 sha、key_count=24、bootstrap 24.57 h / 48 h、20 个公网节点、gate passed、流式证据） |
| 墙钟上限 / 实测 | 900 s / **674.7444 s**（`wall_clock_cap_reached=false`） |
| 完成 key | **24 / 24**（`seq=0..23`；1 个 key 因无 keyword 在区目标按 `skip_and_record` 记协议桶） |
| 三桶（逐 key 自动枚举，**非最终判定**） | protocol_unparseable **22**、index_rejected **2**、success **0**；effective=24 |
| 能力门槛 | protocol_ratio **0.9167 > 0.50**，success **0 < 3**，`capability_gate_met=false` ⇒ `inconclusive_probe_capability` |
| 第二桶占比 | 0.0833（低于 0.20；`warning_threshold_exceeded=false`，仅是工具观测值） |
| distinct_nodes（source_ip 去重） | 118；`precondition_distinct_nodes_ok=true` |
| 原始包 | 815 行（send 496 / recv 319）：bootstrap 37、key_skip 92、key 686、`final` 0 |
| 可解析响应 | `PUBLISH_RES` 2、`SEARCH_RES` 1；`KADEMLIA2_RES` 299；源轨目标收敛命中已记录在 per-key 的 `source_zone_contacts` / `source_tolerance_reached` |
| 外层 930 s 硬超时 | 未触发（`outer_timed_out=false`、probe exit 0） |

已发公网包不可撤回；本说明只记录事实。不报成功率 / 可达率（ADR-012），
不外推多 NAT 形态，也不把 v4 的新语料规模回写成 v2 / v3 的结论。
v2 的 `inconclusive_wall_clock_cap` 与 v3 的 `no_rejection_warning` 均保持原样，
都未被 v4 回写；v4 自身也未达到预注册能力门槛，不能作为「公共网络不接纳」的证据。

## 逐 key 归档与字段落点

- `per_key.jsonl`：**24 行，每 key 一行**，完成即 `flush + sync_all`；除原有字段外，
  v4 每行含 `keyword_zone_contacts` / `source_zone_contacts`、两轨各自的收敛诊断，
  以及 `keyword_ack_immediate` / `source_ack_immediate` /
  `keyword_ack_captured` / `source_ack_captured` / `keyword_hit_captured`，
  可逐 key 复核回显校验与迟包捕获是否生效。
- `raw_packets.jsonl`：**815 行**，逐条 send/recv（时间戳、peer、opcode、bytes、wire_hex、
  detail）按阶段追加并 fsync；`seq=-1` 为 bootstrap、`-2` 为收尾补写阶段（本轮 0 行）。
- `summary.json`：探针最终报告，含 v4 `criteria_version`、`protocol_ratio`、
  `capability_gate_met`、`dual_track_convergence`、`publish_ack_echo_validated`、
  `late_response_capture`、`per_node_counts`、声明式 `gate_snapshot`
  （`evidence_valid_for_pass=false`、`auto_pass=false`）、墙钟与桶计数。
- `probe.stdout.txt` / `probe.stderr.txt`：包装器捕获的探针输出与 stderr。
- `criteria.toml` / `bootstrap.targets.json`：采样前原件字节级副本，sha 见 MANIFEST.json。
- `MANIFEST.json`：逐文件 sha256、起止时间、git commit、binary sha、raw 行数；**不写 pass**。

## 门禁边界（一个字段未动）

`g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、`auto_pass=false`、
`runtime_verified=false`、`counts_toward_nfr02=false`；EX-1 公平性 v1 FAIL 78/80 未改写。
`spikes.json.r02_operational_rate_review.status` 仍为 `prepared`，仅追加 `last_run` 执行记录。
不得写「公平性达标／R-02 已关闭／公共 DHT 已发布／公网可发现／FR-25 公网侧已验证」。
L2 书面法务意见仍缺，R-11 与 G4 法务门槛仍挂起。
