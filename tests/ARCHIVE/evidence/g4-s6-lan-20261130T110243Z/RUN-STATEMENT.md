# G4 / S-6 双机补采样运行记录（2026-11-30）

## 1. 这次补的是什么

2026-11-30 早先的 [`g4-security-20261130T081919Z`](../g4-security-20261130T081919Z/RUN-STATEMENT.md)
按判据 v2 跑了 S-1～S-8 各 3 轮，S-6 只强制了 `max_hot_seeds` / `max_rss_mb` /
`max_seeding_cpu_millipct` 三层 + 幂等；`max_peers` 与 `max_upload_bytes_per_sec`
在回环手工握手下记 `not_forced`（`reply 0 B`、`peers` 恒 0；8 KiB 样本无稳定速率）。

本目录**只补这两层**，用两台真实主机 221（holder A）和 222（真实 BT 下载器）：

- A 侧：`coldrevived` 配置 `limits.<layer>=1`，两个大小不同的样本；先唤醒样本 0；
- B 侧：`transmission-cli` 用守护进程生成的 `.torrent`（内置 announce 指向
  `http://192.168.1.221:<http_port>/announce`）真实连接并取片；
- A 侧 `/health.limits.<layer>.current` 观测到 ≥ 1 后，**立刻**唤醒样本 1，
  记录 `REJECT_RESOURCE_LIMIT` 与 `limit_name`。

判据文件本身**没有改**：仍是 `g4-security-acceptance-v2`，sha256
`a1ad7c189586836ffb4c9c2d32cc74585076540253bc1c6933cdfdbb35880065`。
本目录不写 pass，不替代人工结论，不改任何门禁机器字段。

## 2. 身份与环境

| 项 | 值 |
| :--- | :--- |
| 判据 | `g4-security-acceptance-v2`，sha256 `a1ad7c18…80065` |
| 采样脚本 | `tests/e2e/g4/s6_lan.py`，sha256 `ca1cfc249837a10f363548bd362720eff91692de7a06d6092c0ec210b45aeb3c`（本地与 221 上逐字节一致） |
| 二进制 | `/root/cr-g4-src/target/debug/coldrevived`，sha256 `8c50995cb086bf39db0d82721da0fe7d48907add6208a9110c296a650a168524`（六轮一致） |
| 源码 | 本地 commit `50fd83b` 的 `Cargo.toml` / `Cargo.lock` / `src/` + `cr-ed2k` 引用的三个共享 `*.rs`，在 221 上离线构建（无 `.git` 快照，不声称二进制内嵌 git commit） |
| A / holder | `192.168.1.221`，Ubuntu（hostname `ubuntu`），HTTP 18804–18844、UDP 18805–18845、BT 18806–18846 |
| B / downloader | `192.168.1.222`，Ubuntu（hostname `ubuntu23`），`transmission-cli 3.00`，peer 端口 42001–42046 |
| 网络口径 | A 的 `nat.auto_map=false`、`dht.enabled=false`；transmission `settings.json` 关 DHT/LPD/PEX/uTP，使用内置 tracker。**未做 tcpdump，不宣称公网零包**；本轮的判定只依赖双机 LAN 资源读数 |
| 轮次 | 每层 3 轮，共 6 轮；任一轮观测项不成立即整层不成立 |

复现前置：脚本从 221 用 `ssh -i /root/.ssh/id_g4` 驱动 222；采样结束后该临时跳板密钥
已从 221 删除。复现时需先把实验用私钥拷回 `/root/.ssh/id_g4`（mode 600），并确保
222 的 `authorized_keys` 含对应公钥。复现命令（在 221 上）：

```bash
python3 /root/cr-g4-run/s6_lan.py --out /root/cr-g4-run/final --timeout 75
```

每轮报告含完整 holder / downloader 命令行、二进制 sha、样本大小、端口、原始 `/health`
轮询行、两端日志尾部。12 份原始日志以 `A-<layer>-r<n>.log` / `peer-<layer>-r<n>.log`
同名归档。

## 3. 观测结果（6 轮逐项 9/9）

| 层 | 轮 | 触发读数（`/health.limits`） | 第二次唤醒拒绝 | transmission 侧 |
| :--- | :--- | :--- | :--- | :--- |
| `max_peers` | 1 | `peers.current=1`，`sample_at_secs=15` | `REJECT_RESOURCE_LIMIT` / `limit_name=max_peers` / `current=1` | `dl from 1 of 1 peers` |
| `max_peers` | 2 | `peers.current=1`，`sample_at_secs=15` | 同上，`current=1` | 同上 |
| `max_peers` | 3 | `peers.current=1`，`sample_at_secs=13` | 同上，`current=1` | 同上 |
| `max_upload_bytes_per_sec` | 1 | `up_bps=65508`，`uploaded_bytes=65536` | `REJECT_RESOURCE_LIMIT` / `limit_name=max_upload_bytes_per_sec` / `current=65508` | `dl from 1 of 1 peers` |
| `max_upload_bytes_per_sec` | 2 | `up_bps=65498`，`uploaded_bytes=65536` | 同上，`current=65498` | 同上 |
| `max_upload_bytes_per_sec` | 3 | `up_bps=65497`，`uploaded_bytes=65536` | 同上，`current=65497` | 同上 |

六轮的 9 项观测项全部为 true：daemon 启动、两个不同 infohash、第一次唤醒 `OK`、
`.torrent` 送达下载器、下载器启动、真实读数达到阈值、第二次唤醒被拒、
`limit_name` 正确、拒绝帧带 `limit_name/limit/current/limit_unit`。
`summary.json` 逐项列出 6 个布尔值，工具没有 `pass` 字段。

## 4. 与早先三轮的合并口径

- 早先 `g4-security-20261130T081919Z`：3 轮 ×（hot_seeds / rss / cpu + 幂等），
  判据 v2 同一 sha；
- 本目录：3 轮 ×（peers / upload），判据 v2 同一 sha；
- 合并后 S-6 的五个 limit 各有 3 轮观测，幂等另有 3 轮。**两份证据互不回写**，
  本目录不修改早先报告，也不把「五层都有样本」写成工具自动 pass。

## 5. 踩过的坑（写进记录，避免下次重犯）

1. 非回环绑定必须先配 `api.rpc_secret` 才能启动；`/health` 与 `/cli` 不需要 token，
   只有 mutating `/jsonrpc` 要。
2. magnet + `x.pe=` 在 transmission 3.00 元数据阶段不生效（一直 `0 of 0 peers`）；
   必须直接用守护进程生成的 `.torrent`，内置 announce 才会把真实地址告诉下载器。
3. scp 之前要先在 222 建好远端父目录，否则 `dest open … No such file or directory`。
4. `/health` 必须**每轮重新读**：缓存启动时的读数会永远看到 0，漏掉已达阈值的时刻。
5. 上传是 1 Hz 滞后指标：达到阈值后要立刻发第二次唤醒，不能等下载结束再判。

## 6. 口径红线

- 不改判据 sha、不复用旧阈值、不把本轮读数外推到公网或别的 NAT 形态；
- 不报成功率 / 可达率（ADR-012）；`current=65508 B/s` 是阈值为 1 B/s 时的一次观测，
  不是「带宽保证」；
- `max_peers` / `max_upload_bytes_per_sec` 是**准入拒绝**理由，不是引擎限速生效的证明；
- G4 三句里本轮只覆盖第一句的 S-6；公测 KPI 口径（决定 3/4/5）与法务书面意见
  （决定 2=A，仅授权去取得）仍未满足，**不得写 G4 整体通过**；
- 门禁机器字段零改动：`g2_claim` / `s6_status` / `evidence_valid_for_pass` / `auto_pass` /
  `runtime_verified` / `counts_toward_nfr02` 全部原样。
