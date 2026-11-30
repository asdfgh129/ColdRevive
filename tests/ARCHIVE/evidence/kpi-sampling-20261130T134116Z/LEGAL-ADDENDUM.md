# 法务结案补充记录（2026-11-30 22:01+08:00）

> 本文件是 `kpi-sampling-20261130T134116Z` 证据包的**补充记录**，不改写原有
> `RUN-STATEMENT.md` / 三份采样报告（它们的 sha 已写入 MANIFEST）。
> 只登记所有者的决定与边界，不产生任何测试 pass 结论，不改六个门禁机器字段。

## 1. 原始陈述与追加决定

| 时间 | 事件 | 载体 |
| :--- | :--- | :--- |
| 2026-11-30 21:39+08:00 | 所有者陈述「法务书面意见为同意」 | 对话书面记录；当时登记为「待书面归档的转述」，见原 `RUN-STATEMENT.md` §法务 |
| 2026-11-30 22:01+08:00 | 所有者明确「直接作为『书面意见』结案」 | 同一对话；落点为 [DOC-40 决定 2 ⑧](../../../../docs/06-plan/OWNER-DECISIONS-2026-11-30.md) 与 [LEGAL-REVIEW §5.1](../../../../docs/07-operations/LEGAL-REVIEW.md) |

## 2. 按决定同步的字段

- `tests/spikes/spikes.json` 的 S8：
  `legal_review.status=owner_accepted_as_written_opinion`、
  `written_opinion_received=true`、`resolution=reviewed`（附 `resolution_note`）、
  `third_party_counsel_document=false`、`owner_risk_acceptance=true`；
  `evidence` 追加本文件路径与决定单路径。
- [RISK R-11](../../../../docs/05-quality/RISK.md) 记为「所有者书面结案（残余风险自担）」，
  出现实际合规争议即重开。
- G4 第三句按所有者决定记为结案；**G4 三句整体仍不可宣布通过**，
  因为公测 KPI 采样未完成（K-01 `not_verified`，K-03～K-08 未采）。

## 3. 不得省略的边界

- 意见载体是**所有者的书面陈述与结案决定**，不是外部律师/律所出具的法律意见。
- 没有意见编号、出具人/机构、L1～L6 逐项结论与条件、辖区或版本覆盖范围。
- 可写「法务分句按所有者决定结案」；**不得**写「已取得第三方书面法律意见」
  或「L1～L6 已获法律认可」。
- 若日后补到真实律师意见，须逐条比对并保留本记录；结论不利时按真实结论整改，
  不得因已有结案而忽略。

## 4. 未改动项

- 六个门禁机器字段零改动：`g2_claim=true`、`s6_status=not_run`、
  `evidence_valid_for_pass=false`、`auto_pass=false`、`runtime_verified=false`、
  `counts_toward_nfr02=false`。
- 本证据包的 T0/T1/K-06 报告与 RUN-STATEMENT 原样保留，MANIFEST 只新增本文件哈希。
