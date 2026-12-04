---
doc_id: DOC-09
title: 协议规范（PROTO）
category: 协议
version: 2.26
status: 待评审
owner: 架构组 / 内核组
updated: 2026-12-04
---

# 协议规范（PROTO）

> 编号 DOC-09 · 版本 2.26 · 状态 待评审 · 责任人 架构组 / 内核组 · 更新 2026-12-04
> **本协议是私有控制面契约**。数据面 100% 使用标准 BT / eD2K 协议，不受本文约束。
> 任何字段变更必须递增 `PROTOCOL_VERSION` 并新增 [ADR](../02-architecture/adr/README.md)，禁止静默修改。
> **v2.1 只修正 §1/§2 的 eMule KAD 集成映射（外部协议映射）**，§3 私有唤醒报文的字段一字未改，
> 故 `PROTOCOL_VERSION` 保持 1、T0 golden files 不变；依据见 [§2.0](#20-kad-集成映射基线2026-11-09-源码核实)。
> **v2.3 修正 KAD tag 帧头（§2.0 末条）**：aMule 的 Kad 路径用 `CFileDataIO::ReadTag`，
> 名字恒为 `u16 长度 + 字节`，且不认 `TAGTYPE_STR1..STR22` 与 `TAGTYPE_BLOB`；按 ed2k/met
> 的 `[type|0x80][name:1]` 编码会被整包拒绝。源码核实 + 局域网真实 aMule 实测，见 v2.4.26。
> **v2.4 新增双轨 Key（[ADR-011](../02-architecture/adr/ADR-011-ed2k-interop.md)）**：兼容轨的关键词 Key
> 是 `MD4(UTF8(term))`，**不加命名空间前缀**；私有轨仍用 §1 的 `Keyword_Key`。只改 §1/§2 的外部
> KAD 集成映射，§3 `WAKEUP_REQ` 字段一字未动，故 `PROTOCOL_VERSION` 保持 1、T0 golden 不变。
> **v2.5 补齐 L2 的源字典与 eD2k TCP 数据面映射（§2.2）**：`0x44` / `0x34` 载荷、标准
> eD2k 客户端间 TCP 报文序列，并**更正 `Emule_File_Key` 的分块边界规则**（aMule 用 Red 变体）。
> 仍只改 §1/§2 的外部协议映射，§3 私有唤醒字段一字未动，`PROTOCOL_VERSION = 1` 与 T0 golden 不变。
> **v2.6 只追加实测行为备注（§2.2.2 末）**：`OP_REQUESTPARTS` 会被重复请求、搜索前必须先 bootstrap
> （`0x01`→`0x09` 才能让 `0x33` 有应答）、`OP_HASHSETREQUEST` 仅在 ≥ `PARTSIZE` 时触发。
> 协议帧与字段**一个字没改**，`PROTOCOL_VERSION = 1` 与 T0 golden 不变。
> **v2.8 只记实现接线，不改外部协议字节**：§2.2.1 已 pin 的 `0x44` / `0x34` 从 codec 自检接到
> `coldrevive-ed2k publish-source/search-source`；[§2.2.2](#222-ed2k-tcp-数据面) 补记
> `OP_COMPRESSEDPART (0x40)` 双向支持、裸 `ed2k://` 下载与 0x51/0x52 hashset 对已收字节的校验。
> 仍只动实现说明，`PROTOCOL_VERSION = 1`、`§3` 私有字段与 T0 golden 不变。
> **v2.9 只追加实现依据，不改外部协议字节**：以 209 上运行的 eMule 0.60d 对应源码
> （`irwir/eMule` @ `033762b`）逐字节 pin 后，生产 crate 已补 AICH `0x9B/0x9C`、
> SX2 v4 `0x83/0x84`、本地 credit 评分/队列排序，以及 LoginServer `0x01/0x40` 与
> 关键词搜索 `0x16/0x33`（§2.2.5）。
> **v2.11 追加 P0-P2 源码 pin 索引，不改外部协议字节**：按所有者 2026-12-03 决定，
> ADR-011 L2 对 RSA、TCP 混淆、>4 GiB I64、server 源发现的排除已解除；`cr-ed2k` 新增
> 22 个逐项模块，覆盖 `0x19/0x23/0x42/0x44`、server.met/UDP search、callback、RSA、
> 混淆、`OP_OFFERFILES`、完整上传队列、I64/FileIdentifier、KAD 源与关键词闭环、
> shared browse、A4AF、notes、part.met、限速、proxy、UPnP、分类、预览、批量导入与
> corrupted part。逐项源码定位与“源码 pin 模块完成≠socket 集成/真机闭环”的边界见
> `docs/06-plan/ED2K-EMULE-GAP-CHECKLIST-2026-12-03.md`。`PROTOCOL_VERSION = 1`、
> `§3` 私有字段与 T0 golden 不变。
> **v2.15 修正 §2.2.1 的实现帧头与实测边界，不改外部协议字节**：生产 CLI 的 KAD 源发布/检索
> 曾误套 eD2k TCP `<0xE3><len32><opcode>`，现统一为 KAD UDP `<0xE4><opcode>`；真 eMule 0.60d
> 与 222 aMule 已取得 `0x4B` ACK + 反向 `0x3B` 命中，aMule 回显源 IP tag 名为 `0xFE`。
> 公网 aMule 仍无 ACK，`PROTOCOL_VERSION = 1`、`§3` 私有字段与 T0 golden 不变。
> **v2.17 只追加 P0-03/P0-04/P0-07 的跨机真实 socket 观测，不改外部协议字节**：
> `0x1C` 负载是目标客户端 ID，extended `0x35` 为 23 B；209↔210 受控 relay 上 B 解析连接提示
> 后真实 TCP 回连并完成 `0x01/0x4C`。`0x87/0x85/0x86` 双向验签与 12 B `0x5C` QueueRank
> 也走了真实跨机 socket；前者的 RSA 密钥为注入向量，后者上传端为受控实现。
> 公网 server 重采仍无 `0x35/0x36`，不能写成公网 callback 可用；`PROTOCOL_VERSION = 1`、
> `§3` 私有字段与 T0 golden 不变。
> **v2.18 补齐 client↔server 混淆的密钥生成与 UDP server 混淆观测，不改外部协议字节**：
> 128-bit DH 指数由 OS CSPRNG 生成，`S=(g^b)^a mod dh768_p`；真 server 上加密 `0x01/0x40`
> 闭环。`0x97` 的 `udp_key` 与 `ST_UDPPORTOBFUSCATION` 已用于加密 v3/0x90 并解密 0x99。
> 仍只记录单一 server / 单一 LAN eMule 观测，不外推公网普遍可用；`PROTOCOL_VERSION = 1`、
> `§3` 私有字段与 T0 golden 不变。
> **v2.19 只追加 P0-04/P0-07/P0-08 的运行时观测，不改外部协议字节**：
> secure ident 的 v2 IP 字段按 eMule 的「uint32 网络序 + `PokeUInt32`」写法修正为
> 地址八字节原序（`192.168.1.210` → `c0 a8 01 d2`），真 eMule 的 `0x86` 在本地验签通过；
> 生产 `serve --emule-queue` 已用 `EmuleUploadQueue` 并在受控夹具下回 12 B `0x60` rank 1；
> `0xA3/0xA2` I64 路径在 5 GiB 稀疏文件上跨 `0xffffffff` 完成真实 TCP 传输与落地校验。
> 三项都只记录观测，不是 pass，也没有接入全部生产状态机；`PROTOCOL_VERSION = 1`、
> `§3` 私有字段与 T0 golden 不变。
> **v2.25 只追加 P0-03/P0-04/P1-01 定向观测，不改外部协议字节**：真 server 在
> 209 HighID 与 210 LowID 两臂的 `0x1C` 后仍只回 `0x34/0x38`，210 无 UDP callback；
> `secure-ident-live emule-probe --request-file` 在验签后发 `0x48`，真 eMule 回
> `0x55 len=0` 后超时，`clients.met` 与日志无 credit 持久化证据；GUI `MP_SHOWLIST`
> 命令可送达 eMule 客户端列表，但编排连接先被关闭，未见 `0x4A/0x5D/0x5E`。
> `PROTOCOL_VERSION = 1`、`§3` 私有字段与 T0 golden 不变。
> **v2.26 只追加两项生产接线说明，不改外部协议字节**：`coldrevived` 通用 UDP
> 收包循环已对二进制 `0xE3`/`0xE4` 帧调用按域 `dispatch_inbound`，只静默丢弃
> 源码表声明未使用/只发不收的 opcode；生产 `serve --require-obfuscation` 在
> 任何 eD2k 帧前完成 768-bit DH 服务端握手并对后续帧 RC4 收发。两者都有本地
> 真实 socket 测试，均不是 pass 证据；真 eMule 强制入站与多 server 未复测。
> `PROTOCOL_VERSION = 1`、`§3` 私有字段与 T0 golden 不变。
> **v2.13 只追加三项 CLI 接线说明，不改外部协议字节**：`server_sources` 与
> `shared_browse` 已接入 `coldrevive-ed2k get-sources` / `shared-browse`，
> 分别在真实公网 server 与 209 真 eMule 0.60d 上收到对应 opcode 的真实应答；
> 候选/列表是 peer 声称，未验证可达，不判 pass（§2.2.5）。
> **v2.14 只追加统一 CLI 诊断入口，不改外部协议字节**：剩余 17 个源码 pin 模块经
> `coldrevive-ed2k compat <模块> ...` 调用各自公开 API 做编解码/状态机/本地 IO/
> 显式目标网络观测（DOC-49 §0.1.2）。本版新增的观测不替换运行时状态机，不产生
> 新判据；`PROTOCOL_VERSION = 1`、`§3` 私有字段与 T0 golden 仍不变。

## 1. 命名空间与常量

```
NAMESPACE_PREFIX = "ColdRevive_V1:"     # 只作用于本地哈希输入，线上不可见
KAD_ID_LEN       = 16                   # 128 bit，eMule KAD ID 空间（不是 SHA-1 的 160 bit）
KAD_ID(x)        = x[0..16]             # 暂定截断规则，待 ADR 定稿，见 §2.0
Target_Key       = KAD_ID(SHA1(NAMESPACE_PREFIX + file_hash))
Keyword_Key      = KAD_ID(SHA1(NAMESPACE_PREFIX + "kw:" + normalized_term))
Emule_Keyword_Key = MD4(UTF8(normalized_term))  # 无前缀，eMule 关键词字典（ADR-011 兼容轨）
Emule_File_Key    = ed2k_hash                  # MD4 over 9.28 MB 分块哈希，必须由真实内容导出；
                                             # 分块整数倍边界按 aMule Red 规则补空分块，见 §2.2.3
Node_Descriptor  = { ip, wake_port, bt_port, proto_flags, infohash_prefix,
                     version, timestamp, signature }   # 发布时编码为 KAD Tag 列表
PROTOCOL_VERSION = 1                    # 私有控制面版本，本次不变
```

> 版本前缀写进 Key，未来协议不兼容时可通过 `V2` 平滑隔离，不污染旧索引。
> **前缀不是线上字符串**：公共节点只看到 128-bit ID，「命名空间隔离」由哈希输入实现，
> 不能假设节点会识别或拒绝 `ColdRevive_V1:` 字面量（§2.0）。
> `node_secret_seed` 为节点本地随机种子，仅用于 Challenge-Response 签名，不参与跨节点身份体系。
>
> **兼容轨与私有轨是两套哈希，不得复用函数**（源码依据：`Kademlia.cpp::KadGetKeywordHash`
> 用 `CryptoPP::Weak::MD4` 对 `unicode2UTF8(term)` 求摘要，`CUInt128::SetValueBE` 写入；
> `UInt128.cpp::ToByteArray` 是其逆运算，故线上 16 字节即 MD4 摘要原值）。该函数**不做**小写化、
> trim 或 Unicode 归一化，归一化由调用方负责。兼容轨 `fileID` 必须是真实 `ed2k_hash`，
> 否则旧客户端搜到的是永远下不动的死条目；双轨发布使发布量翻倍，须按 [RISK R-02](../05-quality/RISK.md) 复审。

## 2. KAD 发布 / 查询规范

### 2.0 KAD 集成映射基线（2026-11-09 源码核实）

固定依据：aMule `master` @ `6a1105634d81242a581a0f36a7e00379b12a83f3`。逐条出处与探针实现见
[tests/spikes/s2/kad-mini/README.md](../../tests/spikes/s2/kad-mini/README.md) 与
[S2 排期](../../tests/spikes/s2/PLAN.md)。**不引用二手资料的 opcode 表**（核查中发现
DeepWiki 把 `PUBLISH_KEY_REQ` 误记为 `0x35`，源码中 `0x35` 实为 `SEARCH_NOTES_REQ`）。

| 设计文档旧表述 | 真实 eMule Kademlia v2 | 本规范采用 |
| :--- | :--- | :--- |
| `FIND_VALUE` | **无此操作**。关键词查询是 `KADEMLIA2_SEARCH_KEY_REQ (0x33)` → `KADEMLIA2_SEARCH_RES (0x3B)` | 全文以 `SEARCH_KEY` 取代 `FIND_VALUE` |
| `Target_Key = SHA1(...)` | KAD ID 空间 **128-bit**，帧头 `0xE4`，Kademlia2 版本 `0x08` | `SHA1` 前 16 字节；截断规则待 ADR 定稿 |
| KAD = 通用 KV | `PUBLISH_KEY_REQ (0x43)` 存的是 `(fileID/sourceID, Tag 列表)` | `Node_Descriptor` 编码为命名空间 Tag |
| 前缀可线上识别 | 线上只有 128-bit ID | 隔离 = 不同哈希空间不互相覆盖 |
| 发布到 bootstrap 即可 | `Process2PublishKeyRequest` 有 `SEARCHTOLERANCE = 2^24`，越界**静默丢弃** | 发布前必须 `KADEMLIA2_REQ/RES (0x21/0x29)` 多跳迭代收敛 |
| 查询必有响应 | **索引里没有该 Key 时不回应**：`CIndexed::SendValidKeywordResult` 整个响应构造都在 `if (m_Keyword_map.find(keyID) != end())` 内，miss 只走末尾的 `Clean()` | 客户端必须把 `SEARCH_RES` 超时视为「无结果」，且**不可区分**「无人持有」与「对方不服务」；查询需多目标冗余 |
| 发布必有响应 | **三条静默丢弃**：① 对端自身 UDP firewalled（`IsFirewalledUDP(true)` → `return`，**无 LAN 豁免**）② `top_chunk(对端 KadID, Key) > SEARCHTOLERANCE`（LAN 源地址豁免）③ entry 构造里 `ReadTag` 抛异常，被 `catch(...) { delete entry; throw; }` 原样抛出，`PUBLISH_RES` 那一行永远到不了 | 发布只能发往「距离在区内」的节点，且必须多目标扇出；tag 帧头必须按 Kad 格式编码（下条），否则任何节点都不会回包 |
| Tag 编码 `type[\|0x80] + name + value` | Kad 路径是 `type + u16(name_len) + name + value`，数值名字就是长度 1 的字符串（`TAG_FILENAME = wxT("\x01")`）；`ReadTag` 的 switch 里没有 `STRn` / `BLOB`，命中 default 即 `throw` | 所有字符串一律 `TAGTYPE_STRING (0x02)`，禁止 `STRn`；`0x80` 短名形式只属于 ed2k/met 的 `CTag::CTag`，Kad 上无效 |
| 索引操作需先 `HELLO` 互认 | **不成立**（v2.4.22 源码核实）：`Process2SearchKeyRequest` / `Process2PublishKeyRequest` 均不查询路由表、不校验发送方是否为已知 contact | `HELLO` 是可选的 receiver-key/路由表注入手段，不是索引操作的准入条件；`--hello` 显式开启，默认仍跳过 |
| 响应都是明文 `0xE4` | >200 字节的响应改用 `0xE5` + zlib 压缩帧；`HELLO_RES` 对 kadVersion ≥ 6 可能 RC4 混淆 | 客户端须能分类 `0xE4` / `0xE5` / 非 KAD 帧，并分开计数 |

> **tag 帧头是第三条静默路径，也是最容易自证清白的一条**：`Process2PublishKeyRequest`
> 把 entry 构造整个包在 `try/catch(...)` 里，`ReadTag` 一抛就把异常原样抛出去，
> 对端看到的是「完全无响应」，与「无人持有」「对端 firewalled」在线上不可区分。
> 本项目五轮公网 PUBLISH 全部 0 回应，正是这条路径造成的——离线"逐字节自洽"当时对照的是
> `CTag::CTag(CFileDataIO&, bool)`（`.met` 路径），而不是 Kad 路径的 `CFileDataIO::ReadTag`，
> 于是编码器验证编码器，自己给自己发了合格证。详见 [PLAN §19](../../tests/spikes/s2/PLAN.md)。

`sender/receiver UDP key` 的作用是**反 IP 欺骗与标记联系人已验证**，不是「明文包一律丢弃」的加密门禁：
`ClientUDPSocket.cpp` 对首字节 `0xE4` 直接放行，`PacketTracking.cpp` 的 key 只影响洪泛计数/封禁与
`HELLO` 三次握手，不是索引请求的准入条件。该 key 形如 `(m_key, m_ip)` 且 `GetKeyValue(myIP)` 仅在
`myIP == m_ip` 时返回，**绑定原机器可见 IP，不可从 `nodes.dat` 复制到别的主机使用**。
v2.4.107 起 `cr-kad::kad_obfuscate` 实现 aMule try-0（对方 KadID）/ try-2（对方 verify key）
RC4 信封、`udp_verify_key(kad_udp_key, 对端可见 IP)` 派生与 `HELLO_REQ/RES/RES_ACK` 三次握手；
`coldrevive-ed2k search --hello [--hello-try2] --peer-udp-key <u32> --our-public-ip <ip>` 可显式启用。
**实测校正**：aMule KAD 混淆的 KadID key base 是线上 16 字节原序（不是逐 4 字节反转），
try-2 key base 用 `PokeUInt32` 的主机小端字节，只有 crypt header 里的 verify key 是 BE。
`BOOTSTRAP` / `0x21` 问路仍保持明文（实测可应答）；索引帧是否混淆按目标能力选择。
**HELLO_REQ 生产约束（v2.4.213 真机校正）**：`HELLO_REQ` 的 `<tcp u16>` 必须是非零且与该节点对外公布的
TCP 端口一致；同时不得在该请求里置 `TAG_KADMISCOPTIONS=0x04`（REQUEST_ACK）。aMule 2.3.3
`Process2HelloRequest → AddContact2(..., outRequestsACK=NULL)` 会对该 bit 执行 `wxFAIL`
（`KademliaUDPListener.cpp:AddContact2:410`），而 `HELLO_RES` 路径传入非 NULL 时可以合法请求 ACK。
生产 CLI 修复后 222/119 的断言计数归零，222 aMule 关键词 `0x43/0x33` 闭环；119 仍为 firewalled
负面观测，不得外推公网普遍可用。

| 项 | 规定 |
| :--- | :--- |
| Key | **双轨**：兼容轨 `Emule_Keyword_Key`（无前缀 MD4）+ 私有轨 §1 命名空间 Key；见 §1 与 [ADR-011](../02-architecture/adr/ADR-011-ed2k-interop.md) |
| Value | **仅轻量节点描述符**（IP、端口、协议标识、InfoHash 前缀、时间戳、签名），编码为 KAD Tag 列表；**不存放 `.torrent` 本体**（[ADR-006](../02-architecture/adr/ADR-006-metadata-distribution.md)） |
| 发布流程 | `BOOTSTRAP_REQ/RES` → `KADEMLIA2_REQ/RES` 迭代收敛 → `PUBLISH_KEY_REQ/RES`；查询为 `SEARCH_KEY_REQ/RES` |
| 元数据获取 | 唤醒响应返回 `torrent_url`（本机 HTTP `/torrent/<infohash>`），或使用 magnet 的 `xs=` 参数 |
| 发布频率 | TTL 30 min 续期；产品侧全量启动分批限速 20/s（[ADR-001](../02-architecture/adr/ADR-001-kad-network.md)）。**M0 实网实验另按 G0 确认的 0.2 包/秒执行**，二者不可混淆 |
| 关键词上限 | 每文件 ≤ 8 个 Key，避免 KAD 存储与查询负担 |
| 撤销 | 文件移出共享目录时发布 `TOMBSTONE` 并等待 TTL 自然过期 |
| 结果处理 | 去重 → 黑名单过滤 → 信誉排序 → 上限 200 条 → 逐条尝试唤醒 |

### 2.1 查询与降级顺序

1. 关键词 → 私有轨多个 `Keyword_Key` **与**兼容轨 `Emule_Keyword_Key` → KAD `SEARCH_KEY_REQ` 迭代查找，两轨结果合并去重
2. 精确 `Target_Key` 查询（已知 `file_hash` 时）
3. 无结果 → Mainline DHT 按 InfoHash 精确查
4. 仍无结果 → 可选 Tracker announce
5. 最后回退本地索引（自建节点自查）

> KAD 关键词为**精确哈希匹配**，不支持通配符；分词与模糊重排策略见 [FLOWS §2](../03-design/FLOWS.md)。
> 兼容轨结果转标准 `ed2k://|file|<name>|<size>|<hash>|/` 链接并可交由任意旧客户端下载（FR-24）；
> 自有客户端另用私有轨拿唤醒端口与 BT 通道。

### 2.2 L2 互操作映射基线（2026-11-11 源码核实，ADR-011）

固定依据仍是 aMule `master` @ `6a1105634d81242a581a0f36a7e00379b12a83f3`。
探针实现与实测见 [tests/spikes/s2/ed2k-mini/README.md](../../tests/spikes/s2/ed2k-mini/README.md)、
[kad-mini README](../../tests/spikes/s2/kad-mini/README.md) 与 [S2 PLAN §23](../../tests/spikes/s2/PLAN.md)。
本节全部是**外部协议映射**，不新增私有报文。

#### 2.2.1 源字典：`PUBLISH_SOURCE_REQ (0x44)` 与 `SEARCH_SOURCE_REQ (0x34)`

关键词条目（`0x43`）只让旧客户端**搜到**文件；要能**下载**，同一 `fileID` 还必须在
KAD 源字典里有源条目。两者是两笔独立发布，缺一不可。

```
PUBLISH_SOURCE_REQ (0x44) = <fileID 16><sourceID 16><tagcount u8><Kad ReadTag tags...>
SEARCH_SOURCE_REQ  (0x34) = <fileID 16><startPosition u16><fileSize u64>
PUBLISH_RES        (0x4B) = <fileID 16><load u8>
SEARCH_RES         (0x3B) = <senderID 16><target 16><count u16>[<answer 16><tagcount u8><tags>]*  # 与 §2.0 同构
```

| 约束 | 源码依据 | 违反后果 |
| :--- | :--- | :--- |
| 载荷**没有** `u16` 条目数，只带**一个**源 | `KademliaUDPListener.cpp::SendPublishSourcePacket` 只写 `WriteUInt128(targetID)` + `WriteUInt128(contactID)` + `WriteTagPtrList(tags)`；`Process2PublishSourceRequest` 相应地只读两个 ID | 解析错位，整包丢弃 |
| tag 数是 **1 字节**，不是 `0x43` 里的 2 字节 | `CFileDataIO::WriteTagPtrList` 写 `WriteUInt8(count)`；处理器 `uint32 tags = bio.ReadUInt8()` | 同上 |
| `SEARCHTOLERANCE` 校验用 **`fileID`**（不是 keyword key） | `distance = GetKadID() ^ file; if (distance.Get32BitChunk(0) > SEARCHTOLERANCE && !IsLanIP(ip)) return;` | 发错节点，静默丢弃 |
| 必须有 `TAG_SOURCETYPE (0xFF)` tag | 处理器只在命中该 tag 时置 `m_bSource = true`；否则 `delete entry`，**不回 `PUBLISH_RES`** | 无响应，与 firewalled / 越界不可区分 |
| 源 IP / UDP 端口取自 **UDP 报头**，不由 tag 提供 | `entry->m_uIP = ip; entry->m_uUDPport = port;`；命中 `TAG_SOURCETYPE` 时接收方自行补 `TAG_SOURCEIP` | 伪造 tag 无效 |
| `CIndexed::AddSources` 还要 `TCPport != 0 && UDPport != 0 && tagcount != 0` | `Indexed.cpp::AddSources` | 静默拒绝 |
| `0x34` 的 `startPosition` 按 `& 0x7FFF` 掩码 | `Process2SearchSourceRequest` | 高位被解释为分页 |

> **v2.15 生产接线**：`coldrevive-ed2k publish-source --file … --tcp-port … --bootstrap ip:port --public`
> 与 `coldrevive-ed2k search-source (--link … | --file …) --bootstrap … --public` 已真发 `0x44` / `0x34`
> 并收 `0x4B` / `0x3B`；tag 集由 `cr_ed2k::codecs::source_exchange::highid_source_tags` 生成。
> **帧头必须是 KAD UDP `<0xE4><opcode>`，不是 eD2k TCP `<0xE3><len32><opcode>`**；2026-12-04
> 修复误套 E3 帧后，209 真 eMule 0.60d 与 222 真 aMule 均完成 PUBLISH_RES ACK + 反向 `0x3B` 命中，
> `source_id` 与发布时声明的 sourceID 一致。aMule 回显的源 IP tag 名实测为 `TAG_SOURCEIP=0xFE`
> （u32 十进制 IP），`candidate_host` 由该 tag + `TAG_SOURCEPORT=0xFD` 拼出，缺失才退回观测节点 IP；
> 仍是**未验证可下载候选**。119 公网 aMule 仍无 ACK，不外推公网普遍可用，六字段门禁不变。

非防火墙（HighID）源的标准 tag 集（`Search.cpp` case `STOREFILE` 的 `!IsFirewalled()` 分支）：
`TAG_SOURCETYPE=1`、`TAG_SOURCEPORT (0xFD)=TCP 端口`、
`TAG_SOURCEUPORT (0xFC)=KAD UDP 端口`、`TAG_FILESIZE (0x02)`、`TAG_ENCRYPTION (0xF3)=0`。
全部按 §2.0 末条的 Kad `ReadTag` 格式编码。

#### 2.2.2 eD2k 客户端间 TCP 数据面

| 项 | 规定 |
| :--- | :--- |
| 帧头 | `<protocol u8><packetlength u32 LE><opcode u8><payload>`；`packetlength = 1 + payload.len()`（`OtherStructs.h::Header_Struct` / `Packet.cpp::GetPacketSizeFromHeader`） |
| 协议字节 | `0xE3` 标准 eDonkey、`0xC5` 扩展 eMule、`0xD4` 压缩帧（`Protocols.h`） |
| 握手 | `OP_HELLO (0x01)` → `OP_HELLOANSWER (0x4C)`。`HELLO` 载荷 = `<0x10><userhash 16><clientID u32><port u16><tagcount u32><tags><serverIP u32><serverPort u16>`；`HELLOANSWER` **没有**开头的 `0x10`（`BaseClient.cpp::SendHelloPacket` / `SendHelloAnswer` / `ProcessHelloPacket`） |
| 握手 tag | `CTag::CTag(CFileDataIO&)` 接受 `[type|0x80][name:1]` 与 `[type][u16 name_len][name]` 两种；`CTag::WriteTagToFile` → `CFileDataIO::WriteTag` 实际写后者，即**与 KAD `ReadTag` 相同的布局**。KAD 路径禁用紧凑形式，反之 eD2k 路径可读两种 |
| 文件请求 | `OP_REQUESTFILENAME (0x58) <hash 16>` → `OP_REQFILENAMEANSWER (0x59) <hash 16><u16 name_len><name>`。未知 fileID 时 `0x58` **静默 break**（`ClientTCPSocket.cpp:392`）；`OP_SETREQFILEID (0x4F)` 才回 `OP_FILEREQANSNOFIL (0x48)` |
| hashset | 文件 ≥ `PARTSIZE` 时 `OP_HASHSETREQUEST (0x51)` → `OP_HASHSETANSWER (0x52) = <hash 16><count u16><partHash*16>` |
| 上传队列 | `OP_STARTUPLOADREQ (0x54)` → `OP_ACCEPTUPLOADREQ (0x55)` 或 `OP_QUEUERANKING (0xC5/0x60, 恒 12 B)`；旧客户端可能发 `OP_QUEUERANK (0x5C, u32)`，两者都要处理 |
| 分片请求 | `OP_REQUESTPARTS (0x47)` = `<hash 16><start[0..3] u32><end[0..3] u32>`，**先 3 个 start 再 3 个 end，恒 3 组、不足补 0**；不是交错的 `<start,end>` 对（`DownloadClient.cpp::SendBlockRequests` / `UploadClient.cpp::ProcessRequestPartsPacket`） |
| 分片应答 | `OP_SENDINGPART (0x46)` = `<hash 16><start u32><end u32><data[end-start]>`（`UploadDiskIOThread.cpp::CreateNormalPackets`）；`BLOCKSIZE = 184320`、`PARTSIZE = 9728000`（`ed2k/Constants.h`） |
| 收尾 | `OP_END_OF_DOWNLOAD (0x49)` / `OP_CANCELTRANSFER (0x56)` |

> **实现口径（v2.9 更新）**：生产栈做上述标准报文，并已双向支持压缩 `OP_COMPRESSEDPART (0x40)`。
> 裸 `ed2k://` 链接下载由链接提供 fileID，最终字节须再次通过 `ed2k_hash`；0x51/0x52 hashset
> 与已收字节算出的逐块 hash 对账。AICH、SX2 v4 客户端源交换与 credit 计分已按 eMule 0.60d
> 源码实现（§2.2.5）；仍不实现 TCP 混淆、secure identification / RSA 与 >4 GiB I64 分片
> （`0xA2` / `0xA3`）。§2.2.1 的 KAD 源字典已在 `coldrevive-ed2k publish-source/search-source`
> 生产接线，它不是客户端间 source exchange；credit 只做本地账本与队列排序，不冒充 eMule 已验证积分。

> **2026-11-24 的"不猜包"结论已被 v2.9 的有源码依据实现取代（历史保留）**：当时公开资料
> （Kulbak/Bickson §6.2、aMule Wiki `Ed2k_protocol`）只给 `OP_LOGINREQUEST (0x01)` 字段序列，
> tag 细节互相冲突，故拒绝据二手资料接线。2026-12-01 取得 209 上 eMule 0.60d 的同版本源码
> 基线 `irwir/eMule` @ `033762b`，逐条 pin `ServerConnect.cpp` / `Packets.cpp` /
> `ServerSocket.cpp` / `SearchResultsWnd.cpp` / `SearchList.cpp` 后才实现；不是用旧公开资料的
> 冲突字段猜包。`cr-ed2k::codecs` 现在只对 secure identification 明确报 Unsupported。

> **2026-11-20 与真实 aMule 2.3.3 互通的实测补充**（不改协议，只记行为）：
> ① `OP_REQUESTPARTS` **会重复** —— aMule 对已收区间会再发一次同样的 3 组 start/end，
> 所以上传侧 `bytes_sent` **可以大于文件大小**（262144 B 的样本实测 `bytes_sent=339968`）。
> 判「传对了」只能用**对端落地文件 md5**，不能用字节数相等；只有单块文件两者才恰好相等。
> ② `OP_HASHSETREQUEST` 只在文件 ≥ `PARTSIZE` 时才发；< `PARTSIZE` 的样本走不到 hashset 校验，
> 因此「小文件互通成功」不覆盖 hashset 路径。
> ③ 队列：空槽时回 `OP_ACCEPTUPLOADREQ`，**不会**先发 `OP_QUEUERANKING`；
> 本轮实测 `queue_rank_sent` 为空，`OP_QUEUERANKING` 分支未被真实客户端触发过。
> ④ **搜索前必须 bootstrap**：直接发 `KADEMLIA2_SEARCH_KEY_REQ (0x33)` 给 aMuleD 得到
> **零应答**（不是超时，是没有包）；先发 `KADEMLIA2_BOOTSTRAP_REQ (0x01)` 收到
> `BOOTSTRAP_RES (0x09)` 之后，同一条 `0x33` 立即有 `0x3B` 应答。客户端侧实现必须按这个顺序。
> 证据见 [TEST §2.15](../05-quality/TEST.md) 与 [tests/e2e/w25-live](../../tests/e2e/w25-live/README.md)。

#### 2.2.3 `ed2k_hash` 的分块边界规则（**更正 §1**）

`Emule_File_Key` 必须与真实 eMule/aMule 客户端**逐字节一致**，否则旧客户端搜到的是
永远下不动的死条目。文件大小恰为 `PARTSIZE` 整数倍时存在两套互不兼容的算法：

```
size < PARTSIZE           : ed2k_hash = MD4(file)                      # 无 hashset
size >= PARTSIZE          : ed2k_hash = MD4(concat(MD4(each 9.28 MB part)))
size % PARTSIZE == 0      : 额外追加 MD4("") = 31D6CFE0D16AE931B73C59D7E0C089C0   # aMule "Red"
```

aMule 采用 **Red**：`KnownFile.cpp::SetFileSize` 给出样本（1×PARTSIZE 文件的文件哈希
`A72CA8DF7F07154E217C236C89C17619`，哈希表第二项即空分块哈希）；
`ThreadTasks.cpp::CreateNextPartHash` 在 `partLength == PARTSIZE && file.Eof()` 时显式
`push_back(g_emptyMD4Hash)`；`CreateHashFromHashlist` 对整表做 MD4。
即 `m_iED2KPartHashCount = size/PARTSIZE; if != 0 { +1 }`。

> ⚠️ crates.io `ed2k::Ed2k` 默认别名是 **Blue**（不补空分块）并在文档里称其为「official」。
> **直接复用该默认值会生成与 eMule 不同的 `fileID`**；`Ed2kRed` 才与旧客户端一致。
> 本项目在 `kad-mini/src/wire.rs` 自实现并已按 Red 修正，用上游自己的已知答案向量做回归。
> 详见 [OPEN-QUESTIONS Q9 / V-04](../06-plan/OPEN-QUESTIONS.md) 与 [PLAN §23.2](../../tests/spikes/s2/PLAN.md)。

#### 2.2.4 与 §3 私有唤醒契约的口径冲突（**待 M1 定稿，本轮不改**）

ADR-011 已把标准 eD2k 传输栈排入 v1，而 [ADR-004](../02-architecture/adr/ADR-004-ed2k-scope.md)
当初规定 §3.2 `WAKEUP_REQ.capabilities.ed2k` 在 v1 **固定 `false`**，T0 golden 也断言该值为 `false`。
两者字面冲突。改 §3 字段须按 §4 递增 `PROTOCOL_VERSION` 并重做 golden，代价远大于收益：
该字段位于**私有控制面**，而 ADR-011 的 eD2k 是**公共数据面**，二者本就不是同一能力。
本轮保持 `PROTOCOL_VERSION = 1`、§3 与 T0 golden 一字不动，把「明确该字段语义为
*私有唤醒面是否启用 eD2k*」登记为 [OPEN-QUESTIONS Q10](../06-plan/OPEN-QUESTIONS.md)，M1 定稿。

#### 2.2.5 AICH / SX2 / credit / LoginServer（eMule 0.60d 源码 pin，2026-12-01）

依据均为 209 上 eMule 0.60d 的同版本源码基线 `irwir/eMule` @ `033762b`，不是猜包：

| 能力 | 线格式 / 规则 | 源码 |
| :--- | :--- | :--- |
| AICH | `PARTSIZE = 9_728_000`、`EMBLOCKSIZE = 184_320`；SHA-1 左/右哈希树；`OP_AICHREQUEST (0x9B)` → `OP_AICHANSWER (0x9C)`，恢复数据含 master hash 与逐块 hash；收端按 `ReCalculateHash` 三态语义重算，只校验「路径兄弟 + 目标 part 叶子」，不得向未发送的兄弟子树索取叶子，再用 master + 逐块 SHA-1 校验 | `SHAHashSet.cpp`, `DownloadClient.cpp` |
| SX2 v4 | `OP_REQUESTSOURCES2 (0x83)` = `<version u8><options u16><fileID 16>`；`OP_ANSWERSOURCES2 (0x84)` = `<version u8><fileID 16><count u16>[v4 记录 29 B]`；v3/v4 client ID 是 hybrid ID，写出字节序为点分 IP 反转；最多 500 条。探针 HELLO 需 `CT_EMULE_MISCOPTIONS2` bit 10 宣告 SX2，否则 eMule 可能回 SX1 或不回；对端无可用源候选时不发 `0x84` | `DownloadClient.cpp`, `KnownFile.cpp`, `PartFile.cpp`, `BaseClient.cpp`, `Opcodes.h` |
| credit | 本地账本按 `GetScoreRatio` 三档取最小；1 MiB 阈值、10× 上限、`sqrt(下载/阈值+2)`；只影响本地上传队列排序，不做 secure identification / RSA，不冒充 eMule 已验证积分 | `ClientCredits.cpp`, `UploadClient.cpp` |
| LoginServer | TCP 帧 `<protocol u8><payload_len+1 u32 LE><opcode u8><payload>`，protocol 可为 `0xE3` 或 `0xD4`（`OP_PACKEDPROT`：`opcode` 仍在 6 B 头，仅 payload 为 zlib）；`OP_LOGINREQUEST (0x01)` = `<userhash16><clientID u32><port u16><tagcount u32>` + 4 个旧式 tag：`CT_NAME(0x01)` 字符串、`CT_VERSION(0x11)=0x3C`、`CT_SERVER_FLAGS(0x20)`、`CT_EMULE_VERSION(0xFB)=0xF180`；`OP_IDCHANGE (0x40)` 至少 4 B clientID，扩展依次 server flags u32、aux port u32、client IP u32 | `ServerConnect.cpp`, `Packets.cpp`, `ServerSocket.cpp`, `Opcodes.h`, `Version.h` |
| server 搜索 | `OP_SEARCHREQUEST (0x16)` 单关键词查询树 = `<0x01><u16 UTF-8 byte_len><term bytes>`，不带 NUL；`OP_SEARCHRESULT (0x33)` = `<count u32>(<hash16><clientID u32><port u16><tagcount u32><tags...>)[count]`，末尾可跟 1 B `more`；旧式 tag 特殊 ID 写 `<u16 1><u8 id>`，字符串值写 `<u16 byte_len><bytes>` | `SearchResultsWnd.cpp`, `SearchList.cpp`, `SearchFile.cpp` |
| server 源发现（v2.12 接线） | `OP_GETSOURCES (0x19)` / `OP_GETSOURCES_OBFU (0x23)` 请求体同为 `<hash16><size u32 LE>`（大文件 `<u32 0><u64 size>`）；`0x42` 应答 `<hash16><count u8>(<id u32 LE><port u16 LE>)[count]`；`0x44` 每条再带 `<crypt_options u8>`，bit `0x80` 时跟 `<userhash16>`（以 `PartFile.cpp:2490-2492` 代码为准，头注释的 `0x08` 是错的）。2026-12-03 已在真实 server 收到两种应答 | `DownloadQueue.cpp`, `ServerSocket.cpp`, `PartFile.cpp`, `Opcodes.h` |
| 共享浏览（v2.12 接线） | `0x4A/0x4B`、`0x5D/0x5F`、`0x5E/0x60`、`0x61`：HELLO `0x01`→`0x4C` 后发请求；`0x4B` = `<count u32>(<hash16><clientID u32><port u16><tagcount u32><tags...>)[count]`；`0x5E` 目录字符串 `<len u16><bytes>`；`0x5F` 目录列表；`0x60` 首字段回显收到的目录字符串。209 真 eMule 0.60d 三臂观测已归档 | `ListenSocket.cpp`, `BaseClient.cpp`, `SharedFileList.cpp`, `Opcodes.h` |
| 共享浏览应答侧（v2.21 运行时观测） | 我方作为被浏览方时，`ServeConfig.shared_browse` 决定 `0x4A/0x5D/0x5E` 的应答。`Nobody`（默认，等同 209 eMule `SeeShare=2`）对 `0x4A` 仍回 `0x4B` 但 count=0，对 `0x5D/0x5E` 回空 `0x61`；`Everybody`（`SeeShare=0`）回真实 `0x4B` 条目、`0x5F` 目录（真实目录去重后跟 `!Incomplete Files`）与 `0x60`（回显**收到的**目录字节、只按规范化目录名筛选）。条目 ID/port 取 `SharedBrowseConfig` 显式值，不冒充 server 分配的 LowID。生产 `serve` 真实 TCP 探针两臂线格式与 209 三臂证据一致；请求端是本项目受控探针，真 eMule/aMule GUI 主动浏览我方仍未闭合 | `ListenSocket.cpp:703-888`, `BaseClient.cpp:2997-3035`, `SharedFileList.cpp:918-1115`, `Opcodes.h` |
| UDP server 统计/全局搜索（v2.13 接线） | eD2k server UDP 帧 `<0xE3><opcode><payload>`（无长度域）；`0x96` 请求体 `<u32 0x55AA0000\|random_u16 LE>`，`0x97` 应答前 12 B 为 challenge/users/files，之后的 flags/端口/UDP key 按长度存在；UDP 端点常为 TCP 端口 + 12（`ServerList.cpp:305`）。`0x98/0x92/0x90` 请求体为查询树，v3 前加 `<u32 1><0x89><0x0E><0x01>`；`0x99` 结果可跨数据报，记录间以 `<E3 99>` 分隔。flags bit `EXT_GETFILES`/`LARGEFILES` 决定 opcode。2026-12-03 真实 server 0x97 + v3/0x90 十帧已归档 | `ServerList.cpp`, `UDPSocket.cpp`, `SearchResultsWnd.cpp`, `Opcodes.h` |
| 共享发布（v2.13 接线） | `OP_OFFERFILES (0x15)` TCP 帧 `<0xE3><u32 payload_len+1><0x15><payload>`；payload `<count u32>(<hash16><clientID u32><port u16><tagcount u32><tags...>)`，tag 顺序 filename → filesize (+hi)。server 支持 TCP 压缩（`SRV_TCPFLG_COMPRESSION=0x01`）时 clientID/port 用 `0xFBFBFBFB/0xFBFB`（完整），否则 HighID 用真实 IP/port，LowID 用 0。`known.met` = `<0x0E><count u32>(<date u32><hash16><partcount u16><parts><tagcount u32><tags>)`；本项目为字节兼容子集。0x15 无帧应答，2026-12-03 真实 server 登记观测正反不一致 | `SharedFileList.cpp`, `KnownFile.cpp`, `KnownFileList.cpp`, `Server.h`, `Opcodes.h` |
| TCP basic obfuscation（v2.13 接线） | client A→B：`<non-protocol marker 1 clear><randomKeyPart u32 clear><MAGICVALUE_SYNC 0x835E6FC4 RC4><methods u8><preferred u8><padlen u8><padding>`；发送密钥 `MD5(userhashB\|\|34\|\|randomKeyPart)`、接收 `MD5(userhashB\|\|203\|\|randomKeyPart)`，RC4 丢弃前 1024 字节。2026-12-03 真 eMule 0.60d 接受握手并回 RC4 sync，加密 0x01 得到加密应答；2026-12-04 random key part / marker 改用 OS CSPRNG 后重采仍被真 eMule 接受 | `EncryptedStreamSocket.cpp`, `OtherFunctions.cpp`, `Opcodes.h` |

| LowID callback（v2.17 跨机观测） | `OP_CALLBACKREQUEST (0x1C)` 的 u32 是**目标客户端 ID**，不是发起方自有 ID；服务器回 `OP_CALLBACKREQUESTED (0x35)`，extended 形式为 23 B（观测 IP/port + crypt options + 发起方 userhash）。`CallbackController` 只把帧转成连接提示，`TryToConnect()` 成功需另证。209↔210 受控 relay 上取得跨机回连与 `0x01/0x4C`，公网 server 重采仍只回 `0x34/0x38` | `ServerSocket.cpp`, `ClientUDPSocket.cpp`, `ListenSocket.cpp`, `Opcodes.h` |
| Buddy/direct UDP callback（v2.20 受控跨机观测） | client↔client UDP 帧按 eMule `Packets.cpp::GetUDPHeader()` 为 `[0xC5][opcode] + payload`（两字节、无长度域）；用 `0xE3+len32` 的 TCP 头发 `0x94/0x95` 不会被 `CClientUDPSocket::OnReceive` 路由。buddy reask：`0x94` payload = `<buddyID16><filehash16>[tail]`，buddy 把观察到的源 IP 写回偏移 10..13、源端口写回 14..15，再从偏移 10 起以 TCP `0x9A` 发回（22 B 最小 payload = `<ip4><port u16 LE><filehash16>`）。direct callback：`0x95` payload = `<tcpPort u16 LE><userhash16><connectOptions u8>`，对端按该 TCP 端口回连并发 `0x01/0x4C`。209↔210 受控对端两条路径均取到真实 UDP+TCP 观测；真 eMule 随机 buddyID 的 `0x94` 无回连，如实保留 | `ClientUDPSocket.cpp:202-223,367-398`, `DownloadClient.cpp:1445-1466`, `Packets.cpp`, `Opcodes.h` |
| Secure identification（v2.19 运行时观测） | `OP_SECIDENTSTATE (0x87)` ↔ `OP_PUBLICKEY (0x85)` ↔ `OP_SIGNATURE (0x86)`；RSAKEYSIZE 384、PKCS#1 v1.5 SHA-1、v1/v2 IP 绑定按源码 pin。challenge 为 LE uint32；v2 IP 是网络序地址八字节（`PokeUInt32` 写 eMule 的网络序 uint32）。真 eMule `0x86` 已用其 `0x85` 公钥在本地验证通过；eMule 侧 credit 持久化未证明 | `ClientCredits.cpp`, `BaseClient.cpp`, `Opcodes.h` |
| QueueRank（v2.19 运行时观测） | `OP_QUEUERANK (0x5C)` 是 legacy uint32；12 B `OP_QUEUERANKING (0x60)` payload `<rank u16><u32 0><u32 0><u16 0>`，`QueueRank::encode/decode` 严格校验长度。早期 `queue-live rank-server` 曾在 `0x5C` 下放 12 B，只作 codec 观测；生产 `serve --emule-queue` 已改用 `0x60`，受控夹具下 rank 1 的 payload `010000000000000000000000` 被客户端解析 | `UploadQueue.cpp`, `UploadClient.cpp`, `Opcodes.h` |
| Client↔server DH obfuscation（v2.18 闭环） | 客户端首帧 `<marker 1><g^a 96><padlen 1><padding>`，服务端回 `<g^b 96>`（**无 marker/padlen**），随后是 RC4 加密的 `MAGICVALUE_SYNC`/methods/padding；`a` 为 OS CSPRNG 128-bit，`S=(g^b)^a mod dh768_p` 编成 96 B，`MD5(S\|\|34)` 发 / `MD5(S\|\|203)` 收，延迟应答随首个加密帧回送。真实 server `85.121.5.137:4232` 上加密 `0x01` 登录并解析 `0x40` LowID | `EncryptedStreamSocket.cpp:378-434,570-637`, `Opcodes.h` |
| Server UDP obfuscation（v2.18 闭环） | `0x97` 提供 `udp_key` 与 `ST_UDPPORTOBFUSCATION`；client→server 头 `<marker 1><rnd u16><0x13EF24D5 RC4><padlen 1><padding>`，密钥 `MD5(baseKey\|\|0x6B\|\|rnd)`；server→client 用 `0xA5`。真实 server UDP 4244 取 key `0x9297f91d`、4246 发 v3/0x90，10 帧 `0x99` 解密并解析 10 条 | `EncryptedDatagramSocket.cpp:375-463`, `ServerList.cpp`, `Opcodes.h` |
| A4AF 同源换任务（v2.22 运行时观测） | 同一 IP:port source 同时被两个任务需要时，`SourceManager::check_and_add_source` 返回 `Reused{existing_file, swap}`；`decide_swap` 按 `SwapToAnotherFile` 的 save-cpu / reask / 空队列 / 状态闸门与 `SwapToRightFile` 评分决定，`apply_swap` 把 source 从 A 的 `srclist` 移到 B 的 `srclist`、在 A 保留 A4AF 记录。hostname 由本机 OS 解析器（`ToSocketAddrs`）解析后再交给源码 pin 管理器；`www.qq.com:80` 实解析到两条 IPv4。未接生产下载调度，未做多文件同源真机下载 | `DownloadQueue.cpp:267,285,297-302,460,547,1531`, `BaseClient.cpp:1596,1851`, `SourceHostnameResolveWnd.cpp` |
| KAD notes 真机发布/读取（v2.23 运行时观测） | `KADEMLIA2_PUBLISH_NOTES_REQ (0x45)` body = `<target 16><publisher 16><tag count u8><tags>`，tag 顺序固定 `TAG_FILENAME(0x01)`、`TAG_FILERATING(0xF7)?`、`TAG_DESCRIPTION(0x0B)?`、`TAG_FILESIZE(0x02)`；责任区内 `0x4B` 回显 target+load。`KADEMLIA2_SEARCH_NOTES_REQ (0x35)` body = `<target 16><file size u64 LE>`，`0x3B` 返回 note answer tag 列表。209 eMule 0.60d 上 try-2 握手后合成 target 的 `0x45` ACK 与 `0x35→0x3B` 读回均观测到，comment/rating/size/publisher 字段一致；未接生产 notes 发布/持久化，未外推公网 | `Search.cpp:764-814,975-1032`, `KademliaUDPListener.cpp:1464,1520-1585`, `Indexed.cpp:768-839` |
| Declared-but-unused opcode gate（v2.26 生产接线） | `DeclaredUnused`/`SendOnlyInboundIgnored` 在 `Ed2kServerUdp`/`KademliaUdp` 域返回 `Ignore`，`Ed2kClientTcp` 中同字节返回 `OutOfScope` 交给正常 TCP 分发。`udp-server stat|search`、`compat declared-unused-live probe` 与 `coldrevived` 通用 UDP 收包循环都在 opcode 匹配前调用 `dispatch_inbound`，只记录计数、不生成回复；daemon `/status` 暴露 `declared_unused_gate`，本地 echo 5 帧全 `Ignore`，真实 public server 与 209 eMule KAD 发送 no-op 帧后 `reply_count=0`。不扩展语义、不判 pass | `Opcodes.h:189-205,564-605`, `KademliaUDPListener.cpp:396-408`, `UDPSocket.cpp:509-512` |
| 生产强制入站混淆（v2.26 接线） | `serve --require-obfuscation` 在读取任何 eD2k 帧前先完成 client→server 768-bit DH 握手：server 以 OS RNG 生成 `g^b`，只回 96 B 明文 `g^b`，随后发送加密 methods 帧并消费客户端延迟应答；`Link` 对后续帧做 RC4 收发。本地真实 TCP 回环完成握手并双向往返 `0x4A` 帧；真 eMule 强制入站/多 server 未复测，不判 pass | `EncryptedStreamSocket.cpp`, `Opcodes.h` |
| Callback / credit / GUI browse 继续观测（v2.25） | 真 server 在 HighID/LowID 两臂的 `0x1C` 后只有 `0x34/0x38`，无 `0x35` 或 UDP callback；验签后发 `0x48` 只得到 `0x55 len=0`，eMule `clients.met` 未落新 userhash；GUI `MP_SHOWLIST=10106` 可送达 `IDC_CLIENTLIST=2630`，但未见 browse opcode。三项均不判 pass | `ServerSocket.cpp`, `ClientCredits.cpp`, `MenuCmds.h`, `ClientListCtrl.cpp` |
| I64 >4 GiB（v2.19 wire/runtime 观测） | `OP_REQUESTPARTS_I64 (0xA3)` extended 帧 body = `<hash16><start u64 ×3><end u64 ×3>`（未用槽 0）；`OP_SENDINGPART_I64 (0xA2)` = `<hash16><start u64><end u64><data>`，end 为 exclusive。5 GiB 稀疏文件在 `0x100001000` 写 4096 B marker，真实 TCP 上 0xA3→0xA2 落地同偏移，两端 SHA-256 一致；使用合成 16 B file ID，未接生产下载/上传状态机 | `Opcodes.h`, `ListenSocket.cpp`, `PartFile.cpp` |

> **实现边界**：`cr_ed2k::server::login_and_search` 只记录真实 server 应答；搜索结果里的
> `clientID/port` 是服务器声称的候选源，未验证可达，不能写成"已验证可下载源"。
> 2026-12-01 对 4 台 server 的尝试 BLOCKED 是历史时点；2026-12-03 从 209 对
> `85.121.5.137:4232` 取得真实 `0x40` IDCHANGE 与一帧 `0xD4` zlib 压缩 `0x33`，
> 生产 CLI 解析 300 条结果。SX2 的 `0x84` 也已在真 eMule 0.60d 上取得（活动上传关系下），
> 候选仍只是对端声称。观测不判 pass、不报成功率/可达率，也不代表公网普遍可用；
> TCP 混淆已取得 client↔client basic 与 client↔server DH 真机握手，UDP server 混淆也已解密 0x99；
> 生产强制入站握手已本地回环（v2.26），但未在强制加密的真 eMule 入站场景与多 server 上复测，不外推公网普遍可用；secure identification/RSA 已有跨机注入密钥验签，
> 未取得真 eMule credit 互认；callback 已有受控双机回连，公网 server 仍无 callback；
> QueueRank 已有受控跨机发收，未替换运行时上传队列。server 文件源发现已接 CLI 并在真实 server
> 上收到 `0x42/0x44`，但候选源未验证可达（§2.2.5）。

## 3. 私有唤醒协议（PROTOCOL_VERSION = 1）

### 3.1 传输

- UDP 单包请求/响应（轻量、无连接、便于打洞）。
- 大响应（`.torrent` 本体）一律改走 HTTP 接口；UDP 只回 URL 与摘要。
- 请求方 1.5 s 超时重试一次，随后切换候选节点，避免 TCP 长超时。

### 3.2 `WAKEUP_REQ`

```json
{
  "v": 1,
  "type": "WAKEUP_REQ",
  "trace_id": "uuid",
  "file_hash": "sha256...",
  "infohash": "optional-bt-infohash",
  "nonce": "random-16b",
  "ts": 1762650000,
  "challenge": "hmac(...)",
  "client_version": "coldrevive/0.1.0",
  "capabilities": { "bt": true, "utp": true, "ed2k": false }
}
```

- `challenge = HMAC(node_secret_seed, file_hash || utc_date || nonce)`
- 接收方校验时间窗 ±5 min、nonce 去重、文件在共享白名单内。
- `capabilities.ed2k` 在 v1 固定为 `false`（[ADR-004](../02-architecture/adr/ADR-004-ed2k-scope.md)）。

### 3.3 `WAKEUP_ACK`

```json
{
  "v": 1,
  "type": "WAKEUP_ACK",
  "trace_id": "uuid",
  "status": "OK",
  "magnet": "magnet:?xt=urn:btih:...&xs=http%3A%2F%2F...",
  "torrent_url": "http://<node>:16800/torrent/<infohash>",
  "file_size": 123456789,
  "piece_size": 1048576,
  "ttl": 7200,
  "bt_port": 16802
}
```

请求方必须校验 `magnet` 中的 InfoHash 与请求一致，不一致按 `HASH_MISMATCH` 处理并拉黑节点。

### 3.4 错误码

| 码 | 含义 | 请求方动作 |
| :--- | :--- | :--- |
| `REJECT_NOT_FOUND` | 文件不在共享白名单 | 换节点，不拉黑 |
| `REJECT_FILE_GONE` | 索引命中但文件已删除/改名 | 换节点；接收方须撤销该 Key 的 KAD 发布 |
| `REJECT_BAD_CHALLENGE` | 签名/时间窗/nonce 校验失败 | 重试一次后放弃 |
| `REJECT_RATE_LIMITED` | 触发限流 | 按 `retry_after` 退避 |
| `REJECT_BUSY` | 活跃池/并发已满 | 退避后重试或换节点 |
| `REJECT_RESOURCE` | 内存/带宽越限（旧码，保留兼容） | 换节点 |
| `REJECT_RESOURCE_LIMIT` | 触达 FR-15 五阈值之一（附 `limit_name` / `limit` / `current` / `limit_unit`） | 换节点；按 `limit_name` 分流处置 |
| `REJECT_VERSION` | 协议版本不兼容 | 换节点 |
| `REJECT_BLACKLISTED` | 本节点已拉黑该来源 IP（2.7 新增） | 停止重试；**换端口重试无效**，需换节点 |
| `HASH_MISMATCH` | 请求方侧元数据校验失败 | **拉黑 + 信誉扣分** |

错误码落库为 [DATA `wake_log.result`](../03-design/DATA.md)，异常路径见 [FLOWS §8](../03-design/FLOWS.md)。

## 4. 版本与兼容

| 规则 | 说明 |
| :--- | :--- |
| 版本字段 | 所有报文带 `v`；不兼容版本直接 `REJECT_VERSION` |
| 命名空间隔离 | 协议不兼容时 Key 前缀递增为 `V2`，新旧并存一个 TTL 周期 |
| 演进顺序 | 新增 ADR → 递增 `PROTOCOL_VERSION` → 更新本文 → 更新契约测试 golden files |
| 映射修订例外 | 只改 §1/§2 的**外部 KAD 集成映射**、不动 §3 `WAKEUP_REQ` / `WAKEUP_ACK` 字段时，递增本文 `version`（2.0 → 2.1）即可，`PROTOCOL_VERSION` 与 T0 golden 保持不变；须在本文记录源码依据 |
| 双轨 Key（v2.4） | 新增 `Emule_Keyword_Key = MD4(UTF8(term))` 属 §1/§2 外部 KAD 集成映射，按上条「映射修订例外」只递增本文 `version`（2.3 → 2.4），`PROTOCOL_VERSION` 与 T0 golden 保持不变；依据见 [ADR-011](../02-architecture/adr/ADR-011-ed2k-interop.md) |
| 新增拒绝码（v2.7） | §3.4 新增 `REJECT_BLACKLISTED`，并补齐代码中已在用的 `REJECT_RESOURCE_LIMIT`。两者都是 `status` 取值域扩展，**报文形状与字段集不变**，按「映射修订例外」只递增本文 `version`（2.6 → 2.7）；`PROTOCOL_VERSION`、§3 字段与 T0 golden 均不变 |
| L2 映射（v2.5） | §2.2 的 `0x44` / `0x34` 载荷、eD2k TCP 报文序列与 `ed2k_hash` Red 规则同属外部协议映射，按「映射修订例外」只递增本文 `version`（2.4 → 2.5）；`PROTOCOL_VERSION`、§3 字段与 T0 golden 均不变 |
| 禁止事项 | 禁止静默改字段、禁止复用旧错误码语义、禁止在 Value 中塞种子本体 |

## 5. 安全约束

- 所有外部输入（DHT 返回值、唤醒报文、种子元数据）必须校验后才采信。
- 限流默认：单 IP 5 次/分钟、全局并发 8、单文件并发 3。
- `REJECT_NOT_FOUND` 用于非白名单文件，避免成为文件存在性探测接口。
- 黑名单按**来源 IP**记（不看端口）：对端换端口是正常行为，换 IP 才需要重新评估。
  同一 NAT 后的两个对端无法区分——这是本版的已知口径限制，不得据此声称「按节点拉黑」。
- 被拉黑的来源在**校验之前**就被拒绝，且拒绝帧只含 `{v,type,trace_id,status}`，
  不附带 `limit_name` 等字段（避免用拒绝理由做存在性 / 拓扑探测）。
- 详见 [LLD §5 / §11](../03-design/LLD.md) 与 [SRS NFR-08](../01-product/SRS.md)。

## 相关文档

- [DOC-07 FLOWS 端到端流程](../03-design/FLOWS.md)
- [DOC-08 DATA 数据模型](../03-design/DATA.md)
- [DOC-10 API 接口规范](API.md)
- [DOC-11 CONFIG 配置规范](CONFIG.md)
- [DOC-12 TEST 契约测试](../05-quality/TEST.md)
