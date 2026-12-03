---
doc_id: DOC-13
title: 风险登记册（RISK）
category: 质量
version: 2.6
status: 持续维护
owner: 架构组 / 项目组
updated: 2026-12-03
---

# 风险登记册（RISK）

> 编号 DOC-13 · 版本 2.5 · 状态 **持续维护** · 责任人 架构组 / 项目组 · 更新 2026-12-01
> 每里程碑末尾复审；等级 🔴 致命 / 🟠 高 / 🟡 中。触发预警后立即在本表更新状态与处置记录。

## 1. 风险矩阵

| ID | 风险 | 概率 | 影响 | 等级 | 缓解措施 | 触发预警 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **R-01** | **冷启动网络效应**：节点太少导致搜不到资源（hMule 复现） | 高 | 致命 | 🔴 | 单机价值优先、生态借力、下载即贡献、渐进式公测（[LLD §13](../03-design/LLD.md)） | 公测复活成功率 < 60% |
| R-02 | 公共 KAD 网络接入受限或专属 Key 空间被视作污染 | 中 | 高 | 🟠 | 命名空间哈希输入隔离、迭代收敛后发布、发布限速、支持 `private` 自建模式、**双轨发布限速与全量公开策略按 M4 实测拒绝率复审**；L2 已在 LAN 真实 aMule 上验证 `0x43` + `0x44` 双轨索引可发布可取回，但**只用了单条唯一关键词、0 个公网报文，不构成按运营速率的拒绝率证据**（[ADR-001](../02-architecture/adr/ADR-001-kad-network.md)、[ADR-011](../02-architecture/adr/ADR-011-ed2k-interop.md)、[PLAN §23.3](../../tests/spikes/s2/PLAN.md)）；**2026-11-30 状态：R-02 仍开放，未关闭**。v3 32/32 key 完成但第一桶 29/32、成功桶 0；[DOC-39 决定 9](../06-plan/OWNER-DECISIONS-2026-11-29.md) 已签 A：补协议能力后重采。v4 双轨收敛 + 回显校验后 24/24 key、674.74 s，但第一桶 22/24、成功桶 0，能力门槛未达；v5（sha `4c839838…`）按所有者指令定位并修复探针能力（live KadID 刷新、解码 ID 修正、固定 peer 正向对照），24/24 key / 680.46 s 完成，对照 2/2 peer 完整闭环，但运营期 24 key 仍全部静默、0 ACK/0 命中，`no_rejection_warning` 只是第二桶机械布尔，不构成公网接纳或索引层结论 | **索引层拒绝率** > 20%（须先排除协议层不可解析 / 静默丢弃 / 未收敛到 tolerance zone） |
| R-03 | KAD / Mainline DHT 双栈复杂度超预期 | 中 | 高 | 🟠 | M0 Spike 先行；失败则收敛单栈 + 映射（[ADR-007](../02-architecture/adr/ADR-007-tracker.md)） | S3 不通过 |
| R-04 | NAT 穿透失败率高，唤醒后连不上 | 中 | 高 | 🟠 | UPnP + NAT-PMP + 打洞 + LowID 中继；M2 建立 NAT 矩阵。**2026-11-13 先导实测（`tests/spikes/s6/stun_probe.py`）：本机 cone 类 NAT、映射 `112.5.60.4:36764` 跨 4 台 STUN 不变、公网 UDP 可达，但 UPnP IGD 与 NAT-PMP 均不可用 → 可达性实际依赖打洞 + 中继，不再按「UPnP 可用」假设估计** | **不设数值阈值**（[ADR-012](../02-architecture/adr/ADR-012-r04-best-effort.md)，2026-11-16）：触发条件改为「**某类环境中直连与中继回退同时失败**」——那才是产品真的叫不醒；「总体可达率没到某个百分比」不构成风险触发，因为产品不承诺该数字 |
| R-05 | BT 引擎不支持按需实例化 / 握手拦截 | 中 | 高 | 🟠 | S1 Spike；备选 libtorrent FFI 或自研精简做种层（[ADR-002](../02-architecture/adr/ADR-002-bt-engine.md)） | S1 不通过 |
| R-06 | 1 万文件内存 / 句柄失控 | 中 | 中 | 🟡 | LRU 硬上限、影子索引、强制切出、Soak 测试 | RSS > 软限持续 5 min |
| R-07 | 造种 I/O 影响前台体验 | 中 | 中 | 🟠 **↑** | Idle 优先级、并发 2、去抖、可中断续算、令牌桶 + uTP/LEDBAT。**2026-11-13 本地量测（`tests/spikes/s5/qos_bench.py`）：令牌桶硬上限成立（后台 ≤20.25% 链路），但默认 ratio=0.2 时前台劣化 20.12%、退让模型 15.0%，ratio=0.02 才降到 4.03% → 默认配置未满足 NFR-03，M1 默认值须按实测回调并启用 fallback 链；风险等级由 🟡 上调**。**2026-11-13 补记**：`config/coldrevive.example.toml` 与 `cr-qos` 默认已回调为 `0.02`，但真实拥塞链路 + rqbit uTP 实测未做，`S5.status` 仍 `not_run`，风险**不去险、等级维持 🟠**。**2026-11-13 第二次补记（假设否证）**：真实 `librqbit-utp 0.7.0` 栈量测（`tests/spikes/s5/utp/`）给出 ratio=0.20 → 14.82%、0.05 → 4.31%、0.02 → 2.70% 前台劣化；源码核实该 crate **只实现 CUBIC、无 LEDBAT**（`// TODO: LEDBAT congestion control`），实测劣化与后台链路占比近似 1:1、无退让回收。**「uTP/LEDBAT 自动退让」缓解措施失效**，NFR-03 只能靠令牌桶降级；等级维持 🟠，须在 G3 换实现或补 LEDBAT 后重新评审 | 前台速率劣化 > 5% |
| R-08 | 索引污染 / 女巫 / 投毒 | 高 | 中 | 🟡 | 命名空间、双重哈希校验、黑名单、限流、信誉 | 校验失败率 > 5% |
| R-09 | 恶意唤醒洪泛 | 中 | 中 | 🟡 | Challenge-Response、nonce、限流、并发上限 | 单 IP 请求 > 阈值 |
| R-10 | 跨协议补源分块不对齐导致返工 | 高 | 中 | 🟡 | 哈希转译排 P2 / v2，先做独立 ADR 与原型（[ADR-004](../02-architecture/adr/ADR-004-ed2k-scope.md)）；**eD2k 传输栈已由 [ADR-011](../02-architecture/adr/ADR-011-ed2k-interop.md) 提前至 v1，不属本风险** | 进入 M5 前复核 |
| R-11 | 版权与合规争议 | 中 | 高 | 🟠（残余风险所有者自担） | 不内置资源源、白名单共享、举报/黑名单、法务评审（S8）。**2026-11-30 22:01 所有者决定以其 21:39 书面陈述作为书面意见结案**（非第三方文件，见 [LEGAL-REVIEW §5.1](../07-operations/LEGAL-REVIEW.md)）；R-11 据此记为结案，不含 L1～L6 逐项法律结论 | 出现实际合规争议即重开 |
| R-12 | 上游库维护状态 / API 变更 | 中 | 中 | 🟡 | 抽象 `Engine` Trait、锁定版本、保留 FFI 退路；**V-04 已确认 `ed2k-rs` / `ed2k` 均为停更的 hash-only crate、无可复用传输栈，故 eD2k 侧改为仓内可审计自实现，不新增上游依赖**（[REFERENCES §3.1](../08-reference/REFERENCES.md)） | 关键 crate 停更 |
| R-13 | 关键词精确匹配导致召回率低 | 高 | 中 | 🟡 | 分词多 Key + 归一化 + 模糊重排 + 别名 | 搜索命中率 < 70% |
| R-14 | 用户隐私误发布（共享目录外文件） | 低 | 高 | 🟠 | 共享目录白名单强制（**唯一边界；目录内全部文件默认公开**，[ADR-011 D1](../02-architecture/adr/ADR-011-ed2k-interop.md)）、唤醒统一 `NOT_FOUND`、日志脱敏 | 出现越界发布即阻断发布 |
| R-15 | eD2k 缺少与 eMule 互认的积分 / 排队信用，冷启动期下载排队靠后 | 高 | 中 | 🟡 | 最小上传队列**已于 2026-11-11 在 `ed2k-mini` 落地**（单槽 FIFO + `OP_QUEUERANKING`）；**2026-12-01 v2.4.202 已补本地 credit 账本与队列排序**（按 eMule 0.60d `GetScoreRatio`，单测/生产回环通过）；**2026-12-03 真实 public server 的 `0x40/0x33` 与真 eMule 0.60d 的 `0x9C`/`0x84` 已取得真机观测（[TEST §2.20](TEST.md)），但仍不做 secure identification/RSA、不冒充 eMule 已验证积分，真 eMule credit 互认未验证，公网 eD2k 普遍可用仍无证据**；M1 仍须用**真有共享文件的旧客户端**实测排队代价（[ADR-011](../02-architecture/adr/ADR-011-ed2k-interop.md)、[PLAN §23.6](../../tests/spikes/s2/PLAN.md)） | M1 实测下载成功率显著低于原生 eMule |
| R-16 | 端侧拥塞控制在慢链路上出现分账偏移（AIMD 丢包不对称） | 中 | 中 | 🟡 | 预注册判据已量测：8 Mbit/s + 50 ms 形状下 `cc_on` / `cc_paced` 各 9/10 达标，失败轮 0.430/0.570、0.433/0.567，`r(丢包差,份额偏移) = -0.706`，中继 shaping/dropped/limited 全 0、`cc_off` 落 0.499–0.502 ⇒ 非限流、非量具偏心。**2026-11-25 所有者签书面例外 EX-1**（[DOC-33](../06-plan/G2-FAIRNESS-EXCEPTION-2026-11-25.md)）：接受该结果、本版不调 β/不改阈值/不重采，下一版须以新判据重测。**例外不是达标记号**，也不覆盖 NFR 达标 | 出现用户可感知的长期偏斜，或该现象在跨物理主机复现 |

## 2. 与 M0 Spike 的映射

| Spike | 覆盖风险 |
| :--- | :--- |
| S1 | R-05 |
| S2 | R-02 |
| S3 | R-03 |
| S4 / S5 / S7 | R-06 / R-07 |
| S6 | R-04 |
| S8 | R-11 |

> Spike 清单见 [TECH-STACK §2](../02-architecture/TECH-STACK.md)，结论出具后必须回填本表等级与状态。

**R-02 观测口径（2026-11-09 修订）**：原「发布失败率」会把协议层与索引层的不同失败混成一个数，
在明文最小客户端下必然产生假阴性。实网小样本须把逐次结果分到三个桶：

| 桶 | 典型原因 | 是否计入 R-02 预警线 |
| :--- | :--- | :--- |
| 协议层不可解析 | `0xE5` zlib 压缩帧、RC4 混淆、超时、未经 HELLO 验证、未收敛到 `SEARCHTOLERANCE` 邻域 | **否**，单独计数 |
| 索引层拒绝 | `PUBLISH_RES` 明示拒绝、载荷上限、命名空间 Key 被丢弃 | **是** |
| 成功 | `PUBLISH_RES` 确认且 `SEARCH_RES` 命中描述符 | 计入成功率分母 |

只有第二桶占有效样本（三桶合计）的比例 > 20% 才触发预警线；第一桶占比过高说明探针能力不足，
应先补协议实现而非判定公共网络不接纳。

**2026-11-29 决定 9（[DOC-39](../06-plan/OWNER-DECISIONS-2026-11-29.md)，已签 A）**：v3 机械线通过
（32/32 key、第二桶 3/32=0.09375 < 0.20、distinct_nodes 85），但第一桶 29/32=90.6%、
成功桶 0，按本节原文不能据此关闭 R-02。执行动作为补 `PUBLISH_RES` 解析与响应捕获，
把第一桶上限 / 最小成功数写入 v4 并预注册新 sha 后重采；期间 R-02 保持开放，
不判 pass、不报成功率 / 可达率，六项门禁机器字段原样。
**v4 已于 2026-11-29 21:35:09+08:00 预注册**（sha `0ec153f8…`，24 key，
`max_protocol_ratio=0.50` / `min_success_samples=3`）；根因是 `0x44` 源轨的距离判据用
fileID 而 v3 误用 keyword-key 目标，v4 改为两轨各自收敛并加 PUBLISH_RES 回显校验。
2026-11-29 21:38 已执行 24/24 key / 674.74 s，但第一桶 22/24、成功桶 0，
  预注册能力门槛未达，工具 verdict `inconclusive_probe_capability`；**R-02 仍开放**，
  既不判 pass，也不把静默解释为索引层拒绝。证据见
  [v4 RUN-STATEMENT](../../tests/ARCHIVE/evidence/r02-operational-rate-v4-20261129T133810Z/RUN-STATEMENT.md)。

**2026-11-30 v5 重采（新判据 sha `4c8398387abe3d02693cca63c1bd0d2a50b8037f6a968ebbd915f11259141da0`）**：
逐包核对排除 tag 编码与回显解析缺陷；aMule 接收端 UDP firewalled / 当前 KadID 越界
两条静默路径无法由 v4 的单一观测区分。v5 增加固定公网 peer 的正向 0x43/0x44/0x33
对照、发布前 live KadID 刷新与解码 ID 修正，并在采样前锁定新 sha。实跑 24/24 key /
680.46 s < 900 s；正向对照 2/2 peer 均 ACK + 命中（`control.jsonl`），证明本探针在
Key 落在对端真实责任区时可编码、回显校验并读回；运营期 24 key 仍为第一桶、
0 ACK / 0 命中，live 刷新只丢弃 2 个 source 目标。工具 `no_rejection_warning` 仅表示
第二桶 0/24 未触发预警；**不判 pass、不解释为公网不拒绝或索引层接纳、R-02 未关闭**。
v4 的 0.50 / 3 门槛只作观测字段保留，不回写、不移用。证据见
[v5 RUN-STATEMENT](../../tests/ARCHIVE/evidence/r02-operational-rate-v5-20261130T004800Z/RUN-STATEMENT.md)。

**2026-11-30 v6 重采（新判据 sha `5da53ea0d9fbe7e8f67aadd51c91d1fa1d9ac23094c388d046a78c60594adf93`）**：
按所有者指令补运营期 ACK/命中。v5 的正向对照把 Key 取为对端 live KadID 时全闭环，
运营期 Key 与对端 KadID 无关时全静默，差别在 Key 是否落在 `SEARCHTOLERANCE(2^24)`
责任区。v6 把运营期 Key 改为预注册可响应 peer 的 live KadID 加确定性低 64 位偏移
（双轨 top32 距离 0），并将该 peer 置双轨 fanout 首位；判据预注册
`min_operational_ack_hit_keys=12`。实跑 24/24 key / 399.79 s < 900 s；正向对照 2/2
闭环，运营期 24 key 全部拿到**分配 peer** 的两轨 ACK 与 SEARCH 命中（52 条
`PUBLISH_RES`、26 条 `SEARCH_RES`），三桶 0/0/24，运营期闭环门槛达标。
但预注册的 `min_distinct_nodes=10` 未达（实际 6，目标集中在 2 个分配 peer + 4 个
in-zone 联系人），工具 verdict 因此为 `inconclusive_environment_blocked`；这是 v6
分配区语料与旧节点数口径的错配，**不是**下文 STUN 口径的环境阻断，不据此判 pass，
也不事后改判据解释本轮数据。该 ACK/命中只证明预注册 peer 的端到端协议闭环，
**不证明公网普遍可发现或索引层接纳，不报成功率／可达率，R-02 仍开放**。
证据见 [v6 RUN-STATEMENT](../../tests/ARCHIVE/evidence/r02-operational-rate-v6-20261130T013907Z/RUN-STATEMENT.md)。

**2026-11-30 v7 重采（新判据 sha `754514485395e15d5640c1cc95f7949ea2c75a482352cf27ad63632e1a597f8c`）**：
把 v6 混用的节点数拆成两条采样前预注册的判据：`min_distinct_publish_targets=2`
（发布目标公网 IP，语料集中度）与 `min_distinct_verified_pool_nodes=10`
（bootstrap+收敛真实回包的公网 IP，环境广度；**阈值 10 不降**）。运营期语料加
salt `0x7637`，与 v6 的 48 个键不重合。实跑 24/24 key / 381.53 s < 900 s；
正向对照 2/2 闭环；运营期三桶 0/0/24，24/24 分配 peer 两轨 ACK + SEARCH 命中；
`publish_targets=6 >= 2`、`verified_pool=32 >= 10`，两条前置条件达标，机器 verdict
`no_rejection_warning`。**该布尔只是第二桶 0/24 未触发预警，不判 pass、不写成公网
不拒绝或索引层接纳；ACK/命中仍只限预注册 peer 的端到端闭环，不报成功率／可达率，
R-02 仍开放。** v6 的 `distinct_nodes=6` 未被改写成 10，v2–v6 结论未被回写。
证据见 [v7 RUN-STATEMENT](../../tests/ARCHIVE/evidence/r02-operational-rate-v7-20261130T072618Z/RUN-STATEMENT.md)。

**2026-12-01 v8 重采（新判据 sha `6594a8724719539551d8f16ec80b2eb6151d886fde8b95518c465100934b5496`）**：
按 DOC-40 决定 1=A，运营期语料改为与任何 peer live KadID 无关的确定性随机 key，
移除 v6/v7 的分配 peer 派生与置顶注入；每个收敛候选在发布前按
`BOOTSTRAP_RES.self_id` 复核，只有 live `top_chunk<=SEARCHTOLERANCE` 的节点可承接。
222 实跑 24/24 key / 726.40 s < 900 s；正向能力对照 2/2/1 达标，发布目标 120、
已验证路由池 310，均超过预注册下限。运营期三桶 **24/0/0**，第二桶 0/24 未触发
>20% 升级线；随机语料同目标闭环 0/24 < 12，机器 verdict
`inconclusive_operational_capability`。**这既不是「公网不拒绝」，也不是「运营速率被当成污染」**；
不判 pass、不报成功率／可达率／普遍拒绝率，R-02 仍开放，v2～v7 结论互不回写。
证据见 [v8 RUN-STATEMENT](../../tests/ARCHIVE/evidence/r02-operational-rate-v8-20261201T090727Z/RUN-STATEMENT.md)。

**前置条件失败不是一个桶（2026-11-10 P4 实测补充）**：若实验执行环境本身过滤公网
高位 UDP（出站或回程），整次实验应判 `inconclusive_environment_blocked` 并整批作废，
三桶计数全部不适用。判据是「与 KAD 无关的公网高位 UDP 往返也失败」（STUN/19302、
STUN/3478），同时 DNS/UDP-53 正常、LAN 真实 eMule 对同一份 `0xE4 0x01` 能正常应答。
重跑前须先执行 [udp_egress_check.py](../../tests/spikes/s2/udp_egress_check.py)（退出码 0）。
该判定是**逐主机**的：同一网络内不同主机可能有不同出口策略，必须在准备跑 P4 的那台机器上
实测；LAN 内真实 eMule 探测是纯 LAN 流量、未经过公网出口，**不构成**公网可达性证据。
v2.4.9 复核把归因细化为「出口按目标端口/应用白名单丢弃高位未知端口」（53/123 通、
3478/19302 不通），并新增跨主机对照与 `nodes.dat` 新鲜度检查；详见
[PLAN.md §8](../../tests/spikes/s2/PLAN.md)。
**v2.4.10 跨主机复验已闭环**：同一诊断在开了入站映射的 LAN eMule 机器上同样返回
`BLOCKED`（退出码 2，低位 4/4 OK、高位 0/3 OK），按主机的 **STUN** 出站例外假设被否证 ——
入站 DNAT 不产生 STUN 出站例外。
**v2.4.11 归因收窄**：STUN 是代理指标、不等于 KAD；本机已用真实 `0xE4 0x01` 对 3 个较新
公网联系人（含标准 `4672`）在临时 / 固定源端口下复测，均 **0/3** 无响应，故**本机**前置
条件失败成立；LAN eMule 主机显示 HighID 与 432 个 KAD 联系人，其 KAD 是否存活、出口是否
按应用或按 IP+源端口放行仍未判定，须补 `Kad 网络` 面板状态并在该机运行
[`kad_egress_probe.py`](../../tests/spikes/s2/kad_egress_probe.py)。详见
[PLAN.md §8.6](../../tests/spikes/s2/PLAN.md)。
**v2.4.12 面板证据 + 源码复核**：该机 `Kad 网络` 面板 `状态` / `UDP 状态` 均为「打开」、无
Buddy 行，firewalled / 陈旧路由表假设被否证；但 aMule 源码显示 KAD UDP 防火墙检测是
「远端向本机公网 IP:KAD 端口发无载荷入站 UDP 包」，由入站 DNAT 即可通过，协调走 TCP，
`m_firewalledUDP` 初值还是 `false` —— 因此「打开」是**入站可达性**结论，与「出站高位 UDP
被过滤」可同时成立，**不证明该机能跑 P4**。新假设「出口统一过滤出站 + DNAT 产生打开」
无法排除。决定性核实仍为在该机运行 KAD 专用探针（退出码 `0` 是充分证据、`2` 不是充分
否证）并查看 KAD 收发包计数是否增长；详见 [PLAN.md §9](../../tests/spikes/s2/PLAN.md)。
**v2.4.13 跨主机 KAD 探针已执行**：该机 0/3 / 退出码 2；但两次 0/3 共用同一份 3 目标、
不是独立复现，新增 [`bootstrap_res_to_targets.py`](../../tests/spikes/s2/bootstrap_res_to_targets.py)
从 03:12 UTC 新鲜 `BOOTSTRAP_RES` 取 10 个公网联系人（与旧目标重叠 0/10），本机宽扫
0/10。另按 eMule 官方帮助区分：下载走 TCP 且「与网络选择无关」，`Server`/`Global (Server)`
搜索走 eD2k 服务器 TCP，只有 `Kademlia` 方法要求 UDP 通 —— 故「eMule 下载/搜索正常」
**不构成** KAD 出站证据，应为「明确选 `Kademlia` 方法搜热门词」。工程决策已与归因解耦：
本网无独立客户端被证明可跑 P4，**换网重跑**，剩余核实只用于收窄归因。详见
[PLAN.md §10](../../tests/spikes/s2/PLAN.md)。
无论哪种情况都不得重试计数或据此判定 S2；换网后仍须刷新 `nodes.dat`。
详见 [PLAN.md §7](../../tests/spikes/s2/PLAN.md)。来源：[PROTO §2.0](../04-protocol/PROTO.md)、
[S2 排期 §0](../../tests/spikes/s2/PLAN.md)。

**⚠️ v2.4.14 更正（本节 R-02 以上各段历史归因整体作废）**：根因不是出口过滤，而是我方把
KAD 联系人 / `nodes.dat` 的 4 字节 IP 按点分十进制顺序读取（aMule 实际以 host-order
小端写出，线上是反序），自 P4 首次执行起所有包都发给了不存在的地址。修正解码后本机
10 目标 KAD 探针 **9/10 收到 523 B `BOOTSTRAP_RES`**，P4 两次重跑均已真实连上公共 KAD
（`0xE5` 压缩 `BOOTSTRAP_RES` + `0x21/0x29` 迭代）。因此「出口按端口白名单过滤」「整网
无主机可跑 P4」「换网重跑」全部撤回；历史超时由「环境前置条件失败」改判为**测错对象**，
三桶整体作废、不进入任何桶。新瓶颈是客户端 `SEARCHTOLERANCE` 收敛宽度不足（每跳 2 候选
× 3 跳 → 30–34 联系人，命中率约 1/256）。详见 [PLAN.md §11](../../tests/spikes/s2/PLAN.md)。
保留有效的三项：STUN ≠ KAD、KAD UDP「打开」是入站测试、eD2k/KAD 判据区分。

## 3. 顶层三项

评审时优先关注这三件事——技术路径在讨论中已被论证为自洽且可行，剩下的不是「能不能做」，而是：

1. **R-01 冷启动网络效应**（唯一 🔴，非技术风险，决定项目存亡）。
2. **R-05 / S1**（BT 引擎能力是否支撑 LRU 与握手拦截，决定架构是否需要重做）。
3. **R-02 / S2**（公共 KAD 是否接纳专属命名空间，决定「生态借力」策略是否成立）——
   **2026-11-10 接纳性已实测成立**：`PUBLISH_RES` 被接受、`SEARCH_RES` 可取回，两进程 A/B 跨节点复核通过，
   S2 判 `pass`。**风险本身不关闭**：R-02 的另一半是「按运营速率发布是否被当污染」，本轮只做了最小样本，
   拒绝率仍不足以判定。2026-11-29 已按 v3 公网采样并回填观测结论，但第一桶 29/32、
   成功桶 0；所有者签 [DOC-39 决定 9 A](../06-plan/OWNER-DECISIONS-2026-11-29.md)：
   补协议能力后按 v4 新 sha 重采，R-02 继续开放（判据见本文件 R-02 三桶计数）。

## 4. 维护规则

- 状态流转：`开放 → 缓解中 → 已关闭` 或 `开放 → 已发生（触发预案）`。
- 每里程碑末尾由架构组复审概率/影响，更新等级并追加处置记录。
- 新风险须关联至少一个 ADR 或 [OPEN-QUESTIONS](../06-plan/OPEN-QUESTIONS.md) 条目，避免悬空。
- 已关闭风险不删除，保留复盘价值。

## 相关文档

- [DOC-04 技术选型与 Spike 清单](../02-architecture/TECH-STACK.md)
- [DOC-12 TEST 测试计划](TEST.md)
- [DOC-14 ROADMAP 质量门禁](../06-plan/ROADMAP.md)
- [DOC-15 待决问题清单](../06-plan/OPEN-QUESTIONS.md)
- [DOC-16 OPS 合规边界](../07-operations/OPS.md)

## 2026-11-13 G0 条件冻结后的风险复核

项目所有者批准 [G0 条件冻结](../06-plan/G0-REVIEW.md)（S3/S5/S6 豁免 G0 时点结论，状态仍 `not_run`）。
本表据此同步两处：

- **R-04（🟠 维持）**：穿透栈第一层在真实先导样本中不可用，可达率假设收窄；M2 四类 NAT 实测为必测项。
  **2026-11-16 修订（[ADR-012](../02-architecture/adr/ADR-012-r04-best-effort.md)）**：取消「<70% 触发」这个
  数值口径。原因不是判据太严，而是**这个数字本来就不该被承诺**——产品提供的是「多一条能叫醒机器的路」，
  不是「公网可达率 70%」的 SLA；写成阈值只会逼出「挑环境凑数字」或「没测到的格子填成通过」两条坏路。
  现改为：**中继回退常开**（不等到触发才加码），风险触发条件改为「某类环境中直连与中继同时失败」。
  **2026-11-17 补记（[ADR-016](../02-architecture/adr/ADR-016-s6-emule-like-reach.md)）**：
  S6 阶段性判据改为 eMule 式可达语义，类别覆盖不再是 pass 前提；**风险触发条件不变**
  （仍是「某个节点直连与中继同时失败」），因为那才是产品真的叫不醒。
  未覆盖的 NAT 类别登记为已知限制，不因「少测几类」而下调 R-04 等级；
  复审时点 M4 前，或 ≥4 个不同真实出口**且** ≥3 个不同 NAT 类别同时成立时
  （2026-11-25 复审 R1 起；原为只看出口数，见 ADR-016 §复审记录 R1）。
  **2026-11-17 补跑**：eMule 式两半真实证据已齐（HighID direct 3/30 + relay 30/30；
  LowID direct 0/30 + relay 30/30），但 `full-cone`/`restricted-cone`/`cgnat` 仍是已知限制；
  direct 只有 3/30 也只作描述性观测。**R-04 等级与触发条件均不变**，仍需按复审时点复评。
  **2026-11-17 判定**：所有者按 ADR-016 判 S6 = `pass`（`closed_with_exceptions`），
  结案口径「按 eMule 语义结案，带已知限制」；`full-cone`/`restricted-cone`/`cgnat` 仍是**已知限制**，
  本条不因判定而下调。
- **R-07（🟡 → 🟠 上调，维持）**：默认 `qos.background_upload_ratio = 0.2` 在本地瓶颈模型下不满足
  「前台劣化 ≤5%」，并非纯理论风险；M1 出口须用 rqbit uTP 在真实拥塞链路复测，
  并按 `ratio → 连接数限制 → 暂停造种队列` 降级链回调默认值。
  **2026-11-13**：默认值已按实测回调为 `0.02`（模型 4.03% / 真实 uTP 栈 2.70%），但这只是配置缓解，
  S5 量化判据仍未在真实拥塞链路实测、`not_run` 不变，等级不因配置回调而下调。
  **2026-11-13 第二次补记**：`librqbit-utp 0.7.0` 源码仅有 `Cubic` 控制器并留有
  `// TODO: LEDBAT congestion control`，真实 uTP 栈量测也未见退让（劣化 ∝ 后台占比）。
  缓解措施里「uTP/LEDBAT 低优先级退让」**应从已生效措施中移除**，改为「换实现 / 自研 LEDBAT」的
  待办；在 G3 兼容矩阵前不得把 ≤5% 归因于 uTP。
  **2026-11-17 真实内核链路补测**：221 上跨 netns veth + `htb 16mbit + netem 20ms`，
  默认 `ratio=0.02` 的前台劣化 **0.00%（3/3 轮）**，`ratio=0.2` 中位 20% 不达标，
  `ratio=0.05` 中位 0.01% 但有单轮 19.99%。这说明 ≤5% 仍靠令牌桶降级而非 uTP 退让，
  且 0.05 不是稳定档。**R-07 等级不下调**。
  **2026-11-17 判定**：所有者判 S5 = `fallback` —— NFR-03 由令牌桶 + 默认 `background_upload_ratio=0.02`
  在真实内核链路上满足（前台劣化 0.00%，3/3 轮），「uTP/LEDBAT 退让」被否证。
  风险形态从「数值不达标」变成「**配置不变量被改回**」：`0.02` 一旦调回 `0.05`/`0.2`，判据立即失守，
  且 0.05 档已观测到 1 轮 19.99%（未解释）。缓解措施改为「默认值 + 回归测试守护」，不再写「靠协议退让」。
- **R-03（🟠 维持）**：S3 的线级 demux 串扰已归零、带宽已实测；2026-11-17 已用真实公网 Mainline DHT
  完成测试 key 宣告/独立查询取回、跨进程 RSS 合计峰值 25.04 MiB，G3 仍按 `close_with_exceptions`
  结案而非全绿。**2026-11-17 判定**：所有者依证据判 S3 = `pass`，本行的触发条件「S3 不通过」
  **未被触发**，双栈路线成立；但 `cr-dht` 仍是骨架，**等级维持 🟠，是否下调留到 M2 出口复核**
  （届时以真实实现后的资源复测为准，不以 Spike 判定代替）。

R-02（M4 前按运营速率复审索引层拒绝率）不因冻结而变化；
R-11 已于 2026-11-30 22:01 按所有者决定结案（无第三方书面意见文件、残余风险自担），
结案记录见 [LEGAL-REVIEW §5.1](../07-operations/LEGAL-REVIEW.md)，出现实际争议即重开。
