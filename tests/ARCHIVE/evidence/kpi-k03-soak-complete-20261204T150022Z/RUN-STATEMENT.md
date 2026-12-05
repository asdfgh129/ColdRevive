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

## 恢复后验收结论（人工记录，2026-12-05 08:54 +08）

2026-12-05 恢复后复核未重新采样、未合成数据，归档 `report.json` 的
`verdict=observation_only: no pass/fail assigned by this tool` 与六个门禁机器字段全部原样保留；
人工验收结论另记：221 上 `k03-soak-v2` 单元 inactive/dead、`ExecMainStatus=0`，报告
`window_complete=true`，`sample_count=259041` 与 samples.jsonl 行数一致，`gaps_gt_2s=0`、
`max_gap_sec=0.0`、`read_ms_max=95.288 ms`，`rss_max=99053568 B`（低于 100 MB 判据与
200 MB 硬上限），末 12 h 均值仅比首 12 h 高 `104503 B`（低于 5 MB），`unavailable_rss=0`、
`open_fds 10011→10011`、`unavailable_fds=0`、`crashes=0`；三个证据文件 sha256 与 MANIFEST
一致、判据文档 sha256 `25630fb3…1df50` 未变、`python3 scripts/build_docs.py --check` 通过
（77 份 Markdown），提交 `6768c9f` 已 push 到 origin/main。上述数值判据均在阈值内，
但工具 verdict 仍为 observation_only，工具与代理均不判 pass，不写 G4 第二句达标，K-08 不受影响。
