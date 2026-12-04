# K-03 干净 72 h soak 窗口收口观测

- 日期：2026-12-04（北京时间 23:00 后收口）
- 来源：221 上 `k03-soak-v2` 单元已结束，`ActiveState=inactive`、
  `SubState=dead`、`ExecMainStatus=0`；`report.json` 与 `samples.jsonl`
  由该机真实文件回传，未重新运行采样、未合成数据。
- 判据文档：`docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md` v1.0，
  sha256 `25630fb3082866346ac363f96703baeb2a1b8680e61fd34d9756552e7bd1df50`（未改）。
- 真实观测：
  - `window_complete=true`，`sample_count=259041`（与 samples.jsonl 行数一致）；
  - `gaps_gt_2s=0`，`max_gap_sec=0.0`，`read_ms_max=95.288`；
  - `rss_max_bytes=99053568`（< 100 MB），`unavailable_rss=0`；
  - `rss_first12h_mean_bytes=98868785.3766077`，
    `rss_last12h_mean_bytes=98973288.52414687`，增长 `104503.1475391686` B（< 5 MB）；
  - `open_fds_first=10011`，`open_fds_last=10011`（末值不大于初值），
    `unavailable_fds=0`；
  - `crashes=0`。
- 结论边界：上述数值型观测均在判据阈值内，但报告自带
  `verdict=observation_only: no pass/fail assigned by this tool`。本记录只归档真实观测，
  不写 G4 第二句达标，不改六个门禁机器字段
  （`g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、
  `auto_pass=false`、`runtime_verified=false`、`counts_toward_nfr02=false`），
  人工结论另记。
