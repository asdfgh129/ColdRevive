---
doc_id: DOC-10
title: 接口规范（API）
category: 协议
version: 2.5
status: 待评审
owner: 内核组 / 前端组
updated: 2026-12-03
---

# 接口规范（API）

> 编号 DOC-10 · 版本 2.4 · 状态 待评审 · 责任人 内核组 / 前端组 · 更新 2026-12-03
> 单端口设计见 [ARCH §3.1](../02-architecture/ARCH.md)；私有唤醒报文见 [PROTO](PROTO.md)。

## 1. HTTP 路径总表

守护进程默认监听 `127.0.0.1:16800`（[CONFIG](CONFIG.md)）。

| 路径 | 方法 | 用途 | 鉴权 |
| :--- | :--- | :--- | :--- |
| `/`、`/assets/*` | GET | 内置静态 Web UI（编译期嵌入） | 回环免密；远程需 secret |
| `/jsonrpc` | POST | aria2 兼容 JSON-RPC | `token:<rpc-secret>` |
| `/ws` | GET (Upgrade) | WebSocket 状态推送 | 同 `/jsonrpc` |
| `/torrent/<infohash>` | GET | 拉取伴随 `.torrent` 元数据 | 需校验 InfoHash 格式 |
| `/api/v1/search` | GET | KAD 关键词搜索（扩展接口） | secret |
| `/api/v1/shared` | GET / PUT | 共享目录与索引管理 | secret |
| `/api/v1/config` | GET / PATCH | 配置热更新 | secret |
| `/api/v1/status` | GET | 活跃池、内存、带宽、NAT 类型 | secret |
| `/api/v1/metrics` | GET | Prometheus 指标 | 建议仅回环 |

## 2. aria2 兼容 JSON-RPC

实现 aria2 常用方法子集，参数首位附 `token:<rpc-secret>`（与 aria2 契约一致）。

| 方法 | 映射 |
| :--- | :--- |
| `aria2.addUri` | 新建下载任务（含 magnet / ed2k / http） |
| `aria2.addTorrent` | 导入 `.torrent` |
| `aria2.tellStatus` / `tellActive` / `tellWaiting` | 任务状态查询 |
| `aria2.pause` / `unpause` / `remove` | 任务控制 |
| `aria2.getGlobalStat` | 全局速度、活跃池、内存、上行占用 |
| `coldrevive.search`（扩展） | KAD 关键词搜索 |
| `coldrevive.wake`（扩展） | 手动唤醒指定 InfoHash |
| `coldrevive.shared.*`（扩展） | 共享目录与索引管理 |

**兼容性目标**：AriaNg、Aria2 Explorer 等现成前端与浏览器插件可直接接入，零成本获得多端远程管理与下载捕获能力（[PRD C7](../01-product/PRD.md)）。

> **v2.1 实现口径（2026-12-01）**：上表是目标接口面，不等于每项都已接线。当前 `coldrevived`
> 实际实现 `aria2.addUri` / `tellStatus` / `tellActive` / `tellWaiting` / `tellStopped` /
> `getGlobalStat` / `getVersion` / `pause` / `forcePause` / `pauseAll` / `resume` / `resumeAll` /
> `remove` / `forceRemove` / `removeDownloadResult` 与 `coldrevive.ed2kStatus`。
> `aria2.addUri` 只会真取回并解析 `http://` 的 `.torrent`；`https://` 不支持，magnet 仅登记为
> waiting。`aria2.addTorrent`、`aria2.unpause`、`coldrevive.search/wake/shared.*`、
> `/api/v1/search|shared|config` 尚未接线；内置 UI 的“继续”已改为调用 `aria2.resume`。
> eD2k 的真实操作走 `/cli ed2k-link|ed2k-serve|ed2k-download|ed2k-status|ed2k-list` 与
> `coldrevive-ed2k` 的 `search/link/download/serve/publish-source/search-source/source-codec`。
>
> **v2.2 补充（2026-12-01）**：`coldrevive-ed2k` 另有 `aich`（本地树/0x9C 恢复数据）、
> `sources`（SX2 v4 0x83/0x84）、`credits`（本地账本）、`server-search`（eD2k server
> 0x01 登录、0x40 IDCHANGE、0x16 关键词搜索、0x33 结果）。这些是独立 CLI 子命令，
> 未接入 JSON-RPC；`server-search` 对非 RFC1918 server 必须显式 `--public`。
> 守护进程另有 `/cli ed2k-download --link <ed2k://...> --out <path>`，与
> `coldrevive-ed2k download --link` 共用生产栈的最终 hash 校验。
> 2026-12-01 的真实 server/peer BLOCKED 是历史时点。
>
> **v2.3 补充（2026-12-03）**：`sources` 新增只读诊断 `--file-id <32HEX>`，用于查询
> `0x83` 时只提供 fileID、不读取本地文件，不代表请求方持有该文件；探针 HELLO 增加
> `CT_EMULE_MISCOPTIONS2` bit 10 以宣告 SX2 能力。`server-search` 已能解 `0xD4`
> zlib 压缩 `0x33` 帧。真实 public server 登录/搜索与真 eMule `0x9C`/`0x84` 已取得
> 报文闭环，但**不判 pass、不报成功率/可达率、不外推公网普遍可用**。
>
> **v2.4 补充（2026-12-03）**：新增 Web UI 专用 JSON-RPC 只读方法
> `coldrevive.uiConfig` / `uiServers` / `uiShared` / `uiKad` / `uiDirs` / `uiLimits` /
> `uiConnection` / `uiLocalSearch` / `uiServerSearch`；`uiServerSearch` 复用
> `cr_ed2k::server::login_and_search`，公网 server 必须显式 `allow_public=true`，
> 超时上限 30 s。唯一写方法 `coldrevive.uiAction` 已纳入 `MUTATING_METHODS`，
> 内部再做动作白名单（index / publish / ed2k-link|serve|download|status|list|links /
> dht-gate）。内嵌页面见 `cr_api::webui`，仍遵守 ADR-003/008：编译期资产、WS 推送、
> 无定时轮询、无消息/IRC。`/api/v1/search|shared|config` 仍未接线，上述 UI 走 JSON-RPC。
>
> **v2.5 补充（2026-12-03）**：新增统一 CLI 诊断入口
> `coldrevive-ed2k compat <模块> ...`，覆盖剩余 17 个源码 pin 模块：
> `kad-source` / `callback` / `secure-ident` / `emule-queue` / `i64wire` /
> `a4af` / `comments` / `kad-keyword` / `declared-unused` / `partmet` /
> `throttle` / `proxy` / `upnp` / `categories` / `preview` / `batch-import` /
> `corrupted`。输出统一带 `evidence_valid_for_pass=false`；网络类命令对非本地
> 目标要求显式 `--public`。这是**诊断接线**，不新增 JSON-RPC 方法，也不替换
> `stack.rs` 运行时状态机；详见 DOC-49 §0.1.2。

## 3. WebSocket 状态推送

- 事件类型：`task.*`（新增/进度/完成/错误）、`seed.*`（切入/切出/活跃池变化）、`node.*`（唤醒结果、节点在线）、`stat.*`（速度、内存、上行周期快照）。
- **UI 禁止周期性轮询**（[ADR-008](../02-architecture/adr/ADR-008-websocket.md)）；JSON-RPC 的 `tellStatus` 仅供外部生态按需单次查询。
- 断线按指数退避重连；重连后先拉一次全量快照再消费增量，避免状态空洞。
- 需处理背压：慢消费者超限则丢弃可合并的 `stat.*` 增量，不阻塞引擎线程。

## 4. 鉴权与暴露边界

| 规则 | 说明 |
| :--- | :--- |
| 默认绑定 | `127.0.0.1`，**默认不对局域网/公网开放** |
| `rpc_secret` | 为空时强制仅回环；配置后允许显式放行 |
| CORS | 默认空白名单；`--rpc-allow-origin-all` 等价能力默认关闭，仅对用户显式配置的源放行 |
| 传输 | 公网部署建议由用户自行加 TLS 反向代理；守护进程不内置证书管理 |
| 最小暴露 | 共享目录默认为空，未显式指定前不发布任何索引（[OPS §6](../07-operations/OPS.md)） |

## 5. CLI / REST / MCP（P2）

| 接口 | 场景 |
| :--- | :--- |
| `coldrevive-cli` | `/cli` 薄客户端：`find` / `wake` / `publish` / `index` / `inspect` / `metrics` / `seed` / `seed-tasks` / `ed2k*` / `nat` / `dht` / `security` 等；调用形式 `--json --node <A\|B> <command> [args]` |
| REST `/api/v1/*` | 自动化脚本、NAS Web UI |
| MCP（可选） | AI 智能体管理下载与共享目录，参考 FluxDown 生态思路 |
| 浏览器插件 | 捕获下载链接推送到 `/jsonrpc`，复用 aria2 插件协议 |

## 6. 错误与可观测性

- HTTP 错误统一 JSON：`{ "error": { "code": "...", "message": "...", "trace_id": "..." } }`。
- 每个唤醒链路贯穿 `trace_id`，可跨「B → KAD → A → BT」端到端追踪（[SRS NFR-11](../01-product/SRS.md)）。
- 核心指标见 [OPS §3](../07-operations/OPS.md)。

## 相关文档

- [DOC-03 ARCH 进程与端口视图](../02-architecture/ARCH.md)
- [DOC-06 LLD §12 接入层](../03-design/LLD.md)
- [DOC-09 PROTO 协议规范](PROTO.md)
- [DOC-11 CONFIG 配置规范](CONFIG.md)
- [DOC-12 TEST 兼容性矩阵](../05-quality/TEST.md)
