# R-02 v7 公网双轨重采执行说明（2026-11-30）

## 授权与判据
- 授权：DOC-35 决定 6（公网 KAD 发布）+ 决定 7=C（突破 G0 sample_size 上限做全量双轨）
  + 决定 8（所有者确认法务材料包 L1–L6，非书面法律意见）+ DOC-39 决定 9=A（不关闭 R-02）
  + 2026-11-30 所有者指令「按 v7 判据重采一版，新 SHA 也一起定下来」。
- 判据：`r02-operational-rate-v7`，sha256
  `754514485395e15d5640c1cc95f7949ea2c75a482352cf27ad63632e1a597f8c`，
  采样前预注册并提交 `f68dc5e97bced23ece42cf350064dcc7cab419ee`，随后才发公网包。
- 工具：`tests/spikes/s2/r02_run.py` + `kad-mini r02-live`；cargo 21/21、
  CLI selftest 53/53；wrapper dry-run 五步全过、0 公网包。二进制 sha256 见 MANIFEST。
- bootstrap：`bootstrap.targets.20261128.json`（20 个公网 IPv4，采样时 42.37 h < 48 h）。

## v7 修的是什么
- v6 运营期已拿到 24/24 分配 peer 两轨 ACK + SEARCH 命中，运营期闭环 24 ≥ 12 达标；
  但单一 `min_distinct_nodes=10` 被套在「发布目标公网 IP 数」上，而 v6 分配区语料
  刻意集中在 2 个 peer（实际 6 个目标 IP），机器 verdict 因此误判
  `inconclusive_environment_blocked`。
- v7 在采样前把两个问题拆成两条判据：
  - `min_distinct_publish_targets=2`：发布目标公网 IP 下限，度量语料集中度；
  - `min_distinct_verified_pool_nodes=10`：bootstrap 与收敛过程中**真实回过包**的
    公网 IP 去重数，度量环境广度；**阈值 10 不降**。
  两者均由判据文件传入，探针不再硬编码 10；summary 同时输出两个数，禁止混用。
- 语料加 v7 salt `0x7637`，运营期 key 仍为分配 peer live KadID 的低 64 位偏移
  （双轨 top32 距离 0），与 v6 已发布的 48 个键不重合。

## 实测结果（逐包证据见 raw_packets.jsonl）
- 24/24 key 完成，**381.5343 s < 900 s**，外层 930 s 未触发，probe exit=0。
- 正向对照 2/2 peer：live KadID 刷新 + 0x43 ACK + 0x44 ACK + 0x33 命中全成立。
- 运营期三桶 **0 / 0 / 24**；`operational_ack_hit_keys=24 >= 12`，24/24 key 的
  `assigned_keyword_ack`、`assigned_source_ack`、`assigned_search_hit` 全为 true，
  ACK/命中 peer 与 `assigned_peer` 一致。共 52 条 `PUBLISH_RES`（4 对照 + 48 运营）
  与 26 条 `SEARCH_RES`（2 对照 + 24 运营）。
- 节点数：`distinct_publish_targets=6 >= 2`，`distinct_verified_pool_nodes=32 >= 10`，
  两条前置条件均达标；`precondition_distinct_nodes_ok=true`。
- 机器 verdict：`no_rejection_warning`（第二桶 0/24 未触发 0.20 预警线）。
  **这只是机械布尔，不是 pass，也不是「公网不拒绝」或「索引层接纳」的结论。**
  v7 的 ACK/命中只证明预注册分配 peer 的端到端协议闭环，不证明公网普遍可发现，
  不报成功率／可达率（ADR-012）。

## 门禁与结论边界
- 六项门禁机器字段原样：
  `g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、`auto_pass=false`、
  `runtime_verified=false`（EX-1 公平性仍 FAIL 78/80）、`counts_toward_nfr02=false`。
- **R-02 保持开放，`status` 仍 `prepared`；不判 pass、不关闭风险。**
- v2/v3/v4/v5/v6 的结论未被 v7 回写；v6 的 `distinct_nodes=6` 不被改写成 v7 的 10。
- 若下一轮要回答「公网普遍接纳/拒绝率」，必须另立判据与抽样设计（随机/分层语料），
  不能把本轮分配区结果外推。

逐 key：`per_key.jsonl`（24 行，每行 fsync）；对照：`control.jsonl`（2 行）；
逐包：`raw_packets.jsonl`（333 行，send/recv 全记录）；完整性：`MANIFEST.json` 逐文件 sha256。
