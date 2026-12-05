---
doc_id: DOC-52
title: K-07 macOS x86_64 构建与回传要求（2026-12-05 下午执行）
category: 计划
version: 1.0
status: 执行要求（待 macOS 构建与回传；上传前 K-07 不判 pass）
owner: 项目所有者
updated: 2026-12-05
---

# K-07 macOS x86_64 构建与回传要求（2026-12-05 下午执行）

> 本文把上午已签口径与下午 macOS 执行步骤存档为**自包含要求**：新会话或下午执行时，
> 只需读本文与 DOC-51 即可继续，不必回溯聊天记录。判据 DOC-43 v1.0
> sha `25630fb3082866346ac363f96703baeb2a1b8680e61fd34d9756552e7bd1df50` 原样不动；
> 六个门禁机器字段零改动；脚本只输出观测，人工结论另记。

## 1. 已签口径与边界（DOC-51 2026-12-05 11:00 +08）

| 组合 | 本次是否发布 | K-07 口径 |
| :--- | :--- | :--- |
| Windows x86_64 | 是（已有正式格式包） | 上传后纳入体积量测 |
| Linux x86_64 | 是（已有正式格式包） | 上传后纳入体积量测 |
| **macOS x86_64（amd64 / Intel）** | **是（下午新增）** | 在 Mac mini 构建并打包，加入本轮 |
| macOS aarch64 / Linux aarch64 / Windows aarch64 | 否 | `not_verified`，不算 FAIL、不进分母 |

- 版本统一标 **v2.4.191**。macOS 包从 git commit
  `14282235858d98e581a29951086004ee6776b5f5` 构建；该 commit 已核实含全部 Darwin 修复
  （`e281a5b`、`606c914` 均为其祖先）。
- **事实校订（2026-12-05 11:10 +08）**：既有两包的 manifest 实际记录的 commit 并不相同——
  Windows `coldrevive-2.4.191-windows-x86_64.manifest.json` 记
  `7383eadc30a522fa63dceb7292e8217ded0ecb44`，Linux
  `coldrevive-2.4.191-linux-x86_64.manifest.json` 记
  `14282235858d98e581a29951086004ee6776b5f5`，两者 `version` 均为 `2.4.191`。
  DOC-51 中「沿用现有两包的 v2.4.191 / 1428223」里的「同 commit」是助手归纳，
  **以 manifest 为准**：本次 macOS 包用 `1428223`，与 Linux 包一致。
  该差异不触碰 K-07 的 ≤60 MB 体积判据，作为观察如实保留；不自行重打 Windows 包、
  不把差异写成「三包同 commit」。DOC-51 已追加校订节。
- 不可写：「macOS arm 已发布」「三平台/全架构达标」「NFR-02 三平台达标」。
  aarch64 一律 `not_verified`，与 NFR-02 的 5 pass / 1 not_verified 口径一致。

## 2. 交付包与位置（助手已备好）

- 构建包：`dist/coldrevive-k07-macos-x86_64-kit-v1.zip`（145 个条目，965,861 B），
  sha256 `2df018c6a12fc9d0aaae39374c485e7550c0ec69103627c9bc500e590ae5929e`（11:10 校订 README
  后重打；拷到 Mac 后可先核该 sha）。
- 内含：冻结 commit `1428223` 的源码 `source/`（已裁掉 `dist`、`docs`、`tests`）、
  与仓库 `scripts/package_release.py` 同 sha 的量具、`build_release.sh`、`README.md`。
- `build_release.sh` 已过 `bash -n`；显式拒绝非 Darwin 与非 x86_64；只用
  `set -o pipefail`（不用 `set -u`，规避 macOS 自带 bash 3.2 误报）；
  脚本**不判 pass、不改六个门禁字段**，只产出包与逐文件 sha256 观测。

## 3. 下午在 Mac mini 上的操作要求（所有者执行）

前置：Intel x86_64 Mac（历史真机 macOS 26.5.2 / i5-9500 / rustc 1.100.0）、
Xcode Command Line Tools（`xcode-select --install`）、rustup 的 `cargo`/`rustc`、
Python 3.8+；首次构建需联网拉 crates.io 依赖。

```bash
unzip coldrevive-k07-macos-x86_64-kit-v1.zip
cd coldrevive-k07-macos-x86_64-kit-v1
bash build_release.sh
```

- 直接用 `bash`，不要先 `chmod` 再 `./`（zip 带 `com.apple.quarantine`，Gatekeeper 会拦）。
  若坚持 `./`：`xattr -dr com.apple.quarantine . && chmod +x build_release.sh && ./build_release.sh`。
- **不要**尝试 aarch64 交叉编译（`--target aarch64-apple-darwin` 在 `aws-lc-sys` 的 `cc` 处失败；
  arm 本次明确不做）。
- 不要改判据、量具、脚本、manifest 字段；不要自行上传 GitHub Releases（由助手统一操作，
  避免重复创建 Release）。

## 4. 回传要求

**必须回传两个文件**（脚本正常结束会打印路径）：

```
out/coldrevive-2.4.191-macos-x86_64.tar.gz
out/coldrevive-2.4.191-macos-x86_64.manifest.json
```

**建议一并回传**（便于复核与留痕，不是判 pass 的硬条件）：

- 构建 stdout/stderr 原始日志（含 `rustc`/`cargo` 版本与 `[1/3]`～`[3/3]` 进度）；
- `uname -m`、`sw_vers`、`rustc --version`、`cargo --version`、`python3 --version` 输出；
- 两个产物文件的 `shasum -a 256` 结果。

红线：不要自行判 pass；不要改 manifest 的 `version` / `platform` / `arch` / `git_commit` 字段；
上传动作留给助手。

## 5. 助手收到回传后执行序列

1. **归档**：新建 `tests/ARCHIVE/evidence/kpi-k07-release-<UTC时间戳>/`，
   收三个发布包 + 三个 manifest + `RUN-STATEMENT.md` + `MANIFEST.json`（逐文件 sha256），
   并在 `tests/ARCHIVE/evidence/.gitattributes` 加 `-text` 行。
2. **校验**：manifest 的 `version=2.4.191`、`platform`/`arch` 正确、逐文件 sha256 与实际包一致、
   三个包体均 ≤ 60,000,000 B（SI）、判据文档 sha 未变；commit 差异按 §1 如实记录。
3. **上传**：`gh release create v2.4.191` 上传三个 x86_64 包与 manifest
   （`gh` 已登录且有 repo 权限，仓库目前无 Release）；若已有同名 Release 则改上传资产，
   不重复创建。
4. **判 K-07**：上传成功后按新规则复核——全部合格线满足、无 `unavailable`/`BLOCKED`、
   无口径或证据缺口，即回填 K-07 单项 `pass`（**人工结论**，工具 verdict 与六字段不动）。
   上传成功前 K-07 不判 pass。
5. **G4 第二句**：等 K-08 72 h 导出（自动化 `edfe7b38`，2026-12-07 11:30 +08，
   按 DOC-48 v1.2 / ADR-012 只作描述性记录、不设合格率）后，与 K-07 一起整体复核
   （所有者 10:43 已选 A：维持不判直到两项收口）。若出现新 `unavailable`/`BLOCKED`、
   判据 sha 变更或口径冲突，按新规则列点上报，不直接判整体通过。

## 6. 失败/异常处理（禁止合成数据）

- 构建失败、缺 release 二进制、体积超限、manifest sha 不匹配、`platform`/`arch` 错误：
  **不判 pass**；如实写 FAIL 或 BLOCKED 记录，列明具体错误与日志路径。
- 工具不可达或环境不具备：维持 macOS x86_64 `not_verified`，K-07 不判 pass，
  G4 第二句维持不判；不补造产物，不用 Linux/Windows 包冒充 macOS 包。
- 不报成功率/可达率；不外推公网；单项 pass 不等于整体达标。

## 7. 红线速查

- 六个门禁机器字段不代签；工具 verdict/observation 与原始证据原样保留；人工结论另记。
- 不写「G4 第二句达标」；不报成功率；不外推公网；判据 sha 不改；脚本永不置 pass。

相关：[DOC-43 判据](PUBLIC-BETA-KPI-2026-11-30.md) ·
[DOC-51 所有者决定](OWNER-DECISIONS-2026-12-05.md) ·
[构建包 README](../../dist/coldrevive-k07-macos-x86_64-kit-v1/README.md) ·
[K-07 既有量测](../../tests/ARCHIVE/evidence/kpi-k07-package-20261130T145400Z/RUN-STATEMENT.md)
