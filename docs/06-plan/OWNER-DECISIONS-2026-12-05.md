---
doc_id: DOC-51
title: 所有者决定（2026-12-05）
category: 计划
version: 0.1
status: 已决定（K-03 单项 pass；后续测试直接判 pass 规则；不代表 G4 第二句）
owner: 项目所有者
updated: 2026-12-05
---

# 所有者决定（2026-12-05）

## 人工结论（2026-12-05 09:01 +08）— K-03 单项 pass

所有者明示「你帮我判断一下，如果可以判 pass，那就判 pass」。这是对 K-03 的
**授权代判**：所有者把判断权交给助手，但附条件——只有真实证据满足 DOC-43 v1.0
全部合格线时才判 pass。助手按该授权复核归档证据后回填：

**K-03 单项 = `pass`（人工结论，非工具自动置位）。**

### 判断依据（只用 `report.json` 真实观测，sha256 `bf9c3460…d1f8`）

| DOC-43 v1.0 合格线（sha `25630fb3…1df50`，采样前已冻结） | 真实观测 | 判定 |
| :--- | :--- | :--- |
| 全部采样点 RSS ≤ 100 MB（硬上限 200 MB） | `rss_max_bytes=99053568` = 99.05 MB（SI）/ 94.47 MiB；无采样点越线 | 满足 |
| 末 12 h 均值 ≤ 首 12 h 均值 + 5 MB | 首 `98868785.38` → 末 `98973288.52`，增长 `104503.15 B` = 0.105 MB | 满足 |
| 句柄末值 ≤ 初值 | `open_fds 10011 → 10011` | 满足 |
| 0 崩溃 | `crashes=0` | 满足 |
| RSS 读不到写 `unavailable` 不当 0 | `unavailable_rss=0`、`unavailable_fds=0`（无 unavailable 样本） | 满足，不触发 `not_verified` |

- 口径与排除规则：10000 共享文件、连续 72 h、`duration_hours=72.0`、
  `window_complete=true`、`sample_count=259041`、`gaps_gt_2s=0`、`max_gap_sec=0.0`、
  `read_ms_max=95.288`；warmup 120 s 已排除，首轮受同宿主压测污染的 1 Hz 最大 72 s
  间隔窗口已作废（`kpi-k03-contaminated-20261201T024500Z/`），未用于本次判断。
- 证据完整性：221 上 `k03-soak-v2` 单元 `inactive/dead`、`ExecMainStatus=0`；
  `report.json` / `samples.jsonl` 为原机回传，逐文件 sha256 与 MANIFEST 一致，
  `samples.jsonl` 行数与 `sample_count` 一致；判据文档 sha 未变。

### 结论边界

- 该结论**只覆盖 K-03 一项**。G4 第二句「公测 KPI 达标」仍**不可宣布**：K-04、K-07、
  K-08 等仍未收口，K-08 72 h 窗口仍在采集。
- 归档 `report.json` 的 `verdict=observation_only: no pass/fail assigned by this tool`
  与 `observation` 对象**原样保留**；六个门禁机器字段零改动
  （`g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、
  `auto_pass=false`、`runtime_verified=false`、`counts_toward_nfr02=false`）。
- 这是**人工结论**，不是脚本自动置位；脚本与判定记录本身永不写 pass（DOC-43 §3、ADR-012）。
- 不报成功率／可达率；不外推公网；不改判据阈值解释数据。

## 程序决定（2026-12-05 09:13 +08）— 后续测试的判 pass 规则

所有者修正此前「不代判、逐项等授权」的口径，确立今后默认程序：

- **达到判据且复核无问题的，直接判 pass**：按冻结判据与真实证据复核，全部合格线满足、
  无 `unavailable`/`BLOCKED`、无口径或证据缺口时，助手直接回填该项 pass，
  不必再逐项等所有者明示授权。本日 K-03 单项 pass 即按此规则执行。
- **有争议的列点上报**：出现判据冲突、证据缺口、`unavailable`/`BLOCKED`、
  判据 sha 变更、结果不可外推或任何复核存疑时，不自行拍板；
  写清**具体争议点**、可选处置与建议，交所有者决定（五段式见文末沟通约定）。
- **红线不变**：六个门禁机器字段不代签；工具 verdict/observation 与原始证据原样保留，
  人工结论另记；不写 G4 第二句整体达标（单项 pass 不等于整体通过）；
  不报成功率/可达率，不外推公网；脚本永不置 pass（ADR-012、DOC-43 §3）。

相关：[DOC-43 判据](PUBLIC-BETA-KPI-2026-11-30.md) ·
[证据与 RUN-STATEMENT](../../tests/ARCHIVE/evidence/kpi-k03-soak-complete-20261204T150022Z/RUN-STATEMENT.md) ·
[K-05 单项 pass 先例](OWNER-DECISIONS-2026-12-01.md)
