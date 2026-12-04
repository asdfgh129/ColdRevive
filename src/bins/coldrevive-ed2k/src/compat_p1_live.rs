//! P1-02 A4AF / hostname resolution runtime harness.
//!
//! 与离线 `compat a4af` 不同，这里的 hostname 由**本机真实解析器**
//! (`ToSocketAddrs`) 解析，解析结果交给源码 pin 的 `SourceManager`，
//! 再在同一个 IP:port source 上跑完整的 `Reused -> decide_swap ->
//! apply_swap` 路径。可选地对真实 TCP 端点发 HELLO 记录 0x4C。
//!
//! 所有输出经 `module_json` 带 `evidence_valid_for_pass=false`：
//! 只记录真实观测，不判 pass、不报成功率/可达率、不外推公网多文件下载。

use crate::compat::{has, module_json, opt};
use crate::{KadEnvelope, Pacer};
use cr_core::Json;
use cr_ed2k::a4af;
use cr_ed2k::comments as cmt;
use cr_ed2k::declared_unused as du;
use cr_ed2k::wire as ewire;
use cr_kad::kad_ed2k::{
    in_tolerance_zone, parse_publish_res, top_chunk, unpack_frame, OP_PUBLISH_RES, OP_SEARCH_RES,
};
use cr_kad::kad_obfuscate;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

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

// ------------------------------------------------------- P1-03 KAD notes live --

const KAD_OP_SEARCH_NOTES_REQ: u8 = 0x35;

/// Default synthetic file ID: keep the observed peer's first three bytes and
/// flip the fourth by one. That puts the target inside `SEARCHTOLERANCE`
/// (2^24) while making it obvious this is a probe, not a real shared file.
fn notes_target_from_peer(peer_id: &[u8; 16]) -> [u8; 16] {
    let mut target = *peer_id;
    target[3] ^= 0x01;
    let marker = b"CR-P1-03NOTE";
    for (slot, byte) in target.iter_mut().skip(4).zip(marker) {
        *slot = *byte;
    }
    target
}

fn tag_num(tags: &[crate::Tag], id: u8) -> Option<u64> {
    tags.iter()
        .find(|t| t.name.len() == 1 && t.name[0] == id)
        .and_then(|t| t.num)
}

fn tag_str(tags: &[crate::Tag], id: u8) -> Option<String> {
    tags.iter()
        .find(|t| t.name.len() == 1 && t.name[0] == id && t.kind == 0x02)
        .map(|t| t.value.clone())
}

/// Real UDP against a KAD node: `0x45` STORENOTES, then `0x35` notes search
/// and `0x3B` readback. The note is decoded by the source-pinned `comments`
/// codec and aggregated with `UpdateFileRatingCommentAvail` semantics.
fn notes_probe(args: &[String]) -> Result<Json, String> {
    let bootstrap = opt(args, "--bootstrap")
        .ok_or("用法: compat comments-live notes-probe --bootstrap ip:port [--target 32HEX] [--peer-udp-key u32] [--our-public-ip ip]")?;
    let dest: SocketAddr = bootstrap
        .parse()
        .map_err(|e| format!("非法 --bootstrap {bootstrap}: {e}"))?;
    if let SocketAddr::V4(v) = dest {
        if crate::is_public(*v.ip()) && !has(args, "--public") {
            return Err(format!("{} 是公网 KAD 节点；请联系时显式加 --public", dest));
        }
    }
    let timeout = Duration::from_millis(
        opt(args, "--timeout-ms")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(2500)
            .min(30_000),
    );
    let tcp_port: u16 = opt(args, "--tcp-port")
        .and_then(|s| s.parse().ok())
        .unwrap_or(4662);
    if tcp_port == 0 {
        return Err("--tcp-port 必须非零".into());
    }
    let peer_udp_key: Option<u32> = match opt(args, "--peer-udp-key") {
        Some(raw) => Some(
            raw.parse()
                .map_err(|e| format!("--peer-udp-key 非法: {e}"))?,
        ),
        None => None,
    };
    let our_public_ip: Option<[u8; 4]> = match opt(args, "--our-public-ip") {
        Some(raw) => Some(
            raw.parse::<Ipv4Addr>()
                .map_err(|e| format!("--our-public-ip 非法: {e}"))?
                .octets(),
        ),
        None => None,
    };
    let advertised_udp_port: u16 = opt(args, "--our-public-port")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let rate_pps: f64 = opt(args, "--rate-limit-pps")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    let envelope_mode = opt(args, "--index-envelope").unwrap_or("auto");
    if !matches!(envelope_mode, "auto" | "try2" | "try0" | "plain") {
        return Err("--index-envelope 只能是 auto|try2|try0|plain".into());
    }

    let sock = UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], 0)))
        .map_err(|e| format!("bind UDP: {e}"))?;
    let local_udp_port = sock.local_addr().map(|a| a.port()).unwrap_or(0);
    let udp_port = if advertised_udp_port == 0 {
        local_udp_port
    } else {
        advertised_udp_port
    };
    let mut pacer = Pacer::new(rate_pps);

    let (boot_ms, peer_id, contacts) = crate::bootstrap(&sock, dest, timeout, &mut pacer)?;
    let target = match opt(args, "--target") {
        Some(raw) => hash16_arg(&raw, "--target")?,
        None => notes_target_from_peer(&peer_id),
    };
    let publisher = kad_obfuscate::our_node_id();
    let distance = top_chunk(&peer_id, &target);
    let in_zone = in_tolerance_zone(&peer_id, &target);

    let receiver_key = match (peer_udp_key, our_public_ip) {
        (Some(k), Some(ip)) => kad_obfuscate::udp_verify_key(k, ip),
        _ => 0,
    };
    let hello = if peer_udp_key.is_some() && our_public_ip.is_some() {
        crate::kad_hello(
            &sock,
            dest,
            &peer_id,
            peer_udp_key,
            our_public_ip,
            tcp_port,
            udp_port,
            true,
            false,
            timeout,
            &mut pacer,
        )
    } else {
        crate::kad_hello(
            &sock, dest, &peer_id, None, None, tcp_port, udp_port, false, false, timeout,
            &mut pacer,
        )
    };
    let envelope = match envelope_mode {
        "plain" => KadEnvelope::Plain,
        "try0" => KadEnvelope::Try0 {
            id: peer_id,
            receiver_key: 0,
        },
        "try2" => KadEnvelope::Try2(receiver_key),
        _ if receiver_key != 0 => KadEnvelope::Try2(receiver_key),
        _ => KadEnvelope::Try0 {
            id: peer_id,
            receiver_key: 0,
        },
    };

    let file_name = opt(args, "--file-name")
        .unwrap_or("coldrevive-p1-03-notes.bin")
        .to_string();
    let description = opt(args, "--comment")
        .unwrap_or("ColdRevive P1-03 notes probe")
        .to_string();
    let file_size: u64 = opt(args, "--file-size")
        .and_then(|s| s.parse().ok())
        .unwrap_or(132);
    let rating = cmt::FileRating::new(
        opt(args, "--rating")
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(4),
    )
    .map_err(|e| e.to_string())?;
    let notes = cmt::NotesPublish {
        file_name: file_name.clone(),
        rating,
        comment: cmt::Comment::checked(&description).map_err(|e| e.to_string())?,
        file_size,
    };
    let payload = cmt::encode_notes_publish_payload(target, publisher, &notes, true)
        .map_err(|e| e.to_string())?;
    let decoded = cmt::decode_notes_publish_payload(&payload).map_err(|e| e.to_string())?;
    let mut tag_order = vec!["TAG_FILENAME"];
    if !rating.is_none() {
        tag_order.push("TAG_FILERATING");
    }
    if !description.is_empty() {
        tag_order.push("TAG_DESCRIPTION");
    }
    tag_order.push("TAG_FILESIZE");

    let publish_frame = crate::kad_source_frame(cmt::KADEMLIA2_PUBLISH_NOTES_REQ, &payload);
    let (publish_body, publish_ms, publish_obfuscated, _) = crate::kad_exchange(
        &sock,
        dest,
        &publish_frame,
        OP_PUBLISH_RES,
        timeout,
        &mut pacer,
        envelope,
    )?;
    let (echo, load) = parse_publish_res(&publish_body)?;

    let mut search_payload = Vec::with_capacity(24);
    search_payload.extend_from_slice(&target);
    search_payload.extend_from_slice(&file_size.to_le_bytes());
    let search_frame = crate::kad_source_frame(KAD_OP_SEARCH_NOTES_REQ, &search_payload);
    let (search_body, search_ms, search_obfuscated, _) = crate::kad_exchange(
        &sock,
        dest,
        &search_frame,
        OP_SEARCH_RES,
        timeout,
        &mut pacer,
        envelope,
    )?;
    let (res_sender, res_target, answers) = crate::parse_search_res(&search_body)?;

    let mut decoded_notes = Vec::new();
    let mut raw_answers = Vec::new();
    for answer in &answers {
        let tags = answer
            .tags
            .iter()
            .map(|t| {
                Json::obj(vec![
                    (
                        "name",
                        Json::s(&format!(
                            "num:0x{:02x}",
                            t.name.first().copied().unwrap_or(0)
                        )),
                    ),
                    ("type", Json::n(t.kind as f64)),
                    ("value", Json::s(&t.value)),
                ])
            })
            .collect();
        decoded_notes.push(cmt::KadNote {
            file_name: tag_str(&answer.tags, 0x01).unwrap_or_default(),
            rating: match tag_num(&answer.tags, 0xF7) {
                Some(v) => Some(cmt::FileRating::new(v.min(5) as u8).map_err(|e| e.to_string())?),
                None => None,
            },
            description: tag_str(&answer.tags, 0x0B).map(|s| cmt::Comment::new(&s)),
            file_size: tag_num(&answer.tags, 0x02).unwrap_or(0),
            source_ip: tag_num(&answer.tags, 0xFE).map(|v| v as u32),
            source_tcp_port: tag_num(&answer.tags, 0xFD).map(|v| v as u16),
        });
        raw_answers.push(Json::obj(vec![
            ("answer_id", Json::s(&hex(&answer.file_id))),
            ("tags", Json::arr(tags)),
        ]));
    }
    let aggregate = cmt::aggregate_notes(&decoded_notes);
    let first = decoded_notes.first();
    let match_json = Json::obj(vec![
        (
            "answer_id_is_publisher",
            Json::b(answers.first().is_some_and(|a| a.file_id == publisher)),
        ),
        (
            "file_name",
            Json::b(first.is_some_and(|n| n.file_name == file_name)),
        ),
        (
            "rating",
            Json::b(
                first
                    .and_then(|n| n.rating)
                    .is_some_and(|r| r.get() == rating.get()),
            ),
        ),
        (
            "description",
            Json::b(
                first
                    .and_then(|n| n.description.as_ref())
                    .is_some_and(|d| d.as_str() == description),
            ),
        ),
        (
            "file_size",
            Json::b(first.is_some_and(|n| n.file_size == file_size)),
        ),
    ]);

    Ok(module_json(
        "comments",
        "P1-03",
        "notes-live",
        vec![
            (
                "bootstrap",
                Json::obj(vec![
                    ("target", Json::s(&dest.to_string())),
                    ("rtt_ms", Json::n(boot_ms as f64)),
                    ("peer_id", Json::s(&hex(&peer_id))),
                    ("contacts", Json::n(contacts.len() as f64)),
                ]),
            ),
            ("target", Json::s(&hex(&target))),
            ("publisher", Json::s(&hex(&publisher))),
            (
                "responsibility_zone",
                Json::obj(vec![
                    ("in_zone", Json::b(in_zone)),
                    ("top_chunk", Json::n(distance as f64)),
                    ("search_tolerance", Json::n(16_777_216f64)),
                ]),
            ),
            (
                "handshake",
                hello.unwrap_or_else(|e| {
                    Json::obj(vec![("ok", Json::b(false)), ("error", Json::s(&e))])
                }),
            ),
            (
                "index_envelope",
                Json::s(match envelope {
                    KadEnvelope::Plain => "plain",
                    KadEnvelope::Try0 { .. } => "try0",
                    KadEnvelope::Try2(_) => "try2",
                }),
            ),
            (
                "publish",
                Json::obj(vec![
                    ("opcode", Json::s("0x45")),
                    ("payload_len", Json::n(payload.len() as f64)),
                    (
                        "tag_order",
                        Json::arr(tag_order.into_iter().map(Json::s).collect()),
                    ),
                    (
                        "local_roundtrip_matched",
                        Json::b(
                            decoded.target == target
                                && decoded.source == publisher
                                && decoded.notes.file_name == file_name
                                && decoded.notes.comment.as_str() == description
                                && decoded.notes.rating.get() == rating.get()
                                && decoded.notes.file_size == file_size,
                        ),
                    ),
                    ("ack", Json::b(echo == target)),
                    ("echo", Json::s(&hex(&echo))),
                    ("load", Json::n(load as f64)),
                    ("rtt_ms", Json::n(publish_ms as f64)),
                    ("obfuscated_response", Json::b(publish_obfuscated)),
                ]),
            ),
            (
                "readback",
                Json::obj(vec![
                    ("request_opcode", Json::s("0x35")),
                    ("response_opcode", Json::s("0x3b")),
                    ("sender", Json::s(&hex(&res_sender))),
                    ("target", Json::s(&hex(&res_target))),
                    ("target_matches", Json::b(res_target == target)),
                    ("answer_count", Json::n(answers.len() as f64)),
                    ("answers", Json::arr(raw_answers)),
                    (
                        "aggregated",
                        Json::obj(vec![
                            ("has_comment", Json::b(aggregate.has_comment)),
                            ("rated_count", Json::n(aggregate.rated_count as f64)),
                            ("user_rating", Json::s(aggregate.user_rating.label())),
                        ]),
                    ),
                    ("matches", match_json),
                    ("rtt_ms", Json::n(search_ms as f64)),
                    ("obfuscated_response", Json::b(search_obfuscated)),
                ]),
            ),
            (
                "boundary_note",
                Json::s(concat!(
                    "真实 UDP 对单一 LAN eMule 节点发 0x45/0x35 并解码 0x3B；",
                    "目标是责任区内合成 ID，不是公网 STORENOTES 覆盖，不判 pass。"
                )),
            ),
        ],
    ))
}

// --------------------------------------------- P1-06 declared-unused live --

fn du_action_str(action: du::PolicyAction) -> &'static str {
    match action {
        du::PolicyAction::Ignore => "Ignore",
        du::PolicyAction::OutOfScope => "OutOfScope",
        du::PolicyAction::Unknown => "Unknown",
    }
}

/// UDP server frames are `<0xE3><opcode>` with no payload; these opcodes have
/// no handler in eMule 0.60d, so adding bytes would invent a semantic.
fn du_server_probe_frames() -> Vec<Vec<u8>> {
    du::DECLARED_UNUSED_SERVER_UDP
        .iter()
        .map(|e| vec![cr_ed2k::server_list::PROT_EDONKEY, e.opcode])
        .collect()
}

/// Kad1 no-op frames are `<0xE4><opcode>` with an empty payload.
fn du_kad_probe_frames() -> Vec<Vec<u8>> {
    du::KAD1_IGNORED_INBOUND
        .iter()
        .map(|e| cr_kad::kad_ed2k::frame(e.opcode, &[]))
        .collect()
}

fn du_stats_json(stats: &du::DispatchStats) -> Json {
    Json::obj(vec![
        ("ignored", Json::n(stats.ignored as f64)),
        ("unknown", Json::n(stats.unknown as f64)),
        ("out_of_scope", Json::n(stats.out_of_scope as f64)),
    ])
}

fn declared_unused_server_probe(target: &str, budget: Duration, allow_public: bool) -> Result<Json, String> {
    let dest: SocketAddr = target.parse().map_err(|e| format!("非法 --server {target}: {e}"))?;
    if let SocketAddr::V4(v) = dest {
        if crate::is_public(*v.ip()) && !allow_public {
            return Err(format!("{dest} 是公网 server；请联系时显式加 --public"));
        }
    }
    let sock = UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], 0)))
        .map_err(|e| format!("bind UDP: {e}"))?;
    let frames = du_server_probe_frames();
    for frame in &frames {
        sock.send_to(frame, dest)
            .map_err(|e| format!("发送 server UDP 0x{:02x}: {e}", frame[1]))?;
    }

    let deadline = Instant::now() + budget;
    let mut stats = du::DispatchStats::default();
    let mut replies = Vec::new();
    loop {
        let left = deadline.checked_duration_since(Instant::now()).unwrap_or(Duration::ZERO);
        if left.is_zero() {
            break;
        }
        sock.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 65535];
        let (n, src) = match sock.recv_from(&mut buf) {
            Ok(v) => v,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => break,
            Err(e) => return Err(format!("recv_from: {e}")),
        };
        if src != dest {
            continue;
        }
        let action = if n >= 2 && buf[0] == cr_ed2k::server_list::PROT_EDONKEY {
            du::dispatch_inbound(du::Domain::Ed2kServerUdp, buf[1], &mut stats)
        } else {
            du::PolicyAction::Unknown
        };
        replies.push(Json::obj(vec![
            ("opcode", Json::s(format!("0x{:02x}", if n >= 2 { buf[1] } else { 0 }))),
            ("len", Json::n(n as f64)),
            ("action", Json::s(du_action_str(action))),
        ]));
    }

    Ok(Json::obj(vec![
        ("target", Json::s(&dest.to_string())),
        ("frame_format", Json::s("<0xE3><opcode>")),
        ("sent_opcodes", Json::arr(frames.iter().map(|f| Json::s(format!("0x{:02x}", f[1]))).collect())),
        ("reply_count", Json::n(replies.len() as f64)),
        ("replies", Json::arr(replies)),
        ("policy", du_stats_json(&stats)),
    ]))
}

fn declared_unused_kad_probe(args: &[String], target: &str, budget: Duration, allow_public: bool) -> Result<Json, String> {
    let dest: SocketAddr = target.parse().map_err(|e| format!("非法 --kad {target}: {e}"))?;
    if let SocketAddr::V4(v) = dest {
        if crate::is_public(*v.ip()) && !allow_public {
            return Err(format!("{dest} 是公网 KAD 节点；请联系时显式加 --public"));
        }
    }
    let peer_udp_key: Option<u32> = match opt(args, "--peer-udp-key") {
        Some(raw) => Some(raw.parse().map_err(|e| format!("--peer-udp-key 非法: {e}"))?),
        None => None,
    };
    let our_public_ip: Option<[u8; 4]> = match opt(args, "--our-public-ip") {
        Some(raw) => Some(raw.parse::<Ipv4Addr>().map_err(|e| format!("--our-public-ip 非法: {e}"))?.octets()),
        None => None,
    };
    let tcp_port: u16 = opt(args, "--tcp-port").and_then(|s| s.parse().ok()).unwrap_or(4662);
    if tcp_port == 0 {
        return Err("--tcp-port 必须非零".into());
    }
    let advertised_udp_port: u16 = opt(args, "--our-public-port").and_then(|s| s.parse().ok()).unwrap_or(0);
    let rate_pps: f64 = opt(args, "--rate-limit-pps").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let envelope_mode = opt(args, "--index-envelope").unwrap_or("auto");
    if !matches!(envelope_mode, "auto" | "try2" | "try0" | "plain") {
        return Err("--index-envelope 只能是 auto|try2|try0|plain".into());
    }

    let sock = UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], 0)))
        .map_err(|e| format!("bind UDP: {e}"))?;
    let local_udp_port = sock.local_addr().map(|a| a.port()).unwrap_or(0);
    let udp_port = if advertised_udp_port == 0 { local_udp_port } else { advertised_udp_port };
    let mut pacer = Pacer::new(rate_pps);

    let (bootstrap_ms, peer_id, _contacts) = crate::bootstrap(&sock, dest, budget, &mut pacer)?;
    let receiver_key = match (peer_udp_key, our_public_ip) {
        (Some(k), Some(ip)) => kad_obfuscate::udp_verify_key(k, ip),
        _ => 0,
    };
    let hello = if peer_udp_key.is_some() && our_public_ip.is_some() {
        crate::kad_hello(&sock, dest, &peer_id, peer_udp_key, our_public_ip, tcp_port, udp_port, true, false, budget, &mut pacer)
    } else {
        crate::kad_hello(&sock, dest, &peer_id, None, None, tcp_port, udp_port, false, false, budget, &mut pacer)
    }?;
    let envelope = match envelope_mode {
        "plain" => KadEnvelope::Plain,
        "try0" => KadEnvelope::Try0 { id: peer_id, receiver_key: 0 },
        "try2" => KadEnvelope::Try2(receiver_key),
        _ if receiver_key != 0 => KadEnvelope::Try2(receiver_key),
        _ => KadEnvelope::Try0 { id: peer_id, receiver_key: 0 },
    };

    let frames = du_kad_probe_frames();
    for frame in &frames {
        pacer.wait();
        let wire = crate::kad_wire(frame, envelope);
        sock.send_to(&wire, dest)
            .map_err(|e| format!("发送 KAD 0x{:02x}: {e}", frame[1]))?;
    }

    let deadline = Instant::now() + budget;
    let mut stats = du::DispatchStats::default();
    let mut replies = Vec::new();
    loop {
        let left = deadline.checked_duration_since(Instant::now()).unwrap_or(Duration::ZERO);
        if left.is_zero() {
            break;
        }
        sock.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 65535];
        let (n, src) = match sock.recv_from(&mut buf) {
            Ok(v) => v,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => break,
            Err(e) => return Err(format!("recv_from: {e}")),
        };
        if src != dest {
            continue;
        }
        let decoded = match unpack_frame(&buf[..n]) {
            Ok(v) => Some(v),
            Err(_) => kad_obfuscate::deobfuscate(
                &buf[..n],
                kad_obfuscate::OUR_UDP_KEY,
                &kad_obfuscate::our_node_id(),
            )
            .and_then(|(inner, _svk)| unpack_frame(&inner).ok()),
        };
        if let Some((op, payload)) = decoded {
            let action = du::dispatch_inbound(du::Domain::KademliaUdp, op, &mut stats);
            replies.push(Json::obj(vec![
                ("opcode", Json::s(format!("0x{:02x}", op))),
                ("payload_len", Json::n(payload.len() as f64)),
                ("action", Json::s(du_action_str(action))),
                ("obfuscated", Json::b(buf[0] != 0xe4 && buf[0] != 0xe5)),
            ]));
        }
    }

    Ok(Json::obj(vec![
        ("target", Json::s(&dest.to_string())),
        ("frame_format", Json::s("<0xE4><opcode>")),
        ("envelope", Json::s(match envelope {
            KadEnvelope::Plain => "plain",
            KadEnvelope::Try0 { .. } => "try0",
            KadEnvelope::Try2(_) => "try2",
        })),
        ("bootstrap_rtt_ms", Json::n(bootstrap_ms as f64)),
        ("hello", hello),
        ("sent_opcodes", Json::arr(frames.iter().map(|f| Json::s(format!("0x{:02x}", f[1]))).collect())),
        ("reply_count", Json::n(replies.len() as f64)),
        ("replies", Json::arr(replies)),
        ("policy", du_stats_json(&stats)),
    ]))
}

/// P1-06 真实 socket 观测：只发源码表中声明但不处理的 opcode，收到了任何包
/// 也只记录 opcode 与策略动作，不解析 payload、不合成响应、不外推为协议可用。
pub fn run_declared_unused_live(args: &[String]) -> Result<Json, String> {
    let server = opt(args, "--server");
    let kad = opt(args, "--kad");
    if server.is_none() && kad.is_none() {
        return Err("用法: compat declared-unused-live probe --server ip:port [--kad ip:port] [--peer-udp-key u32] [--our-public-ip ip] [--timeout-ms N]".into());
    }
    let budget = Duration::from_millis(
        opt(args, "--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(1500).min(30_000),
    );
    if budget.is_zero() {
        return Err("--timeout-ms 必须非零".into());
    }
    let allow_public = has(args, "--public");
    let server_out = match server {
        Some(target) => declared_unused_server_probe(&target, budget, allow_public)?,
        None => Json::Null,
    };
    let kad_out = match kad {
        Some(target) => declared_unused_kad_probe(args, &target, budget, allow_public)?,
        None => Json::Null,
    };
    Ok(module_json("declared-unused", "P1-06", "live-probe", vec![
        ("server", server_out),
        ("kad", kad_out),
        ("boundary_note", Json::s(concat!(
            "按 eMule 0.60d 源码，这些 opcode 声明但无接收处理；",
            "本探针只记录真实 socket 应答与领域策略计数，不生成回复、不判 pass。"
        ))),
    ]))
}

pub fn run_comments_live(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        Some("notes-probe") => notes_probe(args),
        Some(other) => Err(format!("未知 comments-live 子命令 {other}；可用: notes-probe")),
        None => Err("用法: compat comments-live notes-probe --bootstrap ip:port [--target 32HEX] [--peer-udp-key u32] [--our-public-ip ip]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_default_target_is_inside_peer_tolerance_zone() {
        let peer = [
            0xdd, 0xdb, 0x80, 0xf8, 0x3a, 0x3b, 0xaf, 0x42, 0x6e, 0xc3, 0x05, 0x26, 0xb4, 0x76,
            0x0b, 0x3,
        ];
        let target = notes_target_from_peer(&peer);
        assert_eq!(top_chunk(&peer, &target), 1);
        assert!(in_tolerance_zone(&peer, &target));
        assert_eq!(&target[4..], b"CR-P1-03NOTE");
    }

    #[test]
    fn declared_unused_probe_frames_match_source_tables() {
        let server = du_server_probe_frames();
        assert_eq!(server.len(), 5);
        assert_eq!(server[0], vec![0xe3, 0x9c]);
        assert_eq!(server[4], vec![0xe3, 0xa4]);

        let kad = du_kad_probe_frames();
        assert_eq!(kad.len(), 11);
        let kad_ops: Vec<u8> = kad.iter().map(|f| f[1]).collect();
        assert_eq!(
            kad_ops,
            du::KAD1_IGNORED_INBOUND.iter().map(|e| e.opcode).collect::<Vec<_>>()
        );
        assert!(kad_ops.contains(&0x40));
        assert!(kad_ops.contains(&0x4a));
    }
}
