#!/usr/bin/env python3
"""生成正式发布包并逐文件量测体积（K-07 量具）。

判据：docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md v1.0 K-07
  - 每个实际发布的平台/架构 1 个产物
  - 包体 ≤ 60 MB（SI：60,000,000 B）
  - 调试符号、测试夹具、取证 kit 不计入
  - 无正式产物记 not_verified

本脚本只输出观测（size_bytes / within_limit / 逐文件 sha256），不写 pass。
"""

from __future__ import annotations

import argparse
import hashlib
import json
import tarfile
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

LIMIT_BYTES = 60_000_000
CRITERIA_SHA = "25630fb3082866346ac363f96703baeb2a1b8680e61fd34d9756552e7bd1df50"


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat()


def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with p.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main() -> int:
    ap = argparse.ArgumentParser(description="K-07 release packaging and size observation")
    ap.add_argument("--stage-dir", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--version", required=True)
    ap.add_argument("--platform", required=True)
    ap.add_argument("--arch", required=True)
    ap.add_argument("--git-commit", default="unknown")
    ap.add_argument("--format", choices=("zip", "targz"), default="zip")
    args = ap.parse_args()

    stage = Path(args.stage_dir).resolve()
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    files = sorted(p for p in stage.rglob("*") if p.is_file())
    if not files:
        raise SystemExit("stage-dir 内没有文件；不得用空包冒充发布产物")

    stem = f"coldrevive-{args.version}-{args.platform}-{args.arch}"
    if args.format == "zip":
        archive = out / f"{stem}.zip"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as z:
            for p in files:
                z.write(p, arcname=str(p.relative_to(stage)).replace("\\", "/"))
    else:
        import gzip
        archive = out / f"{stem}.tar.gz"
        raw = out / f"{stem}.tar"
        with tarfile.open(raw, "w") as t:
            for p in files:
                t.add(p, arcname=str(p.relative_to(stage)).replace("\\", "/"))
        with raw.open("rb") as src, gzip.open(archive, "wb") as dst:
            while chunk := src.read(1 << 20):
                dst.write(chunk)
        raw.unlink()

    manifest: dict[str, Any] = {
        "suite": "K-07",
        "schema": "coldrevive.kpi.k07-observation/v1",
        "recorded_at": utc_now(),
        "criteria_doc": "docs/06-plan/PUBLIC-BETA-KPI-2026-11-30.md",
        "criteria_sha256": CRITERIA_SHA,
        "version": args.version,
        "platform": args.platform,
        "arch": args.arch,
        "git_commit": args.git_commit,
        "format": args.format,
        "package_file": archive.name,
        "package_sha256": sha256_file(archive),
        "package_size_bytes": archive.stat().st_size,
        "limit_bytes": LIMIT_BYTES,
        "within_limit_observation": archive.stat().st_size <= LIMIT_BYTES,
        "files": [{"path": str(p.relative_to(stage)).replace("\\", "/"),
                   "size_bytes": p.stat().st_size, "sha256": sha256_file(p)} for p in files],
        "verdict": "observation_only: no pass/fail assigned by this tool",
        "note": "只统计 stage-dir 内实际发布文件；调试符号/测试夹具/取证 kit 不入库。"
                "未构建的平台/架构不在本清单中，另记 not_verified。",
    }
    (out / f"{stem}.manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"package": str(archive), "size": manifest["package_size_bytes"],
                      "within_limit_observation": manifest["within_limit_observation"]},
                     ensure_ascii=False))
    return 0


if __name__ == "__main__":
    main()
