//! P2 网络/限速类源码 pin 模块的 CLI 适配器（throttle / proxy / upnp）。
//!
//! - 默认或 `check` 模式完全离线：调用 `cr-ed2k` 的公开实现做真实计算 /
//!   编解码 / 状态机自检，只输出真实构造字节、解析字段与状态迁移。
//! - `throttle measure` 用真实 `SystemClock` + 内存 sink 做短时本地观测，
//!   记录实际 tick / sleep / credit / bytes；**不与 eMule 稳态速率对拍**。
//! - `proxy connect` / `upnp probe` 才可能发包，且非本地目标必须显式
//!   `--public`，否则在建立 socket 前报错。
//! - 所有输出经 `module_json` 统一带 `evidence_valid_for_pass=false`：
//!   只记录真实观测与本地诊断，不判 pass、不报成功率/可达率、不外推公网普遍可用。
//! - 模块边界见 `docs/06-plan/ED2K-EMULE-GAP-CHECKLIST-2026-12-03.md` §P2。

use crate::compat::{has, module_json, opt};
use cr_core::Json;
use cr_ed2k::throttle::TimeSource;
use cr_ed2k::{proxy as pm, throttle as th, upnp as um};
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

const DEFAULT_TIMEOUT_MS: u64 = 3000;
const MAX_TIMEOUT_MS: u64 = 10_000;
const MAX_MEASURE_MS: u64 = 5_000;
const MAX_PROBE_BYTES: usize = 4096;

// ---------------------------------------------------------------- helpers --

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 只保留可打印字符的应答预览，避免控制字符污染 JSON。
fn preview(bytes: &[u8]) -> String {
    let tail = bytes.len().min(512);
    String::from_utf8_lossy(&bytes[..tail])
        .chars()
        .map(|c| if c.is_ascii_graphic() || c == '\r' || c == '\n' { c } else { '.' })
        .collect()
}

fn parse_u64(raw: &str) -> Result<u64, String> {
    let text = raw.trim();
    let value = if let Some(hex_part) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u64::from_str_radix(hex_part, 16)
    } else {
        text.parse::<u64>()
    };
    value.map_err(|e| format!("非法整数 {raw}: {e}"))
}

fn parse_u32(raw: &str, flag: &str) -> Result<u32, String> {
    let value = parse_u64(raw)?;
    u32::try_from(value).map_err(|_| format!("{flag} 超出 u32: {raw}"))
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

/// 本地 = 回环或 RFC1918；其余（含链路本地、多播）都算非本地目标。
/// `--gateway` 接受 `ip`（默认 80 端口）或 `ip:port`。
fn parse_gateway(raw: &str) -> Result<SocketAddrV4, String> {
    if let Ok(ip) = raw.parse::<Ipv4Addr>() {
        return Ok(SocketAddrV4::new(ip, 80));
    }
    parse_endpoint(raw, "--gateway")
}

fn is_local(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_private()
}

/// 所有发包入口统一闸门：非本地目标没有 `--public` 时，在建立 socket 前报错。
fn gate_public(addr: SocketAddrV4, args: &[String]) -> Result<(), String> {
    if !is_local(*addr.ip()) && !has(args, "--public") {
        return Err(format!(
            "{addr} 是非本地目标；联系时必须显式加 --public（本次未发包）"
        ));
    }
    Ok(())
}

fn probe_timeout(args: &[String]) -> Result<Duration, String> {
    let ms = match opt(args, "--timeout-ms") {
        Some(raw) => parse_u64(raw)?,
        None => DEFAULT_TIMEOUT_MS,
    };
    if ms == 0 || ms > MAX_TIMEOUT_MS {
        return Err(format!("--timeout-ms 必须在 1..={MAX_TIMEOUT_MS} 之间"));
    }
    Ok(Duration::from_millis(ms))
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

// ============================================================ throttle =====

/// 虚拟时钟：`sleep_ms` 推进虚拟时间，便于 check 模式确定性复现 RunInternal。
#[derive(Default)]
struct VirtualClock {
    now: u64,
}

impl th::TimeSource for VirtualClock {
    fn now_ms(&self) -> u64 {
        self.now
    }
    fn sleep_ms(&mut self, ms: u64) {
        self.now = self.now.wrapping_add(ms);
    }
}

/// 纯内存 socket sink：记录真实发送字节，不做任何 I/O。
#[derive(Default)]
struct MemorySink {
    bytes: u64,
    control_bytes: u64,
    file_bytes: u64,
    calls: usize,
    last_send_ms: u64,
    needed_bytes: u32,
    enough_queued: bool,
}

impl MemorySink {
    fn new(needed_bytes: u32) -> Self {
        Self {
            needed_bytes,
            enough_queued: true,
            ..Default::default()
        }
    }

    /// 主机侧在每次发送后刷新 `last_called_send`，避免 trickle 分支反复触发。
    fn sync_now(&mut self, now: u64) {
        self.last_send_ms = now;
    }
}

impl th::SocketSink for MemorySink {
    fn has_queues(&self, _handle: u64, _only_standard_packets: bool) -> bool {
        true
    }
    fn is_busy_extensive_check(&self, _handle: u64) -> bool {
        false
    }
    fn is_busy_quick_check(&self, _handle: u64) -> bool {
        false
    }
    fn get_needed_bytes(&self, _handle: u64) -> u32 {
        self.needed_bytes
    }
    fn last_called_send(&self, _handle: u64) -> u64 {
        self.last_send_ms
    }
    fn is_enough_file_data_queued(&self, _handle: u64, _min_payload: u32) -> bool {
        self.enough_queued
    }
    fn send_control_data(
        &mut self,
        _handle: u64,
        max_bytes: u32,
        min_frag_size: u32,
    ) -> th::Result<th::SocketSentBytes> {
        let sent = max_bytes.min(min_frag_size);
        self.bytes += sent as u64;
        self.control_bytes += sent as u64;
        self.calls += 1;
        Ok(th::SocketSentBytes {
            sent_bytes_standard_packets: 0,
            sent_bytes_control_packets: sent,
            success: true,
        })
    }
    fn send_file_and_control_data(
        &mut self,
        _handle: u64,
        max_bytes: u32,
        min_frag_size: u32,
    ) -> th::Result<th::SocketSentBytes> {
        let sent = max_bytes.min(min_frag_size);
        self.bytes += sent as u64;
        self.file_bytes += sent as u64;
        self.calls += 1;
        Ok(th::SocketSentBytes {
            sent_bytes_standard_packets: sent,
            sent_bytes_control_packets: 0,
            success: true,
        })
    }
}

fn tick_json(out: &th::TickOutcome) -> Json {
    Json::obj(vec![
        ("sleep_time_ms", Json::n(out.sleep_time_ms as f64)),
        ("slept_ms", Json::n(out.slept_ms as f64)),
        ("time_since_last_loop_ms", Json::n(out.time_since_last_loop_ms as f64)),
        ("bytes_to_spend", Json::n(out.bytes_to_spend as f64)),
        ("spent_bytes", Json::n(out.spent_bytes as f64)),
        ("spent_overhead_bytes", Json::n(out.spent_overhead_bytes as f64)),
        ("priority_control_packets_sent", Json::n(out.priority_control_packets_sent as f64)),
        ("control_packets_sent", Json::n(out.control_packets_sent as f64)),
        ("file_sends", Json::n(out.file_sends as f64)),
        ("trickled_sends", Json::n(out.trickled_sends as f64)),
        ("slots_can_send", Json::n(out.slots_can_send as f64)),
        ("slots_busy", Json::n(out.slots_busy as f64)),
        ("needs_more_file_data", Json::b(out.needs_more_file_data)),
        ("download_downspeed_percent", Json::n(out.download.downspeed_percent as f64)),
        ("download_per_source_limit", Json::n(out.download.per_source_limit as f64)),
        ("download_budget_remaining", Json::n(out.download.budget_remaining as f64)),
    ])
}

fn throttle_check() -> Result<Json, String> {
    // 1) 分片尺寸：低速率 536/536，高速率 1300/2600（双包共享一个 ACK）。
    let (low_min, low_double) = th::fragment_sizes(0);
    let (high_min, high_double) = th::fragment_sizes(6 * 1024);
    if low_min != th::MIN_FRAG_LOW
        || low_double != th::MIN_FRAG_LOW
        || high_min != th::MIN_FRAG_HIGH
        || high_double != th::MIN_FRAG_HIGH * 2
    {
        return Err("fragment_sizes 与源码常量不符".into());
    }
    let fragments = Json::obj(vec![
        (
            "below_6kib",
            Json::obj(vec![
                ("allowed_data_rate", Json::n(0.0)),
                ("min_frag_size", Json::n(low_min as f64)),
                ("double_send_size", Json::n(low_double as f64)),
            ]),
        ),
        (
            "at_or_above_6kib",
            Json::obj(vec![
                ("allowed_data_rate", Json::n((6 * 1024) as f64)),
                ("min_frag_size", Json::n(high_min as f64)),
                ("double_send_size", Json::n(high_double as f64)),
            ]),
        ),
        (
            "multipacket_note",
            Json::s("doubleSendSize 是共享一个 ACK 的两个发送片段；仅本地计算，未发包"),
        ),
    ]);

    // 2) sleep 决策：unlimited / credit 足够 / 限速 / rate=0 两分支 / 时间折扣。
    let cases = [
        ("unlimited", th::UNLIMITED, 0u32, 0i64, 0u64),
        ("credit_ready", 1024, 0, 1_000, 0),
        ("rate_limited", 1024, 0, 0, 0),
        ("zero_rate_no_estimate", 0, 0, 0, 0),
        ("zero_rate_with_estimate", 0, 10 * 1024, 0, 0),
        ("elapsed_discount", 1024, 0, 0, 5),
    ];
    let mut sleeps = Vec::new();
    for (name, rate, estimate, credit, elapsed) in cases {
        let d = th::decide_sleep(rate, estimate, credit, elapsed);
        if d.sleep_time_ms < th::TIME_BETWEEN_UPLOAD_LOOPS
            || d.sleep_for_ms != d.sleep_time_ms.saturating_sub(elapsed)
        {
            return Err(format!("decide_sleep 分支 {name} 结果不符"));
        }
        sleeps.push(Json::obj(vec![
            ("case", Json::s(name)),
            ("allowed_data_rate", Json::n(rate as f64)),
            ("estimated_limit", Json::n(estimate as f64)),
            ("real_bytes_to_spend", Json::n(credit as f64)),
            ("time_since_last_loop_ms", Json::n(elapsed as f64)),
            ("sleep_time_ms", Json::n(d.sleep_time_ms as f64)),
            ("sleep_for_ms", Json::n(d.sleep_for_ms as f64)),
        ]));
    }
    if th::decide_sleep(0, 10 * 1024, 0, 0).sleep_time_ms <= th::TIME_BETWEEN_UPLOAD_LOOPS {
        return Err("rate=0 + estimated_limit 分支未走 ceil(doubleSendSize*1000/limit)".into());
    }

    // 3) slot limit 分档与零目标拒绝。
    let slot_cases = [
        (0u32, 10 * 1024u32),
        (10 * 1024 + 1, 10 * 1024),
        (17 * 1024, 10 * 1024),
        (26 * 1024, 10 * 1024),
    ];
    let mut slots = Vec::new();
    for (speed, target) in slot_cases {
        let n = checked("slot_limit", th::slot_limit(speed, target))?;
        slots.push(Json::obj(vec![
            ("current_up_speed", Json::n(speed as f64)),
            ("target_client_data_rate", Json::n(target as f64)),
            ("slots", Json::n(n as f64)),
        ]));
    }
    expect_rejected("slot_limit 零目标速率", th::slot_limit(1000, 0))?;

    // 4) credit 累加：delta 上限 sleepTime+2000，unlimited 分支清零。
    let mut credit_a = 0i64;
    let cu = th::accumulate_credit(1024, &mut credit_a, 500, 1);
    if cu.bytes_to_spend != 512 || cu.effective_delta_ms != 500 || credit_a != 512_000 {
        return Err("accumulate_credit 的 delta 上限/毫字节换算不符".into());
    }
    let mut credit_b = 0i64;
    let cu_zero = th::accumulate_credit(1024, &mut credit_b, 0, 1);
    let mut credit_c = 5i64;
    let cu_unlimited = th::accumulate_credit(th::UNLIMITED, &mut credit_c, 100, 1);
    if cu_zero.bytes_to_spend != 0 || credit_c != 0 || cu_unlimited.bytes_to_spend != i32::MAX as i64 {
        return Err("accumulate_credit 的零时间/unlimited 分支不符".into());
    }
    let credits = Json::obj(vec![
        (
            "bounded",
            Json::obj(vec![
                ("allowed_data_rate", Json::n(1024.0)),
                ("delta_ms", Json::n(500.0)),
                ("sleep_time_ms", Json::n(1.0)),
                ("effective_delta_ms", Json::n(cu.effective_delta_ms as f64)),
                ("credit_milli_bytes", Json::n(credit_a as f64)),
                ("bytes_to_spend", Json::n(cu.bytes_to_spend as f64)),
            ]),
        ),
        (
            "unlimited",
            Json::obj(vec![
                ("credit_after", Json::n(credit_c as f64)),
                ("bytes_to_spend", Json::n(cu_unlimited.bytes_to_spend as f64)),
            ]),
        ),
    ]);

    // 5) 下行统一延迟：downspeed 百分比、per-source limit、100ms 周期预算。
    let max_down = Some(50 * 1024u64);
    let pct_floor = th::download_speed_percent(max_down, 200 * 1024);
    let pct_cap = th::download_speed_percent(max_down, 10 * 1024);
    let pct_none = th::download_speed_percent(None, 10 * 1024);
    if pct_floor != 50 || pct_cap != 200 || pct_none != 0 {
        return Err("download_speed_percent 的 clamp/None 分支不符".into());
    }
    let per_source = th::per_source_download_limit(pct_cap, 10 * 1024);
    let mut dl = th::DownloadLimiter::new(max_down, 0);
    let cycle0 = dl.begin_cycle(0, 10 * 1024);
    let recv0 = dl.on_receive(0, 100);
    let recv1 = dl.on_receive(0, 4_000);
    let cycle_same = dl.begin_cycle(99, 10 * 1024);
    let cycle_next = dl.begin_cycle(100, 10 * 1024);
    if recv0.allowed_bytes != 100 || recv0.delay_receive || !recv1.delay_receive {
        return Err("DownloadLimiter 的预算消费/延迟分支不符".into());
    }
    if cycle_same.budget_remaining != cycle0.budget_remaining.saturating_sub(100 + recv1.allowed_bytes) {
        return Err("DownloadLimiter 同一周期内预算未保持".into());
    }
    if cycle_next.cycle_start_ms != 100 {
        return Err("DownloadLimiter 未在 100ms 后开启新周期".into());
    }
    let download = Json::obj(vec![
        ("downspeed_percent_floor", Json::n(pct_floor as f64)),
        ("downspeed_percent_cap", Json::n(pct_cap as f64)),
        ("downspeed_percent_unlimited", Json::n(pct_none as f64)),
        ("per_source_limit", Json::n(per_source as f64)),
        ("cycle_initial", Json::obj(vec![
            ("downspeed_percent", Json::n(cycle0.downspeed_percent as f64)),
            ("per_source_limit", Json::n(cycle0.per_source_limit as f64)),
            ("budget_remaining", Json::n(cycle0.budget_remaining as f64)),
        ])),
        ("receive_first", Json::obj(vec![
            ("allowed_bytes", Json::n(recv0.allowed_bytes as f64)),
            ("delay_receive", Json::b(recv0.delay_receive)),
            ("delay_ms", Json::n(recv0.delay_ms as f64)),
        ])),
        ("receive_budget_exhausted", Json::obj(vec![
            ("allowed_bytes", Json::n(recv1.allowed_bytes as f64)),
            ("delay_receive", Json::b(recv1.delay_receive)),
            ("delay_ms", Json::n(recv1.delay_ms as f64)),
        ])),
        ("cycle_next_start_ms", Json::n(cycle_next.cycle_start_ms as f64)),
    ]);

    // 6) BandwidthThrottler：虚拟时钟 + 内存 sink，真实跑 4 轮 RunInternal。
    let cfg = checked(
        "ThrottleConfig::new",
        th::ThrottleConfig::new(10, 50, 10 * 1024),
    )?;
    let mut clock = VirtualClock::default();
    let mut throttler = checked("BandwidthThrottler::new", th::BandwidthThrottler::new(cfg, 0))?;
    checked(
        "add_to_standard_list",
        throttler.add_to_standard_list(0, 1),
    )?;
    checked(
        "queue_for_sending_control_packet(priority)",
        throttler.queue_for_sending_control_packet(20, true),
    )?;
    checked(
        "queue_for_sending_control_packet(normal)",
        throttler.queue_for_sending_control_packet(30, false),
    )?;
    let mut sink = MemorySink::new(536);
    // 模拟首轮循环前已过去 1 秒，使 credit 足够同时观察控制包优先与文件发送。
    clock.now = 1000;
    let mut outcomes = Vec::new();
    for index in 0..4 {
        if index > 0 {
            sink.sync_now(clock.now_ms());
        }
        let out = checked(
            "BandwidthThrottler::tick",
            throttler.tick(
                &mut clock,
                th::TickInput {
                    allowed_upload_rate: 10 * 1024,
                    upload_queue_datarate: 0,
                    download_datarate: 10 * 1024,
                },
                &mut sink,
            ),
        )?;
        outcomes.push(out);
    }
    let first = &outcomes[0];
    if first.priority_control_packets_sent != 1
        || first.control_packets_sent != 1
        || first.file_sends == 0
        || first.spent_bytes == 0
    {
        return Err("首轮控制包优先 / 文件发送观测不符".into());
    }
    let sent = throttler.take_sent_bytes();
    let overhead = throttler.take_sent_overhead();
    let credit_final = throttler.real_bytes_to_spend();
    let highest = throttler.highest_fully_activated_slots();
    if sent == 0 || sink.bytes != sent || sink.calls == 0 {
        return Err("throttler 与 sink 的发送字节统计不一致".into());
    }
    let runloop = Json::obj(vec![
        ("clock_type", Json::s("虚拟时钟（首轮前推进 1000ms）")),
        ("ticks", Json::n(outcomes.len() as f64)),
        ("first_tick", tick_json(first)),
        ("last_tick", tick_json(outcomes.last().expect("4 ticks"))),
        ("sent_bytes_reported", Json::n(sent as f64)),
        ("sent_overhead_bytes", Json::n(overhead as f64)),
        ("sink_bytes", Json::n(sink.bytes as f64)),
        ("sink_control_bytes", Json::n(sink.control_bytes as f64)),
        ("sink_file_bytes", Json::n(sink.file_bytes as f64)),
        ("sink_calls", Json::n(sink.calls as f64)),
        ("final_credit_milli_bytes", Json::n(credit_final as f64)),
        ("highest_fully_activated_slots", Json::n(highest as f64)),
    ]);

    Ok(module_json(
        "throttle",
        "P2-02",
        "check",
        vec![
            ("source", Json::s("cr_ed2k::throttle 公开纯函数 + BandwidthThrottler 虚拟时钟自检；未开 socket、未发包")),
            ("fragment_sizes", fragments),
            ("sleep_decisions", Json::arr(sleeps)),
            ("slot_limits", Json::arr(slots)),
            ("credit_updates", credits),
            ("download_limiter", download),
            ("runloop", runloop),
            ("rate_comparison", Json::s("未与 eMule 稳态速率对拍；不做速率达标判定")),
        ],
    ))
}

fn throttle_measure(args: &[String]) -> Result<Json, String> {
    let rate_kib = match opt(args, "--rate-kib") {
        Some(raw) => parse_u32(raw, "--rate-kib")?,
        None => 10,
    };
    if rate_kib == 0 || rate_kib > u32::MAX / 1024 {
        return Err("--rate-kib 必须在 1..=4194303 之间".into());
    }
    let duration_ms = match opt(args, "--duration-ms") {
        Some(raw) => parse_u64(raw)?,
        None => 200,
    };
    if duration_ms == 0 || duration_ms > MAX_MEASURE_MS {
        return Err(format!("--duration-ms 必须在 1..={MAX_MEASURE_MS} 之间"));
    }

    let cfg = checked(
        "ThrottleConfig::new",
        th::ThrottleConfig::new(rate_kib, rate_kib, rate_kib * 1024),
    )?;
    let mut clock = th::SystemClock;
    let started = Instant::now();
    let mut throttler = checked(
        "BandwidthThrottler::new",
        th::BandwidthThrottler::new(cfg, clock.now_ms()),
    )?;
    checked(
        "add_to_standard_list",
        throttler.add_to_standard_list(0, 1),
    )?;
    let mut sink = MemorySink::new(536);
    let deadline = started + Duration::from_millis(duration_ms);
    let mut ticks = 0usize;
    let mut sleep_calls = 0usize;
    let mut slept_ms = 0u64;
    let mut file_sends = 0usize;
    let mut control_sends = 0usize;
    let mut credit_samples = Vec::new();
    let mut last_tick: Option<th::TickOutcome> = None;
    while Instant::now() < deadline && ticks < 20_000 {
        sink.sync_now(clock.now_ms());
        let out = checked(
            "BandwidthThrottler::tick",
            throttler.tick(
                &mut clock,
                th::TickInput {
                    allowed_upload_rate: cfg.max_upload_bytes_per_sec,
                    upload_queue_datarate: 0,
                    download_datarate: 0,
                },
                &mut sink,
            ),
        )?;
        ticks += 1;
        if out.slept_ms > 0 {
            sleep_calls += 1;
            slept_ms += out.slept_ms;
        }
        file_sends += out.file_sends;
        control_sends += out.priority_control_packets_sent + out.control_packets_sent;
        if ticks <= 8 {
            credit_samples.push(Json::n(out.bytes_to_spend as f64));
        }
        last_tick = Some(out);
    }
    let elapsed_ms = started.elapsed().as_millis();
    let sent = throttler.take_sent_bytes();
    let overhead = throttler.take_sent_overhead();
    let credit_final = throttler.real_bytes_to_spend();
    let highest = throttler.highest_fully_activated_slots();

    let json = module_json(
        "throttle",
        "P2-02",
        "measure",
        vec![
            ("source", Json::s("真实 SystemClock + 内存 sink 的短时本地观测；未开 socket、未发包、未与 eMule 稳态速率对拍")),
            ("rate_kib_requested", Json::n(rate_kib as f64)),
            ("duration_ms_requested", Json::n(duration_ms as f64)),
            ("elapsed_ms_actual", Json::n(elapsed_ms as f64)),
            ("ticks", Json::n(ticks as f64)),
            ("sleep_calls", Json::n(sleep_calls as f64)),
            ("slept_ms_total", Json::n(slept_ms as f64)),
            ("file_sends", Json::n(file_sends as f64)),
            ("control_sends", Json::n(control_sends as f64)),
            ("bytes_to_spend_samples", Json::arr(credit_samples)),
            ("credit_milli_bytes_final", Json::n(credit_final as f64)),
            ("sent_bytes", Json::n(sent as f64)),
            ("sent_overhead_bytes", Json::n(overhead as f64)),
            ("sink_bytes", Json::n(sink.bytes as f64)),
            ("sink_calls", Json::n(sink.calls as f64)),
            ("highest_fully_activated_slots", Json::n(highest as f64)),
            ("last_tick", last_tick.as_ref().map(tick_json).unwrap_or(Json::Null)),
            ("rate_comparison", Json::s("不比较 eMule 稳态速率；不外推公网普遍可用")),
        ],
    );
    if let Some(path) = opt(args, "--out") {
        fs::write(path, json.dump()).map_err(|e| format!("写入 {path} 失败: {e}"))?;
    }
    Ok(json)
}

pub fn run_throttle(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => throttle_check(),
        Some("measure") => throttle_measure(args),
        Some(other) => Err(format!(
            "未知 throttle 子命令 {other}；可用: check | measure --rate-kib N --duration-ms N [--out <path>]"
        )),
    }
}

// =============================================================== proxy =====

fn proxy_error_json(err: &pm::ProxyError) -> Json {
    Json::obj(vec![
        ("code", Json::n(err.code() as f64)),
        ("message", Json::s(err.message())),
    ])
}

fn action_json(action: &pm::HandshakeAction) -> Json {
    match action {
        pm::HandshakeAction::Send(bytes) => Json::obj(vec![
            ("action", Json::s("Send")),
            ("len", Json::n(bytes.len() as f64)),
            ("bytes_hex", Json::s(hex(bytes))),
        ]),
        pm::HandshakeAction::NeedMore { have, need } => Json::obj(vec![
            ("action", Json::s("NeedMore")),
            ("have", Json::n(*have as f64)),
            ("need", Json::n(*need as f64)),
        ]),
        pm::HandshakeAction::Connected => Json::obj(vec![("action", Json::s("Connected"))]),
    }
}

fn state_json(state: pm::ProxyState) -> Json {
    Json::obj(vec![
        ("state", Json::s(format!("{state:?}"))),
        ("state_code", Json::n(state.code() as f64)),
    ])
}

fn proxy_check() -> Result<Json, String> {
    let ip = Ipv4Addr::new(198, 51, 100, 7);
    let port = 4662u16;
    let target = pm::TargetAddress::Ip(ip);
    let domain = pm::TargetAddress::Domain("example.invalid".to_owned());

    // 1) ProxyConfig / SetProxy 重载的约束（源码里是 debug ASSERT）。
    let s4 = pm::ProxyConfig::new(pm::ProxyType::Socks4, "127.0.0.1", 1080);
    checked("SOCKS4 ProxyConfig::validate", s4.validate())?;
    let s4_bad = pm::ProxyConfig::with_credentials(
        pm::ProxyType::Socks4,
        "127.0.0.1",
        1080,
        "u",
        "p",
    );
    expect_rejected("SOCKS4 带凭据应被拒绝", s4_bad.validate())?;
    let s5 = pm::ProxyConfig::with_credentials(
        pm::ProxyType::Socks5,
        "127.0.0.1",
        1080,
        "u",
        "p",
    );
    checked("SOCKS5 带凭据配置", s5.validate())?;
    let configs = Json::obj(vec![
        (
            "proxy_type_codes",
            Json::arr(
                [
                    pm::ProxyType::NoProxy,
                    pm::ProxyType::Socks4,
                    pm::ProxyType::Socks4a,
                    pm::ProxyType::Socks5,
                    pm::ProxyType::Http10,
                    pm::ProxyType::Http11,
                ]
                .into_iter()
                .map(|t| Json::obj(vec![
                    ("type", Json::s(format!("{t:?}"))),
                    ("code", Json::n(t.code() as f64)),
                ]))
                .collect(),
            ),
        ),
        ("socks4_credentials_rejected", Json::b(true)),
        ("socks5_credentials_accepted", Json::b(true)),
    ]);

    // 2) 四种请求字节：SOCKS4 / 4a / 5 greeting+auth+CONNECT / HTTP CONNECT。
    let req4 = checked("socks4_request", pm::socks4_request(&target, port, false))?;
    if req4.len() != 9 || req4[0] != 4 || req4[1] != pm::PROXYOP_CONNECT {
        return Err("SOCKS4 请求字节不符".into());
    }
    let req4a = checked("socks4a_request", pm::socks4_request(&domain, port, true))?;
    if req4a.len() != 9 + 15 + 1 || req4a[4..8] != [0, 0, 0, 1] || *req4a.last().unwrap() != 0 {
        return Err("SOCKS4a DSTIP/hostname 请求字节不符".into());
    }
    expect_rejected(
        "SOCKS4 域名未本地解析",
        pm::socks4_request(&domain, port, false),
    )?;

    let greeting_plain = pm::socks5_greeting(false);
    let greeting_auth = pm::socks5_greeting(true);
    let auth_req = checked("socks5_auth_request", pm::socks5_auth_request("u", "p"))?;
    let connect5 = pm::socks5_connect_request(&target, port);
    if greeting_plain != vec![5, 1, 0]
        || greeting_auth != vec![5, 2, 2, 0]
        || auth_req != vec![1, 1, b'u', 1, b'p']
        || connect5.len() != 10
        || connect5[3] != 1
    {
        return Err("SOCKS5 greeting/auth/CONNECT 请求字节不符".into());
    }
    let basic = pm::basic_auth_credentials("u", "p");
    let http10_cfg = pm::ProxyConfig::new(pm::ProxyType::Http10, "127.0.0.1", 8080);
    let http10 = pm::http_connect_request(&http10_cfg, &target, port);
    let http10_text = String::from_utf8_lossy(&http10).into_owned();
    if !http10_text.contains(&format!("CONNECT {ip}:{port} HTTP/1.0\r\n"))
        || http10_text.contains("Host:")
    {
        return Err("HTTP/1.0 CONNECT 请求不符".into());
    }
    let http11 = pm::http_connect_request(&s5_with_http11(), &target, port);
    let http11_text = String::from_utf8_lossy(&http11).into_owned();
    if !http11_text.contains(&format!("CONNECT {ip}:{port} HTTP/1.1\r\n"))
        || !http11_text.contains(&format!("Host: {ip}:{port}\r\n"))
        || !http11_text.contains(&format!("Authorization: Basic {basic}\r\n"))
        || !http11_text.contains(&format!("Proxy-Authorization: Basic {basic}\r\n"))
    {
        return Err("HTTP/1.1 CONNECT + basic auth 请求不符".into());
    }
    let requests = Json::obj(vec![
        ("socks4", Json::obj(vec![
            ("len", Json::n(req4.len() as f64)),
            ("bytes_hex", Json::s(hex(&req4))),
            ("domain_rejected_without_4a", Json::b(true)),
        ])),
        ("socks4a", Json::obj(vec![
            ("len", Json::n(req4a.len() as f64)),
            ("bytes_hex", Json::s(hex(&req4a))),
        ])),
        ("socks5", Json::obj(vec![
            ("greeting_no_logon_hex", Json::s(hex(&greeting_plain))),
            ("greeting_with_logon_hex", Json::s(hex(&greeting_auth))),
            ("auth_request_hex", Json::s(hex(&auth_req))),
            ("connect_request_hex", Json::s(hex(&connect5))),
        ])),
        ("http", Json::obj(vec![
            ("basic_credentials", Json::s(basic)),
            ("http10_request", Json::s(http10_text.replace("\r\n", "\\r\\n"))),
            ("http11_request", Json::s(http11_text.replace("\r\n", "\\r\\n"))),
        ])),
    ]);

    // 3) 应答解析：成功与失败分支都用真实字节。
    let s4_ok = checked(
        "parse_socks4_response(ok)",
        pm::parse_socks4_response(&[0, 90, 0x12, 0x36, 198, 51, 100, 7]),
    )?;
    let s4_fail = pm::parse_socks4_response(&[0, 91, 0, 0, 0, 0, 0, 0]);
    let s4_trunc = pm::parse_socks4_response(&[0, 90]);
    expect_rejected("SOCKS4 应答截断", s4_trunc)?;
    let parse4 = Json::obj(vec![
        ("ok", Json::obj(vec![
            ("version", Json::n(s4_ok.version as f64)),
            ("code", Json::n(s4_ok.code as f64)),
            ("port", Json::n(s4_ok.port as f64)),
            ("ip", Json::s(s4_ok.ip.to_string())),
        ])),
        ("rejected", parse_err_json(s4_fail.as_ref().err())),
        ("socks4_error_text", Json::s(pm::socks4_error(0, 91))),
    ]);

    let m0 = checked("parse_socks5_method_response(0)", pm::parse_socks5_method_response(&[5, 0]))?;
    let m2 = checked("parse_socks5_method_response(2)", pm::parse_socks5_method_response(&[5, 2]))?;
    let m_bad = pm::parse_socks5_method_response(&[5, 1]);
    let m_ver = pm::parse_socks5_method_response(&[4, 0]);
    if m0.is_some() || !matches!(m2, Some(pm::Socks5Method::UserPass)) {
        return Err("SOCKS5 method 解析不符".into());
    }
    expect_rejected("SOCKS5 method 未知", m_bad.clone())?;
    expect_rejected("SOCKS5 method 版本错误", m_ver.clone())?;
    checked("parse_socks5_auth_response(ok)", pm::parse_socks5_auth_response(&[1, 0]))?;
    let auth_fail = pm::parse_socks5_auth_response(&[1, 1]);
    let reply5 = [5, 0, 0, 1, 198, 51, 100, 7, 0x12, 0x36];
    let len5 = checked("socks5_connect_response_len", pm::socks5_connect_response_len(&reply5))?;
    let c5 = checked(
        "parse_socks5_connect_response",
        pm::parse_socks5_connect_response(&reply5),
    )?;
    if len5 != 10 || c5.port != port {
        return Err("SOCKS5 CONNECT 应答长度/端口不符".into());
    }
    let parse5 = Json::obj(vec![
        ("method_none", Json::b(m0.is_none())),
        ("method_userpass", Json::b(matches!(m2, Some(pm::Socks5Method::UserPass)))),
        ("method_unknown_rejected", parse_err_json(m_bad.as_ref().err())),
        ("method_wrong_version_rejected", parse_err_json(m_ver.as_ref().err())),
        ("auth_status_failed", parse_err_json(auth_fail.as_ref().err())),
        ("connect_reply_len", Json::n(len5 as f64)),
        ("connect_reply_bound", Json::s(format!("{:?}", c5.bound))),
        ("connect_reply_port", Json::n(c5.port as f64)),
        ("socks5_error_text", Json::s(pm::socks5_error(5))),
    ]);

    let http_reply = b"HTTP/1.1 200 Connection established\r\nServer: probe\r\n\r\n";
    let http_parsed = checked("parse_http_connect_response", pm::parse_http_connect_response(http_reply))?;
    let http_status = match http_parsed {
        pm::HttpParseResult::Complete(r) => r.status,
        pm::HttpParseResult::NeedMore => return Err("HTTP CONNECT 完整应答被判为 NeedMore".into()),
    };
    let http_need_more = checked(
        "parse_http_connect_response(partial)",
        pm::parse_http_connect_response(b"HTTP/1.1 200 OK\r\n"),
    )?;
    let http_bad = pm::parse_http_connect_response(b"HTTP/1.1 407 Proxy Auth\r\n\r\n");
    let parse_http = Json::obj(vec![
        ("status", Json::n(http_status as f64)),
        ("partial_is_need_more", Json::b(matches!(http_need_more, pm::HttpParseResult::NeedMore))),
        ("non_2xx_rejected", parse_err_json(http_bad.as_ref().err())),
    ]);

    // 4) 状态机：SOCKS5 带凭据完整四阶段；SOCKS4 / HTTP 各一次成功迁移。
    let mut hs5 = checked(
        "ProxyHandshake::new(socks5)",
        pm::ProxyHandshake::new(s5.clone(), target.clone(), port),
    )?;
    let a0 = checked("socks5 on_connect", hs5.on_connect())?;
    let s0 = hs5.state();
    let a1 = checked("socks5 on_receive(method=2)", hs5.on_receive(&[5, 2]))?;
    let s1 = hs5.state();
    let a2 = checked("socks5 on_receive(auth ok)", hs5.on_receive(&[1, 0]))?;
    let s2 = hs5.state();
    let a3 = checked("socks5 on_receive(connect ok)", hs5.on_receive(&reply5))?;
    let s3 = hs5.state();
    if !matches!(&a0, pm::HandshakeAction::Send(_))
        || !matches!(&a1, pm::HandshakeAction::Send(_))
        || !matches!(&a2, pm::HandshakeAction::Send(_))
        || !matches!(&a3, pm::HandshakeAction::Connected)
        || s3 != pm::ProxyState::Established
    {
        return Err("SOCKS5 状态机阶段迁移不符".into());
    }
    let stages5 = vec![
        handshake_stage_json("connect", &a0, s0),
        handshake_stage_json("method_reply", &a1, s1),
        handshake_stage_json("auth_reply", &a2, s2),
        handshake_stage_json("connect_reply", &a3, s3),
    ];

    let mut hs4 = checked(
        "ProxyHandshake::new(socks4)",
        pm::ProxyHandshake::new(s4.clone(), target.clone(), port),
    )?;
    let a4 = checked("socks4 on_connect", hs4.on_connect())?;
    let s4_state = hs4.state();
    let a4r = checked("socks4 on_receive", hs4.on_receive(&[0, 90, 0x12, 0x36, 198, 51, 100, 7]))?;
    let s4_end = hs4.state();
    let mut hsh = checked(
        "ProxyHandshake::new(http11)",
        pm::ProxyHandshake::new(s5_with_http11(), target.clone(), port),
    )?;
    let ah = checked("http on_connect", hsh.on_connect())?;
    let sh = hsh.state();
    let ahr = checked("http on_receive", hsh.on_receive(http_reply))?;
    let sh_end = hsh.state();
    if s4_end != pm::ProxyState::Established || sh_end != pm::ProxyState::Established {
        return Err("SOCKS4 / HTTP 状态机未进入 Established".into());
    }
    let states = Json::obj(vec![
        ("socks5", Json::arr(stages5)),
        ("socks4", Json::arr(vec![
            handshake_stage_json("connect", &a4, s4_state),
            handshake_stage_json("reply", &a4r, s4_end),
        ])),
        ("http11", Json::arr(vec![
            handshake_stage_json("connect", &ah, sh),
            handshake_stage_json("reply", &ahr, sh_end),
        ])),
    ]);

    Ok(module_json(
        "proxy",
        "P2-03",
        "check",
        vec![
            ("source", Json::s("cr_ed2k::proxy 公开请求构造/应答解析/状态机自检；本地构造字节，未连接代理")),
            ("configs", configs),
            ("requests", requests),
            ("response_parsing", Json::obj(vec![
                ("socks4", parse4),
                ("socks5", parse5),
                ("http_connect", parse_http),
            ])),
            ("state_machine", states),
            ("live_proxy", Json::s("未验证任何真实代理；不声称代理普遍可用")),
        ],
    ))
}

fn s5_with_http11() -> pm::ProxyConfig {
    pm::ProxyConfig::with_credentials(
        pm::ProxyType::Http11,
        "127.0.0.1",
        8080,
        "u",
        "p",
    )
}

fn parse_err_json(err: Option<&pm::ProxyError>) -> Json {
    match err {
        Some(e) => proxy_error_json(e),
        None => Json::obj(vec![("code", Json::n(0.0)), ("message", Json::s("accepted"))]),
    }
}

fn handshake_stage_json(name: &str, action: &pm::HandshakeAction, state: pm::ProxyState) -> Json {
    Json::obj(vec![
        ("stage", Json::s(name)),
        ("action", action_json(action)),
        ("state", state_json(state)),
    ])
}

fn proxy_connect(args: &[String]) -> Result<Json, String> {
    let type_raw = opt(args, "--type").ok_or("proxy connect 需要 --type socks5|socks4|socks4a|http")?;
    let proxy_type = match type_raw {
        "socks4" => pm::ProxyType::Socks4,
        "socks4a" => pm::ProxyType::Socks4a,
        "socks5" => pm::ProxyType::Socks5,
        "http" | "http11" => pm::ProxyType::Http11,
        "http10" => pm::ProxyType::Http10,
        other => return Err(format!("未知 --type {other}")),
    };
    let proxy_raw = opt(args, "--proxy").ok_or("proxy connect 需要 --proxy ip:port")?;
    let proxy_addr = parse_endpoint(proxy_raw, "--proxy")?;
    gate_public(proxy_addr, args)?;
    let target_raw = opt(args, "--target").ok_or("proxy connect 需要 --target ip:port")?;
    let target_addr = parse_endpoint(target_raw, "--target")?;
    gate_public(target_addr, args)?;
    let user = opt(args, "--user").unwrap_or("");
    let password = opt(args, "--password").unwrap_or("");
    let target = match opt(args, "--target-host") {
        Some(host) => {
            if !has(args, "--public") {
                return Err("--target-host 无法验证是否本地；需显式加 --public（本次未发包）".into());
            }
            pm::TargetAddress::Domain(host.to_owned())
        }
        None => pm::TargetAddress::Ip(*target_addr.ip()),
    };

    let config = if user.is_empty() && password.is_empty() {
        pm::ProxyConfig::new(proxy_type, proxy_addr.ip().to_string(), proxy_addr.port())
    } else {
        pm::ProxyConfig::with_credentials(
            proxy_type,
            proxy_addr.ip().to_string(),
            proxy_addr.port(),
            user,
            password,
        )
    };
    let mut handshake = checked(
        "ProxyHandshake::new",
        pm::ProxyHandshake::new(config, target.clone(), target_addr.port()),
    )?;
    let timeout = probe_timeout(args)?;
    let addr: SocketAddr = proxy_addr.into();
    let mut stream = checked(
        "连接代理 TCP",
        TcpStream::connect_timeout(&addr, timeout),
    )?;
    checked("设置读超时", stream.set_read_timeout(Some(timeout)))?;
    checked("设置写超时", stream.set_write_timeout(Some(timeout)))?;

    let mut stages = Vec::new();
    let mut read_error: Option<String> = None;
    let mut action = checked("on_connect", handshake.on_connect())?;
    let deadline = Instant::now() + timeout;
    for _ in 0..32 {
        if Instant::now() >= deadline {
            read_error = Some("握手超过 --timeout-ms 时限".into());
            break;
        }
        stages.push(handshake_stage_json("step", &action, handshake.state()));
        match action {
            pm::HandshakeAction::Send(bytes) => {
                checked("写入代理请求", stream.write_all(&bytes))?;
            }
            pm::HandshakeAction::NeedMore { .. } | pm::HandshakeAction::Connected => {}
        }
        if handshake.state() == pm::ProxyState::Established {
            break;
        }
        let mut buf = [0u8; 4096];
        match stream.read(&mut buf) {
            Ok(0) => {
                read_error = Some("代理连接提前关闭".into());
                break;
            }
            Ok(n) => {
                action = match handshake.on_receive(&buf[..n]) {
                    Ok(a) => a,
                    Err(e) => {
                        stages.push(Json::obj(vec![
                            ("stage", Json::s("error")),
                            ("error", proxy_error_json(&e)),
                            ("state", state_json(handshake.state())),
                        ]));
                        break;
                    }
                };
            }
            Err(e) => {
                read_error = Some(format!("读取代理应答失败: {e}"));
                break;
            }
        }
    }
    let connected = handshake.state() == pm::ProxyState::Established;
    let json = module_json(
        "proxy",
        "P2-03",
        "connect",
        vec![
            ("source", Json::s("真实 TcpStream + ProxyHandshake 握手；只记录本次逐阶段观测")),
            ("proxy_type", Json::s(format!("{proxy_type:?}"))),
            ("proxy", Json::s(proxy_addr.to_string())),
            ("target", Json::s(target.to_dotted_decimal())),
            ("target_port", Json::n(target_addr.port() as f64)),
            ("public_flag", Json::b(has(args, "--public"))),
            ("stages", Json::arr(stages)),
            ("final_state", state_json(handshake.state())),
            ("handshake_connected", Json::b(connected)),
            ("read_error", read_error.map(Json::s).unwrap_or(Json::Null)),
            ("note_limit", Json::s("单次代理连接观测；不代表该代理或任何公网代理普遍可用")),
        ],
    );
    Ok(json)
}

pub fn run_proxy(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => proxy_check(),
        Some("connect") => proxy_connect(args),
        Some(other) => Err(format!(
            "未知 proxy 子命令 {other}；可用: check | connect --type socks5|socks4|socks4a|http --proxy ip:port --target ip:port [--user U --password P] [--public]"
        )),
    }
}

// ================================================================= upnp =====

/// check 模式用的本地 IO：只记录调用，不访问网络。
struct LocalIo {
    log: Vec<String>,
    mini_ok: bool,
    winserv_ok: bool,
    ready: bool,
}

impl LocalIo {
    fn new(mini_ok: bool, winserv_ok: bool) -> Self {
        Self {
            log: Vec::new(),
            mini_ok,
            winserv_ok,
            ready: true,
        }
    }
}

impl um::UpnpIo for LocalIo {
    fn is_ready(&self, _implementation: um::Implementation) -> bool {
        self.ready
    }
    fn discover_miniupnp(
        &mut self,
        bind_addr: Option<&str>,
        discover_ms: u64,
    ) -> um::Result<Option<String>> {
        self.log
            .push(format!("discover-mini:{discover_ms}:{:?}", bind_addr));
        if self.mini_ok {
            Ok(Some("192.168.1.100".to_owned()))
        } else {
            Ok(None)
        }
    }
    fn discover_winserv(
        &mut self,
        device_type: um::WinServDeviceType,
        second_try: bool,
    ) -> um::Result<Option<String>> {
        self.log.push(format!(
            "discover-win:{}:{}",
            device_type.as_str(),
            second_try
        ));
        if self.winserv_ok {
            Ok(Some("192.168.1.101".to_owned()))
        } else {
            Ok(None)
        }
    }
    fn mapping_exists(&mut self, port: u16, protocol: um::Protocol) -> um::Result<bool> {
        self.log.push(format!("exists:{}:{port}", protocol.as_str()));
        Ok(true)
    }
    fn add_mapping(&mut self, mapping: &um::PortMapping, lan_ip: &str) -> um::Result<()> {
        self.log.push(format!(
            "add:{}:{}:{lan_ip}",
            mapping.key.protocol.as_str(),
            mapping.key.port
        ));
        Ok(())
    }
    fn delete_mapping(&mut self, port: u16, protocol: um::Protocol) -> um::Result<()> {
        self.log.push(format!("del:{}:{port}", protocol.as_str()));
        Ok(())
    }
    fn open_firewall_rule(
        &mut self,
        port: u16,
        protocol: um::Protocol,
        rule_name: &str,
    ) -> um::Result<bool> {
        self.log.push(format!(
            "ics-add:{rule_name}:{}:{port}",
            protocol.as_str()
        ));
        Ok(true)
    }
    fn firewall_connection_exists(&mut self) -> um::Result<bool> {
        Ok(true)
    }
    fn remove_firewall_rule(&mut self, rule_name: &str) -> um::Result<()> {
        self.log.push(format!("ics-remove:{rule_name}"));
        Ok(())
    }
}

/// probe 模式用的 IO：绝不执行端口映射。
struct ProbeIo;

impl um::UpnpIo for ProbeIo {
    fn is_ready(&self, _implementation: um::Implementation) -> bool {
        true
    }
    fn discover_miniupnp(
        &mut self,
        _bind_addr: Option<&str>,
        _discover_ms: u64,
    ) -> um::Result<Option<String>> {
        Ok(None)
    }
    fn discover_winserv(
        &mut self,
        _device_type: um::WinServDeviceType,
        _second_try: bool,
    ) -> um::Result<Option<String>> {
        Ok(None)
    }
    fn mapping_exists(&mut self, _port: u16, _protocol: um::Protocol) -> um::Result<bool> {
        Ok(false)
    }
    fn add_mapping(&mut self, _mapping: &um::PortMapping, _lan_ip: &str) -> um::Result<()> {
        Ok(())
    }
    fn delete_mapping(&mut self, _port: u16, _protocol: um::Protocol) -> um::Result<()> {
        Ok(())
    }
    fn open_firewall_rule(
        &mut self,
        _port: u16,
        _protocol: um::Protocol,
        _rule_name: &str,
    ) -> um::Result<bool> {
        Ok(false)
    }
    fn firewall_connection_exists(&mut self) -> um::Result<bool> {
        Ok(false)
    }
    fn remove_firewall_rule(&mut self, _rule_name: &str) -> um::Result<()> {
        Ok(())
    }
}

fn impl_json(i: um::Implementation) -> Json {
    Json::obj(vec![
        ("name", Json::s(format!("{i:?}"))),
        ("id", Json::n(i.id() as f64)),
        ("supports_refresh", Json::b(i.supports_refresh())),
    ])
}

fn result_json(r: um::UpnpResult) -> Json {
    Json::obj(vec![
        ("code", Json::n(r.code.code() as f64)),
        ("name", Json::s(format!("{:?}", r.code))),
        ("refresh", Json::b(r.refresh)),
    ])
}

fn timer_json(t: um::UpnpTimer) -> Json {
    Json::obj(vec![
        ("kind", Json::s(format!("{:?}", t.kind))),
        ("started_ms", Json::n(t.started_at.as_millis() as f64)),
        ("deadline_ms", Json::n(t.deadline.as_millis() as f64)),
    ])
}

fn start_plan_json(p: &um::StartPlan) -> Json {
    Json::obj(vec![
        ("implementation", impl_json(p.implementation)),
        ("request", Json::s(format!("{:?}", p.request))),
        ("immediate", p.immediate.map(result_json).unwrap_or(Json::Null)),
        ("timer", p.timer.map(timer_json).unwrap_or(Json::Null)),
    ])
}

fn refresh_plan_json(p: &um::RefreshPlan) -> Json {
    Json::obj(vec![
        ("implementation", impl_json(p.implementation)),
        ("started", Json::b(p.started)),
        ("reason", Json::s(format!("{:?}", p.reason))),
        ("timer", p.timer.map(timer_json).unwrap_or(Json::Null)),
    ])
}

fn report_json(r: &um::UpnpReport) -> Json {
    Json::obj(vec![
        ("result", result_json(r.result)),
        ("implementation", impl_json(r.implementation)),
        ("attempts", Json::arr(
            r.attempts
                .iter()
                .map(|a| Json::obj(vec![
                    ("implementation", impl_json(a.implementation)),
                    ("result", result_json(a.result)),
                ]))
                .collect(),
        )),
        ("timer_cleared", Json::b(r.timer_cleared)),
        ("connect_released", Json::b(r.connect_released)),
        ("remembered", r.remembered.map(impl_json).unwrap_or(Json::Null)),
    ])
}

fn events_json(events: &[um::TimerEvent]) -> Json {
    Json::arr(
        events
            .iter()
            .map(|e| Json::obj(vec![("event", Json::s(format!("{e:?}")))]))
            .collect(),
    )
}

fn upnp_check() -> Result<Json, String> {
    let now = Duration::from_millis(1_000);
    let cfg = um::UpnpConfig::default();

    // 1) ImplWrapper：默认 last-working MiniUPnP 置顶，切换/复位顺序。
    let mut wrapper = um::ImplWrapper::new(&cfg);
    let active0 = wrapper.active();
    let available0: Vec<String> = wrapper.available().iter().map(|i| format!("{i:?}")).collect();
    let switched = wrapper.switch_implementation();
    let active1 = wrapper.active();
    let switched_again = wrapper.switch_implementation();
    wrapper.reset(cfg.last_working_impl);
    let active_reset = wrapper.active();
    if active0 != um::Implementation::MiniUpnp
        || available0 != vec!["WinServ".to_owned()]
        || !switched
        || active1 != um::Implementation::WinServ
        || switched_again
        || active_reset != um::Implementation::MiniUpnp
    {
        return Err("ImplWrapper 的 fallback 顺序不符".into());
    }
    let wrapper_json = Json::obj(vec![
        ("initial_active", impl_json(active0)),
        ("available_after_init", Json::arr(available0.into_iter().map(Json::s).collect())),
        ("after_switch", impl_json(active1)),
        ("switch_exhausted", Json::b(!switched_again)),
        ("after_reset", impl_json(active_reset)),
        ("note", Json::s("MiniUPnP → WinServ → None；仅本地列表迁移")),
    ]);

    // 2) 端口集合与映射状态机（description 与 optional 来自源码）。
    let maps = cfg.mapped_ports(um::Implementation::MiniUpnp);
    if maps.len() != 2
        || maps[0].key.protocol != um::Protocol::Tcp
        || maps[1].key.protocol != um::Protocol::Udp
    {
        return Err("mapped_ports 的默认 TCP/UDP 集合不符".into());
    }
    let maps_json = Json::arr(
        maps.iter()
            .map(|m| Json::obj(vec![
                ("port", Json::n(m.key.port as f64)),
                ("protocol", Json::s(m.key.protocol.as_str())),
                ("description", Json::s(m.description)),
                ("optional", Json::b(m.optional)),
                ("state", Json::s(format!("{:?}", m.state))),
            ]))
            .collect(),
    );

    // 3) fallback：MiniUPnP 失败 → WinServ 成功，报告完整尝试链。
    let cfg_fallback = um::UpnpConfig {
        last_working_impl: Some(um::Implementation::MiniUpnp),
        ..Default::default()
    };
    let io_fallback = LocalIo::new(false, true);
    let mut mgr_fallback = checked("UpnpManager::new", um::UpnpManager::new(cfg_fallback, io_fallback))?;
    let plan_fallback = checked("start", mgr_fallback.start(true, 0, 0, now))?;
    let report = checked(
        "drive",
        mgr_fallback.drive(plan_fallback.clone(), now + Duration::from_millis(1)),
    )?;
    if report.attempts.len() != 2
        || report.attempts[0].implementation != um::Implementation::MiniUpnp
        || report.attempts[1].implementation != um::Implementation::WinServ
        || !report.result.is_success()
        || report.remembered != Some(um::Implementation::WinServ)
    {
        return Err("fallback 尝试链 / remembered 不符".into());
    }
    let refresh_win = checked(
        "refresh(WinServ)",
        mgr_fallback.refresh(true, now + Duration::from_millis(2)),
    )?;
    if refresh_win.started || refresh_win.reason != um::RefreshStartReason::Unsupported {
        return Err("WinServ 不支持 refresh 的分支不符".into());
    }
    let fallback_json = Json::obj(vec![
        ("start_plan", start_plan_json(&plan_fallback)),
        ("report", report_json(&report)),
        ("winserv_refresh", refresh_plan_json(&refresh_win)),
        ("io_calls", Json::arr(mgr_fallback.io().log.iter().cloned().map(Json::s).collect())),
    ]);

    // 4) 40s 超时：定时器到期前无事件，到期后产生 UPNP_TIMEOUT。
    let cfg_timeout = um::UpnpConfig::default();
    let mut mgr_timeout = checked(
        "UpnpManager::new(timeout)",
        um::UpnpManager::new(cfg_timeout, LocalIo::new(true, true)),
    )?;
    let plan_timeout = checked("start(timeout)", mgr_timeout.start(true, 0, 0, now))?;
    let timer = plan_timeout.timer.ok_or("start(reset=true) 未设置 discovery timer")?;
    let before = checked(
        "on_timer_tick(before)",
        mgr_timeout.on_timer_tick(now + um::DISCOVERY_TIMEOUT - Duration::from_millis(1)),
    )?;
    let after = checked(
        "on_timer_tick(at deadline)",
        mgr_timeout.on_timer_tick(now + um::DISCOVERY_TIMEOUT),
    )?;
    if !before.is_empty() || after.len() != 1 {
        return Err("40s 定时器事件不符".into());
    }
    let timeout_json = Json::obj(vec![
        ("timer", timer_json(timer)),
        ("events_before_deadline", events_json(&before)),
        ("events_at_deadline", events_json(&after)),
        ("configured_discovery_timeout_ms", Json::n(um::DISCOVERY_TIMEOUT.as_millis() as f64)),
    ]);

    // 5) MiniUPnP 成功 → refresh → LowID 三次观察只刷新一次。
    let cfg_mini = um::UpnpConfig::default();
    let mut mgr_mini = checked(
        "UpnpManager::new(mini)",
        um::UpnpManager::new(cfg_mini, LocalIo::new(true, true)),
    )?;
    let plan_mini = checked("start(mini)", mgr_mini.start(true, 0, 0, now))?;
    let mini_report = checked(
        "drive(mini)",
        mgr_mini.drive(plan_mini.clone(), now + Duration::from_millis(1)),
    )?;
    if !mini_report.result.is_success()
        || mgr_mini.port_state() != um::TriState::True
        || !mgr_mini.succeeded_once()
    {
        return Err("MiniUPnP 成功路径状态不符".into());
    }
    let refresh_time = now + Duration::from_millis(10);
    let refresh_plan = checked("refresh(true)", mgr_mini.refresh(true, refresh_time))?;
    if !refresh_plan.started
        || refresh_plan.reason != um::RefreshStartReason::Started
        || refresh_plan.timer.is_none()
    {
        return Err("MiniUPnP refresh 未启动或未设 10s timer".into());
    }
    let refresh_result = checked(
        "execute_refresh_mappings",
        mgr_mini.execute_refresh_mappings(refresh_time + Duration::from_millis(1)),
    )?;
    let refresh_outcome = checked(
        "on_result(refresh)",
        mgr_mini.on_result(refresh_result, true, refresh_time + Duration::from_millis(1)),
    )?;
    let high = checked(
        "observe_client_id(high)",
        mgr_mini.observe_client_id(um::LOW_ID_LIMIT, refresh_time + Duration::from_millis(2)),
    )?;
    let low1 = checked(
        "observe_client_id(low#1)",
        mgr_mini.observe_client_id(1, refresh_time + Duration::from_millis(3)),
    )?;
    let low2 = checked(
        "observe_client_id(low#2)",
        mgr_mini.observe_client_id(1, refresh_time + Duration::from_millis(4)),
    )?;
    let low3 = checked(
        "observe_client_id(low#3)",
        mgr_mini.observe_client_id(1, refresh_time + Duration::from_millis(5)),
    )?;
    if high.is_some() || low1.is_none() || low2.is_some() || low3.is_some() || mgr_mini.smart_id_state() != 0 {
        return Err("LowID 三次观察只刷新一次的语义不符".into());
    }
    let renewal_json = Json::obj(vec![
        ("mini_report", report_json(&mini_report)),
        ("mapped_ports_observed", Json::arr(
            mgr_mini.mappings().iter().map(|m| Json::obj(vec![
                ("port", Json::n(m.key.port as f64)),
                ("protocol", Json::s(m.key.protocol.as_str())),
                ("state", Json::s(format!("{:?}", m.state))),
            ])).collect(),
        )),
        ("port_state", Json::n(mgr_mini.port_state().code() as f64)),
        ("refresh_plan", refresh_plan_json(&refresh_plan)),
        ("refresh_result", result_json(refresh_result)),
        ("refresh_outcome", Json::s(format!("{refresh_outcome:?}"))),
        ("refresh_timeout_ms", Json::n(um::REFRESH_TIMEOUT.as_millis() as f64)),
        ("low_id_limit", Json::n(um::LOW_ID_LIMIT as f64)),
        ("low_id_refresh_count", Json::n(1.0)),
        ("low_id_observations", Json::arr(vec![
            Json::b(high.is_some()),
            Json::b(low1.is_some()),
            Json::b(low2.is_some()),
            Json::b(low3.is_some()),
        ])),
        ("smart_id_state_final", Json::n(mgr_mini.smart_id_state() as f64)),
        ("renewal_delay_ms", Json::n(um::RENEWAL_DELAY.as_millis() as f64)),
    ]);

    Ok(module_json(
        "upnp",
        "P2-04",
        "check",
        vec![
            ("source", Json::s("cr_ed2k::upnp 状态机 + 本地假 IO；未发现网关、未做端口映射")),
            ("implementation_wrapper", wrapper_json),
            ("mapped_ports", maps_json),
            ("fallback_chain", fallback_json),
            ("timeout", timeout_json),
            ("refresh_and_renewal", renewal_json),
            ("gateway", Json::s("not_verified：check 模式未联系任何网关")),
        ],
    ))
}

/// 向指定网关发一次真实 HTTP GET，返回原始应答字节。
fn gateway_http_get(gw: SocketAddrV4, path: &str, timeout: Duration) -> Result<Vec<u8>, String> {
    let addr: SocketAddr = gw.into();
    let mut stream = checked("连接网关 TCP", TcpStream::connect_timeout(&addr, timeout))?;
    checked("设置读超时", stream.set_read_timeout(Some(timeout)))?;
    checked("设置写超时", stream.set_write_timeout(Some(timeout)))?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {gw}\r\nUser-Agent: ColdRevive-UPnP-probe/1.0\r\nConnection: close\r\n\r\n"
    );
    checked("写入 HTTP GET", stream.write_all(request.as_bytes()))?;
    let mut out = Vec::new();
    let mut buf = [0u8; 2048];
    let deadline = Instant::now() + timeout;
    while out.len() < MAX_PROBE_BYTES && Instant::now() < deadline {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) => return Err(format!("读取网关应答: {e}")),
        }
    }
    Ok(out)
}

/// 真实 UDP SSDP M-SEARCH；多播目标非本地，调用方必须先过 `--public` 闸门。
fn ssdp_m_search(timeout: Duration, allow_public: bool) -> Result<(Vec<u8>, String), String> {
    let multicast = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
    if !allow_public {
        return Err("239.255.255.250:1900 是非本地多播目标；SSDP 探测必须显式加 --public（本次未发包）".into());
    }
    let socket = checked("绑定 SSDP UDP socket", UdpSocket::bind("0.0.0.0:0"))?;
    checked("设置 SSDP 读超时", socket.set_read_timeout(Some(timeout)))?;
    let request = concat!(
        "M-SEARCH * HTTP/1.1\r\n",
        "HOST: 239.255.255.250:1900\r\n",
        "MAN: \"ssdp:discover\"\r\n",
        "MX: 1\r\n",
        "ST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n",
        "\r\n",
    );
    checked("发送 SSDP M-SEARCH", socket.send_to(request.as_bytes(), multicast))?;
    let mut buf = [0u8; 2048];
    match socket.recv_from(&mut buf) {
        Ok((n, from)) => Ok((buf[..n].to_vec(), from.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => {
            Ok((Vec::new(), String::new()))
        }
        Err(e) => Err(format!("读取 SSDP 应答: {e}")),
    }
}

fn upnp_probe(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--gateway").ok_or("upnp probe 需要 --gateway ip 或 ip:port")?;
    let gateway = parse_gateway(raw)?;
    gate_public(gateway, args)?;
    let timeout = probe_timeout(args)?;
    let path = opt(args, "--path").unwrap_or("/");
    let use_ssdp = has(args, "--ssdp");

    let (response, source) = if use_ssdp {
        ssdp_m_search(timeout, has(args, "--public"))?
    } else {
        (gateway_http_get(gateway, path, timeout)?, format!("HTTP GET http://{gateway}{path}"))
    };
    let text = String::from_utf8_lossy(&response).into_owned();
    let candidate = text.contains("InternetGatewayDevice")
        || text.contains("WANConnectionDevice")
        || text.contains("urn:schemas-upnp-org:device:");
    let status_line = text.lines().next().unwrap_or("").to_owned();

    // 把真实观测作为结果注入状态机；ProbeIo 绝不执行端口映射。
    let cfg = um::UpnpConfig::default();
    let mut manager = checked("UpnpManager::new", um::UpnpManager::new(cfg, ProbeIo))?;
    let now = Duration::from_millis(1);
    let plan = checked("start", manager.start(true, 0, 0, now))?;
    let result = um::UpnpResult::new(
        if candidate {
            um::UpnpOutcomeCode::Ok
        } else {
            um::UpnpOutcomeCode::Failed
        },
        false,
    );
    let outcome = checked("on_result", manager.on_result(result, false, now))?;

    Ok(module_json(
        "upnp",
        "P2-04",
        "probe",
        vec![
            ("source", Json::s("真实本地探测：HTTP GET 或 UDP SSDP M-SEARCH；仅记录原始应答与状态机结果")),
            ("gateway", Json::s(gateway.to_string())),
            ("probe_transport", Json::s(if use_ssdp { "udp-ssdp-m-search" } else { "tcp-http-get" })),
            ("request_source", Json::s(source)),
            ("response_len", Json::n(response.len() as f64)),
            ("response_status_line", Json::s(status_line)),
            ("response_preview", Json::s(preview(&response))),
            ("response_hex_prefix", Json::s(hex(&response[..response.len().min(128)]))),
            ("igd_candidate_observed", Json::b(candidate)),
            ("start_plan", start_plan_json(&plan)),
            ("injected_result", result_json(result)),
            ("state_machine_outcome", Json::s(format!("{outcome:?}"))),
            ("public_flag", Json::b(has(args, "--public"))),
            ("gateway_status", Json::s(if candidate {
                "observed_candidate：仅观测到设备声明，未执行 AddPortMapping，未验证映射成功"
            } else {
                "not_verified：未收到可识别的 IGD/网关应答；本次未做端口映射"
            })),
            ("note_limit", Json::s("单次本地探测；不声称 UPnP 普遍可用，不报映射成功率")),
        ],
    ))
}

pub fn run_upnp(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => upnp_check(),
        Some("probe") => upnp_probe(args),
        Some(other) => Err(format!(
            "未知 upnp 子命令 {other}；可用: check | probe --gateway ip[:port] [--ssdp] [--path /] [--public]"
        )),
    }
}

// ================================================================ tests ====

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_check_emits_false_evidence_and_real_computation() {
        let json = throttle_check().expect("throttle check");
        assert_eq!(json.get("module").unwrap().as_str(), Some("throttle"));
        assert_eq!(json.get("gap_id").unwrap().as_str(), Some("P2-02"));
        assert_eq!(json.get("mode").unwrap().as_str(), Some("check"));
        assert_eq!(json.get("evidence_valid_for_pass").unwrap().as_bool(), Some(false));
        let runloop = json.get("runloop").unwrap();
        assert_eq!(runloop.get("ticks").unwrap().as_i64(), Some(4));
        assert!(runloop.get("sent_bytes_reported").unwrap().as_i64().unwrap() > 0);
        let first = runloop.get("first_tick").unwrap();
        assert_eq!(first.get("priority_control_packets_sent").unwrap().as_i64(), Some(1));
        assert_eq!(first.get("control_packets_sent").unwrap().as_i64(), Some(1));
        assert!(first.get("file_sends").unwrap().as_i64().unwrap() > 0);
        assert!(json.get("fragment_sizes").is_some());
        assert!(json.get("download_limiter").is_some());
    }

    #[test]
    fn proxy_check_emits_false_evidence_and_request_bytes() {
        let json = proxy_check().expect("proxy check");
        assert_eq!(json.get("module").unwrap().as_str(), Some("proxy"));
        assert_eq!(json.get("gap_id").unwrap().as_str(), Some("P2-03"));
        assert_eq!(json.get("evidence_valid_for_pass").unwrap().as_bool(), Some(false));
        let requests = json.get("requests").unwrap();
        let socks4 = requests.get("socks4").unwrap();
        assert_eq!(socks4.get("len").unwrap().as_i64(), Some(9));
        assert_eq!(socks4.get("bytes_hex").unwrap().as_str(), Some("04011236c633640700"));
        let states = json.get("state_machine").unwrap();
        let socks5 = states.get("socks5").unwrap().as_arr().unwrap();
        assert_eq!(socks5.len(), 4);
        assert_eq!(
            socks5[3].get("action").unwrap().get("action").unwrap().as_str(),
            Some("Connected")
        );
        assert_eq!(
            socks5[3].get("state").unwrap().get("state").unwrap().as_str(),
            Some("Established")
        );
    }

    #[test]
    fn upnp_check_emits_false_evidence_and_fallback_chain() {
        let json = upnp_check().expect("upnp check");
        assert_eq!(json.get("module").unwrap().as_str(), Some("upnp"));
        assert_eq!(json.get("gap_id").unwrap().as_str(), Some("P2-04"));
        assert_eq!(json.get("evidence_valid_for_pass").unwrap().as_bool(), Some(false));
        let chain = json.get("fallback_chain").unwrap();
        let attempts = chain.get("report").unwrap().get("attempts").unwrap().as_arr().unwrap();
        assert_eq!(attempts.len(), 2);
        assert_eq!(attempts[0].get("result").unwrap().get("code").unwrap().as_i64(), Some(1));
        assert_eq!(attempts[1].get("result").unwrap().get("code").unwrap().as_i64(), Some(0));
        assert_eq!(json.get("gateway").unwrap().as_str(), Some("not_verified：check 模式未联系任何网关"));
        let renewal = json.get("refresh_and_renewal").unwrap();
        assert_eq!(renewal.get("low_id_refresh_count").unwrap().as_i64(), Some(1));
    }

    #[test]
    fn run_dispatch_rejects_unknown_subcommands() {
        let args = vec!["bogus".to_owned()];
        assert!(run_throttle(&args).is_err());
        assert!(run_proxy(&args).is_err());
        assert!(run_upnp(&args).is_err());
    }

    #[test]
    fn proxy_connect_requires_public_for_non_local_proxy() {
        let args = vec![
            "connect".to_owned(),
            "--type".to_owned(),
            "socks5".to_owned(),
            "--proxy".to_owned(),
            "203.0.113.9:1080".to_owned(),
            "--target".to_owned(),
            "198.51.100.7:4662".to_owned(),
        ];
        let err = run_proxy(&args).expect_err("must be gated");
        assert!(err.contains("--public"), "{err}");
    }

    #[test]
    fn upnp_probe_requires_public_for_non_local_gateway() {
        let args = vec![
            "probe".to_owned(),
            "--gateway".to_owned(),
            "203.0.113.1:80".to_owned(),
        ];
        let err = run_upnp(&args).expect_err("must be gated");
        assert!(err.contains("--public"), "{err}");
    }
}
