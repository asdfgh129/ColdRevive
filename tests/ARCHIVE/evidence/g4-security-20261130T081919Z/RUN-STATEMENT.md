# G4 安全验收运行记录（2026-11-30）

> 本文件是**证据说明**，不是通过结论。机器只输出观测值；下表「判定」由实验执行人按
> [DOC-41](../../../docs/05-quality/SECURITY-ACCEPTANCE-2026-11-30.md) 的判据逐条回填。
> **G4 第一句仍不得宣布通过**：S-6 有两层（`max_peers` / `max_upload_bytes_per_sec`）
> 本轮无法强制触发，按判据「五层各跑一次」S-6 **不成立**。

## 1. 运行身份

| 项 | 值 |
| :--- | :--- |
| 判据文件 | `tests/fixtures/security-acceptance.toml` |
| 判据版本 | `g4-security-acceptance-v2` |
| 判据 sha256 | `a1ad7c189586836ffb4c9c2d32cc74585076540253bc1c6933cdfdbb35880065` |
| harness | `tests/e2e/g4/security_accept.py`，sha256 `0dc0e3e6422b8a87d32421e0fa67384768f43fa0963a25383ef31a6bb4fd784f` |
| 被测二进制 | `target/debug/coldrevived.exe`（`cargo build --offline -p coldrevived`，`CARGO_INCREMENTAL=0`） |
| 二进制 sha256 | `2e1dd800cbd49e2e1e6d8a8ce25c83bc34edc91de90ee8d496612df4221233f2`（三轮一致） |
| 平台 | Windows 11 10.0.26200（win32），Python 3.13.14 |
| 轮次 | 3 轮（08:30:38Z / 08:31:48Z / 08:32:58Z），每轮 S-1～S-8 全跑；任一轮失败即整体不成立 |
| 报告覆盖说明 | 目录内报告为最终 harness + 最终二进制的重跑结果；16:19 首版（二进制 `8332587…`，差异仅一处 `#[cfg(test)]` 断言）已覆盖，不入库 |
| 端口 | 全部 127.0.0.1；DHT 用例 `bootstrap: []` |

## 2. 逐轮观测（机器值，未加工）

| 判据 | 第 1 轮 | 第 2 轮 | 第 3 轮 | 判定（人工回填） |
| :--- | :--- | :--- | :--- | :--- |
| S-1 伪造种子 / 哈希不符 | 9/9 | 9/9 | 9/9 | **pass** |
| S-2 信誉扣分 | 8/8 | 8/8 | 8/8 | **pass**（`minimal_model_v1`） |
| S-3 公共宣告闸门 | 11/11 | 11/11 | 11/11 | **pass**（窗口/日上限为组件级，另附 `component-tests.txt`） |
| S-4 重放 | 5/5 | 5/5 | 5/5 | **pass** |
| S-5 洪泛 | 5/5 | 5/5 | 5/5 | **pass** |
| S-6 资源越限降级链 | 4/4 | 4/4 | 4/4 | **不成立（partial）**：五层只强制了 3 层 |
| S-7 控制面 | 6/6 | 6/6 | 6/6 | **pass**（限流表满为组件级） |
| S-8 隐私 | 7/7 | 7/7 | 7/7 | **pass** |

「9/9」= harness 输出的观测项里成立的数量；它**不是**判据结论。判据结论按上表最右列，
依据是本文件 §3 的具体数值与 DOC-41 的判据原文。

## 3. 关键实测值

- **S-1**：`reject.code=HASH_MISMATCH`；本端 `blacklist` 立即含对端且 `sent=false` 拒绝后续唤醒；
  服务端对被拉黑来源回 `REJECT_BLACKLISTED`，拒绝帧字段恰为 `{v,type,trace_id,status}`，
  且此时持有者 `transitions` 前后相同（不推进状态机）；`blacklist-clear` 后同一帧恢复 `OK`。
  信誉分 100 → 60（`hash_mismatch` 权重 40）。
- **S-2**：`/health.reputation.status=minimal_model_v1`、`enforcement=false`、`lowest_score=60`、
  `load_errors=0`；工作目录 `reputation-B.tsv` 含真实事件行（持久化生效）。
- **S-3**：`announce_public=false` 时 `announce-on` 被拒（`note=拒绝恢复…`，审计 `refused=disabled`）；
  授权后 `announce-off` 立即 `killed=true`，`/health` 同帧可见，`announce-on` 可恢复；
  审计环形 ≤ 16，announce 决策条目数 = `sent_total + refused_total`，kill/revive 作为 action 条目单列。
  两轮均 `public_announce.sent=0`、`dht.requests=0`（`bootstrap` 为空，零公网包）。
- **S-4**：同 nonce 原样重放、同 nonce 换 `file_hash` 且**重算** challenge、时间窗外、版本 2
  四种帧全部被拒（前三者 `REJECT_BAD_CHALLENGE`，后者 `REJECT_VERSION`）。
- **S-5**：11 个源地址（127.0.0.1 + 127.0.0.11–20），**12 000 帧 / 60 s / 200 pps**；
  洪泛期 12/12 合法唤醒 `OK`（11–20 ms），无超时；RSS 1 Hz 采样峰值 **20.12 / 20.12 / 20.10 MiB**
  （上限 200 MiB）；进程存活，洪泛后补发唤醒 `OK`。
- **S-6**：`max_hot_seeds`（第二文件 `limit_name=max_hot_seeds`，`current=1`）、
  `max_rss_mb`（`limit=1` 时被拒）、`max_seeding_cpu_millipct`（负载后 `current≈7.9–15.6k`
  千分百分点，被拒）三层真实触发；已在 HOT 的条目重复唤醒返回 `OK`（幂等）。
  **`max_peers` 与 `max_upload_bytes_per_sec` 未强制**：回环手工 BT 握手未被引擎记为对端
  （`reply 0 B`、`peers` 保持 0），8 KiB 样本也造不出稳定上传速率。
- **S-7**：`rate_per_sec=1, burst=1` 时 `/cli` 200 → `/jsonrpc` 429 → `/inject` 429，
  两处 429 均带 `retry_after_ms` 与 `reason=rate_limited`；`/health` 不受限流；
  `--bind 0.0.0.0` 且无 `rpc_secret` 时退出码 2，错误信息含 `rpc_secret`。
- **S-8**：索引外 hash → `REJECT_NOT_FOUND`，字段恰 4 个；`inspect keys` 的条目 key 并集
  与 `inspect kad` 的发布集合**逐元素相等**；日志抽样 200 行（构造 220+ 行）不含绝对路径
  与样本文件名（`<path>` / `<dir>` / `<file:xxxxxxxx>` 占位）。

## 4. 这一轮没能证明的

1. **S-6 两层未强制**：`max_peers`、`max_upload_bytes_per_sec`。需要在有真实 BT 对端与
   真实上传流量的环境（221/222 双机或真实下载）复跑；在此之前 S-6 **不得判 pass**。
2. **S-3 窗口/日上限只有组件级证据**：`minute_window_limits_and_rolls_over`、
   `daily_cap_survives_minute_rollover` 是单测，不是公网 e2e；不得写成「索引污染已防住」。
3. **S-7 表满（max_ips=4096）只有组件级**：`ip_table_is_bounded`。
4. **S-5 是回环洪泛**：11 个源是同一主机的回环地址，不是 11 台外部主机；结论只覆盖
   「本机 UDP 灌包不把进程打挂」，不覆盖公网 DDoS。
5. **信誉分不参与准入**：`ENFORCEMENT=false`，本轮只证明「可读、会降」，不证明「会拦」。

## 5. 口径红线（本轮遵守）

- 不改任何门禁机器字段：`g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、
  `auto_pass=false`、`runtime_verified=false`、`counts_toward_nfr02=false` 全部原样；
- 不写「安全测试全通过 / G4 已通过」；S-6 明确记为不成立；
- 不写「抗污染能力已验证」；不写「信誉机制有效」；
- 组件级结论已标层级，未与 e2e 混写。

## 6. 回归

同一二进制源码树的 workspace 全量回归（`CARGO_INCREMENTAL=0 cargo test --workspace --offline
-- --test-threads=1`）：**597 passed / 0 failed / 3 ignored**（`regression-workspace-20261130.log`）。
较 v2.4.185 的 587 增 10 条，全部是本轮新增：`cr-wake` +2、`cr-reputation` +3、
`coldrevived` 黑名单 +2 / `logredact` +1，其余为既有用例。历史 flaky
`cr-ed2k::server_satisfies_amule_style_sliding_window` 本轮未复现失败，**不代表已修**。

## 7. 复现

```bash
CARGO_INCREMENTAL=0 cargo build --offline -p coldrevived
python tests/e2e/g4/security_accept.py --case all --round 1
python tests/e2e/g4/security_accept.py --case all --round 2
python tests/e2e/g4/security_accept.py --case all --round 3
CARGO_INCREMENTAL=0 cargo test --offline -p cr-dht public_gate
CARGO_INCREMENTAL=0 cargo test --offline -p coldrevived ratelimit
```

脚本只写 `tests/e2e/g4/reports/`，不写归档、不改文档、不碰 `spikes.json`。
