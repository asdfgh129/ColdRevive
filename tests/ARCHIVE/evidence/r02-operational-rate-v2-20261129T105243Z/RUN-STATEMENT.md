# R-02 v2 公网双轨发布执行说明（2026-11-29）

- recorded_at: `2026-11-29T19:07:44+08:00`
- evidence_dir: `tests/ARCHIVE/evidence/r02-operational-rate-v2-20261129T105243Z/`
- criteria: `tests/fixtures/r02-operational-rate.toml` v2，sha256
  `36b9e88f8ed259e780bbbed6db5eff1024ec6201422200e5b8b7d91cae046a03`（判据与阈值未改）
- probe git_commit: `f57ab1b`（执行前已推送；二进制 sha 见 MANIFEST.json）
- wrapper verdict: `EXECUTED_NEEDS_HUMAN_VERDICT`
- probe verdict: **`inconclusive_wall_clock_cap`**
- 执行人结论: **未判 pass；结论须由实验执行人依本证据人工回填**。按所有者先前口径，
  让 run 跑到自然结束并标注超时，不因超时长而改口径、不事后调判据。

## 实际执行

| 项 | 值 |
| --- | --- |
| 前置门禁 6 步 | 全部 `ok=true`（判据 sha、参数解析、bootstrap 新鲜度 21.81 h / 48 h、20 个公网节点、gate passed、流式证据） |
| 墙钟上限 / 实测 | 900 s / **900.9686 s**（`wall_clock_cap_reached=true`） |
| 完成 key | **41 / 64**（`seq=0..40`；最后一把在 PUBLISH 中途触帽） |
| 三桶（逐 key 自动枚举，**非最终判定**） | protocol_unparseable **38**、index_rejected **3**、success **0**；effective=41 |
| 第二桶占比 | 0.0732（低于 0.20 预警线；但 run 未完成，不构成「无预警」结论） |
| distinct_nodes（source_ip 去重） | 105；`precondition_distinct_nodes_ok=false` 因未完成 + 触帽 |
| 原始包 | 847 行（send 552 / recv 295）：bootstrap 37、key 710、key_skip 100、`final` 0 |
| bootstrap | 20 次请求 / 17 次应答 / 296 contacts / 17 verified |
| 外层 930 s 硬超时 | 未触发（`outer_timed_out=false`、probe exit 0） |

已发公网包不可撤回；本说明只记录事实，不据此得出 R-02 通过、公测可上线、
公网可发现、成功率或可达率结论（ADR-012）。

## 逐 key 归档与字段落点

- `per_key.jsonl`：**41 行，每 key 一行**，完成即 `flush + sync_all`；每行含 seq、bucket、
  三轨布尔值、zone/targets、收敛诊断、`raw_packets_streamed` 计数。
- `raw_packets.jsonl`：**847 行**，逐条 send/recv（时间戳、peer、opcode、bytes、wire_hex、
  detail）按阶段追加并 fsync；`seq=-1` 为 bootstrap、`-2` 为触帽后的补写阶段。
- `summary.json`：探针最终报告，含 `per_node_counts`、`gate_snapshot`（声明式，
  `evidence_valid_for_pass=false`、`auto_pass=false`）、`bootstrap_capture_time`、
  `evidence_field_map`、墙钟与桶计数。
- `probe.stdout.txt` / `probe.stderr.txt`：包装器捕获的探针输出与 stderr。
- `criteria.toml` / `bootstrap.targets.json`：采样前原件字节级副本，sha 见 MANIFEST.json。
- `MANIFEST.json`：逐文件 sha256、起止时间、git commit、binary sha、raw 行数；**不写 pass**。

## 门禁边界（一个字段未动）

`g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、`auto_pass=false`、
`runtime_verified=false`、`counts_toward_nfr02=false`；EX-1 公平性 v1 FAIL 78/80 未改写。
`spikes.json.r02_operational_rate_review.status` 仍为 `prepared`，仅追加 `last_run` 执行记录。
不得写「公平性达标／R-02 已关闭／公共 DHT 已发布／公网可发现／FR-25 公网侧已验证」。
L2 书面法务意见仍缺，R-11 与 G4 法务门槛仍挂起。
