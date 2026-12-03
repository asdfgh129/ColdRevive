//! P2-03 — eD2k proxy handshake layer (SOCKS4 / SOCKS4a / SOCKS5 / HTTP CONNECT).
//!
//! A 1:1, std-only port of the handshake logic in eMule 0.60d. This module does
//! **no socket I/O**: the caller owns the TCP connection to the proxy, writes
//! the bytes returned in [`HandshakeAction::Send`], and feeds proxy replies
//! into [`ProxyHandshake::on_receive`]. It has no dependency on the
//! BitTorrent-side SOCKS5 implementation.
//!
//! # Source basis (read-only baseline `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! - `opcodes.h:149-155` — `PROXYTYPE_NOPROXY=0`, `PROXYTYPE_SOCKS4=1`,
//!   `PROXYTYPE_SOCKS4A=2`, `PROXYTYPE_SOCKS5=3`, `PROXYTYPE_HTTP10=4`,
//!   `PROXYTYPE_HTTP11=5`.
//! - `AsyncProxySocketLayer.h:192-200,216-217` — `PROXYERROR_*` codes,
//!   `PROXYSTATUS_LISTENSOCKETCREATED=8`, `PROXYOP_CONNECT=1`, `PROXYOP_BIND=2`
//!   (BIND/listen sockets are deliberately out of scope: eD2k uses CONNECT).
//! - `AsyncProxySocketLayer.cpp:206-211,213-232,234-248` — the three `SetProxy`
//!   overloads: SOCKS4/4a never take credentials; SOCKS5/HTTP10/HTTP11 take
//!   optional credentials; `bUseLogon` is set only by the credential overload.
//! - `EMSocket.cpp:142-157` — both `CEMSocket::Connect` overloads call
//!   `InitProxySupport()` before delegating to `CEncryptedStreamSocket`.
//! - `EMSocket.cpp:160-193` — `InitProxySupport()`: reads
//!   `thePrefs.GetProxySettings()`; only if `bUseProxy && type != NOPROXY` it
//!   installs `CAsyncProxySocketLayer`, disables overlapped send, and passes
//!   user/password only when `bEnablePassword` is set.
//! - `Preferences.h:102-112` — `ProxySettings { host, user, password, type,
//!   port, bEnablePassword, bUseProxy }`; this is the source of [`ProxyConfig`].
//! - `AsyncProxySocketLayer.cpp:704-758,760-777` — `Connect` overloads: only
//!   SOCKS4 resolves the target locally (`inet_addr`/`getaddrinfo`);
//!   SOCKS4a/5/HTTP send the hostname unchanged. Port is stored as `htons(port)`.
//! - `AsyncProxySocketLayer.cpp:779-1003` — `OnConnect`: initial request for
//!   SOCKS4/4a (`804-861`), SOCKS5 greeting (`863-911`), HTTP CONNECT
//!   (`912-996`), then `++m_nProxyOpState` (`1001`).
//! - `AsyncProxySocketLayer.cpp:250-702` — `OnReceive`: SOCKS4/4a (`263-362`),
//!   SOCKS5 (`363-640`), HTTP (`641-701`); partial replies are accumulated in
//!   `m_pRecvBuffer`/`m_pStrBuffer` until the expected length is reached.
//! - `AsyncProxySocketLayer.cpp:130-156,158-179` — `GetSocks4Error` /
//!   `GetSocks5Error` diagnostic strings; `1136-1174` `GetProxyError`.
//!
//! # Handshake bytes (binary protocols carry the port in network byte order)
//!
//! - SOCKS4 (`OnConnect:820-840`, `OnReceive:278-301`): request
//!   `[VN=4, CD=1, DSTPORT(2), DSTIP(4), USERID=0x00]` (9 bytes); reply
//!   `[VN=0, CD=90, DSTPORT(2), DSTIP(4)]` (8 bytes). A domain target with
//!   SOCKS4 is resolved locally in `Connect:730-749`; failure is
//!   `PROXYERROR_CANTRESOLVEHOST`.
//! - SOCKS4a (`OnConnect:823-838`): same header, but `DSTIP = 0.0.0.1`
//!   (`command[7]=1`) and the hostname plus a NUL is appended after the USERID
//!   NUL: `[4, 1, PORT(2), 0,0,0,1, 0, HOST..., 0]`.
//! - SOCKS5 greeting (`OnConnect:884-889`): no logon sends `"\5\1"` with
//!   `nBufLen=3` = `[5,1,0]`; with logon sends `"\5\2\2"` with `nBufLen=4` =
//!   `[5,2,2,0]`. The trailing zeroes come from the C string terminator and
//!   are reproduced byte-for-byte. Reply is 2 bytes `[VER=5, METHOD]`.
//! - SOCKS5 RFC1929 auth (`OnReceive:404-446`): `[1, ULEN, UNAME, PLEN,
//!   PASSWD]`; reply `[VER, STATUS=0]` (`OnReceive:483-509`).
//! - SOCKS5 CONNECT (`OnReceive:450-481,510-541`): `[5, CD=1, RSV=0, ATYP,
//!   ADDR, PORT(2)]` with `ATYP=1` + 4 IP bytes or `ATYP=3` + length + host.
//!   Reply starts with 5 bytes `[VER=5, REP=0, RSV=0, ATYP, BND.ADDR]`;
//!   total length becomes 10 (ATYP 1), `5+len+2` (ATYP 3) or 22 (ATYP 4,
//!   marked untested by `ASSERT(0)` at `OnReceive:580-582`).
//! - HTTP/1.0 (`OnConnect:923-929,952-961`):
//!   `CONNECT host:port HTTP/1.0\r\n[Authorization/Proxy-Authorization]\r\n`;
//!   no `Host` header. HTTP/1.1 (`OnConnect:931-935,962-973`) always adds
//!   `Host: host:port` ("MUST for HTTP/1.1"). Basic credentials are
//!   base64 of `user:pass` with `ATL_BASE64_FLAG_NOCRLF`, and eMule sends
//!   **both** `Authorization` and `Proxy-Authorization` headers.
//! - HTTP reply (`OnReceive:641-701`) must start with `"HTTP/"`, contain a
//!   status line whose first digit after the first space is `'2'`, and end
//!   with `"\r\n\r\n"`.
//!
//! # Authentication / failure branches (all reproduced as [`ProxyError`])
//!
//! - SOCKS4 reply `VN != 0 || CD != 90` → `PROXYERROR_REQUESTFAILED` with
//!   `GetSocks4Error`: 91 "Request rejected or failed", 92 "Failed to connect
//!   to 'identd'", 93 "'identd' user-id error", 90 success.
//! - SOCKS5 greeting `VER != 5` → `REQUESTFAILED` with
//!   `GetSocks5Error(METHOD)` (the source really passes the METHOD byte).
//! - SOCKS5 `METHOD` nonzero but not `2` → `PROXYERROR_AUTHTYPEUNKNOWN`;
//!   `METHOD == 2` without credentials → `PROXYERROR_AUTHNOLOGON`.
//! - SOCKS5 auth reply `STATUS != 0` → `PROXYERROR_AUTHFAILED`.
//! - SOCKS5 CONNECT reply `VER != 5 || REP != 0` → `REQUESTFAILED`;
//!   `GetSocks5Error` texts: 1 general failure, 2 ruleset, 3 network, 4 host,
//!   5 connection refused, 6 TTL expired, 7 command unsupported, 8 address
//!   type unsupported.
//! - Proxy TCP connect failure → `PROXYERROR_NOCONN`; local resolution
//!   failure (SOCKS4 only) → `PROXYERROR_CANTRESOLVEHOST`.
//! - [`ProxyError::Truncated`] and [`ProxyError::InvalidHttpResponse`] are
//!   Rust-side additions for short buffers / malformed status lines; on the
//!   wire they map to `REQUESTFAILED`.
//!
//! # CONNECT success and data flow
//!
//! On success the source calls `Reset()` (`OnConnect:1001`, `OnReceive:302-309,
//! 587-593,692-698`): `m_nProxyOpState=0`, `m_nProxyOpID=0` and `ClearBuffer()`
//! frees the handshake buffers, so `Send`/`Receive` (`1104-1118`) become
//! transparent `SendNext`/`ReceiveNext` passthrough. `FD_CONNECT`, `FD_READ`
//! and `FD_WRITE` are then triggered; from that point raw eD2k packets flow
//! unmodified — no proxy framing, no extra length prefix. Here that transition
//! is [`HandshakeAction::Connected`] / [`ProxyState::Established`].
//!
//! # Boundaries / deliberate deviations (documented, not silent)
//!
//! - BIND/listen, `PROXYSTATUS_LISTENSOCKETCREATED` and IPv6 bind addresses
//!   are not implemented (eMule itself marks the IPv6 path untested).
//! - The C++ `ASSERT`s in `SetProxy` are debug-only; here `ProxyConfig::validate`
//!   returns an `Err` instead of aborting.
//! - Credentials are treated as ASCII bytes, matching eMule's `CStringA`
//!   conversion; non-ASCII input is passed through as UTF-8 bytes.
//! - Over-length SOCKS5 user/password (>255) and hostname (>255) are rejected
//!   or truncated exactly where the C code would assert/cast to `u8`.

#![forbid(unsafe_code)]

use std::error::Error;
use std::fmt;
use std::net::Ipv4Addr;

/// `opcodes.h:150-155` — `PROXYTYPE_*` numeric values.
pub const PROXYTYPE_NOPROXY: u16 = 0;
pub const PROXYTYPE_SOCKS4: u16 = 1;
pub const PROXYTYPE_SOCKS4A: u16 = 2;
pub const PROXYTYPE_SOCKS5: u16 = 3;
pub const PROXYTYPE_HTTP10: u16 = 4;
pub const PROXYTYPE_HTTP11: u16 = 5;

/// `AsyncProxySocketLayer.h:193-200` — `PROXYERROR_*` numeric values.
pub const PROXYERROR_NOERROR: u16 = 0;
pub const PROXYERROR_NOCONN: u16 = 1;
pub const PROXYERROR_REQUESTFAILED: u16 = 2;
pub const PROXYERROR_AUTHREQUIRED: u16 = 3;
pub const PROXYERROR_AUTHTYPEUNKNOWN: u16 = 4;
pub const PROXYERROR_AUTHFAILED: u16 = 5;
pub const PROXYERROR_AUTHNOLOGON: u16 = 6;
pub const PROXYERROR_CANTRESOLVEHOST: u16 = 7;

/// `AsyncProxySocketLayer.h:216` — `PROXYOP_CONNECT`; CD byte in SOCKS4/5.
pub const PROXYOP_CONNECT: u8 = 1;

/// Proxy kind selected by `Preferences::ProxySettings.type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyType {
    NoProxy,
    Socks4,
    Socks4a,
    Socks5,
    Http10,
    Http11,
}

impl ProxyType {
    /// Numeric value from `opcodes.h:150-155`.
    pub const fn code(self) -> u16 {
        match self {
            Self::NoProxy => PROXYTYPE_NOPROXY,
            Self::Socks4 => PROXYTYPE_SOCKS4,
            Self::Socks4a => PROXYTYPE_SOCKS4A,
            Self::Socks5 => PROXYTYPE_SOCKS5,
            Self::Http10 => PROXYTYPE_HTTP10,
            Self::Http11 => PROXYTYPE_HTTP11,
        }
    }

    /// Inverse of [`ProxyType::code`]; `None` for unknown values.
    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            PROXYTYPE_NOPROXY => Some(Self::NoProxy),
            PROXYTYPE_SOCKS4 => Some(Self::Socks4),
            PROXYTYPE_SOCKS4A => Some(Self::Socks4a),
            PROXYTYPE_SOCKS5 => Some(Self::Socks5),
            PROXYTYPE_HTTP10 => Some(Self::Http10),
            PROXYTYPE_HTTP11 => Some(Self::Http11),
            _ => None,
        }
    }
}

/// Destination of the CONNECT request.
///
/// `Ip` corresponds to eMule's `Connect(sockaddr)` path (empty
/// `m_pProxyPeerHost`, IP stored in `m_nProxyPeerIp`); `Domain` corresponds to
/// `Connect(host,port)` (hostname stored in `m_pProxyPeerHost`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetAddress {
    Ip(Ipv4Addr),
    Domain(String),
}

impl TargetAddress {
    /// eMule's `pHost.Format("%lu.%lu.%lu.%lu", ...)` fallback used by HTTP
    /// when `m_pProxyPeerHost` is empty.
    pub fn to_dotted_decimal(&self) -> String {
        match self {
            Self::Ip(ip) => ip.to_string(),
            Self::Domain(host) => host.clone(),
        }
    }
}

/// `ProxySettings` (`Preferences.h:102-112`) mapped to Rust types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyConfig {
    pub proxy_type: ProxyType,
    /// Proxy hostname or IP (`pProxyHost`), host byte order port.
    pub host: String,
    pub port: u16,
    /// `pProxyUser`; only meaningful for SOCKS5 / HTTP10 / HTTP11.
    pub user: String,
    /// `pProxyPass`.
    pub password: String,
    /// `bUseLogon`, i.e. `ProxySettings.bEnablePassword` in `InitProxySupport`.
    pub use_logon: bool,
}

impl ProxyConfig {
    /// Mirrors `SetProxy(type, host, port)` — credentials cleared, no logon.
    pub fn new(proxy_type: ProxyType, host: impl Into<String>, port: u16) -> Self {
        Self {
            proxy_type,
            host: host.into(),
            port,
            user: String::new(),
            password: String::new(),
            use_logon: false,
        }
    }

    /// Mirrors `SetProxy(type, host, port, user, pass)` — sets `bUseLogon`.
    pub fn with_credentials(
        proxy_type: ProxyType,
        host: impl Into<String>,
        port: u16,
        user: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self {
            proxy_type,
            host: host.into(),
            port,
            user: user.into(),
            password: password.into(),
            use_logon: true,
        }
    }

    /// `PROXYTYPE_NOPROXY` configuration (direct connection).
    pub fn none() -> Self {
        Self::new(ProxyType::NoProxy, "", 0)
    }

    /// Debug-only `ASSERT`s in the three `SetProxy` overloads, surfaced as
    /// errors so the Rust API cannot construct an invalid handshake.
    pub fn validate(&self) -> Result<()> {
        match self.proxy_type {
            ProxyType::NoProxy => Ok(()),
            ProxyType::Socks4 | ProxyType::Socks4a => {
                if self.host.is_empty() {
                    return Err(ProxyError::RequestFailed("empty proxy host".to_owned()));
                }
                if self.port == 0 {
                    return Err(ProxyError::RequestFailed("invalid proxy port".to_owned()));
                }
                if self.use_logon || !self.user.is_empty() || !self.password.is_empty() {
                    return Err(ProxyError::AuthTypeUnknown);
                }
                Ok(())
            }
            ProxyType::Socks5 | ProxyType::Http10 | ProxyType::Http11 => {
                if self.host.is_empty() {
                    return Err(ProxyError::RequestFailed("empty proxy host".to_owned()));
                }
                if self.port == 0 {
                    return Err(ProxyError::RequestFailed("invalid proxy port".to_owned()));
                }
                if self.use_logon && (self.user.len() > 255 || self.password.len() > 255) {
                    return Err(ProxyError::RequestFailed(
                        "proxy credentials exceed 255 bytes".to_owned(),
                    ));
                }
                Ok(())
            }
        }
    }
}

/// Proxy failures. `code()` returns the `PROXYERROR_*` value the source
/// passes to `DoLayerCallback(LAYERCALLBACK_LAYERSPECIFIC, ...)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProxyError {
    /// `PROXYERROR_NOCONN` — cannot connect to the proxy server.
    CannotConnect,
    /// `PROXYERROR_REQUESTFAILED` — request rejected / send failed.
    RequestFailed(String),
    /// `PROXYERROR_AUTHREQUIRED` — defined by `GetProxyError`, never emitted
    /// by the handshake itself.
    AuthRequired,
    /// `PROXYERROR_AUTHTYPEUNKNOWN` — SOCKS5 method other than 0/2.
    AuthTypeUnknown,
    /// `PROXYERROR_AUTHFAILED` — SOCKS5 auth STATUS != 0.
    AuthFailed,
    /// `PROXYERROR_AUTHNOLOGON` — SOCKS5 selected method 2 without credentials.
    AuthNoLogon,
    /// `PROXYERROR_CANTRESOLVEHOST` — SOCKS4 local name resolution failed.
    CantResolveHost,
    /// Rust-side: reply buffer shorter than the next protocol field.
    /// On the wire this is `PROXYERROR_REQUESTFAILED`.
    Truncated { need: usize, got: usize },
    /// Rust-side: no `HTTP/` prefix or no 2xx status line.
    /// On the wire this is `PROXYERROR_REQUESTFAILED`.
    InvalidHttpResponse(String),
}

impl ProxyError {
    /// Numeric `PROXYERROR_*` code (`AsyncProxySocketLayer.h:193-200`).
    pub fn code(&self) -> u16 {
        match self {
            Self::CannotConnect => PROXYERROR_NOCONN,
            Self::RequestFailed(_) | Self::Truncated { .. } | Self::InvalidHttpResponse(_) => {
                PROXYERROR_REQUESTFAILED
            }
            Self::AuthRequired => PROXYERROR_AUTHREQUIRED,
            Self::AuthTypeUnknown => PROXYERROR_AUTHTYPEUNKNOWN,
            Self::AuthFailed => PROXYERROR_AUTHFAILED,
            Self::AuthNoLogon => PROXYERROR_AUTHNOLOGON,
            Self::CantResolveHost => PROXYERROR_CANTRESOLVEHOST,
        }
    }

    /// `GetProxyError` (`AsyncProxySocketLayer.cpp:1136-1174`) text plus the
    /// Rust-only diagnostic strings.
    pub fn message(&self) -> String {
        match self {
            Self::CannotConnect => "Proxy connection failed".to_owned(),
            Self::RequestFailed(s) | Self::InvalidHttpResponse(s) => s.clone(),
            Self::Truncated { need, got } => {
                format!("truncated proxy reply: got {got} bytes, need {need}")
            }
            Self::AuthRequired | Self::AuthNoLogon => {
                "Proxy authentication required".to_owned()
            }
            Self::AuthTypeUnknown => "Proxy authentication not supported".to_owned(),
            Self::AuthFailed => "Proxy authentication failed".to_owned(),
            Self::CantResolveHost => "Proxy hostname not resolved".to_owned(),
        }
    }
}

impl fmt::Display for ProxyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl Error for ProxyError {}

/// Result alias used by every public fallible operation in this module.
pub type Result<T> = std::result::Result<T, ProxyError>;

/// SOCKS5 method selected by the proxy (`OnReceive:386-393`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Socks5Method {
    /// Method `X'02'` — username/password per RFC 1929.
    UserPass,
}

/// SOCKS4 reply (`OnReceive:278-301`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Socks4Response {
    pub version: u8,
    pub code: u8,
    /// `DSTPORT` converted with `ntohs`.
    pub port: u16,
    pub ip: Ipv4Addr,
}

/// SOCKS5 CONNECT reply (`OnReceive:542-604`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Socks5ConnectResponse {
    /// `BND.ADDR`; `None` for ATYP 4, which eMule marks untested.
    pub bound: Option<TargetAddress>,
    /// `BND.PORT`; zero for ATYP 4, which the source never reads here.
    pub port: u16,
}

/// HTTP CONNECT reply (`OnReceive:670-699`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpConnectResponse {
    pub status: u16,
    pub reason: String,
    /// Header block between the status line CRLF and the final CRLFCRLF.
    pub headers: String,
}

/// Outcome of incremental HTTP reply parsing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpParseResult {
    NeedMore,
    Complete(HttpConnectResponse),
}

/// `m_nProxyOpState` (`AsyncProxySocketLayer.h:174`) plus the terminal state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyState {
    /// `m_nProxyOpState == 0`, no operation pending.
    Idle,
    /// `1` — initial request sent (SOCKS4/4a, SOCKS5 greeting, HTTP CONNECT).
    GreetingSent,
    /// `2` — SOCKS5 RFC1929 auth sent, awaiting `[VER, STATUS]`.
    AuthSent,
    /// `3` — SOCKS5 CONNECT sent, awaiting the variable-length reply.
    ConnectSent,
    /// `Reset()` after success: layer is transparent, raw eD2k bytes flow.
    Established,
}

impl ProxyState {
    /// Mirrors the numeric `m_nProxyOpState` (both `Idle` and `Established`
    /// are zero in the C++ code).
    pub const fn code(self) -> u8 {
        match self {
            Self::Idle | Self::Established => 0,
            Self::GreetingSent => 1,
            Self::AuthSent => 2,
            Self::ConnectSent => 3,
        }
    }
}

/// What the caller must do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandshakeAction {
    /// Write these bytes to the proxy (the source's `SendNext`).
    Send(Vec<u8>),
    /// Keep reading; `need` is the minimum length of the accumulated reply.
    NeedMore { have: usize, need: usize },
    /// Handshake complete: all further bytes are raw eD2k traffic.
    Connected,
}

/// Event-driven handshake state machine mirroring `OnConnect`/`OnReceive`.
#[derive(Clone, Debug)]
pub struct ProxyHandshake {
    config: ProxyConfig,
    target: TargetAddress,
    port: u16,
    state: ProxyState,
    recv: Vec<u8>,
}

impl ProxyHandshake {
    /// Prepare a handshake; `config.validate()` must succeed.
    pub fn new(config: ProxyConfig, target: TargetAddress, port: u16) -> Result<Self> {
        config.validate()?;
        Ok(Self {
            config,
            target,
            port,
            state: ProxyState::Idle,
            recv: Vec::new(),
        })
    }

    /// Current `m_nProxyOpState` equivalent.
    pub const fn state(&self) -> ProxyState {
        self.state
    }

    /// Called once the TCP connection to the proxy is up (`OnConnect`).
    /// `PROXYTYPE_NOPROXY` is a direct connection: no bytes are produced.
    pub fn on_connect(&mut self) -> Result<HandshakeAction> {
        if self.state != ProxyState::Idle {
            return Err(ProxyError::RequestFailed(
                "handshake already started".to_owned(),
            ));
        }
        self.recv.clear();
        if self.config.proxy_type == ProxyType::NoProxy {
            self.state = ProxyState::Established;
            return Ok(HandshakeAction::Connected);
        }
        let bytes = match self.config.proxy_type {
            ProxyType::Socks4 | ProxyType::Socks4a => {
                socks4_request(&self.target, self.port, self.config.proxy_type == ProxyType::Socks4a)?
            }
            ProxyType::Socks5 => socks5_greeting(self.config.use_logon),
            ProxyType::Http10 | ProxyType::Http11 => {
                http_connect_request(&self.config, &self.target, self.port)
            }
            ProxyType::NoProxy => unreachable!(),
        };
        self.state = ProxyState::GreetingSent; // OnConnect:1001 `++m_nProxyOpState`
        Ok(HandshakeAction::Send(bytes))
    }

    /// Feed reply bytes from the proxy (`OnReceive`). Partial replies are
    /// accumulated until the next protocol field is complete.
    pub fn on_receive(&mut self, data: &[u8]) -> Result<HandshakeAction> {
        if self.state == ProxyState::Established {
            return Ok(HandshakeAction::Connected);
        }
        if self.state == ProxyState::Idle {
            return Err(ProxyError::RequestFailed(
                "no proxy handshake in progress".to_owned(),
            ));
        }
        self.recv.extend_from_slice(data);
        let result = match self.config.proxy_type {
            ProxyType::Socks4 | ProxyType::Socks4a => self.on_socks4_reply(),
            ProxyType::Socks5 => self.on_socks5_reply(),
            ProxyType::Http10 | ProxyType::Http11 => self.on_http_reply(),
            ProxyType::NoProxy => Ok(HandshakeAction::Connected),
        };
        if result.is_err() {
            // Every failure branch in OnReceive calls Reset() + ClearBuffer().
            self.state = ProxyState::Idle;
            self.recv.clear();
        }
        result
    }

    fn need_more(&self, need: usize) -> HandshakeAction {
        HandshakeAction::NeedMore {
            have: self.recv.len(),
            need,
        }
    }

    fn established(&mut self) -> HandshakeAction {
        // `Reset()` + `ClearBuffer()` in the source.
        self.recv.clear();
        self.state = ProxyState::Established;
        HandshakeAction::Connected
    }

    fn on_socks4_reply(&mut self) -> Result<HandshakeAction> {
        if self.recv.len() < 8 {
            return Ok(self.need_more(8));
        }
        parse_socks4_response(&self.recv)?;
        Ok(self.established())
    }

    fn on_socks5_reply(&mut self) -> Result<HandshakeAction> {
        match self.state {
            ProxyState::GreetingSent => {
                if self.recv.len() < 2 {
                    return Ok(self.need_more(2));
                }
                let bytes = match parse_socks5_method_response(&self.recv)? {
                    None => {
                        // No auth needed: `m_nProxyOpState += 2` (OnReceive:479).
                        self.state = ProxyState::ConnectSent;
                        socks5_connect_request(&self.target, self.port)
                    }
                    Some(Socks5Method::UserPass) => {
                        if !self.config.use_logon {
                            return Err(ProxyError::AuthNoLogon);
                        }
                        self.state = ProxyState::AuthSent;
                        socks5_auth_request(&self.config.user, &self.config.password)?
                    }
                };
                self.recv.clear();
                Ok(HandshakeAction::Send(bytes))
            }
            ProxyState::AuthSent => {
                if self.recv.len() < 2 {
                    return Ok(self.need_more(2));
                }
                parse_socks5_auth_response(&self.recv)?;
                let bytes = socks5_connect_request(&self.target, self.port);
                self.state = ProxyState::ConnectSent;
                self.recv.clear();
                Ok(HandshakeAction::Send(bytes))
            }
            ProxyState::ConnectSent => {
                if self.recv.len() < 5 {
                    return Ok(self.need_more(5));
                }
                let need = socks5_connect_response_len(&self.recv)?;
                if self.recv.len() < need {
                    return Ok(self.need_more(need));
                }
                parse_socks5_connect_response(&self.recv)?;
                Ok(self.established())
            }
            _ => Ok(HandshakeAction::Connected),
        }
    }

    fn on_http_reply(&mut self) -> Result<HandshakeAction> {
        match parse_http_connect_response(&self.recv)? {
            HttpParseResult::NeedMore => Ok(self.need_more(self.recv.len() + 1)),
            HttpParseResult::Complete(_) => Ok(self.established()),
        }
    }
}

/// Standard base64 alphabet; `ATL_BASE64_FLAG_NOCRLF` means no line breaks.
const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    let mut i = 0;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(BASE64_ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(BASE64_ALPHABET[((n >> 12) & 63) as usize] as char);
        out.push(BASE64_ALPHABET[((n >> 6) & 63) as usize] as char);
        out.push(BASE64_ALPHABET[(n & 63) as usize] as char);
        i += 3;
    }
    match input.len() - i {
        1 => {
            let n = (input[i] as u32) << 16;
            out.push(BASE64_ALPHABET[((n >> 18) & 63) as usize] as char);
            out.push(BASE64_ALPHABET[((n >> 12) & 63) as usize] as char);
            out.push_str("==");
        }
        2 => {
            let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
            out.push(BASE64_ALPHABET[((n >> 18) & 63) as usize] as char);
            out.push(BASE64_ALPHABET[((n >> 12) & 63) as usize] as char);
            out.push(BASE64_ALPHABET[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

/// Basic credential value used by both HTTP Authorization headers.
pub fn basic_auth_credentials(user: &str, password: &str) -> String {
    let mut pair = String::with_capacity(user.len() + password.len() + 1);
    pair.push_str(user);
    pair.push(':');
    pair.push_str(password);
    base64_encode(pair.as_bytes())
}

/// SOCKS4/4a CONNECT request (`OnConnect:804-861`).
///
/// `port` is host byte order; the emitted DSTPORT is `htons(port)`. A `Domain`
/// target with `socks4a == false` returns [`ProxyError::CantResolveHost`], as
/// eMule resolves SOCKS4 targets locally before connecting.
pub fn socks4_request(target: &TargetAddress, port: u16, socks4a: bool) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(16);
    out.push(4); // VN
    out.push(PROXYOP_CONNECT); // CD = CONNECT (or BIND = 2 in the source)
    out.extend_from_slice(&port.to_be_bytes()); // DSTPORT, network byte order
    match (target, socks4a) {
        (TargetAddress::Ip(ip), false) => {
            out.extend_from_slice(&ip.octets());
            out.push(0); // USERID terminator
        }
        (TargetAddress::Domain(host), true) => {
            out.extend_from_slice(&[0, 0, 0, 1]); // DSTIP = 0.0.0.x, x nonzero
            out.push(0); // USERID terminator
            out.extend_from_slice(host.as_bytes());
            out.push(0); // hostname terminator
        }
        (TargetAddress::Ip(_), true) => {
            // Connect(sockaddr) clears m_pProxyPeerHost but still enters the
            // 4A branch: DSTIP 0.0.0.1 and an empty hostname (OnConnect:823-838).
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.push(0);
            out.push(0);
        }
        (TargetAddress::Domain(_), false) => return Err(ProxyError::CantResolveHost),
    }
    Ok(out)
}

/// SOCKS5 greeting (`OnConnect:884-889`). The trailing zero byte(s) are the
/// terminators of the C string literals `"\5\1"` and `"\5\2\2"` as actually
/// sent because of `nBufLen = 3 / 4`.
pub fn socks5_greeting(use_logon: bool) -> Vec<u8> {
    if use_logon {
        vec![5, 2, 2, 0]
    } else {
        vec![5, 1, 0]
    }
}

/// SOCKS5 RFC1929 username/password authentication (`OnReceive:419-435`).
pub fn socks5_auth_request(user: &str, password: &str) -> Result<Vec<u8>> {
    if user.len() > 255 || password.len() > 255 {
        return Err(ProxyError::RequestFailed(
            "SOCKS5 username/password exceeds 255 bytes".to_owned(),
        ));
    }
    let mut out = Vec::with_capacity(3 + user.len() + password.len());
    out.push(1); // sub-negotiation version
    out.push(user.len() as u8);
    out.extend_from_slice(user.as_bytes());
    out.push(password.len() as u8);
    out.extend_from_slice(password.as_bytes());
    Ok(out)
}

/// SOCKS5 CONNECT request (`OnReceive:451-469,510-528`):
/// `[5, 1, 0, ATYP, ADDR, PORT(2)]`.
pub fn socks5_connect_request(target: &TargetAddress, port: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(16);
    out.extend_from_slice(&[5, PROXYOP_CONNECT, 0]); // VER, CMD, RSV
    match target {
        TargetAddress::Ip(ip) => {
            out.push(1); // ATYP = IPv4
            out.extend_from_slice(&ip.octets());
        }
        TargetAddress::Domain(host) => {
            out.push(3); // ATYP = domain name
            out.push(host.len() as u8); // eMule casts size_t to char
            out.extend_from_slice(host.as_bytes());
        }
    }
    out.extend_from_slice(&port.to_be_bytes());
    out
}

/// HTTP CONNECT request (`OnConnect:912-996`). `port` is already in host byte
/// order (eMule prints `ntohs(m_nProxyPeerPort)`).
pub fn http_connect_request(config: &ProxyConfig, target: &TargetAddress, port: u16) -> Vec<u8> {
    let host = target.to_dotted_decimal();
    let mut out = String::new();
    if config.proxy_type == ProxyType::Http10 {
        out.push_str(&format!("CONNECT {host}:{port} HTTP/1.0\r\n"));
    } else {
        out.push_str(&format!("CONNECT {host}:{port} HTTP/1.1\r\n"));
        out.push_str(&format!("Host: {host}:{port}\r\n"));
    }
    if config.use_logon {
        let b64 = basic_auth_credentials(&config.user, &config.password);
        out.push_str(&format!("Authorization: Basic {b64}\r\n"));
        out.push_str(&format!("Proxy-Authorization: Basic {b64}\r\n"));
    }
    out.push_str("\r\n");
    out.into_bytes()
}

/// `GetSocks4Error` (`AsyncProxySocketLayer.cpp:130-156`).
pub fn socks4_error(version: u8, code: u8) -> String {
    if version != 0 {
        return format!("Unknown protocol version: {version}");
    }
    match code {
        90 => String::new(),
        91 => "Request rejected or failed".to_owned(),
        92 => "Failed to connect to 'identd'".to_owned(),
        93 => "'identd' user-id error".to_owned(),
        _ => format!("Unknown command: {code}"),
    }
}

/// `GetSocks5Error` (`AsyncProxySocketLayer.cpp:158-179`).
pub fn socks5_error(rep: u8) -> String {
    const MESSAGES: [&str; 9] = [
        "",
        "General SOCKS server failure",
        "Connection not allowed by ruleset",
        "Network unreachable",
        "Host unreachable",
        "Connection refused",
        "TTL expired",
        "Command not supported",
        "Address type not supported",
    ];
    match MESSAGES.get(rep as usize) {
        Some(&msg) => msg.to_owned(),
        None => format!("Unknown reply: {rep}"),
    }
}

/// Parse the 8-byte SOCKS4 reply (`OnReceive:263-301`).
pub fn parse_socks4_response(buf: &[u8]) -> Result<Socks4Response> {
    if buf.len() < 8 {
        return Err(ProxyError::Truncated {
            need: 8,
            got: buf.len(),
        });
    }
    let version = buf[0];
    let code = buf[1];
    if version != 0 || code != 90 {
        return Err(ProxyError::RequestFailed(socks4_error(version, code)));
    }
    Ok(Socks4Response {
        version,
        code,
        port: u16::from_be_bytes([buf[2], buf[3]]),
        ip: Ipv4Addr::new(buf[4], buf[5], buf[6], buf[7]),
    })
}

/// Parse the 2-byte SOCKS5 method reply (`OnReceive:363-393`).
///
/// `Ok(None)` means method 0 (no authentication). A non-5 version is reported
/// with `GetSocks5Error(METHOD)`, matching the source's choice of byte.
pub fn parse_socks5_method_response(buf: &[u8]) -> Result<Option<Socks5Method>> {
    if buf.len() < 2 {
        return Err(ProxyError::Truncated {
            need: 2,
            got: buf.len(),
        });
    }
    if buf[0] != 5 {
        return Err(ProxyError::RequestFailed(socks5_error(buf[1])));
    }
    match buf[1] {
        0 => Ok(None),
        2 => Ok(Some(Socks5Method::UserPass)),
        _ => Err(ProxyError::AuthTypeUnknown),
    }
}

/// Parse the 2-byte SOCKS5 auth reply (`OnReceive:483-509`). The source checks
/// only STATUS, not VER, so this parser does the same.
pub fn parse_socks5_auth_response(buf: &[u8]) -> Result<()> {
    if buf.len() < 2 {
        return Err(ProxyError::Truncated {
            need: 2,
            got: buf.len(),
        });
    }
    if buf[1] != 0 {
        return Err(ProxyError::AuthFailed);
    }
    Ok(())
}

/// Full length of a SOCKS5 CONNECT reply from its first five bytes
/// (`OnReceive:557-585`). Validates VER/REP before inspecting ATYP.
pub fn socks5_connect_response_len(buf: &[u8]) -> Result<usize> {
    if buf.len() < 5 {
        return Err(ProxyError::Truncated {
            need: 5,
            got: buf.len(),
        });
    }
    if buf[0] != 5 || buf[1] != 0 {
        // OnReceive:559 emits PROXYERROR_REQUESTFAILED without a detail string.
        return Err(ProxyError::RequestFailed(String::new()));
    }
    Ok(match buf[3] {
        1 => 10,             // IPv4: 4 header bytes + 4 addr + 2 port
        3 => 7 + buf[4] as usize, // FQDN: 4 header + 1 len + len + 2 port
        4 => 22,             // IPv6, marked untested by ASSERT(0) in the source
        _ => {
            return Err(ProxyError::RequestFailed(
                "unsupported SOCKS5 address type".to_owned(),
            ))
        }
    })
}

/// Parse a complete SOCKS5 CONNECT reply (`OnReceive:542-604`).
pub fn parse_socks5_connect_response(buf: &[u8]) -> Result<Socks5ConnectResponse> {
    let need = socks5_connect_response_len(buf)?;
    if buf.len() < need {
        return Err(ProxyError::Truncated {
            need,
            got: buf.len(),
        });
    }
    let (bound, port) = match buf[3] {
        1 => (
            Some(TargetAddress::Ip(Ipv4Addr::new(
                buf[4], buf[5], buf[6], buf[7],
            ))),
            u16::from_be_bytes([buf[8], buf[9]]),
        ),
        3 => {
            let len = buf[4] as usize;
            (
                Some(TargetAddress::Domain(
                    String::from_utf8_lossy(&buf[5..5 + len]).into_owned(),
                )),
                u16::from_be_bytes([buf[5 + len], buf[6 + len]]),
            )
        }
        4 => (None, 0), // eMule ASSERT(0) and never reads BND.PORT here
        _ => unreachable!(), // rejected by socks5_connect_response_len
    };
    Ok(Socks5ConnectResponse { bound, port })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&i| &haystack[i..i + needle.len()] == needle)
}

/// Incrementally parse the HTTP CONNECT reply (`OnReceive:641-701`).
///
/// Requires the `"HTTP/"` prefix, a 2xx status line and the terminating
/// `"\r\n\r\n"`; returns [`HttpParseResult::NeedMore`] while incomplete.
pub fn parse_http_connect_response(buf: &[u8]) -> Result<HttpParseResult> {
    if buf.is_empty() {
        return Ok(HttpParseResult::NeedMore);
    }
    let prefix = buf.len().min(5);
    if &buf[..prefix] != &b"HTTP/"[..prefix] {
        return Err(ProxyError::InvalidHttpResponse(
            "No valid HTTP response".to_owned(),
        ));
    }
    let crlf = find_subslice(buf, b"\r\n");
    if let Some(pos) = crlf {
        let line = &buf[..pos];
        let space = line.iter().position(|&b| b == b' ');
        if !matches!(space, Some(i) if i + 1 < line.len() && line[i + 1] == b'2') {
            return Err(ProxyError::RequestFailed(
                String::from_utf8_lossy(line).into_owned(),
            ));
        }
    }
    if buf.len() < 4 || &buf[buf.len() - 4..] != b"\r\n\r\n" {
        return Ok(HttpParseResult::NeedMore);
    }
    let end = crlf.unwrap_or(buf.len()); // suffix check guarantees a CRLF
    let line = String::from_utf8_lossy(&buf[..end]).into_owned();
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|token| token.parse::<u16>().ok())
        .unwrap_or(0);
    if !(200..=299).contains(&status) {
        return Err(ProxyError::RequestFailed(line));
    }
    let reason = line.split_whitespace().skip(2).collect::<Vec<_>>().join(" ");
    // For `"status\r\n\r\n"` the status CRLF already touches the final CRLF.
    let header_start = (end + 2).min(buf.len() - 4);
    let headers = String::from_utf8_lossy(&buf[header_start..buf.len() - 4]).into_owned();
    Ok(HttpParseResult::Complete(HttpConnectResponse {
        status,
        reason,
        headers,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 10);
    const HOST: &str = "example.com";

    fn cfg(proxy_type: ProxyType) -> ProxyConfig {
        ProxyConfig::new(proxy_type, "proxy.local", 1080)
    }

    #[test]
    fn proxy_type_codes_match_opcodes_header() {
        assert_eq!(ProxyType::NoProxy.code(), 0);
        assert_eq!(ProxyType::Socks4.code(), 1);
        assert_eq!(ProxyType::Socks4a.code(), 2);
        assert_eq!(ProxyType::Socks5.code(), 3);
        assert_eq!(ProxyType::Http10.code(), 4);
        assert_eq!(ProxyType::Http11.code(), 5);
        for code in 0..=5 {
            assert_eq!(ProxyType::from_code(code).unwrap().code(), code);
        }
        assert_eq!(ProxyType::from_code(6), None);
        assert_eq!(PROXYOP_CONNECT, 1);
    }

    #[test]
    fn error_codes_and_messages_match_source() {
        assert_eq!(ProxyError::CannotConnect.code(), PROXYERROR_NOCONN);
        assert_eq!(
            ProxyError::RequestFailed("x".to_owned()).code(),
            PROXYERROR_REQUESTFAILED
        );
        assert_eq!(ProxyError::AuthRequired.code(), PROXYERROR_AUTHREQUIRED);
        assert_eq!(ProxyError::AuthTypeUnknown.code(), PROXYERROR_AUTHTYPEUNKNOWN);
        assert_eq!(ProxyError::AuthFailed.code(), PROXYERROR_AUTHFAILED);
        assert_eq!(ProxyError::AuthNoLogon.code(), PROXYERROR_AUTHNOLOGON);
        assert_eq!(ProxyError::CantResolveHost.code(), PROXYERROR_CANTRESOLVEHOST);
        assert_eq!(PROXYERROR_NOERROR, 0);
        assert_eq!(
            ProxyError::Truncated { need: 8, got: 2 }.code(),
            PROXYERROR_REQUESTFAILED
        );
        assert_eq!(
            ProxyError::InvalidHttpResponse("bad".to_owned()).message(),
            "bad"
        );
        assert_eq!(
            ProxyError::CannotConnect.message(),
            "Proxy connection failed"
        );
        assert_eq!(
            ProxyError::AuthRequired.message(),
            "Proxy authentication required"
        );
        assert_eq!(
            ProxyError::AuthTypeUnknown.message(),
            "Proxy authentication not supported"
        );
        assert_eq!(
            ProxyError::AuthFailed.message(),
            "Proxy authentication failed"
        );
        assert_eq!(
            ProxyError::CantResolveHost.message(),
            "Proxy hostname not resolved"
        );
        assert!(format!("{}", ProxyError::Truncated { need: 8, got: 3 }).contains("need 8"));
    }

    #[test]
    fn config_validation_and_constructors() {
        assert_eq!(ProxyConfig::none().proxy_type, ProxyType::NoProxy);
        assert!(!cfg(ProxyType::Socks5).use_logon);
        let with = ProxyConfig::with_credentials(ProxyType::Socks5, "p", 1080, "u", "pw");
        assert!(with.use_logon);
        assert_eq!(with.user, "u");
        assert!(with.validate().is_ok());
        assert!(ProxyConfig::new(ProxyType::Socks4, "", 1080)
            .validate()
            .is_err());
        assert!(ProxyConfig::new(ProxyType::Socks4, "p", 0)
            .validate()
            .is_err());
        assert!(with_credentials_socks4().validate().is_err());
        assert!(ProxyConfig::with_credentials(ProxyType::Socks5, "p", 1, &"a".repeat(256), "")
            .validate()
            .is_err());
    }

    fn with_credentials_socks4() -> ProxyConfig {
        ProxyConfig::with_credentials(ProxyType::Socks4, "p", 1080, "u", "pw")
    }

    #[test]
    fn socks4_handshake_with_ip_target_and_port_byte_order() {
        // 8080 == 0x1F90: network byte order means high byte first.
        let req = socks4_request(&TargetAddress::Ip(IP), 8080, false).unwrap();
        assert_eq!(
            req,
            vec![4, 1, 0x1F, 0x90, 192, 168, 1, 10, 0]
        );
        let rsp = parse_socks4_response(&[0, 90, 0x1F, 0x90, 192, 168, 1, 10]).unwrap();
        assert_eq!(rsp.version, 0);
        assert_eq!(rsp.code, 90);
        assert_eq!(rsp.port, 8080);
        assert_eq!(rsp.ip, IP);
    }

    #[test]
    fn socks4a_handshake_with_domain_target() {
        let req = socks4_request(&TargetAddress::Domain(HOST.to_owned()), 80, true).unwrap();
        let mut expected = vec![4, 1, 0x00, 0x50, 0, 0, 0, 1, 0];
        expected.extend_from_slice(HOST.as_bytes());
        expected.push(0);
        assert_eq!(req, expected);
        // A pre-resolved IP still enters the 4A branch with an empty host.
        let ip_req = socks4_request(&TargetAddress::Ip(IP), 80, true).unwrap();
        assert_eq!(ip_req, vec![4, 1, 0, 80, 0, 0, 0, 1, 0, 0]);
    }

    #[test]
    fn socks4_domain_without_4a_needs_local_resolution() {
        let err = socks4_request(&TargetAddress::Domain(HOST.to_owned()), 80, false).unwrap_err();
        assert_eq!(err.code(), PROXYERROR_CANTRESOLVEHOST);
    }

    #[test]
    fn socks5_greeting_bytes_are_byte_exact() {
        assert_eq!(socks5_greeting(false), vec![5, 1, 0]);
        assert_eq!(socks5_greeting(true), vec![5, 2, 2, 0]);
    }

    #[test]
    fn socks5_user_password_auth_bytes() {
        let auth = socks5_auth_request("user", "pass").unwrap();
        assert_eq!(
            auth,
            vec![1, 4, b'u', b's', b'e', b'r', 4, b'p', b'a', b's', b's']
        );
        assert!(socks5_auth_request(&"a".repeat(256), "p").is_err());
    }

    #[test]
    fn socks5_connect_request_ip_and_domain_targets() {
        let ip_req = socks5_connect_request(&TargetAddress::Ip(IP), 8080);
        assert_eq!(
            ip_req,
            vec![5, 1, 0, 1, 192, 168, 1, 10, 0x1F, 0x90]
        );
        let host_req = socks5_connect_request(&TargetAddress::Domain(HOST.to_owned()), 80);
        let mut expected = vec![5, 1, 0, 3, HOST.len() as u8];
        expected.extend_from_slice(HOST.as_bytes());
        expected.extend_from_slice(&[0, 80]);
        assert_eq!(host_req, expected);
        assert_ne!(ip_req, host_req);
    }

    #[test]
    fn basic_auth_is_base64_without_line_breaks() {
        assert_eq!(basic_auth_credentials("user", "pass"), "dXNlcjpwYXNz");
        assert_eq!(basic_auth_credentials("a", "bc"), "YTpiYw==");
    }

    #[test]
    fn http_connect_handshakes_for_both_versions_and_auth() {
        let domain = TargetAddress::Domain(HOST.to_owned());
        let plain10 = http_connect_request(&cfg(ProxyType::Http10), &domain, 8080);
        assert_eq!(
            std::str::from_utf8(&plain10).unwrap(),
            "CONNECT example.com:8080 HTTP/1.0\r\n\r\n"
        );
        let plain11 = http_connect_request(&cfg(ProxyType::Http11), &domain, 8080);
        assert_eq!(
            std::str::from_utf8(&plain11).unwrap(),
            "CONNECT example.com:8080 HTTP/1.1\r\nHost: example.com:8080\r\n\r\n"
        );
        let auth10 = http_connect_request(
            &ProxyConfig::with_credentials(ProxyType::Http10, "p", 1, "user", "pass"),
            &domain,
            80,
        );
        assert_eq!(
            std::str::from_utf8(&auth10).unwrap(),
            "CONNECT example.com:80 HTTP/1.0\r\nAuthorization: Basic dXNlcjpwYXNz\r\nProxy-Authorization: Basic dXNlcjpwYXNz\r\n\r\n"
        );
        let auth11 = http_connect_request(
            &ProxyConfig::with_credentials(ProxyType::Http11, "p", 1, "user", "pass"),
            &domain,
            80,
        );
        assert_eq!(
            std::str::from_utf8(&auth11).unwrap(),
            "CONNECT example.com:80 HTTP/1.1\r\nHost: example.com:80\r\nAuthorization: Basic dXNlcjpwYXNz\r\nProxy-Authorization: Basic dXNlcjpwYXNz\r\n\r\n"
        );
        let ip_req = http_connect_request(&cfg(ProxyType::Http11), &TargetAddress::Ip(IP), 443);
        assert!(std::str::from_utf8(&ip_req)
            .unwrap()
            .starts_with("CONNECT 192.168.1.10:443 HTTP/1.1\r\n"));
        assert_eq!(domain.to_dotted_decimal(), HOST);
    }

    #[test]
    fn socks4_failure_responses_and_truncation() {
        assert_eq!(socks4_error(0, 90), "");
        assert_eq!(socks4_error(0, 91), "Request rejected or failed");
        assert_eq!(socks4_error(0, 92), "Failed to connect to 'identd'");
        assert_eq!(socks4_error(0, 93), "'identd' user-id error");
        assert_eq!(socks4_error(0, 94), "Unknown command: 94");
        assert_eq!(socks4_error(1, 90), "Unknown protocol version: 1");
        for (ver, cd) in [(1u8, 90u8), (0, 91), (0, 92), (0, 93)] {
            let err = parse_socks4_response(&[ver, cd, 0, 0, 0, 0, 0, 0]).unwrap_err();
            assert_eq!(err.code(), PROXYERROR_REQUESTFAILED);
        }
        assert_eq!(
            parse_socks4_response(&[0, 90, 0, 80]),
            Err(ProxyError::Truncated { need: 8, got: 4 })
        );
    }

    #[test]
    fn socks5_method_auth_and_error_texts() {
        assert_eq!(parse_socks5_method_response(&[5, 0]).unwrap(), None);
        assert_eq!(
            parse_socks5_method_response(&[5, 2]).unwrap(),
            Some(Socks5Method::UserPass)
        );
        assert_eq!(
            parse_socks5_method_response(&[5, 255]).unwrap_err(),
            ProxyError::AuthTypeUnknown
        );
        // Non-5 VER is reported with GetSocks5Error(METHOD), byte 1.
        assert_eq!(
            parse_socks5_method_response(&[4, 5]).unwrap_err(),
            ProxyError::RequestFailed("Connection refused".to_owned())
        );
        assert_eq!(
            parse_socks5_method_response(&[5]),
            Err(ProxyError::Truncated { need: 2, got: 1 })
        );
        assert!(parse_socks5_auth_response(&[1, 0]).is_ok());
        assert_eq!(
            parse_socks5_auth_response(&[1, 1]).unwrap_err(),
            ProxyError::AuthFailed
        );
        assert_eq!(
            parse_socks5_auth_response(&[1]),
            Err(ProxyError::Truncated { need: 2, got: 1 })
        );
        assert_eq!(socks5_error(0), "");
        assert_eq!(socks5_error(1), "General SOCKS server failure");
        assert_eq!(socks5_error(2), "Connection not allowed by ruleset");
        assert_eq!(socks5_error(3), "Network unreachable");
        assert_eq!(socks5_error(4), "Host unreachable");
        assert_eq!(socks5_error(5), "Connection refused");
        assert_eq!(socks5_error(6), "TTL expired");
        assert_eq!(socks5_error(7), "Command not supported");
        assert_eq!(socks5_error(8), "Address type not supported");
        assert_eq!(socks5_error(9), "Unknown reply: 9");
    }

    #[test]
    fn socks5_connect_reply_ip_domain_ipv6_and_failures() {
        let ip_reply = [
            5, 0, 0, 1, 203, 0, 113, 5, 0x1F, 0x90,
        ];
        assert_eq!(socks5_connect_response_len(&ip_reply).unwrap(), 10);
        let parsed = parse_socks5_connect_response(&ip_reply).unwrap();
        assert_eq!(
            parsed.bound,
            Some(TargetAddress::Ip(Ipv4Addr::new(203, 0, 113, 5)))
        );
        assert_eq!(parsed.port, 8080);

        let domain_reply = [5, 0, 0, 3, 3, b'a', b'b', b'c', 0x00, 0x50];
        assert_eq!(socks5_connect_response_len(&domain_reply).unwrap(), 10);
        let parsed = parse_socks5_connect_response(&domain_reply).unwrap();
        assert_eq!(
            parsed.bound,
            Some(TargetAddress::Domain("abc".to_owned()))
        );
        assert_eq!(parsed.port, 80);
        // Truncated domain reply: 5 header bytes received, 10 expected.
        assert_eq!(
            socks5_connect_response_len(&domain_reply[..5]).unwrap(),
            10
        );
        assert_eq!(
            parse_socks5_connect_response(&domain_reply[..5]),
            Err(ProxyError::Truncated { need: 10, got: 5 })
        );

        let v6 = [5, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(socks5_connect_response_len(&v6).unwrap(), 22);
        let v6_parsed = parse_socks5_connect_response(&v6).unwrap();
        assert_eq!(v6_parsed.bound, None);
        assert_eq!(v6_parsed.port, 0);

        assert_eq!(
            parse_socks5_connect_response(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]),
            Err(ProxyError::RequestFailed(String::new()))
        );
        assert_eq!(
            socks5_connect_response_len(&[5, 0, 0, 9, 0]),
            Err(ProxyError::RequestFailed(
                "unsupported SOCKS5 address type".to_owned()
            ))
        );
        assert_eq!(
            socks5_connect_response_len(&[5, 0, 0]),
            Err(ProxyError::Truncated { need: 5, got: 3 })
        );
    }

    #[test]
    fn http_connect_reply_success_failure_and_truncation() {
        let ok = b"HTTP/1.1 200 Connection established\r\nVia: proxy\r\n\r\n";
        match parse_http_connect_response(ok).unwrap() {
            HttpParseResult::Complete(rsp) => {
                assert_eq!(rsp.status, 200);
                assert_eq!(rsp.reason, "Connection established");
                assert_eq!(rsp.headers, "Via: proxy");
            }
            HttpParseResult::NeedMore => panic!("complete header expected"),
        }
        // Incremental: prefix before the final CRLFCRLF is still incomplete.
        assert_eq!(
            parse_http_connect_response(&ok[..ok.len() - 4]).unwrap(),
            HttpParseResult::NeedMore
        );
        assert_eq!(
            parse_http_connect_response(b"").unwrap(),
            HttpParseResult::NeedMore
        );
        assert_eq!(
            parse_http_connect_response(b"GET / HTTP/1.1\r\n\r\n").unwrap_err(),
            ProxyError::InvalidHttpResponse("No valid HTTP response".to_owned())
        );
        assert_eq!(
            parse_http_connect_response(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
                .unwrap_err(),
            ProxyError::RequestFailed("HTTP/1.1 407 Proxy Authentication Required".to_owned())
        );
        assert_eq!(
            parse_http_connect_response(b"HTTP/1.1xxx\r\n\r\n").unwrap_err(),
            ProxyError::RequestFailed("HTTP/1.1xxx".to_owned())
        );
        assert_eq!(
            parse_http_connect_response(b"HTTP/1.1 299 OK\r\n\r\n").unwrap(),
            HttpParseResult::Complete(HttpConnectResponse {
                status: 299,
                reason: "OK".to_owned(),
                headers: String::new(),
            })
        );
    }

    #[test]
    fn state_machine_socks4_and_socks4a() {
        let mut h = ProxyHandshake::new(cfg(ProxyType::Socks4), TargetAddress::Ip(IP), 8080).unwrap();
        assert_eq!(h.state(), ProxyState::Idle);
        assert_eq!(
            h.on_connect().unwrap(),
            HandshakeAction::Send(vec![4, 1, 0x1F, 0x90, 192, 168, 1, 10, 0])
        );
        assert_eq!(h.state().code(), 1);
        assert_eq!(
            h.on_receive(&[0, 90, 0x1F, 0x90]).unwrap(),
            HandshakeAction::NeedMore { have: 4, need: 8 }
        );
        assert_eq!(
            h.on_receive(&[192, 168, 1, 10]).unwrap(),
            HandshakeAction::Connected
        );
        assert_eq!(h.state(), ProxyState::Established);
        assert_eq!(h.state().code(), 0);
        // Post-CONNECT bytes are transparent passthrough.
        assert_eq!(h.on_receive(b"ed2k-payload").unwrap(), HandshakeAction::Connected);

        let mut h4a =
            ProxyHandshake::new(cfg(ProxyType::Socks4a), TargetAddress::Domain(HOST.to_owned()), 80)
                .unwrap();
        let expected = socks4_request(&TargetAddress::Domain(HOST.to_owned()), 80, true).unwrap();
        assert_eq!(h4a.on_connect().unwrap(), HandshakeAction::Send(expected));
        assert_eq!(
            h4a.on_receive(&[0, 90, 0, 80, 0, 0, 0, 0]).unwrap(),
            HandshakeAction::Connected
        );
    }

    #[test]
    fn state_machine_socks5_without_auth() {
        let mut h = ProxyHandshake::new(cfg(ProxyType::Socks5), TargetAddress::Ip(IP), 8080).unwrap();
        assert_eq!(
            h.on_connect().unwrap(),
            HandshakeAction::Send(vec![5, 1, 0])
        );
        assert_eq!(
            h.on_receive(&[5]).unwrap(),
            HandshakeAction::NeedMore { have: 1, need: 2 }
        );
        assert_eq!(
            h.on_receive(&[0]).unwrap(),
            HandshakeAction::Send(vec![5, 1, 0, 1, 192, 168, 1, 10, 0x1F, 0x90])
        );
        assert_eq!(h.state(), ProxyState::ConnectSent);
        assert_eq!(
            h.on_receive(&[5, 0, 0, 1, 127, 0, 0, 1, 0x1F, 0x90]).unwrap(),
            HandshakeAction::Connected
        );
        assert_eq!(h.state(), ProxyState::Established);
        assert!(h.on_connect().is_err());
    }

    #[test]
    fn state_machine_socks5_with_auth_and_truncated_connect_reply() {
        let conf = ProxyConfig::with_credentials(ProxyType::Socks5, "proxy.local", 1080, "user", "pass");
        let mut h = ProxyHandshake::new(conf, TargetAddress::Domain(HOST.to_owned()), 80).unwrap();
        assert_eq!(
            h.on_connect().unwrap(),
            HandshakeAction::Send(vec![5, 2, 2, 0])
        );
        assert_eq!(
            h.on_receive(&[5, 2]).unwrap(),
            HandshakeAction::Send(vec![1, 4, b'u', b's', b'e', b'r', 4, b'p', b'a', b's', b's'])
        );
        assert_eq!(h.state(), ProxyState::AuthSent);
        assert_eq!(
            h.on_receive(&[1, 0]).unwrap(),
            HandshakeAction::Send({
                let mut v = vec![5, 1, 0, 3, HOST.len() as u8];
                v.extend_from_slice(HOST.as_bytes());
                v.extend_from_slice(&[0, 80]);
                v
            })
        );
        assert_eq!(h.state(), ProxyState::ConnectSent);
        // 5-byte FQDN reply prefix: header valid but body still missing.
        assert_eq!(
            h.on_receive(&[5, 0, 0, 3, 3]).unwrap(),
            HandshakeAction::NeedMore { have: 5, need: 10 }
        );
        assert_eq!(
            h.on_receive(&[b'a', b'b', b'c', 0x00, 0x50]).unwrap(),
            HandshakeAction::Connected
        );
    }

    #[test]
    fn state_machine_socks5_authentication_failures() {
        let no_creds = cfg(ProxyType::Socks5);
        let mut h = ProxyHandshake::new(no_creds, TargetAddress::Ip(IP), 80).unwrap();
        h.on_connect().unwrap();
        assert_eq!(
            h.on_receive(&[5, 2]).unwrap_err(),
            ProxyError::AuthNoLogon
        );

        let mut h = ProxyHandshake::new(
            ProxyConfig::with_credentials(ProxyType::Socks5, "p", 1, "u", "pw"),
            TargetAddress::Ip(IP),
            80,
        )
        .unwrap();
        h.on_connect().unwrap();
        h.on_receive(&[5, 2]).unwrap();
        assert_eq!(
            h.on_receive(&[1, 1]).unwrap_err(),
            ProxyError::AuthFailed
        );
        // Failure calls Reset() + ClearBuffer(): the state machine is idle.
        assert_eq!(h.state(), ProxyState::Idle);
        assert_eq!(
            h.on_receive(&[]).unwrap_err(),
            ProxyError::RequestFailed("no proxy handshake in progress".to_owned())
        );
    }

    #[test]
    fn state_machine_http_and_direct_connection() {
        let mut h = ProxyHandshake::new(cfg(ProxyType::Http11), TargetAddress::Ip(IP), 80).unwrap();
        let req = http_connect_request(&cfg(ProxyType::Http11), &TargetAddress::Ip(IP), 80);
        assert_eq!(h.on_connect().unwrap(), HandshakeAction::Send(req));
        assert_eq!(
            h.on_receive(b"HTTP/1.1 200 OK\r\n").unwrap(),
            HandshakeAction::NeedMore { have: 17, need: 18 }
        );
        assert_eq!(
            h.on_receive(b"\r\n").unwrap(),
            HandshakeAction::Connected
        );
        assert_eq!(h.state(), ProxyState::Established);

        let mut direct = ProxyHandshake::new(ProxyConfig::none(), TargetAddress::Ip(IP), 80).unwrap();
        assert_eq!(direct.on_connect().unwrap(), HandshakeAction::Connected);
        assert_eq!(direct.state(), ProxyState::Established);
        assert_eq!(
            ProxyHandshake::new(cfg(ProxyType::Socks4), TargetAddress::Ip(IP), 80)
                .unwrap()
                .on_receive(&[0])
                .unwrap_err(),
            ProxyError::RequestFailed("no proxy handshake in progress".to_owned())
        );
    }
}
