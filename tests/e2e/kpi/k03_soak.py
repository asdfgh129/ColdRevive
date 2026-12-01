#!/usr/bin/env python3
"""K-03: 1 万文件空闲常驻 RSS + 72 h Soak 采样量具。

按 docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md v1.0 口径采样：
  - 10 000 个真实共享文件（samples 清单，逐文件登记）
  - 稳定空闲后 1 Hz 采集 RSS 与打开句柄数
  - 连续 72 h（时长可配；短窗只做 smoke，不作为完整判定）
  - 崩溃计数、RSS unavailable 单列，不把读不到写成 0

红线：只输出观测值，不自动 pass，不写「K-03 达标」，不改门禁字段。
本量具只支持 Linux（/proc/<pid>/status 与 /proc/<pid>/fd 为真实来源）。
"""

from __future__ import annotations

import argparse
import json
import os
import resource
import signal
import statistics
import subprocess
import sys
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat()


def read_rss_and_fds(pid: int) -> tuple[int | None, int | None]:
    """返回 (rss_bytes, open_fds)。任一项读不到返回 None，绝不退化成 0。"""
    rss: int | None = None
    fds: int | None = None
    try:
        text = Path(f"/proc/{pid}/status").read_text(encoding="utf-8")
        for line in text.splitlines():
            if line.startswith("VmRSS:"):
                parts = line.split()
                if len(parts) >= 2 and parts[1].isdigit():
                    rss = int(parts[1]) * 1024
                break
    except (OSError, UnicodeDecodeError):
        pass
    try:
        fds = len(list((Path(f"/proc/{pid}/fd")).iterdir()))
    except OSError:
        pass
    return rss, fds


def health(url: str) -> dict[str, Any] | None:
    try:
        with urllib.request.urlopen(url, timeout=2) as resp:
            if resp.status != 200:
                return None
            body = json.loads(resp.read().decode("utf-8"))
            return body if isinstance(body, dict) else None
    except Exception:
        return None


def make_files(shared: Path, count: int, seed: int) -> list[str]:
    shared.mkdir(parents=True, exist_ok=True)
    paths: list[str] = []
    for i in range(count):
        p = shared / f"k03-{i:05d}.bin"
        # 内容确定、非空；不同文件字节不同，避免被当成同一个内容去重。
        p.write_bytes(f"k03 sample {i} seed={seed}\n".encode("ascii"))
        paths.append(str(p))
    return paths


def write_config(path: Path, *, workdir: Path, sample_paths: list[str],
                 golden_req: Path, golden_ack: Path, downloader: str,
                 http_port: int, wake_port: int, bt_port: int) -> None:
    cfg = {
        "bind": "127.0.0.1",
        "nodes": {"A": {"host": "127.0.0.1", "http_port": http_port,
                        "wake_udp_port": wake_port, "bt_port": bt_port}},
        "sample_path": sample_paths[0],
        "samples": sample_paths[1:],
        "keywords": ["k03", "soak"],
        "namespace": "ColdRevive_V1:",
        "workdir": str(workdir),
        "golden_req": str(golden_req),
        "golden_ack": str(golden_ack),
        "downloader": downloader,
        "challenge_window_sec": 300,
        "api": {"rpc_secret": "k03-loopback-only-secret"},
        "dht": {"enabled": False, "announce_public": False},
        "engine": {"dir": str(workdir / "downloads")},
    }
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(cfg, ensure_ascii=False, indent=2) + "\n",
                    encoding="utf-8")


def mean_or_none(values: list[float]) -> float | None:
    return statistics.fmean(values) if values else None


def main() -> int:
    ap = argparse.ArgumentParser(description="K-03 Soak 采样（只记录观测）")
    ap.add_argument("--daemon", required=True)
    ap.add_argument("--downloader", required=True)
    ap.add_argument("--golden-req", required=True)
    ap.add_argument("--golden-ack", required=True)
    ap.add_argument("--workdir", required=True)
    ap.add_argument("--report", required=True)
    ap.add_argument("--files", type=int, default=10_000)
    ap.add_argument("--duration-hours", type=float, default=72.0)
    ap.add_argument("--warmup-sec", type=int, default=120)
    ap.add_argument("--health-every", type=int, default=10)
    ap.add_argument("--http-port", type=int, default=18000)
    ap.add_argument("--wake-port", type=int, default=18001)
    ap.add_argument("--bt-port", type=int, default=18002)
    args = ap.parse_args()

    # 1 万做种任务会同时打开大量 .torrent / 数据文件；默认软上限 1024 会让引擎
    # 在启动阶段报 Too many open files。只抬软上限，不改系统硬上限。
    try:
        soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
        wanted = 200_000
        if hard == resource.RLIM_INFINITY or hard > wanted:
            resource.setrlimit(resource.RLIMIT_NOFILE, (wanted, hard))
        elif hard > soft:
            resource.setrlimit(resource.RLIMIT_NOFILE, (hard, hard))
    except (ValueError, OSError):
        pass

    root = Path(args.workdir).resolve()
    shared = root / "shared"
    run = root / "run"
    run.mkdir(parents=True, exist_ok=True)
    (run / "downloads").mkdir(parents=True, exist_ok=True)
    sample_paths = make_files(shared, args.files, seed=20261130)
    cfg_path = run / "k03-config.json"
    write_config(cfg_path, workdir=run, sample_paths=sample_paths,
                 golden_req=Path(args.golden_req), golden_ack=Path(args.golden_ack),
                 downloader=args.downloader, http_port=args.http_port,
                 wake_port=args.wake_port, bt_port=args.bt_port)

    log = (run / "daemon.log").open("wb")
    proc = subprocess.Popen([args.daemon, "--config", str(cfg_path),
                             "--node-id", "A", "--bind", "127.0.0.1",
                             "--self-host", "127.0.0.1", "--workdir", str(run / "node-A"),
                             "--downloader", args.downloader],
                            stdout=log, stderr=subprocess.STDOUT)
    url = f"http://127.0.0.1:{args.http_port}/health"
    deadline = time.monotonic() + 120
    while time.monotonic() < deadline and proc.poll() is None:
        if health(url) is not None:
            break
        time.sleep(0.5)
    if proc.poll() is not None:
        raise RuntimeError(f"daemon 启动失败，exit={proc.returncode}，见 {run / 'daemon.log'}")

    samples_path = run / "samples.jsonl"
    started = time.monotonic()
    sample_started = started + args.warmup_sec
    duration = args.duration_hours * 3600.0
    end = started + duration
    last_health: dict[str, Any] | None = None
    crash = False
    observations: list[dict[str, Any]] = []
    unavailable_rss = 0
    unavailable_fds = 0
    prev_elapsed = 0.0
    try:
        with samples_path.open("a", encoding="utf-8") as out:
            idx = 0
            while time.monotonic() < end:
                now = time.monotonic()
                if proc.poll() is not None:
                    crash = True
                    break
                if now >= sample_started:
                    t_read = time.monotonic()
                    rss, fds = read_rss_and_fds(proc.pid)
                    read_ms = round((time.monotonic() - t_read) * 1000, 3)
                    if rss is None:
                        unavailable_rss += 1
                    if fds is None:
                        unavailable_fds += 1
                    elapsed = round(now - started, 3)
                    # 同宿主压测会让 1 万句柄的 /proc 枚举变慢；逐点记 gap，不静默吞掉。
                    gap_sec = round(elapsed - prev_elapsed, 3) if idx else 0.0
                    prev_elapsed = elapsed
                    rec = {"t": utc_now(), "elapsed_sec": elapsed,
                           "rss_bytes": rss, "open_fds": fds,
                           "read_ms": read_ms, "gap_sec": gap_sec}
                    out.write(json.dumps(rec, ensure_ascii=False) + "\n")
                    if idx % args.health_every == 0:
                        out.flush()
                        last_health = health(url)
                    observations.append(rec)
                    idx += 1
                time.sleep(max(0.0, 1.0 - (time.monotonic() - now)))
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=5)
        log.close()

    first12 = [o["rss_bytes"] for o in observations
               if o["elapsed_sec"] <= 12 * 3600 and o["rss_bytes"] is not None]
    last12 = [o["rss_bytes"] for o in observations
              if o["elapsed_sec"] >= duration - 12 * 3600 and o["rss_bytes"] is not None]
    first_mean = mean_or_none(first12)
    last_mean = mean_or_none(last12)
    gaps = [o["gap_sec"] for o in observations[1:] if o["gap_sec"] > 2.0]
    read_ms_values = [o["read_ms"] for o in observations if o.get("read_ms") is not None]
    complete = not crash and time.monotonic() >= end
    report = {
        "suite": "K-03",
        "schema": "coldrevive.kpi.k03-observation/v1",
        "recorded_at": utc_now(),
        "criteria_doc": "docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md",
        "environment": {"os": sys.platform, "pid": proc.pid,
                        "files": args.files, "duration_hours": args.duration_hours,
                        "warmup_sec": args.warmup_sec,
                        "nofile_soft": resource.getrlimit(resource.RLIMIT_NOFILE)[0],
                        "daemon": args.daemon, "downloader": args.downloader},
        "observation": {
            "sample_count": len(observations),
            "unavailable_rss": unavailable_rss,
            "unavailable_fds": unavailable_fds,
            "rss_max_bytes": max((o["rss_bytes"] for o in observations
                                  if o["rss_bytes"] is not None), default=None),
            "rss_first12h_mean_bytes": first_mean,
            "rss_last12h_mean_bytes": last_mean,
            "rss_growth_bytes": None if first_mean is None or last_mean is None
                                else last_mean - first_mean,
            "open_fds_first": next((o["open_fds"] for o in observations
                                    if o["open_fds"] is not None), None),
            "open_fds_last": next((o["open_fds"] for o in reversed(observations)
                                   if o["open_fds"] is not None), None),
            "crashes": 1 if crash else 0,
            "gaps_gt_2s": len(gaps),
            "max_gap_sec": max(gaps) if gaps else 0.0,
            "read_ms_max": max(read_ms_values) if read_ms_values else None,
            "last_health": last_health,
            "window_complete": complete,
        },
        "verdict": "observation_only: no pass/fail assigned by this tool",
        "note": "稳定空闲窗口排除前 warmup_sec；RSS/fd 读不到记 unavailable；"
                "gap_sec/read_ms 逐点记录 /proc 枚举耗时，>2 s 的间隔在报告汇总，"
                "不静默当成 1 Hz；短窗不作为 72h 判定。",
    }
    Path(args.report).parent.mkdir(parents=True, exist_ok=True)
    Path(args.report).write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n",
                                 encoding="utf-8")
    print(json.dumps(report["observation"], ensure_ascii=False, indent=2))
    return 0 if complete and not crash else 2


if __name__ == "__main__":
    sys.exit(main())
