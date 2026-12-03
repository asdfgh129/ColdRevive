//! P2-02 — eMule 0.60d kB/s bandwidth throttling, ported 1:1 from the stock
//! upload bandwidth throttler and the download-side receive limiter.
//!
//! ## Source basis (read-only baseline: `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! - `UploadBandwidthThrottler.cpp`
//!   - `AddToStandardList` (~137): de-duplicate, clamp insert index, ordered
//!     slot list where index 0 gets bandwidth first.
//!   - `QueueForSendingControlPacket` (~210): two temp queues selected by
//!     `hasSent`; priority ("First") and normal entries are staged separately.
//!   - `GetSlotLimit` (~312): slot count from the current upload rate and the
//!     per-client target rate (see formula below).
//!   - `RunInternal` (~364): the byte-credit loop, sleep decision, control
//!     packet drain, trickle pass, equal-bandwidth pass, leftover pass and the
//!     credit save/clamp at the end of the loop.
//! - `UploadBandwidthThrottler.h` (~39-64): the four control queues and the
//!   `m_StandardOrder_list` slot list.
//! - `ThrottledSocket.h` (~5-30): `SocketSentBytes` and the socket interface
//!   (`SendControlData`, `SendFileAndControlData`, `GetNeededBytes`,
//!   `HasQueues`, `IsBusyQuickCheck`, `IsBusyExtensiveCheck`,
//!   `GetLastCalledSend`, `IsEnoughFileDataQueued`).
//! - `DownloadQueue.cpp::Process` (~350-363): `downspeed` percent ratio from
//!   `GetMaxDownloadInBytesPerSec(true)` and the measured `datarate`, clamped
//!   to [50, 200]; zero when unlimited or `datarate <= 1500`.
//! - `PartFile.cpp::Process` (~2200-2248): the same ratio is applied to every
//!   downloading source (`limit = reducedownload * cur_datarate / 1000` plus
//!   floor rules) and installed with `CEMSocket::SetDownloadLimit`.
//! - `EMSocket.cpp::OnReceive/SetDownloadLimit` (~275-295, ~408-416): when the
//!   per-cycle byte budget reaches zero the socket is blocked (`pendingOnReceive`)
//!   until the next `Process` refills it.
//! - `Preferences.cpp::GetMaxDownload/GetMaxDownloadInBytesPerSec` (~706-733):
//!   KiB/s preference, dynamic upload coupling and the `coef` 3/4/5 rule.
//! - `Opcodes.h` (~109-111, ~147): `UPLOAD_CLIENT_MAXDATARATE`,
//!   `MIN_UP_CLIENTS_ALLOWED`, `UNLIMITED`.
//! - `UploadQueue.cpp` (~305, ~908-909): `Process()` runs about every 100 ms
//!   and invokes `DownloadQueue::Process()`, which sets the download cycle.
//!
//! ## Upload polling / sleep algorithm (RunInternal)
//!
//! `real_bytes_to_spend` is a signed credit in 1/1000 byte units. Each loop:
//!
//! 1. `timeSinceLastLoop = timeGetTime() - lastLoopTick` (DWORD wrap).
//! 2. `sleepTime = 1` when unlimited, when credit >= 1000 (at least one whole
//!    byte), or when `allowedDataRate == 0 && estimatedLimit == 0`; otherwise
//!    `ceil((1000 - credit) / allowedDataRate)`, or
//!    `ceil(doubleSendSize * 1000 / estimatedLimit)` when the rate is 0.
//!    The result is clamped to at least 1 ms.
//! 3. Actually sleep only `sleepTime - timeSinceLastLoop` ms when the latter is
//!    smaller (the caller injects the clock, so tests are deterministic).
//! 4. Re-read time, cap the delta at `sleepTime + 2000` ms and add
//!    `allowedDataRate * delta` to the credit; `bytesToSpend = credit / 1000`.
//! 5. Drain control packets, trickle starved slots, distribute equal bandwidth
//!    over at most `allowedDataRate / targetDataRate` slots, then spend any
//!    leftover first-to-last. Every sent byte subtracts `1000` from the credit.
//! 6. Clamp credit into `[-((slots+1) * minFragSize * 1000), 999]`, recording
//!    the highest fully activated slot for the upload queue's slot request.
//!
//! Fragment sizes: `minFragSize = 536`, `doubleSendSize = 536` below 6 KiB/s;
//! otherwise `1300` and `2600` (two packets sharing one ACK).
//!
//! ## Control packet priority
//!
//! `QueueForSendingControlPacket(socket, hasSent)` stages into the "First"
//! temp queue when `hasSent` is true, otherwise into the normal temp queue.
//! At the top of each loop both temp queues are moved to their permanent
//! counterparts; the send loop always removes from the "First" queue until it
//! is empty and only then from the normal queue, before any file socket is
//! touched. Duplicate enqueues are intentionally not filtered, matching the
//! stock comment: the second `Send()` is a cheap no-op.
//!
//! ## Download unified delay
//!
//! One global `downspeed` percentage (clamped 50..200) is computed for all
//! sources and converted into one byte budget per 100 ms `Process` cycle per
//! source. Reads consume that budget; once it is zero `OnReceive` is deferred
//! to the next cycle. This is a byte budget/delay, not a packet-per-second or
//! in-flight-window limiter.
//!
//! ## Slot limit formula (`GetSlotLimit`)
//!
//! ```text
//! upPerClient = targetClientDataRate
//! if currentUpSpeed > 49*1024:
//!     upPerClient = min(upPerClient + currentUpSpeed/43, 25*1024)
//! if currentUpSpeed > 25*1024: max(currentUpSpeed/upPerClient, 2+3)
//! elif currentUpSpeed > 16*1024: 2+2
//! elif currentUpSpeed >  9*1024: 2+1
//! else:                          2
//! ```
//!
//! ## Boundaries
//!
//! The host owns the sockets: `SocketSink` is the only I/O boundary. Clock and
//! sleep are injected through `TimeSource`. Nothing here opens sockets, spawns
//! threads or auto-estimates an upload rate — `estimated_limit` is settable so
//! the `allowedDataRate == 0` branch remains reproducible.

use std::collections::VecDeque;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// eMule `UNLIMITED` (`_UI32_MAX`).
pub const UNLIMITED: u32 = u32::MAX;
/// `MIN_UP_CLIENTS_ALLOWED` from `Opcodes.h`.
pub const MIN_UP_CLIENTS_ALLOWED: u32 = 2;
/// `UPLOAD_CLIENT_MAXDATARATE` from `Opcodes.h`.
pub const UPLOAD_CLIENT_MAXDATARATE: u32 = 25 * 1024;
/// `(u64)UNLIMITED * 1024`, the sentinel checked by `DownloadQueue::Process`.
pub const UNLIMITED_DOWNLOAD_BYTES: u64 = UNLIMITED as u64 * 1024;
/// Milliseconds per second (`SEC2MS(1)`).
pub const MS_PER_SEC: u64 = 1000;
/// `TIME_BETWEEN_UPLOAD_LOOPS`.
pub const TIME_BETWEEN_UPLOAD_LOOPS: u64 = 1;
/// `minFragSize` below / at or above 6 KiB/s.
pub const MIN_FRAG_LOW: u32 = 536;
pub const MIN_FRAG_HIGH: u32 = 1300;
/// `EMBLOCKSIZE`, used by the "needs more file data" check.
pub const EMBLOCKSIZE: u32 = 184_320;
/// `UploadQueue::Process` interval; `DownloadQueue::Process` runs inside it.
pub const DOWNLOAD_PROCESS_INTERVAL_MS: u64 = 100;
const LOW_RATE_THRESHOLD: u32 = 6 * 1024;
const CONTROL_BUDGET_WHEN_RATE_ZERO: u64 = 500;

/// Errors surfaced by the throttler's public API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThrottleError {
    /// The throttler was ended; sending or adding sockets is no longer allowed.
    Stopped,
    /// Prefix rate conversion does not fit in bytes/s.
    RateOverflow,
    /// `GetSlotLimit` divisor is zero.
    ZeroTargetClientRate,
    /// The sink does not know this socket handle.
    UnknownSocket(u64),
}

impl fmt::Display for ThrottleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ThrottleError::Stopped => write!(f, "throttler has been stopped"),
            ThrottleError::RateOverflow => write!(f, "rate does not fit in bytes per second"),
            ThrottleError::ZeroTargetClientRate => write!(f, "target client data rate is zero"),
            ThrottleError::UnknownSocket(handle) => write!(f, "unknown socket handle {handle}"),
        }
    }
}

impl std::error::Error for ThrottleError {}

pub type Result<T> = std::result::Result<T, ThrottleError>;

/// Mirror of eMule `SocketSentBytes` (`ThrottledSocket.h`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SocketSentBytes {
    pub sent_bytes_standard_packets: u32,
    pub sent_bytes_control_packets: u32,
    pub success: bool,
}

impl SocketSentBytes {
    /// Both byte counts are charged against the upload credit; control packet
    /// bytes are additionally counted as overhead.
    pub fn total(&self) -> u32 {
        self.sent_bytes_standard_packets
            .saturating_add(self.sent_bytes_control_packets)
    }
}

/// Injected clock. `sleep_ms` is allowed to advance virtual time in tests.
pub trait TimeSource {
    fn now_ms(&self) -> u64;
    fn sleep_ms(&mut self, ms: u64);
}

/// Wall-clock implementation of `TimeSource`.
pub struct SystemClock;

impl TimeSource for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn sleep_ms(&mut self, ms: u64) {
        if ms > 0 {
            std::thread::sleep(Duration::from_millis(ms));
        }
    }
}

/// Host-side I/O boundary, mirroring `ThrottledControlSocket` /
/// `ThrottledFileSocket` but addressed by an opaque handle.
pub trait SocketSink {
    fn has_queues(&self, handle: u64, only_standard_packets: bool) -> bool;
    fn is_busy_extensive_check(&self, handle: u64) -> bool;
    fn is_busy_quick_check(&self, handle: u64) -> bool;
    fn get_needed_bytes(&self, handle: u64) -> u32;
    fn last_called_send(&self, handle: u64) -> u64;
    fn is_enough_file_data_queued(&self, handle: u64, min_payload: u32) -> bool;

    fn send_control_data(
        &mut self,
        handle: u64,
        max_bytes: u32,
        min_frag_size: u32,
    ) -> Result<SocketSentBytes>;

    fn send_file_and_control_data(
        &mut self,
        handle: u64,
        max_bytes: u32,
        min_frag_size: u32,
    ) -> Result<SocketSentBytes>;
}

/// Preference-derived configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThrottleConfig {
    /// `CPreferences::GetMaxUpload() * 1024`, or `UNLIMITED`.
    pub max_upload_bytes_per_sec: u32,
    /// `GetMaxDownloadInBytesPerSec(true)`; `None` means the unlimited sentinel.
    pub max_download_bytes_per_sec: Option<u64>,
    /// `UploadQueue::GetTargetClientDataRate(true)`.
    pub target_client_data_rate: u32,
}

impl ThrottleConfig {
    /// Convert eMule's KiB/s preferences using `GetMaxUpload/GetMaxDownload`.
    pub fn new(
        max_upload_kib: u32,
        max_download_kib: u32,
        target_client_data_rate: u32,
    ) -> Result<Self> {
        if target_client_data_rate == 0 {
            return Err(ThrottleError::ZeroTargetClientRate);
        }
        let max_upload_bytes_per_sec = if max_upload_kib == UNLIMITED {
            UNLIMITED
        } else {
            max_upload_kib
                .checked_mul(1024)
                .ok_or(ThrottleError::RateOverflow)?
        };
        let max_download_bytes_per_sec = if max_download_kib == UNLIMITED {
            None
        } else {
            Some(max_download_kib as u64 * 1024)
        };
        Ok(Self {
            max_upload_bytes_per_sec,
            max_download_bytes_per_sec,
            target_client_data_rate,
        })
    }

    /// `CPreferences::GetMaxDownloadInBytesPerSec(bool dynamic)`.
    ///
    /// `dynamic_upload_rate` stands in for a live `UploadQueue::GetDatarate()`
    /// while dynamic upload is active.
    pub fn effective_download_limit(
        &self,
        dynamic_upload_rate: Option<u32>,
    ) -> Option<u64> {
        let max_down = self.max_download_bytes_per_sec?;
        let max_up = match dynamic_upload_rate {
            Some(rate) if rate > 0 => rate as u64,
            _ => self.max_upload_bytes_per_sec as u64 * 1024,
        };
        if max_up >= 20 * 1024 {
            return Some(max_down);
        }
        let coef: u64 = if max_up < 4 * 1024 {
            3
        } else if max_up < 10 * 1024 {
            4
        } else {
            5
        };
        Some(coef.saturating_mul(max_up).min(max_down))
    }
}

/// `timeGetTime()` is a DWORD; reproduce its wrap so a backward jump becomes
/// a large forward delta, which the credit path then caps.
pub fn dword_delta(now_ms: u64, last_ms: u64) -> u64 {
    (now_ms as u32).wrapping_sub(last_ms as u32) as u64
}

fn ceil_div_i128(a: i128, b: i128) -> i128 {
    debug_assert!(b > 0);
    (a + b - 1) / b
}

/// `minFragSize` / `doubleSendSize` selected from `allowedDataRate`.
pub fn fragment_sizes(allowed_data_rate: u32) -> (u32, u32) {
    if allowed_data_rate < LOW_RATE_THRESHOLD {
        (MIN_FRAG_LOW, MIN_FRAG_LOW)
    } else {
        (MIN_FRAG_HIGH, MIN_FRAG_HIGH * 2)
    }
}

/// Result of the stock sleep decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SleepDecision {
    /// The `sleepTime` computed by `RunInternal`.
    pub sleep_time_ms: u64,
    /// What the host actually needs to sleep: `sleepTime - timeSinceLastLoop`.
    pub sleep_for_ms: u64,
}

/// Reproduce the `sleepTime` branch of `RunInternal` and subtract elapsed time.
pub fn decide_sleep(
    allowed_data_rate: u32,
    estimated_limit: u32,
    real_bytes_to_spend: i64,
    time_since_last_loop_ms: u64,
) -> SleepDecision {
    let sleep_time_ms = if allowed_data_rate == UNLIMITED
        || real_bytes_to_spend >= MS_PER_SEC as i64
        || (allowed_data_rate == 0 && estimated_limit == 0)
    {
        TIME_BETWEEN_UPLOAD_LOOPS
    } else {
        let raw = if allowed_data_rate == 0 {
            let (_, double_send) = fragment_sizes(allowed_data_rate);
            ceil_div_i128(double_send as i128 * MS_PER_SEC as i128, estimated_limit as i128)
        } else {
            ceil_div_i128(
                MS_PER_SEC as i128 - real_bytes_to_spend as i128,
                allowed_data_rate as i128,
            )
        };
        (raw.max(0) as u64).max(TIME_BETWEEN_UPLOAD_LOOPS)
    };
    SleepDecision {
        sleep_time_ms,
        sleep_for_ms: sleep_time_ms.saturating_sub(time_since_last_loop_ms),
    }
}

/// `UploadBandwidthThrottler::GetSlotLimit`.
pub fn slot_limit(current_up_speed: u32, target_client_data_rate: u32) -> Result<u32> {
    let mut up_per_client = target_client_data_rate;
    if current_up_speed > 49 * 1024 {
        up_per_client = up_per_client
            .checked_add(current_up_speed / 43)
            .ok_or(ThrottleError::RateOverflow)?
            .min(UPLOAD_CLIENT_MAXDATARATE);
    }
    if up_per_client == 0 {
        return Err(ThrottleError::ZeroTargetClientRate);
    }
    if current_up_speed > 25 * 1024 {
        Ok((current_up_speed / up_per_client).max(MIN_UP_CLIENTS_ALLOWED + 3))
    } else if current_up_speed > 16 * 1024 {
        Ok(MIN_UP_CLIENTS_ALLOWED + 2)
    } else if current_up_speed > 9 * 1024 {
        Ok(MIN_UP_CLIENTS_ALLOWED + 1)
    } else {
        Ok(MIN_UP_CLIENTS_ALLOWED)
    }
}

/// Credit update for one upload loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreditUpdate {
    /// `bytesToSpend` (sint64 in stock code).
    pub bytes_to_spend: i64,
    /// `timeSinceLastLoop` after the stock `sleepTime + 2000` cap.
    pub effective_delta_ms: u64,
}

/// Accumulate `allowedDataRate * timeSinceLastLoop` into the milli-byte credit.
pub fn accumulate_credit(
    allowed_data_rate: u32,
    real_bytes_to_spend: &mut i64,
    time_since_last_loop_ms: u64,
    sleep_time_ms: u64,
) -> CreditUpdate {
    if allowed_data_rate == UNLIMITED {
        *real_bytes_to_spend = 0;
        return CreditUpdate {
            bytes_to_spend: i32::MAX as i64,
            effective_delta_ms: time_since_last_loop_ms,
        };
    }
    if time_since_last_loop_ms == 0 {
        return CreditUpdate {
            bytes_to_spend: *real_bytes_to_spend / MS_PER_SEC as i64,
            effective_delta_ms: 0,
        };
    }
    let dt = time_since_last_loop_ms as i128;
    let rate = allowed_data_rate as i128;
    let current = *real_bytes_to_spend as i128;
    if i64::MAX as i128 / dt <= rate || i64::MAX as i128 - rate * dt <= current {
        *real_bytes_to_spend = i64::MAX;
        return CreditUpdate {
            bytes_to_spend: i32::MAX as i64,
            effective_delta_ms: time_since_last_loop_ms,
        };
    }
    let delta = time_since_last_loop_ms.min(sleep_time_ms.saturating_add(2 * MS_PER_SEC));
    *real_bytes_to_spend += rate as i64 * delta as i64;
    CreditUpdate {
        bytes_to_spend: *real_bytes_to_spend / MS_PER_SEC as i64,
        effective_delta_ms: delta,
    }
}

/// `downspeed` from `DownloadQueue::Process`, in the 50..=200 percent scale
/// actually used by `PartFile::Process` (percent times 100).
pub fn download_speed_percent(max_download_bytes_per_sec: Option<u64>, datarate: u32) -> u32 {
    let Some(max_download) = max_download_bytes_per_sec else {
        return 0;
    };
    if max_download >= UNLIMITED_DOWNLOAD_BYTES || datarate <= 1500 {
        return 0;
    }
    let percent = max_download.saturating_mul(100) / (datarate as u64 + 1);
    if percent < 50 {
        50
    } else if percent > 200 {
        200
    } else {
        percent as u32
    }
}

/// `PartFile.cpp` per-source `limit` with its floor rules.
pub fn per_source_download_limit(downspeed_percent: u32, current_datarate: u32) -> u32 {
    if downspeed_percent == 0 {
        return u32::MAX;
    }
    let mut limit = downspeed_percent as u64 * current_datarate as u64 / 1000;
    if limit < 1000 && downspeed_percent == 200 {
        limit += 1000;
    } else if limit < 200 && current_datarate == 0 && downspeed_percent >= 100 {
        limit = 200;
    } else if limit < 60 && current_datarate < 600 && downspeed_percent >= 97 {
        limit = 60;
    } else if limit < 20 && current_datarate < 200 && downspeed_percent >= 93 {
        limit = 20;
    } else if limit < 1 {
        limit = 1;
    }
    limit.min(u32::MAX as u64) as u32
}

/// Decision returned by the download receive limiter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiveDecision {
    /// Bytes the socket may read in this call.
    pub allowed_bytes: u32,
    /// True when `OnReceive` must be deferred (eMule `pendingOnReceive`).
    pub delay_receive: bool,
    /// Milliseconds until the next 100 ms `Process` cycle refills the budget.
    pub delay_ms: u64,
}

/// State of one `DownloadQueue::Process` download-rate cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadDecision {
    pub downspeed_percent: u32,
    pub per_source_limit: u32,
    pub budget_remaining: u32,
    pub cycle_start_ms: u64,
}

/// Unified per-source download delay/budget.
#[derive(Clone, Debug)]
pub struct DownloadLimiter {
    max_download_bytes_per_sec: Option<u64>,
    cycle_start_ms: u64,
    cycle_initialized: bool,
    downspeed_percent: u32,
    per_source_limit: u32,
    budget_remaining: u32,
}

impl DownloadLimiter {
    pub fn new(max_download_bytes_per_sec: Option<u64>, now_ms: u64) -> Self {
        Self {
            max_download_bytes_per_sec,
            cycle_start_ms: now_ms,
            cycle_initialized: false,
            downspeed_percent: 0,
            per_source_limit: u32::MAX,
            budget_remaining: u32::MAX,
        }
    }

    /// Call once per `DownloadQueue::Process` tick; a new budget is installed
    /// every 100 ms, otherwise the previous decision is kept.
    pub fn begin_cycle(&mut self, now_ms: u64, current_datarate: u32) -> DownloadDecision {
        if !self.cycle_initialized
            || dword_delta(now_ms, self.cycle_start_ms) >= DOWNLOAD_PROCESS_INTERVAL_MS
        {
            self.cycle_initialized = true;
            self.cycle_start_ms = now_ms;
            self.downspeed_percent =
                download_speed_percent(self.max_download_bytes_per_sec, current_datarate);
            self.per_source_limit =
                per_source_download_limit(self.downspeed_percent, current_datarate);
            self.budget_remaining = self.per_source_limit;
        }
        self.decision()
    }

    pub fn decision(&self) -> DownloadDecision {
        DownloadDecision {
            downspeed_percent: self.downspeed_percent,
            per_source_limit: self.per_source_limit,
            budget_remaining: self.budget_remaining,
            cycle_start_ms: self.cycle_start_ms,
        }
    }

    /// Charge a read against the per-cycle budget, mirroring
    /// `CEMSocket::OnReceive` (`readMax` clamp and `downloadLimit -= received`).
    pub fn on_receive(&mut self, now_ms: u64, requested: u32) -> ReceiveDecision {
        if self.max_download_bytes_per_sec.is_none() {
            return ReceiveDecision {
                allowed_bytes: requested,
                delay_receive: false,
                delay_ms: 0,
            };
        }
        let allowed = requested.min(self.budget_remaining);
        self.budget_remaining -= allowed;
        ReceiveDecision {
            allowed_bytes: allowed,
            delay_receive: self.budget_remaining == 0,
            delay_ms: DOWNLOAD_PROCESS_INTERVAL_MS
                .saturating_sub(dword_delta(now_ms, self.cycle_start_ms)),
        }
    }
}

/// Per-loop input; `upload_queue_datarate` feeds `GetSlotLimit` and
/// `download_datarate` feeds `DownloadQueue::Process`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickInput {
    /// `allowedDataRate` from `LastCommonRouteFinder::GetUpload()`.
    pub allowed_upload_rate: u32,
    /// `UploadQueue::GetDatarate()`.
    pub upload_queue_datarate: u32,
    /// Measured aggregate download rate in bytes/s.
    pub download_datarate: u32,
}

impl Default for TickInput {
    fn default() -> Self {
        Self {
            allowed_upload_rate: UNLIMITED,
            upload_queue_datarate: 0,
            download_datarate: 0,
        }
    }
}

/// Observable result of one upload loop plus the download decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickOutcome {
    pub sleep_time_ms: u64,
    pub slept_ms: u64,
    pub time_since_last_loop_ms: u64,
    pub bytes_to_spend: i64,
    pub spent_bytes: u64,
    pub spent_overhead_bytes: u64,
    pub priority_control_packets_sent: usize,
    pub control_packets_sent: usize,
    pub file_sends: usize,
    pub trickled_sends: usize,
    /// Slots with queued data found by the start-of-loop busy scan.
    pub slots_can_send: usize,
    /// Subset of `slots_can_send` reporting `WSAEWOULDBLOCK`.
    pub slots_busy: usize,
    /// Stock `bNeedMoreData`: host should signal its upload disk I/O thread.
    pub needs_more_file_data: bool,
    pub download: DownloadDecision,
}

/// eMule 0.60d upload bandwidth throttler with a unified download delay.
pub struct BandwidthThrottler {
    config: ThrottleConfig,
    running: bool,
    estimated_limit: u32,
    real_bytes_to_spend: i64,
    last_loop_tick: u64,
    last_tick_reached_bandwidth: u64,
    highest_fully_activated_slots: usize,
    remembered_slot_counter: usize,
    sent_bytes_since_last_call: u64,
    sent_overhead_since_last_call: u64,
    priority_control_queue: VecDeque<u64>,
    control_queue: VecDeque<u64>,
    temp_priority_control_queue: VecDeque<u64>,
    temp_control_queue: VecDeque<u64>,
    standard_order: Vec<u64>,
    download: DownloadLimiter,
}

impl BandwidthThrottler {
    pub fn new(config: ThrottleConfig, now_ms: u64) -> Result<Self> {
        if config.target_client_data_rate == 0 {
            return Err(ThrottleError::ZeroTargetClientRate);
        }
        Ok(Self {
            config,
            running: true,
            estimated_limit: 0,
            real_bytes_to_spend: 0,
            last_loop_tick: now_ms,
            last_tick_reached_bandwidth: now_ms,
            highest_fully_activated_slots: 0,
            remembered_slot_counter: 0,
            sent_bytes_since_last_call: 0,
            sent_overhead_since_last_call: 0,
            priority_control_queue: VecDeque::new(),
            control_queue: VecDeque::new(),
            temp_priority_control_queue: VecDeque::new(),
            temp_control_queue: VecDeque::new(),
            standard_order: Vec::new(),
            download: DownloadLimiter::new(config.max_download_bytes_per_sec, now_ms),
        })
    }

    /// Stand-in for the auto-estimated limit used when `maxUpload == UNLIMITED`.
    pub fn set_estimated_limit(&mut self, limit: u32) {
        self.estimated_limit = limit;
    }

    /// `AddToStandardList`: remove all existing entries, clamp, then insert.
    pub fn add_to_standard_list(&mut self, index: usize, handle: u64) -> Result<()> {
        if !self.running {
            return Err(ThrottleError::Stopped);
        }
        self.remove_from_standard_list(handle);
        let at = index.min(self.standard_order.len());
        self.standard_order.insert(at, handle);
        Ok(())
    }

    pub fn remove_from_standard_list(&mut self, handle: u64) -> bool {
        let mut removed = false;
        let mut index = 0;
        while index < self.standard_order.len() {
            if self.standard_order[index] == handle {
                self.standard_order.remove(index);
                removed = true;
                self.highest_fully_activated_slots =
                    self.highest_fully_activated_slots.min(self.standard_order.len());
            } else {
                index += 1;
            }
        }
        removed
    }

    /// `QueueForSendingControlPacket`: stage by `hasSent`, no de-duplication.
    pub fn queue_for_sending_control_packet(&mut self, handle: u64, has_sent: bool) -> Result<()> {
        if self.running {
            if has_sent {
                self.temp_priority_control_queue.push_back(handle);
            } else {
                self.temp_control_queue.push_back(handle);
            }
        }
        Ok(())
    }

    pub fn remove_from_all_queues(&mut self, handle: u64) -> bool {
        let mut removed = self.remove_from_standard_list(handle);
        for queue in [
            &mut self.priority_control_queue,
            &mut self.control_queue,
            &mut self.temp_priority_control_queue,
            &mut self.temp_control_queue,
        ] {
            let before = queue.len();
            queue.retain(|h| *h != handle);
            removed |= queue.len() != before;
        }
        removed
    }

    /// `EndThread`: stop and clear all lists; mirrors the stock cleanup.
    pub fn end_thread(&mut self) {
        self.running = false;
        self.priority_control_queue.clear();
        self.control_queue.clear();
        self.temp_priority_control_queue.clear();
        self.temp_control_queue.clear();
        self.standard_order.clear();
    }

    pub fn standard_list_size(&self) -> usize {
        self.standard_order.len()
    }

    pub fn priority_control_queue_len(&self) -> usize {
        self.priority_control_queue.len() + self.temp_priority_control_queue.len()
    }

    pub fn control_queue_len(&self) -> usize {
        self.control_queue.len() + self.temp_control_queue.len()
    }

    pub fn real_bytes_to_spend(&self) -> i64 {
        self.real_bytes_to_spend
    }

    pub fn highest_fully_activated_slots(&self) -> usize {
        self.highest_fully_activated_slots
    }

    /// `GetNumberOfSentBytesSinceLastCallAndReset`.
    pub fn take_sent_bytes(&mut self) -> u64 {
        std::mem::take(&mut self.sent_bytes_since_last_call)
    }

    /// `GetNumberOfSentBytesOverheadSinceLastCallAndReset`.
    pub fn take_sent_overhead(&mut self) -> u64 {
        std::mem::take(&mut self.sent_overhead_since_last_call)
    }

    pub fn on_download_receive(&mut self, now_ms: u64, requested: u32) -> ReceiveDecision {
        self.download.on_receive(now_ms, requested)
    }

    /// Returns `(handle, is_priority)`; the "First" queue is always drained first.
    fn pop_control(&mut self) -> Option<(u64, bool)> {
        self.priority_control_queue
            .pop_front()
            .map(|handle| (handle, true))
            .or_else(|| self.control_queue.pop_front().map(|handle| (handle, false)))
    }

    /// One iteration of `RunInternal`, with all time and I/O injected.
    pub fn tick<C: TimeSource, S: SocketSink>(
        &mut self,
        clock: &mut C,
        input: TickInput,
        sink: &mut S,
    ) -> Result<TickOutcome> {
        if !self.running {
            return Err(ThrottleError::Stopped);
        }

        let allowed = input.allowed_upload_rate;
        let (min_frag, double_send) = fragment_sizes(allowed);
        let mut time_since = dword_delta(clock.now_ms(), self.last_loop_tick);

        let slots = self.standard_order.len();
        let scan_limit = slot_limit(input.upload_queue_datarate, self.config.target_client_data_rate)?
            .max(3) as usize;
        let mut can_send = 0usize;
        let mut busy = 0usize;
        for handle in self.standard_order.iter().copied().take(scan_limit.min(slots)) {
            if sink.has_queues(handle, false) {
                can_send += 1;
                if sink.is_busy_extensive_check(handle) {
                    busy += 1;
                }
            }
        }

        let decision = decide_sleep(allowed, self.estimated_limit, self.real_bytes_to_spend, time_since);
        let slept_ms = if decision.sleep_for_ms == 0 {
            0
        } else {
            clock.sleep_ms(decision.sleep_for_ms);
            decision.sleep_for_ms
        };
        let this_tick = clock.now_ms();
        time_since = dword_delta(this_tick, self.last_loop_tick);
        let credit = accumulate_credit(
            allowed,
            &mut self.real_bytes_to_spend,
            time_since,
            decision.sleep_time_ms,
        );
        self.last_loop_tick = this_tick;

        let mut spent = 0u64;
        let mut spent_overhead = 0u64;
        let mut priority_sent = 0usize;
        let mut control_sent = 0usize;
        let mut file_sends = 0usize;
        let mut trickled = 0usize;
        let mut need_more_data = false;

        if credit.bytes_to_spend > 0 || allowed == 0 {
            while !self.temp_priority_control_queue.is_empty() {
                let handle = self.temp_priority_control_queue.pop_front().unwrap_or(0);
                self.priority_control_queue.push_back(handle);
            }
            while !self.temp_control_queue.is_empty() {
                let handle = self.temp_control_queue.pop_front().unwrap_or(0);
                self.control_queue.push_back(handle);
            }

            // Control packets always go first; "First" entries preempt normal ones.
            while (credit.bytes_to_spend > 0
                && spent < credit.bytes_to_spend as u64
                || allowed == 0 && spent < CONTROL_BUDGET_WHEN_RATE_ZERO)
                && (!self.priority_control_queue.is_empty() || !self.control_queue.is_empty())
            {
                let Some((handle, is_priority)) = self.pop_control() else { break };
                let max_bytes = if allowed > 0 {
                    (credit.bytes_to_spend - spent as i64)
                        .clamp(0, u32::MAX as i64) as u32
                } else {
                    1
                };
                let sent = sink.send_control_data(handle, max_bytes, min_frag)?;
                spent += sent.total() as u64;
                spent_overhead += sent.sent_bytes_control_packets as u64;
                if is_priority {
                    priority_sent += 1;
                } else {
                    control_sent += 1;
                }
            }

            // Trickle any slot that has not been called for a second.
            for index in 0..slots {
                let handle = self.standard_order[index];
                if !sink.is_busy_quick_check(handle)
                    && this_tick >= sink.last_called_send(handle).wrapping_add(MS_PER_SEC)
                {
                    let needed = sink.get_needed_bytes(handle);
                    if needed > 0 {
                        let sent = sink.send_file_and_control_data(handle, needed, min_frag)?;
                        let total = sent.total();
                        spent += total as u64;
                        spent_overhead += sent.sent_bytes_control_packets as u64;
                        trickled += 1;
                        file_sends += 1;
                        if sent.sent_bytes_standard_packets > 0
                            && !sink.is_enough_file_data_queued(handle, EMBLOCKSIZE)
                        {
                            need_more_data = true;
                        }
                        if total > 0 && index < self.highest_fully_activated_slots {
                            self.highest_fully_activated_slots = index;
                        }
                    }
                }
            }

            // Equal bandwidth for all slots, limited by targetDataRate.
            let mut max_slot = slots as u64;
            let target = self.config.target_client_data_rate as u64;
            let target_slots = allowed as u64 / target;
            if target_slots < max_slot {
                max_slot = target_slots;
            }
            if max_slot > self.highest_fully_activated_slots as u64 {
                self.highest_fully_activated_slots = max_slot as usize;
            }
            let equal_count = max_slot.min(slots as u64) as usize;
            for _ in 0..equal_count {
                if credit.bytes_to_spend <= 0 || spent >= credit.bytes_to_spend as u64 {
                    break;
                }
                if self.remembered_slot_counter >= slots
                    || self.remembered_slot_counter >= max_slot as usize
                {
                    self.remembered_slot_counter = 0;
                }
                let handle = self.standard_order[self.remembered_slot_counter];
                if !sink.is_busy_quick_check(handle) {
                    let per_slot = (credit.bytes_to_spend as u64 / max_slot.max(1)) as u32;
                    let remaining = (credit.bytes_to_spend - spent as i64)
                        .clamp(0, u32::MAX as i64) as u32;
                    let want = per_slot.max(double_send).min(remaining);
                    let sent = sink.send_file_and_control_data(handle, want, double_send)?;
                    let total = sent.total();
                    spent += total as u64;
                    spent_overhead += sent.sent_bytes_control_packets as u64;
                    file_sends += 1;
                    if sent.sent_bytes_standard_packets > 0
                        && !sink.is_enough_file_data_queued(handle, EMBLOCKSIZE)
                    {
                        need_more_data = true;
                    }
                }
                self.remembered_slot_counter += 1;
            }

            // Any leftover bandwidth is used first to last.
            for index in 0..slots {
                if credit.bytes_to_spend <= 0 || spent >= credit.bytes_to_spend as u64 {
                    break;
                }
                let handle = self.standard_order[index];
                if !sink.is_busy_quick_check(handle) {
                    let remaining = (credit.bytes_to_spend - spent as i64)
                        .clamp(0, u32::MAX as i64) as u32;
                    let want = remaining.max(double_send);
                    let sent = sink.send_file_and_control_data(handle, want, double_send)?;
                    let total = sent.total();
                    spent += total as u64;
                    spent_overhead += sent.sent_bytes_control_packets as u64;
                    file_sends += 1;
                    if sent.sent_bytes_standard_packets > 0
                        && !sink.is_enough_file_data_queued(handle, EMBLOCKSIZE)
                    {
                        need_more_data = true;
                    }
                    if index + 1 > self.highest_fully_activated_slots
                        && (total < remaining || total >= double_send)
                    {
                        self.highest_fully_activated_slots = index + 1;
                    }
                }
            }

            self.real_bytes_to_spend -= (spent as i64).saturating_mul(MS_PER_SEC as i64);
            let floor = -((slots as i64 + 1) * min_frag as i64 * MS_PER_SEC as i64);
            if self.real_bytes_to_spend < floor {
                self.real_bytes_to_spend = floor;
                self.last_tick_reached_bandwidth = this_tick;
            } else if self.real_bytes_to_spend > 999 {
                self.real_bytes_to_spend = 999;
                let since = dword_delta(this_tick, self.last_tick_reached_bandwidth);
                if since > credit.effective_delta_ms.max(500) * 2 {
                    self.highest_fully_activated_slots = slots + 1;
                    self.last_tick_reached_bandwidth = this_tick;
                }
            } else {
                self.last_tick_reached_bandwidth = this_tick;
            }
            self.sent_bytes_since_last_call += spent;
            self.sent_overhead_since_last_call += spent_overhead;

        }

        let download = self.download.begin_cycle(clock.now_ms(), input.download_datarate);
        Ok(TickOutcome {
            sleep_time_ms: decision.sleep_time_ms,
            slept_ms,
            time_since_last_loop_ms: time_since,
            bytes_to_spend: credit.bytes_to_spend,
            spent_bytes: spent,
            spent_overhead_bytes: spent_overhead,
            priority_control_packets_sent: priority_sent,
            control_packets_sent: control_sent,
            file_sends,
            trickled_sends: trickled,
            slots_can_send: can_send,
            slots_busy: busy,
            needs_more_file_data: need_more_data,
            download,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeClock {
        now: u64,
        sleeps: Vec<u64>,
    }

    impl TimeSource for FakeClock {
        fn now_ms(&self) -> u64 {
            self.now
        }

        fn sleep_ms(&mut self, ms: u64) {
            self.sleeps.push(ms);
            self.now += ms;
        }
    }

    #[derive(Default)]
    struct MockSocket {
        available: u32,
        needed: u32,
        last_send: u64,
        busy: bool,
    }

    #[derive(Default)]
    struct MockSink {
        sockets: std::collections::HashMap<u64, MockSocket>,
        calls: Vec<(char, u64)>,
    }

    impl MockSink {
        fn new() -> Self {
            Self::default()
        }

        fn add(&mut self, handle: u64, available: u32, needed: u32, last_send: u64) {
            self.sockets.insert(
                handle,
                MockSocket {
                    available,
                    needed,
                    last_send,
                    busy: false,
                },
            );
        }
    }

    impl SocketSink for MockSink {
        fn has_queues(&self, handle: u64, _only_standard_packets: bool) -> bool {
            self.sockets.get(&handle).is_some_and(|s| s.available > 0)
        }

        fn is_busy_extensive_check(&self, handle: u64) -> bool {
            self.sockets.get(&handle).is_some_and(|s| s.busy)
        }

        fn is_busy_quick_check(&self, handle: u64) -> bool {
            self.sockets.get(&handle).is_some_and(|s| s.busy)
        }

        fn get_needed_bytes(&self, handle: u64) -> u32 {
            self.sockets.get(&handle).map_or(0, |s| s.needed)
        }

        fn last_called_send(&self, handle: u64) -> u64 {
            self.sockets.get(&handle).map_or(0, |s| s.last_send)
        }

        fn is_enough_file_data_queued(&self, handle: u64, _min_payload: u32) -> bool {
            self.sockets.get(&handle).is_some_and(|s| s.available > 0)
        }

        fn send_control_data(
            &mut self,
            handle: u64,
            max_bytes: u32,
            _min_frag_size: u32,
        ) -> Result<SocketSentBytes> {
            self.calls.push(('C', handle));
            let socket = self
                .sockets
                .get_mut(&handle)
                .ok_or(ThrottleError::UnknownSocket(handle))?;
            let sent = max_bytes.min(socket.available);
            socket.available -= sent;
            if socket.available == 0 {
                socket.busy = true;
            }
            Ok(SocketSentBytes {
                sent_bytes_control_packets: sent,
                success: true,
                ..Default::default()
            })
        }

        fn send_file_and_control_data(
            &mut self,
            handle: u64,
            max_bytes: u32,
            _min_frag_size: u32,
        ) -> Result<SocketSentBytes> {
            self.calls.push(('F', handle));
            let socket = self
                .sockets
                .get_mut(&handle)
                .ok_or(ThrottleError::UnknownSocket(handle))?;
            let sent = max_bytes.min(socket.available);
            socket.available = 0;
            socket.needed = 0;
            socket.busy = true;
            Ok(SocketSentBytes {
                sent_bytes_standard_packets: sent,
                success: true,
                ..Default::default()
            })
        }
    }

    #[test]
    fn zero_limit_passthrough() {
        let config = ThrottleConfig::new(UNLIMITED, UNLIMITED, 4096).unwrap();
        let mut throttler = BandwidthThrottler::new(config, 0).unwrap();
        let mut clock = FakeClock { now: 0, sleeps: Vec::new() };
        let mut sink = MockSink::new();
        let out = throttler.tick(&mut clock, TickInput::default(), &mut sink).unwrap();

        assert_eq!(out.sleep_time_ms, 1);
        assert_eq!(out.slept_ms, 1);
        assert_eq!(out.bytes_to_spend, i32::MAX as i64);
        assert_eq!(out.spent_bytes, 0);
        assert_eq!(throttler.real_bytes_to_spend(), 0);
        assert_eq!(clock.sleeps, vec![1]);

        assert!(throttler.tick(&mut clock, TickInput::default(), &mut sink).is_ok());
        assert_eq!(clock.sleeps, vec![1, 1]);
    }

    #[test]
    fn upload_limit_sleep_count() {
        let config = ThrottleConfig::new(UNLIMITED, UNLIMITED, 4096).unwrap();
        let mut throttler = BandwidthThrottler::new(config, 2000).unwrap();
        let mut clock = FakeClock { now: 2000, sleeps: Vec::new() };
        let mut sink = MockSink::new();
        // One starved slot: the trickle pass spends 20 bytes against a 1-byte
        // budget, putting the credit at -19000 milli-bytes.
        sink.add(10, 1000, 20, 0);
        throttler.add_to_standard_list(0, 10).unwrap();

        let input = TickInput {
            allowed_upload_rate: 1000,
            ..Default::default()
        };
        for _ in 0..3 {
            throttler.tick(&mut clock, input, &mut sink).unwrap();
        }
        assert_eq!(clock.sleeps, vec![1, 20, 1]);
        assert_eq!(decide_sleep(1000, 0, -19_000, 0), SleepDecision {
            sleep_time_ms: 20,
            sleep_for_ms: 20,
        });
    }

    #[test]
    fn control_packet_preemption() {
        let config = ThrottleConfig::new(UNLIMITED, UNLIMITED, 4096).unwrap();
        let mut throttler = BandwidthThrottler::new(config, 0).unwrap();
        let mut clock = FakeClock { now: 0, sleeps: Vec::new() };
        let mut sink = MockSink::new();
        sink.add(1, 100, 0, 0);
        sink.add(2, 100, 0, 0);
        sink.add(3, 100, 0, 0);
        sink.add(10, 100, 0, 0);
        throttler.queue_for_sending_control_packet(1, false).unwrap();
        throttler.queue_for_sending_control_packet(2, false).unwrap();
        throttler.queue_for_sending_control_packet(3, true).unwrap();
        throttler.add_to_standard_list(0, 10).unwrap();

        let out = throttler.tick(&mut clock, TickInput::default(), &mut sink).unwrap();
        assert_eq!(sink.calls, vec![('C', 3), ('C', 1), ('C', 2), ('F', 10)]);
        assert_eq!(out.priority_control_packets_sent, 1);
        assert_eq!(out.control_packets_sent, 2);
        assert_eq!(out.spent_bytes, 400);
        assert_eq!(throttler.take_sent_overhead(), 300);

        // AddToStandardList de-duplicates and clamps the insert index.
        throttler.add_to_standard_list(99, 11).unwrap();
        throttler.add_to_standard_list(0, 11).unwrap();
        assert_eq!(throttler.standard_list_size(), 2);
        assert!(throttler.remove_from_standard_list(11));
    }

    #[test]
    fn download_delay() {
        let mut limiter = DownloadLimiter::new(Some(10 * 1024), 0);
        let decision = limiter.begin_cycle(0, 20_000);
        assert_eq!(decision.downspeed_percent, 51);
        assert_eq!(decision.per_source_limit, 1020);

        let first = limiter.on_receive(0, 500);
        assert_eq!(first.allowed_bytes, 500);
        assert!(!first.delay_receive);

        let second = limiter.on_receive(0, 1000);
        assert_eq!(second.allowed_bytes, 520);
        assert!(second.delay_receive);
        assert_eq!(second.delay_ms, 100);

        let third = limiter.on_receive(0, 10);
        assert_eq!(third.allowed_bytes, 0);
        assert!(third.delay_receive);

        let refilled = limiter.begin_cycle(100, 20_000);
        assert_eq!(refilled.budget_remaining, 1020);
        assert_eq!(limiter.on_receive(100, 1020).allowed_bytes, 1020);

        let mut unlimited = DownloadLimiter::new(None, 0);
        assert_eq!(unlimited.begin_cycle(0, 20_000).downspeed_percent, 0);
        assert_eq!(unlimited.on_receive(0, 9000).allowed_bytes, 9000);
        assert!(!unlimited.on_receive(0, 9000).delay_receive);
        assert_eq!(download_speed_percent(Some(UNLIMITED_DOWNLOAD_BYTES), 9000), 0);
        assert_eq!(download_speed_percent(Some(10 * 1024), 1000), 0);
    }

    #[test]
    fn slot_limit_boundaries() {
        let target = 8192;
        assert_eq!(slot_limit(9 * 1024, target).unwrap(), 2);
        assert_eq!(slot_limit(9 * 1024 + 1, target).unwrap(), 3);
        assert_eq!(slot_limit(16 * 1024, target).unwrap(), 3);
        assert_eq!(slot_limit(16 * 1024 + 1, target).unwrap(), 4);
        assert_eq!(slot_limit(25 * 1024, target).unwrap(), 4);
        assert_eq!(slot_limit(25 * 1024 + 1, target).unwrap(), 5);
        assert_eq!(slot_limit(49 * 1024, target).unwrap(), 6);
        assert_eq!(slot_limit(49 * 1024 + 1, target).unwrap(), 5);
        assert_eq!(slot_limit(1024 * 1024, target).unwrap(), 40);
        assert_eq!(slot_limit(1024, 0), Err(ThrottleError::ZeroTargetClientRate));
    }

    #[test]
    fn time_rollback_and_large_step() {
        let config = ThrottleConfig::new(UNLIMITED, UNLIMITED, 4096).unwrap();
        let mut sink = MockSink::new();

        // Large forward step: credit is capped at sleepTime + 2000 ms.
        let mut clock = FakeClock { now: 0, sleeps: Vec::new() };
        let mut throttler = BandwidthThrottler::new(config, 0).unwrap();
        clock.now = 1_000_000;
        let out = throttler
            .tick(
                &mut clock,
                TickInput { allowed_upload_rate: 10 * 1024, ..Default::default() },
                &mut sink,
            )
            .unwrap();
        assert_eq!(out.slept_ms, 0);
        assert_eq!(out.bytes_to_spend, 10240 * 2001 / 1000);

        // Backward clock: DWORD wrap makes the delta huge, so no sleep and the
        // same 2001 ms cap applies instead of a runaway credit.
        let mut clock = FakeClock { now: 1_000_000, sleeps: Vec::new() };
        let mut throttler = BandwidthThrottler::new(config, 1_000_000).unwrap();
        clock.now = 500;
        let out = throttler
            .tick(
                &mut clock,
                TickInput { allowed_upload_rate: 10 * 1024, ..Default::default() },
                &mut sink,
            )
            .unwrap();
        assert_eq!(out.slept_ms, 0);
        assert_eq!(out.bytes_to_spend, 10240 * 2001 / 1000);
        assert_eq!(dword_delta(500, 1_000_000), 2u64.pow(32) - 999_500);
    }
}
