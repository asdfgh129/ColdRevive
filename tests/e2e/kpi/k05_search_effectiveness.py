#!/usr/bin/env python3
"""K-05 搜索有效率量具（只接受真实候选来源，拒绝合成观测）。

判据：docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md v1.0 K-05
  - 3 轮 ×100 查询；污染候选占候选池 50%
  - 每次查询取前 20 条**去重候选**，按内容 hash 去重
  - 超时查询计入失败；校验通过 / 有效候选 逐轮计算

输入 `--candidates <jsonl>` 必须由真实搜索量具产出，每行：
  {"query":"...", "timed_out":false,
   "candidates":[{"content_hash":"<sha256>", "path":"<本地真实文件>"}]}
本脚本自己重算每个 path 的 sha256，不信来源自报的 verified。
候选来源缺失时只允许 `--probe`：探测 /cli find 的返回形状并记录 unavailable，
绝不把「命中数 > 0」写成有效率通过。
"""

from __future__ import annotations

import argparse
import hashlib
import json
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat()


def sha256_file(path: Path) -> str | None:
    h = hashlib.sha256()
    try:
        with path.open("rb") as f:
            for chunk in iter(lambda: f.read(1 << 20), b""):
                h.update(chunk)
    except OSError:
        return None
    return h.hexdigest()


def probe_find(port: int, query: str) -> dict[str, Any]:
    payload = json.dumps({"node": "A", "command": "find", "args": [query]}).encode()
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}/cli", data=payload, method="POST",
        headers={"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=3) as r:
            body = json.loads(r.read().decode("utf-8"))
        result = body.get("result", {})
        return {"ok": True, "keys": sorted(result.keys()),
                "count": result.get("count"),
                "has_candidate_list": any(
                    isinstance(v, list) and v and isinstance(v[0], dict)
                    for v in result.values())}
    except Exception as exc:
        return {"ok": False, "error": repr(exc)}


def evaluate(lines: list[dict[str, Any]], *, expected_pollution_ratio: float) -> dict[str, Any]:
    valid_total = 0
    checked_total = 0
    timed_out = 0
    per_query: list[dict[str, Any]] = []
    for row in lines:
        if row.get("timed_out"):
            timed_out += 1
            per_query.append({"query": row.get("query"), "timed_out": True,
                              "valid": 0, "effective": 0, "ratio": None})
            continue
        seen: set[str] = set()
        effective: list[dict[str, Any]] = []
        for c in (row.get("candidates") or [])[:20]:
            claimed = c.get("content_hash") or ""
            if claimed in seen:
                continue
            seen.add(claimed)
            p = Path(c.get("path") or "")
            got = sha256_file(p) if p.is_absolute() else None
            if got is None:
                continue
            effective.append({"content_hash": got, "verified": got == claimed})
        checked = len(effective)
        valid = sum(1 for c in effective if c["verified"])
        checked_total += checked
        valid_total += valid
        per_query.append({"query": row.get("query"), "timed_out": False,
                          "effective": checked, "valid": valid,
                          "ratio": None if checked == 0 else valid / checked})
    return {
        "query_count": len(lines),
        "timed_out_queries": timed_out,
        "effective_candidates": checked_total,
        "verified_candidates": valid_total,
        "ratio": None if checked_total == 0 else valid_total / checked_total,
        "expected_pollution_ratio": expected_pollution_ratio,
        "per_query": per_query,
    }


def main() -> int:
    ap = argparse.ArgumentParser(description="K-05 搜索有效率观测（不自动 pass）")
    ap.add_argument("--report", required=True)
    ap.add_argument("--candidates")
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--queries-per-round", type=int, default=100)
    ap.add_argument("--pollution-ratio", type=float, default=0.5)
    ap.add_argument("--probe-port", type=int)
    args = ap.parse_args()

    report: dict[str, Any] = {
        "suite": "K-05", "schema": "coldrevive.kpi.k05-observation/v1",
        "recorded_at": utc_now(),
        "criteria_doc": "docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md",
        "observation": {"rounds": [], "status": "not_verified"},
        "verdict": "observation_only: no pass/fail assigned by this tool",
    }
    if args.candidates:
        rows = [json.loads(line) for line in
                Path(args.candidates).read_text(encoding="utf-8").splitlines() if line.strip()]
        for r in range(1, args.rounds + 1):
            chunk = rows[(r - 1) * args.queries_per_round:r * args.queries_per_round]
            observed = evaluate(chunk, expected_pollution_ratio=args.pollution_ratio)
            observed["round"] = r
            report["observation"]["rounds"].append(observed)
        report["observation"]["status"] = "observed_with_real_candidates"
    elif args.probe_port:
        probes = []
        for q in ("coldrevive-k05-probe-1", "coldrevive-k05-probe-2"):
            probes.append({"query": q, "result": probe_find(args.probe_port, q)})
        report["observation"]["probe"] = probes
        report["observation"]["blocker"] = (
            "/cli find 只返回 hit_node/count，不返回前 20 条去重候选与内容 hash；"
            "无法按已签分母计算有效率。公共 eD2K 搜索量具不能受控注入 50% 污染。"
            "因此本项记 not_verified，未把命中数冒充有效率。")
        report["observation"]["unavailable"] = True
    else:
        report["observation"]["blocker"] = "既无真实候选来源也未指定探测口；不合成观测。"

    Path(args.report).parent.mkdir(parents=True, exist_ok=True)
    Path(args.report).write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n",
                                 encoding="utf-8")
    print(json.dumps(report["observation"], ensure_ascii=False, indent=2)[:2000])
    return 0


if __name__ == "__main__":
    main()
