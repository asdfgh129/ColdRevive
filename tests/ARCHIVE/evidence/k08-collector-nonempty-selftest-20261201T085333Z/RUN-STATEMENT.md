# K-08 采集链非空事件自检（本地受控 self-wake）

- suite: K-08
- batch: `k08-collector-nonempty-selftest-20261201T085333Z`
- snapshot UTC: 2026-12-01T08:53:33Z
- conclusion scope: **证明同意采集端在真实唤醒成功后能把非 `none-observed` 路径写入脱敏 JSONL；仅作量具自检，不是 K-08 结论，不判 pass**

## 判据与边界

- K-08 判据沿用 `docs/06-plan/PUBLIC-BETA-KPI-2026-12-01-v12.md`（DOC-48 v1.2），sha256
  `ba53d50857cac935b107c1aaaff347543b195280f9a5c9520e93d56b456891a5`；窗口 72 h，不设数值合格率。
- 六个门禁机器字段零改动：`g2_claim=true`、`s6_status=not_run`、
  `evidence_valid_for_pass=false`、`auto_pass=false`、`runtime_verified=false`、
  `counts_toward_nfr02=false`。
- 本轮在 **222** 上另起一个临时 `SELFTEST` 守护进程，配置 `nat.enabled=true` 与
  `beta_telemetry.consent=true`；`api.rpc_secret` 和 `node_salt` 本地生成、本地保管，
  证据只保留 `config.redacted.json`，两者均以 `REDACTED` 替换。
- 真实动作是同一台主机上的 UDP 私网自唤醒（`private-lan`），经 ADR-016 词表归一为
  `punched-direct`。**不是跨 NAT 打洞、不是公网可达性、不是成功率证据；不写回任何
  BETA-P01～P05 节点，也不代替它们 72 h 窗口内的真实运行数据。**
- 221/K-03 soak 与 221/P02 均未触碰；临时进程采集完证据后已停止
  （`systemctl is-active cr-k08-selftest` = `inactive`）。

## 操作与观测

1. 以 P03 同一 commit 的二进制在 `/opt/cr-k08-selftest/` 启一个临时节点
   （`--node-id SELFTEST --bind 0.0.0.0 --self-host 192.168.1.222`，HTTP 18910 /
   wake UDP 18911 / BT 18912），使用 systemd transient unit `cr-k08-selftest`。
2. `/cli index` 真实索引 36 B 样本；`file_hash`
   `546e0151960a88d3dd093fa1c130d3a12210efbec39aecf4ffcf71955e748f6e`，
   `indexed=true`、`already_known=true`、`error=""`。
3. `GET /nat/advertise` 取回本节点通告（仅 1 个私网端点），再 `/cli nat peer <file>` 装载；
   返回 `ok=true`、`endpoints=1`、`bt_external=false`。
4. `/cli nat wake <file_hash> <infohash> private-lan` 真实发送并收到唤醒应答：
   `ok=true`、`path=private-lan`、`ack_status=OK`。
5. 等过一个 60 s 事件周期后，`events.jsonl` 共 2 行：

   ```json
   {"consent":true,"node_hash":"20809e623cae23d1","day":1,"environment":"selftest","path":"none-observed","failure_reason":""}
   {"consent":true,"node_hash":"20809e623cae23d1","day":1,"environment":"selftest","path":"punched-direct","failure_reason":""}
   ```

   首行为启动时观测，第二行为唤醒成功后的周期事件；`node_hash` 为加盐不可逆派生，
   无 IP / 端口 / 文件名 / `node_salt` / `rpc_secret`。

## 结论

采集端可在明示同意下，把真实成功路径从 `none-observed` 推进到 ADR-016 的
`punched-direct` 书写，并按时写出脱敏事件。修的是量具可信度缺口；
**K-08 仍 `not_verified`**，72 h 窗口未满，最终是否 pass 仍由所有者在收口后决定。
