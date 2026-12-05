# K-01 受控环境死种复活 —— 补齐 T1 real 后的观测记录

> 归档时间：2026-11-30T14:10:44Z。判据：[DOC-43 v1.0](../../../../docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md)，
> sha256 `25630fb3082866346ac363f96703baeb2a1b8680e61fd34d9756552e7bd1df50`（签署后未改）。
> 本文件只记录**真实观测**，不自动置 pass，不写 G4 第二句达标，不改六个门禁机器字段。

## 1. 结论口径

| 项 | 值 |
| :--- | :--- |
| T0（`t01-real.json`） | `--mode real`，21/21 PASS，0 FAIL / 0 BLOCKED / 0 SKIP，`evidence_valid=true`，`reason=真实链路全部通过` |
| T1（`t1-real.json`） | `--mode real --refresh-nat`，11/11 PASS，0 FAIL / 0 BLOCKED / 0 SKIP，`evidence_valid=true`，`reason=真实双机 + 真实 NAT 全链路通过` |
| K-01 分母 | T0 与 T1 用例集内「应复活」用例，按 ID 唯一计数：21 + 11 = **32** |
| 观测结果 | **32/32 满足合格线，BLOCKED=0**；按已签口径不再是 `not_verified` |
| 人工结论 | 原留空（2026-11-30）；2026-12-05 按 DOC-51 程序决定回填单项 pass（见 §7）。仍不写「G4 第二句达标 / 公测 KPI 达标」 |

T1 早前那次 nic 单机预检（`evidence_valid=false`）原样保留在
`tests/ARCHIVE/evidence/kpi-sampling-20261130T134116Z/`，未被本轮结果回写或抹除。

## 2. 环境身份（真实取证）

| 项 | A（holder） | B（requester） |
| :--- | :--- | :--- |
| host | `192.168.1.210`（本机物理网卡） | `192.168.1.221`（第二台物理主机） |
| machine_id（`/health`，取自运行环境） | `DESKTOP-DJQSC95` | `ubuntu-221` |
| 守护进程 | `target/debug/coldrevived.exe`，sha256 `2e1dd800…f2` | `/opt/cr-t1-head/target/debug/coldrevived`，sha256 `7f41d5ac…b0` |
| CLI | `target/debug/coldrevive-cli.exe`，sha256 `e040dea0…ca` | `target/debug/coldrevive-cli`，sha256 `bef15fb6…d0` |
| 下载器 | Rayburst `aria2-next.exe` 3.1.0，sha256 `12bbd48d…aa` | `aria2c` 1.36.0（apt 安装） |
| 端口 | 17800 / 17801 / 17802 | 17900 / 17901 / 17902 |

`two_distinct_hosts=true`、`real_nat=true`、`observation_source=real`、`scope=two-hosts-real-nat`
均来自报告 `environment` 字段，不是推断。A/B `machine_id` 与 `host` 均互异。

## 3. 远端环境如何打通（可复现）

1. 本机 `git bundle create /tmp/cr-t1-head.bundle HEAD`，scp 到 221；远端
   `git clone /tmp/cr-t1-head.bundle /opt/cr-t1-head`，提交 `14282235858d98e581a29951086004ee6776b5f5`
   （与本地 HEAD 一致，非 tar 快照，避免 `git_commit=unknown`）。
2. 远端 `CARGO_INCREMENTAL=0 cargo build --offline --bin coldrevived --bin coldrevive-cli`；
   `apt-get install -y aria2`。
3. `--prepare-only` 生成可移植 `t1-config.json`（A/B host 改为 192.168.1.210 / 192.168.1.221），
   连同 golden 夹具与样本拷到远端同相对路径。
4. 远端 `systemd-run --unit=cr-t1-b --collect --setenv=HOSTNAME=ubuntu-221
   --working-directory=/opt/cr-t1-head <daemon> --config … --node-id B
   --bind 192.168.1.221 --self-host 192.168.1.221 --workdir … --downloader /usr/bin/aria2c`。
   `HOSTNAME` 必须显式设置：守护进程的 `/health.machine_id` 读 `COMPUTERNAME`/`HOSTNAME`，
   systemd 单元默认不带这两个变量，否则报 `unknown` 并使双机守卫失败。
5. 本机以 `T1_REMOTE_PRESTARTED=1` 执行正式 harness，带 `--refresh-nat` 现场采 STUN。

## 4. 量具改动（已登记，未改判据/用例）

- `tests/e2e/t1/t1_accept.py` 的 `_write_config()` 增加 `api.rpc_secret` 写入
  （sha256 `73f2ee1eb469582921827c41d5393e42af3873d451c209dd3c87a3f9e98e9b8f`）。
  原因：`cr_api::validate_exposure` 要求非回环绑定必须配置 `api.rpc_secret`，
  否则 A/B 都无法启动；值取自 `T1_RPC_SECRET`，默认 `coldrevive-t1-local-only-secret`，
  仅用于受控验收配置。T1-10 本身也断言「非回环监听须配置 rpc_secret」。
- **未改**：判据文档、用例集、断言逻辑、阈值、`evidence_valid` 生成条件。
- 远端配置副本 `t1-config-remote-B.json` 中 `api.rpc_secret` 已打码，
  因此与远端原文件 sha `e9b45e4f…cc19` 不同；未打码值只存在于两份运行环境中。

## 5. NAT 边界

现场 STUN 两份：`t1-nat-20261130T141003Z.json`（映射 `112.5.60.4:54064`）与
`t1-nat-20261130T141021Z.json`（`112.5.60.4:54071`），均 `public_udp_egress_ok=true`，
`nat_type_observed=cone_or_no_nat (confidence=medium)`。
这是**同一出口的双主机**样本，只证明本次受控链路闭环；
不是四类 NAT 矩阵、不是 CGNAT、不是公网可达率，按 ADR-012 不报成功率。

## 6. 未改动项

- 六个门禁机器字段零改动：`g2_claim=true`、`s6_status=not_run`、
  `evidence_valid_for_pass=false`、`auto_pass=false`、`runtime_verified=false`、
  `counts_toward_nfr02=false`。
- K-02 继承已关闭证据；K-03～K-08 本轮未采，状态不变。
- 法务结案按 22:01 所有者决定另记在
  `tests/ARCHIVE/evidence/kpi-sampling-20261130T134116Z/LEGAL-ADDENDUM.md`。

## 7. 人工结论（2026-12-05 09:48 +08）— K-01 单项 pass

按所有者 09:13 +08 确立的程序决定（达标且复核无问题直接判 pass），复核本目录
sha 验证过的真实证据后回填：**K-01 单项 = `pass`（人工结论，非脚本置位）**。

- 判断依据：判据 DOC-43 v1.0 K-01（sha `25630fb3…1df50`，采样前冻结）要求
  「分母内 100% 复活；`BLOCKED>0` 整项记 `not_verified`」。T0 21/21、T1 11/11
  共 32/32 全部 PASS，两份 `evidence_valid=true`，`failed=0`、`blocked=0`、
  `skipped=0`；真实双机 + 真实 NAT，公网不进分母。MANIFEST 七个文件 sha256
  与判据文档 sha 均复核一致，无 `unavailable`/`BLOCKED`、无口径或证据缺口。
- 留痕：`docs/06-plan/OWNER-DECISIONS-2026-12-05.md`（DOC-51 §人工结论）。
- 边界：只覆盖 K-01 一项；**不写 G4 第二句达标**（K-07/K-08 未收口）。
  `t01-real.json` / `t1-real.json` 原始报告与工具字段未改，六个门禁机器字段零改动
  （`g2_claim=true`、`s6_status=not_run`、`evidence_valid_for_pass=false`、
  `auto_pass=false`、`runtime_verified=false`、`counts_toward_nfr02=false`）。
  不外推公网、不报成功率；单项 pass 不代表整体通过。
