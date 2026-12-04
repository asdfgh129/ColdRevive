#!/usr/bin/env python3
"""运行中测试的只读异常监控（K-08 五节点 + K-03 已收口证据）。

用途：在 72 h 观察窗口内尽早发现「进程没了 / 单元失败 / 事件文件不再增长 /
主机不可达」这类会让窗口白等的问题。只输出观测，不判 pass，不生成成功率或可达率，
不读取 config.json，不输出 node_salt / rpc_secret。

判据背景：DOC-48 v1.2（72 h）、ADR-012（禁止数值目标）；六个门禁机器字段一律不动。
"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import subprocess
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any

DEFAULT_KEY = r"C:\Users\bemin\AppData\Local\Temp\crkeys\id_ed25519"

# 窗口结束时间来自各节点实际启动时刻 +72 h，均为 UTC 观测值，不是判定结论。
NODE_SPECS: list[dict[str, Any]] = [
    {
        "node": "BETA-P01",
        "location": "local-windows",
        "events": r"C:\Users\bemin\AppData\Local\Temp\cr-k08-p01\events.jsonl",
        "window_end_utc": "2026-12-04T06:55:48Z",
        "unit": None,
        "process_node_id": None,
    },
    {
        "node": "BETA-P02",
        "location": "192.168.1.221",
        "events": "/opt/cr-k08-P02/events.jsonl",
        "window_end_utc": "2026-12-07T03:02:03Z",
        "unit": "cr-k08-P02",
        "process_node_id": "P02",
    },
    {
        "node": "BETA-P03",
        "location": "192.168.1.222",
        "events": "/opt/cr-k08-P03/events.jsonl",
        "window_end_utc": "2026-12-04T08:26:17Z",
        "unit": "cr-k08-P03",
        "process_node_id": "P03",
    },
    {
        "node": "BETA-P04",
        "location": "119.29.150.254",
        "events": "/opt/cr-k08-P04/events.jsonl",
        "window_end_utc": "2026-12-04T07:08:13Z",
        "unit": None,
        "process_node_id": "P04",
    },
    {
        "node": "BETA-P05",
        "location": "82.157.68.159",
        "events": "/opt/cr-k08-P05/events.jsonl",
        "window_end_utc": "2026-12-04T07:08:14Z",
        "unit": None,
        "process_node_id": "P05",
    },
]

K03_HOST = "192.168.1.221"
K03_REPORT = "/opt/cr-k03-72h-v2/report.json"


def now_utc() -> datetime:
    return datetime.now(timezone.utc)


def iso_utc(ts: float) -> str:
    return datetime.fromtimestamp(ts, timezone.utc).isoformat().replace("+00:00", "Z")


def parse_iso(value: str) -> datetime:
    return datetime.fromisoformat(value.replace("Z", "+00:00"))


def remote_cmd(spec: dict[str, Any]) -> str:
    events = shlex.quote(str(spec["events"]))
    parts = [
        "echo MARK_UTC=$(date -u +%Y-%m-%dT%H:%M:%SZ)",
        f"if [ -f {events} ]; then echo MARK_MTIME=$(stat -c %Y {events}); "
        f"echo MARK_LINES=$(wc -l < {events}); else echo MARK_MISSING; fi",
    ]
    if spec["unit"]:
        unit = shlex.quote(str(spec["unit"]))
        parts.append(f"echo MARK_UNIT=$(systemctl is-active {unit} 2>/dev/null || echo unknown)")
    parts.extend(
        [
            "echo MARK_PROCS_BEGIN",
            "for p in $(pgrep -x coldrevived); do printf 'PROC '; "
            "tr '\\0' ' ' < /proc/$p/cmdline; echo; done",
            "echo MARK_PROCS_END",
        ]
    )
    return "; ".join(parts)


def ssh_run(host: str, command: str, key: str) -> tuple[str | None, str | None]:
    argv = [
        "ssh", "-i", key,
        "-o", "BatchMode=yes",
        "-o", "StrictHostKeyChecking=yes",
        "-o", "ConnectTimeout=12",
        host, command,
    ]
    last_error = "ssh_failed: unknown"
    for _attempt in range(2):  # 单次瞬时 SSH 抖动不应直接报 blocked
        try:
            completed = subprocess.run(argv, capture_output=True, text=True, timeout=45)
        except (OSError, subprocess.TimeoutExpired) as exc:
            last_error = f"ssh_failed: {type(exc).__name__}"
            continue
        if completed.returncode == 0:
            return completed.stdout, None
        detail = (completed.stderr or "").strip().splitlines()
        last_error = (
            f"ssh_failed_exit_{completed.returncode}: {detail[-1] if detail else 'no stderr'}"
        )
    return None, last_error


def ssh_observe(host: str, command: str, key: str) -> tuple[dict[str, Any], str | None]:
    stdout, error = ssh_run(host, command, key)
    if error:
        return {}, error

    observation: dict[str, Any] = {}
    procs: list[str] = []
    in_procs = False
    for line in (stdout or "").splitlines():
        line = line.strip()
        if line.startswith("MARK_UTC="):
            observation["remote_utc"] = line.split("=", 1)[1]
        elif line.startswith("MARK_MTIME="):
            observation["mtime_epoch"] = line.split("=", 1)[1]
        elif line.startswith("MARK_LINES="):
            observation["lines"] = line.split("=", 1)[1]
        elif line == "MARK_MISSING":
            observation["missing"] = True
        elif line.startswith("MARK_UNIT="):
            observation["unit"] = line.split("=", 1)[1]
        elif line == "MARK_PROCS_BEGIN":
            in_procs = True
        elif line == "MARK_PROCS_END":
            in_procs = False
        elif in_procs and line.startswith("PROC "):
            procs.append(line[5:])
    observation["processes"] = procs
    return observation, None


def local_observe(events: str) -> dict[str, Any]:
    path = Path(events)
    if not path.is_file():
        return {"missing": True}
    with path.open("rb") as handle:
        lines = sum(1 for _ in handle)
    return {"mtime_epoch": str(int(path.stat().st_mtime)), "lines": str(lines), "processes": []}


def classify(
    spec: dict[str, Any],
    observation: dict[str, Any],
    error: str | None,
    now: datetime,
    stale_hours: float,
) -> dict[str, Any]:
    result: dict[str, Any] = {
        "node": spec["node"],
        "location": spec["location"],
        "events_path": spec["events"],
        "window_end_utc": spec["window_end_utc"],
        "anomalies": [],
    }
    if error:
        result.update(state="blocked", reason=error)
        return result

    window_complete = now >= parse_iso(spec["window_end_utc"])
    result["window_complete_by_clock"] = window_complete
    if observation.get("missing"):
        result["anomalies"].append("events_file_missing")
    else:
        try:
            mtime = datetime.fromtimestamp(int(observation["mtime_epoch"]), timezone.utc)
            result["last_event_mtime_utc"] = iso_utc(mtime.timestamp())
            result["event_lines"] = int(observation["lines"])
            age_hours = (now - mtime).total_seconds() / 3600.0
            result["event_age_hours"] = round(age_hours, 2)
            if age_hours > stale_hours and not window_complete:
                result["anomalies"].append(f"events_stale_gt_{stale_hours:g}h")
        except (KeyError, ValueError, OSError):
            result["anomalies"].append("events_metadata_unreadable")

    if not window_complete:
        unit = observation.get("unit")
        if unit is not None and unit not in ("active", "running"):
            result["unit_state"] = unit
            result["anomalies"].append(f"unit_not_active:{unit}")
        node_id = spec.get("process_node_id")
        if node_id:
            procs = observation.get("processes", [])
            result["process_seen"] = any(
                f"--node-id {node_id}" in proc and "coldrevived" in proc for proc in procs
            )
            if not result["process_seen"]:
                result["anomalies"].append("process_not_found")
        else:
            result["process_check"] = "not_available_on_local_windows"
    else:
        result["process_check"] = "not_expected_after_window_end"

    if result["anomalies"]:
        result["state"] = "anomaly"
    elif window_complete:
        result["state"] = "complete_observation_window"
    else:
        result["state"] = "ok"
    return result


def check_k03(key: str) -> dict[str, Any]:
    command = (
        "if [ -f /opt/cr-k03-72h-v2/report.json ]; then "
        "python3 -c 'import json;d=json.load(open(\"/opt/cr-k03-72h-v2/report.json\"));"
        "o=d[\"observation\"];print(\"WINDOW=\",o[\"window_complete\"]);"
        "print(\"GAPS=\",o[\"gaps_gt_2s\"]);print(\"CRASHES=\",o[\"crashes\"]);"
        "print(\"SAMPLES=\",o[\"sample_count\"])'; "
        "else echo REPORT_MISSING; fi"
    )
    stdout, error = ssh_run(f"root@{K03_HOST}", command, key)
    if error:
        return {"state": "blocked", "reason": error, "anomalies": ["k03_report_unreachable"]}
    text = (stdout or "").strip()
    if not text or "REPORT_MISSING" in text:
        return {"state": "anomaly", "anomalies": ["k03_report_missing"]}
    fields: dict[str, str] = {}
    for line in text.splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            fields[k.strip()] = v.strip()
    result: dict[str, Any] = {
        "report_path": K03_REPORT,
        "window_complete": fields.get("WINDOW"),
        "gaps_gt_2s": fields.get("GAPS"),
        "crashes": fields.get("CRASHES"),
        "sample_count": fields.get("SAMPLES"),
        "anomalies": [],
    }
    if fields.get("WINDOW") != "True":
        result["anomalies"].append("k03_window_not_complete")
    if fields.get("GAPS") not in (None, "0"):
        result["anomalies"].append("k03_gaps_gt_2s_reported")
    if fields.get("CRASHES") not in (None, "0"):
        result["anomalies"].append("k03_crashes_reported")
    result["state"] = "anomaly" if result["anomalies"] else "ok"
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description="read-only monitor for running ColdRevive tests")
    parser.add_argument("--key", default=os.environ.get("CR_SSH_KEY", DEFAULT_KEY))
    parser.add_argument("--stale-hours", type=float, default=2.5)
    args = parser.parse_args()

    now = now_utc()
    nodes: list[dict[str, Any]] = []
    for spec in NODE_SPECS:
        host = f"root@{spec['location']}" if spec["location"] != "local-windows" else None
        if host:
            observation, error = ssh_observe(host, remote_cmd(spec), args.key)
        else:
            observation, error = local_observe(str(spec["events"])), None
        nodes.append(classify(spec, observation, error, now, args.stale_hours))

    report: dict[str, Any] = {
        "schema": "coldrevive.running-tests-monitor/v1",
        "checked_at_utc": iso_utc(now.timestamp()),
        "stale_after_hours": args.stale_hours,
        "nodes": nodes,
        "k03": check_k03(args.key),
        "verdict": "observation_only: no pass, no success rate, no reachability rate",
    }
    counts = {"ok": 0, "anomaly": 0, "blocked": 0, "complete_observation_window": 0}
    for item in nodes + [report["k03"]]:
        state = item.get("state", "unknown")
        counts[state] = counts.get(state, 0) + 1
    report["summary"] = counts
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
