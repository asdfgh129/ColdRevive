# R-02 v3 门禁重跑说明（2026-11-29 19:52 +08:00）

- recorded_at: `2026-11-29T19:52:28+08:00`
- purpose: 按所有者 19:51 指令「门禁机器字段也按新判据重跑一遍」，
  在 v3 判据下重跑门禁检查；**只读，不发任何公网包，不改任何门禁字段值**。
- criteria: `tests/fixtures/r02-operational-rate.toml` v3，sha256
  `b2fa3ed421ba885d7a6eb35f1fe259f088d8c1e30d6682e6600e6f2fdab5bce1`，
  key_count=32，wall_clock_cap_s=900（判据文件字节未变）。

## 实际执行

| 命令 | 结果 |
| --- | --- |
| `python tests/spikes/s2/r02_run.py --bootstrap tests/spikes/s2/reports/bootstrap.targets.20261128.json`（dry-run，无 `--execute`） | `DRY_RUN_GATE_PASSED`；5 步全 `ok=true`；`execute_requested=false` |
| `kad-mini r02-live --bootstrap <abs> --criteria-sha256 b2fa3ed4… --criteria-version r02-operational-rate-v3 --wall-clock-cap-s 900 --key-count 32 --attest-i-am-the-experiment-operator --check` | gate `passed=true`、`blockers=[]`、`check_only=true`；`public_kad_contacted=false`、`evidence_valid_for_pass=false`、`r02_status=not_run` |

门禁 info 逐项：`registered_criteria_sha256=b2fa3ed4…`、`criteria_sha256_match=true`、
`criteria_version=r02-operational-rate-v3`、`bootstrap_nodes=20 public_validation=passed`、
`wall_clock_cap_s=900`、`key_count=32`。bootstrap 清单 22.8 h，未超 48 h 上限。

## 机器字段逐项核对（fixture `[gate_snapshot]` vs v3 采样 summary）

| 字段 | 判据文件 gate_snapshot | v3 summary.gate_snapshot | 是否变化 |
| --- | --- | --- | --- |
| `g2_claim` | `true` | `true` | 否 |
| `s6_status` | `not_run` | `not_run` | 否 |
| `evidence_valid_for_pass` | `false` | `false` | 否 |
| `auto_pass` | `false` | `false` | 否 |
| `runtime_verified` | `false` | `false` | 否 |
| `counts_toward_nfr02` | `false` | `false` | 否 |

**结论：重跑只验证门禁仍按 v3 判据工作，字段一个未动。** 这些工具字段表示
「工具不替人下结论」，不是「没达标」；不能由本轮 `no_rejection_warning` 翻成
`evidence_valid_for_pass=true` / `auto_pass=true` / `s6_status=pass`。

## 边界

本轮未发公网包，不构成新采样证据；不判 pass、不报成功率 / 可达率（ADR-012），
R-02 未关闭。EX-1 公平性 v1 FAIL 78/80 与 `runtime_verified=false` /
`counts_toward_nfr02=false` 全部原样。L2 书面法务意见仍缺。
