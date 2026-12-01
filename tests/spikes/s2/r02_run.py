#!/usr/bin/env python3
"""R-02 公网运营速率实验执行包装器（DOC-35 决定 6 + 7=C）。

职责（顺序固定，任一步失败即 BLOCKED，绝不自动 pass）：
  1. 字节级 sha256 校验预注册判据文件与 spikes.json 登记值一致；
  2. 校验 bootstrap 清单新鲜度（<= 判据 bootstrap_max_age_hours）且全为公网 IPv4；
  3. 运行 `kad-mini r02-live --check` 门禁，passed 才继续；
  4. （仅当 --execute）调用不带 --check 的真实公网双轨发布，落盘报告；
  5. 归档：写 MANIFEST.json（含各文件 sha256），不判 pass、不回填 spikes.json。

默认只做 1-3（dry-run）。真实对外写入必须显式 --execute 且 --attest。
"""
import argparse
import datetime as dt
import hashlib
import ipaddress
import json
import os
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
CRITERIA = os.path.join(ROOT, "tests", "fixtures", "r02-operational-rate.toml")
SPIKES = os.path.join(HERE, "..", "spikes.json")
EVID = os.path.join(ROOT, "tests", "ARCHIVE", "evidence")
MINI = os.path.join(HERE, "kad-mini", "target", "debug", "kad-mini.exe")
if not os.path.exists(MINI):
    # Linux lab hosts build the same zero-dependency spike without .exe.
    MINI = os.path.join(HERE, "kad-mini", "target", "debug", "kad-mini")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def global_ipv4(s):
    try:
        a = ipaddress.IPv4Address(s)
    except ValueError:
        return False
    return (a.is_global and not a.is_private and not a.is_loopback
            and not a.is_link_local and not a.is_multicast and not a.is_reserved
            and not a.is_unspecified)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--bootstrap", required=True)
    ap.add_argument("--execute", action="store_true", help="really send public KAD packets")
    ap.add_argument("--attest", action="store_true", help="operator attestation for live run")
    ap.add_argument("--out", help="evidence dir name (default: auto)")
    args = ap.parse_args()
    # 探针子进程 cwd=HERE；把 bootstrap 统一成绝对路径，避免相对路径被解析到
    # tests/spikes/s2/ 下而误报「无法读取 bootstrap」。
    args.bootstrap = os.path.abspath(args.bootstrap)

    result = {"schema": "coldrevive.r02.run-wrapper/v1",
              "generated_at": dt.datetime.now(dt.timezone.utc).isoformat(),
              "execute_requested": args.execute, "steps": [], "verdict": "BLOCKED"}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": detail})
        return ok

    with open(SPIKES, encoding="utf-8") as f:
        spikes = json.load(f)
    auth = spikes.get("r02_operational_rate_review", {})

    # 1. criteria sha256 byte-exact
    if not os.path.exists(CRITERIA):
        step("criteria_file_exists", False, CRITERIA); return dump(result)
    actual = sha256(CRITERIA)
    registered = auth.get("criteria_sha256", "")
    step("criteria_sha256", actual == registered, {"actual": actual, "registered": registered})
    if actual != registered:
        return dump(result)

    # 2. bootstrap freshness + public-only
    with open(CRITERIA, encoding="utf-8") as f:
        criteria_text = f.read()
    import re
    m = re.search(r"bootstrap_max_age_hours\s*=\s*(\d+)", criteria_text)
    max_age_h = int(m.group(1)) if m else 48
    # v2 修复：墙钟上限与 key 数由判据文件读出后显式传给探针，
    # 绝不依赖探针内置默认值（否则「判据固定后工具可悄悄放宽」）。
    mcap = re.search(r"wall_clock_cap_s\s*=\s*([0-9.]+)", criteria_text)
    wall_cap = float(mcap.group(1)) if mcap else None
    mkey = re.search(r"^key_count\s*=\s*(\d+)", criteria_text, re.M)
    key_count = int(mkey.group(1)) if mkey else None
    mver = re.search(r'^version\s*=\s*"([^"]+)"', criteria_text, re.M)
    criteria_version = mver.group(1) if mver else None
    mproto = re.search(r"^max_protocol_ratio\s*=\s*([0-9.]+)", criteria_text, re.M)
    max_protocol_ratio = float(mproto.group(1)) if mproto else None
    msuccess = re.search(r"^min_success_samples\s*=\s*(\d+)", criteria_text, re.M)
    min_success_samples = int(msuccess.group(1)) if msuccess else None
    # v5 正向能力对照参数必须由判据读取，不能由探针内置默认值替代。
    def toml_section(text, name):
        m = re.search(r"^\[" + re.escape(name) + r"\]\s*$", text, re.M)
        if not m:
            return ""
        nxt = re.search(r"^\[", text[m.end():], re.M)
        return text[m.end(): m.end() + nxt.start()] if nxt else text[m.end():]

    mpeers = re.search(r"^peers\s*=\s*\[([^\]]*)\]", toml_section(criteria_text, "positive_control"), re.M)
    control_peers = re.findall(r'"([^"]+)"', mpeers.group(1)) if mpeers else []
    mckw = re.search(r"^min_keyword_acks\s*=\s*(\d+)", criteria_text, re.M)
    mcsrc = re.search(r"^min_source_acks\s*=\s*(\d+)", criteria_text, re.M)
    mchit = re.search(r"^min_search_hits\s*=\s*(\d+)", criteria_text, re.M)
    control_thresholds = tuple(int(m.group(1)) for m in (mckw, mcsrc, mchit) if m)
    # v6 运营期分配目标与 ACK/命中门槛必须来自判据文件，不能由工具内置。
    assign_section = toml_section(criteria_text, "operational_assignment")
    massign = re.search(r"^peers\s*=\s*\[([^\]]*)\]", assign_section, re.M)
    assigned_peers = re.findall(r'"([^"]+)"', massign.group(1)) if massign else []
    mops = re.search(r"^min_operational_ack_hit_keys\s*=\s*(\d+)", assign_section, re.M)
    min_operational_ack_hit_keys = int(mops.group(1)) if mops else None
    # v7 前置条件拆分：发布目标数（语料集中度）与已验证路由池节点数（环境广度）。
    mpt = re.search(r"^min_distinct_publish_targets\s*=\s*(\d+)", criteria_text, re.M)
    min_distinct_publish_targets = int(mpt.group(1)) if mpt else None
    mvp = re.search(r"^min_distinct_verified_pool_nodes\s*=\s*(\d+)", criteria_text, re.M)
    min_distinct_verified_pool_nodes = int(mvp.group(1)) if mvp else None
    # v8：语料模式与升级规则必须由判据显式给出，工具不得内置默认值。
    mcm = re.search(r'^mode\s*=\s*"([^"]+)"', assign_section, re.M)
    corpus_mode = mcm.group(1) if mcm else None
    buckets_section = toml_section(criteria_text, "buckets")
    mwarn = re.search(r"^warning_threshold_ratio\s*=\s*([0-9.]+)", buckets_section, re.M)
    warning_threshold_ratio = float(mwarn.group(1)) if mwarn else None
    mesamp = re.search(r"^min_effective_samples\s*=\s*(\d+)", buckets_section, re.M)
    min_effective_samples = int(mesamp.group(1)) if mesamp else None
    mescalate = re.search(r"^escalation_on_warning\s*=\s*(true|false)", buckets_section, re.M)
    escalation_on_warning = mescalate.group(1) == "true" if mescalate else None
    mescverdict = re.search(r'^escalation_verdict\s*=\s*"([^"]+)"', buckets_section, re.M)
    escalation_verdict = mescverdict.group(1) if mescverdict else None
    v8_mode = bool(corpus_mode and corpus_mode.startswith("random_unrelated"))
    assigned_ok = len(assigned_peers) >= 1 or (v8_mode and len(assigned_peers) == 0)
    v8_fields_ok = (not v8_mode) or (
        warning_threshold_ratio is not None and min_effective_samples is not None
        and escalation_on_warning is True and escalation_verdict == "escalate_r02")
    step("criteria_params_parsed",
         wall_cap is not None and key_count is not None and criteria_version is not None
         and max_protocol_ratio is not None and min_success_samples is not None
         and len(control_peers) >= 1 and len(control_thresholds) == 3
         and assigned_ok and min_operational_ack_hit_keys is not None
         and min_distinct_publish_targets is not None
         and min_distinct_verified_pool_nodes is not None and v8_fields_ok,
         {"wall_clock_cap_s": wall_cap, "key_count": key_count, "version": criteria_version,
          "max_protocol_ratio": max_protocol_ratio, "min_success_samples": min_success_samples,
          "control_peers": control_peers, "control_thresholds": control_thresholds,
          "assigned_peers": assigned_peers, "corpus_mode": corpus_mode,
          "min_operational_ack_hit_keys": min_operational_ack_hit_keys,
          "min_distinct_publish_targets": min_distinct_publish_targets,
          "min_distinct_verified_pool_nodes": min_distinct_verified_pool_nodes,
          "warning_threshold_ratio": warning_threshold_ratio,
          "min_effective_samples": min_effective_samples,
          "escalation_on_warning": escalation_on_warning,
          "escalation_verdict": escalation_verdict})
    if (wall_cap is None or key_count is None or criteria_version is None
            or max_protocol_ratio is None or min_success_samples is None
            or len(control_peers) < 1 or len(control_thresholds) != 3
            or not assigned_ok or min_operational_ack_hit_keys is None
            or min_distinct_publish_targets is None
            or min_distinct_verified_pool_nodes is None or not v8_fields_ok):
        return dump(result)
    age_h = (dt.datetime.now().timestamp() - os.path.getmtime(args.bootstrap)) / 3600.0
    step("bootstrap_freshness", age_h <= max_age_h, {"age_hours": round(age_h, 2), "max_hours": max_age_h})
    with open(args.bootstrap, encoding="utf-8") as f:
        nodes = json.load(f)
    bad = [n for n in nodes if not global_ipv4(str(n.get("ip", ""))) or int(n.get("port", 0)) <= 0]
    step("bootstrap_public_only", not bad and len(nodes) >= 10,
         {"nodes": len(nodes), "bad": bad[:5]})
    if age_h > max_age_h or bad or len(nodes) < 10:
        return dump(result)

    if not os.path.exists(MINI):
        step("binary_exists", False, MINI); return dump(result)

    base = [MINI, "r02-live", "--bootstrap", args.bootstrap,
            "--criteria-sha256", actual, "--criteria-version", criteria_version,
            "--wall-clock-cap-s", str(wall_cap), "--key-count", str(key_count),
            "--max-protocol-ratio", str(max_protocol_ratio),
            "--min-success-samples", str(min_success_samples),
            "--min-control-keyword-acks", str(control_thresholds[0]),
            "--min-control-source-acks", str(control_thresholds[1]),
            "--min-control-search-hits", str(control_thresholds[2]),
            *[x for peer in control_peers for x in ("--control-peer", peer)],
            "--min-operational-ack-hit-keys", str(min_operational_ack_hit_keys),
            "--min-distinct-publish-targets", str(min_distinct_publish_targets),
            "--min-distinct-verified-pool-nodes", str(min_distinct_verified_pool_nodes),
            *[x for peer in assigned_peers for x in ("--assigned-peer", peer)],
            "--corpus-mode", corpus_mode or "assigned-zone-v7",
            "--warning-threshold-ratio", str(warning_threshold_ratio if warning_threshold_ratio is not None else 0.20),
            "--min-effective-samples", str(min_effective_samples if min_effective_samples is not None else 10),
            "--escalation-verdict", escalation_verdict or "no_rejection_warning",
            "--attest-i-am-the-experiment-operator"]

    # 3. gate check
    chk = subprocess.run(base + ["--check"], capture_output=True, text=True, cwd=HERE)
    try:
        rep = json.loads([l for l in chk.stdout.splitlines() if l.startswith("{")][-1])
        gate_ok = rep.get("gate", {}).get("passed", False)
    except Exception as exc:
        gate_ok = False
        rep = {"parse_error": str(exc), "stdout": chk.stdout[:500], "stderr": chk.stderr[:500]}
    step("gate_check", gate_ok, rep)
    if not gate_ok:
        return dump(result)

    if not args.execute:
        result["verdict"] = "DRY_RUN_GATE_PASSED"
        return dump(result)

    if not args.attest:
        step("execute_attestation", False, "需要 --attest 才执行不可逆公网发布")
        return dump(result)

    # 4. real run — 探针 --stream-dir 直接写证据目录，逐 key 落盘 + fsync。
    out_name = args.out or ("r02-operational-rate-" + dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ"))
    outdir = os.path.join(EVID, out_name)
    os.makedirs(outdir, exist_ok=True)
    # 判据与 bootstrap 原件随证据归档；sha 由 MANIFEST 逐文件登记，
    # bootstrap_capture_time 用原始文件 mtime（拷贝会改 mtime，故在此先取）。
    bootstrap_capture = dt.datetime.fromtimestamp(
        os.path.getmtime(args.bootstrap), dt.timezone.utc).isoformat()
    shutil.copyfile(CRITERIA, os.path.join(outdir, "criteria.toml"))
    shutil.copyfile(args.bootstrap, os.path.join(outdir, "bootstrap.targets.json"))
    cmd = base + ["--stream-dir", outdir]
    # 外层硬超时 = 判据墙钟上限 + 30s 收尾余量。即使探针内部守门失效，
    # 外层也会杀掉进程；已 fsync 的 per_key.jsonl 不会丢（v1 全缓冲的教训）。
    outer_timeout = wall_cap + 30.0
    started = dt.datetime.now(dt.timezone.utc)
    timed_out = False
    try:
        live = subprocess.run(cmd, capture_output=True, text=True, cwd=HERE, timeout=outer_timeout)
        rc, stdout, stderr = live.returncode, live.stdout, live.stderr
    except subprocess.TimeoutExpired as exc:
        timed_out = True
        rc, stdout, stderr = -99, (exc.stdout or b"").decode(errors="replace") if isinstance(exc.stdout, bytes) else (exc.stdout or ""), (exc.stderr or b"").decode(errors="replace") if isinstance(exc.stderr, bytes) else (exc.stderr or "")
    finished = dt.datetime.now(dt.timezone.utc)

    with open(os.path.join(outdir, "probe.stdout.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write(stdout)
    with open(os.path.join(outdir, "probe.stderr.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write(stderr)

    # v2 修复：证据在 per_key.jsonl / summary.json（探针流式写入），
    # 不再依赖 stdout 全缓冲；强杀也能保住已完成样本。
    per_key_path = os.path.join(outdir, "per_key.jsonl")
    raw_path = os.path.join(outdir, "raw_packets.jsonl")
    summary_path = os.path.join(outdir, "summary.json")
    per_key_lines = 0
    if os.path.exists(per_key_path):
        with open(per_key_path, encoding="utf-8") as f:
            per_key_lines = sum(1 for line in f if line.strip())
    raw_lines = 0
    if os.path.exists(raw_path):
        with open(raw_path, encoding="utf-8") as f:
            raw_lines = sum(1 for line in f if line.strip())
    summary = None
    if os.path.exists(summary_path):
        try:
            summary = json.load(open(summary_path, encoding="utf-8"))
        except Exception:
            summary = None
    evidence_ok = per_key_lines > 0 and raw_lines > 0 and summary is not None
    step("live_streamed_evidence", evidence_ok,
         {"exit": rc, "timed_out": timed_out,
          "per_key_lines": per_key_lines, "raw_packet_lines": raw_lines,
          "summary_present": summary is not None})

    # 5. manifest: sha of every artifact, NO pass verdict
    manifest = {"schema": "coldrevive.r02.evidence-manifest/v2",
                "created_at": dt.datetime.now(dt.timezone.utc).isoformat(),
                "started_at": started.isoformat(), "finished_at": finished.isoformat(),
                "criteria_sha256": actual,
                "criteria_version": criteria_version,
                "wall_clock_cap_s": wall_cap, "key_count": key_count,
                "max_protocol_ratio": max_protocol_ratio,
                "min_success_samples": min_success_samples,
                "assigned_peers": assigned_peers,
                "min_operational_ack_hit_keys": min_operational_ack_hit_keys,
                "min_distinct_publish_targets": min_distinct_publish_targets,
                "min_distinct_verified_pool_nodes": min_distinct_verified_pool_nodes,
                "corpus_mode": corpus_mode,
                "warning_threshold_ratio": warning_threshold_ratio,
                "min_effective_samples": min_effective_samples,
                "escalation_on_warning": escalation_on_warning,
                "escalation_verdict": escalation_verdict,
                "bootstrap_sha256": sha256(args.bootstrap),
                "bootstrap_capture_time": bootstrap_capture,
                "binary_sha256": sha256(MINI),
                "git_commit": git_commit(),
                "outer_timeout_s": outer_timeout, "outer_timed_out": timed_out,
                "probe_exit": rc, "per_key_lines": per_key_lines,
                "raw_packet_lines": raw_lines,
                "evidence_streams": ["per_key.jsonl", "control.jsonl", "raw_packets.jsonl", "summary.json",
                                     "criteria.toml", "bootstrap.targets.json"],
                "probe_verdict": summary.get("verdict") if summary else None,
                "files": {}}
    for fn in sorted(os.listdir(outdir)):
        fp = os.path.join(outdir, fn)
        if os.path.isfile(fp):
            manifest["files"][fn] = sha256(fp)
    with open(os.path.join(outdir, "MANIFEST.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump(manifest, f, ensure_ascii=False, indent=2)
    result["criteria_version"] = criteria_version
    result["evidence_dir"] = outdir
    result["probe_verdict"] = manifest["probe_verdict"]
    result["per_key_lines"] = per_key_lines
    result["raw_packet_lines"] = raw_lines
    result["verdict"] = "EXECUTED_NEEDS_HUMAN_VERDICT" if evidence_ok else "BLOCKED_NO_STREAMED_EVIDENCE"
    return dump(result)


def git_commit():
    try:
        return subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    except Exception:
        return "unknown"


def dump(r):
    print(json.dumps(r, ensure_ascii=False, indent=2))
    return 0 if r["verdict"] in ("DRY_RUN_GATE_PASSED", "EXECUTED_NEEDS_HUMAN_VERDICT") else 2


if __name__ == "__main__":
    sys.exit(main())
