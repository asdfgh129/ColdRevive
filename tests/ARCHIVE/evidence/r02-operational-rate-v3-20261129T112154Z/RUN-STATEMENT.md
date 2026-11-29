# R-02 v3 公网双轨发布执行说明（2026-11-29）

- recorded_at: `2026-11-29T19:34:16+08:00`
- evidence_dir: `tests/ARCHIVE/evidence/r02-operational-rate-v3-20261129T112154Z/`
- criteria: `tests/fixtures/r02-operational-rate.toml` v3，sha256
  `b2fa3ed421ba885d7a6eb35f1fe259f088d8c1e30d6682e6600e6f2fdab5bce1`
  （32 key / 192 PUBLISH 上限；采样前固定，阈值与证据要求未降）
- probe git_commit: `fd29f66`（执行前已推送；二进制 sha 见 MANIFEST.json）
- wrapper verdict: `EXECUTED_NEEDS_HUMAN_VERDICT`
- probe verdict: **`no_rejection_warning`**（工具自动枚举结果，**不是** R-02 通过结论）
- 执行人结论: **未判 pass；须依本证据人工回填**。不得把自动布尔值写成
  「R-02 已关闭 / 预警通过 / 公平性达标 / 公网可发现」。

## 实际执行

| 项 | 值 |
| --- | --- |
| 前置门禁 6 步 | 全部 `ok=true`（v3 sha、key_count=32、bootstrap 22.3 h / 48 h、20 个公网节点、gate passed、流式证据） |
| 墙钟上限 / 实测 | 900 s / **741.2224 s**（`wall_clock_cap_reached=false`） |
| 完成 key | **32 / 32**（`seq=0..31`，无中断、无 skip 异常） |
| 三桶（逐 key 自动枚举，**非最终判定**） | protocol_unparseable **29**、index_rejected **3**、success **0**；effective=32 |
| 第二桶占比 | 0.09375（低于 0.20；`warning_threshold_exceeded=false`，仅工具观测值） |
| distinct_nodes（source_ip 去重） | 85；`precondition_distinct_nodes_ok=true` |
| 原始包 | 681 行（send 448 / recv 233）：bootstrap 38、key 643、`final` 0 |
| bootstrap | 20 次请求 / 18 次应答 / 318 contacts / 18 verified |
| 外层 930 s 硬超时 | 未触发（`outer_timed_out=false`、probe exit 0） |

已发公网包不可撤回；本说明只记录事实。不报成功率 / 可达率（ADR-012），
不外推多 NAT 形态，也不把 32 key 的新语料规模回写成 v2 的 64 key 结论。
v2 的 `inconclusive_wall_clock_cap` 保持未完成，未被 v3 改写。

## 逐 key 归档与字段落点

- `per_key.jsonl`：**32 行，每 key 一行**，完成即 `flush + sync_all`；每行含 seq、bucket、
  三轨布尔值、zone/targets、收敛诊断、`raw_packets_streamed` 计数。
- `raw_packets.jsonl`：**681 行**，逐条 send/recv（时间戳、peer、opcode、bytes、wire_hex、
  detail）按阶段追加并 fsync；`seq=-1` 为 bootstrap、`-2` 为触帽补写阶段（本轮为 0 行）。
- `summary.json`：探针最终报告，含 v3 `criteria_version`、`per_node_counts`、
  声明式 `gate_snapshot`（`evidence_valid_for_pass=false`、`auto_pass=false`）、
  `bootstrap_capture_time`、`evidence_field_map`、墙钟与桶计数。
- `probe.stdout.txt` / `probe.stderr.txt`：包装器捕获的探针输出与 stderr。
- `criteria.toml` / `bootstrap.targets.json`：采样前原件字节级副本，sha 见 MANIFEST.json。
- `MANIFEST.json`：逐文件 sha256、起止时间、git commit、binary sha、raw 行数；**不写 pass**。

## 门禁边界（一个字段未动）

`g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、`auto_pass=false`、
`runtime_verified=false`、`counts_toward_nfr02=false`；EX-1 公平性 v1 FAIL 78/80 未改写。
`spikes.json.r02_operational_rate_review.status` 仍为 `prepared`，仅追加 `last_run` 执行记录。
不得写「公平性达标／R-02 已关闭／公共 DHT 已发布／公网可发现／FR-25 公网侧已验证」。
L2 书面法务意见仍缺，R-11 与 G4 法务门槛仍挂起。
