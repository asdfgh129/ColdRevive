# K-08 同意采集端实现验证（2026-12-01）

## 范围

按所有者「按 A 做」指示，补齐 K-08 采集端，不产生 K-08 通过结论。

- 新增 `src/bins/coldrevived/src/beta_telemetry.rs`：默认 `consent=false`；
  明示同意且配置 `events_file` + `node_salt` 后按周期写出脱敏 JSONL。
- 新增 `beta_telemetry` 配置段（`p1_config.rs`、`config/coldrevive.example.toml`），
  缺省全关；`node_salt` 只用于不可逆 `node_hash` 派生，不进导出或 `/health`。
- 路径归一到 ADR-016 三类；`failure_reason` 去 IP/端口；14 天窗口外停止产出。
- 同意文案与拟邀节点草案：`docs/06-plan/BETA-CONSENT-2026-12-01.md`（DOC-47），
  所有节点仍 `consent=false`，未取得真实同意。

## 执行命令与结果

```bash
cargo test --offline -p coldrevived
cargo test --workspace --offline
python3 scripts/export_beta_metrics.py --events <synthetic self-check> --out <tmp>
```

- `cargo test --offline -p coldrevived`：**103 passed / 0 failed**；
  新增 7 项 beta_telemetry 单测覆盖缺省关闭、路径归一、node_hash、脱敏、
  事件字段契约与 14 天窗口边界。
- `cargo test --workspace --offline`：**全部 result: ok，0 FAILED**；
  原始输出见 `cargo-test-workspace.log`。
- 导出契约自检：合成的 1 条同意 + 1 条未同意事件经消费端导出，
  `status=observed_descriptive`、`consented_nodes=1`、`excluded_no_consent=1`、
  `paths_observed={"punched-direct":1}`。合成事件只用于自检，**不进 K-08 证据结论**。

## 边界

- 本轮只证明**量具可用**；K-08 仍 `not_verified`：没有真实受邀节点明示同意，
  也没有跑满 14 天的数据。
- 六个门禁机器字段零改动；脚本不判 K-08 pass；不生成空聚合，不报成功率/可达率。
