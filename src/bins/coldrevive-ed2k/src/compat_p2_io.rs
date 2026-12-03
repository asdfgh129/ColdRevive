//! P2 本地 IO 类源码 pin 模块的 CLI 适配器：partmet / categories /
//! preview / batch-import / corrupted。
//!
//! - 默认或 `check` 模式完全离线，只调用 `cr-ed2k` 公开实现做编解码 /
//!   状态机自检，输出真实构造帧长度与解析到的字段。
//! - `inspect` / `load` / `verify` / `import` 只在用户显式给出路径时做真实
//!   本地读取；需要写文件的命令强制要求 `--out`，且默认不覆盖已存在文件，
//!   只有显式 `--force` 才覆盖。
//! - 所有输出经 `module_json` 统一带 `evidence_valid_for_pass=false`：
//!   只记录真实观测与本地诊断，不判 pass、不报可达率、不外推公网普遍可用。
//! - 模块边界见 `docs/06-plan/ED2K-EMULE-GAP-CHECKLIST-2026-12-03.md` §P2。
//! - 本适配器不发包、不启动外部程序、不隐式下载、`check` 无文件副作用。

use crate::compat::{has, module_json, opt};
use cr_core::Json;
use cr_ed2k::{batch_import as bi, categories as cats, corrupted as corr, partmet as pm, preview as pv};
use std::fmt;
use std::fs;
use std::io::Write as IoWrite;
use std::path::Path;

// ---------------------------------------------------------------- helpers --

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn checked<T, E: fmt::Display>(label: &str, result: Result<T, E>) -> Result<T, String> {
    result.map_err(|e| format!("{label}: {e}"))
}

fn expect_rejected<T, E: fmt::Display>(label: &str, result: Result<T, E>) -> Result<String, String> {
    match result {
        Err(e) => Ok(e.to_string()),
        Ok(_) => Err(format!("{label}: 非法输入未被模块拒绝")),
    }
}

/// 收集重复出现的选项（例如多个 `--link`）。`opt` 只能取第一个。
fn opts<'a>(args: &'a [String], key: &str) -> Vec<&'a str> {
    args.iter()
        .enumerate()
        .filter_map(|(i, arg)| {
            if arg == key {
                args.get(i + 1).map(String::as_str)
            } else {
                None
            }
        })
        .collect()
}

fn required<'a>(args: &'a [String], key: &str, usage: &str) -> Result<&'a str, String> {
    opt(args, key).ok_or_else(|| usage.to_string())
}

fn parse_hex<const N: usize>(raw: &str, label: &str) -> Result<[u8; N], String> {
    if raw.len() != N * 2 {
        return Err(format!("{label} 必须是 {} 位十六进制: {raw}", N * 2));
    }
    let mut out = [0u8; N];
    for (i, chunk) in raw.as_bytes().chunks(2).enumerate() {
        let pair = std::str::from_utf8(chunk)
            .map_err(|_| format!("{label} 不是十六进制文本: {raw}"))?;
        if !pair.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("{label} 不是十六进制文本: {raw}"));
        }
        out[i] = u8::from_str_radix(pair, 16)
            .map_err(|e| format!("{label} 解析失败: {e}"))?;
    }
    Ok(out)
}

fn parse_u64_arg(args: &[String], key: &str, default: u64) -> Result<u64, String> {
    match opt(args, key) {
        None => Ok(default),
        Some(raw) => raw
            .parse::<u64>()
            .map_err(|e| format!("{key} 需要非负整数: {raw} ({e})")),
    }
}

fn parse_u32_arg(args: &[String], key: &str, default: u32) -> Result<u32, String> {
    match opt(args, key) {
        None => Ok(default),
        Some(raw) => raw
            .parse::<u32>()
            .map_err(|e| format!("{key} 需要 0..=4294967295 的整数: {raw} ({e})")),
    }
}

fn parse_u8_arg(args: &[String], key: &str, default: u8) -> Result<u8, String> {
    match opt(args, key) {
        None => Ok(default),
        Some(raw) => raw
            .parse::<u8>()
            .map_err(|e| format!("{key} 需要 0..=255 的整数: {raw} ({e})")),
    }
}

/// 写用户显式指定的输出文件。默认 `create_new`，已存在时要求 `--force`。
fn write_new(path: &str, bytes: &[u8], force: bool) -> Result<(), String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true);
    if force {
        options.truncate(true);
    } else {
        options.create_new(true);
    }
    let mut file = options.open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            format!("输出文件已存在: {path}；如需覆盖请显式传 --force")
        } else {
            format!("写入 {path} 失败: {e}")
        }
    })?;
    file.write_all(bytes)
        .map_err(|e| format!("写入 {path} 失败: {e}"))
}

fn opt_index(value: Option<usize>) -> Json {
    match value {
        Some(i) => Json::n(i as f64),
        None => Json::Null,
    }
}

fn hex_opt(value: Option<&Vec<u8>>) -> Json {
    match value {
        Some(bytes) => Json::s(hex(bytes)),
        None => Json::Null,
    }
}

fn header_kind_name(kind: pm::HeaderKind) -> &'static str {
    match kind {
        pm::HeaderKind::Default => "default",
        pm::HeaderKind::SplitHashset => "split-hashset",
        pm::HeaderKind::SplitDateHash => "split-date-hash",
    }
}

fn minimal_png() -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    png.extend_from_slice(&0u32.to_be_bytes());
    png.extend_from_slice(b"IEND");
    png.extend_from_slice(&0u32.to_be_bytes());
    png
}

// ------------------------------------------------------------- P2-01 partmet --

fn partmet_check() -> Result<Json, String> {
    let hash = [0x42u8; 16];
    let small = checked(
        "构造默认 part.met",
        pm::PartMet::new("sample.bin", 1024, hash),
    )?;
    let small_bytes = checked("序列化默认 part.met", small.to_bytes())?;
    let parsed_small = checked("解析默认 part.met", pm::parse_part_met(&small_bytes))?;
    let roundtrip_identical = checked("重新序列化默认 part.met", parsed_small.to_bytes())? == small_bytes;

    let large_size = pm::OLD_MAX_EMULE_FILE_SIZE + 1;
    let large = checked(
        "构造 large-file part.met",
        pm::PartMet::new("large.bin", large_size, hash),
    )?;
    let large_bytes = checked("序列化 large-file part.met", large.to_bytes())?;
    let parsed_large = checked("解析 large-file part.met", pm::parse_part_met(&large_bytes))?;
    let size_tag = parsed_large
        .find_tag(pm::FT_FILESIZE)
        .ok_or("large-file part.met 缺少 FT_FILESIZE tag")?;
    let size_tag_uint64 =
        size_tag.type_id == pm::TAGTYPE_UINT64 && size_tag.value.as_int64() == Some(large_size);
    if parsed_large.version != pm::PARTFILE_VERSION_LARGEFILE || !size_tag_uint64 {
        return Err("large-file 版本字节或 64-bit size tag 与源码不符".into());
    }

    let mut split_hashset = small.clone();
    split_hashset.version = pm::PARTFILE_SPLITTEDVERSION;
    split_hashset.header_kind = pm::HeaderKind::SplitHashset;
    let split_hashset_bytes = checked("序列化 0xe1 split-hashset", split_hashset.to_bytes())?;
    let parsed_split_hashset = checked(
        "解析 0xe1 split-hashset",
        pm::parse_part_met(&split_hashset_bytes),
    )?;

    let mut split_date = small.clone();
    split_date.version = pm::PARTFILE_SPLITTEDVERSION;
    split_date.header_kind = pm::HeaderKind::SplitDateHash;
    split_date.header_pad = 1;
    split_date.last_modified_utc = 1_700_000_000;
    let split_date_bytes = checked("序列化 0xe1 split-date-hash", split_date.to_bytes())?;
    let parsed_split_date = checked(
        "解析 0xe1 split-date-hash",
        pm::parse_part_met(&split_date_bytes),
    )?;

    let mut unknown = small.clone();
    unknown.tags.push(pm::Tag {
        type_id: 0x7f,
        name: pm::TagName::Numeric(0x60),
        value: pm::TagValue::Raw(vec![0x01]),
        compact_name: false,
    });
    let unknown_bytes = checked("序列化未知 tag 类型", unknown.to_bytes())?;
    let unknown_error = expect_rejected(
        "未知 tag 类型",
        pm::parse_part_met(&unknown_bytes),
    )?;

    let gaps = parsed_small.gaps();
    let first_gap = gaps.first().map(|gap| {
        Json::obj(vec![
            ("start", Json::n(gap.start as f64)),
            ("end", Json::n(gap.end as f64)),
        ])
    }).unwrap_or(Json::Null);

    Ok(module_json(
        "partmet",
        "P2-01",
        "check",
        vec![
            (
                "source",
                Json::s("本地源码 pin 编解码自检：三种版本头 / gap tag / 未知 tag / 64-bit size；未读写用户文件、未与真 eMule part.met 交换"),
            ),
            ("default_version", Json::s(format!("0x{:02x}", small.version))),
            ("large_version", Json::s(format!("0x{:02x}", large.version))),
            ("split_version", Json::s(format!("0x{:02x}", pm::PARTFILE_SPLITTEDVERSION))),
            ("default_header", Json::s(header_kind_name(parsed_small.header_kind))),
            (
                "split_hashset_header",
                Json::s(header_kind_name(parsed_split_hashset.header_kind)),
            ),
            (
                "split_date_hash_header",
                Json::s(header_kind_name(parsed_split_date.header_kind)),
            ),
            ("default_bytes", Json::n(small_bytes.len() as f64)),
            ("default_roundtrip_identical", Json::b(roundtrip_identical)),
            ("gap_count", Json::n(gaps.len() as f64)),
            ("first_gap", first_gap),
            ("large_file", Json::b(parsed_large.is_large_file())),
            ("large_size", Json::n(large_size as f64)),
            ("large_size_tag_uint64", Json::b(size_tag_uint64)),
            ("unknown_tag_rejected", Json::b(true)),
            ("unknown_tag_error", Json::s(unknown_error)),
            (
                "constants",
                Json::obj(vec![
                    ("partsize", Json::n(pm::PARTSIZE as f64)),
                    ("old_max_file_size", Json::n(pm::OLD_MAX_EMULE_FILE_SIZE as f64)),
                    ("max_file_size", Json::n(pm::MAX_EMULE_FILE_SIZE as f64)),
                ]),
            ),
        ],
    ))
}

fn partmet_inspect(args: &[String]) -> Result<Json, String> {
    let usage = "用法: coldrevive-ed2k compat partmet inspect --file <path>";
    let path = required(args, "--file", usage)?;
    let bytes = fs::read(path).map_err(|e| format!("读取 {path} 失败: {e}"))?;
    let met = checked("解析 part.met", pm::parse_part_met(&bytes))?;
    let gaps: Vec<Json> = met
        .gaps()
        .iter()
        .map(|gap| {
            Json::obj(vec![
                ("start", Json::n(gap.start as f64)),
                ("end", Json::n(gap.end as f64)),
            ])
        })
        .collect();
    let file_name = met.filename_bytes().unwrap_or(&[]);
    let tag_ids: Vec<Json> = met
        .tags
        .iter()
        .take(64)
        .map(|tag| match tag.numeric_id() {
            Some(id) => Json::s(format!("0x{id:02x}")),
            None => Json::s("named"),
        })
        .collect();
    Ok(module_json(
        "partmet",
        "P2-01",
        "inspect",
        vec![
            (
                "source",
                Json::s("真实读取用户给出的 part.met 字节并按源码格式解析；只读、未改文件"),
            ),
            ("file", Json::s(path)),
            ("file_len", Json::n(bytes.len() as f64)),
            ("version", Json::s(format!("0x{:02x}", met.version))),
            ("header_kind", Json::s(header_kind_name(met.header_kind))),
            ("header_pad", Json::n(met.header_pad as f64)),
            ("last_modified_utc", Json::n(met.last_modified_utc as f64)),
            ("file_hash", Json::s(hex(&met.file_hash))),
            ("part_hash_count", Json::n(met.part_hashes.len() as f64)),
            ("tag_count", Json::n(met.tags.len() as f64)),
            ("tag_ids_first_64", Json::arr(tag_ids)),
            ("trailing_len", Json::n(met.trailing.len() as f64)),
            ("file_size", Json::n(met.file_size() as f64)),
            ("is_large_file", Json::b(met.is_large_file())),
            ("transferred", Json::n(met.transferred() as f64)),
            ("category", opt_index(met.category().map(|v| v as usize))),
            ("sources", opt_index(met.sources().map(|v| v as usize))),
            ("paused", Json::b(met.is_paused())),
            ("filename_raw_hex", Json::s(hex(file_name))),
            ("filename_text", Json::s(String::from_utf8_lossy(file_name).into_owned())),
            ("gap_count", Json::n(gaps.len() as f64)),
            ("gaps", Json::arr(gaps)),
        ],
    ))
}

fn partmet_write(args: &[String]) -> Result<Json, String> {
    let usage = "用法: coldrevive-ed2k compat partmet write --out <path> [--name <file>] [--size <bytes>] [--hash 32HEX] [--force]";
    let out = required(args, "--out", usage)?;
    let name = opt(args, "--name").unwrap_or("sample.bin");
    let size = parse_u64_arg(args, "--size", 1024)?;
    let hash = match opt(args, "--hash") {
        Some(raw) => parse_hex::<16>(raw, "--hash")?,
        None => corr::md4(b"coldrevive-compat-partmet-sample"),
    };
    let met = checked(
        "构造示例 part.met",
        pm::PartMet::new(name, size, hash),
    )?;
    let bytes = checked("序列化 part.met", met.to_bytes())?;
    write_new(out, &bytes, has(args, "--force"))?;
    Ok(module_json(
        "partmet",
        "P2-01",
        "write",
        vec![
            (
                "source",
                Json::s("用 PartMet::new + to_bytes 本地构造示例文件；非真 eMule part.met，未读取用户已有文件"),
            ),
            ("out", Json::s(out)),
            ("overwrote_existing", Json::b(has(args, "--force"))),
            ("bytes_written", Json::n(bytes.len() as f64)),
            ("constructed_sample", Json::b(true)),
            ("name", Json::s(name)),
            ("file_size", Json::n(met.file_size() as f64)),
            ("version", Json::s(format!("0x{:02x}", met.version))),
            ("file_hash", Json::s(hex(&hash))),
        ],
    ))
}

pub fn run_partmet(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => partmet_check(),
        Some("inspect") => partmet_inspect(args),
        Some("write") => partmet_write(args),
        Some(other) => Err(format!(
            "未知 partmet 子命令 {other}；可用: check | inspect --file <path> | write --out <path> [--name <file>] [--size <bytes>] [--hash 32HEX] [--force]"
        )),
    }
}

// ---------------------------------------------------------- P2-05 categories --

fn categories_check() -> Result<Json, String> {
    let mut registry = cats::CategoryRegistry::new();
    let video = cats::Category {
        title: "Videos".into(),
        incoming_path: "D:\\incoming\\videos".into(),
        autocat: ".*\\.mkv".into(),
        ac_regexpeval: true,
        filter: cats::FILTER_VIDEO,
        prio: cats::PR_HIGH,
        ..cats::Category::default()
    };
    checked("校验分类 regex", video.validate())?;
    let index = checked("添加分类", registry.add_category(video))?;
    let auto_source = checked(
        "源码 quirk 自动分类",
        registry.auto_cat_index("movie.mkv", 0),
    )?;
    let auto_all = checked(
        "全 token 自动分类",
        registry.auto_cat_index_all_tokens("movie.mkv", 0),
    )?;
    let already = checked(
        "已分类文件自动分类",
        registry.auto_cat_index("movie.mkv", index),
    )?;
    let ft_bytes = cats::encode_ft_category(index as u32);
    let ft_decoded = checked("解码 FT_CATEGORY", cats::decode_ft_category(&ft_bytes))?;
    let ini = registry.to_ini_string();
    let reloaded = checked("回读 Category.ini", cats::CategoryRegistry::from_ini_str(&ini))?;
    let normalized = cats::normalize_incoming_path(" D:\\incoming\\videos\\ ");
    let mut state = cats::CategoryFileState::new("movie.mkv", 0);
    checked("应用自动分类", registry.set_auto_cat(&mut state))?;
    let shown = registry.check_show_item_in_given_cat(&state, index);
    let file_type = cats::ed2k_file_type_from_name("movie.mkv");

    Ok(module_json(
        "categories",
        "P2-05",
        "check",
        vec![
            (
                "source",
                Json::s("本地源码 pin 自检：Category_Struct / FT_CATEGORY / 自动分类 / INI 往返；未访问用户配置或文件系统"),
            ),
            ("registered_category_index", Json::n(index as f64)),
            ("auto_index_source_quirk", opt_index(auto_source)),
            ("auto_index_all_tokens", opt_index(auto_all)),
            ("auto_index_already_assigned", opt_index(already)),
            ("ft_category_tag_hex", Json::s(hex(&ft_bytes))),
            ("ft_category_decoded", Json::n(ft_decoded as f64)),
            ("ini_bytes", Json::n(ini.len() as f64)),
            ("ini_roundtrip_categories", Json::n(reloaded.len() as f64)),
            ("normalized_incoming_path", Json::s(normalized)),
            ("assigned_category", Json::n(state.category as f64)),
            ("video_filter_shows_file", Json::b(shown)),
            ("file_type", Json::s(format!("{file_type:?}"))),
            ("filter_constants", Json::obj(vec![
                ("all", Json::n(cats::FILTER_ALL as f64)),
                ("video", Json::n(cats::FILTER_VIDEO as f64)),
                ("regexp", Json::n(cats::FILTER_REGEXP as f64)),
                ("collection", Json::n(cats::FILTER_EMULE_COLLECTION as f64)),
            ])),
        ],
    ))
}

fn category_json(index: usize, category: &cats::Category) -> Json {
    Json::obj(vec![
        ("index", Json::n(index as f64)),
        ("title", Json::s(category.title.clone())),
        ("incoming_path", Json::s(category.incoming_path.clone())),
        ("comment", Json::s(category.comment.clone())),
        ("color", Json::n(category.color as f64)),
        ("prio", Json::n(category.prio as f64)),
        ("autocat", Json::s(category.autocat.clone())),
        ("regexp", Json::s(category.regexp.clone())),
        ("filter", Json::n(category.filter as f64)),
        ("filter_neg", Json::b(category.filter_neg)),
        ("care4all", Json::b(category.care4all)),
        ("ac_regexpeval", Json::b(category.ac_regexpeval)),
        (
            "download_in_alphabetical_order",
            Json::b(category.download_in_alphabetical_order),
        ),
    ])
}

fn categories_load(args: &[String]) -> Result<Json, String> {
    let usage = "用法: coldrevive-ed2k compat categories load --file <Category.ini>";
    let path = required(args, "--file", usage)?;
    let text = fs::read_to_string(path).map_err(|e| format!("读取 {path} 失败: {e}"))?;
    let registry = checked("解析 Category.ini", cats::CategoryRegistry::from_ini_str(&text))?;
    let items: Vec<Json> = registry
        .categories()
        .iter()
        .enumerate()
        .map(|(index, category)| category_json(index, category))
        .collect();
    Ok(module_json(
        "categories",
        "P2-05",
        "load",
        vec![
            (
                "source",
                Json::s("真实读取用户给出的 Category.ini 并按源码 LoadCats 规则解析；只读、未改文件"),
            ),
            ("file", Json::s(path)),
            ("file_len", Json::n(text.len() as f64)),
            ("category_count", Json::n(items.len() as f64)),
            ("categories", Json::arr(items)),
        ],
    ))
}

fn sample_categories() -> Result<cats::CategoryRegistry, String> {
    let mut registry = cats::CategoryRegistry::new();
    checked(
        "构造示例分类",
        registry.add_category(cats::Category {
            title: "Videos".into(),
            autocat: ".*\\.mkv".into(),
            ac_regexpeval: true,
            filter: cats::FILTER_VIDEO,
            ..cats::Category::default()
        }),
    )?;
    Ok(registry)
}

fn categories_classify(args: &[String]) -> Result<Json, String> {
    let usage = "用法: coldrevive-ed2k compat categories classify --file <path> [--cats <Category.ini>]";
    let path = required(args, "--file", usage)?;
    let meta = fs::metadata(path).map_err(|e| format!("读取 {path} 元数据失败: {e}"))?;
    let name = Path::new(path)
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or(path);
    let (registry, registry_source) = match opt(args, "--cats") {
        Some(config_path) => {
            let text = fs::read_to_string(config_path)
                .map_err(|e| format!("读取 {config_path} 失败: {e}"))?;
            (
                checked(
                    "解析用户 Category.ini",
                    cats::CategoryRegistry::from_ini_str(&text),
                )?,
                format!("真实用户配置: {config_path}"),
            )
        }
        None => (sample_categories()?, "本地构造的示例分类规则（非用户配置）".into()),
    };
    let source_index = checked(
        "源码 quirk 自动分类",
        registry.auto_cat_index(name, 0),
    )?;
    let all_tokens_index = checked(
        "全 token 自动分类",
        registry.auto_cat_index_all_tokens(name, 0),
    )?;
    let mut state = cats::CategoryFileState::new(name, 0);
    checked("应用自动分类", registry.set_auto_cat(&mut state))?;
    let shown = if state.category < registry.len() {
        registry.check_show_item_in_given_cat(&state, state.category)
    } else {
        false
    };
    let file_type = cats::ed2k_file_type_from_name(name);
    Ok(module_json(
        "categories",
        "P2-05",
        "classify",
        vec![
            (
                "source",
                Json::s("用真实路径的文件名跑本地分类规则；只读元数据，未读取文件内容、未改文件、未创建下载目录"),
            ),
            ("file", Json::s(path)),
            ("file_name", Json::s(name)),
            ("file_exists", Json::b(meta.is_file())),
            ("file_len", Json::n(meta.len() as f64)),
            ("registry_source", Json::s(registry_source)),
            ("category_count", Json::n(registry.len() as f64)),
            ("file_type", Json::s(format!("{file_type:?}"))),
            ("auto_index_source_quirk", opt_index(source_index)),
            ("auto_index_all_tokens", opt_index(all_tokens_index)),
            ("assigned_category", Json::n(state.category as f64)),
            ("category_filter_shows_file", Json::b(shown)),
        ],
    ))
}

pub fn run_categories(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => categories_check(),
        Some("load") => categories_load(args),
        Some("classify") => categories_classify(args),
        Some(other) => Err(format!(
            "未知 categories 子命令 {other}；可用: check | load --file <Category.ini> | classify --file <path> [--cats <Category.ini>]"
        )),
    }
}

// -------------------------------------------------------------- P2-06 preview --

fn preview_check() -> Result<Json, String> {
    let config = "# comment\nPlayer=C:\\tools\\player.exe %1;ext=.mkv;minsize=16384\n";
    let apps = checked("解析 previewapps.dat 样例", pv::PreviewApps::from_config(config))?;
    let app_count = apps.apps().len();
    let app_index = apps.get_preview_app("movie.mkv");
    let too_small = apps.can_preview("movie.mkv", 16_383, |_, _| true);
    let large_enough = apps.can_preview("movie.mkv", 16_384, |_, _| true);
    let not_handled = apps.can_preview("readme.txt", 1_000_000, |_, _| true);
    let menu = apps.menu_entries(Some(("movie.mkv", 20_000)));
    let menu_enabled = menu.first().map(|entry| entry.enabled).unwrap_or(false);
    let gray_menu = apps.menu_entries(Some(("movie.mkv", 1_000)));
    let gray_enabled = gray_menu.first().map(|entry| entry.enabled).unwrap_or(false);
    let launch = checked(
        "构造 LaunchSpec（不启动进程）",
        apps.run_app(pv::MP_PREVIEW_APP_MIN, "C:\\incoming\\movie.mkv"),
    )?;

    let hash = [0x33u8; 16];
    let request = pv::PreviewRequest::new(hash);
    let request_packet = request.to_packet();
    let decoded_request = checked(
        "解析 0x90",
        pv::PreviewRequest::from_packet(&request_packet),
    )?;
    let png = minimal_png();
    let answer = pv::PreviewAnswer {
        file_hash: hash,
        frames: vec![png.clone()],
    };
    let answer_packet = checked("构造 0x91", answer.to_packet())?;
    let decoded_answer = checked(
        "解析 0x91",
        pv::PreviewAnswer::from_packet(&answer_packet),
    )?;
    let failure = pv::PreviewAnswer::failure();
    let failure_payload = checked("构造失败应答", failure.to_payload())?;
    let png_structural = pv::validate_png(&png).is_ok();

    let config_grab = pv::GrabConfig::remote_preview(hash, 42);
    let mut grab = pv::FrameGrab::new(config_grab.clone());
    let phase_idle = format!("{:?}", grab.phase());
    checked("启动 frame grab", grab.start())?;
    checked("喂入 PNG 帧", grab.push_frame(&png))?;
    checked("记录抓帧失败", grab.fail())?;
    let result = checked("完成 frame grab", grab.finish())?;
    let phase_finished = format!("{:?}", grab.phase());
    grab.reset();
    let phase_reset = format!("{:?}", grab.phase());

    Ok(module_json(
        "preview",
        "P2-06",
        "check",
        vec![
            (
                "source",
                Json::s("本地源码 pin 自检：previewapps.dat / CanPreview / 0x90+0x91 / frame grab 状态机；未调用 ShellExecute/DirectShow、未启动外部程序"),
            ),
            ("app_count", Json::n(app_count as f64)),
            ("matched_app_index", opt_index(app_index)),
            ("can_preview_below_min", Json::s(format!("{too_small:?}"))),
            ("can_preview_at_min", Json::s(format!("{large_enough:?}"))),
            ("can_preview_unhandled", Json::s(format!("{not_handled:?}"))),
            ("menu_entry_count", Json::n(menu.len() as f64)),
            ("menu_enabled_at_20k", Json::b(menu_enabled)),
            ("menu_enabled_at_1k", Json::b(gray_enabled)),
            ("launch_command", Json::s(launch.command.clone())),
            ("launch_verb", Json::s(launch.verb.unwrap_or("(default)"))),
            ("request_opcode", Json::s(format!("0x{:02x}", request_packet[0]))),
            ("request_packet_len", Json::n(request_packet.len() as f64)),
            ("request_hash_roundtrip", Json::b(decoded_request.file_hash == hash)),
            ("answer_opcode", Json::s(format!("0x{:02x}", answer_packet[0]))),
            ("answer_packet_len", Json::n(answer_packet.len() as f64)),
            ("answer_frame_count", Json::n(decoded_answer.frames.len() as f64)),
            ("failure_payload_len", Json::n(failure_payload.len() as f64)),
            ("failure_frame_count", Json::n((failure_payload[16] as usize) as f64)),
            ("png_structural_ok", Json::b(png_structural)),
            ("grab_phase_idle", Json::s(phase_idle)),
            ("grab_phase_finished", Json::s(phase_finished)),
            ("grab_phase_reset", Json::s(phase_reset)),
            ("grab_accepted_count", Json::n(result.count as f64)),
            ("grab_config", Json::obj(vec![
                ("frames_to_grab", Json::n(config_grab.frames_to_grab as f64)),
                ("frame_time_1", Json::n(config_grab.frame_time(1))),
                ("max_width", Json::n(config_grab.max_width as f64)),
                ("reduce_color", Json::b(config_grab.reduce_color)),
            ])),
        ],
    ))
}

fn preview_wire_inspect(path: &str) -> Result<Json, String> {
    let bytes = fs::read(path).map_err(|e| format!("读取 {path} 失败: {e}"))?;
    match bytes.first().copied() {
        Some(pv::OP_REQUESTPREVIEW) => {
            let request = checked(
                "解析 0x90 preview request",
                pv::PreviewRequest::from_packet(&bytes),
            )?;
            Ok(Json::obj(vec![
                ("opcode", Json::s("0x90")),
                ("packet_len", Json::n(bytes.len() as f64)),
                ("file_hash", Json::s(hex(&request.file_hash))),
            ]))
        }
        Some(pv::OP_PREVIEWANSWER) => {
            let answer = checked(
                "解析 0x91 preview answer",
                pv::PreviewAnswer::from_packet(&bytes),
            )?;
            let png_ok: Vec<Json> = answer
                .frames
                .iter()
                .map(|frame| Json::b(pv::validate_png(frame).is_ok()))
                .collect();
            Ok(Json::obj(vec![
                ("opcode", Json::s("0x91")),
                ("packet_len", Json::n(bytes.len() as f64)),
                ("file_hash", Json::s(hex(&answer.file_hash))),
                ("frame_count", Json::n(answer.frames.len() as f64)),
                ("png_structural_ok", Json::arr(png_ok)),
            ]))
        }
        Some(other) => Err(format!(
            "未知预览 opcode 0x{other:02x}；本适配器只解析 0x90/0x91"
        )),
        None => Err(format!("wire 文件为空: {path}")),
    }
}

fn preview_inspect(args: &[String]) -> Result<Json, String> {
    let usage = "用法: coldrevive-ed2k compat preview inspect --file <path> [--apps <previewapps.dat>] [--wire <packet.bin>] [--completed-size N] [--complete-start N]";
    let path = required(args, "--file", usage)?;
    let meta = fs::metadata(path).map_err(|e| format!("读取 {path} 元数据失败: {e}"))?;
    let name = Path::new(path)
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or(path);
    let extension = pv::path_find_extension(name).to_string();
    let completed = parse_u64_arg(args, "--completed-size", 0)?;
    let complete_start = parse_u64_arg(args, "--complete-start", 0)?;
    let (apps, config_path) = match opt(args, "--apps") {
        Some(config) => {
            let text = fs::read_to_string(config)
                .map_err(|e| format!("读取 {config} 失败: {e}"))?;
            (
                Some(checked(
                    "解析 previewapps.dat",
                    pv::PreviewApps::from_config(&text),
                )?),
                Some(config.to_string()),
            )
        }
        None => (None, None),
    };
    let app_index = apps.as_ref().and_then(|a| a.get_preview_app(name));
    let can_preview = apps.as_ref().map(|a| {
        format!(
            "{:?}",
            a.can_preview(name, completed, |start, end| start == 0
                && end <= complete_start)
        )
    });
    let menu = apps.as_ref().map(|a| a.menu_entries(Some((name, completed))));
    let menu_count = menu.as_ref().map(|entries| entries.len());
    let menu_enabled = menu
        .as_ref()
        .and_then(|entries| entries.first().map(|entry| entry.enabled));
    let wire = match opt(args, "--wire") {
        Some(wire_path) => preview_wire_inspect(wire_path)?,
        None => Json::Null,
    };
    Ok(module_json(
        "preview",
        "P2-06",
        "inspect",
        vec![
            (
                "source",
                Json::s("真实读取用户路径的元数据/可选 previewapps.dat/可选 0x90+0x91 报文；不调用 ShellExecute/DirectShow、不启动外部程序、不修改文件"),
            ),
            ("file", Json::s(path)),
            ("file_name", Json::s(name)),
            ("file_is_file", Json::b(meta.is_file())),
            ("file_len", Json::n(meta.len() as f64)),
            ("extension", Json::s(extension)),
            ("apps_config", config_path.map(Json::s).unwrap_or(Json::Null)),
            ("matched_app_index", opt_index(app_index)),
            ("completed_size", Json::n(completed as f64)),
            ("can_preview", can_preview.map(Json::s).unwrap_or(Json::Null)),
            ("menu_entry_count", opt_index(menu_count)),
            ("menu_entry_enabled", menu_enabled.map(Json::b).unwrap_or(Json::Null)),
            ("wire", wire),
        ],
    ))
}

pub fn run_preview(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => preview_check(),
        Some("inspect") => preview_inspect(args),
        Some(other) => Err(format!(
            "未知 preview 子命令 {other}；可用: check | inspect --file <path> [--apps <previewapps.dat>] [--wire <packet.bin>] [--completed-size N] [--complete-start N]"
        )),
    }
}

// --------------------------------------------------------- P2-07 batch-import --

fn link_json(link: &bi::FileLink) -> Json {
    Json::obj(vec![
        ("name", Json::s(link.name.clone())),
        ("size", Json::n(link.size as f64)),
        ("file_hash", Json::s(link.file_hash.clone())),
        (
            "aich_hash",
            link.aich_hash.clone().map(Json::s).unwrap_or(Json::Null),
        ),
        ("sources", Json::n(link.sources.len() as f64)),
        ("url_sources", Json::n(link.url_sources.len() as f64)),
    ])
}

fn outcome_json(outcome: &bi::ImportOutcome) -> Json {
    Json::obj(vec![
        ("index", Json::n(outcome.index as f64)),
        ("name", Json::s(outcome.name.clone())),
        ("file_hash", Json::s(outcome.file_hash.clone())),
        ("state", Json::s(format!("{:?}", outcome.state))),
        (
            "error",
            outcome.error.clone().map(Json::s).unwrap_or(Json::Null),
        ),
        ("sources_merged", Json::n(outcome.sources_merged as f64)),
    ])
}

fn issue_json(issue: &bi::BatchIssue) -> Json {
    Json::obj(vec![
        ("index", Json::n(issue.index as f64)),
        ("raw", Json::s(issue.raw.clone())),
        ("message", Json::s(issue.message.clone())),
    ])
}

fn batch_import_check() -> Result<Json, String> {
    let link_a = "ed2k://|file|sample-a.bin|1024|0123456789abcdef0123456789abcdef|/";
    let link_b = "ed2k://|file|sample-b.bin|2048|fedcba9876543210fedcba9876543210|/";
    let parsed = checked("解析 ed2k 链接", bi::parse_file_link(link_a))?;
    let mut queue = bi::DownloadQueue::new(bi::QueuePrefs::default());
    let high = bi::BatchOptions {
        priority: bi::Priority::High,
        ..bi::BatchOptions::default()
    };
    let low = bi::BatchOptions {
        priority: bi::Priority::Low,
        ..bi::BatchOptions::default()
    };
    let outcome_high = checked("加入 high 优先级", queue.add_file_link(link_a, &high))?;
    let outcome_low = checked("加入 low 优先级", queue.add_file_link(link_b, &low))?;
    let outcome_dup = checked("重复链接", queue.add_file_link(link_a, &high))?;
    queue.sort_by_priority();
    let order: Vec<Json> = queue
        .files()
        .iter()
        .map(|task| Json::s(task.link.file_hash.clone()))
        .collect();
    let started = queue.start_next_file(Some(0), false);
    let collection_text = format!("# comment\n{link_b}\nnot-a-link\n");
    let collection = checked(
        "解析文本集合",
        bi::parse_collection_text(&collection_text, "sample.emulecollection"),
    )?;
    let mut collection_queue = bi::DownloadQueue::new(bi::QueuePrefs::default());
    let collection_report = collection_queue.import_collection(&collection, &high);

    Ok(module_json(
        "batch-import",
        "P2-07",
        "check",
        vec![
            (
                "source",
                Json::s("本地源码 pin 自检：多 link 解析 / 去重 / 堆排序优先级 / StartNextFile / 集合解析；未下载、未读盘、未写文件"),
            ),
            ("parsed_link", link_json(&parsed)),
            ("high_state", Json::s(format!("{:?}", outcome_high.state))),
            ("low_state", Json::s(format!("{:?}", outcome_low.state))),
            ("duplicate_state", Json::s(format!("{:?}", outcome_dup.state))),
            ("queue_len", Json::n(queue.len() as f64)),
            ("queue_order", Json::arr(order)),
            ("start_next_index", opt_index(started)),
            ("collection_files", Json::n(collection.files.len() as f64)),
            ("collection_skipped", Json::n(collection.skipped.len() as f64)),
            ("collection_imported", Json::n(collection_report.imported() as f64)),
            ("collection_summary", Json::s(collection_report.summary())),
        ],
    ))
}

fn batch_import_import(args: &[String]) -> Result<Json, String> {
    let usage = "用法: coldrevive-ed2k compat batch-import import (--link <ed2k://...> | --collection <path>)... --out <dir> [--priority 0|1|2] [--category N] [--paused] [--start-next 0|1|2|3] [--force]";
    let links = opts(args, "--link");
    let collection_path = opt(args, "--collection");
    if links.is_empty() && collection_path.is_none() {
        return Err(usage.to_string());
    }
    let out_dir = required(args, "--out", usage)?;
    let priority_code = parse_u8_arg(args, "--priority", 1)?;
    let category = parse_u32_arg(args, "--category", 0)?;
    let start_next_code = parse_u8_arg(args, "--start-next", 0)?;
    let priority = checked("解析下载优先级", bi::Priority::from_code(priority_code))?;
    let start_next = checked(
        "解析 StartNextFile 偏好",
        bi::StartNextPref::from_code(start_next_code),
    )?;
    let prefs = bi::QueuePrefs {
        start_next_file: start_next,
        ..bi::QueuePrefs::default()
    };
    let options = bi::BatchOptions {
        category,
        priority,
        paused: if has(args, "--paused") { Some(true) } else { None },
    };
    let mut queue = bi::DownloadQueue::new(prefs);
    let (report, input_source) = match collection_path {
        Some(path) => {
            let collection = checked(
                "解析 collection 文件",
                bi::parse_collection_file(Path::new(path)),
            )?;
            (
                queue.import_collection(&collection, &options),
                Json::s(path.to_string()),
            )
        }
        None => (
            queue.import_batch(&links.join("\n"), &options),
            Json::arr(links.iter().map(|link| Json::s((*link).to_string())).collect()),
        ),
    };
    queue.sort_by_priority();
    let started = queue.start_next_file_if_prefs(if category == 0 { None } else { Some(category) });
    let order: Vec<Json> = queue
        .files()
        .iter()
        .map(|task| Json::s(task.link.file_hash.clone()))
        .collect();
    let outcomes: Vec<Json> = report.outcomes.iter().map(outcome_json).collect();
    let errors: Vec<Json> = report.errors.iter().map(issue_json).collect();

    fs::create_dir_all(out_dir)
        .map_err(|e| format!("创建输出目录 {out_dir} 失败: {e}"))?;
    let report_path = Path::new(out_dir).join("batch-import-report.json");
    let report_path = report_path.to_string_lossy().into_owned();
    let pairs = vec![
        ("input", input_source),
        ("out_dir", Json::s(out_dir)),
        ("out_file", Json::s(report_path.clone())),
        ("overwrote_existing", Json::b(has(args, "--force"))),
        ("priority", Json::n(priority_code as f64)),
        ("category", Json::n(category as f64)),
        ("paused_requested", Json::b(has(args, "--paused"))),
        ("start_next_pref", Json::n(start_next_code as f64)),
        ("imported", Json::n(report.imported() as f64)),
        ("failed", Json::n(report.failed() as f64)),
        ("summary", Json::s(report.summary())),
        ("queue_len", Json::n(queue.len() as f64)),
        ("queue_order", Json::arr(order)),
        ("start_next_index", opt_index(started)),
        ("outcomes", Json::arr(outcomes)),
        ("errors", Json::arr(errors)),
    ];
    let result = module_json("batch-import", "P2-07", "import", pairs);
    let text = format!("{}\n", result.dump());
    write_new(&report_path, text.as_bytes(), has(args, "--force"))?;
    Ok(result)
}

pub fn run_batch_import(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => batch_import_check(),
        Some("import") => batch_import_import(args),
        Some(other) => Err(format!(
            "未知 batch-import 子命令 {other}；可用: check | import (--link <ed2k://...> | --collection <path>)... --out <dir> [--priority 0|1|2] [--category N] [--paused] [--start-next 0|1|2|3] [--force]"
        )),
    }
}

// ------------------------------------------------------------ P2-08 corrupted --

fn corrupted_check() -> Result<Json, String> {
    let data = b"coldrevive corrupted double-hash self-check".to_vec();
    let md4_hash = corr::md4(&data);
    let file_md4 = corr::ed2k_file_hash(&data);
    let aich_master = corr::aich_master_hash(&data);
    let base = checked("建立复核状态", corr::PartVerification::new(data.len() as u64))?;
    let mut good = base
        .clone()
        .with_md4_file_hash(file_md4)
        .with_aich_file_hash(aich_master);
    let good_recheck = checked("正确双哈希复核", good.recheck_file(&data))?;
    let mut bad = base
        .clone()
        .with_md4_file_hash([0u8; 16])
        .with_aich_file_hash(aich_master);
    let bad_recheck = checked("错误 MD4 复核", bad.recheck_file(&data))?;
    let bad_verdict = bad_recheck
        .part_verdicts
        .first()
        .map(|(_, verdict)| *verdict)
        .ok_or("复核结果中没有 part 判定")?;
    let bad_decision = checked("重取决策", bad.decide(0, &bad_verdict, true))?;

    let mut tagged = checked("建立 corrupted tag 状态", corr::PartVerification::new(data.len() as u64))?;
    checked("标记 corrupted part", tagged.mark_corrupted(0))?;
    let parts_tag = checked("编码 FT_CORRUPTEDPARTS", tagged.encode_corrupted_parts_tag())?;
    let loss_tag = tagged.encode_corruption_loss_tag();
    let mut restored = checked("建立回读状态", corr::PartVerification::new(data.len() as u64))?;
    if let Some(bytes) = parts_tag.as_ref() {
        checked(
            "回读 FT_CORRUPTEDPARTS",
            restored.apply_corrupted_parts_tag(bytes),
        )?;
    }
    if let Some(bytes) = loss_tag.as_ref() {
        checked("回读 FT_CORRUPTED", restored.apply_corruption_loss_tag(bytes))?;
    }
    let tag_roundtrip = restored.corrupted_parts_csv() == tagged.corrupted_parts_csv()
        && restored.corruption_loss() == tagged.corruption_loss();

    Ok(module_json(
        "corrupted",
        "P2-08",
        "check",
        vec![
            (
                "source",
                Json::s("本地源码 pin 自检：MD4+AICH 双校验一致性判定 / corrupted tag 编解码 / 重取决策；未打开文件、未发包、未改写数据"),
            ),
            ("data_len", Json::n(data.len() as f64)),
            ("md4_hex", Json::s(hex(&md4_hash))),
            ("aich_master_hex", Json::s(hex(&aich_master))),
            ("good_verdict", Json::s(format!("{:?}", good_recheck.part_verdicts[0].1.kind))),
            ("good_file_md4_ok", Json::b(good_recheck.file_md4_ok)),
            ("good_file_aich_ok", Json::b(good_recheck.file_aich_ok)),
            ("good_ready_to_complete", Json::b(good_recheck.ready_to_complete)),
            ("bad_verdict", Json::s(format!("{:?}", bad_verdict.kind))),
            ("bad_accepted", Json::b(bad_verdict.accepted())),
            ("bad_file_md4_ok", Json::b(bad_recheck.file_md4_ok)),
            ("bad_decision", Json::s(format!("{bad_decision:?}"))),
            ("parts_tag_hex", hex_opt(parts_tag.as_ref())),
            ("loss_tag_hex", hex_opt(loss_tag.as_ref())),
            ("corrupted_csv", Json::s(tagged.corrupted_parts_csv())),
            ("tag_roundtrip", Json::b(tag_roundtrip)),
            ("gap_count_after_mark", Json::n(tagged.gaps().len() as f64)),
            (
                "constants",
                Json::obj(vec![
                    ("partsize", Json::n(corr::PARTSIZE as f64)),
                    ("emblocksize", Json::n(corr::EMBLOCKSIZE as f64)),
                    ("old_max_file_size", Json::n(corr::OLD_MAX_EMULE_FILE_SIZE as f64)),
                ]),
            ),
        ],
    ))
}

fn corrupted_verify(args: &[String]) -> Result<Json, String> {
    let usage = "用法: coldrevive-ed2k compat corrupted verify --file <path> [--expected-md4 32HEX] [--aich <path>] [--no-aich-recovery]";
    let path = required(args, "--file", usage)?;
    let data = fs::read(path).map_err(|e| format!("读取 {path} 失败: {e}"))?;
    if data.is_empty() {
        return Err(format!("空文件无法复核: {path}"));
    }
    let expected_md4 = match opt(args, "--expected-md4") {
        Some(raw) => Some(parse_hex::<16>(raw, "--expected-md4")?),
        None => None,
    };
    let expected_aich = match opt(args, "--aich") {
        Some(aich_path) => {
            let raw = fs::read(aich_path)
                .map_err(|e| format!("读取 {aich_path} 失败: {e}"))?;
            let hash = if raw.len() == 40 && raw.iter().all(|b| b.is_ascii_hexdigit()) {
                parse_hex::<20>(std::str::from_utf8(&raw).expect("ASCII hex"), "--aich")?
            } else if raw.len() == 20 {
                let mut hash = [0u8; 20];
                hash.copy_from_slice(&raw);
                hash
            } else {
                return Err(format!(
                    "--aich 文件须为 20 字节原始摘要或 40 位十六进制文本: {aich_path}"
                ));
            };
            Some(hash)
        }
        None => None,
    };
    let aich_recovery_allowed = !has(args, "--no-aich-recovery");
    let mut verification = checked(
        "建立复核状态",
        corr::PartVerification::new(data.len() as u64),
    )?;
    if let Some(hash) = expected_md4 {
        verification = verification.with_md4_file_hash(hash);
    }
    if let Some(hash) = expected_aich {
        verification = verification.with_aich_file_hash(hash);
    }
    let recheck = checked("复核文件双哈希", verification.recheck_file(&data))?;
    let verdicts: Vec<Json> = recheck
        .part_verdicts
        .iter()
        .map(|(part, verdict)| {
            let decision = verification
                .decide(*part, verdict, aich_recovery_allowed)
                .map(|decision| Json::s(format!("{decision:?}")))
                .unwrap_or_else(|e| Json::s(format!("decision-error: {e}")));
            Json::obj(vec![
                ("part", Json::n(*part as f64)),
                ("kind", Json::s(format!("{:?}", verdict.kind))),
                ("accepted", Json::b(verdict.accepted())),
                ("md4_checked", Json::b(verdict.md4_checked)),
                ("md4_ok", Json::b(verdict.md4_ok)),
                ("aich_checked", Json::b(verdict.aich_checked)),
                ("aich_ok", Json::b(verdict.aich_ok)),
                ("redownload_decision", decision),
            ])
        })
        .collect();
    let parts_tag = checked(
        "编码 corrupted parts tag",
        verification.encode_corrupted_parts_tag(),
    )?;

    Ok(module_json(
        "corrupted",
        "P2-08",
        "verify",
        vec![
            (
                "source",
                Json::s("真实读取本地文件并用源码 pin 双哈希/corrupted 规则复核；未发包、未下载、未改写用户文件"),
            ),
            ("file", Json::s(path)),
            ("file_len", Json::n(data.len() as f64)),
            ("part_count", Json::n(recheck.part_verdicts.len() as f64)),
            ("computed_file_md4", Json::s(hex(&recheck.file_md4))),
            ("computed_file_aich", Json::s(hex(&recheck.file_aich))),
            (
                "expected_md4",
                expected_md4.map(|hash| Json::s(hex(&hash))).unwrap_or(Json::Null),
            ),
            (
                "expected_aich",
                expected_aich.map(|hash| Json::s(hex(&hash))).unwrap_or(Json::Null),
            ),
            ("md4_expected_provided", Json::b(expected_md4.is_some())),
            ("aich_expected_provided", Json::b(expected_aich.is_some())),
            ("file_md4_ok", Json::b(recheck.file_md4_ok)),
            ("file_aich_ok", Json::b(recheck.file_aich_ok)),
            ("ready_to_complete", Json::b(recheck.ready_to_complete)),
            ("aich_recovery_allowed", Json::b(aich_recovery_allowed)),
            ("corrupted_parts_csv", Json::s(verification.corrupted_parts_csv())),
            ("gap_count", Json::n(verification.gaps().len() as f64)),
            ("corruption_loss", Json::n(verification.corruption_loss() as f64)),
            ("parts_tag_hex", hex_opt(parts_tag.as_ref())),
            ("verdicts", Json::arr(verdicts)),
        ],
    ))
}

pub fn run_corrupted(args: &[String]) -> Result<Json, String> {
    match args.first().map(String::as_str) {
        None | Some("check") => corrupted_check(),
        Some("verify") => corrupted_verify(args),
        Some(other) => Err(format!(
            "未知 corrupted 子命令 {other}；可用: check | verify --file <path> [--expected-md4 32HEX] [--aich <path>] [--no-aich-recovery]"
        )),
    }
}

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

    fn false_evidence(json: &Json, module: &str, gap: &str, mode: &str) {
        assert_eq!(field(json, "module").as_str(), Some(module));
        assert_eq!(field(json, "gap_id").as_str(), Some(gap));
        assert_eq!(field(json, "mode").as_str(), Some(mode));
        assert!(!flag(json, "evidence_valid_for_pass"));
    }

    #[test]
    fn partmet_check_covers_versions_gaps_and_false_evidence() {
        let out = run_partmet(&["check".into()]).unwrap();
        false_evidence(&out, "partmet", "P2-01", "check");
        assert_eq!(field(&out, "default_version").as_str(), Some("0xe0"));
        assert_eq!(field(&out, "large_version").as_str(), Some("0xe2"));
        assert_eq!(field(&out, "split_version").as_str(), Some("0xe1"));
        assert!(flag(&out, "large_size_tag_uint64"));
        assert!(flag(&out, "unknown_tag_rejected"));
        assert_eq!(field(&out, "gap_count").as_i64(), Some(1));
    }

    #[test]
    fn partmet_inspect_parses_real_file_and_write_requires_out() {
        let err = run_partmet(&["write".into()]).unwrap_err();
        assert!(err.contains("--out"), "unexpected error: {err}");
        let met = pm::PartMet::new("probe.bin", 512, [0x42u8; 16]).unwrap();
        let path = std::env::temp_dir().join("coldrevive-compat-p2-partmet.met");
        fs::write(&path, met.to_bytes().unwrap()).unwrap();
        let out = run_partmet(&[
            "inspect".into(),
            "--file".into(),
            path.to_string_lossy().into_owned(),
        ])
        .unwrap();
        false_evidence(&out, "partmet", "P2-01", "inspect");
        assert_eq!(field(&out, "file_size").as_i64(), Some(512));
        assert_eq!(field(&out, "gap_count").as_i64(), Some(1));
        fs::remove_file(&path).ok();
    }

    #[test]
    fn partmet_write_creates_file_only_with_explicit_out() {
        let path = std::env::temp_dir().join("coldrevive-compat-p2-partmet-write.met");
        let _ = fs::remove_file(&path);
        let arg = path.to_string_lossy().into_owned();
        let out = run_partmet(&[
            "write".into(), "--out".into(), arg.clone(),
            "--name".into(), "probe.bin".into(), "--size".into(), "512".into(),
        ])
        .unwrap();
        false_evidence(&out, "partmet", "P2-01", "write");
        assert!(flag(&out, "constructed_sample"));
        assert_eq!(fs::read(&path).unwrap().len(), field(&out, "bytes_written").as_i64().unwrap() as usize);
        let err = run_partmet(&["write".into(), "--out".into(), arg.clone()]).unwrap_err();
        assert!(err.contains("--force"), "unexpected error: {err}");
        fs::remove_file(&path).ok();
    }

    #[test]
    fn categories_check_and_load_report_false_evidence() {
        let out = run_categories(&["check".into()]).unwrap();
        false_evidence(&out, "categories", "P2-05", "check");
        assert_eq!(field(&out, "ft_category_decoded").as_i64(), Some(1));
        assert_eq!(field(&out, "auto_index_source_quirk").as_i64(), Some(1));
        let path = std::env::temp_dir().join("coldrevive-compat-p2-categories.ini");
        let registry = sample_categories().unwrap();
        fs::write(&path, registry.to_ini_string()).unwrap();
        let loaded = run_categories(&[
            "load".into(), "--file".into(), path.to_string_lossy().into_owned(),
        ])
        .unwrap();
        false_evidence(&loaded, "categories", "P2-05", "load");
        assert_eq!(field(&loaded, "category_count").as_i64(), Some(2));
        fs::remove_file(&path).ok();
    }

    #[test]
    fn categories_classify_uses_real_path_name() {
        let out = run_categories(&[
            "classify".into(), "--file".into(), "movie.mkv".into(),
        ])
        .unwrap_or_else(|_| {
            // 文件不存在时创建临时文件再试（本测试不依赖当前目录内容）
            let path = std::env::temp_dir().join("movie.mkv");
            fs::write(&path, b"").unwrap();
            let json = run_categories(&[
                "classify".into(), "--file".into(), path.to_string_lossy().into_owned(),
            ])
            .unwrap();
            fs::remove_file(&path).ok();
            json
        });
        false_evidence(&out, "categories", "P2-05", "classify");
        assert_eq!(field(&out, "assigned_category").as_i64(), Some(1));
        assert_eq!(field(&out, "file_type").as_str(), Some("Video"));
    }

    #[test]
    fn preview_check_exercises_wire_and_grab_without_launching() {
        let out = run_preview(&["check".into()]).unwrap();
        false_evidence(&out, "preview", "P2-06", "check");
        assert_eq!(field(&out, "request_opcode").as_str(), Some("0x90"));
        assert_eq!(field(&out, "answer_opcode").as_str(), Some("0x91"));
        assert!(flag(&out, "png_structural_ok"));
        assert_eq!(field(&out, "grab_accepted_count").as_i64(), Some(1));
        assert_eq!(field(&out, "grab_phase_reset").as_str(), Some("Idle"));
    }

    #[test]
    fn preview_inspect_reads_wire_packet_and_reports_false_evidence() {
        let packet = pv::PreviewRequest::new([0x77u8; 16]).to_packet();
        let path = std::env::temp_dir().join("coldrevive-compat-p2-preview.bin");
        fs::write(&path, &packet).unwrap();
        let out = run_preview(&[
            "inspect".into(),
            "--file".into(),
            path.to_string_lossy().into_owned(),
            "--wire".into(),
            path.to_string_lossy().into_owned(),
        ])
        .unwrap();
        false_evidence(&out, "preview", "P2-06", "inspect");
        assert_eq!(field(field(&out, "wire"), "opcode").as_str(), Some("0x90"));
        fs::remove_file(&path).ok();
    }

    #[test]
    fn batch_import_check_reports_priority_rules_and_false_evidence() {
        let out = run_batch_import(&["check".into()]).unwrap();
        false_evidence(&out, "batch-import", "P2-07", "check");
        assert_eq!(field(&out, "high_state").as_str(), Some("Ok"));
        assert_eq!(field(&out, "duplicate_state").as_str(), Some("AlreadyExists"));
        let order = field(&out, "queue_order").as_arr().unwrap();
        assert_eq!(order[0].as_str(), Some("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn batch_import_writes_report_only_with_explicit_out() {
        let err = run_batch_import(&["import".into(), "--link".into(), "ed2k://|file|x.bin|1|0123456789abcdef0123456789abcdef|/".into()]).unwrap_err();
        assert!(err.contains("--out"), "unexpected error: {err}");
        let dir = std::env::temp_dir().join("coldrevive-compat-p2-batch-import");
        let _ = fs::remove_dir_all(&dir);
        let arg = dir.to_string_lossy().into_owned();
        let out = run_batch_import(&[
            "import".into(),
            "--link".into(),
            "ed2k://|file|x.bin|1024|0123456789abcdef0123456789abcdef|/".into(),
            "--link".into(),
            "ed2k://|file|y.bin|2048|fedcba9876543210fedcba9876543210|/".into(),
            "--out".into(),
            arg.clone(),
        ])
        .unwrap();
        false_evidence(&out, "batch-import", "P2-07", "import");
        assert_eq!(field(&out, "imported").as_i64(), Some(2));
        let report = fs::read_to_string(dir.join("batch-import-report.json")).unwrap();
        let parsed = Json::parse(&report).unwrap();
        assert!(!flag(&parsed, "evidence_valid_for_pass"));
        let err = run_batch_import(&[
            "import".into(),
            "--link".into(),
            "ed2k://|file|z.bin|1024|aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa|/".into(),
            "--out".into(),
            arg.clone(),
        ])
        .unwrap_err();
        assert!(err.contains("--force"), "unexpected error: {err}");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn corrupted_check_and_verify_report_false_evidence() {
        let out = run_corrupted(&["check".into()]).unwrap();
        false_evidence(&out, "corrupted", "P2-08", "check");
        assert_eq!(field(&out, "bad_verdict").as_str(), Some("HashConflict"));
        assert!(flag(&out, "tag_roundtrip"));
        let path = std::env::temp_dir().join("coldrevive-compat-p2-corrupted.bin");
        let data = b"coldrevive corrupted double-hash self-check";
        fs::write(&path, data).unwrap();
        let verified = run_corrupted(&[
            "verify".into(),
            "--file".into(),
            path.to_string_lossy().into_owned(),
            "--expected-md4".into(),
            hex(&corr::ed2k_file_hash(data)),
        ])
        .unwrap();
        false_evidence(&verified, "corrupted", "P2-08", "verify");
        assert!(flag(&verified, "md4_expected_provided"));
        assert!(!flag(&verified, "aich_expected_provided"));
        assert!(flag(&verified, "file_md4_ok"));
        let verdicts = field(&verified, "verdicts").as_arr().unwrap();
        assert_eq!(verdicts.len(), 1);
        fs::remove_file(&path).ok();
    }
}
