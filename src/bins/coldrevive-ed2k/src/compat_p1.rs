//! P1 源码 pin 模块的 CLI 适配器（a4af / comments / kad-keyword / declared-unused）。
//!
//! - `check` / `parse-link` / `simulate` / `policy` 等模式完全离线：只调用
//!   `cr-ed2k` 对应模块的公开实现做构造/解析/策略表的本地自检，不发包。
//! - `notes --file` 与 `probe` 在模块没有文件级/UDP socket API 时明确返回
//!   `unsupported=true`，不会伪造文件解析或网络观测；`probe` 对非本地目标
//!   同样要求显式 `--public`，且本适配器从不发包。
//! - 所有输出经 `module_json` 统一带 `evidence_valid_for_pass=false`：
//!   只记录真实观测与本地诊断，不判 pass、不报可达率、不外推公网普遍可用。
//! - 模块边界见 `docs/06-plan/ED2K-EMULE-GAP-CHECKLIST-2026-12-03.md` §P1。

use cr_core::Json;
use cr_ed2k::a4af;
use cr_ed2k::comments;
use cr_ed2k::declared_unused as du;
use cr_ed2k::kad_keyword as kw;
use crate::compat::{has, module_json, opt};
use std::fmt;
use std::net::Ipv4Addr;

/// 链接 `sources@YYMMDD` 判定使用的固定“当前日期”，避免默认值随时间漂移。
const DEFAULT_LINK_NOW: &str = "2026-12-03";
const DEFAULT_A4AF_LINK: &str =
    "ed2k://|file|a4af-check.bin|4096|00112233445566778899aabbccddeeff|/|sources,1.2.3.4:4662,host.example:4662|/";
const DEFAULT_KW_TERM: &str = "emule keyword";

// ---------------------------------------------------------------- helpers --

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn op_hex(op: u8) -> String {
    format!("0x{op:02x}")
}

fn checked<T, E: fmt::Display>(label: &str, result: Result<T, E>) -> Result<T, String> {
    result.map_err(|e| format!("{label}: {e}"))
}

fn parse_u64(raw: &str) -> Result<u64, String> {
    let text = raw.trim();
    let value = if let Some(hex_text) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u64::from_str_radix(hex_text, 16)
    } else {
        text.parse::<u64>()
    };
    value.map_err(|e| format!("非法整数 {raw}: {e}"))
}

fn parse_u8(raw: &str) -> Result<u8, String> {
    let value = parse_u64(raw)?;
    if value > u8::MAX as u64 {
        return Err(format!("{raw} 超出 0..=255"));
    }
    Ok(value as u8)
}

fn parse_endpoint(raw: &str, flag: &str) -> Result<(Ipv4Addr, u16), String> {
    let (host, port) = raw
        .rsplit_once(':')
        .ok_or_else(|| format!("{flag} 需要 ip:port 形式: {raw}"))?;
    let ip: Ipv4Addr = host.parse().map_err(|e| format!("{flag} IP 非法: {e}"))?;
    let port: u16 = port.parse().map_err(|e| format!("{flag} 端口非法: {e}"))?;
    if port == 0 {
        return Err(format!("{flag} 端口不能为 0"));
    }
    Ok((ip, port))
}

/// 本地 = 回环或 RFC1918；其余（含链路本地）都算非本地目标。
fn is_local(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_private()
}

/// 发包入口统一闸门：非本地目标没有 `--public` 时，在实际发包前报错。
fn gate_public(ip: Ipv4Addr, args: &[String]) -> Result<(), String> {
    if !is_local(ip) && !has(args, "--public") {
        return Err(format!(
            "{ip} 是公网目标；联系时必须显式加 --public（本次未发包）"
        ));
    }
    Ok(())
}

// --------------------------------------------------------------- P1-02 a4af --

fn a4af_now(args: &[String]) -> Result<a4af::LinkDate, String> {
    let raw = opt(args, "--now").unwrap_or(DEFAULT_LINK_NOW);
    let parts: Vec<&str> = raw.split('-').collect();
    if parts.len() != 3 {
        return Err(format!("--now 需要 YYYY-MM-DD 形式: {raw}"));
    }
    let year: u16 = parts[0]
        .parse()
        .map_err(|e| format!("--now 年份非法: {e}"))?;
    let month: u8 = parts[1].parse().map_err(|e| format!("--now 月份非法: {e}"))?;
    let day: u8 = parts[2].parse().map_err(|e| format!("--now 日期非法: {e}"))?;
    if !(2000..=2099).contains(&year) {
        return Err("--now 年份必须在 2000..=2099（eMule sources@YYMMDD 范围）".into());
    }
    let stamp = format!("{:02}{:02}{:02}", year - 2000, month, day);
    checked("解析 --now 日期", a4af::LinkDate::parse(&stamp))
}

fn a4af_source_json(source: &a4af::Source) -> Json {
    Json::obj(vec![
        ("key", Json::s(format!("{:?}", source.key))),
        ("client_id", Json::s(format!("0x{:08x}", source.client_id))),
        ("port", Json::n(source.port as f64)),
        (
            "user_hash",
            Json::s(source.user_hash.map(|h| hex(&h)).unwrap_or_default()),
        ),
        ("origin", Json::s(format!("{:?}", source.origin))),
        ("hostname", Json::s(source.hostname.clone().unwrap_or_default())),
        ("url", Json::s(source.url.clone().unwrap_or_default())),
        ("is_low_id", Json::b(source.is_low_id())),
    ])
}

fn a4af_parse_link(link: &str, now: a4af::LinkDate) -> Result<Json, String> {
    let parsed = checked("解析 ed2k 文件链接", a4af::parse_file_link(link, now))?;
    Ok(Json::obj(vec![
        ("link", Json::s(link)),
        (
            "now",
            Json::s(format!("{:04}-{:02}-{:02}", now.year, now.month, now.day)),
        ),
        ("name", Json::s(parsed.name)),
        ("size", Json::n(parsed.size as f64)),
        ("file_id", Json::s(hex(&parsed.file_id))),
        ("aich_hash", Json::s(parsed.aich_hash.unwrap_or_default())),
        (
            "ip_sources",
            Json::arr(
                parsed
                    .sources
                    .ip_sources
                    .iter()
                    .map(a4af_source_json)
                    .collect(),
            ),
        ),
        (
            "hostname_sources",
            Json::arr(
                parsed
                    .sources
                    .hostname_sources
                    .iter()
                    .map(a4af_source_json)
                    .collect(),
            ),
        ),
        (
            "url_sources",
            Json::arr(parsed.url_sources.iter().map(a4af_source_json).collect()),
        ),
        ("invalid_sources", Json::n(parsed.sources.invalid as f64)),
        (
            "dns_resolution",
            Json::s("未发起任何 DNS 查询；hostname 按源码规则仅保留原始拼写"),
        ),
    ]))
}

fn a4af_simulate() -> Result<Json, String> {
    let id_a = [0x11u8; 16];
    let id_b = [0x22u8; 16];
    let mut task_a = a4af::DownloadTask::new(id_a, "a.bin", 1000);
    let mut task_b = a4af::DownloadTask::new(id_b, "b.bin", 2000);
    task_b.category_prio = 5; // 源码顺序：category prio 先于 down prio

    let source = checked(
        "构造 KAD IP source",
        a4af::Source::from_ip([1, 2, 3, 4], 4662, a4af::SourceOrigin::Kad),
    )?;
    let mut client = a4af::SourceClient::new(source, id_a);
    client.state = a4af::TaskState::OnQueue;
    task_a.sources.push(client.source.key.clone());
    client.add_request_for_another_file(&id_b);

    let req = a4af::SwapRequest::new_a4af_source();
    let attempt = checked(
        "A4AF 触发判定",
        a4af::should_attempt_swap(&req, client.state, 0, false, false),
    )?;
    let mut save_cpu = req;
    save_cpu.save_cpu = true;
    let save_cpu_blocks = !checked(
        "save-cpu 闸门",
        a4af::should_attempt_swap(&save_cpu, client.state, 0, false, false),
    )?;
    let reask_blocks = !checked(
        "re-ask 闸门",
        a4af::should_attempt_swap(&req, client.state, 1000, false, false),
    )?;
    let empty_blocks = !checked(
        "空候选闸门",
        a4af::should_attempt_swap(&req, client.state, 0, true, true),
    )?;
    let state_blocks = !checked(
        "候选状态闸门",
        a4af::should_attempt_swap(&req, a4af::TaskState::Downloading, 0, false, false),
    )?;

    let aggressive = a4af::is_aggressive(&req);
    let score = a4af::score_candidate(
        &client,
        Some(&task_a),
        &task_b,
        false,
        0,
        false,
        aggressive,
        0,
    );
    let chosen = checked(
        "SwapToRightFile 判定",
        a4af::swap_to_right_file(
            &client,
            Some(&task_a),
            false,
            &task_b,
            false,
            false,
            aggressive,
            0,
            0,
            false,
        ),
    )?;

    Ok(Json::obj(vec![
        ("request_reason", Json::s(format!("{:?}", req.reason))),
        ("aggressive", Json::b(aggressive)),
        ("attempt_swap", Json::b(attempt)),
        (
            "gates",
            Json::obj(vec![
                ("save_cpu_blocks", Json::b(save_cpu_blocks)),
                ("pending_reask_blocks", Json::b(reask_blocks)),
                ("no_other_file_blocks", Json::b(empty_blocks)),
                ("disallowed_state_blocks", Json::b(state_blocks)),
            ]),
        ),
        (
            "score",
            Json::obj(vec![
                ("candidate", Json::s(hex(&score.candidate))),
                ("is_nnp", Json::b(score.is_nnp)),
                ("has_room", Json::b(score.has_room)),
                ("current_overload", Json::b(score.current_overload)),
                ("swap_suspended", Json::b(score.swap_suspended)),
                ("higher_prio", Json::b(score.higher_prio)),
                ("source_request_allowed", Json::b(score.source_request_allowed)),
                ("reask_wait_ms", Json::n(score.reask_wait_ms as f64)),
            ]),
        ),
        ("swap_to_right_file", Json::b(chosen)),
        (
            "note",
            Json::s("本地构造 Source/Task/Client 调用源码判定函数；未接入真实连接状态机，未发包"),
        ),
    ]))
}

pub fn run_a4af(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => {
            let now = a4af_now(args)?;
            let link = opt(args, "--link").unwrap_or(DEFAULT_A4AF_LINK);
            Ok(module_json(
                "a4af",
                "P1-02",
                "check",
                vec![
                    (
                        "source",
                        Json::s("本地真实调用 parse_file_link 与 A4AF 判定函数；无 DNS、无网络连接"),
                    ),
                    ("parse_link", a4af_parse_link(link, now)?),
                    ("simulate", a4af_simulate()?),
                ],
            ))
        }
        Some("parse-link") => {
            let link = opt(args, "--link")
                .ok_or_else(|| "用法: coldrevive-ed2k compat a4af parse-link --link <ed2k://...> [--now YYYY-MM-DD]".to_string())?;
            let now = a4af_now(args)?;
            Ok(module_json(
                "a4af",
                "P1-02",
                "parse-link",
                vec![
                    (
                        "source",
                        Json::s("真实调用 parse_file_link 解析链接 source/hostname；不发起 DNS 解析"),
                    ),
                    ("parse_link", a4af_parse_link(link, now)?),
                ],
            ))
        }
        Some("simulate") => Ok(module_json(
            "a4af",
            "P1-02",
            "simulate",
            vec![
                (
                    "source",
                    Json::s("本地构造 Source/Task/Client 调用源码 A4AF 判定；未发包"),
                ),
                ("simulate", a4af_simulate()?),
            ],
        )),
        Some(other) => Err(format!(
            "未知 a4af 子命令 {other}；可用: parse-link --link <ed2k://...> [--now YYYY-MM-DD] | simulate | check"
        )),
    }
}

// ------------------------------------------------------------ P1-03 comments --

fn comments_rating_check() -> Result<Json, String> {
    let packed = comments::pack_rating(comments::FileRating::GOOD, 42);
    if packed != 0x2acc {
        return Err(format!("rating 打包 HIBYTE/LOBYTE 不符: 0x{packed:04x}"));
    }
    let (percent, rating) = comments::unpack_rating(packed);
    if percent != 42 || rating != comments::FileRating::GOOD {
        return Err("rating 解包字段与打包值不符".into());
    }
    let local = comments::pack_rating_local(comments::FileRating::EXCELLENT);
    if local != 0x00ff {
        return Err(format!("本地 StoreToFile rating 形式不符: 0x{local:04x}"));
    }
    let (local_percent, local_rating) = comments::unpack_rating(local);
    if local_percent != 0 || local_rating != comments::FileRating::EXCELLENT {
        return Err("本地 rating 解包字段不符".into());
    }
    if comments::FileRating::new(6).is_ok() {
        return Err("超出 0..=5 的 rating 未被模块拒绝".into());
    }
    Ok(Json::obj(vec![
        ("packed", Json::s(format!("0x{packed:04x}"))),
        ("packed_be_bytes", Json::s(hex(&packed.to_be_bytes()))),
        ("hibyte_percent", Json::n(percent as f64)),
        ("lobyte_average", Json::n((packed & 0x00ff) as f64)),
        ("unpacked_rating", Json::s(format!("{rating:?}"))),
        ("local_packed", Json::s(format!("0x{local:04x}"))),
        ("local_percent", Json::n(local_percent as f64)),
        ("invalid_rating_rejected", Json::b(true)),
        ("roundtrip_matched", Json::b(true)),
    ]))
}

fn comments_spam_check() -> Result<Json, String> {
    let below = comments::is_considered_spam(comments::SEARCH_SPAM_THRESHOLD - 1);
    let at = comments::is_considered_spam(comments::SEARCH_SPAM_THRESHOLD);
    if below || !at {
        return Err("spam threshold 边界判定与源码不符".into());
    }
    Ok(Json::obj(vec![
        (
            "threshold",
            Json::n(comments::SEARCH_SPAM_THRESHOLD as f64),
        ),
        ("score_below_threshold_is_spam", Json::b(below)),
        ("score_at_threshold_is_spam", Json::b(at)),
        (
            "hit_weights",
            Json::obj(vec![
                ("filehash", Json::n(comments::SPAM_FILEHASH_HIT as f64)),
                ("fullname", Json::n(comments::SPAM_FULLNAME_HIT as f64)),
                ("source", Json::n(comments::SPAM_SOURCE_HIT as f64)),
                ("heuristic_max", Json::n(comments::SPAM_HEURISTIC_MAXHIT as f64)),
            ]),
        ),
        (
            "note",
            Json::s("仅复现阈值与命中权重；有状态的 DoSpamRating 学习循环未复现"),
        ),
    ]))
}

fn comments_notes_check() -> Result<Json, String> {
    let target = [0x11u8; 16];
    let source = [0x22u8; 16];
    let notes = comments::NotesPublish {
        file_name: "notes-check.bin".into(),
        rating: comments::FileRating::GOOD,
        comment: comments::Comment::new("good mirror"),
        file_size: 4096,
    };
    let body = checked(
        "编码 STORENOTES payload",
        comments::encode_notes_publish_payload(target, source, &notes, true),
    )?;

    // 用模块公开的 tag 构造器按源码 pin 顺序拼出期望字节，对拍真实编码结果。
    let ordered_tags = [
        comments::KadTag::str_tag(comments::FT_FILENAME, &notes.file_name),
        comments::KadTag::uint_tag(comments::FT_FILERATING, notes.rating.get() as u64),
        comments::KadTag::str_tag(comments::FT_DESCRIPTION, notes.comment.as_str()),
        comments::KadTag::uint_tag(comments::FT_FILESIZE, notes.file_size),
    ];
    let mut expected = Vec::new();
    expected.extend_from_slice(&target);
    expected.extend_from_slice(&source);
    expected.push(ordered_tags.len() as u8);
    for tag in &ordered_tags {
        checked("编码期望 notes tag", tag.encode(&mut expected))?;
    }
    if body != expected {
        return Err("STORENOTES tag 顺序/字节与源码 pin 顺序不符".into());
    }

    let decoded = checked(
        "解码 STORENOTES payload",
        comments::decode_notes_publish_payload(&body),
    )?;
    if decoded.target != target
        || decoded.source != source
        || decoded.notes.file_name != notes.file_name
        || decoded.notes.rating != notes.rating
        || decoded.notes.comment.as_str() != notes.comment.as_str()
        || decoded.notes.file_size != notes.file_size
    {
        return Err("STORENOTES 往返字段不符".into());
    }

    let good = comments::KadNote {
        file_name: "notes-check.bin".into(),
        rating: Some(comments::FileRating::GOOD),
        description: Some(comments::Comment::new("nice mirror")),
        file_size: 4096,
        source_ip: None,
        source_tcp_port: None,
    };
    let fair = comments::KadNote {
        file_name: "notes-check.bin".into(),
        rating: Some(comments::FileRating::FAIR),
        description: None,
        file_size: 4096,
        source_ip: None,
        source_tcp_port: None,
    };
    let aggregated = comments::aggregate_notes(&[good.clone(), fair]);
    if aggregated.rated_count != 2 || aggregated.user_rating != comments::FileRating::GOOD {
        return Err("KAD notes 评分聚合与 ROUND 规则不符".into());
    }
    let kept = comments::aggregate_notes_search(&[], comments::FileRating::POOR);
    if kept.user_rating != comments::FileRating::POOR {
        return Err("搜索结果无 KAD rating 时未保留 server rating".into());
    }
    if comments::filter_note(&good, "nice").is_some() {
        return Err("comment filter 命中后 note 未被丢弃".into());
    }

    Ok(Json::obj(vec![
        (
            "opcode",
            Json::s(op_hex(comments::KADEMLIA2_PUBLISH_NOTES_REQ)),
        ),
        ("payload_len", Json::n(body.len() as f64)),
        ("tag_count", Json::n(ordered_tags.len() as f64)),
        (
            "tag_order",
            Json::arr(vec![
                Json::s("TAG_FILENAME"),
                Json::s("TAG_FILERATING"),
                Json::s("TAG_DESCRIPTION"),
                Json::s("TAG_FILESIZE"),
            ]),
        ),
        ("tag_order_matches_source", Json::b(true)),
        ("roundtrip_matched", Json::b(true)),
        ("has_comment", Json::b(aggregated.has_comment)),
        ("rated_count", Json::n(aggregated.rated_count as f64)),
        (
            "aggregated_rating",
            Json::s(format!("{:?}", aggregated.user_rating)),
        ),
        (
            "search_keeps_previous_rating",
            Json::s(format!("{:?}", kept.user_rating)),
        ),
        ("filter_discards_note", Json::b(true)),
    ]))
}

pub fn run_comments(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => Ok(module_json(
            "comments",
            "P1-03",
            "check",
            vec![
                (
                    "source",
                    Json::s("本地编解码/阈值/notes tag 顺序自检；未读取文件、未联系 KAD 节点"),
                ),
                ("rating", comments_rating_check()?),
                ("spam", comments_spam_check()?),
                ("notes", comments_notes_check()?),
            ],
        )),
        Some("notes") => {
            if let Some(path) = opt(args, "--file") {
                // comments 模块只暴露 tag/payload 级 API，没有文件级解析器。
                return Ok(module_json(
                    "comments",
                    "P1-03",
                    "notes",
                    vec![
                        (
                            "source",
                            Json::s("未读取文件：模块无文件级解析 API，仅记录该能力边界"),
                        ),
                        ("file", Json::s(path)),
                        ("unsupported", Json::b(true)),
                        (
                            "reason",
                            Json::s("comments 模块没有文件解析 API；不支持 notes --file，未做任何文件读取或 KAD 发布"),
                        ),
                    ],
                ));
            }
            Ok(module_json(
                "comments",
                "P1-03",
                "notes",
                vec![
                    (
                        "source",
                        Json::s("本地构造/解析 STORENOTES payload；未联系 KAD 节点"),
                    ),
                    ("notes", comments_notes_check()?),
                ],
            ))
        }
        Some(other) => Err(format!(
            "未知 comments 子命令 {other}；可用: check | notes [--file <path>（模块无文件 API，返回 unsupported）]"
        )),
    }
}

// --------------------------------------------------------- P1-05 kad-keyword --

/// CLI 侧的极简三段式表达式构造：模块本身只提供 ExprNode 编解码，不提供
/// 文本到树的解析器。NOT 按源码语义是二元 `left AND NOT right`。
fn kw_parse_expr(raw: &str) -> Result<kw::ExprNode, String> {
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    if tokens.len() != 3 {
        return Err(format!(
            "--expr 需要三段式（如 \"a AND b\"），实际为: {raw}"
        ));
    }
    let left = kw::ExprNode::String(tokens[0].to_lowercase());
    let right = kw::ExprNode::String(tokens[2].to_lowercase());
    match tokens[1].to_ascii_uppercase().as_str() {
        "AND" => Ok(kw::ExprNode::And(Box::new(left), Box::new(right))),
        "OR" => Ok(kw::ExprNode::Or(Box::new(left), Box::new(right))),
        "NOT" => Ok(kw::ExprNode::Not(Box::new(left), Box::new(right))),
        other => Err(format!("--expr 不支持的运算符 {other}；可用 AND/OR/NOT")),
    }
}

fn kw_expr_arg(args: &[String]) -> Result<Option<kw::ExprNode>, String> {
    match opt(args, "--expr") {
        Some(raw) => Ok(Some(kw_parse_expr(raw)?)),
        None => Ok(None),
    }
}

fn kw_term_arg(args: &[String]) -> String {
    opt(args, "--term").unwrap_or(DEFAULT_KW_TERM).to_string()
}

fn kw_check(term: &str, expression: Option<kw::ExprNode>) -> Result<Json, String> {
    let words = kw::get_words(term);
    if words.is_empty() {
        return Err("--term 经 GetWords 切词后为空（词长需 >=3 UTF-8 字节）".into());
    }
    let key = kw::keyword_hash(&words[0]);

    let expr_json = match &expression {
        Some(expr) => {
            let mut bytes = Vec::new();
            checked("编码表达式树", expr.encode(&mut bytes))?;
            let decoded = checked("解码表达式树", kw::ExprNode::decode(&bytes))?;
            if &decoded != expr {
                return Err("表达式树编解码往返不一致".into());
            }
            Json::obj(vec![
                ("tree", Json::s(format!("{expr:?}"))),
                ("wire_len", Json::n(bytes.len() as f64)),
                ("roundtrip_matched", Json::b(true)),
                (
                    "note",
                    Json::s("CLI 只构造二元 AND/OR/NOT 三段式；NOT = left AND NOT right，按源码语义"),
                ),
            ])
        }
        None => Json::obj(vec![
            ("tree", Json::s("none")),
            ("restrictive", Json::b(false)),
        ]),
    };

    let mut file = kw::FileMeta {
        file_name: format!("{}-sample.bin", words[0]),
        file_size: 4096,
        sources: 2,
        aich_hash: None,
        file_type: String::new(),
        media: kw::MediaMeta::default(),
        tags: Vec::new(),
    };
    let tags = checked("构造 keyword publish tags", file.publish_tags(kw::KAD_VERSION_6_49A_BETA))?;
    let tag_ids: Vec<Json> = tags
        .iter()
        .map(|t| Json::s(op_hex(t.name_id().unwrap_or(0))))
        .collect();
    let mut tag_bytes = Vec::new();
    checked(
        "编码 keyword publish tags",
        kw::write_tag_list(&mut tag_bytes, &tags),
    )?;
    let parsed_tags = checked(
        "解析 keyword publish tags",
        kw::parse_tag_list(&tag_bytes),
    )?;
    let parsed_tag_ids: Vec<Json> = parsed_tags
        .iter()
        .map(|t| Json::s(op_hex(t.name_id().unwrap_or(0))))
        .collect();
    if tag_ids != parsed_tag_ids {
        return Err("keyword publish tag 顺序往返不一致".into());
    }

    let entry = kw::KeywordPublishEntry {
        file_id: kw::KadId::new([0x33u8; 16]),
        tags,
    };
    let publish_body = checked(
        "构造 0x43",
        kw::KeywordPublishPacket::build(key, &[entry.clone()]),
    )?;
    let publish_frame = checked(
        "封装 0x43 帧",
        kw::frame(kw::KADEMLIA2_PUBLISH_KEY_REQ, &publish_body),
    )?;
    let (publish_op, publish_payload) = checked("剥离 KAD 帧头", kw::strip_frame(&publish_frame))?;
    if publish_op != kw::KADEMLIA2_PUBLISH_KEY_REQ || publish_payload != publish_body.as_slice() {
        return Err("0x43 帧头/载荷不符".into());
    }
    let parsed_publish = checked(
        "解析 0x43",
        kw::KeywordPublishPacket::parse(publish_payload),
    )?;
    if parsed_publish.key != key
        || parsed_publish.entries.len() != 1
        || parsed_publish.entries[0].file_id != entry.file_id
    {
        return Err("0x43 往返字段不符".into());
    }
    let publish_json = Json::obj(vec![
        (
            "opcode",
            Json::s(op_hex(kw::KADEMLIA2_PUBLISH_KEY_REQ)),
        ),
        ("frame_len", Json::n(publish_frame.len() as f64)),
        ("body_len", Json::n(publish_body.len() as f64)),
        ("tag_order", Json::arr(tag_ids)),
        ("roundtrip_matched", Json::b(true)),
    ]);

    let request = kw::KeywordSearchRequest {
        key,
        start_position: 0,
        expression: expression.clone(),
    };
    let search_body = checked(
        "构造 0x33",
        request.build(kw::KAD_VERSION_6_49A_BETA),
    )?;
    let search_frame = checked(
        "封装 0x33 帧",
        kw::frame(kw::KADEMLIA2_SEARCH_KEY_REQ, &search_body),
    )?;
    let (search_op, search_payload) = checked("剥离 0x33 帧头", kw::strip_frame(&search_frame))?;
    let parsed_request = checked(
        "解析 0x33",
        kw::KeywordSearchRequest::parse(search_payload, kw::KAD_VERSION_6_49A_BETA),
    )?;
    if search_op != kw::KADEMLIA2_SEARCH_KEY_REQ
        || parsed_request.key != key
        || parsed_request.expression != expression
    {
        return Err("0x33 往返字段或表达式树不符".into());
    }
    let restrictive = search_body.len() >= 18
        && (u16::from_le_bytes([search_body[16], search_body[17]]) & 0x8000) != 0;
    let search_json = Json::obj(vec![
        (
            "opcode",
            Json::s(op_hex(kw::KADEMLIA2_SEARCH_KEY_REQ)),
        ),
        ("body_len", Json::n(search_body.len() as f64)),
        ("restrictive_flag", Json::b(restrictive)),
        ("start_position", Json::n(parsed_request.start_position as f64)),
        ("roundtrip_matched", Json::b(true)),
    ]);

    let source_id = kw::KadId::new([0x44u8; 16]);
    let mut answers = Vec::new();
    for i in 0..8u8 {
        file.file_name = format!("{}-{i:02}.bin", words.join("-"));
        file.file_size = 4096 + i as u64;
        answers.push(kw::KeywordAnswer {
            file_id: kw::KadId::new([0x50 + i; 16]),
            file: file.clone(),
            trust: if i == 0 { 1.0 } else { 0.0 },
            publish_info: None,
            availability: 2,
        });
    }
    let result_body = checked(
        "构造 0x3B",
        kw::KeywordSearchResult::build(source_id, key, &answers),
    )?;
    let parsed_result = checked("解析 0x3B", kw::KeywordSearchResult::parse(&result_body))?;
    if parsed_result.source != source_id
        || parsed_result.key != key
        || parsed_result.answers.len() != answers.len()
    {
        return Err("0x3B 往返字段不符".into());
    }
    let matched = kw::filter_keyword_answers(&answers, &words, expression.as_ref(), kw::MAX_SEARCH_RESULTS);
    if matched.is_empty() {
        return Err("本地构造的结果未通过源码结果过滤".into());
    }
    let fragments = checked(
        "切分 0x3B 分片",
        kw::KeywordSearchResult::build_fragments(
            source_id,
            key,
            &answers,
            160,
            kw::KAD_VERSION_6_49A_BETA,
        ),
    )?;
    let mut fragment_lens = Vec::new();
    for fragment in &fragments {
        if fragment.len() > 160 {
            return Err("0x3B 分片超出 max_fragment".into());
        }
        let decoded = checked("解析 0x3B 分片", kw::KeywordSearchResult::parse(fragment))?;
        if decoded.answers.is_empty() {
            return Err("0x3B 分片没有结果".into());
        }
        fragment_lens.push(fragment.len() as f64);
    }
    let results_json = Json::obj(vec![
        (
            "opcode",
            Json::s(op_hex(kw::KADEMLIA2_SEARCH_RES)),
        ),
        ("body_len", Json::n(result_body.len() as f64)),
        ("answer_count", Json::n(answers.len() as f64)),
        ("matched_count", Json::n(matched.len() as f64)),
        ("fragment_count", Json::n(fragments.len() as f64)),
        ("fragment_lengths", Json::arr(fragment_lens.into_iter().map(Json::n).collect())),
        ("roundtrip_matched", Json::b(true)),
    ]);

    let note = kw::Note {
        file_name: format!("{}-sample.bin", words[0]),
        rating: Some(4),
        description: Some("good mirror".into()),
        file_size: 4096,
        source_ip: None,
        source_port: None,
    };
    let notes_body = checked(
        "构造 0x45 notes",
        kw::build_notes_publish(key, source_id, &note, kw::KAD_VERSION_6_49A_BETA),
    )?;
    let (note_target, note_publisher, decoded_note) = checked(
        "解析 0x45 notes",
        kw::parse_notes_publish(&notes_body),
    )?;
    if note_target != key
        || note_publisher != source_id
        || decoded_note.file_name != note.file_name
        || decoded_note.rating != note.rating
        || decoded_note.file_size != note.file_size
    {
        return Err("0x45 notes 往返字段不符".into());
    }
    let notes_json = Json::obj(vec![
        (
            "opcode",
            Json::s(op_hex(kw::KADEMLIA2_PUBLISH_NOTES_REQ)),
        ),
        ("payload_len", Json::n(notes_body.len() as f64)),
        (
            "tag_order",
            Json::arr(vec![
                Json::s("TAG_FILENAME"),
                Json::s("TAG_FILERATING"),
                Json::s("TAG_DESCRIPTION"),
                Json::s("TAG_FILESIZE"),
            ]),
        ),
        ("roundtrip_matched", Json::b(true)),
    ]);

    let our_ip = 0x0a00_0001u32;
    let udp_key = kw::UdpKey::new(0x1234abcd, our_ip);
    if udp_key.key_value(our_ip) != 0x1234abcd || udp_key.key_value(0x0a00_0002) != 0 {
        return Err("UDP key 的 IP 绑定规则不符".into());
    }
    let udp_key_json = Json::obj(vec![
        (
            "required_for_kad6",
            Json::b(kw::UdpKey::required_for_version(kw::KAD_VERSION_6_49A_BETA)),
        ),
        (
            "supported_for_kad2",
            Json::b(kw::UdpKey::supported_for_version(kw::KAD_VERSION_2_47A)),
        ),
        ("ip_mismatch_yields_zero", Json::b(true)),
        (
            "note",
            Json::s("仅本地键选择规则自检；模块无 UDP socket API，未发包"),
        ),
    ]);

    Ok(module_json(
        "kad-keyword",
        "P1-05",
        "check",
        vec![
            (
                "source",
                Json::s("本地真实调用 GetWords/表达式树/publish/search/results/notes 编解码；无 UDP 发包"),
            ),
            ("term", Json::s(term)),
            ("words", Json::arr(words.iter().cloned().map(Json::s).collect())),
            ("key", Json::s(key.to_hex())),
            ("expression", expr_json),
            ("publish", publish_json),
            ("search", search_json),
            ("results", results_json),
            ("notes", notes_json),
            ("udp_key", udp_key_json),
        ],
    ))
}

fn kw_probe(args: &[String]) -> Result<Json, String> {
    let raw = opt(args, "--bootstrap")
        .ok_or_else(|| "用法: coldrevive-ed2k compat kad-keyword probe --bootstrap ip:port --term <词> [--public]".to_string())?;
    let (ip, port) = parse_endpoint(raw, "--bootstrap")?;
    gate_public(ip, args)?;
    let term = kw_term_arg(args);
    Ok(module_json(
        "kad-keyword",
        "P1-05",
        "probe",
        vec![
            (
                "source",
                Json::s("能力边界探测；模块只提供帧构造/解析，无 socket API，未发包"),
            ),
            ("bootstrap", Json::s(raw)),
            ("bootstrap_port", Json::n(port as f64)),
            ("term", Json::s(term)),
            ("public_target", Json::b(!is_local(ip))),
            ("explicit_public_flag", Json::b(has(args, "--public"))),
            ("unsupported", Json::b(true)),
            ("packets_sent", Json::b(false)),
            (
                "reason",
                Json::s("kad_keyword 模块没有 UDP socket API；probe 不发包，请用 check 做本地编解码自检"),
            ),
        ],
    ))
}

pub fn run_kad_keyword(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => kw_check(&kw_term_arg(args), kw_expr_arg(args)?),
        Some("probe") => kw_probe(args),
        Some(other) => Err(format!(
            "未知 kad-keyword 子命令 {other}；可用: check [--term <词>] [--expr \"a AND b\"] | probe --bootstrap ip:port [--public]（无 socket API，不发包）"
        )),
    }
}

// ------------------------------------------------------ P1-06 declared-unused --

fn du_domain(args: &[String]) -> Result<du::Domain, String> {
    match opt(args, "--domain").unwrap_or("server").to_ascii_lowercase().as_str() {
        "server" | "ed2k-server-udp" => Ok(du::Domain::Ed2kServerUdp),
        "client" | "ed2k-client-tcp" => Ok(du::Domain::Ed2kClientTcp),
        "kad" | "kademlia-udp" => Ok(du::Domain::KademliaUdp),
        other => Err(format!("未知 --domain {other}；可用: server | client | kad")),
    }
}

fn du_table(domain: du::Domain) -> &'static [du::OpcodeEntry] {
    match domain {
        du::Domain::Ed2kServerUdp => du::DECLARED_UNUSED_SERVER_UDP,
        du::Domain::KademliaUdp => du::KAD1_IGNORED_INBOUND,
        du::Domain::Ed2kClientTcp => du::CLIENT_DOMAIN_COLLISIONS,
    }
}

fn du_usage_str(usage: du::Usage) -> &'static str {
    match usage {
        du::Usage::DeclaredUnused => "DeclaredUnused",
        du::Usage::SendOnlyInboundIgnored => "SendOnlyInboundIgnored",
        du::Usage::InUse => "InUse",
        du::Usage::Unknown => "Unknown",
    }
}

fn du_action_str(action: du::PolicyAction) -> &'static str {
    match action {
        du::PolicyAction::Ignore => "Ignore",
        du::PolicyAction::OutOfScope => "OutOfScope",
        du::PolicyAction::Unknown => "Unknown",
    }
}

fn du_entry_json(entry: &du::OpcodeEntry) -> Json {
    Json::obj(vec![
        ("name", Json::s(entry.name)),
        ("opcode", Json::s(op_hex(entry.opcode))),
        ("domain", Json::s(format!("{:?}", entry.domain))),
        ("usage", Json::s(du_usage_str(entry.usage))),
        ("source", Json::s(entry.source)),
        (
            "inbound_action",
            Json::s(du_action_str(du::handle_incoming_in(entry.domain, entry.opcode))),
        ),
    ])
}

fn du_policy(args: &[String]) -> Result<Json, String> {
    let domain = du_domain(args)?;
    match opt(args, "--opcode") {
        Some(raw) => {
            let opcode = parse_u8(raw)?;
            let entry = du::entry(domain, opcode);
            let usage = du::classify(domain, opcode);
            let action = du::handle_incoming_in(domain, opcode);
            let mut extra = vec![
                ("source", Json::s("真实查询 declared_unused 模块的领域策略表；不解析 payload、不生成响应")),
                ("domain", Json::s(format!("{domain:?}"))),
                ("opcode", Json::s(op_hex(opcode))),
                ("entry", entry.map(du_entry_json).unwrap_or(Json::obj(vec![]))),
                ("usage", Json::s(du_usage_str(usage))),
                ("inbound_action", Json::s(du_action_str(action))),
                ("reply_payload_possible", Json::b(false)),
            ];
            if domain == du::Domain::Ed2kServerUdp {
                extra.push((
                    "client_domain_conflict",
                    Json::obj(vec![
                        (
                            "client_tcp_usage",
                            Json::s(du_usage_str(du::classify(du::Domain::Ed2kClientTcp, opcode))),
                        ),
                        (
                            "client_tcp_action",
                            Json::s(du_action_str(du::handle_incoming_in(
                                du::Domain::Ed2kClientTcp,
                                opcode,
                            ))),
                        ),
                        (
                            "note",
                            Json::s("同一字节在 client TCP 域可能是在用操作码；本模块只给出 InUse/OutOfScope，不擅自扩展语义"),
                        ),
                    ]),
                ));
            }
            Ok(module_json("declared-unused", "P1-06", "lookup", extra))
        }
        None => {
            let table = du_table(domain);
            let entries: Vec<Json> = table.iter().map(du_entry_json).collect();
            let declared: Vec<Json> = table
                .iter()
                .filter(|e| e.usage == du::Usage::DeclaredUnused)
                .map(du_entry_json)
                .collect();
            let send_only: Vec<Json> = table
                .iter()
                .filter(|e| e.usage == du::Usage::SendOnlyInboundIgnored)
                .map(du_entry_json)
                .collect();
            let live: Vec<Json> = table
                .iter()
                .filter(|e| e.usage == du::Usage::InUse)
                .map(du_entry_json)
                .collect();

            // 同字节跨领域复用的分类冲突（仅 server UDP 域存在该表项集合）。
            let conflicts: Vec<Json> = du::DECLARED_UNUSED_SERVER_UDP
                .iter()
                .filter(|_| domain == du::Domain::Ed2kServerUdp)
                .map(|e| {
                    Json::obj(vec![
                        ("opcode", Json::s(op_hex(e.opcode))),
                        (
                            "server_udp_usage",
                            Json::s(du_usage_str(du::classify(
                                du::Domain::Ed2kServerUdp,
                                e.opcode,
                            ))),
                        ),
                        (
                            "client_tcp_usage",
                            Json::s(du_usage_str(du::classify(
                                du::Domain::Ed2kClientTcp,
                                e.opcode,
                            ))),
                        ),
                        (
                            "client_tcp_action",
                            Json::s(du_action_str(du::handle_incoming_in(
                                du::Domain::Ed2kClientTcp,
                                e.opcode,
                            ))),
                        ),
                        ("byte_reused_in_client_tcp", Json::b(true)),
                    ])
                })
                .collect();

            let unknown_opcode = du::classify(domain, 0x7f);
            let unknown_action = du::handle_incoming_in(domain, 0x7f);
            Ok(module_json(
                "declared-unused",
                "P1-06",
                "policy",
                vec![
                    (
                        "source",
                        Json::s("真实枚举模块策略表并按领域分类；不解析 payload、不生成响应、不修改语义"),
                    ),
                    ("domain", Json::s(format!("{domain:?}"))),
                    ("entry_count", Json::n(table.len() as f64)),
                    ("declared_unused_count", Json::n(declared.len() as f64)),
                    ("send_only_count", Json::n(send_only.len() as f64)),
                    ("live_count", Json::n(live.len() as f64)),
                    ("entries", Json::arr(entries)),
                    ("declared_unused", Json::arr(declared)),
                    ("send_only_inbound_ignored", Json::arr(send_only)),
                    ("live", Json::arr(live)),
                    ("domain_conflict", Json::arr(conflicts)),
                    (
                        "unknown_example",
                        Json::obj(vec![
                            ("opcode", Json::s("0x7f")),
                            ("usage", Json::s(du_usage_str(unknown_opcode))),
                            ("inbound_action", Json::s(du_action_str(unknown_action))),
                        ]),
                    ),
                    ("reply_payload_possible", Json::b(false)),
                    (
                        "policy_note",
                        Json::s("Ignore=静默丢弃非错误；Unknown 表示本域未声明；client TCP 域一律 OutOfScope，不扩展操作码语义"),
                    ),
                ],
            ))
        }
    }
}

pub fn run_declared_unused(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("policy") => du_policy(args),
        Some(other) => Err(format!(
            "未知 declared-unused 子命令 {other}；可用: policy [--domain server|client|kad] [--opcode 0xNN]"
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
        field(json, key)
            .as_bool()
            .unwrap_or_else(|| panic!("字段 {key} 不是布尔值"))
    }

    #[test]
    fn a4af_parse_link_reports_real_fields_without_pass_evidence() {
        let link = "ed2k://|file|test.bin|1000|00112233445566778899aabbccddeeff|/|sources,1.2.3.4:4662,host.example:4662,bad-source,1.2.3.5:0|/";
        let out = run_a4af(&["parse-link".into(), "--link".into(), link.into()]).unwrap();
        assert_eq!(field(&out, "module").as_str(), Some("a4af"));
        assert_eq!(field(&out, "gap_id").as_str(), Some("P1-02"));
        assert_eq!(field(&out, "mode").as_str(), Some("parse-link"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        let parsed = field(&out, "parse_link");
        assert_eq!(field(parsed, "file_id").as_str(), Some("00112233445566778899aabbccddeeff"));
        assert_eq!(field(parsed, "size").as_i64(), Some(1000));
        assert_eq!(field(parsed, "invalid_sources").as_i64(), Some(2));
        assert_eq!(field(parsed, "ip_sources").as_arr().unwrap().len(), 1);
        assert_eq!(field(parsed, "hostname_sources").as_arr().unwrap().len(), 1);
    }

    #[test]
    fn a4af_simulate_exposes_swap_gates_without_pass_evidence() {
        let out = run_a4af(&["simulate".into()]).unwrap();
        assert!(!flag(&out, "evidence_valid_for_pass"));
        let sim = field(&out, "simulate");
        assert!(flag(sim, "attempt_swap"));
        let gates = field(sim, "gates");
        assert!(flag(gates, "save_cpu_blocks"));
        assert!(flag(gates, "pending_reask_blocks"));
        assert!(flag(field(sim, "score"), "higher_prio"));
    }

    #[test]
    fn comments_check_covers_rating_spam_and_notes_order() {
        let out = run_comments(&["check".into()]).unwrap();
        assert_eq!(field(&out, "module").as_str(), Some("comments"));
        assert_eq!(field(&out, "gap_id").as_str(), Some("P1-03"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        assert_eq!(field(field(&out, "rating"), "packed").as_str(), Some("0x2acc"));
        assert_eq!(field(field(&out, "spam"), "threshold").as_i64(), Some(60));
        let notes = field(&out, "notes");
        assert_eq!(field(notes, "tag_count").as_i64(), Some(4));
        assert_eq!(field(notes, "tag_order").as_arr().unwrap().len(), 4);
    }

    #[test]
    fn comments_notes_file_is_explicitly_unsupported() {
        let out = run_comments(&["notes".into(), "--file".into(), "notes.dat".into()]).unwrap();
        assert_eq!(field(&out, "mode").as_str(), Some("notes"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        assert!(flag(&out, "unsupported"));
    }

    #[test]
    fn kad_keyword_check_covers_words_tree_publish_search_and_results() {
        let out = run_kad_keyword(&[
            "check".into(),
            "--term".into(),
            "emule keyword sample".into(),
            "--expr".into(),
            "emule AND keyword".into(),
        ])
        .unwrap();
        assert_eq!(field(&out, "module").as_str(), Some("kad-keyword"));
        assert_eq!(field(&out, "gap_id").as_str(), Some("P1-05"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        assert_eq!(field(&out, "words").as_arr().unwrap().len(), 3);
        assert_eq!(field(&out, "key").as_str().unwrap().len(), 32);
        assert!(flag(field(&out, "expression"), "roundtrip_matched"));
        assert_eq!(field(field(&out, "publish"), "opcode").as_str(), Some("0x43"));
        assert_eq!(field(field(&out, "search"), "opcode").as_str(), Some("0x33"));
        assert_eq!(field(field(&out, "results"), "answer_count").as_i64(), Some(8));
        assert_eq!(field(field(&out, "notes"), "opcode").as_str(), Some("0x45"));
    }

    #[test]
    fn kad_keyword_probe_requires_public_for_non_local_target() {
        let err = run_kad_keyword(&[
            "probe".into(),
            "--bootstrap".into(),
            "8.8.8.8:4662".into(),
            "--term".into(),
            "emule".into(),
        ])
        .unwrap_err();
        assert!(err.contains("--public"), "unexpected error: {err}");
    }

    #[test]
    fn declared_unused_policy_classifies_kad_and_server_tables() {
        let kad = run_declared_unused(&["policy".into(), "--domain".into(), "kad".into()]).unwrap();
        assert_eq!(field(&kad, "module").as_str(), Some("declared-unused"));
        assert_eq!(field(&kad, "gap_id").as_str(), Some("P1-06"));
        assert!(!flag(&kad, "evidence_valid_for_pass"));
        assert_eq!(field(&kad, "declared_unused_count").as_i64(), Some(8));
        assert_eq!(field(&kad, "send_only_count").as_i64(), Some(3));
        assert_eq!(field(&kad, "live_count").as_i64(), Some(0));

        let server = run_declared_unused(&["policy".into()]).unwrap();
        assert_eq!(field(&server, "entry_count").as_i64(), Some(5));
        assert_eq!(field(&server, "domain_conflict").as_arr().unwrap().len(), 5);
        assert!(!flag(&server, "reply_payload_possible"));
    }

    #[test]
    fn declared_unused_lookup_keeps_client_domain_out_of_scope() {
        let out = run_declared_unused(&[
            "policy".into(),
            "--domain".into(),
            "client".into(),
            "--opcode".into(),
            "0x9c".into(),
        ])
        .unwrap();
        assert_eq!(field(&out, "mode").as_str(), Some("lookup"));
        assert!(!flag(&out, "evidence_valid_for_pass"));
        assert_eq!(field(&out, "usage").as_str(), Some("InUse"));
        assert_eq!(field(&out, "inbound_action").as_str(), Some("OutOfScope"));
    }
}
