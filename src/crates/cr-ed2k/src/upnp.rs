//! P2-04 — eD2k UPnP port mapping, dual-implementation fallback and lease renewal.
//!
//! A 1:1, std-only state-machine port of the stock eMule 0.60d UPnP layer. The
//! module performs **no network I/O**: every gateway discovery, AddPortMapping /
//! DeletePortMapping / GetSpecificPortMappingEntry and ICS firewall action goes
//! through the [`UpnpIo`] trait boundary, and all clocks are injected as
//! `Duration` arguments. No threads, timers, sockets or COM objects are created
//! here; the host owns those and drives the state machine with
//! [`UpnpManager::start`] / [`UpnpManager::execute`] /
//! [`UpnpManager::on_result`] / [`UpnpManager::on_timer_tick`].
//!
//! # Source basis (read-only baseline `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! - `EmuleDlg.cpp`
//!   - `UPnPTimeOutTimer` (~3425): posts `UM_UPNP_RESULT` with `UPNP_TIMEOUT`.
//!   - `OnUPnPResult` (~3430-3467): `bWasRefresh = lParam != 0`; on a non-refresh
//!     failure, timeout calls `StopAsyncFind()` + `DeletePorts()`, then
//!     `SwitchImplentation()` and `StartUPnP(false)` retry **before** the timer
//!     is killed; only a final result kills the timer and, on `UPNP_OK`, stores
//!     `SetLastWorkingUPnPImpl(impl->GetImplementationID())`. A refresh result
//!     never triggers fallback and never remembers an implementation.
//!   - `StartUPnP` (~3490-3514): guards on `m_hUPnPTimeOutTimer == 0 || !bReset`,
//!     calls `Reset()` only on `bReset`, requires `impl->IsReady()`, arms the
//!     `SEC2MS(40)` timeout only on `bReset`, and starts discovery with
//!     `nForceTCPPort ? nForceTCPPort : thePrefs.GetPort()`,
//!     `nForceUDPPort ? nForceUDPPort : thePrefs.GetUDPPort()` and
//!     `thePrefs.GetWSUseUPnP() ? thePrefs.GetWSPort() : 0`. Not-ready posts
//!     `UPNP_FAILED` immediately.
//!   - `RefreshUPnP` (~3516-3539): returns when UPnP is disabled or a timer is
//!     running; requires `IsReady()`; only calls `CheckAndRefresh()` and arms a
//!     `SEC2MS(10)` timeout when `bRequestAnswer` is set, otherwise it clears
//!     the result-message sink.
//!   - `StartConnection` (~1957-1972): delays connecting while the UPnP timer
//!     runs (`m_bConnectRequestDelayedForUPnP`), a second click connects anyway
//!     and kills the timer. This avoids a LowID caused by connecting before the
//!     ports are forwarded.
//!   - `Emule.cpp:562-583` / `FirewallOpener.cpp`: separate Windows XP ICS path
//!     (`Init ~45`, `DoAction ~94`, `AddRule ~178`, `OpenPort ~281`) removing
//!     old `eMule_TCP_Port` / `eMule_UDP_Port` rules and adding them back.
//! - `UPnPImplWrapper.cpp`
//!   - ctor (~31-40): builds the available list as WinServ, then MiniLib; adds
//!     `CUPnPImplNone` when both are disabled.
//!   - `Init` (~49-67), `Reset` (~69-74), `SwitchImplentation` (~76-84): the
//!     last-working implementation ID is moved to the head of the active slot;
//!     otherwise the list head wins. `Reset` returns all used implementations
//!     to the tail of the available list before `Init`. `SwitchImplentation`
//!     takes the available head, appends the old active one to `used`, and
//!     returns false when nothing is left. Hence the fallback chain is
//!     **MiniUPnP → Windows COM → (none)** with the stock default last-working
//!     ID `1 /*MiniUPnPLib*/` (`Preferences.cpp:2454`), and **Windows COM →
//!     MiniUPnP** when the last working ID is `0`.
//! - `UPnPImplMiniLib.cpp`
//!   - `StartDiscovery` (~147-161): stores old ports, sets `TRIS_UNKNOWN`,
//!     clears `m_bCheckAndRefresh`, cleans up and starts the async thread.
//!   - `CheckAndRefresh` (~163-185): refuses when aborted, when there was no
//!     prior success, when no IGD/control URL exists, when TCP port is 0 or
//!     when the implementation is busy; otherwise sets `m_bCheckAndRefresh`
//!     and starts a thread.
//!   - `CStartDiscoveryThread::Run` (~202-300): `upnpDiscover(2000, ...)` +
//!     `UPNP_GetValidIGD`, no IGD ⇒ `TRIS_FALSE`; on first discovery deletes
//!     old ports, then opens TCP, UDP (only if nonzero) and the web port;
//!     success ⇒ `TRIS_TRUE` and `m_bSucceededOnce = true`.
//!   - `OpenPort` (~302-367): on refresh, `UPNP_GetSpecificPortMappingEntry`
//!     confirms an existing mapping and skips re-adding; otherwise
//!     `UPNP_AddPortMapping(external == internal == port, LAN IP,
//!     "eMule_TCP"/"eMule_UDP")`, then re-checks with
//!     `UPNP_GetSpecificPortMappingEntry`. A failed verification is counted as
//!     failure on purpose so the fallback implementations are still tried.
//!   - `DeletePort` (~101-112) / `DeletePorts` (~91-145): delete old TCP, UDP
//!     and web-TCP mappings and zero the remembered ports.
//! - `UPnPImplWinServ.cpp`
//!   - `StartDiscovery` (~278-313): searches
//!     `urn:schemas-upnp-org:device:WANConnectionDevice:1` first, sets ports
//!     only when `nTCPPort != 0`, resets `TRIS_UNKNOWN`.
//!   - `OnSearchComplete` (~410-445) and `CDeviceFinderCallback::SearchComplete`
//!     (~1131-1141): when the first search finds no devices, retry once with
//!     `urn:schemas-upnp-org:device:InternetGatewayDevice:1`; on the second
//!     empty result post failure.
//!   - `MapPort` (~521-602): `GetStatusInfo`, skip WANPPP/WANIP by settings,
//!     on `Connected` resolve the LAN IP, delete existing mappings and create
//!     new ones.
//!   - `CreatePortMappings` (~811-849): map **UDP first** (buggy routers
//!     overwrite TCP), then TCP, then the optional web TCP port (failure only
//!     warns); success sets `TRIS_TRUE` without a second verification.
//!   - `InvokeAction` (~853-885) packs COM VARIANT arguments; `DeletePorts`
//!     (~617-625) removes existing mappings.
//!   - `UPnPImplWinServ.h:85-90`: `CheckAndRefresh()` always returns false —
//!     the Windows COM implementation has **no** refresh/lease-renewal support.
//! - `UPnPImpl.h:21-33,41-47` — `TRISTATE`, `UPNP_IMPL_WINDOWSERVICE=0`,
//!   `UPNP_IMPL_MINIUPNPLIB=1`, `UPNP_IMPL_NONE=2` and `UPNP_OK/FAILED/TIMEOUT`.
//!   `UPnPImpl.cpp:47-53` shows `SendResultMessage` uses `m_bCheckAndRefresh`
//!   as the `lParam` that becomes `bWasRefresh`.
//! - `ServerSocket.cpp:317-339` — LowID refresh rule: `GetSmartIdState() > 0`,
//!   `if (state++ == 1) RefreshUPnP(false)`, then
//!   `SetSmartIdState(state > 2 ? 0 : state)`; a HighID resets the state to 1.
//!   With `IsLowID(id) == id < 16777216` (`OtherFunctions.h:453-456`) this
//!   refreshes **exactly once** per three LowID observations (state 1→2→0).
//! - `Kademlia.cpp:218-223,413-430` — renewal: after a firewall check,
//!   `m_tNextUPnPCheck = now + HR2S(1) - MIN2S(1)` (59 minutes) and calling
//!   `RefreshUPnP()` clears it until the next firewall check.
//!
//! # Mapped port set
//!
//! TCP data port (mandatory), UDP port (when nonzero) and the optional TCP web
//! interface port (when nonzero); every discovery first removes the previously
//! forwarded ports (including a late-bound old web port). The web mapping is
//! deliberately non-fatal; losing TCP or UDP fails the whole attempt.
//!
//! # Boundaries / deliberate deviations
//!
//! - The C++ result message and timer callbacks become explicit
//!   [`UpnpResult`] / [`TimerEvent`] values; the host calls `on_result`.
//! - `Reset()` is exposed as [`UpnpManager::reset`]; `switch_implementation`
//!   is internal to the failure path so a retry cannot be forgotten.
//! - C++ `ASSERT(0)` branches (starting while a timer runs, refresh while a
//!   timer runs) return [`UpnpError::Busy`] instead of aborting the process.
//! - `UPNPCOMMAND_*` errors and COM `HRESULT`s are surfaced as
//!   [`UpnpError::Io`] from the trait; "no device/IGD found" is `Ok(None)` and
//!   maps to `UPNP_FAILED`, matching the C++ result message.

#![forbid(unsafe_code)]

use std::fmt;
use std::time::Duration;

/// `SEC2MS(40)` in `EmuleDlg.cpp:3502` — initial discovery timeout.
pub const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(40);
/// `SEC2MS(10)` in `EmuleDlg.cpp:3527` — refresh-answer timeout.
pub const REFRESH_TIMEOUT: Duration = Duration::from_secs(10);
/// `HR2S(1) - MIN2S(1)` in `Kademlia.cpp:428-429` — 59 minutes.
pub const RENEWAL_DELAY: Duration = Duration::from_secs(59 * 60);
/// `upnpDiscover(2000, ...)` in `UPnPImplMiniLib.cpp:224`.
pub const MINIUPNP_DISCOVERY_MS: u64 = 2000;
/// `IsAsyncFindRunning` idle timeout in `UPnPImplWinServ.h:99-111`.
pub const WINSERV_IDLE_MS: u64 = 10_000;
/// `IsLowID` in `OtherFunctions.h:453-456`.
pub const LOW_ID_LIMIT: u32 = 0x0100_0000;
/// `FirewallOpener.h:42-43` — ICS rule names.
pub const ICS_RULE_TCP: &str = "eMule_TCP_Port";
pub const ICS_RULE_UDP: &str = "eMule_UDP_Port";
/// `urn:schemas-upnp-org:device:WANConnectionDevice:1` / `InternetGatewayDevice:1`.
pub const WANSERVICE_DEVICE: &str = "urn:schemas-upnp-org:device:WANConnectionDevice:1";
pub const INTERNET_GATEWAY_DEVICE: &str = "urn:schemas-upnp-org:device:InternetGatewayDevice:1";

/// `TRISTATE` from `UPnPImpl.h:21-26`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriState {
    False,
    Unknown,
    True,
}

impl TriState {
    /// Numeric value used by the C++ enum.
    pub const fn code(self) -> u8 {
        match self {
            Self::False => 0,
            Self::Unknown => 1,
            Self::True => 2,
        }
    }
}

/// `UPNP_IMPLEMENTATION` from `UPnPImpl.h:28-33`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Implementation {
    WinServ,
    MiniUpnp,
    None,
}

impl Implementation {
    /// `GetImplementationID()`.
    pub const fn id(self) -> i32 {
        match self {
            Self::WinServ => 0,
            Self::MiniUpnp => 1,
            Self::None => 2,
        }
    }

    /// Inverse of [`Implementation::id`].
    pub const fn from_id(id: i32) -> Option<Self> {
        match id {
            0 => Some(Self::WinServ),
            1 => Some(Self::MiniUpnp),
            2 => Some(Self::None),
            _ => None,
        }
    }

    /// `UPnPImplWinServ.h:85-90` returns false; only MiniLib can refresh.
    pub const fn supports_refresh(self) -> bool {
        matches!(self, Self::MiniUpnp)
    }
}

/// Transport of a mapped port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Protocol {
    Tcp,
    Udp,
}

impl Protocol {
    /// `"TCP"` / `"UDP"` as used by both implementations.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tcp => "TCP",
            Self::Udp => "UDP",
        }
    }
}

/// Identity of one mapping (external port + protocol).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PortKey {
    pub port: u16,
    pub protocol: Protocol,
}

impl PortKey {
    pub const fn new(port: u16, protocol: Protocol) -> Self {
        Self { port, protocol }
    }
}

/// `CUPnPImpl::UPNP_OK/FAILED/TIMEOUT` (`UPnPImpl.h:42-47`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpnpOutcomeCode {
    Ok,
    Failed,
    Timeout,
}

impl UpnpOutcomeCode {
    pub const fn code(self) -> u8 {
        match self {
            Self::Ok => 0,
            Self::Failed => 1,
            Self::Timeout => 2,
        }
    }
}

/// Result message posted by `SendResultMessage` (`UPnPImpl.cpp:47-53`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpnpResult {
    pub code: UpnpOutcomeCode,
    /// `lParam != 0`, i.e. `m_bCheckAndRefresh`.
    pub refresh: bool,
}

impl UpnpResult {
    pub const fn new(code: UpnpOutcomeCode, refresh: bool) -> Self {
        Self { code, refresh }
    }

    pub const fn ok(refresh: bool) -> Self {
        Self::new(UpnpOutcomeCode::Ok, refresh)
    }

    pub const fn failed(refresh: bool) -> Self {
        Self::new(UpnpOutcomeCode::Failed, refresh)
    }

    pub const fn timeout(refresh: bool) -> Self {
        Self::new(UpnpOutcomeCode::Timeout, refresh)
    }

    pub const fn is_success(self) -> bool {
        matches!(self.code, UpnpOutcomeCode::Ok)
    }
}

impl fmt::Display for UpnpResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.code {
            UpnpOutcomeCode::Ok => "UPNP_OK",
            UpnpOutcomeCode::Failed => "UPNP_FAILED",
            UpnpOutcomeCode::Timeout => "UPNP_TIMEOUT",
        };
        write!(f, "{name}(refresh={})", self.refresh)
    }
}

/// Errors surfaced by the public API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpnpError {
    /// `RefreshUPnP` when `thePrefs.IsUPnPEnabled()` is false.
    Disabled,
    /// A timer is running where the C++ code would `ASSERT(0)`.
    Busy,
    /// `impl->IsReady()` was false.
    NotReady,
    /// Invalid `UpnpConfig`.
    InvalidConfig(&'static str),
    /// Illegal `PortMapping` state transition.
    InvalidTransition {
        port: u16,
        protocol: Protocol,
        from: MappingState,
        to: MappingState,
    },
    /// Error returned by an [`UpnpIo`] callback (`UPNPCOMMAND_*` / `HRESULT`).
    Io(String),
}

impl fmt::Display for UpnpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disabled => write!(f, "UPnP is disabled"),
            Self::Busy => write!(f, "UPnP timer already running"),
            Self::NotReady => write!(f, "UPnP implementation is not ready"),
            Self::InvalidConfig(msg) => write!(f, "invalid UPnP config: {msg}"),
            Self::InvalidTransition { port, protocol, from, to } => {
                write!(f, "invalid mapping transition {from:?} -> {to:?} for {}:{}", protocol.as_str(), port)
            }
            Self::Io(msg) => write!(f, "UPnP I/O error: {msg}"),
        }
    }
}

impl std::error::Error for UpnpError {}

pub type Result<T> = std::result::Result<T, UpnpError>;

/// Per-port state machine; the `TRISTATE` on the implementation is the
/// aggregate of these states plus [`UpnpManager::port_state`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MappingState {
    /// `TRIS_UNKNOWN` — nothing decided yet.
    Unknown,
    /// AddPortMapping was issued.
    Adding,
    /// AddPortMapping succeeded, verification pending.
    Added,
    /// Verified by GetSpecificPortMappingEntry (or WinServ's optimistic OK).
    Verified,
    /// Refresh found the mapping gone; reopen it.
    Missing,
    /// Explicitly deleted.
    Removed,
    /// Add/verify failed.
    Failed,
}

/// One port mapping, including the eMule description used by the impl.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortMapping {
    pub key: PortKey,
    /// `"eMule_TCP"` / `"eMule_UDP"` (MiniLib) or `"eMule TCP"` /
    /// `"eMule UDP"` (WinServ `CreatePortMappings`).
    pub description: &'static str,
    /// Web interface mapping: a failure here must not fail the whole attempt.
    pub optional: bool,
    pub state: MappingState,
}

impl PortMapping {
    pub fn new(port: u16, protocol: Protocol, description: &'static str, optional: bool) -> Self {
        Self {
            key: PortKey::new(port, protocol),
            description,
            optional,
            state: MappingState::Unknown,
        }
    }

    pub const fn key(&self) -> PortKey {
        self.key
    }

    /// `Unknown | Missing | Failed -> Adding`.
    pub fn begin_add(&mut self) -> Result<()> {
        match self.state {
            MappingState::Unknown | MappingState::Missing | MappingState::Failed => {
                self.state = MappingState::Adding;
                Ok(())
            }
            other => Err(Self::transition_error(self.key, other, MappingState::Adding)),
        }
    }

    /// `Adding -> Added`.
    pub fn mark_added(&mut self) -> Result<()> {
        match self.state {
            MappingState::Adding => {
                self.state = MappingState::Added;
                Ok(())
            }
            other => Err(Self::transition_error(self.key, other, MappingState::Added)),
        }
    }

    /// Apply a `GetSpecificPortMappingEntry` result (or WinServ's optimistic
    /// success): `Added -> Verified|Failed`, `Verified -> Verified|Missing`.
    pub fn verify(&mut self, present: bool) -> Result<()> {
        let to = match (self.state, present) {
            (MappingState::Added | MappingState::Verified | MappingState::Missing, true) => {
                MappingState::Verified
            }
            (MappingState::Added, false) => MappingState::Failed,
            (MappingState::Verified | MappingState::Failed, false) => MappingState::Missing,
            (other, _) => return Err(Self::transition_error(self.key, other, MappingState::Verified)),
        };
        self.state = to;
        Ok(())
    }

    /// Refresh observed that the mapping disappeared.
    pub fn mark_missing(&mut self) -> Result<()> {
        match self.state {
            MappingState::Verified | MappingState::Added | MappingState::Failed => {
                self.state = MappingState::Missing;
                Ok(())
            }
            other => Err(Self::transition_error(self.key, other, MappingState::Missing)),
        }
    }

    /// Idempotent `DeletePortMapping`.
    pub fn remove(&mut self) -> Result<()> {
        self.state = MappingState::Removed;
        Ok(())
    }

    pub const fn is_active(&self) -> bool {
        matches!(self.state, MappingState::Verified)
    }

    fn transition_error(key: PortKey, from: MappingState, to: MappingState) -> UpnpError {
        UpnpError::InvalidTransition {
            port: key.port,
            protocol: key.protocol,
            from,
            to,
        }
    }
}

/// Window in which a discovery / refresh result must arrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerKind {
    Discovery,
    Refresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpnpTimer {
    pub kind: TimerKind,
    pub started_at: Duration,
    pub deadline: Duration,
}

impl UpnpTimer {
    pub fn new(kind: TimerKind, now: Duration, timeout: Duration) -> Self {
        Self {
            kind,
            started_at: now,
            deadline: now + timeout,
        }
    }

    pub fn expired(&self, now: Duration) -> bool {
        now >= self.deadline
    }
}

/// `Preferences::ProxySettings`-style input for the UPnP layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpnpConfig {
    /// `thePrefs.GetPort()`.
    pub tcp_port: u16,
    /// `thePrefs.GetUDPPort()`; zero disables the UDP mapping.
    pub udp_port: u16,
    /// `thePrefs.GetWSUseUPnP() ? thePrefs.GetWSPort() : 0`.
    pub tcp_web_port: u16,
    /// `thePrefs.IsUPnPEnabled()`.
    pub enable_upnp: bool,
    /// `thePrefs.m_pszBindAddrA` passed to `upnpDiscover`.
    pub bind_addr: Option<String>,
    /// `thePrefs.IsWinServUPnPImplDisabled()`.
    pub disable_winserv_impl: bool,
    /// `thePrefs.IsMinilibUPnPImplDisabled()`.
    pub disable_miniupnp_impl: bool,
    /// `thePrefs.GetLastWorkingUPnPImpl()`; stock default is MiniUPnPLib.
    pub last_working_impl: Option<Implementation>,
    /// `thePrefs.IsOpenPortsOnStartupEnabled()` (separate ICS path).
    pub open_ports_on_startup: bool,
    /// `SEC2MS(40)`; settable so tests stay deterministic.
    pub discovery_timeout: Duration,
    /// `SEC2MS(10)`.
    pub refresh_timeout: Duration,
    /// `HR2S(1) - MIN2S(1)`.
    pub renewal_delay: Duration,
}

impl Default for UpnpConfig {
    fn default() -> Self {
        Self {
            tcp_port: 4662,
            udp_port: 4672,
            tcp_web_port: 0,
            enable_upnp: true,
            bind_addr: None,
            disable_winserv_impl: false,
            disable_miniupnp_impl: false,
            last_working_impl: Some(Implementation::MiniUpnp),
            open_ports_on_startup: false,
            discovery_timeout: DISCOVERY_TIMEOUT,
            refresh_timeout: REFRESH_TIMEOUT,
            renewal_delay: RENEWAL_DELAY,
        }
    }
}

impl UpnpConfig {
    pub fn validate(&self) -> Result<()> {
        if self.tcp_port == 0 {
            return Err(UpnpError::InvalidConfig("TCP port must be nonzero"));
        }
        if self.discovery_timeout.is_zero()
            || self.refresh_timeout.is_zero()
            || self.renewal_delay.is_zero()
        {
            return Err(UpnpError::InvalidConfig("timeouts and renewal delay must be nonzero"));
        }
        Ok(())
    }

    /// The complete mapping set for one implementation, in source order:
    /// TCP, UDP (if any), web TCP (if any).
    pub fn mapped_ports(&self, implementation: Implementation) -> Vec<PortMapping> {
        let (tcp_desc, udp_desc) = match implementation {
            Implementation::MiniUpnp => ("eMule_TCP", "eMule_UDP"),
            Implementation::WinServ | Implementation::None => ("eMule TCP", "eMule UDP"),
        };
        let mut mappings = Vec::with_capacity(3);
        mappings.push(PortMapping::new(self.tcp_port, Protocol::Tcp, tcp_desc, false));
        if self.udp_port != 0 {
            mappings.push(PortMapping::new(self.udp_port, Protocol::Udp, udp_desc, false));
        }
        if self.tcp_web_port != 0 {
            mappings.push(PortMapping::new(self.tcp_web_port, Protocol::Tcp, tcp_desc, true));
        }
        mappings
    }
}

/// `CUPnPImplWrapper` — available / used lists and the active slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImplWrapper {
    available: Vec<Implementation>,
    used: Vec<Implementation>,
    active: Implementation,
}

impl ImplWrapper {
    /// Constructor plus `Init()` from `UPnPImplWrapper.cpp:31-67`.
    pub fn new(config: &UpnpConfig) -> Self {
        let mut available = Vec::new();
        if !config.disable_winserv_impl {
            available.push(Implementation::WinServ);
        }
        if !config.disable_miniupnp_impl {
            available.push(Implementation::MiniUpnp);
        }
        if available.is_empty() {
            available.push(Implementation::None);
        }
        let mut wrapper = Self {
            available,
            used: Vec::new(),
            active: Implementation::None,
        };
        wrapper.init(config.last_working_impl);
        wrapper
    }

    /// Move the last working ID to the active slot, else take the head.
    pub fn init(&mut self, last_working: Option<Implementation>) {
        self.active = Implementation::None;
        if let Some(id) = last_working {
            if let Some(pos) = self.available.iter().position(|item| *item == id) {
                self.active = self.available.remove(pos);
            }
        }
        if self.active == Implementation::None {
            self.active = self.available.remove(0);
        }
        self.used.push(self.active);
    }

    /// `Reset()` — return used implementations to the available tail, then init.
    pub fn reset(&mut self, last_working: Option<Implementation>) {
        while !self.used.is_empty() {
            let item = self.used.remove(0);
            self.available.push(item);
        }
        self.init(last_working);
    }

    /// `SwitchImplentation()` — false when no implementation is left.
    pub fn switch_implementation(&mut self) -> bool {
        if self.available.is_empty() {
            return false;
        }
        self.active = self.available.remove(0);
        self.used.push(self.active);
        true
    }

    pub const fn active(&self) -> Implementation {
        self.active
    }

    pub fn available(&self) -> &[Implementation] {
        &self.available
    }

    pub fn used(&self) -> &[Implementation] {
        &self.used
    }
}

/// Which gateway discovery the host must perform for a given implementation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoveryRequest {
    /// `upnpDiscover(2000, bindAddr, ...) + UPNP_GetValidIGD`.
    MiniUpnp {
        bind_addr: Option<String>,
        discover_ms: u64,
    },
    /// `IUPnPDeviceFinder::FindAsync` on one of the two search URNs.
    WinServ {
        device_type: WinServDeviceType,
        second_try: bool,
    },
    /// `CUPnPImplNone` — always reports `UPNP_FAILED`.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinServDeviceType {
    WanConnection,
    InternetGateway,
}

impl WinServDeviceType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WanConnection => WANSERVICE_DEVICE,
            Self::InternetGateway => INTERNET_GATEWAY_DEVICE,
        }
    }
}

/// What `StartUPnP` produced for the host to execute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartPlan {
    pub implementation: Implementation,
    pub request: Option<DiscoveryRequest>,
    /// Set when `IsReady()` was false or the dummy impl is active.
    pub immediate: Option<UpnpResult>,
    /// The 40 s timer is armed only on `bReset`; failures keep it across retries.
    pub timer: Option<UpnpTimer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshStartReason {
    Started,
    Disabled,
    NotReady,
    Unsupported,
    NotForwarded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshPlan {
    pub implementation: Implementation,
    pub started: bool,
    pub reason: RefreshStartReason,
    /// `SEC2MS(10)` only when `bRequestAnswer` was set.
    pub timer: Option<UpnpTimer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub implementation: Implementation,
    pub result: UpnpResult,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpnpReport {
    pub result: UpnpResult,
    /// Implementation that produced the final result.
    pub implementation: Implementation,
    /// Every implementation tried, oldest first (including retries).
    pub attempts: Vec<Attempt>,
    pub timer_cleared: bool,
    /// `StartConnection()` should now be called.
    pub connect_released: bool,
    /// `SetLastWorkingUPnPImpl` value, if one was stored.
    pub remembered: Option<Implementation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(UpnpReport),
    /// `SwitchImplentation()` succeeded and `StartUPnP(false)` was issued.
    Retry {
        failed: Implementation,
        attempt: Attempt,
        plan: StartPlan,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerEvent {
    /// `UPnPTimeOutTimer` fired.
    Expired {
        timer: UpnpTimer,
        result: UpnpResult,
    },
    /// `CKademlia::m_tNextUPnPCheck` elapsed; call `refresh(false, now)`.
    RenewalDue { due: Duration },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionDecision {
    /// A UPnP timer is running; wait for the result to avoid a LowID.
    Delayed,
    /// Connect now (the timer was killed on the second request).
    Connect,
}

/// The only network / OS boundary. Every method is synchronous; hosts with
/// asynchronous APIs should call [`UpnpManager::on_result`] when the callback
/// fires instead of using [`UpnpManager::drive`].
pub trait UpnpIo {
    /// `CUPnPImpl::IsReady()`.
    fn is_ready(&self, implementation: Implementation) -> bool;

    /// `Ok(Some(lan_ip))` = valid IGD, `Ok(None)` = no device/IGD.
    fn discover_miniupnp(&mut self, bind_addr: Option<&str>, discover_ms: u64) -> Result<Option<String>>;

    /// `Ok(Some(lan_ip))` = at least one gateway device, `Ok(None)` = none.
    fn discover_winserv(&mut self, device_type: WinServDeviceType, second_try: bool) -> Result<Option<String>>;

    /// `UPNP_GetSpecificPortMappingEntry`.
    fn mapping_exists(&mut self, port: u16, protocol: Protocol) -> Result<bool>;

    /// `UPNP_AddPortMapping` / COM `InvokeAction("AddPortMapping", ...)`.
    fn add_mapping(&mut self, mapping: &PortMapping, lan_ip: &str) -> Result<()>;

    /// `UPNP_DeletePortMapping` / COM `DeletePortMapping`.
    fn delete_mapping(&mut self, port: u16, protocol: Protocol) -> Result<()>;

    /// `CFirewallOpener::DoAction(FOC_ADDRULE)`.
    fn open_firewall_rule(&mut self, port: u16, protocol: Protocol, rule_name: &str) -> Result<bool>;

    /// `CFirewallOpener::DoesFWConnectionExist()`.
    fn firewall_connection_exists(&mut self) -> Result<bool>;

    /// `CFirewallOpener::RemoveRule(name)`.
    fn remove_firewall_rule(&mut self, rule_name: &str) -> Result<()>;
}

/// Owns the whole UPnP state machine.
pub struct UpnpManager<I: UpnpIo> {
    config: UpnpConfig,
    io: I,
    wrapper: ImplWrapper,
    mappings: Vec<PortMapping>,
    old_ports: Vec<PortKey>,
    old_web_port: u16,
    lan_ip: String,
    timer: Option<UpnpTimer>,
    port_state: TriState,
    succeeded_once: bool,
    smart_id_state: u8,
    next_renewal: Option<Duration>,
    connect_delayed: bool,
    async_find_aborted: bool,
    async_find_stops: u32,
    last_attempt_at: Option<Duration>,
    last_io_error: Option<String>,
}

impl<I: UpnpIo> UpnpManager<I> {
    pub fn new(config: UpnpConfig, io: I) -> Result<Self> {
        config.validate()?;
        let wrapper = ImplWrapper::new(&config);
        Ok(Self {
            config,
            io,
            wrapper,
            mappings: Vec::new(),
            old_ports: Vec::new(),
            old_web_port: 0,
            lan_ip: String::new(),
            timer: None,
            port_state: TriState::False,
            succeeded_once: false,
            smart_id_state: 0,
            next_renewal: None,
            connect_delayed: false,
            async_find_aborted: false,
            async_find_stops: 0,
            last_attempt_at: None,
            last_io_error: None,
        })
    }

    pub fn config(&self) -> &UpnpConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut UpnpConfig {
        &mut self.config
    }

    pub fn io(&self) -> &I {
        &self.io
    }

    pub fn io_mut(&mut self) -> &mut I {
        &mut self.io
    }

    pub fn wrapper(&self) -> &ImplWrapper {
        &self.wrapper
    }

    pub fn mappings(&self) -> &[PortMapping] {
        &self.mappings
    }

    pub fn old_ports(&self) -> &[PortKey] {
        &self.old_ports
    }

    pub fn port_state(&self) -> TriState {
        self.port_state
    }

    pub fn timer(&self) -> Option<UpnpTimer> {
        self.timer
    }

    pub fn next_renewal(&self) -> Option<Duration> {
        self.next_renewal
    }

    pub fn succeeded_once(&self) -> bool {
        self.succeeded_once
    }

    pub fn smart_id_state(&self) -> u8 {
        self.smart_id_state
    }

    pub fn connect_delayed(&self) -> bool {
        self.connect_delayed
    }

    pub fn async_find_aborted(&self) -> bool {
        self.async_find_aborted
    }

    /// Number of `StopAsyncFind()` calls made by timeout handling.
    pub fn async_find_stops(&self) -> u32 {
        self.async_find_stops
    }

    /// Last trait error caught by the C++-style try/catch around mapping calls.
    pub fn last_io_error(&self) -> Option<&str> {
        self.last_io_error.as_deref()
    }

    pub fn lan_ip(&self) -> &str {
        &self.lan_ip
    }

    pub fn last_attempt_at(&self) -> Option<Duration> {
        self.last_attempt_at
    }

    pub fn active_implementation(&self) -> Implementation {
        self.wrapper.active()
    }

    pub fn is_ready(&self) -> bool {
        self.io.is_ready(self.wrapper.active())
    }

    /// `CUPnPImplWrapper::Reset()` without starting discovery.
    pub fn reset(&mut self) -> Result<()> {
        if self.timer.is_some() {
            return Err(UpnpError::Busy);
        }
        self.wrapper.reset(self.config.last_working_impl);
        Ok(())
    }

    /// `CemuleDlg::StartUPnP(bReset, nForceTCPPort, nForceUDPPort)`.
    pub fn start(&mut self, reset: bool, forced_tcp: u16, forced_udp: u16, now: Duration) -> Result<StartPlan> {
        if self.timer.is_some() && reset {
            return Err(UpnpError::Busy);
        }

        // GetOldPorts() runs before StartDiscovery() replaces the port set.
        let old_ports = self.forwarded_keys();
        if reset {
            self.wrapper.reset(self.config.last_working_impl);
        }
        self.async_find_aborted = false;

        let tcp_port = if forced_tcp != 0 { forced_tcp } else { self.config.tcp_port };
        let udp_port = if forced_udp != 0 { forced_udp } else { self.config.udp_port };
        let implementation = self.wrapper.active();
        self.mappings = self
            .config
            .mapped_ports(implementation)
            .into_iter()
            .map(|mut mapping| {
                if mapping.key.protocol == Protocol::Tcp && !mapping.optional {
                    mapping.key.port = tcp_port;
                } else if mapping.key.protocol == Protocol::Udp {
                    mapping.key.port = udp_port;
                }
                mapping
            })
            .collect();
        self.old_ports = old_ports;
        self.port_state = TriState::Unknown;

        if reset {
            self.timer = Some(UpnpTimer::new(
                TimerKind::Discovery,
                now,
                self.config.discovery_timeout,
            ));
        }

        let (request, immediate) = if !self.io.is_ready(implementation) {
            (None, Some(UpnpResult::failed(false)))
        } else {
            match implementation {
                Implementation::MiniUpnp => (
                    Some(DiscoveryRequest::MiniUpnp {
                        bind_addr: self.config.bind_addr.clone(),
                        discover_ms: MINIUPNP_DISCOVERY_MS,
                    }),
                    None,
                ),
                Implementation::WinServ => (
                    Some(DiscoveryRequest::WinServ {
                        device_type: WinServDeviceType::WanConnection,
                        second_try: false,
                    }),
                    None,
                ),
                Implementation::None => (None, Some(UpnpResult::failed(false))),
            }
        };

        Ok(StartPlan {
            implementation,
            request,
            immediate,
            timer: self.timer,
        })
    }

    /// Execute one discovery request through [`UpnpIo`] and translate it into
    /// the result message the C++ thread would post.
    pub fn execute(&mut self, request: &DiscoveryRequest, now: Duration) -> Result<UpnpResult> {
        self.last_attempt_at = Some(now);
        let implementation = self.wrapper.active();
        match request {
            DiscoveryRequest::None => {
                self.port_state = TriState::False;
                Ok(UpnpResult::failed(false))
            }
            DiscoveryRequest::MiniUpnp { bind_addr, discover_ms } => {
                let lan_ip = match self.io.discover_miniupnp(bind_addr.as_deref(), *discover_ms)? {
                    Some(ip) => ip,
                    None => {
                        self.port_state = TriState::False;
                        return Ok(UpnpResult::failed(false));
                    }
                };
                self.lan_ip = lan_ip;
                // DeletePorts(true) in CStartDiscoveryThread::Run.
                self.delete_old_ports()?;
                let ok = self.open_all(implementation)?;
                self.finish_attempt(ok);
                Ok(UpnpResult::new(
                    if ok { UpnpOutcomeCode::Ok } else { UpnpOutcomeCode::Failed },
                    false,
                ))
            }
            DiscoveryRequest::WinServ { device_type, second_try } => {
                let mut lan_ip = self.io.discover_winserv(*device_type, *second_try)?;
                if lan_ip.is_none() && !*second_try {
                    // SearchComplete() retries once with InternetGatewayDevice.
                    lan_ip = self.io.discover_winserv(WinServDeviceType::InternetGateway, true)?;
                }
                let lan_ip = match lan_ip {
                    Some(ip) => ip,
                    None => {
                        self.port_state = TriState::False;
                        return Ok(UpnpResult::failed(false));
                    }
                };
                self.lan_ip = lan_ip;
                self.delete_old_ports()?;
                let ok = self.open_all(implementation)?;
                self.finish_attempt(ok);
                Ok(UpnpResult::new(
                    if ok { UpnpOutcomeCode::Ok } else { UpnpOutcomeCode::Failed },
                    false,
                ))
            }
        }
    }

    /// Drive `start` → `execute` → `on_result` until `Done`; mirrors the
    /// `UM_UPNP_RESULT` message loop including automatic implementation switches.
    pub fn drive(&mut self, plan: StartPlan, now: Duration) -> Result<UpnpReport> {
        let mut plan = plan;
        let mut attempts = Vec::new();
        loop {
            let result = match &plan.immediate {
                Some(result) => *result,
                None => match &plan.request {
                    Some(request) => self.execute(request, now)?,
                    None => UpnpResult::failed(false),
                },
            };
            match self.on_result(result, false, now)? {
                Outcome::Done(mut report) => {
                    attempts.append(&mut report.attempts);
                    report.attempts = attempts;
                    return Ok(report);
                }
                Outcome::Retry { attempt, plan: next, .. } => {
                    attempts.push(attempt);
                    plan = next;
                }
            }
        }
    }

    /// `CemuleDlg::OnUPnPResult(wParam, lParam)`.
    pub fn on_result(&mut self, result: UpnpResult, is_refresh: bool, now: Duration) -> Result<Outcome> {
        let implementation = self.wrapper.active();
        let attempt = Attempt { implementation, result };

        if !is_refresh && result.code != UpnpOutcomeCode::Ok {
            if result.code == UpnpOutcomeCode::Timeout {
                self.stop_async_find();
                self.delete_ports()?;
            }
            // NOTE: the retry happens before KillTimer in the C++ code, so the
            // original 40 s timer keeps covering the whole fallback chain.
            if self.wrapper.switch_implementation() {
                let plan = self.start(false, 0, 0, now)?;
                return Ok(Outcome::Retry {
                    failed: implementation,
                    attempt,
                    plan,
                });
            }
        }

        let timer_cleared = self.timer.take().is_some();
        let mut remembered = None;
        if !is_refresh && result.is_success() {
            self.config.last_working_impl = Some(implementation);
            remembered = Some(implementation);
        }
        let connect_released = if self.connect_delayed {
            self.connect_delayed = false;
            true
        } else {
            false
        };

        Ok(Outcome::Done(UpnpReport {
            result,
            implementation,
            attempts: vec![attempt],
            timer_cleared,
            connect_released,
            remembered,
        }))
    }

    /// `CemuleDlg::RefreshUPnP(bRequestAnswer)`.
    pub fn refresh(&mut self, request_answer: bool, now: Duration) -> Result<RefreshPlan> {
        if !self.config.enable_upnp {
            return Err(UpnpError::Disabled);
        }
        if self.timer.is_some() {
            return Err(UpnpError::Busy);
        }
        let implementation = self.wrapper.active();
        let reason = if !self.io.is_ready(implementation) {
            RefreshStartReason::NotReady
        } else if !implementation.supports_refresh() {
            RefreshStartReason::Unsupported
        } else if !self.succeeded_once
            || self.port_state != TriState::True
            || self.mappings.is_empty()
            || self.lan_ip.is_empty()
        {
            RefreshStartReason::NotForwarded
        } else {
            RefreshStartReason::Started
        };
        let started = reason == RefreshStartReason::Started;
        let timer = if started && request_answer {
            Some(UpnpTimer::new(TimerKind::Refresh, now, self.config.refresh_timeout))
        } else {
            None
        };
        if started {
            self.timer = timer;
        }
        Ok(RefreshPlan {
            implementation,
            started,
            reason,
            timer,
        })
    }

    /// The async refresh thread body: check every mapping with
    /// `UPNP_GetSpecificPortMappingEntry` and reopen the ones that are gone.
    pub fn execute_refresh_mappings(&mut self, now: Duration) -> Result<UpnpResult> {
        self.last_attempt_at = Some(now);
        if !self.succeeded_once || self.mappings.is_empty() {
            self.port_state = TriState::False;
            return Ok(UpnpResult::failed(true));
        }
        let order = self.mapping_indices(Implementation::MiniUpnp);
        let mut ok = true;
        for index in order {
            let mapping = self.mappings[index].clone();
            let present = self.io.mapping_exists(mapping.key.port, mapping.key.protocol)?;
            if !present {
                self.mappings[index].mark_missing()?;
                self.mappings[index].begin_add()?;
                let mapping = self.mappings[index].clone();
                if let Err(err) = self.io.add_mapping(&mapping, &self.lan_ip.clone()) {
                    self.last_io_error = Some(err.to_string());
                    self.mappings[index].state = MappingState::Failed;
                    if !mapping.optional {
                        ok = false;
                    }
                    continue;
                }
                self.mappings[index].mark_added()?;
                let verified = match self.io.mapping_exists(mapping.key.port, mapping.key.protocol) {
                    Ok(value) => value,
                    Err(err) => {
                        self.last_io_error = Some(err.to_string());
                        false
                    }
                };
                self.mappings[index].verify(verified)?;
                if !verified && !mapping.optional {
                    ok = false;
                }
            }
        }
        self.finish_attempt(ok);
        Ok(UpnpResult::new(
            if ok { UpnpOutcomeCode::Ok } else { UpnpOutcomeCode::Failed },
            true,
        ))
    }

    /// `UPnPTimeOutTimer` plus the Kademlia renewal timer.
    pub fn on_timer_tick(&mut self, now: Duration) -> Result<Vec<TimerEvent>> {
        let mut events = Vec::new();
        if let Some(timer) = self.timer {
            if timer.expired(now) {
                events.push(TimerEvent::Expired {
                    timer,
                    result: UpnpResult::timeout(timer.kind == TimerKind::Refresh),
                });
            }
        }
        if let Some(due) = self.next_renewal {
            if now >= due {
                // Kademlia sets m_tNextUPnPCheck = 0 after calling RefreshUPnP().
                self.next_renewal = None;
                events.push(TimerEvent::RenewalDue { due });
            }
        }
        Ok(events)
    }

    /// `CKademlia::RecheckFirewalled()` schedules the next UPnP refresh.
    pub fn on_firewall_check(&mut self, now: Duration) {
        self.next_renewal = Some(now + self.config.renewal_delay);
    }

    /// Smart-ID LowID rule from `ServerSocket.cpp:317-339`.
    /// Returns a refresh plan only on the first LowID of a 3-observation cycle.
    pub fn observe_client_id(&mut self, id: u32, now: Duration) -> Result<Option<RefreshPlan>> {
        if id >= LOW_ID_LIMIT {
            self.smart_id_state = 1;
            return Ok(None);
        }
        if self.smart_id_state == 0 {
            return Ok(None);
        }
        let previous = self.smart_id_state;
        let should_refresh = previous == 1;
        let incremented = previous + 1;
        self.smart_id_state = if incremented > 2 { 0 } else { incremented };
        if should_refresh {
            self.refresh(false, now).map(Some)
        } else {
            Ok(None)
        }
    }

    /// `CemuleDlg::StartConnection()` — avoid a LowID by waiting for UPnP.
    pub fn request_connection(&mut self) -> Result<ConnectionDecision> {
        if self.timer.is_some() && !self.connect_delayed {
            self.connect_delayed = true;
            return Ok(ConnectionDecision::Delayed);
        }
        if self.timer.is_some() {
            self.timer = None;
        }
        self.connect_delayed = false;
        Ok(ConnectionDecision::Connect)
    }

    /// `CUPnPImpl::LateEnableWebServerPort()` — late-bound web interface port.
    pub fn late_enable_web_port(&mut self, port: u16, now: Duration) -> Result<Option<RefreshPlan>> {
        if self.port_state != TriState::True || !self.io.is_ready(self.wrapper.active()) {
            return Ok(None);
        }
        self.old_web_port = if self.config.tcp_web_port == port {
            0
        } else {
            self.config.tcp_web_port
        };
        self.config.tcp_web_port = port;
        if let Some(mapping) = self
            .mappings
            .iter_mut()
            .find(|mapping| mapping.key.protocol == Protocol::Tcp && mapping.optional)
        {
            mapping.key.port = port;
        } else if port != 0 {
            let impl_kind = self.wrapper.active();
            let description = if impl_kind == Implementation::MiniUpnp {
                "eMule_TCP"
            } else {
                "eMule TCP"
            };
            self.mappings.push(PortMapping::new(port, Protocol::Tcp, description, true));
        }
        self.refresh(false, now).map(Some)
    }

    /// `CUPnPImplMiniLib::StopAsyncFind()` / `CUPnPImplWinServ::StopAsyncFind()`.
    pub fn stop_async_find(&mut self) {
        self.async_find_aborted = true;
        self.async_find_stops += 1;
    }

    /// `CUPnPImpl::DeletePorts()` — remove every mapping we added.
    pub fn delete_ports(&mut self) -> Result<()> {
        let keys: Vec<PortKey> = self
            .mappings
            .iter()
            .filter(|mapping| mapping.state != MappingState::Removed)
            .map(|mapping| mapping.key)
            .collect();
        for key in keys {
            self.io.delete_mapping(key.port, key.protocol)?;
        }
        let mut old = self.old_ports.clone();
        if self.old_web_port != 0 {
            old.push(PortKey::new(self.old_web_port, Protocol::Tcp));
        }
        for key in old {
            self.io.delete_mapping(key.port, key.protocol)?;
        }
        self.old_ports.clear();
        self.old_web_port = 0;
        for mapping in &mut self.mappings {
            mapping.remove()?;
        }
        self.port_state = TriState::False;
        Ok(())
    }

    /// `CFirewallOpener` startup path (`Emule.cpp:562-583`).
    pub fn open_startup_firewall_ports(&mut self) -> Result<()> {
        if !self.config.open_ports_on_startup || !self.io.firewall_connection_exists()? {
            return Ok(());
        }
        self.io.remove_firewall_rule(ICS_RULE_UDP)?;
        self.io.remove_firewall_rule(ICS_RULE_TCP)?;
        self.io.open_firewall_rule(self.config.tcp_port, Protocol::Tcp, ICS_RULE_TCP)?;
        if self.config.udp_port != 0 {
            self.io.open_firewall_rule(self.config.udp_port, Protocol::Udp, ICS_RULE_UDP)?;
        }
        Ok(())
    }

    fn finish_attempt(&mut self, ok: bool) {
        self.port_state = if ok { TriState::True } else { TriState::False };
        if ok {
            self.succeeded_once = true;
        }
    }

    fn delete_old_ports(&mut self) -> Result<()> {
        let old = self.old_ports.clone();
        for key in old {
            self.io.delete_mapping(key.port, key.protocol)?;
        }
        self.old_ports.clear();
        if self.old_web_port != 0 {
            self.io.delete_mapping(self.old_web_port, Protocol::Tcp)?;
            self.old_web_port = 0;
        }
        Ok(())
    }

    fn forwarded_keys(&self) -> Vec<PortKey> {
        let mut keys: Vec<PortKey> = self
            .mappings
            .iter()
            .filter(|mapping| mapping.state == MappingState::Verified)
            .map(|mapping| mapping.key)
            .collect();
        if self.old_web_port != 0 {
            keys.push(PortKey::new(self.old_web_port, Protocol::Tcp));
        }
        keys.sort();
        keys.dedup();
        keys
    }

    /// MiniLib opens TCP then UDP then web; WinServ opens UDP then TCP then web.
    fn mapping_indices(&self, implementation: Implementation) -> Vec<usize> {
        let mut indices: Vec<usize> = (0..self.mappings.len()).collect();
        indices.sort_by_key(|&index| {
            let mapping = &self.mappings[index];
            match (mapping.key.protocol, mapping.optional, implementation) {
                (Protocol::Udp, _, _) => 0,
                (Protocol::Tcp, false, _) => 1,
                (Protocol::Tcp, true, _) => 2,
            }
        });
        if implementation == Implementation::MiniUpnp {
            // Stable sort keeps UDP after TCP when both rank differently.
            indices.sort_by_key(|&index| {
                let mapping = &self.mappings[index];
                match (mapping.key.protocol, mapping.optional) {
                    (Protocol::Tcp, false) => 0,
                    (Protocol::Udp, _) => 1,
                    (Protocol::Tcp, true) => 2,
                }
            });
        }
        indices
    }

    /// Open mappings in source order. Required failures stop the sequence;
    /// the optional web port failure is only a warning.
    fn open_all(&mut self, implementation: Implementation) -> Result<bool> {
        let order = self.mapping_indices(implementation);
        let mut required_ok = true;
        for index in order {
            let optional = self.mappings[index].optional;
            if !required_ok && !optional {
                self.mappings[index].state = MappingState::Failed;
                continue;
            }
            if !self.open_one(index, implementation)? && !optional {
                required_ok = false;
            }
        }
        Ok(required_ok)
    }

    fn open_one(&mut self, index: usize, implementation: Implementation) -> Result<bool> {
        let mapping = self.mappings[index].clone();
        self.mappings[index].begin_add()?;
        // The C++ thread wraps AddPortMapping in try/catch: an exception is a
        // failed attempt, not a fatal process error. Keep it observable here.
        if let Err(err) = self.io.add_mapping(&mapping, &self.lan_ip.clone()) {
            self.last_io_error = Some(err.to_string());
            self.mappings[index].state = MappingState::Failed;
            return Ok(false);
        }
        self.mappings[index].mark_added()?;
        let present = if implementation == Implementation::MiniUpnp {
            match self.io.mapping_exists(mapping.key.port, mapping.key.protocol) {
                Ok(value) => value,
                Err(err) => {
                    self.last_io_error = Some(err.to_string());
                    self.mappings[index].state = MappingState::Failed;
                    return Ok(false);
                }
            }
        } else {
            // WinServ sets TRIS_TRUE without a verification action.
            true
        };
        self.mappings[index].verify(present)?;
        Ok(present)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn t(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[derive(Default)]
    struct MockIo {
        log: RefCell<Vec<String>>,
        existing: RefCell<Vec<PortKey>>,
        fail_add: Vec<PortKey>,
        mini_ok: bool,
        winserv_ok: bool,
        winserv_fail_first: bool,
        ready: bool,
    }

    impl MockIo {
        fn new(mini_ok: bool, winserv_ok: bool) -> Self {
            Self {
                mini_ok,
                winserv_ok,
                ready: true,
                ..Default::default()
            }
        }

        fn log(&self) -> Vec<String> {
            self.log.borrow().clone()
        }

        fn forget(&self, key: PortKey) {
            self.existing.borrow_mut().retain(|item| *item != key);
        }

        fn exists(&self, key: PortKey) -> bool {
            self.existing.borrow().contains(&key)
        }
    }

    impl UpnpIo for MockIo {
        fn is_ready(&self, _implementation: Implementation) -> bool {
            self.ready
        }

        fn discover_miniupnp(&mut self, _bind_addr: Option<&str>, discover_ms: u64) -> Result<Option<String>> {
            self.log.borrow_mut().push(format!("discover-mini:{discover_ms}"));
            if self.mini_ok {
                Ok(Some("192.168.1.100".to_owned()))
            } else {
                Ok(None)
            }
        }

        fn discover_winserv(&mut self, device_type: WinServDeviceType, second_try: bool) -> Result<Option<String>> {
            self.log.borrow_mut().push(format!(
                "discover-win:{}:{}",
                device_type.as_str(),
                second_try
            ));
            if self.winserv_ok && !(self.winserv_fail_first && device_type == WinServDeviceType::WanConnection && !second_try) {
                Ok(Some("192.168.1.101".to_owned()))
            } else {
                Ok(None)
            }
        }

        fn mapping_exists(&mut self, port: u16, protocol: Protocol) -> Result<bool> {
            self.log.borrow_mut().push(format!("exists:{}:{port}", protocol.as_str()));
            Ok(self.exists(PortKey::new(port, protocol)))
        }

        fn add_mapping(&mut self, mapping: &PortMapping, lan_ip: &str) -> Result<()> {
            self.log.borrow_mut().push(format!(
                "add:{}:{}:{}",
                mapping.key.protocol.as_str(),
                mapping.key.port,
                lan_ip
            ));
            if self.fail_add.contains(&mapping.key) {
                return Err(UpnpError::Io(format!("add failed for {}", mapping.key.port)));
            }
            self.existing.borrow_mut().push(mapping.key);
            Ok(())
        }

        fn delete_mapping(&mut self, port: u16, protocol: Protocol) -> Result<()> {
            self.log.borrow_mut().push(format!("del:{}:{port}", protocol.as_str()));
            self.forget(PortKey::new(port, protocol));
            Ok(())
        }

        fn open_firewall_rule(&mut self, port: u16, protocol: Protocol, rule_name: &str) -> Result<bool> {
            self.log.borrow_mut().push(format!("ics-add:{rule_name}:{}:{port}", protocol.as_str()));
            Ok(true)
        }

        fn firewall_connection_exists(&mut self) -> Result<bool> {
            Ok(true)
        }

        fn remove_firewall_rule(&mut self, rule_name: &str) -> Result<()> {
            self.log.borrow_mut().push(format!("ics-remove:{rule_name}"));
            Ok(())
        }
    }

    fn successful_manager() -> UpnpManager<MockIo> {
        let mut manager = UpnpManager::new(UpnpConfig::default(), MockIo::new(true, true)).unwrap();
        let plan = manager.start(true, 0, 0, t(0)).unwrap();
        let report = manager.drive(plan, t(0)).unwrap();
        assert_eq!(report.result.code, UpnpOutcomeCode::Ok);
        manager
    }

    #[test]
    fn miniupnp_success() {
        let mut manager = UpnpManager::new(UpnpConfig::default(), MockIo::new(true, true)).unwrap();
        assert_eq!(manager.active_implementation(), Implementation::MiniUpnp);

        let plan = manager.start(true, 0, 0, t(0)).unwrap();
        assert_eq!(plan.implementation, Implementation::MiniUpnp);
        let timer = plan.timer.unwrap();
        assert_eq!(timer.kind, TimerKind::Discovery);
        assert_eq!(timer.deadline, t(40_000));

        let report = manager.drive(plan, t(0)).unwrap();
        assert_eq!(report.result, UpnpResult::ok(false));
        assert_eq!(report.implementation, Implementation::MiniUpnp);
        assert_eq!(report.attempts.len(), 1);
        assert!(report.timer_cleared);
        assert_eq!(manager.config().last_working_impl, Some(Implementation::MiniUpnp));
        assert_eq!(manager.port_state(), TriState::True);
        assert!(manager.succeeded_once());
        assert!(manager.mappings().iter().all(PortMapping::is_active));
        assert_eq!(manager.lan_ip(), "192.168.1.100");

        let log = manager.io().log();
        let add_tcp = log.iter().position(|entry| entry == "add:TCP:4662:192.168.1.100").unwrap();
        let add_udp = log.iter().position(|entry| entry == "add:UDP:4672:192.168.1.100").unwrap();
        assert!(add_tcp < add_udp, "MiniLib opens TCP before UDP");
        assert!(log.contains(&format!("discover-mini:{MINIUPNP_DISCOVERY_MS}")));
    }

    #[test]
    fn winserv_com_fallback() {
        let mut config = UpnpConfig::default(); // last working = MiniUPnP
        config.tcp_web_port = 8080;
        let mut io = MockIo::new(false, true);
        io.winserv_fail_first = true; // only the InternetGatewayDevice retry finds a gateway
        let mut manager = UpnpManager::new(config, io).unwrap();

        let plan = manager.start(true, 0, 0, t(0)).unwrap();
        let report = manager.drive(plan, t(0)).unwrap();
        assert_eq!(report.result.code, UpnpOutcomeCode::Ok);
        assert_eq!(manager.active_implementation(), Implementation::WinServ);
        assert_eq!(
            report.attempts,
            vec![
                Attempt {
                    implementation: Implementation::MiniUpnp,
                    result: UpnpResult::failed(false),
                },
                Attempt {
                    implementation: Implementation::WinServ,
                    result: UpnpResult::ok(false),
                },
            ]
        );
        assert_eq!(manager.config().last_working_impl, Some(Implementation::WinServ));
        assert!(report.timer_cleared);

        let log = manager.io().log();
        assert!(log.contains(&format!("discover-win:{WANSERVICE_DEVICE}:false")));
        assert!(log.contains(&format!("discover-win:{INTERNET_GATEWAY_DEVICE}:true")));
        let udp = log.iter().position(|entry| entry == "add:UDP:4672:192.168.1.101").unwrap();
        let tcp = log.iter().position(|entry| entry == "add:TCP:4662:192.168.1.101").unwrap();
        let web = log.iter().position(|entry| entry == "add:TCP:8080:192.168.1.101").unwrap();
        assert!(udp < tcp && tcp < web, "WinServ maps UDP, TCP, then web");
        assert!(!log.iter().any(|entry| entry.starts_with("exists:")));
    }

    #[test]
    fn forty_second_timeout_keeps_timer_across_fallback() {
        let mut manager = UpnpManager::new(UpnpConfig::default(), MockIo::new(true, true)).unwrap();
        let plan = manager.start(true, 0, 0, t(0)).unwrap();
        assert_eq!(plan.timer.unwrap().deadline, t(40_000));

        assert!(manager.on_timer_tick(t(39_999)).unwrap().is_empty());
        let events = manager.on_timer_tick(t(40_000)).unwrap();
        assert_eq!(events.len(), 1);
        let result = match events[0] {
            TimerEvent::Expired { timer, result } => {
                assert_eq!(timer.kind, TimerKind::Discovery);
                assert_eq!(result, UpnpResult::timeout(false));
                result
            }
            other => panic!("unexpected event: {other:?}"),
        };

        let outcome = manager.on_result(result, false, t(40_000)).unwrap();
        match outcome {
            Outcome::Retry {
                failed,
                attempt,
                plan,
            } => {
                assert_eq!(failed, Implementation::MiniUpnp);
                assert_eq!(attempt.result, UpnpResult::timeout(false));
                assert_eq!(plan.implementation, Implementation::WinServ);
                // StartUPnP(false) does not re-arm, so the original deadline stays.
                assert_eq!(plan.timer.unwrap().deadline, t(40_000));
                assert_eq!(manager.timer().unwrap().deadline, t(40_000));
                assert_eq!(manager.async_find_stops(), 1);
                // StopAsyncFind clears the abort flag once its thread is gone.
                assert!(!manager.async_find_aborted());
                let report = manager.drive(plan, t(40_000)).unwrap();
                assert_eq!(report.result.code, UpnpOutcomeCode::Ok);
                assert_eq!(report.implementation, Implementation::WinServ);
                assert!(report.timer_cleared);
                assert!(!manager.async_find_aborted());
            }
            other => panic!("expected fallback retry, got {other:?}"),
        }
    }

    #[test]
    fn mapping_add_delete_and_optional_web_failure() {
        let mut mapping = PortMapping::new(4662, Protocol::Tcp, "eMule_TCP", false);
        assert_eq!(mapping.state, MappingState::Unknown);
        assert!(mapping.verify(true).is_err());
        mapping.begin_add().unwrap();
        mapping.mark_added().unwrap();
        mapping.verify(true).unwrap();
        assert!(mapping.is_active());
        mapping.mark_missing().unwrap();
        mapping.begin_add().unwrap();
        mapping.mark_added().unwrap();
        mapping.verify(false).unwrap();
        assert_eq!(mapping.state, MappingState::Failed);
        mapping.remove().unwrap();
        assert_eq!(mapping.state, MappingState::Removed);

        let mut config = UpnpConfig::default();
        config.tcp_web_port = 8080;
        config.open_ports_on_startup = true;
        let mut io = MockIo::new(true, true);
        io.fail_add = vec![PortKey::new(8080, Protocol::Tcp)];
        let mut manager = UpnpManager::new(config, io).unwrap();
        manager.open_startup_firewall_ports().unwrap();
        let plan = manager.start(true, 0, 0, t(0)).unwrap();
        let report = manager.drive(plan, t(0)).unwrap();
        assert_eq!(report.result.code, UpnpOutcomeCode::Ok, "web port failure is non-fatal");
        let web = manager
            .mappings()
            .iter()
            .find(|mapping| mapping.key.port == 8080)
            .unwrap();
        assert_eq!(web.state, MappingState::Failed);

        manager.delete_ports().unwrap();
        assert!(manager.mappings().iter().all(|mapping| mapping.state == MappingState::Removed));
        assert_eq!(manager.port_state(), TriState::False);
        let log = manager.io().log();
        assert!(log.contains(&"del:TCP:4662".to_owned()));
        assert!(log.contains(&"del:UDP:4672".to_owned()));
        assert!(log.contains(&"del:TCP:8080".to_owned()));
        assert!(log.contains(&format!("ics-remove:{ICS_RULE_TCP}")));
        assert!(log.contains(&format!("ics-add:{ICS_RULE_UDP}:UDP:4672")));

        let mut io = MockIo::new(true, false);
        io.fail_add = vec![PortKey::new(4672, Protocol::Udp)];
        let mut manager = UpnpManager::new(UpnpConfig::default(), io).unwrap();
        let plan = manager.start(true, 0, 0, t(0)).unwrap();
        let report = manager.drive(plan, t(0)).unwrap();
        assert_eq!(report.result.code, UpnpOutcomeCode::Failed, "UDP is mandatory");
        assert_eq!(manager.port_state(), TriState::False);
        assert!(manager.last_io_error().is_some());
    }

    #[test]
    fn lowid_refreshes_exactly_once() {
        let mut manager = successful_manager();
        let low_id = LOW_ID_LIMIT - 1;
        let high_id = LOW_ID_LIMIT;

        // A HighID observation arms SmartIdState=1; stock startup state is 0.
        manager.observe_client_id(high_id, t(0)).unwrap();
        let plan = manager.observe_client_id(low_id, t(100)).unwrap().unwrap();
        assert_eq!(plan.reason, RefreshStartReason::Started);
        assert_eq!(plan.timer, None, "SmartID calls RefreshUPnP(false)");
        assert_eq!(manager.smart_id_state(), 2);
        let result = manager.execute_refresh_mappings(t(100)).unwrap();
        assert_eq!(result, UpnpResult::ok(true));
        manager.on_result(result, true, t(100)).unwrap();

        assert!(manager.observe_client_id(low_id, t(101)).unwrap().is_none());
        assert_eq!(manager.smart_id_state(), 0);
        assert!(manager.observe_client_id(low_id, t(102)).unwrap().is_none());
        assert_eq!(manager.smart_id_state(), 0);

        manager.observe_client_id(high_id, t(103)).unwrap();
        assert_eq!(manager.smart_id_state(), 1);
        assert!(manager.observe_client_id(low_id, t(104)).unwrap().is_some());
    }

    #[test]
    fn renewal_cycle_and_refresh_timeout() {
        let mut manager = successful_manager();
        manager.on_firewall_check(t(0));
        assert_eq!(manager.next_renewal(), Some(t(59 * 60 * 1000)));
        assert!(manager.on_timer_tick(t(59 * 60 * 1000 - 1)).unwrap().is_empty());

        let events = manager.on_timer_tick(t(59 * 60 * 1000)).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0],
            TimerEvent::RenewalDue {
                due: t(59 * 60 * 1000),
            }
        );
        assert_eq!(manager.next_renewal(), None);

        let plan = manager.refresh(true, t(59 * 60 * 1000)).unwrap();
        assert!(plan.started);
        assert_eq!(plan.timer.unwrap().deadline, t(59 * 60 * 1000 + 10_000));

        // One mapping vanished; CheckAndRefresh must re-add it with verification.
        manager.io().forget(PortKey::new(4662, Protocol::Tcp));
        let result = manager.execute_refresh_mappings(t(59 * 60 * 1000)).unwrap();
        assert_eq!(result, UpnpResult::ok(true));
        assert!(manager.io().log().contains(&"add:TCP:4662:192.168.1.100".to_owned()));
        match manager.on_result(result, true, t(59 * 60 * 1000)).unwrap() {
            Outcome::Done(report) => {
                assert!(report.timer_cleared);
                assert_eq!(report.remembered, None);
                assert_eq!(report.attempts.len(), 1);
            }
            other => panic!("unexpected outcome: {other:?}"),
        }

        // A refresh result timeout is not a discovery timeout and never retries.
        let plan = manager.refresh(true, t(60 * 60 * 1000)).unwrap();
        assert!(plan.started);
        let events = manager.on_timer_tick(t(60 * 60 * 1000 + 10_000)).unwrap();
        assert_eq!(events.len(), 1);
        match events[0] {
            TimerEvent::Expired { result, .. } => assert_eq!(result, UpnpResult::timeout(true)),
            other => panic!("unexpected event: {other:?}"),
        }

        // WinServ has no CheckAndRefresh at all.
        let mut config = UpnpConfig::default();
        config.last_working_impl = Some(Implementation::WinServ);
        let mut manager = UpnpManager::new(config, MockIo::new(true, true)).unwrap();
        let plan = manager.start(true, 0, 0, t(0)).unwrap();
        manager.drive(plan, t(0)).unwrap();
        let plan = manager.refresh(true, t(1)).unwrap();
        assert!(!plan.started);
        assert_eq!(plan.reason, RefreshStartReason::Unsupported);
    }

    #[test]
    fn both_implementations_fail() {
        let mut manager = UpnpManager::new(UpnpConfig::default(), MockIo::new(false, false)).unwrap();
        let plan = manager.start(true, 0, 0, t(0)).unwrap();
        let report = manager.drive(plan, t(0)).unwrap();

        assert_eq!(report.result, UpnpResult::failed(false));
        assert_eq!(report.implementation, Implementation::WinServ);
        assert_eq!(
            report.attempts.iter().map(|attempt| attempt.implementation).collect::<Vec<_>>(),
            vec![Implementation::MiniUpnp, Implementation::WinServ]
        );
        assert!(report.timer_cleared);
        assert_eq!(report.remembered, None);
        assert_eq!(manager.port_state(), TriState::False);
        assert_eq!(manager.config().last_working_impl, Some(Implementation::MiniUpnp));
        assert!(manager.wrapper().available().is_empty());
        assert_eq!(manager.wrapper().used().len(), 2);
    }

    #[test]
    fn wrapper_init_reset_and_selection() {
        let config = UpnpConfig::default();
        let mut wrapper = ImplWrapper::new(&config);
        assert_eq!(wrapper.active(), Implementation::MiniUpnp);
        assert_eq!(wrapper.available(), &[Implementation::WinServ]);
        assert_eq!(wrapper.used(), &[Implementation::MiniUpnp]);

        assert!(wrapper.switch_implementation());
        assert_eq!(wrapper.active(), Implementation::WinServ);
        assert!(!wrapper.switch_implementation());

        wrapper.reset(config.last_working_impl);
        assert_eq!(wrapper.active(), Implementation::MiniUpnp);
        let winserv = Some(Implementation::WinServ);
        wrapper.reset(winserv);
        assert_eq!(wrapper.active(), Implementation::WinServ);

        let mut config = UpnpConfig::default();
        config.disable_winserv_impl = true;
        config.disable_miniupnp_impl = true;
        let wrapper = ImplWrapper::new(&config);
        assert_eq!(wrapper.active(), Implementation::None);
        assert!(wrapper.available().is_empty());

        assert_eq!(Implementation::from_id(2), Some(Implementation::None));
        assert_eq!(Implementation::from_id(9), None);
        assert_eq!(TriState::True.code(), 2);
        assert_eq!(UpnpOutcomeCode::Timeout.code(), 2);
    }
}
