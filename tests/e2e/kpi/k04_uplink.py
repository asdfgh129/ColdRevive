#!/usr/bin/env python3
"""K-04: 前台下载 + 50 后台做种期间的 1 Hz 上行采样量具。

判据：docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md v1.0 K-04。
只产出观测值，不判 pass，不写「K-04 达标」，不改门禁字段。

运行位置：221（节点 A，真实做种端）。下载端为 222，使用真实 transmission-cli。
复用 tests/e2e/g4/s6_lan.py 中已验证过的唤醒帧/HTTP/SSH 辅助函数与密钥口径。
"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import shutil
import subprocess
import sys
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "g4"))
from s6_lan import (SELF_IP, PEER_IP, http_json, ssh_run,  # noqa: E402
                    udp_roundtrip, wake_frame, write_sample)

# s6_lan 里的历史密钥路径 /root/.ssh/id_g4 在当前环境不存在；
# K-04 显式指向随环境部署的同一把 ed25519 密钥，不沿用失效常量。
SSH_KEY = os.environ.get("K04_SSH_KEY", "/root/.ssh/id_ed25519")


def ssh_run(cmd: str, timeout: int = 20):
    """覆盖 s6_lan 的同名函数，改用当前环境实际存在的密钥。"""
    return subprocess.run(
        ["ssh", "-i", SSH_KEY, "-o", "BatchMode=yes", "-o", "ConnectTimeout=6",
         f"root@{PEER_IP}", cmd],
        capture_output=True, text=True, timeout=timeout)


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat()


def snapshot(port: int, fg_infohash: str = "") -> dict[str, Any]:
    """1 Hz 同时读总计数与前台样本计数。

    /health.served_bytes 是所有 seed_tasks 的 uploaded_bytes 之和；
    /cli seed-tasks 逐任务给出引擎真实 uploaded_bytes，按前台 infohash
    精确取出前台交付量。两者相减才是后台 50 个做种的真实上行。
    """
    _, h = http_json(port, "GET", "/health", timeout=3.0)
    lim = h.get("limits", {})
    up = lim.get("max_upload_bytes_per_sec", {})
    row: dict[str, Any] = {
        "at": utc_now(),
        "up_bps": up.get("current"),
        "up_limit_enabled": up.get("enabled"),
        "up_limit": up.get("limit"),
        "sample_at_secs": lim.get("sample_at_secs"),
        "peers": (lim.get("max_peers") or {}).get("current"),
        "seed_active": h.get("seed_active"),
        "served_bytes": h.get("served_bytes"),
    }
    try:
        _, cli = http_json(port, "POST", "/cli",
                           {"node": "A", "command": "seed-tasks", "args": []}, timeout=3.0)
        tasks = cli.get("tasks", [])
        match = next((t for t in tasks if t.get("infohash") == fg_infohash), None)
        row["fg_served_bytes"] = match.get("uploaded_bytes") if match else None
        row["fg_total_bytes"] = match.get("total_bytes") if match else None
        row["fg_seed_state"] = match.get("state") if match else "not_found"
        row["task_rows"] = len(tasks)
    except Exception as exc:
        row["fg_served_bytes"] = None
        row["fg_total_bytes"] = None
        row["seed_read_error"] = repr(exc)
    return row


def round_run(args: argparse.Namespace, idx: int) -> dict[str, Any]:
    tag = f"k04-r{idx}-{int(time.time())}"
    root = Path(args.work_root) / tag
    if root.exists():
        shutil.rmtree(root)
    for d in (root / "A" / "meta", root / "A" / "dl", root / "t", root / "peer" / "cfg",
              root / "peer" / "dl"):
        d.mkdir(parents=True, exist_ok=True)

    fg = root / "foreground.bin"
    write_sample(fg, args.fg_mib * (1 << 20), 71 + idx)
    bg_names: list[str] = []
    for i in range(args.background_seeds):
        p = root / f"bg-{i:02d}.bin"
        write_sample(p, args.bg_mib * (1 << 20), 100 + i)
        bg_names.append(p.name)

    http_port = 19000 + idx * 4
    udp_port = http_port + 1
    bt_port = http_port + 2
    peer_port = 43000 + idx
    cfg = {
        "bind": "0.0.0.0",
        "nodes": {"A": {"host": SELF_IP, "http_port": http_port,
                        "wake_udp_port": udp_port, "bt_port": bt_port}},
        "sample_path": str(fg),
        "samples": [str(root / n) for n in bg_names],
        "keywords": ["k04", "uplink"],
        "namespace": "ColdRevive_V1:",
        "workdir": str(root / "A"),
        "golden_req": str(root / "A" / "meta" / "golden_req.json"),
        "golden_ack": str(root / "A" / "meta" / "golden_ack.json"),
        "api": {"rpc_secret": "k04-local-secret"},
        "nat": {"auto_map": False},
        "dht": {"enabled": False},
        # 启用 1 Hz sysres 采样；阈值本身按前台基准的 20% 在报告里另算。
        "limits": {"max_upload_bytes_per_sec": args.up_cap_bps},
        "qos": {"background_upload_ratio": args.ratio,
                "reference_link_bps": args.reference_bps},
        "engine": {"listen": f"0.0.0.0:{bt_port}", "dir": str(root / "A" / "dl"),
                   "max_active_seeds": str(args.background_seeds + 1)},
    }
    for name in ("golden_req.json", "golden_ack.json"):
        (root / "A" / "meta" / name).write_text("{}", encoding="utf-8")
    cfg_path = root / "config.json"
    cfg_path.write_text(json.dumps(cfg, indent=2) + "\n", encoding="utf-8")

    obs: dict[str, Any] = {
        "tag": tag, "recorded_at": utc_now(), "config": cfg,
        "meta": {"round": idx, "ports": {"http": http_port, "wake": udp_port,
                                         "bt": bt_port, "peer": peer_port},
                 "fg_bytes": fg.stat().st_size, "bg_bytes": args.bg_mib * (1 << 20),
                 "background_seeds": args.background_seeds,
                 "downlimit_kbps": args.downlimit_kbps},
        "samples": [], "checks": {}, "observations": {},
    }
    log = (root / "A.log").open("wb")
    cmd = [args.daemon, "--config", str(cfg_path), "--node-id", "A",
           "--workdir", str(root / "A"), "--sample", str(fg)]
    obs["meta"]["command_holder"] = " ".join(shlex.quote(c) for c in cmd)
    proc = subprocess.Popen(cmd, cwd=str(root), stdout=log, stderr=subprocess.STDOUT)
    peer_procs: list[subprocess.Popen] = []
    logs: list[Any] = []
    try:
        deadline = time.monotonic() + 240
        while time.monotonic() < deadline and proc.poll() is None:
            try:
                if http_json(http_port, "GET", "/health", timeout=2)[0] == 200:
                    break
            except Exception:
                pass
            time.sleep(0.5)
        obs["checks"]["daemon_started"] = proc.poll() is None
        if not obs["checks"]["daemon_started"]:
            return obs

        _, body = http_json(http_port, "POST", "/cli",
                            {"node": "A", "command": "inspect", "args": ["entries"]})
        entries = body.get("entries", [])
        fg_ih = next((e.get("infohash") for e in entries
                      if e.get("name") == fg.name), None)
        obs["meta"]["fg_infohash"] = fg_ih
        obs["meta"]["entries"] = [{"name": e.get("name"), "file_hash": e.get("file_hash"),
                                   "infohash": e.get("infohash"), "size": e.get("size")}
                                  for e in entries]
        wake_ok = 0
        for e in entries:
            if not e.get("infohash") or not e.get("file_hash"):
                continue
            reply = udp_roundtrip(udp_port, wake_frame(e["file_hash"], e["infohash"]))
            if reply and reply.get("status") == "OK":
                wake_ok += 1
        obs["checks"]["woken_entries"] = wake_ok
        obs["checks"]["all_entries_woke"] = wake_ok == len(entries) and len(entries) >= 51

        torrent_paths: list[str] = []
        for e in entries:
            ih = e.get("infohash")
            if not ih:
                continue
            try:
                with urllib.request.urlopen(
                        f"http://{SELF_IP}:{http_port}/torrent/{ih}", timeout=5) as r:
                    raw = r.read()
            except Exception as exc:
                obs.setdefault("checks", {}).setdefault("torrent_errors", []).append(
                    {"infohash": ih, "error": repr(exc)})
                continue
            if not raw:
                obs.setdefault("checks", {}).setdefault("torrent_errors", []).append(
                    {"infohash": ih, "error": "empty body"})
                continue
            local = root / "t" / f"{ih}.torrent"
            local.write_bytes(raw)
            ssh_run(f"mkdir -p {shlex.quote(str(root / 'peer' / 'cfg'))} "
                    f"{shlex.quote(str(root / 'peer' / 'dl'))} "
                    f"{shlex.quote(str(root / 't'))}")
            scp = subprocess.run(
                ["scp", "-i", SSH_KEY, "-o", "BatchMode=yes", str(local),
                 f"root@{PEER_IP}:{str(local)}"], capture_output=True, text=True, timeout=30)
            if scp.returncode == 0:
                torrent_paths.append(str(local))
            else:
                obs.setdefault("checks", {}).setdefault("scp_errors", []).append(
                    {"infohash": ih, "stderr": scp.stderr.strip()[-200:]})
        obs["checks"]["torrents_delivered"] = len(torrent_paths)
        if len(torrent_paths) < args.background_seeds + 1:
            return obs
        # 前台样本排首位，便于 aria2 优先拉它；精确的后台归因用 seed-tasks 的
        # 逐任务计数，不再依赖「主样本」这一不可控的顺序。
        if fg_ih:
            first = str(root / "t" / f"{fg_ih}.torrent")
            if first in torrent_paths:
                torrent_paths.remove(first)
                torrent_paths.insert(0, first)

        # transmission-cli 只跑队列第一个种子；aria2 并发拉全部 51 个真实种子，
        # 后台做种才有真实下载请求。前台吞吐用守护进程侧 seed-tasks 的
        # uploaded_bytes 差分衡量，不依赖 aria2 的 .ar2 分片文件名。
        remote_torrents = " ".join(shlex.quote(p) for p in torrent_paths)
        peer_cmd = (
            f"mkdir -p {shlex.quote(str(root / 'peer' / 'dl'))} && "
            f"timeout {args.round_secs + 30}s aria2c "
            f"--dir={shlex.quote(str(root / 'peer' / 'dl'))} "
            f"--max-concurrent-downloads={len(torrent_paths)} "
            f"--max-overall-download-limit={args.downlimit_kbps}K "
            f"--file-allocation=none --bt-tracker= --enable-dht=false "
            f"--enable-peer-exchange=false --summary-interval=0 "
            f"--console-log-level=warn {remote_torrents}"
        )
        peer_log = (root / "peer" / "aria2.log").open("wb")
        peer_proc = subprocess.Popen(
            ["ssh", "-i", SSH_KEY, "-o", "BatchMode=yes", "-o", "ConnectTimeout=6",
             f"root@{PEER_IP}", peer_cmd], stdout=peer_log, stderr=subprocess.STDOUT)
        peer_procs = [peer_proc]
        logs = [peer_log]
        time.sleep(2)
        obs["checks"]["downloader_launched"] = peer_proc.poll() is None
        obs["meta"]["command_downloader"] = f"ssh root@{PEER_IP} {peer_cmd}"

        start = time.monotonic()
        end = start + args.round_secs
        p0 = 0
        while time.monotonic() < end and proc.poll() is None:
            row = snapshot(http_port, fg_ih or "")
            obs["samples"].append(row)
            if len(obs["samples"]) % 10 == 0:
                # aria2 未完成的文件名为 `<name>.ar2`，只 stat 最终名会永远读到 0。
                final_p = shlex.quote(str(root / "peer" / "dl" / "foreground.bin"))
                partial_p = shlex.quote(str(root / "peer" / "dl" / "foreground.bin.ar2"))
                check = ssh_run(f"(stat -c %s {final_p} || stat -c %s {partial_p} "
                                f"|| echo 0) 2>/dev/null | tail -1")
                try:
                    p1 = int(check.stdout.strip().splitlines()[-1])
                except Exception:
                    p1 = p0
                obs.setdefault("foreground_progress", []).append(
                    {"at": row["at"], "downloaded_bytes": p1})
                p0 = p1
            time.sleep(1.0)

        valid = [r["up_bps"] for r in obs["samples"][1:]
                 if isinstance(r["up_bps"], (int, float))]
        unavailable = sum(1 for r in obs["samples"] if r["up_bps"] is None)
        progress = obs.get("foreground_progress", [])
        rows_all = obs["samples"]
        # 前台吞吐用守护进程侧主样本的真实 uploaded_bytes 差分；
        # 首个窗口只建基准，不计入（与 sysres::observe 一致）。
        fg_pairs = [(p, c) for p, c in zip(rows_all, rows_all[1:])
                    if isinstance(c.get("fg_served_bytes"), (int, float))
                    and isinstance(p.get("fg_served_bytes"), (int, float))]
        if fg_pairs:
            from datetime import datetime
            deltas = []
            for p, c in fg_pairs:
                try:
                    dt_s = max((datetime.fromisoformat(c["at"])
                                - datetime.fromisoformat(p["at"])).total_seconds(), 0.2)
                except Exception:
                    dt_s = 1.0
                deltas.append(max(0, c["fg_served_bytes"] - p["fg_served_bytes"]) / dt_s)
            fg_rate = sum(deltas) / len(deltas)
        else:
            fg_rate = None
        downloader_rate = None
        if len(progress) >= 2:
            dt = 10 * (len(progress) - 1)
            downloader_rate = (progress[-1]["downloaded_bytes"]
                               - progress[0]["downloaded_bytes"]) / max(dt, 1)
        threshold = None if fg_rate is None else fg_rate * args.ratio

        # 后台隔离：总数 - 主样本（前台）计数。只有 fg_total_bytes 与前台样本
        # 大小一致时才承认归因成立，否则不拿差值冒充后台上行。
        rows = obs["samples"]
        attribution_ok = bool(rows and rows[0].get("fg_total_bytes") == fg.stat().st_size)
        bg_deltas: list[float] = []
        for prev, cur in zip(rows, rows[1:]):
            total = cur.get("served_bytes")
            fg_now = cur.get("fg_served_bytes")
            fg_prev = prev.get("fg_served_bytes")
            if None in (total, fg_now, fg_prev, prev.get("served_bytes")):
                continue
            bg_now = total - fg_now
            bg_prev = prev["served_bytes"] - fg_prev
            dt_s = 1.0
            try:
                from datetime import datetime
                t0 = datetime.fromisoformat(prev["at"])
                t1 = datetime.fromisoformat(cur["at"])
                dt_s = max((t1 - t0).total_seconds(), 0.2)
            except Exception:
                pass
            bg_deltas.append(max(0, bg_now - bg_prev) / dt_s)

        obs["observations"] = {
            "sample_count": len(rows),
            "unavailable_up_bps": unavailable,
            "up_bps_max": max(valid) if valid else None,
            "up_bps_mean": sum(valid) / len(valid) if valid else None,
            "foreground_rate_bps": fg_rate,
            "downloader_progress_rate_bps": downloader_rate,
            "configured_ratio": args.ratio,
            "threshold_bps": threshold,
            "samples_above_threshold": sum(1 for v in valid if threshold is not None and v > threshold),
            "seed_active_last": rows[-1]["seed_active"] if rows else None,
            "served_bytes_delta": (rows[-1]["served_bytes"] - rows[0]["served_bytes"])
                                  if len(rows) >= 2 else None,
            "foreground_full_window": bool(progress and progress[-1]["downloaded_bytes"] < fg.stat().st_size),
            "window_seconds": args.round_secs,
            # 新增：真正隔离后的后台读数
            "attribution_ok": attribution_ok,
            "fg_total_bytes": rows[0].get("fg_total_bytes") if rows else None,
            "fg_served_bytes_last": rows[-1].get("fg_served_bytes") if rows else None,
            "bg_served_bytes_last": (rows[-1]["served_bytes"] - rows[-1]["fg_served_bytes"])
                                    if rows and rows[-1].get("fg_served_bytes") is not None else None,
            "bg_up_bps_max": max(bg_deltas) if bg_deltas and attribution_ok else None,
            "bg_up_bps_mean": sum(bg_deltas) / len(bg_deltas) if bg_deltas and attribution_ok else None,
            "bg_samples_above_threshold": sum(1 for v in bg_deltas
                                              if attribution_ok and threshold is not None and v > threshold),
            "bg_sample_count": len(bg_deltas) if attribution_ok else 0,
        }
    finally:
        if peer_procs:
            ssh_run(f"pkill -f {shlex.quote(tag)} || true", timeout=15)
        for p_peer in peer_procs:
            if p_peer.poll() is None:
                p_peer.terminate()
                try:
                    p_peer.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    p_peer.kill()
        for log in logs:
            log.close()
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
        log.close()
    return obs


def main() -> int:
    ap = argparse.ArgumentParser(description="K-04 上行采样（只记录观测）")
    ap.add_argument("--daemon", required=True)
    ap.add_argument("--work-root", required=True)
    ap.add_argument("--report", required=True)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--baseline-rounds", type=int, default=1,
                    help="0 后台做种的前台吞吐基准轮数，用于计算劣化")
    ap.add_argument("--round-secs", type=int, default=600)
    ap.add_argument("--background-seeds", type=int, default=50)
    ap.add_argument("--fg-mib", type=int, default=128)
    ap.add_argument("--bg-mib", type=int, default=1)
    ap.add_argument("--downlimit-kbps", type=int, default=128)
    ap.add_argument("--bg-downlimit-kbps", type=int, default=1600)
    ap.add_argument("--ratio", type=float, default=0.2)
    ap.add_argument("--reference-bps", type=int, default=100_000_000)
    ap.add_argument("--up-cap-bps", type=int, default=100_000_000)
    args = ap.parse_args()

    rounds: list[dict[str, Any]] = []
    import copy
    for i in range(1, args.baseline_rounds + 1):
        base = copy.copy(args)
        base.background_seeds = 0
        print(f"[K-04] baseline {i}/{args.baseline_rounds} start {utc_now()}", flush=True)
        obs = round_run(base, 100 + i)
        obs["meta"]["phase"] = "baseline_no_background"
        rounds.append(obs)
        print(f"[K-04] baseline {i} done {utc_now()}", flush=True)
    for i in range(1, args.rounds + 1):
        print(f"[K-04] round {i}/{args.rounds} start {utc_now()}", flush=True)
        obs = round_run(args, i)
        obs["meta"]["phase"] = "test_with_background"
        rounds.append(obs)
        print(f"[K-04] round {i} done {utc_now()}", flush=True)

    baselines = [r["observations"].get("foreground_rate_bps") for r in rounds
                 if r["meta"].get("phase") == "baseline_no_background"]
    base_rate = (sum(baselines) / len(baselines)) if baselines and all(
        isinstance(b, (int, float)) for b in baselines) else None
    degradations: list[float | None] = []
    for r in rounds:
        if r["meta"].get("phase") != "test_with_background":
            continue
        rate = r["observations"].get("foreground_rate_bps")
        degradations.append(None if not (base_rate and isinstance(rate, (int, float)))
                            else max(0.0, (base_rate - rate) / base_rate))
    report = {
        "suite": "K-04", "schema": "coldrevive.kpi.k04-observation/v1",
        "recorded_at": utc_now(),
        "criteria_doc": "docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md",
        "environment": {"holder": SELF_IP, "downloader": PEER_IP,
                        "daemon": args.daemon, "rounds": args.rounds,
                        "round_secs": args.round_secs,
                        "downlimit_kbps": args.downlimit_kbps,
                        "ratio": args.ratio,
                        "baseline_rounds": args.baseline_rounds,
                        "downloader": "aria2c (all torrents concurrent)"},
        "summary": {
            "baseline_foreground_rate_bps": base_rate,
            "foreground_degradation_per_test_round": degradations,
            "degradation_limit": 0.05,
            "background_isolation": "/health.served_bytes - /cli seed.served_bytes "
                                    "(only when fg_total_bytes matches sample file)",
        },
        "rounds": rounds,
        "verdict": "observation_only: no pass/fail assigned by this tool",
        "note": "首个差分窗口(sysres 首次 up_bps=0)不计入；计数器不可读记 unavailable；"
                "前台下载被 aria2 限速以维持 10 min 窗口，不能写成「无限制满速」；"
                "后台上行只在归因成立(attribution_ok=true)时才计算。",
    }
    Path(args.report).parent.mkdir(parents=True, exist_ok=True)
    Path(args.report).write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n",
                                 encoding="utf-8")
    print(json.dumps([r["observations"] for r in rounds], ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
