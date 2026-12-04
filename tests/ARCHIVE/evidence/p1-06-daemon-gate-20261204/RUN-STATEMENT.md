# P1-06 daemon 通用 UDP gate 接线证据

- 日期：2026-12-04
- 范围：把 `cr_ed2k::declared_unused::dispatch_inbound` 接入 `coldrevived::spawn_udp`
  的二进制 `0xE3`/`0xE4` UDP 收包路径；`/status` 新增只读 `declared_unused_gate`。
- 命令：`CARGO_INCREMENTAL=0 cargo test -p coldrevived declared_unused_gate --manifest-path Cargo.toml`
- 结果：3 passed / 0 failed。覆盖源码表忽略/放行、STUN/JSON/短帧不进 gate，
  以及真实 UDP socket 收包后计数 `ignored=2`、`unknown=1`。
- 边界：只静默丢弃源码表声明未使用/只发不收 opcode；不解析 payload、不生成回复、
  不外推公网行为。`evidence_valid_for_pass=false`，不判 pass；G4/R-02/六字段与
  K-03/K-08 判据不变。
