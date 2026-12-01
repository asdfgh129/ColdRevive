---
doc_id: DOC-44
title: 邀请制公测运行数据聚合口径（K-08）
category: 计划
version: 1.1
status: 口径、量具与采集端已就绪；DOC-48 v1.2 的 72 h 窗口已生效；文案与节点已批准；实采启动中
owner: 项目所有者
updated: 2026-12-01
---

# 邀请制公测运行数据聚合口径（K-08）

> 依据：[DOC-43 K-08](PUBLIC-BETA-KPI-2026-11-30.md) v1.0（sha `25630fb3…df50`）、
> [ADR-012](../02-architecture/adr/ADR-012-r04-best-effort.md)、NFR-11 脱敏要求。
> 本文只定义**怎么记**，不产生任何通过结论。

## 1. 观察窗口与纳入

- 观察周期：**72 h（3 天）**，按每个受邀节点**实际启用时刻**算起（DOC-48 v1.2，sha `ba53d508…891a5`）；
  221 因 K-03 soak 延后起算，不倒填。DOC-43 v1.0 的 14 天口径不再适用于新窗口。
- 只纳入**明确同意采集**的节点；`consent != true` 一律排除并计数，不猜测、不补默认值。
- 节点标识必须先脱敏为不可逆 `node_hash`；原始 IP / 端口 / 文件名不进导出。
- 同一节点同一天可有多条事件，节点数按 `node_hash` 去重，事件数按原样计。

## 2. 只做描述性记录

按已签口径 **不设数值合格率**。导出只给：

| 字段 | 含义 |
| :--- | :--- |
| `consented_nodes` | 明确同意采集的去重节点数 |
| `excluded_no_consent` / `excluded_invalid` | 未同意 / 格式或窗口外事件数 |
| `by_environment` | 每类环境观察到的路径计数（路径名按 ADR-016 区分） |
| `paths_observed` | 被实际观察到的路径汇总 |
| `failure_reasons` | 可解释的失败原因计数 |

禁止从这些计数推导「成功率／可达率／SLA」；ACK 不等于可发现，
`punched-direct` / `direct-via-static-dnat` / `relay` 不得互相冒充。

## 3. 量具与证据

- 采集端：`src/bins/coldrevived/src/beta_telemetry.rs`（opt-in，默认关闭，字段与消费端契约一致）。
- 消费端：`scripts/export_beta_metrics.py`，输入脱敏 JSONL，输出带 schema 的聚合报告。
- 无输入数据时输出 `status=not_verified`，**不生成空聚合**，不把 0 条记成 0% 成功。
- 本轮证据：`tests/ARCHIVE/evidence/kpi-k08-baseline-20261130T145800Z/`。
  量具与口径已就绪，但当时**没有同意采集的 14 天数据**，K-08 仍 `not_verified`；
  该基线按 v1.0 原样保留，不因 v1.2 改标签。
- 2026-12-01 复核确认：仓库与 221/222 上都不存在带 `consent=true` 的受邀节点事件；
  缺口是**外部没有受邀公测节点与同意记录**，不是导出量具缺失。不得用内部测试日志
  改标签冒充同意数据，也不得据此生成空聚合或成功率。
- 2026-12-01 补查（历史缺口）：原仓库只有 `scripts/export_beta_metrics.py` 这个**消费端**，
  客户端侧没有 `consent` opt-in 与脱敏事件导出。该缺口已由
  `src/bins/coldrevived/src/beta_telemetry.rs` 补齐：默认 `consent=false`，
  明示同意且配置 `events_file` + `node_salt` 后才按周期写出 JSONL；
  `path` 归一到 ADR-016 三类，`failure_reason` 去 IP/端口，72 h 窗口外不再产出。
  同意文案与节点登记见 [DOC-47](BETA-CONSENT-2026-12-01.md)，已于 2026-12-01 14:37 +08 获批。
- 2026-12-01 量具修复：原导出脚本在「事件文件存在但没有任何 `consent=true` 有效节点」
  时会把 `status` 写成 `observed_descriptive`，等于生成空聚合。现已改为仍记
  `not_verified` 并写 `blocker`；用无同意 / 有同意两份合成事件做脚本自检（不进证据包）
  验证两种分支。数据缺口本身未变，K-08 仍 `not_verified`。

## 4. 与门禁的关系

- 本文不替代 G4 第二句的 K-01～K-07；K-08 只提供描述性运行记录。
- **关闭条件**：实现同意 opt-in 与脱敏事件导出 → 真实受邀节点同意后按 DOC-48 v1.2 跑满 72 h →
  用 `scripts/export_beta_metrics.py --window-days 3` 导出含 `consented_nodes>0` 的描述性报告 →
  人工核对环境路径与失败原因可解释后回填单项结论。这里没有数值合格率，
  「关闭」指证据完整，不是「成功率达标」。
- 六个门禁机器字段不改；不写「公测达标」。
