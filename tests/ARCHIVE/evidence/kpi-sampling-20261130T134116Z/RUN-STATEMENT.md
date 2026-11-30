# 公测 KPI 采样轮次声明（2026-11-30 21:41+08:00）

## 判据与身份

- 判据：[DOC-43 公测 KPI 定义表](../../../../docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md) v1.0，
  sha256 `25630fb3082866346ac363f96703baeb2a1b8680e61fd34d9756552e7bd1df50`
  （四组口径 2026-11-30 20:41 由所有者全签 A；记录见 DOC-40 附录 B）。
- 二进制：`coldrevived.exe` sha256 `2e1dd800cbd49e2e1e6d8a8ce25c83bc34edc91de90ee8d496612df4221233f2`
  （与 G4 安全验收 Windows 轮同一二进制）；`coldrevive-cli.exe` sha256
  `e040dea01bcfa4854d53324f9d00386c64ede4077f38651d6d1dc6bfb2d34eca`；
  下载器 `aria2-next.exe` sha256 `12bbd48dfd2c86f55419bf92b196dd3aedd6983116b5ce10c85d27a5a76c2baa`。
- 平台：Windows 11，Python 3.13.12；T0 为 127.0.0.1 双实例，T1 预检为 nic 地址模式。
- 工具只输出观测值；**没有脚本把任何 KPI 项写成 pass**。

## 逐项状态

| 项 | 本轮做了什么 | 观测结果 | 按 DOC-43 的结论 |
| :--- | :--- | :--- | :--- |
| K-01 死种复活 | T0 `--mode real` 实跑；T1 仅 `--lan-precheck --address-mode nic`，未跑成 `--mode real` | T0 21/21 PASS、`evidence_valid=true`；T1 预检 1 PASS / 10 BLOCKED、`evidence_valid=false`（A 绑 `192.168.1.210` 失败，且单机不满足双机/真实 NAT） | **not_verified**：签署规则要求 BLOCKED>0 时整项不写 100%。T1 real 前置未满足：现有远端 222 的二进制是 11-25 旧版、221 无当前版本二进制与源码，本机无法在当前版本上凑齐双机 + 真实 NAT |
| K-02 唤醒 P95 | 不重采 | 继承 2026-11-30 已关闭证据：281 / 230 ms，各 30/30、0 超时 | 已关闭项，仅为继承；不产生新结论 |
| K-03 1 万文件 RSS + 72 h Soak | 未采 | 无 72 h soak harness | **not_verified**：量具缺口，且周期 72 h 无法在本轮完成 |
| K-04 后台上行 | 未采 | 无「前台满速 + 50 后台做种」聚合量具；仅有 S-6 组件级五层强制证据 | **not_verified**：量具缺口，组件级证据不代替本项 |
| K-05 搜索有效率 | 未采 | 无污染注入 search harness | **not_verified**：量具缺口 |
| K-06 旧客户端兼容 | 运行只读核验器 `compat_matrix.py --self-test` 与基线核验 | self-test 4/4；基线：8 行均有证据（5 `runnable_with_evidence` + 3 `evidence_collected`，0 blocked）；机器 `g3_status=not_run`、`evidence_valid_for_pass=false`；人工结案 `closed_with_exceptions`（5 行带缺口、6 条例外） | **观测完成，但不写「100% 通过」**：机器口径恒 not_run；有素材≠全绿；缺 3 项需所有者开环境的例外 |
| K-07 安装包 | 未采 | 无正式发布包；`scripts/package_homeprobe.py` 只打取证 kit | **not_verified**：按签署口径缺产物即 `not_verified` |
| K-08 邀请制运行数据 | 未采 | 无 14 天观察窗口、无同意采集的聚合导出 | **not_verified**：不设合格率，但也没有可描述的运行数据 |

## 边界与红线

- 本轮**没有任何 KPI 项被判为达标/pass**；T0 的 21/21 是单个子环境的真实证据，
  不能替代 K-01 整项（T1 BLOCKED）。
- 不报成功率／可达率（ADR-012）；不把兼容矩阵「有素材」写成「矩阵全绿」；
  不把组件级 FR-15 证据写成 K-04。
- 六个门禁机器字段原样：`g2_claim=true`、`s6_status=not_run`、
  `evidence_valid_for_pass=false`、`auto_pass=false`、`runtime_verified=false`、
  `counts_toward_nfr02=false`。EX-1 v1 FAIL 78/80、macOS 5 pass / 1 not_verified 均未改写。
- 法务口径另记：所有者 2026-11-30 21:39 陈述「法务书面意见为同意」。
  本轮**未收到**书面文件（缺出具人 / 编号 / 日期 / 覆盖范围），故不登记为
  `written_opinion_received=true`，不改 R-11，不写 G4 第三句通过；详见
  [LEGAL-REVIEW §5](../../../../docs/07-operations/LEGAL-REVIEW.md) 的待归档声明。
