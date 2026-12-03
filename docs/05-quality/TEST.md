---
doc_id: DOC-12
title: 测试计划（TEST）
category: 质量
version: 3.4
status: 待评审
owner: 测试组
updated: 2026-12-03
---

# 测试计划（TEST）

> **2026-11-25T17:20 状态更新**：所有者已声明 **G2 达标**，`g2_claim` 由 `false` 改为 `true`
> （依据、例外与缺口见 [DOC-34](../06-plan/G2-EXIT-RECORD-2026-11-25.md)）。
> **本文所有 `g2_claim=false` 字样均为成文时点的记录**（v3.0 / v3.1 时期），不代表现状；
> `s6_status=not_run`、`evidence_valid_for_pass=false`、`auto_pass=false` 仍是现值——
> 那三个 `false` 的含义是「工具不替人下结论」，不是「G2 没达标」。
>
> **2026-11-27 测试范围注**：NFR-02 的 macOS 真机复核见 §2.17。结果是
> **5 pass / 1 not_verified**；`not_verified` 指唤醒线程逐线程优先级没有取得证据，
> **不是 fail，也不是 pass**，不得用握手功能或进程级读数替代。

> 编号 DOC-12 · 版本 3.4 · 状态 待评审 · 责任人 测试组 · 更新 2026-12-03
> **v3.4**：新增 §2.20，记录真实 public server 登录/搜索、真 eMule 0.60d AICH/SX2
> 与 120 MB 多分块真实下载的观测闭环；§2.19 的 BLOCKED 是 2026-12-01 时点。仍不判 pass、
> 不报成功率/可达率、不外推公网 eD2k 普遍可用，不改门禁字段。
> **v3.3**：新增 §2.19，记录 v2.4.201～v2.4.202 的 eD2k 扩展能力本地验证与公网 BLOCKED 边界；不判 pass、不报成功率/可达率、不改门禁字段。
> **v3.2**：新增 §2.17 NFR-02 macOS 真机运行时复核，明确 NFR-02 两个分句、
> macOS 只验证第二分句、以及 `not_verified` 的准确含义；不改门禁口径，
> `g2_claim` / 三个工具字段 / `runtime_verified` / `counts_toward_nfr02` 均未改。
> **v3.1**：§11 补 [DOC-30](../07-operations/TCP-DISCOVERY-RUNBOOK.md) 引用、9 条
> `tcp_discovery` 定点单测与 6 项 CLI 回环冒烟；全量串行只作最终回归，不再是唯一判据。
> **v3.0**：补 §2.12–§2.15（W62 FR-11 握手拦截 / W14 FR-14 空闲休眠 / W24+W24-pub FR-24
> 关键词检索 / W25+W25-live FR-25 与真实 aMule 双向互通）。均不改门禁口径：
> `g2_claim=false`、`s6_status=not_run`；全量 `cargo test --workspace --offline`
> **384 passed / 0 failed / 3 ignored**（2026-11-20）；2026-11-24 复跑
> **499 passed / 0 failed / 3 ignored**（原始输出 `tests/ARCHIVE/evidence/cargo-test-workspace-20261124.log`）；
> v2.4.116 再复跑 **519 passed / 0 failed / 3 ignored**（`tests/ARCHIVE/evidence/workspace-test-20261124-v24116-final.log`）。
> v2.4.116 新增判据：拥塞控制虚拟时钟 4 项、中继每会话上限 2 项、DHT 治理 7 项、
> `DhtNode` key 上限 1 项、打洞 socket handoff 1 项、zlib inflate 2 项；FR-25 公网
> 双向传输与公网 TCP 打洞 BLOCKED 的判据/证据见 `tests/ARCHIVE/TEST-RUNS-2026-11-24.md`。
> 每次测试的过程与结果必须按 `tests/ARCHIVE/README.md` 归档。
> 本文是 [SRS KPI](../01-product/SRS.md) 与 [ROADMAP 质量门禁 G0～G4](../06-plan/ROADMAP.md) 的判定依据。测试代码落位于 [tests/](../../tests/README.md)。

> **【当前状态更正 · 2026-11-14 / v2.4.47】本文 §2.2、§6 之前的状态描述保留 2026-11-13 时点口径，不是现状。**
> **G1 已于 2026-11-14 通过**：T0 `--mode real` 21/21（含 2026-11-14 复跑）+ T1 `--mode real` 双物理主机 11/11，
> 均 `evidence_valid=true`；机读见 `tests/spikes/spikes.json` 的 `t1_progress` / `m1_progress.m2_gate`。
> **M2 门禁解除并已开工**（W3.3 `cr-nat` 接入 `coldrevived` 复活路径；W3.4 `cr-nat::relay_server` +
> `coldrevive-relay` 二进制 + 持有者订阅线程已落地）；[T2 本地接线验收](../../tests/e2e/t2/README.md)
> 10/10 PASS，中继改用真实服务端但仍**无真实 NAT**，`evidence_valid=false`、
> `s6_status=not_run`、`g2_claim=false`，**不构成 S6 / G2 证据**。
> **S3 / S5 / S6 状态：2026-11-17 已由所有者依证据判定**（S3 `pass` / S5 `fallback` /
> S6 `pass`（`closed_with_exceptions`），见 §2.11 与[判定记录](../06-plan/G2-SPIKE-VERDICT-2026-11-17.md)）；
> **G2 在 2026-11-18 时点仍未达标、未宣称**（`g2_claim=false`；2026-11-25T17:20 已声明达标，见 [DOC-34](../06-plan/G2-EXIT-RECORD-2026-11-25.md)）；`cargo test --workspace --offline` **260/260**（2026-11-18，v2.4.86；
> Windows 全仓 260/260。跨主机验收 `tests/e2e/w53/udp_relay_wake.py` **23/23**，走的是真实公网中继
> `119.29.150.254:7101` 与两台真实主机（`192.168.1.221` / `112.5.60.4` 出口），不是回环 mock）。
> 本轮新增 `cr-nat::relay_udp` 的 9 条单测（MAC 篡改不回声、重放丢包、未注册带原因拒绝、目标缺席回 `target_absent`、
> 会话配额拒绝、超限报文丢弃、两客户端转发、HELLO/PING 往返），全部为**回环真实 UDP**，无 mock。
> M2 实现项进度：`cr-dht` 与 LRU 接引擎已落地、中继生产化已收尾、TCP 打洞**只到原语**（见 [ADR-018](../02-architecture/adr/ADR-018-tcp-hole-punch.md)）。
> 详见 [G0-REVIEW §11](../06-plan/G0-REVIEW.md) 与 [ROADMAP §6](../06-plan/ROADMAP.md)。

## 1. 测试分层

| 层级 | 范围 | 工具 / 方法 | 目录 |
| :--- | :--- | :--- | :--- |
| 单元 | 哈希、分词、Key 生成、Challenge 校验、LRU 淘汰、状态机 | `cargo test`，覆盖率 ≥ 70% | `tests/unit/` |
| 集成 | 索引 → 造种 → 入库 → KAD 发布 → 唤醒 → 下载闭环 | 双节点 Docker 网络 | `tests/integration/` |
| 协议一致性 | 唤醒报文、错误码、JSON-RPC 契约 | 契约测试 + golden files | `tests/integration/` |
| 网络仿真 | 1,000+ 虚拟 DHT 节点、丢包/延迟/抖动、节点抖动 | 本地 DHT 模拟器（`dht_simulator.py`） | `tests/e2e/` |
| 兼容性 | 见 §3 矩阵 | 真实客户端回归 | `tests/e2e/` |
| 性能 / Soak | 见 §4 | 72 h 长稳 + RSS/CPU 采样 | `tests/e2e/` |
| 安全 | 污染注入、Sybil、洪泛、重放、路径穿越 | 故障注入测试 | `tests/e2e/` |

## 2. 测试环境

| 编号 | 环境 | 用途 |
| :--- | :--- | :--- |
| **T0** | 单机回环，两个守护进程实例不同端口 | 验证全链路逻辑，最快反馈 |
| **T1** | 局域网双机，真实 NAT 内网 | 验证 UPnP 与 UDP 唤醒 |
| **T2** | 公网多节点（≥ 8 台不同网络环境） | 测可达率与复活成功率 |
| **T3** | 可控 DHT 仿真网络（1,000+ 虚拟节点） | 测发布/查询命中与污染抗性 |

> 环境编号在 [tests/fixtures/](../../tests/README.md) 配置中保持一致。`fixtures/` 中禁止存放任何真实受版权保护内容，一律使用自制小文件与合成数据。

> **编号消歧（2026-11-14）**：上表 `T2` 是**测试环境规划编号**（公网 ≥8 台不同网络节点，尚未落地）。
> 仓库中新增的 [`tests/e2e/t2/`](../../tests/e2e/t2/README.md) 是 **M2/W3.3–W3.4 的本地接线验收套件**
> （同一主机双守护进程 + mock STUN + **真实 `coldrevive-relay` 服务端**），二者**不是同一个东西**，
> 也不是上表 T2 环境的实现；真实中继不等于真实 NAT 环境。
> 本地套件报告固定 `evidence_valid=false` / `s6_status=not_run` / `g2_claim=false`；
> 将来公网多节点套件落地时应另取目录名（如 `e2e/t2-public/`）并区分用例 ID，
> 避免把「本地接线 PASS」误读为「公网可达率证据」。

### 2.1 T0 验收脚本骨架

[T0 双节点验收骨架](../../tests/e2e/t0/README.md) 已落位于 `tests/e2e/t0/`，是 G1 门禁的机器可读证据来源。**2026-11-13 起已接线并跑通真实链路**：

| 项 | 内容 |
| :--- | :--- |
| 用例 | `T0-00`～`T0-20`，覆盖 F1→F2→F3→F4 主链路、§5 故障注入、PROTO v1 golden 契约与最小暴露检查；判据出处逐条登记在 `t0_cases.json` |
| 阈值 | 只在 `t0_config.json` 定义一次：P95 < 3000 ms（NFR-04）、复活成功率 1.0（G1）、唤醒超时 1.5 s（PROTO §3.1） |
| 环境 | A / B 两实例回环不同端口；样本由固定种子生成，无版权内容 |
| 防呆 | `--self-test` 用合成观测验证脚本本身，报告的 `evidence_valid` 恒为 `false`；`CliAdapter.wired=True` 为代码层接线，但 real 运行前动态校验三个二进制环境变量，缺任一项一律 `BLOCKED` / 退出码 2，杜绝「没跑却显示绿」 |
| 观测层 | CLI v1 契约（`t0_config.json` 的 `launch`）与 20 条真实取数映射（`t0_cli.OBSERVE_PLAN`）已落地；伴随种子 InfoHash 按 BT 规范从 info 字典原始字节独立计算。`t0_cli_selftest.py` 验证「字段缺失不合成、缺二进制抛异常」 |
| 证据 | JSON 报告落在 `tests/e2e/t0/reports/`，按 §7 附入 G1 交付物；**2026-11-13 `--mode real` 实跑 21/21 PASS、`evidence_valid=true`**（数据面由第三方 aria2 真实完成 BT 下载）。接线清单见骨架 README §5 |

> T0 只在 `127.0.0.1` 运行，除 S2 专项外不接触公共 KAD。**T0 的 PASS 只覆盖单机回环**，T1（局域网双机）通过后才与 T0 共同构成 G1 证据，见 [ROADMAP §3](../06-plan/ROADMAP.md)。

### 2.2 T1 双机验收（2026-11-13 新增 harness，真实验收仍 BLOCKED）

[T1 双机 + 真实 NAT 验收](../../tests/e2e/t1/README.md) 落位于 `tests/e2e/t1/`：10 条用例 / 40 条断言，
覆盖双机身份、跨主机 KAD 发现、UDP 唤醒、P95 / 复活成功率、伴随种子与真实 InfoHash、
第三方 BT 数据面、真实 NAT 特征、PROTO v1 golden 与最小暴露。

| 运行 | 结果 | 证据有效性 |
| :--- | :--- | :--- |
| `--self-test` | 11/11 PASS（含注入坏观测判 FAIL 的断言引擎自检） | `false`（合成观测） |
| `--lan-precheck --address-mode aliases` | 10 PASS / 1 SKIP（T1-01 双机身份） | `false`（同一物理主机） |
| `--lan-precheck --address-mode nic` | 10 PASS / 1 SKIP（T1-01 双机身份） | `false`（同一物理主机） |
| `--mode real` | 10 BLOCKED / 退出码 2 | `false`（无第二台物理主机） |

预检真实量测：唤醒 P95 **2.0 ms**（30 样本、0 超时）、复活 **30/30**、aria2 跨地址完成 BT 下载。
`evidence_valid=true` 仅当 `--mode real` + 全用例 PASS 无 BLOCKED/SKIP + `/health` 实测 A/B 的
`machine_id` 与 `host` 均不同 + 真实 NAT 报告 + 观测来源 `real`。

**环境阻塞（实测，非推断）**：`t1_netprobe.py` 的 25 组真实 UDP 探测显示本机同 IP `5/5` 可达、
跨 IP 仅 `6/20`（全部只在回环别名之间）；物理网卡与 Hyper-V 交换机双向 `WSAENETUNREACH (10051)`。
WSL / 第二台虚拟机被安全策略禁止，未做绕过。**设计缺口**：M1 CLI MVP 无 UPnP / NAT-PMP / 打洞 / 中继，
跨 NAT 双机须先补穿透栈（详见 [T1 README §5](../../tests/e2e/t1/README.md)）。

> **【2026-11-14 状态更正】以上 §2.2 表格、环境阻塞与设计缺口描述均为 2026-11-13 单机时点记录。**
> 用户部署第二台物理主机（B=192.168.1.209 / DESKTOP-CCE53RF，A=192.168.1.210 / DESKTOP-DJQSC95）后，
> `--mode real --refresh-nat` 已实跑 **11/11 PASS、`evidence_valid=true`**
> （报告 `tests/e2e/t1/reports/t1-20261114T084653Z-real-aliases.json`，现场 STUN 探针
> `t1-nat-20261114T084639Z.json`），与 T0 21/21 共同构成 **G1 通过**；「只有一台物理主机」的阻塞条件已消除。
> 「M1 无 NAT 穿透栈」的**接线层**缺口已由 M2/W3.3 的 `cr-nat` 接入关闭
> （[T2 本地接线验收](../../tests/e2e/t2/README.md) 10/10 PASS，`evidence_valid=false`）。
> **S6 判据现状**：2026-11-17 两半真实证据已齐，所有者判定 `pass`（`closed_with_exceptions`），
> 详见 §2.11；机器常量 `s6_status` 仍为 `not_run`（工具不替人下结论）。
> **2026-11-16 口径变更（[ADR-012](../02-architecture/adr/ADR-012-r04-best-effort.md)）**：
> S6 不再以「可达率 ≥70%」判定，改为四条定性要求（5 类各有真实设备证据 / 每类两条路径各 ≥30 次
> 真实观测 / 直连失败时中继必须送达 / 结论由执行人手工回填）。可达率降为描述性统计。
> **2026-11-17 第二次口径变更（[ADR-016](../02-architecture/adr/ADR-016-s6-emule-like-reach.md)）**：
> 上一条的「5 类各有真实设备证据」**不再是 pass 前提**——S6 阶段性改为 eMule 式可达语义：
> 真实 NAT 设备上 HighID（`direct` 可达）与 LowID（`direct` 失败但 `relay` 送达）两半
> 各有真实证据，节点自报声明与实测一致（ADR-013 / W5.2）；类别覆盖降级为描述性清单。
> **一条没松**：条款①两台不同物理主机 / 条款②真实设备 / 每路径 30 次真实 `WAKEUP_ACK` /
> 无数值承诺 / 不自动 pass / `S6.status=not_run` / `g2_claim=false`。
> 满足后 G2 只能写「按 eMule 语义结案，带已知限制」。`nat_matrix.py --self-test` **24/24**。
> 现有证据（2026-11-17 补跑后）：W3.7 symmetric 真实报告覆盖 LowID 一半
> （direct 0/30 + relay 30/30）；反向拓扑报告覆盖 HighID 一半
> （port-restricted-cone 持有 + symmetric 请求，direct **3/30** + relay **30/30**）。
> `--aggregate` 得 `status=OBSERVED`、`evidence_valid=true`、`reach_evidence.complete=true`；
> `full-cone`/`restricted-cone`/`cgnat` 仍登记为已知限制，类别清单（2/4）不是 pass 前提。
> 按 eMule 语义可结案，但不得写「NAT 矩阵通过」或「G2 达标」。
> 方法见 [nat-matrix.md §23](../../tests/spikes/s6/nat-matrix.md)。

### 2.3 W5.1 引擎下载验收（2026-11-16 新增）

生产守护进程第一次有了自己的数据面。脚本 `tests/e2e/w51/engine_download.py`，全本机回环、
DHT 关闭、tracker 用 A 的内置 `/announce`，**不产生任何公网报文**：

```
B --/cli wake--> A            A: COLD → HOT，引擎解除暂停开始供片（W5.1b 起）
B --/jsonrpc aria2.addUri--> cr-engine ← 按 tracker 返回的 peer 直连 A 拉分片
B 落盘文件 → SHA-256 与样本逐字节比对
```

通过条件（三条同时成立，缺一条即 fail）：

| # | 断言 | 来源 |
| :--- | :--- | :--- |
| ① | `status=complete` 且 `completedLength=1048576` | 引擎计数器（`/jsonrpc tellStatus`） |
| ② | 落盘文件 SHA-256 == 样本 SHA-256 | 真实文件 |
| ③ | A 侧 `served_bytes >= 1048576` | 供片方计数器（`/cli seed`，W5.1b 起来自引擎） |

**2026-11-16 实测（4 次复跑一致）**：8/8 断言 PASS，1 MiB / 4 片 / 64 次 request，
`served_bytes=1048576`，样本与落盘 SHA-256 均为 `37be9cb3…79e17`；报告落
`tests/e2e/w51/reports/engine-download-*.json`（本地证据，gitignore）。
**边界**：单机回环、无第三方客户端参与、不构成 G3 或 S1 的新证据，也不产生任何可达率数字；
它只回答一个问题——「生产守护进程能不能自己把种子下完并校验通过」，答案是能。
**2026-11-17 口径收窄（W5.1b）**：做种侧也换成同一套库后，本条两端同库，只能证明「协议自洽」，
**不再构成独立互证**；标准协议互通由 §2.4 与 T0-08 的第三方客户端承担。

### 2.4 W5.1b 引擎做种 → 第三方客户端（2026-11-17 新增）

做种从手写种子端换成 `cr-engine`（librqbit）后，**必须由一个不是我们写的客户端来验收**，
否则只是「自己和自己互通」。脚本 `tests/e2e/w51b/seed_to_thirdparty.py`，仍全本机回环、
DHT/PEX 关闭、tracker 用 A 的内置 `/announce`：

```
COLD: 第三方 aria2 → A 的 bt_port（端口在听，引擎停在 paused）→ 拿不到任何分片
唤醒 : B --/cli wake--> A → 引擎 activate（幂等）→ state=hot
HOT : 第三方 aria2 → 完整 1 MiB → SHA-256 与样本一致 → A 引擎 served_bytes=1048576
```

九条断言（缺一条即 fail）：

| # | 断言 | 来源 |
| :--- | :--- | :--- |
| ① | A 日志有「做种引擎就绪」且无旧种子端 | 守护进程日志（身份检查，防跑旧二进制） |
| ② | 伴随种子可取回 | `/torrent/<infohash>` 真实字节 |
| ③ | COLD 时 `state=cold`、`served_bytes=0` | `/cli seed`（引擎计数器） |
| ④ | COLD 时第三方客户端拿不完整 | aria2 8 s 内 `bytes_on_disk=0` 并超时 |
| ⑤ | 唤醒后 `state=hot` 且 `seeding_hot=true` | `/cli seed` |
| ⑥ | 第三方客户端下完且字节数正确 | aria2 退出码 0 + 落盘大小 |
| ⑦ | 落盘 SHA-256 == 样本 | 真实文件 |
| ⑧ | 供片方计数器覆盖全量 | `served_bytes >= 1048576` |
| ⑨ | 连发 3 次唤醒后仍 hot | 激活幂等回归（librqbit 对 live 任务 unpause 会 bail） |

**2026-11-17 实测（3 次复跑一致）**：9/9 PASS，样本与落盘 SHA-256 均为 `f8e3fa3a…670aa29`，
报告落 `tests/e2e/w51b/reports/seed-to-thirdparty-*.json`（本地证据，gitignore）。
同时 T0 `--mode real` 21/21，其中 **T0-08 就是第三方 aria2 从引擎做种处完成标准下载**。
**边界**：回环、无公网报文、不含任何可达率数字；LAN/公网上的旧客户端复核仍未做。

### 2.5 W5.1c LAN 跨主机复核（2026-11-17 新增）

回环测不出三类问题：**绑定地址写错**（只听 127.0.0.1）、**入向被拦**、**tracker 把回环地址
当 peer 通告出去**。所以下载方必须搬出本机。脚本 `tests/e2e/w51c/lan_thirdparty.py`：

```
A = 192.168.1.210（Windows，本机，引擎监听 0.0.0.0:18782）
B = 127.0.0.1（只负责发 WAKEUP_REQ）
下载方 = 192.168.1.221（Ubuntu，Transmission 3.00 与 qBittorrent 4.5.1，均真实网卡）
样本 4 MiB = 16 片；DHT/PEX/LSD 关闭；tracker 为 A 的 /announce
```

十八条断言（缺一条即 fail），关键几条：

| # | 断言 | 来源 |
| :--- | :--- | :--- |
| ① | **221 越过网卡**访问 A 的 `/health` 返回 200 | 在 221 上执行 curl |
| ② | 引擎实际监听 `0.0.0.0:<bt_port>` | 守护进程日志 |
| ③ | 种子 `announce` 指向 A 的 **LAN** 地址 | 221 上取回的 .torrent 字节 |
| ④ | tracker 对 221 通告的 peer 就是 A 的 LAN 端点 | 从 221 发标准 announce 后解析 compact peer |
| ⑤ | `/scrape` 返回 200 | 221 上 curl |
| ⑥ | **COLD 负对照**：唤醒前客户端 Done=0% 且 `served_bytes=0` | 客户端计数器 + 供片方计数器 |
| ⑦ | 唤醒后 `state=hot` | `/cli seed` |
| ⑧ | 客户端报告 100% 且落盘 SHA-1 与样本一致 | 客户端 RPC + `sha1sum` |
| ⑨ | 供片方 `served_bytes` 覆盖全量（qB 阶段按增量算） | `/cli seed` |

**2026-11-17 实测（3 次连续复跑，18/18 一致）**：样本/落盘 SHA-1 均为 `66c5db8d…330c2`；
Transmission 阶段 `served_bytes=4194304`，qBittorrent 阶段增量 `4194304`（累计 8388608）。
报告落 `tests/e2e/w51c/reports/`（本地证据，gitignore）。

**本节抓到的两个真问题（都已处理）**：

1. **µTP 首连问题**：Transmission 默认优先用 µTP（UDP），当时服务端只开了 TCP，它**先 U 后 T**、
   回落很慢，现场表现是「TCP 连上了但没有字节流动」。抓包证据：`221.19501 > 210.18782
   UDP length 30`，全程没有发往 18782 的 SYN；关掉 µTP 后立刻 ESTAB 并下载完成。
   本节当时记的「librqbit 不支持 µTP」**是错判**——库自带 `librqbit-utp`，只是
   `ListenerOptions` 默认 `TcpOnly`，我们没打开。**W5.1e 已修正并补验**（见 §2.7），
   本节的客户端仍显式降到 TCP，用于单独验 TCP 路径。
2. **`/scrape` 返回 404**：标准客户端加种子后会 scrape，404 会让它持续报
   「Scrape error: 404」并退避。已实现标准 scrape 响应（std-only、按 query 里的二进制 info_hash 回
   `complete=1 / incomplete=0`），单测 2 条覆盖（含二进制 hash 不能被当字符串处理）。

**边界**：LAN（同一二层网段）、无公网报文、**`evidence_scope=lan-cross-host`、`is_s6_evidence=false`**；
不含任何可达率数字，也不构成 G2/G3 新证据。公网入向见 §2.6、µTP 见 §2.7、公网 µTP 见 §2.8、aMule 公网 KAD 见 §2.9、唤醒可达性决策见 §2.10。

### 2.6 W5.1d 公网入向复核（2026-11-17 新增，当前 PASS）
验证「外部主机能否越过互联网从 A 的引擎取片」。脚本 `tests/e2e/w51d/public_inbound.py`：

```
A        = 192.168.1.210（公网 egress 112.5.60.4，做种监听须为 0.0.0.0:17802）
外部主机 = 192.168.1.222（WAN 112.5.32.34，Transmission 3.00；它同时挂在 LAN 上）
样本 4 MiB；nat.bt_external / nat.http_external 由运维在 CPE 上真实建好后才可填
```

判据分两段，**第一段过不了就直接 BLOCKED，不进入客户端阶段**：

| 阶段 | 判据 |
| :--- | :--- |
| 映射探测 | 外部主机 `connect <A 公网IP>:17800` 与 `:17802` 均成功 |
| 配置自洽 | `/nat/public` 报 `engine_listen=0.0.0.0:*`、announce 两条、`inbound_verified=false` |
| 发现面 | 外部主机经公网取回种子（200 + 真实字节）；种子带 `announce-list`（LAN + 公网） |
| tracker | 外部主机 announce 后，返回的 compact peer 是 **公网端点**（不是 192.168.x） |
| 路径 | **A 侧 `bt_port` 上已建立连接的对端是公网 IP**（用系统连接表读，不看引擎自报） |
| 数据 | COLD 负对照 0 字节；唤醒后 100%、落盘 SHA-1 一致、供片方计数覆盖全量 |

**「两侧证据同时成立」是这条的关键**：222 同时挂在 LAN 上，只看「下载成功」会被内网捷径骗过。
脚本因此把种子换成**只有公网 announce** 的变体（同一个 info 字典换壳，InfoHash 不变，脚本内复核），
再从 A 侧连接表确认对端不是 RFC1918。

**2026-11-17 首次实测：BLOCKED（已解除）**。外部主机对 `112.5.60.4:17800` 与 `112.5.60.4:17802` 均
`TimeoutError`（不是 RST——是网关直接丢弃，符合「无 DNAT 规则 + 有状态防火墙」）。
本机核实过的旁路手段全不可用：默认网关 `192.168.1.254` 的 **UPnP / NAT-PMP / PCP 全部无响应**
（首次探测误用了 `192.168.1.1`，按真实网关重测仍为 false），本机**无全局 IPv6**。
因此 `status=blocked`，报告里列出需要的两条规则：

```
TCP 112.5.60.4:17800 -> 192.168.1.210:17800     # tracker / .torrent
TCP 112.5.60.4:17802 -> 192.168.1.210:17802     # BT 数据面
```

**2026-11-17 11:05 起（运维在 CPE 建好上述两条映射后）：PASS，17/17，累计 8 轮（最近连续 2 轮）**。
外部主机（222，WAN `112.5.32.34`）完整跑通「公网取种 → announce → 唤醒 → 取片」：

| 观测 | 值 |
| :--- | :--- |
| 端口探测 | `112.5.60.4:17800` / `:17802` 均 `OPEN` |
| 公网 `/health` | `200`，`node=A` |
| 伴随种子 | `200`，567 B；`announce-list` 两条（LAN + 公网），InfoHash `f59221cd…495fc206` 不变 |
| tracker 对公网请求方 | `112.5.60.4:17802`（不是 192.168.x），响应 62 B |
| COLD 负对照 | 客户端 `Done=0%`、`state=cold`、`served_bytes=0` |
| 唤醒后 | `seeding_hot=true`；客户端 `100%`；落盘 SHA-1 `4f1b8617…d69` 与样本一致 |
| 供片方计数 | `served_bytes` ≈ 4.19 MB（≥ 4 MiB 全量） |
| **路径** | A 侧 `bt_port` 连接对端 = `['112.5.32.34']`，LAN 对端 `[]` —— 不是内网捷径 |

`--probe-only` 只验端口、不拉客户端，用于映射刚建好时快速确认。

**这条链路慢**：4 MiB 实测 155–235 s（含首包前约 8 s），同环境 LAN 档是秒级。形态是稳定而非停滞
（逐秒百分比单调推进），但**不据此给出任何速率/可达率结论**（ADR-012）；成因未定位，登记为观察项。

报告落 `tests/e2e/w51d/reports/`（本地证据，gitignore）；`evidence_scope=public-inbound-single-egress`、
`is_s6_evidence=false`，**不含任何可达率数字**，不构成 S6/G2 证据。

**非通过轮次的归因（写清楚，避免把量具故障记成产品失败）**：映射建成后共跑 13 轮，8 轮 17/17，
另外 5 轮各有 1–3 项失败，逐条都能定位到 harness：`xxd -p` 过 Windows 控制台污染二进制（2 轮，
表现为「tracker 没有 peer」）、222 的 sshd 掐连接（3 轮，分别表现为 `/health` 不 200、`sha1sum`
拿不到 hash、轮询无输出）。修复后最近两轮均 17/17。

**harness 自身的坑（已修，不是产品问题）**：① 222 的 sshd `MaxStartups` 会把「命令没跑成」
伪装成业务失败——现在载体错误单独识别并重试（`Peer.run_ok`）、空响应带 `http_code/size/rc`
三元组、`sha1sum` 先辨 `__NOFILE__` 再判失败、两次连接间隔 ≥1.5 s、两个端口一次连完；
② 二进制 bencode 不再经 `xxd` 过控制台，改「远端落盘 + base64」；
③ 本机 Windows 上 ControlMaster 不可用（`ssh -f` 起的常驻 master 会被回收，`-O check` 反复失败，
反而 0.4 s→21 s 抖动），改用单次连接 + 分类重试，并把逐秒轮询塞进对端一条 ssh 里跑完；
④ 复位用 `-t all -r`（按 id 删在重试时会删错），且复位后必须确认只剩 1 个任务。

### 2.7 W5.1e µTP（BEP 29）互操作复核（2026-11-17 新增，PASS）

验证「默认配置的标准客户端能否直接走 µTP 取片」——也就是 §2.5 里那条被登记成「缺口」的行为。
脚本 `tests/e2e/w51e/utp_thirdparty.py`：

```
A        = 192.168.1.210（nat.utp 默认开；引擎 TCP + uTP 同端口监听）
下载方   = 192.168.1.221：Transmission 3.00（utp-enabled=true，默认行为）
                          qBittorrent 4.5.1（Session\BTProtocol=2，仅 uTP）
样本 4 MiB；`--clients transmission|qbittorrent` 可单跑，`--keep` 保留现场
```

判据**必须两侧同时成立**，任何一侧单独都不算：

| # | 判据 | 观测手段 |
| :--- | :--- | :--- |
| ① | 引擎请求了 µTP **且** UDP 端口真的被占 | 启动日志 `utp_requested` / `utp_udp_port_occupied` |
| ② | **UDP 端口的属主就是这个守护进程** | `netstat -ano -p UDP` 的 PID 与进程 PID 比对（不看自报） |
| ③ | 客户端**自报** peer 走 µTP | Transmission `peers[].isUTP`；qB `torrentPeers.connection` |
| ④ | 传输全程 A 侧**没有**来自 221 的 TCP 连接 | `Get-NetTCPConnection` 按 bt_port + 对端 IP 逐秒采样 |
| ⑤ | COLD 负对照仍成立 | 唤醒前客户端 0%、`state=cold`、`served_bytes=0` |
| ⑥ | 落盘 SHA-1 一致 + 供片方计数覆盖全量 | 客户端 `sha1sum` / `/cli seed` |

**2026-11-17 实测：PASS，20/20，连续 4 轮**：

| 观测 | Transmission 3.00 | qBittorrent 4.5.1 |
| :--- | :--- | :--- |
| 客户端自报传输层 | `utp=1, tcp=0`（`isUTP=true`） | `connection=μTP`（50 条采样里恒为 uTP） |
| 下载 | `100%`，6 tick | `100%`，2 tick |
| 落盘 SHA-1 | `8d5d0dea…309d72`（与样本一致） | 同 |
| 供片方增量 | `4194304` | `4194304`（累计 `8388608`） |
| A 侧 TCP 连接 | 8 次采样、0 次命中 | 同 |

**边界**：LAN（同一二层网段）、无公网报文；`evidence_scope=lan-utp-interop`、`is_s6_evidence=false`；
不含任何速率/可达率数字（ADR-012）。**公网 µTP 已在 §2.8 补验**（本轮只覆盖 LAN）。

**这一轮纠的是一年前的判断，不是代码**：`librqbit` 9.x 自带 `librqbit-utp`，
`ListenerOptions.mode` 默认 `TcpOnly`。把「默认关」读成「不支持」，才会得出「要自己写 µTP」的结论。

**harness 的坑（已修）**：qB 的 peer 列表只在连接存在时才有内容，4 MiB 在本环境 1–2 秒就下完，
「一次一条 ssh」的采样（自己 ~0.4 s/次）会整段错过传输窗口，读出来是「没有 peer」——
第一次就是这么把「走了 µTP」误判成「没走」的。改成在 221 本地起一个 0.1 s 间隔的采样进程、
事后取文件，才拿到 50 条样本。同类问题还有：`Session\BTProtocol` 是位掩码
（1=TCP、2=uTP、3=两者），之前 w51c 里写的 `0` 并不等于「仅 TCP」。

### 2.8 W5.1f 公网 µTP（BEP 29）复核（2026-11-17 新增，PASS）

把 §2.6（公网 TCP）与 §2.7（LAN µTP）拼起来。**拼不起来的点是映射**：CPE 上的两条 TCP 规则
对 UDP 无效，µTP 的入向是另一条独立的 `UDP <wan>:17802 → 192.168.1.210:17802`。
没有它，默认配置的客户端会先等 µTP 超时再回落 TCP——公网侧看起来就是「连上了但迟迟没数据」。
脚本 `tests/e2e/w51f/public_utp.py`：

```
A        = 192.168.1.210（nat.bt_external/http_external + nat.utp=true，监听 0.0.0.0:17802 TCP+UDP）
下载方   = 192.168.1.222（WAN 112.5.32.34）：qBittorrent 4.5.1，Session\BTProtocol=2（仅 uTP）
样本 4 MiB；`--probe-only` 只验三条映射；`--keep` 保留现场
```

判据**必须两侧同时成立**，另加一条与 µTP 无关的「量具」前置：

| # | 判据 | 观测手段 |
| :--- | :--- | :--- |
| ⓪ | CPE 上确有 **UDP** 公网映射 | 用**回显服务**（与 µTP 无关）单独验证：外部发 3 包，包从 `<wan>:17802` 原路返回 |
| ⓪b | 该映射没有走 LAN 捷径 | A 侧回显进程记录的源地址必须是 `112.5.32.34`（若为 `192.168.1.222` 则作废） |
| ① | A 的引擎在 BT 端口上真的绑了 UDP | `netstat -ano -p UDP` 的 PID 与守护进程 PID 比对（不看自报） |
| ② | 客户端物理上不可能走 TCP | `Session\BTProtocol=2`（仅 uTP） |
| ③ | 客户端**自报** peer 是公网端点且走 µTP | qB `torrentPeers`：`ip=112.5.60.4, port=17802, connection=μTP`（0.1 s 采样） |
| ④ | A 侧 bt_port 全程没有 TCP 连接 | 逐 0.3 s 采样 `netstat`，按对端 IP 分类：公网与 LAN 都必须为空 |
| ⑤ | COLD 负对照仍成立 | 唤醒前客户端 0%、`state=cold`、`served_bytes=0` |
| ⑥ | 数据确实是 A 给的 | 落盘 SHA-1 一致 + 供片方 `served_bytes` 增量覆盖全量 |

**2026-11-17 实测：PASS，25/25，连续 3 轮**（`run-20261117T1551/1555/1558`）：

| 观测 | 结果 |
| :--- | :--- |
| UDP 映射量具 | 3/3 回显；A 侧源地址 `112.5.32.34`（公网，非 LAN） |
| tracker 决策 | 对公网请求方回 `112.5.60.4:17802` |
| 客户端进度 | `progress=1.000000`（3 轮分别 143 / 153 / 147 次轮询，1 s/次） |
| 客户端自报 | 1473–1577 条采样，peer 恒为 `112.5.60.4:17802` / `connection=uTP`；**TCP peer 0 条** |
| 落盘 SHA-1 | `5118386a…f308a483`（3 轮均与样本一致） |
| 供片方增量 | `4194304`（基线 0 → 全量） |
| A 侧 TCP | 公网 `[]`、LAN `[]`（无 TCP，也就没有 LAN 捷径） |
| COLD 负对照 | 客户端 0%、`served=0` |

**边界**：单个出口（A 的家宽）；`evidence_scope=public-utp-single-egress`、`is_s6_evidence=false`；
不含任何可达率数字（ADR-012）。**观察项**：4 MiB 走公网 µTP 用 143–153 s，与 §2.6 的 TCP 档
（155–235 s）同量级——未见 µTP 额外恶化，成因仍未定位，不折算成吞吐结论。

**harness 三个坑（都已修，且都不是产品行为）**：
- 轮询最后一块尾部带着 `POLL_END`，直接 `json.loads` 会失败，**100% 那一格被静默丢掉**，
  读出来恒为 97%；
- 中断条件写成 `0\.99[0-9]*`，会在 **`0.992188`（16 片里还差两片）** 就 break——把「已完成」
  写成「没下完」，而同一轮的 SHA-1 其实已经一致；`int()` 截断也会把非 1 的收尾值读成 99%。
  现在只认 `progress=1`，百分比只用于显示；
- 复位只发一条 delete 就重加，qB 会重新校验残留文件并**断点续传 48 KiB**，
  于是供片增量恰好少 49152 B。现在必须先证明文件不存在（`test -e` → `GONE`）再重加。



### 2.9 W5.1g aMule 公网 KAD 索引面复核（2026-11-17 新增，PASS）

G3 的 `g3.amule_kad_index` 例外原先是「aMule 能经 eD2k TCP 送文件，但 KAD PUBLISH 静默」。
所有者补开 221 的公网入向 `UDP 4672` + `TCP 4662` 后，`tests/e2e/w51g/amule_wan_kad.py`
用真实 0x43/0x33 帧复核。**先量网络，再量 aMule 自己的判定状态**：

| # | 判据 | 观测 |
| :--- | :--- | :--- |
| ① | 公网 TCP 4662 可连，且 221 看到的源是 `112.5.32.34` | 从 222 连公网地址并保持连接；`ss` 对端地址核对（不是 LAN 捷径） |
| ② | 公网 UDP 4672 双向可达 | 221 上 tcpdump 过滤 `udp port 4672 and host 112.5.32.34`：入向 `112.5.32.34.x > 192.168.1.221.4672` 与 aMule 回包同时出现 |
| ③ | 公网侧 PUBLISH 被 ACK 且 SEARCH 取回本条 | `kad-mini wan-index-probe`；键贴着 `BOOTSTRAP_RES.self_id` 取（top32 距离 0），排除 `SEARCHTOLERANCE` 越界分支 |
| ④ | LAN 对照同样成立 | 同一 aMule 的 LAN 地址 `192.168.1.221:4672` 跑 `lan-index-probe` |
| ⑤ | 负对照 | 同一公网地址上未监听的 `4673` 跑同样帧，必须零回包 |
| ⑥ | 命名空间不串味 | `lan-ns-dual` 在**一个 socket** 内写两个 16B 键、逐键读回全部标签：自己的标签在、对方的标签不在 |

**2026-11-17 实测：PASS，20/20**（`run-20261117T091525Z`，公网 2 轮）：
`verdict=wan_confirmed_publish_then_retrieve`（2/2）、键距离 0、LAN `confirmed_publish_then_retrieve`、
`namespace_isolated`（两键写入 ACK、两次回查都有应答且 `other_label_present=false`）、
未监听端口 `reachable=false`、抓包两轮均见公网源入向与对应回包。

**关键观测，不是「加映射就好了」**：同一份 aMule 二进制、同一条路径，在**重启前**对 PUBLISH
一律静默（LAN 与公网都静默），`BOOTSTRAP_RES` 却正常回；重启后同样的帧立即被接受。
归因不是 NAT、不是 RC4 混淆、也不是键越界，而是进程内的「UDP 未被验证」状态未重判。
所以验收显式提供 `--restart-amule`（运维动作），并把「端口通」与「aMule 愿意入库」分成两条判据。

**量具坑（都已修）**：① tcpdump 按 `host:port` 冒号匹配，而实际输出是点分
`192.168.1.221.4672` → 明明抓到 46 行仍判 FAIL；② 抓包进程没用 `setsid nohup`，
ssh 退出会带走它，首轮 0 行；③ `-c 80` 被 aMule 自身的 KAD 流量填满，第二轮来不及抓我们的帧，
现改为按 `host 112.5.32.34` 过滤；④ 六个独立 socket 做 2 写 4 读会被 aMule 的 UDP 节流打断
（第 4 次查询稳定静默），且「按对方标签查本键」本就不是 KAD 语义——改为单 socket 双写、
每键一次查询后本地核对标签。

**边界**：单目标、经真实 NAT，但**不做公共 KAD 宣告、不扫网**；脚本输出
`g3_verdict=not_run`、`evidence_valid_for_pass=false`，结论由实验执行人回填；不含速率数字（ADR-012）。


### 2.10 W5.2 唤醒前查可达性（ADR-013 接线，2026-11-17 新增，PASS）

原语（`cr-nat::reach`、帧 0x08–0x0B、`--lookup`）早已交付，但 `wake_with_plan` 仍按静态顺序
先试直连、超时后才走中继。`tests/e2e/w52/reach_gated_wake.py` 用三台真实主机收口：

```
中继  192.168.1.221:7200（一次性实验 PSK；先升中继再升客户端）
持有者 222（ens160 192.168.34.222 / WAN 112.5.32.34，真实 symmetric），node_id=A
请求者 A（192.168.1.210 / WAN 112.5.60.4），node_id=B
```

判据必须两侧同时成立，且量具本身要有正对照：

| # | 判据 | 观测手段 |
| :--- | :--- | :--- |
| ① | 对端真是 symmetric | 222 上 `nat probe`：`nat_type=symmetric`，映射 `112.5.32.34:2062`（端口≠内部、来自公网出口） |
| ①b | 声明已传播且不污染抓包窗口 | `nat reach`（只查、不发包）轮询到 `declared=true` / `class=relay-only` 后才开抓包 |
| ② | 中继里确有声明 | `nat wake` 返回 `reach_lookup.declared=true`、`class=relay-only`、`skip_direct=true` |
| ③ | 决策真的改了候选 | `attempts` 只有 `kind=relay`，`path=relay`，拿到 `WAKEUP_ACK` |
| ④ | 零直连包 | 222 的 ens160 抓包 `udp and host 112.5.60.4`，主窗口 0 条 |
| ⑤ | 量具没有失灵 | 另起窗口 `only_kind=stun-mapped` 强制直连，同一抓包必须 >0 条且 `notes` 明说旁路 |

**2026-11-17 实测：PASS，21/21，连续 3 轮**（`run-20261117T100246Z/100339Z/100415Z`）。
`reach_lookup` RTT 13 / 22 / 16 ms、TTL 3600000 ms、`declared_at_ms` 为当轮真实探测时刻；
主窗口抓包 0 条，对照组抓到 2 条真实 UDP 报文（第 1 轮因请求侧自映射 STUN 抖动用了
3 次对照唤醒，后两轮各 1 次；每次结果都留在报告的 `control_attempts` 里）。
`only_kind` 旁路只在验收里出现，生产默认调用没有这个开关。

**这轮先抓到一个真产品缺陷，不是量具缺陷**：修复前 `nat reach` 明明查到 `relay-only`，
紧接着 `nat wake` 的查询却有 2/3 概率变回 `unknown`、把注定失败的直连又试一遍。
222 的 `holder.log` 显示订阅连接每 500 ms 读超时就 `订阅中断` → 1 s 后重连：
`recv_frame()` 把 `WouldBlock/TimedOut` 和真断链压成同一类字符串错误，订阅线程误判断链；
服务端在旧连接退出时 `forget_local` 删声明，于是中继在「1 秒空窗」里如实回答「不知道」。
修复两处：① `RelayConn::recv_frame_optional` 保留超时类型，订阅空闲超时时**不断链**、只在
声明真的变化时补发 `REGISTER_DECLARED`；② 服务端退出清理只在旧连接仍是当前注册表项时
才 `forget_local`，避免重连竞态抹掉新声明。修复后同一份 222 日志只有一次 `已订阅` +
一次 `可达性声明更新: relay-only`，无周期性重连。两条各有一条单测守着。

**边界**：`s6_status=not_run`、`is_s6_evidence=false`、`g3_verdict=not_run`，不写 G2/G3 结论，
不含速率/可达率数字（ADR-012）。本轮只证明「查到 relay-only 就不打洞」这一半；
「A 作为对端时查到 direct 并直连成功」仍由既有 W3.6/W5.1 系列证据覆盖，不在本脚本内重跑。

**harness 坑（已修）**：`pkill -f '<含 --listen>'` 会匹配到自己的 ssh 命令行把 shell 杀掉
→ 改用按实际进程名（Linux 截断到 15 字符 `coldrevive-rela`）的 `pkill -x`；
中继绑具体地址后 `127.0.0.1:7200` 必然拒绝，检查要连 `192.168.1.221`；
221 的原 Cargo.lock 不含本机新加的 `bytes`，整仓覆盖会触发 221 缺 `pkg-config` 的
`openssl-sys` 编译失败 → 只覆盖协议面相关源文件并 `touch` 强制重编。


**M0 前置**：[tests/spikes/](../../tests/spikes/README.md) 是 G0 的 Spike 实验包（S1–S8 判据、状态登记、结论回填规则），`m0_preflight.py` 只检查实验条件是否齐备，不产出任何 Spike 结论。截至 2026-11-13：S1 / S2 / S4 / S7 为 `pass`、S8 由项目所有者豁免登记为 `pass`（无书面意见）、S3 / S5 / S6 为 `not_run`；G0 已由所有者批准条件冻结，详见 [G0-REVIEW](../06-plan/G0-REVIEW.md)；`cargo` 已可用、S2 实网实验已获人工批准，最小 eMule KAD 客户端的真实 `0xE4` wire 本地回环与 LAN 真实客户端互操作探测均已跑通（均不构成 S2 结论），G0 参数与 bootstrap 清单已确认、判据口径已回写，**S2 已于 2026-11-10 判 `pass`**（`PUBLISH_RES load=1` + `SEARCH_RES` 命中，并由两进程 A/B 独立取回，详见 [PLAN.md §20–§21](../../tests/spikes/s2/PLAN.md)）；早期 0 响应系 IP 字节序（v2.4.14）与 Kad tag 帧头（v2.4.26）两处编码缺陷，非网络过滤；v2.4.7 已补齐 P4 前置实现（`0xE5` 解包、tolerance 收敛、跳过 HELLO、bootstrap 公网校验）；**v2.4.38 起第三方 BT 客户端（Motrix Next / aria2 1.36.0）、M1 二进制与 `CliAdapter.wired=True` 均已就绪，T0 `--mode real` 已实跑 21/21 PASS**。S3 / S5 / S6 仍为 `not_run`（G0 条件冻结豁免），T1 真实验收仍 `BLOCKED`，故 G1 未通过。
〔**以上结句为 2026-11-13 时点口径；2026-11-14 已更正为 G1 通过**（T0 21/21 + T1 real 11/11，均
`evidence_valid=true`），见本文开头更正与 §2.2 补记。**S3 / S5 / S6 状态仍 `not_run`**，G2 未达标。〕

**ADR-011 L1 / L2 探针证据（2026-11-11，不构成 T0/T1 或 Spike 结论）**：[S2 实验包](../../tests/spikes/README.md)
在 `127.0.0.1` 与 RFC1918 上另产出两组回归 —— `kad-mini`（`cargo test` 21/21、`selftest` 48/48、
`loopback` 发布 ACK 5/5 + 命中 5/5、`l2-source-probe` 在真实 aMule 上完成 `0x43`+`0x44` 双轨发布与
`0x33`+`0x34` 双轨取回）与 `ed2k-mini`（`cargo test` 31/31、`selftest` 26/26、
3/3 真实 TCP 回环完成下载/上传分片闭环、真实 eMule `HELLO` 握手成功）。
报告固定 `public_network_contacted=false` / `evidence_valid_for_pass=false`，**0 个公网报文**。
缺口依旧：该 LAN 对端共享文件数为 0，能力「从旧客户端下载」只能靠自两端回环证明，须在 M1
换真有共享文件的对端补测；`OP_SETREQFILEID (0x4F)` 的源码/客户端差异登记为开放观测。
详见 [PLAN §23](../../tests/spikes/s2/PLAN.md)。

### 2.11 2026-11-17 补跑与判定：S3 公网 key / S5 真实 tc/netem / S6 HighID

按项目所有者显式授权（`S3 可以向公网发 key 测试…s6 的一半也进入实测，s5 也真实测一下`），
三个残余证据缺口本轮都补了真实观测；随后由所有者依证据下判定
（[G2-SPIKE-VERDICT-2026-11-17](../06-plan/G2-SPIKE-VERDICT-2026-11-17.md)）：

| 项 | 真实证据 | 判定 |
| :--- | :--- | :--- |
| S3 公网 Mainline DHT | 两个独立进程、不同 node id；announce 宣告测试 infohash `f273a297…` 与 18081；query 不宣告，从公网 DHT 取回 `112.5.60.4:18081` | S3 = **`pass`**（只发 S3 测试 key；不代表 `cr-dht` 已实现） |
| S3 跨进程 RSS | 两个并发真实进程逐秒采样；峰值 Working Set 12.38 + 12.66 = **25.04 MiB**，Private 7.96 MiB | 同上（低于 NFR-05 的 100 MB；是观测，不是承诺） |
| S5 真实拥塞链路 | 221 上跨 netns veth + 内核 `htb 16mbit + netem 20ms`，RTT 19.9/27.0/41.0 ms；单条 BBR iperf3 会话内比较区间 | S5 = **`fallback`**：默认 ratio=0.02 前台劣化 **0.00%（3/3）**；ratio=0.2 中位 20% 不达标；ratio=0.05 有 1 轮 19.99%（未解释） |
| S6 HighID 一半 | A（112.5.60.4，cone）持有 + 222（112.5.32.34，symmetric）请求；30 次/路径真实 `WAKEUP_ACK` | S6 = **`pass`**（`closed_with_exceptions`）：direct **3/30**、relay **30/30**；两半 `complete=true` |

证据文件：`tests/spikes/s3/mainline_probe/reports/`、`tests/spikes/s5/utp_netem/reports/`、
`tests/spikes/s6/reports/highid-run-30/` 与 `tests/spikes/s6/reports/s6-matrix-aggregate-20261117-highid.json`
（均按各自 `.gitignore` 留作本地证据，不入库）。判定**不改写**报告里的
`evidence_valid_for_pass=false` / `auto_pass=false`；`g2_claim` 当时为 `false`——
三项 Spike 只回答技术路线。（**2026-11-25T17:20 已声明 G2 达标**，见 [DOC-34](../06-plan/G2-EXIT-RECORD-2026-11-25.md)；
`cr-dht`、LRU 已落地，中继与打洞的现状见夹具 `g2_note_20261125`。）

### 2.12 W62 FR-11 握手拦截（2026-11-20 新增，PASS，opt-in）

`engine.guard_handshake` 默认 `false`；开启后引擎退到回环内部口，`cr-guard` 占对外
`bt_port`，按握手里的 infohash 走唯一合法入口 `sched::wake_seed` 本地唤醒。
脚本 `tests/e2e/w62/probe_guard.py`，报告 `tests/e2e/w62/reports/`。

| # | 判据 | 观测 |
| :--- | :--- | :--- |
| ① | 未经唤醒的引擎 `seed_active=0` | `/health` 采样 |
| ② | 裸 BT 握手能唤醒**对应**样本 | 两个不同 256 KiB 样本各握手一次，`guard.woken=1` |
| ③ | 取片内容一致 | 客户端落盘 md5 与样本逐字节一致 |
| ④ | 未知 infohash 不唤醒 | `guard.missed=1`，`seed_active` 仍 0 |

**踩到的坑**：`read_handshake` 读走 68 B 后必须用 `splice_prefaced` 把已读字节**补回**
数据面，否则引擎收到截断握手 → 唤醒成功但 0 字节（与 ADR-021 同类）。
**边界**：仅本机回环、仅 TCP；µTP 走内部口不外透。

### 2.13 W14 FR-14 空闲自动休眠（2026-11-20 新增，PASS，opt-in）

唯一休眠入口 `coldrevived::idle::sleep_hot_seeds`（与 `sched::wake_seed` 对称）。
`engine.idle_sleep_secs` / `scheduler.idle_sleep_minutes` **默认关闭、0=关闭、秒优先**；
`/health.idle` 暴露 `enabled/threshold_secs/idle_secs/sleeps/last_slept`。
脚本 `probe_idle.py` + `wait_sleep.py` + `make_report.py`，**12/12**。

| # | 判据 | 观测 |
| :--- | :--- | :--- |
| ① | 休眠前 COLD | `state-A.json` `state=COLD` |
| ② | 真实握手唤醒并取片 | 64 KiB md5 `a0099d2a…` 一致，`guard.woken=1` |
| ③ | 空闲阈值到点自动回 COLD | `seed_active 1→0`、`idle.sleeps=1`、`last_slept=[1]` |
| ④ | 状态序列可追溯 | `["COLD","WAKING","HOT","COLD"]` |
| ⑤ | 休眠后 KAD 仍可查到 | 4 个 `published_keys` 保留；`find` → `hit_node=A / count=1` |

**踩到的坑**：`seed_tasks` 的键是 **infohash**、影子索引按 **file_hash**，只按一种标识匹配
会得到「引擎已 pause、索引仍 HOT」；已加回归单测
`seed_tasks_keyed_by_infohash_still_updates_shadow_state`。
**边界**：只有空闲计时触发，**没有** CPU/内存/带宽阈值触发；仅回环；
`seed_active=0` 但影子索引与 KAD Key 保留——**「KAD 还查得到」不等于还在做种**。

### 2.14 W24/W24-pub FR-24 eD2k 关键词检索（2026-11-20 新增；公共轨 PASS；公网闭环 2026-11-24 已复现，仍非 G2 证据）

本地轨 `tests/e2e/w24/`：`/cli ed2k` 从真实文件算 `ed2k_hash` 输出标准链接，独立纯 Python
MD4 复算 **2/2**。公共轨 `tests/e2e/w24-pub/`（**12/12**）：生产 `coldrevive-ed2k search`
对真实 aMuleD 先 `BOOTSTRAP_REQ(0x01)/RES(0x09)` 再发 `SEARCH_KEY_REQ(0x33)`。

| # | 判据 | 观测（`192.168.1.221:4672`） |
| :--- | :--- | :--- |
| ① | bootstrap 真的回了 | `bootstrap_ms=273`，`self_id` 非零 |
| ② | `0x33` 命中且 Key 对得上 | `target_matches_key=true`、`rtt_ms=6` |
| ③ | `0x3B` 解析出可用条目 | `answer_count=1`、`file_id=28654c6a…` |
| ④ | 链接可直接交给旧客户端 | `ed2k://\|file\|coldrevive-ed2k-probe-…\|63\|28654c6a…\|/` |
| ⑤ | Key 与发布侧逐字节一致 | `ad50ee0f06284f630cdf3950a06da42e`（S2 与生产同值） |

**关键观测**：**aMule 不 bootstrap 就不理 `0x33`**——第一版直接发 `0x33` 得 0 结果，
补上 `0x01/0x09` 后同一请求立即有应答。KAD `ReadTag` 必须拒 `STR1..STR22` 与 `BLOB`，
否则条目整包解析失败（aMule `CFileDataIO::ReadTag` 不认这些类型）。
**当时的公网 BLOCKED（历史记录，已被 2026-11-24 v2.4.111 更正）**：A 主机直连 5 个
公网 KAD 节点全部超时、`answer_count=0`，记 `public-search.json`
（`public_kad_contacted=true`、`answer_count=0`）。根因后来定位为目标 aMule
firewalled + 空索引，并在非 firewalled 的真 eMule（209）上复现完整
`PUBLISH_RES → SEARCH_RES` 闭环，见审计 §18.3 与
`tests/e2e/w24-pub/reports/public-209-*-20261124.json`。**技术闭环不等于 G2 通过**，
门禁常量不变。

### 2.15 W25/W25-live FR-25 与真实 aMule 2.3.3 双向互通（2026-11-20 新增，LAN PASS，公网 BLOCKED）

组件级 `tests/e2e/w25/loopback_transfer.rs`：真 TCP 回环三边界（4 KiB / ==PARTSIZE /
多分块）hash+content 全一致。真实客户端 `tests/e2e/w25-live/`（**22/22**，判据脚本会
ssh 去读 aMule 落地目录的 md5，读不到记 BLOCKED 不记 pass）：

| 方向 | 样本 | 观测 |
| :--- | :--- | :--- |
| 下载（我们 ← aMule `221:4662`） | 262144 B | `peer_hello=true`、`blocks_received=25`、`hash_matches/content_matches/completed=true` |
| 上传（aMule ← 我们）单块 | 65536 B | `queue_granted=true`、`blocks_sent=1`、`bytes_sent=65536`，落地 md5 `ca9e1458…` 一致 |
| 上传（aMule ← 我们）多块 | 262144 B | `blocks_sent=3`、`bytes_sent=339968`，落地 md5 `b04f5194…` 一致 |

**判据必须这么写**：aMule 会对**已收区间重复发 `REQUESTPARTS`**，重复发送如实计入
`bytes_sent`（多块样本 339968 > 262144）。所以正确性只看**对端落地文件 md5**，
只有单块样本才要求字节数精确相等；把 `bytes_sent == size` 当判据会误判成失败。
**边界**：RFC1918 LAN（`210` ↔ `221`）；daemon 未接线、公网 server/peer 未测；
无 server 登录 / source exchange / credit / AICH；样本都 < `PARTSIZE(9,728,000)`，
跨分片与 `OP_HASHSETREQUEST` 校验未覆盖；`queue_rank_sent=""` 是队列立即授予，
`OP_QUEUERANKING` 分支未被真实客户端触发过。

### 2.16 W25-daemon FR-25 上传方向闭环（2026-11-24 新增，LAN PASS，公网未测）

`OP_SENDINGPART(0x46)` / 10 KiB 分片在 >`PARTSIZE` 文件上会让真 aMule 停在
97.6%。第二上传端反向 A/B 证明同一下载端能完整消费 stock 上传端，故实现
stock 同构的 `OP_COMPRESSEDPART(0x40)` / `PROT_EMULE(0xC5)`：
`hash(16)+start(u32 LE)+compressed_len(u32 LE)+zlib 流`，每请求块一帧；
std-only 的贪心 LZ77 + 固定 Huffman 压缩，压不小才回退 stored DEFLATE。
`--compressed-parts` 为 opt-in，默认仍 0x46。

判据只看**对端落地 md5**：`reverse-ab-20261124101956.json`（paced 0）与
`reverse-ab-20261124102018.json`（paced 200 kB/s）中 A 臂我们 daemon 与 B 臂
第二 stock amuled 都落地同一 md5；9,736,192 B 文件只走 408,507 B 压缩载荷。
原始抓包 `tests/e2e/w25-daemon/run/compressed-frames-20261124.hex` 与逐次归档在
`tests/ARCHIVE/TEST-RUNS-2026-11-24.md`。**公网未测，门禁常量不变。**

### 2.17 NFR-02 macOS 真机运行时复核（2026-11-26 新增，5 pass / 1 not_verified）

**需求原文**（[SRS §2](../01-product/SRS.md)）：NFR-02 是 CPU 类非功能需求，包含两个分句——
「空闲态平均 CPU ≤ 2%」与「造种任务仅以 Idle 优先级运行」。前半句已有独立采点（600.63 s
空闲窗口均值 0.03%）；本节只覆盖**后半句在 macOS 上的运行时行为**，不把整条 NFR-02 记为达标。

**粒度**：降级对象是引擎线程 `cr-engine-wrk`，不是整个进程。同进程的 `cr-guard` 握手、
`cr-data-plane` UDP 数据面、HTTP API 等唤醒链路线程必须保持默认优先级，否则会用 NFR-02
换掉 NFR-04 的唤醒时延。

**Darwin API 语义**：`setpriority(PRIO_DARWIN_THREAD=3, 0, PRIO_DARWIN_BG=0x1000)` 的
`0x1000` 是**设置侧标志位**；`getpriority(PRIO_DARWIN_THREAD, 0)` 返回的是**读回侧布尔值**，
`1` = 后台、`0` = 前台。两者编码不同，不能拿读回值直接和 `0x1000` 比较。依据为本机
`man 2 setpriority`、XNU `bsd/kern/kern_resource.c` 与独立 C 探针（set 0x1000→读回 1；
set 0→读回 0；set 0x1→读回 0）。

**执行**：`dist/coldrevive-macos-nfr02-runtime-v1.4/`，`bash run_all.sh`；环境为 Mac mini
（Macmini8,1 / Intel i5-9500）、macOS 26.5.2、Darwin 25.5.0 x86_64、rustc/cargo 1.100.0；
全部流量仅走 `127.0.0.1`。

| 检查 | 结果 | 观测 |
| :--- | :--- | :--- |
| `cr-engine` 单测 | pass | 13/13；含 Darwin 读回判定与钉值用例 |
| `coldrevived` 构建 | pass | 退出码 0，二进制存在 |
| `daemon idle_priority on` | pass | 3/3 快照 `requested=true, applied=3, failed=0` |
| `daemon idle_priority off` | pass | 负向对照 3/3 快照 `requested=false, applied=0` |
| 握手唤醒功能 | pass | 262144 B 落地，md5 与样本一致 |
| 唤醒线程未降级（逐线程） | **not_verified** | 本包没有进程内逐线程读取器，未取得 `guard` / `data-plane` 线程的读回值 |

**`not_verified` 的准确含义**：不是 fail（没有观察到降级），也不是 pass（没有取得逐线程证据）。
Darwin `getpriority(PRIO_DARWIN_THREAD, 0)` 只能读**调用线程**；本包没有给唤醒线程加进程内读取器。
握手功能通过只证明链路可用，不能替代优先级证据；进程级读数混合了已降级的引擎线程与应保持前台的
唤醒线程，也不能替代。按 DOC-34 §10 的口径，这一项必须如实保留为 `not_verified`。

**门禁影响**：run `20261126T104241Z` 汇总 **5 pass / 1 not_verified / 0 fail / 0 blocked**，
`gate_claim=null`；`g2_claim=true`、三个工具字段、`runtime_verified=false` 与
`counts_toward_nfr02=false` 均未改。**不得写「NFR-02 三平台达标」或「macOS 已验证」**；
是否把 macOS 计入 NFR-02 需所有者书面决定。证据
`tests/ARCHIVE/evidence/nfr02-macos-run2-20261126/`，详见 DOC-34 §14。

### 2.18 M3 工程余项第一批（2026-11-27，本地回环）

**范围**：只补工程能力与量具，不改任何门禁字段或公平性判据。证据
`tests/ARCHIVE/evidence/p1-loopback-20261127-v2.json`（6/6）。

| 工程项 | 本轮落地 | 边界 |
| :--- | :--- | :--- |
| W6.2 暴露面 | 非回环绑定无 `api.rpc_secret` 时启动即拒绝（退出码 2），先于任何 socket 绑定 | 回环行为不变；secret 不进响应 |
| W6.1/W6.4 Web UI | `GET /` + 同源 `/ui/style.css` + `/ui/app.js`；任务列表/addUri/pause/resume/remove | 只覆盖 aria2 兼容任务，不是第三方客户端矩阵 |
| W6.2 JSON-RPC | 新增 pause/pauseAll/resume/resumeAll/remove/forceRemove/removeDownloadResult；gid 跳过 `token:` 参数 | 其余 aria2 方法仍不支持；`shutdown` 未实现 |
| REST | `/api/v1/status` 与 `/api/v1/openapi` 是同实现别名 | 不是新状态源 |
| NFR-04 量具 | `metrics ... [timeout_ms]` 可选超时，缺省 1200 ms | SRS 公网阈值 8 s、局域网 3 s，两者作用域不同（此前记「未决」是误读，已在 M3 卡点清单更正）；无公网采样，不出 P95 结论 |

**仍未完成**：W6.6 托盘/浏览器捕获/UPnP 续租（本轮只交付无 GUI 看护内核）、
BT-over-punched-TCP 公网双端 daemon 实测、NFR-04 公网 P95、LEDBAT（需新 ADR，EX-1 仍 FAIL）、
FR-25 公网侧 R-02 复审。详见 `docs/06-plan/M3-REMAINING-BLOCKERS-2026-11-27.md`。
不得写成「M3 全部完成」。

### 2.19 eD2k 扩展能力本地验证与公网边界（2026-12-01 新增）

> 本节的 BLOCKED 是 **2026-12-01 时点**；真实 server / 真 eMule 的后续闭环见 §2.20。

v2.4.201～v2.4.202 按 209 上 eMule 0.60d 同版本源码 `irwir/eMule @ 033762b` 逐字节 pin 后补：

| 能力 | 本地验证 | 证据 / 边界 |
| :--- | :--- | :--- |
| 裸 `ed2k://` 下载 + KAD 源字典 | `cr-ed2k` 单测与生产栈回环：fileID 最终 `ed2k_hash` 校验、0x51/0x52 hashset 对已收字节逐块对账、0x44/0x34 编解码与 HighID tag | `ed2k-link-source-kad-unit-20261201.json`；真实 aMule 源发布/查询 BLOCKED（221 在 K-03 干净 72 h soak，不能起压测） |
| AICH | `0x9B/0x9C` SHA-1 树、恢复数据、master + 逐块校验；生产栈可回 0x9C | `ed2k-aich-sx-credit-server-unit-20261201.json`；真 eMule 0x60d 应答 BLOCKED（209 `D:\eMule\incoming` 为空） |
| SX2 v4 源交换 | `0x83/0x84`、29 B v4 记录、hybrid ID 字节序、低 ID 过滤、500 条上限 | 同上；真 peer 0x84 未取得 |
| 本地 credit | `GetScoreRatio` 三档取最小、TSV 账本、上传队列排序 | 同上；无 secure identification/RSA，不冒充 eMule 已验证积分 |
| LoginServer | 假 server 闭环核对 `0x01 → 0x40 → 0x16 → 0x33` 字节格式；公网目标必须 `--public` | `ed2k-server-login-real-blocked-20261201.json`：从 210 与 209 对 4 台公网 server 均超时/拒绝，未取得 0x40/0x33 |

**回归与判读**：`cargo test --workspace` **627 passed / 0 failed / 3 ignored**（`cr-ed2k` 70+4+8、
`coldrevive-ed2k` 5、`coldrevived` 103）。报告位于 `tests/e2e/w25-daemon/reports/`，
台账见 `tests/ARCHIVE/TEST-RUNS-2026-12-01.md`。本地闭环只证明线格式与实现自洽；
**不判 pass、不报成功率/可达率、不外推公网可用**，门禁字段与 R-02 状态不变。
证据文件：`tests/e2e/w25-daemon/reports/ed2k-{link-source-kad-unit,aich-sx-credit-server-unit,server-login-real-blocked,extended-features-real-blocked}-20261201.json`。

### 2.20 eD2k 真机报文闭环（2026-12-03 新增，观测非门禁判定）

> 只把 2026-12-01 的 BLOCKED 项按真实报文推进；**不把单台真机/单台 server 的观测写成
> 公网普遍可用、pass、成功率或可达率**。G4 三句、R-02 与六个门禁字段原值不变。

| 场景 | 真机观测 | 证据 / 边界 |
| :--- | :--- | :--- |
| 真实 public server 登录 + 搜索 | 从 209 对 `85.121.5.137:4232` 取得 `0x40` IDCHANGE（clientID 71042416、highID），发出 `0x16`，收到一帧 `0xD4` zlib 压缩 `0x33`，生产 CLI 解析 300 条结果；`read_frame` 解压 payload 而 opcode 仍在 6 B 头 | `ed2k-server-login-search-real-20261202.json`；结果里的 clientID/port 只是 server 声称的候选源，未验证下载可达 |
| 真 eMule 0.60d AICH（单 Part） | 2,340,027 B 文件，真 `0x9C` 应答 328 B，`answered=true`、`verified=true`、13 个 SHA-1 叶子逐块核对通过 | `ed2k-aich-real-emule-20261203.json`；真机报文闭环，不是 pass |
| 真 eMule 0.60d AICH（跨 `PARTSIZE`） | 120,000,000 B 文件首轮回 `0x9C` 但旧校验器报 `AICH leaf 1983 missing`；根因是递归索取整树叶子，而 eMule 只给「路径兄弟 + 目标 part 叶子」。改为 `ReCalculateHash` 三态语义后真机重跑 53 叶通过 | `ed2k-aich-multipart-real-emule-20261203.json`；回归测试 `aich_recovery_roundtrip_multipart_partial_tree` |
| 真 eMule 0.60d SX2 v4 | 在 eMule 已索引共享文件、我方 `coldrevive-ed2k download` 正持有该文件上传连接时，`sources` 探针以 `CT_EMULE_MISCOPTIONS2` bit 10 宣告 SX2 能力，真 eMule 回 `0x84` v4、1 条源候选 `192.168.1.210:4662` | `ed2k-sx2-real-emule-20261203.json`；候选是 eMule 声称，不是已验证可下载源 |
| 上传关系旁证 | 同一 120 MB 文件下载完成：`bytes_received=120000000`、`blocks_received=11719`、`hashset_verified=true`、`content_matches=true`，落地 SHA-256 `98181d8d…5aafa` 与源文件一致 | 证明 SX2 查询时 eMule 侧确有该文件的活动上传者；不外推其他 peer |
| 209 测试环境 | `addresses.dat` 补 serverlist URL，消除启动模态框；eMule 0.60d 在 TCP 31969 正常监听并索引共享文件 | 仅测试夹具；不作为公网可达性证据 |

**判读**：`cargo test --workspace` **629 passed / 0 failed / 3 ignored**（首次链接器
LNK1104 瞬时占用，重跑通过）；真机证据仍标 `evidence_valid_for_pass=false`。`--file-id`
是 SX2 只读诊断，不表示请求方持有该文件；credit 仍只影响本地队列，不做
secure identification / RSA、不冒充 eMule 已验证积分。真实 server 登录/搜索与真 eMule
AICH/SX2 已闭环，但**公网 eD2k 普遍可用、KAD 源发布/搜索的真机闭环与 R-02 仍无证据**。

证据文件：`tests/e2e/w25-daemon/reports/ed2k-{server-login-search-real-20261202,aich-real-emule-20261203,aich-multipart-real-emule-20261203,sx2-real-emule-20261203}.json`
及同名 `.stdout.json`。

## 3. 兼容性矩阵（必须全绿）

| 对端 | 场景 | 预期 |
| :--- | :--- | :--- |
| qBittorrent | 拿 magnet 连接被唤醒的 A | 正常下载，无需 ColdRevive |
| Transmission | 导入伴随 `.torrent` | 正常解析与下载 |
| BitComet | 标准 handshake + 长效种子共存 | 互不干扰 |
| eMule / aMule（P2） | ed2k 链接与 KAD 共存 | 不污染彼此命名空间 |
| AriaNg | 通过 `/jsonrpc` 管理任务 | 任务列表与速度正常 |
| 浏览器插件 | 推送下载链接到 ColdRevive | 任务创建成功 |
| 关闭 UI 窗口 | 后台下载/做种 | 不中断 |

客户端版本需在 `tests/fixtures/compat-matrix.toml` 中锁定。

**2026-11-16 W3.14 基线核验**：上表已逐行落到
[compat-matrix.toml](../../tests/fixtures/compat-matrix.toml)，
配套只读核验器 [compat_matrix.py](../../tests/e2e/g3/compat_matrix.py)
（`--self-test` 3/3 通过：脚本任何情况下都不会把 `g3_status` 写成 `pass`）。
本机实测清点：**8 行中 7 行 `blocked_no_client`**（qBittorrent / Transmission / BitComet /
eMule-aMule / AriaNg / 浏览器插件 / 关闭 UI），只有 Motrix Next（aria2 1.36.0）一行
有 S1 `cross_client_round` 的 128/128 片校验素材（`runnable_with_evidence`）。
这只是**可跑性与素材清点**，不是 G3 通过：矩阵仍要求全部行有真实互操作报告，
`G3.status` 保持 `not_run`，由实验执行人在客户端齐备后手工回填。

**2026-11-16 W3.15 第三方客户端实网互操作（附件证据，非 G3 结论）**：三台 LAN 主机
（221/222/209）的发行版原样客户端各完成一轮真实下载——我方 S1 seeder 在 A 生成标准单文件
`.torrent`，经 221 上 `local_tracker.py`（BEP23 compact，仅 RFC1918）做 peer 发现，
无 DHT/LSD/补丁：

| 行 | 客户端（远端实测版本） | 主机 | 结果 |
| :-- | :-- | :-- | :-- |
| Transmission | transmission-daemon 3.00 | 192.168.1.221 | 1 MiB 全量，SHA-1 匹配，seeder `uploaded_bytes=1048576` |
| qBittorrent | qBittorrent v4.5.1 (nox) | 192.168.1.222 | 1 MiB 全量，SHA-1 匹配，隔离干净（tracker 仅返回 seeder） |
| Motrix/aria2 | aria2-next | 192.168.1.209 | tracker `completed` + seeder `uploaded_bytes=1048576` |

证据：`tests/e2e/g3/reports/interop-bt-2026-11-16.json`（gitignored 本地取证），
Seeder 上传计数来自 `s1-cross-seed-17948240{73}/4418/4506.json`。
首轮 qBittorrent `peer_count_returned=4` 时 seeder `uploaded=0`，判为不干净并废弃重跑，
未混入结论。**仍有 5 行未覆盖**（BitComet / eMule-aMule GUI / AriaNg / 浏览器插件 / 关闭 UI），
G3 保持 `not_run`；证据只证明「我方标准 .torrent 可被零改造第三方客户端经标准 tracker 下载」。

**2026-11-16 W3.16 五行补充取证（附件证据，G3 仍未通过）**：在上轮三台 LAN 主机上继续驱动
未改造客户端，补齐 BitComet、aMule、AriaNg、浏览器插件、关闭 UI 五行。所有报告仍固定
`g3_verdict=not_run` / `evidence_valid_for_pass=false`；本轮只把「有没有真实素材」推进到
**8/8 行均有报告**，不把有报告等同于矩阵通过：

| 行 | 客户端 / 方式 | 本轮真实观测 | 证据 |
| :-- | :-- | :-- | :-- |
| BitComet | BitComet 2.23.1 Linux AppImage；Xvfb + WebUI `/panel/task_add_bt_result` 上传标准 `.torrent` | 1 MiB 全量，SHA-1 `f0f990bb…` 匹配，tracker `completed downloaded=1048576 left=0`，seeder `uploaded_bytes=1048576`；`Long-Term Seeds: 0 added, 0 received` | `bitcomet-20261116.json` |
| eMule / aMule | aMuleD 2.3.3，标准 eD2k TCP `4662`；ColdRevive `ed2k-mini download-from` | 256 KiB 全量，25 个 `OP_SENDINGPART`，独立重算 eD2k hash `19f7adef…` 与逐字节比较均通过（`diff_bytes=0`）；同一进程 `Kad: Connected (firewalled)` | `emule-amule-20261116.json` |
| AriaNg | AriaNg 1.3.15 + aria2-next 3.1.0 `/jsonrpc` | UI 显示 Connected；1 MiB 任务完成，tracker `completed`，seeder `uploaded_bytes=1048576`，SHA-1 匹配 | `ariang-20261116.json` |
| 浏览器插件 | MV3 取证插件（Edge headless）向 ColdRevive `/jsonrpc` 发 `aria2.addUri` | 任务由插件进程创建，`aria2.tellActive` 返回同一 GID 与完整 URI；未让示例链接真实下载 | `browser-extension-20261116.json` |
| 关闭 UI 窗口 | aria2-next 后台进程，无 AriaNg/WebUI 前端 | 任务由 `/jsonrpc` 创建后后台完成 1 MiB；中途采样 `524288 B @137458 B/s`，最终 SHA-1 匹配，seeder 与 tracker 双侧计数一致 | `ui-closed-20261116.json` |

> 报告文件说明：W3.16 的 `emule-amule-20261116.json` / `browser-extension-20261116.json` /
> `ui-closed-20261116.json` 三份已被 W3.17 的实测报告取代（`emule-coexist-*.json`、
> `browser-extension-<ts>.json`、`ui-closed-<ts>.json`）。报告目录是 gitignored 本地证据，
> 这些旧文件未入库、也未回填成新结论；历史结论以本表与 [CHANGELOG](../../CHANGELOG.md) 2.4.65 为准。

**边界（必须跟结论一起读）**：① BitComet 的 Long-Term Seed 模块虽启用，但本轮没有 LT seed 对端，`lt_seed_exercised=false`，只证明标准 handshake/tracker 路径可用，不宣称「长效种子共存传输」；
② aMule 的 KAD 在本轮保持 `Connected (firewalled)`，但未在同一轮同时发起 KAD 发布/搜索，
`namespace_crosstalk_tested=false`；命名空间隔离由 16B `Hash16` 类型与既有 S2 KAD 证据支持，
不把「结构上分离」写成「已完成同时双写压力测试」；③ 浏览器插件只验证任务创建，不验证内容下载；
④ 关闭 UI 行使用 aria2 后台进程，不是 BitComet/qBittorrent 的 UI 关闭行为。
核验器基线随之变为 **8 行有素材（5 `runnable_with_evidence` + 3 `evidence_collected`）、0 `blocked_no_client`**，
`g3_status` 仍为 `not_run`，`evidence_valid_for_pass=false`。完整报告在
`tests/e2e/g3/reports/`（gitignored 本地证据），由实验执行人在剩余边界补齐后手工判定。

**2026-11-16 W3.17 三条边界补做实（附件证据，G3 判据仍未回填）**：上一轮四条边界里三条可测的，
本轮用可复现 harness 做实；第四条（BitComet 长效种子）受环境限制，明确保留为未验证。

| 行 | 上一轮的弱在哪 | 本轮怎么补 | 结果 |
| :-- | :-- | :-- | :-- |
| eMule / aMule | KAD 只是「连着」，没有与 eD2k 传输同轮活动 | `emule_coexist.py`：同一轮里先起 KAD 轮（BOOTSTRAP/PUBLISH/SEARCH 真实帧），1 s 后并发真实 eD2k TCP 传输；重叠 30073 ms；期间用 EC 读 aMule 自述状态与上传速率 | 两条通道同轮共存：eD2k 262144 B / 25 块 / hash `19f7adef…` 全对；aMule `Kad: Connected (firewalled)` 传输前中后一致；传输窗口内 `Upload: 8.57 kB/s` |
| 关闭 UI 窗口 | 上一轮是「本来就没有 UI」，不是「UI 被关掉」 | `ui_closed.py`：headless Edge 打开真实 AriaNg（CDP 可查页面 URL），任务开跑并已有 376832 B 后**杀浏览器进程树**，验证 PID 消失 + 调试端口关闭 | 杀后字节继续涨到 1048576 并 complete，SHA-1 `f0f990bb…`，seeder `uploaded_bytes=1048576/1048576`、`external_peer_completed=true`，tracker `completed left=0` |
| 浏览器插件 | 推的是 `example.com` 占位链接，只能证明「登记」 | `browser_push.py`：MV3 模板按运行地址渲染（仓库里不再放占位链接），推一条真实 `.torrent`；`coldrevived` 的 `/jsonrpc` 真的取回并解析 | 任务 `gid=1a1e47831710000`，`coldrevive.torrentParsed=true`，info_hash `dbeabf89…` 与本脚本独立 bencode 复算一致，64 片 / 1048576 B |

**仍然是「未通过」的部分（不许折算成 pass）**：

- **BitComet 长效种子（LT Seed）**：`lt_seed_exercised=false`。该 build 的任务视图能读到
  `Long-Term Seeds: 0 added, 0 received in total`，即模块在跑、标准 handshake 不受影响；
  但要让它非零，必须有一个经 BitComet 自家分布式网络发现的第二个 LT 对端——那等于把测试
  infohash 宣告到公共 DHT。G3 harness 的纪律是 `public_network_contacted=false`，不做公网写入，
  因此本轮到此为止，该行的「长效种子共存传输」仍未验证。
- **aMule 的 KAD 索引面**：`kad_publish_acked=false`。aMule 自述 `Connected (firewalled)`，
  其 `Process2PublishKeyRequest` 对 firewalled 状态**静默丢弃** PUBLISH（源码级已知路径），
  本机实测也复现：BOOTSTRAP 900 ms 有回包（UDP 双向通）、PUBLISH 无回包、SEARCH 无回包。
  所以本轮只能说「两条通道共存且互不中断」，不能说「aMule 的 KAD 索引已验证入库/回查」。
- **插件仍不下载内容**：`coldrevived` 还没有 BT 下载引擎（W5.1 才用 rqbit 替换最小服务端），
  任务停在 `waiting`，报告里 `downloads_content=false`。
- **关闭 UI 行的 UI 是浏览器（AriaNg），不是 BitComet/qBittorrent 的桌面窗口**。

顺带修掉两个真缺陷：`/jsonrpc` 的 `aria2.tellStatus` 早先把 gid 取成 `params[1]`，
任务在队列里却回「任务不存在」（本轮被 harness 抓到，已修 + 端到端复验）；
`config/coldrevive.example.toml` 是 TOML，而 `Config::load` 走 `Json::load`，直接喂给守护进程
会报「非法 JSON 字符 '#'」——本轮 harness 改为按真实 schema 生成 JSON 配置。

**2026-11-16 W3.18 G3 结案（人工判定，带 6 条例外）**：所有者决定「先按现状结案，不再为补齐残余边界
追加环境改造；以后有机会再测」。结案记录落在
[g3-closeout.toml](../../tests/fixtures/g3-closeout.toml)，核验器只**转述**它
（`closeout.machine_inferred=false`），不据此改写自己的机器字段。因此 G3 现在有两个并行口径，
读数时必须分清：

| 口径 | 字段 | 值 | 含义 |
| :--- | :--- | :--- | :--- |
| 机器 | `g3_status` / `evidence_valid_for_pass` | `not_run` / `false` | 核验器没跑过互操作，无权主张通过；永久常量 |
| 人工 | `g3_status_declared` | `closed_with_exceptions` | 项目所有者 2026-11-16 结案：**带例外通过**，不是全绿 |

逐行判定（`accepted` = 场景已有真实观测支撑；`accepted_with_gap` = 主路径有观测、存在写明未验证处）：

| 行 | 判定 | 支撑 | 缺口 |
| :-- | :-- | :-- | :-- |
| qBittorrent | `accepted_with_gap` | 1 MiB 全量 + SHA-1 + 双侧计数 | 喂的是 `.torrent` 非 magnet；唤醒环节未参与 |
| Transmission | `accepted` | 种子文件导入 + 1 MiB 全量 + SHA-1 | — |
| BitComet | `accepted_with_gap` | 1 MiB 全量、tracker `completed`、seeder 计数 | LT Seed `0 added / 0 received` |
| eMule / aMule | `accepted_with_gap` | eD2k 262144 B / 25 块 / hash 全对；KAD 同轮并发 30 s | KAD 索引入库未验证；命名空间交叉污染未实测 |
| AriaNg | `accepted` | UI Connected + 1 MiB 完成 + 双侧计数 | — |
| 浏览器插件 | `accepted_with_gap` | 推真实 `.torrent`，ColdRevive 取回并解析出真 info_hash | 只到解析，不下载内容 |
| 关闭 UI 窗口 | `accepted_with_gap` | 杀浏览器进程树后继续到完成，SHA-1 + 双侧计数 | UI 是浏览器 AriaNg；数据面是 aria2 |
| Motrix/aria2（附加行） | `accepted` | 128/128 片校验 + 本轮 1 MiB | — |

**结案时明确不装作已解决的 6 条**（`[[exception]]`，`recheck_trigger` 写明何时可重测）：

1. `g3.wake_path_not_exercised` —— 全矩阵共同缺口：每行接收端都是「一直醒着的 A」，唤醒→连接这一环
   没参与。唤醒链路已在 G1 T0/T1 单独取证，不在此重复。
2. `g3.bitcomet_lt_seed` —— LT 计数非零需要把测试 infohash 宣告到 BitComet 公共 DHT，
   harness 纪律为 `public_network_contacted=false`，**需所有者放行**才做。
3. `g3.amule_kad_index` —— aMule 在 `firewalled` 下静默丢弃 PUBLISH，**需所有者开公网入向**：
   UDP 4672（KAD）+ TCP 4662（eD2k）；221 在 VMware 内，公网映射要落宿主再转 221，两跳都得通。
4. `g3.browser_extension_no_download` —— 依赖 W5.1 引擎接入。
5. `g3.ui_closed_ui_is_browser` —— 依赖 W5.1 + ColdRevive 自带 UI（W6.1/W6.4）。
6. `g3.namespace_pollution` —— 16B `Hash16` 与 20B infohash 的类型分离是既有 S2 结论，
   不是同轮污染实验；等 aMule 脱离 firewalled、KAD 索引可写后重测。

> 结案不含任何可达率、成功率数字，也不构成 SLA —— 与 [ADR-012](../02-architecture/adr/ADR-012-r04-best-effort.md)
> 的「best-effort、只提供一种可能性」口径一致。要重开 G3，把 `decision` 改成 `reopened`
> 并补齐对应 `recheck_trigger` 即可，矩阵与 harness 都可直接复用。

## 4. 性能压测场景与基线

| 场景 | 负载 | 通过标准 |
| :--- | :--- | :--- |
| 海量索引 | 10,000 文件（模拟元数据） | 空闲 RSS ≤ 100 MB，启动索引加载 < 10 s |
| 唤醒时延 | 并发 50 次唤醒 | P95 < 3 s（局域网），无失败 |
| 后台 QoS | 前台满速下载 + 50 个后台做种 | 前台劣化 ≤ 5%，上行 ≤ 阈值 |
| 造种 | 4 GB 文件 × 10 | 不阻塞 UI，CPU 优先级符合配置 |
| Soak | 72 h 连续运行 + 周期性唤醒/休眠 | 无内存增长趋势、无句柄泄漏 |
| 洪泛 | 1,000 req/s 伪造唤醒 | 服务存活，合法请求成功率 ≥ 95% |

## 5. 故障注入清单

需求来源：[FLOWS §8 异常与降级路径](../03-design/FLOWS.md)。

| 注入 | 期望 |
| :--- | :--- |
| 唤醒后节点离线 | 1.5 s 超时后切换候选，不阻塞 UI |
| 索引命中但文件被删 | 返回 `REJECT_FILE_GONE` 且撤销 KAD 发布 |
| 活跃池打满 | `REJECT_BUSY` 或 LRU 淘汰，无崩溃 |
| 内存/带宽越限 | 降级链逐层生效，RSS 不越硬限 |
| Symmetric NAT / CGNAT | LowID 中继回退，给出用户提示 |
| KAD 返回空 | 按 Mainline DHT → Tracker → 本地索引降级 |
| 伪造种子 / 分片投毒 | 校验失败丢弃 + 拉黑 + 信誉扣分 |
| 索引污染 / 重放攻击 | 限流与 nonce 去重生效，合法请求不受影响 |
| 造种队列积压 | 降并发、延迟发布，不阻塞前台 |

## 6. 各阶段质量门禁

| 门禁 | 位置 | 条件 |
| :--- | :--- | :--- |
| **G0** | M0 结束 | S1–S8 全部有结论，关键技术路线冻结（[TECH-STACK](../02-architecture/TECH-STACK.md)） |
| **G1** | M1 结束 | T0/T1 全链路闭环成功，受控环境复活成功率 100% |
| **G2** | M2 结束 | NFR-01/02/03 达标；S6 按 eMule 式可达语义结案（[ADR-016](../02-architecture/adr/ADR-016-s6-emule-like-reach.md)：真实设备 + 两台物理主机 + 每路径 30 次真实 `WAKEUP_ACK` + HighID/LowID 两半各有证据）。**NAT 类别覆盖是描述性清单，不是 pass 前提**；声明须带已知限制，不得写「矩阵通过」（与 [ROADMAP](../06-plan/ROADMAP.md) §3 对齐；本条 2026-11-25 修正，原文「NAT 矩阵通过率达标」与 ADR-016 冲突） |
| **G3** | M3 结束 | 兼容性矩阵全绿，NFR-04 达标 |
| **G4** | M4 结束 | 安全测试全通过，公测 KPI 达标，法务评审通过 |

> **G4 第一句的可判定版本**：判据在
> [DOC-41 安全验收判据](SECURITY-ACCEPTANCE-2026-11-30.md) 与
> [`tests/fixtures/security-acceptance.toml`](../../tests/fixtures/security-acceptance.toml)
> （v2，sha256 `a1ad7c18…`），按 §5 的五个攻击面展开成 S-1～S-8。
> **已按该 sha 采样 3 轮，并于同日 221/222 双机补采 S-6 剩余两层各 3 轮，结果见
> [DOC-42](SECURITY-ACCEPTANCE-RESULTS-2026-11-30.md)**：S-1～S-8 全部成立，
> S-6 五层各 3 轮证据齐（首轮三层见 `g4-security-20261130T081919Z`，
> 补采两层见 `g4-s6-lan-20261130T110243Z`）。**G4 第一句测试证据已齐，但 G4 三句整体
> 仍不可宣布通过**：公测 KPI 口径已签（DOC-43 v1.0）但采样未完成；
> 法务分句按所有者 2026-11-30 22:01 决定以其书面陈述结案（非第三方意见，见
> [LEGAL-REVIEW §5.1](../07-operations/LEGAL-REVIEW.md)）。本文 §5 的期望值仍是需求描述，
> 判定以 DOC-41 的观测项与重复次数为准。

## 7. 交付物

- 每次门禁输出：测试报告、指标快照（RSS/CPU/上行/唤醒时延 P95）、兼容性矩阵结果、未通过项与豁免说明。
- 性能与 Soak 用例必须输出原始采样数据，作为门禁证据归档。

## 8. v2.4.117 新增证据（G2 第二轮）

- **公平性（预注册 FAIL）**：判据 `tests/fixtures/g2-fairness-thresholds.toml`
  （sha256 `0671a173…`）先于样本写入并提交。命令：
  `bash tests/e2e/w61/run_g2_fairness.sh`（221，2 形状 × 4 arms × 10 轮）→
  `python3 tests/e2e/w61/analyze_g2_fairness.py --dir <OUT> --fixture <TOML>`。
  结果：L1 三个非 cap arms 与 L2 cc_off 各 10/10 达标；L2 cc_on/cc_paced 各 9/10；
  cap arms 多轮失败。按 `all_rounds_must_pass` 判 **FAIL**，阈值未改。原始报告
  `tests/e2e/w61/reports/g2-fairness-20261124T073344Z/`，汇总 `summary.json`。
- **FR-25 daemon 公网 A/B（PASS）**：`python3 tests/e2e/w25-daemon/public_daemon_ab.py`。
  221 daemon→222 daemon 跨分片 9,736,192 B、221 真 aMule→222 daemon 262,144 B
  均落地 md5 一致；报告 `tests/e2e/w25-daemon/reports/public-daemon-ab-20261124162437.json`。
  `ed2k-download --out` 单测 `daemon_serve_download_roundtrip_records_real_result` 覆盖落盘。
- **公网 TCP 打洞前置（BLOCKED）**：`tests/ARCHIVE/evidence/public-tcp-dnat-recheck-20261124.json`；
  19910/19920 不可达且无本地 DNAT，待所有者建 CPE 映射后重测。
- **全量回归**：`CARGO_INCREMENTAL=0 cargo test --workspace --offline`
  **519 passed / 0 failed / 3 ignored**（`tests/ARCHIVE/evidence/workspace-test-20261124-final2.log`）。
  门禁常量不变；脚本禁止自动 pass。

## 9. v2.4.118 新增证据（公平性根因与 DNAT 前置）

- **cap arm 根因修复**：每会话预算耗尽改有界整形（每会话 64 帧 / 总 256 帧），
  队列满才带 `BandwidthLimited` 原因拒绝；可靠层把该 STATUS 当背压，快重传但不
  减 cwnd、不指数退避 RTO。单测：`cargo test --offline -p cr-nat per_session -- --nocapture`
  与 `cargo test --offline -p cr-nat relay_backpressure -- --nocapture`。
- **同阈值重跑（整体仍 FAIL）**：fixture sha256 `0671a173…` 未改。
  `bash tests/e2e/w61/run_g2_fairness.sh` 在 221 完整跑 80 轮，
  `python3 tests/e2e/w61/analyze_g2_fairness.py --dir tests/e2e/w61/reports/g2-fairness-20261124T085447Z --fixture tests/fixtures/g2-fairness-thresholds.toml`。
  结果：所有 L1 arms 与 L2 cc_off / cc_on_per_session_cap 均 10/10；
  L2 cc_on、cc_paced 各 9/10（0.430/0.570、0.433/0.567），按 `all_rounds_must_pass`
  判 **FAIL**，禁止改阈值或继续抽样至通过。门禁常量不变。
- **TCP DNAT 前置（BLOCKED）**：`tests/ARCHIVE/evidence/tcp-dnat-reachability-20261124.json`。
  221 本地监听 READY 但公网 `112.5.60.4:19910` 连入超时；两侧上游网关无管理 SSH，
  必须由所有者建 endpoint-independent DNAT（步骤见审计 §20.3）后再跑
  `python3 tests/e2e/w56/public_tcp_punch_probe.py --report-out <路径>`。
- **全量回归**：`CARGO_INCREMENTAL=0 cargo test --workspace --offline`
  **521 passed / 0 failed / 3 ignored**。所有成功/失败/BLOCKED 均归档
  `tests/ARCHIVE/TEST-RUNS-2026-11-24.md`。

## 10. v2.4.119 新增证据（TCP DNAT 建立后验收）

- **DNAT 双向环回（PASS）**：所有者建立两条 TCP DNAT 后，新增
  `python3 tests/e2e/w56/public_tcp_dnat_roundtrip.py`，221↔222 两方向各
  监听/连接一次并交换 PING/PONG。报告
  `tests/e2e/w56/reports/public-tcp-dnat-roundtrip-20261124T102845Z.json`：
  两方向 `ok=true`，`PAYLOAD PONG` 与 `DATA PING` 同时成立。**这不是
  simultaneous-open 证据**，只证明 DNAT 路径承载真实 TCP 双向字节。
- **工作机 hairpin 排除**：工作机出口与 221 公网地址同为 `112.5.60.4`，
  本机直连该地址超时；从 222 独立出口连 `112.5.60.4:19910` 与从 221 连
  `112.5.32.34:19920` 都成功。证据 `tcp-dnat-hairpin-crosshost-20261124.json`。
- **simultaneous-open 仍 BLOCKED**：`python3 tests/e2e/w56/public_tcp_punch_probe.py`
  两侧 `Connection refused`。抓包 `tcp-punch-source-port-rewrite-20261124.txt`
  证明 221 绑定源端口 `19910` 经上游 NAT 变成 `18011`，对端返回的 SYN
  无法匹配本地 4 元组。要满足原判据需上游保持源端口或由所有者书面改判据；
  本轮不改判据、不外推。门禁常量不变。

## 11. v2.4.120 新增证据（动态 TCP 映射端口发现 → simultaneous-open 组件级 PASS）

- **EIM 前置证明（PASS）**：221 从 `192.168.1.221:19910` 分别连两个独立公网 IP
  （`82.157.68.159` / `119.29.150.254`），两边 tcpdump 都看到映射源端点
  `112.5.60.4:20811`。同一本地端口对不同目的映射一致 → endpoint-independent mapping。
  证据 `tests/ARCHIVE/evidence/tcp-eim-two-observers-tcpdump-20261124.json`。
- **端口发现工具**：新增 `coldrevive-nat --serve-observer <ip:port>`（回写
  `CR-MAPPED <ip>:<port>`）与 `--discover-tcp-port <本地 ip:port> <observer...>`。
  单 observer 返回 `discovered_port` 但 `eim=null`（不冒充 EIM 已证），>=2 个一致才
  判 `eim=true`；>=2 个不一致则 `eim=false` 且**不返回端口**。判定口径、CLI 参数与
  适用性判断见 [DOC-30](../07-operations/TCP-DISCOVERY-RUNBOOK.md)。
  `cr-nat` 定点单测 9 条（回写 / 四态判定 / 异常行 / 端口解析 / JSON 门禁常量）：
  `CARGO_INCREMENTAL=0 cargo test --offline -p cr-nat tcp_discovery -- --nocapture`；
  CLI 回环冒烟 `tests/e2e/w56/tcp_discovery_selftest.py` 6/6 PASS，不依赖全量串行，
  也不冒充 NAT EIM 证据。
- **发现端口作信令的 TCP 打洞（PASS，组件级）**：用 82 上的临时 REDIRECT
  （来自 221 的 `7100`→本地 `19110`，跑完撤销）让 221 发现 `112.5.60.4:<P>`，
  把 P 交给 222 取代固定 19910。`python3 tests/e2e/w56/public_tcp_punch_discovered.py`
  首次与随后连续 3 轮均判 PASS：两侧 `ok=true`、`bytes_roundtrip=true`；
  tcpdump 抓到真实同时打开 SYN 交叉，222 侧入向 SYN 源端口恰为发现端口。
  证据 `tests/ARCHIVE/evidence/tcp-punch-discovered-3rounds-verify-20261124.json`。
  这是组件级证据，不等于 S6/G2 达标；门禁常量不变。
- **全量回归**：`CARGO_INCREMENTAL=0 cargo test --workspace --offline -- --test-threads=1`
  **525 passed / 0 failed / 3 ignored**。默认并行下 2 次既存计时型 flaky 失败
  （`per_session_cap` / `amule_block_accounting`）已归档，隔离与串行均通过。

## 12. v2.4.158～v2.4.160 新增证据（NFR-04 公网 P95 关闭；W6.7 punched-TCP 关闭）

- **NFR-04 公网 P95（PASS，真实双网）**：`python3 tests/e2e/nfr04-public/run.py`。
  221（家庭出口 `112.5.60.4`）与 119（腾讯云 1:1 EIP `119.29.150.254`）各跑真实
  `coldrevived`，仅 relay 唤醒候选，`metrics wake-latency 30 12000`。A→C P95 **281 ms**、
  C→A **230 ms**，各 30/30、0 超时；强制 relay 锚点 RTT 241/187 ms；两端 `/proc/<pid>/exe`
  哈希均为 `8556cd8b…`。归档 `tests/ARCHIVE/evidence/nfr04-public-20261127/`。
  两份 0 ms 作废报告（`report-zero-rtt-invalid.json` / `report-stale-binary-invalid.json`）
  同目录留存：前者是 relay 分支硬编码 RTT，后者是旧 workdir 二进制未替换
  （`cp` 报 `Text file busy`）。修复后脚本先停旧进程、换二进制、校验安装与运行哈希，
  全零样本判 `INVALID`，不得当 PASS。
- **W6.7 daemon 级 punched-TCP BT（已关闭：1 MiB 落地、md5 一致）**：
  `python3 tests/e2e/w67-punched-bt/run.py`。环境：H = `119.29.150.254`（轻量应用服务器
  `lhins-cyayca13`，规则在「实例 → 防火墙」而非 VPC 安全组，所以 CVM 实例列表是空的），
  `TCP:19720` 已由 owner 放通；M = `192.168.1.221`（家宽，出口 `112.5.60.4`）。
  全程无 `REDIRECT`：holder 直接绑 `0.0.0.0:19720`，member 拨 `119.29.150.254:19720`，
  观测点即打洞目标端点，两次采样必须一致。
  **本轮（v2.4.160）关闭的是「登记可重入」**：`cr_bridge` 从 `HashMap<addr, Upstream>`
  改成 `HashMap<addr, Slot>`，`take()` 只取走连接、把键留成占位，于是同一目标能重新填装；
  已就绪但未被消费的连接仍拒绝覆盖；新增 `SlotState`（`Armed`/`InUse`/`Awaiting`/`Unknown`）
  与 `end_session()`，把「正在用」和「待补装」分开；`take_for_connect()` 对登记过的目标在
  6 s 补装窗口里等新 socket，而不是立刻去拨一个已失效的公网映射。
  配套修的两处：`tcp_punch` 的固定退避加 0–90 ms 抖动（两侧同实现固定退避会锁死相位，
  实测 8 s / 16 轮每轮都 `Connection refused`）；`punch-route` 打洞窗口可配（默认 4 s）。
  实测：首次打洞 1 次尝试成功；传输中途停滞触发 1 次「重发现映射 + 同时重打洞」，
  `socks5_rearmed=1` 后继续传输；最终 **1 048 576 / 1 048 576 B 落地，
  `md5 6209e962f3b26a13c9ec1ae70fd78e10` 与源一致**；member 侧打洞端口线上 payload
  1 327 246 B / 1007 帧；两端 `tunnels=0`（不是中继），`holder punched_alive=1`，
  member `served_registered=1`。单测：`cr-bridge` **15/15**、`coldrevived punched` **6/6**。
  证据 `tests/ARCHIVE/evidence/w67-punched-tcp-20261127-r3/`。
  口径：**该类环境下有一条可用路径**，按 ADR-012 不报成功率/可达率；重填装必须成对触发
  且先重发现映射；一条打洞 socket 仍只服务一次 CONNECT（TCP 物理约束）。
  记录在案的量具事故：本轮之前两份 PASS 作废——下载目录未清空，librqbit 直接校验通过了
  上一轮留下的文件（member 线上 payload 仅 209 B / 268 B，`downloadSpeed` 13.9 MB/s）。
  现在脚本每轮清空并断言下载目录为空，非空直接抛错。
- **门禁边界不变**：本节证据（NFR-04、W6.7、全量回归）都不写 G2/S6/NFR-02 结论，不报成功率/可达率；
  `g2_claim=true` 为全局既有值，工具字段仍 `s6_status=not_run` /
  `evidence_valid_for_pass=false` / `auto_pass=false`。

## 13. v2.4.161～v2.4.162 新增证据（LEDBAT 判据 v2 采样；公共 DHT 闸门；Web UI 改推送）

> 所有者 2026-11-28 09:18 拍板：决定 1 = A、决定 2 = B、决定 3 = B、决定 4 不动
> （[DOC-35 决定单](../06-plan/OWNER-DECISIONS-2026-11-28.md)，已签）。本节只记证据与边界。

- **公平性判据 v2 采样（`criterion_met=true`，单机 netns）**：
  `tests/e2e/w61/run_g2_fairness.sh` 在 192.168.1.221（Ubuntu 24.04，`6.2.0-39-generic`）
  真内核 veth + HTB + netem 上跑 5 arm × 2 shape × 10 轮 = **100 轮，0 轮失败**。
  判定面 L2（8 Mbit/s / 50 ms / jitter 5 ms），阈值与 v1 逐字一致（`[0.45, 0.55]`、
  Jain ≥ 0.95、每轮都要过）：

  | arm | 结果 | 份额范围 | Jain 最低 |
  | :--- | :--- | :--- | :--- |
  | `ledbat`（判定） | **10/10** | 0.496–0.504 | 0.9999 |
  | `ledbat_paced`（判定） | **10/10** | 0.490–0.510 | 0.9996 |
  | `ledbat_on_per_session_cap`（判定） | **10/10** | 0.499–0.501 | 1.0000 |
  | `cc_off`（对照，判定） | 10/10 | 0.499–0.501 | 1.0000 |
  | `cc_on`（AIMD，**参考不判定**） | 8/10 | 0.429–0.571 | 0.9801 |

  证据 `tests/ARCHIVE/evidence/g2-fairness-v2-20261128/`：`summary.json`（205 662 B，
  sha256 `7a4d58e5…`）、`raw-rounds.tar.gz`（809 个逐轮原始文件，sha256 `c9e15f6e…`）、
  `provenance.txt`（harness 原样输出）、`PROVENANCE-NOTE.md`、`MANIFEST.json`。
  **边界**：单机 netns 结果，不是公网/跨主机；AIMD 参考臂的 8/10 不参与判定；
  **EX-1 的 v1 FAIL 78/80 未改写**；按 EX-1 C5，**不得**写「公平性达标/通过」。
  **欠账**：`git_commit` 为事后 blob 比对推导（`a98ddc1`；harness 在无 `.git` 的 tar 快照里
  只能写 `unknown`），下一轮采样须改为干净 clone 或源码树哈希——见 PROVENANCE-NOTE。
- **LEDBAT 机制单测**：`cargo test -p cr-nat` **24/24**（新增 6 例：窗口随时延增长到
  `cwnd_max` 后停住、丢包不降窗而 AIMD 仍减半、排队超 `target` 回退、连续 RTO 才塌陷复位、
  默认仍是 AIMD、`mode` 解析）。这些只证明「机制按书面语义动作」，**不产出公平性结论**。
- **公共 DHT 宣告闸门**：`cr-dht` `public_gate` **6/6**（缺省关闭、分钟窗口、跨日配额、
  运行时开关且未授权时 `revive` 必须失败、审计环形有界、公共地址分类器）。
  `coldrevived` `dht_daemon` 7/7（v2.4.163 起）、`p1_config` 5/5（缺省 `announce_public=false`，
  `public_max_per_min=0` 回落缺省而非无限放行）。
  **测试不碰公网**：没有任何用例向公共地址发 `announce_peer`——那是不可撤回的副作用。
- **Web UI 改推送（ADR-008）**：`cr-api` `webui` **5/5**（v2.4.163 起），其中两例是护栏：
  出现 `setInterval` 即失败（禁止回退到轮询）、断线必须有可见文案与退避重连
  （`onclose` + `setTimeout(connect`）。`coldrevived` 的 UI/OpenAPI 不遮蔽既有端点的用例仍通过。
- **全量串行回归**：v2.4.162 **584 passed / 0 failed / 3 ignored**
  （`tests/ARCHIVE/evidence/regression-full-20261128-v162.log`，比 v160 多 14 条）；
  v2.4.163 **587 passed / 0 failed / 3 ignored**
  （`tests/ARCHIVE/evidence/regression-full-20261128-v163.log`，比 v162 多 3 条）。
- **门禁边界**：`g2_claim=true`（人为字段，未改）、`s6_status=not_run`、
  `evidence_valid_for_pass=false`、`auto_pass=false`、`runtime_verified=false`、
  `counts_toward_nfr02=false` 全部不变；本节不写 G2/S6/NFR-02 结论，不报成功率/可达率。

### 13. v2.4.163 决定闭环补测

- **闸门审计补齐**（DOC-35 决定 3 的明文要求）：`cr-dht::public_gate` **7/7**，新增一例断言
  `kill` / `revive` / `revive_denied` 都进审计环，且开关动作带 `action`、用
  `info_hash=0000…0000`，**不会被误读成一次 announce 拒绝**。
  `coldrevived` `dht_daemon` **7/7**，新增一例断言 CLI 关闸后 `/health.dht.public_announce.audit`
  立刻出现 `kill`（不必等下一轮宣告）。CLI 与宣告轮次都调用 `DhtStatus::sync_gate()`，
  计数与审计来自同一份闸门快照。
- **公平性 provenance harness 修正**：`tests/e2e/w61/run_g2_fairness.sh` 在采样**当场**写
  `source_tree_sha256`（对 `src/`、`Cargo.toml/lock`、量具目录逐文件 sha256 后再取摘要）；
  tar 快照无 `.git` 时 `git_commit=unknown` 仍是事实，不再事后推导回填。
  `analyze_g2_fairness.py` 把这个字段与提示原样带进 `summary.json`。
  **本条修的是下一轮**，v2.4.162 的证据与 `PROVENANCE-NOTE.md` 不改、不追认。
- **文档闭环**：DOC-35 回填每项「本轮完成点 / 下一到期点 / 禁止措辞」；
  `CONFIG.md` 补 `nat.udp_cc_mode` 与 `dht.announce_public/public_max_per_min/public_daily_cap`。
- **未变**：EX-1 v1 FAIL 78/80、判据 v2 的 `criterion_met=true` 与边界措辞、所有门禁字段。

## 相关文档

- [DOC-02 SRS 验收指标](../01-product/SRS.md)
- [DOC-07 FLOWS 异常降级表](../03-design/FLOWS.md)
- [DOC-13 RISK 风险登记册](RISK.md)
- [DOC-14 ROADMAP 里程碑与门禁](../06-plan/ROADMAP.md)
