#!/usr/bin/env python3
"""K-05 受控污染检索量具（真实 KAD UDP 帧 + 真实文件内容哈希）。

判据：DOC-46 v1.1 K-05 —— 3 轮 ×100 查询，候选池 **2%** 污染，
每次查询取前 20 条去重候选，校验通过 / 有效候选 ≥95%，超时计失败。
DOC-43 v1.0 的 50% 污染轮次只作诊断；不拿旧观测充当 v1.1 结论。

做法：
  * 在本地起一个最小 KAD2 应答节点（0x01 boot -> 0x09 res；0x33 search -> 0x3B res）；
    帧格式照 cr-kad::kad_ed2k 与 coldrevive-ed2k::parse_search_res，不伪造生产代码。
  * 候选是真实文件；真实 file_id 由生产 coldrevive-ed2k link --file 从文件内容导出。
    其中 2% 答案故意给出错误 file_id（污染），文件名仍指向真实文件。
  * 查询用生产 coldrevive-ed2k search 真发 UDP；返回的 ed2k 链接逐条解析，
    file_id 再与「同一文件重新跑 link」的结果比对，不信任应答端自报。
  * 去重按已签口径用**内容 hash**（真实文件由生产 link 导出的 file_id），
    不按应答端自报的 claimed_id；超时查询按 1 个失败候选计入分母。
  * --pollution-ratio 可显式改回 0.5 做压力诊断，此时报告 gate_applicable=false。
  * 本脚本只输出观测；不判 pass，不写「有效率达标」，不改门禁字段。
"""

from __future__ import annotations

import argparse
import hashlib
import json
import random
import socket
import struct
import subprocess
import threading
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

PROTO_KAD = 0xE4
OP_BOOTSTRAP_REQ = 0x01
OP_BOOTSTRAP_RES = 0x09
OP_SEARCH_KEY_REQ = 0x33
OP_SEARCH_RES = 0x3B
TAG_HASH16, TAG_STRING, TAG_U32 = 0x01, 0x02, 0x03
TAG_FILENAME, TAG_FILESIZE = b"\x01", b"\x02"


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat()


def frame(op: int, payload: bytes) -> bytes:
    return bytes([PROTO_KAD, op]) + payload


def make_candidates(root: Path, count: int, size: int, seed: int) -> tuple[list[dict[str, Any]], str]:
    root.mkdir(parents=True, exist_ok=True)
    rng = random.Random(seed)
    rows: list[dict[str, Any]] = []
    for i in range(count):
        p = root / f"k05-{i:03d}.bin"
        p.write_bytes(bytes(((j * 37 + i * 11 + seed) % 256) for j in range(size)))
        rows.append({"path": str(p), "name": p.name, "size": size})
    term = "k05-pollution-" + hashlib.sha256(str(seed).encode()).hexdigest()[:12]
    return rows, term


def real_file_id(cli: str, path: str) -> str | None:
    try:
        out = subprocess.run([cli, "link", "--file", path], capture_output=True,
                             text=True, timeout=20)
        if out.returncode != 0:
            return None
        return json.loads(out.stdout).get("file_id")
    except Exception:
        return None


class KadResponder(threading.Thread):
    daemon = True

    def __init__(self, host: str, port: int, self_id: bytes, answers: list[dict[str, Any]]):
        super().__init__()
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.bind((host, port))
        self.self_id = self_id
        self.answers = answers
        self.counts = {"bootstrap": 0, "search": 0, "unknown": 0}
        self.stop_flag = False

    def run(self) -> None:
        while not self.stop_flag:
            try:
                data, addr = self.sock.recvfrom(65535)
            except OSError:
                break
            if len(data) < 2 or data[0] != PROTO_KAD:
                continue
            op, payload = data[1], data[2:]
            if op == OP_BOOTSTRAP_REQ:
                self.counts["bootstrap"] += 1
                ip = socket.inet_aton("127.0.0.1")[::-1]
                contact = (self.self_id + ip + struct.pack("<HHB", 4675, 4675, 8))
                body = (self.self_id + struct.pack("<HBH", 4675, 8, 1) + contact)
                self.sock.sendto(frame(OP_BOOTSTRAP_RES, body), addr)
            elif op == OP_SEARCH_KEY_REQ and len(payload) >= 16:
                self.counts["search"] += 1
                target = payload[:16]
                # 每次查询重新洗牌：否则前 20 条永远是固定的同一批候选，
                # 测出来的是这批候选的污染比例（0.65），不是候选池的 50% 污染。
                shuffled = random.sample(self.answers, len(self.answers))
                out = bytearray(self.self_id + target
                                + struct.pack("<H", min(len(shuffled), 256)))
                for a in shuffled:
                    out += bytes.fromhex(a["claimed_id"])
                    tags = bytearray([2])
                    name = a["name"].encode("utf-8")
                    tags += bytes([TAG_STRING]) + struct.pack("<H", 1) + TAG_FILENAME
                    tags += struct.pack("<H", len(name)) + name
                    tags += bytes([TAG_U32]) + struct.pack("<H", 1) + TAG_FILESIZE
                    tags += struct.pack("<I", a["size"])
                    out += tags
                self.sock.sendto(frame(OP_SEARCH_RES, bytes(out)), addr)
            else:
                self.counts["unknown"] += 1

    def close(self) -> None:
        self.stop_flag = True
        self.sock.close()


def search_once(cli: str, term: str, bootstrap: str, timeout_s: float) -> dict[str, Any]:
    # 本地受控节点不实现 RC4 混淆；显式要求明文帧，避免把封装不匹配误记成超时。
    cmd = [cli, "search", "--term", term, "--bootstrap", bootstrap,
           "--index-envelope", "plain"]
    t0 = time.monotonic()
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout_s)
        elapsed = time.monotonic() - t0
        if out.returncode != 0:
            return {"timed_out": True, "error": out.stderr.strip()[-200:], "elapsed": elapsed}
        d = json.loads(out.stdout)
        answers = d.get("answers") or []
        return {"timed_out": False, "elapsed": elapsed,
                "answers": answers, "error": d.get("error", ""),
                "raw": out.stdout[:1500]}
    except subprocess.TimeoutExpired:
        return {"timed_out": True, "error": "query timeout", "elapsed": time.monotonic() - t0}
    except Exception as exc:
        return {"timed_out": True, "error": repr(exc), "elapsed": time.monotonic() - t0}


def main() -> int:
    ap = argparse.ArgumentParser(description="K-05 受控污染检索观测（不自动 pass）")
    ap.add_argument("--report", required=True)
    ap.add_argument("--ed2k-cli", required=True)
    ap.add_argument("--candidate-dir", required=True)
    ap.add_argument("--candidates", type=int, default=100)
    ap.add_argument("--pollution-ratio", type=float, default=0.02,
                    help="DOC-46 v1.1 gate uses 0.02; other values are diagnostic only")
    ap.add_argument("--file-size", type=int, default=4096)
    ap.add_argument("--seed", type=int, default=20261130)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--queries-per-round", type=int, default=100)
    ap.add_argument("--top-n", type=int, default=20)
    ap.add_argument("--listen-port", type=int, default=4675)
    ap.add_argument("--query-timeout", type=float, default=8.0)
    ap.add_argument("--debug-one", action="store_true", help="只发一条查询并打印 CLI 原始输出")
    args = ap.parse_args()

    rows, term = make_candidates(Path(args.candidate_dir), args.candidates,
                                 args.file_size, args.seed)
    by_name: dict[str, str] = {}
    for r in rows:
        real = real_file_id(args.ed2k_cli, r["path"])
        if real is None:
            raise SystemExit(f"无法用生产 CLI 从真实文件导出 file_id: {r['path']}")
        r["real_id"] = real
        by_name[r["name"]] = real
    rng = random.Random(args.seed ^ 0x5A5A)
    order = list(range(len(rows)))
    rng.shuffle(order)
    polluted = set(order[:int(len(rows) * args.pollution_ratio)])
    answers: list[dict[str, Any]] = []
    for i, r in enumerate(rows):
        claimed = r["real_id"]
        if i in polluted:
            # 真实存在的另一条 file_id，故意错配：这就是受控污染候选。
            claimed = rows[(i + 17) % len(rows)]["real_id"]
        answers.append({"name": r["name"], "size": r["size"], "claimed_id": claimed,
                        "polluted": i in polluted})
    rng.shuffle(answers)

    self_id = hashlib.sha1(b"coldrevive-k05-kad-responder").digest()[:16]
    responder = KadResponder("127.0.0.1", args.listen_port, self_id, answers)
    responder.start()
    time.sleep(0.4)

    if args.debug_one:
        got = search_once(args.ed2k_cli, term, f"127.0.0.1:{args.listen_port}",
                          args.query_timeout)
        print(json.dumps({"responder": responder.counts, "query": got},
                         ensure_ascii=False, indent=2)[:4000])
        responder.close()
        return 0

    rounds: list[dict[str, Any]] = []
    try:
        for rnd in range(1, args.rounds + 1):
            effective_total = 0
            valid_total = 0
            timed_out = 0
            per_query: list[dict[str, Any]] = []
            for q in range(1, args.queries_per_round + 1):
                got = search_once(args.ed2k_cli, term, f"127.0.0.1:{args.listen_port}",
                                  args.query_timeout)
                if got["timed_out"]:
                    # 已签口径：超时查询计入分母为失败。按 1 个失败候选计，不静默丢弃。
                    timed_out += 1
                    effective_total += 1
                    per_query.append({"q": q, "timed_out": True, "effective": 1, "valid": 0})
                    continue
                seen: set[str] = set()
                effective = 0
                valid = 0
                for link in got["answers"][:args.top_n]:
                    claimed = (link.get("file_id") or "").lower()
                    name = (link.get("ed2k_link") or "").split("|file|")
                    fname = name[1].split("|")[0] if len(name) > 1 else ""
                    real = by_name.get(fname)
                    # 已签口径是「按内容 hash 去重」：真实文件用生产 CLI 从内容导出的
                    # file_id 作 key，不能用应答端自报的 claimed_id（会把污染候选
                    # 与真实候选误当成同一条）。映射不到本地真实文件时仍计入有效
                    # 分母，但校验不通过，避免把未知候选剔出分母美化数字。
                    key = real.lower() if real else (claimed or f"unknown:{fname}")
                    if not key or key in seen:
                        continue
                    seen.add(key)
                    effective += 1
                    if real is not None and claimed == real.lower():
                        valid += 1
                effective_total += effective
                valid_total += valid
                per_query.append({"q": q, "timed_out": False,
                                  "effective": effective, "valid": valid})
            rounds.append({
                "round": rnd, "query_count": args.queries_per_round,
                "timed_out_queries": timed_out,
                "effective_candidates": effective_total,
                "verified_candidates": valid_total,
                "ratio": None if effective_total == 0 else valid_total / effective_total,
                "per_query": per_query,
            })
    finally:
        responder.close()

    actual_ratio = len(polluted) / len(rows)
    report = {
        "suite": "K-05", "schema": "coldrevive.kpi.k05-pollution-observation/v2",
        "recorded_at": utc_now(),
        "criteria_doc": "docs/06-plan/PUBLIC-BETA-KPI-2026-12-01.md",
        "criteria_version": "1.1",
        "gate_criteria": {
            "pollution_ratio": 0.02,
            "pass_line": 0.95,
            "metric": "content_hash_verified_candidates / effective_candidates",
            "meaning_of_verified": "returned file_id equals file_id re-derived from the same real file by production CLI",
        },
        "gate_applicable": abs(actual_ratio - 0.02) < 1e-9,
        "environment": {"ed2k_cli": args.ed2k_cli, "term": term,
                        "bootstrap": f"127.0.0.1:{args.listen_port}",
                        "candidate_count": len(rows),
                        "polluted_count": len(polluted),
                        "pollution_ratio": actual_ratio,
                        "top_n": args.top_n},
        "responder_counts": responder.counts,
        "rounds": rounds,
        "verdict": "observation_only: no pass/fail assigned by this tool",
        "note": "候选来自真实文件，file_id 由生产 CLI 从内容导出；污染为故意错配的"
                "真实 file_id。去重按内容 hash，超时计 1 个失败候选；"
                "应答端每次查询重新洗牌，避免前 20 条固定为同一批候选。"
                "gate_applicable=false 表示本轮污染比例不是 v1.1 的 2%，只作诊断。"
                "KAD 应答节点只回答本地受控查询，不外推公网搜索。"
                "DOC-43 v1.0 的 50% 污染观测保留为诊断，不复用为 v1.1 结论。",
    }
    Path(args.report).parent.mkdir(parents=True, exist_ok=True)
    Path(args.report).write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n",
                                 encoding="utf-8")
    print(json.dumps({"responder": responder.counts,
                      "rounds": [{k: v for k, v in r.items() if k != "per_query"}
                                 for r in rounds]}, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
