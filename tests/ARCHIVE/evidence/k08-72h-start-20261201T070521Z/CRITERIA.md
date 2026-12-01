# K-08 72 h 实采启动：判据与同意基线

- 启动批次：`k08-72h-start-20261201T070521Z`
- 所有者指示：2026-12-01 14:37 +08「节点运行时间改为 72 h，同意方案和节点，现在开始测试；221 本身有压测，可以等压测完后再开始，其它节点可以直接开始」。
- 决定留痕：`docs/06-plan/OWNER-DECISIONS-2026-12-01.md` 决定 3。
- 同意文案与节点：`docs/06-plan/BETA-CONSENT-2026-12-01.md` v1.0（已批准 BETA-P01～P05）。
- 生效判据：`docs/06-plan/PUBLIC-BETA-KPI-2026-12-01-v12.md`（DOC-48 v1.2），只替换 K-08 周期为 72 h（3 天）；
  sha256 `ba53d50857cac935b107c1aaaff347543b195280f9a5c9520e93d56b456891a5`，在采样的启动配置固定前已计算。

## 继承判据（未改）

- DOC-43 v1.0：`docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md`，
  sha256 `25630fb3082866346ac363f96703baeb2a1b8680e61fd34d9756552e7bd1df50`。
- DOC-46 v1.1（K-05）：`docs/06-plan/PUBLIC-BETA-KPI-2026-12-01.md`，
  sha256 `160bce3bbaef62fccfdc41aea47d650e021effec3052810d5e62eaff6721adec`；K-05 单项 pass 不受本批影响。
- 六个门禁机器字段零改动；脚本只输出观测，不自动 pass；不报成功率／可达率（ADR-012）。

## 代码基线

- 提交：`eea8b0fc39ac2bf7ab5e0d43228f4483a11a8b11`（`feat(k08): switch consent window to 72h and approve invited nodes`）。
- Windows P01 二进制：`target/release/coldrevived.exe`，
  sha256 `8b3231021aecf806ea760b701741fb64726a8375da59e3a8083b49c0b7245a5e`。
- Linux 二进制 sha256 见 `NODES.json`（同一提交构建，目标 x86_64-unknown-linux-gnu）。

## 窗口规则

- 每节点从**实际启用时刻**起算 72 h；事件字段 `day` 取 1～3，窗口外停写。
- BETA-P02（221）等 K-03 72 h soak 收口后启用，不倒填起始时间；已登记一次性启动任务。
- 窗口未满不得回填 K-08 pass；无空聚合、无成功率、无公网可达率外推。
