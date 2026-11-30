---
doc_id: DOC-41
title: G4 安全验收判据（2026-11-30 预注册，未采样）
category: 质量
version: 1.0
status: 有效（判据已预注册；验收未执行；不得据此宣布通过）
owner: 架构组 / 项目所有者
updated: 2026-11-30
---

# G4 安全验收判据（预注册）

> G4 第一句是「**安全测试全通过**」（[TEST §6](TEST.md)），对应的攻击面清单在
> [TEST §5 故障注入清单](TEST.md)。本文件把这句话展开成**可判定、可归档、采样前锁定**的
> 判据，机读版本在 [`tests/fixtures/security-acceptance.toml`](../../tests/fixtures/security-acceptance.toml)
> （sha256 `5591ead3d77f439c4aff25fd545667fdeece2d35006946531b9ea19d6d6699d6`，
> `.gitattributes` 显式 `-text`）。
>
> **判据预注册 ≠ 通过。** 截至本文件写入时，**S-2 未实现、S-1 的黑名单不执行、S-5 无 harness**，
> 因此 G4 第一句**当前不可宣布通过**。本文件不产生任何 pass，也不改门禁机器字段
> （`g2_claim` / `s6_status` / `evidence_valid_for_pass` / `auto_pass` / `runtime_verified` /
> `counts_toward_nfr02` 全部原样）。

## 1. 为什么先写判据再测

G4 的前两句（安全、公测 KPI）都属于「**采完数据再定合格线**就必然失真」的类型：
投毒丢包率、洪泛下的 RSS、越限拒绝顺序，随便哪个阈值都能在事后调到「刚好通过」。
所以顺序固定为：**先锁判据 sha → 再采样 → 再人工回填**，与 R-02 的做法一致。

三条继承自 R-02 的纪律：

1. 判定默认重复 3 次，**任一次失败即 FAIL**，不许取最好一次；
2. **组件级单测只算组件级证据**，不能替代 e2e，报告里必须标明层级；
3. 缺实现记 `blocked_by_implementation`，**不得**写成 pass，也不得用「未观察到问题」代替。

## 2. 事实基础：现有能力盘点

写判据前先盘清「哪些已经能测、哪些连实现都没有」。结论按代码现状（不是按文档承诺）：

| 能力 | 实现位置 | 现状 | 对判据的影响 |
| :--- | :--- | :--- | :--- |
| 唤醒帧校验（版本 / 时间窗 / challenge / nonce 去重 / 字段集） | `cr-wake::validate_req` | **已实现**，顺序固定，单测覆盖重放 | S-4 可测；缺「同 nonce 换 file_hash」用例 |
| FR-15 五阈值准入（hot→peers→bandwidth→rss→cpu） | `coldrevived::hot_admission` | **已实现**固定优先序，读不到 RSS/CPU 时不判定并标 unavailable | S-6 可测；缺 e2e 逐层 |
| 控制面按 IP 限流（429 + `retry_after_ms`，`max_ips=4096` 表满拒新 IP） | `coldrevived::ratelimit` | **已实现**，默认关闭（不给 `api.rate_per_sec` 就不建桶），有 burst / per-ip / 表满单测 | S-7 可测；缺「换路径绕过」e2e |
| 公共 DHT 宣告闸门（默认关 / 分钟窗口 4 / 日上限 200 / 审计环形 16 / kill 立即生效） | `cr-dht::public_gate` + `coldrevived` 接线 | **已实现**，窗口滚动与公共地址分类有单测 | S-3 的 killed/disabled 可零发包 e2e；窗口/日上限只能组件级 |
| DHT 报文解析抗 DoS（深度上限、长度溢出、非规范编码拒绝） | `cr-dht::{bencode,krpc,node}` | **已实现**，含伪造 token 拒绝 | 作为 S-3 的组件级前置，不单列判据 |
| 中继侧每连接速率上限 / IP 上限 / IP 黑名单 | `cr-nat::relay_server` | **已实现**，`rate_limited` / `ip_cap_rejected` / `blacklisted` 计数有测试 | S-5 的旁证，不替代本机洪泛 |
| 节点黑名单**执行** | `NodeState.blacklist` | **只写不读**：只有故障注入场景会 insert 并立刻 clear，唤醒路径从不查 | **S-1 阻断** |
| 信誉评分 | `cr-reputation` | **骨架**：`score()` 恒 `None`、`enabled()` 恒 `false`、`REPUTATION_STATUS=not_implemented` | **S-2 阻断** |
| 洪泛 harness | 仅 `coldrevive-relaybench flood_connections` | **无本机（daemon）洪泛用例**，无 1 Hz RSS 采样流 | **S-5 无 harness** |
| 日志脱敏抽样 | — | **无判据、无脚本** | S-8 第三条待补 |

> 特别提醒：T0 的 21/21 PASS 里有 6 条覆盖安全场景（T0-13～T0-18），但那是**单机回环工程验收**，
> 不等于 G4 安全通过——它既没有重复 3 次，也没有洪泛与资源越限，更没有黑名单执行。

## 3. 判据总表

| ID | 威胁 | 核心观测 | 现状 |
| :--- | :--- | :--- | :--- |
| **S-1** | 伪造种子 / 哈希不符 | `HASH_MISMATCH` + 无状态跃迁 + **该 peer 后续唤醒被拒** | `partial_blocked`（黑名单不执行） |
| **S-2** | 投毒后无代价 | 可读信誉分且投毒后下降 | `blocked_by_implementation` |
| **S-3** | 索引污染（公共宣告刷量） | 关闭/ kill / 分钟窗口 / 日上限四类都必须带明确 reason；审计条数守恒 | `ready_component_level` |
| **S-4** | 唤醒重放 | 同 nonce 二发必拒 + 无重复激活 + 换 file_hash 也拒 + 时间窗外拒 | `partial` |
| **S-5** | 唤醒洪泛 | 200 pps × 60 s 下 12/12 合法唤醒成功、RSS ≤ 200 MiB、不退出 | `needs_harness` |
| **S-6** | 内存 / 带宽越限 | 五个 limit 逐层触发且 `limit_name` 正确；幂等不误拒；读不到不当 0 | `partial` |
| **S-7** | 控制面暴露 / TLS 降级 | 非回环缺 secret 启动失败；https 被拒；三路径共用限流器 | `partial` |
| **S-8** | 隐私越界 / 存在性泄露 | `REJECT_NOT_FOUND` 且字段集恰 4 个；空共享目录零发布；日志脱敏 | `partial` |

## 4. 逐条判据要点

完整阈值与观测项见机读判据文件，这里只记**判定口径与坑**。

**S-1**：三条必须同时成立。第三条是新增要求——拉黑必须**在唤醒路径生效**，因为当前
`blacklist` 只在故障注入里被写、被清，从不出现在裁决里；补实现时要新增拒绝码并写进
PROTO，不能复用 `REJECT_NOT_FOUND`（那会让「已拉黑」与「不存在」混为一谈）。

**S-2**：这条**现在只能记阻断**。`ReputationLedger` 只记事件计数、`score()` 恒 `None`，
把计数当分数就是假实现。G4 宣布通过前必须先有 W4.2 的评分规则、衰减与持久化，
以及 `/health` 的可读暴露。

**S-3**：窗口/日上限的 e2e 需要真发包，本轮**不做**，只用组件级单测，并在报告里写明
「组件级，非公网 e2e」。killed / disabled 两条是纯本地判定，可零发包验证，必须做。
**不得**把「闸门生效」写成「索引污染已被防住」——前者是配额，后者是网络行为。

**S-4**：`validate_req` 的顺序是版本 → 时间窗 → challenge → nonce 去重 → 字段集，
所以时间窗外的帧会先被 `REJECT_VERSION` 拦下，判据必须按这个顺序写，不能要求它报
`REJECT_BAD_CHALLENGE`。补「同 nonce 换 file_hash」用例时不要改协议。

**S-5**：唯一需要新建 harness 的一条。规模取 200 pps（与中继默认 `rate_per_sec=200` 同量级）、
60 s、11 个源（1 真 + 10 伪造），共 12 000 帧；期间每 5 s 打一次合法唤醒。
RSS 1 Hz 采样，硬限取 `limits.max_rss_mb=200`。三个必测：合法流量不被误伤、
拒绝必带 reason（不是超时）、结束后 60 s 内恢复。

**S-6**：五条 limit 各自单独设到「必然触发」，断言 `limit_name` 而不是只看「被拒了」。
两个反直觉点必须测：**已在 HOT 的条目重复唤醒不得被拒**（幂等）；**读不到 RSS/CPU 时该条
不参与判定**并标 unavailable——把读不到当 0 会让阈值假生效。

**S-7**：三路径（`/cli`、`/jsonrpc`、`/inject`）走同一 `handle_conn`，所以「换路径绕过」
应该失败；要断言 429 + `retry_after_ms`，而不是「连接被重置」。限流默认关闭，测试必须显式
配 `api.rate_per_sec`。

**S-8**：字段集判据沿用 T0-14 的口径（拒绝帧只应有 `v/type/trace_id/status`）。第三条
日志抽样是新增项：抽 200 行断言不含绝对路径与样本文件名——R-14 的红线是「共享目录外文件
不得被发布」，日志泄露同样是泄露。

## 5. 证据与归档

- 每条判据一份 JSON：观测值、命令、退出码、二进制 sha256、时间戳；
- S-5 另附 1 Hz RSS/CPU 原始流（JSONL），不得只留汇总；
- 目录 `tests/ARCHIVE/evidence/g4-security-<UTC>/`，`MANIFEST.json` 逐文件 sha256；
- 归档前登记 `tests/ARCHIVE/evidence/.gitattributes` 为 `-text`，否则 `core.autocrlf`
  会让 sha 不可复现；
- 台账写 `tests/ARCHIVE/TEST-RUNS-YYYY-MM-DD.md`；FAIL / BLOCKED 同样归档。

## 6. 当前结论（2026-11-30）

**G4 第一句不可宣布通过。** 两条硬阻断：

1. **S-2 信誉未实现** —— 不是「没测」，是代码里就没有评分；
2. **S-1 黑名单不执行** —— 记了账但不拦截，等于没有拉黑。

一条工具缺口：**S-5 无 harness**。其余 S-3/S-4/S-6/S-7/S-8 是「有实现、缺逐层 e2e」，
补齐后即可采样。

## 7. 建议执行顺序

1. **补实现**：S-1 黑名单裁决（含新拒绝码 + PROTO 更新）；S-2 信誉最小模型（评分 + 衰减 +
   `/health` 暴露）。这两项是 M4 的 W4.2 交付物，不是测试脚本能绕过的。
2. **补 harness**：S-5 灌包 + 1 Hz 采样 + 合法流量探针；S-6 逐层 limit 注入；
   S-7 三路径限流；S-8 日志抽样。
3. **采样**：按本判据 sha 跑 S-1～S-8 各 3 次，逐条归档，人工回填。
4. **回填**：只有全部 pass 且无 `blocked_by_implementation`，才可在 G4 记录里写
   「安全测试全通过」；否则如实写未通过项。

## 8. 措辞红线

- 不得写「安全测试全通过 / G4 已通过」——本文件只是判据；
- 不得写「抗污染能力已验证」——S-3 只证明配额与闸门生效；
- 不得写「信誉机制有效」——S-2 未实现；
- 不得用 T0 的 21/21 代替安全验收；
- 组件级单测结论必须标层级，不得与 e2e 混写。

## 相关文档

- [TEST §5 故障注入清单 / §6 质量门禁](TEST.md)
- [RISK R-02 / R-11 / R-14](../05-quality/RISK.md)
- [DOC-40 待决事项（R-02、法务、公测 KPI、G2、macOS）](../06-plan/OWNER-DECISIONS-2026-11-30.md)
- [DOC-38 M4 范围（G4 三句展开）](../06-plan/M4-SCOPE-2026-11-28.md)
- 机读判据：[`tests/fixtures/security-acceptance.toml`](../../tests/fixtures/security-acceptance.toml)
