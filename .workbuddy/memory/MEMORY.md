# ColdRevive 长期记忆（2026-12-01，v2.4.202）

> 细节查 `CHANGELOG.md`、`docs/06-plan/M3-REMAINING-BLOCKERS-2026-11-27.md`、`tests/ARCHIVE/`；
> 逐日过程查 `.workbuddy/memory/YYYY-MM-DD.md`。本文件只留红线、现状与踩过的坑。

## 一、门禁红线（六字段一个都不许动）
- `g2_claim=true`（人为声明）；`s6_status=not_run` / `evidence_valid_for_pass=false` /
  `auto_pass=false` / `runtime_verified=false` / `counts_toward_nfr02=false` 是工具字段，
  含义是「工具不替人下结论」。脚本只输出观测，不自动 pass；降判据 ≠ 降证据。
- EX-1 公平性仍 **FAIL 78/80**，判据 sha `0671a173…` 未改；禁止写「公平性达标/带例外 PASS」。
  v2 单机 netns 四判定臂 10/10 只作观测，不外推公网。
- macOS NFR-02 仍 5 pass / 1 not_verified；**不得**写「三平台达标」。
- 只认真实 CLI/HTTP/文件/STUN/tcpdump 证据；缺失即 BLOCKED/FAIL。**不报成功率/可达率**（ADR-012）。
- 三种「直连」不得互冒（ADR-016）：`punched-direct` / `direct-via-static-dnat` / `relay`。
- 法务：2026-11-30 22:01 所有者决定以 21:39 陈述「法务书面意见为同意」直接结案；
  S8 `written_opinion_received=true` / `resolution=reviewed`、
  `third_party_counsel_document=false`、风险自担，R-11 结案。
  **不得写「已取得第三方书面法律意见」或「L1～L6 已获法律认可」**。

## 二、当前状态
- G4 第一句：S-1～S-8 按判据 v2（sha `a1ad7c18…80065`）全部成立，S-6 五层双机补齐；
  第三句按上述决定结案；第二句公测 KPI 仍有 K-03 干净 72 h 未收口、K-08 72 h 同意窗口采集进行中，
  **G4 三句整体仍不可宣布通过**；K-05 已按 v1.1 由所有者回填单项 pass。
- DOC-43 v1.0 公测 KPI 已签冻结，sha `25630fb3082866346ac363f96703baeb2a1b8680e61fd34d9756552e7bd1df50`，
  **勿改文件**（其中状态是签署时点）。
  - K-01：T0 21/21 + T1 real 11/11 = 32/32、BLOCKED=0、`evidence_valid=true`；
    证据 `tests/ARCHIVE/evidence/kpi-k01-complete-20261130T141044Z/`；只记观测，不代签 G4。
  - K-02 继承已关闭 NFR-04（221↔119 各 30 条，281/230 ms）。
  - K-03：首轮因同宿主压测造成 123 个 >2 s 采样间隔（最大 72 s）已作废，证据
    `kpi-k03-contaminated-20261201T024500Z/`；量具加 `gap_sec`/`read_ms`。
    干净窗口在 221 `k03-soak-v2`（`/opt/cr-k03-72h-v2`），12-01T02:42Z 起、
    约 12-04T02:42Z 结束（=10:42 +08；此前写成 10:42Z 是时区混写）。`report.json` 已于
    12-04T02:43Z 生成，`window_complete=true`、`gaps_gt_2s=0`、`crashes=0`（仅观测）；
    自动化 12-04 23:00 +08 收口，勿提前判定 pass。
  - K-04：已用只读 `seed-tasks` 逐任务计数隔离后台上行（守护进程新增命令），
    1 基准 + 3×10 min：劣化 0.18/0.69/1.99%，配置 QoS 上限 20 MB/s 逐点越限 0 次；
    `foreground_full_window=false` 与更严格代理的突发点如实保留，脚本不置 pass。
    证据 `kpi-k04-v2-uplink-20261201T020900Z/`；旧 `kpi-k04-uplink-*` 是混前台的观测。
  - K-05：2026-12-01 11:19 所有者指示「按合理情况修改判据」，签 B′：新建
    `PUBLIC-BETA-KPI-2026-12-01.md` v1.1，sha
    `160bce3bbaef62fccfdc41aea47d650e021effec3052810d5e62eaff6721adec`，**仅替换 K-05**，
    污染比例 2%、95% 合格线与分母规则不变；DOC-43 v1.0 未改。v1.0 的 50% 污染观测
    `0.516/0.513/0.4835` 只作诊断，证据 `kpi-k05-pollution-v2-20261201T024400Z/`。
    按 v1.1 在 222 重采 3×100 得 `0.981/0.978/0.978`、0 超时，证据
    `kpi-k05-v11-20261201T032059Z/`；所有者 11:36 明示「K-05 判 pass」，
    已人工回填单项 pass（脚本未自动置位）。生产 CLI 需 `--index-envelope plain`。
  - K-06：8 行均有真实互操作素材、6 条例外，机器 `g3_status=not_run`、人工
    `closed_with_exceptions`，不写 100%。
  - K-07：Windows/Linux x86_64 release 包分别 5.73/6.24 MB（SI 限 60 MB），
    尚未上传发布渠道；macOS/aarch64 `not_verified`。
  - K-08：DOC-44 聚合口径 + `scripts/export_beta_metrics.py`（消费端）与采集端
    `src/bins/coldrevived/src/beta_telemetry.rs` 均已建（默认 consent=false，明示同意才写脱敏 JSONL，
    路径按 ADR-016 归一，failure_reason 去 IP/端口）。2026-12-01 14:37 所有者批准 DOC-47
    文案与 BETA-P01～P05，并按 DOC-48 v1.2 把周期 14 天改为 **72 h**（新 sha `ba53d508…891a5`，
    DOC-43 v1.0 / DOC-46 v1.1 未改）。`window_days=3`，节点 `period_secs=3600`，salt 各节点本地保管。
    P01/P03/P04/P05 已起采并写出脱敏事件；P03 首启因 glibc 2.37 与 24.04 产物不兼容失败，
    已在 222 按同一 commit 重编兼容二进制（sha `821f3707…39a06fe`）并于 08:26:17Z 启动成功。
    P02/221 已预置同一兼容二进制与配置，等 K-03 soak 收口后由一次性任务启动（12-04 11:00 +08）。
    证据 `k08-72h-start-20261201T070521Z/`（含节点快照与 7 条早期事件，仅描述性）；
    **窗口未满仍 `not_verified`**，12-07 11:30 +08 自动导出描述性报告，是否判 pass 由所有者决定；
    不设数值合格率。跨机分发 Linux 二进制必须按目标机最低 glibc 构建。
- R-02 未关闭：v2 触帽、v3 误用 keyword-key、v4 判据
  `0ec153f8…6483`（24 key / 674.74 s）verdict `inconclusive_probe_capability`；
  后续重采必须新判据 + 新 sha，不能调阈值解释旧数据。
- eD2k 2026-12-01 两批补齐：①裸 `ed2k://` 下载（`RemoteFile` + 最终 `ed2k_hash` + 0x52 hashset
  对已收字节逐块校验；CLI/daemon `--link --out`）与 KAD 源字典 `0x44/0x34` 生产发包
  （`publish-source/search-source` + `highid_source_tags`）；②按 209 上 eMule 0.60d 同版本源码
  `irwir/eMule` @ `033762b` 逐字节 pin 后实现 AICH（0x9B/0x9C）、SX2 v4（0x83/0x84）、
  本地 credit 账本/队列排序、LoginServer（0x01/0x40/0x16/0x33），CLI 增加 `aich/sources/credits/server-search`。
  2026-12-03 真机闭环：① `server::read_frame` 支持 `0xD4` zlib，209 对 `85.121.5.137:4232`
  取得真实 `0x40` + 一帧 `0x33`（300 条）；②真 eMule 0.60d `0x9C` AICH 单 Part 13 叶、
  120 MB 跨 Part 53 叶逐块 SHA-1 通过（旧校验器三态语义 bug 已修）；③活动上传关系下真 eMule
  回 `0x84` SX2 v4 一条候选，`sources` 探针需 `CT_EMULE_MISCOPTIONS2` bit 10，`--file-id` 只读诊断。
  209 `addresses.dat` 补 serverlist URL 消除启动对话框，eMule 在 31969 监听并索引共享文件。
  证据 `tests/e2e/w25-daemon/reports/ed2k-*-real-emule-20261203.json` 与 server-login 20261202。
  **仍不得写「公网 eD2k 普遍可用」**：上述只是单 server / 单 LAN peer 观测，KAD 源发布/搜索、
  真 eMule credit 互认、R-02 与六门禁字段仍未关闭。2026-12-03 18:19 所有者决定解除 ADR-011 L2
  对 TCP 混淆、secure identification/RSA、>4 GiB I64、server 文件源发现的排除，并按 P0-P2 新增
  22 个源码 pin 模块（详见 `docs/06-plan/ED2K-EMULE-GAP-CHECKLIST-2026-12-03.md`）。但 RSA/DH keygen
  仍为外部注入、credit 不得冒充 eMule 已验证积分。2026-12-03 20:15 补：P0-01 `get-sources` 与
  P1-01 `shared-browse` 已接 CLI 并取得真实 server 0x42/0x44 与真 eMule 0x4B/0x5F/0x60/0x61
  观测（209 的 SeeShare 临时改 0 后已按备份恢复并复测）；其余 20 个模块仍未接 socket，
  这两条链路也不判 pass，候选/列表未验证可达。
- 2026-12-03 21:20 再接三条：P0-09 `udp-server`（真实 server UDP 端点 = TCP+12，0x97/0x99 十帧十条）；
  P0-06 `offer-files`（known.met 0x0e 往返 + 真实 0x15；一次发布被独立连接持续见到、一次干净 A/B 未复现，
  正反都归档）；P0-05 `obfuscated-handshake`（真 eMule 接受非 DH basic 握手，DH 仍注入）。
  共五项真机观测，均不判 pass；剩余 17 个模块未接 socket/真机。
- 2026-12-04 KAD E4 帧修复：生产 `publish-source/search-source` 曾把 KAD UDP 误套 eD2k TCP
  `<E3><len32>`；改 `<E4><opcode>` 后，209 真 eMule 0.60d 与 222 真 aMule 源字典均取得
  `0x4B` ACK + 反向 `0x3B` 命中（source_id 与声明 ID 一致）；209 在责任区 `--key-hex` 下
  关键词 `0x43/0x33` 闭合；222 关键词随后在 v2.4.213 也闭合（见下）。
  `TAG_SOURCEIP` 实测 `0xFE`，`candidate_host` 用它而非节点 IP。**不写公网普遍可用，不判 pass**；
  P0-04 credit 互认 / P0-07 队列接管 / P0-08 / P1-01 / P1-02 / P1-03 / P1-06 真闭环仍未做。
- 2026-12-04 v2.4.213：HELLO_REQ 的 `<tcp u16>` 必须非零且等于对外 TCP 端口；**不得置
  `TAG_KADMISCOPTIONS=0x04`**，因 aMule 2.3.3 `Process2HelloRequest → AddContact2(outRequestsACK=NULL)`
  会 wxFAIL（日志 `KademliaUDPListener.cpp:AddContact2:410`）。生产 CLI 已改；222/119 断言计数归零，
  222 关键词 `0x43/0x33` 命中；119 仍 firewalled 且源发布/检索无 ACK，公网 KAD 仍 BLOCKED。
  P0-03 增加 `cr_ed2k::stack::CallbackController`，CLI probe-server/harness 都经它解析 callback 帧并给连接提示，
  真 server 仍只回 `0x34/0x38`，未闭合。`scripts/monitor_running_tests.py` 的 221 SSH 用户是 `root`。
- 2026-12-04 v2.4.214：新增 `compat callback-live|secure-ident-live|queue-live`。209↔210 受控 relay 上
  `0x1C(target=HighID)`→extended 23B `0x35`(192.168.1.209:47852)→`CallbackController`→真实跨机回连+
  `0x01/0x4C` userhash 一致；relay 非公网 server，真 server 15 s 重试仍 `0x34/0x38`/hint=null。
  `0x87/0x85/0x86` 跨机双向验签通过但 RSA 为 `from_components` 注入、challenge 固定，非真 credit 互认；
  12B `0x5C` rank 3 跨机发收/decode 通过但未替换 `stack.rs::UploadQueue`。均 `evidence_valid_for_pass=false`，
  不判 pass；PROTO v2.17 / DOC-49 v1.8，P0-LIVE-209-210 已归档。
- 2026-12-04 v2.4.215 P0-05 混淆闭环：`obfuscation.rs` 补自包含 768-bit 模幂 + OS CSPRNG，
  真实 128-bit `a` / 96B `g^a/g^b` / `S=(g^b)^a mod p`，修正 client 侧误把服务端 `g^b`
  当 marker+padlen（eMule 只读 96 B）。新 `obfuscated-server-handshake` 在 85.121.5.137:4232
  完成 DH + 加密 `0x01/0x40`（LowID `0x001cbcf0`）；`udp-server search --obfuscate` 用
  `udp_key=0x9297f91d`/端口 4246 解密 10 帧 `0x99`；209 eMule basic 握手改 OS RNG 后仍接受。
  三条路径均 `evidence_valid_for_pass=false`，不判 pass；PROTO v2.18 / DOC-49 v1.9，
  证据 P0-05-OBFU 已归档。强制加密入站偏好与多 server 仍未单独复测。
- 2026-12-03 20:50 WebUI：`cr-api::webui` 已扩为八页（搜索/传输/共享/KAD/服务器/连接端口/目录/限速设置，无消息/IRC），数据走 `coldrevived::ui_api` 的 `coldrevive.ui*` 只读 JSON-RPC；`uiAction` 是唯一写方法且纳入 mutating 鉴权。`uiServerSearch` 复用真 server 登录/搜索，公网 server 必须显式 allow_public。页面完成 ≠ eMule 功能完备，DOC-49 §0.2 已逐页列出 P0-06/P2-02 等未闭合项；WebUI 冒烟不判 pass。
- 回归历史 910/0/0（2026-12-04 v2.4.215，P0-05 DH 单测加入后；909/0/0 为 v2.4.214 最终复跑；v2.4.213 callback controller + HELLO ACK 修复后亦 909/0/0；905/0/0 为 v2.4.211，KAD E4 帧修复后；869/0/0 为 2026-12-03 v2.4.207，P0-05/06/09 CLI 接线后；865/0/0 为 v2.4.206 WebUI 八页接线后；v2.4.205 为 859/0/3，早期 629/0/3 曾遇瞬时 LNK1104，重跑通过）；
  `cr-ed2k::server_satisfies_amule_style_sliding_window` 是历史 flaky（os error 10060），
  隔离单跑与全量复跑均过，不隐藏也不宣称已修。
- W6.7 punched-TCP BT 一条路径一个环境闭合（1 048 576 B、md5 一致）；不外推成功率/多 NAT。
- 剩余卡点权威：`docs/06-plan/M3-REMAINING-BLOCKERS-2026-11-27.md`。

## 三、环境与操作坑
- 本机 `192.168.1.210`；209 `192.168.1.209`（Windows/DESKTOP-CCE53RF，非 firewalled eMule：
  KAD UDP 41296、TCP 31969；OpenSSH 用户名 `bemin`、密码 `Qgsw@0016`，所有者 2026-12-01
  明示可入库）；221 `192.168.1.221`（家宽 EIM，出口 112.5.60.4）；222 `192.168.1.222`
  （对称 NAT）；云 119.29.150.254 / 82.157.68.159（Ubuntu，轻量应用服务器，
  规则在「实例→防火墙」且按协议分开）。SSH key 在 `$TEMP/crkeys/id_ed25519`；
  2026-12-01 临时目录清理后原私钥不可恢复，已按同路径重建并授权到四节点，
  fingerprint `SHA256:6/nRT1Tz/kLXxyymnNIRl83zcA0H7UU8W19eWt1Cy+k`，勿再当作原 key 字节。
  209 已用同一公钥授权；日后密码若轮换需同步更新本条。
- 所有者 2026-12-01 指示：**后续压测用 222**（同一用户名/密码与 SSH key），221 只保留空闲 soak，
  避免压测把 K-03 的 1 Hz `/proc` 采样拖出 >2 s 间隔。
- 221 部署当前代码用 `git bundle` 保留 commit（别用无 `.git` 的 tar）；离线构建需
  `CARGO_INCREMENTAL=0` 与 `PATH=/root/.cargo/bin:/usr/bin:/bin`。远端后台一律
  `systemd-run --collect`，不要 `nohup … &`。推食用 SSH，HTTPS 会 schannel 断。
- Linux 二进制按**目标机最低 glibc**构建：24.04（glibc 2.39）产物在 221/222（2.37）会报
  `GLIBC_2.38/2.39 not found`；跨机分发前先 `ldd --version`，必要时在 222 上按同一 commit 重编。
  cargo 1.75 不能解析 lockfile v4；1.100 + 本机 sparse registry 缓存可离线/在线混用。
- T1 双机 real：B 必须 `--setenv=HOSTNAME=ubuntu-221`，否则 `/health.machine_id=unknown`；
  非回环绑定必须 `api.rpc_secret`（harness 已按 `T1_RPC_SECRET` 注入）。
- 1 万做种任务需把 `RLIMIT_NOFILE` 软上限抬到 200000，否则 `Too many open files`；
  `engine.max_active_seeds` 要显式设为任务数，否则活跃池只有 8，上行采样全 0。
- 下载侧 `engine.dir` 必须为空（否则假 complete/全零）；每次跑前清空 downloads。
  看板 `tunnels`/`sent`/`bytes_relayed` 不等于对端收到，看 `tunnels_alive` 与落地 md5。
- 打洞入向必须握手唤醒；重打前重新发现映射；两侧同实现会锁相，退避加 jitter；
  SSH 连接要在 barrier 之前建。1:1 EIP 是全端口端口保持 NAT，不是「没开」。
- 证据归档：每次测试后跑 `scripts/archive_test_run.py`，FAIL/BLOCKED 也归档；
  新证据目录要登记到 `tests/ARCHIVE/evidence/.gitattributes` 的 `-text`，否则 sha 不可复现。
  台账入库前肉眼核对 command 行（脚本会给路径加本地仓库前缀）。

## 四、沟通约定（硬要求）
- 需要所有者拍板时禁止只写「待决定/口径未决」；必须五段式：①一句话问句 ②为什么卡在所有者
  ③选项表每项利弊都写 ④我的建议+理由 ⑤不决定的后果。
- 落点固定 `docs/06-plan/OWNER-DECISIONS-YYYY-MM-DD.md`；`OPEN-QUESTIONS` 只放技术待定项。
- 聊天给结论与判断，细节放文档，每条不超过一屏。
