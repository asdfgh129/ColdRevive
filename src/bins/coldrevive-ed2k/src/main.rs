//! coldrevive-ed2k — FR-24/FR-25 命令行工具（默认子命令 = `search`）。
//!
//! - `search`（FR-24，批准后的公共轨）：真实 UDP KAD `0x33` 关键词检索 +
//!   解析 `0x3B` tag 生成标准 `ed2k://` 链接。key 用 A 轨无前缀 `MD4(UTF-8(term))`，
//!   与 cr-kad 私有 B 轨不互换。
//! - `link`：由文件内容导出真实 `ed2k_hash` 与链接（不许从别处抄 hash）。
//! - `download` / `serve`（FR-25）：生产 `cr-ed2k::stack` 的下载/上传方向，
//!   用来对真实 eMule/aMule 客户端互通；`download --link` 支持裸 ed2k 链接。
//! - `publish-source` / `search-source`：把 PROTO §2.2.1 已 pin 的 KAD 源字典
//!   0x44 / 0x34 真正发到线上并收 0x4B / 0x3B（不是只做 codec 自检）。
//! - `aich` / `sources` / `credits`：AICH 恢复数据、SX2 v4 客户端源交换、本地 credit 账本。
//! - `server-search`：按 eMule 0.60d 发 `0x01` 登录、收 `0x40`，再 `0x16` 搜索并收 `0x33`。
//! - `get-sources` / `shared-browse`：源码 pin 的 P0-01/P1-01 模块已接线真机；
//!   `get-sources` 收 `0x42/0x44` 原始候选，`shared-browse` 在 0x4C 握手后收
//!   `0x4B/0x5F/0x60/0x61`。两者都只记录观测，候选/列表未经可达性验证。
//! - `compat <模块>`：剩余 17 个源码 pin 模块的统一诊断入口（见 `compat.rs`）。
//!   只调用模块公开 API 做编解码/状态机/本地 IO/显式目标网络观测，不替换运行时
//!   状态机，也不判 pass。
//!
//! 边界：TCP 混淆、secure identification/RSA 只有源码 pin 模块、未真机闭环；KAD 目标必须显式给 `--bootstrap`，
//! 非 RFC1918 的 KAD / server 目标还要求 `--public`，避免任何后台进程悄悄向公网发包。

use cr_core::Json;
mod compat;
use cr_ed2k::aich::{self, AichHashSet};
use cr_ed2k::credit::CreditLedger;
use cr_ed2k::declared_unused as du;
use cr_ed2k::emule_queue as qmod;
use cr_ed2k::kad::{Tag as KadTag, TagValue as KadTagValue};
use cr_ed2k::secure_ident::RsaKeyPair;
use cr_ed2k::server::{self, ServerHello};
use cr_ed2k::server_list::{
    self as server_list, build_global_search_req_v1, build_global_search_req_v2,
    build_global_search_req_v3, build_udp_stat_req, make_udp_challenge, parse_global_search_res,
    parse_udp_stat_res, select_global_search_version, GlobalSearchVersion,
};
use cr_ed2k::server_sources::{self, ObfuscationSettings, RequestFileSize};
use cr_ed2k::obfuscation::{self as obfu, StreamRole};
use cr_ed2k::shared_browse;
use cr_ed2k::shared_publish::{
    self as shared_publish, ScannedFile, SharedDirConfig, SharedPublish,
};
use cr_ed2k::source_exchange::SourceRecord;
use cr_ed2k::stack::{
    download_with_credits, parse_ed2k_file_link, request_aich_recovery, request_sources,
    serve_with_config, Link, SecureIdentConfig, ServeConfig, SharedFile, UploadQueue,
};
use cr_ed2k::wire::{self as w, ct, Hello};
use cr_hash::{hex, md4, unhex16};
use cr_kad::kad_ed2k::{
    ed2k_keyword_key, find_node_req, hello_req, hello_res_ack, in_tolerance_zone,
    parse_bootstrap_res, parse_find_node_res, parse_hello_res, parse_publish_res,
    publish_key_req, search_key_req, top_chunk, unpack_frame, xor_distance, Contact,
    KAD_MISCOPT_REQUEST_ACK, OP_BOOTSTRAP_REQ, OP_BOOTSTRAP_RES, OP_HELLO_RES,
    OP_PUBLISH_RES, OP_RES, OP_SEARCH_RES,
};
use cr_kad::kad_obfuscate;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TAG_HASH16: u8 = 0x01;
const TAG_STRING: u8 = 0x02;
const TAG_U32: u8 = 0x03;
const TAG_U16: u8 = 0x08;
const TAG_U8: u8 = 0x09;
const TAG_BSOB: u8 = 0x0a;
const TAG_U64: u8 = 0x0b;
const TAG_FILENAME: u8 = 0x01;
const TAG_FILESIZE: u8 = 0x02;

/// 发包节流器：公共 KAD 实验沿用 G0 确认的 0.2 pps 口径。
/// pps<=0 表示不限速（仅本地/回环）；每次 send_to 前调用 wait()。
#[derive(Debug, Clone)]
struct Pacer {
    interval: Duration,
    last: Option<Instant>,
}

impl Pacer {
    fn new(pps: f64) -> Self {
        let interval = if pps > 0.0 {
            Duration::from_secs_f64(1.0 / pps)
        } else {
            Duration::ZERO
        };
        Self { interval, last: None }
    }

    fn wait(&mut self) {
        if self.interval.is_zero() { return; }
        if let Some(last) = self.last {
            let wait = self.interval.saturating_sub(last.elapsed());
            if !wait.is_zero() { std::thread::sleep(wait); }
        }
        self.last = Some(Instant::now());
    }
}

/// 一条 KAD 报文的混淆策略。try-0 用对方 KadID 派生 RC4 key；try-2 用对方
/// verify key（需要 `--peer-udp-key` + `--our-public-ip` 才能从 aMule 公式算出）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KadEnvelope {
    Plain,
    Try0 { id: [u8; 16], receiver_key: u32 },
    Try2(u32),
}

/// KAD 源/关键词索引帧统一构造入口：`<0xE4><opcode><payload>`。
/// 不能复用 eD2k TCP 的 `wire::frame`（那是 `<0xE3><len32><opcode>`）。
fn kad_source_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    cr_kad::kad_ed2k::frame(opcode, payload)
}

fn kad_wire(frame: &[u8], envelope: KadEnvelope) -> Vec<u8> {
    match envelope {
        KadEnvelope::Plain => frame.to_vec(),
        KadEnvelope::Try0 { id, receiver_key } =>
            kad_obfuscate::obfuscate_with_keys(&id, receiver_key, kad_obfuscate::OUR_UDP_KEY, frame),
        KadEnvelope::Try2(key) =>
            kad_obfuscate::obfuscate_verify(key, kad_obfuscate::OUR_UDP_KEY, frame),
    }
}

/// `--key-hex` 固定 16B 索引键，用于对着已知 KadID 的靶机做 SEARCHTOLERANCE
/// 责任区内验证（aMule 对越界 key 静默丢弃）。这是显式的实验输入，不改变
/// 默认的 `MD4(UTF-8(term))` A 轨语义；报告里 `key_source` 会如实标出来源。
fn parse_key_hex(raw: &str) -> Option<[u8; 16]> {
    if raw.len() != 32 { return None; }
    let b = raw.as_bytes();
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = (b[2 * i] as char).to_digit(16)?;
        let lo = (b[2 * i + 1] as char).to_digit(16)?;
        *slot = ((hi << 4) | lo) as u8;
    }
    Some(out)
}

/// 在**同一条 KAD socket** 上问 STUN，拿到对端实际看到的 IP:port。
/// 2026-11-23 跨公网实测：NAT 把本地 46057 映射成外部 2078，而 HELLO 载荷
/// 若填本地端口，aMule 的 HELLO_RES 会发到未映射的外部 46057，永远收不到。
fn stun_on_kad_socket(sock: &UdpSocket, server: SocketAddr, timeout: Duration)
    -> Result<([u8; 4], u16), String>
{
    let tid = cr_nat::stun::rand_tid();
    let req = cr_nat::stun::binding_request(&tid);
    sock.send_to(&req, server).map_err(|e| format!("STUN send_to {server}: {e}"))?;
    sock.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 1500];
    loop {
        let (n, src) = sock.recv_from(&mut buf)
            .map_err(|e| format!("STUN recv_from: {e}"))?;
        if src != server { continue; }
        let mapped = cr_nat::stun::parse_response(&buf[..n], &tid)
            .and_then(|p| p.mapped)
            .ok_or_else(|| "STUN 应答无 XOR-MAPPED-ADDRESS".to_string())?;
        let addr: SocketAddr = mapped.parse()
            .map_err(|e: std::net::AddrParseError| format!("STUN mapped 地址非法: {e}"))?;
        if let SocketAddr::V4(v) = addr {
            return Ok((v.ip().octets(), v.port()));
        }
        return Err("STUN mapped 不是 IPv4".into());
    }
}

#[derive(Debug, Clone)]
struct Tag {
    name: Vec<u8>,
    kind: u8,
    value: String,
    num: Option<u64>,
}

#[derive(Debug, Clone)]
struct Answer {
    file_id: [u8; 16],
    tags: Vec<Tag>,
}

struct Cur<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Cur<'a> {
    fn new(b: &'a [u8]) -> Self { Self { b, i: 0 } }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.i + n > self.b.len() {
            return Err(format!("KAD tag 截断: 需要 {n} B，剩 {}", self.b.len() - self.i));
        }
        let out = &self.b[self.i..self.i + n];
        self.i += n;
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, String> { Ok(self.take(1)?[0]) }
    fn u16(&mut self) -> Result<u16, String> {
        let p = self.take(2)?;
        Ok(u16::from_le_bytes([p[0], p[1]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        let p = self.take(4)?;
        Ok(u32::from_le_bytes([p[0], p[1], p[2], p[3]]))
    }
    fn u64(&mut self) -> Result<u64, String> {
        let p = self.take(8)?;
        Ok(u64::from_le_bytes(p.try_into().map_err(|_| "u64 长度错误".to_string())?))
    }
    fn id(&mut self) -> Result<[u8; 16], String> {
        let p = self.take(16)?;
        let mut out = [0u8; 16];
        out.copy_from_slice(p);
        Ok(out)
    }
}

fn name_display(name: &[u8]) -> String {
    // KAD 数值 tag 名常是 0x02/0x05/0xf3 这类非 ASCII 单字节；
    // 一律用 hex 展示，避免 JSON 里出现无法辨认的替换字符。
    if name.len() == 1 {
        format!("num:0x{:02x}", name[0])
    } else {
        String::from_utf8_lossy(name).into_owned()
    }
}

fn tag_value(c: &mut Cur<'_>, kind: u8) -> Result<(String, Option<u64>), String> {
    match kind {
        TAG_HASH16 => Ok((hex(&c.take(16)?), None)),
        TAG_STRING => {
            let n = c.u16()? as usize;
            Ok((String::from_utf8_lossy(c.take(n)?).into_owned(), None))
        }
        TAG_U8 => { let v = c.u8()?; Ok((v.to_string(), Some(v as u64))) }
        TAG_U16 => { let v = c.u16()?; Ok((v.to_string(), Some(v as u64))) }
        TAG_U32 => { let v = c.u32()?; Ok((v.to_string(), Some(v as u64))) }
        TAG_U64 => { let v = c.u64()?; Ok((v.to_string(), Some(v))) }
        TAG_BSOB => { let n = c.u32()? as usize; Ok((hex(c.take(n)?), None)) }
        other => Err(format!("不支持的 KAD tag 类型 0x{other:02x}")),
    }
}

fn read_tags(c: &mut Cur<'_>) -> Result<Vec<Tag>, String> {
    let n = c.u8()? as usize;
    if n > 64 { return Err(format!("tag 数异常: {n}")); }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let kind = c.u8()?;
        // aMule 的 Kad ReadTag 不接受 STR1..STR22 / BLOB；收到就说明包不是 KAD2 格式。
        if (0x11..=0x26).contains(&kind) || kind == 0x07 {
            return Err(format!("KAD 路径非法 tag 类型 0x{kind:02x}"));
        }
        let name_len = c.u16()? as usize;
        if name_len > 256 { return Err(format!("tag 名过长: {name_len}")); }
        let name = c.take(name_len)?.to_vec();
        let (value, num) = tag_value(c, kind)?;
        out.push(Tag { name, kind, value, num });
    }
    Ok(out)
}

/// 解析 `KADEMLIA2_SEARCH_RES` 的 payload（不含 2 字节帧头）。
fn parse_search_res(payload: &[u8]) -> Result<([u8; 16], [u8; 16], Vec<Answer>), String> {
    let mut c = Cur::new(payload);
    let sender = c.id()?;
    let target = c.id()?;
    let n = c.u16()? as usize;
    if n > 256 { return Err(format!("answer 数异常: {n}")); }
    let mut answers = Vec::with_capacity(n);
    for _ in 0..n {
        let file_id = c.id()?;
        let tags = read_tags(&mut c)?;
        answers.push(Answer { file_id, tags });
    }
    Ok((sender, target, answers))
}

fn tag_is(tag: &Tag, numeric: u8) -> bool {
    tag.name == [numeric]
}

fn ed2k_link(a: &Answer) -> Option<String> {
    let id = hex(&a.file_id);
    let name = a.tags.iter()
        .find(|t| tag_is(t, TAG_FILENAME) && t.kind == TAG_STRING)
        .map(|t| t.value.replace(['|', '/', '\n', '\r'], "_"))?;
    let size = a.tags.iter()
        .find(|t| tag_is(t, TAG_FILESIZE) && t.num.is_some())
        .and_then(|t| t.num)?;
    if name.is_empty() || size == 0 { return None; }
    Some(format!("ed2k://|file|{name}|{size}|{id}|/"))
}

fn answer_json(a: &Answer) -> Json {
    let tags = a.tags.iter().map(|t| Json::obj(vec![
        ("name", Json::s(&name_display(&t.name))),
        ("type", Json::n(t.kind as f64)),
        ("value", Json::s(&t.value)),
    ])).collect();
    Json::obj(vec![
        ("file_id", Json::s(&hex(&a.file_id))),
        ("ed2k_link", match ed2k_link(a) {
            Some(link) => Json::s(&link),
            None => Json::s(""),
        }),
        ("tags", Json::arr(tags)),
    ])
}

fn is_public(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1]))
      || (o[0] == 192 && o[1] == 168) || o[0] == 127 || (o[0] == 169 && o[1] == 254))
}

/// 收一个指定 opcode 的 KAD 应答。aMule 对 >200 B 的帧发 `0xE5` zlib 包，
/// 只认 `0xE4` 会把「对端已应答」误记成超时（S2 早期归因错误）。
///
/// `envelope` 决定明文 / try-0（对方 KadID）/ try-2（对方 verify key）。
/// 真机抓包证实开了 `CryptoKadUDPKey` 的节点对明文索引操作静默丢弃。
/// 收包同时尝试明文解包与混淆解包；try-0 的 base 是本工具报给对方的 KadID，
/// try-2 的 base 是我们声明的 senderVerifyKey（两者都按 aMule 字节序）。
/// BOOTSTRAP 与 0x21 问路保持明文（实测明文可应答）。
fn kad_exchange(sock: &UdpSocket, dest: SocketAddr, frame: &[u8], expected: u8,
                timeout: Duration, pacer: &mut Pacer,
                envelope: KadEnvelope) -> Result<(Vec<u8>, u64, bool, Option<u32>), String> {
    pacer.wait();
    let started = Instant::now();
    let wire = kad_wire(frame, envelope);
    sock.send_to(&wire, dest).map_err(|e| format!("send_to {dest}: {e}"))?;
    let mut buf = [0u8; 65535];
    loop {
        let left = timeout.checked_sub(started.elapsed()).unwrap_or(Duration::ZERO);
        sock.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
        let (n, src) = match sock.recv_from(&mut buf) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
                   || e.kind() == std::io::ErrorKind::TimedOut => {
                return Err(format!("超时未收到 opcode 0x{expected:02x} 应答"));
            }
            Err(e) => return Err(format!("recv_from: {e}")),
        };
        if src != dest { continue; }
        // 先试明文 0xE4/0xE5；再试 RC4 混淆信封。try-0 的 base 是我们报给对方的
        // KadID，try-2 的 base 是我们声明的 senderVerifyKey，两者都必须试。
        let mut peer_svk = None;
        let decoded = match unpack_frame(&buf[..n]) {
            Ok(v) => Some(v),
            Err(_) => kad_obfuscate::deobfuscate(
                &buf[..n], kad_obfuscate::OUR_UDP_KEY, &kad_obfuscate::our_node_id()
            ).and_then(|(inner, svk)| {
                peer_svk = Some(svk);
                unpack_frame(&inner).ok()
            }),
        };
        match decoded {
            Some((op, payload)) if op == expected => {
                let obfuscated = buf[0] != 0xe4 && buf[0] != 0xe5;
                return Ok((payload, started.elapsed().as_millis() as u64, obfuscated, peer_svk));
            }
            _ => continue,
        }
    }
}

/// 只发包不等应答（HELLO_RES_ACK 没有回包）。
fn kad_send(sock: &UdpSocket, dest: SocketAddr, frame: &[u8], pacer: &mut Pacer,
            envelope: KadEnvelope) -> Result<(), String> {
    pacer.wait();
    let wire = kad_wire(frame, envelope);
    sock.send_to(&wire, dest).map_err(|e| format!("send_to {dest}: {e}"))?;
    Ok(())
}

/// aMule 要求先有 BOOTSTRAP_REQ/RES 才把发送方当作 KAD 节点处理；
/// 直接发 0x33 会被静默忽略（S2 早期探针踩过，表现为「超时=查无结果」）。
/// 同时取回该节点自报 KadID 与联系人——前者是后续 0x21 的 `receiver`。
fn bootstrap(sock: &UdpSocket, dest: SocketAddr, timeout: Duration, pacer: &mut Pacer)
    -> Result<(u64, [u8; 16], Vec<Contact>), String>
{
    let frame = [0xe4, OP_BOOTSTRAP_REQ];
    let (payload, ms, _, _) = kad_exchange(sock, dest, &frame, OP_BOOTSTRAP_RES, timeout,
                                           pacer, KadEnvelope::Plain)?;
    let (self_id, contacts) = parse_bootstrap_res(&payload)?;
    Ok((ms, self_id, contacts))
}

/// HELLO + receiver-key 握手。`peer_key`/`our_ip` 都给出时，按 aMule
/// `CPrefs::GetUDPVerifyKey` 派生 receiverVerifyKey；默认 try-0 发 HELLO_REQ，
/// `--hello-try2` 则直接用 receiverVerifyKey 作 RC4 base。真机对照表明
/// aMule 只接受 try-2（2026-11-23）。若 HELLO_RES 要求 ACK，则用回包里的
/// senderVerifyKey 回 HELLO_RES_ACK。拿不到对方 KadUDPKey 时不谎称验证通过。
fn kad_hello(sock: &UdpSocket, dest: SocketAddr, target_id: &[u8; 16],
             peer_key: Option<u32>, our_ip: Option<[u8; 4]>, tcp_port: u16, udp_port: u16,
             use_try2: bool, use_plain: bool, timeout: Duration, pacer: &mut Pacer) -> Result<Json, String> {
    let receiver_key = match (peer_key, our_ip) {
        (Some(k), Some(ip)) => kad_obfuscate::udp_verify_key(k, ip),
        _ => 0,
    };
    let our_id = kad_obfuscate::our_node_id();
    // aMule `AddContact2` reads the TCP port from HELLO_REQ and rejects zero.
    // Publishing already advertises `--tcp-port`; the HELLO handshake must match it.
    // Do NOT set KAD_MISCOPT_REQUEST_ACK in HELLO_REQ: aMule 2.3.3
    // `Process2HelloRequest` calls AddContact2 with outRequestsACK == NULL and
    // hits wxFAIL whenever bit 0x04 is present. We still honour an ACK bit in
    // HELLO_RES from peers that use the three-way handshake.
    let req = hello_req(&our_id, tcp_port, udp_port, 0);
    let envelope = if use_plain {
        KadEnvelope::Plain
    } else if use_try2 && receiver_key != 0 {
        KadEnvelope::Try2(receiver_key)
    } else {
        KadEnvelope::Try0 { id: *target_id, receiver_key }
    };
    let (payload, ms, obfuscated, peer_svk) = kad_exchange(
        sock, dest, &req, OP_HELLO_RES, timeout, pacer, envelope,
    )?;
    let hello = parse_hello_res(&payload)?;
    let ack_sent = if hello.misc_options & KAD_MISCOPT_REQUEST_ACK != 0 {
        let ack_envelope = match peer_svk {
            Some(k) if k != 0 => KadEnvelope::Try2(k),
            _ => KadEnvelope::Plain,
        };
        kad_send(sock, dest, &hello_res_ack(&our_id), pacer, ack_envelope)?;
        true
    } else {
        false
    };
    Ok(Json::obj(vec![
        ("hello_envelope", Json::s(if use_plain { "plain" } else if use_try2 && receiver_key != 0 { "try2" } else { "try0" })),
        ("requests_ack", Json::b(false)),
        ("receiver_verify_key", Json::n(receiver_key as f64)),
        ("rtt_ms", Json::n(ms as f64)),
        ("obfuscated_response", Json::b(obfuscated)),
        ("peer_id", Json::s(&hex(&hello.id))),
        ("peer_version", Json::n(hello.version as f64)),
        ("peer_source_uport", Json::n(hello.source_uport.unwrap_or(0) as f64)),
        ("peer_requested_ack", Json::b(hello.misc_options & KAD_MISCOPT_REQUEST_ACK != 0)),
        ("hello_res_ack_sent", Json::b(ack_sent)),
        // 只有 try-2 信封真的换回 HELLO_RES，才算接收方 verify key 被对端接受；
        // 仅提供 CLI 参数或 try-0 成功不能证明这一点。
        ("receiver_key_verified", Json::b(receiver_key != 0 && use_try2)),
    ]))
}

fn exchange(sock: &UdpSocket, dest: SocketAddr, frame: &[u8], timeout: Duration,
            pacer: &mut Pacer, envelope: KadEnvelope)
    -> Result<([u8; 16], [u8; 16], Vec<Answer>, u64, bool), String>
{
    let (payload, ms, obfuscated, _) = kad_exchange(
        sock, dest, frame, OP_SEARCH_RES, timeout, pacer, envelope,
    )?;
    let (sender, target, answers) = parse_search_res(&payload)?;
    Ok((sender, target, answers, ms, obfuscated))
}

#[derive(Debug)]
struct LookupResult {
    hops: usize,
    sent: usize,
    answered: usize,
    verified: Vec<Contact>,
    closest_top_chunk: u64,
    in_zone: usize,
}

/// 检索前的责任区收敛。S2 PLAN §6/§20 已证：`0x33` 发给不在
/// `SEARCHTOLERANCE = 2^24` 责任区内的节点会被 aMule 静默丢弃——这正是
/// 「BOOTSTRAP_RES 成功但 SEARCH_RES 0 命中」的根因。这里用 0x21/0x29
/// 迭代找节点，只对回显 target 的「已验证」节点发检索。
fn lookup_nodes(sock: &UdpSocket, seeds: Vec<Contact>, key: &[u8; 16], timeout: Duration,
                pacer: &mut Pacer, max_hops: usize, alpha: usize, allow_lan: bool) -> LookupResult {
    let mut known: Vec<Contact> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for c in seeds {
        if !allow_lan && !c.is_public() { continue; }
        let k = c.addr().to_string();
        if seen.insert(k) { known.push(c); }
    }
    let mut asked: HashSet<String> = HashSet::new();
    let mut verified: Vec<Contact> = Vec::new();
    let (mut hops, mut sent, mut answered) = (0usize, 0usize, 0usize);
    for _ in 0..max_hops {
        let mut candidates: Vec<Contact> = known.iter().copied()
            .filter(|c| !asked.contains(&c.addr().to_string()))
            .collect();
        if candidates.is_empty() { break; }
        candidates.sort_by_key(|c| xor_distance(&c.id, key));
        let take = candidates.len().min(alpha.max(1));
        hops += 1;
        for c in candidates.into_iter().take(take) {
            asked.insert(c.addr().to_string());
            sent += 1;
            let req = find_node_req(key, &c.id, 5);
            // 0x21 问路保持明文：真机实测明文可收 0x29（收敛率 55/60），
            // 只有索引操作 0x33/0x43 需要混淆。
            match kad_exchange(sock, c.addr().into(), &req, OP_RES, timeout, pacer,
                               KadEnvelope::Plain) {
                Ok((payload, _, _, _)) => {
                    answered += 1;
                    if let Ok((target, found)) = parse_find_node_res(&payload) {
                        // aMule 回显 target 才说明它认出了 receiver=自己的 KadID。
                        if target != *key { continue; }
                        verified.push(c);
                        for n in found {
                            if !allow_lan && !n.is_public() { continue; }
                            let k = n.addr().to_string();
                            if seen.insert(k) { known.push(n); }
                        }
                    }
                }
                Err(_) => {}
            }
        }
        if verified.iter().filter(|c| in_tolerance_zone(&c.id, key)).count() >= 2 { break; }
    }
    let closest = known.iter().map(|c| top_chunk(&c.id, key)).min().unwrap_or(u32::MAX) as u64;
    let in_zone = verified.iter().filter(|c| in_tolerance_zone(&c.id, key)).count();
    LookupResult { hops, sent, answered, verified, closest_top_chunk: closest, in_zone }
}

/// 由**文件内容**导出标准 `ed2k://` 链接（MD4 over 9.28 MB 分块，Red 变体规则在
/// `kad::ed2k_hash` 里）。供上传方向测试取真实 fileID 用；不接受从别处抄来的 hash。
fn run_link(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let path = opt("--file").ok_or("用法: coldrevive-ed2k link --file <文件> [--name <显示名>]")?;
    let data = std::fs::read(&path).map_err(|e| format!("读取 {path}: {e}"))?;
    let name = opt("--name").unwrap_or_else(|| {
        std::path::Path::new(&path).file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "sample.bin".into())
    });
    let size = data.len();
    let shared = SharedFile::new(name.clone(), data);
    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.fr25.link/v1")),
        ("file", Json::s(&path)),
        ("file_name", Json::s(&name)),
        ("file_size", Json::n(size as f64)),
        ("file_id", Json::s(&hex(&shared.hash()))),
        ("ed2k_link", Json::s(&shared.link())),
    ]))
}

/// FR-25 上传方向：用生产 `cr-ed2k::stack::serve` 给真实 eMule/aMule 客户端供片。
/// 只服务一个连接，收到请求后把真实观测写 JSON，不伪造成功。
fn run_serve(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let path = opt("--file").ok_or("用法: coldrevive-ed2k serve --file <共享文件> --port 4663")?;
    let port: u16 = opt("--port").and_then(|s| s.parse().ok()).unwrap_or(4663);
    let timeout_ms: u64 = opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(120_000);
    let mut serve_config = ServeConfig::default();
    let ledger_path = opt("--ledger");
    let ledger = Arc::new(Mutex::new(load_ledger(ledger_path.as_ref())?));
    if ledger_path.is_some() {
        serve_config.credit_ledger = Some(ledger.clone());
    }
    if let Some(key_path) = opt("--cryptkey") {
        let raw = std::fs::read(&key_path).map_err(|e| format!("读取 cryptkey {key_path}: {e}"))?;
        let key = RsaKeyPair::from_cryptkey_file(&raw)
            .map_err(|e| format!("解析 cryptkey {key_path}: {e}"))?;
        let client_id = opt("--client-id")
            .map(|s| {
                let s = s.trim_start_matches("0x").trim_start_matches("0X");
                u64::from_str_radix(s, 16).map(|v| v as u32).map_err(|e| format!("--client-id: {e}"))
            })
            .transpose()?
            .unwrap_or(0);
        let local_ip = opt("--local-ip")
            .map(|s| -> Result<u32, String> {
                let ip: std::net::Ipv4Addr = s.parse().map_err(|e| format!("--local-ip: {e}"))?;
                Ok(u32::from(ip))
            })
            .transpose()?
            .unwrap_or(0);
        serve_config.secure_ident = Some(SecureIdentConfig::new(
            key,
            client_id,
            opt("--low-id").is_some() || client_id < 0x0100_0000,
            local_ip,
        ));
    }
    let seed_uploaders: usize = opt("--seed-uploaders")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    // P1-01：服务端的共享浏览可见性。默认不设置 = Nobody，与 209 eMule
    // SeeShare=2 的默认臂一致；everybody 才回真实分享列表。
    let browse_visibility = match opt("--shared-browse").map(|v| v.to_ascii_lowercase()).as_deref() {
        None | Some("nobody") => None,
        Some("everybody") => {
            let client_id = opt("--browse-client-id")
                .map(|s| {
                    let s = s.trim_start_matches("0x").trim_start_matches("0X");
                    u64::from_str_radix(s, 16).map(|v| v as u32).map_err(|e| format!("--browse-client-id: {e}"))
                })
                .transpose()?
                .unwrap_or(0);
            let tcp_port = opt("--browse-tcp-port")
                .map(|s| s.parse::<u16>().map_err(|e| format!("--browse-tcp-port: {e}")))
                .transpose()?
                .unwrap_or(port);
            Some(cr_ed2k::shared_browse::SharedBrowseConfig::new(
                cr_ed2k::shared_browse::ShareVisibility::Everybody,
                client_id,
                tcp_port,
            ))
        }
        Some(other) => return Err(format!("--shared-browse 只支持 nobody|everybody，got {other}")),
    };
    serve_config.shared_browse = browse_visibility;
    if args.iter().any(|a| a == "--emule-queue") {
        let mut q = qmod::EmuleUploadQueue::new(qmod::QueueConfig::default());
        // 受控证据用：预置若干正在上传的槽位，使后续请求真的进入队列并回
        // OP_QUEUERANKING；默认 0 时保持生产空队列的直接上传行为。
        if seed_uploaders > 0 {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| format!("system clock: {e}"))?
                .as_millis() as u64;
            for i in 0..seed_uploaders {
                q.seed_uploading_client(
                    qmod::QueueClient::new(90_000 + i as u64, Some(qmod::FilePriority::Normal), 0),
                    now,
                );
            }
        }
        serve_config.emule_queue = Some(q);
    }
    if let Some(n) = opt("--max-in-flight-bytes").and_then(|s| s.parse::<usize>().ok()) {
        serve_config.max_in_flight_bytes = Some(n);
    }
    if args.iter().any(|a| a == "--in-flight-unlimited") {
        serve_config.max_in_flight_bytes = None;
    }
    // 未对真 aMule 验证的假说：每请求回合只送一块、不主动 idle 重传。
    serve_config.request_gated_pacing = args.iter().any(|a| a == "--request-gated-pacing");
    // stock aMule 同构的 OP_COMPRESSEDPART 每块一帧（std-only stored-DEFLATE）。
    serve_config.compressed_parts = args.iter().any(|a| a == "--compressed-parts");
    // 客户端间 SX2：把显式列出、已验证可达的高 ID 源写入 0x84 应答。
    for (i, a) in args.iter().enumerate() {
        if a != "--source" { continue; }
        let raw = args.get(i + 1).ok_or("--source 缺 ip:port")?;
        let addr: SocketAddr = raw.parse()
            .or_else(|_| -> Result<SocketAddr, String> {
                let ip: Ipv4Addr = raw.parse().map_err(|_| format!("非法 --source {raw}"))?;
                Ok(SocketAddr::V4(SocketAddrV4::new(ip, 4662)))
            })?;
        let (ip, port) = match addr {
            SocketAddr::V4(v4) => (*v4.ip(), v4.port()),
            SocketAddr::V6(_) => return Err("SX2 源只支持 IPv4".into()),
        };
        let user_hash = md4(format!("coldrevive-sx2-source-{ip}-{port}").as_bytes());
        serve_config.source_records.push(
            SourceRecord::from_ip(ip.octets(), port, None, 0, user_hash, 0),
        );
    }
    let data = std::fs::read(&path).map_err(|e| format!("读取共享文件 {path}: {e}"))?;
    let name = opt("--name").unwrap_or_else(|| {
        std::path::Path::new(&path).file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "sample.bin".into())
    });
    let shared = SharedFile::new(name, data);
    let our_hello = w::hello_with_secure_ident(Hello {
        user_hash: md4(b"coldrevive-fr25-live-probe"),
        client_id: 0,
        tcp_port: port,
        tags: vec![
            KadTag { name: vec![ct::NAME], value: KadTagValue::Str("coldrevive-fr25".into()) },
            KadTag { name: vec![ct::VERSION], value: KadTagValue::U32(0x3c) },
        ],
        server_ip: 0,
        server_port: 0,
    });
    let listener = std::net::TcpListener::bind(("0.0.0.0", port))
        .map_err(|e| format!("监听 {port}: {e}"))?;
    // 观测行写 stderr：stdout 只留最终 JSON，报告文件才能被机器直接解析。
    eprintln!("[serve] 等待真实客户端连接 0.0.0.0:{port} file={}", shared.link());
    let (stream, peer) = listener.accept().map_err(|e| format!("accept: {e}"))?;
    let queue = Arc::new(Mutex::new(UploadQueue::new(2)));
    let request_gated_pacing = serve_config.request_gated_pacing;
    let require_obfuscation = args.iter().any(|a| a == "--require-obfuscation");
    serve_config.require_obfuscation = require_obfuscation;
    let cryptkey_loaded = serve_config.secure_ident.is_some();
    let out = serve_with_config(stream, &[shared], &our_hello, &queue, Duration::from_millis(timeout_ms), serve_config);
    if let Ok(ledger) = ledger.lock() {
        save_ledger(ledger_path.as_ref(), &ledger)?;
    }
    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.fr25.live-upload/v1")),
        ("peer", Json::s(&peer.to_string())),
        ("peer_hello", Json::b(out.peer_hello.is_some())),
        ("queue_granted", Json::b(out.queue_granted)),
        ("queue_rank_sent", match out.queue_rank_sent { Some(r) => Json::n(r as f64), None => Json::s("") }),
        ("blocks_sent", Json::n(out.blocks_sent as f64)),
        ("bytes_sent", Json::n(out.bytes_sent as f64)),
        ("idle_resends", Json::n(out.idle_resends as f64)),
        ("max_in_flight_bytes", Json::n(out.max_in_flight_bytes as f64)),
        ("deferred_bytes", Json::n(out.deferred_bytes as f64)),
        ("sx2_requests", Json::n(out.sx2_requests as f64)),
        ("sx2_answers_sent", Json::n(out.sx2_answers_sent as f64)),
        ("aich_requests", Json::n(out.aich_requests as f64)),
        ("aich_answers_sent", Json::n(out.aich_answers_sent as f64)),
        ("secure_ident_state", match out.secure_ident_state { Some(v) => Json::s(&v), None => Json::s("") }),
        ("secure_ident_verified", match out.secure_ident_verified { Some(v) => Json::b(v), None => Json::Null }),
        ("secure_ident_peer_key_len", match out.secure_ident_peer_key_len { Some(v) => Json::n(v as f64), None => Json::Null }),
        ("cryptkey_loaded", Json::b(cryptkey_loaded)),
        ("require_obfuscation", Json::b(require_obfuscation)),
        ("obfuscation_handshake_complete", Json::b(out.obfuscation_handshake_complete)),
        ("emule_queue_used", Json::b(out.emule_queue_used)),
        ("emule_queue_seed_uploaders", Json::n(seed_uploaders as f64)),
        ("browse_requests", Json::n(out.browse_requests as f64)),
        ("browse_files_answers", Json::n(out.browse_files_answers as f64)),
        ("browse_dirs_answers", Json::n(out.browse_dirs_answers as f64)),
        ("browse_dir_files_answers", Json::n(out.browse_dir_files_answers as f64)),
        ("browse_denied_answers", Json::n(out.browse_denied_answers as f64)),
        ("request_gated_pacing", Json::b(request_gated_pacing)),
        ("error", match out.error { Some(e) => Json::s(&e), None => Json::s("") }),
        ("log_tail", Json::arr(out.log.iter().rev().take(12).map(|e| Json::s(&format!("{:?}", e))).collect())),
    ]))
}

/// FR-25：用生产 `cr-ed2k::stack::download` 对真实 eMule/aMule 上传端取片。
/// 两种输入：
/// - `--file <参考文件>`：fileID 由本地内容导出，逐字节对账（旧口径不变）；
/// - `--link ed2k://|file|...`：fileID 来自链接，无本地参考；最终字节必须
///   再次通过 ed2k_hash，`content_matches` 这时等价于 hash 校验，不冒充逐字节对账。
fn run_download(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let host = opt("--host").ok_or("download 缺 --host ip:port")?;
    let timeout_ms: u64 = opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(60_000);
    let ledger_path = opt("--ledger");
    let ledger = Arc::new(Mutex::new(load_ledger(ledger_path.as_ref())?));
    let credits = if ledger_path.is_some() { Some(ledger.clone()) } else { None };
    let our_hello = Hello {
        user_hash: md4(b"coldrevive-fr25-live-probe"),
        client_id: 0,
        tcp_port: 4662,
        tags: vec![
            KadTag { name: vec![ct::NAME], value: KadTagValue::Str("coldrevive-fr25".into()) },
            KadTag { name: vec![ct::VERSION], value: KadTagValue::U32(0x3c) },
        ],
        server_ip: 0,
        server_port: 0,
    };
    let addr: SocketAddr = host.parse().map_err(|_| format!("非法 --host {host}"))?;
    let stream = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(8))
        .map_err(|e| format!("连接 {addr}: {e}"))?;

    let (out, file_name, file_size, file_id, ed2k_link, blind, reference_available) =
        match (opt("--link"), opt("--file")) {
            (Some(link), None) => {
                let target = parse_ed2k_file_link(&link)?;
                let out = download_with_credits(stream, &target, &our_hello, Duration::from_millis(timeout_ms), credits.clone());
                (out, target.name.clone(), target.size, hex(&target.file_id), target.link(), true, false)
            }
            (None, Some(path)) => {
                let name = opt("--name").unwrap_or_else(|| {
                    std::path::Path::new(&path).file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "sample.bin".into())
                });
                let data = std::fs::read(&path).map_err(|e| format!("读取参考文件 {path}: {e}"))?;
                let target = SharedFile::new(name, data);
                let out = download_with_credits(stream, &target, &our_hello, Duration::from_millis(timeout_ms), credits.clone());
                (out, target.name.clone(), target.data.len(), hex(&target.hash()), target.link(), false, true)
            }
            _ => return Err("用法: coldrevive-ed2k download (--link <ed2k://...> | --file <参考文件>) --host ip:port [--out <路径>]".into()),
        };
    if let Ok(ledger) = ledger.lock() {
        save_ledger(ledger_path.as_ref(), &ledger)?;
    }
    if out.completed {
        if let Some(path) = opt("--out").filter(|p| !p.is_empty()) {
            std::fs::write(&path, &out.data)
                .map_err(|e| format!("写入 {path}: {e}"))?;
        }
    }
    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.fr25.live-download/v1")),
        ("host", Json::s(&addr.to_string())),
        ("file_name", Json::s(&file_name)),
        ("file_size", Json::n(file_size as f64)),
        ("file_id", Json::s(&file_id)),
        ("ed2k_link", Json::s(&ed2k_link)),
        ("blind_download", Json::b(blind)),
        ("reference_available", Json::b(reference_available)),
        ("peer_hello", Json::b(out.peer_hello.is_some())),
        ("peer_filename", match out.peer_filename { Some(s) => Json::s(&s), None => Json::s("") }),
        ("hashset_verified", Json::b(out.hashset_verified)),
        ("peer_hashset_answered", Json::b(out.peer_hashset_answered)),
        ("queue_rank_seen", match out.queue_rank_seen { Some(r) => Json::n(r as f64), None => Json::s("") }),
        ("bytes_received", Json::n(out.bytes_received as f64)),
        ("blocks_received", Json::n(out.blocks_received as f64)),
        ("hash_matches", Json::b(out.hash_matches)),
        ("content_matches", Json::b(out.content_matches)),
        ("completed", Json::b(out.completed)),
        ("error", match out.error { Some(e) => Json::s(&e), None => Json::s("") }),
        ("log_tail", Json::arr(out.log.iter().rev().take(12).map(|e| Json::s(&format!("{:?}", e))).collect())),
    ]))
}

/// FR-25 源字典编解码自检：用真实文件内容导出 fileID，按 PROTO §2.2.1 的
/// 0x44 格式编解码并验证 aMule 接纳条件（TAG_SOURCETYPE / TCP+UDP 端口非零）。
/// 只证明**线格式正确**，不发包、不宣称 KAD 已接受源条目。
fn load_ledger(path: Option<&String>) -> Result<CreditLedger, String> {
    match path {
        Some(p) if Path::new(p).exists() => {
            let text = fs::read_to_string(p).map_err(|e| format!("读取账本 {p}: {e}"))?;
            CreditLedger::from_lines(&text)
        }
        _ => Ok(CreditLedger::new()),
    }
}

fn save_ledger(path: Option<&String>, ledger: &CreditLedger) -> Result<(), String> {
    if let Some(p) = path {
        let mut text = ledger.to_lines().join("\n");
        if !text.is_empty() { text.push('\n'); }
        fs::write(p, text).map_err(|e| format!("写入账本 {p}: {e}"))?;
    }
    Ok(())
}

/// 查看/更新 credit 账本。不实现 secure identification，只做本地评分与累计。
fn run_credits(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let ledger_path = opt("--ledger");
    let mut ledger = load_ledger(ledger_path.as_ref())?;
    if let Some(hash_hex) = opt("--user-hash") {
        let hash = unhex16(&hash_hex).ok_or("非法 --user-hash（需 32 HEX）")?;
        if let Some(v) = opt("--uploaded") {
            ledger.add_uploaded(hash, v.parse().map_err(|_| "非法 --uploaded")?);
        }
        if let Some(v) = opt("--downloaded") {
            ledger.add_downloaded(hash, v.parse().map_err(|_| "非法 --downloaded")?);
        }
    }
    save_ledger(ledger_path.as_ref(), &ledger)?;
    let entries: Vec<Json> = ledger.entries().map(|e| Json::obj(vec![
        ("user_hash", Json::s(&hex(&e.user_hash))),
        ("uploaded", Json::n(e.uploaded as f64)),
        ("downloaded", Json::n(e.downloaded as f64)),
        ("ident", Json::s(&format!("{:?}", e.ident))),
        ("score_ratio", Json::n(e.score_ratio() as f64)),
    ])).collect();
    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.credit-ledger/v1")),
        ("ledger", match &ledger_path { Some(p) => Json::s(p), None => Json::s("") }),
        ("entry_count", Json::n(ledger.len() as f64)),
        ("entries", Json::arr(entries)),
        ("note", Json::s("不含 secure identification；ratio 仅用于本地队列排序，不代表 eMule 已认可积分。")),
    ]))
}

/// 客户端间 SX2：对真实 eMule/aMule 发 0x83，解析 0x84 的高 ID 源候选。
/// `candidate_host` 只是对端声称的源，不是已验证可下载源。
fn run_sources(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    // `--file-id` 是只读诊断入口：SX2 请求本身只携带 16 字节 fileID。
    // 生产下载路径仍然只接受本地内容或已解析的 ed2k 链接，不据此声称拥有文件。
    let (path, file_id, file_id_source) = match (opt("--file"), opt("--file-id")) {
        (Some(path), None) => {
            let data = fs::read(&path).map_err(|e| format!("读取 {path}: {e}"))?;
            let id = cr_ed2k::kad::ed2k_hash(&data);
            (path, id, "--file")
        }
        (None, Some(raw)) => {
            let id = unhex16(&raw).ok_or("非法 --file-id（需 32 HEX）")?;
            (format!("<{raw}>"), id, "--file-id")
        }
        (Some(_), Some(_)) => {
            return Err("sources 只能指定 --file 或 --file-id 之一".into());
        }
        (None, None) => {
            return Err("sources 缺 --file <本地参考文件> 或 --file-id <32 HEX>".into());
        }
    };
    let host = opt("--host").ok_or("sources 缺 --host ip:port")?;
    let timeout_ms: u64 = opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(30_000);
    let addr: SocketAddr = host.parse().map_err(|_| format!("非法 --host {host}"))?;
    let stream = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(8))
        .map_err(|e| format!("连接 {addr}: {e}"))?;
    let our_hello = Hello {
        user_hash: md4(b"coldrevive-sx2-live-probe"),
        client_id: 0,
        tcp_port: 4662,
        tags: vec![
            KadTag { name: vec![ct::NAME], value: KadTagValue::Str("coldrevive-sx2".into()) },
            KadTag { name: vec![ct::VERSION], value: KadTagValue::U32(0x3c) },
            // eMule 0.60d BaseClient.cpp CT_EMULE_MISCOPTIONS2 bit 10:
            // m_fSupportsSourceEx2. Without this, a real eMule answers SX1
            // (0x42) or stays silent even when it has a usable source list.
            KadTag { name: vec![ct::EMULE_MISCOPTIONS2], value: KadTagValue::U32(1 << 10) },
        ],
        server_ip: 0,
        server_port: 0,
    };
    let out = request_sources(stream, &file_id, &our_hello, Duration::from_millis(timeout_ms));
    let candidates: Vec<Json> = out.sources.iter().map(|s| {
        let ip = s.ip_bytes().map(Ipv4Addr::from)
            .map(|v| v.to_string()).unwrap_or_else(|| "low-id".into());
        Json::obj(vec![
            ("candidate_host", Json::s(&format!("{ip}:{}", s.port))),
            ("ip", Json::s(&ip)),
            ("port", Json::n(s.port as f64)),
            ("server_ip", Json::s(&Ipv4Addr::from(s.server_ip_bytes()).to_string())),
            ("server_port", Json::n(s.server_port as f64)),
            ("user_hash", Json::s(&hex(&s.user_hash))),
            ("crypt_options", Json::n(s.crypt_options as f64)),
        ])
    }).collect();
    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.sx2.v1")),
        ("host", Json::s(&addr.to_string())),
        ("file", Json::s(&path)),
        ("file_id_source", Json::s(file_id_source)),
        ("file_id", Json::s(&hex(&file_id))),
        ("peer_hello", Json::b(out.peer_hello)),
        ("request_sent", Json::b(out.request_sent)),
        ("version", match out.version { Some(v) => Json::n(v as f64), None => Json::s("") }),
        ("source_count", Json::n(out.sources.len() as f64)),
        ("candidates", Json::arr(candidates)),
        ("note", Json::s("candidate_host 是对端声称的源，不是已验证可下载源；--file-id 仅为 SX2 诊断，不表示本地持有该文件。")),
        ("error", match out.error { Some(e) => Json::s(&e), None => Json::s("") }),
        ("log_tail", Json::arr(out.log.iter().rev().take(12)
            .map(|e| Json::s(&format!("{e:?}"))).collect())),
    ]))
}

/// AICH：本地算 master / part hash / 0x9C 恢复数据；给 `--host` 时按 eMule 0.60d
/// 线格式发 0x9B 并逐块 SHA-1 校验应答，不把「对端回帧」当成「数据正确」。
fn run_aich(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let path = opt("--file").ok_or("aich 缺 --file <本地文件>")?;
    let part: u32 = opt("--part").and_then(|s| s.parse().ok()).unwrap_or(0);
    let timeout_ms: u64 = opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(30_000);
    let data = fs::read(&path).map_err(|e| format!("读取 {path}: {e}"))?;
    let set = AichHashSet::new(&data)?;
    let master = set.master_hash()?;
    let part_size = set.part_size(part)? as usize;
    let offset = part as usize * aich::PART_SIZE as usize;
    let part_data = &data[offset..offset + part_size];
    let recovery = set.part_recovery_data(part)?;
    let file_id = ed2k_hash_from_bytes(&data);
    let mut fields = vec![
        ("schema", Json::s("coldrevive.aich.v1")),
        ("file", Json::s(&path)),
        ("file_size", Json::n(data.len() as f64)),
        ("part", Json::n(part as f64)),
        ("part_size", Json::n(part_size as f64)),
        ("file_id", Json::s(&hex(&file_id))),
        ("master_hash", Json::s(&hex(&master))),
        ("part_hashes", Json::arr(set.part_hashes()?.iter().map(|h| Json::s(&hex(h))).collect())),
        ("recovery_len", Json::n(recovery.len() as f64)),
        ("recovery_hex", Json::s(&hex(&recovery))),
    ];
    if let Some(host) = opt("--host") {
        let addr: SocketAddr = host.parse().map_err(|_| format!("非法 --host {host}"))?;
        let stream = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(8))
            .map_err(|e| format!("连接 {addr}: {e}"))?;
        let our_hello = Hello {
            user_hash: md4(b"coldrevive-aich-live-probe"),
            client_id: 0,
            tcp_port: 4662,
            tags: vec![
                KadTag { name: vec![ct::NAME], value: KadTagValue::Str("coldrevive-aich".into()) },
                KadTag { name: vec![ct::VERSION], value: KadTagValue::U32(0x3c) },
            ],
            server_ip: 0,
            server_port: 0,
        };
        let out = request_aich_recovery(
            stream, &file_id, data.len() as u64, part, &master, part_data,
            &our_hello, Duration::from_millis(timeout_ms),
        );
        fields.push(("host", Json::s(&addr.to_string())));
        fields.push(("peer_hello", Json::b(out.peer_hello)));
        fields.push(("request_sent", Json::b(out.request_sent)));
        fields.push(("answered", Json::b(out.answered)));
        let (verified, leaves) = match out.verification {
            Some(v) => (v.leaves_verified > 0, v.leaves_verified),
            None => (false, 0),
        };
        fields.push(("verified", Json::b(verified)));
        fields.push(("leaves_verified", Json::n(leaves as f64)));
        fields.push(("error", match out.error { Some(e) => Json::s(&e), None => Json::s("") }));
        fields.push(("log_tail", Json::arr(out.log.iter().rev().take(12)
            .map(|e| Json::s(&format!("{e:?}"))).collect())));
    }
    Ok(Json::obj(fields))
}

fn ed2k_hash_from_bytes(data: &[u8]) -> [u8; 16] {
    cr_ed2k::kad::ed2k_hash(data)
}

fn run_source_codec(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let path = opt("--file").ok_or("source-codec 缺 --file <样本>")?;
    let tcp_port: u16 = opt("--tcp-port").unwrap_or_else(|| "4662".into())
        .parse().map_err(|e| format!("--tcp-port 非法: {e}"))?;
    let udp_port: u16 = opt("--udp-port").unwrap_or_else(|| "4672".into())
        .parse().map_err(|e| format!("--udp-port 非法: {e}"))?;
    if tcp_port == 0 || udp_port == 0 {
        return Err("源条目的 TCP/UDP 端口都不能为 0（aMule AddSources 会静默拒绝）".into());
    }
    let data = fs::read(&path).map_err(|e| format!("读取 {path}: {e}"))?;
    let file_id = SharedFile::new(
        Path::new(&path).file_name().map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "sample".into()),
        data.clone(),
    ).hash();
    use cr_ed2k::codecs::source_exchange as sx;
    use cr_ed2k::kad::Tag as KTag;
    let req = sx::PublishSourceRequest {
        file_id,
        source_id: file_id,
        tags: vec![
            KTag::int1(sx::TAG_SOURCETYPE, 1),
            KTag::int2(sx::TAG_SOURCEPORT, tcp_port),
            KTag::int2(sx::TAG_SOURCEUPORT, udp_port),
        ],
    };
    let wire = sx::encode_publish_source(&req);
    let frame = cr_ed2k::wire::frame(cr_ed2k::wire::PROT_EDONKEY,
                                     sx::PUBLISH_SOURCE_REQ, &wire);
    let parsed = cr_ed2k::wire::parse_frame(&frame)
        .map_err(|e| format!("自产帧解析失败: {e}"))?;
    let back = sx::decode_publish_source(&parsed.payload)
        .map_err(|e| format!("0x44 回解失败: {e}"))?;
    let search = sx::SearchSourceRequest {
        file_id, raw_start_position: 0, file_size: data.len() as u64,
    };
    let search_wire = sx::encode_search_source(&search);
    let search_back = sx::decode_search_source(&search_wire)
        .map_err(|e| format!("0x34 回解失败: {e}"))?;
    Ok(Json::obj(vec![
        ("mode", Json::s("codec_only_not_kad_accepted")),
        ("file", Json::s(&path)),
        ("file_id", Json::s(&hex(&file_id))),
        ("publish_opcode", Json::n(sx::PUBLISH_SOURCE_REQ as f64)),
        ("publish_frame_len", Json::n(frame.len() as f64)),
        ("indexable", Json::b(back.is_indexable())),
        ("search_opcode", Json::n(sx::SEARCH_SOURCE_REQ as f64)),
        ("search_wire_len", Json::n(search_wire.len() as f64)),
        ("search_roundtrip_ok", Json::b(search_back == search)),
        ("note", Json::s(concat!(
            "只验证 PROTO §2.2.1 线格式与 aMule 接纳前置条件；",
            "未发包、未取得 0x4B ACK，不等于源字典已发布或公网可下载。"))),
        ("implemented", Json::obj(vec![
            ("server_login", Json::s("cr_ed2k::server: 0x01/0x40/0x16/0x33, eMule 0.60d")),
            ("source_exchange", Json::s("cr_ed2k::source_exchange: SX2 v4 0x83/0x84")),
            ("credit", Json::s("cr_ed2k::credit: local ledger, no secure identification")),
            ("aich", Json::s("cr_ed2k::aich: 0x9B/0x9C recovery tree")),
        ])),
        ("secure_identification", Json::s(cr_ed2k::codecs::feature_status(
            &cr_ed2k::codecs::SECURE_IDENTIFICATION).to_string())),
    ]))
}

/// KAD 源字典的生产接线：把已有的 0x44 发布 / 0x34 查询 codec 真正发到线上，
/// 收 0x4B / 0x3B 应答。仍只按 PROTO §2.2.1 已 pin 的字节格式，不发明新帧；
/// ACK/命中只写到 JSON，不自动判 pass。
fn run_kad_source(args: &[String], publish: bool) -> Result<Json, String> {
    use cr_ed2k::codecs::source_exchange as sx;

    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let mut contacts = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if a != "--bootstrap" { continue; }
        let raw = args.get(i + 1).ok_or("--bootstrap 缺地址")?;
        let addr: SocketAddr = raw.parse()
            .or_else(|_| {
                let ip: Ipv4Addr = raw.parse().map_err(|_| format!("非法地址 {raw}"))?;
                Ok(SocketAddr::V4(SocketAddrV4::new(ip, 4712)))
            })
            .map_err(|e: String| e)?;
        contacts.push(addr);
    }
    if contacts.is_empty() { return Err("至少需要一个 --bootstrap ip:port".into()); }
    let is_public_run = args.iter().any(|a| a == "--public");
    if !is_public_run {
        for c in &contacts {
            if let SocketAddr::V4(v) = c {
                if is_public(*v.ip()) {
                    return Err(format!("{} 是公网地址；联系公共 KAD 必须显式加 --public", c));
                }
            }
        }
    }
    let rate_pps: f64 = opt("--rate-limit-pps")
        .and_then(|s| s.parse().ok())
        .unwrap_or(if is_public_run { 0.2 } else { 0.0 });
    if !rate_pps.is_finite() || rate_pps < 0.0 || rate_pps > 10.0 {
        return Err("--rate-limit-pps 必须在 0..=10 之间（0=不限速）".into());
    }
    if publish && (!is_public_run || rate_pps <= 0.0) {
        return Err("publish-source 只在 --public 且 --rate-limit-pps>0 时允许（G0 最小样本）".into());
    }
    let mut pacer = Pacer::new(rate_pps);
    let timeout_ms: u64 = opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(1800);
    let max_hops: usize = opt("--max-hops").and_then(|s| s.parse().ok()).unwrap_or(6);
    let alpha: usize = opt("--alpha").and_then(|s| s.parse().ok()).unwrap_or(3);
    let no_lookup = args.iter().any(|a| a == "--no-lookup");
    let do_hello = args.iter().any(|a| a == "--hello");
    let hello_try2 = args.iter().any(|a| a == "--hello-try2");
    let hello_plain = args.iter().any(|a| a == "--hello-plain");
    let peer_udp_key: Option<u32> = opt("--peer-udp-key").and_then(|s| s.parse().ok());
    let mut our_public_ip: Option<[u8; 4]> = opt("--our-public-ip")
        .and_then(|s| s.parse::<Ipv4Addr>().ok()).map(|ip| ip.octets());
    let mut our_public_port: Option<u16> = opt("--our-public-port").and_then(|s| s.parse().ok());
    let stun_server: Option<SocketAddr> = opt("--stun").and_then(|s| s.parse().ok());
    let index_envelope = opt("--index-envelope").unwrap_or_else(|| "auto".into());
    if !matches!(index_envelope.as_str(), "auto" | "try2" | "try0" | "plain") {
        return Err(format!("--index-envelope 只能是 auto/try2/try0/plain: {index_envelope}"));
    }
    let bind_port: Option<u16> = opt("--bind-port").and_then(|s| s.parse().ok());
    let tcp_port: u16 = opt("--tcp-port").and_then(|s| s.parse().ok()).unwrap_or(4662);
    if tcp_port == 0 { return Err("--tcp-port 必须非零（aMule AddSources 会拒绝）".into()); }

    // fileID 只从本地内容或已解析的 ed2k 链接取，不接受任意 --key-hex 伪造。
    let (file_id, file_size, file_source) = if publish {
        let path = opt("--file").ok_or("publish-source 缺 --file <共享文件>")?;
        let data = fs::read(&path).map_err(|e| format!("读取 {path}: {e}"))?;
        (SharedFile::new(
            Path::new(&path).file_name().map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "sample".into()), data.clone()).hash(),
         data.len() as u64, format!("file:{path}"))
    } else {
        match (opt("--link"), opt("--file")) {
            (Some(link), None) => {
                let t = parse_ed2k_file_link(&link)?;
                (t.file_id, t.size as u64, format!("link:{link}"))
            }
            (None, Some(path)) => {
                let data = fs::read(&path).map_err(|e| format!("读取 {path}: {e}"))?;
                (SharedFile::new("sample", data.clone()).hash(), data.len() as u64, format!("file:{path}"))
            }
            _ => return Err("search-source 需要 (--link <ed2k://...> | --file <参考文件>)".into()),
        }
    };

    let sock = UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], bind_port.unwrap_or(0))))
        .map_err(|e| format!("bind UDP: {e}"))?;
    let local_udp_port = sock.local_addr().map(|a| a.port()).unwrap_or(0);
    if let Some(server) = stun_server {
        let (ip, port) = stun_on_kad_socket(&sock, server, Duration::from_millis(timeout_ms))?;
        our_public_ip = Some(ip);
        our_public_port = Some(port);
    }
    let advertised_udp_port = our_public_port.unwrap_or(local_udp_port);

    let mut seeds = Vec::new();
    let mut boot_self_ids = HashMap::new();
    let mut boot_results = Vec::new();
    for dest in &contacts {
        match bootstrap(&sock, *dest, Duration::from_millis(timeout_ms), &mut pacer) {
            Ok((ms, self_id, found)) => {
                boot_self_ids.insert(*dest, self_id);
                boot_results.push((*dest, ms));
                if let SocketAddr::V4(v) = dest {
                    seeds.push(Contact { id: self_id, ip: v.ip().octets(), udp: v.port(), tcp: 0, version: 0 });
                }
                seeds.extend(found);
            }
            Err(_) => boot_results.push((*dest, 0)),
        }
    }

    #[derive(Clone, Copy)]
    struct Target { addr: SocketAddrV4, id: [u8; 16], kind: &'static str }
    let mut targets: Vec<Target> = Vec::new();
    let mut lookup_json = Json::obj(vec![("mode", Json::s("direct_bootstrap"))]);
    if is_public_run && !no_lookup {
        let l = lookup_nodes(&sock, seeds, &file_id, Duration::from_millis(timeout_ms),
                             &mut pacer, max_hops, alpha, false);
        let mut in_zone: Vec<Contact> = l.verified.iter().copied()
            .filter(|c| in_tolerance_zone(&c.id, &file_id)).collect();
        in_zone.sort_by_key(|c| xor_distance(&c.id, &file_id));
        let chosen: Vec<Contact> = if in_zone.is_empty() {
            let mut closest = l.verified.clone();
            closest.sort_by_key(|c| xor_distance(&c.id, &file_id));
            closest
        } else { in_zone.clone() };
        targets = chosen.iter().take(3)
            .map(|c| Target { addr: c.addr(), id: c.id, kind: "verified_for_file_id" }).collect();
        lookup_json = Json::obj(vec![
            ("mode", Json::s("kad2_find_node_convergence")),
            ("hops_used", Json::n(l.hops as f64)),
            ("verified_contacts", Json::n(l.verified.len() as f64)),
            ("in_zone_contacts", Json::n(l.in_zone as f64)),
            ("target_count", Json::n(targets.len() as f64)),
        ]);
    }
    if targets.is_empty() {
        targets = boot_results.iter().filter_map(|(dest, _)| {
            if let SocketAddr::V4(v) = dest {
                Some(Target { addr: *v, id: boot_self_ids.get(dest).copied().unwrap_or([0u8; 16]), kind: "bootstrap" })
            } else { None }
        }).collect();
    }
    if targets.is_empty() { return Err("没有任何可应答的 bootstrap/已验证节点，未发包".into()); }

    let mut envelopes: HashMap<String, KadEnvelope> = HashMap::new();
    let mut handshakes = Vec::new();
    for t in &targets {
        let key = t.addr.to_string();
        let receiver_key = match (peer_udp_key, our_public_ip) {
            (Some(k), Some(ip)) => kad_obfuscate::udp_verify_key(k, ip),
            _ => 0,
        };
        let env = if index_envelope == "plain" {
            KadEnvelope::Plain
        } else if receiver_key != 0 && index_envelope != "try0" {
            KadEnvelope::Try2(receiver_key)
        } else if t.id != [0u8; 16] {
            KadEnvelope::Try0 { id: t.id, receiver_key }
        } else {
            KadEnvelope::Plain
        };
        envelopes.insert(key.clone(), env);
        if do_hello && t.id != [0u8; 16] {
            let rec = match kad_hello(&sock, t.addr.into(), &t.id, peer_udp_key, our_public_ip,
                                      tcp_port, advertised_udp_port, hello_try2, hello_plain,
                                      Duration::from_millis(timeout_ms), &mut pacer) {
                Ok(h) => {
                    let mut fields: Vec<(String, Json)> = vec![
                        ("target".into(), Json::s(&key)), ("ok".into(), Json::b(true))];
                    if let Json::Obj(items) = h { fields.extend(items); }
                    Json::Obj(fields)
                }
                Err(e) => Json::obj(vec![("target", Json::s(&key)), ("ok", Json::b(false)), ("error", Json::s(&e))]),
            };
            handshakes.push(rec);
        }
    }

    let payload = if publish {
        let req = sx::PublishSourceRequest {
            file_id,
            source_id: md4(b"coldrevive-fr25-live-probe"),
            tags: sx::highid_source_tags(tcp_port, advertised_udp_port, file_size),
        };
        sx::encode_publish_source(&req)
    } else {
        sx::encode_search_source(&sx::SearchSourceRequest {
            file_id, raw_start_position: 0, file_size,
        })
    };
    let opcode = if publish { sx::PUBLISH_SOURCE_REQ } else { sx::SEARCH_SOURCE_REQ };
    // KAD UDP 帧是 <0xE4><opcode><payload>，不是 eD2k TCP 的 <0xE3><len32><opcode>。
    // 2026-12-04 真机复核发现此前把源发布/检索误套 E3 帧，aMule/eMule 因此静默丢弃；
    // 这里统一走 cr-kad 已 pin 的 KAD 帧构造器，避免两个入口再次分叉。
    let frame = kad_source_frame(opcode, &payload);
    let expect = if publish { OP_PUBLISH_RES } else { OP_SEARCH_RES };

    let mut attempts = Vec::new();
    let mut sources = Vec::new();
    for t in &targets {
        let env = *envelopes.get(&t.addr.to_string()).unwrap_or(&KadEnvelope::Plain);
        let mut rec = Json::obj(vec![
            ("target", Json::s(&t.addr.to_string())),
            ("target_kind", Json::s(t.kind)),
            ("ack", Json::b(false)),
            ("error", Json::s("")),
        ]);
        match kad_exchange(&sock, t.addr.into(), &frame, expect,
                           Duration::from_millis(timeout_ms), &mut pacer, env) {
            Ok((body, ms, obfuscated, _)) => {
                if let Json::Obj(ref mut fields) = rec {
                    fields.push(("rtt_ms".into(), Json::n(ms as f64)));
                    fields.push(("obfuscated_response".into(), Json::b(obfuscated)));
                }
                if publish {
                    match parse_publish_res(&body) {
                        Ok((echo, load)) if echo == file_id => {
                            if let Json::Obj(ref mut fields) = rec {
                                fields[2] = ("ack".into(), Json::b(true));
                                fields.push(("load".into(), Json::n(load as f64)));
                            }
                        }
                        Ok(_) => {
                            if let Json::Obj(ref mut fields) = rec {
                                fields[3] = ("error".into(), Json::s("PUBLISH_RES fileID 回显不符"));
                            }
                        }
                        Err(e) => {
                            if let Json::Obj(ref mut fields) = rec {
                                fields[3] = ("error".into(), Json::s(&e));
                            }
                        }
                    }
                } else {
                    match sx::decode_search_result(&body) {
                        Ok(result) => {
                            if let Json::Obj(ref mut fields) = rec {
                                fields[2] = ("ack".into(), Json::b(true));
                                fields.push(("target_matches_file_id".into(), Json::b(result.target == file_id)));
                                fields.push(("answers".into(), Json::n(result.answers.len() as f64)));
                            }
                            for a in result.answers {
                                let numeric = |name: u8| -> Option<u64> {
                                    a.tags.iter().find(|t| t.name.len() == 1 && t.name[0] == name)
                                        .and_then(|t| match t.value {
                                            KadTagValue::U8(v) => Some(v as u64),
                                            KadTagValue::U16(v) => Some(v as u64),
                                            KadTagValue::U32(v) => Some(v as u64),
                                            KadTagValue::U64(v) => Some(v),
                                            _ => None,
                                        })
                                };
                                let tags: Vec<Json> = a.tags.iter().map(|t| {
                                    let value = match &t.value {
                                        KadTagValue::Str(s) => s.clone(),
                                        KadTagValue::U8(v) => v.to_string(),
                                        KadTagValue::U16(v) => v.to_string(),
                                        KadTagValue::U32(v) => v.to_string(),
                                        KadTagValue::U64(v) => v.to_string(),
                                        KadTagValue::Hash16(h) => hex(h),
                                        KadTagValue::Raw(_, v) => hex(v),
                                    };
                                    Json::obj(vec![
                                        ("name", Json::s(&name_display(&t.name))),
                                        ("value", Json::s(&value)),
                                    ])
                                }).collect();
                                let tcp = numeric(sx::TAG_SOURCEPORT).unwrap_or(0);
                                // aMule 会把源 IP 作为 TAG_SOURCEIP 补回；不要用应答节点
                                // 的 IP 冒充源 IP。只有 tag 缺失时才退回观测节点 IP。
                                let source_ip = numeric(sx::TAG_SOURCEIP)
                                    .and_then(|v| u32::try_from(v).ok())
                                    .map(Ipv4Addr::from)
                                    .unwrap_or_else(|| *t.addr.ip());
                                let host = if tcp == 0 { String::new() }
                                    else { format!("{source_ip}:{tcp}") };
                                sources.push(Json::obj(vec![
                                    ("source_id", Json::s(&hex(&a.answer_id))),
                                    ("observed_kad_node", Json::s(&t.addr.to_string())),
                                    ("candidate_host", Json::s(&host)),
                                    ("tags", Json::arr(tags)),
                                ]));
                            }
                        }
                        Err(e) => {
                            if let Json::Obj(ref mut fields) = rec {
                                fields[3] = ("error".into(), Json::s(e.to_string()));
                            }
                        }
                    }
                }
            }
            Err(e) => {
                if let Json::Obj(ref mut fields) = rec {
                    fields[3] = ("error".into(), Json::s(&e));
                }
            }
        }
        attempts.push(rec);
    }

    Ok(Json::obj(vec![
        ("schema", Json::s(if publish {
            "coldrevive.kad.source-publish/v1"
        } else {
            "coldrevive.kad.source-search/v1"
        })),
        ("mode", Json::s(if publish { "publish_source" } else { "search_source" })),
        ("file_source", Json::s(&file_source)),
        ("file_id", Json::s(&hex(&file_id))),
        ("file_size", Json::n(file_size as f64)),
        ("tcp_port_advertised", Json::n(tcp_port as f64)),
        ("udp_port_advertised", Json::n(advertised_udp_port as f64)),
        ("lookup", lookup_json),
        ("handshake", Json::obj(vec![
            ("enabled", Json::b(do_hello)),
            ("attempts", Json::arr(handshakes)),
        ])),
        ("attempts", Json::arr(attempts)),
        ("sources", Json::arr(sources)),
        ("evidence_valid_for_pass", Json::b(false)),
        ("note", Json::s(concat!(
            "只按 PROTO §2.2.1 已 pin 的 E4 帧 + 0x44/0x34 线格式发包并如实回写应答；",
            "candidate_host 由应答里的 TAG_SOURCEIP + TAG_SOURCEPORT 拼出，缺失时退回观测节点 IP；仍是未验证可下载源。"))),
    ]))
}

/// eD2k LoginServer：按 eMule 0.60d 发 0x01 登录、收 0x40，再用 0x16 搜关键词并收 0x33。
/// 结果里的 client_id/port 是服务器声称的候选源，不做可达性推断。
fn run_server_search(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let host = opt("--host").ok_or("用法: coldrevive-ed2k server-search --host ip:port --term <词> [--public]")?;
    let addr: SocketAddr = host.parse().map_err(|e| format!("非法 --host {host}: {e}"))?;
    if let SocketAddr::V4(v) = addr {
        if is_public(*v.ip()) && !args.iter().any(|a| a == "--public") {
            return Err(format!("{addr} 是公网 server；请联系时显式加 --public"));
        }
    }
    let term = opt("--term").ok_or("server-search 缺 --term <关键词>")?;
    let user_hash = match opt("--user-hash") {
        Some(h) => unhex16(&h).ok_or("非法 --user-hash（需 32 HEX）")?,
        None => md4(b"coldrevive-ed2k-server-login"),
    };
    let nick = opt("--nick").unwrap_or_else(|| "coldrevive".into());
    let tcp_port: u16 = opt("--port").and_then(|s| s.parse().ok()).unwrap_or(4662);
    let timeout_ms: u64 = opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(30_000);
    let hello = ServerHello::new(user_hash, 0, tcp_port, &nick);
    let out = server::login_and_search(addr, &hello, &term, Duration::from_millis(timeout_ms));

    let tags: Vec<Json> = out.files.iter().flat_map(|f| f.tags.iter()).map(|t| Json::obj(vec![
        ("id", match t.id { Some(id) => Json::n(id as f64), None => Json::s("") }),
        ("name", match &t.name { Some(n) => Json::s(n), None => Json::s("") }),
        ("type", Json::n(t.type_byte as f64)),
        ("value", Json::s(&format!("{:?}", t.value))),
    ])).collect();
    let files: Vec<Json> = out.files.iter().map(|f| Json::obj(vec![
        ("file_id", Json::s(&hex(&f.file_id))),
        ("name", match f.name() { Some(n) => Json::s(n), None => Json::s("") }),
        ("size", Json::n(f.size().unwrap_or(0) as f64)),
        ("sources", Json::n(f.sources().unwrap_or(0) as f64)),
        ("complete_sources", Json::n(f.complete_sources().unwrap_or(0) as f64)),
        ("aich_hash", match f.aich_hash() { Some(h) => Json::s(h), None => Json::s("") }),
        ("client_id", Json::n(f.client_id as f64)),
        ("client_ip", Json::s(&Ipv4Addr::from(f.client_id.to_le_bytes()).to_string())),
        ("port", Json::n(f.port as f64)),
        ("high_id_candidate", Json::b(f.client_is_high_id())),
        ("tag_count", Json::n(f.tags.len() as f64)),
    ])).collect();
    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.ed2k-server-search/v1")),
        ("host", Json::s(&addr.to_string())),
        ("term", Json::s(&term)),
        ("public_server_contacted", Json::b(matches!(addr, SocketAddr::V4(v) if is_public(*v.ip())))),
        ("connected", Json::b(out.connected)),
        ("client_id", match out.client_id { Some(id) => Json::n(id as f64), None => Json::s("") }),
        ("high_id", match out.high_id { Some(h) => Json::b(h), None => Json::s("") }),
        ("server_flags", match out.server_flags { Some(f) => Json::n(f as f64), None => Json::s("") }),
        ("client_ip", match out.client_ip { Some(ip) => Json::s(&Ipv4Addr::from(ip).to_string()), None => Json::s("") }),
        ("search_frames", Json::n(out.search_frames as f64)),
        ("result_count", Json::n(out.files.len() as f64)),
        ("more", match out.more { Some(m) => Json::b(m), None => Json::s("") }),
        ("files", Json::arr(files)),
        ("all_tags", Json::arr(tags)),
        ("log", Json::arr(out.log.iter().map(|s| Json::s(s)).collect())),
        ("error", match out.error { Some(e) => Json::s(&e), None => Json::s("") }),
        ("evidence_valid_for_pass", Json::b(false)),
        ("note", Json::s(concat!(
            "按 eMule 0.60d 的 0x01/0x40/0x16/0x33 线格式记录真实 server 应答；",
            "client_id/port 只是 server 声称的源候选，未验证可达，不自动判 pass。"))),
    ]))
}

/// P0-05 真机接线：先明文 0x01/0x4C 拿到真 eMule 的 userhash，再在新连接上用
/// `obfuscation::TcpStreamCipher::client_outgoing`（非 DH basic obfuscation）发
/// marker+randomKeyPart+RC4 hello，验证对端 RC4 sync 应答并完成状态机。
/// DH（client↔server）仍是注入 S，不是 1:1；本命令只走 client↔client 路径。
fn run_obfuscated_handshake(args: &[String]) -> Result<Json, String> {
    use std::io::{Read, Write};

    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let host = opt("--host").ok_or("用法: coldrevive-ed2k obfuscated-handshake --host ip:port [--user-hash 32HEX] [--timeout-ms N]")?;
    let addr: SocketAddr = host.parse().map_err(|e| format!("非法 --host {host}: {e}"))?;
    if let SocketAddr::V4(v) = addr {
        if is_public(*v.ip()) && !args.iter().any(|a| a == "--public") {
            return Err(format!("{addr} 是公网目标；请联系时显式加 --public"));
        }
    }
    let timeout = Duration::from_millis(
        opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(8_000).min(30_000),
    );
    let own_hash = md4(b"coldrevive-obfuscation-probe-v1");

    // 阶段一：明文握手读对端 userhash。显式 --user-hash 可跳过。
    let peer_hash: [u8; 16] = match opt("--user-hash") {
        Some(h) => unhex16(&h).ok_or("非法 --user-hash（需 32HEX）")?,
        None => {
            let s = std::net::TcpStream::connect_timeout(&addr, timeout)
                .map_err(|e| format!("明文 connect {addr}: {e}"))?;
            s.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
            s.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
            let hello = w::default_hello(own_hash, 0, 0, 0, "coldrevive-obfu");
            let mut link = Link::new(s.try_clone().map_err(|e| e.to_string())?);
            link.send_frame(&w::hello_frame(&hello))?;
            let mut found = None;
            let deadline = Instant::now() + timeout;
            while Instant::now() < deadline {
                match link.recv() {
                    Ok(p) if p.opcode == w::op::HELLOANSWER => {
                        found = Some(w::parse_hello(&p.payload, false)?.user_hash);
                        break;
                    }
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            found.ok_or("明文 0x4C HELLOANSWER 未收到，无法取得对端 userhash")?
        }
    };

    // 阶段二：新连接上做 basic obfuscation（client A 方向）。
    let mut s = std::net::TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("混淆 connect {addr}: {e}"))?;
    s.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    let rnd = obfu::random_u32().map_err(|e| e.to_string())?;
    let marker = obfu::pick_tcp_marker(|| {
        obfu::random_u16().map(|v| (v & 0xff) as u8).unwrap_or(0x01)
    });
    let mut cipher = obfu::TcpStreamCipher::client_outgoing(peer_hash, rnd, marker, vec![], vec![])
        .map_err(|e| e.to_string())?;
    let first = cipher.first_frame().map_err(|e| e.to_string())?;
    s.write_all(&first).map_err(|e| format!("发 marker+hello: {e}"))?;

    let mut answer = Vec::new();
    let mut buf = [0u8; 512];
    let deadline = Instant::now() + timeout;
    let mut completed = false;
    let mut handshake_error = String::new();
    while Instant::now() < deadline {
        let n = match s.read(&mut buf) { Ok(0) => break, Ok(n) => n, Err(_) => break };
        answer.extend_from_slice(&buf[..n]);
        match cipher.push(&buf[..n]) {
            Ok(out) if out.is_complete() => { completed = true; break; }
            Ok(_) => continue,
            Err(e) => { handshake_error = format!("{e:?}"); break; }
        }
    }

    // 完成后再发一帧加密的 0x01 HELLO，验证该方向 RC4 连续可用。
    let mut encrypted_hello_sent = false;
    let mut encrypted_answer = false;
    if completed {
        let hello = w::default_hello(own_hash, 0, 0, 0, "coldrevive-obfu");
        let mut frame = w::hello_frame(&hello);
        cipher.prepare_send(&mut frame).map_err(|e| e.to_string())?;
        if s.write_all(&frame).is_ok() {
            encrypted_hello_sent = true;
            let _ = s.set_read_timeout(Some(Duration::from_millis(1500)));
            let n = s.read(&mut buf).unwrap_or(0);
            if n > 0 {
                // push 在 encrypting 状态直接用接收 RC4 流解密。
                if let Ok(out) = cipher.push(&buf[..n]) {
                    encrypted_answer = !out.payload.is_empty();
                }
            }
        }
    }

    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.ed2k-obfuscated-handshake/v1")),
        ("host", Json::s(&addr.to_string())),
        ("peer_user_hash", Json::s(&hex(&peer_hash))),
        ("random_key_part", Json::s(format!("0x{:08x}", rnd))),
        ("marker", Json::s(format!("0x{:02x}", marker))),
        ("first_frame_hex_head", Json::s(hex(&first[..first.len().min(24)]))),
        ("answer_bytes", Json::n(answer.len() as f64)),
        ("handshake_complete", Json::b(completed)),
        ("handshake_error", Json::s(&handshake_error)),
        ("role", Json::s(match cipher.role() { StreamRole::ClientAOutgoing => "clientA-outgoing", _ => "other" })),
        ("encrypted_hello_sent", Json::b(encrypted_hello_sent)),
        ("encrypted_answer_received", Json::b(encrypted_answer)),
        ("dh_keygen", Json::s("client↔client has no DH; server DH is generated in obfuscated-server-handshake")),
        ("evidence_valid_for_pass", Json::b(false)),
        ("note", Json::s(concat!(
            "仅验证 eMule 0.60d basic obfuscation（MD5(userhash||34||rnd) + RC4 1024-discard）",
            "握手帧被真机接受；client↔server 的 DH 路径请用 obfuscated-server-handshake 观测。"))),
    ]))
}

/// P0-05 真机接线：client↔server 768-bit DH obfuscation。
///
/// 与 client↔client 的 basic obfuscation 不同，eMule `StartNegotiation(ECS_PENDING_SERVER)`
/// 要求真实的 128-bit 随机 a、96 B `g^a`，收 96 B `g^b` 后计算 S，再用
/// `MD5(S||34)` / `MD5(S||203)` 加密后续 eD2k 帧。这里用 OS CSPRNG 生成 a，
/// 完成握手后在加密流上发真实 `0x01` 登录并解析加密的 `0x40` IDCHANGE。
/// 只记录真实观测，不判 pass、不报可达率。
fn run_obfuscated_server_handshake(args: &[String]) -> Result<Json, String> {
    use std::io::{Cursor, Read, Write};

    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let host = opt("--host").ok_or(
        "用法: coldrevive-ed2k obfuscated-server-handshake --host ip:port [--user-hash 32HEX] [--timeout-ms N] [--public]"
    )?;
    let addr: SocketAddr = host.parse().map_err(|e| format!("非法 --host {host}: {e}"))?;
    if let SocketAddr::V4(v) = addr {
        if is_public(*v.ip()) && !args.iter().any(|a| a == "--public") {
            return Err(format!("{addr} 是公网 server；请联系时显式加 --public"));
        }
    }
    let timeout = Duration::from_millis(
        opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(8_000).min(30_000),
    );
    let user_hash = match opt("--user-hash") {
        Some(h) => unhex16(&h).ok_or("非法 --user-hash（需 32HEX）")?,
        None => md4(b"coldrevive-obfuscation-server-probe-v1"),
    };

    // OS CSPRNG: DH exponent, semi-random marker, and eMule-style random padding.
    let dh = obfu::generate_dh768().map_err(|e| e.to_string())?;
    let marker = obfu::pick_tcp_marker(|| {
        obfu::random_u16().map(|v| (v & 0xff) as u8).unwrap_or(0x01)
    });
    let hello_padding = obfu::random_bytes((obfu::random_u16().map_err(|e| e.to_string())? & 0x0f) as usize)
        .map_err(|e| e.to_string())?;
    let response_padding = obfu::random_bytes((obfu::random_u16().map_err(|e| e.to_string())? & 0x0f) as usize)
        .map_err(|e| e.to_string())?;
    let mut cipher = obfu::TcpStreamCipher::client_to_server_generated(
        dh.clone(),
        marker,
        hello_padding,
        response_padding,
    ).map_err(|e| e.to_string())?;
    let first = cipher.first_frame().map_err(|e| e.to_string())?;

    let mut stream = std::net::TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("混淆 connect {addr}: {e}"))?;
    stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    stream.write_all(&first).map_err(|e| format!("发 DH hello: {e}"))?;

    let mut answer = Vec::new();
    let mut buf = [0u8; 512];
    let deadline = Instant::now() + timeout;
    let mut handshake_error = String::new();
    while !cipher.is_encrypting() && Instant::now() < deadline {
        let n = match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        answer.extend_from_slice(&buf[..n]);
        if let Err(e) = cipher.push(&buf[..n]) {
            handshake_error = format!("{e:?}");
            break;
        }
    }
    let handshake_complete = cipher.is_encrypting();
    let server_public = if answer.len() >= 1 + obfu::PRIMESIZE_BYTES {
        hex(&answer[1..1 + obfu::PRIMESIZE_BYTES])
    } else {
        String::new()
    };

    let mut delayed_sent = false;
    let mut login_sent = false;
    let mut id_change = Json::Null;
    let mut answer_opcodes = Vec::new();
    let mut login_error = String::new();
    if handshake_complete {
        let delayed = cipher.take_delayed_response().unwrap_or_default();
        let mut login = server::login_frame(&ServerHello::new(
            user_hash,
            0,
            4662,
            "coldrevive-obfu-server",
        )).map_err(|e| format!("构造加密登录帧: {e}"))?;
        cipher.prepare_send(&mut login).map_err(|e| e.to_string())?;
        let mut wire = delayed;
        wire.extend_from_slice(&login);
        if stream.write_all(&wire).is_ok() {
            delayed_sent = true;
            login_sent = true;
        }

        let mut plain = Vec::new();
        let read_deadline = Instant::now() + timeout;
        while Instant::now() < read_deadline && id_change == Json::Null {
            let n = match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => break,
            };
            let out = cipher.push(&buf[..n]).map_err(|e| e.to_string())?;
            plain.extend_from_slice(&out.payload);
            loop {
                let mut cursor = Cursor::new(plain.clone());
                match server::read_frame(&mut cursor) {
                    Ok(frame) => {
                        let consumed = cursor.position() as usize;
                        answer_opcodes.push(format!("0x{:02x}", frame.opcode));
                        if frame.opcode == server::OP_IDCHANGE {
                            match server::parse_id_change(&frame.payload) {
                                Ok(change) => {
                                    id_change = Json::obj(vec![
                                        ("client_id", Json::s(format!("0x{:08x}", change.client_id))),
                                        ("high_id", Json::b(change.is_high_id())),
                                        ("server_flags", match change.server_flags {
                                            Some(v) => Json::s(format!("0x{v:08x}")),
                                            None => Json::s(""),
                                        }),
                                        ("client_ip", match change.client_ip_octets() {
                                            Some(ip) => Json::s(Ipv4Addr::from(ip).to_string()),
                                            None => Json::s(""),
                                        }),
                                    ]);
                                }
                                Err(e) => login_error = format!("解析 0x40: {e}"),
                            }
                        }
                        if consumed == 0 { break; }
                        plain.drain(..consumed);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                    Err(e) => { login_error = format!("解析加密 server 帧: {e}"); break; }
                }
            }
        }
    }

    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.ed2k-obfuscated-server-handshake/v1")),
        ("host", Json::s(&addr.to_string())),
        ("public_target_contacted", Json::b(match addr {
            SocketAddr::V4(v) => is_public(*v.ip()),
            SocketAddr::V6(_) => true,
        })),
        ("user_hash", Json::s(&hex(&user_hash))),
        ("dh", Json::obj(vec![
            ("private_bits", Json::n(128.0)),
            ("prime_bytes", Json::n(obfu::PRIMESIZE_BYTES as f64)),
            ("generator", Json::n(2.0)),
            ("local_public", Json::s(&hex(&dh.public))),
            ("server_public", Json::s(&server_public)),
            ("random_source", Json::s("OS CSPRNG (RtlGenRandom / /dev/urandom)")),
        ])),
        ("marker", Json::s(format!("0x{marker:02x}"))),
        ("first_frame_len", Json::n(first.len() as f64)),
        ("handshake_answer_bytes", Json::n(answer.len() as f64)),
        ("handshake_complete", Json::b(handshake_complete)),
        ("handshake_error", Json::s(&handshake_error)),
        ("delayed_response_sent", Json::b(delayed_sent)),
        ("encrypted_login_sent", Json::b(login_sent)),
        ("encrypted_answer_opcodes", Json::arr(answer_opcodes.into_iter().map(Json::s).collect())),
        ("id_change", id_change),
        ("login_error", Json::s(&login_error)),
        ("evidence_valid_for_pass", Json::b(false)),
        ("note", Json::s(concat!(
            "真实 TCP 上以 OS 随机 128-bit a 完成 client↔server DH、加密 0x01 登录并解析加密 0x40。",
            "只记录单一 server 观测；不判 pass、不报可达率、不外推公网普遍可用。"))),
    ]))
}

/// P0-06 真机接线：扫描真实本地文件 → 单线程 ed2k hash → known.met 往返 →
/// 登录真实 server 并发 `OP_OFFERFILES 0x15`。server 对 0x15 不发帧应答，
/// 故随后发 `0x19 GETSOURCES` 看 server 是否已把本客户端列为该 hash 的源。
/// 这只证明 server 记录了候选，不证明候选可达；不判 pass。
fn run_offer_files(args: &[String]) -> Result<Json, String> {
    use std::io::Write;

    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let host = opt("--host").ok_or("用法: coldrevive-ed2k offer-files --host ip:port --file <路径> --port <本机TCP端口> [--known-met <路径>] [--public]")?;
    let addr: SocketAddr = host.parse().map_err(|e| format!("非法 --host {host}: {e}"))?;
    if let SocketAddr::V4(v) = addr {
        if is_public(*v.ip()) && !args.iter().any(|a| a == "--public") {
            return Err(format!("{addr} 是公网 server；请联系时显式加 --public"));
        }
    }
    let file = opt("--file").ok_or("offer-files 缺 --file <路径>")?;
    let path = Path::new(&file);
    let meta = fs::metadata(path).map_err(|e| format!("stat {file}: {e}"))?;
    if !meta.is_file() { return Err(format!("{file} 不是普通文件")); }
    let size = meta.len();
    let mtime = meta.modified().ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as u32).unwrap_or(0);
    let name = path.file_name().and_then(|s| s.to_str()).ok_or("文件名不是 UTF-8")?.to_string();
    let directory = path.parent().and_then(|p| p.to_str()).unwrap_or("").to_string();

    let mut cfg = SharedDirConfig::new();
    cfg.add_single_file(path);
    let mut publish = SharedPublish::with_config(cfg);
    let scan = publish.scan(vec![ScannedFile::new(&directory, &name, &file, size, mtime)])
        .map_err(|e| e.to_string())?;
    let data = fs::read(path).map_err(|e| format!("读取 {file}: {e}"))?;
    let outcome = publish.hash_next_with(|_| Ok(data.clone())).map_err(|e| e.to_string())?;
    let hash = match outcome {
        shared_publish::HashOutcome::Hashed(h) => h,
        other => return Ok(Json::obj(vec![
            ("schema", Json::s("coldrevive.ed2k.offer-files/v1")),
            ("error", Json::s(format!("hash 未完成: {other:?}"))),
            ("evidence_valid_for_pass", Json::b(false)),
        ])),
    };

    // known.met 往返：内存库 → eMule 字节 → 重新读入，验证 hash 与 part hash 保留。
    let met_path = opt("--known-met");
    let mut met = Json::Null;
    if let Some(p) = met_path.as_ref() {
        let bytes = publish.known.to_met_bytes().map_err(|e| e.to_string())?;
        fs::write(p, &bytes).map_err(|e| format!("写 {p}: {e}"))?;
        let reloaded = shared_publish::KnownFileLibrary::from_met_bytes(&bytes)
            .map_err(|e| format!("known.met 回读失败: {e}"))?;
        let kept = reloaded.get(&hash)
            .map(|r| r.part_hashes == publish.known.get(&hash).unwrap().part_hashes)
            .unwrap_or(false);
        met = Json::obj(vec![
            ("path", Json::s(p)),
            ("bytes", Json::n(bytes.len() as f64)),
            ("header", Json::s(format!("0x{:02x}", bytes[0]))),
            ("hash_kept", Json::b(kept)),
            ("count", Json::n(reloaded.len() as f64)),
        ]);
    }

    let timeout = Duration::from_millis(
        opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(30_000).min(60_000),
    );
    let user_hash = match opt("--user-hash") {
        Some(h) => unhex16(&h).ok_or("非法 --user-hash")?,
        None => md4(b"coldrevive-offer-files-v1"),
    };
    let tcp_port: u16 = opt("--port").and_then(|s| s.parse().ok()).unwrap_or(4662);
    let hello = ServerHello::new(user_hash, 0, tcp_port,
        &opt("--nick").unwrap_or_else(|| "coldrevive".into()));
    let mut stream = std::net::TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("connect {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    let mut log: Vec<String> = Vec::new();
    stream.write_all(&server::login_frame(&hello)?).map_err(|e| format!("发送 0x01: {e}"))?;
    log.push("sent OP_LOGINREQUEST 0x01".into());
    let mut id_change: Option<server::IdChange> = None;
    for _ in 0..32 {
        match server::read_frame(&mut stream) {
            Ok(f) if f.opcode == server::OP_IDCHANGE => {
                let id = server::parse_id_change(&f.payload)?;
                log.push(format!("recv 0x40 id={} high_id={}", id.client_id, id.is_high_id()));
                id_change = Some(id);
                break;
            }
            Ok(f) => log.push(format!("ignored server frame 0x{:02x} {}B", f.opcode, f.payload.len())),
            Err(e) => return Ok(Json::obj(vec![
                ("schema", Json::s("coldrevive.ed2k.offer-files/v1")),
                ("host", Json::s(&addr.to_string())),
                ("error", Json::s(format!("等待 0x40: {e}"))),
                ("log", Json::arr(log.iter().map(|s| Json::s(s)).collect())),
                ("evidence_valid_for_pass", Json::b(false)),
            ])),
        }
    }
    let id_change = id_change.ok_or("连续 32 帧未见 0x40 OP_IDCHANGE")?;
    let id = id_change.client_id;
    let high_id = id_change.is_high_id();
    // eMule 0.60d 对支持 TCP 压缩的新 server 用 0xFBFBFBFB/0xFBFB 占位；
    // 否则 HighID 用真实 IP/port。bit 15 = SRV_TCPFLG_COMPRESSION（Server.h）。
    let srv_tcpflg_compression = 0x0000_0001u32;
    let new_server = id_change.server_flags
        .map(|f| f & srv_tcpflg_compression != 0).unwrap_or(false);
    let (offer_id, offer_port) = if new_server {
        (0xFBFB_FBFB, 0xFBFB)
    } else if high_id {
        (id, tcp_port)
    } else {
        (0, 0)
    };
    let entries = publish.offer_entries(offer_id, offer_port);
    let frame = shared_publish::offer_files_frame(&entries).map_err(|e| e.to_string())?;
    stream.write_all(&frame).map_err(|e| format!("发送 0x15: {e}"))?;
    log.push(format!("sent OP_OFFERFILES 0x15 {}B entries={}", frame.len(), entries.len()));

    // server 不回 0x15；用同一连接查自身 hash 的源列表看是否已登记。
    let req = server_sources::get_sources_payload(&hash, RequestFileSize::Small(size.min(u32::MAX as u64) as u32))
        .map_err(|e| e.to_string())?;
    stream.write_all(&server::frame(server_sources::OP_GETSOURCES, &req)?)
        .map_err(|e| format!("发送 0x19: {e}"))?;
    log.push("sent OP_GETSOURCES 0x19".into());
    let mut sources: Vec<Json> = Vec::new();
    let mut answer_opcode = String::new();
    for _ in 0..32 {
        match server::read_frame(&mut stream) {
            Ok(f) if f.opcode == server_sources::OP_FOUNDSOURCES => {
                answer_opcode = "0x42".into();
                if let Ok(found) = server_sources::parse_found_sources(&f.payload) {
                    log.push(format!("recv 0x42 count={} hash={}", found.sources.len(), hex(&found.file_hash)));
                    for s in found.sources.iter().take(32) {
                        sources.push(Json::obj(vec![
                            ("client_id", Json::n(s.client_id as f64)),
                            ("ip", Json::s(&Ipv4Addr::from(s.client_id.to_le_bytes()).to_string())),
                            ("port", Json::n(s.port as f64)),
                        ]));
                    }
                }
                break;
            }
            Ok(f) => log.push(format!("ignored server frame 0x{:02x} {}B", f.opcode, f.payload.len())),
            Err(e) => { log.push(format!("读 0x42 失败: {e}")); break; }
        }
    }
    let self_listed = sources.iter().any(|s| s.get("client_id").and_then(Json::as_i64) == Some(id as i64));

    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.ed2k.offer-files/v1")),
        ("host", Json::s(&addr.to_string())),
        ("file", Json::s(&file)),
        ("size", Json::n(size as f64)),
        ("hash", Json::s(&hex(&hash))),
        ("connected", Json::b(true)),
        ("client_id", Json::n(id as f64)),
        ("high_id", Json::b(high_id)),
        ("server_tcp_compression", Json::b(new_server)),
        ("offer_id", Json::s(format!("0x{:08x}", offer_id))),
        ("offer_port", Json::n(offer_port as f64)),
        ("publish_frame_hex_head", Json::s(hex(&frame[..frame.len().min(40)]))),
        ("scan", Json::obj(vec![
            ("queued", Json::n(scan.queued as f64)),
            ("already_known", Json::n(scan.already_known as f64)),
        ])),
        ("known_met", met),
        ("answer_opcode", Json::s(&answer_opcode)),
        ("sources", Json::arr(sources)),
        ("self_listed_as_source", Json::b(self_listed)),
        ("log", Json::arr(log.iter().map(|s| Json::s(s)).collect())),
        ("evidence_valid_for_pass", Json::b(false)),
        ("note", Json::s(concat!(
            "0x15 无帧应答；0x42 里出现自身 client_id 只说明 server 记录了候选，",
            "不代表文件可被他人下载，更不代表公网 eD2k 普遍可用。known.met 是字节兼容子集。"))),
    ]))
}

/// 收指定 server 的 UDP 数据报，直到 deadline / `max` 包为止。
fn udp_recv_datagrams(sock: &UdpSocket, from: SocketAddr, deadline: Instant, max: usize) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    while Instant::now() < deadline && out.len() < max {
        let remain = deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() { break; }
        let _ = sock.set_read_timeout(Some(remain));
        let mut buf = vec![0u8; 65535];
        match sock.recv_from(&mut buf) {
            Ok((n, src)) if src == from => { buf.truncate(n); out.push(buf); }
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    out
}

/// P0-09 真机接线：向真实 eD2k server 发 UDP `0x96/0x97`（stat）与
/// `0x98/0x92/0x90 → 0x99`（全局搜索）。帧格式与版本选择由 `server_list.rs`
/// 按 eMule 0.60d 源码 pin。只记录真实观测，不判 pass、不报可达率。
fn run_udp_server(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let sub = args.first().map(|s| s.as_str()).ok_or(
        "用法: coldrevive-ed2k udp-server stat|search --host ip:port [--term <词>] [--version v1|v2|v3] [--obfuscate] [--public] [--timeout-ms N]"
    )?;
    if sub != "stat" && sub != "search" {
        return Err(format!("udp-server 未知子模式 {sub}（仅 stat / search）"));
    }
    let host = opt("--host").ok_or("udp-server 缺 --host ip:port")?;
    let addr: SocketAddr = host.parse().map_err(|e| format!("非法 --host {host}: {e}"))?;
    if let SocketAddr::V4(v) = addr {
        if is_public(*v.ip()) && !args.iter().any(|a| a == "--public") {
            return Err(format!("{addr} 是公网 server；请联系时显式加 --public"));
        }
    }
    // eMule 0.60d 的 UDP server 端口常为 TCP 端口 + 12（ServerList.cpp:305,591），
    // 但现代 server 也用同端口；默认沿用 --host 端口，可用 --udp-port 显式指定。
    let udp_addr: SocketAddr = match opt("--udp-port") {
        Some(p) => {
            let port: u16 = p.parse().map_err(|e| format!("非法 --udp-port {p}: {e}"))?;
            SocketAddr::new(addr.ip(), port)
        }
        None => addr,
    };
    let timeout_ms: u64 = opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(8_000).min(30_000);
    let obfuscate = args.iter().any(|a| a == "--obfuscate");
    let term = opt("--term");
    if sub == "search" && term.as_ref().map(|t| t.is_empty()).unwrap_or(true) {
        return Err("udp-server search 缺非空 --term <关键词>".into());
    }

    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("UDP 绑定失败: {e}"))?;
    let budget = Duration::from_millis(timeout_ms);
    sock.set_read_timeout(Some(budget)).map_err(|e| e.to_string())?;
    let mut du_stats = du::DispatchStats::default();

    // 0x96 challenge：低 16 位用单调时钟注入，避免用进程内伪随机冒充 eMule 的 rand()。
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().subsec_nanos();
    let challenge = make_udp_challenge((nanos & 0xffff) as u16);
    let stat_req = build_udp_stat_req(challenge).frame();
    sock.send_to(&stat_req, udp_addr).map_err(|e| format!("UDP 0x96 发送失败: {e}"))?;
    let stat_deadline = Instant::now() + budget;
    let stat_dgrams = udp_recv_datagrams(&sock, udp_addr, stat_deadline, 32);

    let mut stat_out = Json::Null;
    let mut flags: u32 = 0;
    let mut query_addr = udp_addr;
    let mut udp_base_key = 0u32;
    for d in &stat_dgrams {
        // P1-06：declared-but-unused 的 server UDP opcode 在此显式丢弃，不生成
        // 任何响应；Unknown 仍留给原有 STAT 解析路径自行计数。
        if d.len() >= 2 && d[0] == server_list::PROT_EDONKEY {
            if du::dispatch_inbound(du::Domain::Ed2kServerUdp, d[1], &mut du_stats)
                == du::PolicyAction::Ignore
            {
                continue;
            }
        }
        if d.len() < 3 || d[0] != server_list::PROT_EDONKEY || d[1] != server_list::OP_GLOBSERVSTATRES {
            continue;
        }
        if let Ok(res) = parse_udp_stat_res(&d[2..]) {
            flags = res.udp_flags;
            udp_base_key = res.udp_key;
            // `--udp-port` selects the stat endpoint (TCP+12 in eMule); the
            // obfuscated query still follows the server-advertised ST_UDPPORTOBFUSCATION.
            if obfuscate && res.udp_obfuscation_port != 0 {
                query_addr = SocketAddr::new(addr.ip(), res.udp_obfuscation_port);
            }
            stat_out = Json::obj(vec![
                ("raw_len", Json::n(res.raw_len as f64)),
                ("challenge", Json::n(res.challenge as f64)),
                ("challenge_matches", Json::b(res.challenge_matches(challenge))),
                ("users", Json::n(res.users as f64)),
                ("files", Json::n(res.files as f64)),
                ("max_users", match res.max_users { Some(v) => Json::n(v as f64), None => Json::s("") }),
                ("udp_flags", Json::n(res.udp_flags as f64)),
                ("udp_flags_hex", Json::s(format!("0x{:08x}", res.udp_flags))),
                ("low_id_users", Json::n(res.low_id_users as f64)),
                ("udp_obfuscation_port", Json::n(res.udp_obfuscation_port as f64)),
                ("tcp_obfuscation_port", Json::n(res.tcp_obfuscation_port as f64)),
                ("udp_key", Json::n(res.udp_key as f64)),
                ("ext_get_files", Json::b(res.supports_ext_get_files())),
                ("large_files_udp", Json::b(res.supports_large_files_udp())),
                ("udp_obfuscation", Json::b(res.supports_udp_obfuscation())),
                ("tcp_obfuscation", Json::b(res.supports_tcp_obfuscation())),
            ]);
            break;
        }
    }

    let mut search_out = Json::Null;
    if sub == "search" {
        let tree = server::search_payload(term.as_deref().unwrap_or(""))
            .map_err(|e| format!("搜索树序列化失败: {e}"))?;
        let version = match opt("--version").as_deref() {
            Some("v1") => GlobalSearchVersion::V1,
            Some("v2") => GlobalSearchVersion::V2,
            Some("v3") => GlobalSearchVersion::V3,
            Some(other) => return Err(format!("非法 --version {other}")),
            None => select_global_search_version(flags, false).unwrap_or(GlobalSearchVersion::V1),
        };
        let req = match version {
            GlobalSearchVersion::V1 => build_global_search_req_v1(&tree),
            GlobalSearchVersion::V2 => build_global_search_req_v2(&tree),
            GlobalSearchVersion::V3 => build_global_search_req_v3(&tree),
        }.map_err(|e| format!("全局搜索包构造失败: {e}"))?;
        let sent = req.frame();
        let mut obfuscated_answer_frames = 0usize;
        let wire = if obfuscate {
            if udp_base_key == 0 {
                return Err("UDP 0x97 未提供非零 udp_key；无法做 client↔server 混淆".into());
            }
            let rnd = obfu::random_u16().map_err(|e| e.to_string())?;
            let marker = loop {
                let candidate = obfu::random_u16().map_err(|e| e.to_string())? as u8;
                if candidate != server_list::PROT_EDONKEY {
                    break candidate;
                }
            };
            obfu::encrypt_udp_server(&sent, udp_base_key, rnd, marker, &[])
                .map_err(|e| e.to_string())?
        } else {
            sent.clone()
        };
        sock.send_to(&wire, query_addr).map_err(|e| format!("UDP 全局搜索发送失败: {e}"))?;
        let deadline = Instant::now() + budget;
        let dgrams = udp_recv_datagrams(&sock, query_addr, deadline, 128);
        // eMule 的 0x99 结果可跨数据报：parse_global_search_res 依靠记录间的
        // `<E3 99>` 头判断下一条，因此首帧去头、后续帧保留头原样拼接。
        let mut payload = Vec::new();
        let mut frames = 0usize;
        for d in &dgrams {
            let plain = if obfuscate {
                match obfu::decrypt_udp_server(d, udp_base_key) {
                    Ok(p) => { obfuscated_answer_frames += 1; p }
                    Err(_) => d.clone(),
                }
            } else {
                d.clone()
            };
            if plain.len() >= 2 && plain[0] == server_list::PROT_EDONKEY {
                if du::dispatch_inbound(du::Domain::Ed2kServerUdp, plain[1], &mut du_stats)
                    == du::PolicyAction::Ignore
                {
                    continue;
                }
            }
            if plain.len() >= 2
                && plain[0] == server_list::PROT_EDONKEY
                && plain[1] == server_list::OP_GLOBSEARCHRES
            {
                frames += 1;
                if frames == 1 { payload.extend_from_slice(&plain[2..]); } else { payload.extend_from_slice(&plain); }
            }
        }
        let parsed = if payload.is_empty() { None } else { parse_global_search_res(&payload).ok() };
        let files: Vec<Json> = parsed.as_ref().map(|p| p.results.iter().map(|r| Json::obj(vec![
            ("file_id", Json::s(&hex(&r.file_id))),
            ("name", match r.name() { Some(n) => Json::s(n), None => Json::s("") }),
            ("size", Json::n(r.size().unwrap_or(0) as f64)),
            ("sources", Json::n(r.sources().unwrap_or(0) as f64)),
            ("client_id", Json::n(r.client_id as f64)),
            ("client_ip", Json::s(&Ipv4Addr::from(r.client_id.to_le_bytes()).to_string())),
            ("port", Json::n(r.port as f64)),
        ])).collect()).unwrap_or_default();
        search_out = Json::obj(vec![
            ("request_opcode", Json::s(format!("0x{:02x}", req.opcode))),
            ("version", Json::s(match version { GlobalSearchVersion::V1 => "v1", GlobalSearchVersion::V2 => "v2", GlobalSearchVersion::V3 => "v3" })),
            ("version_auto", Json::b(opt("--version").is_none())),
            ("obfuscated_request", Json::b(obfuscate)),
            ("udp_base_key", Json::s(format!("0x{udp_base_key:08x}"))),
            ("query_endpoint", Json::s(&query_addr.to_string())),
            ("obfuscated_answer_frames", Json::n(obfuscated_answer_frames as f64)),
            ("request_hex_head", Json::s(hex(&sent[..sent.len().min(24)]))),
            ("answer_frames", Json::n(frames as f64)),
            ("result_count", Json::n(files.len() as f64)),
            ("parse_error", Json::b(payload.is_empty() || parsed.is_none())),
            ("results", Json::arr(files)),
        ]);
    }

    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.ed2k-udp-server/v1")),
        ("host", Json::s(&addr.to_string())),
        ("udp_endpoint", Json::s(&udp_addr.to_string())),
        ("mode", Json::s(sub)),
        ("public_server_contacted", Json::b(matches!(addr, SocketAddr::V4(v) if is_public(*v.ip())))),
        ("stat_request_hex", Json::s(hex(&stat_req))),
        ("stat_datagrams", Json::n(stat_dgrams.len() as f64)),
        ("stat", stat_out),
        ("search", search_out),
        ("declared_unused_gate", Json::obj(vec![
            ("domain", Json::s("Ed2kServerUdp")),
            ("ignored", Json::n(du_stats.ignored as f64)),
            ("unknown", Json::n(du_stats.unknown as f64)),
            ("out_of_scope", Json::n(du_stats.out_of_scope as f64)),
        ])),
        ("evidence_valid_for_pass", Json::b(false)),
        ("note", Json::s(concat!(
            "按 eMule 0.60d 的 0x96/0x97 与 0x98/0x92/0x90→0x99 UDP 线格式记录真实 server 应答；",
            "challenge 低 16 位由单调时钟注入；结果里的 client_id/port 未验证可达，不自动判 pass。"))),
    ]))
}

/// P0-01 真机接线：登录后用 `server_sources` 源码 pin 的 0x19/0x23 请求体
/// 向真实 eD2k server 取源，并按 0x42/0x44 字节布局解码。候选只是 server
/// 声称的 IP:port，未验证可达；`evidence_valid_for_pass` 恒为 false。
fn run_get_sources(args: &[String]) -> Result<Json, String> {
    use std::io::Write;

    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let host = opt("--host").ok_or("用法: coldrevive-ed2k get-sources --host ip:port (--file-id 32HEX --size N | --link ed2k://...) [--obfu] [--public]")?;
    let addr: SocketAddr = host.parse().map_err(|e| format!("非法 --host {host}: {e}"))?;
    if let SocketAddr::V4(v) = addr {
        if is_public(*v.ip()) && !args.iter().any(|a| a == "--public") {
            return Err(format!("{addr} 是公网 server；请联系时显式加 --public"));
        }
    }
    let (file_id, size) = if let Some(link) = opt("--link") {
        let target = parse_ed2k_file_link(&link)?;
        (target.file_id, target.size as u64)
    } else {
        let id = unhex16(&opt("--file-id").ok_or("缺 --file-id 或 --link")?)
            .ok_or("--file-id 需 32 HEX")?;
        let size = opt("--size").ok_or("缺 --size <字节>")?
            .parse::<u64>().map_err(|e| format!("非法 --size: {e}"))?;
        (id, size)
    };
    let obfu = args.iter().any(|a| a == "--obfu");
    let req_size = if size > u32::MAX as u64 {
        RequestFileSize::Large(size)
    } else {
        RequestFileSize::Small(size as u32)
    };
    let settings = ObfuscationSettings::default();
    let payload = if obfu {
        server_sources::get_sources_obfu_payload(&file_id, req_size, &settings)
    } else {
        server_sources::get_sources_payload(&file_id, req_size)
    }.map_err(|e| e.to_string())?;
    let request_opcode = if obfu {
        server_sources::OP_GETSOURCES_OBFU
    } else {
        server_sources::OP_GETSOURCES
    };
    let timeout = Duration::from_millis(
        opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(30_000),
    );
    let user_hash = match opt("--user-hash") {
        Some(h) => unhex16(&h).ok_or("非法 --user-hash")?,
        None => md4(b"coldrevive-get-sources-v1"),
    };
    let tcp_port: u16 = opt("--port").and_then(|s| s.parse().ok()).unwrap_or(4662);
    let hello = ServerHello::new(user_hash, 0, tcp_port,
        &opt("--nick").unwrap_or_else(|| "coldrevive".into()));
    let mut stream = std::net::TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("connect {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    let mut log: Vec<String> = Vec::new();
    stream.write_all(&server::login_frame(&hello)?).map_err(|e| format!("发送 0x01: {e}"))?;
    log.push("sent OP_LOGINREQUEST 0x01".into());
    let mut client_id = None;
    let mut high_id = None;
    for _ in 0..32 {
        match server::read_frame(&mut stream) {
            Ok(f) if f.opcode == server::OP_IDCHANGE => {
                let id = server::parse_id_change(&f.payload)?;
                client_id = Some(id.client_id);
                high_id = Some(id.is_high_id());
                log.push(format!("recv 0x40 id={} high_id={}", id.client_id, id.is_high_id()));
                break;
            }
            Ok(f) => log.push(format!("ignored server frame 0x{:02x} {}B", f.opcode, f.payload.len())),
            Err(e) => return Ok(Json::obj(vec![
                ("schema", Json::s("coldrevive.ed2k.get-sources/v1")),
                ("host", Json::s(&addr.to_string())),
                ("connected", Json::b(false)),
                ("error", Json::s(&format!("等待 0x40: {e}"))),
                ("log", Json::arr(log.iter().map(|s| Json::s(s)).collect())),
                ("evidence_valid_for_pass", Json::b(false)),
            ])),
        }
    }
    if client_id.is_none() {
        return Err("连续 32 帧未见 0x40 OP_IDCHANGE".into());
    }
    stream.write_all(&server::frame(request_opcode, &payload)?)
        .map_err(|e| format!("发送 0x{:02x}: {e}", request_opcode))?;
    log.push(format!("sent 0x{:02x} {}B", request_opcode, payload.len()));

    let expected = if obfu { server_sources::OP_FOUNDSOURCES_OBFU } else { server_sources::OP_FOUNDSOURCES };
    let mut answer_opcode = 0u8;
    let mut source_count = 0usize;
    let mut sources = Vec::new();
    let mut error = String::new();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match server::read_frame(&mut stream) {
            Ok(f) if f.opcode == expected => {
                answer_opcode = f.opcode;
                let found = if obfu {
                    server_sources::parse_found_sources_obfu(&f.payload)
                } else {
                    server_sources::parse_found_sources(&f.payload)
                };
                match found {
                    Ok(list) => {
                        source_count = list.sources.len();
                        for s in list.sources.iter().take(50) {
                            let user_hash = s.user_hash.map(|h| hex(&h)).unwrap_or_default();
                            sources.push(Json::obj(vec![
                                ("client_id", Json::n(s.client_id as f64)),
                                ("ip", Json::s(&Ipv4Addr::from(s.client_id.to_le_bytes()).to_string())),
                                ("port", Json::n(s.port as f64)),
                                ("crypt_options", Json::n(s.crypt_options as f64)),
                                ("user_hash", Json::s(&user_hash)),
                            ]));
                        }
                        log.push(format!("recv 0x{:02x} count={}", f.opcode, source_count));
                    }
                    Err(e) => error = format!("解析 0x{:02x}: {e}", f.opcode),
                }
                break;
            }
            Ok(f) => log.push(format!("ignored server frame 0x{:02x} {}B", f.opcode, f.payload.len())),
            Err(e) => {
                error = format!("等待 0x{:02x}: {e}", expected);
                break;
            }
        }
    }
    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.ed2k.get-sources/v1")),
        ("host", Json::s(&addr.to_string())),
        ("public_server_contacted", Json::b(matches!(addr, SocketAddr::V4(v) if is_public(*v.ip())))),
        ("file_id", Json::s(&hex(&file_id))),
        ("file_size", Json::n(size as f64)),
        ("request_opcode", Json::n(request_opcode as f64)),
        ("obfuscated_response", Json::b(obfu)),
        ("connected", Json::b(true)),
        ("client_id", Json::n(client_id.unwrap_or(0) as f64)),
        ("high_id", Json::b(high_id.unwrap_or(false))),
        ("answer_opcode", Json::n(answer_opcode as f64)),
        ("source_count", Json::n(source_count as f64)),
        ("sources", Json::arr(sources)),
        ("log", Json::arr(log.iter().map(|s| Json::s(s)).collect())),
        ("error", Json::s(&error)),
        ("evidence_valid_for_pass", Json::b(false)),
        ("note", Json::s(concat!(
            "按 eMule 0.60d DownloadQueue.cpp/PartFile.cpp 的 0x19/0x23 请求与 0x42/0x44 应答解码；",
            "server 返回的 client_id/port 只是未验证的候选源，不自动判 pass。"))),
    ]))
}

/// 三种共享浏览请求到 eMule 0.60d `ListenSocket.cpp:703-888` 的固定映射。
/// 拆出来供 CLI 测试直接对拍 opcode 与 null/字符串载荷，不靠自解析自。
fn shared_browse_request(want_dirs: bool, dir: Option<&str>)
    -> Result<(u8, &'static [u8], Vec<u8>), String>
{
    if want_dirs && dir.is_some() {
        return Err("--dirs 与 --dir 不能同时使用".into());
    }
    if want_dirs {
        Ok((shared_browse::OP_ASKSHAREDDIRS,
            &[shared_browse::OP_ASKSHAREDDIRSANS, shared_browse::OP_ASKSHAREDDENIEDANS][..],
            shared_browse::ask_shared_dirs_request()))
    } else if let Some(d) = dir {
        Ok((shared_browse::OP_ASKSHAREDFILESDIR,
            &[shared_browse::OP_ASKSHAREDFILESDIRANS, shared_browse::OP_ASKSHAREDDENIEDANS][..],
            shared_browse::ask_shared_files_dir_request(d.as_bytes()).map_err(|e| e.to_string())?))
    } else {
        Ok((shared_browse::OP_ASKSHAREDFILES,
            &[shared_browse::OP_ASKSHAREDFILESANSWER, shared_browse::OP_ASKSHAREDDENIEDANS][..],
            shared_browse::ask_shared_files_request()))
    }
}

/// P1-01 真机接线：对真实 eMule/aMule 发 0x01 HELLO，随后按 eMule 0.60d
/// `ListenSocket.cpp:703-888` 的三种共享浏览请求取应答，并用
/// `cr_ed2k::shared_browse` 的源码 pin 解码器解析。只记录观测，
/// `evidence_valid_for_pass` 恒为 false；不把 server/peer 声称的文件当作已验证可下载源。
fn run_shared_browse(args: &[String]) -> Result<Json, String> {
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let host = opt("--host").ok_or("用法: coldrevive-ed2k shared-browse --host ip:port [--dirs | --dir <伪目录>] [--timeout-ms 8000] [--public]")?;
    let addr: SocketAddr = host.parse()
        .or_else(|_| -> Result<SocketAddr, String> {
            let ip: Ipv4Addr = host.parse().map_err(|_| format!("非法地址 {host}"))?;
            Ok(SocketAddr::V4(SocketAddrV4::new(ip, 4662)))
        })
        .map_err(|e: String| e)?;
    if let SocketAddr::V4(v) = addr {
        if is_public(*v.ip()) && !args.iter().any(|a| a == "--public") {
            return Err(format!("{} 是公网地址；共享浏览必须显式加 --public", v.ip()));
        }
    }
    let timeout_ms: u64 = opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(8_000);
    let want_dirs = args.iter().any(|a| a == "--dirs");
    let dir = opt("--dir");
    let (req_op, expected, payload) = shared_browse_request(want_dirs, dir.as_deref())?;
    let timeout = Duration::from_millis(timeout_ms);
    let stream = std::net::TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("connect {addr}: {e}"))?;
    stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    let mut link = Link::new(stream);
    let our_hello = w::default_hello(md4(b"coldrevive-shared-browse-v1"), 0, 0, 0, "coldrevive-browse");
    link.send_frame(&w::hello_frame(&our_hello))?;

    let deadline = Instant::now() + timeout;
    let mut hello_seen = false;
    let mut request_sent = false;
    let mut answer: Option<w::Packet> = None;
    let mut error: Option<String> = None;
    while Instant::now() < deadline {
        match link.recv() {
            Ok(p) => {
                if p.opcode == w::op::HELLOANSWER {
                    hello_seen = true;
                    if !request_sent {
                        // shared_browse::wrap_packet 只给 opcode+payload（模块是纯 codec）；
                        // 真机发送必须经 Link::send 补 eD2k 6 字节帧头。
                        link.send(w::PROT_EDONKEY, req_op, &payload)?;
                        request_sent = true;
                    }
                    continue;
                }
                if expected.contains(&p.opcode) {
                    answer = Some(p);
                    break;
                }
                // 对端可能先发其他帧；不把它们误判成应答，也不提前终止。
            }
            Err(e) => {
                error = Some(format!("等待 0x{:02x}/0x61: {e}", expected[0]));
                break;
            }
        }
    }
    if !hello_seen {
        let note = "未收到 0x4C HELLOANSWER；按 eMule 握手顺序不发共享浏览请求";
        if error.is_none() { error = Some(note.into()); }
    }

    let mut entries = Vec::new();
    let mut directories = Vec::new();
    let mut answer_opcode = 0u8;
    let mut answer_payload_len = 0usize;
    let mut answer_head = String::new();
    let mut denied = false;
    if let Some(p) = answer {
        answer_opcode = p.opcode;
        answer_payload_len = p.payload.len();
        let head = &p.payload[..p.payload.len().min(512)];
        answer_head = head.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("");
        if p.opcode == shared_browse::OP_ASKSHAREDDENIEDANS {
            denied = true;
            match shared_browse::parse_denied_answer(&p.payload) {
                Ok(()) => {}
                Err(e) => error = Some(format!("0x61 非空载荷: {e}")),
            }
        } else {
            let parsed: Result<(), String> = match p.opcode {
                shared_browse::OP_ASKSHAREDFILESANSWER => {
                    match shared_browse::parse_shared_files_answer(&p.payload) {
                        Ok(list) => {
                            for e in list.iter().take(20) {
                                entries.push(Json::obj(vec![
                                    ("file_id", Json::s(&hex(&e.hash))),
                                    ("name", Json::s(&String::from_utf8_lossy(e.file_name().unwrap_or(b"")).into_owned())),
                                    ("size", Json::n(e.file_size().unwrap_or(0) as f64)),
                                    ("client_id", Json::n(e.client_id as f64)),
                                    ("port", Json::n(e.port as f64)),
                                    ("tag_count", Json::n(e.tags.len() as f64)),
                                ]));
                            }
                            Ok(())
                        }
                        Err(e) => Err(format!("0x4B: {e}")),
                    }
                }
                shared_browse::OP_ASKSHAREDDIRSANS => {
                    match shared_browse::parse_shared_dirs_answer(&p.payload) {
                        Ok(list) => {
                            directories = list.iter().take(20)
                                .map(|d| Json::s(&String::from_utf8_lossy(d).into_owned()))
                                .collect();
                            Ok(())
                        }
                        Err(e) => Err(format!("0x5F: {e}")),
                    }
                }
                shared_browse::OP_ASKSHAREDFILESDIRANS => {
                    match shared_browse::parse_shared_files_dir_answer(&p.payload) {
                        Ok(list) => {
                            directories = vec![Json::s(&String::from_utf8_lossy(&list.directory).into_owned())];
                            for e in list.entries.iter().take(20) {
                                entries.push(Json::obj(vec![
                                    ("file_id", Json::s(&hex(&e.hash))),
                                    ("name", Json::s(&String::from_utf8_lossy(e.file_name().unwrap_or(b"")).into_owned())),
                                    ("size", Json::n(e.file_size().unwrap_or(0) as f64)),
                                    ("client_id", Json::n(e.client_id as f64)),
                                    ("port", Json::n(e.port as f64)),
                                    ("tag_count", Json::n(e.tags.len() as f64)),
                                ]));
                            }
                            Ok(())
                        }
                        Err(e) => Err(format!("0x60: {e}")),
                    }
                }
                other => Err(format!("非预期 opcode 0x{other:02x}")),
            };
            if let Err(e) = parsed { error = Some(e); }
        }
    }

    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.ed2k.shared-browse/v1")),
        ("target", Json::s(&addr.to_string())),
        ("mode", Json::s(if want_dirs { "dirs" } else if dir.is_some() { "files-dir" } else { "files" })),
        ("request_opcode", Json::n(req_op as f64)),
        ("hello_answer_seen", Json::b(hello_seen)),
        ("request_sent", Json::b(request_sent)),
        ("answer_opcode", Json::n(answer_opcode as f64)),
        ("denied", Json::b(denied)),
        ("answer_payload_len", Json::n(answer_payload_len as f64)),
        ("answer_hex_head", Json::s(&answer_head)),
        ("entries", Json::arr(entries)),
        ("directories", Json::arr(directories)),
        ("log", Json::arr(link.log.iter().rev().take(16).map(|e| Json::s(&format!("{:?}", e))).collect())),
        ("error", Json::s(error.as_deref().unwrap_or(""))),
        ("evidence_valid_for_pass", Json::b(false)),
        ("note", Json::s(concat!(
            "按 eMule 0.60d ListenSocket.cpp 的 0x4A/0x4B、0x5D/0x5F、0x5E/0x60 编解码；",
            "条目是 peer 声称的共享列表，未验证可下载，不自动判 pass。"))),
    ]))
}

fn run() -> Result<Json, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(|s| s.as_str()) == Some("publish-source") {
        return run_kad_source(&args[1..], true);
    }
    if args.first().map(|s| s.as_str()) == Some("search-source") {
        return run_kad_source(&args[1..], false);
    }
    if args.first().map(|s| s.as_str()) == Some("source-codec") {
        return run_source_codec(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("download") {
        return run_download(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("aich") {
        return run_aich(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("sources") {
        return run_sources(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("credits") {
        return run_credits(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("server-search") {
        return run_server_search(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("shared-browse") {
        return run_shared_browse(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("get-sources") {
        return run_get_sources(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("udp-server") {
        return run_udp_server(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("offer-files") {
        return run_offer_files(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("obfuscated-handshake") {
        return run_obfuscated_handshake(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("obfuscated-server-handshake") {
        return run_obfuscated_server_handshake(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("compat") {
        return compat::run(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("serve") {
        return run_serve(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("link") {
        return run_link(&args[1..]);
    }
    let opt = |key: &str| -> Option<String> {
        args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
    };
    let term = opt("--term").ok_or("用法: coldrevive-ed2k search --term <词> --bootstrap ip:port [--public] [--rate-limit-pps 0.2] [--key-hex 32HEX]")?;
    let mut contacts = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if a != "--bootstrap" { continue; }
        let raw = args.get(i + 1).ok_or("--bootstrap 缺地址")?;
        let addr: SocketAddr = raw.parse()
            .or_else(|_| {
                let ip: Ipv4Addr = raw.parse().map_err(|_| format!("非法地址 {raw}"))?;
                Ok(SocketAddr::V4(SocketAddrV4::new(ip, 4712)))
            })
            .map_err(|e: String| e)?;
        contacts.push(addr);
    }
    if contacts.is_empty() { return Err("至少需要一个 --bootstrap ip:port".into()); }
    let is_public_run = args.iter().any(|a| a == "--public");
    if !is_public_run {
        for c in &contacts {
            if let SocketAddr::V4(v) = c {
                if is_public(*v.ip()) {
                    return Err(format!("{} 是公网地址；联系公共 KAD 必须显式加 --public", c));
                }
            }
        }
    }
    let rate_pps: f64 = opt("--rate-limit-pps")
        .and_then(|s| s.parse().ok())
        .unwrap_or(if is_public_run { 0.2 } else { 0.0 });
    if !rate_pps.is_finite() || rate_pps < 0.0 || rate_pps > 10.0 {
        return Err("--rate-limit-pps 必须在 0..=10 之间（0=不限速）".into());
    }
    let mut pacer = Pacer::new(rate_pps);
    let timeout_ms: u64 = opt("--timeout-ms").and_then(|s| s.parse().ok()).unwrap_or(1800);
    let retries: usize = opt("--retry").and_then(|s| s.parse().ok()).unwrap_or(2);
    let max_answers: usize = opt("--max-answers").and_then(|s| s.parse().ok()).unwrap_or(20);
    let max_hops: usize = opt("--max-hops").and_then(|s| s.parse().ok()).unwrap_or(6);
    let alpha: usize = opt("--alpha").and_then(|s| s.parse().ok()).unwrap_or(3);
    let no_lookup = args.iter().any(|a| a == "--no-lookup");
    // 诊断旗标：aMule 2.3.3 `Process2SearchKeyRequest` 源码里对 0x33 **没有**责任区
    // 校验（只有 `Process2PublishKeyRequest` 的 0x43 有 SEARCHTOLERANCE 门）。
    // 旧 CLI 把 0x33 也限制在 2^24 区内是 v2.4.105 基于错误归因加的自缚；
    // 开启本旗标后，检索目标改取离 key 最近的已验证节点（仍 ≤3、仍 0.2 pps、
    // 仍 evidence_valid_for_pass=false），用来验证真实关键词能否换回 0x3B。
    let search_closest = args.iter().any(|a| a == "--search-closest");
    // aMule KAD v8 握手：需要对方 CryptoKadUDPKey 与我们可见公网 IP 才能
    // 让 validReceiverKey=true；缺任一项仍发 try-0，但只记录未验证。
    let do_hello = args.iter().any(|a| a == "--hello");
    let hello_try2 = args.iter().any(|a| a == "--hello-try2");
    let hello_plain = args.iter().any(|a| a == "--hello-plain");
    let peer_udp_key: Option<u32> = opt("--peer-udp-key").and_then(|s| s.parse().ok());
    let mut our_public_ip: Option<[u8; 4]> = opt("--our-public-ip")
        .and_then(|s| s.parse::<Ipv4Addr>().ok()).map(|ip| ip.octets());
    let mut our_public_port: Option<u16> = opt("--our-public-port").and_then(|s| s.parse().ok());
    let stun_server: Option<SocketAddr> = opt("--stun").and_then(|s| s.parse().ok());
    let index_envelope = opt("--index-envelope").unwrap_or_else(|| "auto".into());
    let tcp_port: u16 = opt("--tcp-port").and_then(|s| s.parse().ok()).unwrap_or(4662);
    if tcp_port == 0 {
        return Err("--tcp-port 必须非零（aMule AddContact2 会拒绝 HELLO 中的 0 端口）".into());
    }
    if !matches!(index_envelope.as_str(), "auto" | "try2" | "try0" | "plain") {
        return Err(format!("--index-envelope 只能是 auto/try2/try0/plain: {index_envelope}"));
    }
    let bind_port: Option<u16> = opt("--bind-port").and_then(|s| s.parse().ok());
    if let Some(raw) = opt("--bind-port") {
        if bind_port.is_none() || bind_port == Some(0) {
            return Err(format!("--bind-port 非法: {raw}"));
        }
    }
    if let Some(raw) = opt("--stun") {
        if stun_server.is_none() { return Err(format!("--stun 非法（需 ip:port）: {raw}")); }
    }
    if let Some(raw) = opt("--our-public-port") {
        if our_public_port.is_none() || our_public_port == Some(0) {
            return Err(format!("--our-public-port 非法: {raw}"));
        }
    }
    if let Some(raw) = opt("--peer-udp-key") {
        if peer_udp_key.is_none() {
            return Err(format!("--peer-udp-key 非法: {raw}"));
        }
    }
    if let Some(raw) = opt("--our-public-ip") {
        if our_public_ip.is_none() {
            return Err(format!("--our-public-ip 非法: {raw}"));
        }
    }
    // A 轨最小样本发布：一个唯一关键词、一个已验证在区节点、0.2 pps；不批量。
    let publish_file = opt("--publish-file");
    if publish_file.is_some() && (!is_public_run || rate_pps <= 0.0) {
        return Err("--publish-file 只在 --public 且 --rate-limit-pps>0 时允许（G0 最小样本）".into());
    }
    let key_hex_override = opt("--key-hex");
    let key = match &key_hex_override {
        Some(raw) => parse_key_hex(raw)
            .ok_or_else(|| format!("--key-hex 必须是 32 位十六进制: {raw}"))?,
        None => ed2k_keyword_key(&term),
    };
    let frame = search_key_req(&key);
    let bind_addr = SocketAddr::from(([0, 0, 0, 0], bind_port.unwrap_or(0)));
    let sock = UdpSocket::bind(bind_addr).map_err(|e| format!("bind UDP: {e}"))?;
    let local_udp_port = sock.local_addr().map(|a| a.port()).unwrap_or(0);
    // STUN 应答必须在同一条 socket 上拿：NAT 每次给新 socket 分配不同的外部端口，
    // 用别的 socket 探测到的端口填 HELLO 载荷只会让 HELLO_RES 发到错误端口。
    let mut stun_mapped = String::new();
    if let Some(server) = stun_server {
        let (ip, port) = stun_on_kad_socket(&sock, server, Duration::from_millis(timeout_ms))?;
        stun_mapped = format!("{}:{}", Ipv4Addr::from(ip), port);
        our_public_ip = Some(ip);
        our_public_port = Some(port);
    }
    let mut all: Vec<Answer> = Vec::new();
    let mut probes: Vec<Json> = Vec::new();
    let mut first_error = String::new();
    let mut seeds: Vec<Contact> = Vec::new();
    let mut boot_results: Vec<(SocketAddr, Option<u64>, String)> = Vec::new();
    let mut boot_self_ids: std::collections::HashMap<SocketAddr, [u8; 16]> = std::collections::HashMap::new();
    for dest in &contacts {
        match bootstrap(&sock, *dest, Duration::from_millis(timeout_ms), &mut pacer) {
            Ok((ms, self_id, found)) => {
                boot_self_ids.insert(*dest, self_id);
                boot_results.push((*dest, Some(ms), String::new()));
                if let SocketAddr::V4(v) = dest {
                    seeds.push(Contact { id: self_id, ip: v.ip().octets(), udp: v.port(), tcp: 0, version: 0 });
                }
                seeds.extend(found);
            }
            Err(e) => {
                let msg = format!("{dest}: {e}");
                if first_error.is_empty() { first_error = msg.clone(); }
                boot_results.push((*dest, None, msg));
            }
        }
    }

    #[derive(Clone, Copy)]
    struct Target { addr: SocketAddrV4, id: [u8; 16], kind: &'static str }
    let mut targets: Vec<Target> = Vec::new();
    let lookup_json = if is_public_run && !no_lookup {
        let l = lookup_nodes(&sock, seeds, &key, Duration::from_millis(timeout_ms),
                             &mut pacer, max_hops, alpha, false);
        let mut in_zone: Vec<Contact> = l.verified.iter().copied()
            .filter(|c| in_tolerance_zone(&c.id, &key)).collect();
        in_zone.sort_by_key(|c| xor_distance(&c.id, &key));
        // G0 最小样本：最多 3 个已验证节点，不批量发检索。
        // 默认只取在区节点；--search-closest 诊断臂改取最近的已验证节点
        // （aMule 0x33 无责任区门，见上方注释），仍保留 3 个上限与 0.2 pps。
        let chosen: Vec<Contact> = if search_closest && in_zone.is_empty() {
            let mut closest: Vec<Contact> = l.verified.iter().copied().collect();
            closest.sort_by_key(|c| xor_distance(&c.id, &key));
            closest
        } else {
            in_zone.clone()
        };
        let target_kind = if search_closest && in_zone.is_empty() { "verified_closest_no_zone" } else { "verified_in_zone" };
        targets = chosen.iter().take(3)
            .map(|c| Target { addr: c.addr(), id: c.id, kind: target_kind }).collect();
        let target_addrs: Vec<Json> = targets.iter().map(|t| Json::s(&t.addr.to_string())).collect();
        Json::obj(vec![
            ("mode", Json::s("kad2_find_node_convergence")),
            ("max_hops", Json::n(max_hops as f64)),
            ("alpha", Json::n(alpha as f64)),
            ("hops_used", Json::n(l.hops as f64)),
            ("sent", Json::n(l.sent as f64)),
            ("answered", Json::n(l.answered as f64)),
            ("verified_contacts", Json::n(l.verified.len() as f64)),
            ("in_zone_contacts", Json::n(l.in_zone as f64)),
            ("closest_top_chunk", Json::n(l.closest_top_chunk as f64)),
            ("tolerance_zone_reached", Json::b(l.in_zone > 0)),
            ("search_closest", Json::b(search_closest)),
            ("search_targets", Json::arr(target_addrs)),
            ("note", Json::s("默认 0x33 只发给 2^24 区内已验证节点；--search-closest 诊断臂改取最近已验证节点（aMule 0x33 无责任区门），两者都 ≤3 且 0.2 pps")),
        ])
    } else {
        for (dest, boot_ms, err) in &boot_results {
            if err.is_empty() && boot_ms.is_some() {
                if let SocketAddr::V4(v) = dest {
                    // 用 BOOTSTRAP_RES 自报的 KadID 做混淆封装；拿不到才退回明文（LAN 控制臂）。
                    let id = boot_self_ids.get(dest).copied().unwrap_or([0u8; 16]);
                    targets.push(Target { addr: *v, id, kind: "bootstrap" });
                }
            }
        }
        Json::obj(vec![
            ("mode", Json::s("direct_bootstrap")),
            ("note", Json::s("非公网模式保留原有直连路径（LAN 真实 aMuleD 回归用）")),
        ])
    };

    // 每个目标最终采用的混淆信封。HELLO 不是行政前置，但显式 --hello 时
    // 会先走 v8 三次握手；后续 0x33/0x43 用 try-2（已知对方 verify key）或 try-0。
    let mut envelopes: HashMap<String, KadEnvelope> = HashMap::new();
    let mut handshake_json = Vec::new();
    // HELLO 载荷里的 sourceUpPort 必须是对端实际可见的端口；NAT 后不能填本地端口。
    let advertised_udp_port = our_public_port.unwrap_or(local_udp_port);
    for t in &targets {
        let key = t.addr.to_string();
        let receiver_key = match (peer_udp_key, our_public_ip) {
            (Some(k), Some(ip)) => kad_obfuscate::udp_verify_key(k, ip),
            _ => 0,
        };
        let envelope = if index_envelope == "plain" {
            KadEnvelope::Plain
        } else if receiver_key != 0 && index_envelope != "try0" {
            KadEnvelope::Try2(receiver_key)
        } else if receiver_key != 0 && index_envelope == "try0" {
            KadEnvelope::Try0 { id: t.id, receiver_key }
        } else if t.id != [0u8; 16] {
            KadEnvelope::Try0 { id: t.id, receiver_key: 0 }
        } else {
            KadEnvelope::Plain
        };
        envelopes.insert(key.clone(), envelope);
        if do_hello && t.id != [0u8; 16] {
            let rec = match kad_hello(&sock, t.addr.into(), &t.id, peer_udp_key, our_public_ip,
                                      tcp_port, advertised_udp_port, hello_try2, hello_plain,
                                      Duration::from_millis(timeout_ms), &mut pacer) {
                Ok(h) => {
                    let mut fields: Vec<(String, Json)> = vec![
                        ("target".into(), Json::s(&key)),
                        ("ok".into(), Json::b(true)),
                    ];
                    if let Json::Obj(items) = h { fields.extend(items); }
                    Json::Obj(fields)
                }
                Err(e) => Json::obj(vec![
                    ("target", Json::s(&key)),
                    ("ok", Json::b(false)),
                    ("error", Json::s(&e)),
                ]),
            };
            handshake_json.push(rec);
        }
    }
    let handshake = Json::obj(vec![
        ("enabled", Json::b(do_hello)),
        ("try2_requested", Json::b(hello_try2)),
        ("plain_requested", Json::b(hello_plain)),
        ("peer_udp_key_supplied", Json::b(peer_udp_key.is_some())),
        ("our_public_ip_supplied", Json::b(our_public_ip.is_some())),
        ("attempts", Json::arr(handshake_json)),
    ]);

    let publish_json = match &publish_file {
        None => Json::obj(vec![("mode", Json::s("none"))]),
        Some(path) => {
            let data = fs::read(path).map_err(|e| format!("读取 --publish-file {path}: {e}"))?;
            let name = Path::new(path).file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .ok_or("--publish-file 路径没有文件名")?;
            let file_id = SharedFile::new(name.clone(), data.clone()).hash();
            let req = publish_key_req(&key, &file_id, &name, data.len() as u32);
            let mut attempts = Vec::new();
            let mut acked = 0usize;
            // 同一个唯一 key 最多投 3 个已验证在区节点（G0 sample_size=3），
            // 因为 S2 §20.5 实测其中一部分节点「能问路但不接收索引」。
            for t in targets.iter().take(3) {
                let mut rec = vec![
                    ("target", Json::s(&t.addr.to_string())),
                    ("top_chunk", Json::n(top_chunk(&t.id, &key) as f64)),
                    ("ack", Json::b(false)),
                    ("load", Json::n(-1.0)),
                    ("rtt_ms", Json::n(0.0)),
                    ("error", Json::s("")),
                ];
                // 索引操作按握手结果走 try-2（已知对方 verify key）或 try-0。
                let env = *envelopes.get(&t.addr.to_string())
                    .unwrap_or(&KadEnvelope::Try0 { id: t.id, receiver_key: 0 });
                match kad_exchange(&sock, t.addr.into(), &req, OP_PUBLISH_RES,
                                   Duration::from_millis(timeout_ms), &mut pacer, env) {
                    Ok((payload, ms, _, _)) => match parse_publish_res(&payload) {
                        Ok((echo, load)) if echo == key => {
                            acked += 1;
                            rec[2] = ("ack", Json::b(true));
                            rec[3] = ("load", Json::n(load as f64));
                            rec[4] = ("rtt_ms", Json::n(ms as f64));
                        }
                        Ok(_) => rec[5] = ("error", Json::s("PUBLISH_RES key 回显不符")),
                        Err(e) => rec[5] = ("error", Json::s(&e)),
                    },
                    Err(e) => rec[5] = ("error", Json::s(&e)),
                }
                attempts.push(Json::obj(rec));
            }
            if attempts.is_empty() {
                attempts.push(Json::obj(vec![
                    ("target", Json::s("")),
                    ("ack", Json::b(false)),
                    ("error", Json::s("没有 2^24 责任区内已验证节点，未发布")),
                ]));
            }
            Json::obj(vec![
                ("mode", Json::s("a_track_minimal_sample")),
                ("file", Json::s(path)),
                ("file_id", Json::s(&hex(&file_id))),
                ("ack_count", Json::n(acked as f64)),
                ("attempts", Json::arr(attempts)),
                ("note", Json::s("ACK 只证明对端收下 key；公网可检索只认随后真实 SEARCH_RES")),
            ])
        }
    };

    let mut seen_files: HashSet<[u8; 16]> = HashSet::new();
    for t in &targets {
        let dest: SocketAddr = t.addr.into();
        let boot_ms = boot_results.iter()
            .find(|(d, _, _)| *d == dest).and_then(|(_, m, _)| *m).unwrap_or(0);
        let mut contact_error = String::new();
        let mut got = None;
        let envelope = *envelopes.get(&t.addr.to_string())
            .unwrap_or(&if t.id == [0u8; 16] { KadEnvelope::Plain } else {
                KadEnvelope::Try0 { id: t.id, receiver_key: 0 }
            });
        for attempt in 0..retries {
            if attempt > 0 { std::thread::sleep(Duration::from_millis(1200)); }
            match exchange(&sock, dest, &frame, Duration::from_millis(timeout_ms), &mut pacer, envelope) {
                Ok(v) => { got = Some(v); break; }
                Err(e) if contact_error.is_empty() => contact_error = format!("{dest}: {e}"),
                Err(_) => {}
            }
        }
        if !contact_error.is_empty() && first_error.is_empty() { first_error = contact_error.clone(); }
        match got {
            Some((sender, target, answers, rtt_ms, obfuscated)) => {
                probes.push(Json::obj(vec![
                    ("contact", Json::s(&dest.to_string())),
                    ("target_kind", Json::s(t.kind)),
                    ("top_chunk", Json::n(top_chunk(&t.id, &key) as f64)),
                    ("bootstrap_ms", Json::n(boot_ms as f64)),
                    ("obfuscated_response", Json::b(obfuscated)),
                    ("sender", Json::s(&hex(&sender))),
                    ("target", Json::s(&hex(&target))),
                    ("target_matches_key", Json::b(target == key)),
                    ("answers", Json::n(answers.len() as f64)),
                    ("rtt_ms", Json::n(rtt_ms as f64)),
                ]));
                for a in answers {
                    if seen_files.insert(a.file_id) { all.push(a); }
                }
            }
            None => probes.push(Json::obj(vec![
                ("contact", Json::s(&dest.to_string())),
                ("target_kind", Json::s(t.kind)),
                ("top_chunk", Json::n(top_chunk(&t.id, &key) as f64)),
                ("bootstrap_ms", Json::n(boot_ms as f64)),
                ("error", Json::s(&contact_error)),
            ])),
        }
    }
    // bootstrap 失败但没进入检索的入口也要留证据，不能只报成功路径。
    for (dest, boot_ms, err) in &boot_results {
        if !err.is_empty() && !targets.iter().any(|t| t.addr.to_string() == dest.to_string()) {
            probes.push(Json::obj(vec![
                ("contact", Json::s(&dest.to_string())),
                ("target_kind", Json::s("bootstrap_failed")),
                ("bootstrap_ms", Json::n(boot_ms.unwrap_or(0) as f64)),
                ("error", Json::s(err)),
            ]));
        }
    }
    all.truncate(max_answers);
    let links: Vec<Json> = all.iter().filter_map(|a| ed2k_link(a).map(|l| Json::s(&l))).collect();
    Ok(Json::obj(vec![
        ("schema", Json::s("coldrevive.fr24.kad-search/v1")),
        ("term", Json::s(&term)),
        ("keyword_key", Json::s(&hex(&key))),
        ("key_source", Json::s(if key_hex_override.is_some() { "hex_override" } else { "md4_term" })),
        ("keyword_key_is_unnamespaced_md4", Json::b(key_hex_override.is_none())),
        ("rate_limit_pps", Json::n(rate_pps)),
        ("rate_limited", Json::b(rate_pps > 0.0)),
        ("public_kad_contacted", Json::b(is_public_run)),
        ("local_udp_port", Json::n(local_udp_port as f64)),
        ("advertised_udp_port", Json::n(advertised_udp_port as f64)),
        ("tcp_port_advertised", Json::n(tcp_port as f64)),
        ("index_envelope", Json::s(&index_envelope)),
        ("stun_mapped", Json::s(&stun_mapped)),
        ("lookup", lookup_json),
        ("handshake", handshake),
        ("publish", publish_json),
        ("contacts", Json::arr(probes)),
        ("answers", Json::arr(all.iter().map(answer_json).collect())),
        ("answer_count", Json::n(all.len() as f64)),
        ("ed2k_links", Json::arr(links)),
        // 红线：程序永不自证证据有效；pass 只能由执行人按真实证据回填。
        ("evidence_valid_for_pass", Json::b(false)),
        ("error", Json::s(&first_error)),
    ]))
}

fn main() -> ExitCode {
    match run() {
        Ok(j) => { println!("{}", j.dump()); ExitCode::SUCCESS }
        Err(e) => { eprintln!("coldrevive-ed2k: {e}"); ExitCode::FAILURE }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacer_defaults_match_g0_rate() {
        assert_eq!(Pacer::new(0.2).interval, Duration::from_millis(5000));
        assert!(Pacer::new(0.0).interval.is_zero());
    }

    #[test]
    fn parse_key_hex_accepts_exact_32_hex_and_rejects_junk() {
        let id = [0x27, 0xd3, 0xcc, 0xfa, 0x6c, 0x72, 0x9e, 0xe4,
                  0xfe, 0xd8, 0x26, 0x2b, 0x21, 0xfd, 0xa1, 0x16];
        let raw = hex(&id);
        assert_eq!(parse_key_hex(&raw), Some(id));
        assert_eq!(parse_key_hex(&raw.to_uppercase()), Some(id));
        // 靶机 KadID +1 仍落在 2^24 责任区（top_chunk=0），是 W5.1g 的贴键口径。
        let mut near = id;
        near[15] = near[15].wrapping_add(1);
        assert_eq!(parse_key_hex(&hex(&near)), Some(near));
        assert_eq!(parse_key_hex("27d3ccfa"), None);
        assert_eq!(parse_key_hex(&format!("{}00", raw)), None);
        assert_eq!(parse_key_hex(&format!("zz{}", &raw[2..])), None);
    }

    #[test]
    fn stun_on_kad_socket_reads_xor_mapped_address() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let server_addr = server.local_addr().unwrap();
        let helper = std::thread::spawn(move || {
            let mut buf = [0u8; 1500];
            let (n, src) = server.recv_from(&mut buf).unwrap();
            let req = &buf[..n];
            assert_eq!(u16::from_be_bytes([req[0], req[1]]), cr_nat::stun::BINDING_REQUEST);
            let mut tid = [0u8; 12];
            tid.copy_from_slice(&req[8..20]);
            let mut value = [0u8; 8];
            value[1] = 0x01;
            let port = 54321u16;
            value[2..4].copy_from_slice(&(port ^ (cr_nat::stun::MAGIC >> 16) as u16).to_be_bytes());
            value[4..8].copy_from_slice(&(u32::from(Ipv4Addr::new(203, 0, 113, 7))
                                          ^ cr_nat::stun::MAGIC).to_be_bytes());
            let mut resp = vec![0x01, 0x01, 0, 0];
            resp.extend_from_slice(&cr_nat::stun::MAGIC.to_be_bytes());
            resp.extend_from_slice(&tid);
            resp.extend_from_slice(&cr_nat::stun::attr(cr_nat::stun::ATTR_XOR_MAPPED, &value));
            server.send_to(&resp, src).unwrap();
        });
        let client = UdpSocket::bind("127.0.0.1:0").unwrap();
        let (ip, port) = stun_on_kad_socket(&client, server_addr, Duration::from_secs(2)).unwrap();
        assert_eq!(ip, [203, 0, 113, 7]);
        assert_eq!(port, 54321);
        helper.join().unwrap();
    }

    #[test]
    fn parses_kad_search_res_with_a_real_tag_shape() {
        let mut p = Vec::new();
        p.extend_from_slice(&[0x11; 16]); // sender
        p.extend_from_slice(&[0x22; 16]); // target
        p.extend_from_slice(&1u16.to_le_bytes());
        p.extend_from_slice(&[0xab; 16]); // file_id
        p.push(2); // tag count
        // TAG_FILENAME (0x01), KAD string tag type 0x02, name len 1, name 0x01
        p.push(TAG_STRING);
        p.extend_from_slice(&1u16.to_le_bytes());
        p.push(TAG_FILENAME);
        p.extend_from_slice(&8u16.to_le_bytes());
        p.extend_from_slice(b"test.bin");
        // TAG_FILESIZE (0x02), UINT32, name len 1, value 1024
        p.push(TAG_U32);
        p.extend_from_slice(&1u16.to_le_bytes());
        p.push(TAG_FILESIZE);
        p.extend_from_slice(&1024u32.to_le_bytes());

        let (sender, target, answers) = parse_search_res(&p).unwrap();
        assert_eq!(sender, [0x11; 16]);
        assert_eq!(target, [0x22; 16]);
        assert_eq!(answers.len(), 1);
        let link = ed2k_link(&answers[0]).unwrap();
        assert!(link.contains("|1024|"), "{link}");
        assert!(link.ends_with("/"));
    }

    #[test]
    fn rejects_strn_tag_on_kad_path() {
        let mut p = vec![0u8; 32];
        p.extend_from_slice(&1u16.to_le_bytes());
        p.extend_from_slice(&[0u8; 16]);
        p.push(1);
        p.push(0x11); // STR1: invalid on KAD ReadTag path
        p.extend_from_slice(&1u16.to_le_bytes());
        p.push(0x01);
        assert!(parse_search_res(&p).is_err());
    }

    #[test]
    fn get_sources_cli_request_body_matches_downloadqueue_layout() {
        // eMule 0.60d DownloadQueue.cpp:1376-1392: <hash16><size u32 LE>；
        // 0x19 与 0x23 的请求体相同，只有 opcode 不同。
        let small = server_sources::get_sources_payload(
            &[0x11; 16], RequestFileSize::Small(451_668_914),
        ).unwrap();
        assert_eq!(small.len(), 20);
        assert_eq!(&small[..16], &[0x11; 16]);
        assert_eq!(&small[16..20], &451_668_914u32.to_le_bytes());
        let big = 5_000_000_000u64;
        let large = server_sources::get_sources_obfu_payload(
            &[0x22; 16], RequestFileSize::Large(big), &ObfuscationSettings::default(),
        ).unwrap();
        assert_eq!(large.len(), 28);
        assert_eq!(&large[16..20], &0u32.to_le_bytes());
        assert_eq!(&large[20..28], &big.to_le_bytes());
    }

    #[test]
    fn shared_browse_cli_request_mapping_matches_emule_listensocket() {
        let (op, expected, payload) = shared_browse_request(false, None).unwrap();
        assert_eq!(op, 0x4a);
        assert!(payload.is_empty());
        assert_eq!(expected, &[0x4b, 0x61]);

        let (op, expected, payload) = shared_browse_request(true, None).unwrap();
        assert_eq!(op, 0x5d);
        assert!(payload.is_empty());
        assert_eq!(expected, &[0x5f, 0x61]);

        let (op, expected, payload) = shared_browse_request(false, Some("incoming")).unwrap();
        assert_eq!(op, 0x5e);
        assert_eq!(payload, b"\x08\x00incoming".to_vec());
        assert_eq!(expected, &[0x60, 0x61]);

        assert!(shared_browse_request(true, Some("incoming")).is_err());
    }

    #[test]
    fn shared_browse_cli_decodes_captured_real_emule_answer() {
        // 2026-12-03 209 eMule 0.60d 真实 0x4B 载荷（SeeShare=0），
        // 原样取自 tests/e2e/w25-daemon/reports/shared-browse-everybody-probe.json。
        let raw = "020000005f09bb40d54a8b211d9787fae4fc0f540000000000000400000002010001100063722d7378322d6c617267652e62696e03010002000e270702010003030050726f02010004030062696e91293ba78c8f6479bb1c90b3b57d2ed600000000000004000000020100010f0063722d7378322d746573742e706e6703010002bbb42300020100030500496d616765020100040300706e67";
        let bytes: Vec<u8> = raw.as_bytes()
            .chunks(2)
            .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap())
            .collect();
        let entries = shared_browse::parse_shared_files_answer(&bytes).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(hex(&entries[0].hash), "5f09bb40d54a8b211d9787fae4fc0f54");
        assert_eq!(entries[0].file_name(), Some(b"cr-sx2-large.bin".as_slice()));
        assert_eq!(entries[0].file_size(), Some(120_000_000));
        assert_eq!(hex(&entries[1].hash), "91293ba78c8f6479bb1c90b3b57d2ed6");
        assert_eq!(entries[1].file_size(), Some(2_340_027));
    }

    #[test]
    fn udp_server_cli_frames_match_emule_server_list_codec() {
        let challenge = make_udp_challenge(0x2c8c);
        let stat = build_udp_stat_req(challenge).frame();
        assert_eq!(stat, vec![0xe3, 0x96, 0x8c, 0x2c, 0xaa, 0x55]);
        let tree = b"\x01\x03\x00mp4";
        assert_eq!(build_global_search_req_v1(tree).unwrap().frame(),
                   vec![0xe3, 0x98, 0x01, 0x03, 0x00, b'm', b'p', b'4']);
        assert_eq!(build_global_search_req_v2(tree).unwrap().opcode, 0x92);
        let v3 = build_global_search_req_v3(tree).unwrap();
        assert_eq!(v3.opcode, 0x90);
        assert_eq!(&v3.payload[..7], &[1, 0, 0, 0, 0x89, 0x0e, 0x01]);
        assert_eq!(select_global_search_version(0x10473b, false), Some(GlobalSearchVersion::V3));
    }

    #[test]
    fn obfuscation_cli_uses_non_protocol_marker_and_basic_handshake() {
        let peer = unhex16("6fbd361f350e5d431b33fa7b55f46fa3").unwrap();
        let marker = obfu::pick_tcp_marker(|| 0xb5);
        assert!(!obfu::is_protocol_marker(marker));
        let rnd = 0x31a7_b418u32;
        let mut a = obfu::TcpStreamCipher::client_outgoing(peer, rnd, marker, vec![], vec![])
            .unwrap();
        let first = a.first_frame().unwrap();
        assert_eq!(hex(&first[..12]), "b518b4a7317aad199c192070");
        // 对端 RC4 应答头由 B 端状态机生成，A 端必须能完成握手。
        let mut b = obfu::TcpStreamCipher::client_incoming(peer, vec![]);
        let answer = b.push(&first).unwrap().response.unwrap();
        assert!(a.push(&answer).unwrap().is_complete());
        assert_eq!(a.role(), StreamRole::ClientAOutgoing);
    }

    #[test]
    fn offer_files_cli_packet_follows_emule_create_offered_file_layout() {
        use cr_ed2k::shared_publish::{build_offer_files_packet, parse_offer_files_packet,
                                     OfferFileEntry, Tag};
        let hash = [0x11u8; 16];
        let entry = OfferFileEntry::new(hash, 0xFBFB_FBFB, 0xFBFB,
            vec![Tag::filename(b"a.bin"), Tag::filesize_u32(262_144)]);
        let bytes = build_offer_files_packet(&[entry]).unwrap();
        assert_eq!(&bytes[..4], &1u32.to_le_bytes());
        assert_eq!(&bytes[4..20], &hash);
        assert_eq!(&bytes[20..24], &0xFBFB_FBFBu32.to_le_bytes());
        assert_eq!(&bytes[24..26], &0xFBFBu16.to_le_bytes());
        let round = parse_offer_files_packet(&bytes).unwrap();
        assert_eq!(round.len(), 1);
        assert_eq!(round[0].file_name(), Some(b"a.bin".as_slice()));
        assert_eq!(round[0].file_size(), Some(262_144));
        let frame = shared_publish::offer_files_frame(&round).unwrap();
        assert_eq!(frame[0], 0xe3);
        assert_eq!(frame[5], 0x15);
    }

    #[test]
    fn kad_source_frame_uses_kad_header_not_ed2k_tcp_header() {
        use cr_ed2k::codecs::source_exchange as sx;
        let req = sx::PublishSourceRequest {
            file_id: [0x11; 16],
            source_id: [0x22; 16],
            tags: sx::highid_source_tags(4662, 4665, 1024),
        };
        let payload = sx::encode_publish_source(&req);
        let frame = kad_source_frame(sx::PUBLISH_SOURCE_REQ, &payload);
        assert_eq!(frame[0], 0xe4);
        assert_eq!(frame[1], 0x44);
        assert_eq!(&frame[2..18], &[0x11; 16]);
        assert_eq!(&frame[18..34], &[0x22; 16]);
        // eD2k TCP 帧会在 opcode 前插入 4 字节长度；KAD 路径不得出现该头。
        assert_ne!(frame[0], cr_ed2k::wire::PROT_EDONKEY);
    }

    #[test]
    fn udp_search_result_framing_keeps_inter_record_headers() {
        // 2026-12-03 真实 server 0x99 两帧：首帧去头、后续帧保留 <E3 99> 头。
        let rec = |name: &[u8]| {
            let mut v = vec![0u8; 16];
            v.extend_from_slice(&1u32.to_le_bytes());
            v.extend_from_slice(&4662u16.to_le_bytes());
            v.extend_from_slice(&1u32.to_le_bytes());
            v.extend_from_slice(&[0x82, 0x01]);
            v.extend_from_slice(&(name.len() as u16).to_le_bytes());
            v.extend_from_slice(name);
            v
        };
        let mut payload = rec(b"a.mp4");
        payload.extend_from_slice(&[0xe3, 0x99]);
        payload.extend_from_slice(&rec(b"b.mp4"));
        let parsed = parse_global_search_res(&payload).unwrap();
        assert_eq!(parsed.results.len(), 2);
        assert_eq!(parsed.results[0].name(), Some("a.mp4"));
        assert_eq!(parsed.results[1].name(), Some("b.mp4"));
    }

    #[test]
    fn production_hello_req_never_sets_amule_asserting_misc_bit() {
        // aMule 2.3.3 Process2HelloRequest -> AddContact2(..., outRequestsACK=NULL)
        // executes wxFAIL when TAG_KADMISCOPTIONS has bit 0x04. The production
        // CLI must therefore send no misc-options tag in HELLO_REQ.
        let frame = hello_req(&[0x11; 16], 4662, 4672, 0);
        let (opcode, payload) = unpack_frame(&frame).unwrap();
        assert_eq!(opcode, 0x11); // KADEMLIA2_HELLO_REQ
        assert_eq!(payload.len(), 26);
        assert_eq!(payload[19], 1); // only TAG_SOURCEUPORT
        assert!(!payload.windows(5).any(|w| w == [0x09, 0x01, 0x00, 0xf2, 0x04]));
    }
}
