---
doc_id: DOC-49
title: eMule 0.60d → ColdRevive eD2k 缺口清单（2026-12-03）
category: 计划
version: 2.7
status: 持续维护
owner: 架构组 / 内核组
updated: 2026-12-04
---

# eMule 0.60d → ColdRevive eD2k 缺口清单（2026-12-03）

> 用途：后续开发逐项核对，防止“声称实现”与源码行为不一致。  
> 基线：`irwir/eMule@033762b`（tag v0.60d，209 上运行的 eMule 0.60d community）。  
> 本地源码：`D:/Source/eMule0.60d-Sources/srchybrid/`。`Version.h` = 0.60.3 build 1；`ClientCredits.cpp`、`SHAHashSet.cpp` 的 git blob 哈希与固定 commit 一致；本地树无 `.git`，Opcodes.h 因 API 限流未做 blob 比对，但版本/操作码常量与项目 pin 表一致。  
> 1:1 复刻定义：wire 字节格式、操作码、tag/版本位、状态机迁移、边界条件、错误分支与 eMule 源码一致；不是“功能名字相同”。

## 0. 口径

- 本清单只登记 eMule 已实现、ColdRevive 尚未实现或仅部分实现的能力。
- 已真机闭环能力（裸 `ed2k://`、`0x40`/hashset、LoginServer `0x01/0x40/0x16/0x33` 与 `0xD4`、AICH `0x9B/0x9C`、SX2 v4 `0x83/0x84`、本地 credit 计分、KAD UDP 混淆）不重复列为缺口，但作为新功能的集成基线。
- 所有者 2026-12-03 18:19 指示“按 P0-P2 逐项实现功能，并与 emule 源码进行比对，确保 1:1 复刻”；据此解除 ADR-011 L2 对 secure identification/RSA、eD2k TCP 混淆、>4 GiB I64、server 文件源发现的排除。决策记录见 `OWNER-DECISIONS-2026-12-03.md`。
- 门禁红线、G4 三句、R-02、法务结案口径、六字段工具字段均不因本清单改变。
- 所有新功能必须新判据 + 新 sha；不得用调阈值解释旧数据。不得报成功率/可达率；不得写“公网 eD2k 普遍可用”。

## 0.1 实现状态（2026-12-03，逐项源码 pin 模块）

> 下表状态优先于后文各表的旧“现状”列。所有模块均位于 `src/crates/cr-ed2k/src/`，已在 `lib.rs` 导出并通过 `cargo test -p cr-ed2k`（lib 299 + 集成 12 = 311 passed / 0 failed）。  
> **状态定义**：`源码 pin 模块完成` = 字节格式/状态机/边界错误分支按 eMule 0.60d 源码实现并有单元测试；不等于 socket 集成完成，也不等于真机闭环或公网可用。
>
> `CLI 接线 + 真机观测` = 已接生产 CLI 并在真实 server / 真 eMule 上收到对应 opcode 的真实应答且解析成功；**仍不等于功能判 pass、可达性或公网普遍可用**。
>
> `CLI 诊断接线` = 剩余 17 个模块经 §0.1.2 的统一 `compat` 入口调用公开 API 做编解码/状态机/本地 IO/显式目标网络观测；**仍不等于替换运行时状态机或真机闭环**。

### 0.1.1 已真机观测的五项（2026-12-03）

| ID | CLI | 真机观测 | 证据 |
|---|---|---|---|
| P0-01 | `coldrevive-ed2k get-sources --host 85.121.5.137:4232 --file-id <32HEX> --size N --public [--obfu]` | 真实 server 0x40 登录；0x19→0x42、0x23→0x44；0x44 的 `crypt_options=0x81` 与 userhash 按源码位解析；候选 IP:port 与 server-search 交叉一致 | `tests/e2e/w25-daemon/reports/ed2k-get-sources-real-server-20261203.json` |
| P1-01 | `coldrevive-ed2k shared-browse --host 192.168.1.209:31969 [--dirs \| --dir <伪目录>]`；反向：`serve --shared-browse everybody\|nobody` + `compat shared-browse-live serve-probe` | 正向：真 eMule 0.60d 0x4C 握手；0x4A→0x4B（2 条真实文件）、0x5D→0x5F（2 个目录）、0x5E→0x60（真实 client_id/port）、0x61 denied；fileID 与既有 AICH/SX2 证据一致。反向：生产 serve 两臂线格式与 209 三臂一致（everybody 1 条/2 目录/1 条；nobody count=0/0x61/0x61） | `tests/e2e/w25-daemon/reports/ed2k-shared-browse-real-emule-20261203.json`；`p1-01-browse-serve-probe-{everybody,nobody}-20261204.json` |
| P0-09 | `coldrevive-ed2k udp-server stat\|search --host 85.121.5.137:4232 --udp-port 4244 --term mp4 --public` | 真实 UDP 0x96 challenge 匹配的 0x97（flags `0x0010473b`，obf 端口 4246/4232）；按 flags 自动选 v3/0x90，0x99 十帧解析十条结果 | `tests/e2e/w25-daemon/reports/ed2k-udp-server-real-20261203.json` |
| P0-06 | `coldrevive-ed2k offer-files --host 85.121.5.137:4232 --file <路径> --port 4662 --known-met <路径> --public` | 真实本地文件扫描/hash、known.met `0x0e` 往返；登录真实 server 发 0x15（按压缩位用 `0xFBFBFBFB/0xFBFB`）；一次发布被独立连接 0x42 见到并持续，另一次干净 A/B 未复现登记 | `tests/e2e/w25-daemon/reports/ed2k-offer-files-real-20261203.json` |
| P0-05 | `coldrevive-ed2k obfuscated-handshake --host 192.168.1.209:31969` | 明文 0x4C 取真 userhash；非 DH basic obfuscation 的 marker+randomKeyPart+RC4 hello 被真 eMule 接受，sync 应答完成状态机，加密 0x01 得到加密应答；2026-12-04 random key part/marker 改用 OS CSPRNG 后重采仍接受 | `tests/e2e/w25-daemon/reports/ed2k-obfuscation-real-emule-20261203.json`、`ed2k-obfuscation-real-emule-osrng-20261204-20261204T081922Z.json` |

> 209 的 `SeeShare` 为验证非空解码临时从 2（vsfaNobody）改为 0（vsfaEverybody），测试后已按备份原字节恢复并复测为空；两份配置 sha256 与恢复核验记在上表证据中。
> P0-09 的 UDP 端点 4244 = TCP 4232 + 12（`ServerList.cpp:305` 规则）；P0-06 的公告注册观测正反不一致，如实保留；P0-05 的 client↔client basic 与 client↔server DH/UDP 三条真机路径见 §0.1.8，强制加密入站生产路径见 §0.1.16，真 eMule 强制加密入站场景仍未单独复测。
> 五项均只记录真实观测：**不判 pass、不报可达率、不外推公网普遍可用**。

### 0.1.2 剩余 17 个源码 pin 模块的 CLI 诊断接线（2026-12-03）

> 统一入口 `coldrevive-ed2k compat <模块> ...`。**状态定义**：`CLI 诊断接线` =
> 已调用 `cr-ed2k` 对应源码 pin 模块的公开 API，输出真实构造帧/解析字段/本地 IO
> 结果或显式目标的网络观测；**不等于**替换运行时状态机、真机闭环、1:1 复刻或 pass。
> 所有输出统一带 `evidence_valid_for_pass=false`；非本地目标必须显式 `--public`。

| 模块 | GAP ID | 已接命令（子命令） | 当前证据层级 | 仍未闭合边界 |
|---|---|---|---|---|
| `kad_source` | P0-02 | `compat kad-source check\|nodes\|probe` | 本地编解码/routing/nodes.dat 自检；可选真实 UDP 帧观测 | 未替换既有 KAD 客户端，ACK/反向可检索闭环未验证 |
| `callback` | P0-03 | `compat callback check\|probe-server\|probe-harness\|reask-probe`；`callback-live relay-server\|lowid-client\|callback-target` | 七种 opcode 全帧自检；`CallbackSession` 状态迁移；回环 0x35/0x36 三模式；209↔210 真实跨机 `0x1C→extended 0x35→CallbackController→0x01/0x4C` 回连；真 server 低 ID 登录仍无 0x35/0x36 | relay 是本项目受控实现，不是公网 eMule server；未接 `stack.rs` 连接状态机；KAD buddy / UDP reask 仍未闭合 |
| `secure_ident` | P0-04 | `compat secure-ident check\|inspect-key\|generate-cryptkey\|inspect-cryptkey`；`secure-ident-live handshake-responder\|handshake-initiator\|emule-probe` | 固定 seed 签名/验签、OS CSPRNG keygen、PKCS#8 `cryptkey.dat`；209↔210 注入密钥双向 `Identified`；真 eMule `0x85/0x86` 本地验签通过（§0.1.9） | eMule 侧 credit 持久化未证明；`--peer-client-id` 为本次握手观测值；不判 pass |
| `emule_queue` | P0-07 | `compat emule-queue simulate`；`queue-live rank-server\|rank-client\|serve-probe`；`serve --emule-queue [--seed-uploaders N]` | score/friend slot/bonus/dynamic slot/QueueRank 真实计算；生产 `serve` 已使用 `EmuleUploadQueue` 并真实回 12 B `0x60` rank 1（§0.1.9） | `--seed-uploaders` 是受控夹具；未与真 eMule `UploadQueue` 排队位置对拍 |
| `i64wire`（P0-08/P1-04） | P0-08 / P1-04 | `compat i64wire check --size N\|transfer-server\|transfer-client` | 0xA1/0xA2/0xA3、FileIdentifier、multipacket 字节自检；真实 TCP 上 4 GiB+4096 偏移 `0xA3→0xA2` 落地 SHA-256 一致（§0.1.9） | 未接生产下载/上传状态机；非双向真机传输；不判 pass |
| `a4af` | P1-02 | `compat a4af parse-link\|simulate`；`compat a4af-live swap-probe` | 链接/source/hostname 解析与 swap 评分真实计算；OS 解析器真实解析 hostname 后，同源复用走 `decide_swap`+`apply_swap` 并核对 source 归属迁移 | 未接生产下载调度；无多文件同源真机下载；`www.qq.com` 仅解析不发包 |
| `comments` | P1-03 | `compat comments check`；`compat comments-live notes-probe` | rating/spam/notes tag 编解码自检；真实 UDP 对 209 eMule 发 `0x45` STORENOTES 并由 `0x4B` 回显 ACK，随后 `0x35→0x3B` 读回 note tag 并聚合评分/评论（§0.1.13） | 合成责任区内 target；未接生产 notes 发布/持久化；eMule GUI 评论读写与公网 KAD 未闭合 |
| `kad_keyword` | P1-05 | `compat kad-keyword check\|probe` | get_words/表达式树/publish/search/results 编解码自检；`probe` 明确标记模块无 socket API、不发包 | 未接现有 KAD 搜索状态机；真实关键词对拍未做 |
| `declared_unused` | P1-06 | `compat declared-unused policy`；`compat declared-unused-live probe`；`coldrevived /status` 的 `declared_unused_gate` | 按域列出 send-only/declared-unused/live 策略表；`dispatch_inbound` 已接 `udp-server stat|search`、live probe 与生产 daemon 通用 UDP 收包循环（§0.1.14/§0.1.16）；本地 echo 5 帧全 `Ignore`，真 server/209 KAD 发 no-op 后无回复 | 生产 daemon 只按源码表静默丢弃，不扩展语义、不生成回复；无真机 pass，不判 pass |
| `partmet` | P2-01 | `compat partmet check\|inspect\|write` | 三种版本头/gap/unknown tag/64-bit size 解析与显式文件生成 | 未接断点续传运行时；无真 eMule part.met 交换 |
| `throttle` | P2-02 | `compat throttle check\|measure` | token/credit/sleep/slot/download limiter 真实计算；本地 SystemClock+sink 200 ms 短时观测 | 未替换 `serve` 的发送路径；无稳态速率 A/B |
| `proxy` | P2-03 | `compat proxy check\|connect` | SOCKS4/4a/5/HTTP CONNECT 帧与应答解析；本地 SOCKS5 握手真实达到 Established | 未接 daemon 默认路径；无各类型 live proxy 矩阵 |
| `upnp` | P2-04 | `compat upnp check\|probe` | 双实现 fallback/timer/outcome 状态机；本地 SSDP M-SEARCH 未收到 IGD 应答 | 未接 daemon 端口映射生命周期；LowID→HighID 未验证 |
| `categories` | P2-05 | `compat categories check\|load\|classify` | INI/FT_CATEGORY/自动分类规则自检与真实文件读取 | 未接下载落盘路径；正则仍为有界子集 |
| `preview` | P2-06 | `compat preview check\|inspect` | previewapps.dat/CanPreview/0x90/0x91 状态机自检 | 不调用 ShellExecute/DirectShow；无真 eMule 预览请求/应答 |
| `batch_import` | P2-07 | `compat batch-import import` | 多 link/collection 真实解析、排序与显式输出 | 未接下载队列；无 collection 签名验证 |
| `corrupted` | P2-08 | `compat corrupted check\|verify` | MD4+AICH 双校验/corrupted tag/重取决策自检与真实文件校验 | 未接文件 IO 的后台重取；无注入损坏块真机恢复 |

> 这 17 项是**接线与可运行诊断**层面的收口；表内「仍未闭合边界」仍是 P0/P1/P2 详细表
> 判定的缺口。不得把本节写成「17 项 1:1 完成」或「公网 eD2k 普遍可用」。

### 0.1.3 剩余 10 个模块的优先顺序与 KAD 先行观测（2026-12-03）

> 按 P0/P1 排序（同一模块只列一次；P1-04 与 P0-08 共用 `i64wire`）：
> **P0-02 `kad_source` → P0-03 `callback` → P0-04 `secure_ident` → P0-07 `emule_queue` → P0-08 `i64wire` →
> P1-01 `shared_browse` → P1-05 `kad_keyword` → P1-02 `a4af` → P1-03 `comments` → P1-06 `declared_unused`**。
> 这是执行顺序，不是完成度排序；每一项仍按后文「未闭合边界」判定。

| P0-02 先行观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| KAD UDP 握手 | `publish-source/search-source/search --bootstrap 192.168.1.209:41296 --hello --hello-try2 --peer-udp-key 1906084797 --our-public-ip 192.168.1.210 --no-lookup` | 真 eMule 0.60d 回 `HELLO_RES`，`receiver_key_verified=true`、rtt 4–15 ms、响应 RC4 混淆 | 只证明 try2 verify key 被接受；不是源字典 ACK |
| 源发布 | 同一目标发 `0x44`，分别用 `try2/plain/try0` 信封 | 三种均超时未收 `0x4B` PUBLISH_RES | `config/nodes.dat` 仍为 11/21；eMule 可能未建立 KAD 索引，不能据此判代码失败或成功 |
| 源检索 | 对 eMule 自己共享的 `cr-sx2-test.png` fileID 发 `0x34` | 超时未收 `0x3B` | 同上；候选列表为空，不外推公网 |
| 关键词检索 | `search --term sx2 --no-lookup --search-closest` | 超时未收 `0x3B` | P1-05 仍 BLOCKED，KAD keyword 真机对拍未闭合 |

> 证据：`tests/e2e/w25-daemon/reports/kad-source-publish-real-emule-*.json`、
> `kad-source-search-real-emule-20261203.json`、`kad-keyword-search-real-emule-20261203.json`；
> 已归档到 `tests/ARCHIVE/TEST-RUNS-2026-12-03.md`（KAD-P0-P1）。
> 221 的 aMuleD 因 K-03 干净 72 h soak 未收口，本轮未触碰；P0-02/P1-05 保持 BLOCKED，不判 pass。

### 0.1.4 P0-03 callback 运行时推进（2026-12-04）

> 新增 `CallbackSession`（`callback.rs`）：`0x1C → 0x35/0x36/0x99/0x9A/0x94/0x95` 的记录型状态机。
> `0x35` 只表示“服务器要求回连”，**不表示 `TryToConnect` 成功**；仍未接 `stack.rs` 的连接状态机。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| 回环状态机 | `compat callback probe-harness --mode extended\|legacy\|fail` | 真实 TCP socket 上 `0x1C → 0x35`（23B/6B）与 `0x1C → 0x36`，session 分别进入 `ServerCallbackRequested` / `ServerCallbackFailed` | 本机 fake server，不是 eMule 真机闭环 |
| 真 server 低 ID | `compat callback probe-server --host 85.121.5.137:4232 --login --public` | 登录拿到 `0x40`，server 分配 `client_id=0x001a6850`、`high_id=false`、可见 IP `112.5.60.4`；随后用该 ID 发 `0x1C`，仅见 `0x34/0x38` 服务器消息，未收 `0x35/0x36` | 真实 server 往返，但 callback 未发生；不判 pass |
| 真 eMule buddy reask | `compat callback reask-probe --target 192.168.1.209:41296 --buddy-id <KadID> --file-hash <真实共享文件>` | UDP `0x94` 已发，4 s 内无 TCP `0x9A` 回连、无 UDP 应答 | 209 可能未把我方视为已验证 buddy 或非 firewalled；不等于模块失败/成功 |

> 证据：`tests/e2e/w25-daemon/reports/compat-p0-callback-*.json`（2026-12-04），
> 已归档到 `tests/ARCHIVE/TEST-RUNS-2026-12-04.md`（CALLBACK-P0，INFO）。
> P0-03 仍未闭合；`probe-server` 的 `--login` 会在有 `--low-id` 时尊重显式值，否则使用 server 刚分配的 ID。
> 2026-12-04 后续补上 `cr_ed2k::stack::CallbackController`：CLI 的 `probe-server` 与
> `probe-harness` 均通过它把 `0x35/0x36/0x99/0x9A/0x94/0x95` 解析为连接提示
> （含 0x99 的 `check_hash` XOR 校验），但真实 server 仍无 `0x35/0x36`，未取得双机 LowID 闭环，不判 pass。

### 0.1.5 KAD E4 帧修复与真机闭环（2026-12-04）

> 根因：`publish-source` / `search-source` 曾把 KAD UDP 索引帧误套 eD2k TCP 的
> `<0xE3><len32><opcode>`；真机表现为 HELLO try2 成功但 `0x44/0x34` 永远超时。
> 现统一走 `cr_kad::kad_ed2k::frame` 的 `<0xE4><opcode><payload>`，并加单测锁死帧头。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| 真 eMule 源字典 | 209 `192.168.1.209:41296`，132 B 文件，`--hello-try2` | `0x44` 回 `0x4B`（`ack=true`, `load=0/1`）；`0x34` 回 `0x3B`，`answers=1`，`source_id=8b16f5d52b1255dc09b7439cda389c23` 等于发布时声明的 sourceID（MD4 复核一致） | 单一 LAN 真 eMule；candidate 未做 TCP 下载验证 |
| 真 aMule 源字典 | 222 `192.168.1.222:4672`（已用真 eMule `nodes.dat` 播种），1 MiB 文件 | `0x4B` `load=1`；`0x34` 命中 1 条，tag `0xFE=192.168.1.210`、`0xFD=4662`、`0xFC=46710` | aMule 自报 `Kad: Connected (firewalled)`；不外推其防火墙/路由完备 |
| 真 eMule 关键词 | 209，`--key-hex ddbb80f9…`（top_chunk=1，责任区内），`--publish-file` + 随后 `search` | `0x43` ACK=1；`0x33` 回 1 条，fileID/文件名/大小与已发布文件一致 | key 是显式 hex 覆盖（`key_source=hex_override`），不是自然 MD4(term) 的公网命中 |
| 真 aMule 关键词 | 222，`--key-hex fb1ae88c…`（top_chunk=7），HELLO 填非零 TCP 端口且不置 ACK 位 | `0x43` ACK=1；`0x33` 回 1 条，fileID/文件名/大小与已发布文件一致；`AddContact2` 断言计数 0 | 修复前的负面观测仍归档作前后对照；当前只证明单一 LAN aMule 节点 |
| 公网 aMule | 119 `119.29.150.254:6881`，STUN 映射 + 责任区内文件ID 重采，HELLO 修复后 | HELLO try2 成功、`requests_ack=false`、`AddContact2` 断言计数 0；源发布/检索仍超时，无 `0x4B/0x3B` | 公网 KAD 仍 BLOCKED，不写「公网普遍可用」；无成功率/可达率 |

> 证据：`tests/e2e/w25-daemon/reports/kad-source-*-framefix-20261204.json`、
> `kad-keyword-*-real-*-tolerance-20261204.json`、`kad-source-publish-public-amule-119-tolerance-*.json`、
> `kad-firewall-assist-amule-119-20261204.json`，已归档 `TEST-RUNS-2026-12-04.md`（KAD-FRAMEFIX，INFO）。
> 同时 19 条 `compat` 本地诊断与 5 GiB `i64wire check` 全部执行并归档（COMPAT-LOCAL，INFO）；
> 全量回归 905 passed / 0 failed，docs `--check` 通过（REGRESSION）。六字段门禁与 G4/R-02 不变。

### 0.1.6 HELLO TCP 端口与 ACK 位修复（2026-12-04）

> 第二个真机根因：`kad_hello` 曾把 `HELLO_REQ` 的 TCP 端口写 0，并置
> `TAG_KADMISCOPTIONS=0x04`。aMule 2.3.3 `Process2HelloRequest → AddContact2(..., outRequestsACK=NULL)`
> 对 0x04 执行 `wxFAIL`，日志中反复出现 `KademliaUDPListener.cpp:AddContact2:410` 断言。
> 生产 CLI 现在把 `--tcp-port` 写入 HELLO_REQ，并且**不请求** HELLO_RES_ACK；
> 对端在 HELLO_RES 里主动请求 ACK 时仍会回 `0xE4 0x03`。加单测锁死此行为。

| 观测 | 结果 | 边界 |
|---|---|---|
| 222 aMule 关键词 | 修复后 `0x43` ACK=1、`0x33` 命中 1 条；`AddContact2` 计数 0 | 单一 LAN aMule 节点，不外推公网 |
| 119 公网 aMule | `requests_ack=false`、断言计数 0，HELLO try2 成功；源发布/检索仍无 `0x4B/0x3B` | 公网 KAD 仍 BLOCKED；aMule 自报 firewalled |
| 209 eMule 源字典 | 修复后 `0x44` ACK、`0x34` 命中均保持 | 关键词两次 bootstrap 超时，另作负面/瞬态观测归档 |

> 证据：`tests/e2e/w25-daemon/reports/kad-keyword-*-ackfix-20261204.json`、
> `kad-source-*-ackfix-20261204.json`、`TEST-RUNS-2026-12-04.md`（KAD-HELLO-ACKFIX，INFO）。
> 回归 909 passed / 0 failed，docs `--check` 通过。门禁与 G4/R-02 不变。

### 0.1.7 P0-03/P0-04/P0-07 跨机真实 socket 推进（2026-12-04）

> 新增三组 `compat` live harness，只在真实 socket 上跑源码 pin 状态机；所有输出经
> `module_json` 统一带 `evidence_valid_for_pass=false`。受控 relay / 注入密钥 / 受控上传端
> 都不能写成 eMule 运行时替换，也不产生 pass。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| 双机 LowID 回调 | 210 `callback-live relay-server --listen 0.0.0.0:47851 --extended`；209 `lowid-client --callback-port 47852 --target-id 0x01000002`；210 `callback-target --relay 127.0.0.1:47851` | relay 读到 `0x1C` 的 target=`0x01000002` 与 B 一致，发出 extended 23 B `0x35`（IP `192.168.1.209`、端口 `47852`）；B 得 `connection_hint_kind=server-callback` 并真实回连 209；A 见 `callback_connected=true`，双方 `0x01/0x4C` userhash 一致 | relay 是本项目受控实现；回连是真跨机 TCP；不是公网 server 的行为证明 |
| Secure ident | 209 `secure-ident-live handshake-responder --listen 192.168.1.209:47861`；210 `handshake-initiator --host 192.168.1.209:47861` | 真 TCP `0x87/0x85/0x86` 双向完成，双方 `signature_verified=true`、`ident_state=Identified` | 384-bit RSA 由 `from_components` 注入，challenge 固定；不是真 eMule `cryptkey.dat` credit 互认 |
| QueueRank | 209 `queue-live rank-server --listen 192.168.1.209:47862 --rank 3`；210 `rank-client --host 192.168.1.209:47862` | 12 B payload `030000000000000000000000` 跨机送达，`QueueRank::decode` 得 rank 3、`decode_ok=true` | 受控上传端跑 `EmuleUploadQueue`，不是真 eMule `UploadQueue`；该 harness 曾在 legacy `0x5C` 下放 12 B，只作 codec 观测，生产路径按 extended `0x60`；未替换 `stack.rs::UploadQueue` |
| 真实 server 重采 | `compat callback probe-server --host 85.121.5.137:4232 --login --public --timeout-ms 15000` | 首次默认 5 s 超时未取到 IDCHANGE；15 s 重试取到 LowID `0x001c60fc`，仍只回 `0x34/0x38`、`connection_hint=null` | 负面观测如实保留；不外推公网普遍可用 |

> 证据：`tests/e2e/w25-daemon/reports/compat-p0-*-20261204T070517Z.json`、
> `p0-live-summary-20261204T070517Z.json`，归档 `TEST-RUNS-2026-12-04.md`
> （P0-LIVE-209-210，INFO）。全量回归 909 passed / 0 failed，docs `--check` 通过。
> 因此 P0-03 的受控双机 LowID 回调链路已走通，但 P0-03/P0-04/P0-07 仍按后文「未闭合边界」判定。

### 0.1.8 P0-05 eD2k 混淆真机闭环（2026-12-04）

> 补齐 eMule 0.60d `StartNegotiation(ECS_PENDING_SERVER)` 的 768-bit DH：
> OS CSPRNG 生成 128-bit `a`，`2^a mod dh768_p` 写成 96 B `g^a`；服务端 96 B `g^b`
> 后计算 `S=(g^b)^a mod p`，按 `MD5(S||34)` / `MD5(S||203)` 建立两条 RC4 流。
> 修正了此前把服务端 `g^b` 错当成「marker+96B+padlen」的状态机问题；加密应答随首个
> payload 帧延迟送出。所有输出 `evidence_valid_for_pass=false`。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| Client↔client basic | 209 `192.168.1.209:31969`，OS CSPRNG `random_key_part=0x269bda41`、marker `0x7e` | 真 eMule 接受 extended basic 握手，加密 0x01 得到加密应答 | 单一 LAN 真 eMule；不是在「强制加密」偏好下单独复测 |
| Client↔server DH | `obfuscated-server-handshake --host 85.121.5.137:4232 --public --timeout-ms 15000` | 96 B `g^a`/`g^b` 往返，握手完成；延迟应答随首个加密帧发出；加密 `0x01` 登录并解析 `0x40`（LowID `0x001cbcf0`，flags `0x0012d5dd`，IP `112.5.60.4`） | 单一公网 server 观测；不外推「公网普遍可用」 |
| Server UDP crypt | `udp-server search --host 85.121.5.137:4232 --udp-port 4244 --term mp4 --obfuscate --version v3 --public` | 0x97 给 `udp_key=0x9297f91d`、UDP obf 端口 4246；加密 v3/0x90 发出，10 帧 0x99 被解密并解析 10 条结果 | 首次误用 TCP 4232 作 stat 端口，未收到 0x97，失败也归档；只覆盖该 server 当前 key |
| 回归 | `cargo test --workspace` / `build_docs.py --check` | 910 passed / 0 failed；77 份 Markdown 校验通过 | 回归不判协议功能 pass |

> 证据：`tests/e2e/w25-daemon/reports/ed2k-obfuscated-server-handshake-real-20261204-20261204T081724Z.json`、
> `ed2k-udp-server-obfuscated-search-real-20261204-20261204T081829Z.json`、
> `ed2k-obfuscation-real-emule-osrng-20261204-20261204T081922Z.json`，归档
> `TEST-RUNS-2026-12-04.md`（P0-05-OBFU，INFO）。
> P0-05 的三条源码 pin 路径已走真机 socket；生产 `serve --require-obfuscation`
> 又补上强制加密入站的服务端握手/收发路径与本地真实 TCP 回环（§0.1.16）。
> 真 eMule 强制加密入站偏好与多 server 仍需独立证据。

### 0.1.9 P0-04/P0-07/P0-08 运行时证据补齐（2026-12-04）

> 本轮把「源码 pin / 注入密钥 / 受控 rank」再往前推进一步：P0-04 用 eMule 兼容
> `cryptkey.dat` 与真 eMule 的 RSA 公钥验过其 `0x86`；P0-07 把 `EmuleUploadQueue`
> 接进生产 `serve --emule-queue`；P0-08 用稀疏文件在真实 TCP 上跨越 `0xffffffff`
> 偏移完成 `0xA3/0xA2`。三项均 `evidence_valid_for_pass=false`，不判 pass。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| P0-04 真 eMule 签名 | 209 `192.168.1.209:31969`，`compat secure-ident-live emule-probe --cryptkey .run/p0-04/generated-cryptkey-v2.dat --peer-client-id 112.5.60.4` | 真 eMule 回 `0x4C/0x85/0x86`；修正 v2 IP 为网络字节序后 `peer_signature_verified=true`。此前若干次 `false` 与连接被关闭的观测也如实归档 | eMule 侧 `clients.met` 未出现该 userhash、日志目录仍空，**credit 互认/持久化未证明**；`112.5.60.4` 是本次握手使用的 server client ID |
| P0-07 生产队列接管 | `serve --emule-queue --seed-uploaders 3` + `compat queue-live serve-probe` | `emule_queue_used=true`、`queue_rank_sent=1`；真实 TCP 收到 12 B `0x60` `010000000000000000000000`，客户端 `QueueRank::decode` 得 rank 1 | `--seed-uploaders` 是受控夹具；未与真 eMule `UploadQueue` 排队位置对拍 |
| P0-08 I64 边界 | 5 GiB 稀疏文件在 `0x100001000` 写 4096 B marker；`compat i64wire transfer-server/transfer-client` | `0xA3` 请求的 `start=4294983680`（> `u32::MAX`）由 server 读稀疏文件，`0xA2` 落地同偏移；两端 4096 B SHA-256 均为 `ad7facb2586fc6e966c004d7d1d16b024f5805ff7cb47c7a85dabd8b48892ca7` | 使用合成 16 B file ID；wire/runtime 路径未接入生产下载/上传状态机，非双向真机传输 |

> 证据：`tests/e2e/w25-daemon/reports/compat-p0-04-emule-verified-20261204T101614Z.json`、
> `compat-p0-07-serve-runtime-20261204T101924Z.json`（含 `.server.json` / stderr）、
> `compat-p0-08-i64-4g-20261204T102408Z.json`（含 `.server.json`），归档
> `TEST-RUNS-2026-12-04.md`（P0-04 / P0-07 / P0-08，INFO）。
> 门禁与 G4/R-02 不变：三项都不是 pass 判据，也不产生成功率或公网可用性结论。

### 0.1.10 P0-03 UDP callback 路径补齐（2026-12-04）

> 修正 `0x94/0x95` 的 UDP 头：按 eMule 0.60d `Packets.cpp::GetUDPHeader()` 为
> `[0xC5][opcode] + payload`（两字节、无长度字段）；旧 `0xE3+len32` 是 TCP 头，
> `CClientUDPSocket::OnReceive` 不会把这类包路由到 callback 处理。新增
> `compat callback-live reask-buddy/reask-client/direct-peer/direct-client`，在 209↔210
> 真机上分别走通受控 UDP `0x94→TCP 0x9A` 与 UDP `0x95→TCP 0x01/0x4C`。
> 两者都是本项目受控对端，不判 pass、不外推真 eMule/公网 server。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| UDP 头修正 | `compat callback reask-probe --target 192.168.1.209:41296 --bind-port 47874` | 发包头为 `c594`，payload 32 B；真 eMule 8 s 内无 TCP `0x9A`、无 UDP 应答 | 真 eMule 只在 buddy ID 匹配且已验证 buddy 时转发；随机 buddy ID 的负面观测如实保留 |
| 受控 buddy reask | 209 `callback-live reask-buddy --listen 0.0.0.0:47870`；210 `reask-client --host 192.168.1.209:47870 --bind-port 47871` | 210 真 UDP `0x94` 到 209；209 按源 IP/port 改写包体并发真 TCP `0x9A` 22 B；210 `CallbackController` 得 `BuddyReaskTcp` 提示，IP/port/file hash 一致 | buddy 是本项目实现；未建立真 eMule buddy 关系 |
| 受控 direct callback | 209 `callback-live direct-peer --listen 0.0.0.0:47872 --user-hash <fresh>`；210 `direct-client --host 192.168.1.209:47872 --bind-port 47873 --user-hash <fresh> --connect-options 0x01` | 210 真 UDP `0x95`（21 B）；209 按包内 TCP 端口回连并发 `0x01` HELLO；210 收 `0x01`/回 `0x4C`，记录 `crypt_support=true` | UDP-open 对端是本项目实现；未测真 eMule callback 许可策略 |

> 证据：`compat-p0-03-reask-{buddy-209,client-210}-20261204T1216*.json`、
> `compat-p0-03-direct-{peer-209,client-210}-20261204T1217*.json`、
> `compat-p0-03-reask-emule-framing-fix-20261204T121609Z.json`，归档
> `TEST-RUNS-2026-12-04.md`（P0-03-REASK / P0-03-DIRECT / P0-03-FRAMING，INFO）。
> P0-03 的「真实 server 发 0x35」与「真 eMule buddy」仍未闭合。

### 0.1.11 P1-01 反向共享浏览接线（2026-12-04）

> 生产 `serve` 的 `ServeConfig.shared_browse` 接管 `0x4A/0x5D/0x5E`：
> `None` / `Nobody` 按 209 eMule `SeeShare=2` 的线格式（`0x4A -> 0x4B` count=0、
> `0x5D/0x5E -> 0x61`）；`Everybody` 按 `SeeShare=0` 回真实条目、目录列表与目录文件。
> 条目 client_id/port 来自显式配置，不冒充 server 分配的 LowID；`FT_FILESIZE_HI`
> 只在 >4 GiB 时出现。目录列表顺序为真实目录去重后跟 `!Incomplete Files`。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| everybody 臂 | `serve --file … --name incoming/cr-browse-probe.bin --port 4671 --shared-browse everybody --browse-client-id 0x043c1234`，随后 `compat shared-browse-live serve-probe --host 127.0.0.1:4671 --dir incoming` | 真 TCP 上 `0x4C` 握手后 `0x4B` 1 条、`0x5F` 目录 `["incoming","!Incomplete Files"]`、`0x60` 回显 `incoming` 1 条；serve 侧 `browse_requests=3`、三类应答各 1 | 请求端是本项目受控探针，不是 209 eMule GUI |
| nobody 臂 | 同文件改 `--port 4672`，不加 `--shared-browse` | `0x4B` count=0、`0x61`、`0x61`；serve 侧 `browse_denied_answers=2` | 与 209 `SeeShare=2` 一致，但未在真 eMule 上重放我方 serve |

> 证据：`p1-01-browse-serve-probe-{everybody,nobody}(-serve)-20261204.json`，归档
> `TEST-RUNS-2026-12-04.md`（P1-01-REVERSE，INFO）。两臂都是
> `evidence_valid_for_pass=false`；不判 pass，不外推公网可见性。

### 0.1.12 P1-02 A4AF 同源换任务运行时推进（2026-12-04）

> `compat a4af-live swap-probe` 用本机真实解析器（`ToSocketAddrs`）解析 hostname，
> 把 IPv4 交给源码 pin 的 `SourceManager`：同一 IP:port source 先加入低优先级
> 任务 A，再被高优先级任务 B 请求，得到 `Reused{existing_file:A, swap:SwapTo(B)}`；
> `apply_swap` 后 source 从 A 的 `srclist` 移到 B，A 保留 A4AF 记录。
> 可选对真实 TCP 端点发 HELLO 并记录 0x4C，只证明 socket 层送信。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| OS 解析 + 换任务 | `compat a4af-live swap-probe --host-name www.qq.com --port 80` | 解析出 120.233.51.33 / 120.233.254.239；两任务同源得 `SwapTo(file_b)`，`swap_applied=true` | 对该公网 IP 未发包；不是 eD2k source 可达性证据 |
| 受控 peer | `compat a4af-live swap-probe --host-name localhost --port 4674 --peer 127.0.0.1:4674` | `localhost → 127.0.0.1`，同源 `SwapTo(file_b)` 且 `swap_applied=true`；真实 TCP 收到 0x4C | peer 是本项目 `serve`，不是真 eMule 上传端 |

> 证据：`p1-02-a4af-swap-probe-{local,public-dns,peer}-20261204.json`，归档
> `TEST-RUNS-2026-12-04.md`（P1-02-LIVE，INFO）。输出
> `evidence_valid_for_pass=false`；未接生产下载调度，多文件同源真机下载未闭合。

### 0.1.13 P1-03 KAD notes 真机发布/读取（2026-12-04）

> `compat comments-live notes-probe` 把源码 pin 的 `comments::NotesPublish`
> 编成 `E4 45` STORENOTES 帧，真实 UDP 发到 209 eMule 0.60d；目标默认是
> 由 bootstrap 自报 KadID 派生的 2^24 责任区内合成 ID（首 4 字节 xor=1），
> 不是公网真实文件 hash。try-2 HELLO 复用既有 verify key，索引操作也用
> try-2 信封。发布获得 `0x4B` target 回显与 load；随后发 `E4 35`
> `<target 16><file_size u64 LE>`，收 `0x3B` 并按 `CSearch::ProcessResultNotes`
> 的 tag 规则解码/聚合。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| STORENOTES | 209 `192.168.1.209:41296`，`--peer-udp-key 1906084797 --our-public-ip 192.168.1.210` | `receiver_key_verified=true`；`0x45` payload 109 B，tag 顺序 `0x01/0xF7/0x0B/0x02`；`0x4B` 回显同一 target，`load=1`，rtt 15 ms | 责任区内 target `dddb80f943522d50312d30334e4f5445` 为合成 ID |
| notes 读回 | 同一节点随后 `0x35` | `0x3B` 1 条 answer，answer_id 等于 publisher `e95a736e6e3ef1095221043f1c1bb5ff`；tag `0x01` filename、`0x02` size=132、`0xF7` rating=4、`0x0B` comment 全部匹配；`aggregate_notes` → `has_comment=true`/`rated_count=1`/`Good` | 请求端是本项目 harness；eMule GUI 评论写入/持久化与公网 KAD 未验证 |

> 证据：`p1-03-kad-notes-real-emule-20261204.json`，归档
> `TEST-RUNS-2026-12-04.md`（P1-03-LIVE，INFO）。输出
> `evidence_valid_for_pass=false`；未接生产 notes 发布/持久化，不判 pass。

### 0.1.14 P1-06 declared-unused 包分发接线（2026-12-04）

> `declared_unused::dispatch_inbound` 按域返回 `Ignore`/`Unknown`/`OutOfScope`：
> server UDP 与 KAD UDP 表中声明但不处理的 opcode 被显式忽略，`Ed2kClientTcp`
> 中同字节值仍返回 `OutOfScope` 交给正常 TCP 分发，避免把 `0x9C/0xA1` 等
> 在客户端协议中在用的 opcode 一并静默。gate 已接进 `udp-server stat|search`
> 的收包循环与新增 `compat declared-unused-live probe`，只记录计数，
> 不解析 payload、不生成响应。

| 观测 | 命令/目标 | 结果 | 边界 |
|---|---|---|---|
| gate 计数 | 本地 UDP echo `127.0.0.1:47800` | 5 条 `<0xE3><opcode>` 回环帧全部 `Ignore`，`policy.ignored=5`/`unknown=0`/`out_of_scope=0` | echo 是受控夹具，只验证分发路径；不是 eMule 行为 |
| 真 server UDP | `85.121.5.137:4232 --public` | 发 `0x9C/0x9E/0xA0/0xA1/0xA4` 后 `reply_count=0` | 无回复是 eMule 源码预期，不证明 server 可达或策略被服务端确认 |
| 真 eMule KAD | `192.168.1.209:41296`，try-2 HELLO `receiver_key_verified=true` | 11 个 Kad1 no-op opcode 以 `try2` 信封发出后 `reply_count=0` | 单一 LAN 节点；不推公网 KAD，不生成任何 handler |

> 证据：`p1-06-declared-unused-{local-echo,public-server,real-kad}-20261204.json`，
> 归档 `TEST-RUNS-2026-12-04.md`（P1-06-LIVE，INFO）。输出
> `evidence_valid_for_pass=false`；生产 daemon 的通用 UDP 分发器已于 §0.1.16 接上，
> 但只按源码表丢弃、不生成回复，不判 pass。

### 0.1.15 P0-03/P0-04/P1-01 定向继续观测（2026-12-04）

> 在 K-03/K-08 定时收口之外继续按建议顺序推进三项。全部输出
> `evidence_valid_for_pass=false`；没有新的 pass 声明，G4/R-02/六字段不变。

| 项目 | 新增手段 | 观测 | 仍未闭合 |
|---|---|---|---|
| P0-03 | 用 209 eMule `preferences.dat` 的 userhash 登录真 server；210 侧起 UDP 抓帧 | 209 得 HighID `0x043c0570`，210 得 LowID `0x001eb920`；`0x1C` 后都只有 `0x34/0x38`，无 UDP callback 帧 | 真 server `0x35/0x36`、真 eMule buddy 回连 |
| P0-04 | `emule-probe --request-file` 在验签后发 `0x48`；209 eMule 优雅关闭后核对 `clients.met` 与日志 | `peer_signature_verified=true`、`file_request_sent=true`；eMule 回 `0x55 len=0` 后超时；`clients.met` 无新 userhash | eMule 侧 credit 持久化；`0x55` 不解释为接受 |
| P0-07 | `compat queue-live serve-probe` 对 209 eMule 发 HELLO + `0x48` | 首次连接在 `HELLOANSWER` 前关闭；重启后收到 `0x4C`、`0x55 len=0` 后超时，`rank_opcode` 为空 | 真 eMule 排队位次对拍 |
| P1-01 | 从源码确认 `MP_SHOWLIST=10106`/`IDC_CLIENTLIST=2630`，跨进程 `LVITEM` 选中行并送 `WM_COMMAND` | `BROWSE_SENT=1|TARGET=0`；编排观测中 eMule 在 `HELLOANSWER` 前关闭连接（`os error 10054`），无 browse opcode/counter | GUI 主动浏览我方 share 的真实帧 |

> 证据：`tests/ARCHIVE/evidence/p0-03-p0-04-p1-01-20261204T1430Z/`（含 MANIFEST），
> 归档 `TEST-RUNS-2026-12-04.md`（P0-03 / P0-04 / P1-01，INFO）。

### 0.1.16 P1-06 / P0-05 生产接线补齐（2026-12-04）

> 在未到点的 K-03/K-08 定时窗口之外补两项生产接线。两者都有本地真实
> socket 测试，但“接线完成”不等于真机 pass；`evidence_valid_for_pass=false`，
> G4 / R-02 / 六字段与 K-03 / K-08 判据不变。

| 项目 | 接线 | 验证 | 仍未闭合 |
|---|---|---|---|
| P1-06 | `coldrevived::spawn_udp` 在 STUN/JSON 分发前对二进制 `0xE3`/`0xE4` 帧按域调用 `dispatch_inbound`；`Ignore` 静默丢弃，其余保持原路径。`/status` 新增只读 `declared_unused_gate` 计数 | 3 条测试：源码表忽略/放行、STUN/JSON/短帧不进 gate、真实 UDP socket 收包后 `ignored=2`/`unknown=1` | 未在公网 server/KAD 上证明行为差异；不生成回复、不判 pass |
| P0-05 | `obfuscation::accept_server_handshake` 用 OS RNG 完成 768-bit DH 服务端握手；`ServeConfig.require_obfuscation` 与 `serve --require-obfuscation` 在读取任何 eD2k 帧前强制握手，`Link` 对后续帧做 RC4 收发 | 本地真实 TCP 回环完成 handshake，并双向往返 `0x4A`/`PROT_EMULE` 帧；明文默认路径逐字节不变 | 真 eMule 强制加密入站偏好、多 server UDP key 表与公网行为未复测，不判 pass |

> 证据：`tests/ARCHIVE/evidence/p1-06-daemon-gate-20261204/`、
> `tests/ARCHIVE/evidence/p0-05-obfuscation-serve-20261204/`。

### 0.2 WebUI 页面覆盖核对（2026-12-03）

> 范围：所有者要求的「搜索 / 传输 / 共享文件 / KAD / 服务器 / eMule 连接与端口 / 目录 / 限速」八类页面；
> 明确不做消息与 IRC。页面实现位于 `src/crates/cr-api/src/webui.rs`，数据接口位于
> `src/bins/coldrevived/src/ui_api.rs`。证据 `tests/e2e/w25-daemon/reports/webui-smoke-20261203.json`。
> **这里的「已展示」只表示界面读到真实状态，不表示对应协议功能或 1:1 复刻完成。**

| 页面 | 真实数据来源 | 页面状态 | 仍未闭合（对应缺口） |
|---|---|---|---|
| 搜索 | `coldrevive.uiServerSearch`（真 server `0x01/0x40/0x16/0x33`）+ `uiLocalSearch`（本机 ShadowIndex） | 已展示真实结果；公网 server 需显式勾选；冒烟取到 300 条 | KAD 关键词表达式树/notes（P1-05）、UDP 搜索（P0-09）、候选可达性 |
| 传输 | `aria2.tellActive/Waiting/Stopped`、`getGlobalStat` + `coldrevive.ed2kStatus` | 已展示真实任务与速度；BT 增删暂停可用；eD2k 任务可登记 | eD2k 下载进度不是 BT 引擎进度；A4AF/source swap（P1-02）、I64（P0-08） |
| 共享文件 | `uiShared`（索引条目 + eD2k 供片任务）；动作 `index/publish/ed2k-serve` | 已展示真实条目；加入索引/发布 key/供片可用 | 后台扫描、hash 库持久化、OP_OFFERFILES 主动发布（P0-06）；双向共享浏览（P1-01） |
| KAD | `uiKad`（`kad_health` + `inspect kad` + DHT + 周期重发布） | 已展示真实计数与 key | 源发布/搜索 ACK 闭环（P0-02）、keyword 表达式树与 notes（P1-05） |
| 服务器 | `uiServers` 解析 `<workdir>/server.met`（或指定路径） | 已真实解析；无文件/解析失败时显式报错，不造列表 | 未维护运行时连接列表；server.met 自动更新、dynIP、UDP 全局搜索（P0-09） |
| eMule 连接 / 端口 | `uiConnection`（有效端口/NAT 配置 + 最近一次真实 0x40 登录观测） | 已展示配置值与登录 High/LowID；未搜索时明确为空 | 端口≠可达证明；TCP 混淆（P0-05）、低 ID callback（P0-03）、secure identification（P0-04） |
| 目录 | `uiDirs`（workdir / engine_dir / samples / 已索引文件父目录，逐个真实 stat） | 已展示存在性与类型 | 后台目录扫描与 watch 接入（P0-06）；路径存在≠已发布 |
| 限速 / 设置 | `uiConfig` + `uiLimits`（配置阈值 + 真实差分采样）+ `dht-gate` 运行时开关 | 已展示；凭据只显示「是否配置」；DHT 闸门可真实开关 | eMule kB/s token/credit 限速（P2-02）；proxy（P2-03）、UPnP（P2-04）未接 daemon；其余设置需改配置并重启 |

**结论：八类页面已完成，但 eMule 功能实现并不完备。** 页面层完成度与协议/运行时完成度是两件事：
表中 8 个「未闭合」列里的缺口仍按 P0/P1/P2 表判定；不得把「WebUI 有页面」写成「功能已 1:1 复刻」。
WebUI 本身也未引入新判据或新 pass，六字段门禁与 G4/R-02 不变。

| ID | 模块 | 新增单测 | 源码比对结论 | 未闭合边界 |
|---|---|---:|---|---|
| P0-01 | `server_sources.rs` | 9 | 0x19/0x23 请求体与 0x42/0x44 应答解析按 `DownloadQueue.cpp`/`ServerSocket.cpp` pin；确认 0x44 以 `0x80` 判 userhash（注释写 0x08，以代码为准） | CLI 接线 + 真机观测已完成；候选未验证可达、未判 pass |
| P0-02 | `kad_source.rs` | 9 | routing table、nodes.dat 多版本、bootstrap、0x44/0x4B/0x34/0x3B、FIND_VALUE_MORE、firewall/UDP key 按源码 pin | 真 eMule 0.60d 与 222 aMule 源字典 ACK+反向检索闭环（§0.1.5）；公网 aMule、路由维护/FIND_VALUE_MORE 仍未闭合 |
| P0-03 | `callback.rs` | 11 | 0x1C/0x35/0x99/0x9A/0x94/0x95 与 23-byte 0x35、crypt options、低 ID 边界按源码 pin；UDP 头 `[0xC5][opcode]`（非 TCP len32），受控 209↔210 走通 `0x94→0x9A` 与 `0x95→0x01/0x4C`（§0.1.10） | 未接入生产连接状态机；真 server 0x35、真 eMule buddy ID 匹配、UDP tail 字段仍保持 opaque |
| P0-04 | `secure_ident.rs` | 10 | 0x85/0x86/0x87、PKCS#1 v1.5 SHA-1、v1/v2 IP 绑定、challenge/badguy 按源码 pin；OS CSPRNG keygen、PKCS#8 `cryptkey.dat`、v2 IP 网络序 | 真 eMule 0x86 本地验签通过（§0.1.9）；eMule 侧 credit 持久化未证明，不判 pass |
| P0-05 | `obfuscation.rs` | 15 | marker/key part/MAGICVALUE_SYNC、MD5 派生、RC4 1024 丢弃、TCP/UDP 握手、768-bit DH 模幂与 OS CSPRNG、fallback 按源码 pin | CLI 接线 + 真 eMule basic、真 server DH、真 server UDP 混淆三条观测完成（§0.1.8）；生产 `serve --require-obfuscation` 已本地 TCP 回环（§0.1.16）；真 eMule 强制入站与多 server 未复测 |
| P0-06 | `shared_publish.rs` | 11 | 扫描/单 hash 互斥/懒 hashset/known 库/0x15 发布包按源码 pin | CLI 接线 + 真实 server 0x15 与 known.met 往返观测完成；注册正反不一致、known2.64 未落盘、未判 pass |
| P0-07 | `emule_queue.rs` | 10 | score 公式、friend slot、15 分钟 bonus、LowID=0、动态 slot、QueueRank 12B 按源码 pin；生产 `serve` 已接管上传队列 | 受控 seed 夹具下 rank 1 真 TCP 送达（§0.1.9）；未与真 eMule 排队位置对拍，不判 pass |
| P0-08 | `i64wire.rs` | 7 | 0xA1/0xA2/0xA3、FileIdentifier、0xA9/0xB0 与 u64 边界按源码 pin | 真实 TCP 跨 4 GiB `0xA3→0xA2` 落地 SHA-256 一致（§0.1.9）；未接生产状态机/非双向，不判 pass |
| P0-09 | `server_list.rs` | 10 | server.met 0x0E/0x0F、dynIP、UDP key/obf port、0x98/0x92/0x90、0x21 上限 5、0x96/0x97 按源码 pin | CLI 接线 + 真实 server UDP 0x97/0x99 观测完成；多 server / server.met 自动更新、dynIP 未闭合 |
| P1-01 | `shared_browse.rs` | 9 | 0x4A/0x4B/0x5D/0x5F/0x5E/0x60/0x61、pseudo-dir、tag 顺序按源码 pin | CLI 接线 + 真机三臂观测已完成；pseudo-name 生成本地侧未实现、未判 pass |
| P1-02 | `a4af.rs` | 10 | A4AF 触发/评分/DoSwap、sources 参数、hostname 保留按源码 pin | 无真实 DNS；IP filter/crypt 协商简化 |
| P1-03 | `comments.rs` | 12 | rating 打包（HIBYTE=percent）、spam threshold、notes tag 顺序按源码 pin | 持久化学习循环简化；未真机 KAD notes |
| P1-04 | `i64wire.rs` | 7 | 0x92/0x93/0xA4/0xA9/0xB0 选择与 payload 按源码 pin | legacy 子包 schema 未逐一展开 |
| P1-05 | `kad_keyword.rs` | 9 | get_words、布尔表达式树、publish/search/results、notes 集成按源码 pin | 209 真 eMule 责任区内 key-hex 发布/检索闭环（§0.1.5）；自然 term 公网命中、表达式树/notes、222 aMule 仍未闭合 |
| P1-06 | `declared_unused.rs` | 7 | 0x9C/0x9E/0xA0/0xA1/0xA4 与 Kad1 no-op 逐项核对；纠正 0x30/0x32/0x40 为 send-only；领域 gate 接入 UDP 接收路径 | 生产 daemon 通用 UDP 分发器已接（§0.1.16）；不生成回复、不判 pass |
| P2-01 | `partmet.rs` | 10 | 三种 part.met 版本、gap、未知 tag、64-bit size 按源码 pin | 未接文件 IO；无真 eMule part.met 交换 |
| P2-02 | `throttle.rs` | 6 | 上行 token/credit/sleep、控制包优先、下行延迟、slot limit 按源码 pin | socket 为 trait 边界；未稳态速率 A/B |
| P2-03 | `proxy.rs` | 20 | SOCKS4/4a/5、HTTP CONNECT、错误码与状态机按源码 pin | 未接真实 TCP；无 live proxy 验证 |
| P2-04 | `upnp.rs` | 8 | MiniUPnP/WinServ fallback、40s timeout、LowID 刷新一次、59min 续租按源码 pin | IO 为 trait 边界；无真实网关验证 |
| P2-05 | `categories.rs` | 10 | Category_Struct、自动分类、INI、FT_CATEGORY 按源码 pin | 正则为有界子集；未接文件系统 |
| P2-06 | `preview.rs` | 13 | previewapps.dat、CanPreview、0x90/0x91、frame grab 状态机按源码 pin | 无 ShellExecute/DirectShow；PNG 仅结构检查 |
| P2-07 | `batch_import.rs` | 12 | 多 link、heap sort、StartNextFile、collection 解析按源码 pin | 无 collection 签名验证；未接磁盘 |
| P2-08 | `corrupted.rs` | 11 | MD4+AICH 双哈希冲突、corrupted tag、重取决策按源码 pin | 未接文件 IO/真实 AICH hashset 对拍 |

## P0：公网互操作核心缺口

| ID | 功能 | eMule 源码定位 | ColdRevive 现状 | 1:1 验收点 | 证据要求 |
|---|---|---|---|---|---|
| P0-01 | Server 文件源发现 `0x19 GETSOURCES` / `0x42 FOUNDSOURCES`，混淆变体 `0x23/0x44` | `Opcodes.h:164,184-187`；`ServerSocket.cpp:368-380`；`DownloadQueue.cpp::CheckAndAddSource` | 源码 pin + CLI `get-sources` 接线；真实 server 已回 0x42/0x44，候选未验证 | 请求/应答字节、source count 与 hybrid ID 解析、0x23/0x44 的 userhash/obf 字段、错误包/空结果分支逐项一致 | 单元对拍 + 真实 server 请求同一已索引文件（见 §0.1.1）；仍未验证候选可达 |
| P0-02 | KAD 源发布/搜索完整闭环：`0x44/0x34/0x4B/0x3B`、routing zone、nodes.dat、UDP key、firewall check | `KademliaUDPListener.cpp:189,1094,1187,1286,1409,1438,1588-1676,1855`；`RoutingZone.cpp:87,164,262,449,691,758,808`；`Search.cpp:473-514,1072,1238` | E4 帧修复后已有真 eMule 0.60d 与 222 aMule 的 ACK+反向检索闭环（§0.1.5）；公网 aMule 与路由维护仍未闭合 | 发布/搜索 tag 顺序、0x4B 负载字段、0x3B 结果解码、FIND_VALUE_MORE、UDP key 版本、nodes.dat 读写与 bootstrap 定时器一致 | 真 eMule/aMule ACK + 反向可检索已归档；公网普遍可用仍需独立证据 |
| P0-03 | 低 ID callback：server `0x1C/0x35/0x99/0x9A`、KAD buddy callback、direct UDP `0x94/0x95` | `ServerSocket.cpp:254-355,513,569`；`BaseClient.cpp:1284,1445-1495`；`ClientUDPSocket.cpp:202,227,367`；`ListenSocket.cpp:1479,1515`；`KademliaUDPListener.cpp:1774` | 源码 pin + `CallbackController`；209↔210 受控 relay 双机 LowID 回连已走真 TCP，公网 server 仍无 `0x35/0x36`（§0.1.7） | callback 请求/响应字节、userhash 与 connect options、buddy ping/pong、UDP reask 重试与超时分支一致 | 受控双机 LowID 已归档；KAD buddy / UDP reask 与真 server callback 仍未闭合 |
| P0-04 | Secure identification / RSA：`0x85/0x86/0x87` | `ClientCredits.cpp:330-555`（`VerifyIdent`、`CreateSignature`、`RSAKEYSIZE 384`）；`BaseClient.cpp:1867-2077,2918` | 源码 pin；209↔210 注入密钥双向验签（§0.1.7）；真 eMule `0x85/0x86` 本地验签通过、v2 IP 网络序已修正（§0.1.9） | 384-bit OS CSPRNG keygen、PKCS#8 `cryptkey.dat`、PKCS#1 v1.5 SHA-1、随机 challenge、v2 IP 绑定、IDBADGUY 路径一致 | eMule 侧 credit 持久化/改 IP 后 score 归属同一 userhash 仍未证明 |
| P0-05 | eD2k TCP 混淆（RC4 + DH + 半随机 marker）与 server UDP key 轮换 | `EncryptedStreamSocket.cpp:147,329,378,436,665`；`EncryptedDatagramSocket.cpp:149,288,375,421`；`ServerList.cpp:926`；`Server.cpp:279` | 源码 pin + 三条 CLI 真机路径：client↔client basic（OS RNG）、client↔server DH + 加密 `0x01/0x40`、server UDP key + 加密 `0x90/0x99`（§0.1.8） | marker/key part/MAGICVALUE_SYNC、MD5(userhash+magic+random)、768-bit DH、method/padding、fallback 顺序、UDP 三候选 key 一致 | 生产强制入站握手已本地回环（§0.1.16）；多 server 与真 eMule 强制加密入站场景仍未单独复测；不外推公网普遍可用 |
| P0-06 | 共享目录扫描、后台 hash、hash 库持久化与主动发布 `OP_OFFERFILES 0x15` | `SharedFileList.cpp:412,753,791,1215,1377`；`KnownFile.cpp:348,497,943`；`AICHSyncThread.cpp:48`；`Opcodes.h:161` | 源码 pin + CLI `offer-files`；真实文件扫描/hash、known.met 往返、真实 server 0x15 已观测（见 §0.1.1）；一次登记被独立连接看到、另一次 A/B 未复现 | `.met`/`known.met`/`known2.64` 兼容、单 hash 线程互斥、懒生成 hashset、发布包 tag 顺序一致 | 重启后共享集与 hashset 保持；已知发布登记不稳定，未闭合 |
| P0-07 | 完整上传队列：QueueScore、好友槽、文件优先级、动态槽位、QueueRank | `UploadQueue.cpp:307,388,423,538,693,807,868,1080`；`UploadClient.cpp:144,157,193`；`UploadBandwidthThrottler.cpp:312` | `emule_queue.rs` 源码 pin + `EmuleUploadQueue`；209↔210 真 TCP 上 harness 曾在 legacy `0x5C` 下放 12 B rank 3（§0.1.7，仅 codec 观测）；生产 `serve --emule-queue` 已接管并在受控夹具下按 extended `0x60` 回 12 B rank 1（§0.1.9） | score = 等待秒数 × credit ratio × file-prio 因子、15 分钟 bonus cap、friend slot `0x0FFFFFFF`、LowID offline=0、动态 slot 公式一致 | 真 eMule 排队位置与本项目计算值逐项对拍 |
| P0-08 | >4 GiB：I64 包 `0xA1/0xA2/0xA3`、FileIdentifier `0xA9/0xB0`、64-bit tag | `Opcodes.h:277-286`；`ListenSocket.cpp:544-584,930-1128`；`PartFile.cpp` | `i64wire.rs` 源码 pin + 真实 TCP 稀疏文件 `0xA3→0xA2`，偏移 4 GiB+4096 落地 SHA-256 一致（§0.1.9） | 64-bit offset 字节序、FileIdentifier(MD4+size+AICH)、multipacket 嵌套与边界一致 | 接入生产下载/上传状态机；>4 GiB 真机双向传输 |
| P0-09 | server.met 自动更新、dynIP、UDP global search `0x98/0x92/0x90`、Search More `0x21`、UDP ping/UDP key | `ServerList.cpp:66,104,128,258,599,778,926`；`ServerSocket.cpp:71,206-233,408,475`；`UDPSocket.cpp:224,314,420,432,557`；`SearchResultsWnd.cpp:271-311,1278` | 源码 pin + CLI `udp-server`；真实 server UDP 0x97/0x99 与版本自动选择已观测（见 §0.1.1）；server.met 自动更新/dynIP/0x21 仍未闭合 | server.met v0x0E/0x0F tags、dynIP 解析、UDP 三 opcode 选择、challenge、0x21 最多 5 次一致 | 多 server 真机搜索，归档结果数与解析树 |

## P1：协议完整性与来源管理

| ID | 功能 | eMule 源码定位 | ColdRevive 现状 | 1:1 验收点 | 证据要求 |
|---|---|---|---|---|---|
| P1-01 | 远端共享文件浏览 `0x4A/0x4B`、`0x5D/0x5F`、`0x5E/0x60`、`0x61` | `Opcodes.h:215-236`；`SharedFileList.cpp` | 源码 pin + CLI `shared-browse` 接线；真 eMule 0.60d 三臂观测（见 §0.1.1）；生产 `serve --shared-browse` 已按源码 pin 应答三 opcode（见 §0.1.11） | 目录字符串编码、共享文件 tag 集、pseudo-dir、denied answer 一致 | 真 eMule 单向浏览已对拍；反向由本项目受控 TCP 探针对生产 serve 验证两臂线格式，**真 eMule/aMule GUI 主动浏览我方仍未闭合** |
| P1-02 | A4AF / source swap、URL source 解析（含 hostname） | `DownloadQueue.cpp:267,285,297-302,460,547,1531`；`BaseClient.cpp:1596,1851` | 源码 pin `a4af.rs` + `compat a4af-live swap-probe`：真实 OS 解析 + 同源 `Reused → SwapTo → apply_swap`（见 §0.1.12） | A4AF 触发条件、source 复用排序、URL host resolve 流程一致 | 未接生产下载调度；多文件同源真机下载仍未闭合 |
| P1-03 | 文件评论、评分、KAD notes | `KnownFile.cpp:171,1198,1211`；`SearchFile.cpp:205-215,319`；`CommentDialog*.cpp`；`FT_FILECOMMENT 0xF6`、`FT_FILERATING 0xF7` | 源码 pin `comments.rs`；`compat comments-live notes-probe` 对真 eMule 完成 `0x45` STORENOTES ACK 与 `0x35→0x3B` 读回，note tag 解码后 `aggregate_notes` 得 `has_comment=true`/`rated_count=1`/`user_rating=Good`（§0.1.13） | rating 打包（HIBYTE=percent, LOBYTE=average）、spam threshold、notes tag 顺序一致 | 真机发布/读取已归档；eMule GUI 写入评论/评分、持久化学习循环与公网 KAD notes 仍未闭合 |
| P1-04 | Multipacket 批处理 `0x92/0x93/0xA4/0xA9/0xB0` | `Opcodes.h:262-263,280,285-286`；`ListenSocket.cpp:930-1128` | 未实现 | 多包长度、FileIdentifier 复用、deprecated 兼容路径一致 | 真 eMule 批量请求/应答 |
| P1-05 | KAD keyword publish/search 完整表达式树与 notes | `Search.cpp:473,1372`；`SearchManager.cpp:116,245,274,454`；`Indexed.cpp::SendValidKeywordResult`；`KademliaUDPListener.cpp:1060,1147,1187` | 部分：FR-24 有双轨发布与关键词搜索证据；209 真 eMule 责任区内 key-hex 闭环已归档（§0.1.5），自然 term/表达式树/notes 仍未闭合 | GetWords 切词、布尔表达式树、UDP key、STOREFILE/STORENOTES、CKeyEntry 匹配一致 | 真 eMule 关键词检索结果对拍（key 覆盖臂）；公网自然 term 命中仍需独立证据 |
| P1-06 | 安全相关 declared-but-unused 操作码处理策略（`0x9C/0x9E/0xA0/0xA1/0xA4`） | `Opcodes.h`；`KademliaUDPListener.cpp:396-408` | 源码 pin + `dispatch_inbound` gate；`udp-server stat|search` 与 live probe 真实 UDP 观测（§0.1.14） | 与 eMule 一样：声明但不处理，不得擅自扩展语义 | 源码 diff 表 + 三臂真实 UDP 报告；生产 daemon 通用分发器已接（§0.1.16），仍不生成回复、不判 pass |

## P2：本地健壮性与 UX

| ID | 功能 | eMule 源码定位 | ColdRevive 现状 | 1:1 验收点 | 证据要求 |
|---|---|---|---|---|---|
| P2-01 | `.part.met` / `.met` 元数据、gap list、断点续传、不完整文件共享 | `PartFile.cpp:391,720,1190,1512,2711,3116`；`Opcodes.h` `PARTFILE_VERSION*` | 未实现 | 三种 part.met 版本、gap tag `FT_GAPSTART/FT_GAPEND`、原子保存+`.bak`、完成重命名一致 | 重启续传 + 真 eMule 从未完成文件取片 |
| P2-02 | kB/s 带宽限速（上行 token/credit、下行延迟） | `UploadBandwidthThrottler.cpp:137,210,312`；`DownloadQueue.cpp:355-357` | 部分：KAD pps 与 in-flight window，不是带宽限速 | 上行轮询/睡眠算法、控制包优先、下行统一延迟一致 | 稳态速率与 eMule 同参数对拍 |
| P2-03 | eD2k proxy：SOCKS4/4a/5、HTTP CONNECT 与 basic auth | `AsyncProxySocketLayer.cpp:206-234,250,799`；`EMSocket.cpp:144-160` | 未实现；BT SOCKS5 不可外推 | greeting/auth/CONNECT 字节、认证失败分支、overlapped send 禁用一致 | 各 proxy 类型真机连接 |
| P2-04 | eD2k UPnP：MiniUPnP/Windows COM 双实现、端口映射与续租 | `EmuleDlg.cpp:3430-3516`；`UPnPImplWrapper.cpp`；`UPnPImplMiniLib.cpp:147,163`；`UPnPImplWinServ.cpp:278,521,811` | 未实现；通用 cr-nat UPnP 只覆盖 wake/BT | 双实现 fallback、40s timeout、LowID 后刷新一次一致 | 真网关映射与 LowID→HighID |
| P2-05 | 分类、自动分类、优先级、路径规则 | `Preferences.h:114`；`CatDialog.cpp`；`DownloadQueue.cpp:1129-1265`；`PartFile.cpp:4556,4635,5174` | 未实现 | `Category_Struct` 字段、regexp/filter、FT_CATEGORY 持久化一致 | 配置往返与下载落盘路径对拍 |
| P2-06 | 预览：不完整文件预览、外部应用映射、archive/frame grab | `Preview.cpp:44,145,256,266,350,365,384`；`PartFile.cpp:3560,3587,5086,5109`；`Opcodes.h:0x90/0x91` | 未实现 | `previewapps.dat` 格式、OP_REQUESTPREVIEW/ANSWER 字节、CanPreview 条件一致 | 真 eMule 预览请求/应答 |
| P2-07 | 多文件批量导入与队列优先级 | `ED2kLinkDlg.cpp:126,183`；`DownloadQueue.cpp:226,311,952`；`PartFileConvert.cpp`；`Collection.cpp` | 未实现 | 多 link 循环、StartNextFile 规则、集合文件解析一致 | 批量 link 导入真机 |
| P2-08 | 完成文件 hash 复核与损坏部件处理 | `PartFile.cpp:2586,2711,3038,3176,3260,4132`；`KnownFile.cpp:943-1032` | 部分：最终 ed2k_hash 与 hashset 校验已有，缺 eMule 双哈希一致性判定与 corrupted part 标记 | MD4+AICH 双校验、corrupted part tag、后台重取流程一致 | 注入损坏块后真机恢复 |

## 逐项开发门禁

1. 每项实现前：在 `docs/04-protocol/PROTO.md` 增补 eMule 源码 pin 表（文件、函数、操作码、字节格式）。
2. 实现中：单元测试必须包含 eMule 源码中的边界条件；禁止仅用“自己能解析自己”的回环测试。
3. 实现后：真机对拍使用真 eMule 0.60d 或 aMule，证据归档到 `tests/ARCHIVE/evidence/` 或 `tests/e2e/w25-daemon/reports/`。
4. 每次归档运行 `scripts/archive_test_run.py`，`tests/ARCHIVE/evidence/.gitattributes` 登记 `-text`。
5. 不得改动 G4、R-02、六字段门禁；新功能只增加观测与诊断，不自动 pass。
