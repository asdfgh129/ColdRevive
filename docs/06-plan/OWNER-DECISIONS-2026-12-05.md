---
doc_id: DOC-51
title: 所有者决定（2026-12-05）
category: 计划
version: 0.2
status: 已决定（K-03/K-01/K-04 单项 pass；后续测试直接判 pass 规则；不代表 G4 第二句）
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

## 人工结论（2026-12-05 09:48 +08）— K-01 / K-04 单项 pass

按上节程序决定首次执行：两项均按 DOC-43 v1.0（sha `25630fb3…1df50`，采样前冻结）
以真实证据复核，合格线全部满足、无 `unavailable`/`BLOCKED`、无口径或证据缺口，
**直接判单项 pass（人工结论，非脚本自动置位）**。

### K-01 受控环境死种复活

| DOC-43 v1.0 判据 | 真实观测 | 判定 |
| :--- | :--- | :--- |
| 分母内 100% 复活、按 ID 唯一计数 | T0 `21/21`、T1 `11/11` = **32/32**，全部 PASS | 满足 |
| `BLOCKED>0` 整项记 `not_verified` | T0/T1 均 `failed=0`、`blocked=0`、`skipped=0`；两份 `evidence_valid=true` | 不触发 |
| 受控双节点、真实 NAT | `two_distinct_hosts=true`、`real_nat=true`、`observation_source=real`，A/B 机器 ID 与 IP 互异 | 满足（不外推公网） |

证据完整性：MANIFEST 七个文件 sha256 全部一致，`criteria_sha256` 与判据文档当前 sha 一致；
早前 nic 单机预检（`evidence_valid=false`）原样保留，未回写。

### K-04 后台上行占用

| DOC-43 v1.0 判据 | 真实观测 | 判定 |
| :--- | :--- | :--- |
| 3 轮 ×10 min + 前台单独基准 | 1 基准轮 + 3 正式轮，各 600 s；四轮 51/1 个做种、归因 `attribution_ok=true` | 满足 |
| 每采样点 `up_bps` ≤ 配置阈值（总上行 20%） | 配置 20 000 000 B/s，逐点复算四轮越限均为 **0**；后台峰值 0 / 227399 / 32536 / 4118714 B/s | 满足 |
| 前台吞吐劣化 ≤ 5% | 0.18% / 0.69% / 1.99%，上限 5% | 满足 |
| `unavailable` 不当 0、首个差分窗口不计入 | 四轮 `unavailable_up_bps=0`，首窗口已按 `sysres::observe` 排除 | 不触发 |

**保留的保守观察（非争议点）**：量具自带「前台速率 ×20%」代理阈值约 4.6 KB/s，
三轮分别有 3/3/6 个瞬时突发点；它不是已签的「配置阈值」，RUN-STATEMENT 已明确
不用来改结论。`foreground_full_window=false` 亦如实保留：前台速率取守护进程逐任务计数，
覆盖整个窗口，但落地文件名进度不能证明「全程满速」；下载端限速 24K 以维持 10 min 窗口，
不外推「无限制满速」或公网行为。两项均按已签口径判，不把这些保守观察当合格线。

### 结论边界

- 两项**只覆盖各自单项**，不代表 G4 第二句达标：K-07、K-08 仍未收口。
- 原始报告（`t01-real.json`、`t1-real.json`、`k04-isolated.json`）与工具字段未改；
  只在人工记录 `RUN-STATEMENT.md` 回填结论，MANIFEST / TEST-RUNS 哈希同步更新。
- 六个门禁机器字段零改动；脚本永不置 pass；不报成功率、不外推公网。

相关：[DOC-43 判据](PUBLIC-BETA-KPI-2026-11-30.md) ·
[K-03 证据与 RUN-STATEMENT](../../tests/ARCHIVE/evidence/kpi-k03-soak-complete-20261204T150022Z/RUN-STATEMENT.md) ·
[K-01 证据与 RUN-STATEMENT](../../tests/ARCHIVE/evidence/kpi-k01-complete-20261130T141044Z/RUN-STATEMENT.md) ·
[K-04 证据与 RUN-STATEMENT](../../tests/ARCHIVE/evidence/kpi-k04-v2-uplink-20261201T020900Z/RUN-STATEMENT.md) ·
[K-05 单项 pass 先例](OWNER-DECISIONS-2026-12-01.md)
