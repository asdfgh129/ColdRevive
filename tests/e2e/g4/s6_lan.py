#!/usr/bin/env python3
"""S-6 双机补采样：用 221/222 的真实 BT 对端强制 max_peers / max_upload_bytes_per_sec。

定位：**只产出观测值**，不判 pass。判据见 `tests/fixtures/security-acceptance.toml`
（v2，sha256 a1ad7c18…80065），本脚本不动判据、不动门禁字段。

运行位置：221（节点 A）。222（节点 B）只跑 transmission-cli 作为真实下载器。
之所以必须双机：回环手工握手没有让 librqbit 把连接计入 `EngineProgress.peers`，
8 KiB 样本也没有稳定上传速率；两层阈值在那里只能记 not_forced。

用法（在 221 上）：
    python3 s6_lan.py --out /root/cr-g4-run/out
    python3 s6_lan.py --layer max_peers --round 1 --out /root/cr-g4-run/out

每个 round 使用全新 workdir + 端口，A 的两个样本互不相同的大小/infohash；
先唤醒样本 0，再让 222 真实下载它，读到阈值层的 current >= 1 后立刻唤醒样本 1，
记录拒绝理由。所有原始读数、日志、命令都进报告，工具不写 pass。
"""

from __future__ import annotations

import argparse
import hashlib
import hmac
import json
import os
import shlex
import shutil
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path

SELF_IP = "192.168.1.221"
PEER_IP = "192.168.1.222"
SSH_KEY = "/root/.ssh/id_g4"
SECRET = b"coldrevive-t0-local-secret-v1"
PROTO_V = 1
CLIENT_VERSION = "0.0.0-g4-s6-lan"
CRITERIA_VERSION = "g4-security-acceptance-v2"
LAYERS = ("max_peers", "max_upload_bytes_per_sec")


# ---------------------------------------------------------------------------
# 基础工具
# ---------------------------------------------------------------------------

def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def http_json(port: int, method: str, path: str, payload=None, timeout=5.0):
    url = f"http://{SELF_IP}:{port}{path}"
    data = None if payload is None else json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(url, data=data, method=method,
                                 headers={"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.status, json.loads(r.read().decode("utf-8"))
    except urllib.error.HTTPError as e:
        body = e.read().decode("utf-8", "replace")
        try:
            return e.code, json.loads(body)
        except json.JSONDecodeError:
            return e.code, {"raw": body}


def challenge(file_hash: str, ts: int, nonce: str) -> str:
    msg = f"{file_hash}|{ts // 86400}|{nonce}".encode()
    return hmac.new(SECRET, msg, hashlib.sha256).hexdigest()


def wake_frame(file_hash: str, infohash: str) -> dict:
    ts = int(time.time())
    nonce = os.urandom(8).hex()
    return {
        "v": PROTO_V, "type": "WAKEUP_REQ", "trace_id": str(uuid.uuid4()),
        "file_hash": file_hash, "infohash": infohash, "nonce": nonce, "ts": ts,
        "challenge": challenge(file_hash, ts, nonce),
        "client_version": CLIENT_VERSION,
        "capabilities": {"bt": True, "utp": True, "ed2k": False},
    }


def udp_roundtrip(port: int, frame: dict, timeout=2.0):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind((SELF_IP, 0))
    s.settimeout(timeout)
    try:
        s.sendto(json.dumps(frame).encode(), (SELF_IP, port))
        data, _ = s.recvfrom(65535)
        return json.loads(data.decode("utf-8"))
    except socket.timeout:
        return None
    finally:
        s.close()


def ssh_run(cmd: str, timeout=20):
    return subprocess.run(
        ["ssh", "-i", SSH_KEY, "-o", "BatchMode=yes", "-o", "ConnectTimeout=6",
         f"root@{PEER_IP}", cmd],
        capture_output=True, text=True, timeout=timeout)


def write_sample(path: Path, size: int, salt: int):
    chunk = bytes(((j * 31 + salt * 17) % 256) for j in range(65536))
    with path.open("wb") as f:
        left = size
        while left > 0:
            n = min(left, len(chunk))
            f.write(chunk[:n])
            left -= n


# ---------------------------------------------------------------------------
# 单轮实验
# ---------------------------------------------------------------------------

def run_round(args, layer: str, round_no: int) -> dict:
    tag = f"{layer}-r{round_no}"
    root = args.work / tag
    if root.exists():
        shutil.rmtree(root)
    for d in (root / "A" / "meta", root / "A" / "dl", root / "peer" / "cfg",
              root / "peer" / "dl"):
        d.mkdir(parents=True, exist_ok=True)

    sample0 = root / "sample-0.bin"
    sample1 = root / "sample-1.bin"
    write_sample(sample0, args.sample_mib * (1 << 20), 1)
    write_sample(sample1, 64 * 1024, 9)

    idx = LAYERS.index(layer) * 10 + round_no
    http_port = 18800 + idx * 4
    udp_port = http_port + 1
    bt_port = http_port + 2
    peer_port = 42000 + idx
    cfg = {
        "bind": "0.0.0.0",
        "nodes": {"A": {"host": SELF_IP, "http_port": http_port,
                        "wake_udp_port": udp_port, "bt_port": bt_port}},
        "sample_path": str(sample0),
        "samples": [str(sample1)],
        "keywords": ["g4", "s6", layer],
        "namespace": "ColdRevive_V1:",
        "workdir": str(root / "A"),
        "golden_req": str(root / "A" / "meta" / "golden_req.json"),
        "golden_ack": str(root / "A" / "meta" / "golden_ack.json"),
        # 非回环绑定必须配 rpc_secret 才能启动（FR-20 启动门禁）；/health 与 /cli
        # 不需要带 token，这里只满足启动条件，不开放 mutating JSON-RPC。
        "api": {"rpc_secret": "g4-s6-lan-local-secret"},
        "nat": {"auto_map": False},
        "dht": {"enabled": False},
        "limits": {layer: 1},
        "engine": {"listen": f"0.0.0.0:{bt_port}"},
    }
    (root / "A" / "meta" / "golden_req.json").write_text("{}", encoding="utf-8")
    (root / "A" / "meta" / "golden_ack.json").write_text("{}", encoding="utf-8")
    cfg_path = root / "config.json"
    cfg_path.write_text(json.dumps(cfg, indent=2), encoding="utf-8")

    obs = {
        "meta": {
            "layer": layer, "round": round_no, "tag": tag,
            "criteria_version": CRITERIA_VERSION,
            "binary": str(args.bin), "binary_sha256": sha256_file(args.bin),
            "started_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "hosts": {"holder": SELF_IP, "downloader": PEER_IP},
            "ports": {"http": http_port, "wake_udp": udp_port, "bt": bt_port,
                      "transmission": peer_port},
            "limits": cfg["limits"],
            "sample_bytes": [sample0.stat().st_size, sample1.stat().st_size],
        },
        "checks": {}, "raw": {"samples": []},
    }

    log_path = root / "A.log"
    log_fh = log_path.open("wb")
    cmd = [str(args.bin), "--config", str(cfg_path), "--node-id", "A",
           "--workdir", str(root / "A"), "--sample", str(sample0)]
    obs["meta"]["command_holder"] = " ".join(shlex.quote(c) for c in cmd)
    proc = subprocess.Popen(cmd, cwd=str(root), stdout=log_fh, stderr=subprocess.STDOUT)
    peer_proc = None
    peer_log_fh = None
    started = time.monotonic()
    try:
        while time.monotonic() - started < 30:
            try:
                st, health = http_json(http_port, "GET", "/health", timeout=2.0)
                if st == 200:
                    break
            except Exception:
                pass
            if proc.poll() is not None:
                break
            time.sleep(0.3)
        else:
            health = {}
        obs["checks"]["daemon_started"] = proc.poll() is None and bool(health)
        if not obs["checks"]["daemon_started"]:
            return obs

        st, body = http_json(http_port, "POST", "/cli",
                             {"node": "A", "command": "inspect", "args": ["entries"]})
        entries = body.get("entries", [])
        by_name = {e.get("name"): e for e in entries}
        first = by_name.get("sample-0.bin")
        second = by_name.get("sample-1.bin")
        obs["raw"]["entries"] = [{"name": e.get("name"), "file_hash": e.get("file_hash"),
                                  "infohash": e.get("infohash"), "size": e.get("size")}
                                 for e in entries]
        obs["checks"]["two_distinct_entries"] = bool(
            first and second and first["infohash"] != second["infohash"] and first["infohash"])
        if not obs["checks"]["two_distinct_entries"]:
            return obs

        # ① 先唤醒样本 0，让引擎真正开始做种
        w1 = udp_roundtrip(udp_port, wake_frame(first["file_hash"], first["infohash"]))
        obs["raw"]["first_wake"] = w1
        obs["checks"]["first_wake_ok"] = bool(w1 and w1.get("status") == "OK")

        # ② 222 用真实 BitTorrent 客户端连 221 下载样本 0。
        # 不能只给 magnet + x.pe：transmission 3.00 在元数据阶段不认 x.pe，日志里
        # 一直是 "0 of 0 peers"。改成取守护进程自己生成的 .torrent（内含 announce
        # = http://192.168.1.221:<http_port>/announce），由内置 tracker 返回真实地址。
        with urllib.request.urlopen(
                f"http://{SELF_IP}:{http_port}/torrent/{first['infohash']}",
                timeout=5.0) as r:
            torrent_bytes = r.read()
        torrent_local = root / "peer" / "s6.torrent"
        torrent_local.write_bytes(torrent_bytes)
        torrent_remote = root / "peer" / "s6.torrent"
        ssh_run(f"mkdir -p {shlex.quote(str(root / 'peer' / 'cfg'))} "
                f"{shlex.quote(str(root / 'peer' / 'dl'))}")
        scp = subprocess.run(
            ["scp", "-i", SSH_KEY, "-o", "BatchMode=yes", str(torrent_local),
             f"root@{PEER_IP}:{torrent_remote}"],
            capture_output=True, text=True, timeout=30)
        obs["raw"]["torrent"] = {
            "local": str(torrent_local), "remote": str(torrent_remote),
            "bytes": len(torrent_bytes), "scp_returncode": scp.returncode,
            "scp_stderr": scp.stderr.strip(),
        }
        obs["checks"]["torrent_delivered_to_downloader"] = (
            scp.returncode == 0 and len(torrent_bytes) > 0)
        settings = ('{"dht-enabled": false, "lpd-enabled": false, '
                    '"pex-enabled": false, "utp-enabled": false}')
        peer_cmd = (
            f"mkdir -p {shlex.quote(str(root / 'peer' / 'cfg'))} "
            f"{shlex.quote(str(root / 'peer' / 'dl'))} && "
            f"printf '%s' {shlex.quote(settings)} > "
            f"{shlex.quote(str(root / 'peer' / 'cfg' / 'settings.json'))} && "
            f"timeout {args.timeout + 20}s transmission-cli "
            f"-g {shlex.quote(str(root / 'peer' / 'cfg'))} "
            f"-w {shlex.quote(str(root / 'peer' / 'dl'))} "
            f"-p {peer_port} -M -d 128 {shlex.quote(str(torrent_remote))}"
        )
        obs["meta"]["command_downloader"] = f"ssh root@{PEER_IP} {peer_cmd}"
        peer_log_path = root / "peer" / "transmission.log"
        peer_log_fh = peer_log_path.open("wb")
        peer_proc = subprocess.Popen(
            ["ssh", "-i", SSH_KEY, "-o", "BatchMode=yes", "-o", "ConnectTimeout=6",
             f"root@{PEER_IP}", peer_cmd],
            stdout=peer_log_fh, stderr=subprocess.STDOUT)
        time.sleep(1.0)
        obs["checks"]["downloader_launched"] = peer_proc.poll() is None

        # ③ 轮询真实读数；一旦达到阈值立刻唤醒样本 1（滞后指标会回落，不能慢慢来）
        trigger = None
        deadline = time.monotonic() + args.timeout
        while time.monotonic() < deadline:
            try:
                # 必须每轮重新读 /health：sysres 是 1 Hz 采样，缓存启动时的读数
                # 会永远看到 0（这一版脚本自己踩过，导致漏判真实已达阈值的时刻）。
                h = http_json(http_port, "GET", "/health")[1]
            except Exception:
                time.sleep(0.5)
                continue
            limits = h.get("limits", {})
            row = {
                "at": time.strftime("%H:%M:%S", time.gmtime()),
                "sample_at_secs": limits.get("sample_at_secs"),
                "peers": (limits.get("max_peers") or {}).get("current"),
                "up_bps": (limits.get("max_upload_bytes_per_sec") or {}).get("current"),
                "uploaded_bytes": h.get("served_bytes"),
            }
            obs["raw"]["samples"].append(row)
            current = row["peers"] if layer == "max_peers" else row["up_bps"]
            if isinstance(current, (int, float)) and current >= 1:
                trigger = row
                break
            time.sleep(0.5)
        obs["raw"]["trigger"] = trigger
        obs["raw"]["max_seen_peers"] = max(
            (r["peers"] or 0) for r in obs["raw"]["samples"])
        obs["raw"]["max_seen_up_bps"] = max(
            (r["up_bps"] or 0) for r in obs["raw"]["samples"])
        obs["checks"]["real_metric_reached_threshold"] = trigger is not None

        w2 = udp_roundtrip(udp_port, wake_frame(second["file_hash"], second["infohash"]))
        obs["raw"]["second_wake"] = w2
        obs["checks"]["second_wake_rejected"] = bool(
            w2 and w2.get("status") == "REJECT_RESOURCE_LIMIT")
        obs["checks"]["limit_name_correct"] = bool(
            w2 and w2.get("limit_name") == layer)
        obs["checks"]["rejection_has_reason_fields"] = all(
            k in w2 for k in ("limit_name", "limit", "current", "limit_unit")) if w2 else False

        h = http_json(http_port, "GET", "/health")[1]
        obs["raw"]["health_limits_after"] = h.get("limits")
        obs["raw"]["log_tail"] = log_path.read_text(
            encoding="utf-8", errors="replace").splitlines()[-40:]
        if peer_log_path.exists():
            obs["raw"]["peer_log_tail"] = peer_log_path.read_text(
                encoding="utf-8", errors="replace").splitlines()[-40:]
        return obs
    finally:
        if peer_proc is not None and peer_proc.poll() is None:
            peer_proc.terminate()
            try:
                peer_proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                peer_proc.kill()
                peer_proc.wait(timeout=8)
        if peer_log_fh is not None:
            peer_log_fh.close()
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=8)
        log_fh.close()
        obs["meta"]["finished_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", type=Path, default=Path("/root/cr-g4-src/target/debug/coldrevived"))
    ap.add_argument("--work", type=Path, default=Path("/root/cr-g4-run/work"))
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--layer", choices=LAYERS + ("all",), default="all")
    ap.add_argument("--round", type=int, default=0, help="0 = 1..3")
    ap.add_argument("--sample-mib", type=int, default=32)
    ap.add_argument("--timeout", type=int, default=75)
    args = ap.parse_args()
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=True)
    layers = LAYERS if args.layer == "all" else (args.layer,)
    rounds = range(1, 4) if args.round == 0 else (args.round,)

    reports = []
    for layer in layers:
        for round_no in rounds:
            obs = run_round(args, layer, round_no)
            path = args.out / f"s6-{layer}-r{round_no}.json"
            path.write_text(json.dumps(obs, indent=2, ensure_ascii=False) + "\n",
                            encoding="utf-8")
            bad = [k for k, v in obs["checks"].items() if v is not True]
            print(f"[{layer} r{round_no}] report={path} "
                  f"checks={sum(1 for v in obs['checks'].values() if v is True)}"
                  f"/{len(obs['checks'])} not_true={bad}")
            reports.append(path)

    summary = {
        "criteria_version": CRITERIA_VERSION,
        "criteria_sha256_note": "见 tests/fixtures/security-acceptance.toml，本脚本不改判据",
        "binary_sha256": sha256_file(args.bin),
        "reports": [str(p) for p in reports],
        "observed_true_by_check": {},
        "verdict": "observations_only",
    }
    for p in reports:
        d = json.loads(p.read_text(encoding="utf-8"))
        for k, v in d["checks"].items():
            summary["observed_true_by_check"].setdefault(k, []).append(v is True)
    (args.out / "summary.json").write_text(
        json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
