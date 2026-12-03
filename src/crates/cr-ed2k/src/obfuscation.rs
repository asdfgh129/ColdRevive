//! eD2k TCP/UDP obfuscation (eMule 0.60d "Basic Obfuscated Handshake"), 1:1 wire logic.
//!
//! # Source baseline (read-only, `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! | file | functions / data used |
//! | --- | --- |
//! | `EncryptedStreamSocket.cpp` | `SetConnectionEncryption`, `StartNegotiation`, `Negotiate`, `SendNegotiatingData`, `CryptPrepareSendData`, `Receive`, `GetSemiRandomNotProtocolMarker`, `dh768_p`, `MAGICVALUE_REQUESTER/SERVER/SYNC`, `DHAGREEMENT_A_BITS` |
//! | `EncryptedStreamSocket.h` | `EStreamCryptState`, `ENegotiatingState`, `EEncryptionMethods`, `ERR_WRONGHEADER/TOOBIG/ENCRYPTION/ENCRYPTION_NOTALLOWED` |
//! | `EncryptedDatagramSocket.cpp` | `DecryptReceivedClient`, `EncryptSendClient`, `DecryptReceivedServer`, `EncryptSendServer`, `EncryptOverheadSize`, `Crypt_Header_Struct`, `CRYPT_HEADER_PADDING=0`, `MAGICVALUE_UDP*` |
//! | `OtherFunctions.cpp` / `.h` | `RC4CreateKey(pachKeyData,nLen,key,bSkipDiscard)` and `RC4Crypt`; `bSkipDiscard=false` discards 1024 keystream bytes (TCP), `true` skips the discard (UDP) |
//! | `ServerConnect.cpp` | `TryAnotherConnectionRequest` (obfuscated ports first, then cleartext ports), `dwCryptFlags` from `IsClientCryptLayerSupported/Requested/Required`, reconnect without obfuscation on failed crypt connection unless required |
//! | `ServerSocket.cpp` | `ConnectTo`: `bEncrypt = !bNoCrypt && IsServerCryptLayerTCPRequested() && (SupportsObfuscationTCP() || !TriedCrypt())`; obfuscation TCP port falls back to the normal port |
//! | `Server.cpp` | `ST_TCPPORTOBFUSCATION` / `ST_UDPPORTOBFUSCATION` tag parsing |
//! | `Opcodes.h` | `SRVCAP_SUPPORTCRYPT=0x0200`, `SRVCAP_REQUESTCRYPT=0x0400`, `SRVCAP_REQUIRECRYPT=0x0800`, `ST_TCPPORTOBFUSCATION=0x97`, `ST_UDPPORTOBFUSCATION=0x98`, `OP_*` protocol markers |
//!
//! # Wire grammar (the exact `1:1` part)
//!
//! Marker / key part / sync:
//! - TCP client A -> B: `<semi-random marker 1 [CLEAR]><randomKeyPart 4 [CLEAR]><MAGICVALUE_SYNC 4 [RC4]><methodsSupported 1 [RC4]><methodPreferred 1 [RC4]><paddingLen 1 [RC4]><padding [RC4]>`.
//!   `MAGICVALUE_SYNC = 0x835E6FC4`, `ENM_OBFUSCATION = 0`. The marker is any byte except
//!   `OP_EDONKEYPROT(0xE3)/OP_PACKEDPROT(0xD4)/OP_EMULEPROT(0xC5)` (32 retries, then `0x01`).
//! - TCP B -> A: `<MAGICVALUE_SYNC 4 [RC4]><methodSelected 1 [RC4]><paddingLen 1 [RC4]><padding [RC4]>`.
//! - TCP client -> server: `<marker 1 [CLEAR]><g^a 96 [CLEAR]><paddingLen 1 [CLEAR]><padding [CLEAR]>`;
//!   server -> client `<g^b 96 [CLEAR]><MAGICVALUE_SYNC 4 [RC4]><methodsSupported 1 [RC4]><methodPreferred 1 [RC4]><paddingLen 1 [RC4]><padding [RC4]>`;
//!   client's final `<MAGICVALUE_SYNC 4 [RC4]><methodSelected 1 [RC4]><paddingLen 1 [RC4]><padding [RC4]>`
//!   is delayed (`ONS_BASIC_SERVER_DELAYEDSENDING`) and piggybacked on the first payload frame.
//!
//! MD5 key derivation (all little-endian for integers, exactly `PokeUInt32/PokeUInt16`):
//! - client A send / client B receive: `MD5(userHashB[16] || 34 || randomKeyPartA[4])`;
//! - client A receive / client B send: `MD5(userHashB[16] || 203 || randomKeyPartA[4])`;
//! - client<->server: `MD5(S[96] || 34)` = client send / server receive, `MD5(S[96] || 203)` = client receive / server send.
//! - eD2k UDP client: `MD5(userHashB[16] || IP[4] || 91 || randomKeyPart[2])`;
//! - UDP client->server: `MD5(baseKey[4] || 0x6B || randomKeyPart[2])`;
//! - UDP server->client: `MD5(baseKey[4] || 0xA5 || randomKeyPart[2])`.
//! TCP keys discard the first 1024 RC4 keystream bytes; UDP keys do not.
//!
//! 768-bit DH (documented, **not** closed): eMule uses `g=2`, `p=dh768_p` (96 bytes), `|a|=|b|=128 bits`,
//! `S = (g^b)^a mod p = (g^a)^b mod p`. This module is pure `std` and does **not** implement modular
//! exponentiation / random private-key generation. Instead `S` (the 96-byte encoded shared secret) and the
//! public `g^a`/`g^b` values are injected by the caller. **DH keygen is therefore NOT 1:1 and NOT closed**;
//! only the key derivation that consumes `S` and the surrounding frames are faithful.
//!
//! Method / padding: only `ENM_OBFUSCATION = 0` is supported. TCP padding is 1 byte of length plus that
//! many random bytes (eMule caps at 16 by preference, logs but does not reject larger values). UDP
//! `CRYPT_HEADER_PADDING = 0` in 0.60d, so the normal UDP overhead is 8 bytes; `byPadding[0] & 0x0F`
//! is honoured on receive.
//!
//! Fallback order (server): advertise `SRVCAP_*` flags at login; try obfuscated TCP port
//! (`ST_TCPPORTOBFUSCATION`, else normal port) when crypt is requested; on a failed crypt connection
//! retry once on the normal port unless crypt is `REQUIRECRYPT`; after all obfuscated servers are
//! exhausted try every server on its normal port unless required; otherwise start the retry timer.
//! UDP uses `ST_UDPPORTOBFUSCATION` then the normal UDP port.
//!
//! UDP three candidates (`DecryptReceivedClient`, marker bits are only hints):
//! `byCurrentTry = (marker & 1) ? 1 : (marker & 2)`, then `(try+1)%3` up to 3 rounds (1 round when KAD
//! is unavailable): `0` = KAD node-ID key `MD5(nodeID[16]||rnd[2])`, `1` = eD2k userhash key
//! `MD5(userHash[16]||IP[4]||91||rnd[2])`, `2` = KAD receiver key `MD5(recvVerifyKey[4]||rnd[2])`.
//! Successful candidate must yield `MAGICVALUE_UDP_SYNC_CLIENT = 0x395F2EC1`.
//! **KAD candidates are KAD UDP, not eD2k TCP obfuscation**; they are tagged [`UdpKeyKind`] and never
//! feed the TCP state machine. `MAGICVALUE_UDP_SYNC_SERVER = 0x13EF24D5` is used only for UDP
//! client<->server packets.
//!
//! Crypto helpers `md5` / `Rc4Key` are inlined (byte-for-byte equivalent to `crate::kad::md5` /
//! `crate::kad::Rc4`, with eMule's 1024-byte discard added) so this file can also be compiled
//! standalone with `rustc --test` as required by P0-05.

use std::fmt;

// ---------------------------------------------------------------------------
// Constants pinned from eMule 0.60d
// ---------------------------------------------------------------------------

/// `MAGICVALUE_SYNC` (EncryptedStreamSocket.cpp:98) — sync value inside the TCP handshake.
pub const MAGICVALUE_SYNC: u32 = 0x835E_6FC4;
/// `MAGICVALUE_REQUESTER` (EncryptedStreamSocket.cpp:96) — requester-send / server-receive key tag.
pub const MAGICVALUE_REQUESTER: u8 = 34;
/// `MAGICVALUE_SERVER` (EncryptedStreamSocket.cpp:97) — server-send / requester-receive key tag.
pub const MAGICVALUE_SERVER: u8 = 203;
/// `MAGICVALUE_UDP` (EncryptedDatagramSocket.cpp:141).
pub const MAGICVALUE_UDP: u8 = 91;
/// `MAGICVALUE_UDP_SYNC_CLIENT` (EncryptedDatagramSocket.cpp:142).
pub const MAGICVALUE_UDP_SYNC_CLIENT: u32 = 0x395F_2EC1;
/// `MAGICVALUE_UDP_SYNC_SERVER` (EncryptedDatagramSocket.cpp:143).
pub const MAGICVALUE_UDP_SYNC_SERVER: u32 = 0x13EF_24D5;
/// `MAGICVALUE_UDP_SERVERCLIENT` (EncryptedDatagramSocket.cpp:144).
pub const MAGICVALUE_UDP_SERVERCLIENT: u8 = 0xA5;
/// `MAGICVALUE_UDP_CLIENTSERVER` (EncryptedDatagramSocket.cpp:145).
pub const MAGICVALUE_UDP_CLIENTSERVER: u8 = 0x6B;
/// `ENM_OBFUSCATION` (EncryptedStreamSocket.h:67-70).
pub const ENM_OBFUSCATION: u8 = 0;
/// `ERR_WRONGHEADER` (EncryptedStreamSocket.h:30).
pub const ERR_WRONGHEADER: u8 = 0x01;
/// `ERR_TOOBIG` (EncryptedStreamSocket.h:31).
pub const ERR_TOOBIG: u8 = 0x02;
/// `ERR_ENCRYPTION` (EncryptedStreamSocket.h:32).
pub const ERR_ENCRYPTION: u8 = 0x03;
/// `ERR_ENCRYPTION_NOTALLOWED` (EncryptedStreamSocket.h:33).
pub const ERR_ENCRYPTION_NOTALLOWED: u8 = 0x04;
/// `SRVCAP_SUPPORTCRYPT` (Opcodes.h:528).
pub const SRVCAP_SUPPORTCRYPT: u32 = 0x0200;
/// `SRVCAP_REQUESTCRYPT` (Opcodes.h:529).
pub const SRVCAP_REQUESTCRYPT: u32 = 0x0400;
/// `SRVCAP_REQUIRECRYPT` (Opcodes.h:530).
pub const SRVCAP_REQUIRECRYPT: u32 = 0x0800;
/// `ST_TCPPORTOBFUSCATION` (Opcodes.h:318).
pub const ST_TCPPORTOBFUSCATION: u8 = 0x97;
/// `ST_UDPPORTOBFUSCATION` (Opcodes.h:319).
pub const ST_UDPPORTOBFUSCATION: u8 = 0x98;
/// `OP_EDONKEYPROT` / `OP_EDONKEYHEADER` (Opcodes.h:135,138).
pub const OP_EDONKEYPROT: u8 = 0xE3;
/// `OP_PACKEDPROT` (Opcodes.h:139).
pub const OP_PACKEDPROT: u8 = 0xD4;
/// `OP_EMULEPROT` (Opcodes.h:140).
pub const OP_EMULEPROT: u8 = 0xC5;
/// `OP_KADEMLIAHEADER` (Opcodes.h:136).
pub const OP_KADEMLIAHEADER: u8 = 0xE4;
/// `OP_KADEMLIAPACKEDPROT` (Opcodes.h:137).
pub const OP_KADEMLIAPACKEDPROT: u8 = 0xE5;
/// `OP_UDPRESERVEDPROT1` (Opcodes.h:141).
pub const OP_UDPRESERVEDPROT1: u8 = 0xA3;
/// `OP_UDPRESERVEDPROT2` (Opcodes.h:142).
pub const OP_UDPRESERVEDPROT2: u8 = 0xB2;
/// `DHAGREEMENT_A_BITS` (EncryptedStreamSocket.cpp:99).
pub const DHAGREEMENT_A_BITS: usize = 128;
/// `PRIMESIZE_BYTES` (EncryptedStreamSocket.cpp:101).
pub const PRIMESIZE_BYTES: usize = 96;
/// `dh768_p` (EncryptedStreamSocket.cpp:102-111), big-endian, `g = 2`.
pub const DH_P: [u8; PRIMESIZE_BYTES] = [
    0xF2, 0xBF, 0x52, 0xC5, 0x5F, 0x58, 0x7A, 0xDD, 0x53, 0x71, 0xA9, 0x36, 0xE8, 0x86, 0xEB, 0x3C,
    0x62, 0x17, 0xA3, 0x3E, 0xC3, 0x4C, 0xB4, 0x0D, 0xC7, 0x3A, 0x41, 0xA6, 0x43, 0xAF, 0xFC, 0xE7,
    0x21, 0xFC, 0x28, 0x63, 0x66, 0x53, 0x5B, 0xDB, 0xCE, 0x25, 0x9F, 0x22, 0x86, 0xDA, 0x4A, 0x91,
    0xB2, 0x07, 0xCB, 0xAA, 0x52, 0x55, 0xD4, 0xF6, 0x1C, 0xCE, 0xAE, 0xD4, 0x5A, 0xD5, 0xE0, 0x74,
    0x7D, 0xF7, 0x78, 0x18, 0x28, 0x10, 0x5F, 0x34, 0x0F, 0x76, 0x23, 0x87, 0xF8, 0x8B, 0x28, 0x91,
    0x42, 0xFB, 0x42, 0x68, 0x8F, 0x05, 0x15, 0x0F, 0x54, 0x8B, 0x5F, 0x43, 0x6A, 0xF7, 0x0D, 0xF3,
];
/// `CRYPT_HEADER_SIZE` (EncryptedDatagramSocket.cpp:138) with `CRYPT_HEADER_PADDING = 0`.
pub const CRYPT_HEADER_SIZE: usize = 8;
/// `CRYPT_HEADER_KAD` (EncryptedDatagramSocket.cpp:137): header including both verify keys.
pub const CRYPT_HEADER_KAD: usize = 16;

/// Protocol marker bytes rejected by `GetSemiRandomNotProtocolMarker`.
pub const PROTOCOL_MARKERS: [u8; 3] = [OP_EDONKEYPROT, OP_PACKEDPROT, OP_EMULEPROT];
/// Marker bytes rejected by `EncryptSendClient` (KAD UDP marker bits excluded).
pub const UDP_CLIENT_DISALLOWED_MARKERS: [u8; 6] = [
    OP_EMULEPROT,
    OP_KADEMLIAPACKEDPROT,
    OP_KADEMLIAHEADER,
    OP_UDPRESERVEDPROT1,
    OP_UDPRESERVEDPROT2,
    OP_PACKEDPROT,
];

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// All fallible operations in this module report through this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObfuscationError {
    /// Frame shorter than its mandatory fields.
    TooShort,
    /// `MAGICVALUE_SYNC` / `MAGICVALUE_UDP_SYNC_*` mismatch.
    BadMagic,
    /// Peer selected an encryption method other than `ENM_OBFUSCATION`.
    UnsupportedMethod,
    /// Padding length larger than the received frame.
    InvalidPadding,
    /// Datagram is a plain protocol packet (pass through unchanged in eMule).
    NotObfuscated,
    /// Operation is illegal in the current negotiation state.
    InvalidState,
    /// A required key/parameter was not supplied.
    MissingKey,
    /// A port needed for the requested connection was not advertised.
    MissingPort,
}

impl fmt::Display for ObfuscationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::TooShort => "obfuscation frame too short",
            Self::BadMagic => "obfuscation sync magic mismatch",
            Self::UnsupportedMethod => "unsupported encryption method",
            Self::InvalidPadding => "obfuscation padding exceeds frame",
            Self::NotObfuscated => "datagram is not obfuscated",
            Self::InvalidState => "operation invalid in current negotiation state",
            Self::MissingKey => "required obfuscation key not supplied",
            Self::MissingPort => "no usable server port advertised",
        };
        f.write_str(text)
    }
}

impl std::error::Error for ObfuscationError {}

/// Result alias used by every public operation here.
pub type Result<T> = std::result::Result<T, ObfuscationError>;

// ---------------------------------------------------------------------------
// Crypto primitives (self-contained; identical to crate::kad's audited helpers)
// ---------------------------------------------------------------------------

/// RFC 1321 MD5, byte-identical to `crate::kad::md5`.
fn md5(message: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
        14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
        21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76a_a478, 0xe8c7_b756, 0x2420_70db, 0xc1bd_ceee, 0xf57c_0faf, 0x4787_c62a, 0xa830_4613,
        0xfd46_9501, 0x6980_98d8, 0x8b44_f7af, 0xffff_5bb1, 0x895c_d7be, 0x6b90_1122, 0xfd98_7193,
        0xa679_438e, 0x49b4_0821, 0xf61e_2562, 0xc040_b340, 0x265e_5a51, 0xe9b6_c7aa, 0xd62f_105d,
        0x0244_1453, 0xd8a1_e681, 0xe7d3_fbc8, 0x21e1_cde6, 0xc337_07d6, 0xf4d5_0d87, 0x455a_14ed,
        0xa9e3_e905, 0xfcef_a3f8, 0x676f_02d9, 0x8d2a_4c8a, 0xfffa_3942, 0x8771_f681, 0x6d9d_6122,
        0xfde5_380c, 0xa4be_ea44, 0x4bde_cfa9, 0xf6bb_4b60, 0xbebf_bc70, 0x289b_7ec6, 0xeaa1_27fa,
        0xd4ef_3085, 0x0488_1d05, 0xd9d4_d039, 0xe6db_99e5, 0x1fa2_7cf8, 0xc4ac_5665, 0xf429_2244,
        0x432a_ff97, 0xab94_23a7, 0xfc93_a039, 0x655b_59c3, 0x8f0c_cc92, 0xffef_f47d, 0x8584_5dd1,
        0x6fa8_7e4f, 0xfe2c_e6e0, 0xa301_4314, 0x4e08_11a1, 0xf753_7e82, 0xbd3a_f235, 0x2ad7_d2bb,
        0xeb86_d391,
    ];
    let mut h = [0x6745_2301u32, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476];
    let mut msg = message.to_vec();
    let bit_len = (message.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 16];
        for (i, word) in w.iter_mut().enumerate() {
            *word = u32::from_le_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (h[0], h[1], h[2], h[3]);
        for i in 0..64 {
            let f = match i {
                0..=15 => (b & c) | ((!b) & d),
                16..=31 => (d & b) | ((!d) & c),
                32..=47 => b ^ c ^ d,
                _ => c ^ (b | !d),
            };
            let g = match i {
                0..=15 => i,
                16..=31 => (5 * i + 1) % 16,
                32..=47 => (3 * i + 5) % 16,
                _ => (7 * i) % 16,
            };
            let f = f
                .wrapping_add(a)
                .wrapping_add(K[i])
                .wrapping_add(w[g])
                .rotate_left(S[i]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

/// RC4 key state matching `RC4_Key_Struct` and `RC4Crypt` in `OtherFunctions.cpp`.
///
/// eMule's `RC4CreateKey(key, len, state, bSkipDiscard)` discards 1024 keystream bytes when
/// `bSkipDiscard == false` (TCP) and keeps all bytes when `true` (UDP). `new`'s second argument is
/// named after what it does rather than eMule's inverted flag: `discard_first_1024 = true`
/// corresponds to `bSkipDiscard = false`.
#[derive(Clone)]
pub struct Rc4Key {
    i: u8,
    j: u8,
    s: [u8; 256],
}

impl Rc4Key {
    /// Create a key; when `discard_first_1024` is set, run 1024 PRGA rounds first.
    pub fn new(key: &[u8], discard_first_1024: bool) -> Self {
        debug_assert!(!key.is_empty());
        let mut s = [0u8; 256];
        for (n, byte) in s.iter_mut().enumerate() {
            *byte = n as u8;
        }
        let mut j = 0u16;
        for n in 0..256 {
            j = (j + s[n] as u16 + key[n % key.len()] as u16) & 0xFF;
            s.swap(n, j as usize);
        }
        let mut state = Self { i: 0, j: 0, s };
        if discard_first_1024 {
            state.discard(1024);
        }
        state
    }

    /// TCP key: `RC4CreateKey(md5, 16, NULL)` — 1024 bytes discarded.
    pub fn tcp(key: &[u8; 16]) -> Self {
        Self::new(key, true)
    }

    /// UDP key: `RC4CreateKey(md5, 16, &key, true)` — no discard.
    pub fn udp(key: &[u8; 16]) -> Self {
        Self::new(key, false)
    }

    /// Advance the keystream by `n` bytes without producing output (`RC4Crypt(NULL, n, key)`).
    pub fn discard(&mut self, n: usize) {
        let mut scratch = [0u8; 64];
        let mut left = n;
        while left > 0 {
            let take = left.min(scratch.len());
            self.crypt(&mut scratch[..take]);
            left -= take;
        }
    }

    /// In-place XOR with the keystream, preserving stream position across calls.
    pub fn crypt(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            self.i = self.i.wrapping_add(1);
            self.j = self.j.wrapping_add(self.s[self.i as usize]);
            self.s.swap(self.i as usize, self.j as usize);
            let k = self.s[(self.s[self.i as usize] as usize + self.s[self.j as usize] as usize) & 0xFF];
            *byte ^= k;
        }
    }
}

// ---------------------------------------------------------------------------
// MD5 key derivation (all integers little-endian, as `PokeUInt32/PokeUInt16`)
// ---------------------------------------------------------------------------

/// Client A send / client B receive: `MD5(userHashB[16] || 34 || rndA[4])`.
pub fn client_tcp_send_key(user_hash_b: &[u8; 16], random_key_part_a: u32) -> [u8; 16] {
    let mut data = Vec::with_capacity(21);
    data.extend_from_slice(user_hash_b);
    data.push(MAGICVALUE_REQUESTER);
    data.extend_from_slice(&random_key_part_a.to_le_bytes());
    md5(&data)
}

/// Client A receive / client B send: `MD5(userHashB[16] || 203 || rndA[4])`.
pub fn client_tcp_receive_key(user_hash_b: &[u8; 16], random_key_part_a: u32) -> [u8; 16] {
    let mut data = Vec::with_capacity(21);
    data.extend_from_slice(user_hash_b);
    data.push(MAGICVALUE_SERVER);
    data.extend_from_slice(&random_key_part_a.to_le_bytes());
    md5(&data)
}

/// `MD5(S[96] || 34)` — client send / server receive for the server handshake.
pub fn server_tcp_send_key(shared_secret: &[u8; PRIMESIZE_BYTES]) -> [u8; 16] {
    let mut data = [0u8; PRIMESIZE_BYTES + 1];
    data[..PRIMESIZE_BYTES].copy_from_slice(shared_secret);
    data[PRIMESIZE_BYTES] = MAGICVALUE_REQUESTER;
    md5(&data)
}

/// `MD5(S[96] || 203)` — client receive / server send for the server handshake.
pub fn server_tcp_receive_key(shared_secret: &[u8; PRIMESIZE_BYTES]) -> [u8; 16] {
    let mut data = [0u8; PRIMESIZE_BYTES + 1];
    data[..PRIMESIZE_BYTES].copy_from_slice(shared_secret);
    data[PRIMESIZE_BYTES] = MAGICVALUE_SERVER;
    md5(&data)
}

/// eD2k client UDP key: `MD5(userHashB[16] || IP[4] || 91 || rnd[2])`.
pub fn udp_ed2k_key(user_hash_b: &[u8; 16], public_ip: u32, random_key_part: u16) -> [u8; 16] {
    let mut data = Vec::with_capacity(23);
    data.extend_from_slice(user_hash_b);
    data.extend_from_slice(&public_ip.to_le_bytes());
    data.push(MAGICVALUE_UDP);
    data.extend_from_slice(&random_key_part.to_le_bytes());
    md5(&data)
}

/// UDP client->server key: `MD5(baseKey[4] || 0x6B || rnd[2])`.
pub fn udp_client_to_server_key(base_key: u32, random_key_part: u16) -> [u8; 16] {
    let mut data = Vec::with_capacity(7);
    data.extend_from_slice(&base_key.to_le_bytes());
    data.push(MAGICVALUE_UDP_CLIENTSERVER);
    data.extend_from_slice(&random_key_part.to_le_bytes());
    md5(&data)
}

/// UDP server->client key: `MD5(baseKey[4] || 0xA5 || rnd[2])`.
pub fn udp_server_to_client_key(base_key: u32, random_key_part: u16) -> [u8; 16] {
    let mut data = Vec::with_capacity(7);
    data.extend_from_slice(&base_key.to_le_bytes());
    data.push(MAGICVALUE_UDP_SERVERCLIENT);
    data.extend_from_slice(&random_key_part.to_le_bytes());
    md5(&data)
}

/// KAD candidate 0 key: `MD5(nodeID[16] || rnd[2])` — KAD UDP only, never TCP.
pub fn udp_kad_node_id_key(node_id: &[u8; 16], random_key_part: u16) -> [u8; 16] {
    let mut data = Vec::with_capacity(18);
    data.extend_from_slice(node_id);
    data.extend_from_slice(&random_key_part.to_le_bytes());
    md5(&data)
}

/// KAD candidate 2 key: `MD5(receiverVerifyKey[4] || rnd[2])` — KAD UDP only, never TCP.
pub fn udp_kad_receiver_key(receiver_verify_key: u32, random_key_part: u16) -> [u8; 16] {
    let mut data = Vec::with_capacity(6);
    data.extend_from_slice(&receiver_verify_key.to_le_bytes());
    data.extend_from_slice(&random_key_part.to_le_bytes());
    md5(&data)
}

// ---------------------------------------------------------------------------
// Marker selection
// ---------------------------------------------------------------------------

/// `GetSemiRandomNotProtocolMarker` / `EncryptSendClient` / `EncryptSendServer` marker check.
pub fn is_protocol_marker(byte: u8) -> bool {
    PROTOCOL_MARKERS.contains(&byte)
}

/// TCP marker: 32 attempts, never a protocol byte, fallback `0x01`.
pub fn pick_tcp_marker(mut next: impl FnMut() -> u8) -> u8 {
    for _ in 0..32 {
        let byte = next();
        if !is_protocol_marker(byte) {
            return byte;
        }
    }
    0x01
}

/// eD2k UDP client marker: low bit set (`ed2k bit`), never one of the six reserved values.
pub fn is_udp_client_disallowed_marker(byte: u8) -> bool {
    UDP_CLIENT_DISALLOWED_MARKERS.contains(&byte)
}

/// Marker generator for `EncryptSendClient` (32 attempts, `reckey_marker` is 0 or 2 for KAD).
pub fn pick_udp_client_marker(mut next: impl FnMut() -> u8, kad: bool, reckey_marker: u8) -> u8 {
    for _ in 0..32 {
        let mut byte = next();
        if kad {
            byte &= !3;
            byte |= reckey_marker & 3;
        } else {
            byte |= 1;
        }
        if !is_udp_client_disallowed_marker(byte) {
            return byte;
        }
    }
    if kad {
        reckey_marker & 3
    } else {
        1
    }
}

/// Marker generator for `EncryptSendServer` (8 attempts, never `OP_EDONKEYPROT`).
pub fn pick_udp_server_marker(mut next: impl FnMut() -> u8) -> u8 {
    for _ in 0..8 {
        let byte = next();
        if byte != OP_EDONKEYPROT {
            return byte;
        }
    }
    0x01
}

// ---------------------------------------------------------------------------
// TCP handshake frames
// ---------------------------------------------------------------------------

/// The encrypted tail shared by client A's hello and the server's hello:
/// `<magic 4><methodsSupported 1><methodPreferred 1><paddingLen 1><padding>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodsFrame {
    pub magic: u32,
    pub methods_supported: u8,
    pub method_preferred: u8,
    pub padding: Vec<u8>,
}

impl MethodsFrame {
    /// Serialize and encrypt from byte 0 with the ongoing send RC4 stream.
    pub fn to_wire(&self, send: &mut Rc4Key) -> Result<Vec<u8>> {
        if self.padding.len() > u8::MAX as usize {
            return Err(ObfuscationError::InvalidPadding);
        }
        let mut out = Vec::with_capacity(7 + self.padding.len());
        out.extend_from_slice(&self.magic.to_le_bytes());
        out.push(self.methods_supported);
        out.push(self.method_preferred);
        out.push(self.padding.len() as u8);
        out.extend_from_slice(&self.padding);
        send.crypt(&mut out);
        Ok(out)
    }

    /// Decrypt from byte 0 with the ongoing receive RC4 stream and parse.
    pub fn from_wire(wire: &[u8], recv: &mut Rc4Key) -> Result<Self> {
        if wire.len() < 7 {
            return Err(ObfuscationError::TooShort);
        }
        let mut plain = wire.to_vec();
        recv.crypt(&mut plain);
        let magic = u32::from_le_bytes([plain[0], plain[1], plain[2], plain[3]]);
        if magic != MAGICVALUE_SYNC {
            return Err(ObfuscationError::BadMagic);
        }
        let padding_len = plain[6] as usize;
        if plain.len() < 7 + padding_len {
            return Err(ObfuscationError::InvalidPadding);
        }
        Ok(Self {
            magic,
            methods_supported: plain[4],
            method_preferred: plain[5],
            padding: plain[7..7 + padding_len].to_vec(),
        })
    }
}

/// Client A -> B hello: 5 clear bytes then the encrypted [`MethodsFrame`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientHelloFrame {
    pub marker: u8,
    pub random_key_part: u32,
    pub methods: MethodsFrame,
}

impl ClientHelloFrame {
    /// `SendNegotiatingData(..., nStartCryptFromByte = 5)`: first five bytes stay clear.
    pub fn to_wire(&self, send: &mut Rc4Key) -> Result<Vec<u8>> {
        if is_protocol_marker(self.marker) {
            return Err(ObfuscationError::InvalidState);
        }
        let mut out = Vec::with_capacity(5);
        out.push(self.marker);
        out.extend_from_slice(&self.random_key_part.to_le_bytes());
        out.extend_from_slice(&self.methods.to_wire(send)?);
        Ok(out)
    }

    /// Incoming parse: derive the receive key from the clear random key part first.
    pub fn from_wire(wire: &[u8], recv: &mut Rc4Key) -> Result<Self> {
        if wire.len() < 5 {
            return Err(ObfuscationError::TooShort);
        }
        let marker = wire[0];
        if is_protocol_marker(marker) {
            return Err(ObfuscationError::NotObfuscated);
        }
        let random_key_part = u32::from_le_bytes([wire[1], wire[2], wire[3], wire[4]]);
        let methods = MethodsFrame::from_wire(&wire[5..], recv)?;
        Ok(Self {
            marker,
            random_key_part,
            methods,
        })
    }
}

/// Final answer frame: `<magic 4><methodSelected 1><paddingLen 1><padding>` (all encrypted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncResponseFrame {
    pub magic: u32,
    pub method: u8,
    pub padding: Vec<u8>,
}

impl SyncResponseFrame {
    /// Serialize and encrypt from byte 0.
    pub fn to_wire(&self, send: &mut Rc4Key) -> Result<Vec<u8>> {
        if self.padding.len() > u8::MAX as usize {
            return Err(ObfuscationError::InvalidPadding);
        }
        let mut out = Vec::with_capacity(6 + self.padding.len());
        out.extend_from_slice(&self.magic.to_le_bytes());
        out.push(self.method);
        out.push(self.padding.len() as u8);
        out.extend_from_slice(&self.padding);
        send.crypt(&mut out);
        Ok(out)
    }

    /// Decrypt and parse; the caller decides whether `method` must equal `ENM_OBFUSCATION`.
    pub fn from_wire(wire: &[u8], recv: &mut Rc4Key) -> Result<Self> {
        if wire.len() < 6 {
            return Err(ObfuscationError::TooShort);
        }
        let mut plain = wire.to_vec();
        recv.crypt(&mut plain);
        let magic = u32::from_le_bytes([plain[0], plain[1], plain[2], plain[3]]);
        if magic != MAGICVALUE_SYNC {
            return Err(ObfuscationError::BadMagic);
        }
        let padding_len = plain[5] as usize;
        if plain.len() < 6 + padding_len {
            return Err(ObfuscationError::InvalidPadding);
        }
        Ok(Self {
            magic,
            method: plain[4],
            padding: plain[6..6 + padding_len].to_vec(),
        })
    }
}

/// Server-side hello prefix: `<marker 1><g^x 96><paddingLen 1><padding>` (all clear).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerDhHelloFrame {
    pub marker: u8,
    pub g_x: [u8; PRIMESIZE_BYTES],
    pub padding: Vec<u8>,
}

impl ServerDhHelloFrame {
    /// Serialize without encryption (`nStartCryptFromByte == nBufLen` in `StartNegotiation`).
    pub fn to_wire(&self) -> Result<Vec<u8>> {
        if is_protocol_marker(self.marker) || self.padding.len() > u8::MAX as usize {
            return Err(ObfuscationError::InvalidState);
        }
        let mut out = Vec::with_capacity(98 + self.padding.len());
        out.push(self.marker);
        out.extend_from_slice(&self.g_x);
        out.push(self.padding.len() as u8);
        out.extend_from_slice(&self.padding);
        Ok(out)
    }

    /// Parse the clear 96-byte DH public value from the peer.
    pub fn from_wire(wire: &[u8]) -> Result<Self> {
        if wire.len() < 97 {
            return Err(ObfuscationError::TooShort);
        }
        let marker = wire[0];
        if is_protocol_marker(marker) {
            return Err(ObfuscationError::NotObfuscated);
        }
        let mut g_x = [0u8; PRIMESIZE_BYTES];
        g_x.copy_from_slice(&wire[1..1 + PRIMESIZE_BYTES]);
        let padding_len = wire[97] as usize;
        if wire.len() < 98 + padding_len {
            return Err(ObfuscationError::InvalidPadding);
        }
        Ok(Self {
            marker,
            g_x,
            padding: wire[98..98 + padding_len].to_vec(),
        })
    }
}

// ---------------------------------------------------------------------------
// TCP stream state machine
// ---------------------------------------------------------------------------

/// `EStreamCryptState`-aligned role of the local endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamRole {
    /// Outgoing client<->client connection (`ECS_PENDING`, `SetConnectionEncryption` with target hash).
    ClientAOutgoing,
    /// Incoming client<->client connection (`ECS_UNKNOWN` then `ONS_BASIC_CLIENTA_RANDOMPART`).
    ClientBIncoming,
    /// Outgoing client<->server connection (`ECS_PENDING_SERVER`).
    ClientToServer,
    /// Incoming server-side connection (mirror of the client's server handshake).
    ServerIncoming,
}

/// Mirrors `ENegotiatingState` in `EncryptedStreamSocket.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NegotiatingState {
    Pending,
    AwaitingRandomPart,
    AwaitingDhAnswer,
    AwaitingDhPadding,
    AwaitingHelloMagic,
    AwaitingHelloTags,
    AwaitingHelloPadding,
    AwaitingResponseMagic,
    AwaitingResponseTags,
    AwaitingResponsePadding,
    ServerDelayedSending,
    Complete,
    Failed,
}

/// Output of [`TcpStreamCipher::push`]: frames to send, decrypted payload, and new state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushOutcome {
    /// A handshake answer that must be sent to the peer (already encrypted).
    pub response: Option<Vec<u8>>,
    /// Plaintext payload (non-empty only once the handshake is complete).
    pub payload: Vec<u8>,
    pub state: NegotiatingState,
}

impl PushOutcome {
    /// True when the obfuscation handshake has finished.
    pub fn is_complete(&self) -> bool {
        self.state == NegotiatingState::Complete
    }
}

/// Injected 768-bit DH inputs. **DH keygen is not implemented** (see module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DhInjection {
    /// The local public value `g^a` (client) or `g^b` (server), 96 bytes.
    pub local_public: [u8; PRIMESIZE_BYTES],
    /// The encoded shared secret `S = g^(ab) mod p`, 96 bytes, used for MD5 key derivation.
    pub shared_secret: [u8; PRIMESIZE_BYTES],
}

/// Pure wire-side state machine for one eD2k TCP connection.
///
/// Socket I/O is deliberately left to the caller. RC4 stream position is kept across frames so
/// post-handshake `prepare_send`/`push` behave like `CryptPrepareSendData`/`Receive(ECS_ENCRYPTING)`.
pub struct TcpStreamCipher {
    role: StreamRole,
    state: NegotiatingState,
    send: Option<Rc4Key>,
    recv: Option<Rc4Key>,
    user_hash: Option<[u8; 16]>,
    random_key_part: Option<u32>,
    dh: Option<DhInjection>,
    local_public: Option<[u8; PRIMESIZE_BYTES]>,
    hello_marker: u8,
    hello_padding: Vec<u8>,
    response_padding: Vec<u8>,
    pending: Vec<u8>,
    pad_len: usize,
    method: u8,
    delayed_response: Option<Vec<u8>>,
}

impl TcpStreamCipher {
    /// Client A: outgoing client<->client connection with the target's user hash.
    pub fn client_outgoing(
        user_hash_b: [u8; 16],
        random_key_part_a: u32,
        marker: u8,
        hello_padding: Vec<u8>,
        response_padding: Vec<u8>,
    ) -> Result<Self> {
        let send_key = client_tcp_send_key(&user_hash_b, random_key_part_a);
        let recv_key = client_tcp_receive_key(&user_hash_b, random_key_part_a);
        Ok(Self {
            role: StreamRole::ClientAOutgoing,
            state: NegotiatingState::Pending,
            send: Some(Rc4Key::tcp(&send_key)),
            recv: Some(Rc4Key::tcp(&recv_key)),
            user_hash: Some(user_hash_b),
            random_key_part: Some(random_key_part_a),
            dh: None,
            local_public: None,
            hello_marker: marker,
            hello_padding: hello_padding,
            response_padding: response_padding,
            pending: Vec::new(),
            pad_len: 0,
            method: ENM_OBFUSCATION,
            delayed_response: None,
        })
    }

    /// Client B: incoming client<->client connection; keys are derived from the clear random part.
    pub fn client_incoming(user_hash_b: [u8; 16], response_padding: Vec<u8>) -> Self {
        Self {
            role: StreamRole::ClientBIncoming,
            state: NegotiatingState::AwaitingRandomPart,
            send: None,
            recv: None,
            user_hash: Some(user_hash_b),
            random_key_part: None,
            dh: None,
            local_public: None,
            hello_marker: 0,
            hello_padding: Vec::new(),
            response_padding,
            pending: Vec::new(),
            pad_len: 0,
            method: ENM_OBFUSCATION,
            delayed_response: None,
        }
    }

    /// Client side of client<->server: `g^a` and `S` are injected (no DH keygen here).
    pub fn client_to_server(
        dh: DhInjection,
        marker: u8,
        hello_padding: Vec<u8>,
        response_padding: Vec<u8>,
    ) -> Result<Self> {
        let send_key = server_tcp_send_key(&dh.shared_secret);
        let recv_key = server_tcp_receive_key(&dh.shared_secret);
        let local_public = dh.local_public;
        Ok(Self {
            role: StreamRole::ClientToServer,
            state: NegotiatingState::Pending,
            send: Some(Rc4Key::tcp(&send_key)),
            recv: Some(Rc4Key::tcp(&recv_key)),
            user_hash: None,
            random_key_part: None,
            dh: Some(dh),
            local_public: Some(local_public),
            hello_marker: marker,
            hello_padding,
            response_padding,
            pending: Vec::new(),
            pad_len: 0,
            method: ENM_OBFUSCATION,
            delayed_response: None,
        })
    }

    /// Server side of client<->server: `g^b` and `S` are injected (no DH keygen here).
    pub fn server_incoming(
        dh: DhInjection,
        marker: u8,
        hello_padding: Vec<u8>,
        response_padding: Vec<u8>,
    ) -> Self {
        // Server keys are the reverse of the client's keys.
        let send_key = server_tcp_receive_key(&dh.shared_secret);
        let recv_key = server_tcp_send_key(&dh.shared_secret);
        let local_public = dh.local_public;
        Self {
            role: StreamRole::ServerIncoming,
            state: NegotiatingState::AwaitingDhAnswer,
            send: Some(Rc4Key::tcp(&send_key)),
            recv: Some(Rc4Key::tcp(&recv_key)),
            user_hash: None,
            random_key_part: None,
            dh: Some(dh),
            local_public: Some(local_public),
            hello_marker: marker,
            hello_padding,
            response_padding,
            pending: Vec::new(),
            pad_len: 0,
            method: ENM_OBFUSCATION,
            delayed_response: None,
        }
    }

    /// Role of this endpoint.
    pub fn role(&self) -> StreamRole {
        self.role
    }

    /// Current negotiation state.
    pub fn state(&self) -> NegotiatingState {
        self.state
    }

    /// `IsEncryptionLayerReady`-style check: payload encryption is active.
    pub fn is_encrypting(&self) -> bool {
        matches!(
            self.state,
            NegotiatingState::Complete | NegotiatingState::ServerDelayedSending
        )
    }

    /// First frame to send. Incoming roles have none.
    pub fn first_frame(&mut self) -> Result<Vec<u8>> {
        match self.role {
            StreamRole::ClientBIncoming => Err(ObfuscationError::InvalidState),
            StreamRole::ClientAOutgoing => {
                let rnd = self.random_key_part.ok_or(ObfuscationError::MissingKey)?;
                let frame = ClientHelloFrame {
                    marker: self.hello_marker,
                    random_key_part: rnd,
                    methods: MethodsFrame {
                        magic: MAGICVALUE_SYNC,
                        methods_supported: ENM_OBFUSCATION,
                        method_preferred: ENM_OBFUSCATION,
                        padding: self.hello_padding.clone(),
                    },
                };
                let send = self.send.as_mut().ok_or(ObfuscationError::MissingKey)?;
                let wire = frame.to_wire(send)?;
                self.state = NegotiatingState::AwaitingResponseMagic;
                Ok(wire)
            }
            StreamRole::ClientToServer | StreamRole::ServerIncoming => {
                let g_x = self.local_public.ok_or(ObfuscationError::MissingKey)?;
                let frame = ServerDhHelloFrame {
                    marker: self.hello_marker,
                    g_x,
                    padding: self.hello_padding.clone(),
                };
                let wire = frame.to_wire()?;
                if self.role == StreamRole::ClientToServer {
                    self.state = NegotiatingState::AwaitingDhAnswer;
                }
                Ok(wire)
            }
        }
    }

    /// Consume peer bytes, advancing the negotiation state machine.
    ///
    /// Each state consumes exactly the number of bytes eMule's `m_nReceiveBytesWanted` asks for,
    /// buffering partial reads. Once complete, incoming bytes are decrypted as payload.
    pub fn push(&mut self, data: &[u8]) -> Result<PushOutcome> {
        if self.is_encrypting() {
            let payload = self.decrypt_payload(data)?;
            return Ok(PushOutcome {
                response: None,
                payload,
                state: self.state,
            });
        }
        if self.state == NegotiatingState::Failed {
            return Err(ObfuscationError::InvalidState);
        }
        self.pending.extend_from_slice(data);
        let mut response = None;
        loop {
            let need = self.bytes_wanted()?;
            if self.pending.len() < need {
                break;
            }
            let chunk: Vec<u8> = self.pending.drain(..need).collect();
            match self.state {
                NegotiatingState::AwaitingRandomPart => {
                    // `Receive()` skips the clear marker byte, then `ONS_BASIC_CLIENTA_RANDOMPART`
                    // reads the 4 clear random-key-part bytes and derives both keys.
                    if is_protocol_marker(chunk[0]) {
                        return Err(ObfuscationError::NotObfuscated);
                    }
                    let user_hash = self.user_hash.ok_or(ObfuscationError::MissingKey)?;
                    let random_key_part = u32::from_le_bytes([
                        chunk[1], chunk[2], chunk[3], chunk[4],
                    ]);
                    // Client B receives with MD5(hash||34||rnd), sends with MD5(hash||203||rnd).
                    let recv = client_tcp_send_key(&user_hash, random_key_part);
                    let send = client_tcp_receive_key(&user_hash, random_key_part);
                    self.recv = Some(Rc4Key::tcp(&recv));
                    self.send = Some(Rc4Key::tcp(&send));
                    self.random_key_part = Some(random_key_part);
                    self.state = NegotiatingState::AwaitingHelloMagic;
                }
                NegotiatingState::AwaitingDhAnswer => {
                    // `ONS_BASIC_SERVER_DHANSWER`: marker + 96 clear bytes + padding length.
                    // 1:1 eMule computes `S = (peer_public)^a mod p`; here S is injected
                    // (no DH keygen, see module docs).
                    if is_protocol_marker(chunk[0]) {
                        return Err(ObfuscationError::NotObfuscated);
                    }
                    self.pad_len = chunk[1 + PRIMESIZE_BYTES] as usize;
                    self.state = NegotiatingState::AwaitingDhPadding;
                }
                NegotiatingState::AwaitingDhPadding => {
                    // Clear padding: discard, then derive keys / answer from the injected S.
                    if self.dh.is_none() {
                        return Err(ObfuscationError::MissingKey);
                    }
                    if self.role == StreamRole::ServerIncoming {
                        let tail = MethodsFrame {
                            magic: MAGICVALUE_SYNC,
                            methods_supported: ENM_OBFUSCATION,
                            method_preferred: ENM_OBFUSCATION,
                            padding: self.response_padding.clone(),
                        };
                        let send = self.send.as_mut().ok_or(ObfuscationError::MissingKey)?;
                        response = Some(tail.to_wire(send)?);
                        self.state = NegotiatingState::AwaitingResponseMagic;
                    } else {
                        self.state = NegotiatingState::AwaitingHelloMagic;
                    }
                }
                NegotiatingState::AwaitingHelloMagic
                | NegotiatingState::AwaitingResponseMagic => {
                    let recv = self.recv.as_mut().ok_or(ObfuscationError::MissingKey)?;
                    let mut magic = [0u8; 4];
                    magic.copy_from_slice(&chunk);
                    recv.crypt(&mut magic);
                    if u32::from_le_bytes(magic) != MAGICVALUE_SYNC {
                        self.state = NegotiatingState::Failed;
                        return Err(ObfuscationError::BadMagic);
                    }
                    self.state = if self.state == NegotiatingState::AwaitingHelloMagic {
                        NegotiatingState::AwaitingHelloTags
                    } else {
                        NegotiatingState::AwaitingResponseTags
                    };
                }
                NegotiatingState::AwaitingHelloTags => {
                    let recv = self.recv.as_mut().ok_or(ObfuscationError::MissingKey)?;
                    let mut tags = chunk;
                    recv.crypt(&mut tags);
                    self.pad_len = tags[2] as usize;
                    self.state = NegotiatingState::AwaitingHelloPadding;
                }
                NegotiatingState::AwaitingResponseTags => {
                    let recv = self.recv.as_mut().ok_or(ObfuscationError::MissingKey)?;
                    let mut tags = chunk;
                    recv.crypt(&mut tags);
                    self.method = tags[0];
                    self.pad_len = tags[1] as usize;
                    self.state = NegotiatingState::AwaitingResponsePadding;
                }
                NegotiatingState::AwaitingHelloPadding
                | NegotiatingState::AwaitingResponsePadding => {
                    if let Some(recv) = self.recv.as_mut() {
                        let mut pad = chunk;
                        recv.crypt(&mut pad);
                    }
                    if self.state == NegotiatingState::AwaitingHelloPadding {
                        let answer = SyncResponseFrame {
                            magic: MAGICVALUE_SYNC,
                            method: ENM_OBFUSCATION,
                            padding: self.response_padding.clone(),
                        };
                        let send = self.send.as_mut().ok_or(ObfuscationError::MissingKey)?;
                        let wire = answer.to_wire(send)?;
                        if self.role == StreamRole::ClientToServer {
                            // `ONS_BASIC_SERVER_DELAYEDSENDING`: buffer it for the first payload.
                            self.delayed_response = Some(wire);
                            self.state = NegotiatingState::ServerDelayedSending;
                        } else {
                            response = Some(wire);
                            self.state = NegotiatingState::Complete;
                        }
                    } else {
                        if self.method != ENM_OBFUSCATION {
                            self.state = NegotiatingState::Failed;
                            return Err(ObfuscationError::UnsupportedMethod);
                        }
                        self.state = NegotiatingState::Complete;
                    }
                }
                NegotiatingState::ServerDelayedSending => {
                    return Err(ObfuscationError::InvalidState);
                }
                NegotiatingState::Pending | NegotiatingState::Failed | NegotiatingState::Complete => {
                    return Err(ObfuscationError::InvalidState);
                }
            }
            if matches!(
                self.state,
                NegotiatingState::Complete | NegotiatingState::ServerDelayedSending
            ) {
                break;
            }
        }
        Ok(PushOutcome {
            response,
            payload: Vec::new(),
            state: self.state,
        })
    }

    /// Apply the send RC4 stream to a payload (`CryptPrepareSendData`).
    pub fn prepare_send(&mut self, data: &mut [u8]) -> Result<()> {
        // `EMSocket.cpp` calls `CryptPrepareSendData` before `Send`, including while the
        // server handshake answer is still delayed (`ONS_BASIC_SERVER_DELAYEDSENDING`).
        if !self.is_encrypting() {
            return Err(ObfuscationError::InvalidState);
        }
        let send = self.send.as_mut().ok_or(ObfuscationError::MissingKey)?;
        send.crypt(data);
        Ok(())
    }

    /// Take the delayed server answer that must be prepended to the first payload frame
    /// (`ONS_BASIC_SERVER_DELAYEDSENDING`).
    pub fn take_delayed_response(&mut self) -> Option<Vec<u8>> {
        self.delayed_response.take()
    }

    fn decrypt_payload(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        let mut plain = data.to_vec();
        let recv = self.recv.as_mut().ok_or(ObfuscationError::MissingKey)?;
        recv.crypt(&mut plain);
        Ok(plain)
    }

    fn bytes_wanted(&self) -> Result<usize> {
        let want = match self.state {
            NegotiatingState::AwaitingRandomPart => 5, // marker + 4-byte random key part
            NegotiatingState::AwaitingDhAnswer => 1 + PRIMESIZE_BYTES + 1,
            NegotiatingState::AwaitingDhPadding => self.pad_len,
            NegotiatingState::AwaitingHelloMagic | NegotiatingState::AwaitingResponseMagic => 4,
            NegotiatingState::AwaitingHelloTags => 3,
            NegotiatingState::AwaitingResponseTags => 2,
            NegotiatingState::AwaitingHelloPadding | NegotiatingState::AwaitingResponsePadding => {
                self.pad_len
            }
            _ => return Err(ObfuscationError::InvalidState),
        };
        if want > 512 {
            return Err(ObfuscationError::TooShort);
        }
        Ok(want)
    }

    /// Derive and install keys after the clear random key part (client B path).
    /// Exposed for callers that feed the first 4 bytes separately.
    pub fn install_client_b_keys(&mut self, user_hash_b: &[u8; 16], random_key_part_a: u32) -> Result<()> {
        if self.role != StreamRole::ClientBIncoming
            || self.state != NegotiatingState::AwaitingRandomPart
        {
            return Err(ObfuscationError::InvalidState);
        }
        let recv = client_tcp_send_key(user_hash_b, random_key_part_a);
        let send = client_tcp_receive_key(user_hash_b, random_key_part_a);
        self.recv = Some(Rc4Key::tcp(&recv));
        self.send = Some(Rc4Key::tcp(&send));
        self.user_hash = Some(*user_hash_b);
        self.random_key_part = Some(random_key_part_a);
        self.state = NegotiatingState::AwaitingHelloMagic;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// UDP datagrams
// ---------------------------------------------------------------------------

/// Which of eMule's three receive candidates matched. KAD variants are explicitly tagged and
/// must never be used for eD2k TCP obfuscation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UdpKeyKind {
    /// KAD request packets: `MD5(nodeID[16] || rnd[2])`.
    KadNodeId,
    /// eD2k client packets: `MD5(userHash[16] || IP[4] || 91 || rnd[2])`.
    Ed2kUserHash,
    /// KAD response packets: `MD5(receiverVerifyKey[4] || rnd[2])`.
    KadReceiverKey,
}

impl UdpKeyKind {
    /// True for the two KAD candidates (index 0 and 2 in eMule's loop).
    pub fn is_kad(self) -> bool {
        matches!(self, Self::KadNodeId | Self::KadReceiverKey)
    }
}

/// One candidate key for [`decrypt_udp_client`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UdpCandidate {
    pub kind: UdpKeyKind,
    pub key: [u8; 16],
}

impl UdpCandidate {
    /// eD2k candidate (index 1 in eMule's loop).
    pub fn ed2k(user_hash_b: &[u8; 16], public_ip: u32, random_key_part: u16) -> Self {
        Self {
            kind: UdpKeyKind::Ed2kUserHash,
            key: udp_ed2k_key(user_hash_b, public_ip, random_key_part),
        }
    }

    /// KAD node-ID candidate (index 0).
    pub fn kad_node_id(node_id: &[u8; 16], random_key_part: u16) -> Self {
        Self {
            kind: UdpKeyKind::KadNodeId,
            key: udp_kad_node_id_key(node_id, random_key_part),
        }
    }

    /// KAD receiver-key candidate (index 2).
    pub fn kad_receiver_key(receiver_verify_key: u32, random_key_part: u16) -> Self {
        Self {
            kind: UdpKeyKind::KadReceiverKey,
            key: udp_kad_receiver_key(receiver_verify_key, random_key_part),
        }
    }
}

/// Decoded eD2k/KAD UDP datagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UdpDecoded {
    pub kind: UdpKeyKind,
    pub payload: Vec<u8>,
    /// KAD only: decrypted receiver verify key; zero for eD2k.
    pub receiver_verify_key: u32,
    /// KAD only: decrypted sender verify key; zero for eD2k.
    pub sender_verify_key: u32,
}

/// eMule's marker-derived try order: index then `(index+1)%3`, `(index+2)%3`.
/// Returns a fixed 3-entry array; when KAD is unavailable only the first entry is tried.
pub fn udp_client_try_order(marker: u8, kad_available: bool) -> [usize; 3] {
    if !kad_available {
        return [1, 1, 1];
    }
    let first = if marker & 1 != 0 { 1 } else { usize::from(marker & 2) };
    [first, (first + 1) % 3, (first + 2) % 3]
}

fn write_udp_header(out: &mut [u8], marker: u8, random_key_part: u16, magic: u32, padding: &[u8]) {
    out[0] = marker;
    out[1..3].copy_from_slice(&random_key_part.to_le_bytes());
    out[3..7].copy_from_slice(&magic.to_le_bytes());
    out[7] = padding.len() as u8;
    out[8..8 + padding.len()].copy_from_slice(padding);
}

/// `EncryptSendClient` for eD2k client datagrams (not KAD, not TCP).
///
/// `marker` must come from [`pick_udp_client_marker`] with `kad = false`; `padding` is empty in
/// 0.60d (`CRYPT_HEADER_PADDING = 0`) but is accepted here for wire-compatible receive sides.
pub fn encrypt_udp_client(
    payload: &[u8],
    user_hash_b: &[u8; 16],
    public_ip: u32,
    random_key_part: u16,
    marker: u8,
    padding: &[u8],
) -> Result<Vec<u8>> {
    if is_udp_client_disallowed_marker(marker) || marker & 1 == 0 {
        return Err(ObfuscationError::InvalidState);
    }
    if padding.len() > 15 {
        return Err(ObfuscationError::InvalidPadding);
    }
    let mut out = vec![0u8; CRYPT_HEADER_SIZE + padding.len() + payload.len()];
    write_udp_header(&mut out, marker, random_key_part, MAGICVALUE_UDP_SYNC_CLIENT, padding);
    out[CRYPT_HEADER_SIZE + padding.len()..].copy_from_slice(payload);
    let key = udp_ed2k_key(user_hash_b, public_ip, random_key_part);
    Rc4Key::udp(&key).crypt(&mut out[3..]); // RC4Crypt(&crypt.dwMagic, nBufLen - 3)
    Ok(out)
}

/// `DecryptReceivedClient` with eMule's three candidates (marker bits are only hints).
///
/// The `candidates` slice is indexed by eMule's candidate id: `0` = KAD node-ID,
/// `1` = eD2k userhash, `2` = KAD receiver key. Missing entries are skipped.
///
/// On magic mismatch eMule passes the datagram through unchanged; here that is reported as
/// [`ObfuscationError::BadMagic`] so the caller can apply its own cleartext fallback.
pub fn decrypt_udp_client(
    wire: &[u8],
    candidates: &[UdpCandidate],
    kad_available: bool,
) -> Result<UdpDecoded> {
    if wire.len() <= CRYPT_HEADER_SIZE {
        return Err(ObfuscationError::TooShort);
    }
    let marker = wire[0];
    if is_udp_client_disallowed_marker(marker) {
        return Err(ObfuscationError::NotObfuscated);
    }
    // The random key part lives at wire[1..3]; callers derive candidates with it
    // via `UdpCandidate::ed2k/kad_node_id/kad_receiver_key`.
    let order = udp_client_try_order(marker, kad_available);
    let tries = if kad_available { 3 } else { 1 };
    for &index in order.iter().take(tries) {
        let Some(candidate) = candidates.get(index) else {
            continue;
        };
        let mut buf = wire.to_vec();
        let mut rc4 = Rc4Key::udp(&candidate.key);
        let mut magic = [0u8; 4];
        magic.copy_from_slice(&buf[3..7]);
        rc4.crypt(&mut magic);
        if u32::from_le_bytes(magic) != MAGICVALUE_UDP_SYNC_CLIENT {
            continue;
        }
        rc4.crypt(&mut buf[7..]); // padding byte, padding, verify keys, payload
        let padding_len = (buf[7] & 0x0F) as usize;
        let remaining = wire.len() - CRYPT_HEADER_SIZE;
        if remaining <= padding_len {
            return Err(ObfuscationError::InvalidPadding);
        }
        let mut start = CRYPT_HEADER_SIZE + padding_len;
        let mut receiver_verify_key = 0u32;
        let mut sender_verify_key = 0u32;
        if candidate.kind.is_kad() {
            if wire.len() < start + 8 {
                return Err(ObfuscationError::TooShort);
            }
            receiver_verify_key = u32::from_le_bytes([buf[start], buf[start + 1], buf[start + 2], buf[start + 3]]);
            sender_verify_key = u32::from_le_bytes([
                buf[start + 4],
                buf[start + 5],
                buf[start + 6],
                buf[start + 7],
            ]);
            start += 8;
        }
        return Ok(UdpDecoded {
            kind: candidate.kind,
            payload: buf[start..].to_vec(),
            receiver_verify_key,
            sender_verify_key,
        });
    }
    Err(ObfuscationError::BadMagic)
}

/// `EncryptSendServer`: UDP client -> server datagram, key `MD5(baseKey||0x6B||rnd)`.
pub fn encrypt_udp_server(
    payload: &[u8],
    base_key: u32,
    random_key_part: u16,
    marker: u8,
    padding: &[u8],
) -> Result<Vec<u8>> {
    if marker == OP_EDONKEYPROT || padding.len() > 15 {
        return Err(ObfuscationError::InvalidState);
    }
    let mut out = vec![0u8; CRYPT_HEADER_SIZE + padding.len() + payload.len()];
    write_udp_header(&mut out, marker, random_key_part, MAGICVALUE_UDP_SYNC_SERVER, padding);
    out[CRYPT_HEADER_SIZE + padding.len()..].copy_from_slice(payload);
    let key = udp_client_to_server_key(base_key, random_key_part);
    Rc4Key::udp(&key).crypt(&mut out[3..]);
    Ok(out)
}

/// Server -> client counterpart of [`encrypt_udp_server`], key `MD5(baseKey||0xA5||rnd)`.
/// eMule's server implementation is outside the 0.60d client baseline; this is the symmetric
/// sender needed to exercise [`decrypt_udp_server`].
pub fn encrypt_udp_server_to_client(
    payload: &[u8],
    base_key: u32,
    random_key_part: u16,
    marker: u8,
    padding: &[u8],
) -> Result<Vec<u8>> {
    if marker == OP_EDONKEYPROT || padding.len() > 15 {
        return Err(ObfuscationError::InvalidState);
    }
    let mut out = vec![0u8; CRYPT_HEADER_SIZE + padding.len() + payload.len()];
    write_udp_header(&mut out, marker, random_key_part, MAGICVALUE_UDP_SYNC_SERVER, padding);
    out[CRYPT_HEADER_SIZE + padding.len()..].copy_from_slice(payload);
    let key = udp_server_to_client_key(base_key, random_key_part);
    Rc4Key::udp(&key).crypt(&mut out[3..]);
    Ok(out)
}

/// `DecryptReceivedServer`: UDP server -> client datagram, key `MD5(baseKey||0xA5||rnd)`.
pub fn decrypt_udp_server(wire: &[u8], base_key: u32) -> Result<Vec<u8>> {
    if wire.len() <= CRYPT_HEADER_SIZE || base_key == 0 {
        return Err(ObfuscationError::TooShort);
    }
    if wire[0] == OP_EDONKEYPROT {
        return Err(ObfuscationError::NotObfuscated);
    }
    let random_key_part = u16::from_le_bytes([wire[1], wire[2]]);
    let key = udp_server_to_client_key(base_key, random_key_part);
    let mut buf = wire.to_vec();
    let mut rc4 = Rc4Key::udp(&key);
    let mut magic = [0u8; 4];
    magic.copy_from_slice(&buf[3..7]);
    rc4.crypt(&mut magic);
    if u32::from_le_bytes(magic) != MAGICVALUE_UDP_SYNC_SERVER {
        return Err(ObfuscationError::BadMagic);
    }
    rc4.crypt(&mut buf[7..]);
    let padding_len = (buf[7] & 0x0F) as usize;
    if wire.len() - CRYPT_HEADER_SIZE <= padding_len {
        return Err(ObfuscationError::InvalidPadding);
    }
    Ok(buf[CRYPT_HEADER_SIZE + padding_len..].to_vec())
}

// ---------------------------------------------------------------------------
// Server crypt flags, ports and fallback order
// ---------------------------------------------------------------------------

/// Local policy derived from `thePrefs.IsClientCryptLayer*` / `SRVCAP_*` flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerCryptPreference {
    /// No obfuscation attempt (`ECS_NONE`).
    Off,
    /// Try obfuscation, fall back to cleartext (`SRVCAP_REQUESTCRYPT`).
    Requested,
    /// Only obfuscation (`SRVCAP_REQUIRECRYPT`); eMule still tolerates firewall-check callbacks.
    Required,
}

impl ServerCryptPreference {
    /// Map `CT_SERVER_FLAGS` crypt bits to a policy (REQUIRE wins over REQUEST).
    pub fn from_flags(flags: u32) -> Self {
        if flags & SRVCAP_REQUIRECRYPT != 0 {
            Self::Required
        } else if flags & SRVCAP_REQUESTCRYPT != 0 {
            Self::Requested
        } else {
            Self::Off
        }
    }

    /// `SRVCAP_SUPPORTCRYPT` was advertised.
    pub fn supported(flags: u32) -> bool {
        flags & SRVCAP_SUPPORTCRYPT != 0
    }
}

/// Which port a server tag refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerPortKind {
    TcpObfuscation,
    UdpObfuscation,
    Clear,
}

/// Map `ST_TCPPORTOBFUSCATION` / `ST_UDPPORTOBFUSCATION` tag IDs.
pub fn server_port_kind(tag_id: u8) -> ServerPortKind {
    match tag_id {
        ST_TCPPORTOBFUSCATION => ServerPortKind::TcpObfuscation,
        ST_UDPPORTOBFUSCATION => ServerPortKind::UdpObfuscation,
        _ => ServerPortKind::Clear,
    }
}

/// `CServerSocket::ConnectTo`: `!bNoCrypt && IsServerCryptLayerTCPRequested() &&
/// (SupportsObfuscationTCP() || !TriedCrypt())`.
pub fn should_try_obfuscated(
    preference: ServerCryptPreference,
    server_supports_obfuscation_tcp: bool,
    tried_crypt: bool,
    no_crypt: bool,
) -> bool {
    !no_crypt
        && preference != ServerCryptPreference::Off
        && (server_supports_obfuscation_tcp || !tried_crypt)
}

/// Pick the TCP port: advertised obfuscation port first, normal port as fallback.
pub fn choose_tcp_port(try_obfuscated: bool, obfuscation_port: Option<u16>, clear_port: u16) -> Result<u16> {
    if try_obfuscated {
        if let Some(port) = obfuscation_port.filter(|p| *p != 0) {
            return Ok(port);
        }
    }
    if clear_port == 0 {
        Err(ObfuscationError::MissingPort)
    } else {
        Ok(clear_port)
    }
}

/// Same fallback for UDP (`ST_UDPPORTOBFUSCATION` then normal UDP port).
pub fn choose_udp_port(try_obfuscated: bool, obfuscation_port: Option<u16>, clear_port: u16) -> Result<u16> {
    choose_tcp_port(try_obfuscated, obfuscation_port, clear_port)
}

/// eMule's next step after a failed connection attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackAction {
    /// `ConnectToServer(pServer, false, true)`: retry the same server without obfuscation.
    RetrySameServerCleartext,
    /// `ConnectToAnyServer(0, true, true, true)`: try every server on its normal port.
    TryAllServersCleartext,
    /// Start `CS_RETRYCONNECTTIME` timer because no candidates remain.
    RetryTimer,
    /// Encryption is required: do not fall back.
    Stop,
}

/// `CServerConnect::OnConnectionLost`: retry once on cleartext unless crypt is required.
pub fn after_failed_connection(crypt_enabled: bool, required: bool) -> FallbackAction {
    if crypt_enabled && !required {
        FallbackAction::RetrySameServerCleartext
    } else {
        FallbackAction::Stop
    }
}

/// `CServerConnect::TryAnotherConnectionRequest` after obfuscated servers are exhausted.
pub fn after_obfuscated_exhausted(required: bool, connection_attempts_empty: bool) -> FallbackAction {
    if !connection_attempts_empty {
        FallbackAction::Stop
    } else if !required {
        FallbackAction::TryAllServersCleartext
    } else {
        FallbackAction::RetryTimer
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{:02x}", b)).collect()
    }

    fn user_hash() -> [u8; 16] {
        [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
            0x0f,
        ]
    }

    fn secret_s() -> [u8; PRIMESIZE_BYTES] {
        let mut s = [0u8; PRIMESIZE_BYTES];
        for (i, byte) in s.iter_mut().enumerate() {
            *byte = ((i * 7 + 3) & 0xff) as u8;
        }
        s
    }

    #[test]
    fn md5_matches_known_answer() {
        assert_eq!(hex(&md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(&md5(b"")),
            "d41d8cd98f00b204e9800998ecf8427e"
        );
    }

    #[test]
    fn marker_and_random_key_part() {
        assert!(is_protocol_marker(OP_EDONKEYPROT));
        assert!(is_protocol_marker(OP_PACKEDPROT));
        assert!(is_protocol_marker(OP_EMULEPROT));
        assert_eq!(pick_tcp_marker(|| OP_EMULEPROT), 0x01);
        assert_eq!(pick_tcp_marker(|| 0x42), 0x42);
        assert!(is_udp_client_disallowed_marker(OP_KADEMLIAHEADER));
        assert!(!is_udp_client_disallowed_marker(0x43));
        assert_eq!(pick_udp_client_marker(|| 0xE0, false, 0), 0xE1);
        assert_eq!(pick_udp_client_marker(|| 0xE0, true, 2), 0xE2);
        assert_eq!(pick_udp_server_marker(|| OP_EDONKEYPROT), 0x01);
        assert_eq!(pick_udp_server_marker(|| 0x77), 0x77);

        // The random key part really feeds the MD5 key (client A / B split).
        let k1 = client_tcp_send_key(&user_hash(), 0x0102_0304);
        let k2 = client_tcp_send_key(&user_hash(), 0x0102_0305);
        assert_ne!(k1, k2);
    }

    #[test]
    fn magicvalue_sync_is_pinned_and_embedded_in_frames() {
        assert_eq!(MAGICVALUE_SYNC, 0x835E_6FC4);
        let rnd = 0x0102_0304u32;
        let frame = ClientHelloFrame {
            marker: 0x42,
            random_key_part: rnd,
            methods: MethodsFrame {
                magic: MAGICVALUE_SYNC,
                methods_supported: ENM_OBFUSCATION,
                method_preferred: ENM_OBFUSCATION,
                padding: vec![0xAA, 0xBB],
            },
        };
        let mut send = Rc4Key::tcp(&client_tcp_send_key(&user_hash(), rnd));
        let wire = frame.to_wire(&mut send).unwrap();
        assert_eq!(wire[0], 0x42);
        assert_eq!(&wire[1..5], &rnd.to_le_bytes());
        // Client A's send key is client B's receive key (both MD5(hash||34||rnd)).
        let mut recv = Rc4Key::tcp(&client_tcp_send_key(&user_hash(), rnd));
        let parsed = ClientHelloFrame::from_wire(&wire, &mut recv).unwrap();
        assert_eq!(parsed, frame);

        let answer = SyncResponseFrame {
            magic: MAGICVALUE_SYNC,
            method: ENM_OBFUSCATION,
            padding: vec![0x11],
        };
        // Client B's send key and client A's receive key are both MD5(hash||203||rnd).
        let mut send2 = Rc4Key::tcp(&client_tcp_receive_key(&user_hash(), rnd));
        let wire2 = answer.to_wire(&mut send2).unwrap();
        let mut recv2 = Rc4Key::tcp(&client_tcp_receive_key(&user_hash(), rnd));
        assert_eq!(SyncResponseFrame::from_wire(&wire2, &mut recv2).unwrap(), answer);
    }

    #[test]
    fn rc4_roundtrip_and_1024_discard() {
        let key = md5(b"abc");
        let mut a = Rc4Key::new(&key, true);
        let mut b = Rc4Key::new(&key, false);
        b.discard(1024);
        let mut stream_a = [0u8; 32];
        let mut stream_b = [0u8; 32];
        a.crypt(&mut stream_a);
        b.crypt(&mut stream_b);
        assert_eq!(stream_a, stream_b); // discard flag == manually skipping 1024 bytes

        let original = b"eD2k obfuscation roundtrip".to_vec();
        let mut data = original.clone();
        Rc4Key::udp(&key).crypt(&mut data);
        assert_ne!(data, original);
        Rc4Key::udp(&key).crypt(&mut data);
        assert_eq!(data, original);
    }

    #[test]
    fn server_key_derivation_known_answers() {
        let s = secret_s();
        assert_eq!(hex(&server_tcp_send_key(&s)), "2d31a63187225ad84332d68dcd2182aa");
        assert_eq!(hex(&server_tcp_receive_key(&s)), "34d5f990d6e9b1d364a47c1300e0add8");
        // MD5(S||34) must differ by exactly the trailing key tag from MD5(S||203).
        let mut tagged = [0u8; PRIMESIZE_BYTES + 1];
        tagged[..PRIMESIZE_BYTES].copy_from_slice(&s);
        tagged[PRIMESIZE_BYTES] = 34;
        assert_eq!(md5(&tagged), server_tcp_send_key(&s));
    }

    #[test]
    fn client_key_derivation_known_answers() {
        let rnd = 0x0102_0304u32;
        assert_eq!(
            hex(&client_tcp_send_key(&user_hash(), rnd)),
            "792c8322e6fb4e1e2832debdb81262d0"
        );
        assert_eq!(
            hex(&client_tcp_receive_key(&user_hash(), rnd)),
            "ab7c774590ec40354d1b5ac30117844b"
        );
    }

    #[test]
    fn udp_key_derivation_known_answers() {
        let u16part = 0x0102u16;
        assert_eq!(
            hex(&udp_ed2k_key(&user_hash(), 0x0A0B_0C0D, u16part)),
            "0c84f9e775d108b1efb722725beb793d"
        );
        assert_eq!(
            hex(&udp_client_to_server_key(0x1122_3344, u16part)),
            "87b79e281626c35731a309177afa99a3"
        );
        assert_eq!(
            hex(&udp_server_to_client_key(0x1122_3344, u16part)),
            "c4bce2db54a61f5c8942672d38ad3122"
        );
        assert_eq!(
            hex(&udp_kad_node_id_key(&user_hash(), u16part)),
            "88e7108952f3e1e90ec2a1b41f06c1e5"
        );
        assert_eq!(
            hex(&udp_kad_receiver_key(0x1122_3344, u16part)),
            "8761fe71c71c3697eb7e36e14c0469f4"
        );
    }

    #[test]
    fn udp_three_candidates() {
        let payload = b"ed2k udp payload";
        let rnd = 0x0102u16;
        let ip = 0x0A0B_0C0D;
        let wire = encrypt_udp_client(payload, &user_hash(), ip, rnd, 0x43, &[]).unwrap();
        assert_eq!(wire.len(), CRYPT_HEADER_SIZE + payload.len());
        assert_eq!(wire[0] & 1, 1);
        assert_eq!(u16::from_le_bytes([wire[1], wire[2]]), rnd);

        // eMule's candidate indexes: 0 = KAD node-ID, 1 = eD2k, 2 = KAD receiver key.
        let kad_node = UdpCandidate::kad_node_id(&user_hash(), rnd);
        let ed2k = UdpCandidate::ed2k(&user_hash(), ip, rnd);
        let kad_recv = UdpCandidate::kad_receiver_key(0x1122_3344, rnd);
        let all = vec![kad_node.clone(), ed2k, kad_recv];
        let decoded = decrypt_udp_client(&wire, &all, true).unwrap();
        assert_eq!(decoded.kind, UdpKeyKind::Ed2kUserHash);
        assert_eq!(decoded.payload, payload);
        assert_eq!(decoded.receiver_verify_key, 0);
        assert_eq!(decoded.sender_verify_key, 0);

        // eMule's try order is a hint from the marker bits, and wraps modulo 3.
        assert_eq!(udp_client_try_order(0x43, true), [1, 2, 0]);
        assert_eq!(udp_client_try_order(0x42, true), [2, 0, 1]);
        assert_eq!(udp_client_try_order(0x43, false), [1, 1, 1]);

        // A KAD-only candidate list cannot decrypt an eD2k packet.
        assert_eq!(
            decrypt_udp_client(&wire, &[kad_node], true),
            Err(ObfuscationError::BadMagic)
        );
        // With only slots 0 and 1 populated the packet still decrypts (1st try for marker 0x43).
        let two = vec![
            UdpCandidate::kad_node_id(&user_hash(), rnd),
            UdpCandidate::ed2k(&user_hash(), ip, rnd),
        ];
        assert_eq!(
            decrypt_udp_client(&wire, &two, true).unwrap().kind,
            UdpKeyKind::Ed2kUserHash
        );
    }

    #[test]
    fn udp_server_roundtrip() {
        let rnd = 0x1234u16;
        let payload = b"server udp";
        let wire = encrypt_udp_server_to_client(payload, 0x1122_3344, rnd, 0x44, &[]).unwrap();
        let mut bad = wire.clone();
        bad[3] ^= 0x01; // corrupt the encrypted magic
        assert_eq!(
            decrypt_udp_server(&bad, 0x1122_3344),
            Err(ObfuscationError::BadMagic)
        );
        assert_eq!(decrypt_udp_server(&wire, 0x1122_3344).unwrap(), payload);
    }

    #[test]
    fn fallback_order() {
        assert_eq!(
            ServerCryptPreference::from_flags(SRVCAP_SUPPORTCRYPT | SRVCAP_REQUESTCRYPT),
            ServerCryptPreference::Requested
        );
        assert_eq!(
            ServerCryptPreference::from_flags(SRVCAP_REQUIRECRYPT),
            ServerCryptPreference::Required
        );
        assert!(ServerCryptPreference::supported(SRVCAP_SUPPORTCRYPT));
        assert_eq!(server_port_kind(ST_TCPPORTOBFUSCATION), ServerPortKind::TcpObfuscation);
        assert_eq!(server_port_kind(ST_UDPPORTOBFUSCATION), ServerPortKind::UdpObfuscation);

        // ServerSocket::ConnectTo: requested crypt + obfuscation port, else cleartext.
        assert!(should_try_obfuscated(ServerCryptPreference::Requested, true, false, false));
        assert!(!should_try_obfuscated(ServerCryptPreference::Requested, false, true, false));
        assert!(!should_try_obfuscated(ServerCryptPreference::Requested, true, false, true));
        assert_eq!(choose_tcp_port(true, Some(4712), 4662).unwrap(), 4712);
        assert_eq!(choose_tcp_port(true, None, 4662).unwrap(), 4662); // obfuscation port 0 -> normal
        assert_eq!(choose_udp_port(false, Some(4713), 4665).unwrap(), 4665);

        // ServerConnect: failed crypt connection retries cleartext unless required.
        assert_eq!(
            after_failed_connection(true, false),
            FallbackAction::RetrySameServerCleartext
        );
        assert_eq!(after_failed_connection(true, true), FallbackAction::Stop);
        assert_eq!(
            after_obfuscated_exhausted(false, true),
            FallbackAction::TryAllServersCleartext
        );
        assert_eq!(after_obfuscated_exhausted(true, true), FallbackAction::RetryTimer);
    }

    #[test]
    fn wrong_magic_is_rejected() {
        let rnd = 0x0102_0304u32;
        let mut hello = ClientHelloFrame {
            marker: 0x42,
            random_key_part: rnd,
            methods: MethodsFrame {
                magic: MAGICVALUE_SYNC,
                methods_supported: ENM_OBFUSCATION,
                method_preferred: ENM_OBFUSCATION,
                padding: Vec::new(),
            },
        };
        hello.methods.magic = 0xDEAD_BEEF;
        let mut send = Rc4Key::tcp(&client_tcp_send_key(&user_hash(), rnd));
        let wire = hello.to_wire(&mut send).unwrap();
        let mut recv = Rc4Key::tcp(&client_tcp_receive_key(&user_hash(), rnd));
        assert_eq!(
            ClientHelloFrame::from_wire(&wire, &mut recv),
            Err(ObfuscationError::BadMagic)
        );

        let mut response = SyncResponseFrame {
            magic: MAGICVALUE_SYNC,
            method: ENM_OBFUSCATION,
            padding: Vec::new(),
        };
        response.magic = 0;
        let mut send2 = Rc4Key::tcp(&client_tcp_receive_key(&user_hash(), rnd));
        let wire2 = response.to_wire(&mut send2).unwrap();
        let mut recv2 = Rc4Key::tcp(&client_tcp_receive_key(&user_hash(), rnd));
        assert_eq!(
            SyncResponseFrame::from_wire(&wire2, &mut recv2),
            Err(ObfuscationError::BadMagic)
        );
    }

    #[test]
    fn tcp_client_a_to_b_handshake() {
        let rnd = 0x0102_0304u32;
        let mut a = TcpStreamCipher::client_outgoing(user_hash(), rnd, 0x42, vec![], vec![0x33]).unwrap();
        let hello = a.first_frame().unwrap();
        assert_eq!(a.state(), NegotiatingState::AwaitingResponseMagic);

        let mut b = TcpStreamCipher::client_incoming(user_hash(), vec![0x44]);
        let incoming = b.push(&hello).unwrap();
        assert!(incoming.is_complete());
        let answer = incoming.response.unwrap();

        let finished = a.push(&answer).unwrap();
        assert!(finished.is_complete());
        assert!(a.is_encrypting());

        let mut plain = b"payload".to_vec();
        a.prepare_send(&mut plain).unwrap();
        let received = b.push(&plain).unwrap();
        assert_eq!(received.payload, b"payload");
    }

    #[test]
    fn tcp_client_to_server_handshake_with_injected_dh() {
        let s = secret_s();
        let dh = DhInjection {
            local_public: [0x77u8; PRIMESIZE_BYTES], // injected g^a
            shared_secret: s,
        };
        let mut client = TcpStreamCipher::client_to_server(dh, 0x51, vec![], vec![0x22]).unwrap();
        let first = client.first_frame().unwrap();
        assert_eq!(first.len(), 1 + PRIMESIZE_BYTES + 1);

        let mut server = TcpStreamCipher::server_incoming(
            DhInjection {
                local_public: [0x88u8; PRIMESIZE_BYTES], // injected g^b
                shared_secret: s,
            },
            0x52,
            vec![],
            vec![0x66],
        );
        let server_first = server.first_frame().unwrap();
        assert_eq!(server_first.len(), 1 + PRIMESIZE_BYTES + 1);

        let peer_first = ServerDhHelloFrame::from_wire(&first).unwrap();
        assert_eq!(peer_first.g_x, [0x77u8; PRIMESIZE_BYTES]);

        // Server consumes the client's clear g^a and answers with its encrypted methods frame.
        let server_step = server.push(&first).unwrap();
        assert_eq!(server_step.state, NegotiatingState::AwaitingResponseMagic);
        let server_methods = server_step.response.unwrap();

        // Client consumes the server's clear g^b and its encrypted methods frame.
        let client_dh = client.push(&server_first).unwrap();
        assert_eq!(client_dh.state, NegotiatingState::AwaitingHelloMagic);
        let client_step = client.push(&server_methods).unwrap();
        assert_eq!(client_step.state, NegotiatingState::ServerDelayedSending);
        assert!(client_step.response.is_none()); // eMule delays this answer
        let delayed = client.take_delayed_response().unwrap();
        assert_eq!(client.take_delayed_response(), None);

        let last = server.push(&delayed).unwrap();
        assert!(last.is_complete());
        assert!(client.is_encrypting());

        let mut payload = b"to server".to_vec();
        client.prepare_send(&mut payload).unwrap();
        assert_eq!(server.push(&payload).unwrap().payload, b"to server");
    }

    #[test]
    fn tcp_wrong_magic_during_handshake_is_rejected() {
        let rnd = 0x0102_0304u32;
        let mut a = TcpStreamCipher::client_outgoing(user_hash(), rnd, 0x42, vec![], vec![]).unwrap();
        a.first_frame().unwrap();
        let mut bad = MethodsFrame {
            magic: 0x1234_5678,
            methods_supported: ENM_OBFUSCATION,
            method_preferred: ENM_OBFUSCATION,
            padding: Vec::new(),
        };
        let mut send = Rc4Key::tcp(&client_tcp_receive_key(&user_hash(), rnd));
        let wire = bad.to_wire(&mut send).unwrap();
        bad.magic = MAGICVALUE_SYNC;
        assert_eq!(a.push(&wire), Err(ObfuscationError::BadMagic));
        assert_eq!(a.state(), NegotiatingState::Failed);
    }
}
