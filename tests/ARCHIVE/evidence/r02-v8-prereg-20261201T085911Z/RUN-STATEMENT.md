# R-02 v8 判据预注册与只读门禁

- suite: R-02
- batch: `r02-v8-prereg-20261201T085911Z`
- criteria: `tests/fixtures/r02-operational-rate.toml`，version `r02-operational-rate-v8`，
  recorded_at `2026-12-01T16:55:48+08:00`，sha256
  `6594a8724719539551d8f16ec80b2eb6151d886fde8b95518c465100934b5496`
- conclusion: **判据已在任何 v8 公网样本之前固定；只读门禁通过，未发送任何公网包**

## 预注册内容

按 [DOC-40 决定 1=A](../../../docs/06-plan/OWNER-DECISIONS-2026-11-30.md#决定-1r-02-收口路线)
（所有者 2026-11-30 15:48「1决定选A」）：

- 运营期语料改为确定性随机语料：
  `keyword_key=ed2k_hash('R02_V8_KW|0x56A8|<seq>')`、
  `file_id=ed2k_hash('R02_V8_SRC|0x56A8|<seq>')`，**不派生自任何 peer 的 live KadID**；
- 收敛后逐目标用 `BOOTSTRAP_RES.self_id` 复核，只有
  `top_chunk(live, key) <= SEARCHTOLERANCE` 的节点才可承接发布；
- 移除 v6/v7 的 assigned-peer 派生与置顶注入；正向对照 peer 只用于证明探针能力；
- 三桶口径、pps 1.0、fanout 3、key_count 24、900 s 墙钟上限均未降低；
- **第二桶占有效样本 > 20% 且有效样本 ≥10 时，verdict=`escalate_r02`（升级风险项，不是关闭 R-02）**，
  该规则已写进判据本身；
- v2～v7 结论互不回写，门禁机器字段零改动，不判 pass，不报成功率/可达率。

## 工具改造与验证

- `tests/spikes/s2/kad-mini/src/main.rs`：新增 `--corpus-mode`、
  `--warning-threshold-ratio`、`--min-effective-samples`、`--escalation-verdict`；
  v8 模式禁用 assigned-peer 派生与置顶注入，计数 `verified_target_ack_hit_keys`
  （同目标两轨 ACK + SEARCH 命中）。
- `tests/spikes/s2/r02_run.py`：从判据解析并传入上述参数；v8 允许 `assigned_peers=[]`；
  证据 MANIFEST 记录新字段。
- `cargo test --manifest-path tests/spikes/s2/kad-mini/Cargo.toml`：**21 passed / 0 failed**。
- 只读门禁：`r02_run.py --bootstrap <v7 bootstrap.targets.json>`（无 `--execute`）返回
  `DRY_RUN_GATE_PASSED`；`public_kad_contacted=false`，`gate.passed=true`，blockers 为空。
  bootstrap 年龄 25.55 h < 48 h，20 个公网节点全部合法。

## 边界

本批只证明「判据已固定 + 工具门禁可复现」，**不是采样结果，不构成 R-02 关闭或 pass**。
下一步按同一 sha 在 222 执行真实公网采样；结果无论方向都只作观测，由所有者人工回填。
