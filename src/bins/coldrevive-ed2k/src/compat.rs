//! P0-P2 源码 pin 模块的统一 CLI 接入层。
//!
//! 每条命令只输出观测与诊断，永不置 `evidence_valid_for_pass=true`。
//! 具体模块仍见 `cr-ed2k` 中的源码 pin 单元与 DOC-49。

use cr_core::Json;

#[path = "compat_p0.rs"]
mod compat_p0;
#[path = "compat_p0_live.rs"]
mod compat_p0_live;
#[path = "compat_p1.rs"]
mod compat_p1;
#[path = "compat_p1_live.rs"]
mod compat_p1_live;
#[path = "compat_p2_io.rs"]
mod compat_p2_io;
#[path = "compat_p2_net.rs"]
mod compat_p2_net;

pub fn run(args: &[String]) -> Result<Json, String> {
    let sub = args.first().ok_or_else(|| {
        "用法: coldrevive-ed2k compat <模块> [参数]\n模块: kad-source, callback, callback-live, secure-ident, secure-ident-live, emule-queue, queue-live, shared-browse-live, i64wire, a4af, a4af-live, comments, comments-live, kad-keyword, declared-unused, declared-unused-live, partmet, throttle, proxy, upnp, categories, preview, batch-import, corrupted"
            .to_string()
    })?.as_str();
    let rest = &args[1..];
    match sub {
        "kad-source" => compat_p0::run_kad_source(rest),
        "callback" => compat_p0::run_callback(rest),
        "secure-ident" => compat_p0::run_secure_ident(rest),
        "emule-queue" => compat_p0::run_emule_queue(rest),
        "callback-live" => compat_p0_live::run_callback_live(rest),
        "secure-ident-live" => compat_p0_live::run_secure_ident_live(rest),
        "queue-live" => compat_p0_live::run_queue_live(rest),
        "shared-browse-live" => compat_p0_live::run_shared_browse_live(rest),
        "i64wire" => compat_p0::run_i64wire(rest),
        "a4af" => compat_p1::run_a4af(rest),
        "a4af-live" => compat_p1_live::run_a4af_live(rest),
        "comments-live" => compat_p1_live::run_comments_live(rest),
        "comments" => compat_p1::run_comments(rest),
        "kad-keyword" => compat_p1::run_kad_keyword(rest),
        "declared-unused" => compat_p1::run_declared_unused(rest),
        "declared-unused-live" => compat_p1_live::run_declared_unused_live(rest),
        "partmet" => compat_p2_io::run_partmet(rest),
        "categories" => compat_p2_io::run_categories(rest),
        "preview" => compat_p2_io::run_preview(rest),
        "batch-import" => compat_p2_io::run_batch_import(rest),
        "corrupted" => compat_p2_io::run_corrupted(rest),
        "throttle" => compat_p2_net::run_throttle(rest),
        "proxy" => compat_p2_net::run_proxy(rest),
        "upnp" => compat_p2_net::run_upnp(rest),
        other => Err(format!("未知 compat 模块: {other}")),
    }
}

pub(crate) fn opt<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

pub(crate) fn has(args: &[String], key: &str) -> bool {
    args.iter().any(|a| a == key)
}

pub(crate) fn module_json(
    module: &str,
    gap_id: &str,
    mode: &str,
    extra: Vec<(&str, Json)>,
) -> Json {
    let mut pairs = vec![
        ("module", Json::s(module)),
        ("gap_id", Json::s(gap_id)),
        ("mode", Json::s(mode)),
        ("evidence_valid_for_pass", Json::b(false)),
    ];
    pairs.extend(extra);
    pairs.push((
        "note",
        Json::s("仅记录真实观测/本地诊断；不判 pass、不报可达率、不外推公网普遍可用。"),
    ));
    Json::obj(pairs)
}
