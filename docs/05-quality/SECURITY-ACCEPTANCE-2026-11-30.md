---
doc_id: DOC-41
title: G4 安全验收判据（2026-11-30 预注册，未采样）
category: 质量
version: 1.3
status: 有效（判据 v2 已锁定并采样；S-6 五层经双机补采齐全；G4 整体三句仍不可宣布通过）
owner: 架构组 / 项目所有者
updated: 2026-11-30
---

# G4 安全验收判据（预注册）

> G4 第一句是「**安全测试全通过**」（[TEST §6](TEST.md)），对应的攻击面清单在
> [TEST §5 故障注入清单](TEST.md)。本文件把这句话展开成**可判定、可归档、采样前锁定**的
> 判据，机读版本在 [`tests/fixtures/security-acceptance.toml`](../../tests/fixtures/security-acceptance.toml)
> （**v2**，sha256 `a1ad7c189586836ffb4c9c2d32cc74585076540253bc1c6933cdfdbb35880065`；
> v1 的 `5591ead3…` 留在 git 历史里，不作为本次采样判据。机读文件 `.gitattributes` 显式
> `-text`。）
>
> **判据预注册 ≠ 通过。** v2 写入时 S-1/S-2 的实现与 S-5 的 harness 已补齐；
> 结果见 [DOC-42](SECURITY-ACCEPTANCE-RESULTS-2026-11-30.md)：首轮七条成立、
> S-6 只强制三层；随后在同 sha 下用 221/222 双机补 `max_peers` 与
> `max_upload_bytes_per_sec` 各 3 轮，S-6 五层齐全。因此 G4 第一句的**测试证据已齐**，
> 但 G4 三句里公测 KPI 采样仍未完成（法务分句按所有者 22:01 决定结案、非第三方意见），
> **G4 整体不可宣布通过**。
> 本文件不产生任何 pass，也不改门禁机器字段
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
| 节点黑名单**执行** | `coldrevived::handle_udp_frame` | **已实现**（v2.4.186）：按来源 IP 在 `validate_req` 之前裁决，回 `REJECT_BLACKLISTED`，拒绝不推进状态机 | S-1 已采样 | 
| 信誉评分 | `cr-reputation` | **已实现最小模型**（v2.4.186）：`minimal_model_v1`，评分 + 7 天半衰期 + TSV 持久化 + `/health` 暴露；`enforcement=false` | S-2 已采样 |
| 洪泛 harness | `tests/e2e/g4/security_accept.py` | **已实现**：11 源地址 × 200 pps × 60 s = 12 000 帧，1 Hz RSS 流，合法探针 | S-5 已采样 |
| 日志脱敏抽样 | `coldrevived::logredact` + harness | **已实现**：路径/文件名占位替换；harness 采样最近 200 行 | S-8 已采样 |

> 特别提醒：T0 的 21/21 PASS 里有 6 条覆盖安全场景（T0-13～T0-18），但那是**单机回环工程验收**，
> 不等于 G4 安全通过——它既没有重复 3 次，也没有洪泛与资源越限，更没有黑名单执行。

## 3. 判据总表

| ID | 威胁 | 核心观测 | 现状 |
| :--- | :--- | :--- | :--- |
| **S-1** | 伪造种子 / 哈希不符 | `HASH_MISMATCH` + 拒绝帧不推进状态机 + **该 peer 后续唤醒被拒** | `pass`（3/3） |
| **S-2** | 投毒后无代价 | 可读信誉分且投毒后下降 | `pass`（3/3，不参与准入） |
| **S-3** | 索引污染（公共宣告刷量） | 关闭/ kill / 分钟窗口 / 日上限四类都必须带明确 reason；审计条数守恒 | `pass`（窗口/日上限组件级） |
| **S-4** | 唤醒重放 | 同 nonce 二发必拒 + 无重复激活 + 换 file_hash 也拒 + 时间窗外拒 | `pass`（3/3） |
| **S-5** | 唤醒洪泛 | 200 pps × 60 s 下 12/12 合法唤醒成功、RSS ≤ 200 MiB、不退出 | `pass`（3/3，峰值 20.1 MiB） |
| **S-6** | 内存 / 带宽越限 | 五个 limit 逐层触发且 `limit_name` 正确；幂等不误拒；读不到不当 0 | **成立**：首轮 3 层 + 双机补 2 层（同 sha，各 3 轮） |
| **S-7** | 控制面暴露 / TLS 降级 | 非回环缺 secret 启动失败；https 被拒；三路径共用限流器 | `pass`（表满组件级） |
| **S-8** | 隐私越界 / 存在性泄露 | `REJECT_NOT_FOUND` 且字段集恰 4 个；发布集合与条目声明逐元素相等；日志脱敏 | `pass`（3/3） |

## 4. 逐条判据要点

完整阈值与观测项见机读判据文件，这里只记**判定口径与坑**。

**S-1**：三条必须同时成立。第三条是新增要求——拉黑必须**在唤醒路径生效**，且拒绝必须发生在
激活之前（服务端状态机不得推进）。实现用新增拒绝码 `REJECT_BLACKLISTED`（PROTO 2.7），
**不得**复用 `REJECT_NOT_FOUND`（那会让「已拉黑」与「不存在」混为一谈）。
注意：`HASH_MISMATCH` 场景本身对持有者是**合法**请求，允许激活；「不推进状态机」只针对被拒帧。

**S-2**：v2 已实现最小模型（`hash_mismatch` 40 / `source_conflict` 25 / `verified_transfer` −5、
7 天半衰期、TSV 持久化、`/health.reputation`）。判据只要求「可读且会降」，**不要求参与准入**；
`ENFORCEMENT=false` 必须在证据里写明，否则「有分」会被读成「会拦」。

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

**S-8**：字段集判据沿用 T0-14 的口径（拒绝帧只应有 `v/type/trace_id/status`）。
第二条在 v2 里改为可判定的形式：**发布集合 == 各条目已发布 key 的并集**（用
`/cli inspect keys` 逐元素比较），因为「shared_dirs 为空」在本设计里是一个常量、
且 `sample_path` 属显式共享，原文的「发布计数为 0」与设计矛盾。第三条日志抽样：
取最近 200 行（不足则取全部并在报告写明）断言不含绝对路径与样本文件名。

## 5. 证据与归档

- 每条判据一份 JSON：观测值、命令、退出码、二进制 sha256、时间戳；
- S-5 另附 1 Hz RSS/CPU 原始流（JSONL），不得只留汇总；
- 目录 `tests/ARCHIVE/evidence/g4-security-<UTC>/`，`MANIFEST.json` 逐文件 sha256；
- 归档前登记 `tests/ARCHIVE/evidence/.gitattributes` 为 `-text`，否则 `core.autocrlf`
  会让 sha 不可复现；
- 台账写 `tests/ARCHIVE/TEST-RUNS-YYYY-MM-DD.md`；FAIL / BLOCKED 同样归档。

## 6. 当前结论（2026-11-30 19:00）

按判据 v2（sha `a1ad7c18…80065`），S-1～S-8 全部成立：

- 首轮 3 轮：S-1 / S-2 / S-3 / S-4 / S-5 / S-7 / S-8 成立；S-6 三层 + 幂等成立，
  两层 `not_forced`；
- 双机补采 3 轮：`max_peers` 观察到 `current=1`，`max_upload_bytes_per_sec`
  观察到 `up_bps=65508 / 65498 / 65497`；两次唤醒的拒绝均带正确 `limit_name`；
- 两份证据互不回写，合并后 S-6 五层各 3 轮。**G4 第一句（安全测试）的测试证据已齐**，
  但 G4 三句里的「公测 KPI 达标」（决定 3/4/5 待签）与「法务评审通过」
  （决定 2=A 仅授权取得书面意见，尚未到手）仍未满足，G4 整体不可宣布通过。

## 7. 执行顺序（1～4 已完成）

1. ~~补实现~~ **已完成**：S-1 黑名单裁决（`REJECT_BLACKLISTED` + PROTO 2.7）、
   S-2 信誉最小模型（评分 + 衰减 + 持久化 + `/health`）。
2. ~~补 harness~~ **已完成**：`tests/e2e/g4/security_accept.py`（回环，S-1～S-8）
   与 `tests/e2e/g4/s6_lan.py`（双机，S-6 剩余两层）。
3. ~~采样~~ **已完成**：判据 v2 sha 锁定后跑 3 轮，证据
   `tests/ARCHIVE/evidence/g4-security-20261130T081919Z/`。
4. ~~补 S-6 两层~~ **已完成**：221/222 双机真实 BT 下载，证据
   `tests/ARCHIVE/evidence/g4-s6-lan-20261130T110243Z/`；合并口径见 DOC-42 §3。
5. **待所有者**：决定 3/4/5 的公测 KPI 口径与决定 2 的书面法律意见到手后，
   才能对 G4 三句整体下结论。

## 8. 措辞红线

- 可写「按判据 v2，S-1～S-8 判据项全部成立 / 第一句测试证据已齐」；**不得**写
  「G4 已通过 / 公测 KPI 达标 / 法务评审通过」——本文件只覆盖第一句的测试项；
- 不得写「抗污染能力已验证」——S-3 只证明配额与闸门生效；
- 不得写「信誉机制有效 / 会拦投毒节点」——S-2 的 `ENFORCEMENT=false`，评分不参与准入；
- 不得用 T0 的 21/21 代替安全验收；
- 组件级单测结论必须标层级，不得与 e2e 混写；双机 S-6 只证明该 LAN 环境下的
  准入拒绝，不外推公网或其他 NAT 形态（ADR-012）。

## 相关文档

- [TEST §5 故障注入清单 / §6 质量门禁](TEST.md)
- [RISK R-02 / R-11 / R-14](../05-quality/RISK.md)
- [DOC-40 待决事项（R-02、法务、公测 KPI、G2、macOS）](../06-plan/OWNER-DECISIONS-2026-11-30.md)
- [DOC-38 M4 范围（G4 三句展开）](../06-plan/M4-SCOPE-2026-11-28.md)
- [S-6 双机补采证据](../../tests/ARCHIVE/evidence/g4-s6-lan-20261130T110243Z/RUN-STATEMENT.md)
- 机读判据：[`tests/fixtures/security-acceptance.toml`](../../tests/fixtures/security-acceptance.toml)
