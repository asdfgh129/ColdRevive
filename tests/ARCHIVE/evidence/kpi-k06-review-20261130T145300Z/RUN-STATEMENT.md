# K-06 兼容矩阵复核（沿用已有真实证据，不重跑客户端）

> 判据 DOC-43 v1.0（sha `25630fb3…df50`）。只复核已有真实互操作素材，不写矩阵全绿。

- 只读核验器 `tests/e2e/g3/compat_matrix.py` 的基线报告 `k06-compat-baseline.json`：
  self-test 4/4，8 行场景均有证据（5 `runnable_with_evidence` + 3 `evidence_collected`），
  0 blocked；机器 `g3_status=not_run`、`evidence_valid_for_pass=false` 未改。
- 人工结案文件 `g3-closeout.toml`（所有者 2026-11-16 签）：`closed_with_exceptions`，
  8 行判定为 3 `accepted` + 5 `accepted_with_gap`，共 6 条例外。
- 按 K-06 口径，**8/8 行都有真实互操作证据**，但带缺口的行不能写成通过：
  `blocked_no_client` / `lt_seed_exercised=false` 明确排除；矩阵级结论只转述人的
  `closed_with_exceptions`，机器字段不置 pass。
- 本轮未补到新的旧客户端环境：BitComet LT Seed 需公共 DHT 宣告、aMule KAD 索引需公网入向，
  两者都要所有者开环境；wake 路径虽已由 K-01 T1 单独取证，但不是「旧客户端 + 唤醒」同轮证据。
  因此 K-06 保持 **有证据、带例外、not_verified for full pass**，不写 100%。
- 六个门禁机器字段零改动。
