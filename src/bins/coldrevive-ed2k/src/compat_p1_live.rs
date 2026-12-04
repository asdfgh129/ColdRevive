//! P1-02 A4AF / hostname resolution runtime harness.
//!
//! 与离线 `compat a4af` 不同，这里的 hostname 由**本机真实解析器**
//! (`ToSocketAddrs`) 解析，解析结果交给源码 pin 的 `SourceManager`，
//! 再在同一个 IP:port source 上跑完整的 `Reused -> decide_swap ->
//! apply_swap` 路径。可选地对真实 TCP 端点发 HELLO 记录 0x4C。
//!
//! 所有输出经 `module_json` 带 `evidence_valid_for_pass=false`：
//! 只记录真实观测，不判 pass、不报成功率/可达率、不外推公网多文件下载。

use crate::compat::{module_json, opt};
use cr_core::Json;
use cr_ed2k::a4af;
use cr_ed2k::wire as ewire;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash16_arg(raw: &str, label: &str) -> Result<[u8; 16], String> {
    let s = raw.strip_prefix("0x").unwrap_or(raw);
    if s.len() != 32 {
        return Err(format!("{label} 必须是 32 个十六进制字符，got {}", s.len()));
    }
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)
            .map_err(|e| format!("{label} 非法: {e}"))?;
    }
    Ok(out)
}

/// 真实 OS 解析器 + A4AF 同源换任务决策 + 可选真实 TCP HELLO。
fn a4af_swap_probe(args: &[String]) -> Result<Json, String> {
    let host = opt(args, "--host-name").unwrap_or("localhost");
    let port: u16 = opt(args, "--port")
        .map(|s| s.parse::<u16>().map_err(|e| format!("--port 非法: {e}")))
        .transpose()?
        .unwrap_or(4662);
    let file_a = match opt(args, "--file-a") {
        None => [0x11u8; 16],
        Some(raw) => hash16_arg(raw, "--file-a")?,
    };
    let file_b = match opt(args, "--file-b") {
        None => [0x22u8; 16],
        Some(raw) => hash16_arg(raw, "--file-b")?,
    };
    if file_a == file_b {
        return Err("--file-a 与 --file-b 不能相同".into());
    }
    let budget_ms: u64 = opt(args, "--timeout-ms")
        .map(|s| {
            s.parse::<u64>()
                .map_err(|e| format!("--timeout-ms 非法: {e}"))
        })
        .transpose()?
        .unwrap_or(5000);
    if budget_ms == 0 || budget_ms > 60_000 {
        return Err("--timeout-ms 必须在 1..=60000".into());
    }

    // 真实 DNS：交给 std 的 ToSocketAddrs，不伪造 IP。
    let resolved: Vec<Ipv4Addr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("解析 {host}:{port}: {e}"))?
        .filter_map(|a| match a.ip() {
            std::net::IpAddr::V4(v4) => Some(v4),
            std::net::IpAddr::V6(_) => None,
        })
        .collect();
    let ip = *resolved
        .first()
        .ok_or_else(|| format!("{host} 没有 IPv4 解析结果"))?;

    let source = a4af::Source::from_ip(ip.octets(), port, a4af::SourceOrigin::HostnameResolution)
        .map_err(|e| format!("构造 source: {e}"))?;
    let key = source.key.clone();

    let mut mgr = a4af::SourceManager::new();
    let task_a = a4af::DownloadTask::new(file_a, "a.bin", 1000);
    let mut task_b = a4af::DownloadTask::new(file_b, "b.bin", 2000);
    // eMule 的 category 优先级先于下载优先级（SwapToRightFile 源码顺序）。
    task_b.category_prio = 5;
    mgr.add_task(task_a.clone())
        .map_err(|e| format!("add_task A: {e}"))?;
    mgr.add_task(task_b.clone())
        .map_err(|e| format!("add_task B: {e}"))?;

    let now = 1_700_000_000_000u64;
    let add_a = mgr
        .check_and_add_source(&file_a, source.clone(), now)
        .map_err(|e| format!("add source to A: {e}"))?;
    // 真 eMule 中该 source 已在 A 的上传队列里；`SwapToAnotherFile` 的
    // 状态闸门要求非 None（与 a4af.rs 的 OnQueue 对拍用例一致）。
    if let Some(client) = mgr.clients.iter_mut().find(|c| c.source.key == key) {
        client.state = a4af::TaskState::OnQueue;
    }
    let add_b = mgr
        .check_and_add_source(&file_b, source, now)
        .map_err(|e| format!("add same source to B: {e}"))?;
    let swap = match &add_b {
        a4af::AddOutcome::Reused {
            existing_file,
            swap,
        } if *existing_file == file_a && *swap == a4af::SwapDecision::SwapTo(file_b) => *swap,
        other => return Err(format!("同源复用未产生预期 swap: {other:?}")),
    };
    mgr.apply_swap(&key, &file_a, &file_b, false)
        .map_err(|e| format!("apply_swap: {e}"))?;

    let client = mgr.client(&key).ok_or("apply_swap 后 source 丢失")?;
    let task_a_after = mgr.task(&file_a).map_err(|e| e.to_string())?;
    let task_b_after = mgr.task(&file_b).map_err(|e| e.to_string())?;
    let swap_applied = client.request_file == file_b
        && !task_a_after.sources.contains(&key)
        && task_b_after.sources.contains(&key)
        && client.other_requests.contains(&file_a);

    // 可选：对真实 TCP 端点发一次 HELLO 并记录 0x4C。只证明 socket 层送信，
    // 不证明该 source 能供这两个文件，也不报告可达率。
    let mut hello_answer = String::new();
    let mut peer_connect = false;
    if let Some(raw) = opt(args, "--peer") {
        let addr: SocketAddr = raw
            .parse()
            .map_err(|e| format!("--peer 非法 ip:port: {e}"))?;
        let budget = Duration::from_millis(budget_ms);
        let mut stream =
            TcpStream::connect_timeout(&addr, budget).map_err(|e| format!("连接 {addr}: {e}"))?;
        stream
            .set_read_timeout(Some(budget))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(budget))
            .map_err(|e| e.to_string())?;
        let hello = ewire::default_hello([0x55u8; 16], 4662, 0, 0, "cr-a4af-live");
        stream
            .write_all(&ewire::hello_frame(&hello))
            .map_err(|e| format!("发 HELLO: {e}"))?;
        let answer = ewire::read_packet(&mut stream).map_err(|e| format!("读 HELLOANSWER: {e}"))?;
        hello_answer = format!("0x{:02x}", answer.opcode);
        peer_connect = answer.opcode == ewire::op::HELLOANSWER;
    }

    Ok(module_json(
        "a4af",
        "P1-02",
        "swap-probe",
        vec![
            ("host_name", Json::s(host)),
            ("port", Json::n(port as f64)),
            (
                "resolved_ipv4",
                Json::arr(resolved.iter().map(|v| Json::s(&v.to_string())).collect()),
            ),
            ("source_key", Json::s(&format!("{key:?}"))),
            ("add_to_a", Json::s(&format!("{add_a:?}"))),
            ("add_to_b", Json::s(&format!("{add_b:?}"))),
            ("decision", Json::s(&format!("{swap:?}"))),
            ("swap_applied", Json::b(swap_applied)),
            ("client_request_file_after", Json::s(&hex(&client.request_file))),
            ("hello_answer_opcode", Json::s(&hello_answer)),
            ("peer_hello_seen", Json::b(peer_connect)),
            (
                "boundary_note",
                Json::s("真实 OS 解析器 + 源码 pin 的 A4AF 决策/应用；未接生产下载调度，未做多文件同源真机下载，不判 pass、不报可达率"),
            ),
        ],
    ))
}

pub fn run_a4af_live(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        Some("swap-probe") => a4af_swap_probe(args),
        Some(other) => Err(format!("未知 a4af-live 子命令 {other}；可用: swap-probe")),
        None => Err("用法: compat a4af-live swap-probe [--host-name localhost] [--port 4662] [--peer IP:PORT]".into()),
    }
}
