# P0-05 生产 serve 强制入站混淆接线证据

- 日期：2026-12-04
- 范围：`obfuscation::accept_server_handshake` 服务端 768-bit DH 握手；
  `ServeConfig.require_obfuscation` 与 `serve --require-obfuscation` 在读取任何
  eD2k 帧前强制握手；`Link` 对后续帧做 RC4 收发。
- 命令：`CARGO_INCREMENTAL=0 cargo test -p cr-ed2k obfuscated_link_roundtrips --manifest-path Cargo.toml`
- 命令：`CARGO_INCREMENTAL=0 cargo check --workspace --manifest-path Cargo.toml`
- 结果：定向测试 1 passed / 0 failed；workspace check 通过。本地真实 TCP
  回环完成握手，并双向往返 `PROT_EMULE`/`0x4A` 帧；明文默认路径未改。
- 边界：真 eMule 强制加密入站偏好、多 server UDP key 表与公网行为未复测。
  `evidence_valid_for_pass=false`，不判 pass；G4/R-02/六字段与 K-03/K-08
  判据不变。
