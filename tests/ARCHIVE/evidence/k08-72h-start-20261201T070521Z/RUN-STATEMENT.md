# K-08 72 h 同意采集启动说明

- suite: K-08
- batch: `k08-72h-start-20261201T070521Z`
- snapshot UTC: 2026-12-01T08:26:57Z
- conclusion scope: **启动与早期脱敏事件观测；窗口未满 72 h，K-08 仍 `not_verified`，不判 pass**

## 判据与代码

- 判据：`docs/06-plan/PUBLIC-BETA-KPI-2026-12-01-v12.md`（DOC-48 v1.2），sha256
  `ba53d50857cac935b107c1aaaff347543b195280f9a5c9520e93d56b456891a5`；
  仅把 K-08 观察周期从 14 天替换为 72 h（3 天），其余口径沿用 DOC-43 v1.0。
- DOC-43 v1.0 / DOC-46 v1.1  sha 未改；六个门禁机器字段零改动。
- commit：`eea8b0fc39ac2bf7ab5e0d43228f4483a11a8b11`。
- 二进制：
  - Windows x86_64：`8b3231021aecf806ea760b701741fb64726a8375da59e3a8083b49c0b7245a5e`（BETA-P01）
  - Linux glibc 2.39：`e5082f142bf9229461c4bd545e6550b5d5fc968022da647c4d2e04e81468c4c1`（BETA-P04/P05）
  - Linux glibc 2.37：`821f37076a179bc5c05df710d5afd1f1427a837ae96b4e3ba656eccc439a06fe`（BETA-P03；221/P02 预置）

## 节点启动

| 节点 | 主机 | 环境 | 启动 UTC | 状态 | 快照事件数 |
| :--- | :--- | :--- | :--- | :--- | ---: |
| BETA-P01 | 192.168.1.210 | unspecified | 2026-12-01T06:55:48Z | active | 2 |
| BETA-P02 | 192.168.1.221 | home-cone | — | 预置未启动，等 K-03 soak 收口 | 0 |
| BETA-P03 | 192.168.1.222 | home-symmetric | 2026-12-01T08:26:17Z | active | 1 |
| BETA-P04 | 119.29.150.254 | datacenter | 2026-12-01T07:08:14Z | active | 2 |
| BETA-P05 | 82.157.68.159 | datacenter | 2026-12-01T07:08:15Z | active | 2 |

BETA-P03 首次启动失败原因：在 Ubuntu 24.04 上编出的二进制要求 `GLIBC_2.38`/`GLIBC_2.39`，
而 222 是 glibc 2.37。已在 222 上按同一 commit 重编兼容二进制，覆盖 P03 目录后重新启动成功；
`systemctl is-active cr-k08-P03` 为 `active`，健康检查返回 `status: ok`。
221/P02 已预置同一份兼容二进制与配置，但**未启动**，避免干扰仍在运行的 K-03 72 h soak；
已登记一次性任务在 soak 收口后检查并启动。

## 快照与导出

- 各节点事件快照见 `events/`，每行只含 `consent` / `node_hash` / `day` / `environment` /
  `path` / `failure_reason`；未导出 `node_salt` 或 `rpc_secret`。
- `events/merged-snapshot.jsonl` 合并了已启动的 4 个节点，共 7 条早期事件；
  `events/BETA-P02.not-started` 为空文件，表示 P02 尚未启动，不用其他节点补数。
- `export-snapshot.json` 由消费端量具生成：
  `python3 scripts/export_beta_metrics.py --events <merged-snapshot.jsonl> --out <report> --window-days 3 --criteria-doc docs/06-plan/PUBLIC-BETA-KPI-2026-12-01-v12.md`
- 导出状态为 `observed_descriptive`，4 个同意节点、7 条 `none-observed` 事件；
  **仅证明消费端可正常聚合早期脱敏事件**，不是 K-08 结论，不报成功率/可达率。

## 后续收口

- 72 h 窗口从各节点实际启动时间分别计算；窗口未满不得回填 pass。
- 已登记一次性任务在 2026-12-07T11:30+08:00 合并各节点事件并导出描述性报告；
  最终是否判 K-08 pass 由所有者决定。
