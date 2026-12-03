//! Web UI 的数据面（DOC-10 / ADR-003 / ADR-008）。
//!
//! 这里只做两件事：
//! 1. 把守护进程**已经存在的真实状态**整理成前端可消费的 JSON（配置、目录、
//!    共享索引、KAD、server.met、限速采样、本地索引搜索、真实 eD2k server 搜索）；
//! 2. 把少数确实会改状态的动作收敛到一个显式白名单（`ui_action`），由 JSON-RPC
//!    的 mutating 鉴权统一把关。
//!
//! 硬边界：
//! - 绝不返回 `rpc_secret`、`node_salt`、中继 PSK 等凭据的值，只返回「是否配置」；
//! - server.met 只是本地文件解析，不代表已连接或可检索；
//! - server 搜索复用 `cr_ed2k::server::login_and_search` 的真实报文，候选源未验证可达，
//!   `evidence_valid_for_pass` 恒为 false；
//! - 不写盘、不改启动配置；除 DHT 公共闸门（已有运行时开关）外，设置项只能改配置文件后重启。

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use cr_core::{Config, Json};
use cr_ed2k::server::{self, ServerHello};

use crate::{commands, ed2k_tasks, p1_config::P1Config, NodeState};

const SCHEMA: &str = "coldrevive.ui/v1";
const MAX_ACTION_ARGS: usize = 16;
const MAX_ARG_BYTES: usize = 4096;
const MAX_TERM_BYTES: usize = 128;
const MAX_TIMEOUT_MS: u64 = 30_000;

fn opt_num(v: Option<u64>) -> Json {
    match v { Some(n) => Json::n(n as f64), None => Json::s("") }
}

fn opt_str(v: Option<&str>) -> Json {
    match v { Some(s) => Json::s(s), None => Json::s("") }
}

fn opt_bool(v: Option<bool>) -> Json {
    match v { Some(b) => Json::b(b), None => Json::s("") }
}

fn validate_action_args(args: &[Json]) -> Result<Vec<String>, String> {
    let list: Vec<String> = args.iter().map(|j| j.as_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| "args 必须是字符串数组".to_string())?;
    if list.len() > MAX_ACTION_ARGS || list.iter().any(|s| s.len() > MAX_ARG_BYTES) {
        return Err(format!("args 每项不超过 {MAX_ARG_BYTES} 字节且最多 {MAX_ACTION_ARGS} 项"));
    }
    Ok(list)
}

fn path_json(path: &Path) -> Json {
    let display = path.to_string_lossy().into_owned();
    let (exists, kind) = match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => (true, "dir"),
        Ok(_) => (true, "file"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (false, "missing"),
        Err(_) => (false, "unavailable"),
    };
    Json::obj(vec![
        ("path", Json::s(display)),
        ("exists", Json::b(exists)),
        ("kind", Json::s(kind)),
    ])
}

/// `uiConfig` 的有效配置面。secret/salt/PSK 一律只报「是否配置」。
pub fn config_json(cfg: &Config, p1: &P1Config, config_path: &str) -> Json {
    let nodes: Vec<Json> = cfg.nodes.iter().map(|(id, n)| Json::obj(vec![
        ("id", Json::s(id)),
        ("http_port", Json::n(n.http_port as f64)),
        ("wake_udp_port", Json::n(n.wake_udp_port as f64)),
        ("bt_port", Json::n(n.bt_port as f64)),
        ("host", Json::s(&n.host)),
    ])).collect();
    Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("config")),
        ("node", Json::s(&cfg.node_id)),
        ("role", Json::s(cfg.role.as_deref().unwrap_or("legacy:nodeA=holder"))),
        ("bind", Json::s(&cfg.bind)),
        ("config_path", Json::s(config_path)),
        ("namespace", Json::s(&cfg.namespace)),
        ("nodes", Json::arr(nodes)),
        ("api", Json::obj(vec![
            ("web_ui", Json::b(p1.web_ui)),
            ("websocket", Json::b(p1.websocket)),
            ("rpc_secret_enabled", Json::b(p1.rpc_secret.as_deref()
                .is_some_and(|s| !s.is_empty()))),
            ("rate_per_sec", opt_num(cfg.api_rate_per_sec.map(|v| v as u64))),
            ("rate_burst", opt_num(cfg.api_rate_burst.map(|v| v as u64))),
        ])),
        ("qos", Json::obj(vec![
            ("background_upload_ratio", Json::n(p1.qos.ratio)),
            ("reference_link_bps", Json::n(p1.qos.reference_link_bps as f64)),
            ("max_upload_bytes_per_sec", opt_num(cfg.limits_max_upload_bytes_per_sec)),
        ])),
        ("limits", Json::obj(vec![
            ("max_hot_seeds", opt_num(cfg.limits_max_hot_seeds.map(|v| v as u64))),
            ("max_peers", opt_num(cfg.limits_max_peers.map(|v| v as u64))),
            ("max_rss_mb", opt_num(cfg.limits_max_rss_mb)),
            ("max_seeding_cpu_millipct", opt_num(cfg.limits_max_seeding_cpu_millipct)),
        ])),
        ("nat", Json::obj(vec![
            ("enabled", Json::b(cfg.nat_enabled)),
            ("auto_map", Json::b(p1.nat_auto_map)),
            ("gateway", opt_str(p1.nat_gateway.as_deref().or(cfg.nat_gateway.as_deref()))),
            ("upnp_location", Json::s(p1.nat_upnp_location.as_deref()
                .or(cfg.nat_upnp_location.as_deref()).unwrap_or(""))),
            ("relay_psk_configured", Json::b(cfg.nat_relay_key.is_some())),
            ("punch_route", Json::b(cfg.nat_punch_route)),
            ("data_plane_carrier", Json::s(&cfg.nat_data_plane_carrier)),
        ])),
        ("dht", Json::obj(vec![
            ("enabled", Json::b(p1.dht_enabled)),
            ("bootstrap", Json::arr(p1.dht_bootstrap.iter().map(|s| Json::s(s)).collect())),
            ("announce_public", Json::b(p1.dht_announce_public)),
            ("public_max_per_min", Json::n(p1.dht_public_max_per_min as f64)),
            ("public_daily_cap", Json::n(p1.dht_public_daily_cap as f64)),
            ("refresh_secs", Json::n(p1.dht_refresh_secs as f64)),
        ])),
        ("engine", Json::obj(vec![
            ("listen", opt_str(cfg.engine_listen.map(|a| a.to_string()).as_deref())),
            ("max_active_seeds", opt_num(cfg.engine_max_active_seeds.map(|v| v as u64))),
            ("idle_priority", Json::b(cfg.engine_idle_priority)),
            ("idle_sleep_secs", opt_num(cfg.engine_idle_sleep_secs)),
            ("guard_handshake", Json::b(cfg.bt_guard_handshake)),
        ])),
        ("kad", Json::obj(vec![
            ("ttl_secs", opt_num(cfg.kad_ttl_secs)),
            ("republish_secs", opt_num(cfg.kad_republish_secs)),
        ])),
        ("indexer_watch_secs", opt_num(cfg.indexer_watch_secs)),
        ("beta_telemetry", Json::obj(vec![
            ("consent", Json::b(p1.beta_telemetry_consent)),
            ("window_days", Json::n(p1.beta_telemetry_window_days as f64)),
            ("period_secs", Json::n(p1.beta_telemetry_period_secs as f64)),
            ("environment", Json::s(&p1.beta_telemetry_environment)),
        ])),
        ("change_policy", Json::s(concat!(
            "除 DHT 公共宣告闸门可在运行时开关外，其余设置均来自启动配置；",
            "改配置文件后需重启守护进程。本接口不写盘、不返回任何凭据值。"))),
    ])
}

/// `uiDirs`：所有路径都做真实 stat，不把「配置写了」冒充「目录存在」。
pub fn dirs_json(cfg: &Config, state: &NodeState) -> Json {
    let mut rows = vec![
        ("workdir", cfg.workdir.clone()),
        ("engine_dir（下载目录）", cfg.engine_dir.clone()),
        ("sample_path（主样本）", cfg.sample_path.clone()),
        ("downloader", cfg.downloader.clone()),
    ];
    for (i, p) in cfg.samples.iter().enumerate() {
        rows.push((if i == 0 { "samples[0]（同主样本）" } else { "samples" }, p.clone()));
    }
    let mut unique_parents: Vec<PathBuf> = state.index.entries.values()
        .filter_map(|e| e.path.parent().map(|p| p.to_path_buf()))
        .collect();
    unique_parents.sort();
    unique_parents.dedup();
    for p in unique_parents {
        rows.push(("已索引文件所在目录", p));
    }
    Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("dirs")),
        ("dirs", Json::arr(rows.into_iter().map(|(k, p)| Json::obj(vec![
            ("key", Json::s(k)), ("path", path_json(&p)),
        ])).collect())),
        ("note", Json::s(concat!(
            "共享内容来自已索引条目；OP_OFFERFILES 主动发布与后台扫描尚未接 daemon，",
            "见缺口清单 P0-06。路径存在不等于已发布。"))),
    ])
}

/// `uiConnection`：有效端口/NAT 配置 + 本进程最近一次真实 server 登录观测。
///
/// `last_login` 只来自 `uiServerSearch` 的真实 0x40 应答；没有做过搜索时明确为 null，
/// 不用「HighID」这类猜测值填空。
pub fn connection_json(cfg: &Config, p1: &P1Config, state: &NodeState) -> Json {
    let me = cfg.me().ok();
    Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("connection")),
        ("bind", Json::s(&cfg.bind)),
        ("http_port", opt_num(me.map(|m| m.http_port as u64))),
        ("wake_udp_port", opt_num(me.map(|m| m.wake_udp_port as u64))),
        ("bt_port", opt_num(me.map(|m| m.bt_port as u64))),
        ("nat", Json::obj(vec![
            ("enabled", Json::b(cfg.nat_enabled)),
            ("auto_map", Json::b(p1.nat_auto_map)),
            ("punch_route", Json::b(cfg.nat_punch_route)),
            ("bt_external", match cfg.nat_bt_external.as_ref() {
                Some((ip, port)) => Json::obj(vec![
                    ("ip", Json::s(ip)), ("port", Json::n(*port as f64)),
                ]),
                None => Json::Null,
            }),
        ])),
        ("last_login", state.ui_last_login.clone().unwrap_or(Json::Null)),
        ("note", Json::s(concat!(
            "端口是启动配置值，不是端口可达证明；last_login 只对做过搜索的 server 成立，",
            "不能外推到其他 server 或公网。"))),
    ])
}

/// `uiServers`：只读解析本地 server.met；不连接、不判定可达。
pub fn servers_json(workdir: &Path, path_override: Option<&str>) -> Json {
    let path = path_override.filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| workdir.join("server.met"));
    let display = path.to_string_lossy().into_owned();
    let (available, entries, error): (bool, Vec<Json>, String) = match std::fs::read(&path) {
        Err(e) => (false, Vec::new(), format!("读取 {display} 失败: {e}")),
        Ok(bytes) => match cr_ed2k::server_list::parse_server_met(&bytes) {
            Err(e) => (false, Vec::new(), format!("server.met 解析失败: {e}")),
            Ok(list) => {
                let rows = list.into_iter().map(|s| {
                    let ip = Ipv4Addr::from(s.effective_ip().to_le_bytes()).to_string();
                    Json::obj(vec![
                        ("ip", Json::s(ip)),
                        ("port", Json::n(s.port as f64)),
                        ("name", opt_str(s.name.as_deref())),
                        ("dyn_ip", opt_str(s.dyn_ip.as_deref())),
                        ("description", opt_str(s.description.as_deref())),
                        ("ping", opt_num(s.ping.map(|v| v as u64))),
                        ("users", opt_num(s.users.map(|v| v as u64))),
                        ("files", opt_num(s.files.map(|v| v as u64))),
                        ("udp_key", opt_num(s.udp_key.map(|v| v as u64))),
                        ("tcp_obfuscation_port",
                         opt_num(s.tcp_obfuscation_port.map(|v| v as u64))),
                    ])
                }).collect();
                (true, rows, String::new())
            }
        },
    };
    let count = entries.len();
    Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("servers")),
        ("path", Json::s(display)),
        ("available", Json::b(available)),
        ("entries", Json::arr(entries)),
        ("count", Json::n(count as f64)),
        ("error", Json::s(error)),
        ("note", Json::s(concat!(
            "这是 server.met 的本地解析结果；不表示已登录、不在维护连接列表，",
            "也不把条目当作已验证可达的源。可用条目地址直接发起下面的搜索。"))),
    ])
}

/// `uiShared`：真实索引条目 + eD2k 供片任务 + 共享目录统计。
pub fn shared_json(state: &commands::Shared) -> Json {
    let cfg = { state.lock().unwrap().cfg.clone() };
    let inspect = commands::inspect(state, &cfg, "entries", "");
    let entries = inspect.get("entries").and_then(Json::as_arr)
        .map(|a| a.to_vec()).unwrap_or_default();
    let count = entries.len();
    let published = entries.iter().filter(|e| e.get("kad_published").and_then(Json::as_bool)
        == Some(true)).count();
    let ed2k = {
        let st = state.lock().unwrap();
        ed2k_tasks::list_cmd(&st.ed2k_tasks)
    };
    Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("shared")),
        ("index_open_status", Json::s(inspect.get("open_status")
            .and_then(Json::as_str).unwrap_or(""))),
        ("entries", Json::arr(entries)),
        ("entry_count", Json::n(count as f64)),
        ("kad_published_count", Json::n(published as f64)),
        ("ed2k_tasks", ed2k),
        ("note", Json::s(concat!(
            "这里显示本地索引与已登记的 eD2k 供片任务；不等于 eMule 的远端共享浏览，",
            "也不表示条目已被任何 peer 取走。"))),
    ])
}

/// `uiKad`：本地 KAD 记账 + Mainline DHT 真观测 + 周期重发布统计。
pub fn kad_json(state: &commands::Shared) -> Json {
    let health = commands::kad_health(state);
    let cfg = { state.lock().unwrap().cfg.clone() };
    let keys = commands::inspect(state, &cfg, "kad", "");
    let dht = { state.lock().unwrap().dht.json() };
    Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("kad")),
        ("health", health),
        ("keys", keys),
        ("dht", dht),
        ("republish", crate::kad_republish::stats_json()),
        ("note", Json::s(concat!(
            "本地 KAD 记账与 Mainline DHT 是两条独立轨道；verified/published 只代表",
            "本机收到的 ACK，不表示公网可检索。"))),
    ])
}

/// `uiLimits`：限速阈值 + 真实采样值（滞后指标，不承诺硬上限）。
pub fn limits_json(cfg: &Config, p1: &P1Config, state: &NodeState) -> Json {
    let s = &state.res.sample;
    Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("limits")),
        ("configured", Json::obj(vec![
            ("background_upload_ratio", Json::n(p1.qos.ratio)),
            ("reference_link_bps", Json::n(p1.qos.reference_link_bps as f64)),
            ("max_upload_bytes_per_sec", opt_num(cfg.limits_max_upload_bytes_per_sec)),
            ("max_hot_seeds", opt_num(cfg.limits_max_hot_seeds.map(|v| v as u64))),
            ("max_peers", opt_num(cfg.limits_max_peers.map(|v| v as u64))),
            ("max_rss_mb", opt_num(cfg.limits_max_rss_mb)),
            ("max_seeding_cpu_millipct", opt_num(cfg.limits_max_seeding_cpu_millipct)),
            ("api_rate_per_sec", opt_num(cfg.api_rate_per_sec.map(|v| v as u64))),
        ])),
        ("observed", Json::obj(vec![
            ("at_secs", Json::n(s.at_secs as f64)),
            ("up_bps", Json::n(s.up_bps as f64)),
            ("uploaded_bytes", Json::n(s.uploaded_bytes as f64)),
            ("peers", Json::n(s.peers as f64)),
            ("rss_mb", match s.rss_mb { Some(v) => Json::n(v as f64), None => Json::s("unavailable") }),
            ("cpu_millipct", match s.cpu_millipct {
                Some(v) => Json::n(v as f64), None => Json::s("unavailable")
            }),
        ])),
        ("note", Json::s(concat!(
            "阈值只用于拒绝**新的**唤醒，不会断开已连接对端，也不承诺速率硬上限；",
            "上行采样是差分滞后值。eMule kB/s token/credit 限速见缺口清单 P2-02，",
            "本页显示的不是该实现。"))),
    ])
}

/// `uiLocalSearch`：本地索引匹配，不发包、不猜远端结果。
pub fn local_search_json(state: &NodeState, term: &str) -> Json {
    let needle = term.trim().to_lowercase();
    let entries: Vec<Json> = if needle.is_empty() {
        Vec::new()
    } else {
        state.index.entries.values().filter(|e| {
            e.name.to_lowercase().contains(&needle)
                || e.path.to_string_lossy().to_lowercase().contains(&needle)
                || e.ed2k_hash.to_lowercase().contains(&needle)
                || e.keywords.iter().any(|k| k.to_lowercase().contains(&needle))
        }).map(|e| Json::obj(vec![
            ("file_hash", Json::s(&e.file_hash)),
            ("name", Json::s(&e.name)),
            ("size", Json::n(e.size as f64)),
            ("ed2k_hash", Json::s(&e.ed2k_hash)),
            ("state", Json::s(e.state.as_str())),
            ("kad_published", Json::b(e.kad_published)),
            ("keywords", Json::arr(e.keywords.iter().map(|k| Json::s(k)).collect())),
        ])).collect()
    };
    Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("local-search")),
        ("term", Json::s(term)),
        ("count", Json::n(entries.len() as f64)),
        ("entries", Json::arr(entries)),
        ("note", Json::s("只查本机 ShadowIndex；空关键词不返回全表。")),
    ])
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1]))
      || o[0] == 192 && o[1] == 168 || o[0] == 127 || (o[0] == 169 && o[1] == 254))
}

/// `uiServerSearch`：真 eD2k server 关键词搜索。
///
/// 公网 server 必须显式 `allow_public=true`；超时与关键词长度都有硬上限，
/// 避免把控制面 HTTP 工作线程长时间挂住。候选源只记录不验证。
pub fn server_search_json(
    host: &str,
    term: &str,
    port: u16,
    timeout_ms: u64,
    allow_public: bool,
) -> Json {
    let fail = |msg: &str| Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("server-search")),
        ("connected", Json::b(false)),
        ("result_count", Json::n(0.0)),
        ("files", Json::arr(Vec::new())),
        ("error", Json::s(msg)),
        ("evidence_valid_for_pass", Json::b(false)),
    ]);
    let addr: SocketAddr = match host.parse() {
        Ok(a) => a,
        Err(e) => return fail(&format!("非法 --host {host}: {e}")),
    };
    let public = matches!(addr, SocketAddr::V4(v) if is_public_v4(*v.ip()));
    if public && !allow_public {
        return fail("目标是公网 server；请显式勾选“允许连接公网服务器”后重试");
    }
    if term.trim().is_empty() || term.len() > MAX_TERM_BYTES {
        return fail(&format!("关键词需 1..={MAX_TERM_BYTES} 字节"));
    }
    if timeout_ms == 0 || timeout_ms > MAX_TIMEOUT_MS {
        return fail(&format!("超时需在 1..={MAX_TIMEOUT_MS} ms 之间"));
    }
    let hello = ServerHello::new(
        cr_hash::md4(b"coldrevive-webui-server-search"), 0, port, "coldrevive-webui",
    );
    let out = server::login_and_search(addr, &hello, term, Duration::from_millis(timeout_ms));
    let files: Vec<Json> = out.files.iter().map(|f| Json::obj(vec![
        ("file_id", Json::s(hex16(&f.file_id))),
        ("name", opt_str(f.name())),
        ("size", opt_num(f.size())),
        ("sources", opt_num(f.sources().map(|v| v as u64))),
        ("complete_sources", opt_num(f.complete_sources().map(|v| v as u64))),
        ("aich_hash", opt_str(f.aich_hash())),
        ("client_ip", Json::s(Ipv4Addr::from(f.client_id.to_le_bytes()).to_string())),
        ("port", Json::n(f.port as f64)),
        ("high_id_candidate", Json::b(f.client_is_high_id())),
        ("tag_count", Json::n(f.tags.len() as f64)),
    ])).collect();
    let login = Json::obj(vec![
        ("host", Json::s(host)),
        ("client_id", opt_num(out.client_id.map(|v| v as u64))),
        ("high_id", opt_bool(out.high_id)),
        ("server_flags", opt_num(out.server_flags.map(|v| v as u64))),
        ("client_ip", match out.client_ip {
            Some(ip) => Json::s(Ipv4Addr::from(ip).to_string()), None => Json::s(""),
        }),
    ]);
    Json::obj(vec![
        ("schema", Json::s(SCHEMA)),
        ("view", Json::s("server-search")),
        ("host", Json::s(host)),
        ("term", Json::s(term)),
        ("public_server_contacted", Json::b(public)),
        ("connected", Json::b(out.connected)),
        ("login", login),
        ("search_frames", Json::n(out.search_frames as f64)),
        ("result_count", Json::n(files.len() as f64)),
        ("more", opt_bool(out.more)),
        ("files", Json::arr(files)),
        ("log", Json::arr(out.log.iter().map(|s| Json::s(s)).collect())),
        ("error", opt_str(out.error.as_deref())),
        ("evidence_valid_for_pass", Json::b(false)),
        ("note", Json::s(concat!(
            "真实 0x01/0x40/0x16/0x33 报文观测；server 声称的 IP:port 未验证可达，",
            "不判 pass、不报成功率。"))),
    ])
}

fn hex16(bytes: &[u8; 16]) -> String {
    let mut s = String::with_capacity(32);
    for b in bytes { s.push_str(&format!("{b:02x}")); }
    s
}

/// `uiAction`：所有会改状态的 Web UI 操作共用一个显式白名单。
pub fn action_json(state: &commands::Shared, action: &str, args: &[Json]) -> Json {
    let deny = |msg: &str| Json::obj(vec![("ok", Json::b(false)), ("error", Json::s(msg))]);
    let list = match validate_action_args(args) {
        Ok(v) => v,
        Err(e) => return deny(&e),
    };
    let first = list.first().map(String::as_str).unwrap_or("");
    match action {
        "index" | "publish" if !first.is_empty() => {
            if action == "index" { commands::index_path(state, first) }
            else { commands::publish_path(state, first) }
        }
        "ed2k-link" | "ed2k-serve" | "ed2k-download" | "ed2k-status" if !first.is_empty() => {
            let tail = &list[1..];
            match action {
                "ed2k-link" => ed2k_tasks::link_cmd(tail),
                "ed2k-serve" => {
                    let tasks = { state.lock().unwrap().ed2k_tasks.clone() };
                    ed2k_tasks::serve_cmd(&tasks, tail)
                }
                "ed2k-download" => {
                    let tasks = { state.lock().unwrap().ed2k_tasks.clone() };
                    ed2k_tasks::download_cmd(&tasks, tail)
                }
                _ => {
                    let tasks = { state.lock().unwrap().ed2k_tasks.clone() };
                    ed2k_tasks::status_cmd(&tasks, tail)
                }
            }
        }
        "ed2k-list" => {
            let tasks = { state.lock().unwrap().ed2k_tasks.clone() };
            ed2k_tasks::list_cmd(&tasks)
        }
        "ed2k-links" if !first.is_empty() => commands::ed2k_links(state, first),
        "dht-gate" => match first {
            "status" | "on" | "off" => {
                let args: Vec<String> = vec![format!("announce-{first}")];
                commands::dht_gate_cmd(state, &args)
            }
            _ => deny("dht-gate 只接受 status | on | off"),
        },
        other => deny(&format!("未允许的 UI 动作: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_search_requires_explicit_public_opt_in() {
        let j = server_search_json("85.121.5.137:4232", "mp4", 4662, 1000, false);
        assert_eq!(j.get("connected").and_then(Json::as_bool), Some(false));
        assert!(j.get("error").and_then(Json::as_str).unwrap_or("").contains("公网"));
        // 没有真的发包：result_count 与 files 必须为空。
        assert_eq!(j.get("result_count").and_then(Json::as_i64), Some(0));
        assert_eq!(j.get("evidence_valid_for_pass").and_then(Json::as_bool), Some(false));
    }

    #[test]
    fn server_search_rejects_bad_inputs_without_network() {
        for (host, term, timeout) in [
            ("not-a-socket", "mp4", 1000),
            ("127.0.0.1:4232", "", 1000),
            ("127.0.0.1:4232", "mp4", 0),
            ("127.0.0.1:4232", "mp4", MAX_TIMEOUT_MS + 1),
        ] {
            let j = server_search_json(host, term, 4662, timeout, true);
            assert_eq!(j.get("connected").and_then(Json::as_bool), Some(false), "{host}");
            assert!(!j.get("error").and_then(Json::as_str).unwrap_or("").is_empty());
        }
    }

    #[test]
    fn action_args_are_bounded_and_strings_only() {
        let ok = validate_action_args(&[Json::s("serve"), Json::s("--dir"), Json::s("d")]);
        assert_eq!(ok.unwrap(), vec!["serve", "--dir", "d"]);
        assert!(validate_action_args(&[Json::n(1.0)]).is_err());
        let long = "x".repeat(MAX_ARG_BYTES + 1);
        assert!(validate_action_args(&[Json::s(long)]).unwrap_err().contains("4096"));
        let many: Vec<Json> = (0..MAX_ACTION_ARGS + 1).map(|i| Json::s(i.to_string())).collect();
        assert!(validate_action_args(&many).is_err());
    }

    #[test]
    fn config_json_never_leaks_credentials() {
        let text = r#"{
            "bind": "127.0.0.1",
            "nodes": {"A": {"http_port": 16800, "wake_udp_port": 16801, "bt_port": 16802}},
            "sample_path": "s.bin", "keywords": [], "workdir": ".run",
            "golden_req": "r.json", "golden_ack": "a.json"
        }"#;
        let path = std::env::temp_dir()
            .join(format!("cr_ui_cfg_{}.json", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let cfg = Config::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let mut p1 = P1Config::default();
        p1.rpc_secret = Some("s3cr3t".into());
        p1.beta_telemetry_node_salt = "salt-value".into();
        let j = config_json(&cfg, &p1, "config.json");
        let dump = j.dump();
        assert!(!dump.contains("s3cr3t"));
        assert!(!dump.contains("salt-value"));
        assert_eq!(j.get("api").and_then(|a| a.get("rpc_secret_enabled"))
                   .and_then(Json::as_bool), Some(true));
    }
}
