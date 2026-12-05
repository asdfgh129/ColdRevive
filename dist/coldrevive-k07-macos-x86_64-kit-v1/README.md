# ColdRevive K-07 macOS x86_64 发布包构建包 v1

用途：为公测 KPI K-07 补一个 **macOS x86_64（Intel）** 正式发布包，与已有的
Windows x86_64 / Linux x86_64 包同版本（v2.4.191）。

- **源码冻结**：`git commit 14282235858d98e581a29951086004ee6776b5f5`（v2.4.191），
  已核实含全部 Darwin 修复（`e281a5b`、`606c914` 是其祖先）。
- **事实校订**：既有两包 manifest 的 commit 不同——Windows 记
  `7383eadc30a522fa63dceb7292e8217ded0ecb44`，Linux 记 `1428223…`（与本次 macOS 包一致），
  两者 `version` 均为 `2.4.191`。不要写成「三包同 commit」；K-07 ≤60 MB 判据不以此为前提。
  详见 `docs/06-plan/K07-MACOS-BUILD-REQUEST-2026-12-05.md`（DOC-52）。
- **判据**：`docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md` v1.0 K-07，
  sha256 `25630fb3…1df50`（未改）；包体 ≤ 60,000,000 B（SI），逐文件 sha256。
- **范围**：只做 x86_64。macOS aarch64、Linux aarch64、Windows aarch64 不在本次发布组合，
  一律 `not_verified`，不算 FAIL、不进分母（所有者 2026-12-05 11:00 +08 决定）。
- **不改**：判据文档、六个门禁机器字段、工具 verdict；脚本只输出观测，人工结论另记。

## 前置条件

1. Mac mini（Intel x86_64），macOS 已装 Xcode Command Line Tools：`xcode-select --install`。
2. Rust via rustup：`cargo --version` / `rustc --version` 可用（真机证据用 1.100.0）。
3. Python 3.8+（macOS 通常自带）。
4. 首次构建需联网拉 crates.io 依赖；之后同机可重复。

## 运行

直接用 `bash`，不要先 `chmod` 再 `./`（下载的 zip 带 `com.apple.quarantine`，
Gatekeeper 会拦 `./`；`bash` 只读脚本内容不受影响）：

```bash
unzip coldrevive-k07-macos-x86_64-kit-v1.zip
cd coldrevive-k07-macos-x86_64-kit-v1
bash build_release.sh
```

若确实要 `./`：`xattr -dr com.apple.quarantine . && chmod +x build_release.sh && ./build_release.sh`。

## 回传

脚本结束后把这两个文件回传项目（放任意可访问路径并告知路径）：

```
out/coldrevive-2.4.191-macos-x86_64.tar.gz
out/coldrevive-2.4.191-macos-x86_64.manifest.json
```

回传后由助手归档到 `tests/ARCHIVE/evidence/kpi-k07-release-*/`，核 sha256、
与 Windows/Linux 两包一起上传 GitHub Releases，再按新规则复核 K-07 单项。
**在你回传并上传成功之前，K-07 不判 pass。**

## 常见坑（历史真实踩过）

- `zsh: operation not permitted` → 用 `bash build_release.sh`，或先 `xattr -dr com.apple.quarantine .`。
- macOS 自带 bash 3.2 + `set -u` 会误报 `unbound variable` → 本脚本只用 `set -o pipefail`，不用 `set -u`。
- 交叉编译 aarch64（`--target aarch64-apple-darwin`）在 `aws-lc-sys` 的 `cc` 处失败；
  arm 本次不做，不要尝试。
