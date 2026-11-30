# K-03 Soak 量具验证与 72 h 运行起点记录

> 归档时间：2026-11-30T14:55Z。判据 DOC-43 v1.0（sha `25630fb3…df50`）。
> **72 h 窗口未完成，本目录不给出 K-03 结论；脚本不自动 pass。**

## 1. 量具与短窗验证

- 新建量具 `tests/e2e/kpi/k03_soak.py`（Linux `/proc` 真实 RSS + 打开句柄，1 Hz 采样）。
- 短窗验证报告 `harness-smoke-report.json`：10 000 文件、3 min 窗口、
  181 个 1 Hz 样本、`unavailable_rss=0`、`unavailable_fds=0`、
  `rss_max_bytes=98,811,904`、句柄 10 011、`crashes=0`、`window_complete=true`。
- 踩坑：默认软 `RLIMIT_NOFILE=1024` 会让 1 万做种任务在启动时报
  `Too many open files`；量具只把自身/子进程的软上限抬到 200 000，不改系统硬上限。

## 2. 72 h 真实运行（进行中）

- 启动：2026-11-30T14:30:16Z，221 上 `systemd-run --unit=k03-soak --collect`，
  工作目录 `/opt/cr-k03-72h`，当前提交 `1428223`，`--warmup-sec 120`。
- 中途冻结副本 `interim-samples.jsonl`（归档时点 1301 个样本，elapsed 1425.352 s）：
  RSS min 97,132,544 B / max 99,491,840 B / mean 98,605,366 B；
  句柄首末均 10 011；`unavailable_rss=0`。
- 这只是**前约 24 min** 的观测，不是 72 h 判定；首 12 h / 末 12 h 均值差与
  「全部采样点 ≤ 100 MB」必须在完整窗口结束后才能算。

## 3. 后续关闭条件

- 等 `k03-soak.service` 跑满 72 h，取 `/opt/cr-k03-72h/report.json` 与完整 `samples.jsonl`，
  按 DOC-43 K-03 口径核对：全部点 ≤100 MB（硬上限 200 MB）、末 12 h ≤ 首 12 h +5 MB、
  句柄末值 ≤ 初值、0 崩溃。任一项失败记 FAIL，读不到记 unavailable → `not_verified`。
- 六个门禁机器字段零改动；不写「K-03 达标」。
