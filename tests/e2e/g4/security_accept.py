#!/usr/bin/env python3
"""G4 安全验收 harness（S-1～S-8）。

定位：**只产出观测值**，不判 pass。判据见 `tests/fixtures/security-acceptance.toml`
（sha256 已登记在 `tests/spikes/spikes.json` 的 `g4_security_acceptance`）。
结论由实验执行人据证据手工回填，脚本里没有任何 `ok=True` 的默认值。

用法：
    python tests/e2e/g4/security_accept.py --case s1 --round 1 --out reports/
    python tests/e2e/g4/security_accept.py --case all --round 1 --out reports/

环境纪律：
- 全部端口绑 127.0.0.1；DHT 用例显式 `bootstrap: []`，保证零公网包（gate.sent=0）；
- 每个 case 结束都停进程、留日志；报告里带二进制 sha256 与完整命令；
- 失败就是失败：断言不成立时记 `checks[x]=False` 并继续采其余观测。

依赖：Python 标准库 + 本仓库 `target/debug/coldrevived`。
"""

from __future__ import annotations

import argparse
import ctypes
import hashlib
import hmac
import json
import os
import random
import re
import shutil
import socket
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SECRET = b"coldrevive-t0-local-secret-v1"
PROTO_V = 1
CLIENT_VERSION = "0.0.0-g4-e2e"


# ---------------------------------------------------------------------------
# 基础工具
# ---------------------------------------------------------------------------

def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with p.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def free_port() -> int:
    """同时能绑 TCP 与 UDP 的端口（Windows 上两者可用范围不同）。"""
    for _ in range(80):
        tcp = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        try:
            tcp.bind(("127.0.0.1", 0))
            port = tcp.getsockname()[1]
            udp.bind(("127.0.0.1", port))
            return port
        except OSError:
            continue
        finally:
            tcp.close()
            udp.close()
    raise RuntimeError("no free TCP+UDP port pair")


def http_json(port: int, method: str, path: str, payload=None, timeout=5.0):
    url = f"http://127.0.0.1:{port}{path}"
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


def wake_frame(file_hash: str, infohash: str, *, nonce=None, ts=None,
               bad_challenge=False, type_="WAKEUP_REQ") -> dict:
    ts = int(time.time()) if ts is None else ts
    nonce = os.urandom(8).hex() if nonce is None else nonce
    return {
        "v": PROTO_V, "type": type_, "trace_id": str(uuid.uuid4()),
        "file_hash": file_hash, "infohash": infohash, "nonce": nonce, "ts": ts,
        "challenge": "deadbeef" if bad_challenge else challenge(file_hash, ts, nonce),
        "client_version": CLIENT_VERSION,
        "capabilities": {"bt": True, "utp": True, "ed2k": False},
    }


def udp_roundtrip(port: int, frame: dict, timeout=1.2, src_ip="127.0.0.1"):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind((src_ip, 0))
    s.settimeout(timeout)
    started = time.monotonic()
    try:
        s.sendto(json.dumps(frame).encode(), ("127.0.0.1", port))
        data, _ = s.recvfrom(65535)
        return json.loads(data.decode("utf-8")), int((time.monotonic() - started) * 1000)
    except socket.timeout:
        return None, int((time.monotonic() - started) * 1000)
    finally:
        s.close()


def udp_send(port: int, frame: dict, src_ip="127.0.0.1"):
    """只发不收：用于制造日志量/负载，不等回复。"""
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        s.bind((src_ip, 0))
        s.sendto(json.dumps(frame).encode(), ("127.0.0.1", port))
    finally:
        s.close()


# --- RSS 采样：优先 /proc，其次 Windows API，最后 psutil -------------

def rss_bytes(pid: int):
    proc = Path(f"/proc/{pid}/status")
    if proc.exists():
        for line in proc.read_text().splitlines():
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) * 1024
        return None
    if sys.platform == "win32":
        class PROCESS_MEMORY_COUNTERS(ctypes.Structure):
            _fields_ = [("cb", ctypes.c_ulong), ("PageFaultCount", ctypes.c_ulong),
                        ("PeakWorkingSetSize", ctypes.c_size_t),
                        ("WorkingSetSize", ctypes.c_size_t),
                        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                        ("QuotaPagedPoolUsage", ctypes.c_size_t),
                        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                        ("PagefileUsage", ctypes.c_size_t),
                        ("PeakPagefileUsage", ctypes.c_size_t)]
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        psapi = ctypes.WinDLL("psapi", use_last_error=True)
        PROCESS_QUERY_INFORMATION = 0x0400
        PROCESS_VM_READ = 0x0010
        handle = k32.OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pid)
        if not handle:
            return None
        try:
            counters = PROCESS_MEMORY_COUNTERS()
            counters.cb = ctypes.sizeof(counters)
            if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
                return None
            return int(counters.WorkingSetSize)
        finally:
            k32.CloseHandle(handle)
    try:
        import psutil  # type: ignore
        return psutil.Process(pid).memory_info().rss
    except Exception:
        return None


# ---------------------------------------------------------------------------
# 环境编排
# ---------------------------------------------------------------------------

class Env:
    """A（holder）+ B（requester）两个守护进程，回环。"""

    def __init__(self, root: Path, *, name: str, limits=None, api=None,
                 dht=None, samples=2, extra_cfg=None):
        self.root = (Path(root) / name).resolve()
        self.workdir_a = self.root / "A"
        self.workdir_b = self.root / "B"
        for d in (self.workdir_a, self.workdir_b, self.root / "meta"):
            d.mkdir(parents=True, exist_ok=True)
        self.log_a = self.root / "A.log"
        self.log_b = self.root / "B.log"
        self.procs = {}
        self.handles = []
        self.samples = []
        for i in range(samples):
            p = self.root / f"sample-{i}.bin"
            # 确定性内容，但两个样本必须不同（否则 info_hash 相同，越限用例不成立）
            p.write_bytes(bytes((i * 37 + j * 11 + 5) % 256 for j in range(8192)))
            self.samples.append(p)
        self.http_a, self.udp_a, self.bt_a = free_port(), free_port(), free_port()
        self.http_b, self.udp_b, self.bt_b = free_port(), free_port(), free_port()
        self.cfg = {
            "bind": "127.0.0.1",
            "nodes": {
                "A": {"role": "holder", "http_port": self.http_a,
                      "wake_udp_port": self.udp_a, "bt_port": self.bt_a},
                "B": {"role": "requester", "http_port": self.http_b,
                      "wake_udp_port": self.udp_b, "bt_port": self.bt_b},
            },
            "sample_path": str(self.samples[0]),
            "samples": [str(p) for p in self.samples[1:]],
            "keywords": ["g4", "security"],
            "namespace": "ColdRevive_V1:",
            "workdir": str(self.root),
            "golden_req": str(self.root / "meta" / "golden_req.json"),
            "golden_ack": str(self.root / "meta" / "golden_ack.json"),
            "api": api or {},
            "nat": {"auto_map": False},
            "dht": dht or {"enabled": False},
            "limits": limits or {},
        }
        if extra_cfg:
            self.cfg.update(extra_cfg)
        (self.root / "meta" / "golden_req.json").write_text("{}", encoding="utf-8")
        (self.root / "meta" / "golden_ack.json").write_text("{}", encoding="utf-8")
        self.cfg_path = self.root / "config.json"
        self.cfg_path.write_text(json.dumps(self.cfg, indent=2), encoding="utf-8")

    def start(self, binary: Path, timeout=25.0):
        for node, wd, log in (("A", self.workdir_a, self.log_a),
                              ("B", self.workdir_b, self.log_b)):
            fh = log.open("wb")
            self.handles.append(fh)
            proc = subprocess.Popen(
                [str(binary), "--config", str(self.cfg_path), "--node-id", node,
                 "--workdir", str(wd), "--sample", str(self.samples[0])],
                cwd=str(self.root), stdout=fh, stderr=subprocess.STDOUT)
            self.procs[node] = proc
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if all(self.procs[n].poll() is None for n in self.procs):
                try:
                    self.health("A")
                    self.health("B")
                    return True
                except Exception:
                    pass
            else:
                return False
            time.sleep(0.2)
        return False

    def health(self, node="A"):
        port = self.http_a if node == "A" else self.http_b
        status, body = http_json(port, "GET", "/health", timeout=3.0)
        if status != 200:
            raise RuntimeError(f"/health {node} -> {status}")
        return body

    def cli(self, node, command, args=None):
        port = self.http_a if node == "A" else self.http_b
        status, body = http_json(port, "POST", "/cli",
                                 {"node": node, "command": command,
                                  "args": args or []}, timeout=10.0)
        return status, body

    def inject(self, node, kind, **fields):
        port = self.http_a if node == "A" else self.http_b
        payload = {"kind": kind, **fields}
        status, body = http_json(port, "POST", "/inject", payload, timeout=5.0)
        return status, body

    def entries(self, node="A"):
        _, body = self.cli(node, "inspect", ["entries"])
        return body.get("entries", [])

    def stop(self):
        for node, proc in self.procs.items():
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=8)
        self.procs.clear()
        for fh in self.handles:
            try:
                fh.close()
            except Exception:
                pass
        self.handles.clear()

    def logs(self):
        out = {}
        for node, p in (("A", self.log_a), ("B", self.log_b)):
            out[node] = p.read_text(encoding="utf-8", errors="replace") if p.exists() else ""
        return out


# ---------------------------------------------------------------------------
# 判据实现：每个 case 只返回观测值
# ---------------------------------------------------------------------------

def holder_transitions(env: Env, file_hash: str, node="A") -> int:
    """持有者状态机的真实跃迁条数（S-1 用：被拒帧不得推进状态机）。"""
    _, body = env.cli(node, "inspect", ["state", file_hash])
    return len(body.get("state", {}).get("transitions", []))


def case_s1(env: Env):
    """S-1 伪造种子 / 哈希不符。"""
    obs = {"checks": {}, "raw": {}}
    entries = env.entries("A")
    if not entries:
        obs["checks"]["entry_available"] = False
        return obs
    fh, ih = entries[0]["file_hash"], entries[0]["infohash"]
    obs["raw"]["target"] = {"file_hash": fh, "infohash": ih}

    # ① 请求方侧：对端用错误 infohash 应答 → HASH_MISMATCH + 拉黑 + 扣分
    status, body = env.cli("B", "scenario", ["hash-mismatch", fh])
    obs["raw"]["scenario"] = body
    rej = body.get("reject", {})
    obs["checks"]["code_is_hash_mismatch"] = rej.get("code") == "HASH_MISMATCH"
    obs["checks"]["peer_blacklisted_locally"] = rej.get("blacklisted") is True
    # ② 后续合法唤醒必须被拒（本地不发包）
    obs["checks"]["followup_wake_blocked"] = body.get("followup", {}).get("blocked") is True
    obs["checks"]["followup_code"] = body.get("followup", {}).get("status") == "REJECT_BLACKLISTED"

    # ③ 服务端侧：让 A 拉黑 B 的来源 IP，再直接发合法帧。
    # 这一层必须同时满足「被拒」与「状态机不动」——拉黑若只回错误码但照样激活做种，
    # 等于攻击者仍能消耗资源。
    ip = "127.0.0.1"
    t_before = holder_transitions(env, fh)
    env.inject("A", "blacklist-add", ip=ip)
    reply, ms = udp_roundtrip(env.udp_a, wake_frame(fh, ih))
    t_after = holder_transitions(env, fh)
    obs["raw"]["server_side"] = {"reply": reply, "elapsed_ms": ms,
                                 "transitions_before": t_before, "transitions_after": t_after}
    obs["checks"]["server_rejects_blacklisted"] = bool(
        reply and reply.get("status") == "REJECT_BLACKLISTED")
    obs["checks"]["blacklisted_frame_no_transition"] = t_after == t_before
    # 拒绝帧字段集必须恰为 4 个（不加 limit 等附加字段）
    obs["checks"]["reject_frame_fields_exactly_4"] = bool(
        reply and sorted(reply.keys()) == ["status", "trace_id", "type", "v"])
    h = env.health("A")
    obs["raw"]["health_security"] = h.get("security")
    obs["checks"]["server_blacklist_counter"] = (
        h.get("security", {}).get("blacklist_rejects", 0) >= 1)
    env.inject("A", "blacklist-clear")
    # 清空后同一帧必须能正常走到业务层（证明拒绝确实来自黑名单而不是别的分支）
    reply2, _ = udp_roundtrip(env.udp_a, wake_frame(fh, ih))
    obs["raw"]["after_clear"] = reply2
    obs["checks"]["clear_restores_service"] = bool(
        reply2 and reply2.get("status") == "OK")
    env.cli("B", "security", ["clear"])
    return obs


def case_s2(env: Env):
    """S-2 信誉扣分可读且持久。"""
    obs = {"checks": {}, "raw": {}}
    entries = env.entries("A")
    if not entries:
        obs["checks"]["entry_available"] = False
        return obs
    fh = entries[0]["file_hash"]
    before = env.health("B").get("reputation", {})
    obs["raw"]["before"] = before
    env.cli("B", "scenario", ["hash-mismatch", fh])
    after = env.health("B").get("reputation", {})
    obs["raw"]["after"] = after

    obs["checks"]["status_is_minimal_model"] = after.get("status") == "minimal_model_v1"
    obs["checks"]["model_enabled"] = after.get("enabled") is True
    obs["checks"]["enforcement_off"] = after.get("enforcement") is False
    scored = after.get("scored") or []
    obs["checks"]["peer_present"] = len(scored) >= 1
    low = after.get("lowest_score")
    obs["checks"]["score_dropped_below_100"] = isinstance(low, (int, float)) and low < 100
    # hash_mismatch 权重 40 → 期望 60。但分数按**读分时刻**衰减，事件写入与分析之间
    # 哪怕过了 1 秒，分数就会是 60.00004…，所以判据用容差而不是浮点相等。
    obs["raw"]["score_expected"] = 60
    obs["checks"]["score_matches_model"] = (
        isinstance(low, (int, float)) and abs(low - 60) <= 0.5)
    # 持久化：B 的工作目录里必须有记账文件，且含 hash_mismatch
    rep_file = env.workdir_b / "reputation-B.tsv"
    obs["raw"]["reputation_file"] = str(rep_file)
    text = rep_file.read_text(encoding="utf-8") if rep_file.exists() else ""
    obs["checks"]["persisted_to_disk"] = "hash_mismatch" in text
    obs["checks"]["load_errors_zero"] = after.get("load_errors") == 0
    return obs


def case_s3(root: Path, binary: Path):
    """S-3 公共宣告闸门：disabled / killed / 恢复被拒 / 审计守恒。"""
    obs = {"checks": {}, "raw": {}}

    # (a) 配置未授权：announce-on 必须被拒，reason=disabled
    env = Env(root, name="s3a", dht={"enabled": True, "announce_public": False,
                                     "bootstrap": [], "refresh_secs": 2})
    try:
        if not env.start(binary):
            obs["checks"]["daemon_started"] = False
            return obs
        h = env.health("A")
        obs["raw"]["dht"] = h.get("dht")
        obs["checks"]["public_disabled_by_config"] = (
            h["dht"]["public_announce"]["enabled"] is False)
        _, on = env.cli("A", "dht", ["announce-on"])
        obs["raw"]["announce_on_when_unauthorized"] = on
        obs["checks"]["revive_denied_when_unauthorized"] = (
            on.get("enabled_by_config") is False and "拒绝恢复" in (on.get("note") or ""))
        obs["checks"]["no_public_packet_sent_a"] = h["dht"]["public_announce"]["sent"] == 0
        obs["checks"]["no_bootstrap_requests_a"] = h["dht"]["requests"] == 0
    finally:
        env.stop()

    # (b) 配置授权：kill 立即生效，revive 可恢复，审计含动作且 announce 条目守恒
    env = Env(root, name="s3b", dht={"enabled": True, "announce_public": True,
                                     "bootstrap": [], "refresh_secs": 2,
                                     "public_max_per_min": 4, "public_daily_cap": 200})
    try:
        if not env.start(binary):
            obs["checks"]["daemon_started_b"] = False
            return obs
        _, off = env.cli("A", "dht", ["announce-off"])
        obs["raw"]["announce_off"] = off
        obs["checks"]["kill_takes_effect"] = off.get("killed") is True
        h = env.health("A")
        obs["checks"]["health_sees_kill"] = h["dht"]["public_announce"]["killed"] is True
        _, on = env.cli("A", "dht", ["announce-on"])
        obs["raw"]["announce_on"] = on
        obs["checks"]["revive_allowed_when_authorized"] = on.get("killed") is False
        audit = on.get("audit") or []
        actions = [e for e in audit if e.get("action")]
        announces = [e for e in audit if not e.get("action")]
        sent = on.get("sent_total", 0)
        refused = on.get("refused_total", 0)
        obs["raw"]["audit_counts"] = {"total": len(audit), "actions": len(actions),
                                      "announces": len(announces), "sent": sent,
                                      "refused": refused}
        obs["checks"]["audit_bounded_by_cap"] = len(audit) <= 16
        obs["checks"]["audit_actions_present"] = len(actions) >= 2
        # 口径：S-3 第 5 条的「审计条数」按 announce 决策计（动作条目单列，不混入）
        obs["checks"]["audit_conserves_announce_decisions"] = (
            len(announces) == min(16, sent + refused))
        obs["checks"]["no_public_packet_sent_b"] = sent == 0
    finally:
        env.stop()
    return obs


def case_s4(env: Env):
    """S-4 重放：同 nonce 二发、换 file_hash、时间窗外。"""
    obs = {"checks": {}, "raw": {}}
    entries = env.entries("A")
    if len(entries) < 2:
        obs["checks"]["two_entries"] = False
        return obs
    fh1, ih1 = entries[0]["file_hash"], entries[0]["infohash"]
    fh2 = entries[1]["file_hash"]

    frame = wake_frame(fh1, ih1)
    r1, _ = udp_roundtrip(env.udp_a, frame)
    obs["checks"]["first_ok"] = bool(r1 and r1.get("status") == "OK")
    r2, _ = udp_roundtrip(env.udp_a, frame)
    obs["raw"]["replay"] = r2
    obs["checks"]["replay_rejected"] = bool(
        r2 and r2.get("status") == "REJECT_BAD_CHALLENGE")

    # 同一 nonce、换 file_hash、**重算** challenge：必须仍被 nonce 去重挡住
    ts = int(time.time())
    nonce = frame["nonce"]
    mutated = wake_frame(fh2, ih1, nonce=nonce, ts=ts)
    r3, _ = udp_roundtrip(env.udp_a, mutated)
    obs["raw"]["same_nonce_other_hash"] = r3
    obs["checks"]["same_nonce_other_hash_rejected"] = bool(
        r3 and r3.get("status") == "REJECT_BAD_CHALLENGE")

    # 时间窗外：cr-wake 的顺序是「版本 → 时间窗」，所以码是 REJECT_BAD_CHALLENGE
    old = wake_frame(fh1, ih1, ts=int(time.time()) - 3600)
    r4, _ = udp_roundtrip(env.udp_a, old)
    obs["raw"]["outside_window"] = r4
    obs["checks"]["outside_window_rejected"] = bool(
        r4 and r4.get("status") == "REJECT_BAD_CHALLENGE")

    # 版本不兼容 → REJECT_VERSION
    bad = wake_frame(fh1, ih1)
    bad["v"] = 2
    r5, _ = udp_roundtrip(env.udp_a, bad)
    obs["raw"]["bad_version"] = r5
    obs["checks"]["bad_version_rejected"] = bool(
        r5 and r5.get("status") == "REJECT_VERSION")
    return obs


def _flood_sender(sock, target, count, interval, stop_at, stats, lock, tag):
    sent = 0
    next_t = time.monotonic()
    while sent < count and time.monotonic() < stop_at:
        payload = stats["frame"]
        try:
            sock.sendto(payload, target)
            sent += 1
        except OSError:
            pass
        next_t += interval
        delay = next_t - time.monotonic()
        if delay > 0:
            time.sleep(delay)
    with lock:
        stats["sent_by_source"][tag] = sent


def case_s5(root: Path, binary: Path):
    """S-5 洪泛：12000 帧 / 60 s / 200 pps / 11 源；1 Hz RSS；每 5 s 一次合法唤醒。"""
    obs = {"checks": {}, "raw": {}}
    pps, duration = 200, 60
    env = Env(root, name="s5", limits={"max_rss_mb": 200, "max_hot_seeds": 8})
    try:
        if not env.start(binary):
            obs["checks"]["daemon_started"] = False
            return obs
        entries = env.entries("A")
        if not entries:
            obs["checks"]["entry_available"] = False
            return obs
        fh, ih = entries[0]["file_hash"], entries[0]["infohash"]
        pid = env.procs["A"].pid

        # 11 个源：127.0.0.1 为「真实」源，其余 10 个为伪造源。
        # 全部是回环 /8 内的独立地址（Linux 与 Windows 均可绑），不是同 IP 换端口。
        sources = ["127.0.0.1"] + [f"127.0.0.{i}" for i in range(11, 21)]
        total_frames = pps * duration
        per_src = total_frames // len(sources)
        remainder = total_frames - per_src * len(sources)
        interval = 1.0 / (pps / len(sources))
        stats = {"frame": json.dumps(wake_frame(fh, "00" * 20, bad_challenge=True)).encode(),
                 "sent_by_source": {}}
        lock = threading.Lock()
        start = time.monotonic()
        stop_at = start + duration
        threads = []
        socks = []
        for idx, ip in enumerate(sources):
            s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
            s.bind((ip, 0))
            socks.append(s)
            count = per_src + (1 if idx < remainder else 0)
            t = threading.Thread(target=_flood_sender,
                                 args=(s, ("127.0.0.1", env.udp_a), count, interval,
                                       stop_at, stats, lock, ip), daemon=True)
            t.start()
            threads.append(t)

        rss_samples = []
        rss_stop = threading.Event()

        def sample_rss():
            while not rss_stop.is_set():
                rss_samples.append({"t": round(time.monotonic() - start, 3),
                                    "rss_bytes": rss_bytes(pid)})
                rss_stop.wait(1.0)

        rss_thread = threading.Thread(target=sample_rss, daemon=True)
        rss_thread.start()

        probes = []
        for i in range(12):
            # 每 5 s 一次；第 0 次在洪泛开始后 1 s，避免与启动竞争
            target = start + 1 + i * 5
            while time.monotonic() < target and time.monotonic() < stop_at + 5:
                time.sleep(0.05)
            reply, ms = udp_roundtrip(env.udp_a, wake_frame(fh, ih), timeout=2.0)
            probes.append({"i": i, "at_s": round(time.monotonic() - start, 2),
                           "status": (reply or {}).get("status"), "ms": ms})
        for t in threads:
            t.join(timeout=5)
        for s in socks:
            s.close()
        rss_stop.set()
        rss_thread.join(timeout=3)

        alive = env.procs["A"].poll() is None
        peak = max((r["rss_bytes"] for r in rss_samples if r["rss_bytes"]), default=0)
        obs["raw"]["flood"] = {"pps": pps, "duration_s": duration, "sources": len(sources),
                               "frames_target": total_frames,
                               "sent_by_source": stats["sent_by_source"],
                               "sent_total": sum(stats["sent_by_source"].values())}
        obs["raw"]["probes"] = probes
        obs["raw"]["rss_samples"] = rss_samples
        obs["raw"]["peak_rss_mib"] = round(peak / (1 << 20), 2)
        ok_probes = sum(1 for p in probes if p["status"] == "OK")
        obs["raw"]["legal_probes_ok"] = f"{ok_probes}/{len(probes)}"
        obs["checks"]["legal_probes_12_of_12"] = ok_probes == 12
        obs["checks"]["rss_under_200_mib"] = peak <= 200 * (1 << 20)
        obs["checks"]["process_alive"] = alive
        # 结束后 60 s 内恢复：探针本身已经跨越洪泛期；再补一次收尾探针
        reply, ms = udp_roundtrip(env.udp_a, wake_frame(fh, ih), timeout=3.0)
        obs["raw"]["after_flood"] = {"status": (reply or {}).get("status"), "ms": ms}
        obs["checks"]["recovers_after_flood"] = bool(reply and reply.get("status") == "OK")
        h = env.health("A")
        obs["raw"]["health_limits"] = h.get("limits")
        # 拒绝必须带 reason 而不是超时：探针里出现 None（超时）就是不可接受的表现
        obs["checks"]["no_probe_timeout"] = all(p["status"] is not None for p in probes)
    finally:
        env.stop()
    return obs


def case_s6(root: Path, binary: Path):
    """S-6 降级链逐层：max_hot_seeds / max_rss_mb / cpu / 幂等。"""
    obs = {"checks": {}, "raw": {}, "layers": {}}

    # ① max_hot_seeds：两个样本，1 个 HOT 后第二个必须被拒
    env = Env(root, name="s6hot", limits={"max_hot_seeds": 1})
    try:
        if not env.start(binary):
            obs["checks"]["daemon_started"] = False
            return obs
        entries = env.entries("A")
        if len(entries) < 2:
            obs["checks"]["two_entries"] = False
            return obs
        a, b = entries[0], entries[1]
        r1, _ = udp_roundtrip(env.udp_a, wake_frame(a["file_hash"], a["infohash"]))
        r2, _ = udp_roundtrip(env.udp_a, wake_frame(b["file_hash"], b["infohash"]))
        obs["layers"]["max_hot_seeds"] = {"first": r1, "second": r2}
        obs["checks"]["hot_seeds_rejected"] = bool(
            r2 and r2.get("status") == "REJECT_RESOURCE_LIMIT"
            and r2.get("limit_name") == "max_hot_seeds")
        # 幂等：已在 HOT 的条目重复唤醒不得被拒
        r3, _ = udp_roundtrip(env.udp_a, wake_frame(a["file_hash"], a["infohash"]))
        obs["layers"]["max_hot_seeds"]["repeat_hot"] = r3
        obs["checks"]["idempotent_repeat_not_rejected"] = bool(
            r3 and r3.get("status") == "OK")
    finally:
        env.stop()

    # ② max_rss_mb：设成 1 MiB 必然触发（真实读数是几十 MiB）
    env = Env(root, name="s6rss", limits={"max_rss_mb": 1})
    try:
        if not env.start(binary):
            obs["checks"]["daemon_started_rss"] = False
            return obs
        entries = env.entries("A")
        fh, ih = entries[1]["file_hash"], entries[1]["infohash"]
        r, _ = udp_roundtrip(env.udp_a, wake_frame(fh, ih))
        obs["layers"]["max_rss_mb"] = r
        obs["checks"]["rss_rejected"] = bool(
            r and r.get("status") == "REJECT_RESOURCE_LIMIT"
            and r.get("limit_name") == "max_rss_mb")
        h = env.health("A")
        obs["raw"]["health_limits_rss"] = h.get("limits")
    finally:
        env.stop()

    # ③ max_seeding_cpu_millipct：设成 1 千分百分点，等采样线程出一次速率后必触发
    env = Env(root, name="s6cpu", limits={"max_seeding_cpu_millipct": 1})
    try:
        if not env.start(binary):
            obs["checks"]["daemon_started_cpu"] = False
            return obs
        # 采样线程需要两次读数才能算出速率；空闲进程 CPU 速率可能是 0，
        # 阈值 1 千分百分点（0.001%）在 0 上永远不触发，所以必须先制造真实负载。
        # 采样是 1 Hz 的滞后指标，必须「打负载 → 读回 → 不够再打」，不能睡固定时长赌窗口。
        cpu_seen = None
        for _ in range(30):
            for _ in range(120):
                try:
                    http_json(env.http_a, "GET", "/health", timeout=2.0)
                except Exception:
                    pass
            time.sleep(0.6)
            h = env.health("A")
            cpu_seen = (h.get("limits", {}).get("max_seeding_cpu_millipct") or {}).get("current")
            if cpu_seen and cpu_seen > 0:
                break
        obs["raw"]["cpu_seen_before_wake"] = cpu_seen
        entries = env.entries("A")
        fh, ih = entries[1]["file_hash"], entries[1]["infohash"]
        r, _ = udp_roundtrip(env.udp_a, wake_frame(fh, ih))
        obs["layers"]["cpu"] = r
        h = env.health("A")
        obs["raw"]["health_limits_cpu"] = h.get("limits")
        obs["checks"]["cpu_rejected"] = bool(
            r and r.get("status") == "REJECT_RESOURCE_LIMIT"
            and r.get("limit_name") == "max_seeding_cpu_millipct")
    finally:
        env.stop()

    # ④ 未覆盖的两层：如实记录「本轮未强制触发」，不写 pass
    obs["raw"]["not_forced"] = {
        "max_peers": "需要真实 BT 对端连接数 ≥ 上限；回环手工握手未让引擎记到对端（reply 0 B，peers 保持 0）",
        "max_upload_bytes_per_sec": "需要真实上传流量；单次 8 KiB 样本无法稳定造出速率",
    }
    return obs


def case_s7(root: Path, binary: Path):
    """S-7 控制面：非回环缺 secret 启动失败、三路径共用限流、表满拒新 IP。"""
    obs = {"checks": {}, "raw": {}}
    env = Env(root, name="s7", api={"rpc_secret": "g4-secret", "rate_per_sec": 1,
                                    "rate_burst": 1})
    try:
        if not env.start(binary):
            obs["checks"]["daemon_started"] = False
            return obs
        # 三路径连续打：/cli → /jsonrpc → /inject，第二个起就必须 429
        seq = []
        st1, b1 = http_json(env.http_a, "POST", "/cli",
                            {"node": "A", "command": "env", "args": ["defaults"]})
        seq.append({"path": "/cli", "status": st1, "body": b1})
        st2, b2 = http_json(env.http_a, "POST", "/jsonrpc",
                            {"jsonrpc": "2.0", "id": 1, "method": "aria2.getVersion",
                             "params": []})
        seq.append({"path": "/jsonrpc", "status": st2, "body": b2})
        st3, b3 = http_json(env.http_a, "POST", "/inject", {"kind": "noop"})
        seq.append({"path": "/inject", "status": st3, "body": b3})
        obs["raw"]["sequence"] = seq
        limited = [s for s in seq if s["status"] == 429]
        obs["checks"]["three_paths_share_limiter"] = len(limited) >= 2
        obs["checks"]["429_has_retry_after_ms"] = all(
            "retry_after_ms" in (s["body"] or {}) for s in limited)
        obs["checks"]["429_reason_rate_limited"] = all(
            (s["body"] or {}).get("reason") == "rate_limited" for s in limited)
        # /health 不在限流面内（探活不能被限流读成宕机）
        st_h, _ = http_json(env.http_a, "GET", "/health")
        obs["checks"]["health_not_limited"] = st_h == 200
    finally:
        env.stop()

    # 非回环 + 缺 secret：启动必须以非 0 退出，且不是静默放行
    bad = Env(root, name="s7bad", api={})
    proc = subprocess.Popen(
        [str(binary), "--config", str(bad.cfg_path), "--node-id", "A",
         "--bind", "0.0.0.0", "--workdir", str(bad.workdir_a)],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=str(bad.root))
    try:
        out, _ = proc.communicate(timeout=20)
        rc = proc.returncode
    except subprocess.TimeoutExpired:
        proc.kill()
        out, _ = proc.communicate()
        rc = None
    obs["raw"]["non_loopback_no_secret"] = {
        "exit": rc, "output": out.decode("utf-8", "replace")[-500:]}
    obs["checks"]["non_loopback_refused"] = rc not in (0, None)
    obs["checks"]["refusal_is_explicit"] = "rpc_secret" in out.decode("utf-8", "replace")
    return obs


def case_s8(env: Env):
    """S-8 隐私：存在性、发布集合、日志脱敏。"""
    obs = {"checks": {}, "raw": {}}
    rand = "".join(random.choice("0123456789abcdef") for _ in range(64))
    # ① 索引外文件：REJECT_NOT_FOUND 且字段集恰 4 个
    reply, _ = udp_roundtrip(env.udp_a, wake_frame(rand, "11" * 20))
    obs["raw"]["not_found"] = reply
    obs["checks"]["not_found_code"] = bool(reply and reply.get("status") == "REJECT_NOT_FOUND")
    obs["checks"]["not_found_fields_4"] = bool(
        reply and sorted(reply.keys()) == ["status", "trace_id", "type", "v"])

    # ② 发布集合必须等于索引条目声明的 key 集合（不得多发一个 phantom key）
    _, kad = env.cli("A", "inspect", ["kad"])
    published = set(kad.get("kad", {}).get("published_keys", []))
    entries = env.entries("A")
    _, per_entry = env.cli("A", "inspect", ["keys"])
    declared = set()
    for row in per_entry.get("keys", []):
        declared.update(row.get("keys", []))
    obs["raw"]["published_keys_count"] = len(published)
    obs["raw"]["entries_count"] = len(entries)
    obs["raw"]["declared_keys_total"] = len(declared)
    # 精确守恒：发布全集 == 各条目已发布 key 的并集。
    # 多一个 = phantom key（发了索引外的东西）；少一个 = 静默少发。
    obs["checks"]["publish_set_equals_declared"] = published == declared
    obs["checks"]["no_key_for_random_hash"] = rand not in published

    # ③ 日志抽样：先制造足够的日志量（被拉黑来源每帧一条拒绝日志），
    # 再取最近 200 行核对「不含绝对路径与样本文件名」。
    env.inject("A", "blacklist-add", ip="127.0.0.2")
    for _ in range(220):
        udp_send(env.udp_a, wake_frame(rand, "11" * 20), src_ip="127.0.0.2")
    env.inject("A", "blacklist-clear")
    time.sleep(0.5)
    logs = env.logs()
    lines = []
    for node in ("A", "B"):
        lines.extend(logs[node].splitlines())
    sample = lines[-200:] if len(lines) >= 200 else lines
    # 两条正则都要避开 URL：`http://host/path` 里的 `p:/` 不是盘符。
    abs_path = re.compile(r"(?<![A-Za-z0-9])[A-Za-z]:[\\/]|(?<![\w:])/(?:home|Users|tmp|var|opt|root|etc)/")
    hits = [ln for ln in sample if abs_path.search(ln)]
    name_hits = [ln for ln in sample if any(s.name in ln for s in env.samples)]
    obs["raw"]["log_sample"] = {"lines": len(sample), "abs_path_hits": hits[:5],
                                "sample_name_hits": name_hits[:5],
                                "tail": sample[-5:]}
    obs["raw"]["log_total_lines"] = len(lines)
    obs["checks"]["log_lines_available"] = len(lines) >= 200
    obs["checks"]["no_abs_paths_in_logs"] = not hits
    obs["checks"]["no_sample_names_in_logs"] = not name_hits
    return obs


# ---------------------------------------------------------------------------
# 入口
# ---------------------------------------------------------------------------

CASES = ("s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8")


def main() -> int:
    ap = argparse.ArgumentParser(description="G4 安全验收 harness（只产出观测值）")
    ap.add_argument("--case", default="all", choices=list(CASES) + ["all"])
    ap.add_argument("--round", type=int, default=1)
    ap.add_argument("--out", default=str(Path(__file__).parent / "reports"))
    default_bin = ROOT / "target" / "debug" / ("coldrevived.exe" if sys.platform == "win32"
                                              else "coldrevived")
    ap.add_argument("--bin", default=str(default_bin))
    ap.add_argument("--keep", action="store_true", help="保留工作目录（默认保留，便于核对日志）")
    args = ap.parse_args()

    binary = Path(args.bin).resolve()
    if not binary.is_file():
        subprocess.run(["cargo", "build", "--offline", "-p", "coldrevived"],
                       cwd=ROOT, env={**os.environ, "CARGO_INCREMENTAL": "0"}, check=True)

    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    root = out / f".run-r{args.round}-{int(time.time())}"
    root.mkdir(parents=True, exist_ok=True)

    meta = {
        "criteria_version": "g4-security-acceptance-v2",
        "round": args.round,
        "binary": str(binary),
        "binary_sha256": sha256_file(binary),
        "started_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "python": sys.version.split()[0],
        "platform": sys.platform,
        "note": "本文件只记录观测值；结论由人工回填，脚本不判 pass",
    }
    selected = list(CASES) if args.case == "all" else [args.case]
    results = {}
    for name in selected:
        t0 = time.time()
        print(f"[case {name}] start", flush=True)
        try:
            if name in ("s1", "s2", "s4", "s8"):
                env = Env(root, name=name)
                try:
                    started = env.start(binary)
                    if not started:
                        res = {"checks": {"daemon_started": False}, "raw": {}}
                    elif name == "s1":
                        res = case_s1(env)
                    elif name == "s2":
                        res = case_s2(env)
                    elif name == "s4":
                        res = case_s4(env)
                    else:
                        res = case_s8(env)
                finally:
                    env.stop()
            elif name == "s3":
                res = case_s3(root, binary)
            elif name == "s5":
                res = case_s5(root, binary)
            elif name == "s6":
                res = case_s6(root, binary)
            else:
                res = case_s7(root, binary)
        except Exception as exc:  # noqa: BLE001 - 观测失败也要落盘
            res = {"checks": {}, "raw": {}, "error": f"{type(exc).__name__}: {exc}"}
        res["duration_s"] = round(time.time() - t0, 2)
        res["criteria_version"] = meta["criteria_version"]
        results[name] = res
        passed = sum(1 for v in res.get("checks", {}).values() if v is True)
        total = len(res.get("checks", {}))
        print(f"[case {name}] checks {passed}/{total} (observations only)", flush=True)
        (out / f"{name}-round{args.round}.json").write_text(
            json.dumps(res, indent=2, ensure_ascii=False), encoding="utf-8")

    report = {"meta": meta, "cases": results}
    path = out / f"report-round{args.round}.json"
    path.write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"report: {path}")
    if not args.keep:
        shutil.rmtree(root, ignore_errors=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
