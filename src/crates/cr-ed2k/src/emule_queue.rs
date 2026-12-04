//! P0-07: complete eMule 0.60d upload-queue semantics (1:1 reference implementation).
//!
//! This file is intentionally standalone: it has no `crate::` imports and no
//! external dependencies, so it can be self-tested with
//! `rustc --edition 2021 --test -D warnings emule_queue.rs`. The main session
//! integrates it later; `stack.rs::UploadQueue` is deliberately left untouched.
//!
//! # Source baseline (read-only)
//!
//! `D:/Source/eMule0.60d-Sources/srchybrid/`:
//! - `UploadQueue.cpp`: `FindBestClientInQueue` (~108), `InsertInUploadingList`
//!   (~158), `AddUpNextClient` (~182), `Process` (~307), `AcceptNewClient`
//!   (~388/400), `GetTargetClientDataRate` (~423), `ForceNewClient` (~437),
//!   `AddClientToQueue` (~538), `GetAverageCombinedFilePrioAndCredit` (~693),
//!   `CheckForTimeOver` (~807), `GetWaitingPosition` (~868),
//!   `ReSortUploadSlots` (~1080).
//! - `UploadClient.cpp`: `GetCombinedFilePrioAndCredit` (~144),
//!   `GetFilePrioAsNumber` (~157), `GetScore` (~193), `SendRankingInfo` (~596).
//! - `ClientCredits.cpp`: `GetScoreRatio` (~104).
//! - `UploadBandwidthThrottler.cpp`: `GetSlotLimit` (~312).
//! - `ListenSocket.cpp`: `OP_QUEUERANKING` dispatch (~1259), queue-rank write
//!   in `OP_REASKACK` (~1608); `DownloadClient.cpp::ProcessEmuleQueueRank`
//!   (~2064) requires exactly 12 bytes.
//! - `Opcodes.h`: `MIN_UP_CLIENTS_ALLOWED`=2, `UPLOAD_CLIENT_MAXDATARATE`=25KiB,
//!   `SESSIONMAXTIME`=1h, `SESSIONMAXTRANS`=PARTSIZE+20KiB,
//!   `MAX_PURGEQUEUETIME`=1h, `UNLIMITED`=u32::MAX.
//!
//! # Score formula (`UploadClient.cpp::GetScore`, ~193)
//!
//! In source order: no requested file / no credit / `IS_IDBADGUY` => 0;
//! friend slot (`IsFriend && GetFriendSlot && !HasLowID`) => `0x0FFFFFFF`;
//! banned or GPL evildoer => 0; `sysvalue && HasLowID && !connected` => 0.
//! Otherwise `base_ms = (now - wait_start)` when waiting; when downloading
//! `base_ms = (upload_time - wait_start) + bonus` (note: `now` is *not* added
//! while downloading), where the **15-minute bonus cap** adds 30 minutes for
//! the first 15 minutes of the upload and 15 minutes afterwards
//! (`now >= upload_time + 15min`), so the downloading score stops growing;
//! `only_base_value` uses 100.
//! Then `base = base_ms / 1000`, `*= score_ratio` when the credit system is on,
//! `*= file_priority / 10`, and `*= 0.5` for legacy eMule (`<= 0x19`), finally
//! truncated to `u32`. File priorities (`GetFilePrioAsNumber`): VERYHIGH=18,
//! HIGH=9, NORMAL/default=7, LOW=6, VERYLOW=2; missing file => 0.
//!
//! Credit ratio (`ClientCredits.cpp::GetScoreRatio`) is mirrored read-only by
//! [`CreditSnapshot::score_ratio`]: `< 1 MiB` => 1.0, otherwise
//! `min(downloaded*2/uploaded, sqrt(downloaded/1MiB+2),
//! (downloaded-1MiB)/8598323*2.34+1)` clamped to `[1, 10]` (ident failure =>
//! 1.0). This is byte-for-byte the same formula as
//! `cr-ed2k::credit::CreditEntry::score_ratio`; production code can simply
//! assign `entry.score_ratio()` to [`QueueClient::credit_ratio`].
//!
//! # Dynamic slot formula
//!
//! `GetTargetClientDataRate`: `open_slots <= 3` => 3 KiB/s, else
//! `min(25 KiB/s, open_slots * 1024)`; minimum-datarate variant multiplies by
//! `3/4`. `AcceptNewClient`: `cur_slots < max(2, 4)` => true, else reject when
//! `cur_slots >= min(datarate / target_min, max_speed*1024 / target)`, with the
//! graph-rate check for unlimited upload. `ForceNewClient` adds a 1s/100KiB/s
//! start guard, the throttler's `upPerClient + datarate/43` (capped at 25KiB),
//! the `>25/>16/>9 KiB` slot ladder, and finally the throttler's
//! highest-activated-slots request. `GetSlotLimit(current_up_speed)` uses the
//! same ladder with `target_min` as `upPerClient`.
//!
//! # QueueRank encoding
//!
//! `SendRankingInfo` builds a 12-byte `OP_QUEUERANKING` packet: little-endian
//! `uint16` rank in bytes 0..2 and ten zero bytes. `GetWaitingPosition` returns
//! 0 when not queued, otherwise `1 + #{waiting score > my score}` (strict `>`,
//! so ties share a rank); the wire value is `(uint16)rank` (truncating).
//! `ProcessEmuleQueueRank` rejects any size other than 12 and reads only the
//! first two bytes.

use std::error::Error;
use std::fmt;

/// `Opcodes.h`: minimum number of upload slots regardless of any other factor.
pub const MIN_UP_CLIENTS_ALLOWED: u32 = 2;
/// `Opcodes.h`: maximum target upload speed per client (25 KiB/s).
pub const UPLOAD_CLIENT_MAXDATARATE: u32 = 25 * 1024;
/// `Opcodes.h`: `HR2MS(1)`.
pub const SESSIONMAXTIME_MS: u64 = 60 * 60 * 1000;
/// `Opcodes.h`: `PARTSIZE + 20*1024` with `PARTSIZE = 9728000`.
pub const SESSIONMAXTRANS_BYTES: u64 = 9_728_000 + 20 * 1024;
/// `Opcodes.h`: one hour without an upload request purges a waiting client.
pub const MAX_PURGEQUEUETIME_MS: u64 = 60 * 60 * 1000;
/// `UploadClient.cpp:211`: friend-slot score.
pub const FRIEND_SLOT_SCORE: u32 = 0x0FFF_FFFF;
/// `UploadClient.cpp:234`: the 15-minute download bonus window/cap.
pub const DOWNLOAD_BONUS_CAP_MS: u64 = 15 * 60 * 1000;
/// `Opcodes.h:147`: `UNLIMITED == _UI32_MAX` (KiB/s).
pub const UNLIMITED_KIB: u32 = u32::MAX;
/// `credit.rs::CREDIT_THRESHOLD` (1 MiB).
pub const CREDIT_THRESHOLD: u64 = 1_048_576;
/// `credit.rs::CREDIT_RAMP_END` (~9.2 MiB).
pub const CREDIT_RAMP_END: u64 = 9_646_899;
/// `CUploadQueue::ReSortUploadSlots` throttle.
pub const RESORT_INTERVAL_MS: u64 = 10_000;
/// `CUploadQueue::GetAverageCombinedFilePrioAndCredit` cache lifetime.
pub const AVERAGE_CACHE_MS: u64 = 5_000;
/// `CUploadQueue::CheckForTimeOver` score-kick cooldown.
pub const SCORE_KICK_COOLDOWN_MS: u64 = 6_000;
/// Length of the `OP_QUEUERANKING` payload (`UploadClient.cpp:603`).
pub const QUEUE_RANK_PAYLOAD_LEN: usize = 12;

/// Errors returned by the queue API.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QueueError {
    BannedClient,
    BadGuyClient,
    NoRequestedFile,
    QueueFull,
    TooManySameIp,
    LowIdCallbackRejected,
    ClientNotWaiting(u64),
    ClientNotUploading(u64),
    DuplicateClientId(u64),
    BadQueueRankSize(usize),
    InvalidCreditRatio(f32),
}

impl fmt::Display for QueueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            QueueError::BannedClient => write!(f, "client is banned"),
            QueueError::BadGuyClient => write!(f, "client has IS_IDBADGUY"),
            QueueError::NoRequestedFile => write!(f, "client requested no shared file"),
            QueueError::QueueFull => write!(f, "upload queue soft/hard limit reached"),
            QueueError::TooManySameIp => write!(f, "three clients from the same IP"),
            QueueError::LowIdCallbackRejected => {
                write!(f, "low-ID callback abuse guard rejected the client")
            }
            QueueError::ClientNotWaiting(id) => write!(f, "client {id} is not waiting"),
            QueueError::ClientNotUploading(id) => write!(f, "client {id} is not uploading"),
            QueueError::DuplicateClientId(id) => write!(f, "duplicate client {id}"),
            QueueError::BadQueueRankSize(n) => write!(f, "QueueRank payload must be 12 bytes, got {n}"),
            QueueError::InvalidCreditRatio(r) => write!(f, "credit ratio {r} outside [1, 10]"),
        }
    }
}

impl Error for QueueError {}

/// `CKnownFile::GetUpPriority` mapping from `UploadClient.cpp::GetFilePrioAsNumber`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilePriority {
    VeryLow,
    Low,
    Normal,
    High,
    VeryHigh,
}

impl FilePriority {
    /// `GetFilePrioAsNumber`: 2/6/7/9/18.
    pub fn as_number(self) -> u8 {
        match self {
            FilePriority::VeryLow => 2,
            FilePriority::Low => 6,
            FilePriority::Normal => 7,
            FilePriority::High => 9,
            FilePriority::VeryHigh => 18,
        }
    }

    /// `filepriority / 10.0f` as used by `GetScore`.
    pub fn factor(self) -> f32 {
        self.as_number() as f32 / 10.0
    }
}

/// Mirror of `credit.rs::IdentState` (same variants, same meaning).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentState {
    NotAvailable,
    Needed,
    Identified,
    Failed,
    BadGuy,
}

/// Read-only mirror of `cr-ed2k::credit::CreditEntry` fields needed for scoring.
///
/// Integration may build this from a `CreditEntry`, or (preferred) pass
/// `CreditEntry::score_ratio()` straight into `QueueClient::credit_ratio`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreditSnapshot {
    pub downloaded: u64,
    pub uploaded: u64,
    pub ident: IdentState,
}

impl CreditSnapshot {
    pub fn new(downloaded: u64, uploaded: u64, ident: IdentState) -> Self {
        CreditSnapshot { downloaded, uploaded, ident }
    }

    /// Exact `ClientCredits.cpp::GetScoreRatio` / `credit.rs::score_ratio` formula.
    pub fn score_ratio(&self) -> f32 {
        if matches!(self.ident, IdentState::Failed | IdentState::BadGuy | IdentState::Needed) {
            return 1.0;
        }
        if self.downloaded < CREDIT_THRESHOLD {
            return 1.0;
        }
        let d = self.downloaded as f32;
        let result = if self.uploaded > 0 {
            d * 2.0 / self.uploaded as f32
        } else {
            10.0
        };
        let result2 = (d / CREDIT_THRESHOLD as f32 + 2.0).sqrt();
        let result3 = if self.downloaded < CREDIT_RAMP_END {
            (self.downloaded - CREDIT_THRESHOLD) as f32 / 8_598_323.0 * 2.34 + 1.0
        } else {
            10.0
        };
        result.min(result2).min(result3).max(1.0).min(10.0)
    }
}

/// `EUploadState` from `ClientStateDefs.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadState {
    None,
    OnUploadQueue,
    Connecting,
    Uploading,
}

/// The subset of `EDownloadState` used by `AddClientToQueue`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadState {
    None,
    Downloading,
}

/// Result of `add_client_to_queue`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddResult {
    /// Queued with this waiting position (see `GetWaitingPosition`).
    Queued(u32),
    /// Direct upload slot (empty queue / low-ID reconnect / already downloading).
    DirectUpload,
    /// Client was already on the waiting queue; ranking info was refreshed.
    Duplicate,
}

/// One queued client, holding the fields that eMule reads in `GetScore`,
/// `AddClientToQueue`, `FindBestClientInQueue` and `CheckForTimeOver`.
#[derive(Clone, Debug)]
pub struct QueueClient {
    pub id: u64,
    pub user_hash: [u8; 16],
    pub ip: u32,
    pub port: u16,
    pub kad_port: u16,
    pub server_is_local: bool,
    /// `None` means the requested file is no longer shared (score 0 / purge).
    pub requested_file: Option<FilePriority>,
    pub ident: IdentState,
    /// Feed this from `crate::credit::CreditEntry::score_ratio()` (read-only).
    pub credit_ratio: f32,
    pub use_credit_system: bool,
    pub is_friend: bool,
    pub friend_slot: bool,
    pub has_low_id: bool,
    pub connected: bool,
    pub banned: bool,
    pub gpl_evildoer: bool,
    /// `(IsEmuleClient() || GetClientSoft() < 10) && m_byEmuleVersion <= 0x19`.
    pub legacy_emule: bool,
    pub download_state: DownloadState,
    pub state: UploadState,
    pub wait_start_ms: u64,
    pub upload_time_ms: u64,
    pub last_up_request_ms: u64,
    pub queue_session_payload_up: u64,
    pub add_next_connect: bool,
    pub collection_slot: bool,
    pub asked_count: u32,
    pub request_count: u32,
    pub slot_number: Option<u32>,
    /// Stable insertion order, used as the tie-break for score sorting.
    seq: u64,
}

impl QueueClient {
    /// Defaults mirror a fresh `CUpDownClient`: normal file, ratio 1.0, high ID.
    pub fn new(id: u64, requested_file: Option<FilePriority>, wait_start_ms: u64) -> Self {
        QueueClient {
            id,
            user_hash: [0u8; 16],
            ip: 0,
            port: 0,
            kad_port: 0,
            server_is_local: false,
            requested_file,
            ident: IdentState::NotAvailable,
            credit_ratio: 1.0,
            use_credit_system: false,
            is_friend: false,
            friend_slot: false,
            has_low_id: false,
            connected: false,
            banned: false,
            gpl_evildoer: false,
            legacy_emule: false,
            download_state: DownloadState::None,
            state: UploadState::None,
            wait_start_ms,
            upload_time_ms: 0,
            last_up_request_ms: wait_start_ms,
            queue_session_payload_up: 0,
            add_next_connect: false,
            collection_slot: false,
            asked_count: 0,
            request_count: 0,
            slot_number: None,
            seq: 0,
        }
    }

    /// Validate the ratio against eMule's `[1, 10]` clamp before assigning it.
    pub fn set_credit_ratio(&mut self, ratio: f32) -> Result<(), QueueError> {
        if !ratio.is_finite() || !(1.0..=10.0).contains(&ratio) {
            return Err(QueueError::InvalidCreditRatio(ratio));
        }
        self.credit_ratio = ratio;
        Ok(())
    }

    /// Build from the read-only credit ledger (`CreditEntry::score_ratio`).
    pub fn set_credit_snapshot(&mut self, credit: &CreditSnapshot) -> Result<(), QueueError> {
        self.ident = credit.ident;
        self.set_credit_ratio(credit.score_ratio())
    }

    /// `IsFriend() && GetFriendSlot()` (the ident checks inside
    /// `CUpDownClient::GetFriendSlot`), without the LowID restriction.
    pub fn friend_slot_granted(&self) -> bool {
        self.is_friend
            && self.friend_slot
            && !matches!(self.ident, IdentState::Failed | IdentState::Needed | IdentState::BadGuy)
    }

    /// Friend slots only beat everything else for high-ID clients
    /// (`UploadClient.cpp:210`).
    pub fn friend_slot_active(&self) -> bool {
        self.friend_slot_granted() && !self.has_low_id
    }

    /// `GetFilePrioAsNumber() / 10.0f`, or 0 when the file is gone.
    pub fn file_priority_factor(&self) -> f32 {
        self.requested_file.map_or(0.0, FilePriority::factor)
    }

    /// `UploadClient.cpp:144`: `10.0f * ratio * file_prio_number`.
    pub fn combined_file_prio_and_credit(&self) -> f32 {
        match self.requested_file {
            Some(prio) => 10.0 * self.credit_ratio * prio.as_number() as f32,
            None => 0.0,
        }
    }

    /// Exact `CUpDownClient::GetScore(sysvalue, isdownloading, onlybasevalue)`.
    ///
    /// `now_ms` substitutes eMule's `GetTickCount()` so the function is pure
    /// and testable; unsigned time differences saturate at zero.
    pub fn score(
        &self,
        now_ms: u64,
        sysvalue: bool,
        is_downloading: bool,
        only_base_value: bool,
    ) -> u32 {
        if self.requested_file.is_none() {
            return 0;
        }
        if self.ident == IdentState::BadGuy {
            return 0;
        }
        // eMule checks the friend slot before the banned/evildoer check.
        if self.friend_slot_active() {
            return FRIEND_SLOT_SCORE;
        }
        if self.banned || self.gpl_evildoer {
            return 0;
        }
        if sysvalue && self.has_low_id && !self.connected {
            return 0;
        }

        let base = if only_base_value {
            100.0f32
        } else if !is_downloading {
            now_ms.saturating_sub(self.wait_start_ms) as f32 / 1000.0
        } else {
            // First 15 minutes of the upload get a 30-minute bonus; afterwards
            // the bonus is capped at 15 minutes (`UploadClient.cpp:229-235`).
            let bonus_ms = if now_ms >= self.upload_time_ms.saturating_add(DOWNLOAD_BONUS_CAP_MS) {
                DOWNLOAD_BONUS_CAP_MS
            } else {
                2 * DOWNLOAD_BONUS_CAP_MS
            };
            (self.upload_time_ms.saturating_sub(self.wait_start_ms) as f32 + bonus_ms as f32)
                / 1000.0
        };

        let mut result = base;
        if self.use_credit_system {
            result *= self.credit_ratio;
        }
        if !only_base_value {
            result *= self.file_priority_factor();
        }
        if self.legacy_emule {
            result *= 0.5;
        }
        result as u32
    }

    /// `GetScore(false, false, false)`: the waiting score.
    pub fn wait_score(&self, now_ms: u64) -> u32 {
        self.score(now_ms, false, false, false)
    }

    /// `GetScore(false, true, false)`: the score used by `CheckForTimeOver`.
    pub fn downloading_score(&self, now_ms: u64) -> u32 {
        self.score(now_ms, false, true, false)
    }

    /// `GetScore(true, false, false)`: the system value used by `UpdateMaxClientScore`.
    pub fn system_score(&self, now_ms: u64) -> u32 {
        self.score(now_ms, true, false, false)
    }

    /// `GetScore(_, _, true)`: base value only.
    pub fn base_score(&self, now_ms: u64) -> u32 {
        self.score(now_ms, false, false, true)
    }
}

/// `OP_QUEUERANKING` payload: 12 bytes, LE `uint16` rank + ten zero bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueRank {
    rank: u16,
}

impl QueueRank {
    /// Mirrors `(uint16)nRank` in `SendRankingInfo`.
    pub fn from_rank(rank: u32) -> Self {
        QueueRank { rank: rank as u16 }
    }

    pub fn rank(self) -> u16 {
        self.rank
    }

    /// Encode exactly 12 bytes (`Packet(OP_QUEUERANKING, 12, OP_EMULEPROT)`).
    pub fn encode(self) -> [u8; QUEUE_RANK_PAYLOAD_LEN] {
        let mut bytes = [0u8; QUEUE_RANK_PAYLOAD_LEN];
        bytes[..2].copy_from_slice(&self.rank.to_le_bytes());
        bytes
    }

    /// `ProcessEmuleQueueRank` requires size 12 and reads only bytes 0..2;
    /// the remaining ten bytes are ignored here as they are in eMule.
    pub fn decode(bytes: &[u8]) -> Result<Self, QueueError> {
        if bytes.len() != QUEUE_RANK_PAYLOAD_LEN {
            return Err(QueueError::BadQueueRankSize(bytes.len()));
        }
        Ok(QueueRank { rank: u16::from_le_bytes([bytes[0], bytes[1]]) })
    }
}

/// Preferences/state that eMule reads from `thePrefs`, the throttler and the
/// route finder. Values are supplied by the integrator; nothing is guessed.
#[derive(Clone, Debug)]
pub struct QueueConfig {
    /// `thePrefs.UseCreditSystem()`.
    pub use_credit_system: bool,
    /// `thePrefs.TransferFullChunks()`.
    pub transfer_full_chunks: bool,
    /// `thePrefs.GetQueueSize()` (default 5000 in 0.60d).
    pub soft_queue_limit: usize,
    /// `thePrefs.GetMaxUpload()` in KiB/s; `None` means `UNLIMITED`.
    pub max_upload_kib: Option<u32>,
    /// `thePrefs.IsDynUpEnabled()`.
    pub dynamic_upload: bool,
    /// `lastCommonRouteFinder->GetUpload() / 1024`.
    pub current_upload_speed_kib: u32,
    /// `thePrefs.GetMaxGraphUploadRate(false)`; 0 disables the graph check.
    pub max_graph_upload_rate_kib: u32,
    /// `theApp.IsConnected()`.
    pub connected: bool,
    /// `theApp.IsFirewalled()`.
    pub firewalled: bool,
    /// `theApp.serverconnect != NULL`.
    pub server_connected: bool,
}

impl Default for QueueConfig {
    fn default() -> Self {
        QueueConfig {
            use_credit_system: true,
            transfer_full_chunks: false,
            soft_queue_limit: 5000,
            max_upload_kib: None,
            dynamic_upload: false,
            current_upload_speed_kib: 0,
            max_graph_upload_rate_kib: 0,
            connected: false,
            firewalled: false,
            server_connected: false,
        }
    }
}

/// Complete `CUploadQueue` state machine, independent of `stack.rs::UploadQueue`.
#[derive(Clone, Debug)]
pub struct EmuleUploadQueue {
    pub config: QueueConfig,
    /// Measured upload datarate in bytes/s (`CUploadQueue::datarate`).
    pub datarate: u32,
    waiting: Vec<QueueClient>,
    uploading: Vec<QueueClient>,
    next_seq: u64,
    max_client_score: u32,
    removed_by_score_at_ms: u64,
    last_start_upload_ms: u64,
    last_resort_ms: u64,
    highest_fully_activated_slots: u32,
    average_cache: Option<(u64, f32)>,
}

impl EmuleUploadQueue {
    pub fn new(config: QueueConfig) -> Self {
        EmuleUploadQueue {
            config,
            datarate: 0,
            waiting: Vec::new(),
            uploading: Vec::new(),
            next_seq: 1,
            max_client_score: 0,
            removed_by_score_at_ms: 0,
            last_start_upload_ms: 0,
            last_resort_ms: 0,
            highest_fully_activated_slots: 0,
            average_cache: None,
        }
    }

    pub fn waiting(&self) -> &[QueueClient] {
        &self.waiting
    }

    pub fn uploading(&self) -> &[QueueClient] {
        &self.uploading
    }

    /// Report fully activated throttler slots (drives `ForceNewClient`'s tail).
    pub fn set_highest_fully_activated_slots(&mut self, slots: u32) {
        self.highest_fully_activated_slots = slots;
    }

    /// Seed an already-uploading client (the runtime promotes clients through
    /// `add_up_next_client`; this entry point exists for controlled harnesses
    /// that need a pre-occupied slot to observe queue ranking). The client's
    /// state is normalised to `UploadState::Uploading` with a fresh slot number.
    pub fn seed_uploading_client(&mut self, mut client: QueueClient, now_ms: u64) {
        self.refresh_max_client_score(now_ms);
        client.state = UploadState::Uploading;
        client.upload_time_ms = now_ms;
        client.slot_number = Some((self.uploading.len() + 1) as u32);
        self.uploading.push(client);
        self.last_start_upload_ms = now_ms;
    }

    /// `GetUploadQueueLength()` in eMule is the *uploading* list count.
    pub fn target_client_data_rate(&self, min_datarate: bool) -> u32 {
        let open_slots = self.uploading.len() as u32;
        let rate = if open_slots <= 3 {
            3 * 1024
        } else {
            open_slots.saturating_mul(1024).min(UPLOAD_CLIENT_MAXDATARATE)
        };
        if min_datarate {
            rate * 3 / 4
        } else {
            rate
        }
    }

    /// `UploadBandwidthThrottler::GetSlotLimit(current_up_speed)` (~312).
    pub fn slot_limit(&self, current_up_speed: u32) -> u32 {
        let mut up_per_client = self.target_client_data_rate(true);
        if current_up_speed > 49 * 1024 {
            up_per_client = up_per_client
                .saturating_add(current_up_speed / 43)
                .min(UPLOAD_CLIENT_MAXDATARATE);
        }
        if up_per_client == 0 {
            return MIN_UP_CLIENTS_ALLOWED;
        }
        if current_up_speed > 25 * 1024 {
            (current_up_speed / up_per_client).max(MIN_UP_CLIENTS_ALLOWED + 3)
        } else if current_up_speed > 16 * 1024 {
            MIN_UP_CLIENTS_ALLOWED + 2
        } else if current_up_speed > 9 * 1024 {
            MIN_UP_CLIENTS_ALLOWED + 1
        } else {
            MIN_UP_CLIENTS_ALLOWED
        }
    }

    /// `MaxSpeed` from `AcceptNewClient` / `ForceNewClient`.
    fn max_speed_kib(&self) -> u32 {
        if self.config.dynamic_upload {
            self.config.current_upload_speed_kib
        } else {
            self.config.max_upload_kib.unwrap_or(UNLIMITED_KIB)
        }
    }

    /// `CUploadQueue::AcceptNewClient(INT_PTR curUploadSlots)` (~400).
    pub fn accept_new_client_with_slots(&self, cur_upload_slots: i64) -> bool {
        if cur_upload_slots < i64::from(MIN_UP_CLIENTS_ALLOWED.max(4)) {
            return true;
        }
        let max_speed = self.max_speed_kib();
        let target = self.target_client_data_rate(false);
        let min_rate = self.target_client_data_rate(true);
        if min_rate == 0 || target == 0 {
            return false;
        }
        let by_datarate = i64::from(self.datarate / min_rate);
        let by_max_speed = (u64::from(max_speed) * 1024 / u64::from(target)) as i64;
        if cur_upload_slots >= by_datarate.min(by_max_speed) {
            return false;
        }
        if max_speed != UNLIMITED_KIB {
            return true;
        }
        let graph = self.config.max_graph_upload_rate_kib;
        graph == 0 || cur_upload_slots < (u64::from(graph) * 1024 / u64::from(target)) as i64
    }

    /// `CUploadQueue::AcceptNewClient(bool addOnNextConnect)` (~388): the extra
    /// slot granted to a low-ID client that missed its slot is simulated by
    /// discounting one occupied slot.
    pub fn accept_new_client(&self, add_on_next_connect: bool) -> bool {
        let mut slots = self.uploading.len() as i64;
        if add_on_next_connect && slots > 0 {
            slots -= 1;
        }
        self.accept_new_client_with_slots(slots)
    }

    /// `CUploadQueue::ForceNewClient(bool allowEmptyWaitingQueue)` (~437).
    pub fn force_new_client(&self, allow_empty_waiting_queue: bool, now_ms: u64) -> bool {
        if !allow_empty_waiting_queue && self.waiting.is_empty() {
            return false;
        }
        let cur = self.uploading.len() as u32;
        if cur < MIN_UP_CLIENTS_ALLOWED {
            return true;
        }
        if now_ms < self.last_start_upload_ms.saturating_add(1000) && self.datarate < 102_400 {
            return false;
        }
        if !self.accept_new_client_with_slots(i64::from(cur)) {
            return false;
        }

        let max_speed = self.max_speed_kib();
        let mut up_per_client = self.target_client_data_rate(false);
        if max_speed > 49 {
            up_per_client = up_per_client
                .saturating_add(self.datarate / 43)
                .min(UPLOAD_CLIENT_MAXDATARATE);
        }
        if up_per_client == 0 {
            return false;
        }
        if max_speed == UNLIMITED_KIB {
            return cur < self.datarate / up_per_client;
        }
        let max_slots = if max_speed > 25 {
            (u64::from(max_speed) * 1024 / u64::from(up_per_client))
                .max(u64::from(MIN_UP_CLIENTS_ALLOWED + 3)) as u32
        } else if max_speed > 16 {
            MIN_UP_CLIENTS_ALLOWED + 2
        } else if max_speed > 9 {
            MIN_UP_CLIENTS_ALLOWED + 1
        } else {
            MIN_UP_CLIENTS_ALLOWED
        };
        if cur < max_slots {
            return true;
        }
        self.highest_fully_activated_slots > cur
    }

    /// `GetAverageCombinedFilePrioAndCredit` (~693), cached for five seconds.
    pub fn average_combined_file_prio_and_credit(&mut self, now_ms: u64) -> f32 {
        if let Some((cached_at, value)) = self.average_cache {
            if now_ms < cached_at.saturating_add(AVERAGE_CACHE_MS) {
                return value;
            }
        }
        let sum: f64 = self
            .waiting
            .iter()
            .map(QueueClient::combined_file_prio_and_credit)
            .map(f64::from)
            .sum();
        let value = if self.waiting.is_empty() {
            0.0
        } else {
            (sum / self.waiting.len() as f64) as f32
        };
        self.average_cache = Some((now_ms, value));
        value
    }

    /// `GetWaitingPosition` (~868): 0 when not queued, else `1 + #{score > mine}`.
    pub fn waiting_position(&self, client_id: u64, now_ms: u64) -> Result<u32, QueueError> {
        let pos = self
            .waiting
            .iter()
            .position(|c| c.id == client_id)
            .ok_or(QueueError::ClientNotWaiting(client_id))?;
        if self.waiting[pos].state != UploadState::OnUploadQueue {
            return Ok(0);
        }
        let mine = self.waiting[pos].wait_score(now_ms);
        let rank = 1 + self.waiting.iter().filter(|c| c.wait_score(now_ms) > mine).count();
        Ok(rank as u32)
    }

    /// Build the 12-byte `OP_QUEUERANKING` payload for a waiting client.
    pub fn queue_rank(&self, client_id: u64, now_ms: u64) -> Result<QueueRank, QueueError> {
        Ok(QueueRank::from_rank(self.waiting_position(client_id, now_ms)?))
    }

    /// Stable descending score order (friend slots first); ties keep insertion
    /// order, matching eMule's `>`-based ranking semantics.
    pub fn sort_waiting_by_score(&mut self, now_ms: u64) {
        self.waiting.sort_by(|a, b| {
            b.wait_score(now_ms)
                .cmp(&a.wait_score(now_ms))
                .then_with(|| a.seq.cmp(&b.seq))
        });
    }

    /// `FindBestClientInQueue` purge part: one hour without an upload request
    /// or a no-longer-shared file removes the client.
    pub fn purge_stale_waiting(&mut self, now_ms: u64) -> usize {
        let before = self.waiting.len();
        self.waiting.retain(|c| {
            now_ms < c.last_up_request_ms.saturating_add(MAX_PURGEQUEUETIME_MS)
                && c.requested_file.is_some()
        });
        before - self.waiting.len()
    }

    /// `CUploadQueue::FindBestClientInQueue` (~108), including the low-ID
    /// `m_bAddNextConnect` flag used to grant the next slot on reconnect.
    pub fn find_best_client_in_queue(&mut self, now_ms: u64) -> Option<u64> {
        self.purge_stale_waiting(now_ms);
        let mut best_score = 0u32;
        let mut best_idx = None;
        let mut low_score = 0u32;
        let mut low_idx = None;
        for (idx, client) in self.waiting.iter().enumerate() {
            let score = client.wait_score(now_ms);
            if score <= best_score {
                continue;
            }
            if !client.has_low_id || client.connected {
                best_score = score;
                best_idx = Some(idx);
            } else if !client.add_next_connect && score > low_score {
                low_score = score;
                low_idx = Some(idx);
            }
        }
        if let Some(idx) = low_idx {
            if low_score > best_score {
                self.waiting[idx].add_next_connect = true;
            }
        }
        best_idx.map(|idx| self.waiting[idx].id)
    }

    /// `CUploadQueue::UpdateMaxClientScore` (~797).
    pub fn refresh_max_client_score(&mut self, now_ms: u64) -> u32 {
        self.max_client_score = self
            .waiting
            .iter()
            .map(|c| c.system_score(now_ms))
            .max()
            .unwrap_or(0);
        self.max_client_score
    }

    /// Current cached `m_imaxscore`, used by `CheckForTimeOver`.
    pub fn max_client_score(&self) -> u32 {
        self.max_client_score
    }

    fn promote_to_uploading(&mut self, mut client: QueueClient, now_ms: u64) -> u64 {
        if !self.config.transfer_full_chunks {
            self.refresh_max_client_score(now_ms);
        }
        client.add_next_connect = false;
        client.state = UploadState::Uploading;
        client.upload_time_ms = now_ms;
        client.slot_number = Some((self.uploading.len() + 1) as u32);
        let id = client.id;
        self.uploading.push(client);
        self.last_start_upload_ms = now_ms;
        id
    }

    /// `CUploadQueue::AddUpNextClient` (~182): promote the best client (or a
    /// directly supplied one) into the uploading list.
    pub fn add_up_next_client(
        &mut self,
        direct_id: Option<u64>,
        now_ms: u64,
    ) -> Result<Option<u64>, QueueError> {
        let id = match direct_id {
            Some(id) => id,
            None => match self.find_best_client_in_queue(now_ms) {
                Some(id) => id,
                None => return Ok(None),
            },
        };
        let pos = self
            .waiting
            .iter()
            .position(|c| c.id == id)
            .ok_or(QueueError::ClientNotWaiting(id))?;
        let client = self.waiting.remove(pos);
        Ok(Some(self.promote_to_uploading(client, now_ms)))
    }

    /// `CUploadQueue::AddClientToQueue` (~538).
    pub fn add_client_to_queue(
        &mut self,
        mut client: QueueClient,
        ignore_time_limit: bool,
        now_ms: u64,
    ) -> Result<AddResult, QueueError> {
        // Low-ID callback abuse guard (AddClientToQueue:551-561).
        if self.config.connected
            && self.config.firewalled
            && client.kad_port == 0
            && client.download_state == DownloadState::None
            && !client.is_friend
            && self.config.server_connected
            && !client.server_is_local
            && self.waiting.len() > 50
        {
            return Err(QueueError::LowIdCallbackRejected);
        }
        // `UseCreditSystem()` is a global preference read inside `GetScore`.
        client.use_credit_system = self.config.use_credit_system;
        client.asked_count = client.asked_count.saturating_add(1);
        client.last_up_request_ms = now_ms;
        if !ignore_time_limit {
            client.request_count = client.request_count.saturating_add(1);
        }
        if client.banned {
            return Err(QueueError::BannedClient);
        }
        if client.ident == IdentState::BadGuy {
            return Err(QueueError::BadGuyClient);
        }

        // Duplicate same client: low-ID reconnect gets a slot if one is free.
        if let Some(pos) = self.waiting.iter().position(|c| c.id == client.id) {
            if client.add_next_connect && self.accept_new_client(true) {
                let existing = self.waiting.remove(pos);
                self.promote_to_uploading(existing, now_ms);
                return Ok(AddResult::DirectUpload);
            }
            return Ok(AddResult::Duplicate);
        }

        // Same userhash / ip:port identity handling (AddClientToQueue:592-617).
        let same_identity = |a: &QueueClient, b: &QueueClient| {
            (a.user_hash == b.user_hash && a.user_hash != [0u8; 16])
                || (a.ip != 0 && a.ip == b.ip && a.port == b.port)
        };
        if let Some(pos) = self.waiting.iter().position(|c| same_identity(c, &client)) {
            if self.waiting[pos].ident == IdentState::Identified {
                return Err(QueueError::DuplicateClientId(self.waiting[pos].id));
            }
            let removed = self.waiting.remove(pos);
            if client.ident != IdentState::Identified {
                // Neither side is identified: eMule removes both.
                return Err(QueueError::DuplicateClientId(removed.id));
            }
        }

        // At most three waiting clients per IP (AddClientToQueue:618-633).
        let same_ip = self.waiting.iter().filter(|c| c.ip == client.ip && client.ip != 0).count();
        if same_ip >= 3 {
            return Err(QueueError::TooManySameIp);
        }
        if client.requested_file.is_none() {
            return Err(QueueError::NoRequestedFile);
        }

        // Soft/hard queue cap with friend-slot and power-share bypass (~654-670).
        let soft = self.config.soft_queue_limit;
        let hard = soft + soft.max(800) / 4;
        let average = self.average_combined_file_prio_and_credit(now_ms);
        if self.waiting.len() >= hard
            || (self.waiting.len() >= soft
                && !client.friend_slot_granted()
                && client.combined_file_prio_and_credit() < average)
        {
            return Err(QueueError::QueueFull);
        }

        if client.download_state == DownloadState::Downloading {
            // eMule sends OP_ACCEPTUPLOADREQ without joining the queue.
            return Ok(AddResult::DirectUpload);
        }
        if client.wait_start_ms == 0 {
            client.wait_start_ms = now_ms;
        }
        if self.waiting.is_empty() && self.force_new_client(true, now_ms) {
            self.promote_to_uploading(client, now_ms);
            return Ok(AddResult::DirectUpload);
        }
        client.state = UploadState::OnUploadQueue;
        client.seq = self.next_seq;
        self.next_seq += 1;
        self.waiting.push(client);
        let id = self.waiting.last().map(|c| c.id).ok_or(QueueError::QueueFull)?;
        Ok(AddResult::Queued(self.waiting_position(id, now_ms)?))
    }

    /// `CUploadQueue::RemoveFromWaitingQueue` (~784).
    pub fn remove_from_waiting_queue(&mut self, client_id: u64) -> Result<QueueClient, QueueError> {
        let pos = self
            .waiting
            .iter()
            .position(|c| c.id == client_id)
            .ok_or(QueueError::ClientNotWaiting(client_id))?;
        let mut client = self.waiting.remove(pos);
        client.add_next_connect = false;
        client.state = UploadState::None;
        Ok(client)
    }

    /// `CUploadQueue::RemoveFromUploadQueue` (~711), state-only part.
    pub fn remove_from_upload_queue(&mut self, client_id: u64) -> Result<QueueClient, QueueError> {
        let pos = self
            .uploading
            .iter()
            .position(|c| c.id == client_id)
            .ok_or(QueueError::ClientNotUploading(client_id))?;
        let mut client = self.uploading.remove(pos);
        client.state = UploadState::None;
        client.slot_number = None;
        Ok(client)
    }

    /// `CUploadQueue::CheckForTimeOver` (~807).
    pub fn check_for_time_over(&mut self, client_id: u64, now_ms: u64) -> Result<bool, QueueError> {
        if self.waiting.is_empty() {
            return Ok(false);
        }
        let idx = self
            .uploading
            .iter()
            .position(|c| c.id == client_id)
            .ok_or(QueueError::ClientNotUploading(client_id))?;
        if self.uploading[idx].friend_slot_granted() {
            return Ok(false);
        }
        if self.uploading[idx].collection_slot {
            // A collection slot stays while the file is still shared.
            return Ok(self.uploading[idx].requested_file.is_none());
        }
        if self.config.transfer_full_chunks {
            if self.uploading[idx].queue_session_payload_up > SESSIONMAXTRANS_BYTES
                && !self.force_new_client(false, now_ms)
            {
                return Ok(true);
            }
        } else {
            if now_ms.saturating_sub(self.uploading[idx].upload_time_ms) > SESSIONMAXTIME_MS
                && !self.force_new_client(false, now_ms)
            {
                return Ok(true);
            }
            let score = self.uploading[idx].downloading_score(now_ms);
            if score < self.max_client_score && now_ms >= self.removed_by_score_at_ms {
                self.removed_by_score_at_ms = now_ms.saturating_add(SCORE_KICK_COOLDOWN_MS);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `CUploadQueue::Process` (~307): fill free slots, then retire timed-out
    /// uploads and put those clients back into the waiting queue.
    pub fn process(&mut self, now_ms: u64) -> Result<Vec<u64>, QueueError> {
        if self.force_new_client(false, now_ms) {
            self.add_up_next_client(None, now_ms)?;
        }
        let mut retired = Vec::new();
        let mut idx = 0;
        while idx < self.uploading.len() {
            let id = self.uploading[idx].id;
            if self.check_for_time_over(id, now_ms)? {
                let mut client = self.uploading.remove(idx);
                client.state = UploadState::OnUploadQueue;
                client.wait_start_ms = now_ms;
                client.last_up_request_ms = now_ms;
                client.upload_time_ms = now_ms;
                client.slot_number = None;
                client.seq = self.next_seq;
                self.next_seq += 1;
                self.waiting.push(client);
                retired.push(id);
            } else {
                idx += 1;
            }
        }
        Ok(retired)
    }

    /// `CUploadQueue::ReSortUploadSlots` (~1080): throttled rebuild of the
    /// uploading list in FIFO order. Reinsertion is stable, so equal-score
    /// clients keep their relative order.
    pub fn re_sort_upload_slots(&mut self, force: bool, now_ms: u64) -> bool {
        if !force && now_ms < self.last_resort_ms.saturating_add(RESORT_INTERVAL_MS) {
            return false;
        }
        self.last_resort_ms = now_ms;
        let rebuilt = std::mem::take(&mut self.uploading);
        self.uploading = rebuilt;
        for (i, client) in self.uploading.iter_mut().enumerate() {
            client.slot_number = Some((i + 1) as u32);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(id: u64, wait_start_ms: u64) -> QueueClient {
        let mut c = QueueClient::new(id, Some(FilePriority::Normal), wait_start_ms);
        c.user_hash = [id as u8; 16];
        c.ip = 0x0A00_0000 | id as u32;
        c.port = 4662;
        c.last_up_request_ms = wait_start_ms;
        c
    }

    fn scoring_config() -> QueueConfig {
        let mut cfg = QueueConfig::default();
        cfg.soft_queue_limit = 100;
        cfg.max_upload_kib = Some(100);
        cfg
    }

    /// `ForceNewClient(true)` grants direct slots while fewer than three
    /// slots are occupied. Pre-fill them so the tests exercise the waiting
    /// queue rather than the direct-add shortcut.
    fn queue_with_full_slots() -> EmuleUploadQueue {
        let mut q = EmuleUploadQueue::new(scoring_config());
        q.config.max_upload_kib = Some(10);
        for i in 0..3 {
            q.uploading.push(peer(900 + i, 0));
        }
        q
    }

    #[test]
    fn score_formula_boundaries_and_file_priority() {
        let mut c = peer(1, 0);
        c.use_credit_system = true;
        assert_eq!(c.wait_score(10_000), 7); // 10s * 1.0 * 7/10

        c.credit_ratio = 2.0;
        assert_eq!(c.wait_score(10_000), 14);
        assert_eq!(c.base_score(10_000), 200); // 100 * ratio, no file factor
        // Downloading adds the 30-minute bonus even at t=10s (upload_time=0).
        assert_eq!(c.downloading_score(10_000), 2520);

        c.legacy_emule = true;
        assert_eq!(c.wait_score(10_000), 7); // extra 0.5 factor
        c.legacy_emule = false;

        for (prio, expected) in [
            (FilePriority::VeryLow, 2),
            (FilePriority::Low, 6),
            (FilePriority::Normal, 7),
            (FilePriority::High, 9),
            (FilePriority::VeryHigh, 18),
        ] {
            c.requested_file = Some(prio);
            c.credit_ratio = 1.0;
            assert_eq!(c.wait_score(10_000), expected);
            assert_eq!(prio.factor(), prio.as_number() as f32 / 10.0);
        }

        c.requested_file = None;
        assert_eq!(c.wait_score(60_000), 0); // no shared file => score 0
        c.requested_file = Some(FilePriority::Normal);
        c.ident = IdentState::BadGuy;
        assert_eq!(c.wait_score(60_000), 0);
        c.ident = IdentState::NotAvailable;
        c.banned = true;
        assert_eq!(c.wait_score(60_000), 0);
        c.gpl_evildoer = true;
        c.banned = false;
        assert_eq!(c.wait_score(60_000), 0);
        assert_eq!(c.combined_file_prio_and_credit(), 70.0);
        c.requested_file = None;
        assert_eq!(c.combined_file_prio_and_credit(), 0.0);
    }

    #[test]
    fn friend_slot_beats_everything_but_only_for_high_id() {
        let mut c = peer(2, 0);
        c.is_friend = true;
        c.friend_slot = true;
        assert!(c.friend_slot_active());
        assert_eq!(c.wait_score(0), FRIEND_SLOT_SCORE);
        assert_eq!(c.score(0, true, false, false), FRIEND_SLOT_SCORE);
        // eMule checks the friend slot before the banned check.
        c.banned = true;
        assert_eq!(c.wait_score(0), FRIEND_SLOT_SCORE);
        c.banned = false;

        c.ident = IdentState::Failed; // GetFriendSlot() returns false
        assert!(!c.friend_slot_granted());
        assert_eq!(c.wait_score(0), 0);
        c.ident = IdentState::Identified;

        c.has_low_id = true;
        c.connected = false;
        assert!(!c.friend_slot_active());
        assert_eq!(c.score(0, true, false, false), 0); // LowID/offline sysvalue
        assert_eq!(c.score(0, false, false, false), 0); // waiting 0s
        assert_eq!(c.wait_score(60_000), 42); // no magic score even for LowID
        c.connected = true;
        assert_eq!(c.score(0, true, false, false), 0); // still not a friend slot
        assert_eq!(c.score(60_000, true, false, false), 42);

        let mut q = queue_with_full_slots();
        let mut high = peer(3, 0);
        high.is_friend = true;
        high.friend_slot = true;
        q.add_client_to_queue(high, true, 1_000).unwrap();
        q.add_client_to_queue(peer(4, 0), true, 1_000).unwrap();
        q.sort_waiting_by_score(1_000);
        assert_eq!(q.waiting()[0].id, 3);
    }

    #[test]
    fn lowid_offline_system_score_is_zero() {
        let mut c = peer(5, 0);
        c.has_low_id = true;
        c.connected = false;
        assert_eq!(c.system_score(120_000), 0);
        assert_eq!(c.wait_score(120_000), 84); // no sysvalue flag
        c.connected = true;
        assert_eq!(c.system_score(120_000), 84);
        c.has_low_id = false;
        assert_eq!(c.system_score(120_000), 84);
    }

    #[test]
    fn downloading_bonus_is_capped_at_fifteen_minutes() {
        let mut c = peer(6, 0);
        c.upload_time_ms = 0;
        // 10 minutes uploading: 30-minute bonus still applies.
        assert_eq!(c.downloading_score(600_000), 1260);
        // Just before the 15-minute boundary: still 30 minutes.
        assert_eq!(c.downloading_score(899_999), 1260);
        // At/after the boundary the bonus drops to 15 minutes and the
        // downloading score stops growing (`m_dwUploadTime` is fixed).
        assert_eq!(c.downloading_score(900_000), 630);
        assert_eq!(c.downloading_score(1_200_000), 630);
        assert_eq!(c.wait_score(1_200_000), 840); // pure waiting time
    }

    #[test]
    fn dynamic_slot_formulas_follow_emule() {
        let mut q = EmuleUploadQueue::new(scoring_config());
        assert_eq!(q.target_client_data_rate(false), 3 * 1024);
        assert_eq!(q.target_client_data_rate(true), 3 * 1024 * 3 / 4);
        for _ in 0..4 {
            q.uploading.push(peer(100 + q.uploading.len() as u64, 0));
        }
        assert_eq!(q.uploading.len(), 4);
        assert_eq!(q.target_client_data_rate(false), 4 * 1024);
        for _ in 0..30 {
            q.uploading.push(peer(200 + q.uploading.len() as u64, 0));
        }
        assert_eq!(q.target_client_data_rate(false), UPLOAD_CLIENT_MAXDATARATE);

        q.uploading.clear();
        assert_eq!(q.slot_limit(9 * 1024), MIN_UP_CLIENTS_ALLOWED);
        assert_eq!(q.slot_limit(16 * 1024), MIN_UP_CLIENTS_ALLOWED + 1);
        assert_eq!(q.slot_limit(25 * 1024), MIN_UP_CLIENTS_ALLOWED + 2);
        // Above 25 KiB/s the floor is MIN+3, but the datarate quotient wins:
        // target_min = 3/4 * 3 KiB = 2304 B/s.
        assert_eq!(q.slot_limit(26 * 1024), 26 * 1024 / (3 * 1024 * 3 / 4));
        assert!(q.slot_limit(26 * 1024) >= MIN_UP_CLIENTS_ALLOWED + 3);
        assert_eq!(q.slot_limit(1024 * 1024), (1024 * 1024) / UPLOAD_CLIENT_MAXDATARATE);

        q.uploading.clear();
        assert!(q.accept_new_client(false)); // cur_slots < 4
        for _ in 0..4 {
            q.uploading.push(peer(300 + q.uploading.len() as u64, 0));
        }
        q.datarate = 10 * 1024;
        assert!(!q.accept_new_client(false)); // datarate / target_min == 3
        assert!(q.accept_new_client(true)); // one extra slot for LowID

        q.datarate = 100 * 1024;
        assert!(q.force_new_client(true, 100_000));
        q.last_start_upload_ms = 99_000; // 1s guard and < 100 KiB/s only
        q.datarate = 50 * 1024;
        assert!(!q.force_new_client(true, 99_500));
    }

    #[test]
    fn queue_rank_is_twelve_le_bytes_with_truncated_rank() {
        let rank = QueueRank::from_rank(0x1234_5678);
        assert_eq!(rank.rank(), 0x5678);
        let bytes = rank.encode();
        assert_eq!(bytes.len(), 12);
        assert_eq!(&bytes[..2], &[0x78, 0x56]);
        assert!(bytes[2..].iter().all(|b| *b == 0));
        assert_eq!(QueueRank::decode(&bytes).unwrap(), rank);
        assert_eq!(QueueRank::from_rank(0).encode(), [0u8; 12]);

        let mut padded = bytes;
        padded[11] = 0xFF; // eMule ignores bytes 2..12
        assert_eq!(QueueRank::decode(&padded).unwrap().rank(), 0x5678);
        assert_eq!(QueueRank::decode(&bytes[..11]), Err(QueueError::BadQueueRankSize(11)));
        let mut too_long = bytes.to_vec();
        too_long.push(0);
        assert_eq!(QueueRank::decode(&too_long), Err(QueueError::BadQueueRankSize(13)));
    }

    #[test]
    fn waiting_position_uses_strict_score_comparison() {
        let mut q = queue_with_full_slots();
        q.add_client_to_queue(peer(11, 0), true, 1_000).unwrap();
        q.add_client_to_queue(peer(12, 0), true, 1_000).unwrap(); // equal score
        let mut early = peer(13, 0);
        early.credit_ratio = 2.0;
        early.use_credit_system = true;
        q.add_client_to_queue(early, true, 1_000).unwrap();

        // At 1s all scores are 0; at 11s IDs 11/12 tie and 13 leads.
        assert_eq!(q.waiting_position(11, 1_000), Ok(1));
        assert_eq!(q.waiting_position(11, 11_000), Ok(2));
        assert_eq!(q.waiting_position(12, 11_000), Ok(2));
        assert_eq!(q.waiting_position(13, 11_000), Ok(1));
        assert_eq!(q.queue_rank(13, 11_000).unwrap().rank(), 1);
        assert_eq!(q.waiting_position(99, 11_000), Err(QueueError::ClientNotWaiting(99)));
    }

    #[test]
    fn resort_is_stable_and_throttled() {
        let mut q = queue_with_full_slots(); // three pre-existing slots: 900..902
        q.add_client_to_queue(peer(21, 0), true, 1_000).unwrap();
        q.add_client_to_queue(peer(22, 0), true, 1_000).unwrap();
        q.add_client_to_queue(peer(23, 0), true, 1_000).unwrap();
        q.sort_waiting_by_score(11_000); // all equal => insertion order kept
        let ids: Vec<u64> = q.waiting().iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![21, 22, 23]);

        q.add_up_next_client(Some(21), 11_000).unwrap();
        q.add_up_next_client(Some(22), 11_000).unwrap();
        assert!(q.re_sort_upload_slots(true, 11_000));
        let order: Vec<u64> = q.uploading().iter().map(|c| c.id).collect();
        assert_eq!(order, vec![900, 901, 902, 21, 22]); // FIFO rebuild is stable
        assert_eq!(q.uploading()[3].slot_number, Some(4));
        assert_eq!(q.uploading()[4].slot_number, Some(5));
        assert!(!q.re_sort_upload_slots(false, 20_000)); // inside 10s window
        assert!(q.re_sort_upload_slots(false, 21_000));
        let order: Vec<u64> = q.uploading().iter().map(|c| c.id).collect();
        assert_eq!(order, vec![900, 901, 902, 21, 22]);

        let mut late = peer(24, 0);
        late.credit_ratio = 5.0;
        late.use_credit_system = true;
        q.add_client_to_queue(late, true, 21_000).unwrap();
        q.sort_waiting_by_score(31_000);
        assert_eq!(q.waiting()[0].id, 24);
    }

    #[test]
    fn credit_snapshot_matches_credit_entry_formula() {
        let mut credit = CreditSnapshot::new(0, 0, IdentState::NotAvailable);
        assert_eq!(credit.score_ratio(), 1.0);
        credit.downloaded = CREDIT_THRESHOLD;
        assert_eq!(credit.score_ratio(), 1.0);
        credit.downloaded = 2 * CREDIT_THRESHOLD;
        let expected = (credit.downloaded as f32 / CREDIT_THRESHOLD as f32 + 2.0).sqrt()
            .min(CREDIT_THRESHOLD as f32 / 8_598_323.0 * 2.34 + 1.0);
        assert!((credit.score_ratio() - expected).abs() < 1e-6);
        credit.downloaded = 100 * CREDIT_THRESHOLD;
        credit.uploaded = 1;
        assert!((credit.score_ratio() - 10.0).abs() < 1e-6);
        credit.ident = IdentState::BadGuy;
        assert_eq!(credit.score_ratio(), 1.0);

        let mut c = peer(25, 0);
        assert!(c.set_credit_ratio(3.0).is_ok());
        assert_eq!(c.credit_ratio, 3.0);
        assert_eq!(c.set_credit_ratio(0.5), Err(QueueError::InvalidCreditRatio(0.5)));
        assert!(matches!(
            c.set_credit_ratio(f32::NAN),
            Err(QueueError::InvalidCreditRatio(r)) if r.is_nan()
        ));
        let good = CreditSnapshot::new(2 * CREDIT_THRESHOLD, 1, IdentState::Identified);
        assert!(c.set_credit_snapshot(&good).is_ok());
        assert_eq!(c.ident, IdentState::Identified);
    }

    #[test]
    fn add_client_enforces_bans_limits_and_lowid_purge() {
        let mut q = queue_with_full_slots();
        let mut banned = peer(31, 0);
        banned.banned = true;
        assert_eq!(
            q.add_client_to_queue(banned, true, 1_000),
            Err(QueueError::BannedClient)
        );
        let mut bad = peer(32, 0);
        bad.ident = IdentState::BadGuy;
        assert_eq!(q.add_client_to_queue(bad, true, 1_000), Err(QueueError::BadGuyClient));
        assert_eq!(
            q.add_client_to_queue(peer(33, 0), true, 1_000),
            Ok(AddResult::Queued(1))
        );
        assert_eq!(
            q.add_client_to_queue(peer(33, 0), true, 2_000),
            Ok(AddResult::Duplicate)
        );

        let mut small = queue_with_full_slots();
        small.config.soft_queue_limit = 1;
        small.add_client_to_queue(peer(41, 0), true, 0).unwrap(); // average = 70
        // Refresh the five-second average cache, then reject a weaker client.
        let mut weaker = peer(42, 0);
        weaker.credit_ratio = 0.5;
        assert_eq!(small.add_client_to_queue(weaker, true, 6_000), Err(QueueError::QueueFull));
        // Friends with a slot bypass the soft limit (power-share bypass).
        let mut friend = peer(43, 0);
        friend.is_friend = true;
        friend.friend_slot = true;
        assert!(small.add_client_to_queue(friend, true, 6_000).is_ok());

        let mut stale = queue_with_full_slots();
        stale.add_client_to_queue(peer(51, 0), true, 0).unwrap();
        assert_eq!(stale.purge_stale_waiting(MAX_PURGEQUEUETIME_MS - 1), 0);
        assert_eq!(stale.purge_stale_waiting(MAX_PURGEQUEUETIME_MS), 1);
    }
}
