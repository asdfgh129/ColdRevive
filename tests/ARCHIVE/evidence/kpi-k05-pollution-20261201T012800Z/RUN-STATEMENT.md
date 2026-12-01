# K-05 受控污染检索采样陈述（2026-12-01）

## 判据与边界

- 判据：`docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md` v1.0 K-05，sha256
  `25630fb3082866346ac363f96703baeb2a1b8680e61fd34d9756552e7bd1df50`（未改）。
- 本目录只有**观测**，不判 pass/fail，不写「搜索有效率达标」，不改六个门禁机器字段。
- 这是**本地受控 KAD2 应答节点**下的真实 UDP 查询，不是公网 KAD 结果，不外推成功率。

## 实际做法

- 量具：`tests/e2e/kpi/k05_kad_pollution.py`（本轮新增）。
- 本地应答节点实现真实 KAD 帧：`0xE4 0x01` → `0xE4 0x09`（bootstrap），
  `0xE4 0x33` → `0xE4 0x3B`（search，含 `TAG_FILENAME`/`TAG_FILESIZE`）。
  生产 CLI 以 `--index-envelope plain` 显式要求明文帧，避免封装不匹配被误记成超时。
- 候选池：100 个真实文件；真实 `file_id` 由生产
  `coldrevive-ed2k link --file` 从文件内容导出；其中 50 个答案故意给出另一真实文件的
  `file_id` 作为受控污染。应答节点记录 bootstrap/search 次数，未合成查询结果。
- 查询用生产 `coldrevive-ed2k search --term … --bootstrap 127.0.0.1:4675`
  真发 UDP：**3 轮 ×100 查询**，应答节点共收到 300 次 search、300 次 bootstrap、0 次超时。
- 每条候选按 `ed2k://` 链接里的文件名回到本地真实文件，再用生产 CLI 重算 `file_id`
  与应答给出的 `file_id` 比对；前 20 条按 `file_id` 去重后计分母。

## 观测

| 轮 | 查询 | 超时 | 有效候选 | 校验通过 | 比值 |
| :-- | --: | --: | --: | --: | --: |
| 1 | 100 | 0 | 2000 | 1300 | 0.65 |
| 2 | 100 | 0 | 2000 | 1300 | 0.65 |
| 3 | 100 | 0 | 2000 | 1300 | 0.65 |

已签合格线是「每轮校验通过 / 有效候选 ≥95%」。本轮在本地受控污染池下观测到 0.65，
低于该线；这反映当前查询链路**不过滤被注入的错 hash 候选**，但**不**证明公网 KAD 也有
同样比例。按共用规则，脚本不置 pass；K-05 的运行结论由执行人/所有者另行回填。

## 复现

```bash
# 221
cd /opt/cr-t1-head && python3 tests/e2e/kpi/k05_kad_pollution.py \
  --ed2k-cli /opt/cr-t1-head/target/release/coldrevive-ed2k \
  --candidate-dir /opt/cr-k05-real/candidates \
  --report /opt/cr-k05-real/report.json \
  --candidates 100 --file-size 4096 --rounds 3 --queries-per-round 100 \
  --query-timeout 8
```
