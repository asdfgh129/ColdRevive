# K-07 发布包体积量测（Windows/Linux x86_64）

> 判据 DOC-43 v1.0（sha `25630fb3…df50`）：每个实际发布组合 1 包，
> ≤ 60 MB（SI：60,000,000 B），逐文件 sha256；无正式产物记 not_verified。
> 本记录只给体积观测，不判 pass，不改门禁字段。

## 1. 已构建并量测的组合

| 组合 | 产物 | 体积 | 观测 |
| :--- | :--- | ---: | :--- |
| Windows x86_64 | `coldrevive-2.4.191-windows-x86_64.zip` | 5,729,598 B | ≤ 60,000,000 B |
| Linux x86_64 | `coldrevive-2.4.191-linux-x86_64.tar.gz` | 6,239,255 B | ≤ 60,000,000 B |

- 两个组合均由当前提交 `7383ead` 的 release 构建产出（本地 Windows、
  221 上 `CARGO_INCREMENTAL=0 cargo build --release --workspace --offline`），
  用新建 `scripts/package_release.py` 打包，逐文件 sha256 在各 `.manifest.json`。
- 包内只含 `coldrevived` / `coldrevive-cli` / `coldrevive-ed2k` 三个 release 二进制、
  `config/coldrevive.example.toml` 与 `README.md`；无调试符号、测试夹具、取证 kit。
- **发布渠道状态**：这两个是正式格式的构建产物，尚未上传到 GitHub Releases；
  因此本项只完成「体积量测」，不写成「已正式发布」。

## 2. 未构建组合

macOS x86_64 / aarch64 与 Linux / Windows aarch64 在本环境没有构建工具链与实际发布产物，
按口径记 **not_verified**，不用其他平台产物替代。

## 3. 红线

- 不写「K-07 达标 / 发布包全部合规」；只写上述两个组合的体积观测。
- 六门禁机器字段零改动。
