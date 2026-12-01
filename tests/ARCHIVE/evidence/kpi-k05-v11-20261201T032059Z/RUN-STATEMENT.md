# K-05 v1.1 判据重采（2026-12-01）

## 判据与边界

- 判据：`docs/06-plan/PUBLIC-BETA-KPI-2026-12-01.md` v1.1，sha
  `160bce3bbaef62fccfdc41aea47d650e021effec3052810d5e62eaff6721adec`，**采样前已固定**。
- v1.1 只替换 K-05：受控注入污染比例 2%，前 20 条按内容 hash 去重，超时计失败，
  每轮「校验通过 / 有效候选」合格线仍为 95%。DOC-43 v1.0 文件与其 sha 未改。
- v1.0 的 50% 污染轮次（观测 `0.516 / 0.513 / 0.4835`）保留为压力诊断，
  不复用为 v1.1 结论，也不改写原始标签。
- 宿主：222（按所有者指示，221 只保留空闲 soak）；本地受控 KAD2 应答节点，
  **不外推公网搜索成功率**。
- 生产 CLI：`/opt/cr-k05-bin/coldrevive-ed2k`，sha
  `59a50da1ae0b269b7dee7104df25721086536accb33777cbdc309adb2c233b24`；
  量具 `/opt/cr-k05-bin/k05_kad_pollution.py`，sha
  `27c531d508301dc8934956ee31bd81363c1a676693f67b0f848331f135cdc97f`。

## 实际做法

- 100 个真实文件；真实 `file_id` 由生产 `coldrevive-ed2k link --file` 从内容导出；
  按 seed 固定选出 2 个候选故意错配 `file_id` 作为污染，应答端每次查询重新洗牌。
- 生产 `coldrevive-ed2k search --index-envelope plain` 真发 UDP 300 次
  （bootstrap 300 / search 300 / unknown 0），超时 0。
- 解析返回的 ed2k 链接，逐条用「同一文件重新跑生产 link」的结果复核 `file_id`；
  去重按内容 hash，不采信应答端自报 `claimed_id`；超时计 1 个失败候选进分母。

## 观测结果

| 轮次 | 有效候选 | 校验通过 | 比值 | v1.1 合格线 |
| :--- | ---: | ---: | ---: | ---: |
| 1 | 2000 | 1962 | 0.981 | 0.95 |
| 2 | 2000 | 1956 | 0.978 | 0.95 |
| 3 | 2000 | 1956 | 0.978 | 0.95 |

三轮观测均高于已签合格线；`gate_applicable=true`。本文件**只记观测**，
脚本不判 pass、不写「公测 KPI 达标」，六个门禁机器字段零改动；
是否回填 K-05 结论由人工按证据完成。

## 复现

```bash
# 222
python3 /opt/cr-k05-bin/k05_kad_pollution.py \
  --ed2k-cli /opt/cr-k05-bin/coldrevive-ed2k \
  --candidate-dir /opt/cr-k05-v11-real/candidates \
  --report /opt/cr-k05-v11-real/report.json \
  --candidates 100 --pollution-ratio 0.02 --file-size 4096 \
  --rounds 3 --queries-per-round 100 --top-n 20
```
