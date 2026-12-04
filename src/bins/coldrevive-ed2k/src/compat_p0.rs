//! P0 源码 pin 模块的 CLI 适配器（kad-source / callback / secure-ident /
//! emule-queue / i64wire）。
//!
//! - 默认或 `check` / `simulate` 模式完全离线，只调用 `cr-ed2k` 的公开实现做
//!   编解码 / 状态机自检，输出真实构造帧长度与解析字段。
//! - `nodes` 真实读取本地 nodes.dat；`probe` / `probe-server` 才可能发包，
//!   且非本地（非 RFC1918、非回环）目标必须显式 `--public`，否则在发包前报错。
//! - 所有输出经 `module_json` 统一带 `evidence_valid_for_pass=false`：
//!   只记录真实观测与本地诊断，不判 pass、不报成功率/可达率、不外推公网普遍可用。
//! - 模块边界见 `docs/06-plan/ED2K-EMULE-GAP-CHECKLIST-2026-12-03.md` §0.1 / §P0。

use cr_core::Json;
use cr_ed2k::callback as cb;
use cr_ed2k::emule_queue as qmod;
use cr_ed2k::i64wire as iw;
use cr_ed2k::kad_source as kad;
use cr_ed2k::secure_ident as si;
use cr_ed2k::server as srv;
use cr_ed2k::stack as stack;
use cr_ed2k::wire as ewire;
use crate::compat::{has, module_json, opt};
use std::fmt;
use std::io::{Read, Seek, SeekFrom, Write};
use std::fs;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

const DEFAULT_TIMEOUT_MS: u64 = 3000;
const DEFAULT_SEED: u64 = 0x5eed_1234_5678_9abc;

// ---------------------------------------------------------------- helpers --

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn op_hex(op: u8) -> String {
    format!("0x{op:02x}")
}

fn ip_quad(bytes: &[u8; 4]) -> String {
    Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]).to_string()
}

fn ipv4_u32(ip: u32) -> String {
    Ipv4Addr::from(ip).to_string()
}

fn callback_hint_json(hint: Option<stack::CallbackConnectionHint>) -> Json {
    match hint {
        None => Json::Null,
        Some(h) => Json::obj(vec![
            ("kind", Json::s(h.kind)),
            ("ip", Json::s(h.ip.map(|v| ip_quad(&v)).unwrap_or_default())),
            ("port", Json::n(h.port as f64)),
            (
                "file_hash",
                Json::s(h.file_hash.map(|v| hex(&v)).unwrap_or_default()),
            ),
            (
                "identity",
                Json::s(h.identity.map(|v| hex(&v)).unwrap_or_default()),
            ),
            (
                "note",
                Json::s("连接提示只表示 callback 帧字段已解析；不等于 TryToConnect 成功或源可达"),
            ),
        ]),
    }
}

fn checked<T, E: fmt::Display>(label: &str, result: Result<T, E>) -> Result<T, String> {
    result.map_err(|e| format!("{label}: {e}"))
}

fn expect_rejected<T, E>(label: &str, result: Result<T, E>) -> Result<(), String> {
    if result.is_err() {
        Ok(())
    } else {
        Err(format!("{label}: 非法输入未被模块拒绝"))
    }
}

fn parse_id32(raw: &str) -> Result<[u8; 16], String> {
    if raw.len() != 32 {
        return Err(format!("ID 必须是 32 位十六进制: {raw}"));
    }
    checked("解析 32HEX ID", kad::id_from_hex(raw))
}

fn parse_hex_bytes(raw: &str) -> Result<Vec<u8>, String> {
    if raw.len() % 2 != 0 {
        return Err(format!("HEX 字节串长度必须为偶数: {raw}"));
    }
    (0..raw.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&raw[i..i + 2], 16)
            .map_err(|e| format!("非法 HEX 字节串 {raw}: {e}")))
        .collect()
}

fn parse_u64(raw: &str) -> Result<u64, String> {
    let text = raw.trim();
    let value = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16)
    } else {
        text.parse::<u64>()
    };
    value.map_err(|e| format!("非法整数 {raw}: {e}"))
}

fn parse_endpoint(raw: &str, flag: &str) -> Result<SocketAddrV4, String> {
    let (host, port) = raw
        .rsplit_once(':')
        .ok_or_else(|| format!("{flag} 需要 ip:port 形式: {raw}"))?;
    let ip: Ipv4Addr = host.parse().map_err(|e| format!("{flag} IP 非法: {e}"))?;
    let port: u16 = port.parse().map_err(|e| format!("{flag} 端口非法: {e}"))?;
    if port == 0 {
        return Err(format!("{flag} 端口不能为 0"));
    }
    Ok(SocketAddrV4::new(ip, port))
}

/// 本地 = 回环或 RFC1918；其余（含链路本地）都算非本地目标。
fn is_local(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_private()
}

/// 所有发包入口统一闸门：非本地目标没有 `--public` 时，在建立 socket 前报错。
fn gate_public(addr: SocketAddrV4, args: &[String]) -> Result<(), String> {
    if !is_local(*addr.ip()) && !has(args, "--public") {
        return Err(format!(
            "{addr} 是公网目标；联系时必须显式加 --public（本次未发包）"
        ));
    }
    Ok(())
}

fn timeout(args: &[String]) -> Result<Duration, String> {
    let ms = match opt(args, "--timeout-ms") {
        Some(raw) => parse_u64(raw)?,
        None => DEFAULT_TIMEOUT_MS,
    };
    if ms == 0 {
        return Err("--timeout-ms 必须大于 0".into());
    }
    Ok(Duration::from_millis(ms))
}

fn contact_json(c: &kad::Contact) -> Json {
    Json::obj(vec![
        ("id", Json::s(hex(&c.id))),
        ("ip", Json::s(ipv4_u32(c.ip))),
        ("udp_port", Json::n(c.udp_port as f64)),
        ("tcp_port", Json::n(c.tcp_port as f64)),
        ("version", Json::n(c.version as f64)),
        ("udp_key", Json::s(format!("0x{:08x}", c.udp_key.key))),
        ("udp_key_ip", Json::s(ipv4_u32(c.udp_key.ip))),
        ("ip_verified", Json::b(c.ip_verified)),
        ("bootstrap_contact", Json::b(c.bootstrap_contact)),
    ])
}

fn kad_event_json(event: &kad::KadEvent) -> Json {
    let mut pairs: Vec<(&str, Json)> = match event {
        kad::KadEvent::BootstrapRequest => vec![("event", Json::s("BootstrapRequest"))],
        kad::KadEvent::BootstrapResponse { sender, contacts } => vec![
            ("event", Json::s("BootstrapResponse")),
            ("sender_id", Json::s(hex(&sender.id))),
            ("contact_count", Json::n(contacts.len() as f64)),
        ],
        kad::KadEvent::FindValue(req) => vec![
            ("event", Json::s("FindValue")),
            ("search_type", Json::s(op_hex(req.search_type))),
            ("target", Json::s(hex(&req.target))),
        ],
        kad::KadEvent::NodeResponse { target, contacts } => vec![
            ("event", Json::s("NodeResponse")),
            ("target", Json::s(hex(target))),
            ("contact_count", Json::n(contacts.len() as f64)),
        ],
        kad::KadEvent::SourceSearchRequest(req) => vec![
            ("event", Json::s("SourceSearchRequest")),
            ("file_id", Json::s(hex(&req.file_id))),
            ("file_size", Json::n(req.file_size as f64)),
        ],
        kad::KadEvent::SourceSearchResponse(res) => vec![
            ("event", Json::s("SourceSearchResponse")),
            ("sender_id", Json::s(hex(&res.sender_id))),
            ("key_id", Json::s(hex(&res.key_id))),
            ("result_count", Json::n(res.results.len() as f64)),
        ],
        kad::KadEvent::PublishSourceRequest(pub_src) => vec![
            ("event", Json::s("PublishSourceRequest")),
            ("file_id", Json::s(hex(&pub_src.file_id))),
            ("source_id", Json::s(hex(&pub_src.source_id))),
            ("tag_count", Json::n(pub_src.tags.len() as f64)),
        ],
        kad::KadEvent::PublishAck(ack) => vec![
            ("event", Json::s("PublishAck")),
            ("file_id", Json::s(hex(&ack.file_id))),
            ("load", Json::n(ack.load as f64)),
            ("options", Json::s(format!("{:?}", ack.options))),
            ("requests_ack", Json::b(ack.requests_ack())),
        ],
        kad::KadEvent::PublishAckConfirmed => vec![("event", Json::s("PublishAckConfirmed"))],
        kad::KadEvent::FirewallResult(outcome) => vec![
            ("event", Json::s("FirewallResult")),
            ("outcome", Json::s(format!("{outcome:?}"))),
        ],
        kad::KadEvent::Ping => vec![("event", Json::s("Ping"))],
        kad::KadEvent::Pong(port) => vec![
            ("event", Json::s("Pong")),
            ("observed_port", Json::n(*port as f64)),
        ],
        kad::KadEvent::Hello => vec![("event", Json::s("Hello"))],
    };
    pairs.push(("decode_source", Json::s("KademliaNode::handle_packet")));
    Json::obj(pairs)
}

fn cb_response_json(packet: &ewire::Packet) -> Json {
    let mut pairs = vec![
        ("protocol", Json::s(op_hex(packet.protocol))),
        ("opcode", Json::s(op_hex(packet.opcode))),
        ("payload_len", Json::n(packet.payload.len() as f64)),
    ];
    let payload = &packet.payload;
    match packet.opcode {
        cb::OP_CALLBACKREQUEST => match cb::parse_callback_request(payload) {
            Ok(id) => pairs.push(("parsed_id", Json::s(format!("0x{id:08x}")))),
            Err(e) => pairs.push(("parse_error", Json::s(e.to_string()))),
        },
        cb::OP_CALLBACKREQUESTED => match cb::parse_callback_requested(payload) {
            Ok(v) => pairs.push((
                "parsed",
                Json::obj(vec![
                    ("ip", Json::s(ip_quad(&v.ip))),
                    ("port", Json::n(v.port as f64)),
                    ("extended", Json::b(v.is_extended())),
                    (
                        "crypt_options",
                        Json::s(v.crypt_options.map(op_hex).unwrap_or_else(|| "none".into())),
                    ),
                    (
                        "userhash",
                        Json::s(v.userhash.map(|h| hex(&h)).unwrap_or_default()),
                    ),
                ]),
            )),
            Err(e) => pairs.push(("parse_error", Json::s(e.to_string()))),
        },
        cb::OP_CALLBACK_FAIL => match cb::parse_callback_fail(payload) {
            Ok(()) => pairs.push(("parsed_empty", Json::b(true))),
            Err(e) => pairs.push(("parse_error", Json::s(e.to_string()))),
        },
        cb::OP_CALLBACK => match cb::parse_callback(payload) {
            Ok(v) => pairs.push((
                "parsed",
                Json::obj(vec![
                    ("check_hash", Json::s(hex(&v.check_hash))),
                    ("file_hash", Json::s(hex(&v.file_hash))),
                    ("ip", Json::s(ip_quad(&v.ip))),
                    ("tcp_port", Json::n(v.tcp_port as f64)),
                ]),
            )),
            Err(e) => pairs.push(("parse_error", Json::s(e.to_string()))),
        },
        cb::OP_REASKCALLBACKTCP => match cb::parse_reask_callback_tcp(payload) {
            Ok(v) => pairs.push((
                "parsed",
                Json::obj(vec![
                    ("dest_ip", Json::s(ip_quad(&v.dest_ip))),
                    ("dest_port", Json::n(v.dest_port as f64)),
                    ("file_hash", Json::s(hex(&v.file_hash))),
                    ("tail_len", Json::n(v.tail.len() as f64)),
                ]),
            )),
            Err(e) => pairs.push(("parse_error", Json::s(e.to_string()))),
        },
        cb::OP_REASKCALLBACKUDP => match cb::parse_reask_callback_udp(payload) {
            Ok(v) => pairs.push((
                "parsed",
                Json::obj(vec![
                    ("buddy_id", Json::s(hex(&v.buddy_id))),
                    ("file_hash", Json::s(hex(&v.file_hash))),
                    ("tail_len", Json::n(v.tail.len() as f64)),
                ]),
            )),
            Err(e) => pairs.push(("parse_error", Json::s(e.to_string()))),
        },
        cb::OP_DIRECTCALLBACKREQ => match cb::parse_direct_callback_req(payload) {
            Ok(v) => pairs.push((
                "parsed",
                Json::obj(vec![
                    ("tcp_port", Json::n(v.tcp_port as f64)),
                    ("userhash", Json::s(hex(&v.userhash))),
                    ("connect_options", Json::s(op_hex(v.connect_options))),
                    ("crypt_support", Json::b(v.crypt_support())),
                    ("crypt_request", Json::b(v.crypt_request())),
                    ("crypt_require", Json::b(v.crypt_require())),
                    ("direct_udp_callback", Json::b(v.direct_udp_callback())),
                ]),
            )),
            Err(e) => pairs.push(("parse_error", Json::s(e.to_string()))),
        },
        _ => pairs.push(("payload_prefix", Json::s(hex(&payload[..payload.len().min(64)])))),
    }
    Json::obj(pairs)
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

// ---------------------------------------------------------- P0-02 kad-source --

fn kad_check() -> Result<Json, String> {
    let file = [0x11u8; 16];
    let source = [0x22u8; 16];
    let self_id = [0u8; 16];
    let our_ip = 0x0a00_0001u32;
    let size = 5_368_709_120u64; // > u32::MAX，强制 TAGTYPE_UINT64

    // 0x44 publish source：构造器 -> 帧 -> 解析器 -> 字段对拍
    let tags = kad::source_tags(6, 4662, 4665, size, 0x81);
    let publish = kad::PublishSource::new(file, source, kad::KAD_VERSION, tags.clone());
    let frame = checked("构造 0x44", publish.build_packet())?;
    if frame.len() < 2
        || frame[0] != kad::OP_KADEMLIAHEADER
        || frame[1] != kad::KADEMLIA2_PUBLISH_SOURCE_REQ
    {
        return Err("0x44 帧头/操作码不符".into());
    }
    let parsed = checked("解析 0x44", kad::PublishSource::parse(&frame[2..], kad::KAD_VERSION))?;
    if parsed.file_id != file || parsed.source_id != source || parsed.tags != tags {
        return Err("0x44 解析字段与构造字段不一致".into());
    }
    let publish_json = Json::obj(vec![
        ("opcode", Json::s(op_hex(frame[1]))),
        ("frame_len", Json::n(frame.len() as f64)),
        ("tag_count", Json::n(tags.len() as f64)),
        (
            "file_size_tag_type",
            Json::s(op_hex(tags[1].value.type_byte())),
        ),
        ("roundtrip_matched", Json::b(true)),
    ]);

    // 0x4B publish response + 0x4C null ACK 的条件
    let response = kad::build_publish_response(&file, 42, Some(0x01));
    let ack = checked("解析 0x4B", kad::parse_publish_ack(&response[2..]))?;
    if ack.file_id != file
        || ack.load != 42
        || !ack.requests_ack()
        || !ack.should_send_ack(&kad::KadUdpKey::new(1, our_ip))
        || ack.should_send_ack(&kad::KadUdpKey::default())
    {
        return Err("0x4B/ACK 判定与源码规则不符".into());
    }
    let null_ack = kad::build_publish_res_ack();
    if null_ack != vec![kad::OP_KADEMLIAHEADER, kad::KADEMLIA2_PUBLISH_RES_ACK] {
        return Err("0x4C 帧不是两字节空帧".into());
    }
    let ack_json = Json::obj(vec![
        ("response_opcode", Json::s(op_hex(response[1]))),
        ("response_len", Json::n(response.len() as f64)),
        ("load", Json::n(ack.load as f64)),
        ("requests_ack", Json::b(ack.requests_ack())),
        ("ack_opcode", Json::s(op_hex(null_ack[1]))),
        ("ack_len", Json::n(null_ack.len() as f64)),
    ]);

    // 0x34 source search：u64 file size + 0x3B 分片结果
    let req = kad::SourceSearchRequest::new(file, size, kad::KAD_VERSION);
    let req_frame = checked("构造 0x34", req.build_packet())?;
    let req_parsed = checked(
        "解析 0x34",
        kad::SourceSearchRequest::parse(&req_frame[2..], kad::KAD_VERSION),
    )?;
    if req_parsed.file_id != file || req_parsed.file_size != size || req_frame[1] != kad::KADEMLIA2_SEARCH_SOURCE_REQ {
        return Err("0x34 解析字段与构造字段不一致".into());
    }
    let results = vec![
        kad::SourceResult::new(source, kad::source_tags(6, 4662, 4665, size, 0)),
        kad::SourceResult::new([0x33u8; 16], vec![kad::KadTag::u32(kad::TAG_SOURCEIP, 0x0a00_0002)]),
    ];
    let fragments = checked(
        "构造 0x3B 分片",
        kad::build_source_search_fragments(&source, &file, &results, 90),
    )?;
    if fragments.len() < 2 {
        return Err("90 字节上限下未产生多个 0x3B 分片".into());
    }
    let mut frag_lens = Vec::new();
    for fragment in &fragments {
        if fragment.len() > 90 {
            return Err("0x3B 分片超出 max_len".into());
        }
        let decoded = checked("解析 0x3B", kad::parse_source_search_response(&fragment[2..]))?;
        if decoded.results.len() > results.len() {
            return Err("0x3B 分片结果数异常".into());
        }
        frag_lens.push(fragment.len() as f64);
    }
    let search_json = Json::obj(vec![
        ("request_opcode", Json::s(op_hex(req_frame[1]))),
        ("request_len", Json::n(req_frame.len() as f64)),
        ("file_size", Json::n(size as f64)),
        ("result_opcode", Json::s(op_hex(fragments[0][1]))),
        ("fragment_count", Json::n(fragments.len() as f64)),
        ("fragment_lengths", Json::arr(frag_lens.into_iter().map(Json::n).collect())),
    ]);

    // nodes.dat v2 读写 + v3 bootstrap-only 解析
    let contacts = vec![
        kad::Contact::new(
            [0x44u8; 16], 0x0a00_0002, 4662, 4663, 10,
            kad::KadUdpKey::new(0x1122_3344, our_ip), true,
        ),
        kad::Contact::new(
            [0x55u8; 16], 0x0a00_0003, 4664, 4665, 8,
            kad::KadUdpKey::default(), false,
        ),
    ];
    let nodes_bytes = checked("写 nodes.dat", kad::write_nodes_dat(&contacts))?;
    let nodes = checked("读 nodes.dat", kad::read_nodes_dat(&nodes_bytes, &self_id, 0))?;
    if nodes.version != 2
        || nodes.contacts.len() != 2
        || nodes.contacts[0].id != contacts[0].id
        || nodes.contacts[0].udp_key != contacts[0].udp_key
        || !nodes.contacts[0].ip_verified
    {
        return Err("nodes.dat v2 往返解析字段不符".into());
    }
    let mut boot_writer = kad::Writer::new();
    boot_writer.u32(0);
    boot_writer.u32(3);
    boot_writer.u32(1);
    boot_writer.u32(1);
    for c in &contacts {
        boot_writer.id(&c.id);
        boot_writer.u32(c.ip);
        boot_writer.u16(c.udp_port);
        boot_writer.u16(c.tcp_port);
        boot_writer.u8(c.version);
    }
    let boot = checked(
        "解析 bootstrap nodes.dat",
        kad::read_nodes_dat(&boot_writer.into_vec(), &self_id, 0),
    )?;
    if boot.bootstrap.len() != 1 || !boot.bootstrap[0].bootstrap_contact || !boot.contacts.is_empty() {
        return Err("nodes.dat v3 bootstrap 解析字段不符".into());
    }
    let nodes_json = Json::obj(vec![
        ("v2_record_len", Json::n(34.0)),
        ("v2_file_len", Json::n(nodes_bytes.len() as f64)),
        ("v2_version", Json::n(nodes.version as f64)),
        ("v2_contact_count", Json::n(nodes.contacts.len() as f64)),
        ("v3_bootstrap_count", Json::n(boot.bootstrap.len() as f64)),
    ]);

    // routing：closest(K)、0x29 节点应答、UDP key 防劫持
    let mut table = kad::RoutingTable::new(self_id, our_ip);
    for c in &contacts {
        checked("加入路由表", table.add(c.clone(), 0, true))?;
    }
    let closest = table.closest(&file, 2);
    let node_frame = checked("构造 0x29", kad::build_node_response(&file, &closest))?;
    let (parsed_target, parsed_contacts) = checked(
        "解析 0x29",
        kad::parse_node_response(&node_frame[2..]),
    )?;
    if parsed_target != file || parsed_contacts.len() != closest.len() {
        return Err("0x29 节点应答解析不符".into());
    }
    let hijack = kad::Contact::new(
        contacts[0].id, 0x0a00_0009, 4662, 0, 10,
        kad::KadUdpKey::new(1, our_ip), false,
    );
    expect_rejected("UDP key 冲突联系人", table.add(hijack, 1, true))?;
    let routing_json = Json::obj(vec![
        ("routing_len", Json::n(table.len() as f64)),
        ("closest_k", Json::n(kad::K as f64)),
        ("node_response_opcode", Json::s(op_hex(node_frame[1]))),
        ("node_response_len", Json::n(node_frame.len() as f64)),
        ("parsed_contacts", Json::n(parsed_contacts.len() as f64)),
        ("key_conflict_rejected", Json::b(true)),
    ]);

    // firewall / UDP key 版本门槛（全部本地构造）
    let fw_req = checked(
        "构造 0x53",
        kad::build_firewalled_check_request(kad::KAD_VERSION, 4665, &[0x66u8; 16], 3),
    )?;
    let legacy_fw = checked(
        "构造 0x50",
        kad::build_firewalled_check_request(5, 4665, &[0x66u8; 16], 3),
    )?;
    if fw_req[1] != kad::KADEMLIA_FIREWALLED2_REQ || legacy_fw[1] != kad::KADEMLIA_FIREWALLED_REQ {
        return Err("firewall check 操作码版本选择不符".into());
    }
    let probe = kad::build_firewall_udp_probe(0, 4665);
    let (code, port) = checked("解析 0x62", kad::parse_firewall_udp_probe(&probe[2..]))?;
    if code != 0 || port != 4665 {
        return Err("0x62 探测字段不符".into());
    }
    let old_policy = kad::UdpKeyPolicy::for_version(5);
    let new_policy = kad::UdpKeyPolicy::for_version(kad::KAD_VERSION);
    if old_policy.use_key || !new_policy.use_key {
        return Err("UDP key 版本门槛不符".into());
    }
    let firewall_json = Json::obj(vec![
        ("check_opcode", Json::s(op_hex(fw_req[1]))),
        ("legacy_check_opcode", Json::s(op_hex(legacy_fw[1]))),
        ("probe_opcode", Json::s(op_hex(probe[1]))),
        ("probe_error_code", Json::n(code as f64)),
        ("probe_incoming_port", Json::n(port as f64)),
        ("udp_key_enabled_v6", Json::b(new_policy.use_key)),
    ]);

    Ok(module_json(
        "kad-source",
        "P0-02",
        "check",
        vec![
            ("source", Json::s("本地源码 pin 模块编解码/路由自检，未联系任何 KAD 节点")),
            ("publish", publish_json),
            ("publish_ack", ack_json),
            ("source_search", search_json),
            ("nodes_dat", nodes_json),
            ("routing", routing_json),
            ("firewall", firewall_json),
        ],
    ))
}

fn kad_nodes(args: &[String]) -> Result<Json, String> {
    let path = opt(args, "--file")
        .ok_or_else(|| "用法: coldrevive-ed2k compat kad-source nodes --file <path> [--self-id 32HEX]".to_string())?;
    let bytes = fs::read(path).map_err(|e| format!("读取 {path} 失败: {e}"))?;
    let self_id = match opt(args, "--self-id") {
        Some(raw) => parse_id32(raw)?,
        None => [0u8; 16],
    };
    let parsed = checked("解析 nodes.dat", kad::read_nodes_dat(&bytes, &self_id, 0))?;
    let contacts: Vec<Json> = parsed.contacts.iter().map(contact_json).collect();
    let bootstrap: Vec<Json> = parsed.bootstrap.iter().map(contact_json).collect();
    Ok(module_json(
        "kad-source",
        "P0-02",
        "nodes",
        vec![
            ("source", Json::s("真实读取本地 nodes.dat 并按源码格式解析；未联系任何节点")),
            ("file", Json::s(path)),
            ("file_len", Json::n(bytes.len() as f64)),
            ("version", Json::n(parsed.version as f64)),
            ("contact_count", Json::n(contacts.len() as f64)),
            ("bootstrap_count", Json::n(bootstrap.len() as f64)),
            ("contacts", Json::arr(contacts)),
            ("bootstrap", Json::arr(bootstrap)),
        ],
    ))
}

fn kad_probe(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--bootstrap")
        .ok_or_else(|| "用法: coldrevive-ed2k compat kad-source probe --bootstrap ip:port [--public] [--target 32HEX] [--timeout-ms N]".to_string())?;
    let addr = parse_endpoint(raw, "--bootstrap")?;
    gate_public(addr, args)?;
    let read_timeout = timeout(args)?;
    let target = match opt(args, "--target") {
        Some(v) => parse_id32(v)?,
        None => [0x55u8; 16],
    };
    let contact_id = [0x66u8; 16];
    let self_id = [0u8; 16];

    // 真实帧由源码 pin 模块构造：0x21 FIND_VALUE，应答交给模块 dispatcher 解析。
    let request = kad::FindValueRequest::value(target, contact_id);
    let frame = checked("构造 0x21 挑战帧", request.build_packet())?;
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("绑定 UDP socket 失败: {e}"))?;
    socket
        .set_read_timeout(Some(read_timeout))
        .map_err(|e| format!("设置 UDP 超时失败: {e}"))?;
    socket
        .send_to(&frame, addr)
        .map_err(|e| format!("发送 0x21 到 {addr} 失败: {e}"))?;

    let mut buf = [0u8; 4096];
    let mut response_pairs: Vec<(&str, Json)> = Vec::new();
    let mut got = false;
    for _ in 0..16 {
        match socket.recv_from(&mut buf) {
            Ok((n, src)) if src == SocketAddr::V4(addr) => {
                response_pairs.push(("received", Json::b(true)));
                response_pairs.push(("from", Json::s(src.to_string())));
                response_pairs.push(("len", Json::n(n as f64)));
                response_pairs.push(("frame_hex", Json::s(hex(&buf[..n.min(256)]))));
                if n >= 2 && buf[0] == kad::OP_KADEMLIAHEADER {
                    response_pairs.push(("header", Json::s(op_hex(buf[0]))));
                    response_pairs.push(("opcode", Json::s(op_hex(buf[1]))));
                    let from_ip = u32::from(*addr.ip());
                    let mut node = kad::KademliaNode::new(self_id, from_ip, 0, 0);
                    match node.handle_packet(
                        &buf[..n],
                        from_ip,
                        addr.port(),
                        &kad::KadUdpKey::default(),
                    ) {
                        Ok(event) => {
                            response_pairs.push(("decoded", kad_event_json(&event)));
                        }
                        Err(e) => response_pairs.push(("parse_error", Json::s(e.to_string()))),
                    }
                } else {
                    response_pairs.push(("unexpected_header", Json::s(hex(&buf[..n.min(2)]))));
                }
                got = true;
                break;
            }
            Ok(_) => continue, // 忽略其他来源的数据报
            Err(e) => {
                response_pairs.push(("received", Json::b(false)));
                response_pairs.push(("recv_error", Json::s(e.to_string())));
                break;
            }
        }
    }
    if !got && response_pairs.is_empty() {
        response_pairs.push(("received", Json::b(false)));
        response_pairs.push(("recv_error", Json::s("未收到来自目标的数据报")));
    }
    let response = Json::obj(response_pairs);
    Ok(module_json(
        "kad-source",
        "P0-02",
        "probe",
        vec![
            (
                "source",
                Json::s("本地构造真实 KAD UDP 帧并记录原始应答；不判连通性、ACK 或可检索性"),
            ),
            ("bootstrap", Json::s(raw)),
            ("public_target_contacted", Json::b(!is_local(*addr.ip()))),
            ("explicit_public_flag", Json::b(has(args, "--public"))),
            ("challenge_opcode", Json::s(op_hex(frame[1]))),
            ("challenge_frame_len", Json::n(frame.len() as f64)),
            ("challenge_frame_hex", Json::s(hex(&frame))),
            ("target", Json::s(hex(&target))),
            ("response", response),
        ],
    ))
}

/// 从固定 UDP 端口 bootstrap，并对目标 KAD 节点发来的 firewall check
/// (`0x50/0x53`) 回 `0x62` 探针，帮助真 aMule/eMule 把自己判为 UDP open。
/// 只记录真实收到/发出的帧，不声称 KAD 联通或功能 pass。
fn kad_firewall_assist(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--bootstrap")
        .ok_or_else(|| "用法: coldrevive-ed2k compat kad-source firewall-assist --bootstrap ip:port --bind-port N [--public] [--timeout-ms N]".to_string())?;
    let addr = parse_endpoint(raw, "--bootstrap")?;
    gate_public(addr, args)?;
    let bind_port: u16 = opt(args, "--bind-port")
        .ok_or("--bind-port 缺端口号")?
        .parse().map_err(|e| format!("--bind-port 非法: {e}"))?;
    if bind_port == 0 {
        return Err("--bind-port 必须非零".into());
    }
    let budget = timeout(args)?.min(Duration::from_secs(60));
    let sock = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, bind_port))
        .map_err(|e| format!("绑定 UDP {bind_port}: {e}"))?;
    sock.set_read_timeout(Some(Duration::from_millis(250)))
        .map_err(|e| format!("设置 UDP 超时: {e}"))?;
    let boot = [0xe4u8, 0x01u8];
    sock.send_to(&boot, addr)
        .map_err(|e| format!("发送 BOOTSTRAP_REQ: {e}"))?;

    let mut events = Vec::new();
    let mut probe_sent = 0u64;
    let started = Instant::now();
    while started.elapsed() < budget {
        let mut buf = [0u8; 4096];
        match sock.recv_from(&mut buf) {
            Ok((n, peer)) => {
                let opcode = buf.get(1).copied().map(op_hex).unwrap_or_default();
                let mut rec = vec![
                    ("from", Json::s(&peer.to_string())),
                    ("len", Json::n(n as f64)),
                    ("opcode", Json::s(&opcode)),
                    ("hex_head", Json::s(&hex(&buf[..n.min(12)]))),
                ];
                match buf.get(1).copied() {
                    Some(kad::KADEMLIA_FIREWALLED_REQ) | Some(kad::KADEMLIA_FIREWALLED2_REQ)
                        if n >= 4 =>
                    {
                        let port = u16::from_le_bytes([buf[2], buf[3]]);
                        let probe = kad::build_firewall_udp_probe(0, port);
                        sock.send_to(&probe, peer)
                            .map_err(|e| format!("发送 0x62 探针: {e}"))?;
                        probe_sent += 1;
                        rec.push(("check_port", Json::n(port as f64)));
                        rec.push(("probe_sent", Json::b(true)));
                    }
                    _ => rec.push(("probe_sent", Json::b(false))),
                }
                events.push(Json::obj(rec));
            }
            Err(e) if matches!(e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => {
                events.push(Json::obj(vec![("read_error", Json::s(&e.to_string()))]));
                break;
            }
        }
    }
    Ok(module_json("kad-source", "P0-02", "firewall-assist", vec![
        ("target", Json::s(raw)),
        ("bind_port", Json::n(bind_port as f64)),
        ("public_target_contacted", Json::b(!is_local(*addr.ip()))),
        ("explicit_public_flag", Json::b(has(args, "--public"))),
        ("elapsed_ms", Json::n(started.elapsed().as_millis() as f64)),
        ("probe_sent", Json::n(probe_sent as f64)),
        ("events", Json::arr(events)),
        ("boundary_note", Json::s("回 0x62 只说明收到了 firewall check；不等于 KAD 发布/检索闭环或 pass")),
    ]))
}

pub fn run_kad_source(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => kad_check(),
        Some("nodes") => kad_nodes(args),
        Some("probe") => kad_probe(args),
        Some("firewall-assist") => kad_firewall_assist(args),
        Some(other) => Err(format!(
            "未知 kad-source 子命令 {other}；可用: check | nodes --file <path> | probe --bootstrap ip:port [--public] | firewall-assist --bootstrap ip:port --bind-port N [--public]"
        )),
    }
}

// ------------------------------------------------------------ P0-03 callback --

fn callback_check() -> Result<Json, String> {
    let low_id = 0x00be_ef01u32;
    let high_id = cb::LOW_ID_LIMIT;
    if !cb::is_low_id(low_id) || cb::is_low_id(high_id) {
        return Err("低 ID 边界判定与 HasLowID() 不符".into());
    }

    // 0x1C: 4 字节 hybrid ID
    let req_body = cb::build_callback_request(low_id);
    let req_frame = cb::frame(cb::OP_CALLBACKREQUEST, &req_body);
    if req_body.len() != 4 || req_frame[0] != cb::OP_CALLBACKREQUEST {
        return Err("0x1C 帧长度/操作码不符".into());
    }
    if checked("解析 0x1C", cb::parse_callback_request(&req_body))? != low_id {
        return Err("0x1C 解析 ID 与构造值不符".into());
    }
    expect_rejected("0x1C 截断", cb::parse_callback_request(&req_body[..3]))?;

    // 0x35: 6 字节 legacy 与 23 字节 extended
    let ip = [192, 168, 1, 2];
    let port = 4662u16;
    let hash = [0x10u8; 16];
    let options = cb::CRYPT_SUPPORT | cb::CRYPT_REQUEST | cb::CRYPT_REQUIRE;
    let legacy = checked(
        "构造 0x35 legacy",
        cb::build_callback_requested(ip, port, None, None),
    )?;
    let extended = checked(
        "构造 0x35 extended",
        cb::build_callback_requested(ip, port, Some(options), Some(hash)),
    )?;
    let legacy_parsed = checked("解析 0x35 legacy", cb::parse_callback_requested(&legacy))?;
    let extended_parsed = checked("解析 0x35 extended", cb::parse_callback_requested(&extended))?;
    if legacy.len() != cb::CALLBACK_REQUESTED_LEGACY_LEN
        || extended.len() != cb::CALLBACK_REQUESTED_EXTENDED_LEN
        || legacy_parsed.is_extended()
        || !extended_parsed.is_extended()
        || extended_parsed.crypt_options != Some(options)
        || extended_parsed.userhash != Some(hash)
        || extended_parsed.port != port
    {
        return Err("0x35 两种形态字段不符".into());
    }
    expect_rejected(
        "0x35 半扩展构造",
        cb::build_callback_requested(ip, port, Some(options), None),
    )?;
    expect_rejected(
        "0x35 截断扩展帧",
        cb::parse_callback_requested(&extended[..22]),
    )?;
    expect_rejected("0x35 尾部冗余", cb::parse_callback_requested(&[0u8; 24]))?;

    // 0x36: 空载荷
    if cb::frame(cb::OP_CALLBACK_FAIL, &[])[0] != cb::OP_CALLBACK_FAIL
        || checked("解析 0x36", cb::parse_callback_fail(&[])).is_err()
    {
        return Err("0x36 空帧不符".into());
    }
    expect_rejected("0x36 非空载荷", cb::parse_callback_fail(&[0]))?;

    // 0x99: 38 字节回调帧 + check_hash XOR 0xFF 绑定
    let check_hash = [0xa0u8; 16];
    let file_hash = [0xb0u8; 16];
    let remote_ip = [203, 0, 113, 5];
    let remote_port = 4712u16;
    let body = cb::build_callback(&check_hash, &file_hash, remote_ip, remote_port);
    let frame = cb::frame(cb::OP_CALLBACK, &body);
    let parsed_cb = checked("解析 0x99", cb::parse_callback(&body))?;
    let kad_id = [0x5fu8; 16]; // 0xA0 ^ 0xFF
    if body.len() != cb::CALLBACK_BODY_LEN
        || frame[0] != cb::OP_CALLBACK
        || parsed_cb.ip != remote_ip
        || parsed_cb.tcp_port != remote_port
        || !cb::check_hash_matches_kad_id(&parsed_cb.check_hash, &kad_id)
        || cb::check_hash_matches_kad_id(&parsed_cb.check_hash, &check_hash)
    {
        return Err("0x99 字段或 XOR 校验不符".into());
    }
    expect_rejected("0x99 截断", cb::parse_callback(&body[..37]))?;

    // 0x9A / 0x94 / 0x95 全帧构造与解析
    let tcp_tail = [0x01u8, 0x02];
    let udp_tail = [0x00u8, 0x10, 0x02, 0x00];
    let reask_tcp = cb::build_reask_callback_tcp(remote_ip, remote_port, &file_hash, &tcp_tail);
    let reask_udp = cb::build_reask_callback_udp(&check_hash, &file_hash, &udp_tail);
    let parsed_tcp = checked("解析 0x9A", cb::parse_reask_callback_tcp(&reask_tcp))?;
    let parsed_udp = checked("解析 0x94", cb::parse_reask_callback_udp(&reask_udp))?;
    if parsed_tcp.dest_ip != remote_ip
        || parsed_tcp.dest_port != remote_port
        || parsed_tcp.file_hash != file_hash
        || parsed_tcp.tail != tcp_tail
        || parsed_udp.buddy_id != check_hash
        || parsed_udp.file_hash != file_hash
        || parsed_udp.tail != udp_tail
    {
        return Err("0x9A/0x94 字段不符".into());
    }
    expect_rejected("0x9A 截断", cb::parse_reask_callback_tcp(&reask_tcp[..21]))?;
    expect_rejected("0x94 截断", cb::parse_reask_callback_udp(&reask_udp[..31]))?;

    let userhash = [0x77u8; 16];
    let direct_opts = options | cb::DIRECT_UDP_CALLBACK;
    let direct = cb::build_direct_callback_req(remote_port, &userhash, direct_opts);
    let parsed_direct = checked("解析 0x95", cb::parse_direct_callback_req(&direct))?;
    if direct.len() != cb::DIRECT_CALLBACK_REQ_LEN
        || parsed_direct.tcp_port != remote_port
        || parsed_direct.userhash != userhash
        || parsed_direct.connect_options != direct_opts
        || !parsed_direct.crypt_support()
        || !parsed_direct.crypt_request()
        || !parsed_direct.crypt_require()
        || !parsed_direct.direct_udp_callback()
    {
        return Err("0x95 字段或 crypt options 不符".into());
    }
    expect_rejected("0x95 长度不符", cb::parse_direct_callback_req(&[0u8; 20]))?;

    let ops = vec![
        cb::OP_CALLBACKREQUEST,
        cb::OP_CALLBACKREQUESTED,
        cb::OP_CALLBACK_FAIL,
        cb::OP_CALLBACK,
        cb::OP_REASKCALLBACKTCP,
        cb::OP_REASKCALLBACKUDP,
        cb::OP_DIRECTCALLBACKREQ,
    ];
    Ok(module_json(
        "callback",
        "P0-03",
        "check",
        vec![
            ("source", Json::s("本地全帧构造/解析自检；未接入连接状态机，未联系任何 server")),
            ("opcodes", Json::arr(ops.into_iter().map(op_hex).map(Json::s).collect())),
            ("low_id_boundary", Json::s(format!("0x{:08x}", cb::LOW_ID_LIMIT))),
            ("request_id_is_low_id", Json::b(cb::is_low_id(low_id))),
            ("request_len", Json::n(req_frame.len() as f64)),
            ("requested_legacy_len", Json::n(legacy.len() as f64)),
            ("requested_extended_len", Json::n(extended.len() as f64)),
            ("crypt_options", Json::s(op_hex(options))),
            ("callback_len", Json::n(frame.len() as f64)),
            ("check_hash_xor_kad_id", Json::b(true)),
            ("reask_tcp_len", Json::n(reask_tcp.len() as f64)),
            ("reask_udp_len", Json::n(reask_udp.len() as f64)),
            ("direct_req_len", Json::n(direct.len() as f64)),
            ("tail_fields_are_opaque", Json::b(true)),
        ],
    ))
}

fn callback_probe_server(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--host")
        .ok_or_else(|| "用法: coldrevive-ed2k compat callback probe-server --host ip:port --low-id N [--login] [--public] [--timeout-ms N] [--max-responses N]".to_string())?;
    let addr = parse_endpoint(raw, "--host")?;
    gate_public(addr, args)?;
    let read_timeout = timeout(args)?;
    let explicit_low_id = opt(args, "--low-id");
    let max_responses = match opt(args, "--max-responses") {
        Some(v) => v.parse::<usize>().map_err(|e| format!("--max-responses 非法: {e}"))?,
        None => 3,
    };
    if max_responses == 0 || max_responses > 16 {
        return Err("--max-responses 必须在 1..=16".into());
    }

    let mut stream = TcpStream::connect_timeout(&SocketAddr::V4(addr), read_timeout)
        .map_err(|e| format!("连接 {addr} 失败: {e}"))?;
    stream
        .set_read_timeout(Some(read_timeout))
        .map_err(|e| format!("设置 TCP 超时失败: {e}"))?;
    stream
        .set_write_timeout(Some(read_timeout))
        .map_err(|e| format!("设置 TCP 写超时失败: {e}"))?;

    // 可选的真实 server 登录：先拿 0x40 IDCHANGE，再发 0x1C。
    // 不登录时沿用旧的直发模式（对 eMule client 监听口只会得到空观测）。
    let mut login_json = Json::Null;
    let mut assigned_low_id: Option<u32> = None;
    if has(args, "--login") {
        let user_hash = match opt(args, "--user-hash") {
            Some(v) => parse_id32(v)?,
            None => [0x42; 16],
        };
        let tcp_port: u16 = match opt(args, "--tcp-port") {
            Some(v) => v.parse().map_err(|e| format!("--tcp-port 非法: {e}"))?,
            None => 4662,
        };
        let nick = opt(args, "--nick").unwrap_or("cr-callback-probe");
        let hello = srv::ServerHello::new(user_hash, 0, tcp_port, nick);
        let login_frame = srv::login_frame(&hello)?;
        stream.write_all(&login_frame)
            .map_err(|e| format!("发送 OP_LOGINREQUEST: {e}"))?;
        let mut seen = Vec::new();
        let mut id_change = Json::Null;
        let mut login_error = String::new();
        for _ in 0..12 {
            match srv::read_frame(&mut stream) {
                Ok(f) => {
                    seen.push(op_hex(f.opcode));
                    if f.opcode == srv::OP_IDCHANGE {
                        match srv::parse_id_change(&f.payload) {
                            Ok(id) => {
                                assigned_low_id = Some(id.client_id);
                                id_change = Json::obj(vec![
                                    ("client_id", Json::s(format!("0x{:08x}", id.client_id))),
                                    ("high_id", Json::b(id.is_high_id())),
                                    ("server_flags", Json::s(id.server_flags
                                        .map(|v| format!("0x{v:08x}"))
                                        .unwrap_or_default())),
                                    ("client_ip", Json::s(id.client_ip_octets()
                                        .map(|ip| ip_quad(&ip))
                                        .unwrap_or_default())),
                                    ("raw_len", Json::n(id.raw_len as f64)),
                                ]);
                                break;
                            }
                            Err(e) => {
                                login_error = format!("解析 OP_IDCHANGE: {e}");
                                break;
                            }
                        }
                    }
                }
                Err(e) => {
                    login_error = format!("登录应答读取停止: {e}");
                    break;
                }
            }
        }
        login_json = Json::obj(vec![
            ("enabled", Json::b(true)),
            ("login_frame_len", Json::n(login_frame.len() as f64)),
            ("frames_seen", Json::arr(seen.into_iter().map(Json::s).collect())),
            ("id_change", id_change),
            ("error", Json::s(&login_error)),
        ]);
    }

    let low_id = match explicit_low_id {
        Some(v) => {
            let n = parse_u64(v)?;
            u32::try_from(n).map_err(|_| format!("--low-id 超出 u32: {v}"))?
        }
        None if has(args, "--login") => assigned_low_id
            .ok_or("--login 已开启但未从 OP_IDCHANGE 取得 server 分配的 client ID")?,
        None => 0x00be_ef01u32,
    };
    let mut controller = stack::CallbackController::new(low_id);
    let body = controller.request_payload();
    let sent_frame = ewire::frame(ewire::PROT_EDONKEY, cb::OP_CALLBACKREQUEST, &body);
    ewire::send_packet(&mut stream, ewire::PROT_EDONKEY, cb::OP_CALLBACKREQUEST, &body)?;

    let mut pending = Vec::new();
    let mut responses = Vec::new();
    let mut callback_events = Vec::new();
    let mut read_error = None;
    for _ in 0..max_responses {
        match ewire::read_packet_pending(&mut stream, &mut pending) {
            Ok(packet) => {
                let event = match controller.observe(&packet) {
                    Ok(e) => Json::s(&format!("{e:?}")),
                    Err(e) => {
                        read_error = Some(format!("CallbackController: {e}"));
                        break;
                    }
                };
                callback_events.push(event);
                responses.push(cb_response_json(&packet));
            }
            Err(e) => {
                read_error = Some(e);
                break;
            }
        }
    }
    let connection_hint = callback_hint_json(controller.connection_hint());

    let mut pairs = vec![
        (
            "source",
            Json::s("真实 TCP 发送 0x1C 并记录原始应答 opcode/解析字段；不声称 callback 成功"),
        ),
        ("host", Json::s(raw)),
        ("public_target_contacted", Json::b(!is_local(*addr.ip()))),
        ("explicit_public_flag", Json::b(has(args, "--public"))),
        ("login", login_json),
        ("sent_opcode", Json::s(op_hex(cb::OP_CALLBACKREQUEST))),
        ("sent_frame_len", Json::n(sent_frame.len() as f64)),
        ("sent_frame_hex", Json::s(hex(&sent_frame))),
        ("low_id", Json::s(format!("0x{low_id:08x}"))),
        ("request_id_is_low_id", Json::b(cb::is_low_id(low_id))),
        ("response_count", Json::n(responses.len() as f64)),
        ("responses", Json::arr(responses)),
        ("callback_events", Json::arr(callback_events)),
        ("connection_hint", connection_hint),
        (
            "controller_state",
            Json::s(&format!("{:?}", controller.state())),
        ),
    ];
    if let Some(e) = read_error {
        pairs.push(("read_stopped", Json::s(e)));
    }
    Ok(module_json("callback", "P0-03", "probe-server", pairs))
}

/// `0x94 REASKCALLBACKUDP` 的真实 socket 探针：本机 UDP/TCP 绑定同一端口，
/// 向目标发 buddy reask；若目标是真 eMule 且把我方视作已验证 buddy，它会把
/// 观察到的源 IP/port 写回包体并以 TCP `0x9A` 回连同一端口。只记录观测，
/// 不声称 callback 成功、不判 pass。
fn callback_reask_probe(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--target")
        .ok_or_else(|| "用法: coldrevive-ed2k compat callback reask-probe --target ip:port --buddy-id 32HEX --file-hash 32HEX --bind-port N [--tail-hex HEX] [--public] [--timeout-ms N]".to_string())?;
    let addr = parse_endpoint(raw, "--target")?;
    gate_public(addr, args)?;
    let budget = timeout(args)?;
    let buddy_id = parse_id32(opt(args, "--buddy-id")
        .ok_or("--buddy-id 缺 32HEX（对端 KadID / buddy ID）")?)?;
    let file_hash = parse_id32(opt(args, "--file-hash")
        .ok_or("--file-hash 缺 32HEX")?)?;
    let bind_port: u16 = opt(args, "--bind-port")
        .ok_or("--bind-port 缺端口号")?
        .parse().map_err(|e| format!("--bind-port 非法: {e}"))?;
    if bind_port == 0 {
        return Err("--bind-port 必须非零：eMule 用 UDP 源端口回连 TCP".into());
    }
    let tail = match opt(args, "--tail-hex") {
        Some(v) => parse_hex_bytes(v)?,
        None => Vec::new(),
    };

    let payload = cb::build_reask_callback_udp(&buddy_id, &file_hash, &tail);
    // eMule 0.60d Packets.cpp::GetUDPHeader: [0xC5, opcode] + payload (no length).
    // The old 0xE3+len32 framing was a TCP header and could not be parsed by
    // CClientUDPSocket::OnReceive.
    let frame = ewire::udp_frame(ewire::PROT_EMULE, cb::OP_REASKCALLBACKUDP, &payload);
    let bind_addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, bind_port);
    let udp = UdpSocket::bind(bind_addr)
        .map_err(|e| format!("绑定 UDP {bind_port}: {e}"))?;
    let listener = TcpListener::bind(bind_addr)
        .map_err(|e| format!("绑定 TCP {bind_port}: {e}"))?;
    listener.set_nonblocking(true)
        .map_err(|e| format!("设置 TCP 非阻塞: {e}"))?;
    udp.send_to(&frame, addr)
        .map_err(|e| format!("发送 0x94 到 {addr}: {e}"))?;
    let sent_at = Instant::now();

    let mut tcp_callback = Json::Null;
    let mut tcp_peer = String::new();
    let mut tcp_error = String::new();
    let mut udp_replies = Vec::new();
    udp.set_nonblocking(true)
        .map_err(|e| format!("设置 UDP 非阻塞: {e}"))?;
    while sent_at.elapsed() < budget {
        if tcp_callback == Json::Null {
            match listener.accept() {
                Ok((mut stream, peer)) => {
                    tcp_peer = peer.to_string();
                    stream.set_read_timeout(Some(budget))
                        .map_err(|e| format!("设置回连 TCP 超时: {e}"))?;
                    match ewire::read_packet(&mut stream) {
                        Ok(pkt) => {
                            tcp_callback = reask_tcp_json(&pkt);
                        }
                        Err(e) => {
                            tcp_error = format!("回连 TCP 首包读取失败: {e}");
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => {
                    tcp_error = format!("accept 失败: {e}");
                    break;
                }
            }
        }
        let mut buf = [0u8; 4096];
        match udp.recv_from(&mut buf) {
            Ok((n, peer)) => {
                let head = buf[..n.min(8)].to_vec();
                udp_replies.push(Json::obj(vec![
                    ("from", Json::s(&peer.to_string())),
                    ("len", Json::n(n as f64)),
                    ("opcode", Json::s(buf.get(1).map(|o| op_hex(*o)).unwrap_or_default())),
                    ("hex_head", Json::s(&hex(&head))),
                ]));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => {
                tcp_error.push_str(&format!(" UDP 读取停止: {e}"));
                break;
            }
        }
        if tcp_callback != Json::Null && !tcp_error.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    Ok(module_json("callback", "P0-03", "reask-probe", vec![
        ("source", Json::s("真实 UDP 0x94 + TCP 0x9A 回连观测；无回连即如实记录，不判 callback 成功")),
        ("target", Json::s(raw)),
        ("public_target_contacted", Json::b(!is_local(*addr.ip()))),
        ("explicit_public_flag", Json::b(has(args, "--public"))),
        ("buddy_id", Json::s(&hex(&buddy_id))),
        ("file_hash", Json::s(&hex(&file_hash))),
        ("payload_len", Json::n(payload.len() as f64)),
        ("tail_len", Json::n(tail.len() as f64)),
        ("sent_opcode", Json::s(op_hex(cb::OP_REASKCALLBACKUDP))),
        ("sent_frame_len", Json::n(frame.len() as f64)),
        ("sent_frame_hex", Json::s(&hex(&frame))),
        ("bind_port", Json::n(bind_port as f64)),
        ("elapsed_ms", Json::n(sent_at.elapsed().as_millis() as f64)),
        ("tcp_peer", Json::s(&tcp_peer)),
        ("tcp_callback", tcp_callback),
        ("udp_replies", Json::arr(udp_replies)),
        ("read_stopped", Json::s(&tcp_error)),
        ("boundary_note", Json::s(concat!(
            "eMule 只在把发送方当作已验证 buddy 时才会把 0x94 转成 0x9A 回连；",
            "无应答可能是未建立 buddy 关系或非 firewalled，不等于模块失败。"))),
    ]))
}

fn reask_tcp_json(pkt: &ewire::Packet) -> Json {
    let mut pairs = vec![
        ("protocol", Json::s(op_hex(pkt.protocol))),
        ("opcode", Json::s(op_hex(pkt.opcode))),
        ("payload_len", Json::n(pkt.payload.len() as f64)),
        ("payload_hex_head", Json::s(&hex(&pkt.payload[..pkt.payload.len().min(16)]))),
    ];
    if pkt.opcode == cb::OP_REASKCALLBACKTCP {
        match cb::parse_reask_callback_tcp(&pkt.payload) {
            Ok(r) => {
                pairs.push(("dest_ip", Json::s(&ip_quad(&r.dest_ip))));
                pairs.push(("dest_port", Json::n(r.dest_port as f64)));
                pairs.push(("file_hash", Json::s(&hex(&r.file_hash))));
                pairs.push(("tail_len", Json::n(r.tail.len() as f64)));
                pairs.push(("parse_ok", Json::b(true)));
            }
            Err(e) => {
                pairs.push(("parse_error", Json::s(&e.to_string())));
                pairs.push(("parse_ok", Json::b(false)));
            }
        }
    } else {
        pairs.push(("parse_ok", Json::b(false)));
        pairs.push(("parse_error", Json::s("回连首包不是 0x9A")));
    }
    Json::obj(pairs)
}

/// 本机真实 TCP harness：fake server 回 `0x35`/`0x36`，客户端用
/// `CallbackSession` 走一遍 `0x1C → opcode → on_frame` 状态迁移。
/// 这是回环状态机证据，不是 eMule 真机闭环，不判 pass。
fn callback_probe_harness(args: &[String]) -> Result<Json, String> {
    let low_id = match opt(args, "--low-id") {
        Some(v) => {
            let n = parse_u64(v)?;
            u32::try_from(n).map_err(|_| format!("--low-id 超出 u32: {v}"))?
        }
        None => 0x010203u32,
    };
    let mode = opt(args, "--mode").unwrap_or("extended");
    if !matches!(mode, "extended" | "legacy" | "fail") {
        return Err("--mode 只能是 extended|legacy|fail".into());
    }
    let budget = timeout(args)?;
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| format!("绑定回环 TCP: {e}"))?;
    let listen_addr = listener.local_addr()
        .map_err(|e| format!("读取回环地址: {e}"))?;

    let mode_owned = mode.to_string();
    let server = thread::spawn(move || -> Result<Vec<u8>, String> {
        let (mut stream, peer) = listener.accept()
            .map_err(|e| format!("harness accept: {e}"))?;
        stream.set_read_timeout(Some(budget))
            .map_err(|e| format!("harness 读超时: {e}"))?;
        let request = ewire::read_packet(&mut stream)
            .map_err(|e| format!("harness 读取 0x1C: {e}"))?;
        if request.opcode != cb::OP_CALLBACKREQUEST {
            return Err(format!("harness 期望 0x1C，收到 {}", op_hex(request.opcode)));
        }
        let (opcode, payload) = match mode_owned.as_str() {
            "fail" => (cb::OP_CALLBACK_FAIL, Vec::new()),
            "legacy" => (
                cb::OP_CALLBACKREQUESTED,
                cb::build_callback_requested([127, 0, 0, 1], 4662, None, None)
                    .map_err(|e| e.to_string())?,
            ),
            _ => (
                cb::OP_CALLBACKREQUESTED,
                cb::build_callback_requested(
                    [127, 0, 0, 1],
                    4662,
                    Some(cb::CRYPT_SUPPORT),
                    Some([0x42; 16]),
                ).map_err(|e| e.to_string())?,
            ),
        };
        ewire::send_packet(&mut stream, ewire::PROT_EDONKEY, opcode, &payload)
            .map_err(|e| format!("harness 发送 opcode: {e}"))?;
        let _ = peer;
        Ok(request.payload)
    });

    let mut controller = stack::CallbackController::new(low_id);
    let payload = controller.request_payload();
    let mut stream = TcpStream::connect(listen_addr)
        .map_err(|e| format!("连接回环 harness: {e}"))?;
    stream.set_read_timeout(Some(budget))
        .map_err(|e| format!("设置回环读超时: {e}"))?;
    ewire::send_packet(&mut stream, ewire::PROT_EDONKEY, cb::OP_CALLBACKREQUEST, &payload)?;
    let answer = ewire::read_packet(&mut stream)
        .map_err(|e| format!("读取 harness 应答: {e}"))?;
    let event = controller.observe(&answer)
        .map_err(|e| format!("CallbackController 解析应答: {e}"))?;
    let connection_hint = callback_hint_json(controller.connection_hint());
    let server_saw = server.join()
        .map_err(|_| "harness 线程 panic".to_string())??;

    Ok(module_json("callback", "P0-03", "probe-harness", vec![
        ("source", Json::s("本机真实 TCP socket + stack::CallbackController 状态迁移；非 eMule 真机闭环")),
        ("mode", Json::s(mode)),
        ("low_id", Json::s(format!("0x{low_id:08x}"))),
        ("request_payload_hex", Json::s(&hex(&payload))),
        ("server_received_payload_hex", Json::s(&hex(&server_saw))),
        ("answer", cb_response_json(&answer)),
        ("event", Json::s(&format!("{event:?}"))),
        ("state", Json::s(&format!("{:?}", controller.state()))),
        ("event_count", Json::n(controller.events().len() as f64)),
        ("connection_hint", connection_hint),
        ("boundary_note", Json::s(concat!(
            "0x35/0x36 被解析并记录状态，不等于 TryToConnect 成功；",
            "回环 harness 不能证明服务器或 eMule 的 callback 行为。"))),
    ]))
}

pub fn run_callback(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => callback_check(),
        Some("probe-server") => callback_probe_server(args),
        Some("reask-probe") => callback_reask_probe(args),
        Some("probe-harness") => callback_probe_harness(args),
        Some(other) => Err(format!(
            "未知 callback 子命令 {other}；可用: check | probe-server --host ip:port [--login] [--public] | reask-probe --target ip:port --buddy-id 32HEX --file-hash 32HEX --bind-port N [--public] | probe-harness [--mode extended|legacy|fail]"
        )),
    }
}

// --------------------------------------------------------- P0-04 secure-ident --

fn seed_arg(args: &[String]) -> Result<u64, String> {
    match opt(args, "--seed") {
        Some(raw) => parse_u64(raw),
        None => Ok(DEFAULT_SEED),
    }
}

fn secure_ident_check(seed: u64) -> Result<Json, String> {
    // 固定 seed 的 xorshift PRNG：只用于本地数学自检，绝不当作 CSPRNG keygen。
    let key = checked("固定 seed 生成 keypair", si::generate_keypair(seed))?;
    let der = key.public_key_der();
    if der.len() != 76
        || key.modulus_bytes().len() != si::RSA_MODULUS_BYTES
        || key.public_exponent() != 17
    {
        return Err("384-bit/e=17 公钥 DER 或模数字节数不符".into());
    }

    let challenge = 0x1357_2468u32;
    let mut v1_message = der.to_vec(); // 同一固定 seed 的公钥作签名消息占位
    v1_message.extend_from_slice(&challenge.to_le_bytes());
    let sig = checked("PKCS#1 v1.5 SHA-1 签名", key.sign(&v1_message))?;
    if sig.len() != si::RSA_MODULUS_BYTES {
        return Err("签名长度不等于模数字节数".into());
    }
    if !checked("验签 v1", si::verify_signature(der, &v1_message, &sig))? {
        return Err("合法 v1 签名未被验证通过".into());
    }
    let mut tampered = sig.clone();
    tampered[0] ^= 0x01;
    if checked("验签篡改签名", si::verify_signature(der, &v1_message, &tampered))? {
        return Err("篡改签名被接受".into());
    }

    // v2 IP 绑定：RemoteClient/LocalClient 的签名消息必须包含IP与 kind。
    let ctx = si::ChallengeContext {
        support_flags: 2,
        local_client_id: 0,
        local_is_low_id: true,
        local_ip: 0x0102_0304,
        remote_ip: 0x0a0b_0c0d,
        peer_client_id: 0,
    };
    let (kind, bound_ip) = ctx.outgoing_ip();
    if kind != si::ChaIpKind::RemoteClient || bound_ip != ctx.remote_ip {
        return Err("v2 低 ID 的 IP 选择不符".into());
    }
    let mut v2_message = v1_message.clone();
    v2_message.extend_from_slice(&bound_ip.to_le_bytes());
    v2_message.push(kind.as_u8());
    let sig2 = checked("v2 签名", key.sign(&v2_message))?;
    if !checked("验签 v2", si::verify_signature(der, &v2_message, &sig2))? {
        return Err("合法 v2 签名未被验证通过".into());
    }
    let wrong_ip = 0x0102_0304u32; // 期望 IP 重建为本地 low-ID 地址
    if checked(
        "重建 v2 期望 IP",
        ctx.expected_ip(si::ChaIpKind::RemoteClient, ctx.remote_ip),
    )? != wrong_ip
    {
        return Err("v2 期望 IP 重建不符".into());
    }
    let mut wrong_message = v1_message.clone();
    wrong_message.extend_from_slice(&wrong_ip.to_le_bytes());
    wrong_message.push(kind.as_u8());
    if checked(
        "验签错误 IP",
        si::verify_signature(der, &wrong_message, &sig2),
    )? {
        return Err("v2 错 IP 签名被接受".into());
    }
    let mut v1_as_v2 = v1_message.clone();
    v1_as_v2.extend_from_slice(&bound_ip.to_le_bytes());
    v1_as_v2.push(kind.as_u8());
    if checked("v1 签名用于 v2 消息", si::verify_signature(der, &v1_as_v2, &sig))? {
        return Err("v1 签名跨 v2 消息复用成功".into());
    }

    // 0x85 / 0x86 / 0x87 编解码（payload 层）
    let pub_packet = checked("编码 0x85", si::encode_public_key_packet(der))?;
    if pub_packet[0] as usize != der.len()
        || checked("解码 0x85", si::decode_public_key_packet(&pub_packet))? != der
    {
        return Err("0x85 长度前缀或公钥往返不符".into());
    }
    let sig_v1_packet = checked("编码 v1 0x86", si::encode_signature_packet(&sig, si::ChaIpKind::None))?;
    let sig_v2_packet = checked("编码 v2 0x86", si::encode_signature_packet(&sig2, kind))?;
    if checked("解码 v1 0x86", si::decode_signature_packet(&sig_v1_packet, false))?.signature != sig
        || checked("解码 v2 0x86", si::decode_signature_packet(&sig_v2_packet, true))?.kind != kind
    {
        return Err("0x86 v1/v2 解码字段不符".into());
    }
    expect_rejected(
        "不支持 v2 时接受 v2 包",
        si::decode_signature_packet(&sig_v2_packet, false),
    )?;
    let state_packet = checked(
        "编码 0x87",
        si::encode_sec_ident_state_packet(si::SecureIdentState::KeyAndSignatureNeeded, challenge),
    )?;
    if checked("解码 0x87", si::decode_sec_ident_state_packet(&state_packet))?
        != (si::SecureIdentState::KeyAndSignatureNeeded.as_u8(), challenge)
    {
        return Err("0x87 state/challenge 往返不符".into());
    }
    expect_rejected(
        "0x87 零 challenge",
        si::encode_sec_ident_state_packet(si::SecureIdentState::SignatureNeeded, 0),
    )?;

    // 真实握手 builder：0x87 -> dispatch -> 0x85 -> 0x86，再用本地公钥验签。
    let mut session = si::SecureIdentSession::new(ctx.support_flags);
    let mut credits = si::ClientCredits::new([0x77u8; 16]);
    let actions = checked(
        "0x87 dispatch",
        session.on_sec_ident_state(&mut credits, &state_packet),
    )?;
    if actions.len() != 2 {
        return Err("state=2 的 dispatch 动作数不符".into());
    }
    let pub_out = checked("会话构造 0x85", session.make_public_key_packet(&key))?;
    credits
        .set_secure_ident(der)
        .map_err(|e| format!("写入候选公钥失败: {e}"))?;
    let sig_out = checked("会话构造 0x86", session.make_signature_packet(&credits, &key, &ctx))?;
    let decoded_out = checked("解码会话 0x86", si::decode_signature_packet(&sig_out, true))?;
    let mut expected = der.to_vec();
    expected.extend_from_slice(&challenge.to_le_bytes());
    expected.extend_from_slice(&bound_ip.to_be_bytes());
    expected.push(kind.as_u8());
    if !checked(
        "验证会话签名",
        si::verify_signature(der, &expected, decoded_out.signature),
    )? {
        return Err("会话构造的 v2 签名验证失败".into());
    }

    // badguy 路径的公开 API 边界：未验签信用永不变为 Identified；
    // challenge_for/record_verification 是模块内部状态，CLI 无法注入。
    let unverified = credits.get_current_ident_state(ctx.remote_ip);
    let passed = si::has_passed_secure_ident(&credits, ctx.remote_ip, true);
    let mut pinned = checked(
        "从存储载入已 pin 公钥",
        si::ClientCredits::from_stored([0x88u8; 16], der),
    )?;
    expect_rejected("已 pin 公钥被替换", pinned.set_secure_ident(der))?;
    if unverified == si::IdentState::Identified || passed {
        return Err("未验签信用被当作已识别".into());
    }

    Ok(module_json(
        "secure-ident",
        "P0-04",
        "check",
        vec![
            (
                "source",
                Json::s("固定 seed 的本地数学/编解码自检；keygen 为非 CSPRNG 的 xorshift，不用于真实 cryptkey.dat"),
            ),
            ("seed", Json::s(format!("0x{seed:016x}"))),
            ("keygen", Json::s("caller-seeded xorshift64* (not CSPRNG)")),
            ("public_key_der_len", Json::n(der.len() as f64)),
            ("modulus_bytes", Json::n(key.modulus_bytes().len() as f64)),
            ("public_exponent", Json::n(key.public_exponent() as f64)),
            ("signature_len", Json::n(sig.len() as f64)),
            ("v1_signature_verified", Json::b(true)),
            ("tampered_signature_rejected", Json::b(true)),
            (
                "v2_ip_kind",
                Json::s(format!("{kind:?}")),
            ),
            ("v2_bound_ip", Json::s(ipv4_u32(bound_ip))),
            ("v2_wrong_ip_signature_rejected", Json::b(true)),
            ("v1_signature_rejected_for_v2_message", Json::b(true)),
            ("packet_0x85_len", Json::n(pub_packet.len() as f64)),
            ("packet_0x86_v1_len", Json::n(sig_v1_packet.len() as f64)),
            ("packet_0x86_v2_len", Json::n(sig_v2_packet.len() as f64)),
            ("packet_0x87_len", Json::n(state_packet.len() as f64)),
            ("dispatch_actions", Json::n(actions.len() as f64)),
            ("session_pubkey_len", Json::n(pub_out.len() as f64)),
            ("session_signature_len", Json::n(sig_out.len() as f64)),
            (
                "badguy_path",
                Json::obj(vec![
                    ("unverified_state", Json::s(format!("{unverified:?}"))),
                    ("has_passed_with_unavailable_fallback", Json::b(passed)),
                    ("state_transition_driven_from_cli", Json::b(false)),
                    (
                        "note",
                        Json::s("challenge_for/record_verification 为模块内部状态，公开 API 无法注入；此处验证 v2 IP 绑定反例与未验签信用不可信。"),
                    ),
                ]),
            ),
        ],
    ))
}

fn secure_ident_inspect_key(args: &[String]) -> Result<Json, String> {
    let seed = seed_arg(args)?;
    let key = checked("固定 seed 生成 keypair", si::generate_keypair(seed))?;
    let der = key.public_key_der();
    Ok(module_json(
        "secure-ident",
        "P0-04",
        "inspect-key",
        vec![
            ("source", Json::s("本地固定 seed 生成公钥并显示 DER 属性；非 CSPRNG，不用于 cryptkey.dat")),
            ("seed", Json::s(format!("0x{seed:016x}"))),
            ("der_len", Json::n(der.len() as f64)),
            ("der_prefix", Json::s(hex(&der[..der.len().min(8)]))),
            ("fnv1a64_fingerprint", Json::s(format!("{:016x}", fnv1a64(der)))),
            ("fingerprint_note", Json::s("非加密学指纹，仅用于本地确定性对照")),
            ("modulus_len", Json::n(key.modulus_bytes().len() as f64)),
            ("public_exponent", Json::n(key.public_exponent() as f64)),
        ],
    ))
}

fn secure_ident_generate_cryptkey(args: &[String]) -> Result<Json, String> {
    let path = opt(args, "--out").ok_or("用法: secure-ident generate-cryptkey --out <path>")?;
    let key = checked("OS CSPRNG 384-bit RSA keygen", si::generate_keypair_os_random())?;
    let text = checked("编码 eMule cryptkey.dat", key.to_cryptkey_base64())?;
    std::fs::write(&path, text.as_bytes())
        .map_err(|e| format!("写 cryptkey.dat 失败: {e}"))?;
    let der = key.public_key_der();
    Ok(module_json(
        "secure-ident",
        "P0-04",
        "generate-cryptkey",
        vec![
            ("out", Json::s(path)),
            ("source", Json::s("OS CSPRNG (RtlGenRandom / dev/urandom)")),
            ("der_len", Json::n(der.len() as f64)),
            ("der_prefix", Json::s(hex(&der[..der.len().min(8)]))),
            ("fnv1a64_fingerprint", Json::s(format!("{:016x}", fnv1a64(der)))),
            ("public_exponent", Json::n(key.public_exponent() as f64)),
            ("modulus_len", Json::n(key.modulus_bytes().len() as f64)),
            ("note", Json::s("输出为 Crypto++ PKCS#1 DER 的 base64，可被 eMule 作为 cryptkey.dat 读取；私钥不外显。")),
        ],
    ))
}

fn secure_ident_inspect_cryptkey(args: &[String]) -> Result<Json, String> {
    let path = opt(args, "--path").ok_or("用法: secure-ident inspect-cryptkey --path <cryptkey.dat>")?;
    let bytes = std::fs::read(&path).map_err(|e| format!("读 cryptkey.dat 失败: {e}"))?;
    let key = checked("解析 eMule cryptkey.dat", si::RsaKeyPair::from_cryptkey_file(&bytes))?;
    let der = key.public_key_der();
    Ok(module_json(
        "secure-ident",
        "P0-04",
        "inspect-cryptkey",
        vec![
            ("path", Json::s(path)),
            ("source", Json::s("真实 base64 PKCS#1 私钥文件")),
            ("der_len", Json::n(der.len() as f64)),
            ("der_prefix", Json::s(hex(&der[..der.len().min(8)]))),
            ("fnv1a64_fingerprint", Json::s(format!("{:016x}", fnv1a64(der)))),
            ("public_exponent", Json::n(key.public_exponent() as f64)),
            ("modulus_len", Json::n(key.modulus_bytes().len() as f64)),
            ("note", Json::s("只输出公钥属性；私钥组件不打印。")),
        ],
    ))
}

pub fn run_secure_ident(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => secure_ident_check(seed_arg(args)?),
        Some("inspect-key") => secure_ident_inspect_key(args),
        Some("generate-cryptkey") => secure_ident_generate_cryptkey(args),
        Some("inspect-cryptkey") => secure_ident_inspect_cryptkey(args),
        Some(other) => Err(format!(
            "未知 secure-ident 子命令 {other}；可用: check [--seed N] | inspect-key --seed N | generate-cryptkey --out <path> | inspect-cryptkey --path <path>"
        )),
    }
}

// ---------------------------------------------------------- P0-07 emule-queue --

fn queue_client(id: u64, wait_start_ms: u64) -> qmod::QueueClient {
    let mut client = qmod::QueueClient::new(id, Some(qmod::FilePriority::Normal), wait_start_ms);
    client.user_hash = [id as u8; 16];
    client.ip = 0x0a00_0000 | id as u32;
    client.port = 4662;
    client.last_up_request_ms = wait_start_ms;
    client
}

fn queue_simulate(mode: &str) -> Result<Json, String> {
    let mut config = qmod::QueueConfig::default();
    config.use_credit_system = true;
    config.soft_queue_limit = 100;
    config.max_upload_kib = Some(10);
    let mut queue = qmod::EmuleUploadQueue::new(config);

    // 用公开的 AddClientToQueue + ForceNewClient 预填 3 个上传槽
    // （空队列时 eMule 直接给上传槽），避免后续客户端走“直连”分支。
    for i in 0..3 {
        let promoted = queue
            .add_client_to_queue(queue_client(900 + i, 0), true, i * 2000)
            .map_err(|e| format!("预填上传槽 {i} 失败: {e}"))?;
        if !matches!(promoted, qmod::AddResult::DirectUpload) {
            return Err("预填客户端未被直接提升为上传槽".into());
        }
    }
    if queue.uploading().len() != 3 {
        return Err("上传槽数量与预期不符".into());
    }

    let now = 61_000u64;
    let mut friend = queue_client(1, 0);
    friend.is_friend = true;
    friend.friend_slot = true;
    let mut high = queue_client(2, 0);
    high.set_credit_ratio(2.0).map_err(|e| format!("设置 credit ratio 失败: {e}"))?;
    let plain = queue_client(3, 0);
    let mut low = queue_client(4, 0);
    low.has_low_id = true;
    low.connected = false;

    let mut add_results = Vec::new();
    for client in [friend, high, plain, low] {
        let id = client.id;
        let result = queue
            .add_client_to_queue(client, true, now)
            .map_err(|e| format!("加入队列 {id} 失败: {e}"))?;
        add_results.push(Json::obj(vec![
            ("id", Json::n(id as f64)),
            ("result", Json::s(format!("{result:?}"))),
        ]));
    }
    queue.sort_waiting_by_score(now);

    let mut ranked = Vec::new();
    for client in queue.waiting() {
        let id = client.id;
        let wait_score = client.wait_score(now);
        let rank = queue.waiting_position(id, now).map_err(|e| e.to_string())?;
        let queue_rank = queue.queue_rank(id, now).map_err(|e| e.to_string())?;
        let bytes = queue_rank.encode();
        if bytes.len() != qmod::QUEUE_RANK_PAYLOAD_LEN
            || qmod::QueueRank::decode(&bytes).map_err(|e| e.to_string())?.rank() != queue_rank.rank()
        {
            return Err("QueueRank 12 字节往返不符".into());
        }
        let reason = if client.friend_slot_active() {
            "好友槽（高 ID，score=0x0FFFFFFF）"
        } else if client.has_low_id
            && !client.connected
            && client.system_score(now) == 0
        {
            "LowID 离线：sysvalue=0，等待分仍按普通公式"
        } else if client.use_credit_system && client.credit_ratio > 1.0 {
            "credit ratio 放大等待分"
        } else {
            "普通等待分（同分按插入顺序）"
        };
        ranked.push(Json::obj(vec![
            ("id", Json::n(id as f64)),
            ("wait_score", Json::n(wait_score as f64)),
            ("system_score", Json::n(client.system_score(now) as f64)),
            ("rank", Json::n(rank as f64)),
            ("queue_rank_wire", Json::s(op_hex(bytes[0]))),
            ("queue_rank_len", Json::n(bytes.len() as f64)),
            ("credit_ratio", Json::n(client.credit_ratio as f64)),
            ("file_priority", Json::n(client.requested_file.map(|p| p.as_number()).unwrap_or(0) as f64)),
            ("reason", Json::s(reason)),
        ]));
    }
    let friend_score = qmod::FRIEND_SLOT_SCORE;
    if queue.waiting().first().map(|c| c.id) != Some(1)
        || queue.waiting().first().map(|c| c.wait_score(now)) != Some(friend_score)
    {
        return Err("好友槽未排在队首或分数不符".into());
    }

    // 15 分钟 bonus：30 分钟 -> 15 分钟封顶，之后分数不再增长。
    let mut uploading = queue_client(900, 0);
    uploading.upload_time_ms = 0;
    let bonus_before = uploading.downloading_score(899_999);
    let bonus_after = uploading.downloading_score(900_000);
    let bonus_later = uploading.downloading_score(1_200_000);
    if bonus_before != 1260 || bonus_after != 630 || bonus_later != 630 {
        return Err("15 分钟 bonus 封顶行为不符".into());
    }

    // 动态槽位与 credit 镜像（纯计算，不接 socket）
    let target = queue.target_client_data_rate(false);
    let target_min = queue.target_client_data_rate(true);
    let slot_limit_9 = queue.slot_limit(9 * 1024);
    let slot_limit_26 = queue.slot_limit(26 * 1024);
    let accept = queue.accept_new_client_with_slots(3);
    let force = queue.force_new_client(false, now);
    let best = queue.find_best_client_in_queue(now);
    let credit = qmod::CreditSnapshot::new(
        2 * qmod::CREDIT_THRESHOLD,
        1,
        qmod::IdentState::Identified,
    )
    .score_ratio();

    Ok(module_json(
        "emule-queue",
        "P0-07",
        mode,
        vec![
            ("source", Json::s("本地 QueueConfig/QueueClient/EmuleUploadQueue 真实计算；不接 socket，未与真 eMule 排队对拍")),
            ("now_ms", Json::n(now as f64)),
            ("add_results", Json::arr(add_results)),
            ("ranking", Json::arr(ranked)),
            ("friend_slot_score", Json::n(friend_score as f64)),
            (
                "download_bonus",
                Json::obj(vec![
                    ("before_15min_ms", Json::n(899_999.0)),
                    ("score_before", Json::n(bonus_before as f64)),
                    ("score_at_cap", Json::n(bonus_after as f64)),
                    ("score_after_cap", Json::n(bonus_later as f64)),
                ]),
            ),
            (
                "dynamic_slots",
                Json::obj(vec![
                    ("target_rate", Json::n(target as f64)),
                    ("target_min_rate", Json::n(target_min as f64)),
                    ("slot_limit_9kib", Json::n(slot_limit_9 as f64)),
                    ("slot_limit_26kib", Json::n(slot_limit_26 as f64)),
                    ("accept_at_3_slots", Json::b(accept)),
                    ("force_new_client", Json::b(force)),
                    ("min_slots", Json::n(qmod::MIN_UP_CLIENTS_ALLOWED as f64)),
                ]),
            ),
            ("credit_snapshot_ratio", Json::n(credit as f64)),
            (
                "best_in_queue",
                Json::s(best.map(|id| id.to_string()).unwrap_or_else(|| "none".into())),
            ),
        ],
    ))
}

pub fn run_emule_queue(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None => queue_simulate("check"),
        Some("check") | Some("simulate") => queue_simulate("simulate"),
        Some(other) => Err(format!(
            "未知 emule-queue 子命令 {other}；可用: simulate（等价于默认 check，纯本地）"
        )),
    }
}

// ---------------------------------------------------------------- P0-08 i64wire --

fn i64_check(size: u64) -> Result<Json, String> {
    let hash = [0x0123_4567_89ab_cdefu64.to_le_bytes(), [0; 8]].concat();
    let mut file_hash = [0u8; iw::MD4_LEN];
    file_hash.copy_from_slice(&hash[..iw::MD4_LEN]);
    let mut aich = [0u8; iw::AICH_LEN];
    for (i, byte) in aich.iter_mut().enumerate() {
        *byte = 0xa0 + i as u8;
    }
    let start = size.saturating_sub(4096);
    let end = start.saturating_add(16);
    let data = b"0123456789abcdef";
    let large = iw::is_large_file(size);

    // 0xA3: 三组 u64 offset，end 为 exclusive
    let ranges = [
        iw::PartRange { start, end },
        iw::PartRange { start: 0, end: 0 },
        iw::PartRange { start: 0, end: 0 },
    ];
    let req_body = checked("构造 0xA3", iw::build_request_parts_i64(&file_hash, &ranges))?;
    let req_parsed = checked("解析 0xA3", iw::parse_request_parts_i64(&req_body))?;
    if req_body.len() != iw::REQUESTPARTS_I64_BODY_LEN
        || req_parsed.ranges != ranges
        || req_parsed.file_hash != file_hash
    {
        return Err("0xA3 长度或 u64 字段往返不符".into());
    }
    let req_op = iw::request_parts_opcode(start, end);
    if req_op != iw::OP_REQUESTPARTS_I64 {
        return Err("大于 4GiB 偏移未选择 0xA3".into());
    }
    let legacy_req_op = iw::request_parts_opcode(0, 9_283_200);

    // 0xA2: <HASH 16><start u64><end u64><data>
    let part_body = checked(
        "构造 0xA2",
        iw::build_sending_part_i64(&file_hash, start, end, data),
    )?;
    let part_parsed = checked("解析 0xA2", iw::parse_sending_part_i64(&part_body))?;
    if part_body.len() != iw::SENDINGPART_I64_HEADER_LEN + data.len()
        || part_parsed.start != start
        || part_parsed.end != end
        || part_parsed.data != data
    {
        return Err("0xA2 长度或字段往返不符".into());
    }
    let part_op = iw::sending_part_opcode(start, end);

    // 0xA1: declared_size 是未压缩块总大小，不等于 data.len()
    let declared = size as u32;
    let compressed_body = checked(
        "构造 0xA1",
        iw::build_compressed_part_i64(&file_hash, start, declared, data),
    )?;
    let compressed_parsed = checked(
        "解析 0xA1",
        iw::parse_compressed_part_i64(&compressed_body),
    )?;
    if compressed_body.len() != iw::COMPRESSEDPART_I64_HEADER_LEN + data.len()
        || compressed_parsed.declared_size != declared
        || compressed_parsed.data != data
    {
        return Err("0xA1 declared_size/长度不符".into());
    }
    let compressed_op = iw::compressed_part_opcode(start, end);

    // FileIdentifier: MD4 + size(u64) + AICH，size=0 时不写 8 字节
    let ident = iw::FileIdentifier {
        md4: file_hash,
        size,
        aich: Some(aich),
    };
    let ident_body = checked("编码 FileIdentifier", iw::build_file_identifier(&ident))?;
    let ident_parsed = checked("解析 FileIdentifier", iw::parse_file_identifier(&ident_body))?;
    if ident_body.len() != 1 + iw::MD4_LEN + 8 + iw::AICH_LEN || ident_parsed != ident {
        return Err("FileIdentifier 长度或字段往返不符".into());
    }
    let ident_descriptor = ident_body[0];
    let no_size = iw::FileIdentifier { md4: file_hash, size: 0, aich: None };
    let no_size_body = checked("编码无 size 的 FileIdentifier", no_size.encode())?;
    if no_size_body.len() != 1 + iw::MD4_LEN || no_size_body[0] != 0b001 {
        return Err("FileIdentifier size=0 省略规则不符".into());
    }

    // 0x92/0x93/0xA4/0xA9/0xB0 选择器矩阵
    let multipacket = iw::multipacket_opcode(true, true, false);
    let multipacket_answer = iw::multipacket_opcode(true, true, true);
    let legacy_ext = iw::multipacket_opcode(false, true, false);
    let legacy = iw::multipacket_opcode(false, false, false);
    let legacy_answer = iw::multipacket_opcode(false, false, true);
    if multipacket != iw::OP_MULTIPACKET_EXT2
        || multipacket_answer != iw::OP_MULTIPACKETANSWER_EXT2
        || legacy_ext != iw::OP_MULTIPACKET_EXT
        || legacy != iw::OP_MULTIPACKET
        || legacy_answer != iw::OP_MULTIPACKETANSWER
    {
        return Err("multipacket opcode 选择矩阵不符".into());
    }

    // multipacket-ext2 子包切分：无长度前缀，按调用方给定长度严格切分
    use iw::sub_opcode::{
        OP_AICHFILEHASHREQ, OP_FILESTATUS, OP_REQUESTFILENAME,
    };
    let subs = [
        iw::SubPacket { opcode: OP_REQUESTFILENAME, payload: &[0x01, 0x02][..] },
        iw::SubPacket { opcode: OP_FILESTATUS, payload: &[0x00, 0x10, 0x00, 0x00][..] },
        iw::SubPacket { opcode: OP_AICHFILEHASHREQ, payload: &[][..] },
    ];
    let mp_body = checked("构造 0xA9", iw::build_multipacket_ext2(&ident, &subs))?;
    let (mp_ident, stream) = checked("解析 0xA9", iw::parse_multipacket_ext2(&mp_body))?;
    let split = checked(
        "切分 multipacket 子包",
        iw::split_multipacket_subpackets(stream, &[2, 4, 0]),
    )?;
    if mp_ident != ident || split.len() != subs.len() {
        return Err("0xA9 标识符或子包数不符".into());
    }
    for (got, expected) in split.iter().zip(subs.iter()) {
        if got.opcode != expected.opcode || got.payload != expected.payload {
            return Err("0xA9 子包字段不符".into());
        }
    }
    let answer_body = checked(
        "构造 0xB0",
        iw::build_multipacket_answer_ext2(&ident, &subs),
    )?;
    let (answer_ident, answer_stream) = checked(
        "解析 0xB0",
        iw::parse_multipacket_answer_ext2(&answer_body),
    )?;
    if answer_ident != ident
        || checked(
            "切分 0xB0 子包",
            iw::split_multipacket_subpackets(answer_stream, &[2, 4, 0]),
        )?.len() != subs.len()
    {
        return Err("0xB0 往返不符".into());
    }

    // u64 边界：0xFFFF_FFFF / 0x1_0000_0000 按小端原样编解码
    let boundary_ranges = [
        iw::PartRange { start: u32::MAX as u64, end: 0x1_0000_0000 },
        iw::PartRange { start: 0x1_0000_0000, end: 0x1_0000_1000 },
        iw::PartRange { start: 0, end: 0 },
    ];
    let boundary_body = checked(
        "构造 u64 边界 0xA3",
        iw::build_request_parts_i64(&file_hash, &boundary_ranges),
    )?;
    if &boundary_body[16..24] != &[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]
        || &boundary_body[40..48] != &[0, 0, 0, 0, 1, 0, 0, 0]
        || checked("解析 u64 边界 0xA3", iw::parse_request_parts_i64(&boundary_body))?.ranges
            != boundary_ranges
    {
        return Err("u64 边界字节序或往返不符".into());
    }
    let boundary_part = checked(
        "构造 u64 边界 0xA2",
        iw::build_sending_part_i64(&file_hash, 0x1_0000_0000, 0x1_0000_0003, b"abc"),
    )?;
    if &boundary_part[16..24] != &[0, 0, 0, 0, 1, 0, 0, 0]
        || checked("解析 u64 边界 0xA2", iw::parse_sending_part_i64(&boundary_part))?.start
            != 0x1_0000_0000
    {
        return Err("u64 边界 0xA2 不符".into());
    }

    Ok(module_json(
        "i64wire",
        "P0-08/P1-04",
        "check",
        vec![
            ("source", Json::s("本地构造/解析 >4GiB I64 与 multipacket 帧；未接入下载/上传状态机，无真机传输")),
            ("size", Json::n(size as f64)),
            ("large_file", Json::b(large)),
            (
                "opcodes",
                Json::obj(vec![
                    ("compressed_part", Json::s(op_hex(compressed_op))),
                    ("sending_part", Json::s(op_hex(part_op))),
                    ("request_parts", Json::s(op_hex(req_op))),
                    ("legacy_request_parts", Json::s(op_hex(legacy_req_op))),
                    ("file_identifier_descriptor", Json::s(op_hex(ident_descriptor))),
                    ("multipacket", Json::s(op_hex(multipacket))),
                    ("multipacket_answer", Json::s(op_hex(multipacket_answer))),
                    ("multipacket_ext", Json::s(op_hex(legacy_ext))),
                    ("legacy_multipacket", Json::s(op_hex(legacy))),
                    ("legacy_multipacket_answer", Json::s(op_hex(legacy_answer))),
                ]),
            ),
            (
                "frame_lengths",
                Json::obj(vec![
                    ("request_parts_body", Json::n(req_body.len() as f64)),
                    ("sending_part_body", Json::n(part_body.len() as f64)),
                    ("compressed_part_body", Json::n(compressed_body.len() as f64)),
                    ("file_identifier_body", Json::n(ident_body.len() as f64)),
                    ("file_identifier_no_size", Json::n(no_size_body.len() as f64)),
                    ("multipacket_body", Json::n(mp_body.len() as f64)),
                    ("multipacket_answer_body", Json::n(answer_body.len() as f64)),
                ]),
            ),
            (
                "u64_boundary",
                Json::obj(vec![
                    ("start", Json::s(format!("0x{start:016x}"))),
                    ("end", Json::s(format!("0x{end:016x}"))),
                    ("u32_max_offset", Json::s("0x00000000ffffffff")),
                    ("crossed_offset", Json::s("0x0000000100000000")),
                    ("declared_size", Json::n(declared as f64)),
                    ("boundary_request_len", Json::n(boundary_body.len() as f64)),
                    ("boundary_part_len", Json::n(boundary_part.len() as f64)),
                ]),
            ),
            (
                "multipacket_subpackets",
                Json::obj(vec![
                    ("count", Json::n(split.len() as f64)),
                    (
                        "opcodes",
                        Json::arr(split.iter().map(|s| Json::s(op_hex(s.opcode))).collect()),
                    ),
                    (
                        "payload_lengths",
                        Json::arr(split.iter().map(|s| Json::n(s.payload.len() as f64)).collect()),
                    ),
                ]),
            ),
        ],
    ))
}

/// 真实 TCP 上的 >4 GiB I64 上传端：收 0xA3，按 u64 偏移读稀疏文件并发 0xA2。
/// 这是 P0-08 的 wire/runtime 证据，不接入生产下载状态机，不判 pass。
fn i64_transfer_server(args: &[String]) -> Result<Json, String> {
    let listen = opt(args, "--listen")
        .ok_or("用法: compat i64wire transfer-server --listen IP:PORT --file PATH --file-hash 32HEX")?;
    let endpoint = parse_endpoint(&listen, "--listen")?;
    let path = opt(args, "--file").ok_or("transfer-server 缺 --file PATH")?;
    let expected_hash = parse_id32(
        &opt(args, "--file-hash").ok_or("transfer-server 缺 --file-hash 32HEX")?,
    )?;
    let budget: Duration = Duration::from_millis(
        opt(args, "--timeout-ms")
            .and_then(|s| s.parse().ok())
            .unwrap_or(DEFAULT_TIMEOUT_MS),
    );
    let mut file = fs::File::open(&path).map_err(|e| format!("打开 {path}: {e}"))?;
    let listener = TcpListener::bind(endpoint).map_err(|e| format!("绑定 {endpoint}: {e}"))?;
    let (mut stream, peer) = listener.accept().map_err(|e| format!("accept: {e}"))?;
    stream.set_read_timeout(Some(budget)).map_err(|e| format!("读超时: {e}"))?;
    stream.set_write_timeout(Some(budget)).map_err(|e| format!("写超时: {e}"))?;

    let request = ewire::read_packet(&mut stream).map_err(|e| format!("读 0xA3: {e}"))?;
    if request.opcode != iw::OP_REQUESTPARTS_I64 {
        return Err(format!("期望 0xA3，收到 0x{:02x}", request.opcode));
    }
    let parsed = iw::parse_request_parts_i64(&request.payload)
        .map_err(|e| format!("解析 0xA3: {e}"))?;
    if parsed.file_hash != expected_hash {
        return Err("请求 file_hash 与 --file-hash 不符".into());
    }

    let mut sent = Vec::new();
    for range in parsed.ranges.iter().filter(|r| r.end > r.start) {
        let len = (range.end - range.start) as usize;
        let mut data = vec![0u8; len];
        file.seek(SeekFrom::Start(range.start)).map_err(|e| format!("seek {}: {e}", range.start))?;
        file.read_exact(&mut data).map_err(|e| format!("read {}B @ {}: {e}", len, range.start))?;
        let sha = cr_hash::sha256_hex(&data);
        let payload = iw::build_sending_part_i64(&parsed.file_hash, range.start, range.end, &data)
            .map_err(|e| format!("构造 0xA2: {e}"))?;
        ewire::send_packet(&mut stream, ewire::PROT_EMULE, iw::OP_SENDINGPART_I64, &payload)
            .map_err(|e| format!("发 0xA2: {e}"))?;
        sent.push(Json::obj(vec![
            ("start", Json::n(range.start as f64)),
            ("end", Json::n(range.end as f64)),
            ("bytes", Json::n(len as f64)),
            ("sha256", Json::s(&sha)),
        ]));
    }

    Ok(module_json("i64wire", "P0-08", "transfer-server", vec![
        ("peer", Json::s(&peer.to_string())),
        ("file", Json::s(path)),
        ("file_hash", Json::s(&hex(&expected_hash))),
        ("request_opcode", Json::s("0xa3")),
        ("response_opcode", Json::s("0xa2")),
        ("protocol", Json::s("0xc5")),
        ("parts_sent", Json::arr(sent)),
        ("boundary_note", Json::s("真实 TCP + 稀疏文件 u64 偏移；未接入生产下载/上传状态机，不判 pass")),
    ]))
}

/// 真实 TCP 上的 >4 GiB I64 下载端：发 0xA3，收 0xA2 并写入稀疏输出的指定偏移。
fn i64_transfer_client(args: &[String]) -> Result<Json, String> {
    let host = opt(args, "--host").ok_or("用法: compat i64wire transfer-client --host IP:PORT --file-hash 32HEX --offset N --chunk N --out PATH")?;
    let endpoint = parse_endpoint(&host, "--host")?;
    let file_hash = parse_id32(
        &opt(args, "--file-hash").ok_or("transfer-client 缺 --file-hash 32HEX")?,
    )?;
    let offset = parse_u64(&opt(args, "--offset").ok_or("缺 --offset")?)?;
    let chunk = parse_u64(&opt(args, "--chunk").ok_or("缺 --chunk")?)?;
    let out_path = opt(args, "--out").ok_or("缺 --out PATH")?;
    if offset <= u32::MAX as u64 {
        return Err("--offset 必须 > 0xffffffff 才是 I64 路径".into());
    }
    let budget: Duration = Duration::from_millis(
        opt(args, "--timeout-ms")
            .and_then(|s| s.parse().ok())
            .unwrap_or(DEFAULT_TIMEOUT_MS),
    );

    let zero = iw::PartRange { start: 0, end: 0 };
    let ranges = [iw::PartRange { start: offset, end: offset + chunk }, zero, zero];
    let request = iw::build_request_parts_i64(&file_hash, &ranges)
        .map_err(|e| format!("构造 0xA3: {e}"))?;
    let mut stream = TcpStream::connect(endpoint).map_err(|e| format!("连接 {endpoint}: {e}"))?;
    stream.set_read_timeout(Some(budget)).map_err(|e| format!("读超时: {e}"))?;
    stream.set_write_timeout(Some(budget)).map_err(|e| format!("写超时: {e}"))?;
    ewire::send_packet(&mut stream, ewire::PROT_EMULE, iw::OP_REQUESTPARTS_I64, &request)
        .map_err(|e| format!("发 0xA3: {e}"))?;

    let deadline = Instant::now() + budget;
    let mut received = None;
    while Instant::now() < deadline {
        let pkt = ewire::read_packet(&mut stream).map_err(|e| format!("读 0xA2: {e}"))?;
        if pkt.opcode == iw::OP_SENDINGPART_I64 {
            received = Some(iw::parse_sending_part_i64(&pkt.payload)
                .map_err(|e| format!("解析 0xA2: {e}"))?);
            break;
        }
    }
    let part = received.ok_or("未收到 0xA2")?;
    if part.file_hash != file_hash || part.start != offset || part.end != offset + chunk {
        return Err("0xA2 file_hash / offset / end 与请求不符".into());
    }
    let mut out = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&out_path)
        .map_err(|e| format!("创建 {out_path}: {e}"))?;
    out.set_len(part.end).map_err(|e| format!("set_len: {e}"))?;
    out.seek(SeekFrom::Start(part.start)).map_err(|e| format!("seek: {e}"))?;
    out.write_all(&part.data).map_err(|e| format!("写落地文件: {e}"))?;
    out.flush().map_err(|e| format!("flush: {e}"))?;
    let sha = cr_hash::sha256_hex(&part.data);

    Ok(module_json("i64wire", "P0-08", "transfer-client", vec![
        ("host", Json::s(host)),
        ("out", Json::s(out_path)),
        ("file_hash", Json::s(&hex(&file_hash))),
        ("request_opcode", Json::s("0xa3")),
        ("response_opcode", Json::s("0xa2")),
        ("start", Json::n(part.start as f64)),
        ("end", Json::n(part.end as f64)),
        ("bytes", Json::n(part.data.len() as f64)),
        ("sha256", Json::s(&sha)),
        ("crossed_u32_max", Json::b(part.start > u32::MAX as u64)),
        ("boundary_note", Json::s("真实 TCP + u64 偏移落地；未接入生产下载状态机，不判 pass")),
    ]))
}

pub fn run_i64wire(args: &[String]) -> Result<Json, String> {
    let size = match opt(args, "--size") {
        Some(raw) => parse_u64(raw)?,
        None => 5_368_709_120u64,
    };
    match args.first().map(String::as_str) {
        None | Some("check") => i64_check(size),
        Some("transfer-server") => i64_transfer_server(args),
        Some("transfer-client") => i64_transfer_client(args),
        Some(other) => Err(format!(
            "未知 i64wire 子命令 {other}；可用: check [--size N] | transfer-server | transfer-client"
        )),
    }
}

// ------------------------------------------------------------------- tests --

#[cfg(test)]
mod tests {
    use super::*;

    fn field<'a>(json: &'a Json, key: &str) -> &'a Json {
        json.get(key).unwrap_or_else(|| panic!("缺少字段 {key}"))
    }

    fn flag(json: &Json, key: &str) -> bool {
        field(json, key).as_bool().unwrap_or_else(|| panic!("字段 {key} 不是布尔值"))
    }

    #[test]
    fn kad_check_json_reports_local_self_check_only() {
        let out = run_kad_source(&["check".into()]).unwrap();
        assert_eq!(field(&out, "module").as_str(), Some("kad-source"));
        assert_eq!(field(&out, "gap_id").as_str(), Some("P0-02"));
        assert_eq!(field(&out, "mode").as_str(), Some("check"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        assert_eq!(field(&field(&out, "publish"), "opcode").as_str(), Some("0x44"));
        assert_eq!(field(&field(&out, "publish_ack"), "ack_opcode").as_str(), Some("0x4c"));
    }

    #[test]
    fn kad_nodes_parses_real_local_file() {
        let contact = kad::Contact::new(
            [0x42u8; 16], 0x0a00_0002, 4662, 4663, 10,
            kad::KadUdpKey::new(0x1122_3344, 0x0a00_0001), true,
        );
        let bytes = kad::write_nodes_dat(&[contact]).unwrap();
        let path = std::env::temp_dir().join("coldrevive-compat-p0-nodes.dat");
        fs::write(&path, &bytes).unwrap();
        let out = run_kad_source(&[
            "nodes".into(),
            "--file".into(),
            path.to_string_lossy().into_owned(),
        ])
        .unwrap();
        assert_eq!(field(&out, "mode").as_str(), Some("nodes"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        assert_eq!(field(&out, "contact_count").as_i64(), Some(1));
        fs::remove_file(&path).ok();
    }

    #[test]
    fn kad_probe_requires_public_for_non_local_target() {
        let err = run_kad_source(&[
            "probe".into(), "--bootstrap".into(), "8.8.8.8:4662".into(),
        ])
        .unwrap_err();
        assert!(err.contains("--public"), "unexpected error: {err}");
    }

    #[test]
    fn callback_check_json_covers_all_opcodes_without_pass_evidence() {
        let out = run_callback(&["check".into()]).unwrap();
        assert_eq!(field(&out, "module").as_str(), Some("callback"));
        assert_eq!(field(&out, "gap_id").as_str(), Some("P0-03"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        assert_eq!(field(&out, "requested_extended_len").as_i64(), Some(23));
        assert_eq!(field(&out, "direct_req_len").as_i64(), Some(19));
    }

    #[test]
    fn callback_probe_server_requires_public_for_non_local_target() {
        let err = run_callback(&[
            "probe-server".into(), "--host".into(), "8.8.8.8:4662".into(),
            "--low-id".into(), "1".into(),
        ])
        .unwrap_err();
        assert!(err.contains("--public"), "unexpected error: {err}");
    }

    #[test]
    fn reask_tcp_json_parses_callback_frame_without_pass() {
        let ip = [192, 168, 1, 210];
        let hash = [0xAA; 16];
        let payload = cb::build_reask_callback_tcp(ip, 4662, &hash, &[0x01, 0x02]);
        let pkt = ewire::Packet {
            protocol: ewire::PROT_EDONKEY,
            opcode: cb::OP_REASKCALLBACKTCP,
            payload,
        };
        let out = reask_tcp_json(&pkt);
        assert!(flag(&out, "parse_ok"));
        assert_eq!(field(&out, "dest_ip").as_str(), Some("192.168.1.210"));
        assert_eq!(field(&out, "dest_port").as_i64(), Some(4662));
        let expected_hash = hex(&hash);
        assert_eq!(field(&out, "file_hash").as_str(), Some(expected_hash.as_str()));
        assert_eq!(field(&out, "tail_len").as_i64(), Some(2));
    }

    #[test]
    fn secure_ident_check_json_marks_non_csprng_and_no_pass() {
        let out = run_secure_ident(&["check".into(), "--seed".into(), "4660".into()]).unwrap();
        assert_eq!(field(&out, "module").as_str(), Some("secure-ident"));
        assert_eq!(field(&out, "gap_id").as_str(), Some("P0-04"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        assert_eq!(field(&out, "public_key_der_len").as_i64(), Some(76));
        assert!(!flag(&field(&out, "badguy_path"), "state_transition_driven_from_cli"));
    }

    #[test]
    fn queue_simulate_json_reports_ranking_without_pass() {
        let out = run_emule_queue(&["simulate".into()]).unwrap();
        assert_eq!(field(&out, "module").as_str(), Some("emule-queue"));
        assert_eq!(field(&out, "gap_id").as_str(), Some("P0-07"));
        assert_eq!(field(&out, "mode").as_str(), Some("simulate"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        let ranking = field(&out, "ranking").as_arr().unwrap();
        assert_eq!(ranking.len(), 4);
        assert_eq!(field(&ranking[0], "rank").as_i64(), Some(1));
    }

    #[test]
    fn i64wire_check_json_records_actual_frame_lengths() {
        let out = run_i64wire(&[
            "check".into(), "--size".into(), "5368709120".into(),
        ])
        .unwrap();
        assert_eq!(field(&out, "module").as_str(), Some("i64wire"));
        assert_eq!(field(&out, "gap_id").as_str(), Some("P0-08/P1-04"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        let lengths = field(&out, "frame_lengths");
        assert_eq!(field(lengths, "request_parts_body").as_i64(), Some(64));
        assert_eq!(field(lengths, "file_identifier_body").as_i64(), Some(45));
        assert!(flag(&out, "large_file"));
    }
}
