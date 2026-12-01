#!/usr/bin/env python3
"""K-08 邀请制公测运行数据：脱敏聚合导出（只描述，不设合格率）。

判据：docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md v1.0 K-08
       + docs/06-plan/PUBLIC-BETA-KPI-2026-12-01-v12.md v1.2（仅替换周期为 72 h）+ ADR-012
  - 只纳入明确同意采集的节点；无同意不计入
  - 观察周期 72 h（3 天）；不设数值合格率
  - 不报成功率／可达率；ACK 不等于可发现；不外推公网

输入 JSONL 每行是一条脱敏事件：
  {"consent":true,"node_hash":"<脱敏ID>","day":3,"environment":"home-cone",
   "path":"punched-direct","failure_reason":""}
consent 非 true、node_hash 缺失、day 越界都直接排除，不猜。
无输入数据时输出 not_verified，不生成空的成功率。
"""

from __future__ import annotations

import argparse
import hashlib
import json
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat()


def main() -> int:
    ap = argparse.ArgumentParser(description="K-08 de-identified beta metrics export")
    ap.add_argument("--events", help="consented de-identified JSONL; absent => not_verified")
    ap.add_argument("--out", required=True)
    ap.add_argument("--window-days", type=int, default=3, help="v1.2: 3 days = 72 h")
    ap.add_argument("--criteria-doc", default="docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md",
                    help="signed criteria doc to cite in the report")
    args = ap.parse_args()

    report: dict[str, Any] = {
        "suite": "K-08", "schema": "coldrevive.kpi.k08-descriptive/v1",
        "recorded_at": utc_now(),
        "criteria_doc": args.criteria_doc,
        "window_days": args.window_days,
        "observation": {
            "consented_nodes": 0, "excluded_no_consent": 0, "excluded_invalid": 0,
            "by_environment": {}, "paths_observed": {}, "failure_reasons": {},
            "status": "not_verified",
        },
        "verdict": "descriptive_only: no pass rate, no success rate, no reachability rate",
        "note": "只记明确同意采集的受邀节点；观察周期 72 h（3 天，DOC-48 v1.2）；ADR-012 禁止数值目标。",
    }
    if args.events and Path(args.events).is_file():
        nodes: set[str] = set()
        by_env: dict[str, Counter] = defaultdict(Counter)
        reasons: Counter = Counter()
        excluded_consent = excluded_invalid = 0
        for line in Path(args.events).read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            try:
                row = json.loads(line)
            except json.JSONDecodeError:
                excluded_invalid += 1
                continue
            if row.get("consent") is not True:
                excluded_consent += 1
                continue
            node = row.get("node_hash")
            day = row.get("day")
            if not isinstance(node, str) or not node or not isinstance(day, int) \
                    or not 1 <= day <= args.window_days:
                excluded_invalid += 1
                continue
            nodes.add(node)
            env = str(row.get("environment") or "unspecified")
            path = str(row.get("path") or "unspecified")
            by_env[env][path] += 1
            if row.get("failure_reason"):
                reasons[str(row["failure_reason"])] += 1
        report["observation"].update({
            "consented_nodes": len(nodes),
            "excluded_no_consent": excluded_consent,
            "excluded_invalid": excluded_invalid,
            "by_environment": {k: dict(v) for k, v in by_env.items()},
            "paths_observed": dict(Counter(
                p for c in by_env.values() for p, n in c.items() for _ in range(n))),
            "failure_reasons": dict(reasons),
        })
        if nodes:
            report["observation"]["status"] = "observed_descriptive"
        else:
            # 有事件文件但没有一个 consent=true 的有效节点，仍是空聚合，
            # 不能因为文件存在就写成已观测。
            report["observation"]["status"] = "not_verified"
            report["observation"]["blocker"] = (
                "事件文件存在但无 consent=true 的有效受邀节点；不生成空聚合，K-08 记 not_verified。")
    else:
        report["observation"]["blocker"] = (
            "无明确同意采集的 72 h 运行数据；不生成空聚合、不报成功率，K-08 记 not_verified。")

    Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    Path(args.out).write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n",
                              encoding="utf-8")
    print(json.dumps(report["observation"], ensure_ascii=False, indent=2)[:1200])
    return 0


if __name__ == "__main__":
    main()
