# R-02 v6 公网双轨重采执行说明（2026-11-30）

## 授权与判据
- 授权：DOC-35 决定 6（公网 KAD 发布）+ 决定 7=C（突破 G0 sample_size 上限做全量双轨）
  + 决定 8（所有者确认法务材料包 L1–L6，非书面法律意见）+ DOC-39 决定 9=A（不关闭 R-02，补能力后重采）
  + 2026-11-30 所有者指令「先按 v6 判据重采一版，把运营期 ACK 和命中补上」。
- 判据：`r02-operational-rate-v6`，sha256
  `5da53ea0d9fbe7e8f67aadd51c91d1fa1d9ac23094c388d046a78c60594adf93`，
  采样前预注册并提交 `ec80c30ddb702126f2bc90d1405789e90bf1349c`，随后才发公网包。
- 工具：`tests/spikes/s2/r02_run.py` + `kad-mini r02-live`；CLI selftest 53/53、
  cargo 21/21；wrapper dry-run 五步全过、0 公网包。二进制 sha256 见 MANIFEST。
- bootstrap：`bootstrap.targets.20261128.json`（20 个公网 IPv4，采样时 36.59 h < 48 h）。

## 本轮做法（v6 相对 v5 的变化）
- v5 已证明 0x43/0x44 帧编码、`PUBLISH_RES` 回显校验与 `SEARCH_RES` 命中解析可用；
  运营期 24 key 全静默的差别在 Key 与接收端当前 KadID 的距离不在
  `SEARCHTOLERANCE(2^24)` 责任区，不是探针能力缺陷。
- v6 把运营期 Key 改为：分配 peer 的 `BOOTSTRAP_RES.self_id` XOR 确定性低 64 位偏移
  （关键词 `0x9E3779B97F4A7C15`，源轨 `0xBF58476D1CE4E5B9`，`top32` 距离 0）；
  分配 peer 在对照阶段注入共享路由池，双轨均置 fanout 首位；其余目标仍为最近的
  已验证 in-zone 联系人。分配目标为判据预注册的两个 peer，按 `seq % 2` 轮转。
- 预注册门槛：`min_operational_ack_hit_keys=12`，同一 key 必须同时拿到分配 peer 的
  两轨 ACK 与该 peer 的 SEARCH 命中；v5 对照阈值原样保留，v4 阈值只作观测字段。

## 实测结果（逐包证据见 raw_packets.jsonl）
- 24/24 key 完成，**399.7929 s < 900 s**，外层 930 s 未触发，probe exit=0。
- 正向对照 2/2 peer：live KadID 刷新 + 0x43 ACK + 0x44 ACK + 0x33 命中全成立。
- 运营期三桶 **0 / 0 / 24**；`operational_ack_hit_keys=24 >= 12`，每一条 key 的
  `assigned_keyword_ack`、`assigned_source_ack`、`assigned_search_hit` 均为 true，
  ACK/命中 peer 与 `assigned_peer` 一致。共 52 条 `PUBLISH_RES`（4 对照 + 48 运营）
  与 26 条 `SEARCH_RES`（2 对照 + 24 运营）。
- 机器 verdict：`inconclusive_environment_blocked`。原因是预注册的
  `min_distinct_nodes=10` 未达（实测 `distinct_nodes=6`）：v6 刻意把运营目标集中在
  两个可响应 peer（另 4 个 in-zone 联系人），与 v5「随机 key 扩散到多节点」的节点数
  口径不相容。**这是 v6 语料设计与旧前置条件的口径错配，不是公网环境阻塞的证据**；
  按「不得事后改判据解释数据」原样保留，不用它判 pass，也不把它改写成别的 verdict。
- `warning_threshold_exceeded=false` 与第二桶 0 只是机械布尔，不能写成公网不拒绝。
  v6 的 ACK/命中只证明**预注册 peer 的端到端协议闭环**，不证明公网普遍可发现、
  不证明索引层接纳、不报成功率／可达率（ADR-012）。

## 门禁与结论边界
- 六项门禁机器字段原样：
  `g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、`auto_pass=false`、
  `runtime_verified=false`（EX-1 公平性仍 FAIL 78/80）、`counts_toward_nfr02=false`。
- **R-02 保持开放，`status` 仍 `prepared`；不判 pass、不关闭风险。**
- v2/v3/v4/v5 的结论未被 v6 回写；若要让节点数前置条件也达标，必须另立 v7
  判据与新 sha 重采，不能调 v6 阈值解释本轮数据。

逐 key：`per_key.jsonl`（24 行，每行 fsync）；对照：`control.jsonl`（2 行）；
逐包：`raw_packets.jsonl`（450 行，send/recv 全记录）；完整性：`MANIFEST.json` 逐文件 sha256。
