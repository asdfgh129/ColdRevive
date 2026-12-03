---
doc_id: DOC-14
title: 开发计划与里程碑（ROADMAP）
category: 计划
version: 2.20
status: 持续维护
owner: 项目组
updated: 2026-12-03
---

# 开发计划与里程碑（ROADMAP）

> 编号 DOC-14 · 版本 2.20 · 状态 **持续维护** · 责任人 项目组 · 更新 2026-12-03
> 本文只管「什么时候做、做完怎么验收」。需求见 [SRS](../01-product/SRS.md)，风险见 [RISK](../05-quality/RISK.md)。

## 1. WBS 任务树

```
ColdRevive
├─ W1 基础设施
│  ├─ W1.1 Cargo Workspace / CI / 日志 / 配置 / 指标
│  └─ W1.2 SQLite Schema 与迁移框架
├─ W2 索引与造种
│  ├─ W2.1 共享目录监控与去抖
│  ├─ W2.2 指纹计算（SHA-256 / MD4 / 分片 SHA-1）
│  ├─ W2.3 伴随种子生成与缓存
│  └─ W2.4 影子索引与关键词分词
├─ W3 发现与网络
│  ├─ W3.1 KAD 适配层 + 专属命名空间
│  ├─ W3.2 Mainline DHT 适配
│  ├─ W3.3 NAT 穿透 / HighID-LowID / 中继回退
│  └─ W3.4 发布续期与撤销
├─ W4 唤醒与调度
│  ├─ W4.1 私有唤醒协议与 Challenge-Response
│  ├─ W4.2 限流 / 黑名单 / 信誉
│  ├─ W4.3 LRU 冷热调度器
│  └─ W4.4 握手拦截器
├─ W5 数据面
│  ├─ W5.1 BT 引擎集成（下载/做种/暂停恢复）
│  ├─ W5.2 分片校验与完成闭环
│  └─ W5.3 跨协议补源（P2 / v2）
├─ W6 接入与生态
│  ├─ W6.1 内嵌 HTTP 静态 UI 服务
│  ├─ W6.2 aria2 兼容 JSON-RPC + 鉴权
│  ├─ W6.3 WebSocket 推送
│  ├─ W6.4 Web UI 页面
│  ├─ W6.5 CLI / REST / 浏览器插件 / MCP（P2）
│  └─ W6.6 三进程模型（看护 Agent + 纯 Web UI；托盘/捕获/UPnP 移出，M4 再评估）
├─ W7 治理与横切
│  ├─ W7.1 QoS / 阈值 / 降级
│  ├─ W7.2 安全加固与隐私
│  └─ W7.3 可观测性
└─ W8 质量与交付
   ├─ W8.1 测试框架与 DHT 仿真器
   ├─ W8.2 兼容性 / 性能 / Soak / 安全测试
   └─ W8.3 打包、文档、发布、社区冷启动
```

> WBS 与 [ARCH §4 模块清单](../02-architecture/ARCH.md)、[src crate 规划](../../src/README.md) 一一对应。

## 2. 里程碑

| 里程碑 | 目标 | 主要交付物 | 退出门禁 | 依赖 |
| :--- | :--- | :--- | :--- | :--- |
| **M0 Spike / 可行性验证** | 把风险最高的技术假设打穿 | S1–S8 验证报告、技术路线冻结、法务初步意见、ADR-001/002/005 定稿 | **G0**：无阻断项 | — |
| **M1 CLI 闭环（MVP）** | 证明「死种能被复活」 | W1、W2 基础、W3.1、W4.1、CLI；双节点 KAD 发布 → 唤醒 → 返回 magnet → 用第三方客户端下载 | **G1**：T0/T1 复活成功率 100% | M0 |
| **M2 引擎集成与资源治理** | 内置引擎、按需做种、阈值达标 | W5.1/5.2、W4.3/4.4、W3.3、W7.1、W6.3 | **G2**：NFR-01/02/03 达标 + S6 按 eMule 语义结案（[ADR-016](../02-architecture/adr/ADR-016-s6-emule-like-reach.md)，带已知限制；类别覆盖非 pass 前提） | M1 |
| **M3 兼容与生态** | 旧客户端透明 + 多端接入 | W3.2、W6.1/6.2/6.4/6.6、兼容性矩阵回归 | **G3**：矩阵全绿、NFR-04 达标 | M2 |
| **M4 安全、冷启动与公测** | 抗污染、信誉、邀请制公测 | W4.2、W7.2/7.3、W8.2、安装包、社区运营材料 | **G4**：安全测试通过、公测 KPI、法务通过 | M3 |
| **M5 可选增强（v2）** | 扩展边界 | W5.3 跨协议补源、W6.5 MCP/REST、移动端评估、激励 ADR-005 定稿 | 独立评审 | M4 |

> **MVP 刻意做小**：M1 先用第三方 BT 客户端完成下载，硬编码 magnet，只验证「KAD 发现 → 唤醒 → 复活」这一唯一核心假设。这是讨论中建议的 `coldrevive-cli` 路径。

## 3. 质量门禁

| 门禁 | 位置 | 条件 |
| :--- | :--- | :--- |
| **G0** | M0 结束 | [S1–S8](../02-architecture/TECH-STACK.md) 全部有结论，关键技术路线冻结 |
| **G1** | M1 结束 | T0/T1 全链路闭环成功，受控环境复活成功率 100% |
| **G2** | M2 结束 | NFR-01/02/03 达标；S6 按 eMule 式可达语义结案（ADR-016：真实设备 + 两台物理主机 + 每条路径 30 次真实 WAKEUP_ACK + HighID/LowID 两半各有证据）。**NAT 类别覆盖是描述性清单，不是 pass 前提**；声明须带已知限制，不得写「矩阵通过」 |
| **ADR-024 分阶段闸门** | ✅ 阶段 0–3 完成；公平性量具 v1 已落地（TCP/UDP 同预算对照 + 可靠层 RTO 时间序列），可靠层拥塞语义仍缺、量具不等于达标 | [ADR-024](../02-architecture/adr/ADR-024-udp-bt-data-plane.md) v0.3 已接受并实施，默认承载仍 `tcp`。闸门：① ✅ UDP 字节预算对齐 ADR-014（`--udp-data-rate/--udp-data-burst`，按 `UdpKind::Data` 计费）；② ✅ 双向注入 5%/2%/1% 下 1 MiB 字节一致、无重复投递、窗口有界；③ 🟡 有界窗口 + RTO 退避 + opt-in 已满足；v2.4.95 有量具 v0（转发层 4 流份额 21.4–31.6%）与 v1（TCP/UDP 同预算份额对照 + 虚拟时钟 RTO 退避 200–3200 ms 时间序列），但可靠层无拥塞语义、跨公网公平性仍未测，量具不等于达标；④ ✅ 真引擎 SOCKS5 取片 1 MiB（TCP/UDP 同尺并列）；⑤ ✅ W61 在 `119.29.150.254` 那条 TCP 被 RST 的路径上完成双 NAT 1 MiB 取片（12/12），状态串为 `udp-carrier-implemented-rst-path-verified`——`path` 只指该路径，不外推所有 RST 部署。 |
| **G3** | M3 结束 | [兼容性矩阵](../05-quality/TEST.md) 全绿，NFR-04 达标 |
| **G4** | M4 结束 | 安全测试全通过，公测 KPI 达标，法务评审通过 |

门禁证据要求见 [TEST §7](../05-quality/TEST.md)。

## 4. 迭代节奏与评审点

- 每 2 周一个迭代，输出可运行版本 + 指标快照。
- 每里程碑末尾做架构复审，更新 [ADR](../02-architecture/adr/README.md) 与 [RISK](../05-quality/RISK.md)。
- 协议（[PROTO](../04-protocol/PROTO.md)）任何变更需 `PROTOCOL_VERSION` 递增并同步 DOC-09，禁止静默修改。
- 「待定」状态的 ADR 必须在本表有对应门禁，否则视为悬空决策。

## 5. 人力与技能要求

| 角色 | 关键能力 | 主要投入阶段 |
| :--- | :--- | :--- |
| P2P / 网络工程师 | Kademlia、BT Peer Wire、NAT 穿透、uTP | M0–M3（关键路径） |
| Rust 系统工程师 | Tokio、异步 I/O、内存与句柄治理 | 全程 |
| 存储 / 索引工程师 | SQLite、文件监控、哈希与分片 | M1–M2 |
| 前端工程师 | Web UI、WebSocket、AriaNg 兼容 | M3 |
| 安全 / 测试工程师 | 威胁建模、故障注入、压测 | M2–M4 |
| 法务 / 合规顾问 | P2P 工具合规边界 | M0、M4 |

## 6. 当前状态（起始 2026-11-09，更新至 2026-11-28）

> 本节按时间追加观测，**较早条目保留当时口径**，最新状态以本节末尾条目与
> `spikes.json` 为准。截至 **2026-11-14**：**G0 条件冻结（conditional pass）**，
> **G1 已通过**（T0 21/21 + T1 `--mode real` 双机 11/11，均 `evidence_valid=true`），
> **M2 门禁解除并已开工**（W3.3：cr-nat 接入复活路径，T2 本地预检 10/10）。
> **S3 / S5 / S6 仍 `not_run`，G2 未宣称达标**；S6 四类 NAT（含 CGNAT）可达率须真实多 NAT 环境实测。
> [ADR-001](../02-architecture/adr/ADR-001-kad-network.md) 已签署 `public` 默认模式并定稿；
> 评审记录见 [G0-REVIEW](G0-REVIEW.md)，机读进度见 `spikes.json` 的 `m1_progress` / `m2_progress`。
> 其中「立即下一步 / 换网 / 重跑 P4」等条目属 2026-11-09～10 的历史排期，
> 已被 v2.4.14 / v2.4.26 的字节序与 Kad tag 编码修复推翻，**不再作为当前执行依据**，
> 保留仅为决策演化链；当前应执行的是本节末尾「2026-11-28 状态更新」。

- 阶段：**设计冻结候选，M0 进行中（Spike 首批观测已产出，G0 未通过）**〔2026-11-11 口径；2026-11-13 起 G0 已条件冻结，见本节末尾〕。
- 已完成：文档体系工程化（v2.4 自包含索引页，21 份 DOC + 10 份 ADR）、项目目录骨架、风险登记册、测试与计划基线。
- 已就位：**[T0 双节点验收骨架](../../tests/e2e/t0/README.md)**（21 条用例、断言引擎、双实例编排、JSON 报告）+ **CLI v1 契约与 20 条真实观测映射**（`t0_cli.py` / `t0_cli_selftest.py`）+ **[M0 Spike 实验包](../../tests/spikes/README.md)**（S1–S8 判据、`spikes.json` 状态登记、`m0_preflight.py` 就绪度检查）。
- 当前 `CliAdapter.wired = False`：`--mode real` 仍 `BLOCKED`（1 PASS / 20 BLOCKED，退出码 2），**不构成 G1 门禁证据**。接线清单见骨架 README §5，用例判据见 [TEST §2.1](../05-quality/TEST.md)。
- 工具链：`rustc` / `cargo` 1.99.1 已在本机安装（2026-11-09），`m0_preflight.py` 的工具链检查已转为 `[OK]`，S1 最小 Demo 具备执行条件。
- 决策：S8 法务评审由项目所有者于 2026-11-09 决定豁免，登记为 `pass`（**未取得法务书面意见**，R-11 风险保留，M4 公测前复核）；S2 实网实验的人工批准已写入 `spikes.json` 的 `public_kad_approval`。
- 已产出首批观测（2026-11-09）：[S1 最小 Demo](../../tests/spikes/s1/README.md)（握手拦截、按需实例化 `verified`；Pause-Resume、真实分片传输 `partial`）+ [S2 三层实验](../../tests/spikes/s2/README.md)（L1 逻辑预演发布 5/5、命中 5/5；L2 [最小 eMule KAD 客户端](../../tests/spikes/s2/kad-mini/README.md) 用真实 `0xE4` Kademlia2 报文完成发布 5/5 被 ACK、查询命中 5/5、84 条逐包原始记录、0 协议错误）。按判据**均不得判 `pass`**；证据路径登记在 `spikes.json` 的 `observations.real_wire`。S1 / S2 状态**当时**为 `not_run`（S2 已于 2026-11-10 判 `pass`，见下方对应条目）。
- **S2 实网排期**：[PLAN.md](../../tests/spikes/s2/PLAN.md) 的 **P0–P3 已完成**（协议核实 / wire codec / 本地真实报文闭环 / G0 参数与 bootstrap 清单），**P4 实网小样本已于 2026-11-10 执行但被环境阻断、结论不可用**（见下）。`S2.public_kad_approval.pending` 已清除并写入 `confirmed`（`sample_size=3`、`rate_limit_pps=0.2`）；用户提供 `nodes.dat`（200 个 KAD contacts）转成本地 bootstrap，仓库不含节点 IP；LAN 真实 eMule 的互操作探测已跑通（`BOOTSTRAP_REQ` 得明文/压缩响应）。`live --check` 带公网清单现报门禁通过但**永不发包**，须显式去掉 `--check` 才执行 P4。
- **判据口径已回写（v2.4.6）**：按 aMule 源码修正 `S2.criteria`、`S2.assumption`、[PROTO §1/§2.0/§2.1](../04-protocol/PROTO.md)、[ADR-001](../02-architecture/adr/ADR-001-kad-network.md)、[ADR-002](../02-architecture/adr/ADR-002-bt-engine.md)、[RISK R-02](../05-quality/RISK.md)：eMule KAD 无 `FIND_VALUE`（映射为 `SEARCH_KEY_REQ/RES`）、ID 空间 128-bit、前缀线上不可见、`Node_Descriptor` 须编码为 Tag、`SEARCHTOLERANCE` 越界静默丢弃；「发布失败率」拆成协议层/索引层/成功三桶。只改 KAD 集成映射，`PROTOCOL_VERSION` 保持 1、T0 golden 不变。
- **P4 前置一致性修正（v2.4.7）**：复核发现 `live` 实现与 v2.4.6 判据存在四处错配，已全部修复——
  发布前改为 `KADEMLIA2_REQ/RES` 最多 3 跳迭代收敛到 `SEARCHTOLERANCE` 邻域（未收敛则不发布）、
  移除与「跳过 HELLO」冲突的 `HELLO_REQ`、新增零依赖 `inflate.rs` 解码 `0xE5` zlib 压缩帧、
  `live_gate` 实际解析 bootstrap 并拒绝非公网 IPv4 / `lan-interop-probe-only`、socket 改用 `bind_any()`。
  复验 `cargo test` 7/7、`selftest` 37/37、`loopback` 5/5 发布 + 5/5 命中 + 0 协议错误，
  真实 519 B `0xE5` 帧解出 521 B payload / 20 个联系人。详见 [PLAN.md §6](../../tests/spikes/s2/PLAN.md)。
  **P4 仍未产出结论**，`S2.status` 保持 `not_run`。
- **P4 首次执行（v2.4.8，2026-11-10）**：项目所有者显式下令执行。门禁 0 blocker，
  3 条 `0xE4 0x01` `BOOTSTRAP_REQ` 以严格 5 s 间隔发往 3 个公网 KAD 节点，**0 响应**；
  因学不到联系人无法收敛到 `SEARCHTOLERANCE`，`live` 按 `criteria #2` 正确跳过全部 3 个样本，
  **未发布任何测试 Key**。对照实验：DNS/UDP-53 正常（≈55 ms）、STUN/19302 与 /3478 全超时、
  直连 TCP 超时、LAN 真实 eMule 对同一帧正常回 523 B / 20 contacts、aMule 源码确认
  `BOOTSTRAP_REQ` 无需 payload —— 归因是**执行环境过滤公网高位 UDP**，
  不是报文格式、不是节点拒绝、不是命名空间被拒。判 `inconclusive_environment_blocked`，
  三桶计数整体作废。新增可选前置诊断 [udp_egress_check.py](../../tests/spikes/s2/udp_egress_check.py)
  （退出码 0 才可跑 P4）。详见 [PLAN.md §7](../../tests/spikes/s2/PLAN.md)。
- **⚠️ v2.4.14 更正（上一条「环境过滤高位 UDP」与下方「换网」结论作废）**：根因是 KAD 联系人 IP 字节序读反（线上为点分十进制反序），所有 0/N 都发往错误地址。修正后本机 10 目标 KAD 探针 **9/10 收到 523 B `BOOTSTRAP_RES`**，P4 按 G0 参数两度重跑已 `public_kad_contacted=true`，收到 `0xE5` 压缩 `BOOTSTRAP_RES` 与 `0x21/0x29` 迭代应答，但每跳 2 候选 × 3 跳只学到 30–34 联系人，未命中 `SEARCHTOLERANCE` 邻域，3/3 样本跳过发布。**不再需要换网或改防火墙**；下一步是修 `live` 的收敛宽度（`ALPHA_QUERY=5`、`KADEMLIA_FIND_NODE=0x0B`、更多跳数）、改用实时 `BOOTSTRAP_RES` 目标，再按 G0 参数重跑。**v2.4.19 已按此修完**：plateau 改按路由表增长以恢复 `MAX_FIND_HOPS=10`，发布/搜索目标改为「`0x29` 已验证 + 真实 KadID 在责任区内」，不再盲发最近 N 个。**v2.4.21 已按 G0 参数（`sample_size=3` / `0.2 pps`）跑完第三轮**：验证覆盖修复生效（单样本 `verified` 8–12 → 27–30，`known` 86–127 → 138–165），`closest_top_chunk` 首次逼近 `SEARCHTOLERANCE`（2^24），但 `0x33`×11 / `0x43`×2 / 探针×9 **全部静默**；三轮合计 `0x21`→`0x29` 应答 86/99（87%）而索引操作 0/19（0%），Fisher p = 3.7e-14 —— 瓶颈是**索引操作本身的门禁**（疑似需先 `HELLO` 互认，或 `0x33`/`0x43` 载荷与 aMule 解析器不一致），**不是样本量、不是目标选择、也不是网络**。扩大样本已被证伪为有效手段。下一步见 [PLAN.md §14](../../tests/spikes/s2/PLAN.md)。
- **✅ S2 判 `pass`（2026-11-10，v2.4.26 / v2.4.27 / v2.4.28）**：§14 的「索引操作层门禁」归因被**证伪并撤回** —— 真因是
  Kad tag 帧头写成了 ed2k/met 的 `[type|0x80][name:1]`，而 aMule 的 Kad 路径走 `CFileDataIO::ReadTag`
  （名字恒为 `u16 长度 + 字节`，且不认 `STRn`/`BLOB`），第一个 tag 就抛异常，`PUBLISH_RES` 那一行永远执行不到。
  用局域网真实 aMule 做裁判二分（0 tag 回包、1 tag 静默）定位后修正 codec，第七轮公网首次得到
  **`PUBLISH_RES`（`load=1`，302 ms）** 与 **`SEARCH_RES` 命中**（265/265 字节零残余，5 个 tag 原样返回）；
  随后 `split-probe` 两进程 A/B：`split-a` 发布 → `split-b`（不同 socket/源端口、不同 KadID 种子、不同 bootstrap 入口）
  独立重走 tolerance zone 后取回，返回的 descriptor 携带 A 的源端口，**跨节点可取回成立**。
  由项目所有者指令「补一轮 B，成功后直接判 pass」登记 `S2.status = pass`。证据：
  `spikes.json` 的 `observations.p4_execution_v2427` / `ab_two_process_2026_11_10`，过程见 [PLAN §19–§21](../../tests/spikes/s2/PLAN.md)。
  **边界**：只判「接纳性」；R-02 的「按运营速率是否被当污染」仍需 M4 前按实测拒绝率复审，见 [RISK R-02](../05-quality/RISK.md)。
- **ADR-011 L1 / L2 已在探针层落地（2026-11-11，v2.4.31）**：L1 用 `MD4` 无前缀关键词在真实 aMule 上打通字典互通；L2 补齐 `0x44` / `0x34` 源字典与最小标准 eD2k TCP 下载/上传栈 + 最小上传队列（`tests/spikes/s2/ed2k-mini`）。回归：`kad-mini` 21/21 + 48/48 + 5/5、`ed2k-mini` 31/31 + 26/26 + 3/3 回环闭环、真实 eMule `HELLO` 握手成功；`PROTO.md` 升 v2.5 补 §2.2，`PROTOCOL_VERSION = 1` 与 T0 golden 未动。**证据全部是 RFC1918 / 127.0.0.1、0 个公网报文，不判 pass、不回填 `spikes.json`，G0 仍未通过**。缺口：该 LAN 对端共享文件数为 0，「从旧客户端下载」只有自两端回环证据，M1 须换真有共享文件的对端补测并实测 credit 排队代价（R-15）；Q9 / V-04 已结案，新增 [Q10](OPEN-QUESTIONS.md)（`capabilities.ed2k` 语义）待 M1 定稿。详见 [PLAN §22–§23](../../tests/spikes/s2/PLAN.md)。
- **S1 判据已齐备（2026-11-11，v2.4.32）**：`tests/spikes/s1/` 新增 `cargo run -- two-peer`，两个独立 librqbit 9.1.0 Session 在 `127.0.0.1` 完成标准 BT Peer Wire 分片传输（1 MiB / 64 片，seeder 上传限速 256 KiB/s）。leecher 从 `progress=0` 起，在 262144/1048576 中途 `pause` 900 ms 位图不前进、不回退，`unpause` 后 `finished=true` / 1048576；seeder `uploaded_bytes=1048576`、leecher 恢复后 `fetched_bytes=786432`（48 片），落盘 64/64 片 SHA-1 匹配、0 mismatch、逐字节等于确定性样本。**连续 4 轮结果一致**，C3/C4 由 `partial` 升为 `verified`，连同 `probe` 的 C1/C2，**S1 四条判据 4/4 齐备**；`probe` 子命令回归无变化。证据 `reports/s1-two-peer-*.json`，登记于 `spikes.json` 的 `S1.observations.two_peer`；见 [S1 README](../../tests/spikes/s1/README.md) 与 [ADR-002 §S1 判据补齐](../02-architecture/adr/ADR-002-bt-engine.md)。
  **边界与治理**：全部为 `127.0.0.1` 回环、0 个公网报文；同主机双 Session，未覆盖第三方 BT 客户端 / 跨主机 / NAT（属 G3）。`crate.rqbit` 阻塞项已解除（`S1.blocked_by` 置空）。`S1.status` 已于 2026-11-11 由实验执行人依 `two-peer` 4/4 `verified` 证据手工回填为 `pass`，[ADR-002](../02-architecture/adr/ADR-002-bt-engine.md) 据此定稿为「已接受」（选项 A：采用 `rqbit`）；[ADR-001](../02-architecture/adr/ADR-001-kad-network.md) 定稿条件已满足但仍待项目所有者签署 `public`/`private` 默认模式（治理动作，非技术缺口）〔该签署已于 2026-11-13 完成，`public`，见本节末尾〕。
- **S3 已启动（2026-11-11，v2.4.34）**：`tests/spikes/s3/` 新增零依赖双栈探针，本地双 HashMap（KAD 16B + BT 20B）在顺序 + 并发读写下**串扰/泄漏 = 0**（S3-C1 verified），双栈索引估算 10k/栈 ≈2.26 MiB、50k/栈 ≈11.08 MiB，均远低于 NFR-05 的 100 MB（S3-C2 verified 结构性上界）。属本地数据结构证据，不做真实 DHT 网络加入；`S3.status` 保持 `not_run`，最终 pass 须 M1 真实双栈集成 + G3 兼容性矩阵。详见 [S3 README](../../tests/spikes/s3/README.md)。
- 未开始：`Cargo.toml` 与 crate 骨架（按 M0 门禁刻意推迟，见 [src/README.md](../../src/README.md)；L2 参考实现按同一门禁暂放 `tests/spikes/`，G0 通过后迁入 `cr-ed2k`）、S4–S7 全部实验（1 万文件影子索引、uTP 退让、NAT 矩阵、4 GB 造种基准）。S3 已启动（[双栈结构化探针](../../tests/spikes/s3/README.md)，S3-C1/C2 结构性 verified，`status` 仍 `not_run`）。仍缺第三方 BT 客户端与 M1 二进制，`CliAdapter.wired` 保持 `False`；实时阻塞项以 `m0_preflight.py` 输出为准。
- **G0 剩余缺口清单（2026-11-11）**：① S1 状态回填（**已于 2026-11-11 完成**：`S1.status=pass`，[ADR-002](../02-architecture/adr/ADR-002-bt-engine.md) 定稿）；② S3–S7 五项实验尚未开工；③ [ADR-001](../02-architecture/adr/ADR-001-kad-network.md) 定稿与所有者签署（[ADR-002](../02-architecture/adr/ADR-002-bt-engine.md) 已于 2026-11-11 定稿）；④ 技术路线冻结评审。`m0_preflight.py` 当前报 `G0 就绪: False`、3 个阻塞项（第三方 BT 客户端、M1 二进制、CliAdapter 接线），这三项偏向 T0/G1 工程接线，**装齐它们并不能替代上述 G0 判据**。
- **S1 第三方客户端互操作轮已执行并通过（2026-11-11）**：按用户指令以本机 **Motrix Next**（捆绑 aria2 1.36.0）作第三方 seeder，rqbit `cross-lee` 直连 `127.0.0.1:16881` 拉取确定性 payload（128 片 × 16 KiB），**128/128 片 SHA-1 全部校验通过**（`all_pieces_verified=true`）。`S1.status` 维持 `pass`，结果仅作 G3 兼容性矩阵素材，登记 `spikes.json` 的 `cross_client_round`（operator attest 依用户指令满足）。
- **S4–S7 已推进（2026-11-11）**：**S4 = `pass`**（`tests/spikes/s4/` 真实 Rust 影子索引模型 + Windows 工作集实测：1 万文件 ≈7.79 MiB ≪ 100 MB，5 万 ≈15.9 MiB 兼满足 NFR-05，20 万 ≈53 MiB 仍有余量；R-06 去险）；**S7 = `pass`**（4 GB 造种基准 4.14 s / 989 MB/s、峰值 RSS 29.3 MiB、Idle 优先级；R-07 去险）；**S5 / S6 = `not_run`（分析就绪）**——S5 的 NFR-03 双层控制（令牌桶 20% 上限 + uTP/LEDBAT）中「前台劣化 ≤5%」须真实拥塞链路实测（M1/G3），S6 的 NAT 矩阵为分析型估计（含中继可达率 ≥95%），量化判据须 M2 真实多 NAT 实测；均按治理规则不虚判 `pass`。
- **G0 剩余缺口清单（2026-11-11 第二次更新）**：① ~~S1 状态回填~~ ✅；② ~~S4 / S7~~ ✅；剩余：S3 / S5 / S6 结论（S3 待 M1 真实双栈集成 + G3 矩阵；S5 待 M1/G3 真实拥塞实测；S6 待 M2 多 NAT 实测）；③ [ADR-001](../02-architecture/adr/ADR-001-kad-network.md) 定稿与所有者签署；④ 技术路线冻结评审。`m0_preflight.py` 报 `G0 就绪: False`：`g0_pending_spikes = S3,S5,S6`，其余 3 个 MISSING 为 T0/G1 工程接线（M1 二进制、CliAdapter、第三方下载器 PATH 标准名——Motrix Next 已装机并在 S1 证明互通，仅名称未在 PATH）。**装齐工程项不能替代上述 G0 判据**。

- **G0 条件冻结生效（2026-11-13，v2.4.37）**：项目所有者显式签署 [ADR-001](../02-architecture/adr/ADR-001-kad-network.md) 默认模式 `public`（定稿「已接受」），并批准 **G0 条件冻结**——豁免 S3 / S5 / S6 在 G0 时点给出最终结论（状态仍 `not_run`、不虚判），M1/M2 按 [G0-REVIEW §3](G0-REVIEW.md) 必测回填；任一不达标须按 fallback 降级并重新提交冻结评审。
- **本轮三项真实量测（2026-11-13）**：
  - S3：`tests/spikes/s3/dualstack_io.py` 真实 UDP 双栈并发，1437/1437 跨命名空间畸形帧被拒、**0 误路由 / 0 丢包**，总带宽 3.28 Mbit/s（≈两栈之和）、RSS Δ0.93 MiB，C2 带宽由估算升级为实测。
  - S5：`tests/spikes/s5/qos_bench.py` 真实 TCP 双流 + 令牌桶 + 瓶颈整形：后台上行硬卡 ≤20.25% 成立，**但默认 20% 配置前台劣化 20.12%**（退让模型 15.0%），ratio=0.05 → 6.19%，**ratio=0.02 → 4.03%**。结论：NFR-03 ≤5% 在默认配置下**未达成**，M1 默认值须按实测回调，R-07 未完全去险。
  - S6：`tests/spikes/s6/stun_probe.py` 取得首个真实 NAT 样本：`192.168.1.210` → 映射 `112.5.60.4:36764`，跨 4 台 STUN 映射不变（cone 类）、公网 UDP 可达；**UPnP IGD 与 NAT-PMP 均不可用**，二跳为公网、未见 CGNAT。穿透栈实际依赖打洞与中继，R-04 不可按「UPnP 可用」假设估计。
- **工程门禁收敛（2026-11-13）**：`m0_preflight.py` 的第三方 BT 客户端检查改为证据驱动识别 Motrix Next / aria2（须 S1 `cross_client_round` 已执行且 `all_pieces_verified=true`），由 `MISSING` 转 `OK`，阻塞项 **3 → 2**；剩余均为 M1 工程接线（M1 二进制、CliAdapter），不属 G0 判据。
- **G0 剩余缺口清单（2026-11-13 第三次更新 / 冻结后）**：① ~~S1 状态回填~~ ✅；② ~~S4 / S7 量测~~ ✅；③ ~~ADR-001 签署~~ ✅（2026-11-13 `public`）；④ ~~技术路线冻结评审~~ ✅（条件冻结，见 G0-REVIEW）；**剩余为 M1/M2 必测回填项**：S3（M1 真实双栈 + G3 矩阵）、S5（M1/G3 真实拥塞链路 uTP 实测 ≤5%）、S6（M2 四类 NAT 可达率）；以及 M1 工程接线（M1 二进制、CliAdapter.wired）与 M4 前复核（R-02 拒绝率、R-11 书面法务意见）。`m0_preflight.py` 仍报 `G0 就绪: False`（2 个工程阻塞项 + `g0_pending_spikes = S3,S5,S6` 治理豁免项），`--mode real` 继续 `BLOCKED`。- 立即下一步见 [OPEN-QUESTIONS §3](OPEN-QUESTIONS.md)：v2.4.10 跨主机 STUN 对照在本机与 LAN eMule 机器上同得 `BLOCKED` / 退出码 2；v2.4.11 新增 KAD 专用探针确证本机不可达；v2.4.12 该机 `Kad 网络` 面板否证 firewalled 假设，但源码复核显示「打开」是入站 DNAT 即可满足的入站测试；v2.4.13 该机 KAD 专用探针已执行得 0/3 / 退出码 2，本机另用新鲜 10 目标宽扫 0/10，并按 eMule 官方帮助澄清「下载/搜索正常」不等于 KAD 出站可用（详见 [PLAN.md §10](../../tests/spikes/s2/PLAN.md)）。**工程决策已与归因解耦：本网无独立客户端被证明可跑 P4，直接换到高位 UDP 未被过滤的网络** → 先跑诊断得 0 并刷新 `nodes.dat`，再由实验执行人显式**重跑 S2 P4 实网小样本**（最小 3 条 Key、0.2 包/秒、逐次原始记录、三桶分类），再由人工回填 `S2.status`。剩余 `Kademlia` 方法搜索 / 该机新鲜宽扫 / 统计计数只用于收窄归因，不阻塞换网；~~S1 补齐双 peer 传输~~（**已于 2026-11-11 完成，见上**），S3–S7 在 G0 前补齐；G0 通过后编译 M1 二进制，再按骨架 §5 完成第 6～9 项接线。

- **M1 开工与 T0 真实验收（2026-11-13，v2.4.38）**：门禁复核结论——**M1 可开工**（G0 条件冻结已签署；preflight 的 2 个剩余阻塞项恰为 M1 自身工程接线），**M2 不可开工**（§2 依赖 M1/G1）。本轮按 [src/README.md](../../src/README.md) 创建根 `Cargo.toml` + 17 crate + 3 bin（全部 std-only，`cargo test --workspace --offline` 27 单测全绿），实现 `coldrevived` / `coldrevive-cli` 的 CLI v1 契约与 20 条真实观测；`CliAdapter.wired` 置 `True` 并保留环境级防呆。设三个二进制环境变量后 `--mode real` **21/21 PASS、FAIL 0、`evidence_valid=true`**（报告 `tests/e2e/t0/reports/t0-20261113T075155Z-real.json`），数据面由第三方 aria2 真实完成 BT 下载与逐片 SHA-1 校验。首轮 3 个失败（状态跃迁累积 / 重放误报重复激活 / `residual_pids` 误判）均已如实记录并修复后复跑全绿。
- **M2 合法前置（2026-11-13）**：M2 侧 10 个 crate 仅建骨架；按 S5 实测把 `background_upload_ratio` 默认由 `0.2` 回调为 `0.02`（[CONFIG](../04-protocol/CONFIG.md) 2.1）；`cr-nat` 登记 S6 四类 NAT + CGNAT 矩阵与 R-04 ≥70% 阈值；`cr-engine` 固定 `Engine` Trait 边界。**以上均不宣称 G2 达标，也不改变 S3/S5/S6 的 `not_run` 状态。**
- **G0 剩余缺口清单（2026-11-13 第四次更新 / M1 开工后）**：① ~~S1 状态回填~~ ✅；② ~~S4 / S7 量测~~ ✅；③ ~~ADR-001 签署~~ ✅；④ ~~技术路线冻结评审~~ ✅；⑤ ~~M1 二进制 / CliAdapter 工程接线~~ ✅（本轮完成）；⑥ ~~T0 单机回环真实链路~~ ✅（21/21 PASS）；**剩余（G1 出口 / M2 前置）**：T1 局域网双机 + 真实 NAT 全链路；S3 真实双栈集成 + G3 矩阵；S5 真实拥塞链路 rqbit uTP ≤5% 实测；S6（M2）四类 NAT 可达率实测；M4 前 R-02 拒绝率复审与 R-11 书面法务意见。**`T0 evidence_valid=true` 只覆盖 T0，不等于 G1；M2 保持 `blocked_by_G1`。** `m0_preflight.py` 的 `g0_ready` 算法按 [G0-REVIEW §6](G0-REVIEW.md) 保持不变，工程阻塞项清零但豁免项未结案时会打印提示。

- **G0 剩余缺口清单（2026-11-13 第五次更新 / T1 与 S5 推进后）**：① ~~S1 / S4 / S7 回填~~ ✅；② ~~ADR-001 签署~~ ✅；③ ~~技术路线冻结评审~~ ✅；④ ~~M1 二进制 / CliAdapter 接线~~ ✅；⑤ ~~T0 单机回环真实链路~~ ✅（21/21 PASS）；⑥ **T1 harness + M1 跨主机寻址已落地**，单机预检（`aliases` / `nic` 两模式）各 10 PASS / 1 SKIP、`evidence_valid=false`，但 `--mode real` 因**只有一台物理主机**明确 `BLOCKED`；⑦ **S5 真实 librqbit-utp 0.7.0 栈量测完成**，并源码核实该版本**仅 CUBIC、无 LEDBAT**（`prefer_utp` 不带来退让），`ratio=0.02` 实测前台劣化 2.70%；**剩余（G1 出口 / M2 前置）**：T1 两台真实物理机 + 真实 NAT 全链路（且需先补 NAT 穿透栈，M1 当前无 UPnP/打洞/中继）；S3 真实双栈集成 + G3 矩阵；S5 `tc/netem` 或跨主机真实拥塞链路实测；S6（M2）四类 NAT 可达率实测；M4 前 R-02 拒绝率复审与 R-11 书面法务意见。**T0 / T1 预检的 PASS 均不等于 G1；M2 保持 `blocked_by_G1`，S3/S5/S6 仍 `not_run`。** 机读口径：`spikes.json` 的 `t1_progress`、`m1_progress.g1_remaining`、`S5.observations.utp_real_2026_11_13`。详见 [T1 README](../../tests/e2e/t1/README.md) 与 [S5 README](../../tests/spikes/s5/README.md)。

- **T1 环境约束（2026-11-13 实测）**：`t1_netprobe.py` 的 25 组真实 UDP 探测显示，本机同一 IP `5/5` 可达、跨 IP 仅 `6/20`（全部只在回环别名之间），物理网卡与 Hyper-V 交换机双向 `WSAENETUNREACH (10051)`；WSL / 第二台虚拟机被安全策略禁止，未做绕过。因此单机无法伪装双机，T1 必须换真实第二台物理机。〔**已于 2026-11-14 由用户部署第二台物理主机解决**，见下条〕

- **G1 通过 / M2 开工（2026-11-14，v2.4.46–47 状态更新）**：
  ① 用户部署第二台物理主机 B（192.168.1.209 / DESKTOP-CCE53RF），与 A（192.168.1.210 / DESKTOP-DJQSC95）组成真实双机；
     T1 `--mode real --refresh-nat` **11/11 PASS、`evidence_valid=true`**（双机 machine_id/host 互异、跨主机 KAD 发布发现、UDP WAKEUP v1、P95 2.0 ms、复活 30/30、第三方 aria2-next 3.1.0 标准 BT 下载闭环、现场 STUN 探针、golden 契约、无残留）。
     叠加 T0 21/21 → **G1 通过，`m2_gate` 由 `blocked_by_G1` 改为 unblocked**。
  ② **M2/W3.3 第一刀**：`cr-nat` 接入 `coldrevived` 复活路径——`cr-core` 可选 `nat` 配置段、
     `cr-nat::endpoint` 候选计划与 tracker 地址决策、`cr-nat::holepunch` 单 socket 打洞 / 中继回退、
     `coldrevived/src/nat_path.rs` 的 `nat` CLI（`probe` / `advertise` / `peer` / `plan` / `wake` / `tracker` / `status`）、
     `/nat/advertise`、`/announce` 按请求方 IP 做私网/公网 peer 分流。
     STUN 探测复用唤醒监听 socket；打洞帧与唤醒帧复用同一 UDP socket；`PROTOCOL_VERSION` 与 T0 golden 不变。
  ③ **[T2 本地接线验收](../../tests/e2e/t2/README.md)** `10/10 PASS`（mock STUN + mock 中继桥，真实 UDP/TCP/HTTP/CLI 观测），
     `evidence_valid=false`；T0 `--mode real` 回归 **21/21 PASS**，`cargo test --workspace --offline` **74/74**。
  ④ **剩余（G2 出口）**：S6 四类真实 NAT（含 CGNAT）可达率矩阵；S3 真实双栈集成 + G3 矩阵；
     S5 真实拥塞链路 ≤5% 实测；M2 其余 10 个骨架 crate 的内置引擎 / 资源治理实现；
     M4 前 R-02 拒绝率复审与 R-11 书面法务意见。**S3/S5/S6 状态仍 `not_run`，不得据 T2 判 G2 达标。**
     机读口径：`spikes.json` 的 `m2_progress`、`t1_progress.design_gaps`、`S6.observations.m2_wiring_2026_11_14`。

- **M2/W3.4 已落地（2026-11-14，v2.4.49）**：把 `remaining_for_g2` 中可在本机闭环的
  「生产中继服务端 + 持有者侧订阅」收口 —— `cr-nat::relay_server`（纯帧路由、目标未注册只计
  `dropped` 不伪造应答、1 MiB 帧长上限）、独立 `coldrevive-relay` 二进制、`coldrevived/src/relay_sub.rs`
  持有者订阅线程（真实 UDP 往返取回真实 `WAKEUP_ACK`）、`relay::ephemeral_session_id` 一次性会话注册。
  [T2](../../tests/e2e/t2/README.md) 的 mock 中继桥已换成真实服务端，`--mode local` **10/10 PASS**
  （`delivered=2 / dropped=0`）、`--self-test` 3/3；`cargo test --workspace --offline` **80/80**；
  T0 `--mode real` 回归 **21/21**。**`nat` 段缺省时订阅线程不启动，T0/T1 行为不变。**
  机读见 `spikes.json` 的 `m2_progress.scope_done.w34_relay` 与
  `S6.observations.w34_relay_2026_11_14`（`evidence_valid_for_pass=false`、`matrix_coverage=0/4`）。
- **M2/W3.5① 已落地（2026-11-14，v2.4.50）**：按「先审计测试条件、只跑满足条件的实验」推进。
  ① 新增 [条件探针](../../tests/spikes/probe_conditions.py)：只读真实 STUN / HTTP / 二进制 CLI /
  IPv6 / 虚拟出口探测，判定 S3 / S5 / S6 均为 `PARTIAL_RUNNABLE`（可跑附件实验、不可判 pass）——
  无管理员权限、无 `tc/netem`、WSL 被安全策略禁止、无全局 IPv6、虚拟交换出口不可达、仅 1 类真实 NAT 且无 CGNAT。
  ② **S3**：新增 [M1 双栈跨主机集成](../../tests/spikes/s3/m1_dualstack_integration.py)，两台不同物理主机上真实
  `coldrevived` 进程，**17/17 PASS**（双栈 ID 32/40 hex 且互不相交、独立复刻与 Rust 输出逐项一致、并行压测
  120 帧 `misrouted=0`、跨主机 UDP 真实往返、畸形帧不命中）。
  ③ **S5**：真实 `librqbit-utp 0.7.0` 栈 5 轮复跑，默认 `0.2` 档前台劣化 **14.78%**（不达标），
  `0.05` 档 4.58%、`0.02` 档 3.23%；仍为本机用户态整形，不构成 NFR-03 pass 证据。
  ④ **S6**：新增 [NAT 行为精细分类](../../tests/spikes/s6/nat_behavior.py)（RFC 3489 Test II/III +
  **独立对照 socket**，实测唯一出口为 `Endpoint-Independent Mapping + Address-and-Port-Dependent Filtering`
  / port-restricted cone，medium）与 [四类 NAT 矩阵执行协议](../../tests/spikes/s6/nat_matrix.py)
  （每类 ≥30 次真实唤醒 × direct/relay 两路径、签 attestation、成功只认真实 `WAKEUP_ACK`）；
  `--dry-run` 与 `--aggregate` 均如实 `BLOCKED`、`matrix_coverage=0/4`。
  **所有新证据一律 `evidence_valid_for_pass=false`；S3 / S5 / S6 状态仍 `not_run`，G2 未达标、未宣称**；
  分类样本不等于可达率矩阵，真实公网 STUN 单出口不计入覆盖率。
  机读见 `spikes.json` 的 `m2_progress.scope_done.w35_*`、`g0_review.w35_experiments_2026_11_14`
  及 S3/S5/S6 的 `observations.w35_*`。
- **M2/W3.5② 已落地（2026-11-15，v2.4.51）**：在用户提供的 Ubuntu Server（192.168.1.221）上建成
  [NAT 实验室](../../tests/spikes/s6/nat_lab/README.md) —— `setup_nat_lab.sh` 用 `ip netns` + veth + bridge
  建 5 套拓扑（full-cone / restricted-cone / port-restricted-cone / symmetric / cgnat 双 NAT），
  NAT 由 `iptables-legacy` 在网关 netns 内**真改写**（SNAT 映射、`--random-fully` 对称型、
  `ipset hash:ip,port,ip` 做受限锥跟踪、锥形网关另加保留端口 1:1 DNAT），配 `local_stun.py`
  本地 STUN（RFC 5389 + RFC 3489 `CHANGE-REQUEST`）避免 VM 自身出口 NAT 叠加遮蔽。
  ① 分类 `5/5` 与建网声明一致（full/restricted `high`、port-restricted/cgnat `medium`、symmetric `low`）——
  这是实验室保真度反证；② `run_matrix_lab.py` 拉起真实 `coldrevive-relay` + 两个真实 `coldrevived`
  跑 30 次 × 2 路径 × 5 环境：`direct` 仅全锥 **30/30**，其余四类 **0/30**，`relay` **5/5 均 30/30**。
  ③ 由此定位到真实工程缺口：`NAT_PUNCH` 目前**单向**，受限锥及以上必须**双向打洞 / 会合**。
  **所有证据 `evidence_valid=false`、`evidence_scope=vm-namespace-lab`；S3/S5/S6 仍 `not_run`、G2 未达标**；
  机读见 `spikes.json` 的 `m2_progress.scope_done.w35b_lab` 与 `S6.observations.w35b_lab_2026_11_15`。
- **M2/W3.6 已落地（2026-11-15，v2.4.52）双向打洞 / rendezvous**：把 W3.5② 的 `direct` 0/30 归因到
  具体一步 —— `NAT_PUNCH` 单向，持有者只回 `NAT_PUNCH_ACK` 不主动回打，受限锥及以上网关对首个入向包
  直接丢弃。实现：① `NAT_PUNCH` 携带 `back`=请求侧自身映射候选（只接受可路由 IPv4、去重、
  `MAX_BACK_TARGETS=4`、每目标 2 帧防放大）；② 持有者从唤醒监听 socket **主动回打**（回打帧不再带
  `back`），并加令牌桶限流；③ 请求侧**一次唤醒只绑一个 socket**：同 socket STUN 取自身映射 → 向直连
  候选热身 → **经中继**送 `back` → 同 socket 逐候选打洞+唤醒；④ `WakeAttempt` 新增 `peer_punched`
  与 `punch_acked` 分开记。实验室复测（30 次/路径，请求方固定锥形 NAT，修正了 W3.5② 的对照错误）：
  **受限锥 / 端口受限锥 / 双 NAT CGNAT 的 `direct` 由 0/30 → 30/30**，symmetric 仍 **0/30**（该网关无
  DNAT、映射随目的变化，正确结果，只能走中继），`relay` 六组均 30/30。**新依赖**：双向打洞以中继为
  信令通道，中继不可用时直连退化回只有全锥可通 —— 已写入 `remaining_for_g2`。`cargo test` **88/88**、
  T2 **10/10**。**S3/S5/S6 仍 `not_run`、G2 未达标**；证据 `evidence_valid=false` / `vm-namespace-lab`。
  机读见 `spikes.json` 的 `m2_progress.scope_done.w36_bidirectional_punch` 与
  `S6.observations.w36_bidirectional_punch_2026_11_15`。
- **M2 判据澄清（2026-11-15，v2.4.53）S6 是两条独立条款，不是一条**：
  ① 每类环境在**两台不同物理主机**上各启动 `coldrevived`（`nat_matrix_config.json` →
  `measurement_protocol[0]`）；② `real_nat_evidence`：**真实 NAT 设备**的可核查证据。
  实验室两条都不满足：端点同机两 netns（①）、NAT 由 iptables 合成（②）。
  **加主机只能满足①，永远满足不了②**；再加一条硬限制：**一个网络出口只对应一个真实 NAT 类别**，
  四类 + CGNAT 需要 ≥4 个不同出口，与主机数量正交 —— S6 是**环境数量受限**，不是主机数量受限。
  工具已从布尔 `lab_mode` 改为显式 `--evidence-scope`
  （`real-multi-nat` / `cross-host-lab` / `vm-namespace-lab`），报告逐条给出 `evidence_clauses`
  与 `evidence_invalid_reasons`；「两台主机」判定比 `machine_ids` 的 **host 部分**，
  同机多 netns 不算（`machine_ids` 字符串不同但 host 相同）。
  三条闭合路线见 [nat-matrix.md §13](../../tests/spikes/s6/nat-matrix.md)：
  **A 真实设备级联**（2–4 台真实路由器 + 每类两台主机，条款①②同时成立）、
  **B 跨主机实验室**（第二台 Linux 主机，只满足①，提升保真度）、
  **C 公网多节点实测**（≥8 个真实网络节点，能给出「不同家庭网络下的实际行为分布」这条描述性信息）。
  **注意 2026-11-16 口径变更**：R-04 已改为「尽力」，不再需要「≥70% 是否成立」这个数字（[ADR-012](../02-architecture/adr/ADR-012-r04-best-effort.md)）。
  **推荐 C 为主线、A 为最小合规闭环**；B 仅在拿到第二台 Linux 主机时顺手做。
- **M2/W3.6b 已落地（2026-11-15，v2.4.54）跨主机档位：条款①由 ❌ 变 ✅**：
  上一版把判据拆开之后仍有一句容易被误读的话「实验室是同机两个 netns」。真正的问题不是
  「机器不够」，而是**一次测量里的两个端点都跑在 221 内部**；把请求者挪到 A（192.168.1.210）即可。
  ① 新增 [link_physical.sh](../../tests/spikes/s6/nat_lab/link_physical.sh)：给网关 WAN 口再挂一个
  **物理 LAN 地址**（`192.168.1.241`~`.245`），由 221 在 `ens160` 上 **proxy ARP** 代答，
  网关侧补 `/24` 路由、把实验机与对端钉成静态邻居、插入指向物理地址的 SNAT（对称型保留
  `--random-fully`）。② 新增 [run_cross_host.py](../../tests/spikes/s6/nat_lab/run_cross_host.py)：
  在 A 上运行，ssh 编排 221 侧，`nat wake` 的直连/中继命令都在 A 上执行，
  **测量姿态与真实使用一致**。③ 分类与可达率强制出自**同一条链路**（每次 `up` 后先重测分类）。
  **实测（30 次/路径，`delivered=120 / dropped=0`）**：分类 5/5 与建网声明一致；`direct`
  full-cone / restricted-cone / port-restricted-cone / cgnat **均 30/30**，symmetric **0/30**，
  `relay` 五类 **30/30** —— 与同机 netns 的 W3.6 逐行一致，**说明 30/30 不是「同内核」的假象**。
  报告 `evidence_scope=cross-host-lab`、`hosts=['DESKTOP-DJQSC95','ubuntu']`、
  **条款① `true` / 条款② `false`**、`evidence_valid=false`；**R-04 仍未判定**。
  ④ 顺带发现产品缺陷：`coldrevive-cli nat probe` 五类环境全报 `restricted-cone`，根因是
  `classify_cone_subtype` 比较 **NAT 映射地址**与 **STUN OTHER-ADDRESS**（语义无关），
  该字段此前是恒定值而非测量结果 —— 已在 v2.4.55 修复。
  机读见 `spikes.json` 的 `m2_progress.scope_done.w36b_cross_host` 与
  `S6.observations.w36b_cross_host_2026_11_15`。

- **M2/W3.6c 已落地（2026-11-15，v2.4.55）修分类缺陷 + 把跨主机数字做到可复现**：
  这一轮没有任何"新功能"，全部是把**不可信的读数**变成可信的，因此价值在于"证据边界"而非能力。
  ① **修产品缺陷 `CLASSIFY-CONE-SUBTYPE-FABRICATED`**：`cr-nat/src/stun.rs` 补齐 RFC 3489 Test II/III，
  发 `CHANGE-REQUEST(0x0003)` 并按**是否收到应答**判定（change-IP 应答→full cone；仅 change-port→restricted；
  均无→port-restricted；正向对照都不通→`Unknown`，**不可达不等于受限**）；`classify.rs` 删掉
  `classify_cone_subtype`，改用显式 `FilterBehavior` + `classify_from_filter`。
  修复中又踩到第二个坑：**过滤测试必须用只跟主服务器说过话的 socket**，否则映射探测已把备用地址
  写进网关过滤集，change-IP 会假阳性地把受限锥读成全锥 —— 故新增 `filter_behavior_fresh()`。
  ② **修三处 harness 缺陷**（都不报错，只让成功率不可信）：
  `RESET-NEVER-RAN`（Windows 写出的 `reset.sh` 是 CRLF → 远端 bash 语法错误 → **ipset 复位从未执行**，
  后面每轮都在吃老本）、`ADDR-POOL-COLLISION`（写死的 `.242/.244/.245` **被家庭 LAN 上真实设备占用**，
  punch 打给了别人的机器，而原预检只 `ping`，"有应答"就算通）、
  `LIFECYCLE-SILENT-DEGRADE`（物理口 STUN 没 `setsid`，启动它的 ssh 一退出就被带走 → 分类
  `undetermined`、`nat_type=unknown`，矩阵却照跑、候选只剩中继、成功率依然漂亮）。
  ③ **每条数字都配独立反证**：分类复测 5/5、A 对该地址的 **ARP 应答者 MAC == 221 ens160**、
  每轮 `reset_exit_code=0`、STUN **真实往返** + netns→STUN **收敛等待**（单层约 10s，双层 CGNAT **28.8s**）。
  ④ **最终实测**（30 次/路径）：`direct` full/restricted/port-restricted/cgnat **30/30**、
  symmetric **0/30**、`relay` 五类 **30/30**；数字与 v2.4.54 相同，但那一批是在三个缺陷同时存在时
  拿到的（曾一次 30/30、一次 0/30），**不可复现**。
  报告仍 `evidence_scope=cross-host-lab`、条款① `true` / 条款② `false`、`evidence_valid=false`，
  **S6 仍 `not_run`、R-04 仍不判定**。机读见 `S6.observations.w36c_harness_integrity_2026_11_15`。

- **M2/W3.7 已落地（2026-11-15，v2.4.56）真实 NAT 档位：条款①②首次同时成立**：
  前两档的 NAT 都是我们自己用 iptables 合成的 —— 那是"我们相信 NAT 应该这样"，不是"设备确实这样"。
  本轮把**两个端点都放到真实设备后面**，我方未写任何 iptables 规则：
  持有者 **222**（`192.168.34.222`，ens160 → **112.5.32.34**），请求者 **A**（`192.168.1.210` → **112.5.60.4**），
  中继 **221:7100** 只做信令。新增 [run_real_nat.py](../../tests/spikes/s6/nat_lab/run_real_nat.py)。
  ① **把"真实设备"当可证伪条件验证，而不是当声明**：映射端口（2053~2056）≠ 内部端口 19901 且每次不同
  （无静态映射）、用户只映射了 22/7100（与测试端口无关）、直连 attempt 的目标必须是公网 egress
  （若命中 `192.168.34.222` 则判为 LAN 捷径并拒收）。
  ② **现场推翻了一次假阳性分类**：22:4x 首次分类报 `port-restricted cone`，重跑与手工报文实验一致地给出
  **`symmetric`**（同一 socket、本地端口 50114、目的端口均 3478，三个不同目的 IP → 映射端口
  `2051/2055/2050` 各不相同；EIM 要求映射与目的无关，此处不成立）。
  ③ **因此修掉两个"编造分类"缺陷**：`CLASSIFY-SINGLE-SAMPLE`（`classify_from_mappings` 单样本即返回
  `FullCone` —— 一个目的地址原理上分不清 EIM 与 APDM；改为要求 ≥2 个不同目的地址，否则 `Unknown`，
  且只有确认 EIM 后才用过滤测试细分）、`CHANGE-REQ-NO-SOURCE-CHECK`
  （`change_request_answered` 只校验 tid 不校验回包源地址，服务器忽略 CHANGE-REQUEST 时会被算成
  "change-IP 有应答" → 假 full-cone；改为正对照要求 `src==addr`、change 测试要求 `src!=addr`）。
  顺带修掉一个约 1/3 偶发失败的中继测试（客户端收到帧时服务端计数还没自增）。
  ④ **实测（30 次/路径）**：`direct` **0/30**、`relay` **30/30**，中继增量 `delivered=108 / dropped=0`。
  `direct` 为 0 是 **symmetric 的正确结论**而非缺陷，抓包给出完整因果链：持有者出向回打 2 条
  （`192.168.34.222.19901 > 112.5.60.4.57238`），而 A 打向 `112.5.32.34:2053` 的包**入向 0 条**——
  被真实 NAT 丢弃。报告 `evidence_scope=real-multi-nat`、条款①② 均 `true`、**`evidence_valid=true`（项目首次）**，
  但 `evidence_valid_for_pass=false`、**S6 仍 `not_run`、R-04 仍不判定**。
  **这一档没解决什么**：类别覆盖仍 **1/4 + 0 CGNAT**（一个出口只对应一类，两个真实出口只能覆盖一类）；
  本类 `direct` 0% 不能用来证明"打洞在某类真实 NAT 上有效"。
  机读见 `S6.observations.w37_real_nat_2026_11_15` 与 `m2_progress.scope_done.w37_real_nat`。

- **M2/W3.8 已落地（2026-11-15，v2.4.57）中继去单点化：缺的是状态，不是网络**：
  W3.6 起信令必须经中继，于是"中继可用性"变成了直连的前置依赖。上一轮双实例基线留下一条
  **会红的用例**：A 注册在 `221:7100`、B 注册在 `209:7100`，B 发给 A 的帧到 209 只有 `dropped=1`。
  两个实例都活着、网络全通、帧格式合法 —— 缺口是**注册表每实例私有**，不是网络。
  ① **补三个实例间帧**：`PEER_HELLO(0x05)`（实例互认，一条 TCP 全双工）、`PEER_SYNC(0x06)`
  （本地注册表**整份快照**，覆盖语义）、`FORWARD(0x07)`（来源 id 原样带回，收到后**只本地投递、
  不再转发** → 最多一跳、无环）。用覆盖语义而不是增量，是因为增量在"实例崩了"时区分不出
  "没变化"和"没了"，会留下**幽灵归属**——帧被算成 `forwarded` 然后消失，比报错难查得多。
  ② **实测（两台真实主机）**：跨实例双向 30 轮 **60/60 帧送达**（RTT min 0.3 / max 0.6 / avg 0.3 ms），
  两端 `dropped=0`、`forward_dropped=0`；`relay-221` delivered 31 / forwarded 30 与
  `relay-209` delivered 30 / forwarded 31 互补，与双向帧数一致。
  ③ **快照自愈**：持有者全程不重注册，`taskkill` + `schtasks /run` 重启 relay-209 后首帧 1.0 ms 送达
  —— 新链路建起即重推快照，说明"实例重启"不再需要客户端重连。
  ④ **反证**：同机再起一个 `7101` 实例且**不配 `--peer`**，同一条 `cross` 用例立刻 FAIL
  （`dropped=1 / forwarded=0 / peers=0`）—— 同一条用例在缺同步时立即失败，才说明通过来自协议。
  ⑤ **客户端侧**：`nat.relay` 接受列表（单值等价旧行为），`relay_wake_any` 顺序尝试并聚合每条真实错误，
  `relay_sub` 断开后从下一个中继重试。顺序而非并发：多中继是"可切换"，不是任播。
  **这一轮没解决什么**：不是共识/任播、转发是一次性尽力投递（不重传）、`PEER_HELLO` **无凭证**
  （公网部署前必须补 TLS/身份）、无限流与空闲超时、注册表仍是全量快照。
  它**不产生任何 NAT 类别样本**：S6 仍 `not_run`、`g2_claim=false`、R-04 不判定。
  机读见 `S6.observations.w38_relay_peer_sync_2026_11_15` 与 `m2_progress.scope_done.w38_relay_de_single_point`。

- **M2/W3.9 已落地（2026-11-16，v2.4.58）中继公网生产化：先让它只服务持钥方，再谈摆到公网**：
  W3.6 起直连依赖中继做信令，而 W3.4 的中继是**无认证明文**——任何人可注册任意 id 顶掉别人、
  可监听载荷、可重放。本轮补的是这一层，不是再加一个端口映射。
  ① **传输层**（`cr-nat::secure`，std-only 复用 `cr-hash`）：PSK 双向挑战应答 + HMAC-SHA256
  计数器密钥流 + 逐记录 HMAC；序号严格递增，篡改与重放都表现为「固定序号上 tag 失败」→ 断链，
  不重同步。心跳（`PING`/`PONG`）放在记录层，`relay_sub` 的订阅连接不需要业务保活。
  **明确不是 TLS**：无证书/域名校验、无前向保密、无密钥轮换，未经独立密码学审计。
  ② **公网三道闸**：`--max-conns` / `--rate`+`--burst`（令牌桶，按时间补充）/ `--idle-timeout`
  （先 PING、两轮无应答才断）/ `--max-nodes` / `--handshake-timeout`；计数器分别可归因
  （`conn_cap_rejected` / `rate_limited` / `idle_closed` / `secure_rejected`）。
  ③ **启动策略**：绑非回环地址且无 PSK → **拒绝启动**并打印三种处置方式；明文只允许回环或
  显式 `--allow-insecure`。客户端侧 `nat.relay_key`（64 hex 或 `file:`）写错会打字告警，
  **不静默退回明文**。
  ④ **实测（两台真实主机）**：`pair` PASS；`latency` 30/30（min 0.30 / p50 0.88 / max 1.41 ms，LAN）；
  跨实例加密投递 60/60 帧（avg 0.4 ms），两端 `dropped=0`、`forward_dropped=0`；
  两实例 `peers=1`、密钥指纹一致。**三条反证**：错误 PSK / 明文客户端均被拒且计入
  `secure_rejected`，无密钥绑 `0.0.0.0` 拒绝启动。单测新增 12 条（`cargo test` 113 passed）。
  ⑤ **公网入口仍未打通（已纠正上一轮的错误结论）**：`112.5.32.34:57100 → 192.168.34.222:7100`
  实测超时；同一 CPE 上 `54022 → 22` 27 ms 可达，222 上按**对端公网 IP** 抓包 0 包
  （`ufw` inactive、`iptables` ACCEPT、`0.0.0.0:7100` LISTEN 均已排除）→ 是这条映射自身没投递，
  与中继无关。**因此本轮没有任何跨公网时延数字**，LAN 的 0.85 ms 不外推到公网。
  它**不产生任何 NAT 类别样本**：S6 仍 `not_run`、`g2_claim=false`、R-04 不判定。
  机读见 `S6.observations.w39_relay_hardened_2026_11_16` 与 `m2_progress.scope_done.w39_relay_hardened`。

- **M2/W3.10 已落地（2026-11-16，v2.4.59）出口类别清单：条件不齐时先把样本沉淀下来**：
  起因是一个合理但会误判的设想——「能不能用现有两个公网 IP 一次验证一类，不追求凑齐？」
  「一次验证一类」本来就是矩阵的工作方式，但把它读成「分五次做」是错的：一个出口在任一时刻
  只表现为**一个**真实类别，同一个出口测五天得到同一个类别五条样本，不会多出一格。
  ① **正确形态**：串行有用的是**换出口**再测（同一套工具，只改 `--tag egress=`）；
  配置变体（CPE 的「全锥 NAT / NAT 加速」开关）可测，但必须标 `variant` 且**不计入独立出口覆盖**。
  ② **新增** `coldrevive-nat --census <jsonl>` / `--report <jsonl>`：把每次探测沉淀成 JSONL
  清单，记录 `nat_class` + 正交两维（`mapping_behavior` / `filtering_behavior`）+
  `observations`/`distinct_mappings`（结论依据）+ `double_nat`（CPE 自报 WAN 与 STUN 映射不一致
  ⇒ 中间还有一层，运营商 CGNAT 的典型形态）+ `variant` + 防重 `sample_id`。
  为此 `TraversalReport` 新增 `filter_behavior` 与原始 `observations`——此前算完即丢，
  报告能说「是 port-restricted-cone」却说不出依据。
  ③ **三条纪律写进代码**：同一出口同一 `variant` 出现两个类别 ⇒ `unresolved`，**整条不进清单**；
  `matrix_coverage="none"`/`r04_judgeable=false`/`s6_status="not_run"`/`g2_claim=false`
  是常量而非计算结果（清单在原理上不含可达性数字）；读回遇未知字段报错带行号，不跳过。
  ④ **实测**：A 机家宽出口 `112.5.60.4` = `port-restricted-cone`（eim + port-restricted，
  2 个目的地址映射一致）。结合 W3.7 对 `112.5.32.34` 的 APDM 结论，
  **现有两个出口本来就是两类**，缺的是 `full-cone` / `restricted-cone` / `cgnat`。
  ⑤ 单测新增 11 条（`cargo test` 125 passed）。它**不产生任何可达性数字**：
  S6 仍 `not_run`、`g2_claim=false`、R-04 不判定。机读见
  `m2_progress.scope_done.w310_egress_census`，方法见 `tests/spikes/s6/nat-matrix.md §18`。

- **M2/W3.11 已落地（2026-11-16，v2.4.60）R-04 改为「尽力」：撤掉一个不该许的承诺**：
  项目所有者明确「不能承诺具体数字，只能是尽力，我们是提供一个可能性，不是确保实现」。
  这不是「达不到所以放宽」，而是三点：① 产品卖的是「多一条能叫醒机器的路」，不是可达率 SLA；
  ② 阈值会污染测量 —— 「测不到 70%」会被读成「不合格」，逼出「挑环境」或「填格子」两条坏路，
  后者正是本项目反复在打的那类缺陷；③ 分母（「所有家用 NAT」）无法抽样，5 个样本算出的百分比
  没有统计意义却会被当 SLA 引用。
  落地：删 `R04_MIN_REACHABILITY`，改 `R04_STANCE="best-effort"` + `R04_NUMERIC_COMMITMENT=None`
  （保留字段名让机器读到「明确不给数」），加单测防阈值被加回；矩阵配置换成 `s6_pass_criteria` 四条
  定性要求；`nat_matrix.py` 不再做阈值比较（自检 17/17）；RISK R-04 触发条件改为
  「某类环境中直连与中继回退同时失败」。**中继回退改为常开**，不再等一个永远不会到来的触发条件。
  **一条强度都没放松**：条款①②与 `evidence_scope` 分层不变，`S6.status` 仍 `not_run`、
  `g2_claim=false`。决策记录 [ADR-012](../02-architecture/adr/ADR-012-r04-best-effort.md)，
  方法见 [nat-matrix.md §19](../../tests/spikes/s6/nat-matrix.md)。

- **M2/W3.12 已落地（2026-11-16，v2.4.61）借 eMule 的 LowID 自我声明**（[ADR-013]）：\n  所有者质疑「eMule 同样存在这几类 NAT 且多为 LowID，为什么不直接借鉴」。回答：**借**——\n  每个节点自己探测、自己声明可达性类别（`direct`/`relay-only`/`unknown`），注册即上报，\n  别的节点可先查再决定路径；**不借**——LowID 即终点（我们能换一条路：中继转发的是几百字节\n  信令不是整个文件）、HighID=谁都能连（我们的 direct 是「配合打洞前提下可直连」）。\n  落地：`cr-nat::reach` + 四类纯追加帧（0x08–0x0B）+ 中继声明表与 gauge + 订阅线程注册即声明/\n  探测即重声明 + `coldrevive-nat --lookup` 诊断查询。纪律在代码里：`unknown` 永远不许当 lowid 用、\n  cgnat 不自动分类、TTL 过期降级、伪造快照拒、断开即清理。**部署顺序先升中继再升客户端**。\n  边界：唤醒路径尚未接入「先查再打洞」，本轮只交付原语 + 诊断消费，不宣称节省任何一次超时。\n\n- **M2/W3.13 已落地（2026-11-16，v2.4.62）中继数据面字节预算**（[ADR-014](../02-architecture/adr/ADR-014-relay-data-budget.md)）：
  所有者提出「数据中转要设阈值，别把中继带宽爆了」。落地为 `Limits.data_byte_rate`
  （默认 512 KiB/s，按部署机带宽用 `--data-rate` 调）与 `data_burst_bytes`（默认 2 MiB），
  全局令牌桶、整帧放行或拒绝。**≤4 KiB 的帧视为唤醒信令，绕过预算**，只受既有每连接帧速率
  约束——中继是信令前置依赖，不能因数据面拥塞把唤醒一起掐断。超限帧不进路由，计
  `bandwidth_limited` / `bandwidth_limited_bytes`，与 `dropped`（找不到目标）分开，
  `RELAY_LIMITS` 与 stats JSON 均可见。这是**部署侧资源护栏，不是可达率承诺**，
  与 ADR-012 口径一致。新增 2 条单测（信令绕过 + 整帧拒绝/按时间补充），`cargo test --workspace --offline`
  **145 passed / 0 failed**；真实进程启动验证过 `--data-rate` 回显与 stats JSON 三个新字段。

- **M2/W3.14 已落地（2026-11-16）标准协议互通基线核验**：把 [TEST §3 兼容性矩阵](../../docs/05-quality/TEST.md)
  的 8 行落成 [compat-matrix.toml](../../tests/fixtures/compat-matrix.toml) + 只读核验器
  [compat_matrix.py](../../tests/e2e/g3/compat_matrix.py)。核验器只清点客户端可用性与历史素材，
  `g3_status` / 每行 `g3_verdict` 恒为 `not_run`，`--self-test` 3/3 守这条纪律。
  本机实测：7 行 `blocked_no_client`，只有 Motrix Next（aria2 1.36.0）有 S1
  `cross_client_round` 的 128/128 片校验素材。**不是 G3 通过**，矩阵未全绿。
  同轮 **W3.14b（v2.4.63）** 把 S2 探针里的 MD4 / eD2k hash 迁入生产 `cr-hash`
  （aMule Red 分块规则 + 标准 `ed2k://` 链接），补 3 条单测，148 passed / 0 failed。
  这是「旧客户端能真正下载」的生产侧前提，不是宣称已完成 eMule 互通。
- **W3.15（2026-11-16）**：所有者提供三台可 SSH 的 LAN 主机，G3「本机无第三方客户端」卡点解除。
  新增 [local_tracker.py](../../tests/e2e/g3/local_tracker.py)（标准 BEP23 compact，仅 RFC1918，
  `--self-test` 3/3）。在 A 用 S1 cross-seed 产标准 `.torrent`，三台机器发行版原样客户端各跑一轮：
  **Transmission 3.00（221）/ qBittorrent 4.5.1（222）/ aria2-next（209）** 均完成 1 MiB 全量下载，
  SHA-1 一致、seeder `uploaded_bytes=1048576`、tracker 记录 `completed`。qBittorrent 首轮因
  `peer_count=4` 残留 peer 被判不干净并废弃重跑。核验器登记远端客户端后基线为
  3 行 `runnable`(2 remote+1 local) / 5 行 blocked，但 `g3_status` 仍 `not_run`。
  证据见 `tests/e2e/g3/reports/interop-bt-2026-11-16.json`（本地 gitignored）。
  **G3 未全绿**（eMule GUI / BitComet / AriaNg / 浏览器插件 / 关闭 UI 未取证），S3 不变。

- **W3.16（2026-11-16）G3 剩余五行补充取证**：BitComet 2.23.1（Xvfb + WebUI 上传标准 `.torrent`）
  完成 1 MiB，SHA-1 匹配，tracker `completed` + seeder `uploaded_bytes=1048576`；
  aMuleD 2.3.3 经标准 eD2k TCP 交付 256 KiB，独立重算 hash 与逐字节比较通过，KAD 同期
  `Connected (firewalled)`；AriaNg 1.3.15 完成 1 MiB 并在 UI 显示 100%；MV3 插件向
  ColdRevive `/jsonrpc` 推送链接并创建任务；无 UI 的 aria2 后台进程完成 1 MiB。
  基线因此变为 8 行有素材（5 `runnable_with_evidence` + 3 `evidence_collected`）、0 blocked，
  但 **G3 仍 `not_run`、`evidence_valid_for_pass=false`**。明确边界：BitComet LT seed
  `0 added / 0 received`（未做 LT seed 传输）；aMule 未在同一轮同时做 KAD 发布/搜索；
  浏览器插件只验证任务创建；关闭 UI 行是 aria2 后台进程，不是 GUI 客户端关窗。
  详见 [TEST §3](../05-quality/TEST.md) 与 `tests/e2e/g3/reports/`（gitignored）。

- **W3.17（2026-11-16）G3 边界补做实：三条转成真观测，一条明确保留**：新增三个可复现 harness
  （均带 `--self-test`，且都硬编码 `g3_verdict=not_run`）。
  ① `emule_coexist.py`：同一轮里 KAD 帧与真实 eD2k TCP 传输并发，重叠 30073 ms，aMule
  `Kad: Connected (firewalled)` 全程不变、传输期 `Upload: 8.57 kB/s`，文件 262144 B / 25 块全对；
  ② `ui_closed.py`：headless Edge 里真实 AriaNg 开着，传到 376832 B 时**杀掉浏览器进程树**
  （PID 消失 + CDP 端口关闭），下载继续到 1048576 并 complete，SHA-1 匹配，seeder 与 tracker 双侧计数一致；
  ③ `browser_push.py`：MV3 模板按运行地址渲染后推**真实** `.torrent`，`coldrevived` 取回并解析，
  info_hash 与脚本独立 bencode 复算一致（64 片 / 1048576 B）。
  仍保留：BitComet LT seed 未触发（需公共 DHT 宣告，harness 不做公网写入）、aMule KAD 索引面
  被其自身 firewalled 门控静默丢弃 PUBLISH、插件不下载内容（无下载引擎）。
  顺带修复 `/jsonrpc` `tellStatus` 取错参数位的真 bug，并暴露 `config/*.toml` 与 JSON loader 不一致。
  **G3 仍 `not_run`**：7 行有素材，判定仍待实验执行人回填。

- **W3.18（2026-11-16）G3 结案（人工判定，带 6 条例外）**：所有者决定「先按现状结案，
  以后有机会再测」。结案记录落在 [g3-closeout.toml](../../tests/fixtures/g3-closeout.toml)，
  核验器只转述（`closeout.machine_inferred=false`），不改写机器字段；于是并存两个口径：
  `g3_status=not_run`（机器：核验器没跑互操作）与 `g3_status_declared=closed_with_exceptions`
  （人工：带例外结案）。逐行 8 行判定为 3 `accepted` / 5 `accepted_with_gap`，
  6 条例外各带 `recheck_trigger`：全矩阵「唤醒环节未参与」、BitComet LT seed、
  aMule KAD 索引面、插件不下载、UI 关闭关的是浏览器、命名空间交叉污染未实测。
  **需要所有者开环境的 3 条**：公共 DHT 宣告放行、221 的 aMule 公网入向 UDP 4672 + TCP 4662。
  结案口径与判定表见 [TEST §3](../05-quality/TEST.md)；**不含任何可达率数字**（ADR-012）。

- **W5.1g（2026-11-17）G3 例外「aMule KAD 索引面」重测条件到位并通过**：所有者补开 221 的
  `UDP 4672` + `TCP 4662` 公网入向后，`tests/e2e/w51g/amule_wan_kad.py` 先独立验网络层
  （222 → 公网地址，221 抓包源必须是 `112.5.32.34`），再从公网发真实 KAD 帧：
  `wan-index-probe` 用 `BOOTSTRAP_RES.self_id` 贴键（top32 距离 0，排除 `SEARCHTOLERANCE`
  越界分支），PUBLISH 被 ACK、SEARCH 取回本条；LAN 对照、未监听端口负对照同时成立。
  **实测 20/20**（公网 2 轮）：`verdict=wan_confirmed_publish_then_retrieve`（2/2）、
  `namespace_isolated`（单 socket 双键写入 + 逐键回查标签，自己的标签在、对方的标签不在）。
  关键发现：**加映射本身不够**——aMule 进程内的「UDP 未被验证」状态在重启后才重判；
  重启前同一份二进制对 PUBLISH 一律静默（LAN/公网都是），重启后同帧立即被接受。
  脚本显式提供 `--restart-amule`（运维动作），并固定 `g3_verdict=not_run`，
  结论由实验执行人回填；本次只关闭该例外所需的**取证缺口**，不改人工结案文件。

- **W5.1（2026-11-16）BT 引擎落地：从「只解析种子」到「真的下载」**：按所有者「取消零依赖，
  按既定方案走」，[ADR-015](../02-architecture/adr/ADR-015-dependency-layering.md) 把依赖策略改为分层
  （协议面 15 个 crate 继续 std-only，`cr-engine` / `coldrevived` 用 librqbit 9.1.0 + tokio）。
  `cr-engine` 从骨架变为实现：`Engine` Trait 改为**按任务**形态（`add_torrent` / `activate` /
  `pause` / `resume` / `state` / `progress` / `remove`），`RqbitEngine` 把 Tokio 运行时封在内部、
  对外同步；`coldrevived` 的 `/jsonrpc addUri` 惰性创建引擎并真正下载，`tellStatus` 每次重新采样。
  验收 `tests/e2e/w51/engine_download.py`（4 次复跑全绿）：B 被唤醒后经 addUri 从 A 的内置种子端
  拉完 1 MiB（4 片 / 64 次 request），**落盘 SHA-256 与样本一致**，A 侧 `served_bytes = 1048576`
  （第二个计数器对上）。`cargo test --workspace --offline` 155 passed / 0 failed。
  **未做**：做种仍受 M1 的 `bt_seeding` 门闩控制；`engine.listen` 缺省关闭，公网做种未验证；
  把下载升级为「给旧客户端做种」是下一步。

- **W5.1b（2026-11-17）做种也交给引擎：一条做种路径，第三方客户端下得通**：按所有者「按 A 进行」，
  删掉 `bt.rs` 的手写 Peer Wire 种子端（握手 / bitfield / request→piece / 上传计数），
  `bt.rs` 只剩本地 tracker 的 bencode 响应（仍 std-only）。A 启动即用引擎建会话并监听 `bt_port`，
  伴随种子以 `paused: true` 加入（COLD：端口在听、不供片），`WAKEUP_REQ` 到达才 `activate`。
  引擎侧 `enable_trackers=false` / `enable_dht=false`，持有者只等入站。
  顺带修掉激活不幂等：librqbit 对已 live 的任务 `unpause` 会 bail，重复唤醒（T0-10 连发 30 次）
  会把 `bt_seeding` 翻成 false，等于报一个假的「唤醒后不供片」。
  验收 `tests/e2e/w51b/seed_to_thirdparty.py`（3 次复跑 9/9）：**COLD 时第三方 aria2 8 s 拿到 0 字节**，
  唤醒后完整下完 1 MiB、SHA-256 一致、A 引擎 `served_bytes=1048576`，连发 3 次唤醒仍 hot。
  T0 `--mode real` 21/21（T0-08 就是第三方 aria2 从引擎做种处取片），155 passed / 0 failed。
  **注意口径**：W5.1 那条「手写服务端 ↔ librqbit 客户端」的独立互证失效，
  同库两端只能证明协议自洽；标准互通改由第三方客户端（aria2 / T0-08）承担。
  **未做**：公网 `listen`（仍只绑 `cfg.bind`）、LRU 调度器接引擎（仍走 M1 `bt_seeding` 门闩）。

- **W5.1c（2026-11-17）LAN 跨主机复核：把下载方搬出回环**：回环测不出「绑定地址写错 /
  入向被拦 / tracker 通告了回环地址」这三类问题。A 绑 `0.0.0.0`（引擎监听 `0.0.0.0:18782`），
  `nodes.A.host` 写 LAN 地址（它同时决定种子 `announce` 与 tracker 通告的 peer），
  下载方换成 192.168.1.221 上真实的 **Transmission 3.00 与 qBittorrent 4.5.1**。
  验收 `tests/e2e/w51c/lan_thirdparty.py`（3 次复跑 18/18）：221 越过网卡取种子、tracker 通告
  `192.168.1.210:18782`、COLD 负对照 0 字节、唤醒后两个客户端各下完 4 MiB 且 SHA-1 一致、
  供片方计数器两阶段各 4194304 B。顺手补了两个真缺口：**`/scrape` 从 404 改为标准响应**；
  **µTP 相关现象登记在案**（Transmission 默认优先 µTP，抓包见 `UDP 19501→18782` 而无 SYN；
  当时服务端只开了 TCP）。本节写的「librqbit 只做 TCP」**已被 W5.1e 更正**：库自带
  `librqbit-utp`，默认 `ListenerMode::TcpOnly` 只是没打开。本脚本仍显式 `utp-enabled=false`，
  用于单独验 TCP 路径。
  `evidence_scope=lan-cross-host`、`is_s6_evidence=false`，LAN 同二层网段、无公网报文。

- **W5.1d（2026-11-17）公网入向：已通过（PASS，17/17 累计 8 轮）**：
  **能力已接线**——声明 `nat.bt_external` / `nat.http_external` 之后：① 做种监听落 `0.0.0.0:bt_port`
  （绑回环/私网时外部包永远进不来，而本机自测仍然全绿）；② 伴随种子写 BEP 12 `announce-list`
  （LAN + 公网两条，**InfoHash 逐字节不变**，`cr-torrent` 单测锁死「加一条通告不得换种子身份」）；
  ③ tracker 对公网请求方回公网 peer、对私网回私网 peer；④ 唤醒 ACK 里的取种 URL 按请求方来源切换
  （公网请求者拿到 RFC1918 地址＝「唤醒成功但取不到种子」，本地日志毫无异常）；⑤ `/nat/public`
  暴露配置态，`inbound_verified` **恒 false**（本机无法自证入向）。
  验收 `tests/e2e/w51d/public_inbound.py`：先让外部主机（222，WAN `112.5.32.34`）直接 connect
  `<A 公网IP>:17800` 与 `:17802`——连不上就 BLOCKED 并打印缺哪两条 CPE 规则；连通后再跑
  「公网 announce → tracker 回公网 peer → 客户端取片 → A 侧连接对端必须是公网 IP」的闭环，
  **两侧证据同时成立才算走公网**（222 同时挂在 LAN 上，只看「下载成功」会被 LAN 捷径骗过）。
  过程分两段：**先 BLOCKED**（`112.5.60.4:17800`/`:17802` 从公网超时，CPE 的 UPnP / NAT-PMP / PCP
  全不可用、本机无全局 IPv6，只能人工建映射）；运维在 CPE 建好两条 TCP 映射后 **PASS**：
  公网取种 567 B、tracker 回 `112.5.60.4:17802`、COLD 负对照 0 字节、唤醒后客户端 `100%` 且
  落盘 SHA-1 一致、供片方计数覆盖全量、**A 侧连接对端只有 `112.5.32.34`（无 LAN 捷径）**。
  `evidence_scope=public-inbound-single-egress`、`is_s6_evidence=false`，不含任何可达率数字。
  **已登记的观察项**：公网这条 4 MiB 155–235 s（LAN 档秒级），形态稳定不停滞，成因未定位；
  按 ADR-012 不折算成任何速率结论。

- **W5.1e（2026-11-17）µTP 互操作：已通过（PASS，20/20 连续 4 轮）**：
  **先纠正归因**——W5.1c 记录的「librqbit 只做 TCP」是错判：库自带 `librqbit-utp`（BEP 29），
  只是 `ListenerOptions.mode` 默认 `TcpOnly`，我们没打开开关。把「默认关」当成「不支持」，
  才会得出去自研 µTP 的结论。
  落地：`EngineOptions.enable_utp` 默认 `true`，监听时 `TcpAndUtp`（UDP 与 BT 端口同号），
  `nat.utp=false` 可退回纯 TCP；uTP 绑定失败在 librqbit 里只打日志（静默降级），
  故引擎建会话后对同端口做一次 UDP 绑定探测，并在 `/cli seed` 报 `utp_requested` /
  `utp_udp_port_occupied`——**真正的判据是系统连接表里该 UDP 端口的 PID**。
  验收 `tests/e2e/w51e/utp_thirdparty.py`：Transmission 3.00（默认 `utp-enabled`）与
  qBittorrent 4.5.1（`BTProtocol=2` 仅 uTP）各拉满 4 MiB，**两侧同时成立**才算过：
  客户端自报 `isUTP=true` / `connection=μTP`，且 A 侧 `bt_port` 全程没有来自 221 的 TCP 连接。
  实测：两条客户端各 `100%`、落盘 SHA-1 `8d5d0dea…309d72`、供片方计数 4 MiB + 4 MiB。
  `evidence_scope=lan-utp-interop`、`is_s6_evidence=false`，不含速率数字。
  公网 µTP 另需一条 UDP 映射，已在 W5.1f 补验。

- **W5.1f（2026-11-17）公网 µTP：已通过（PASS，25/25 连续 3 轮）**：
  W5.1d（公网 TCP）与 W5.1e（LAN µTP）拼不到一起的原因是**映射**——CPE 上两条 TCP 规则对 UDP
  无效，µTP 入向是独立的 `UDP <wan>:17802 → 192.168.1.210:17802`。没有它，默认配置的客户端
  （首选 µTP）会先等超时再回落，公网侧表现是「连得上、迟迟没数据」。
  验收 `tests/e2e/w51f/public_utp.py`，先把量具和被测物分开：
  ① 用**与 µTP 无关的回显服务**验证 UDP 映射存在，并从 A 侧确认探测源是公网 `112.5.32.34`
  （不是 `192.168.1.222`，否则是 LAN 捷径）；② 再跑真链路——qBittorrent 4.5.1
  `Session\BTProtocol=2`（仅 uTP，物理上不可能走 TCP）通过**只含公网 announce** 的种子变体取片
  （同 info 换壳、InfoHash 复核一致），要求客户端自报 `ip=112.5.60.4, port=17802,
  connection=μTP`，且 A 侧 `bt_port` 逐 0.3 s 采样**没有任何 TCP 连接**（公网、LAN 都为空）。
  实测三轮：`progress=1.000000`（143/153/147 次轮询，1 s/次）、落盘 SHA-1 `5118386a…f308a483` 一致、
  供片方 `served_bytes` 0 → 4194304、COLD 负对照 0 字节、1473–1577 条采样里 peer 恒为公网端点 + uTP。
  `evidence_scope=public-utp-single-egress`、`is_s6_evidence=false`，不含速率数字。
  **观察项**：公网 4 MiB 用时 143–153 s，与 W5.1d 的 TCP 档（155–235 s）同量级——
  未见 µTP 额外恶化；成因仍未定位，不折算吞吐。
  同轮修掉三个 harness 缺陷（`POLL_END` 混进最后一块 JSON 导致 100% 被丢、`0.99x` 中断条件
  在 99.2% 提前 break、复位不彻底导致客户端续传 48 KiB 污染供片计数），**都是量具，不是产品**。

- **W5.2（2026-11-17）ADR-013 唤醒路径接线完成：先查再打洞，21/21 连续 3 轮**：
  `wake_with_plan` 在绑定 UDP socket / STUN / 打洞之前先经中继 `lookup_reach_any` 查对端声明；
  **只有有效的 `relay-only`** 才跳过全部直连候选，`direct` / `unknown` / 查询失败一律保留直连。
  `only_kind` 保留给验收量具显式旁路（S6 要分别量两条路径），生产默认调用没有这个旁路。
  CLI 的 `nat wake` 新增 `reach_lookup` 字段（中继、类别、声明时刻、TTL、`skip_direct`、错误、RTT）。
  `tests/e2e/w52/reach_gated_wake.py` 用真实 222（symmetric）/ A / 中继实测：
  `class=relay-only`、`skip_direct=true`、`attempts` 只有 `relay`、拿到 `WAKEUP_ACK`，
  222 侧抓包对 A 公网出口 **0 条 UDP**；另起窗口强制 `stun-mapped` 必须抓到 >0 条，
  证明「0 包」不是量具失灵。`s6_status=not_run` / `is_s6_evidence=false` 不变。
  首轮连跑暴露**真产品缺陷**：持有者订阅把 500 ms 读超时误判断链，1 s 重连窗口内服务端
  `forget_local` 抹掉声明，查询随机变回 `unknown`；已改为超时保活 + 仅当旧连接仍是当前
  注册项才清理声明（两条单测），修复后 21/21 连续 3 轮。

- **下一步计划（W3.13 起，按所有者 2026-11-16 重排）**：**先把标准协议互通做扎实，再谈补种**。
  ① **标准协议互通**：S1（第三方 aria2/Motrix 作 seeder，128/128 片校验）与 S2（eD2k/KAD 双栈
  实网）是基础，G3 矩阵已按「带例外结案」（W3.18）收口。**数据面已由 W5.1 补上**（能自己下载），
  **做种已切到引擎（W5.1b）**，**LAN 上的真实旧客户端也已复核（W5.1c）**，**公网入向已通过（W5.1d）**，
  **µTP 已补上并通过（W5.1e）**，**公网 µTP 也已通过（W5.1f）**：默认配置的客户端在公网侧
  不必再等回落。W5.1d 顺带暴露的「公网单连接吞吐远低于 LAN」仍未定位，
  且 µTP 档落在同一量级（W5.1f），登记为观察项——不再单独追这条线。
  按 [ADR-012](../02-architecture/adr/ADR-012-r04-best-effort.md)，**不产出任何可达率数字**。
  ② ~~唤醒路径接入「先查再打洞」~~ **已于 W5.2 完成**（relay-only 跳过直连，
  unknown 不许当低 ID 用；21/21 连续 3 轮）；③ 按 IP 的连接/注册限速与黑名单、注册表分片；
  ④ 公网入口 **7100→7100**（实测可用；`57100` 规则不存在）复跑时延/丢包/抖动；
  ⑤ BT/TCP 打洞；⑥ S3 / S5 继续 `not_run`，待 G3 矩阵与真实拥塞链路证据齐备后由人手工回填。
  **出口类别清单（原 W3.10 后续）移到 S6 证据阶段，不占当前路径**：它只服务于「能否宣称 G2」，
  既然本轮不宣称 G2，手机热点 / 云 VPS 的 `--census` 暂不排期。

- **2026-11-17 判据变更（[ADR-016](../02-architecture/adr/ADR-016-s6-emule-like-reach.md)，所有者决定）**：
  S6 / G2 **阶段性改为 eMule 式可达语义**——不再要求穷举 4 类 NAT + CGNAT，
  `required_classes` 降级为描述性清单、不再是 pass 前提；改为要求真实 NAT 设备上
  HighID（`direct` 可达）与 LowID（`direct` 失败但 `relay` 送达）两半各有真实证据，
  且节点自报声明与实测一致（ADR-013 / W5.2）。
  **不变**：条款①两台不同物理主机、条款②真实设备、每条路径 ≥30 次真实 `WAKEUP_ACK`、
  无数值承诺、脚本不自动 pass、`S6.status=not_run` / `g2_claim=false`。
  **满足后 G2 只能写「按 eMule 语义结案，带已知限制」**，不得写「NAT 矩阵通过」。
  现有证据复核：W3.7 的 symmetric 真实报告（`direct 0/30 + relay 30/30`）已覆盖 LowID 一半；
  `112.5.60.4`（EIM）只有分类、缺逐类 30 次实测，**HighID 一半待用现有两台物理主机补跑，
  无需新增出口**。因此上一条「补热点 / 云 VPS 出口」不再是 G2 前置条件。
  复审时点：**M4 前，或当 ≥4 个不同真实出口可用时**（先到为准）。
  方法见 [nat-matrix.md §23](../../tests/spikes/s6/nat-matrix.md)；机读留痕
  `spikes.json` → `g0_review.s6_criteria_amendment_2026_11_17`。

- **2026-11-17 判定（S3 / S5 / S6 结案，所有者定）**：三项 Spike 由所有者依证据手工判定，
  记录见 [G2-SPIKE-VERDICT-2026-11-17](G2-SPIKE-VERDICT-2026-11-17.md) 与
  `tests/fixtures/g2-spike-verdicts.toml`：
  - **S3 = `pass`**：串扰 0（结构 / 线级 / 跨主机三层一致）、资源增量在 NFR-05 内
    （跨进程峰值合计 25.04 MiB）、公网 Mainline 测试 key 宣告/取回闭环。**不含 `cr-dht` 实现**。
  - **S5 = `fallback`**：NFR-03 由令牌桶 + 默认 `ratio=0.02` 在真实内核 `tc/netem` 链路满足
    （前台劣化 0.00%，3/3 轮）；uTP/LEDBAT 退让被否证，**默认值不得回调**。
  - **S6 = `pass`（`closed_with_exceptions`）**：HighID direct 3/30 + relay 30/30；
    LowID direct 0/30 + relay 30/30。对外只写「按 eMule 语义结案，带已知限制」。
  **G2 仍未达标**：`g2_claim=false`，还欠 M2 实现项（`cr-dht` 等骨架 crate 的引擎与资源治理、
  LRU 调度接引擎、中继生产化收尾、BT/TCP 打洞）。上一条「S3/S5/S6 全部 `not_run`」的表述作废，
  更早的历史记录不改写。

- **2026-11-18 M2 第二轮（v2.4.80）：四条建议逐条落地，两条仍是 BLOCKED**
  - **① TCP 打洞 Unix 分支 ✅ 补证**：221 上 `cargo test -p cr-nat tcp_punch` 4/4 通过
    （回环双侧建立 + 双向字节 + 空端口如实超时）。Linux `attempts=7` 属同时打开的正常重试。
    ADR-018 的「未编译验证」条目关闭；公网双侧与 BT 数据面仍未接线。
  - **② 多任务逐出 ✅ 组件级**：真 `RqbitEngine` + 两个真种子、容量 1，
    `wake_seed` A→B→A，观测 `Cold→Hot→Cold→Hot`。守护进程仍单任务 → 不是生产级证据。
  - **③ 中继实测 ✅（LAN 真机）**：新增 `coldrevive-relaybench`；A 200 轮 0 丢包 p50 0.821 ms、
    222 200 轮 0 丢包 p50 0.588 ms；并发 96/80 条被关 32/16，与服务端 `ip_cap_rejected` 逐条对上；
    注册配额在密集突发下触发。**公网中继仍无数据**（本环境无公网主机）。
  - **④ 公网 DHT 🟡 只读通、announce BLOCKED**：`dht.transmissionbt.com` ping 4/4、
    `get_peers` 返回 8 节点；但该节点返回「同一节点重复 8 次」且不可达（独立实现交叉验证），
    拓扑发现不可用；announce 需授权且当前无可用邻居 → **不执行**。
  - **顺带修的缺陷**：域名引导节点无法解析；中继拒绝时只说「读帧头失败」（新增带原因的 `Reject` 帧）。
  - **下一步**：① 换一个可用的公网引导节点（或自建）重试 `--walk`；② 若所有者授权，
    在可用邻居前提下做一次受控 announce 并独立查询验证；③ 多任务守护进程（多样本入库）
    落地后复跑逐出；④ 公网中继（VPS）时延/丢包。

- **2026-11-19 M2 第七轮补证据（v2.4.93，无代码改动）：W60 真 STUN 分类 + 强制打洞失败 → 中继接管**
  - 复查发现 W59 的 `nat_type=unknown` 是**没跑 `nat probe` 的初始值**，不是「STUN 没产出映射」的实测。
  - 补跑：A `112.5.60.4:38576/38576` = `port-restricted-cone`（EIM），
    222 `112.5.32.34:2053/2054` = `symmetric`。
  - 用验收量具旁路 `wake … stun-mapped` 真打洞：`punch_sent=2 acked=false peer_punched=false`、
    1203 ms 真实超时 → **失败**（symmetric 到 A 的映射不可预测，222 也经中继回打了 2 帧）。
  - 生产自动路径据 `relay-only` 声明 `skip_direct=true` → 中继，`ack_status=OK`、OPEN/OPENED 完成；
    1 MiB `complete`、两端 md5 一致、`bytes_relayed=1,050,849`。`tests/e2e/w60/`（18 条断言）。
  - 边界不变：控制面走 LAN、222 有 LAN 管理面别名（非 NAT 可达证据）、`s6_status=not_run`、
    `g2_claim=false`；**仍未完成**只剩 UDP 数据面。

- **2026-11-19 M2 第八轮（v2.4.94）：ADR-024 落地——UDP 承载上的 BT 数据面（opt-in）**
  - **动机不是性能**：W59/W60 已证明 TCP 承载可用就够取片；缺的是 ADR-020 §3.1 那类
    「入向 TCP 被边缘注入 RST」的部署（`119.29.150.254:7100` 0/30，UDP 同期正常）。
  - **阶段 0**：UDP 字节预算（`--udp-data-rate` 512 KiB/s、`--udp-data-burst` 2 MiB），
    按 `UdpKind::Data` **帧类型**计费（沿用「≤4096 B 绕过」会让所有 UDP DATA 免费），
    超限回 `UdpStatus::BandwidthLimited`（码 5 + 原因），不静默丢。
  - **阶段 1**：`cr_nat::relay_udp_stream`（std-only）：`"US"` 20 B 头、独立 app seq、
    累积 ACK + 64 位 SACK、`WINDOW=32`、RTO 200 ms→5 s、3 dupACK 快重传；`STATUS` 永不滑窗。
  - **阶段 2**：`nat.data_plane_carrier`（默认 `tcp`）opt-in；未收 `OPENED` 不登记隧道；
    持有方先拨引擎再回 `0xED`。`/health.data_plane` 增 `carrier`/`udp_tunnels`/`udp_tunnels_alive`。
  - **阶段 3 证据**：①②均本机回环：真 `UdpRelayServer` + 双向注入，1 MiB 5.99 s 通过，
    DATA `seen=1220/dropped=56/reordered=23/duplicated=11`，`dup_dropped=248`、
    `max_inflight=32`/`max_incoming=31`、交付字节精确 1048576、`status_ignored=1175/1175`；
    真 librqbit 经 SOCKS5 取片 `downloaded=1048576 finished=true`，
    中继 `deliver_out=1940`、`data_bytes_in=1,120,714`、`bandwidth_limited=0`。
  - **状态串演进**：v2.4.94 当时是 `udp-carrier-implemented-rst-unverified`；
    v2.4.95 用 W61 证据改为 `udp-carrier-implemented-rst-path-verified`。
  - **仍未闭环（当时）**：TCP-RST 部署复现与 UDP 公网双端（W61 已补）；
    拥塞/公平性量具；公网 DHT announce。`g2_claim=false`、`s6_status=not_run`；
    全量 **335 passed / 0 failed**。

- **2026-11-20 M2 第九轮（v2.4.95）：W61 — RST 主机上的双 NAT UDP 数据面**
  - 同一轮对照：`119.29.150.254:7100/TCP` 纯回显 12 轮 11 轮被 RST（首轮 0/12）；
    同机 `7101/UDP` 承载 A（cone）↔ 222（symmetric）的 1 MiB 取片，
    `wake.path=relay-udp`、中途 `udp_tunnels_alive=1`、md5 两端一致、
    `splices_done=1`、中继 Δ`data_bytes_in=2,623,138`、`bandwidth_limited=0`。
  - 222 管理口抓包 50 包全是 17900 控制面，BT 17902 **0 包**；控制面走 LAN，
    所以不是 NAT 可达性证据。判定 `python tests/e2e/w61/make_report.py` **12/12**。
  - 修看板：`/health.holder_data.carrier` 按 opt-in 承载标 `relay-sub-udp`，
    不再在 UDP 搬完字节后仍写 `relay-sub-tcp`。
  - `udp-carrier-implemented-rst-path-verified` 的 `path` 只指该主机该路径；
    默认 `tcp`、`g2_claim=false`、`s6_status=not_run` 不变。
  - 新增转发层公平性量具 v0：`udp_relay_data_fairness_probe`（`#[ignore]`，4 流抢
    64 KiB/s 令牌桶，份额 21.4–31.6%，只打印 JSON 不判 pass）。
  - **v1 量具（2026-11-20 同版补）**：`carrier_fairness_tcp_vs_udp_probe`
    在同样 64 KiB/s + 64 KiB 突发下对照两种承载 4 流份额（TCP 19.8–32.4%、
    UDP 23.1–26.8%，只比份额）；`reliable_window_rto_timeseries_probe`
    用真 `StreamCore` + 虚拟时钟 + 5%/2%/1% 注入 + 750 ms ACK 延迟得到
    `inflight ≤ 32`、`rto 200→400→800→1600→3200 ms`、`retransmits=41`、
    64 KiB 逐字节一致。两者只打印 JSON 不判 pass，**不是拥塞达标证据**。
  - DHT：所有者授权后，在自有公网节点 `82.157.68.159:6881` 上完成
    `announce_peer` + 异机 `get_peers` 回查（`peers=1`、`112.5.32.34:17200`，
    证据 `tests/e2e/dht-announce/`）；三个真实 Mainline 引导节点仍 `token_len=0`
    或超时，**不能称「已加入 Mainline」**。
  - 仍未闭环：可靠层拥塞语义与跨公网公平性、其他 RST 部署外推、真实 Mainline DHT。

- **2026-11-19 M2 第七轮（v2.4.93）：公网双端中继取片跑通；修掉读帧超时丢半帧**
  - **把 W58 的两个弱条件都换掉**：中继搬到公网 `82.157.68.159:7100`（PSK），
    一端换成真实家庭宽带出口（本机 Windows `112.5.60.4`），另一端真 NAT `112.5.32.34`。
  - **先踩到 v2.4.92 的真 bug**：公网 1 MiB 一个字节都到不了，而持有者显示
    `←引擎 1 049 585 B`、`splices_done=1`，下载方显示 `tunnels=1`——看板全绿、实际断流。
    根因是 `read_exact` 读帧在**轮询读超时落在记录中间**时丢掉已读字节，导致流错位、
    线程 `Err` 退出、连接关闭、中继把后续帧计 `dropped`（+98/+224）。
  - **修法**：`cr_nat::secure::fill_pending` 可续读缓冲（超时只表示「本轮未凑齐」，
    缓冲保留），明文/加密共用；隧道泵出错留痕，`/health.data_plane` 增 `tunnels_alive`
    （`tunnels` 只是登记条数，泵死了照样是 1）。三条回归用例，其中一条用真 TCP 把一帧切两半。
  - **证据**：W59 公网双端 1 MiB `complete`、两端 md5 `b0e93e82…`、<2 s；持有者
    `opens=1/accepted=1/splices_done=1`、`→引擎 1 264 B / ←引擎 1 049 585 B`；下载方
    `bytes_relayed=1 050 849`（=两者之和）；中继单轮 Δ`data_bytes_admitted`=1 050 048、
    **Δ`dropped`=0**；中继侧采样 60/60 点两源同时在线。`tests/e2e/w59/`（13 条断言）。
  - **仍未闭环**：UDP 数据面；**真正的打洞**（本轮 STUN 未产出映射，`nat_type=unknown`，
    只能说「本轮直连不可用 → 中继接管」）；222 有 LAN 管理面别名，故**不是** NAT 可达证据。
    `g2_claim=false`、`s6_status=not_run` 不变。

- **2026-11-19 M2 第六轮（v2.4.92）：持有者侧 splice + 双向握手 + 双进程取片**
  - **§8.5 第 2 条闭环（部分）**：接收方不再需要手工登记。`relay_sub` 在**同一条订阅
    连接**上按 magic 分流，收到 `OPEN` 就拨本地引擎监听口、**拨通了才回 `OPENED`**、
    再起双向 splice；发起方 `wait_opened` 成功后才把隧道登记进 SOCKS5 桥。
  - **反假阳性**：`OPEN` 的 body 必须是 16 B 的发起方会话 id，且**等于中继观测到的来源**；
    `OPENED` 必须在首字节之前；超时即失败不登记。三条都有单测。
  - **`nat.relay_rendezvous`（新）**：没有入向映射时的会合地址（限 RFC 5737），
    让对端引擎肯拨号、由桥改道到中继隧道；`kind=relay` 不进公网入向证据链。
  - **顺带修掉一个长期误判**：`/health` 曾因同线程在 `vec![...]` 各元素里重复取 `state`
    锁而自锁（表现为「`punch_route` 一开 `/health` 就超时」），已改为整段一次加锁
    并加回归用例。
  - **证据**：W58 两个真进程经中继完成 1 MiB 取片（`path=relay`、`OPEN/OPENED` 确认、
    两端 md5 一致、持有者 `opens=1/accepted=1`、`→引擎 1 264 B / ←引擎 1 049 585 B`），
    `tests/e2e/w58/`。**仍未闭环**：UDP 数据面、公网双端「打洞失败→中继接管」。
    `g2_claim=false`、`s6_status=not_run` 不变。

- **2026-11-19 M2 第五轮（v2.4.91）：跨双 NAT 中继实测 + BT-over-relay**
  - **§8.5 第 1 条闭环**：221（port-restricted cone / `112.5.60.4`）与 222
    （真 symmetric / `112.5.32.34`，绑 `192.168.34.222`）在无入向映射下经 UDP 中继
    **200/200 往返、0 丢包、p50 42.6 ms**；服务端抓包见两个公网源逐包互转。
    证据 `tests/e2e/w56/reports/cross_nat_relay.json`。**symmetric 不影响中继路径。**
  - **ADR-023**：TCP 中继在 `82.157.68.159:7100` 双端各 20/20（ADR-020 的 RST
    结论只对 `119.29.150.254:7100` 成立）。新增 `cr-nat::relay_tunnel`
    （既有帧承载 16 KiB 分块，多 channel、CLOSE、ADR-014 计费）与
    `cr-bridge::Upstream::Tunnel`。真引擎 e2e：1 MiB 逐字节一致、`served_registered=1`、
    负对照 0 B；证据 `tests/e2e/w57/reports/relay_data.json`。
  - **`wake_with_plan` 接线（opt-in）**：`nat.punch_route=true` 才建 SOCKS5 桥；
    唤醒成功后开 TCP 中继隧道并按对端通告地址登记，失败如实回落。
    **仍未闭环**：持有者侧 `relay_sub` 的 splice、UDP 数据面、
    公网双端「打洞失败→中继接管」。`g2_claim=false`、`s6_status=not_run` 不变。

- **2026-11-18 M2 第四轮（v2.4.90）：打洞优先 / 中继兜底（两阶段裁决）**
  - **做了什么**：`cr-nat::punch_route`（纯状态机）+ `cr-nat::punch_wire`（线格式与收发）；
    两阶段裁决 `Local → Commit`，只有「本端 ok ∧ 对端 Local ok ∧ 对端 Commit ok」才 `Direct`，
    否则**两端共同** `Relay`。裁决走既有 `RELAY`/`DELIVERED` 帧，**不新增帧类型、
    不改 `cr-wake` 协议**。决策见 [ADR-022](../02-architecture/adr/ADR-022-punch-first-relay-fallback.md)。
  - **opt-in**：`cr-core` 新增 `nat.punch_route`（缺省 `false`）；关闭时 `proxy_url` 保持 `None`，
    既有部署与 T0/T1/G1 逐字节不变。`/health` 暴露 `attempts/direct/relay/failed` 与
    常驻 `relay_data_plane="not_implemented"`。
  - **证据**：状态机 12 例；**真 `RelayServer` 双端 5 例**（双方 ok → 两端 `Direct`；
    A ok/B 不 ok → 两端 `Relay`；都不 ok → `Relay`；带来源前缀负载被拒）；
    真引擎 e2e 双路径（Direct `served_registered=1`、Relay `served_registered=0`，
    均 1 MiB 逐字节一致）。证据 `tests/e2e/w55/reports/{direct,relay}.json`。
  - **实施期踩到的真坑**：`DELIVERED` 的 `frame.node` 已是来源、`payload` 是原样裁决，
    再拼一份来源 id 会让 `side/nonce/stage` 全错位，而错位后 `observe()` 以
    `NonceMismatch` **静默回落**——表现成「对端不支持」，极难查。
  - **仍未闭环**：① 中继**没有 BT 数据面**，`Route::Relay` ≠ 取片走中继；
    ② `wake_with_plan` 仍未创建/登记 punched socket（本轮只到可调用控制面 + 计数 + 配置）；
    ③ 公网双侧打洞仍 `BLOCKED`；④ 两个不同 NAT 经中继互达仍待跑。
    `g2_claim=false`、`s6_status=not_run` 不变；全量回归 **288 passed / 0 failed**。

- **2026-11-18 M2 第三轮（v2.4.87–88）：P3 桥接层 + P0 多样本 + 222 公网数据面**
  - **上一轮「下一步」③ 已落地**：`Config.samples` → `seed_tasks: infohash → TaskId`，
    每个样本 paused 入库、按请求的 infohash 精确激活（映射非空但查不到就返回 `None`，
    绝不拿别的样本顶上）；2 个样本的真实进程 `/health.seed_tasks=2`。
    **但守护进程级逐出仍待签名唤醒复跑**，组件级真引擎证据不能替代。
  - **P3 `cr-bridge`（[ADR-021](../02-architecture/adr/ADR-021-punched-tcp-bridge.md)）已落地**：
    SOCKS5 出向钩子 + 回环 splice 入向，**不 fork、不换引擎**，6/6 单测；
    对端地址显示 `127.0.0.1` 是已知降级。v2.4.89 补上**回环真引擎 e2e**：
    1 MiB 真实样本经登记的 punched socket 完成下载（`served_registered=1`，
    未登记负对照 0 B）；证据 `tests/e2e/w54/reports/bridge_librqbit_e2e.json`。
    **这只是 handoff 能力，不得说 BT 已支持公网打洞直连。**
  - **v2.4.88 三个修复**：`Config.role` 显式化（此前 222 静默走 member，只表现为 `seed_tasks=0`）、
    重复 `addUri` 的假完成改为如实报错、`/health` 新增 `seed_active`/`served_bytes`。
  - **公网数据面首证**：222 跨公网 BT 取片 **2,097,152 B / 8 片**，sha256 与源文件一致，
    唤醒走公网 UDP 17202，内网口 0 包；这是 cone NAT ↔ 有 DNAT 对端，**不是两个 NAT 互打**。
  - **TCP 中继对照**：腾讯云 7100 **0/30** + 伪造 RST（TTL 随机 44–217，真实 116）；
    222 同端口 **30/30**（p50 6–9 ms、RST 0）⇒ 注入是该云主机策略，不具普遍性。
  - **公网中继原生 UDP**：`7101/UDP` 840/840、0 丢包，p50 区间 34–52 ms（见
    [M2-VANTAGE](M2-VANTAGE-2026-11-18.md) §3.4）；上一轮「④ 公网中继时延/丢包」由此闭环。
  - **仍未闭环**：① DHT announce（未授权 + 无可用邻居）；② 两个不同 NAT 同时经中继互达；
    ③ `wake_with_plan` 接线（回环 handoff 已过，公网打洞仍 BLOCKED）；
    ④ 多样本守护进程级逐出；⑤ 地址轴（EIF vs ADF）——222 只有单 IP，
    `112.5.60.4` 是 A 侧 CPE 出口而非 222 可绑定地址，本轮跳过。
    `g2_claim=false`、`s6_status=not_run` 不变；全量回归以本轮 `cargo test --workspace --offline` 为准。

- **2026-11-18 M2 实现项推进（v2.4.79，四项里三项落地到可用、一项只到原语）**：
  按「还欠的四个实现项」逐条推进，**未宣称 G2 达标**（`g2_claim=false` 不变）。
  - **`cr-dht`（W3.2）✅ 实现完成**：bencode / 160 位 ID 与 XOR 距离 / Kademlia 桶 /
    四种 KRPC 查询 / token 校验，38 条单测（9 条真实 UDP 回环），新增 `coldrevive-dht`
    自检与探测工具。**这不是 S3 证据**：S3 仍以公网 Mainline 闭环报告为准，本轮未向公网宣告。
  - **LRU 接引擎（W4.3）✅ 接线完成**：`cr-sched` 活跃池 + `sched::wake_seed()` 作为唯一
    `activate` 入口（逐出先暂停、失败释放名额），`engine.max_active_seeds` 可配，
    `/health` 暴露 `seeding_active`/`seeding_cap`/`seeding_evictions`。见 [ADR-017](../02-architecture/adr/ADR-017-active-seed-pool.md)。
    **已知限制**：守护进程当前只持有一个做种任务，逐出路径仅有单测证据。
  - **中继生产化（W3.9 后续）✅ 收尾**：按来源 IP 的并发/注册频率上限、`--deny` 黑名单、
    注册表 16 片分片、四个新计数并入 `--stats-file`。7 条新测试覆盖拒绝与回收路径。
  - **BT/TCP 打洞（W3.9-⑤）🟡 原语完成、接线未完成**：`cr_nat::tcp_punch` 实现同时打开，
    判据改为 `poll` + `SO_ERROR`（`peer_addr` 在 Windows 上会假阳性）；回环两独立进程
    双侧建立 + 双向字节 PASS。**未完成**：BT 数据面未接（librqbit 不接受外部 socket）、
    Unix 分支未在本机编译验证、公网双侧实测 `BLOCKED`（缺 TCP 端口映射）。
    见 [ADR-018](../02-architecture/adr/ADR-018-tcp-hole-punch.md)。
  - **下一步（按收益排序）**：① 在 221 上复跑 `cargo test -p cr-nat tcp_punch`（补 Unix 证据）；
    ② 中继按 IP 限速在真实公网中继上跑一轮时延/丢包（7100 入口）；③ 多任务做种接入后
    复跑逐出路径；④ `cr-dht` 接引导节点做一次受控公网 announce（需所有者授权，同 S3 口径）。

- **2026-11-20 补三项 P0（v2.4.96 → v2.4.97，从「组件级」推到「真实对端」）**：
  按 [STATUS-INVENTORY](STATUS-INVENTORY-2026-11-20.md) 的盘点结论先补 P0 未实现项。
  **未宣称 G2 达标**：`g2_claim=false`、`s6_status=not_run`、默认承载仍 `tcp`。
  - **FR-11 握手拦截（W62，11/11）✅**：`engine.guard_handshake` opt-in，`cr-guard` 与引擎
    分端口，按 infohash 走唯一入口 `wake_seed`。坑：`read_handshake` 读走的 68 B 必须
    `splice_prefaced` 补回，否则唤醒成功但 0 字节。仅回环 TCP。
  - **FR-14 空闲自动休眠（W14，12/12）✅ opt-in**：唯一入口 `idle::sleep_hot_seeds`
    （与 `wake_seed` 对称）；`engine.idle_sleep_secs` / `scheduler.idle_sleep_minutes`
    默认关闭、0=关闭、秒优先；`/health.idle` 可观测。坑：`seed_tasks` 键是 infohash、
    索引按 file_hash，单标识匹配会「引擎 pause 了索引还 HOT」。**无资源阈值触发**。
  - **FR-24 公共轨检索（W24-pub，12/12）🟡 LAN 通过 / 公网 BLOCKED**：`coldrevive-ed2k search`
    先 bootstrap（`0x01/0x09`）再 `0x33`，解析 `0x3B` 的 KAD tag 产出标准 `ed2k://`。
    **aMule 不 bootstrap 就不理 `0x33`**；KAD `ReadTag` 必须拒 `STR1..STR22`/`BLOB`。
    公网 5 个 KAD 节点全超时（`answer_count=0`），需 G0 `protocol_scope` 放宽。
  - **FR-25 与真实 aMule 2.3.3 双向（W25-live，22/22）🟡 组件级通过**：`download`/`serve`
    走生产 `cr-ed2k::stack`；下载 262144 B/25 块 hash+content 一致，上传 65536 B 与 262144 B
    两样本**对端落地 md5**一致。**判据**：aMule 会重复 `REQUESTPARTS`，`bytes_sent` 可大于
    文件大小（339968 > 262144）→ 正确性只看对端落地 md5。
    **仍 BLOCKED**：daemon 未接线、公网 server/peer 未测、无 server 登录/source exchange/
    credit/AICH；样本均 < `PARTSIZE`，跨分片与 hashset 校验未覆盖。
  - **下一步**：① 把 `cr-ed2k` 接进 `coldrevived` 生产路径（FR-25 升「已实现」的唯一路径）；
    ② 用 > `PARTSIZE` 的样本补跨分片 + `OP_HASHSETREQUEST`；③ FR-24 公网检索待 G0 放宽。

- **2026-11-28 状态更新（v2.4.161～v2.4.163）**：M3 进入收口，**尚未进入 M4**。
  所有者 09:18 签 [DOC-35](OWNER-DECISIONS-2026-11-28.md) 四项：决定 1 选 A（LEDBAT +
  新判据 v2 + 真内核 netem 采样，4/4 判定组合 `criterion_met=true`；EX-1 v1 仍 FAIL 78/80，
  不得写「公平性达标」）、决定 2 选 B（纯 Web UI，托盘 / 浏览器捕获 / UPnP 续租移出到 M4
  再评估）、决定 3 选 B（授权公共 DHT 机制但默认关 + 双配额 + kill switch + 审计；
  本轮无公网 announce 证据）、决定 4 不动（macOS 5 pass / 1 not_verified，不计入 NFR-02）。
  G-1～G-5 欠账全关；G-3 中继运维面三项分句 PASS 关闭（DOC-37）；G3 兼容性矩阵仍为
  人工带 6 条例外结案，机器字段 `g3_status=not_run` 未改。NFR-04 公网 P95 281/230 ms
  与 W6.7 punched-TCP BT 1 MiB 落地均已有归档，边界按 [DOC-36](M3-REMAINING-BLOCKERS-2026-11-27.md)
  执行。全量串行回归 **587 passed / 0 failed / 3 ignored**（`regression-full-20261128-v163.log`）。
  **下一轮**：R-02 复审准备、G2 记账口径复评；M4 范围已按 DOC-35 决定 5 = A
  锁定为 G4 核心（三项移出功能不纳入交付），见
  [DOC-38 M4 范围与 R-02 复审启动](M4-SCOPE-2026-11-28.md)。
  门禁红线不变：`g2_claim=true`（人为字段）、`s6_status=not_run`、
  `evidence_valid_for_pass=false`、`auto_pass=false`、`runtime_verified=false`、
  `counts_toward_nfr02=false`。

### 2026-12-01 状态更新（v2.4.201～v2.4.202）：eD2k 扩展能力补齐，公网仍 BLOCKED

> 以下 BLOCKED 为 2026-12-01 时点；2026-12-03 的真机报文闭环见下一段。

- **已实现**：裸 `ed2k://` 下载与 KAD 源字典生产接线；按 eMule 0.60d 源码 pin 的
  AICH `0x9B/0x9C`、SX2 v4 `0x83/0x84`、本地 credit 账本/队列排序与 LoginServer
  `0x01/0x40/0x16/0x33`。入口见 [API §2](../04-protocol/API.md)，线格式见
  [PROTO §2.2.5](../04-protocol/PROTO.md)。
- **验证**：单测 + 生产栈回环 + 假 server 闭环通过；全仓 `cargo test --workspace`
  **627 passed / 0 failed / 3 ignored**。见 [TEST §2.19](../05-quality/TEST.md) 与
  `tests/ARCHIVE/TEST-RUNS-2026-12-01.md`。
- **仍未关闭**：真实公网 server 登录/搜索、真 eMule peer 的 AICH/SX2 应答均
  **BLOCKED**（210/209 对 4 台公网 server 超时或拒绝；209 eMule 无可用上传文件）；
  R-02 与原六个门禁字段不变。**不写「公网 eD2k 普遍可用」，不报成功率/可达率**，
  不做 TCP 混淆、secure identification/RSA 或 server 文件源发现。

### 2026-12-03 状态更新（v2.4.203）：真机报文闭环，仍非门禁判定

- **已闭环的观测**：真实 public server `0x40` IDCHANGE + `0xD4` zlib `0x33` 搜索结果
  （300 条）；真 eMule 0.60d 的 `0x9C` AICH（单 Part 13 叶、120 MB 跨 Part 53 叶逐块
  SHA-1 通过）与 `0x84` SX2 v4（活动上传关系下 1 条源候选）；同一 120 MB 下载完成且
  SHA-256 与源文件一致。见 [TEST §2.20](../05-quality/TEST.md)。
- **实现修正**：`0xD4` server 帧解压、AICH 多分块三态校验、`sources` SX2 能力位与
  `--file-id` 只读诊断；209 `addresses.dat` 补 serverlist URL 以消除启动模态框。
- **仍未关闭**：公网 eD2k 普遍可用、KAD 源发布/搜索真机闭环、真 eMule credit 互认、
  secure identification/RSA 与 server 文件源发现；R-02 与原六个门禁字段不变。
  **不判 pass、不报成功率/可达率**。

## 相关文档

- [DOC-04 TECH-STACK Spike 清单](../02-architecture/TECH-STACK.md)
- [DOC-12 TEST 测试计划](../05-quality/TEST.md)
- [DOC-15 待决问题清单](OPEN-QUESTIONS.md)
- [CHANGELOG](../../CHANGELOG.md)
