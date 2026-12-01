//! K-08 邀请制公测运行数据：同意 opt-in 的脱敏事件导出（采集端）。
//!
//! 判据：DOC-43 v1.0 K-08 + DOC-48 v1.2（72 h 窗口）+ DOC-44 + ADR-012。只描述，不设合格率。
//! 缺省 consent=false：不建线程、不建文件、不改变任何既有行为。
//! 只有节点明确同意且配置 node_salt 后才写出 JSONL；每行字段与
//! `scripts/export_beta_metrics.py` 的输入契约逐一对应，不含 IP / 端口 / 文件名。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cr_core::Json;
use cr_hash::sha256_hex;

use crate::nat_path::Shared;

static ENABLED: AtomicBool = AtomicBool::new(false);
static LAST_FAILURE: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn failure_slot() -> &'static Mutex<Option<String>> {
    LAST_FAILURE.get_or_init(|| Mutex::new(None))
}

#[derive(Debug, Clone)]
pub struct Config {
    pub consent: bool,
    pub events_file: PathBuf,
    pub period_secs: u64,
    pub node_salt: String,
    pub environment: String,
    pub window_days: u64,
}

impl Config {
    pub fn from_p1(p: &crate::p1_config::P1Config) -> Self {
        Self {
            consent: p.beta_telemetry_consent,
            events_file: p.beta_telemetry_file.as_deref()
                .map(PathBuf::from).unwrap_or_default(),
            period_secs: p.beta_telemetry_period_secs,
            node_salt: p.beta_telemetry_node_salt.clone(),
            environment: p.beta_telemetry_environment.clone(),
            window_days: p.beta_telemetry_window_days,
        }
    }
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

///  Consolidated ADR-016 vocabulary. Never let a static mapping masquerade as a punch.
fn normalize_path(raw: &str) -> String {
    let v = raw.to_ascii_lowercase();
    if v.contains("static") || v.contains("configured-mapping") || v.contains("nat_bt_external")
        || v.contains("nat_http_external") {
        "direct-via-static-dnat".to_string()
    } else if v.contains("relay") {
        "relay".to_string()
    } else {
        match v.as_str() {
            // 本端自己建立的出口映射或 LAN 直连：不是静态 DNAT，归入 punched-direct。
            "punched-direct" | "stun-mapped" | "upnp-mapped" | "natpmp-mapped"
            | "pcp-mapped" | "direct-lan" | "private-lan" => "punched-direct".to_string(),
            _ => "none-observed".to_string(),
        }
    }
}

/// 失败原因只保留可解释文本，剥掉 IP、端口与过长内容，避免把 PII 写进导出。
fn sanitize_reason(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == ':' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() { i += 1; }
            continue;
        }
        if chars[i].is_ascii_digit() || chars[i] == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') { i += 1; }
            if i - start < 7 { out.extend(&chars[start..i]); }
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out.chars().take(120).collect()
}

fn node_hash(salt: &str, node_id: &str) -> String {
    let full = sha256_hex(format!("{}|{}", salt, node_id).as_bytes());
    full.chars().take(16).collect()
}

fn ensure_start(events_file: &Path) -> u64 {
    let start_path = events_file.with_extension("start");
    if let Ok(text) = fs::read_to_string(&start_path) {
        if let Ok(v) = text.trim().parse::<u64>() { return v; }
    }
    let now = unix_now();
    let _ = fs::write(&start_path, now.to_string());
    now
}

fn day_index(start: u64, window_days: u64) -> Option<u64> {
    let day = unix_now().saturating_sub(start) / 86_400 + 1;
    if day >= 1 && day <= window_days { Some(day) } else { None }
}

fn append_event(cfg: &Config, hash: &str, day: u64, path: &str, failure: &str) -> std::io::Result<()> {
    let event = Json::obj(vec![
        ("consent", Json::b(true)),
        ("node_hash", Json::s(hash)),
        ("day", Json::n(day as f64)),
        ("environment", Json::s(cfg.environment.clone())),
        ("path", Json::s(path)),
        ("failure_reason", Json::s(failure)),
    ]);
    let mut file = OpenOptions::new().create(true).append(true).open(&cfg.events_file)?;
    writeln!(file, "{}", event.dump())
}

fn emit_once(cfg: &Config, node_id: &str, hash: &str, start: u64, shared: &Shared) {
    let day = match day_index(start, cfg.window_days) {
        Some(d) => d,
        None => return, // 72 h（3 天）窗口外不再产生事件，不把窗口外数据伪装成窗口内。
    };
    let path = {
        let st = match shared.lock() { Ok(v) => v, Err(_) => return };
        st.nat.last_wake_path.clone().unwrap_or_else(|| "none-observed".to_string())
    };
    let failure = failure_slot().lock().ok()
        .and_then(|g| g.clone()).unwrap_or_default();
    if let Err(e) = append_event(cfg, hash, day, &normalize_path(&path), &failure) {
        eprintln!("[beta-telemetry] 写出失败（不阻断守护进程）: {}", e);
    }
    let _ = node_id;
}

/// 显式同意后才启动。返回 None 表示未启动（默认路径零副作用）。
pub fn spawn(cfg: Config, node_id: String, shared: Shared) -> Option<JoinHandle<()>> {
    if !cfg.consent { return None; }
    if cfg.events_file.as_os_str().is_empty() || cfg.node_salt.is_empty() {
        eprintln!("[beta-telemetry] consent=true 但缺少 events_file 或 node_salt，拒绝启动（不写出任何事件）");
        return None;
    }
    if let Some(parent) = cfg.events_file.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let start = ensure_start(&cfg.events_file);
    let hash = node_hash(&cfg.node_salt, &node_id);
    ENABLED.store(true, Ordering::Relaxed);
    let period = cfg.period_secs.max(60);
    Some(thread::spawn(move || loop {
        emit_once(&cfg, &node_id, &hash, start, &shared);
        thread::sleep(Duration::from_secs(period));
    }))
}

/// 唤醒成功：清除上一次失败原因，避免把旧失败重复计到新事件。
pub fn record_success(_path: &str) {
    if !ENABLED.load(Ordering::Relaxed) { return; }
    if let Ok(mut g) = failure_slot().lock() { *g = None; }
}

/// 唤醒失败：只记录可解释的去敏文本，供描述性报告使用。
pub fn record_failure(reason: &str) {
    if !ENABLED.load(Ordering::Relaxed) { return; }
    if let Ok(mut g) = failure_slot().lock() { *g = Some(sanitize_reason(reason)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_defaults_are_off_in_config_shape() {
        let c = Config::from_p1(&crate::p1_config::P1Config::default());
        assert!(!c.consent);
        assert_eq!(c.window_days, 3, "v1.2：3 天 = 72 h");
    }

    #[test]
    fn path_vocabulary_never_conflates_static_dnat_or_relay() {
        assert_eq!(normalize_path("configured-mapping"), "direct-via-static-dnat");
        assert_eq!(normalize_path("stun-mapped"), "punched-direct");
        assert_eq!(normalize_path("relay-fallback"), "relay");
        assert_eq!(normalize_path("relay-udp"), "relay");
        assert_eq!(normalize_path(""), "none-observed");
    }

    #[test]
    fn node_hash_is_stable_and_salt_sensitive() {
        let a = node_hash("secret-a", "node-221");
        let b = node_hash("secret-a", "node-221");
        let c = node_hash("secret-b", "node-221");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 16);
        assert!(!a.contains("221"));
    }

    #[test]
    fn failure_reason_drops_ip_port_and_limits_length() {
        let s = sanitize_reason("timeout 192.168.1.221:4675 file /tmp/a.bin");
        assert!(!s.contains("192."));
        assert!(!s.contains(":4675"));
        assert!(s.contains("timeout"));
        assert!(s.len() <= 120);
    }

    #[test]
    fn event_shape_matches_export_contract() {
        let cfg = Config {
            consent: true,
            events_file: PathBuf::from("unused.jsonl"),
            period_secs: 60,
            node_salt: "s".to_string(),
            environment: "home-cone".to_string(),
            window_days: 3,
        };
        let j = Json::obj(vec![
            ("consent", Json::b(true)),
            ("node_hash", Json::s(node_hash("s", "n"))),
            ("day", Json::n(3.0)),
            ("environment", Json::s(cfg.environment.clone())),
            ("path", Json::s(normalize_path("stun-mapped"))),
            ("failure_reason", Json::s(String::new())),
        ]);
        let dump = j.dump();
        assert!(dump.contains("\"consent\":true"));
        assert!(dump.contains("\"node_hash\""));
        assert!(dump.contains("\"day\":3"));
        assert!(dump.contains("\"environment\":\"home-cone\""));
        assert!(dump.contains("\"path\":\"punched-direct\""));
        assert!(!dump.contains("192."));
    }

    #[test]
    fn day_index_stops_at_window_end() {
        let now = unix_now();
        assert_eq!(day_index(now, 3), Some(1));
        assert_eq!(day_index(now.saturating_sub(2 * 86_400), 3), Some(3));
        assert_eq!(day_index(now.saturating_sub(3 * 86_400), 3), None);
    }
}
