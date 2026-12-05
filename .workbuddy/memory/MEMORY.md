# ColdRevive 长期记忆（v2.4.223，P1-06 daemon gate / P0-05 强制入站混淆接线）

细节查 `CHANGELOG.md`、`docs/06-plan/M3-REMAINING-BLOCKERS-2026-11-27.md`、
`docs/06-plan/ED2K-EMULE-GAP-CHECKLIST-2026-12-03.md`、`tests/ARCHIVE/`；逐日过程查 `.workbuddy/memory/`。

## 门禁红线
- 六字段不得代签：`g2_claim=true` 属人为声明；`s6_status=not_run`、`evidence_valid_for_pass=false`、
  `auto_pass=false`、`runtime_verified=false`、`counts_toward_nfr02=false` 是工具字段。脚本只给观测；降判据≠降证据。
- EX-1 公平性 FAIL 78/80，判据 sha `0671a173…` 未改；v2 单机 netns 10/10 仅观测。
  macOS NFR-02 5 pass/1 not_verified，不得写三平台达标。只认真实证据（ADR-012），不报成功率/可达率；
  三种直连不得互冒（ADR-016）：punched-direct/direct-via-static-dnat/relay。
- 法务按 2026-11-30 所有者决定结案：`written_opinion_received=true`、`resolution=reviewed`、
  `third_party_counsel_document=false`、风险自担；不得写第三方书面意见或法律认可。

## 当前状态
- G4 三句整体不可宣布通过：S-1～S-8 按 v2 判据（sha `a1ad7c18…80065`）成立、第三句已结案，
  但公测 KPI 未整体收口。DOC-43 v1.0 已冻结（sha `25630fb3…1df50`），勿改。
- K-01 32/32（T0 21/21+T1 11/11，BLOCKED=0，真实双机+真实 NAT）**12-05 09:48 +08 按直接判
  pass 新规回填单项 pass（人工结论）**；K-04 同批回填单项 pass（配置上限 20 MB/s 越限 0、
  劣化 ≤1.99%、unavailable=0；保守代理突发与 foreground_full_window=false 保留为非争议观察）；
  K-02 继承 NFR-04；K-05 已按 v1.1（sha `160bce3b…adec`）由所有者判单项 pass；
  K-06 `g3_status=not_run`、6 条例外，不写 100%；K-07 实际发布组合 = Win/Linux/macOS x86_64
  （所有者 12-05 11:00 签，arm 暂不做、记 not_verified），Win/Linux 两包已构建未上传，
  macOS 包待 12-05 下午 Mac mini 构建回传；执行要求见 DOC-52
  `docs/06-plan/K07-MACOS-BUILD-REQUEST-2026-12-05.md`。既有两包 manifest commit 不同
  （Windows `7383ead…` / Linux `1428223…`，均 v2.4.191），不写「三包同 commit」。
- K-03 干净 soak 已于 12-04 23:00 +08 收口归档：`window_complete=true`/`gaps_gt_2s=0`/
  `crashes=0`/`sample_count=259041`/`rss_max=99053568 B`/fds 10011→10011；证据
  `kpi-k03-soak-complete-20261204T150022Z/`。**12-05 09:01 +08 所有者明示授权代判
  （「如果可以判 pass，那就判 pass」），助手按 DOC-43 v1.0 复核五项合格线全部满足、无
  unavailable/BLOCKED，回填 K-03 单项 pass（人工结论，非脚本置位）；留痕
  DOC-51 `OWNER-DECISIONS-2026-12-05.md`、CHANGELOG 2.4.224。** 工具 verdict 仍
  observation_only、report 的 observation 与六字段不动；**不写 G4 第二句达标**
  （K-04 已于 12-05 09:48 单项 pass，但 K-07/K-08 未收口）。
  K-08 72 h 采集中，P01/P02/P03/P04/P05 均已起（P02 12-04 11:02 +08 启动）；12-07 11:30 +08 导出描述性报告，窗口未满仍 not_verified。
- R-02 未关：v4 判据 `0ec153f8…6483` inconclusive；重采须新判据+新 sha。
- eD2k 已按 eMule 0.60d/aMule 2.3.3 pin 完成 AICH、SX2、LoginServer、KAD E4、TAG_SOURCEIP=0xFE、
  HELLO TCP/ACK 修复；真机仅单 server/单 LAN peer 观测，不写公网普遍可用，不判 pass。
  P0-01/P1-01 有真实帧但候选未验证可达；P0-09/P0-06/P0-05 有正反观测，P0-06 干净 A/B 未复现。
  P0-03 受控 209↔210 LowID 回调、UDP 0x94→0x9A reask、UDP 0x95 direct callback 均已观测；真 server 仍 0x34/0x38。
  P0-05 v2.4.223：768-bit DH+OS RNG、真 server 加密登录、UDP 0x97 解密、basic 握手；
  生产 `serve --require-obfuscation` 已强制入站握手并本地 TCP 回环，真 eMule 强制入站/多 server 未复测。
- v2.4.216 运行时推进（未提交时也要保持此口径）：P0-04 修正 v2 IP 为网络序八字节，真 eMule
  `0x85/0x86` 本地验签 `true`，但 eMule 侧 credit 持久化未证明；`--peer-client-id` 记录本次
  LOCALCLIENT 绑定值 112.5.60.4。P0-07 `serve --emule-queue [--seed-uploaders N]` 已用
  `EmuleUploadQueue`，受控夹具下真 TCP 回 extended `0x60` rank 1；早期 `0x5C` 12B 只是 codec 观测。
  P0-08 `compat i64wire transfer-server/transfer-client` 在 5 GiB 稀疏文件上跨 `u32::MAX`
  完成 `0xA3→0xA2` 落地 SHA-256 一致，但未接生产状态机、非双向。三项均 `evidence_valid_for_pass=false`。
- v2.4.217：`0x94/0x95` UDP 头修正为 `[0xC5][opcode]`（旧 TCP `0xE3+len32` 不会被 eMule UDP socket 路由）；
  `callback-live reask-buddy|reask-client|direct-peer|direct-client` 在 209↔210 真 UDP+TCP 受控走通；
  真 eMule 随机 buddyID 的 `0x94` 复探无回连，如实归档。P0-03 真 server `0x35` 与真 eMule buddy 仍未闭合。
- v2.4.218 P1-01：生产 `serve --shared-browse nobody|everybody` 接管 `0x4A/0x5D/0x5E`；
  nobody 臂与 209 `SeeShare=2` 一致（`0x4B` count=0 + 两条 `0x61`），everybody 臂与
  `SeeShare=0` 一致。请求端是本项目受控探针，真 eMule/aMule GUI 主动浏览我方未闭合。
- v2.4.219 P1-02：`compat a4af-live swap-probe` 用 OS 解析器真实解析 hostname，同一 IP:port
  source 走 `Reused → decide_swap → apply_swap`；`www.qq.com` 解析两 IP、受控 peer 回 0x4C。
  未接生产下载调度、无多文件同源真机下载。
- v2.4.220 P1-03：`compat comments-live notes-probe` 对 209 eMule 完成真 UDP
  `0x45` STORENOTES ACK 与 `0x35→0x3B` 读回，note tag/聚合一致；合成责任区内 target，
  未接生产 notes 调度、GUI 持久化与公网 KAD。
- v2.4.221 P1-06：`declared_unused::dispatch_inbound` 已接 `udp-server stat|search`
  与 `compat declared-unused-live probe` 的真实 UDP 收包路径；本地 echo 5 帧全 `Ignore`，
  真 public server 与 209 KAD 发 no-op 后 `reply_count=0`。v2.4.223 已接生产 daemon
  `spawn_udp` 的 `0xE3/0xE4` 二进制收包路径，`/status` 报只读计数；仍不生成回复、不判 pass。
- v2.4.222：P0-03 用 209 真 userhash 登录真 server，209 HighID / 210 LowID 两臂 `0x1C` 后仍只有
  `0x34/0x38`，210 无 UDP callback。P0-04 `emule-probe --request-file` 验签后发 `0x48`，真 eMule
  回 `0x55 len=0` 后超时，`clients.met` 与 `eMule\logs` 均无 credit 持久化证据。P1-01 源码确认
  `MP_SHOWLIST=10106` / `IDC_CLIENTLIST=2630`，跨进程送 `WM_COMMAND` 可送达，但编排连接先被
  eMule 关闭（`os error 10054`），无 browse opcode/counter。P0-07 对真 eMule 发 `0x48`：
  重启后收到 `0x4C`、`0x55 len=0` 后超时，`rank_opcode` 为空。四项仍 `evidence_valid_for_pass=false`。
- v2.4.223：P1-06 `dispatch_inbound` 接入 coldrevived 通用 UDP 收包，3 条测试含真实 UDP socket；
  P0-05 `accept_server_handshake` + `serve --require-obfuscation` + `Link` RC4 收发，
  本地真实 TCP 回环完成握手并往返 `0x4A`。两者均 `evidence_valid_for_pass=false`；
  PROTO v2.26、DOC-49 v2.7（§0.1.16）、CHANGELOG v2.4.223。
- 未闭环：P0-03 真 server/KAD buddy；P0-04 eMule credit 持久化；P0-07 真 eMule 排队对拍；
  P0-08 生产状态机/双向真机；P0-05 真 eMule 强制入站/多 server；
  P1-01 真 eMule GUI 反向浏览、P1-02 生产下载调度/多文件同源真机、
  P1-03 GUI 评论持久化/生产 notes、P1-06 公网行为差异（daemon gate 已接）；公网 119 KAD BLOCKED。
  WebUI 八页已接（无消息/IRC），页面完成≠功能完备。
- 回归：v2.4.222 首轮 `server_satisfies_amule_style_sliding_window` 因 Windows os error 10060
  flaky FAIL；隔离 8/8、干净全量 921 passed / 0 failed / 3 ignored（pre-existing cr-nat fairness
  probes），docs check 77 份通过；三轮均归档。v2.4.218 两条 `loopback_transfer` 同类 flaky 也保留。
  `server_satisfies_amule_style_sliding_window` 为历史 flaky，不隐藏。
  卡点权威：`docs/06-plan/M3-REMAINING-BLOCKERS-2026-11-27.md`。

## 环境与操作坑
- 本机 210；209 Windows eMule（KAD UDP 41296/TCP 31969，SSH `bemin`/`Qgsw@0016` 经所有者授权）；
  221 家宽 EIM；222 对称 NAT；云 119.29.150.254 / 82.157.68.159。
  SSH key `$TEMP/crkeys/id_ed25519`，fp `SHA256:6/nRT1Tz/kLXxyymnNIRl83zcA0H7UU8W19eWt1Cy+k`。
- 压测用 222，221 只留空闲 soak；221 部署用 `git bundle`；离线构建 `CARGO_INCREMENTAL=0`、
  `PATH=/root/.cargo/bin:/usr/bin:/bin`；远端后台一律 `systemd-run --collect`，不用 nohup。
- 209 eMule 需在交互会话运行：用计划任务 `ColdRevive-Emule-Restart` + 8.3 路径
  `C:\PROGRA~2\eMule\emule.exe`；优雅关闭用 PsExec `-i 2` 调 `CloseMainWindow`。
  eMule 日志在 `C:\Program Files (x86)\eMule\logs\`，不在 `config\logs`。
- Linux 二进制按目标最低 glibc 构建（24.04 产物在 221/222 2.37 失败）；cargo 1.75 不认 lockfile v4。
  T1 real 的 B 必须 `--setenv=HOSTNAME=ubuntu-221`；非回环绑定必须 `api.rpc_secret`。
- 1 万做种需 `RLIMIT_NOFILE=200000` 且 `engine.max_active_seeds` 显式设任务数；下载侧 `engine.dir` 必须空；
  看板 tunnels/sent 不等于对端收到，看 tunnels_alive 与落地 md5。
- 打洞入向需握手唤醒，重打前重发现映射，退避加 jitter，SSH 在 barrier 前建。
  每次测试跑 `scripts/archive_test_run.py`，FAIL/BLOCKED 也归档；新证据登记 `.gitattributes -text`；台账入库前核 command。

## 沟通约定
- **测试判 pass 新规（2026-12-05 09:13 +08 所有者修正，覆盖此前「不代判」口径）**：
  以后测试按冻结判据复核，**结果达到合格线且复核无问题的，直接判 pass**，不必再逐项等
  所有者明示授权；**有争议的（口径冲突、证据缺口、unavailable/BLOCKED、判据 sha 变更、
  不可外推等）不自行拍板**，列出具体争议点再交所有者决定。仍守红线：六字段不代签、
  脚本/工具 verdict 与 observation 原样、人工结论另记、不写 G4 第二句整体达标、
  不报成功率、不外推公网。单项 pass 不代表整体通过。留痕同下。
- 需所有者拍板时禁止只写「待决定」，必须五段式：①一句话问句 ②为何卡在所有者 ③选项表及利弊
  ④建议与理由 ⑤不决定的后果。落点 `docs/06-plan/OWNER-DECISIONS-YYYY-MM-DD.md`；聊天给结论，细节放文档。
