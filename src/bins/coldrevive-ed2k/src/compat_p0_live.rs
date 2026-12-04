//! P0-03/P0-04/P0-07 跨真机运行时 harness。
//!
//! 这些命令在**真实 socket**上走完整的源码 pin 状态机，但所有输出经
//! `module_json` 统一带 `evidence_valid_for_pass=false`：只记录真实观测，
//! 不判 pass、不报成功率/可达率、不外推公网普遍可用。
//!
//! - `callback relay-server` / `lowid-client` / `callback-target`：受控 eD2k
//!   callback relay（按 eMule 0.60d `ServerSocket.cpp` 的 `0x1C→0x35` 语义）
//!   + 两台真机上的 LowID 客户端与目标客户端，走真实 TCP 回连与 eD2k hello。
//!   relay 是本项目受控实现，不是公网 eMule server；回连是真跨机 TCP。
//! - `secure-ident handshake-*`：两台真机上用注入密钥走真实 TCP 的 0x87/0x85/0x86
//!   双向 secure identification，签名由 `RsaKeyPair::from_components` 完成。
//! - `queue rank-server` / `rank-client`：受控上传端跑 `EmuleUploadQueue`，
//!   真实 TCP 上发 12B `OP_QUEUERANKING`，客户端用 `QueueRank::decode` 对拍。

use crate::compat::{has, module_json, opt};
use cr_core::Json;
use cr_ed2k::callback as cb;
use cr_ed2k::emule_queue as qmod;
use cr_ed2k::secure_ident as si;
use cr_ed2k::server as srv;
use cr_ed2k::shared_browse as sb;
use cr_ed2k::stack;
use cr_ed2k::wire as ewire;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const DEFAULT_TIMEOUT_MS: u64 = 5000;

/// 登录包 `client_id` 字段里的角色标记：relay 用它区分 LowID A / 目标 B，
/// 不受连接先后顺序影响。真实 eMule 会把这个字段填 0，本 harness 明确改写。
const ROLE_A_MARKER: u32 = 0x5a5a_0001;
const ROLE_B_MARKER: u32 = 0x5a5a_0002;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn timeout_ms(args: &[String]) -> Result<Duration, String> {
    match opt(args, "--timeout-ms") {
        None => Ok(Duration::from_millis(DEFAULT_TIMEOUT_MS)),
        Some(v) => {
            let n = v
                .parse::<u64>()
                .map_err(|e| format!("--timeout-ms 非法: {e}"))?;
            if n == 0 || n > 600_000 {
                return Err("--timeout-ms 必须在 1..=600000".into());
            }
            Ok(Duration::from_millis(n))
        }
    }
}

fn parse_u32_arg(v: &str, label: &str) -> Result<u32, String> {
    let s = v.strip_prefix("0x").unwrap_or(v);
    u32::from_str_radix(s, 16).map_err(|e| format!("{label} 非法 32HEX: {e}"))
}

fn hash16_arg(args: &[String], key: &str, label: &str) -> Result<[u8; 16], String> {
    let raw = opt(args, key).ok_or_else(|| format!("{key} 缺 32HEX（{label}）"))?;
    let s = raw.strip_prefix("0x").unwrap_or(raw);
    if s.len() != 32 {
        return Err(format!("{key} 必须是 32 个十六进制字符，got {}", s.len()));
    }
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot =
            u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|e| format!("{key} 非法: {e}"))?;
    }
    Ok(out)
}

fn parse_endpoint(raw: &str) -> Result<SocketAddrV4, String> {
    let (h, p) = raw
        .rsplit_once(':')
        .ok_or_else(|| format!("端点非法: {raw}"))?;
    let ip: Ipv4Addr = h.parse().map_err(|e| format!("IP 非法: {e}"))?;
    let port: u16 = p.parse().map_err(|e| format!("端口非法: {e}"))?;
    Ok(SocketAddrV4::new(ip, port))
}

fn parse_ipv4(raw: &str) -> Result<u32, String> {
    let ip: Ipv4Addr = raw.parse().map_err(|e| format!("IP 非法: {e}"))?;
    Ok(u32::from(ip))
}

// ---------------------------------------------------------------------------
// P0-03 callback wire helpers
// ---------------------------------------------------------------------------

/// 解析 OP_LOGINREQUEST 负载固定前缀 `<userhash16><clientid u32><port u16><tagcount u32>`。
fn login_prefix(payload: &[u8]) -> Result<([u8; 16], u32, u16), String> {
    if payload.len() < 26 {
        return Err(format!("login payload 太短: {}B", payload.len()));
    }
    let mut user_hash = [0u8; 16];
    user_hash.copy_from_slice(&payload[..16]);
    let client_id = u32::from_le_bytes([payload[16], payload[17], payload[18], payload[19]]);
    let port = u16::from_le_bytes([payload[20], payload[21]]);
    Ok((user_hash, client_id, port))
}

fn send_id_change(stream: &mut TcpStream, id: u32) -> Result<(), String> {
    let mut payload = Vec::with_capacity(16);
    payload.extend_from_slice(&id.to_le_bytes());
    payload.extend_from_slice(&srv::DEFAULT_SERVER_FLAGS.to_le_bytes());
    payload.extend_from_slice(&4662u32.to_le_bytes()); // aux port
    payload.extend_from_slice(&0u32.to_le_bytes()); // client ip (unknown here)
    let frame = srv::frame(srv::OP_IDCHANGE, &payload)?;
    stream
        .write_all(&frame)
        .map_err(|e| format!("写 0x40 IDCHANGE: {e}"))?;
    stream.flush().map_err(|e| format!("flush 0x40: {e}"))
}

/// 受控 callback relay：本机真实 TCP，按 eMule 0.60d `ServerSocket.cpp`
/// 的 `0x1C CALLBACKREQUEST -> 0x35 CALLBACKREQUESTED` 语义路由。
/// 先连接的客户端被当作 LowID A，后连接的当作 HighID B；两者的登录端口从
/// 0x01 负载读取；0x35 的 IP 用 A 在 relay 上的真实观测 IP。
fn callback_relay_server(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--listen").ok_or(
        "用法: compat callback relay-server --listen 0.0.0.0:PORT [--low-id N] [--high-id N] [--extended] [--timeout-ms N]"
    )?;
    let endpoint = parse_endpoint(raw)?;
    let budget = timeout_ms(args)?;
    let low_id = match opt(args, "--low-id") {
        Some(v) => parse_u32_arg(v, "--low-id")?,
        None => 0x00ab_cdef,
    };
    let high_id = match opt(args, "--high-id") {
        Some(v) => parse_u32_arg(v, "--high-id")?,
        None => 0x0100_0002,
    };
    if !cb::is_low_id(low_id) || cb::is_low_id(high_id) {
        return Err("relay 需要 --low-id < 0x01000000 且 --high-id >= 0x01000000".into());
    }
    let extended = has(args, "--extended");

    let listener =
        TcpListener::bind(endpoint).map_err(|e| format!("绑定 relay {endpoint}: {e}"))?;
    // 两个登录线程：各读 0x01，回 0x40，再把「已登录连接」交给主线程。
    let (tx, rx) = mpsc::channel::<Result<(TcpStream, [u8; 16], u32, u16, String), String>>();
    for _ in 0..2 {
        let tx = tx.clone();
        let budget = budget;
        let listener = listener
            .try_clone()
            .map_err(|e| format!("clone listener: {e}"))?;
        thread::spawn(move || {
            let result = (|| -> Result<(TcpStream, [u8; 16], u32, u16, String), String> {
                let (mut stream, peer) = listener
                    .accept()
                    .map_err(|e| format!("relay accept: {e}"))?;
                stream
                    .set_read_timeout(Some(budget))
                    .map_err(|e| format!("relay read timeout: {e}"))?;
                let login =
                    srv::read_frame(&mut stream).map_err(|e| format!("relay 读 0x01: {e}"))?;
                if login.opcode != srv::OP_LOGINREQUEST {
                    return Err(format!("relay 期望 0x01，收到 0x{:02x}", login.opcode));
                }
                let (user_hash, declared_id, port) = login_prefix(&login.payload)?;
                let id = match declared_id {
                    ROLE_A_MARKER => low_id,
                    ROLE_B_MARKER => high_id,
                    other => return Err(format!("未知角色标记 0x{other:08x}")),
                };
                send_id_change(&mut stream, id)?;
                Ok((stream, user_hash, declared_id, port, peer.to_string()))
            })();
            let _ = tx.send(result);
        });
    }
    drop(tx);

    let mut clients = Vec::new();
    for _ in 0..2 {
        clients.push(rx.recv().map_err(|_| "relay 登录线程退出".to_string())??);
    }
    // 按登录包里的角色标记区分 A/B，不依赖连接先后顺序。
    let mut a_client = None;
    let mut b_client = None;
    for c in clients {
        match c.2 {
            ROLE_A_MARKER => a_client = Some(c),
            ROLE_B_MARKER => b_client = Some(c),
            _ => {}
        }
    }
    let (mut a_stream, a_hash, a_declared, a_port, a_peer) =
        a_client.ok_or("未收到 LowID A 的角色标记")?;
    let (mut b_stream, _b_hash, b_declared, _b_port, b_peer) =
        b_client.ok_or("未收到目标 B 的角色标记")?;

    let a_observed_ip = match a_stream.peer_addr() {
        Ok(std::net::SocketAddr::V4(addr)) => addr.ip().octets(),
        _ => {
            let o: Ipv4Addr = a_peer
                .split(':')
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(Ipv4Addr::LOCALHOST);
            o.octets()
        }
    };

    // 读 A 的 0x1C（target = B 的 ID）。
    let req = ewire::read_packet(&mut a_stream).map_err(|e| format!("relay 读 A 的 0x1C: {e}"))?;
    if req.opcode != cb::OP_CALLBACKREQUEST {
        return Err(format!("relay 期望 A 的 0x1C，收到 0x{:02x}", req.opcode));
    }
    let target_id =
        cb::parse_callback_request(&req.payload).map_err(|e| format!("解析 0x1C: {e}"))?;
    let target_matches = target_id == high_id;

    // 构造 0x35：legacy 6B 或 extended 23B（crypt options + A userhash）。
    let payload = if extended {
        cb::build_callback_requested(
            a_observed_ip,
            a_port,
            Some(cb::CRYPT_SUPPORT | cb::CRYPT_REQUEST),
            Some(a_hash),
        )
        .map_err(|e| e.to_string())?
    } else {
        cb::build_callback_requested(a_observed_ip, a_port, None, None)
            .map_err(|e| e.to_string())?
    };
    let frame = ewire::frame(ewire::PROT_EDONKEY, cb::OP_CALLBACKREQUESTED, &payload);
    ewire::send_packet(
        &mut b_stream,
        ewire::PROT_EDONKEY,
        cb::OP_CALLBACKREQUESTED,
        &payload,
    )
    .map_err(|e| format!("relay 发 0x35 给 B: {e}"))?;

    Ok(module_json("callback", "P0-03", "relay-server", vec![
        ("source", Json::s("受控 eD2k relay（按 eMule 0.60d 0x1C→0x35 语义）；非公网 eMule server")),
        ("listen", Json::s(raw)),
        ("assigned_low_id", Json::s(format!("0x{low_id:08x}"))),
        ("assigned_high_id", Json::s(format!("0x{high_id:08x}"))),
        ("a", Json::obj(vec![
            ("peer", Json::s(&a_peer)),
            ("observed_ip", Json::s(&Ipv4Addr::from(a_observed_ip).to_string())),
            ("declared_id", Json::s(format!("0x{a_declared:08x}"))),
            ("login_tcp_port", Json::n(a_port as f64)),
            ("user_hash", Json::s(&hex(&a_hash))),
        ])),
        ("b", Json::obj(vec![
            ("peer", Json::s(&b_peer)),
            ("declared_id", Json::s(format!("0x{b_declared:08x}"))),
        ])),
        ("callback_request", Json::obj(vec![
            ("opcode", Json::s("0x1c")),
            ("target_id", Json::s(format!("0x{target_id:08x}"))),
            ("target_matches_b", Json::b(target_matches)),
            ("frame_len", Json::n(req.payload.len() as f64)),
        ])),
        ("callback_requested", Json::obj(vec![
            ("opcode", Json::s("0x35")),
            ("form", Json::s(if extended { "extended-23B" } else { "legacy-6B" })),
            ("payload_len", Json::n(payload.len() as f64)),
            ("frame_len", Json::n(frame.len() as f64)),
            ("carried_ip", Json::s(&Ipv4Addr::from(a_observed_ip).to_string())),
            ("carried_port", Json::n(a_port as f64)),
        ])),
        ("boundary_note", Json::s(
            "relay 是本项目受控实现；0x35 被真实发到 B 的 socket。不判 pass，不证明公网 server 行为。"
        )),
    ]))
}

/// LowID 客户端 A：登录 relay 取 LowID，监听回连端口，发 `0x1C(target_id)`，
/// 等待目标 B 真实 TCP 回连并完成 eD2k hello 握手。
fn callback_lowid_client(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--relay")
        .ok_or("用法: compat callback lowid-client --relay IP:PORT --callback-port N --target-id 32HEX --user-hash 32HEX [--peer-hash 32HEX] [--nick N] [--timeout-ms N]")?;
    let relay = parse_endpoint(raw)?;
    let budget = timeout_ms(args)?;
    let callback_port: u16 = opt(args, "--callback-port")
        .ok_or("--callback-port 缺端口号")?
        .parse()
        .map_err(|e| format!("--callback-port 非法: {e}"))?;
    if callback_port == 0 {
        return Err("--callback-port 必须非零".into());
    }
    let target_id = match opt(args, "--target-id") {
        Some(v) => parse_u32_arg(v, "--target-id")?,
        None => return Err("--target-id 缺 32HEX（B 的 HighID）".into()),
    };
    let user_hash = hash16_arg(args, "--user-hash", "本客户端 userhash")?;
    let peer_hash = hash16_arg(args, "--peer-hash", "目标 B 的 userhash")?;
    let nick = opt(args, "--nick").unwrap_or("cr-lowid-A");

    // 先绑定回连监听端口（登录时对外声明的就是它）。
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, callback_port))
        .map_err(|e| format!("绑定回连端口 {callback_port}: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("设置回连监听非阻塞: {e}"))?;

    let hello = ewire::default_hello(user_hash, callback_port, 0, 0, nick);
    let mut stream = TcpStream::connect(relay).map_err(|e| format!("连接 relay {relay}: {e}"))?;
    stream
        .set_read_timeout(Some(budget))
        .map_err(|e| format!("设置 relay 读超时: {e}"))?;
    let sh = srv::ServerHello::new(user_hash, ROLE_A_MARKER, callback_port, nick);
    let login_frame = srv::login_frame(&sh)?;
    stream
        .write_all(&login_frame)
        .map_err(|e| format!("发 0x01: {e}"))?;
    let id_change = srv::read_frame(&mut stream).map_err(|e| format!("读 0x40 IDCHANGE: {e}"))?;
    if id_change.opcode != srv::OP_IDCHANGE {
        return Err(format!("期望 0x40，收到 0x{:02x}", id_change.opcode));
    }
    let assigned = srv::parse_id_change(&id_change.payload)?;
    if assigned.is_high_id() {
        return Err(format!(
            "relay 给 A 分配了 HighID 0x{:08x}",
            assigned.client_id
        ));
    }

    // 发 0x1C(B 的 ID)。
    let body = cb::build_callback_request(target_id);
    let req_frame = ewire::frame(ewire::PROT_EDONKEY, cb::OP_CALLBACKREQUEST, &body);
    ewire::send_packet(
        &mut stream,
        ewire::PROT_EDONKEY,
        cb::OP_CALLBACKREQUEST,
        &body,
    )
    .map_err(|e| format!("发 0x1C: {e}"))?;

    // 等 B 真实回连。
    let started = Instant::now();
    let mut callback_peer = String::new();
    let mut hello_seen = Json::Null;
    let mut hello_answer_sent = false;
    let mut last_error = String::new();
    while started.elapsed() < budget && hello_seen == Json::Null {
        match listener.accept() {
            Ok((mut cb_stream, peer)) => {
                callback_peer = peer.to_string();
                cb_stream
                    .set_read_timeout(Some(budget))
                    .map_err(|e| format!("设置回连读超时: {e}"))?;
                match ewire::read_packet(&mut cb_stream) {
                    Ok(pkt) if pkt.opcode == ewire::op::HELLO => {
                        match ewire::parse_hello(&pkt.payload, true) {
                            Ok(peer_hello) => {
                                let matches = peer_hello.user_hash == peer_hash;
                                // 回 0x4C HELLOANSWER。
                                let answer = ewire::hello_answer_frame(&hello);
                                if cb_stream.write_all(&answer).is_ok() {
                                    hello_answer_sent = true;
                                }
                                hello_seen = Json::obj(vec![
                                    ("opcode", Json::s("0x01")),
                                    ("peer_user_hash", Json::s(&hex(&peer_hello.user_hash))),
                                    ("peer_hash_matches", Json::b(matches)),
                                    ("peer_user_hash_expected", Json::s(&hex(&peer_hash))),
                                    ("peer_tcp_port", Json::n(peer_hello.tcp_port as f64)),
                                    ("tag_count", Json::n(peer_hello.tags.len() as f64)),
                                    ("frame_len", Json::n(pkt.payload.len() as f64)),
                                ]);
                            }
                            Err(e) => last_error = format!("解析回连 0x01 hello: {e}"),
                        }
                    }
                    Ok(pkt) => last_error = format!("回连首包不是 0x01，而是 0x{:02x}", pkt.opcode),
                    Err(e) => last_error = format!("读回连 hello: {e}"),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                last_error = format!("accept 回连: {e}");
                break;
            }
        }
    }

    Ok(module_json("callback", "P0-03", "lowid-client", vec![
        ("source", Json::s("真实 TCP：登录 relay 取 LowID → 发 0x1C(B) → 等 B 跨机回连 → 0x01/0x4C hello 握手")),
        ("relay", Json::s(raw)),
        ("assigned_low_id", Json::s(format!("0x{:08x}", assigned.client_id))),
        ("is_low_id", Json::b(cb::is_low_id(assigned.client_id))),
        ("callback_listen_port", Json::n(callback_port as f64)),
        ("target_id", Json::s(format!("0x{target_id:08x}"))),
        ("callback_request_frame_len", Json::n(req_frame.len() as f64)),
        ("elapsed_ms", Json::n(started.elapsed().as_millis() as f64)),
        ("callback_peer", Json::s(&callback_peer)),
        ("callback_connected", Json::b(!callback_peer.is_empty())),
        ("hello", hello_seen),
        ("hello_answer_sent", Json::b(hello_answer_sent)),
        ("read_stopped", Json::s(&last_error)),
        ("boundary_note", Json::s(
            "relay 为受控实现；0x1C→0x35 与跨机回连是真实 socket。不判 pass，不外推公网 server。"
        )),
    ]))
}

/// 目标客户端 B：登录 relay 取 HighID，等 0x35，用 stack::CallbackController
/// 解析成连接提示，再真实 TCP 回连 A 并发送 eD2k hello。
fn callback_target(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--relay")
        .ok_or("用法: compat callback callback-target --relay IP:PORT --user-hash 32HEX --peer-hash 32HEX [--expect-id 32HEX] [--timeout-ms N]")?;
    let relay = parse_endpoint(raw)?;
    let budget = timeout_ms(args)?;
    let user_hash = hash16_arg(args, "--user-hash", "本客户端 userhash")?;
    let peer_hash = hash16_arg(args, "--peer-hash", "LowID A 的 userhash")?;
    let expected_id = match opt(args, "--expect-id") {
        Some(v) => Some(parse_u32_arg(v, "--expect-id")?),
        None => None,
    };

    let mut stream = TcpStream::connect(relay).map_err(|e| format!("连接 relay {relay}: {e}"))?;
    stream
        .set_read_timeout(Some(budget))
        .map_err(|e| format!("设置读超时: {e}"))?;
    let sh = srv::ServerHello::new(user_hash, ROLE_B_MARKER, 4662, "cr-target-B");
    let login_frame = srv::login_frame(&sh)?;
    stream
        .write_all(&login_frame)
        .map_err(|e| format!("发 0x01: {e}"))?;
    let id_change = srv::read_frame(&mut stream).map_err(|e| format!("读 0x40 IDCHANGE: {e}"))?;
    if id_change.opcode != srv::OP_IDCHANGE {
        return Err(format!("期望 0x40，收到 0x{:02x}", id_change.opcode));
    }
    let assigned = srv::parse_id_change(&id_change.payload)?;
    let id_matches = expected_id.map(|e| e == assigned.client_id);

    // 等 0x35。
    let req = ewire::read_packet(&mut stream).map_err(|e| format!("读 0x35: {e}"))?;
    if req.opcode != cb::OP_CALLBACKREQUESTED {
        return Err(format!("期望 0x35，收到 0x{:02x}", req.opcode));
    }
    let mut controller = stack::CallbackController::new(assigned.client_id);
    let event = controller
        .observe(&req)
        .map_err(|e| format!("CallbackController 解析 0x35: {e}"))?;
    let hint = controller
        .connection_hint()
        .ok_or("CallbackController 未产生连接提示")?;
    let callback_ip = hint.ip.ok_or("0x35 未携带 IP")?;
    let callback_port = hint.port;
    if callback_port == 0 {
        return Err("0x35 回连端口为 0".into());
    }

    // 真实 TCP 回连 A。
    let dest = SocketAddrV4::new(Ipv4Addr::from(callback_ip), callback_port);
    let mut cb_stream = TcpStream::connect_timeout(&std::net::SocketAddr::V4(dest), budget)
        .map_err(|e| format!("回连 A {dest}: {e}"))?;
    cb_stream
        .set_read_timeout(Some(budget))
        .map_err(|e| format!("设置回连读超时: {e}"))?;
    let hello = ewire::default_hello(user_hash, 4662, 0, 0, "cr-target-B");
    let hello_frame = ewire::hello_frame(&hello);
    cb_stream
        .write_all(&hello_frame)
        .map_err(|e| format!("发 0x01 hello: {e}"))?;
    let answer =
        ewire::read_packet(&mut cb_stream).map_err(|e| format!("读 0x4C helloanswer: {e}"))?;
    let answer_ok = answer.opcode == ewire::op::HELLOANSWER;
    let parsed_answer = if answer_ok {
        ewire::parse_hello(&answer.payload, false).ok()
    } else {
        None
    };

    Ok(module_json("callback", "P0-03", "callback-target", vec![
        ("source", Json::s("真实 TCP：登录 relay 取 HighID → 收 0x35 → CallbackController 连接提示 → 跨机回连 A 并 0x01/0x4C 握手")),
        ("relay", Json::s(raw)),
        ("assigned_id", Json::s(format!("0x{:08x}", assigned.client_id))),
        ("is_high_id", Json::b(!cb::is_low_id(assigned.client_id))),
        ("expect_id_matches", Json::s(id_matches.map(|b| b.to_string()).unwrap_or_default())),
        ("callback_frame_opcode", Json::s("0x35")),
        ("callback_frame_len", Json::n(req.payload.len() as f64)),
        ("callback_event", Json::s(&format!("{event:?}"))),
        ("connection_hint_kind", Json::s(hint.kind)),
        ("callback_dest", Json::s(&dest.to_string())),
        ("hello_frame_len", Json::n(hello_frame.len() as f64)),
        ("hello_answer_opcode", Json::s(&format!("0x{:02x}", answer.opcode))),
        ("hello_answer_ok", Json::b(answer_ok)),
        ("hello_answer_peer_hash", Json::s(&parsed_answer.as_ref()
            .map(|h| hex(&h.user_hash)).unwrap_or_default())),
        ("hello_answer_peer_hash_matches", Json::b(parsed_answer.as_ref()
            .map(|h| h.user_hash == peer_hash).unwrap_or(false))),
        ("controller_state", Json::s(&format!("{:?}", controller.state()))),
        ("boundary_note", Json::s(
            "relay 为受控实现；0x35 解析与跨机回连是真实 socket。不判 pass，不外推公网 server。"
        )),
    ]))
}

/// 受控 buddy：在真实 UDP 上收 `0x94`，按 eMule `ClientUDPSocket.cpp:212-218`
/// 把观察到的源 IP/port 写回包体偏移 10..15，再以真实 TCP `0x9A` 回连。
/// 这是本项目受控实现，不声称真 eMule 已把发送方当作已验证 buddy。
fn reask_buddy(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--listen")
        .ok_or("用法: compat callback-live reask-buddy --listen IP:PORT [--timeout-ms N]")?;
    let listen = parse_endpoint(raw)?;
    let budget = timeout_ms(args)?;
    let udp = UdpSocket::bind(listen).map_err(|e| format!("绑定 UDP {listen}: {e}"))?;
    udp.set_read_timeout(Some(budget))
        .map_err(|e| format!("设置 UDP 读超时: {e}"))?;
    let listener = TcpListener::bind(listen).map_err(|e| format!("绑定 TCP {listen}: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("设置 TCP 非阻塞: {e}"))?;

    let mut buf = [0u8; 4096];
    let (n, src) = udp
        .recv_from(&mut buf)
        .map_err(|e| format!("收 0x94: {e}"))?;
    if n < 2 || buf[0] != ewire::PROT_EMULE || buf[1] != cb::OP_REASKCALLBACKUDP {
        return Err(format!(
            "期望 UDP [0xC5,0x94]，收到 {} 字节头 {:02x?}",
            n,
            &buf[..n.min(4)]
        ));
    }
    let reask = cb::parse_reask_callback_udp(&buf[2..n]).map_err(|e| format!("解析 0x94: {e}"))?;
    let src_ip = match src.ip() {
        IpAddr::V4(addr) => addr.octets(),
        IpAddr::V6(_) => return Err("0x94 来源不是 IPv4".into()),
    };
    // 与 eMule 相同：偏移 10..13 写 IP（网络序八字节），14..15 写 port（LE）。
    let tcp_payload =
        cb::build_reask_callback_tcp(src_ip, src.port(), &reask.file_hash, &reask.tail);
    let frame = ewire::frame(ewire::PROT_EDONKEY, cb::OP_REASKCALLBACKTCP, &tcp_payload);

    let mut stream =
        TcpStream::connect_timeout(&src, budget).map_err(|e| format!("0x9A 回连 {src}: {e}"))?;
    stream
        .write_all(&frame)
        .map_err(|e| format!("发 0x9A: {e}"))?;
    stream.flush().map_err(|e| format!("flush 0x9A: {e}"))?;

    Ok(module_json(
        "callback",
        "P0-03",
        "reask-buddy",
        vec![
            (
                "source",
                Json::s("真实 UDP 0x94 + 真实 TCP 0x9A；buddy 为本项目受控实现"),
            ),
            ("listen", Json::s(raw)),
            ("udp_peer", Json::s(&src.to_string())),
            ("udp_frame_len", Json::n(n as f64)),
            ("buddy_id", Json::s(&hex(&reask.buddy_id))),
            ("file_hash", Json::s(&hex(&reask.file_hash))),
            ("tail_len", Json::n(reask.tail.len() as f64)),
            (
                "rewritten_ip",
                Json::s(&format!(
                    "{}.{}.{}.{}",
                    src_ip[0], src_ip[1], src_ip[2], src_ip[3]
                )),
            ),
            ("rewritten_port", Json::n(src.port() as f64)),
            ("tcp_payload_len", Json::n(tcp_payload.len() as f64)),
            ("tcp_frame_len", Json::n(frame.len() as f64)),
            (
                "tcp_frame_hex_head",
                Json::s(&hex(&frame[..frame.len().min(24)])),
            ),
            (
                "boundary_note",
                Json::s("受控 buddy；0x9A 字节按 eMule 转发规则构造，不是真 eMule buddy 证明。"),
            ),
        ],
    ))
}

/// LowID 客户端：真实 UDP 发 `0x94`，同一端口真实 TCP 收 `0x9A`，用
/// `CallbackController` 解析连接提示。只记录观测，不判 callback 成功。
fn reask_client(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--host")
        .ok_or("用法: compat callback-live reask-client --host IP:PORT --bind-port N --buddy-id 32HEX --file-hash 32HEX [--timeout-ms N]")?;
    let target = parse_endpoint(raw)?;
    let bind_port: u16 = opt(args, "--bind-port")
        .ok_or("--bind-port 缺端口号")?
        .parse()
        .map_err(|e| format!("--bind-port 非法: {e}"))?;
    if bind_port == 0 {
        return Err("--bind-port 必须非零：eMule 以 UDP 源端口作为 TCP 回连端口".into());
    }
    let budget = timeout_ms(args)?;
    let buddy_id = hash16_arg(args, "--buddy-id", "buddy KadID")?;
    let file_hash = hash16_arg(args, "--file-hash", "请求文件 hash")?;
    let bind = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, bind_port);
    let udp = UdpSocket::bind(bind).map_err(|e| format!("绑定 UDP {bind_port}: {e}"))?;
    let listener = TcpListener::bind(bind).map_err(|e| format!("绑定 TCP {bind_port}: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("设置 TCP 非阻塞: {e}"))?;

    let payload = cb::build_reask_callback_udp(&buddy_id, &file_hash, &[]);
    let frame = ewire::udp_frame(ewire::PROT_EMULE, cb::OP_REASKCALLBACKUDP, &payload);
    udp.send_to(&frame, target)
        .map_err(|e| format!("发 0x94 到 {target}: {e}"))?;
    let sent_at = Instant::now();

    let mut controller = stack::CallbackController::new(0);
    let mut tcp_peer = String::new();
    let mut reask_tcp = Json::Null;
    let mut hint = Json::Null;
    let mut stop = String::new();
    while sent_at.elapsed() < budget && reask_tcp == Json::Null {
        match listener.accept() {
            Ok((mut stream, peer)) => {
                tcp_peer = peer.to_string();
                stream
                    .set_read_timeout(Some(budget))
                    .map_err(|e| format!("设置回连读超时: {e}"))?;
                let pkt = ewire::read_packet(&mut stream).map_err(|e| format!("读 0x9A: {e}"))?;
                let event = controller
                    .observe(&pkt)
                    .map_err(|e| format!("CallbackController 解析 0x9A: {e}"))?;
                reask_tcp = Json::obj(vec![
                    ("opcode", Json::s(&format!("0x{:02x}", pkt.opcode))),
                    ("payload_len", Json::n(pkt.payload.len() as f64)),
                    ("event", Json::s(&format!("{event:?}"))),
                    ("state", Json::s(&format!("{:?}", controller.state()))),
                ]);
                hint = match controller.connection_hint() {
                    Some(h) => Json::obj(vec![
                        ("kind", Json::s(h.kind)),
                        (
                            "ip",
                            Json::s(
                                &h.ip
                                    .map(|ip| format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]))
                                    .unwrap_or_default(),
                            ),
                        ),
                        ("port", Json::n(h.port as f64)),
                        (
                            "file_hash",
                            Json::s(&h.file_hash.map(|v| hex(&v)).unwrap_or_default()),
                        ),
                    ]),
                    None => Json::Null,
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                stop = format!("accept 0x9A: {e}");
                break;
            }
        }
    }

    Ok(module_json(
        "callback",
        "P0-03",
        "reask-client",
        vec![
            (
                "source",
                Json::s("真实 UDP 0x94 → 真实 TCP 0x9A → CallbackController 连接提示"),
            ),
            ("target", Json::s(raw)),
            ("bind_port", Json::n(bind_port as f64)),
            ("buddy_id", Json::s(&hex(&buddy_id))),
            ("file_hash", Json::s(&hex(&file_hash))),
            ("sent_frame_len", Json::n(frame.len() as f64)),
            ("sent_frame_hex", Json::s(&hex(&frame))),
            ("elapsed_ms", Json::n(sent_at.elapsed().as_millis() as f64)),
            ("tcp_peer", Json::s(&tcp_peer)),
            ("reask_tcp", reask_tcp),
            ("connection_hint", hint),
            ("read_stopped", Json::s(&stop)),
            (
                "boundary_note",
                Json::s("受控 buddy；不证明真 eMule 已验证 buddy 关系，不判 pass。"),
            ),
        ],
    ))
}

/// 受控 UDP-open 对端：真实 UDP 收 `0x95`，按请求里的 TCP 端口真实 TCP 回连
/// 并发 eD2k HELLO；对应 eMule `ClientUDPSocket.cpp:367-398 -> TryToConnect`。
fn direct_callback_peer(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--listen")
        .ok_or("用法: compat callback-live direct-peer --listen IP:PORT --user-hash 32HEX [--timeout-ms N]")?;
    let listen = parse_endpoint(raw)?;
    let budget = timeout_ms(args)?;
    let user_hash = hash16_arg(args, "--user-hash", "本对端 userhash")?;
    let udp = UdpSocket::bind(listen).map_err(|e| format!("绑定 UDP {listen}: {e}"))?;
    udp.set_read_timeout(Some(budget))
        .map_err(|e| format!("设置 UDP 读超时: {e}"))?;

    let mut buf = [0u8; 4096];
    let (n, src) = udp
        .recv_from(&mut buf)
        .map_err(|e| format!("收 0x95: {e}"))?;
    if n < 2 || buf[0] != ewire::PROT_EMULE || buf[1] != cb::OP_DIRECTCALLBACKREQ {
        return Err(format!(
            "期望 UDP [0xC5,0x95]，收到 {} 字节头 {:02x?}",
            n,
            &buf[..n.min(4)]
        ));
    }
    let req = cb::parse_direct_callback_req(&buf[2..n]).map_err(|e| format!("解析 0x95: {e}"))?;
    let ip = match src.ip() {
        IpAddr::V4(addr) => addr,
        IpAddr::V6(_) => return Err("0x95 来源不是 IPv4".into()),
    };
    let dest = SocketAddrV4::new(ip, req.tcp_port);
    let mut stream = TcpStream::connect_timeout(&std::net::SocketAddr::V4(dest), budget)
        .map_err(|e| format!("0x95 回连 {dest}: {e}"))?;
    stream
        .set_read_timeout(Some(budget))
        .map_err(|e| format!("设置回连读超时: {e}"))?;
    let hello = ewire::default_hello(user_hash, listen.port(), 0, 0, "cr-direct-peer");
    let frame = ewire::hello_frame(&hello);
    stream
        .write_all(&frame)
        .map_err(|e| format!("发 HELLO: {e}"))?;
    let answer = ewire::read_packet(&mut stream).map_err(|e| format!("读 HELLOANSWER: {e}"))?;
    let answer_hash = if answer.opcode == ewire::op::HELLOANSWER {
        ewire::parse_hello(&answer.payload, false)
            .ok()
            .map(|h| hex(&h.user_hash))
            .unwrap_or_default()
    } else {
        String::new()
    };

    Ok(module_json(
        "callback",
        "P0-03",
        "direct-peer",
        vec![
            (
                "source",
                Json::s("真实 UDP 0x95 → 按包内 TCP 端口真实 TCP 回连 → eD2k HELLO/0x4C"),
            ),
            ("listen", Json::s(raw)),
            ("udp_peer", Json::s(&src.to_string())),
            ("udp_frame_len", Json::n(n as f64)),
            ("requested_tcp_port", Json::n(req.tcp_port as f64)),
            ("requested_userhash", Json::s(&hex(&req.userhash))),
            (
                "connect_options",
                Json::s(&format!("0x{:02x}", req.connect_options)),
            ),
            ("crypt_support", Json::b(req.crypt_support())),
            ("crypt_request", Json::b(req.crypt_request())),
            ("crypt_require", Json::b(req.crypt_require())),
            ("direct_udp_callback", Json::b(req.direct_udp_callback())),
            ("tcp_dest", Json::s(&dest.to_string())),
            ("hello_frame_len", Json::n(frame.len() as f64)),
            (
                "hello_answer_opcode",
                Json::s(&format!("0x{:02x}", answer.opcode)),
            ),
            ("hello_answer_userhash", Json::s(&answer_hash)),
            (
                "boundary_note",
                Json::s("受控 UDP-open 对端；不证明真 eMule 的 callback 许可策略，不判 pass。"),
            ),
        ],
    ))
}

/// LowID 客户端：真实 UDP 发 `0x95`，同一端口真实 TCP 等回连 HELLO。
fn direct_client(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--host")
        .ok_or("用法: compat callback-live direct-client --host IP:PORT --bind-port N --user-hash 32HEX [--connect-options 0xNN] [--timeout-ms N]")?;
    let target = parse_endpoint(raw)?;
    let bind_port: u16 = opt(args, "--bind-port")
        .ok_or("--bind-port 缺端口号")?
        .parse()
        .map_err(|e| format!("--bind-port 非法: {e}"))?;
    if bind_port == 0 {
        return Err("--bind-port 必须非零：0x95 携带本端 TCP 监听端口".into());
    }
    let budget = timeout_ms(args)?;
    let user_hash = hash16_arg(args, "--user-hash", "本端 userhash")?;
    let connect_options = match opt(args, "--connect-options") {
        Some(v) => {
            let s = v.strip_prefix("0x").unwrap_or(v);
            u8::from_str_radix(s, 16).map_err(|e| format!("--connect-options 非法: {e}"))?
        }
        None => cb::CRYPT_SUPPORT,
    };
    let bind = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, bind_port);
    let udp = UdpSocket::bind(bind).map_err(|e| format!("绑定 UDP {bind_port}: {e}"))?;
    let listener = TcpListener::bind(bind).map_err(|e| format!("绑定 TCP {bind_port}: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("设置 TCP 非阻塞: {e}"))?;

    let payload = cb::build_direct_callback_req(bind_port, &user_hash, connect_options);
    let frame = ewire::udp_frame(ewire::PROT_EMULE, cb::OP_DIRECTCALLBACKREQ, &payload);
    udp.send_to(&frame, target)
        .map_err(|e| format!("发 0x95 到 {target}: {e}"))?;
    let sent_at = Instant::now();

    let our_hello = ewire::default_hello(user_hash, bind_port, 0, 0, "cr-direct-client");
    let answer_frame = ewire::hello_answer_frame(&our_hello);
    let mut tcp_peer = String::new();
    let mut hello = Json::Null;
    let mut answer_sent = false;
    let mut stop = String::new();
    while sent_at.elapsed() < budget && hello == Json::Null {
        match listener.accept() {
            Ok((mut stream, peer)) => {
                tcp_peer = peer.to_string();
                stream
                    .set_read_timeout(Some(budget))
                    .map_err(|e| format!("设置回连读超时: {e}"))?;
                let pkt =
                    ewire::read_packet(&mut stream).map_err(|e| format!("读回连 HELLO: {e}"))?;
                if pkt.opcode != ewire::op::HELLO {
                    stop = format!("回连首包不是 0x01，而是 0x{:02x}", pkt.opcode);
                    break;
                }
                let parsed = ewire::parse_hello(&pkt.payload, true)
                    .map_err(|e| format!("解析回连 HELLO: {e}"))?;
                hello = Json::obj(vec![
                    ("opcode", Json::s("0x01")),
                    ("peer_user_hash", Json::s(&hex(&parsed.user_hash))),
                    (
                        "hash_matches_expected",
                        Json::b(parsed.user_hash == user_hash),
                    ),
                    ("peer_tcp_port", Json::n(parsed.tcp_port as f64)),
                    ("frame_len", Json::n(pkt.payload.len() as f64)),
                ]);
                if stream.write_all(&answer_frame).is_ok() {
                    answer_sent = true;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                stop = format!("accept 回连: {e}");
                break;
            }
        }
    }

    Ok(module_json(
        "callback",
        "P0-03",
        "direct-client",
        vec![
            (
                "source",
                Json::s("真实 UDP 0x95 → 对端按包内 TCP 端口回连 → 0x01/0x4C hello"),
            ),
            ("target", Json::s(raw)),
            ("bind_port", Json::n(bind_port as f64)),
            ("user_hash", Json::s(&hex(&user_hash))),
            (
                "connect_options",
                Json::s(&format!("0x{:02x}", connect_options)),
            ),
            ("sent_frame_len", Json::n(frame.len() as f64)),
            ("sent_frame_hex", Json::s(&hex(&frame))),
            ("elapsed_ms", Json::n(sent_at.elapsed().as_millis() as f64)),
            ("tcp_peer", Json::s(&tcp_peer)),
            ("hello", hello),
            ("hello_answer_sent", Json::b(answer_sent)),
            ("read_stopped", Json::s(&stop)),
            (
                "boundary_note",
                Json::s("受控 UDP-open 对端；不证明真 eMule 接受 direct callback，不判 pass。"),
            ),
        ],
    ))
}

pub fn run_callback_live(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        Some("relay-server") => callback_relay_server(args),
        Some("lowid-client") => callback_lowid_client(args),
        Some("callback-target") => callback_target(args),
        Some("reask-buddy") => reask_buddy(args),
        Some("reask-client") => reask_client(args),
        Some("direct-peer") => direct_callback_peer(args),
        Some("direct-client") => direct_client(args),
        Some(other) => Err(format!(
            "未知 callback-live 子命令 {other}；可用: relay-server | lowid-client | callback-target | reask-buddy | reask-client | direct-peer | direct-client"
        )),
        None => Err("用法: compat callback-live <relay-server|lowid-client|callback-target|reask-buddy|reask-client|direct-peer|direct-client> ...".into()),
    }
}

// ---------------------------------------------------------------------------
// P0-04 secure identification over real TCP (injected keys)
// ---------------------------------------------------------------------------

const K_A_N: &str = "90b3c857e039612697f5dd4d3294634572c84e9118f6de205d4e60aa1908dc510b373f58cf0c34ee8550617f89922cc3";
const K_A_D: &str = "772aa4fd130213c56e15c54ea21fd9484068b92c32ad2f64a8fa55425b77b4f0980959a0ac747950a58e78f9d5375641";
const K_B_N: &str = "b1aadeccff8b733e1ebc82230cc28a8030b7f7c8163a283f4cff82711dbe51212d73b4e026dbc7abb871e7fc4c10f853";
const K_B_D: &str = "14e6ed090f0158da21bbd3132ead79b4ba6fff087b15e69dd613b4dcda2fe7f2d3570d29879218c5eb7a82222205aa01";

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0))
        .collect()
}

fn key(name: &str) -> Result<si::RsaKeyPair, String> {
    match name {
        "a" | "A" => si::RsaKeyPair::from_components(&unhex(K_A_N), 17, &unhex(K_A_D))
            .map_err(|e| format!("key A: {e}")),
        "b" | "B" => si::RsaKeyPair::from_components(&unhex(K_B_N), 17, &unhex(K_B_D))
            .map_err(|e| format!("key B: {e}")),
        other => Err(format!("未知密钥 {other}；可用 a|b")),
    }
}

fn send_ident<S: Write>(stream: &mut S, opcode: u8, payload: &[u8]) -> Result<(), String> {
    ewire::send_packet(stream, ewire::PROT_EMULE, opcode, payload)
}

fn run_secure_ident_emule_probe(args: &[String]) -> Result<Json, String> {
    let host = opt(args, "--host").ok_or("secure-ident emule-probe 缺 --host ip:port")?;
    let addr = parse_endpoint(&host)?;
    let key_path = opt(args, "--cryptkey").ok_or("缺 --cryptkey <path>")?;
    let key_bytes = std::fs::read(&key_path).map_err(|e| format!("读 cryptkey {key_path}: {e}"))?;
    let key = si::RsaKeyPair::from_cryptkey_file(&key_bytes)
        .map_err(|e| format!("解析 cryptkey {key_path}: {e}"))?;
    let user_hash = hash16_arg(args, "--user-hash", "我方 userhash")?;
    let timeout = timeout_ms(args)?;
    let request_file = match opt(args, "--request-file") {
        Some(v) => Some(hash16_arg(
            &["--request-file".to_string(), v.to_string()],
            "--request-file",
            "请求文件 MD4",
        )?),
        None => None,
    };

    let mut stream = TcpStream::connect(std::net::SocketAddr::V4(addr))
        .map_err(|e| format!("连接 {addr}: {e}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| format!("set_read_timeout: {e}"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| format!("set_write_timeout: {e}"))?;

    let hello = ewire::hello_with_secure_ident(ewire::default_hello(
        user_hash,
        4662,
        0,
        0,
        "cr-secid",
    ));
    stream
        .write_all(&ewire::hello_frame(&hello))
        .map_err(|e| format!("发 HELLO: {e}"))?;

    let mut support = 1u8;
    let mut hello_answer = false;
    let mut session = si::SecureIdentSession::new(support);
    let mut credits = si::ClientCredits::new(user_hash);
    let own_challenge =
        cr_ed2k::obfuscation::random_u32().map_err(|e| format!("OS challenge: {e}"))?;
    credits
        .set_challenge_for(own_challenge)
        .map_err(|e| format!("记录我方 challenge: {e}"))?;
    let state_payload = si::encode_sec_ident_state_packet(
        si::SecureIdentState::KeyAndSignatureNeeded,
        own_challenge,
    )
    .map_err(|e| format!("构造 0x87: {e}"))?;
    let mut started = false;

    // eMule's VerifyIdent uses GetLocalIP() for CRYPT_CIP_REMOTECLIENT when our
    // side is LowID. Use the real socket source address so the v2 IP octets are
    // reproducible instead of silently signing/verifying 0.0.0.0.
    let local_ip = match stream.local_addr() {
        Ok(std::net::SocketAddr::V4(a)) => u32::from(*a.ip()),
        _ => 0,
    };
    let peer_client_id = match opt(args, "--peer-client-id") {
        Some(s) => parse_ipv4(&s)?,
        None => 0,
    };
    let mut ctx = si::ChallengeContext {
        support_flags: support,
        local_client_id: 0,
        local_is_low_id: true,
        local_ip,
        remote_ip: u32::from(*addr.ip()),
        peer_client_id,
    };
    let mut sent_public_key = false;
    let mut sent_signature = false;
    let mut verified = false;
    let mut frames = Vec::new();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let packet = match ewire::read_packet(&mut stream) {
            Ok(p) => p,
            Err(e) => {
                frames.push(format!("read-stop:{e}"));
                break;
            }
        };
        match packet.opcode {
            si::OP_SECIDENTSTATE => {
                frames.push(format!("0x87:{}", hex(&packet.payload)));
                let actions = session
                    .on_sec_ident_state(&mut credits, &packet.payload)
                    .map_err(|e| format!("处理 0x87: {e}"))?;
                for action in actions {
                    if action == si::IdentAction::SendSignature && credits.secure_ident_len() > 0 {
                        let payload = session
                            .make_signature_packet(&credits, &key, &ctx)
                            .map_err(|e| format!("构造 0x86: {e}"))?;
                        send_ident(&mut stream, si::OP_SIGNATURE, &payload)?;
                        sent_signature = true;
                    }
                }
            }
            si::OP_PUBLICKEY => {
                frames.push(format!("0x85:{}", hex(&packet.payload)));
                let actions = session
                    .on_public_key(&mut credits, &packet.payload)
                    .map_err(|e| format!("处理 0x85: {e}"))?;
                if actions.contains(&si::IdentAction::SendSignature) {
                    if !sent_public_key {
                        let payload = si::encode_public_key_packet(key.public_key_der())
                            .map_err(|e| format!("构造 0x85: {e}"))?;
                        send_ident(&mut stream, si::OP_PUBLICKEY, &payload)?;
                        sent_public_key = true;
                    }
                    if !sent_signature {
                        let payload = session
                            .make_signature_packet(&credits, &key, &ctx)
                            .map_err(|e| format!("构造 0x86: {e}"))?;
                        send_ident(&mut stream, si::OP_SIGNATURE, &payload)?;
                        sent_signature = true;
                    }
                }
            }
            si::OP_SIGNATURE => {
                frames.push(format!("0x86:{}", hex(&packet.payload)));
                verified = session
                    .on_signature(
                        &mut credits,
                        &key,
                        &packet.payload,
                        u32::from(*addr.ip()),
                        &ctx,
                    )
                    .map_err(|e| format!("验证 0x86: {e}"))?;
            }
            ewire::op::HELLOANSWER => {
                frames.push(format!("0x4c:{}", hex(&packet.payload)));
                hello_answer = true;
                if let Ok(h) = ewire::parse_hello(&packet.payload, false) {
                    support = ewire::secure_ident_support_flags(&h).max(1);
                    ctx.support_flags = support;
                }
                if !started {
                    started = true;
                    let actions = session
                        .on_sec_ident_state(&mut credits, &state_payload)
                        .map_err(|e| format!("own 0x87: {e}"))?;
                    // eMule 收到 state 2 会先回自己的 0x85；这里只推进本地
                    // 状态到 SignatureNeeded，公钥改为在收到 0x85 后再发。
                    if actions.contains(&si::IdentAction::SendPublicKey) {
                        let _ = session
                            .make_public_key_packet(&key)
                            .map_err(|e| format!("本地状态推进: {e}"))?;
                    }
                    send_ident(&mut stream, si::OP_SECIDENTSTATE, &state_payload)?;
                }
            }
            other => frames.push(format!("0x{other:02x}:{}", hex(&packet.payload))),
        }
    }

    // P0-04：signed ident 之后可选发一次 STARTUPLOADREQ。只为观察真 eMule
    // 是否把该 userhash 计入 credit；帧内容仅记录 opcode/长度，不解析文件块。
    let mut file_request_sent = false;
    let mut post_request_frames: Vec<String> = Vec::new();
    if verified {
        if let Some(file_hash) = request_file {
            ewire::send_packet(
                &mut stream,
                ewire::PROT_EDONKEY,
                ewire::op::STARTUPLOADREQ,
                &file_hash,
            )
            .map_err(|e| format!("发 OP_STARTUPLOADREQ: {e}"))?;
            file_request_sent = true;
            let post_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < post_deadline {
                let packet = match ewire::read_packet(&mut stream) {
                    Ok(p) => p,
                    Err(e) => {
                        post_request_frames.push(format!("read-stop:{e}"));
                        break;
                    }
                };
                post_request_frames.push(format!(
                    "0x{:02x}:len={}",
                    packet.opcode,
                    packet.payload.len()
                ));
            }
        }
    }

    Ok(module_json(
        "secure-ident",
        "P0-04",
        "emule-probe",
        vec![
            ("host", Json::s(host)),
            ("cryptkey_path", Json::s(key_path)),
            ("user_hash", Json::s(&hex(&user_hash))),
            ("hello_answer", Json::b(hello_answer)),
            ("support_flags", Json::n(support as f64)),
            ("own_challenge", Json::s(format!("{own_challenge:08x}"))),
            ("local_ip", Json::s(format!("{local_ip:08x}"))),
            ("peer_client_id", Json::s(format!("{peer_client_id:08x}"))),
            ("sent_public_key", Json::b(sent_public_key)),
            ("sent_signature", Json::b(sent_signature)),
            ("peer_public_key_len", Json::n(credits.secure_ident_len() as f64)),
            ("peer_signature_verified", Json::b(verified)),
            ("file_request_sent", Json::b(file_request_sent)),
            (
                "post_request_frames",
                Json::arr(post_request_frames.into_iter().map(Json::s).collect()),
            ),
            ("frames", Json::arr(frames.into_iter().map(Json::s).collect())),
            ("note", Json::s("真 eMule 作为对端；cryptkey 为 eMule 兼容 PKCS#8。是否计入 credit 仍需 eMule 日志与 clients.met 侧证据。")),
        ],
    ))
}

/// Responder：真 TCP 上接收 0x87，回 0x85(公钥)+0x86(签名)，再发自己的 0x87 请求对方签名。
fn secure_ident_responder(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--listen")
        .ok_or("用法: compat secure-ident-live handshake-responder --listen IP:PORT [--key a|b] [--peer-key a|b] [--timeout-ms N]")?;
    let endpoint = parse_endpoint(raw)?;
    let budget = timeout_ms(args)?;
    let local_key = key(opt(args, "--key").unwrap_or("b"))?;
    let peer_key = key(opt(args, "--peer-key").unwrap_or("a"))?;
    let listener = TcpListener::bind(endpoint).map_err(|e| format!("绑定 {endpoint}: {e}"))?;
    let (mut stream, peer) = listener.accept().map_err(|e| format!("accept: {e}"))?;
    stream
        .set_read_timeout(Some(budget))
        .map_err(|e| format!("读超时: {e}"))?;

    let mut creds = si::ClientCredits::from_stored([0x33; 16], peer_key.public_key_der())
        .map_err(|e| format!("预置对端公钥: {e}"))?;
    let mut session = si::SecureIdentSession::new(1); // 对端声明 v1

    // 收发起方 0x87(state2, challenge C1)
    let s1 = ewire::read_packet(&mut stream).map_err(|e| format!("读 0x87: {e}"))?;
    if s1.opcode != si::OP_SECIDENTSTATE {
        return Err(format!("期望 0x87，收到 0x{:02x}", s1.opcode));
    }
    let actions = session
        .on_sec_ident_state(&mut creds, &s1.payload)
        .map_err(|e| format!("on_sec_ident_state: {e}"))?;
    let needs_pub = actions.contains(&si::IdentAction::SendPublicKey);
    let needs_sig = actions.contains(&si::IdentAction::SendSignature);
    if !needs_pub || !needs_sig {
        return Err(format!(
            "0x87 未触发 SendPublicKey+SendSignature: {actions:?}"
        ));
    }
    let ctx = si::ChallengeContext {
        support_flags: 1,
        local_client_id: 0x0100_0002,
        local_is_low_id: false,
        local_ip: u32::from(Ipv4Addr::LOCALHOST), // v1 不签 IP，仅占位
        remote_ip: 0,
        peer_client_id: 0,
    };
    let mut sent_pub = Json::Null;
    let mut sent_sig = Json::Null;
    if needs_pub {
        let p = session
            .make_public_key_packet(&local_key)
            .map_err(|e| format!("make 0x85: {e}"))?;
        send_ident(&mut stream, si::OP_PUBLICKEY, &p)?;
        sent_pub = Json::obj(vec![
            ("opcode", Json::s("0x85")),
            ("payload_len", Json::n(p.len() as f64)),
            (
                "key_der_len",
                Json::n(local_key.public_key_der().len() as f64),
            ),
        ]);
    }
    if needs_sig {
        let p = session
            .make_signature_packet(&creds, &local_key, &ctx)
            .map_err(|e| format!("make 0x86: {e}"))?;
        send_ident(&mut stream, si::OP_SIGNATURE, &p)?;
        sent_sig = Json::obj(vec![
            ("opcode", Json::s("0x86")),
            ("payload_len", Json::n(p.len() as f64)),
        ]);
    }

    // 发自己的 0x87(state2, challenge C2) 请求对方签名，完成双向。
    let c2 = 0x1357_9bdfu32;
    creds
        .set_challenge_for(c2)
        .map_err(|e| format!("记录我方 challenge: {e}"))?;
    let state2 = si::encode_sec_ident_state_packet(si::SecureIdentState::KeyAndSignatureNeeded, c2)
        .map_err(|e| format!("make 0x87: {e}"))?;
    send_ident(&mut stream, si::OP_SECIDENTSTATE, &state2)?;

    // 收对方 0x85（可选：已预置则 eMule 会拒绝第二个 key，这里只记录）+ 0x86。
    let mut recv_pub = Json::Null;
    let mut verified = false;
    let mut last_error = String::new();
    for _ in 0..3 {
        let pkt = match ewire::read_packet(&mut stream) {
            Ok(p) => p,
            Err(e) => {
                last_error = format!("读对端应答: {e}");
                break;
            }
        };
        match pkt.opcode {
            si::OP_PUBLICKEY => {
                let decoded = si::decode_public_key_packet(&pkt.payload)
                    .map(|k| hex(k))
                    .unwrap_or_default();
                recv_pub = Json::obj(vec![
                    ("opcode", Json::s("0x85")),
                    ("key_der_len", Json::n(decoded.len() as f64 / 2.0)),
                ]);
            }
            si::OP_SIGNATURE => {
                match session.on_signature(&mut creds, &local_key, &pkt.payload, 1, &ctx) {
                    Ok(v) => verified = v,
                    Err(e) => last_error = format!("on_signature: {e}"),
                }
                break;
            }
            other => {
                last_error = format!("非预期 opcode 0x{:02x}", other);
                break;
            }
        }
    }
    let ident_state = creds.get_current_ident_state(1);

    Ok(module_json("secure-ident", "P0-04", "handshake-responder", vec![
        ("source", Json::s("真实 TCP 0x87/0x85/0x86 双向 secure ident；密钥为注入测试向量，非 CSPRNG 生成")),
        ("peer", Json::s(&peer.to_string())),
        ("sent_public_key", sent_pub),
        ("sent_signature", sent_sig),
        ("sent_challenge", Json::s(format!("0x{c2:08x}"))),
        ("received_public_key", recv_pub),
        ("signature_verified", Json::b(verified)),
        ("ident_state", Json::s(&format!("{ident_state:?}"))),
        ("read_stopped", Json::s(&last_error)),
        ("boundary_note", Json::s(
            "密钥 from_components 注入、非 CSPRNG；不是真 eMule credit 互认。challenge 固定仅用于可复现观测。"
        )),
    ]))
}

/// Initiator：真 TCP 上发 0x87(state2)，收 0x85+0x86 并验签，再回应对方 0x87 的签名请求。
fn secure_ident_initiator(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--host")
        .ok_or("用法: compat secure-ident-live handshake-initiator --host IP:PORT [--key a|b] [--peer-key a|b] [--timeout-ms N]")?;
    let host = parse_endpoint(raw)?;
    let budget = timeout_ms(args)?;
    let local_key = key(opt(args, "--key").unwrap_or("a"))?;
    let peer_key = key(opt(args, "--peer-key").unwrap_or("b"))?;

    let mut stream = TcpStream::connect(host).map_err(|e| format!("连接 {host}: {e}"))?;
    stream
        .set_read_timeout(Some(budget))
        .map_err(|e| format!("读超时: {e}"))?;
    let mut creds = si::ClientCredits::from_stored([0x44; 16], peer_key.public_key_der())
        .map_err(|e| format!("预置对端公钥: {e}"))?;
    let mut session = si::SecureIdentSession::new(1);
    let c1 = 0x2468_ace1u32;
    creds
        .set_challenge_for(c1)
        .map_err(|e| format!("记录我方 challenge: {e}"))?; // 我方 0x87 发出的 challenge
    let state2 = si::encode_sec_ident_state_packet(si::SecureIdentState::KeyAndSignatureNeeded, c1)
        .map_err(|e| format!("make 0x87: {e}"))?;
    send_ident(&mut stream, si::OP_SECIDENTSTATE, &state2)?;

    let ctx = si::ChallengeContext {
        support_flags: 1,
        local_client_id: 0x00ab_cdef,
        local_is_low_id: true,
        local_ip: 0,
        remote_ip: 0,
        peer_client_id: 0,
    };
    let mut verified = false;
    let mut sent_sig = false;
    let mut recv_pub = Json::Null;
    let mut last_error = String::new();
    for _ in 0..5 {
        let pkt = match ewire::read_packet(&mut stream) {
            Ok(p) => p,
            Err(e) => {
                last_error = format!("读应答: {e}");
                break;
            }
        };
        match pkt.opcode {
            si::OP_PUBLICKEY => {
                recv_pub = Json::obj(vec![
                    ("opcode", Json::s("0x85")),
                    ("payload_len", Json::n(pkt.payload.len() as f64)),
                ]);
                // 已预置对端 key；eMule 的 SetSecureIdent 会拒绝第二个 key。
                let _ = session.on_public_key(&mut creds, &pkt.payload);
            }
            si::OP_SIGNATURE => {
                match session.on_signature(&mut creds, &local_key, &pkt.payload, 1, &ctx) {
                    Ok(v) => verified = v,
                    Err(e) => last_error = format!("on_signature: {e}"),
                }
            }
            si::OP_SECIDENTSTATE => {
                let actions = session
                    .on_sec_ident_state(&mut creds, &pkt.payload)
                    .map_err(|e| format!("on_sec_ident_state: {e}"))?;
                if actions.contains(&si::IdentAction::SendPublicKey) {
                    let p = session
                        .make_public_key_packet(&local_key)
                        .map_err(|e| format!("make 0x85: {e}"))?;
                    // 对端可能已预置我方 key；真实 eMule 仍会发 0x85，这里照发。
                    send_ident(&mut stream, si::OP_PUBLICKEY, &p)?;
                }
                if actions.contains(&si::IdentAction::SendSignature) {
                    let p = session
                        .make_signature_packet(&creds, &local_key, &ctx)
                        .map_err(|e| format!("make 0x86: {e}"))?;
                    send_ident(&mut stream, si::OP_SIGNATURE, &p)?;
                    sent_sig = true;
                    if verified {
                        break;
                    }
                }
            }
            other => {
                last_error = format!("非预期 opcode 0x{:02x}", other);
                break;
            }
        }
    }
    let ident_state = creds.get_current_ident_state(1);

    Ok(module_json("secure-ident", "P0-04", "handshake-initiator", vec![
        ("source", Json::s("真实 TCP 0x87/0x85/0x86 双向 secure ident；密钥为注入测试向量，非 CSPRNG 生成")),
        ("host", Json::s(raw)),
        ("sent_challenge", Json::s(format!("0x{c1:08x}"))),
        ("received_public_key", recv_pub),
        ("signature_verified", Json::b(verified)),
        ("sent_signature", Json::b(sent_sig)),
        ("ident_state", Json::s(&format!("{ident_state:?}"))),
        ("read_stopped", Json::s(&last_error)),
        ("boundary_note", Json::s(
            "密钥 from_components 注入、非 CSPRNG；不是真 eMule credit 互认。challenge 固定仅用于可复现观测。"
        )),
    ]))
}

pub fn run_secure_ident_live(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        Some("handshake-responder") => secure_ident_responder(args),
        Some("handshake-initiator") => secure_ident_initiator(args),
        Some("emule-probe") => run_secure_ident_emule_probe(args),
        Some(other) => Err(format!(
            "未知 secure-ident-live 子命令 {other}；可用: handshake-responder | handshake-initiator | emule-probe --host ip:port --cryptkey <path> --user-hash 32HEX"
        )),
        None => Err(
            "用法: compat secure-ident-live <handshake-responder|handshake-initiator> ...".into(),
        ),
    }
}

// ---------------------------------------------------------------------------
// P0-07 EmuleUploadQueue over real TCP: 12B OP_QUEUERANKING
// ---------------------------------------------------------------------------

/// 受控上传端：用完整 `EmuleUploadQueue` 计算 rank，真实 TCP 发 12B QueueRank。
fn queue_rank_server(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--listen").ok_or(
        "用法: compat queue-live rank-server --listen IP:PORT [--rank N] [--timeout-ms N]",
    )?;
    let endpoint = parse_endpoint(raw)?;
    let budget = timeout_ms(args)?;
    let rank = match opt(args, "--rank") {
        Some(v) => v.parse::<u32>().map_err(|e| format!("--rank 非法: {e}"))?,
        None => 3,
    };
    let qrank = qmod::QueueRank::from_rank(rank);
    let payload = qrank.encode();

    // 用 EmuleUploadQueue 真实计算一个同名 rank 作为对照（friend slot/credit 参与）。
    let now = 11_000u64;
    let mut q = qmod::EmuleUploadQueue::new(qmod::QueueConfig::default());
    for i in 0..3 {
        q.seed_uploading_client(
            qmod::QueueClient::new(900 + i, Some(qmod::FilePriority::Normal), 0),
            now,
        );
    }
    let mut queued = qmod::QueueClient::new(1, Some(qmod::FilePriority::Normal), 0);
    queued.credit_ratio = 1.0;
    let add = q
        .add_client_to_queue(queued, true, now)
        .map_err(|e| format!("add_client_to_queue: {e}"))?;
    let computed = q
        .queue_rank(1, now)
        .map_err(|e| format!("queue_rank: {e}"))?;

    let listener = TcpListener::bind(endpoint).map_err(|e| format!("绑定 {endpoint}: {e}"))?;
    let (mut stream, peer) = listener.accept().map_err(|e| format!("accept: {e}"))?;
    stream
        .set_write_timeout(Some(budget))
        .map_err(|e| format!("写超时: {e}"))?;
    ewire::send_packet(
        &mut stream,
        ewire::PROT_EMULE,
        ewire::op::QUEUERANK,
        &payload,
    )
    .map_err(|e| format!("发 0x5C QueueRank: {e}"))?;

    Ok(module_json(
        "emule-queue",
        "P0-07",
        "rank-server",
        vec![
            (
                "source",
                Json::s("真实 TCP 发 12B OP_QUEUERANKING；rank 由受控 EmuleUploadQueue 口径给出"),
            ),
            ("peer", Json::s(&peer.to_string())),
            ("sent_rank", Json::n(rank as f64)),
            ("sent_payload_len", Json::n(payload.len() as f64)),
            ("sent_payload_hex", Json::s(&hex(&payload))),
            ("queue_add_result", Json::s(&format!("{add:?}"))),
            ("computed_rank", Json::n(computed.rank() as f64)),
            ("computed_payload_hex", Json::s(&hex(&computed.encode()))),
            (
                "boundary_note",
                Json::s("受控上传端，不是真 eMule UploadQueue；不判 pass"),
            ),
        ],
    ))
}

/// 受控下载端：真实 TCP 收 12B QueueRank，用 `QueueRank::decode` 解码对拍。
fn queue_rank_client(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--host")
        .ok_or("用法: compat queue-live rank-client --host IP:PORT [--timeout-ms N]")?;
    let host = parse_endpoint(raw)?;
    let budget = timeout_ms(args)?;
    let mut stream = TcpStream::connect(host).map_err(|e| format!("连接 {host}: {e}"))?;
    stream
        .set_read_timeout(Some(budget))
        .map_err(|e| format!("读超时: {e}"))?;
    let pkt = ewire::read_packet(&mut stream).map_err(|e| format!("读 QueueRank: {e}"))?;
    let opcode_ok = pkt.opcode == ewire::op::QUEUERANK;
    let decoded = qmod::QueueRank::decode(&pkt.payload).ok();
    Ok(module_json(
        "emule-queue",
        "P0-07",
        "rank-client",
        vec![
            (
                "source",
                Json::s("真实 TCP 收 12B OP_QUEUERANKING；QueueRank::decode 严格校验长度"),
            ),
            ("host", Json::s(raw)),
            ("opcode", Json::s(&format!("0x{:02x}", pkt.opcode))),
            ("opcode_ok", Json::b(opcode_ok)),
            ("payload_len", Json::n(pkt.payload.len() as f64)),
            ("payload_hex", Json::s(&hex(&pkt.payload))),
            (
                "decoded_rank",
                Json::s(decoded.map(|r| r.rank().to_string()).unwrap_or_default()),
            ),
            ("decode_ok", Json::b(decoded.is_some())),
            (
                "boundary_note",
                Json::s("受控下载端；不判 pass，不外推真 eMule 排队位置"),
            ),
        ],
    ))
}

/// 生产 `serve --emule-queue` 的下载端探针：真实 TCP 发 HELLO +
/// OP_STARTUPLOADREQ，读取服务端由 EmuleUploadQueue 产生的排队位次。
fn queue_serve_probe(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--host")
        .ok_or("用法: compat queue-live serve-probe --host IP:PORT --file-hash 32HEX --user-hash 32HEX")?;
    let addr = parse_endpoint(raw)?;
    let file_hash = hash16_arg(args, "--file-hash", "共享文件 MD4")?;
    let user_hash = hash16_arg(args, "--user-hash", "本地 userhash")?;
    let budget = timeout_ms(args)?;
    let mut stream = TcpStream::connect(addr).map_err(|e| format!("连接 {addr}: {e}"))?;
    stream
        .set_read_timeout(Some(budget))
        .map_err(|e| format!("set_read_timeout: {e}"))?;
    stream
        .set_write_timeout(Some(budget))
        .map_err(|e| format!("set_write_timeout: {e}"))?;

    let hello = ewire::default_hello(user_hash, 4662, 0, 0, "cr-queue-probe");
    stream
        .write_all(&ewire::hello_frame(&hello))
        .map_err(|e| format!("发 HELLO: {e}"))?;
    let answer = ewire::read_packet(&mut stream).map_err(|e| format!("读 HELLOANSWER: {e}"))?;
    let mut frames = vec![format!("0x{:02x}:{}", answer.opcode, hex(&answer.payload))];

    ewire::send_packet(
        &mut stream,
        ewire::PROT_EDONKEY,
        ewire::op::STARTUPLOADREQ,
        &file_hash,
    )
    .map_err(|e| format!("发 OP_STARTUPLOADREQ: {e}"))?;

    let deadline = Instant::now() + budget;
    let mut decoded_rank = None;
    let mut rank_opcode = String::new();
    while Instant::now() < deadline {
        let pkt = match ewire::read_packet(&mut stream) {
            Ok(p) => p,
            Err(e) => {
                frames.push(format!("read-stop:{e}"));
                break;
            }
        };
        let label = format!("0x{:02x}:{}", pkt.opcode, hex(&pkt.payload));
        if pkt.opcode == ewire::op::QUEUERANKING || pkt.opcode == ewire::op::QUEUERANK {
            rank_opcode = format!("0x{:02x}", pkt.opcode);
            if pkt.opcode == ewire::op::QUEUERANKING {
                decoded_rank = qmod::QueueRank::decode(&pkt.payload).ok().map(|r| r.rank());
            }
            frames.push(label);
            break;
        }
        frames.push(label);
    }

    Ok(module_json(
        "emule-queue",
        "P0-07",
        "serve-probe",
        vec![
            ("host", Json::s(raw)),
            ("file_hash", Json::s(&hex(&file_hash))),
            ("user_hash", Json::s(&hex(&user_hash))),
            ("rank_opcode", Json::s(&rank_opcode)),
            (
                "decoded_rank",
                Json::s(decoded_rank.map(|r| r.to_string()).unwrap_or_default()),
            ),
            ("rank_decoded", Json::b(decoded_rank.is_some())),
            ("frames", Json::arr(frames.into_iter().map(Json::s).collect())),
            (
                "boundary_note",
                Json::s("真实 TCP 对生产 serve --emule-queue；仅证明运行时接管与 rank 编码，不判 pass、不外推真 eMule 排队位置"),
            ),
        ],
    ))
}

pub fn run_queue_live(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        Some("rank-server") => queue_rank_server(args),
        Some("rank-client") => queue_rank_client(args),
        Some("serve-probe") => queue_serve_probe(args),
        Some(other) => Err(format!(
            "未知 queue-live 子命令 {other}；可用: rank-server | rank-client | serve-probe"
        )),
        None => Err("用法: compat queue-live <rank-server|rank-client|serve-probe> ...".into()),
    }
}

// ---------------------------------------------------------------------------
// P1-01 shared-browse reverse arm

fn browse_exchange(
    stream: &mut TcpStream,
    req_op: u8,
    req_payload: &[u8],
    expected: &[u8],
    budget: Duration,
) -> Result<(u8, Vec<u8>), String> {
    let deadline = Instant::now() + budget;
    ewire::send_packet(stream, ewire::PROT_EDONKEY, req_op, req_payload)
        .map_err(|e| format!("发 0x{req_op:02x}: {e}"))?;
    while Instant::now() < deadline {
        let pkt = ewire::read_packet(stream).map_err(|e| format!("读 0x{req_op:02x} 应答: {e}"))?;
        if expected.contains(&pkt.opcode) {
            return Ok((pkt.opcode, pkt.payload));
        }
    }
    Err(format!("0x{req_op:02x} 应答超时"))
}

/// 我方作为**被浏览方**的运行时探针：真实 TCP 连到生产 `serve
/// --shared-browse everybody|nobody`，按 eMule 0.60d 顺序发 HELLO 后依次
/// 请求 0x4A/0x5D/0x5E，并用源码 pin 解码器解析应答。
///
/// 请求端是本项目受控探针，不是 209 eMule 的 GUI 浏览动作；本证据只说明
/// 生产 serve 的连接处理与线格式，不判 pass、不外推真 eMule 会这样浏览。
fn shared_browse_serve_probe(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--host")
        .ok_or("用法: compat shared-browse-live serve-probe --host IP:PORT [--dir 目录] [--user-hash 32HEX]")?;
    let addr = parse_endpoint(raw)?;
    let dir = opt(args, "--dir").unwrap_or_else(|| "incoming".into());
    let user_hash = match opt(args, "--user-hash") {
        None => [0x42u8; 16],
        Some(raw) => {
            let s = raw.strip_prefix("0x").unwrap_or(&raw);
            if s.len() != 32 {
                return Err("--user-hash 必须是 32 个十六进制字符".into());
            }
            let mut out = [0u8; 16];
            for (i, slot) in out.iter_mut().enumerate() {
                *slot = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)
                    .map_err(|e| format!("--user-hash 非法: {e}"))?;
            }
            out
        }
    };
    let budget = timeout_ms(args)?;
    let mut stream = TcpStream::connect(addr).map_err(|e| format!("连接 {addr}: {e}"))?;
    stream
        .set_read_timeout(Some(budget))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(budget))
        .map_err(|e| e.to_string())?;
    let hello = ewire::default_hello(user_hash, 4662, 0, 0, "cr-browse-live");
    stream
        .write_all(&ewire::hello_frame(&hello))
        .map_err(|e| format!("发 HELLO: {e}"))?;
    let hello_answer =
        ewire::read_packet(&mut stream).map_err(|e| format!("读 HELLOANSWER: {e}"))?;
    if hello_answer.opcode != ewire::op::HELLOANSWER {
        return Err(format!("首帧不是 0x4C 而是 0x{:02x}", hello_answer.opcode));
    }

    let mut arms = Vec::new();
    let (op, payload) = browse_exchange(
        &mut stream,
        sb::OP_ASKSHAREDFILES,
        &[],
        &[sb::OP_ASKSHAREDFILESANSWER, sb::OP_ASKSHAREDDENIEDANS],
        budget,
    )?;
    let denied = op == sb::OP_ASKSHAREDDENIEDANS;
    let (entries, file_names) = if denied {
        sb::parse_denied_answer(&payload).map_err(|e| e.to_string())?;
        (0usize, Vec::new())
    } else {
        let parsed = sb::parse_shared_files_answer(&payload).map_err(|e| e.to_string())?;
        let names = parsed
            .iter()
            .map(|e| String::from_utf8_lossy(e.file_name().unwrap_or_default()).into_owned())
            .collect();
        (parsed.len(), names)
    };
    arms.push(Json::obj(vec![
        ("request_opcode", Json::s("0x4a")),
        ("answer_opcode", Json::s(&format!("0x{op:02x}"))),
        ("payload_len", Json::n(payload.len() as f64)),
        ("denied", Json::b(denied)),
        ("entry_count", Json::n(entries as f64)),
        (
            "file_names",
            Json::arr(file_names.into_iter().map(Json::s).collect()),
        ),
    ]));

    let (op, payload) = browse_exchange(
        &mut stream,
        sb::OP_ASKSHAREDDIRS,
        &[],
        &[sb::OP_ASKSHAREDDIRSANS, sb::OP_ASKSHAREDDENIEDANS],
        budget,
    )?;
    let denied = op == sb::OP_ASKSHAREDDENIEDANS;
    let directories = if denied {
        sb::parse_denied_answer(&payload).map_err(|e| e.to_string())?;
        Vec::new()
    } else {
        sb::parse_shared_dirs_answer(&payload)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|d| String::from_utf8_lossy(&d).into_owned())
            .collect()
    };
    arms.push(Json::obj(vec![
        ("request_opcode", Json::s("0x5d")),
        ("answer_opcode", Json::s(&format!("0x{op:02x}"))),
        ("payload_len", Json::n(payload.len() as f64)),
        ("denied", Json::b(denied)),
        ("directory_count", Json::n(directories.len() as f64)),
        (
            "directories",
            Json::arr(directories.into_iter().map(Json::s).collect()),
        ),
    ]));

    let dir_req = sb::ask_shared_files_dir_request(dir.as_bytes()).map_err(|e| e.to_string())?;
    let (op, payload) = browse_exchange(
        &mut stream,
        sb::OP_ASKSHAREDFILESDIR,
        &dir_req,
        &[sb::OP_ASKSHAREDFILESDIRANS, sb::OP_ASKSHAREDDENIEDANS],
        budget,
    )?;
    let denied = op == sb::OP_ASKSHAREDDENIEDANS;
    let (entry_count, echoed_dir) = if denied {
        sb::parse_denied_answer(&payload).map_err(|e| e.to_string())?;
        (0usize, String::new())
    } else {
        let answer = sb::parse_shared_files_dir_answer(&payload).map_err(|e| e.to_string())?;
        (
            answer.entries.len(),
            String::from_utf8_lossy(&answer.directory).into_owned(),
        )
    };
    arms.push(Json::obj(vec![
        ("request_opcode", Json::s("0x5e")),
        ("request_directory", Json::s(dir)),
        ("answer_opcode", Json::s(&format!("0x{op:02x}"))),
        ("payload_len", Json::n(payload.len() as f64)),
        ("denied", Json::b(denied)),
        ("entry_count", Json::n(entry_count as f64)),
        ("echoed_directory", Json::s(&echoed_dir)),
    ]));

    Ok(module_json(
        "shared-browse",
        "P1-01",
        "serve-probe",
        vec![
            ("host", Json::s(raw)),
            ("user_hash", Json::s(&hex(&user_hash))),
            ("hello_answer_opcode", Json::s(&format!("0x{:02x}", hello_answer.opcode))),
            ("arms", Json::arr(arms)),
            (
                "boundary_note",
                Json::s("真实 TCP 对生产 serve --shared-browse；请求端为本项目受控探针而非 209 eMule GUI 浏览，不判 pass、不外推公网可见性"),
            ),
        ],
    ))
}

pub fn run_shared_browse_live(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        Some("serve-probe") => shared_browse_serve_probe(args),
        Some(other) => Err(format!(
            "未知 shared-browse-live 子命令 {other}；可用: serve-probe"
        )),
        None => Err("用法: compat shared-browse-live serve-probe --host IP:PORT ...".into()),
    }
}
