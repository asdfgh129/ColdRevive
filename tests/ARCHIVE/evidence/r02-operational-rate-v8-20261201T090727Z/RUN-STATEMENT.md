# R-02 v8 真实公网采样运行记录

- suite: R-02
- batch: `r02-operational-rate-v8-20261201T090727Z`
- host: 222（`192.168.1.222`，Ubuntu 23.04 / glibc 2.37）
- criteria: `r02-operational-rate-v8`，sha256
  `6594a8724719539551d8f16ec80b2eb6151d886fde8b95518c465100934b5496`
- sampler git commit: `1cb7a657e5e94605607cac226f2f64db720e6da1`
  （采样代码状态；其后仅有文档提交，不改探针/判据）
- wrapper verdict: `EXECUTED_NEEDS_HUMAN_VERDICT`
- probe verdict: **`inconclusive_operational_capability`**
- conclusion scope: **观测结论；不判 R-02 pass，不关闭 R-02，不报成功率/可达率/普遍拒绝率**

## 执行身份与门禁

- 执行前只读门禁 `DRY_RUN_GATE_PASSED`：判据 sha 与 `spikes.json` 登记值一致，bootstrap
  20 个公网节点合法，门禁 `blockers=[]`，`public_kad_contacted=false`。
- 执行用 `--execute --attest`；所有者授权链为 DOC-35 决定 6/7=C、DOC-39 决定 9=A 与
  DOC-40 决定 1=A（2026-11-30 15:48「1决定选A」）。
- 六个门禁机器字段零改动：`g2_claim=true`、`s6_status=not_run`、
  `evidence_valid_for_pass=false`、`auto_pass=false`、`runtime_verified=false`、
  `counts_toward_nfr02=false`。

## 观测摘要

| 项 | 值 |
| :--- | :--- |
| 完成 key | 24 / 24 |
| 墙钟 | 726.40 s < 900 s 上限；未触帽、无外层超时 |
| 三桶（协议层 / 索引层 / 成功） | 24 / 0 / 0 |
| 有效样本 | 24 |
| 第二桶占比 | 0.000 < 0.20 预警线；**没有升级触发** |
| 正向能力对照 | keyword ACK 2/2、source ACK 2/2、SEARCH 命中 1/2；门槛 2/1/1 达标 |
| 逐目标 live ID 复核 | keyword 丢弃 3、source 丢弃 5；收敛后仍有已验证 in-zone 目标 |
| 发布目标公网 IP | 120（下限 2） |
| 已验证路由池公网 IP | 310（下限 10） |
| 随机语料同目标闭环 key | 0 / 24（下限 12，未达） |

逐 key 证据 `per_key.jsonl`（24 行）、逐包证据 `raw_packets.jsonl`（1048 行）、
对照 `control.jsonl`、原始 `summary.json` 与远端自动生成的 `MANIFEST.json` 一并归档。
`wrapper.json` 为本机从 222 回收的包装器输出，未写入远端自动清单，故在此单独说明。

## 判读与边界

- v8 已真正去掉 v6/v7 的「按预注册 peer live ID 派生 key + 置顶注入」：
  24 个 key 的语料与目标 KadID 无关，收敛后仍按 `BOOTSTRAP_RES.self_id` 逐目标复核；
  正向对照证明本轮帧编码、PUBLISH_RES 回显解析与 SEARCH_RES 解析可用。
- 本轮 **24/24 落入协议层桶、0 ACK / 0 命中**，能力强证达标但运营期闭环门槛未达，
  机器 verdict 为 `inconclusive_operational_capability`。这**不是**「公网不拒绝」，
  也**不是**「公共 KAD 把运营速率当污染」；第二桶为 0，不能据此关闭风险项。
- 1 个 key 因收敛后无已验证 in-zone keyword 目标被如实计入协议层桶，未猜测补目标。
- v2～v7 结论互不回写；v7 的构造性 ACK 不作为 v8 基线。
- 是否把 R-02 升级、受限关闭或继续采样，由所有者依据本证据人工回填；本文件只记观测。
