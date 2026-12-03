//! P1-02: A4AF / source swap 与 `ed2k://` 链接 source 解析，1:1 对照 eMule 0.60d。
//!
//! 源码基线（只读）：`D:/Source/eMule0.60d-Sources/srchybrid/`
//! （eMule v0.60d-community / `033762b`）。本文件是**独立自包含**模块，
//! 仅依赖 `std`；`lib.rs` 不需要改动即可用 `rustc --edition 2021 --test`
//! 单独编译测试。
//!
//! # 源码依据（文件 :: 函数 :: 行）
//!
//! - `DownloadQueue.cpp:267 CDownloadQueue::AddFileLinkToDownload`：新建/复用
//!   `CPartFile`；仅当 `CFileIdentifier::CompareRelaxed` 成立（hash + size，
//!   AICH 可选）才把链接里的 `sources` 交给 `AddClientSources(...,1,false)`；
//!   `HasHostnameSources()` 时逐个 `m_srcwnd.AddToResolve(hash,host,port,url)`。
//! - `DownloadQueue.cpp:160 CDownloadQueue::AddSearchToDownload(CSearchFile*)`：
//!   搜索结果的 `clientID/clientPort` 非零即作为 source 加入；`GetClients()`
//!   数组中的每一条同样加入（source 触发条件：搜索结果携带源）。
//! - `DownloadQueue.cpp:1461 CSourceHostnameResolveWnd::AddToResolve` +
//!   `1486 OnHostnameResolved`：hostname 进入 `m_toresolve` 队列，串行
//!   `WSAAsyncGetHostByName`；解析成功后无 URL 走 `AddSources(ip,port)`，
//!   有 URL 走 `AddSource(url,ip)`（HTTP 源）。
//! - `DownloadQueue.cpp:460 CDownloadQueue::CheckAndAddSource`：临时源路径。
//!   过滤 stopped / 自身 userhash / dead source list / crypt 不兼容；遍历所有
//!   `filelist` 与 `srclist`，用 `CUpDownClient::Compare(true/false)` 判同源；
//!   同源且属于别的文件时 `AddRequestForAnotherFile(sender)`，若
//!   `GetDownloadState() != DS_CONNECTED` 则调用 `SwapToAnotherFile`，然后
//!   删除临时源并返回 false；全新源才 `SetRequestFile(sender)` + 入 srclist。
//! - `DownloadQueue.cpp:547 CDownloadQueue::CheckAndAddKnownSource`：已知源路径。
//!   额外 `bIgnoreGlobDeadList` 开关、高 ID 的 `IsGoodIP` 过滤；同源判定用
//!   `srclist.Find(source)`；复用后 `SetSourceFrom(SF_PASSIVE)`。
//! - `DownloadQueue.cpp:1531 CDownloadQueue::KademliaSearchFile`：KAD 候选类型
//!   1/4（非防火墙，必须有 TCP port）、2 丢弃、3/5（Kad-only 防火墙源，本机
//!   不能防火墙，带 buddy IP/port）、6（直接 UDP callback，须带 crypt 0x08）；
//!   经 IP filter / 自身地址 / 最大源数过滤后交给 `CheckAndAddSource`。
//! - `DownloadClient.cpp:1596 CUpDownClient::SwapToAnotherFile`：**A4AF 触发点**。
//!   `GetA4AFSaveCpu()` 早退；aggressive = `bRemoveCompletely || !allowSame ||
//!   isAboutToAsk`；re-ask 时间闸门；候选状态仅允许 `DS_ONQUEUE /
//!   DS_NONEEDEDPARTS / DS_TOOMANYCONNS / DS_REMOTEQUEUEFULL / DS_CONNECTED`；
//!   先扫 `m_OtherRequests_list`（需要的其他文件），再扫
//!   `m_OtherNoNeeded_list`（NNP 文件），用 `SwapToRightFile` 取优，最后
//!   `DoSwap`。调用参数（新 A4AF 源）= `(false,false,false,NULL,true,false)`。
//! - `DownloadClient.cpp:1491 CUpDownClient::SwapToRightFile`：**A4AF 评分/优先级**。
//!   候选有空间（`count < max`；NNP 为 `count < max*0.8`）；当前目标过载
//!   （`count > max` 或 `>= max*0.8` 且 low-to-low / remote queue full）可抢占；
//!   悬挂判定 `IsSwapSuspended`；`CPartFile::RightFileHasHigherPrio`（category
//!   prio → down prio → 同类别按文件名字典序）；NNP reask 时间
//!   `FILEREASKTIME*2*(nnp_count + (state==NNP))`；`IsSourceRequestAllowed`
//!   闸门与 source-exchange 特殊分支。
//! - `DownloadClient.cpp:1851 CUpDownClient::DoSwap`：**swap 应用**。从旧
//!   `srclist` 删除、从新文件 `A4AFsrclist` 删除；非完全删除时旧文件进入
//!   `OtherNoNeeded_list`（NNP）或 `OtherRequests_list`，UI 标为 A4AF；
//!   置 `DS_NONE`、`SetRequestFile(SwapTo)`、加入新文件 `srclist`。
//! - `DownloadClient.cpp:222 CUpDownClient::IsSourceRequestAllowed`（任务指定的
//!   `DownloadClient.cpp::IsSourceRequestAllowed`）：扩展协议 + SX2/SX1；
//!   `GetMaxSourcePerFileSoft()` 空间；RARE_FILE=50、
//!   SOURCECLIENTREASKS=40min、SOURCECLIENTREASKF=5min、
//!   MINCOMMONPENALTY=4、`CONNECTION_LATENCY=22050ms` 三档启发式。
//! - `DownloadClient.cpp:593 AddRequestForAnotherFile`：双 list 去重后加入
//!   `m_OtherRequests_list` 与文件的 `A4AFsrclist`；`1915 IsSwapSuspended` /
//!   `1944 GetTimeUntilReask`（FILEREASKTIME=29min、MIN_REQUESTTIME=10min、
//!   PURGESOURCESWAPSTOP=15min）。
//! - `PartFile.cpp:5287 CPartFile::RightFileHasHigherPrio`：优先级比较顺序。
//! - `OtherFunctions.h:453 IsLowID`：`id < 0x01000000`（inet_addr 网络序整数
//!   上即 `*.*.*.0` 被过滤）；`OtherFunctions.cpp:2083 IsGoodIP` 过滤
//!   0/loopback/multicast/reserved 与 LAN。
//! - `ED2KLink.cpp:364 CED2KLink::CreateLinkFromUrl` + `115/245
//!   CED2KFileLink`：`ed2k://|file|name|size|hash|/|sources,...|/` 的 `|`
//!   分段语法；`sources` 段可选 `@YYMMDD` 过期日期；逗号分隔 `ip:port`；
//!   缺端口/非法端口/低 ID 计入 `nInvalid`；`inet_addr` 失败的项作为
//!   hostname（长度上限 512）；`s=` 参数是 URL 源。
//! - `URLClient.cpp:60 CUrlClient::SetUrl`：`s=` URL 只支持 HTTP、必须有
//!   hostname 与 path、不接受 user/password；端口来自 URL（默认 80），
//!   IP 由 hostname 解析后填入（本模块不做解析）。`URLClient.cpp:141`
//!   在 NNP 时同样触发 A4AF。
//!
//! > 任务说明把 `SwapToAnotherFile`/`DoSwap` 归到 `BaseClient.cpp`；实际源码中
//! > 这两个函数（行 1596 / 1851）位于 `DownloadClient.cpp`，本模块按真实路径
//! > 引用，行为与行号完全对应。
//!
//! # 触发 / 优先级 / hostname resolve 流程
//!
//! 1. **触发**：link/search/KAD/server 发现 source → `CheckAndAddSource`；
//!    source 已属于另一文件 → 登记 A4AF 请求 + `SwapToAnotherFile`。
//! 2. **优先级**：先 `m_OtherRequests_list` 后 NNP list；逐项用
//!    `SwapToRightFile` 与当前最优目标比较（category/down prio、reask 时间、
//!    源数量空间、source-exchange 闸门），胜出者成为新目标。
//! 3. **hostname resolve**：`AddToResolve(hash,host,port,url)` → 队列 →
//!    回调（真实 eMule 是 `WSAAsyncGetHostByName`）→ `AddSources(ip,port)` 或
//!    `AddSource(url,ip)`。本模块只保留 hostname，回调占位一律
//!    `resolved_ip = None`，**不发起任何 DNS 查询**。

use std::fmt;

/// eD2k MD4 文件 hash / userhash（16 原始字节）。
pub type Hash16 = [u8; 16];

// ---- eMule 0.60d 常量（Opcodes.h / OtherFunctions.h / ED2KLink.cpp） ----
/// `OtherFunctions.h:453`：低 ID 上界。
pub const LOW_ID_LIMIT: u32 = 0x0100_0000;
/// `Opcodes.h:119`：响应延迟补偿。
pub const CONNECTION_LATENCY_MS: u64 = 22_050;
/// `Opcodes.h:68`：40 分钟。
pub const SOURCECLIENTREASKS_MS: u64 = 40 * 60 * 1000;
/// `Opcodes.h:69`：5 分钟。
pub const SOURCECLIENTREASKF_MS: u64 = 5 * 60 * 1000;
/// `Opcodes.h:89`。
pub const MINCOMMONPENALTY: u32 = 4;
/// `Opcodes.h:114`。
pub const RARE_FILE: u32 = 50;
/// `Opcodes.h:64`：29 分钟。
pub const FILEREASKTIME_MS: u64 = 29 * 60 * 1000;
/// `Opcodes.h:116`：10 分钟。
pub const MIN_REQUESTTIME_MS: u64 = 10 * 60 * 1000;
/// `Opcodes.h:118`：15 分钟。
pub const PURGESOURCESWAPSTOP_MS: u64 = 15 * 60 * 1000;
/// `Preferences.cpp:2011`：MaxSourcesPerFile 默认 400。
pub const DEFAULT_MAX_SOURCES: u32 = 400;
/// `PartFile.cpp:5486`：`(400*9)/10 = 360`，上限 `MAX_SOURCES_FILE_SOFT=750`。
pub const DEFAULT_MAX_SOURCES_SOFT: u32 = 360;
/// `ED2KLink.cpp:313`：hostname source 长度上限。
pub const MAX_UNRESOLVED_HOSTNAME_LEN: usize = 512;
/// `ED2KLink.cpp:289`：link source 计数受 `MAXSHORT` 限制。
pub const MAX_LINK_SOURCES: usize = 32_767;
/// `Opcodes.h`：MAX_EMULE_FILE_SIZE = 2^38。
pub const MAX_EMULE_FILE_SIZE: u64 = 0x0400_0000_0000;

/// 本模块所有公开操作的错误类型。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum A4afError {
    EmptyLink,
    NotFileLink,
    MalformedLink(&'static str),
    BadHash,
    BadSize,
    BadExpirationDate,
    ExpiredSources,
    InvalidPort,
    InvalidHostname(&'static str),
    RejectedLowId,
    UnknownFile(Hash16),
    DuplicateFile(Hash16),
    UnknownSource(SourceKey),
    InvalidState(&'static str),
    EmptyResolveQueue,
}

impl fmt::Display for A4afError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            A4afError::EmptyLink => write!(f, "empty ed2k link"),
            A4afError::NotFileLink => write!(f, "not an ed2k://|file| link"),
            A4afError::MalformedLink(s) => write!(f, "malformed ed2k link: {s}"),
            A4afError::BadHash => write!(f, "file hash must be 32 hex characters"),
            A4afError::BadSize => write!(f, "invalid or oversized file size"),
            A4afError::BadExpirationDate => write!(f, "invalid sources@YYMMDD expiration date"),
            A4afError::ExpiredSources => write!(f, "link sources have expired"),
            A4afError::InvalidPort => write!(f, "invalid source port"),
            A4afError::InvalidHostname(s) => write!(f, "invalid hostname: {s}"),
            A4afError::RejectedLowId => write!(f, "low ID source rejected"),
            A4afError::UnknownFile(h) => write!(f, "unknown download task {}", hex_hash(h)),
            A4afError::DuplicateFile(h) => write!(f, "download task already exists {}", hex_hash(h)),
            A4afError::UnknownSource(k) => write!(f, "unknown source {k:?}"),
            A4afError::InvalidState(s) => write!(f, "invalid A4AF state: {s}"),
            A4afError::EmptyResolveQueue => write!(f, "no pending hostname to resolve"),
        }
    }
}

impl std::error::Error for A4afError {}

// ---- 基础转换工具 ---------------------------------------------------------

/// 单个十六进制字符的值。
pub fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// 把 eMule 链接里的 32 字符 hash 转成 16 字节（`strmd4` 等价）。
pub fn parse_hash16(text: &str) -> Result<Hash16, A4afError> {
    let b = text.as_bytes();
    if b.len() != 32 {
        return Err(A4afError::BadHash);
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        let hi = hex_value(b[2 * i]).ok_or(A4afError::BadHash)?;
        let lo = hex_value(b[2 * i + 1]).ok_or(A4afError::BadHash)?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

/// 16 字节 hash 转为小写 hex 字符串（日志/错误消息用）。
pub fn hex_hash(hash: &Hash16) -> String {
    let mut s = String::with_capacity(32);
    for b in hash {
        s.push(char::from_digit((b >> 4) as u32, 16).unwrap());
        s.push(char::from_digit((b & 0x0f) as u32, 16).unwrap());
    }
    s
}

/// 严格点分 IPv4 解析；拒绝多余段、非十进制与 >255 的段。
pub fn parse_ipv4(text: &str) -> Option<[u8; 4]> {
    let mut parts = text.split('.');
    let mut out = [0u8; 4];
    for slot in &mut out {
        let p = parts.next()?;
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let v: u16 = p.parse().ok()?;
        if v > 255 {
            return None;
        }
        *slot = v as u8;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(out)
}

/// `inet_addr` 在 x86 上把点分四段按网络序装入整数（小端读取字节）。
pub fn inet_addr_v4(ip: [u8; 4]) -> u32 {
    u32::from_le_bytes(ip)
}

/// eMule `IsLowID(id) = id < 0x01000000`。
pub fn is_low_id(id: u32) -> bool {
    id < LOW_ID_LIMIT
}

/// eMule `IsGoodIP`：输入为网络序点分字节，按 `uint8(nIP)`（即最后一段）判定。
pub fn is_good_ip(ip: [u8; 4], filter_lan_ips: bool) -> bool {
    let c = ip[2];
    let d = ip[3];
    if d == 0 || d == 127 || d >= 224 {
        return false;
    }
    if filter_lan_ips && (d == 192 && c == 168 || d == 172 && (16..=31).contains(&c) || d == 10) {
        return false;
    }
    true
}

// ---- Source 身份 ----------------------------------------------------------

/// `CUpDownClient::Compare` 的键：优先 userhash，否则 IP:port / hostname:port。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceKey {
    UserHash(Hash16),
    Ip { ip: [u8; 4], port: u16 },
    /// hostname 统一小写保存用于去重；`Source.hostname` 保留原始拼写。
    Hostname { host: String, port: u16 },
}

/// source 的发现途径（对应 eMule `SourceFrom` 枚举）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceOrigin {
    Link,
    Search,
    Kad,
    Server,
    Url,
    HostnameResolution,
    Passive,
    Unknown,
}

/// 一条 source。`client_id` 是 eMule hybrid ID：高 ID =
/// `u32::from_be_bytes(ip)`（`ntohl(inet_addr)`），低 ID 原样保留。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub key: SourceKey,
    pub client_id: u32,
    pub port: u16,
    pub user_hash: Option<Hash16>,
    pub origin: SourceOrigin,
    /// 未解析的 hostname（link `sources` 或 `s=` URL）；本模块从不解析它。
    pub hostname: Option<String>,
    /// `s=` HTTP 源链接；解析后 eMule 用 `AddSource(url, ip)` 加入。
    pub url: Option<String>,
    pub requires_crypt: bool,
    pub supports_crypt: bool,
}

impl Source {
    /// 由 IP:port 构造 source。此处不剔除低 ID（KAD/server 低 ID 需 callback），
    /// 链接 source 的低 ID 过滤在 `parse_sources_segment` 中按 `inet_addr` 完成。
    pub fn from_ip(ip: [u8; 4], port: u16, origin: SourceOrigin) -> Result<Self, A4afError> {
        if port == 0 {
            return Err(A4afError::InvalidPort);
        }
        Ok(Source {
            key: SourceKey::Ip { ip, port },
            client_id: u32::from_be_bytes(ip),
            port,
            user_hash: None,
            origin,
            hostname: None,
            url: None,
            requires_crypt: false,
            supports_crypt: false,
        })
    }

    /// 由 hostname:port 构造 source；不做 DNS，保留原始 hostname。
    pub fn from_hostname(host: &str, port: u16, url: Option<String>) -> Result<Self, A4afError> {
        if host.is_empty() {
            return Err(A4afError::InvalidHostname("empty"));
        }
        if host.len() > MAX_UNRESOLVED_HOSTNAME_LEN {
            return Err(A4afError::InvalidHostname("longer than 512 bytes"));
        }
        if port == 0 {
            return Err(A4afError::InvalidPort);
        }
        Ok(Source {
            key: SourceKey::Hostname {
                host: host.to_ascii_lowercase(),
                port,
            },
            client_id: 0,
            port,
            user_hash: None,
            origin: if url.is_some() {
                SourceOrigin::Url
            } else {
                SourceOrigin::HostnameResolution
            },
            hostname: Some(host.to_string()),
            url,
            requires_crypt: false,
            supports_crypt: false,
        })
    }

    /// 设置 userhash；`Compare(true)` 时 userhash 成为去重键。
    pub fn with_user_hash(mut self, hash: Hash16) -> Self {
        self.key = SourceKey::UserHash(hash);
        self.user_hash = Some(hash);
        self
    }

    pub fn is_low_id(&self) -> bool {
        is_low_id(self.client_id)
    }

    pub fn ip(&self) -> Option<[u8; 4]> {
        match self.key {
            SourceKey::Ip { ip, .. } => Some(ip),
            _ => None,
        }
    }

    pub fn has_valid_hash(&self) -> bool {
        self.user_hash.is_some()
    }
}

// ---- ed2k:// 链接解析 -----------------------------------------------------

/// `sources@YYMMDD` 中的日期；`COleDateTime::valid` 等价校验。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LinkDate {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl LinkDate {
    /// 解析 6 位 `YYMMDD`，年份为 2000+YY。
    pub fn parse(yymmdd: &str) -> Result<Self, A4afError> {
        let b = yymmdd.as_bytes();
        if b.len() != 6 || !b.iter().all(|c| c.is_ascii_digit()) {
            return Err(A4afError::BadExpirationDate);
        }
        let two = |a: u8, c: u8| (a - b'0') * 10 + (c - b'0');
        let year = 2000 + two(b[0], b[1]) as u16;
        let month = two(b[2], b[3]);
        let day = two(b[4], b[5]);
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return Err(A4afError::BadExpirationDate);
        }
        Ok(LinkDate { year, month, day })
    }

    /// eMule：`bAllowSources = now < expirationDate`（相等即过期）。
    pub fn sources_expired(self, now: Self) -> bool {
        now >= self
    }
}

/// 闰年 2 月天数。
pub fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}

/// 链接 `sources` 段的解析结果，区分 IP 源与未解析 hostname 源。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkSources {
    pub ip_sources: Vec<Source>,
    pub hostname_sources: Vec<Source>,
    /// 被判为无效（缺端口/坏端口/低 ID/超长 hostname）的条目数。
    pub invalid: u32,
}

/// 解析 `sources` 段（如 `sources,1.2.3.4:4662,host.example:4662` 或
/// `sources@260101,1.2.3.4:4662`）。没有 `sources` 子串时返回空结果，
/// 与 eMule 的“没有可添加源”一致。
pub fn parse_sources_segment(segment: &str, now: LinkDate) -> Result<LinkSources, A4afError> {
    let mut out = LinkSources::default();
    let Some(pos) = segment.find("sources") else {
        return Ok(out);
    };
    let rest = &segment[pos + 7..];
    let bytes = rest.as_bytes();
    let mut start = 0usize;

    if bytes.first() == Some(&b'@') && bytes.len() > 7 {
        let expiry = LinkDate::parse(rest.get(1..7).unwrap_or(""))?;
        if expiry.sources_expired(now) {
            return Err(A4afError::ExpiredSources);
        }
        start = 7;
    }
    // eMule 无条件 `++pCh` 跳过 `sources` 之后的分隔逗号（没有则吞掉首字符）。
    if start < bytes.len() {
        start += 1;
    }
    if start >= bytes.len() {
        return Ok(out);
    }

    for raw in rest[start..].split(',') {
        if out.ip_sources.len() >= MAX_LINK_SOURCES {
            break;
        }
        let Some(colon) = raw.find(':') else {
            out.invalid += 1;
            continue;
        };
        let host = &raw[..colon];
        let port_text = &raw[colon + 1..];
        if port_text.is_empty() || !port_text.bytes().all(|c| c.is_ascii_digit()) {
            out.invalid += 1;
            continue;
        }
        let Ok(port32) = port_text.parse::<u32>() else {
            out.invalid += 1;
            continue;
        };
        if port32 == 0 || port32 > u16::MAX as u32 {
            out.invalid += 1;
            continue;
        }
        let port = port32 as u16;
        if let Some(ip) = parse_ipv4(host) {
            // eMule: `inet_addr` 结果上的 IsLowID 过滤 *.*.*.0 客户端。
            if is_low_id(inet_addr_v4(ip)) {
                out.invalid += 1;
                continue;
            }
            out.ip_sources.push(Source::from_ip(ip, port, SourceOrigin::Link)?);
        } else if host.len() > MAX_UNRESOLVED_HOSTNAME_LEN {
            out.invalid += 1;
        } else {
            out.hostname_sources.push(Source::from_hostname(host, port, None)?);
        }
    }
    Ok(out)
}

/// 解析 `s=` URL 源；对应 `URLClient.cpp:60 CUrlClient::SetUrl` 的限制。
pub fn parse_url_source(url: &str) -> Result<Source, A4afError> {
    if !url.to_ascii_lowercase().starts_with("http://") {
        return Err(A4afError::MalformedLink("s= source is not HTTP"));
    }
    let tail = &url[7..];
    let authority_end = tail.find(['/', '?', '#']).unwrap_or(tail.len());
    let authority = &tail[..authority_end];
    if authority.is_empty() || authority.contains('@') || authority.contains('[') {
        return Err(A4afError::InvalidHostname("bad authority"));
    }
    let (host, port) = match authority.rfind(':') {
        Some(p) => {
            let host = &authority[..p];
            let text = &authority[p + 1..];
            let n: u32 = text.parse().map_err(|_| A4afError::InvalidPort)?;
            if n == 0 || n > u16::MAX as u32 {
                return Err(A4afError::InvalidPort);
            }
            (host, n as u16)
        }
        None => (authority, 80),
    };
    if host.is_empty() {
        return Err(A4afError::InvalidHostname("empty"));
    }
    // `URLClient.cpp:103`：必须知道 URL path；`http://host/` 的 path 是 "/"，有效。
    if tail.as_bytes().get(authority_end) != Some(&b'/') {
        return Err(A4afError::MalformedLink("s= URL has no path"));
    }
    Source::from_hostname(host, port, Some(url.to_string()))
}

/// `CED2KFileLink::CreateLinkFromUrl` 的解析结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedFileLink {
    pub name: String,
    pub size: u64,
    pub file_id: Hash16,
    pub aich_hash: Option<String>,
    pub url_sources: Vec<Source>,
    pub sources: LinkSources,
}

/// 解析完整文件链接：`ed2k://|file|name|size|hash|/|sources,...|/`。
pub fn parse_file_link(link: &str, now: LinkDate) -> Result<ParsedFileLink, A4afError> {
    let trimmed = link.trim();
    if trimmed.is_empty() {
        return Err(A4afError::EmptyLink);
    }
    let tokens: Vec<&str> = trimmed.split('|').collect();
    if tokens.len() < 5 {
        return Err(A4afError::MalformedLink("too few fields"));
    }
    if !tokens[0].eq_ignore_ascii_case("ed2k://") || tokens[1] != "file" {
        return Err(A4afError::NotFileLink);
    }
    if tokens[2].is_empty() {
        return Err(A4afError::MalformedLink("empty file name"));
    }
    let size: u64 = tokens[3].parse().map_err(|_| A4afError::BadSize)?;
    if size == 0 || size > MAX_EMULE_FILE_SIZE {
        return Err(A4afError::BadSize);
    }
    let file_id = parse_hash16(tokens[4])?;

    let mut url_sources = Vec::new();
    let mut aich_hash = None;
    let mut ext = Vec::new();
    let mut in_ext = false;
    for token in tokens.iter().skip(5) {
        if *token == "/" {
            if in_ext {
                break;
            }
            in_ext = true;
            continue;
        }
        if in_ext {
            ext.push(*token);
            continue;
        }
        // 标准参数：'s=' URL 源、'h=' AICH root hash；'p=' hashset 不属于本任务。
        let (key, value) = match token.find('=') {
            Some(p) => (&token[..p], &token[p + 1..]),
            None => (*token, ""),
        };
        if key.starts_with('s') {
            url_sources.push(parse_url_source(value)?);
        } else if key.starts_with('h') && !value.is_empty() {
            aich_hash = Some(value.to_string());
        }
    }
    if !in_ext {
        return Err(A4afError::MalformedLink("missing '/' terminator"));
    }
    let sources = parse_sources_segment(&ext.join("|"), now)?;
    Ok(ParsedFileLink {
        name: tokens[2].to_string(),
        size,
        file_id,
        aich_hash,
        url_sources,
        sources,
    })
}

// ---- DownloadTask / 客户端状态 --------------------------------------------

/// `CPartFile::GetStatus()` 的状态子集。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskStatus {
    Paused,
    Ready,
    Empty,
    Stopped,
    Error,
}

/// `CUpDownClient::GetDownloadState()` 的子集。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    None,
    Connecting,
    WaitCallback,
    OnQueue,
    Connected,
    Downloading,
    NoNeededParts,
    RemoteQueueFull,
    TooManyConns,
    LowToLowIp,
    ReqHashSet,
    Error,
}

impl TaskState {
    /// `SwapToAnotherFile` 允许的候选状态集合。
    pub fn allows_swap(self) -> bool {
        matches!(
            self,
            TaskState::OnQueue
                | TaskState::NoNeededParts
                | TaskState::TooManyConns
                | TaskState::RemoteQueueFull
                | TaskState::Connected
        )
    }

    pub fn is_nnp(self) -> bool {
        self == TaskState::NoNeededParts
    }
}

/// 一个下载任务（CPartFile）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadTask {
    pub file_id: Hash16,
    pub name: String,
    pub size: u64,
    pub status: TaskStatus,
    /// `thePrefs.GetCategory(cat)->prio`。
    pub category_prio: i32,
    /// `GetDownPriority()`。
    pub down_prio: i32,
    pub category: i32,
    /// 仅在 extended controls + 同类别时参与字典序比较。
    pub alphabetical_order: bool,
    pub max_sources: u32,
    pub max_sources_soft: u32,
    pub valid_sources: u32,
    pub last_answered_ms: u64,
    /// `srclist`：当前正在请求该文件的源。
    pub sources: Vec<SourceKey>,
    /// `A4AFsrclist`：同一客户端请求了别的文件的源。
    pub a4af_sources: Vec<SourceKey>,
    /// `m_DeadSourceList`。
    pub dead_sources: Vec<SourceKey>,
}

impl DownloadTask {
    pub fn new(file_id: Hash16, name: impl Into<String>, size: u64) -> Self {
        DownloadTask {
            file_id,
            name: name.into(),
            size,
            status: TaskStatus::Ready,
            category_prio: 0,
            down_prio: 0,
            category: 0,
            alphabetical_order: false,
            max_sources: DEFAULT_MAX_SOURCES,
            max_sources_soft: DEFAULT_MAX_SOURCES_SOFT,
            valid_sources: 0,
            last_answered_ms: 0,
            sources: Vec::new(),
            a4af_sources: Vec::new(),
            dead_sources: Vec::new(),
        }
    }

    pub fn source_count(&self) -> u32 {
        self.sources.len() as u32
    }

    /// `GetStatus(false) == PS_READY || PS_EMPTY` 且未满。
    pub fn is_accepting_sources(&self) -> bool {
        matches!(self.status, TaskStatus::Ready | TaskStatus::Empty)
            && self.source_count() < self.max_sources
    }

    /// `RightFileHasHigherPrio(self, other)` 的镜像。
    pub fn has_higher_priority_than(&self, other: &Self) -> bool {
        right_file_has_higher_prio(Some(other), self)
    }
}

/// `CPartFile::RightFileHasHigherPrio(left, right)`：right 是否更优先。
pub fn right_file_has_higher_prio(left: Option<&DownloadTask>, right: &DownloadTask) -> bool {
    let Some(left) = left else {
        return true;
    };
    if right.category_prio != left.category_prio {
        return right.category_prio > left.category_prio;
    }
    if right.down_prio != left.down_prio {
        return right.down_prio > left.down_prio;
    }
    right.alphabetical_order
        && left.alphabetical_order
        && right.category == left.category
        && right.category != 0
        && right.name.to_ascii_lowercase() < left.name.to_ascii_lowercase()
}

/// 一个客户端（CUpDownClient）的 A4AF 相关状态。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceClient {
    pub source: Source,
    /// `m_reqfile`。
    pub request_file: Hash16,
    pub state: TaskState,
    /// `m_OtherRequests_list`。
    pub other_requests: Vec<Hash16>,
    /// `m_OtherNoNeeded_list`。
    pub other_no_needed: Vec<Hash16>,
    /// `m_DontSwap_list`：(file, timestamp_ms)。
    pub dont_swap: Vec<(Hash16, u64)>,
    /// `m_fileReaskTimes`：(file, timestamp_ms)。
    pub last_asked: Vec<(Hash16, u64)>,
    pub last_asked_for_sources_ms: u64,
    pub complete_source: bool,
    pub supports_source_exchange: bool,
    pub remote_queue_rank: u32,
}

impl SourceClient {
    pub fn new(source: Source, request_file: Hash16) -> Self {
        SourceClient {
            source,
            request_file,
            state: TaskState::None,
            other_requests: Vec::new(),
            other_no_needed: Vec::new(),
            dont_swap: Vec::new(),
            last_asked: Vec::new(),
            last_asked_for_sources_ms: 0,
            complete_source: false,
            supports_source_exchange: true,
            remote_queue_rank: 0,
        }
    }

    /// `DownloadClient.cpp:593 AddRequestForAnotherFile`：双 list 去重。
    pub fn add_request_for_another_file(&mut self, file: &Hash16) -> bool {
        if self.other_no_needed.contains(file) || self.other_requests.contains(file) {
            return false;
        }
        self.other_requests.push(*file);
        true
    }

    /// 把文件登记为 NNP（`DoSwap` 中旧文件按 `DS_NONEEDEDPARTS` 分流）。
    pub fn mark_no_needed(&mut self, file: &Hash16) -> bool {
        if self.other_no_needed.contains(file) || self.other_requests.contains(file) {
            return false;
        }
        self.other_no_needed.push(*file);
        true
    }

    /// `DownloadClient.cpp:1901 DontSwapTo`。
    pub fn dont_swap_to(&mut self, file: Hash16, now_ms: u64) {
        if let Some(entry) = self.dont_swap.iter_mut().find(|(f, _)| *f == file) {
            entry.1 = now_ms;
        } else {
            self.dont_swap.insert(0, (file, now_ms));
        }
    }

    pub fn last_asked_for(&self, file: &Hash16) -> u64 {
        self.last_asked
            .iter()
            .find(|(f, _)| f == file)
            .map_or(0, |(_, t)| *t)
    }

    /// `DownloadClient.cpp:1944 GetTimeUntilReask`。
    pub fn get_time_until_reask(
        &self,
        file: &Hash16,
        allow_short_reask_time: bool,
        use_given_nnp: bool,
        given_nnp: bool,
        now_ms: u64,
    ) -> u64 {
        let last = self.last_asked_for(file);
        if last == 0 {
            return 0;
        }
        let reask = if allow_short_reask_time || (*file == self.request_file && self.state == TaskState::None) {
            MIN_REQUESTTIME_MS
        } else if (use_given_nnp && given_nnp)
            || (*file == self.request_file && self.state.is_nnp())
            || (*file != self.request_file && self.other_no_needed.contains(file))
        {
            FILEREASKTIME_MS * 2
        } else {
            FILEREASKTIME_MS
        };
        if now_ms < last.saturating_add(reask) {
            reask - (now_ms - last)
        } else {
            0
        }
    }

    /// `DownloadClient.cpp:1915 IsSwapSuspended`。
    pub fn is_swap_suspended(
        &self,
        file: &Hash16,
        allow_short_reask_time: bool,
        file_is_nnp: bool,
        now_ms: u64,
    ) -> bool {
        if *file == self.request_file {
            return false;
        }
        if self.get_time_until_reask(file, allow_short_reask_time, true, file_is_nnp, now_ms) > 0 {
            return true;
        }
        match self.dont_swap.iter().find(|(f, _)| f == file) {
            Some((_, ts)) => now_ms < ts.saturating_add(PURGESOURCESWAPSTOP_MS),
            None => false,
        }
    }

    /// `DownloadClient.cpp:222 IsSourceRequestAllowed(partfile, sourceExchangeCheck)`。
    pub fn is_source_request_allowed(
        &self,
        task: &DownloadTask,
        req_file_valid_sources: u32,
        now_ms: u64,
        source_exchange_check: bool,
    ) -> bool {
        let tick = now_ms.saturating_add(CONNECTION_LATENCY_MS);
        let passed_client = tick.saturating_sub(self.last_asked_for_sources_ms);
        let passed_file = tick.saturating_sub(task.last_answered_ms);
        let never_asked = self.last_asked_for_sources_ms == 0;
        let mut sources = task.source_count();
        let mut valid = task.valid_sources;
        if task.file_id != self.request_file {
            sources += 1;
            valid += 1;
        }
        if !self.supports_source_exchange || task.max_sources_soft <= sources {
            return false;
        }
        let sx_ok = |v: u32| {
            !source_exchange_check
                || task.file_id == self.request_file
                || (v < req_file_valid_sources && req_file_valid_sources > 3)
        };
        let rare_ratio = (SOURCECLIENTREASKS_MS / SOURCECLIENTREASKF_MS) as u32;

        (!self.complete_source
            && (never_asked || passed_client > SOURCECLIENTREASKS_MS)
            && sources <= RARE_FILE / 5
            && sx_ok(valid))
            || (!self.complete_source
                && (never_asked || passed_client > SOURCECLIENTREASKS_MS)
                && (sources <= RARE_FILE
                    || ((!source_exchange_check || task.file_id == self.request_file)
                        && sources <= RARE_FILE / 2 + valid))
                && passed_file > SOURCECLIENTREASKF_MS
                && (!source_exchange_check
                    || task.file_id == self.request_file
                    || (valid < rare_ratio && valid < req_file_valid_sources)))
            || ((never_asked
                || passed_client > SOURCECLIENTREASKS_MS * MINCOMMONPENALTY as u64)
                && passed_file > SOURCECLIENTREASKF_MS * MINCOMMONPENALTY as u64
                && (!source_exchange_check
                    || task.file_id == self.request_file
                    || (valid < rare_ratio && valid < req_file_valid_sources)))
    }
}

// ---- A4AF 判定 ------------------------------------------------------------

/// `SwapToAnotherFile` 的调用原因（对应各调用点传入的 reason 文本）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapReason {
    NewA4afSource,
    BeforeTcpReask,
    NoNeededParts,
    SourceSaidFileNotFound,
    SourceSaidDifferentFile,
    PeriodicCheck,
    RemovingSource,
    Manual,
}

/// `SwapToAnotherFile` 的参数集合。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapRequest {
    pub reason: SwapReason,
    pub ignore_no_needed: bool,
    pub ignore_suspensions: bool,
    pub remove_completely: bool,
    pub to_file: Option<Hash16>,
    pub allow_same: bool,
    pub is_about_to_ask: bool,
    /// `thePrefs.GetA4AFSaveCpu()`。
    pub save_cpu: bool,
}

impl SwapRequest {
    /// `CheckAndAddSource` / `CheckAndAddKnownSource` 的调用参数。
    pub fn new_a4af_source() -> Self {
        SwapRequest {
            reason: SwapReason::NewA4afSource,
            ignore_no_needed: false,
            ignore_suspensions: false,
            remove_completely: false,
            to_file: None,
            allow_same: true,
            is_about_to_ask: false,
            save_cpu: false,
        }
    }

    /// `AskForDownload` / `SendFileRequest` 的调用参数。
    pub fn before_reask() -> Self {
        SwapRequest {
            reason: SwapReason::BeforeTcpReask,
            ignore_no_needed: true,
            ignore_suspensions: false,
            remove_completely: false,
            to_file: None,
            allow_same: true,
            is_about_to_ask: true,
            save_cpu: false,
        }
    }
}

/// `SwapToAnotherFile` 的前置闸门结果。
pub fn should_attempt_swap(
    req: &SwapRequest,
    state: TaskState,
    time_until_reask_ms: u64,
    other_requests_empty: bool,
    other_no_needed_empty: bool,
) -> Result<bool, A4afError> {
    if !req.remove_completely && req.allow_same && req.save_cpu {
        return Ok(false); // prefs: keep the old source
    }
    if !req.remove_completely
        && !req.ignore_suspensions
        && req.allow_same
        && time_until_reask_ms > 0
        && (state != TaskState::NoNeededParts || other_requests_empty)
    {
        return Ok(false);
    }
    if !req.remove_completely {
        if req.allow_same && other_requests_empty && other_no_needed_empty {
            return Ok(false);
        }
        if !state.allows_swap() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// 是否处于 aggressive 模式（`SwapToAnotherFile:1610`）。
pub fn is_aggressive(req: &SwapRequest) -> bool {
    req.remove_completely || !req.allow_same || req.is_about_to_ask
}

/// `SwapToRightFile` 的可观测评分。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapScore {
    pub candidate: Hash16,
    pub is_nnp: bool,
    /// 候选还有空间：普通 `count < max`；NNP `count*5 < max*4`。
    pub has_room: bool,
    /// 当前目标即将被删除，可抢占。
    pub current_overload: bool,
    pub swap_suspended: bool,
    pub higher_prio: bool,
    pub source_request_allowed: bool,
    pub reask_wait_ms: u64,
}

/// 计算单个候选的 A4AF 评分（不做变更）。
pub fn score_candidate(
    client: &SourceClient,
    swap_to: Option<&DownloadTask>,
    candidate: &DownloadTask,
    candidate_is_nnp: bool,
    req_valid_sources: u32,
    ignore_suspensions: bool,
    aggressive: bool,
    now_ms: u64,
) -> SwapScore {
    SwapScore {
        candidate: candidate.file_id,
        is_nnp: candidate_is_nnp,
        has_room: if candidate_is_nnp {
            candidate.source_count() * 5 < candidate.max_sources * 4
        } else {
            candidate.source_count() < candidate.max_sources
        },
        current_overload: swap_to.is_some_and(|t| {
            t.source_count() > t.max_sources
                || (t.source_count() * 5 >= t.max_sources * 4
                    && t.file_id == client.request_file
                    && matches!(client.state, TaskState::LowToLowIp | TaskState::RemoteQueueFull))
        }),
        swap_suspended: candidate.file_id != client.request_file
            && !ignore_suspensions
            && client.is_swap_suspended(&candidate.file_id, aggressive, candidate_is_nnp, now_ms),
        higher_prio: right_file_has_higher_prio(swap_to, candidate),
        source_request_allowed: client.is_source_request_allowed(
            candidate,
            req_valid_sources,
            now_ms,
            false,
        ),
        reask_wait_ms: client.get_time_until_reask(
            &candidate.file_id,
            aggressive,
            true,
            candidate_is_nnp,
            now_ms,
        ),
    }
}

/// `CUpDownClient::SwapToRightFile` 的判定：候选是否优于当前目标。
pub fn swap_to_right_file(
    client: &SourceClient,
    swap_to: Option<&DownloadTask>,
    swap_to_is_nnp: bool,
    candidate: &DownloadTask,
    candidate_is_nnp: bool,
    ignore_suspensions: bool,
    aggressive: bool,
    req_valid_sources: u32,
    now_ms: u64,
    source_exchange_tick: bool,
) -> Result<bool, A4afError> {
    if swap_to.is_none() {
        return Ok(true);
    }
    let score = score_candidate(
        client,
        swap_to,
        candidate,
        candidate_is_nnp,
        req_valid_sources,
        ignore_suspensions,
        aggressive,
        now_ms,
    );
    if !score.has_room {
        return Ok(false);
    }
    if score.current_overload {
        return Ok(true);
    }
    if score.swap_suspended {
        return Ok(false);
    }

    let all_nnp_reask = FILEREASKTIME_MS
        .saturating_mul(2)
        .saturating_mul(client.other_no_needed.len() as u64 + u64::from(client.state.is_nnp()));
    let cur_asked = client.last_asked_for(&candidate.file_id);
    let swap_asked = swap_to.map_or(0, |t| client.last_asked_for(&t.file_id));
    let cur_reask = cur_asked.saturating_add(all_nnp_reask);

    let better = (!swap_to_is_nnp
        && (!candidate_is_nnp || cur_asked == 0 || now_ms >= cur_reask)
        && score.higher_prio)
        || (swap_to_is_nnp
            && candidate_is_nnp
            && (swap_asked != 0
                && (cur_asked == 0
                    || (swap_asked > cur_asked
                        && (now_ms >= cur_reask
                            || (score.higher_prio
                                && now_ms < swap_asked.saturating_add(all_nnp_reask)))))
                || score.higher_prio && swap_asked == 0 && cur_asked == 0))
        || (swap_to_is_nnp && !candidate_is_nnp);
    if !better {
        return Ok(false);
    }

    let cur_sx_ok = score.source_request_allowed
        && (candidate.file_id == client.request_file || source_exchange_tick);
    if cur_sx_ok || (client.state == TaskState::OnQueue && client.remote_queue_rank <= 50) {
        return Ok(true);
    }

    // Source-exchange 特殊分支（SwapToRightFile:1574-1583）。
    let swap_sx_ok = swap_to.is_some_and(|t| {
        client.is_source_request_allowed(t, req_valid_sources, now_ms, true)
            && (t.file_id == client.request_file || source_exchange_tick)
    });
    if client.is_source_request_allowed(candidate, req_valid_sources, now_ms, true)
        && (candidate.file_id == client.request_file || source_exchange_tick)
        && !swap_sx_ok
        && (client.state != TaskState::OnQueue || client.remote_queue_rank > 50)
    {
        return Ok(true);
    }
    Ok(false)
}

/// `SwapToAnotherFile` 的最终决策（尚未应用）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapDecision {
    KeepCurrent,
    SwapTo(Hash16),
}

/// `AddOutcome` / `LinkAddOutcome` 的复用结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddOutcome {
    Added,
    Duplicate,
    Reused {
        existing_file: Hash16,
        swap: SwapDecision,
    },
    Rejected(&'static str),
}

// ---- hostname resolve 回调占位 --------------------------------------------

/// 一条待解析 hostname（对应 `Hostname_Entry`：fileid/hostname/port/url）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingHostname {
    pub file_id: Hash16,
    pub hostname: String,
    pub port: u16,
    pub url: Option<String>,
    /// 本模块永远为 `None`：不发起 DNS 查询。
    pub resolved_ip: Option<[u8; 4]>,
}

/// `CSourceHostnameResolveWnd::OnHostnameResolved` 的回调占位。
/// 真实 eMule 在此把解析出的 IP 交给 `AddSources`/`AddSource`；本模块一律
/// 传入 `resolved_ip = None`，hostname 原样保留。
pub trait HostnameResolveCallback {
    fn on_resolved(
        &self,
        file_id: &Hash16,
        hostname: &str,
        port: u16,
        url: Option<&str>,
        resolved_ip: Option<[u8; 4]>,
    );
}

/// 默认回调：只记录调用，保留 hostname，不解析。
#[derive(Clone, Copy, Debug, Default)]
pub struct KeepHostnameCallback;

impl HostnameResolveCallback for KeepHostnameCallback {
    fn on_resolved(
        &self,
        _file_id: &Hash16,
        _hostname: &str,
        _port: u16,
        _url: Option<&str>,
        _resolved_ip: Option<[u8; 4]>,
    ) {
    }
}

/// 测试/审计用回调：通过 `RefCell` 记录每次回调的参数。
#[derive(Clone, Debug, Default)]
pub struct RecordingResolveCallback {
    pub calls: std::cell::RefCell<Vec<(Hash16, String, u16, Option<String>, Option<[u8; 4]>)>>,
}

impl HostnameResolveCallback for RecordingResolveCallback {
    fn on_resolved(
        &self,
        file_id: &Hash16,
        hostname: &str,
        port: u16,
        url: Option<&str>,
        resolved_ip: Option<[u8; 4]>,
    ) {
        self.calls.borrow_mut().push((
            *file_id,
            hostname.to_string(),
            port,
            url.map(str::to_string),
            resolved_ip,
        ));
    }
}

/// `CSourceHostnameResolveWnd`：串行 hostname 队列（无真实 DNS）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostnameResolveQueue {
    pub pending: Vec<PendingHostname>,
}

impl HostnameResolveQueue {
    /// `AddToResolve`：校验 + 同 file/host/port 去重。
    pub fn add_to_resolve(
        &mut self,
        file_id: Hash16,
        hostname: &str,
        port: u16,
        url: Option<String>,
    ) -> Result<(), A4afError> {
        if hostname.is_empty() || hostname.len() > MAX_UNRESOLVED_HOSTNAME_LEN {
            return Err(A4afError::InvalidHostname("empty or over 512 bytes"));
        }
        if port == 0 {
            return Err(A4afError::InvalidPort);
        }
        if self.pending.iter().any(|e| {
            e.file_id == file_id
                && e.hostname.eq_ignore_ascii_case(hostname)
                && e.port == port
        }) {
            return Ok(());
        }
        self.pending.push(PendingHostname {
            file_id,
            hostname: hostname.to_string(),
            port,
            url,
            resolved_ip: None,
        });
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// 取出队首并调用回调；`resolved_ip` 恒为 `None`。
    pub fn resolve_next(
        &mut self,
        callback: &dyn HostnameResolveCallback,
    ) -> Result<PendingHostname, A4afError> {
        if self.pending.is_empty() {
            return Err(A4afError::EmptyResolveQueue);
        }
        let entry = self.pending.remove(0);
        callback.on_resolved(
            &entry.file_id,
            &entry.hostname,
            entry.port,
            entry.url.as_deref(),
            entry.resolved_ip,
        );
        Ok(entry)
    }
}

// ---- 顶层管理器 -----------------------------------------------------------

/// 链接加入结果（对应 `AddFileLinkToDownload` 的三段动作）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkAddOutcome {
    pub file_id: Hash16,
    pub task_added: bool,
    pub source_outcomes: Vec<AddOutcome>,
    pub queued_hostnames: usize,
}

/// 持有下载任务、source 客户端与 hostname 队列的顶层对象。
#[derive(Clone, Debug)]
pub struct SourceManager {
    pub tasks: Vec<DownloadTask>,
    pub clients: Vec<SourceClient>,
    pub global_dead_sources: Vec<SourceKey>,
    pub own_user_hash: Option<Hash16>,
    pub crypt_supported: bool,
    pub crypt_required: bool,
    pub filter_lan_ips: bool,
    pub hostname_queue: HostnameResolveQueue,
}

impl Default for SourceManager {
    fn default() -> Self {
        SourceManager {
            tasks: Vec::new(),
            clients: Vec::new(),
            global_dead_sources: Vec::new(),
            own_user_hash: None,
            crypt_supported: true,
            crypt_required: false,
            filter_lan_ips: true,
            hostname_queue: HostnameResolveQueue::default(),
        }
    }
}

impl SourceManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// `AddDownload`：按 file_id 去重。
    pub fn add_task(&mut self, task: DownloadTask) -> Result<(), A4afError> {
        if self.tasks.iter().any(|t| t.file_id == task.file_id) {
            return Err(A4afError::DuplicateFile(task.file_id));
        }
        self.tasks.push(task);
        Ok(())
    }

    pub fn task(&self, file_id: &Hash16) -> Result<&DownloadTask, A4afError> {
        self.tasks
            .iter()
            .find(|t| &t.file_id == file_id)
            .ok_or(A4afError::UnknownFile(*file_id))
    }

    pub fn client(&self, key: &SourceKey) -> Option<&SourceClient> {
        self.clients.iter().find(|c| &c.source.key == key)
    }

    /// `CheckAndAddSource`（临时源路径）。
    pub fn check_and_add_source(
        &mut self,
        file_id: &Hash16,
        source: Source,
        now_ms: u64,
    ) -> Result<AddOutcome, A4afError> {
        self.add_source_common(file_id, source, now_ms, false, true, false)
    }

    /// `CheckAndAddKnownSource`（已知源路径）。
    pub fn check_and_add_known_source(
        &mut self,
        file_id: &Hash16,
        source: Source,
        now_ms: u64,
        ignore_glob_dead_list: bool,
    ) -> Result<AddOutcome, A4afError> {
        self.add_source_common(file_id, source, now_ms, ignore_glob_dead_list, false, true)
    }

    fn add_source_common(
        &mut self,
        file_id: &Hash16,
        source: Source,
        now_ms: u64,
        ignore_glob_dead_list: bool,
        check_own_hash: bool,
        check_ip: bool,
    ) -> Result<AddOutcome, A4afError> {
        let ti = self
            .tasks
            .iter()
            .position(|t| &t.file_id == file_id)
            .ok_or(A4afError::UnknownFile(*file_id))?;
        if self.tasks[ti].status == TaskStatus::Stopped {
            return Ok(AddOutcome::Rejected("stopped"));
        }
        if check_own_hash
            && source.user_hash.is_some()
            && source.user_hash == self.own_user_hash
        {
            return Ok(AddOutcome::Rejected("own userhash"));
        }
        let dead_global = self.global_dead_sources.contains(&source.key);
        let dead_local = self.tasks[ti].dead_sources.contains(&source.key);
        if (dead_global && !ignore_glob_dead_list) || dead_local {
            return Ok(AddOutcome::Rejected("dead source"));
        }
        if (source.requires_crypt && (!self.crypt_supported || !source.has_valid_hash()))
            || (self.crypt_required && (!source.supports_crypt || !source.has_valid_hash()))
        {
            return Ok(AddOutcome::Rejected("crypt mismatch"));
        }
        if check_ip && !source.is_low_id() {
            if let Some(ip) = source.ip() {
                if !is_good_ip(ip, self.filter_lan_ips) {
                    return Ok(AddOutcome::Rejected("bad IP"));
                }
            }
        }

        // Compare(true)/Compare(false) 的等价：遍历所有文件的 srclist。
        let mut owner = None;
        for (i, task) in self.tasks.iter().enumerate() {
            if task.sources.contains(&source.key) {
                owner = Some(i);
                break;
            }
        }
        if let Some(oi) = owner {
            if oi == ti {
                return Ok(AddOutcome::Duplicate);
            }
            let existing_file = self.tasks[oi].file_id;
            let ci = match self.clients.iter().position(|c| c.source.key == source.key) {
                Some(ci) => ci,
                None => {
                    self.clients.push(SourceClient::new(source.clone(), existing_file));
                    self.clients.len() - 1
                }
            };
            self.clients[ci].add_request_for_another_file(file_id);
            let swap = if self.clients[ci].state != TaskState::Connected {
                self.decide_swap(&source.key, file_id, now_ms)?
            } else {
                SwapDecision::KeepCurrent
            };
            return Ok(AddOutcome::Reused {
                existing_file,
                swap,
            });
        }

        if self.tasks[ti].a4af_sources.contains(&source.key) {
            let existing_file = self
                .clients
                .iter()
                .find(|c| c.source.key == source.key)
                .map_or(*file_id, |c| c.request_file);
            return Ok(AddOutcome::Reused {
                existing_file,
                swap: SwapDecision::KeepCurrent,
            });
        }

        self.tasks[ti].sources.push(source.key.clone());
        self.clients.push(SourceClient::new(source, *file_id));
        Ok(AddOutcome::Added)
    }

    /// `SwapToAnotherFile` 的只读决策（不改动任务/客户端）。
    pub fn decide_swap(
        &self,
        key: &SourceKey,
        requester: &Hash16,
        now_ms: u64,
    ) -> Result<SwapDecision, A4afError> {
        let ci = self
            .clients
            .iter()
            .position(|c| &c.source.key == key)
            .ok_or_else(|| A4afError::UnknownSource(key.clone()))?;
        let client = &self.clients[ci];
        if !client.other_requests.contains(requester)
            && !client.other_no_needed.contains(requester)
        {
            return Ok(SwapDecision::KeepCurrent);
        }
        let req = SwapRequest::new_a4af_source();
        let wait = client.get_time_until_reask(&client.request_file, false, false, false, now_ms);
        if !should_attempt_swap(
            &req,
            client.state,
            wait,
            client.other_requests.is_empty(),
            client.other_no_needed.is_empty(),
        )? {
            return Ok(SwapDecision::KeepCurrent);
        }
        let req_valid = self
            .tasks
            .iter()
            .find(|t| t.file_id == client.request_file)
            .map_or(0, |t| t.valid_sources);
        let aggressive = is_aggressive(&req);

        let mut best = client.request_file;
        let mut best_is_nnp = client.state.is_nnp();
        let lists: [(bool, &Vec<Hash16>); 2] = [
            (false, &client.other_requests),
            (true, &client.other_no_needed),
        ];
        for (is_nnp, list) in lists {
            for fid in list {
                let Some(candidate) = self.tasks.iter().find(|t| &t.file_id == fid) else {
                    continue;
                };
                if !matches!(candidate.status, TaskStatus::Ready | TaskStatus::Empty) {
                    continue;
                }
                let best_task = self.tasks.iter().find(|t| &t.file_id == &best);
                if swap_to_right_file(
                    client,
                    best_task,
                    best_is_nnp,
                    candidate,
                    is_nnp,
                    req.ignore_suspensions,
                    aggressive,
                    req_valid,
                    now_ms,
                    false,
                )? {
                    best = *fid;
                    best_is_nnp = is_nnp;
                }
            }
        }
        if best == client.request_file {
            Ok(SwapDecision::KeepCurrent)
        } else {
            Ok(SwapDecision::SwapTo(best))
        }
    }

    /// `CUpDownClient::DoSwap`：把 source 从 `from` 移到 `to`。
    pub fn apply_swap(
        &mut self,
        key: &SourceKey,
        from: &Hash16,
        to: &Hash16,
        remove_completely: bool,
    ) -> Result<SwapDecision, A4afError> {
        let fi = self
            .tasks
            .iter()
            .position(|t| &t.file_id == from)
            .ok_or(A4afError::UnknownFile(*from))?;
        let ti = self
            .tasks
            .iter()
            .position(|t| &t.file_id == to)
            .ok_or(A4afError::UnknownFile(*to))?;
        let ci = self
            .clients
            .iter()
            .position(|c| &c.source.key == key)
            .ok_or_else(|| A4afError::UnknownSource(key.clone()))?;
        if &self.clients[ci].request_file != from {
            return Err(A4afError::InvalidState("source is not requesting from-file"));
        }
        self.tasks[fi].sources.retain(|k| k != key);
        self.tasks[ti].a4af_sources.retain(|k| k != key);
        let state = self.clients[ci].state;
        if !remove_completely {
            if state.is_nnp() {
                self.clients[ci].mark_no_needed(from);
            } else {
                self.clients[ci].add_request_for_another_file(from);
            }
        } else {
            self.clients[ci].last_asked.retain(|(f, _)| f != from);
        }
        self.clients[ci].state = TaskState::None;
        self.clients[ci].request_file = *to;
        self.clients[ci].other_requests.retain(|f| f != to);
        self.clients[ci].other_no_needed.retain(|f| f != to);
        if !self.tasks[ti].sources.contains(key) {
            self.tasks[ti].sources.push(key.clone());
        }
        Ok(SwapDecision::SwapTo(*to))
    }

    /// 把解析出的 hostname 源登记到 resolve 队列（`AddToResolve`）。
    /// 返回**实际新入队**的条目数（同 file/host/port 重复项被去重）。
    pub fn queue_hostname_sources(
        &mut self,
        file_id: &Hash16,
        sources: &[Source],
    ) -> Result<usize, A4afError> {
        let before = self.hostname_queue.len();
        for s in sources {
            let Some(host) = s.hostname.as_deref() else {
                continue;
            };
            self.hostname_queue
                .add_to_resolve(*file_id, host, s.port, s.url.clone())?;
        }
        Ok(self.hostname_queue.len() - before)
    }

    /// `CDownloadQueue::AddFileLinkToDownload` 的等价入口。
    pub fn add_file_link(
        &mut self,
        link: &str,
        now: LinkDate,
        now_ms: u64,
    ) -> Result<LinkAddOutcome, A4afError> {
        let parsed = parse_file_link(link, now)?;
        let mut task_added = false;
        if let Some(task) = self.tasks.iter_mut().find(|t| t.file_id == parsed.file_id) {
            // CompareRelaxed：hash 已相同，size 必须一致，否则不加源。
            if task.size != parsed.size {
                return Err(A4afError::MalformedLink("file identifier mismatch"));
            }
        } else {
            self.tasks.push(DownloadTask::new(
                parsed.file_id,
                parsed.name.clone(),
                parsed.size,
            ));
            task_added = true;
        }

        let mut source_outcomes = Vec::new();
        for source in parsed.sources.ip_sources.iter().cloned() {
            source_outcomes.push(self.check_and_add_source(&parsed.file_id, source, now_ms)?);
        }
        let mut hostname_sources = parsed.sources.hostname_sources.clone();
        hostname_sources.extend(parsed.url_sources.iter().cloned());
        let queued_hostnames = self.queue_hostname_sources(&parsed.file_id, &hostname_sources)?;

        Ok(LinkAddOutcome {
            file_id: parsed.file_id,
            task_added,
            source_outcomes,
            queued_hostnames,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H_A: Hash16 = [
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f, 0x10,
    ];
    const H_B: Hash16 = [
        0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e,
        0x1f, 0x20,
    ];
    const NOW: LinkDate = LinkDate {
        year: 2026,
        month: 12,
        day: 3,
    };

    fn hash_hex(h: Hash16) -> String {
        hex_hash(&h)
    }

    fn ip_source(ip: [u8; 4], port: u16) -> Source {
        Source::from_ip(ip, port, SourceOrigin::Link).unwrap()
    }

    fn two_task_manager() -> (SourceManager, Hash16, Hash16) {
        let mut m = SourceManager::new();
        let a = DownloadTask::new(H_A, "a.iso", 1000);
        let mut b = DownloadTask::new(H_B, "b.iso", 2000);
        b.category_prio = 5; // B 比 A 优先，便于触发 swap
        m.add_task(a).unwrap();
        m.add_task(b).unwrap();
        (m, H_A, H_B)
    }

    #[test]
    fn link_sources_are_parsed_with_hostname_and_invalid_counts() {
        let link = format!(
            "ed2k://|file|test.bin|1000|{}|/|sources,1.2.3.4:4662,host.example:4662,bad-source,1.2.3.5:0|/",
            hash_hex(H_A)
        );
        let parsed = parse_file_link(&link, NOW).unwrap();
        assert_eq!(parsed.file_id, H_A);
        assert_eq!(parsed.size, 1000);
        assert_eq!(parsed.sources.ip_sources.len(), 1);
        assert_eq!(parsed.sources.ip_sources[0].ip(), Some([1, 2, 3, 4]));
        assert_eq!(parsed.sources.ip_sources[0].port, 4662);
        assert_eq!(parsed.sources.hostname_sources.len(), 1);
        assert_eq!(parsed.sources.hostname_sources[0].hostname.as_deref(), Some("host.example"));
        assert_eq!(parsed.sources.hostname_sources[0].port, 4662);
        assert_eq!(parsed.sources.invalid, 2); // 无端口 + 端口 0
    }

    #[test]
    fn link_sources_url_param_and_expiry() {
        let link = format!(
            "ed2k://|file|f.bin|2048|{}|s=http://web.example/f.bin|/|sources@270101,1.2.3.4:4662|/",
            hash_hex(H_A)
        );
        let parsed = parse_file_link(&link, NOW).unwrap();
        assert_eq!(parsed.url_sources.len(), 1);
        assert_eq!(parsed.url_sources[0].url.as_deref(), Some("http://web.example/f.bin"));
        assert_eq!(parsed.url_sources[0].hostname.as_deref(), Some("web.example"));
        assert_eq!(parsed.url_sources[0].port, 80);
        assert_eq!(parsed.sources.ip_sources.len(), 1);

        // 过期日期早于 now -> 拒绝；日期晚于 now -> 放行。
        let expired = format!(
            "ed2k://|file|f.bin|2048|{}|/|sources@251231,1.2.3.4:4662|/",
            hash_hex(H_A)
        );
        assert_eq!(
            parse_file_link(&expired, NOW),
            Err(A4afError::ExpiredSources)
        );
        let future = format!(
            "ed2k://|file|f.bin|2048|{}|/|sources@270101,1.2.3.4:4662|/",
            hash_hex(H_A)
        );
        assert!(parse_file_link(&future, NOW).is_ok());
    }

    #[test]
    fn low_id_sources_are_filtered_from_links() {
        // eMule `inet_addr("1.2.3.0")` 的整数 < 0x01000000 -> 低 ID，被过滤。
        let seg = "sources,1.2.3.0:4662,1.2.3.4:4662,5.0.0.0:4662";
        let parsed = parse_sources_segment(seg, NOW).unwrap();
        assert_eq!(parsed.ip_sources.len(), 1);
        assert_eq!(parsed.ip_sources[0].ip(), Some([1, 2, 3, 4]));
        assert_eq!(parsed.invalid, 2);
        assert!(is_low_id(5));
        assert!(!is_low_id(u32::from_be_bytes([1, 2, 3, 4])));
    }

    #[test]
    fn multiple_files_sharing_a_source_trigger_a4af() {
        let (mut m, fa, fb) = two_task_manager();
        let src = ip_source([1, 2, 3, 4], 4662);
        assert_eq!(
            m.check_and_add_source(&fa, src.clone(), 0).unwrap(),
            AddOutcome::Added
        );
        // 真实 eMule 中该客户端正在为别的文件下载，状态不会是 DS_NONE。
        m.clients[0].state = TaskState::OnQueue;

        // 同一 source 出现在另一文件 -> 复用 + A4AF 请求，不重复建客户端。
        let outcome = m.check_and_add_source(&fb, src.clone(), 0).unwrap();
        match &outcome {
            AddOutcome::Reused { existing_file, swap } => {
                assert_eq!(*existing_file, fa);
                assert_eq!(*swap, SwapDecision::SwapTo(fb));
            }
            other => panic!("expected reuse with A4AF, got {other:?}"),
        }
        assert_eq!(m.clients.len(), 1);
        let key = &src.key;
        let client = m.client(key).unwrap();
        assert!(client.other_requests.contains(&fb));
        assert_eq!(client.request_file, fa);
        assert!(!m.task(&fb).unwrap().sources.contains(key));
        assert!(m.task(&fa).unwrap().sources.contains(key));
    }

    #[test]
    fn duplicate_source_is_deduped_without_swap() {
        let (mut m, fa, _) = two_task_manager();
        let src = ip_source([5, 6, 7, 8], 4662);
        assert_eq!(
            m.check_and_add_source(&fa, src.clone(), 0).unwrap(),
            AddOutcome::Added
        );
        assert_eq!(
            m.check_and_add_source(&fa, src, 0).unwrap(),
            AddOutcome::Duplicate
        );
        assert_eq!(m.task(&fa).unwrap().sources.len(), 1);
        assert_eq!(m.clients.len(), 1);
    }

    #[test]
    fn a4af_does_not_trigger_when_saving_cpu_or_reask_pending() {
        let req = SwapRequest::new_a4af_source();
        let mut save = req;
        save.save_cpu = true;
        assert!(!should_attempt_swap(&save, TaskState::Connected, 0, false, false).unwrap());
        // re-ask 未到 + 非 NNP -> 不触发。
        assert!(!should_attempt_swap(&req, TaskState::Connected, 1000, false, false).unwrap());
        // 没有任何其它文件 -> 不触发。
        assert!(!should_attempt_swap(&req, TaskState::Connected, 0, true, true).unwrap());
        // 错误状态 -> 不触发。
        assert!(!should_attempt_swap(&req, TaskState::Downloading, 0, false, false).unwrap());
        // 合法：连接到队列且有其它文件 -> 触发。
        assert!(should_attempt_swap(&req, TaskState::OnQueue, 0, false, false).unwrap());
    }

    #[test]
    fn right_file_priority_and_nnp_scoring() {
        let low = DownloadTask::new(H_A, "low", 10);
        let mut high = DownloadTask::new(H_B, "high", 10);
        high.category_prio = 9;
        assert!(right_file_has_higher_prio(Some(&low), &high));
        assert!(!right_file_has_higher_prio(Some(&high), &low));

        let src = ip_source([9, 9, 9, 9], 4662);
        let mut client = SourceClient::new(src, H_A);
        client.state = TaskState::OnQueue;
        client.state = TaskState::OnQueue;
        let score = score_candidate(&client, Some(&low), &high, false, 0, false, false, 0);
        assert!(score.higher_prio);
        assert!(score.has_room);
        assert!(!score.swap_suspended);
        assert!(client.is_source_request_allowed(&high, 0, 0, false));
    }

    #[test]
    fn applying_swap_moves_the_source_and_keeps_a4af_entry() {
        let (mut m, fa, fb) = two_task_manager();
        let src = ip_source([4, 3, 2, 1], 4662);
        m.check_and_add_source(&fa, src.clone(), 0).unwrap();
        m.clients[0].state = TaskState::OnQueue;
        m.check_and_add_source(&fb, src.clone(), 0).unwrap();
        let decision = m.decide_swap(&src.key, &fb, 0).unwrap();
        assert_eq!(decision, SwapDecision::SwapTo(fb));
        assert_eq!(
            m.apply_swap(&src.key, &fa, &fb, false).unwrap(),
            SwapDecision::SwapTo(fb)
        );
        assert!(!m.task(&fa).unwrap().sources.contains(&src.key));
        assert!(m.task(&fb).unwrap().sources.contains(&src.key));
        let client = m.client(&src.key).unwrap();
        assert_eq!(client.request_file, fb);
        assert_eq!(client.state, TaskState::None);
        assert!(client.other_requests.contains(&fa));
    }

    #[test]
    fn hostname_sources_stay_unresolved_and_queue_is_deduplicated() {
        let (mut m, fa, _) = two_task_manager();
        let h1 = Source::from_hostname("Example.COM", 4662, None).unwrap();
        let h2 = Source::from_hostname("example.com", 4662, None).unwrap();
        assert_eq!(h1.key, h2.key); // DNS 名称大小写不敏感，去重
        assert_eq!(m.queue_hostname_sources(&fa, &[h1.clone(), h2]).unwrap(), 1);
        assert_eq!(m.hostname_queue.len(), 1);

        let cb = RecordingResolveCallback::default();
        let entry = m.hostname_queue.resolve_next(&cb).unwrap();
        assert_eq!(entry.hostname, "Example.COM"); // 原始拼写保留
        assert_eq!(entry.resolved_ip, None); // 不解析
        assert_eq!(cb.calls.borrow().len(), 1);
        assert_eq!(cb.calls.borrow()[0].1, "Example.COM");
        assert_eq!(
            m.hostname_queue.resolve_next(&KeepHostnameCallback),
            Err(A4afError::EmptyResolveQueue)
        );
    }

    #[test]
    fn add_file_link_wires_ip_hostname_and_url_sources() {
        let mut m = SourceManager::new();
        let link = format!(
            "ed2k://|file|movie.bin|4096|{}|s=http://web.example/movie.bin|/|sources,1.2.3.4:4662,host.example:4662|/",
            hash_hex(H_A)
        );
        let outcome = m.add_file_link(&link, NOW, 0).unwrap();
        assert!(outcome.task_added);
        assert_eq!(outcome.file_id, H_A);
        assert_eq!(outcome.queued_hostnames, 2); // host.example + web.example
        assert_eq!(outcome.source_outcomes, vec![AddOutcome::Added]);
        assert_eq!(m.task(&H_A).unwrap().source_count(), 1);
        assert_eq!(m.hostname_queue.len(), 2);
    }
}
