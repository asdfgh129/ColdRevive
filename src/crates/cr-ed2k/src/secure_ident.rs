//! P0-04: eMule 0.60d secure identification (RSA / OP_PUBLICKEY, OP_SIGNATURE,
//! OP_SECIDENTSTATE) implemented as a self-contained, std-only module.
//!
//! # Source baseline (read-only, `D:/Source/eMule0.60d-Sources/srchybrid/`)
//!
//! - `Opcodes.h`: `RSAKEYSIZE 384` (line 95),
//!   `OP_PUBLICKEY 0x85 // <len 1><pubkey len>` (line 257),
//!   `OP_SIGNATURE 0x86 // v1: <len 1><signature len>  v2:<len 1><signature len><sigIPused 1>`
//!   (line 258), `OP_SECIDENTSTATE 0x87 // <state 1><rndchallenge 4>` (line 259).
//! - `ClientCredits.h`: `MAXPUBKEYSIZE 80`, `CRYPT_CIP_REMOTECLIENT 10`,
//!   `CRYPT_CIP_LOCALCLIENT 20`, `CRYPT_CIP_NONECLIENT 30`,
//!   `enum EIdentState { IS_NOTAVAILABLE, IS_IDNEEDED, IS_IDENTIFIED, IS_IDFAILED,
//!   IS_IDBADGUY }`, `CClientCredits::{InitalizeIdent, Verified, SetSecureIdent,
//!   GetCurrentIdentState}`, `CClientCreditsList::{CreateSignature, VerifyIdent,
//!   GetPubKeyLen, GetPublicKey, CryptoAvailable, CreateKeyPair, InitalizeCrypting}`.
//! - `ClientCredits.cpp`: `InitalizeIdent` (330-344), `Verified` (346-364),
//!   `SetSecureIdent` (366-374), `GetCurrentIdentState` (376-385),
//!   `InitalizeCrypting` (389-427), `CreateKeyPair` (429-449,
//!   `privkey.Initialize(rng, RSAKEYSIZE)`, Crypto++ default `e = 17`),
//!   `CreateSignature` (451-490), `VerifyIdent` (492-553), `CryptoAvailable` (555-558),
//!   `Debug_CheckCrypting` (561-604, 384-bit self-check).
//! - `BaseClient.cpp`: `SendPublicKeyPacket` (1868-1891), `SendSignaturePacket`
//!   (1893-1936), `ProcessPublicKeyPacket` (1938-1963), `ProcessSignaturePacket`
//!   (1965-2021), `SendSecIdentStatePacket` (2023-2049), `ProcessSecIdentStatePacket`
//!   (2051-2071), `InfoPacketsReceived` (2073-2081), `HasPassedSecureIdent`
//!   (2918-2923). The `m_bySupportSecIdent` bits come from the eMule tag
//!   (`BaseClient.cpp:507`, `:880`): bit 0 = v1 supported, bit 1 = v2 supported.
//! - `ClientStateDefs.h`: `enum ESecureIdentState { IS_UNAVAILABLE = 0,
//!   IS_ALLREQUESTSSEND = 0, IS_SIGNATURENEEDED = 1, IS_KEYANDSIGNEEDED = 2 }`.
//! - `ListenSocket.cpp:1232-1261`: dispatch of `OP_SECIDENTSTATE` / `OP_PUBLICKEY`
//!   / `OP_SIGNATURE` (after `ProcessSecIdentStatePacket`: state 1 -> send signature;
//!   state 2 -> send public key then signature).
//! - `cryptopp/rsa.cpp`, `cryptopp/asn.cpp`, `cryptopp/rsa.h`:
//!   `pubkey.GetMaterial().Save(asink)` is X.509 `SubjectPublicKeyInfo` DER
//!   (`SEQUENCE { SEQUENCE { OID rsaEncryption, NULL },
//!   BIT STRING(0 unused bits, SEQUENCE { INTEGER n, INTEGER e }) }`).
//!
//! # Wire formats (payload only; the opcode byte is not part of these functions)
//!
//! - `0x85`: `[0] = keylen (u8)`, `[1..1+keylen] = public key blob`. eMule requires
//!   `nSize >= 10`, `nSize <= 250`, `pachPacket[0] == nSize - 1`; the blob is the
//!   Crypto++ SPKI DER above (76 bytes for a 384-bit modulus with `e = 17`).
//! - `0x86`: `[0] = siglen (u8)`, `[1..1+siglen] = signature (big endian,
//!   `ceil(log2(n)/8)` bytes)`, v2 appends one byte `sigIPused` (10/20/30).
//!   eMule accepts v1 when `pachPacket[0] == nSize - 1`, and v2 only when
//!   `pachPacket[0] == nSize - 2` **and** remote `m_bySupportSecIdent & 2`.
//! - `0x87`: exactly 5 bytes: `[0] = requested state (0/1/2)`, `[1..5] = challenge`
//!   (little endian `u32`, generated as `rand() + 1`, therefore never zero).
//!
//! # Signature format (Crypto++ `RSASSA_PKCS1v15_SHA_Signer`)
//!
//! `EM = 0x00 0x01 || 0xFF * (k - tLen - 3) || 0x00 || T`, with `k = |n|` bytes and
//! `T = DigestInfo || SHA-1(message)`:
//! `30 21 30 09 06 05 2B 0E 03 02 1A 05 00 04 14 || H(20)` (35 bytes).
//! `signature = EM^d mod n`; verification recomputes `s^e mod n` and compares the
//! *whole* EM, so a wrong DigestInfo prefix, bad padding or wrong hash is rejected.
//!
//! The signed message is built by `CreateSignature` / `VerifyIdent` as:
//! `peer_public_key_blob || challenge_from/for (4 bytes LE)` plus, for v2 only,
//! `challenge_ip (4 bytes network order) || byChaIPKind (1 byte)`. eMule's
//! `PokeUInt32` writes a uint32 little-endian, but eMule stores IPv4 values in
//! network byte order; the observed wire bytes are therefore the address octets
//! (`192.168.1.210` -> `c0 a8 01 d2`). Note the asymmetry: the sender signs the
//! **receiver's** public key and the challenge the **receiver** generated; the
//! receiver verifies against the sender's public key and its own stored challenge.
//!
//! # Challenge and v1 / v2
//!
//! - `m_dwCryptRndChallengeFor`: generated locally by `SendSecIdentStatePacket`
//!   (`rand() + 1`) and sent in `0x87`; it is the challenge the peer must sign.
//! - `m_dwCryptRndChallengeFrom`: received in `0x87`; it is the challenge this side
//!   signs in `SendSignaturePacket`.
//! - v1 (`support & 1 != 0` is eMule's default): no IP bytes in the signature.
//! - v2 (`support & 2 != 0`, chosen by eMule when bit 0 is clear): the signer chooses
//!   `CRYPT_CIP_LOCALCLIENT (20)` with its server client ID when it has a high ID,
//!   otherwise `CRYPT_CIP_REMOTECLIENT (10)` with the remote IP; the verifier
//!   reconstructs the expected IP: kind 20 -> observed peer IP (`dwForIP`),
//!   kind 10 -> own client ID or `GetLocalIP()` for low ID, kind 30 -> 0.
//! - Both versions store the observed IP in `m_dwIdentIP` on success
//!   (`Verified(dwForIP)`); `GetCurrentIdentState(dwForIP)` returns `IS_IDENTIFIED`
//!   only for that IP and `IS_IDBADGUY` for any other IP. **Hardening in this
//!   module:** the challenge is consumed after a successful verification (eMule
//!   leaves it set), so a replay from a different IP cannot re-bind the identity.
//!
//! # State machines
//!
//! Per-connection `ESecureIdentState` (`m_SecureIdentState`): 0 = unavailable /
//! all requests sent -> `0x87` state 1 -> `IS_SIGNATURENEEDED` -> after `0x85`
//! also send signature; `0x87` state 2 -> `IS_KEYANDSIGNEEDED` -> send `0x85`,
//! state becomes `IS_SIGNATURENEEDED`, then send `0x86`.
//! Per-credit `EIdentState`: `IS_NOTAVAILABLE` (no stored key) / `IS_IDNEEDED`
//! (key present but unverified) -> successful `VerifyIdent` -> `IS_IDENTIFIED`
//! (pinned to IP) -> wrong IP -> `IS_IDBADGUY`; failed `VerifyIdent` while
//! `IS_IDNEEDED` -> `IS_IDFAILED`. `IS_IDFAILED`/`IS_IDBADGUY`/`IS_IDNEEDED`
//! never yield credit score when crypto is available (`ClientCredits.cpp:104-140`).
//! **No credit is ever reported as `Identified` without a real signature check.**
//!
//! # Boundaries / honesty notes
//!
//! - SHA-1 is reimplemented locally (byte-identical algorithm to
//!   `crate::sha1::sha1`) so this file also compiles standalone with
//!   `rustc --edition 2021 --test -D warnings secure_ident.rs`; no dependency,
//!   no `lib.rs` change. MD5 is not needed by secure identification.
//! - `generate_keypair(seed)` remains the deterministic self-test helper. The
//!   production path is `generate_keypair_os_random()`: OS CSPRNG bytes feed the
//!   same 192-bit prime search (`e = 17`, `d = e^-1 mod phi`), and
//!   `to_cryptkey_base64()` emits Crypto++-compatible PKCS#1 DER in base64,
//!   i.e. a real `cryptkey.dat`.
//! - `from_cryptkey_file()` parses the base64 PKCS#1 private key that eMule
//!   writes at `ClientCredits.cpp:429-449`; no `clients.met` persistence, friend
//!   UI callbacks or TCP framing live in this codec module.
use std::cmp::Ordering;
use std::fmt;

/// `Opcodes.h:257`.
pub const OP_PUBLICKEY: u8 = 0x85;
/// `Opcodes.h:258`.
pub const OP_SIGNATURE: u8 = 0x86;
/// `Opcodes.h:259`.
pub const OP_SECIDENTSTATE: u8 = 0x87;
/// `Opcodes.h:95`: 384-bit RSA modulus, i.e. 48 signature bytes.
pub const RSAKEYSIZE: usize = 384;
/// `RSAKEYSIZE / 8`.
pub const RSA_MODULUS_BYTES: usize = 48;
/// `ClientCredits.h:21`.
pub const MAXPUBKEYSIZE: usize = 80;
/// `BaseClient.cpp:1940,1967`: `nSize < 10 || nSize > 250` is rejected.
pub const MIN_IDENT_PACKET: usize = 10;
/// `BaseClient.cpp:1940,1967`.
pub const MAX_IDENT_PACKET: usize = 250;
/// `ClientCredits.h:25`.
pub const CRYPT_CIP_NONECLIENT: u8 = 30;
/// `ClientCredits.h:24`.
pub const CRYPT_CIP_LOCALCLIENT: u8 = 20;
/// `ClientCredits.h:23`.
pub const CRYPT_CIP_REMOTECLIENT: u8 = 10;
/// PKCS#1 v1.5 `DigestInfo` prefix for SHA-1 (15 bytes); the 20-byte hash follows.
pub const SHA1_DIGESTINFO_PREFIX: [u8; 15] = [
    0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14,
];

/// Errors for this module. Malformed input and protocol violations are errors;
/// a well-formed but invalid signature is reported as `Ok(false)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecureIdentError {
    /// `CClientCreditsList::CryptoAvailable()` was false.
    CryptoUnavailable,
    /// Packet length/leader byte inconsistent with `Opcodes.h`.
    MalformedPacket(&'static str),
    /// The public key blob is not a valid Crypto++ SPKI DER.
    MalformedPublicKey(&'static str),
    /// `RSASSA_PKCS1v15_SHA_Signer` could not produce a signature.
    SigningFailed(&'static str),
    /// Signature byte length does not equal the modulus byte length.
    SignatureLengthMismatch { expected: usize, got: usize },
    /// `m_dwCryptRndChallengeFor` / `m_dwCryptRndChallengeFrom` was zero.
    InvalidChallenge,
    /// v2 `sigIPused` byte was not 10/20/30.
    UnsupportedIpKind(u8),
    /// `SetSecureIdent` refuses to replace an already pinned key.
    KeyAlreadyPinned,
    /// Public key blob longer than `MAXPUBKEYSIZE`.
    KeyTooLong { len: usize },
    /// Invalid RSA component passed to `RsaKeyPair::from_components`.
    InvalidKeyComponent(&'static str),
    /// Prime search did not terminate within the internal attempt budget.
    KeygenExhausted,
    /// The operating system CSPRNG could not supply random bytes.
    RandomSource,
    /// `cryptkey.dat` could not be read or written.
    KeyFileIo,
    /// `cryptkey.dat` was not valid base64.
    InvalidBase64,
    /// PKCS#1 private-key DER was malformed.
    MalformedDer(&'static str),
}

impl fmt::Display for SecureIdentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for SecureIdentError {}

/// Result alias used throughout the module.
pub type Result<T> = std::result::Result<T, SecureIdentError>;

/// `ClientCredits.h:52` (`EIdentState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentState {
    /// `IS_NOTAVAILABLE` -- no persisted public key.
    NotAvailable,
    /// `IS_IDNEEDED` -- public key known, signature not verified yet.
    IdNeeded,
    /// `IS_IDENTIFIED` -- verified and pinned to the observed IP.
    Identified,
    /// `IS_IDFAILED` -- verification failed.
    IdFailed,
    /// `IS_IDBADGUY` -- verified identity seen from a different IP.
    IdBadGuy,
}

impl IdentState {
    /// Numeric value used by `EIdentState`.
    pub fn as_u8(self) -> u8 {
        match self {
            Self::NotAvailable => 0,
            Self::IdNeeded => 1,
            Self::Identified => 2,
            Self::IdFailed => 3,
            Self::IdBadGuy => 4,
        }
    }
}

/// `ClientStateDefs.h:102` (`ESecureIdentState`). `AllRequestsSent` and
/// `Unavailable` share the numeric value 0 in eMule; they are distinct here only
/// for readability and encode identically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecureIdentState {
    /// `IS_UNAVAILABLE` / `IS_ALLREQUESTSSEND` (0).
    Unavailable,
    /// `IS_SIGNATURENEEDED` (1).
    SignatureNeeded,
    /// `IS_KEYANDSIGNEEDED` (2).
    KeyAndSignatureNeeded,
}

impl SecureIdentState {
    /// Numeric value sent in `0x87` and used by `m_SecureIdentState`.
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Unavailable => 0,
            Self::SignatureNeeded => 1,
            Self::KeyAndSignatureNeeded => 2,
        }
    }

    fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Unavailable),
            1 => Some(Self::SignatureNeeded),
            2 => Some(Self::KeyAndSignatureNeeded),
            _ => None,
        }
    }
}

/// `byChaIPKind` in `ClientCredits.cpp:475-480,519-535`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChaIpKind {
    /// v1: no IP bytes are signed.
    None,
    /// `CRYPT_CIP_REMOTECLIENT` (10).
    RemoteClient,
    /// `CRYPT_CIP_LOCALCLIENT` (20).
    LocalClient,
    /// `CRYPT_CIP_NONECLIENT` (30).
    NoneClient,
}

impl ChaIpKind {
    /// Decode the v2 `sigIPused` byte.
    pub fn from_u8(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::None),
            CRYPT_CIP_REMOTECLIENT => Ok(Self::RemoteClient),
            CRYPT_CIP_LOCALCLIENT => Ok(Self::LocalClient),
            CRYPT_CIP_NONECLIENT => Ok(Self::NoneClient),
            other => Err(SecureIdentError::UnsupportedIpKind(other)),
        }
    }

    /// Numeric value signed into the message and sent in `0x86`.
    pub fn as_u8(self) -> u8 {
        match self {
            Self::None => 0,
            Self::RemoteClient => CRYPT_CIP_REMOTECLIENT,
            Self::LocalClient => CRYPT_CIP_LOCALCLIENT,
            Self::NoneClient => CRYPT_CIP_NONECLIENT,
        }
    }
}

/// Inputs required to reproduce the eMule v2 IP choice on both sides.
///
/// The signer side uses `BaseClient.cpp:1904-1917`; the verifier side uses
/// `ClientCredits.cpp:519-533`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChallengeContext {
    /// Remote `m_bySupportSecIdent` (bit 0 = v1, bit 1 = v2).
    pub support_flags: u8,
    /// `theApp.serverconnect->GetClientID()`.
    pub local_client_id: u32,
    /// `theApp.serverconnect->IsLowID()`.
    pub local_is_low_id: bool,
    /// `theApp.serverconnect->GetLocalIP()`.
    pub local_ip: u32,
    /// `GetIP()` of the connection.
    pub remote_ip: u32,
    /// Peer's server client ID when known. eMule's v2 `CRYPT_CIP_LOCALCLIENT`
    /// binds to the signer's public ID, which can differ from the LAN address
    /// seen by the verifier (same-NAT peers). Zero means "unknown".
    pub peer_client_id: u32,
}

impl ChallengeContext {
    /// Remote client advertised v1 (`m_bySupportSecIdent & 1`).
    pub fn supports_v1(&self) -> bool {
        self.support_flags & 1 != 0
    }

    /// Remote client advertised v2 (`m_bySupportSecIdent & 2`).
    pub fn supports_v2(&self) -> bool {
        self.support_flags & 2 != 0
    }

    /// `SendSignaturePacket`: choose kind/IP for a signature we create.
    pub fn outgoing_ip(&self) -> (ChaIpKind, u32) {
        if self.supports_v1() {
            return (ChaIpKind::None, 0);
        }
        if self.local_client_id == 0 || self.local_is_low_id {
            (ChaIpKind::RemoteClient, self.remote_ip)
        } else {
            (ChaIpKind::LocalClient, self.local_client_id)
        }
    }

    /// `VerifyIdent`: reconstruct the IP that must have been signed.
    pub fn expected_ip(&self, kind: ChaIpKind, for_ip: u32) -> Result<u32> {
        match kind {
            ChaIpKind::None => Ok(0),
            ChaIpKind::LocalClient => Ok(for_ip),
            ChaIpKind::RemoteClient => {
                if self.local_client_id == 0 || self.local_is_low_id {
                    Ok(self.local_ip)
                } else {
                    Ok(self.local_client_id)
                }
            }
            ChaIpKind::NoneClient => Ok(0),
        }
    }

    /// IPs that may have been signed for a received v2 signature.
    ///
    /// eMule's `VerifyIdent` uses one value (`dwForIP` or the local public IP).
    /// For `CRYPT_CIP_LOCALCLIENT` a same-NAT peer signs its server client ID,
    /// which the verifier may only know out of band; try both known identifiers
    /// but never more than these two.
    pub fn expected_ip_candidates(&self, kind: ChaIpKind, for_ip: u32) -> Vec<u32> {
        match kind {
            ChaIpKind::LocalClient => {
                let mut out = vec![for_ip];
                if self.peer_client_id != 0 && self.peer_client_id != for_ip {
                    out.push(self.peer_client_id);
                }
                out
            }
            _ => vec![self.expected_ip(kind, for_ip).unwrap_or(0)],
        }
    }
}

/// Possible replies of the `ListenSocket.cpp:1232-1261` dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentAction {
    /// Call `make_public_key_packet`.
    SendPublicKey,
    /// Call `make_signature_packet`.
    SendSignature,
}

// ---------------------------------------------------------------------------
// Minimal unsigned big integer (u32 limbs, little endian). Only the operations
// needed by PKCS#1 v1.5 verify/sign and 384-bit keygen are implemented.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct BigInt(Vec<u32>);

impl BigInt {
    fn zero() -> Self {
        Self(Vec::new())
    }

    fn one() -> Self {
        Self(vec![1])
    }

    fn from_u64(mut v: u64) -> Self {
        let mut limbs = Vec::new();
        while v != 0 {
            limbs.push(v as u32);
            v >>= 32;
        }
        Self(limbs)
    }

    fn from_be_bytes(bytes: &[u8]) -> Self {
        let mut limbs = vec![0u32; (bytes.len() + 3) / 4];
        for (i, &b) in bytes.iter().enumerate() {
            let pos = bytes.len() - 1 - i;
            limbs[pos / 4] |= (b as u32) << (8 * (pos % 4));
        }
        let mut n = Self(limbs);
        n.normalize();
        n
    }

    fn normalize(&mut self) {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }

    fn to_be_bytes(&self) -> Vec<u8> {
        if self.0.is_empty() {
            return vec![0];
        }
        let mut out = vec![0u8; self.0.len() * 4];
        let total = out.len();
        // Limbs are little endian; the last limb is the most significant one.
        for (i, &limb) in self.0.iter().enumerate() {
            let le = limb.to_le_bytes();
            for (k, &byte) in le.iter().enumerate() {
                out[total - 1 - (i * 4 + k)] = byte;
            }
        }
        while out.len() > 1 && out[0] == 0 {
            out.remove(0);
        }
        out
    }

    fn to_be_bytes_padded(&self, len: usize) -> Vec<u8> {
        let bytes = self.to_be_bytes();
        let mut out = vec![0u8; len];
        out[len - bytes.len()..].copy_from_slice(&bytes);
        out
    }

    fn bit_len(&self) -> usize {
        match self.0.last() {
            None => 0,
            Some(&top) => (self.0.len() - 1) * 32 + (32 - top.leading_zeros() as usize),
        }
    }

    fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    fn is_odd(&self) -> bool {
        self.0.first().is_some_and(|l| l & 1 == 1)
    }

    fn bit(&self, index: usize) -> u32 {
        (self.0.get(index / 32).copied().unwrap_or(0) >> (index % 32)) & 1
    }

    fn set_bit(&mut self, index: usize) {
        if self.0.len() <= index / 32 {
            self.0.resize(index / 32 + 1, 0);
        }
        self.0[index / 32] |= 1 << (index % 32);
    }

    fn shl1(&self) -> Self {
        let mut out = Vec::with_capacity(self.0.len() + 1);
        let mut carry = 0u32;
        for &limb in &self.0 {
            out.push((limb << 1) | carry);
            carry = limb >> 31;
        }
        if carry != 0 {
            out.push(carry);
        }
        Self(out)
    }

    fn shl1_with_bit(&self, bit: u32) -> Self {
        let mut out = self.shl1();
        if out.0.is_empty() {
            if bit != 0 {
                out.0.push(bit);
            }
        } else {
            out.0[0] |= bit & 1;
        }
        out
    }

    fn shr1(&self) -> Self {
        let mut out = self.0.clone();
        let mut carry = 0u32;
        for limb in out.iter_mut().rev() {
            let next = *limb & 1;
            *limb = (*limb >> 1) | (carry << 31);
            carry = next;
        }
        let mut n = Self(out);
        n.normalize();
        n
    }

    fn cmp(&self, other: &Self) -> Ordering {
        match self.0.len().cmp(&other.0.len()) {
            Ordering::Equal => {
                for (a, b) in self.0.iter().rev().zip(other.0.iter().rev()) {
                    match a.cmp(b) {
                        Ordering::Equal => continue,
                        ord => return ord,
                    }
                }
                Ordering::Equal
            }
            ord => ord,
        }
    }

    fn add(&self, other: &Self) -> Self {
        let n = self.0.len().max(other.0.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let a = self.0.get(i).copied().unwrap_or(0) as u64;
            let b = other.0.get(i).copied().unwrap_or(0) as u64;
            let sum = a + b + carry;
            out.push(sum as u32);
            carry = sum >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        Self(out)
    }

    /// `self - other`, caller guarantees `self >= other`.
    fn sub(&self, other: &Self) -> Self {
        let mut out = self.0.clone();
        let mut borrow = 0i64;
        for i in 0..out.len() {
            let b = other.0.get(i).copied().unwrap_or(0) as i64;
            let mut v = out[i] as i64 - b - borrow;
            if v < 0 {
                v += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out[i] = v as u32;
        }
        debug_assert_eq!(borrow, 0);
        let mut n = Self(out);
        n.normalize();
        n
    }

    fn mul(&self, other: &Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return Self::zero();
        }
        let mut out = vec![0u32; self.0.len() + other.0.len()];
        for (i, &a) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.0.iter().enumerate() {
                let t = a as u64 * b as u64 + out[i + j] as u64 + carry;
                out[i + j] = t as u32;
                carry = t >> 32;
            }
            let mut k = i + other.0.len();
            while carry != 0 {
                let t = out[k] as u64 + carry;
                out[k] = t as u32;
                carry = t >> 32;
                k += 1;
            }
        }
        let mut n = Self(out);
        n.normalize();
        n
    }

    /// Bitwise long division; fine for 384-bit operands.
    fn div_rem(&self, divisor: &Self) -> (Self, Self) {
        debug_assert!(!divisor.is_zero());
        let mut quotient = Self::zero();
        let mut remainder = Self::zero();
        for i in (0..self.bit_len()).rev() {
            remainder = remainder.shl1_with_bit(self.bit(i));
            if remainder.cmp(divisor) != Ordering::Less {
                remainder = remainder.sub(divisor);
                quotient.set_bit(i);
            }
        }
        (quotient, remainder)
    }

    fn mod_mul(&self, other: &Self, modulus: &Self) -> Self {
        self.mul(other).div_rem(modulus).1
    }

    fn mod_pow(&self, exponent: &Self, modulus: &Self) -> Self {
        let mut result = Self::one();
        let base = self.div_rem(modulus).1;
        for i in (0..exponent.bit_len()).rev() {
            let squared = result.mod_mul(&result, modulus);
            result = squared;
            if exponent.bit(i) != 0 {
                let multiplied = result.mod_mul(&base, modulus);
                result = multiplied;
            }
        }
        result
    }
}

fn big_gcd(mut a: BigInt, mut b: BigInt) -> BigInt {
    while !b.is_zero() {
        let r = a.div_rem(&b).1;
        a = b;
        b = r;
    }
    a
}

/// Signed big integer used only by the extended Euclidean algorithm.
#[derive(Clone, Debug)]
struct SignedBig {
    mag: BigInt,
    neg: bool,
}

impl SignedBig {
    fn zero() -> Self {
        Self {
            mag: BigInt::zero(),
            neg: false,
        }
    }

    fn one() -> Self {
        Self {
            mag: BigInt::one(),
            neg: false,
        }
    }

    fn negate(&self) -> Self {
        Self {
            mag: self.mag.clone(),
            neg: !self.neg && !self.mag.is_zero(),
        }
    }

    fn add(&self, other: &Self) -> Self {
        if self.neg == other.neg {
            Self {
                mag: self.mag.add(&other.mag),
                neg: self.neg,
            }
        } else {
            match self.mag.cmp(&other.mag) {
                Ordering::Greater => Self {
                    mag: self.mag.sub(&other.mag),
                    neg: self.neg,
                },
                Ordering::Less => Self {
                    mag: other.mag.sub(&self.mag),
                    neg: other.neg,
                },
                Ordering::Equal => Self::zero(),
            }
        }
    }

    fn sub(&self, other: &Self) -> Self {
        self.add(&other.negate())
    }

    fn mul_big(&self, other: &BigInt) -> Self {
        Self {
            mag: self.mag.mul(other),
            neg: self.neg && !other.is_zero(),
        }
    }

    /// Least non-negative residue modulo `m`.
    fn rem_euclid(&self, m: &BigInt) -> BigInt {
        let r = self.mag.div_rem(m).1;
        if self.neg && !r.is_zero() {
            m.sub(&r)
        } else {
            r
        }
    }
}

fn big_mod_inverse(a: &BigInt, m: &BigInt) -> Option<BigInt> {
    let mut old_r = a.clone();
    let mut r = m.clone();
    // old_s is the coefficient of `a` in old_r = old_s*a + old_t*m.
    let mut old_s = SignedBig::one();
    let mut s = SignedBig::zero();
    while !r.is_zero() {
        let q = old_r.div_rem(&r).0;
        let next_r = old_r.sub(&q.mul(&r));
        old_r = r;
        r = next_r;
        let next_s = old_s.sub(&s.mul_big(&q));
        old_s = s;
        s = next_s;
    }
    if old_r != BigInt::one() {
        return None;
    }
    Some(old_s.rem_euclid(m))
}

// ---------------------------------------------------------------------------
// DER / X.509 SubjectPublicKeyInfo (Crypto++ CryptoMaterial::Save format)
// ---------------------------------------------------------------------------

fn der_length(len: usize) -> Vec<u8> {
    if len < 0x80 {
        return vec![len as u8];
    }
    let bytes = len.to_be_bytes();
    let start = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len() - 1);
    let mut out = vec![0x80 | (bytes.len() - start) as u8];
    out.extend_from_slice(&bytes[start..]);
    out
}

fn der_tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend_from_slice(&der_length(value.len()));
    out.extend_from_slice(value);
    out
}

fn der_integer(value: &BigInt) -> Vec<u8> {
    let mut bytes = value.to_be_bytes();
    if bytes.is_empty() {
        bytes.push(0);
    }
    if bytes[0] & 0x80 != 0 {
        bytes.insert(0, 0);
    }
    der_tlv(0x02, &bytes)
}

fn encode_spki(n: &BigInt, e: &BigInt) -> Result<Vec<u8>> {
    // OID rsaEncryption (1.2.840.113549.1.1.1) + NULL, as in cryptopp/asn.cpp.
    let algorithm = der_tlv(
        0x30,
        &[
            0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
        ],
    );
    let mut rsa_body = der_integer(n);
    rsa_body.extend_from_slice(&der_integer(e));
    let rsa_public_key = der_tlv(0x30, &rsa_body);
    let mut bit_string_body = vec![0u8]; // unused bits
    bit_string_body.extend_from_slice(&rsa_public_key);
    let mut body = algorithm;
    body.extend_from_slice(&der_tlv(0x03, &bit_string_body));
    Ok(der_tlv(0x30, &body))
}

struct DerReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> DerReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn is_empty(&self) -> bool {
        self.pos == self.bytes.len()
    }

    fn read(&mut self, tag: u8, what: &'static str) -> Result<&'a [u8]> {
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != tag {
            return Err(SecureIdentError::MalformedPublicKey(what));
        }
        self.pos += 1;
        let first = *self
            .bytes
            .get(self.pos)
            .ok_or(SecureIdentError::MalformedPublicKey(what))?;
        self.pos += 1;
        let len = if first < 0x80 {
            first as usize
        } else {
            let count = (first & 0x7f) as usize;
            if count == 0 || count > 4 || self.pos + count > self.bytes.len() {
                return Err(SecureIdentError::MalformedPublicKey(what));
            }
            let mut value = 0usize;
            for _ in 0..count {
                value = (value << 8) | self.bytes[self.pos] as usize;
                self.pos += 1;
            }
            value
        };
        if self.pos + len > self.bytes.len() {
            return Err(SecureIdentError::MalformedPublicKey(what));
        }
        let value = &self.bytes[self.pos..self.pos + len];
        self.pos += len;
        Ok(value)
    }
}

fn der_read_integer(bytes: &[u8]) -> Result<BigInt> {
    if bytes.is_empty() || bytes[0] & 0x80 != 0 {
        return Err(SecureIdentError::MalformedPublicKey("negative INTEGER"));
    }
    let start = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len());
    Ok(BigInt::from_be_bytes(&bytes[start..]))
}

#[derive(Clone, Debug)]
struct RsaPublicKey {
    n: BigInt,
    e: BigInt,
}

fn parse_spki(der: &[u8]) -> Result<RsaPublicKey> {
    if der.len() > MAXPUBKEYSIZE {
        return Err(SecureIdentError::KeyTooLong { len: der.len() });
    }
    let mut outer = DerReader::new(der);
    let spki = outer.read(0x30, "missing SubjectPublicKeyInfo SEQUENCE")?;
    if !outer.is_empty() {
        return Err(SecureIdentError::MalformedPublicKey(
            "trailing bytes after SubjectPublicKeyInfo",
        ));
    }
    let mut seq = DerReader::new(spki);
    let algorithm = seq.read(0x30, "missing AlgorithmIdentifier")?;
    let mut alg = DerReader::new(algorithm);
    let oid = alg.read(0x06, "missing algorithm OID")?;
    if oid != [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01] {
        return Err(SecureIdentError::MalformedPublicKey("not rsaEncryption"));
    }
    let params = alg.read(0x05, "missing NULL algorithm parameters")?;
    if !params.is_empty() || !alg.is_empty() {
        return Err(SecureIdentError::MalformedPublicKey(
            "bad algorithm parameters",
        ));
    }
    let bit_string = seq.read(0x03, "missing subjectPublicKey BIT STRING")?;
    if !seq.is_empty() {
        return Err(SecureIdentError::MalformedPublicKey(
            "trailing bytes in SubjectPublicKeyInfo",
        ));
    }
    if bit_string.first() != Some(&0) {
        return Err(SecureIdentError::MalformedPublicKey(
            "BIT STRING has unused bits",
        ));
    }
    let mut rsa = DerReader::new(&bit_string[1..]);
    let rsa_body = rsa.read(0x30, "missing RSAPublicKey SEQUENCE")?;
    if !rsa.is_empty() {
        return Err(SecureIdentError::MalformedPublicKey(
            "trailing bytes after RSAPublicKey",
        ));
    }
    let mut fields = DerReader::new(rsa_body);
    let n = der_read_integer(fields.read(0x02, "missing modulus")?)?;
    let e = der_read_integer(fields.read(0x02, "missing public exponent")?)?;
    if !fields.is_empty() {
        return Err(SecureIdentError::MalformedPublicKey(
            "extra INTEGER in RSAPublicKey",
        ));
    }
    if n.is_zero() || n.bit_len() > RSAKEYSIZE || !n.is_odd() {
        return Err(SecureIdentError::MalformedPublicKey("invalid modulus"));
    }
    if e.is_zero() || !e.is_odd() || e.cmp(&BigInt::from_u64(3)) == Ordering::Less || e.cmp(&n) != Ordering::Less {
        return Err(SecureIdentError::MalformedPublicKey(
            "invalid public exponent",
        ));
    }
    Ok(RsaPublicKey { n, e })
}

// ---------------------------------------------------------------------------
// SHA-1 / PKCS#1 v1.5. Kept local so the file builds without the crate root.
// ---------------------------------------------------------------------------

/// SHA-1 (FIPS 180-4), identical to `crate::sha1::sha1`.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, slot) in w.iter_mut().enumerate().take(16) {
            *slot = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn emsa_pkcs1_v15_sha1(message: &[u8], k: usize) -> Result<Vec<u8>> {
    let mut t = SHA1_DIGESTINFO_PREFIX.to_vec();
    t.extend_from_slice(&sha1(message));
    if k < t.len() + 11 {
        return Err(SecureIdentError::SigningFailed("modulus too short for DigestInfo"));
    }
    let mut em = vec![0xffu8; k];
    em[0] = 0;
    em[1] = 1;
    em[k - t.len() - 1] = 0;
    em[k - t.len()..].copy_from_slice(&t);
    Ok(em)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode_with_breaks(raw: &[u8]) -> String {
    let mut out = String::new();
    let mut col = 0usize;
    let mut i = 0usize;
    while i < raw.len() {
        let a = raw[i];
        let b = raw.get(i + 1).copied().unwrap_or(0);
        let c = raw.get(i + 2).copied().unwrap_or(0);
        let n = ((a as u32) << 16) | ((b as u32) << 8) | c as u32;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(if i + 1 < raw.len() { B64[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if i + 2 < raw.len() { B64[(n & 63) as usize] as char } else { '=' });
        col += 4;
        if col == 76 && i + 3 < raw.len() {
            out.push('\n');
            col = 0;
        }
        i += 3;
    }
    out.push('\n');
    out
}

fn base64_decode(text: &[u8]) -> Result<Vec<u8>> {
    fn value(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            b'=' => Some(64),
            _ => None,
        }
    }
    let mut quad = Vec::new();
    let mut out = Vec::new();
    for &b in text {
        if b.is_ascii_whitespace() {
            continue;
        }
        let v = value(b).ok_or(SecureIdentError::InvalidBase64)?;
        quad.push(v);
        if quad.len() == 4 {
            if quad[0] >= 64 || quad[1] >= 64 {
                return Err(SecureIdentError::InvalidBase64);
            }
            let n = ((quad[0] as u32) << 18)
                | ((quad[1] as u32) << 12)
                | ((quad[2].min(63) as u32) << 6)
                | quad[3].min(63) as u32;
            out.push((n >> 16) as u8);
            if quad[2] < 64 {
                out.push((n >> 8) as u8);
            }
            if quad[3] < 64 {
                out.push(n as u8);
            }
            quad.clear();
        }
    }
    if !quad.is_empty() {
        return Err(SecureIdentError::InvalidBase64);
    }
    Ok(out)
}

struct DerCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> DerCursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn take_tlv(&mut self, expected: u8) -> Result<&'a [u8]> {
        if self.pos + 2 > self.data.len() || self.data[self.pos] != expected {
            return Err(SecureIdentError::MalformedDer("unexpected DER tag"));
        }
        let first = self.data[self.pos + 1];
        let (len, header) = if first & 0x80 == 0 {
            (first as usize, 2usize)
        } else {
            let n = (first & 0x7f) as usize;
            if n == 0 || n > 4 || self.pos + 2 + n > self.data.len() {
                return Err(SecureIdentError::MalformedDer("invalid DER length"));
            }
            let mut len = 0usize;
            for &b in &self.data[self.pos + 2..self.pos + 2 + n] {
                len = (len << 8) | b as usize;
            }
            (len, 2 + n)
        };
        let start = self.pos + header;
        let end = start.checked_add(len).ok_or(SecureIdentError::MalformedDer("DER length overflow"))?;
        if end > self.data.len() {
            return Err(SecureIdentError::MalformedDer("DER value past end"));
        }
        self.pos = end;
        Ok(&self.data[start..end])
    }

    fn take_sequence(&mut self) -> Result<&'a [u8]> {
        self.take_tlv(0x30)
    }

    fn take_integer(&mut self) -> Result<BigInt> {
        let bytes = self.take_tlv(0x02)?;
        if bytes.is_empty() {
            return Err(SecureIdentError::MalformedDer("empty DER integer"));
        }
        Ok(BigInt::from_be_bytes(bytes))
    }
}

/// RSA keypair. `public_key_der` is exactly the blob sent in `OP_PUBLICKEY`.
#[derive(Clone, Debug)]
pub struct RsaKeyPair {
    modulus: BigInt,
    public_exponent: BigInt,
    private_exponent: BigInt,
    prime1: Option<BigInt>,
    prime2: Option<BigInt>,
    public_key_der: Vec<u8>,
}

impl RsaKeyPair {
    /// Build a keypair from externally generated components (the production
    /// equivalent of loading Crypto++'s base64 `cryptkey.dat`). CRT primes are
    /// optional because public-component-only test vectors do not carry them.
    pub fn from_components(modulus: &[u8], public_exponent: u64, private_exponent: &[u8]) -> Result<Self> {
        let n = BigInt::from_be_bytes(modulus);
        let d = BigInt::from_be_bytes(private_exponent);
        if n.bit_len() != RSAKEYSIZE {
            return Err(SecureIdentError::InvalidKeyComponent("modulus must be 384 bits"));
        }
        if public_exponent < 3 || public_exponent % 2 == 0 {
            return Err(SecureIdentError::InvalidKeyComponent("invalid public exponent"));
        }
        let e = BigInt::from_u64(public_exponent);
        if e.cmp(&n) != Ordering::Less || d.is_zero() || d.cmp(&n) != Ordering::Less {
            return Err(SecureIdentError::InvalidKeyComponent("exponent out of range"));
        }
        let public_key_der = encode_spki(&n, &e)?;
        Ok(Self {
            modulus: n,
            public_exponent: e,
            private_exponent: d,
            prime1: None,
            prime2: None,
            public_key_der,
        })
    }

    /// Build a full keypair from all PKCS#1 private-key components.
    pub fn from_private_components(
        modulus: &[u8],
        public_exponent: u64,
        private_exponent: &[u8],
        prime1: &[u8],
        prime2: &[u8],
    ) -> Result<Self> {
        let mut key = Self::from_components(modulus, public_exponent, private_exponent)?;
        let p = BigInt::from_be_bytes(prime1);
        let q = BigInt::from_be_bytes(prime2);
        if p.is_zero() || q.is_zero() || p == q || p.mul(&q) != key.modulus {
            return Err(SecureIdentError::InvalidKeyComponent("CRT primes do not match modulus"));
        }
        key.prime1 = Some(p);
        key.prime2 = Some(q);
        Ok(key)
    }

    /// The Crypto++ `CryptoMaterial::Save` blob carried by `OP_PUBLICKEY`.
    pub fn public_key_der(&self) -> &[u8] {
        &self.public_key_der
    }

    /// Modulus as big-endian bytes (48 bytes for a 384-bit key).
    pub fn modulus_bytes(&self) -> Vec<u8> {
        self.modulus.to_be_bytes_padded(RSA_MODULUS_BYTES)
    }

    /// Public exponent (Crypto++ default for `Initialize(rng, 384)` is 17).
    pub fn public_exponent(&self) -> u64 {
        let bytes = self.public_exponent.to_be_bytes();
        bytes.iter().fold(0u64, |acc, &b| (acc << 8) | b as u64)
    }

    /// `CClientCreditsList::CreateSignature` core: PKCS#1 v1.5 SHA-1 signature
    /// of `message` with this private key.
    pub fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        let k = (self.modulus.bit_len() + 7) / 8;
        let em = emsa_pkcs1_v15_sha1(message, k)?;
        let m = BigInt::from_be_bytes(&em);
        if m.cmp(&self.modulus) != Ordering::Less {
            return Err(SecureIdentError::SigningFailed("encoded message >= modulus"));
        }
        Ok(m.mod_pow(&self.private_exponent, &self.modulus)
            .to_be_bytes_padded(k))
    }

    /// Crypto++ `InvertibleRSAFunction::DEREncode` / eMule `cryptkey.dat`:
    /// PKCS#1 `RSAPrivateKey` DER, base64-encoded with 76-column line breaks.
    pub fn to_cryptkey_base64(&self) -> Result<String> {
        let (p, q) = match (&self.prime1, &self.prime2) {
            (Some(p), Some(q)) => (p, q),
            _ => return Err(SecureIdentError::InvalidKeyComponent("CRT primes unavailable")),
        };
        let p1 = p.sub(&BigInt::one());
        let q1 = q.sub(&BigInt::one());
        let d_p = self.private_exponent.div_rem(&p1).1;
        let d_q = self.private_exponent.div_rem(&q1).1;
        let q_inv = big_mod_inverse(q, p)
            .ok_or(SecureIdentError::InvalidKeyComponent("q not invertible mod p"))?;
        let mut body = Vec::new();
        body.extend_from_slice(&der_integer(&BigInt::zero()));
        body.extend_from_slice(&der_integer(&self.modulus));
        body.extend_from_slice(&der_integer(&self.public_exponent));
        body.extend_from_slice(&der_integer(&self.private_exponent));
        body.extend_from_slice(&der_integer(p));
        body.extend_from_slice(&der_integer(q));
        body.extend_from_slice(&der_integer(&d_p));
        body.extend_from_slice(&der_integer(&d_q));
        body.extend_from_slice(&der_integer(&q_inv));
        // Crypto++ `InvertibleRSAFunction::DEREncode` writes PKCS#8
        // PrivateKeyInfo, not a bare PKCS#1 RSAPrivateKey. eMule's
        // `RSASSA_PKCS1v15_SHA_Signer(filesource)` expects this exact shape.
        let pkcs1 = der_tlv(0x30, &body);
        let algorithm = der_tlv(
            0x30,
            &[
                0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
            ],
        );
        let mut pkcs8 = Vec::new();
        pkcs8.extend_from_slice(&der_integer(&BigInt::zero()));
        pkcs8.extend_from_slice(&algorithm);
        pkcs8.extend_from_slice(&der_tlv(0x04, &pkcs1));
        let der = der_tlv(0x30, &pkcs8);
        Ok(base64_encode_with_breaks(&der))
    }

    /// Parse the base64 PKCS#1 `cryptkey.dat` written by eMule 0.60d.
    pub fn from_cryptkey_file(text: &[u8]) -> Result<Self> {
        let der = base64_decode(text)?;
        let mut cur = DerCursor::new(&der);
        let outer = cur.take_sequence()?;
        if !cur.at_end() {
            return Err(SecureIdentError::MalformedDer("trailing cryptkey bytes"));
        }
        let mut top = DerCursor::new(outer);
        let version = top.take_integer()?;
        if version != BigInt::zero() {
            return Err(SecureIdentError::MalformedDer("unsupported private-key version"));
        }
        // eMule/Crypto++ writes PKCS#8 PrivateKeyInfo; accept a bare PKCS#1
        // key as well for externally generated test vectors.
        let private_der: Vec<u8> = if top.data.get(top.pos) == Some(&0x30) {
            let _algorithm = top.take_sequence()?;
            top.take_tlv(0x04)?.to_vec()
        } else {
            outer.to_vec()
        };
        let mut pkcs1 = DerCursor::new(&private_der);
        let private_fields = pkcs1.take_sequence()?;
        let mut fields = DerCursor::new(private_fields);
        let _pkcs1_version = fields.take_integer()?;
        let n = fields.take_integer()?;
        let e = fields.take_integer()?;
        let d = fields.take_integer()?;
        let p = fields.take_integer()?;
        let q = fields.take_integer()?;
        let _dp = fields.take_integer()?;
        let _dq = fields.take_integer()?;
        let _qinv = fields.take_integer()?;
        if !fields.at_end() {
            return Err(SecureIdentError::MalformedDer("extra private-key fields"));
        }
        let e_u64 = {
            let bytes = e.to_be_bytes();
            if bytes.len() > 8 {
                return Err(SecureIdentError::MalformedDer("public exponent too large"));
            }
            bytes.iter().fold(0u64, |acc, &b| (acc << 8) | b as u64)
        };
        Self::from_private_components(
            &n.to_be_bytes_padded(RSA_MODULUS_BYTES),
            e_u64,
            &d.to_be_bytes(),
            &p.to_be_bytes(),
            &q.to_be_bytes(),
        )
    }
}

/// Verify a PKCS#1 v1.5 SHA-1 signature over `message`.
///
/// Returns `Ok(false)` (never `Ok(true)`) for a bad signature, even if the
/// signature is well formed. Malformed keys / lengths are `Err`.
pub fn verify_signature(public_key_der: &[u8], message: &[u8], signature: &[u8]) -> Result<bool> {
    let key = parse_spki(public_key_der)?;
    let k = (key.n.bit_len() + 7) / 8;
    if signature.len() != k {
        return Err(SecureIdentError::SignatureLengthMismatch {
            expected: k,
            got: signature.len(),
        });
    }
    let s = BigInt::from_be_bytes(signature);
    if s.cmp(&key.n) != Ordering::Less {
        return Ok(false);
    }
    let em = s.mod_pow(&key.e, &key.n).to_be_bytes_padded(k);
    let expected = emsa_pkcs1_v15_sha1(message, k)?;
    Ok(em == expected)
}

/// Small deterministic PRNG used only by `generate_keypair` (xorshift64*).
/// This is **not** a CSPRNG; see the module-level honesty note.
#[derive(Debug)]
struct XorShift {
    state: u64,
}

trait RandomBits {
    fn random_big(&mut self, bits: usize) -> Result<BigInt>;
}

impl XorShift {
    fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { 0x9e37_79b9_7f4a_7c15 } else { seed },
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

}

impl RandomBits for XorShift {
    fn random_big(&mut self, bits: usize) -> Result<BigInt> {
        let mut n = BigInt::zero();
        for i in 0..bits {
            if self.next_u64() & 1 != 0 {
                n.set_bit(i);
            }
        }
        Ok(n)
    }
}

#[cfg(windows)]
fn os_random_bytes(out: &mut [u8]) -> Result<()> {
    #[link(name = "advapi32")]
    extern "system" {
        fn SystemFunction036(buffer: *mut u8, length: u32) -> u8;
    }
    if out.is_empty() {
        return Ok(());
    }
    let ok = unsafe { SystemFunction036(out.as_mut_ptr(), out.len() as u32) };
    if ok == 0 { Err(SecureIdentError::RandomSource) } else { Ok(()) }
}

#[cfg(not(windows))]
fn os_random_bytes(out: &mut [u8]) -> Result<()> {
    use std::io::Read as _;
    let mut file = std::fs::File::open("/dev/urandom").map_err(|_| SecureIdentError::RandomSource)?;
    file.read_exact(out).map_err(|_| SecureIdentError::RandomSource)
}

struct OsRng;

impl RandomBits for OsRng {
    fn random_big(&mut self, bits: usize) -> Result<BigInt> {
        let len = (bits + 7) / 8;
        let mut bytes = vec![0u8; len];
        os_random_bytes(&mut bytes)?;
        let extra = len * 8 - bits;
        if extra > 0 {
            bytes[0] &= 0xffu8 >> extra;
        }
        Ok(BigInt::from_be_bytes(&bytes))
    }
}

fn is_probable_prime<R: RandomBits>(n: &BigInt, rng: &mut R) -> Result<bool> {
    if n.bit_len() < 2 {
        return Ok(false);
    }
    for small in [2u64, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37] {
        let s = BigInt::from_u64(small);
        if n.div_rem(&s).1.is_zero() {
            return Ok(n == &s);
        }
    }
    let n_minus_one = n.sub(&BigInt::one());
    let mut d = n_minus_one.clone();
    let mut r = 0usize;
    while d.bit(0) == 0 {
        d = d.shr1();
        r += 1;
    }
    let mut bases = vec![
        BigInt::from_u64(2),
        BigInt::from_u64(3),
        BigInt::from_u64(5),
        BigInt::from_u64(7),
        BigInt::from_u64(11),
        BigInt::from_u64(13),
        BigInt::from_u64(17),
        BigInt::from_u64(19),
        BigInt::from_u64(23),
        BigInt::from_u64(29),
        BigInt::from_u64(31),
        BigInt::from_u64(37),
    ];
    for _ in 0..16 {
        let mut witness = rng.random_big(n.bit_len())?.div_rem(&n_minus_one).1;
        witness = witness.add(&BigInt::from_u64(2));
        bases.push(witness);
    }
    for base in bases {
        if base.cmp(&n_minus_one) != Ordering::Less {
            continue;
        }
        let mut x = base.mod_pow(&d, n);
        if x == BigInt::one() || x == n_minus_one {
            continue;
        }
        let mut passed = false;
        for _ in 1..r {
            x = x.mod_mul(&x, n);
            if x == n_minus_one {
                passed = true;
                break;
            }
        }
        if !passed {
            return Ok(false);
        }
    }
    Ok(true)
}

fn generate_prime<R: RandomBits>(bits: usize, rng: &mut R) -> Result<BigInt> {
    loop {
        let mut candidate = rng.random_big(bits)?;
        candidate.set_bit(bits - 1);
        candidate.set_bit(0);
        if is_probable_prime(&candidate, rng)? {
            return Ok(candidate);
        }
    }
}

fn generate_keypair_with<R: RandomBits>(mut rng: R) -> Result<RsaKeyPair> {
    let e = BigInt::from_u64(17);
    for _ in 0..20_000 {
        let p = generate_prime(RSAKEYSIZE / 2, &mut rng)?;
        let p_minus_one = p.sub(&BigInt::one());
        if big_gcd(e.clone(), p_minus_one.clone()) != BigInt::one() {
            continue;
        }
        let q = generate_prime(RSAKEYSIZE / 2, &mut rng)?;
        if p == q {
            continue;
        }
        let q_minus_one = q.sub(&BigInt::one());
        let phi = p_minus_one.mul(&q_minus_one);
        if big_gcd(e.clone(), phi.clone()) != BigInt::one() {
            continue;
        }
        let n = p.mul(&q);
        if n.bit_len() != RSAKEYSIZE {
            continue;
        }
        if let Some(d) = big_mod_inverse(&e, &phi) {
            let public_key_der = encode_spki(&n, &e)?;
            return Ok(RsaKeyPair {
                modulus: n,
                public_exponent: e,
                private_exponent: d,
                prime1: Some(p),
                prime2: Some(q),
                public_key_der,
            });
        }
    }
    Err(SecureIdentError::KeygenExhausted)
}

/// Deterministic self-test helper; the xorshift stream is **not** a CSPRNG.
pub fn generate_keypair(seed: u64) -> Result<RsaKeyPair> {
    generate_keypair_with(XorShift::new(seed))
}

/// Production equivalent of `CClientCreditsList::CreateKeyPair()`: OS CSPRNG
/// primes, Crypto++ default `e = 17`, and a keypair that can be serialized to
/// a real eMule `cryptkey.dat` via [`RsaKeyPair::to_cryptkey_base64`].
pub fn generate_keypair_os_random() -> Result<RsaKeyPair> {
    generate_keypair_with(OsRng)
}

// ---------------------------------------------------------------------------
// Wire codecs (payloads only)
// ---------------------------------------------------------------------------

/// Encode an `OP_PUBLICKEY` payload: `<len 1><pubkey len>`.
pub fn encode_public_key_packet(public_key_der: &[u8]) -> Result<Vec<u8>> {
    if public_key_der.is_empty() || public_key_der.len() > MAXPUBKEYSIZE {
        return Err(SecureIdentError::KeyTooLong {
            len: public_key_der.len(),
        });
    }
    let mut out = Vec::with_capacity(public_key_der.len() + 1);
    out.push(public_key_der.len() as u8);
    out.extend_from_slice(public_key_der);
    Ok(out)
}

/// Decode an `OP_PUBLICKEY` payload with eMule's size checks
/// (`BaseClient.cpp:1940-1942`).
pub fn decode_public_key_packet(payload: &[u8]) -> Result<&[u8]> {
    if payload.len() < MIN_IDENT_PACKET || payload.len() > MAX_IDENT_PACKET {
        return Err(SecureIdentError::MalformedPacket("public key packet size"));
    }
    if payload[0] as usize != payload.len() - 1 {
        return Err(SecureIdentError::MalformedPacket("public key length mismatch"));
    }
    let key = &payload[1..];
    // Reject blobs that cannot possibly be a 384-bit Crypto++ SPKI, without
    // fully parsing here (SetSecureIdent stores unverified keys as-is).
    if key.len() > MAXPUBKEYSIZE {
        return Err(SecureIdentError::KeyTooLong { len: key.len() });
    }
    Ok(key)
}

/// Result of decoding an `OP_SIGNATURE` payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignaturePacket<'a> {
    pub signature: &'a [u8],
    pub kind: ChaIpKind,
}

/// Encode an `OP_SIGNATURE` payload: `<len 1><sig len><sig>[<sigIPused 1> for v2]`.
pub fn encode_signature_packet(signature: &[u8], kind: ChaIpKind) -> Result<Vec<u8>> {
    if signature.is_empty() || signature.len() > u8::MAX as usize {
        return Err(SecureIdentError::SigningFailed("invalid signature length"));
    }
    let mut out = Vec::with_capacity(signature.len() + 2);
    out.push(signature.len() as u8);
    out.extend_from_slice(signature);
    if kind != ChaIpKind::None {
        out.push(kind.as_u8());
    }
    Ok(out)
}

/// Decode an `OP_SIGNATURE` payload, mirroring `BaseClient.cpp:1965-1986`.
/// v2 is accepted only when the remote client advertised bit 1.
pub fn decode_signature_packet(payload: &[u8], supports_v2: bool) -> Result<SignaturePacket<'_>> {
    if payload.len() < MIN_IDENT_PACKET || payload.len() > MAX_IDENT_PACKET {
        return Err(SecureIdentError::MalformedPacket("signature packet size"));
    }
    let sig_len = payload[0] as usize;
    if sig_len == payload.len() - 1 {
        Ok(SignaturePacket {
            signature: &payload[1..],
            kind: ChaIpKind::None,
        })
    } else if sig_len == payload.len() - 2 && supports_v2 {
        Ok(SignaturePacket {
            signature: &payload[1..payload.len() - 1],
            kind: ChaIpKind::from_u8(payload[payload.len() - 1])?,
        })
    } else {
        Err(SecureIdentError::MalformedPacket("signature length/kind mismatch"))
    }
}

/// Encode an `OP_SECIDENTSTATE` payload: `<state 1><challenge 4 LE>`.
pub fn encode_sec_ident_state_packet(state: SecureIdentState, challenge: u32) -> Result<[u8; 5]> {
    if challenge == 0 {
        return Err(SecureIdentError::InvalidChallenge);
    }
    let mut out = [0u8; 5];
    out[0] = state.as_u8();
    out[1..].copy_from_slice(&challenge.to_le_bytes());
    Ok(out)
}

/// Decode an `OP_SECIDENTSTATE` payload. Unknown state values are returned
/// unchanged (eMule's switch has no `default`, but still stores the challenge).
pub fn decode_sec_ident_state_packet(payload: &[u8]) -> Result<(u8, u32)> {
    if payload.len() != 5 {
        return Err(SecureIdentError::MalformedPacket("sec ident state must be 5 bytes"));
    }
    let challenge = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]);
    Ok((payload[0], challenge))
}

// ---------------------------------------------------------------------------
// Credit state and session state machine
// ---------------------------------------------------------------------------

/// `CClientCredits`: the per-userhash credit record. The peer public key stored
/// here is untrusted until `record_verification` is called with `ok == true`.
#[derive(Clone, Debug)]
pub struct ClientCredits {
    user_hash: [u8; 16],
    secure_ident: Vec<u8>,
    pinned_key_size: u8,
    ident_state: IdentState,
    challenge_for: u32,
    challenge_from: u32,
    ident_ip: u32,
}

impl ClientCredits {
    /// `CClientCredits::CClientCredits(const uchar *key)` -> `InitalizeIdent()`
    /// with `nKeySize == 0`: `IS_NOTAVAILABLE`.
    pub fn new(user_hash: [u8; 16]) -> Self {
        Self {
            user_hash,
            secure_ident: Vec::new(),
            pinned_key_size: 0,
            ident_state: IdentState::NotAvailable,
            challenge_for: 0,
            challenge_from: 0,
            ident_ip: 0,
        }
    }

    /// `CClientCredits::CClientCredits(CreditStruct*)` with `nKeySize != 0`:
    /// `IS_IDNEEDED` (key known from `clients.met` but not verified this session).
    pub fn from_stored(user_hash: [u8; 16], pinned_key: &[u8]) -> Result<Self> {
        if pinned_key.is_empty() || pinned_key.len() > MAXPUBKEYSIZE {
            return Err(SecureIdentError::KeyTooLong {
                len: pinned_key.len(),
            });
        }
        let mut credits = Self::new(user_hash);
        credits.secure_ident = pinned_key.to_vec();
        credits.pinned_key_size = pinned_key.len() as u8;
        credits.ident_state = IdentState::IdNeeded;
        Ok(credits)
    }

    /// 16-byte userhash (MD4 client key).
    pub fn user_hash(&self) -> &[u8; 16] {
        &self.user_hash
    }

    /// `GetSecureIdent()`: the candidate public key blob, trusted or not.
    pub fn secure_ident(&self) -> &[u8] {
        &self.secure_ident
    }

    /// `GetSecIDKeyLen()`.
    pub fn secure_ident_len(&self) -> u8 {
        self.secure_ident.len() as u8
    }

    /// `m_dwCryptRndChallengeFor` (challenge we sent, peer must sign).
    pub fn challenge_for(&self) -> u32 {
        self.challenge_for
    }

    /// `m_dwCryptRndChallengeFrom` (challenge peer sent, we must sign).
    pub fn challenge_from(&self) -> u32 {
        self.challenge_from
    }

    /// `m_dwCryptRndChallengeFor`: the challenge we generated in `OP_SECIDENTSTATE`
    /// (state 2) and require the peer to sign. Production callers that generated
    /// the challenge themselves set this after building the `0x87` packet, exactly
    /// as `CUpDownClient::SendSecIdentStatePacket` stores it on the credit record.
    pub fn set_challenge_for(&mut self, challenge: u32) -> Result<()> {
        if challenge == 0 {
            return Err(SecureIdentError::InvalidChallenge);
        }
        self.challenge_for = challenge;
        Ok(())
    }

    /// `CClientCredits::SetSecureIdent`: only while no key is pinned; an
    /// already-pinned public key can never be replaced.
    pub fn set_secure_ident(&mut self, key: &[u8]) -> Result<()> {
        if key.is_empty() || key.len() > MAXPUBKEYSIZE {
            return Err(SecureIdentError::KeyTooLong { len: key.len() });
        }
        if self.pinned_key_size != 0 {
            return Err(SecureIdentError::KeyAlreadyPinned);
        }
        self.secure_ident = key.to_vec();
        self.ident_state = IdentState::IdNeeded;
        Ok(())
    }

    /// `GetCurrentIdentState(dwForIP)`: verified identity is pinned to the IP
    /// seen during verification; any other IP is `IS_IDBADGUY`.
    pub fn get_current_ident_state(&self, for_ip: u32) -> IdentState {
        if self.ident_state != IdentState::Identified {
            return self.ident_state;
        }
        if for_ip == self.ident_ip {
            IdentState::Identified
        } else {
            IdentState::IdBadGuy
        }
    }

    /// Internal state transition used by `VerifyIdent`. Hardening: the
    /// challenge is consumed on success so it cannot be replayed from another IP.
    fn record_verification(&mut self, ok: bool, for_ip: u32) {
        if ok {
            if self.pinned_key_size == 0 {
                self.pinned_key_size = self.secure_ident.len() as u8;
            }
            self.ident_state = IdentState::Identified;
            self.ident_ip = for_ip;
            self.challenge_for = 0;
        } else if self.ident_state == IdentState::IdNeeded {
            self.ident_state = IdentState::IdFailed;
        }
    }
}

/// `CUpDownClient::HasPassedSecureIdent(bPassIfUnavailable)`.
pub fn has_passed_secure_ident(
    credits: &ClientCredits,
    for_ip: u32,
    pass_if_unavailable: bool,
) -> bool {
    let state = credits.get_current_ident_state(for_ip);
    state == IdentState::Identified
        || (pass_if_unavailable && state == IdentState::NotAvailable)
}

/// Per-connection `m_SecureIdentState` machine. Never creates a trusted state
/// by itself: only `on_signature` can call `ClientCredits::record_verification`.
#[derive(Clone, Debug)]
pub struct SecureIdentSession {
    state: SecureIdentState,
    support_flags: u8,
    last_signature_ip: u32,
}

impl SecureIdentSession {
    /// `m_SecureIdentState = IS_UNAVAILABLE`, `m_dwLastSignatureIP = 0`.
    pub fn new(support_flags: u8) -> Self {
        Self {
            state: SecureIdentState::Unavailable,
            support_flags,
            last_signature_ip: 0,
        }
    }

    /// `GetSecureIdentState()`.
    pub fn state(&self) -> SecureIdentState {
        self.state
    }

    /// `m_bySupportSecIdent`.
    pub fn support_flags(&self) -> u8 {
        self.support_flags
    }

    /// `m_dwLastSignatureIP` (0 means none yet).
    pub fn last_signature_ip(&self) -> u32 {
        self.last_signature_ip
    }

    /// `SendSecIdentStatePacket`: returns `None` when eMule would not send a
    /// packet (state 0). `challenge` is `rand() + 1` in eMule and must be nonzero.
    pub fn make_sec_ident_state_packet(
        &mut self,
        credits: &ClientCredits,
        crypto_available: bool,
        for_ip: u32,
        challenge: u32,
    ) -> Result<Option<[u8; 5]>> {
        let requested = if !crypto_available {
            SecureIdentState::Unavailable
        } else if credits.secure_ident_len() == 0 {
            SecureIdentState::KeyAndSignatureNeeded
        } else if self.last_signature_ip != for_ip {
            SecureIdentState::SignatureNeeded
        } else {
            SecureIdentState::Unavailable
        };
        if requested == SecureIdentState::Unavailable {
            return Ok(None);
        }
        Ok(Some(encode_sec_ident_state_packet(requested, challenge)?))
    }

    /// `SendPublicKeyPacket`: only legal from `IS_KEYANDSIGNEEDED`; afterwards
    /// eMule sets `IS_SIGNATURENEEDED`.
    pub fn make_public_key_packet(&mut self, local_key: &RsaKeyPair) -> Result<Vec<u8>> {
        if self.state != SecureIdentState::KeyAndSignatureNeeded {
            return Err(SecureIdentError::MalformedPacket("public key requested in wrong state"));
        }
        let packet = encode_public_key_packet(local_key.public_key_der())?;
        self.state = SecureIdentState::SignatureNeeded;
        Ok(packet)
    }

    /// `SendSignaturePacket`: sign the peer's public key plus the challenge
    /// the peer sent us, optionally with the v2 IP fields.
    pub fn make_signature_packet(
        &self,
        credits: &ClientCredits,
        local_key: &RsaKeyPair,
        ctx: &ChallengeContext,
    ) -> Result<Vec<u8>> {
        if self.state == SecureIdentState::Unavailable {
            return Err(SecureIdentError::MalformedPacket("signature requested in wrong state"));
        }
        if credits.secure_ident_len() == 0 {
            return Err(SecureIdentError::MalformedPacket("peer public key not received"));
        }
        if credits.challenge_from() == 0 {
            return Err(SecureIdentError::InvalidChallenge);
        }
        let (kind, ip) = ctx.outgoing_ip();
        let mut message = credits.secure_ident().to_vec();
        message.extend_from_slice(&credits.challenge_from().to_le_bytes());
        if kind != ChaIpKind::None {
            // eMule keeps IPv4 IDs in network byte order; PokeUInt32 then emits
            // those bytes verbatim. A host-order Rust u32 must be serialized BE.
            message.extend_from_slice(&ip.to_be_bytes());
            message.push(kind.as_u8());
        }
        let signature = local_key.sign(&message)?;
        encode_signature_packet(&signature, kind)
    }

    /// `ProcessSecIdentStatePacket` plus the `ListenSocket.cpp` dispatch.
    /// Unknown state values leave the state unchanged but still store the
    /// challenge (same as the eMule switch with no `default`).
    pub fn on_sec_ident_state(
        &mut self,
        credits: &mut ClientCredits,
        payload: &[u8],
    ) -> Result<Vec<IdentAction>> {
        let (value, challenge) = decode_sec_ident_state_packet(payload)?;
        if challenge == 0 {
            return Err(SecureIdentError::InvalidChallenge);
        }
        if let Some(state) = SecureIdentState::from_u8(value) {
            self.state = state;
        }
        credits.challenge_from = challenge;
        match self.state {
            SecureIdentState::SignatureNeeded => Ok(vec![IdentAction::SendSignature]),
            SecureIdentState::KeyAndSignatureNeeded => {
                Ok(vec![IdentAction::SendPublicKey, IdentAction::SendSignature])
            }
            SecureIdentState::Unavailable => Ok(Vec::new()),
        }
    }

    /// `ProcessPublicKeyPacket`: store the candidate key (it stays untrusted),
    /// then eMule may send a signature in response.
    pub fn on_public_key(
        &mut self,
        credits: &mut ClientCredits,
        payload: &[u8],
    ) -> Result<Vec<IdentAction>> {
        let key = decode_public_key_packet(payload)?;
        if credits.set_secure_ident(key).is_err() {
            return Ok(Vec::new()); // eMule logs and ignores a rejected second key
        }
        if self.state == SecureIdentState::SignatureNeeded {
            Ok(vec![IdentAction::SendSignature])
        } else {
            Ok(Vec::new())
        }
    }

    /// `ProcessSignaturePacket` + `VerifyIdent`. Returns `Ok(true)` only when
    /// the signature was cryptographically verified and the credit was promoted.
    /// Well-formed bad signatures return `Ok(false)`.
    pub fn on_signature(
        &mut self,
        credits: &mut ClientCredits,
        local_key: &RsaKeyPair,
        payload: &[u8],
        for_ip: u32,
        ctx: &ChallengeContext,
    ) -> Result<bool> {
        let packet = decode_signature_packet(payload, ctx.supports_v2())?;
        // One signature per IP: eMule's CPU-flood guard.
        if self.last_signature_ip == for_ip {
            return Ok(false);
        }
        if credits.secure_ident_len() == 0 {
            return Err(SecureIdentError::MalformedPacket("signature without public key"));
        }
        if credits.challenge_for() == 0 {
            return Err(SecureIdentError::InvalidChallenge);
        }
        let mut message = local_key.public_key_der().to_vec();
        message.extend_from_slice(&credits.challenge_for().to_le_bytes());
        let base = message;
        let mut ok = false;
        for expected_ip in ctx.expected_ip_candidates(packet.kind, for_ip) {
            let mut candidate = base.clone();
            if packet.kind != ChaIpKind::None {
                // See `make_signature_packet`: IP octets are network order.
                candidate.extend_from_slice(&expected_ip.to_be_bytes());
                candidate.push(packet.kind.as_u8());
            }
            if verify_signature(credits.secure_ident(), &candidate, packet.signature)? {
                ok = true;
                break;
            }
        }
        credits.record_verification(ok, for_ip);
        self.last_signature_ip = for_ip;
        Ok(ok)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cryptkey_roundtrip_is_pkcs8() {
        let key = generate_keypair(0x5eed_1234_5678_9abc).unwrap();
        let text = key.to_cryptkey_base64().unwrap();
        let der = base64_decode(text.as_bytes()).unwrap();
        assert_eq!(&der[..2], &[0x30, 0x82], "cryptkey.dat must be PKCS#8 DER");
        let loaded = RsaKeyPair::from_cryptkey_file(text.as_bytes()).unwrap();
        assert_eq!(loaded.modulus_bytes(), key.modulus_bytes());
        assert_eq!(loaded.public_key_der(), key.public_key_der());
        assert_eq!(loaded.public_exponent(), 17);
    }

    // Deterministic 384-bit keys generated independently with Python (Miller-
    // Rabin prime search, pow(e,-1,phi), hashlib.sha1). Rust code below never
    // uses p/q/d_A/d_B except through the public components / private exponent.
    const P_A: &str = "917862af7dce9c257a4724ff18b1b76f98e65c7939d3cfa7";
    const Q_A: &str = "fea6042a07969b508f2de45fc05f57e6236196b25f1fbd85";
    const N_A: &str = "90b3c857e039612697f5dd4d3294634572c84e9118f6de205d4e60aa1908dc510b373f58cf0c34ee8550617f89922cc3";
    const D_A: &str = "772aa4fd130213c56e15c54ea21fd9484068b92c32ad2f64a8fa55425b77b4f0980959a0ac747950a58e78f9d5375641";
    const N_B: &str = "b1aadeccff8b733e1ebc82230cc28a8030b7f7c8163a283f4cff82711dbe51212d73b4e026dbc7abb871e7fc4c10f853";
    const D_B: &str = "14e6ed090f0158da21bbd3132ead79b4ba6fff087b15e69dd613b4dcda2fe7f2d3570d29879218c5eb7a82222205aa01";
    const SPKI_A: &str = "304a300d06092a864886f70d0101010500033900303602310090b3c857e039612697f5dd4d3294634572c84e9118f6de205d4e60aa1908dc510b373f58cf0c34ee8550617f89922cc3020111";
    const SPKI_B: &str = "304a300d06092a864886f70d01010105000339003036023100b1aadeccff8b733e1ebc82230cc28a8030b7f7c8163a283f4cff82711dbe51212d73b4e026dbc7abb871e7fc4c10f853020111";

    const CHALLENGE_FOR: u32 = 0x1357_2468;
    const CHALLENGE_FROM: u32 = 0x2468_1357;
    const REMOTE_IP: u32 = 0x0a0b_0c0d;

    const SIG_V1: &str = "1d628df82e3ae327f061f904bc0e01012da5f59311a8fe0df5e36adcbef0b20664421cd72ced1519004f4981643392b1";
    const SIG_V2_LOCAL: &str = "58906146940ac3031562856c0ebc95b18d393a511f17b4cbec8ece3a9c24ffb242ac38ede0364827c35a6fc9f7c9751a";
    const SIG_V2_REMOTE: &str = "37fa5e2b7e7a5793369ad9eff406a944cd74aed2d0d9363bfd691590e0def1a8f5c52eaac638388155f3a0625d520f6f";
    const SIG_V2_NONE: &str = "2419b978643a4daa1dca7b153d542d0c3fa69a27a16a723c1754902dcaccf266848fe7d7e149d2a40f59216de73a63fe";
    const SIG_LOCAL_SIGNS_PEER: &str = "24a29c1644b7e0821a8a6e192516649558f8a64af957655853605734af76974a42f8005f9ad3c60984ad7f6b84e93d51";

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn local_key() -> RsaKeyPair {
        RsaKeyPair::from_components(&hex(N_A), 17, &hex(D_A)).unwrap()
    }

    fn peer_key() -> RsaKeyPair {
        RsaKeyPair::from_components(&hex(N_B), 17, &hex(D_B)).unwrap()
    }

    fn v1_message(peer_key: &[u8], challenge: u32) -> Vec<u8> {
        let mut message = peer_key.to_vec();
        message.extend_from_slice(&challenge.to_le_bytes());
        message
    }

    fn v2_message(peer_key: &[u8], challenge: u32, ip: u32, kind: ChaIpKind) -> Vec<u8> {
        let mut message = v1_message(peer_key, challenge);
        message.extend_from_slice(&ip.to_be_bytes());
        message.push(kind.as_u8());
        message
    }

    fn ctx(flags: u8) -> ChallengeContext {
        ChallengeContext {
            support_flags: flags,
            local_client_id: 0,
            local_is_low_id: true,
            local_ip: 0x0102_0304,
            remote_ip: REMOTE_IP,
            peer_client_id: 0,
        }
    }

    #[test]
    fn sha1_and_digest_info_prefix_match_known_answers() {
        assert_eq!(
            sha1(b"abc"),
            [
                0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e, 0x25, 0x71, 0x78,
                0x50, 0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d
            ]
        );
        assert_eq!(
            SHA1_DIGESTINFO_PREFIX,
            [
                0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00,
                0x04, 0x14
            ]
        );
        let em = emsa_pkcs1_v15_sha1(b"abc", RSA_MODULUS_BYTES).unwrap();
        assert_eq!(em[..13], hex("0001ffffffffffffffffffff00"));
        assert_eq!(
            em[13..],
            hex("3021300906052b0e03021a05000414a9993e364706816aba3e25717850c26c9cd0d89d")
        );
    }

    #[test]
    fn known_rsa_vectors_verify_and_sign() {
        let spki_a = hex(SPKI_A);
        let spki_b = hex(SPKI_B);
        assert_eq!(spki_a.len(), 76);
        assert_eq!(spki_b.len(), 76);
        assert_eq!(local_key().public_key_der(), spki_a.as_slice());
        assert_eq!(peer_key().public_key_der(), spki_b.as_slice());

        let v1 = v1_message(&spki_a, CHALLENGE_FOR);
        assert!(verify_signature(&spki_b, &v1, &hex(SIG_V1)).unwrap());
        let v2 = v2_message(&spki_a, CHALLENGE_FOR, REMOTE_IP, ChaIpKind::RemoteClient);
        assert!(verify_signature(&spki_b, &v2, &hex(SIG_V2_REMOTE)).unwrap());

        // The local key signs the peer's key with the peer's challenge.
        let own = local_key()
            .sign(&v1_message(&spki_b, CHALLENGE_FROM))
            .unwrap();
        assert_eq!(own, hex(SIG_LOCAL_SIGNS_PEER));
        assert!(verify_signature(&spki_a, &v1_message(&spki_b, CHALLENGE_FROM), &own).unwrap());
    }

    #[test]
    fn v1_and_v2_messages_are_distinct_and_ip_bound() {
        let spki_a = hex(SPKI_A);
        let spki_b = hex(SPKI_B);
        let local = ctx(2);
        let high_id = ChallengeContext {
            support_flags: 2,
            local_client_id: 0x1122_3344,
            local_is_low_id: false,
            local_ip: 0x0102_0304,
            remote_ip: REMOTE_IP,
            peer_client_id: 0,
        };

        assert_eq!(local.outgoing_ip(), (ChaIpKind::RemoteClient, REMOTE_IP));
        assert_eq!(high_id.outgoing_ip(), (ChaIpKind::LocalClient, 0x1122_3344));

        assert!(verify_signature(
            &spki_b,
            &v1_message(&spki_a, CHALLENGE_FOR),
            &hex(SIG_V1)
        )
        .unwrap());
        assert!(!verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, REMOTE_IP, ChaIpKind::RemoteClient),
            &hex(SIG_V1)
        )
        .unwrap());

        let local_sig = hex(SIG_V2_LOCAL);
        assert!(verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, REMOTE_IP, ChaIpKind::LocalClient),
            &local_sig
        )
        .unwrap());
        assert!(!verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, 0x1122_3344, ChaIpKind::LocalClient),
            &local_sig
        )
        .unwrap());
        assert!(!verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, REMOTE_IP, ChaIpKind::NoneClient),
            &local_sig
        )
        .unwrap());
        assert!(!verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, 0x0102_0304, ChaIpKind::RemoteClient),
            &local_sig
        )
        .unwrap());
        assert!(verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, 0, ChaIpKind::NoneClient),
            &hex(SIG_V2_NONE)
        )
        .unwrap());
    }

    #[test]
    fn tampered_key_signature_and_ip_are_rejected() {
        let spki_a = hex(SPKI_A);
        let mut spki_b = hex(SPKI_B);
        let sig = hex(SIG_V2_REMOTE);

        let mut bad_sig = sig.clone();
        bad_sig[10] ^= 0x01;
        assert!(!verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, REMOTE_IP, ChaIpKind::RemoteClient),
            &bad_sig
        )
        .unwrap());

        spki_b[40] ^= 0x01; // flip a modulus byte in SPKI_B
        assert!(!verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, REMOTE_IP, ChaIpKind::RemoteClient),
            &sig
        )
        .unwrap());

        // Wrong IP / wrong kind are rejected by the verifier's reconstruction.
        let spki_b = hex(SPKI_B);
        assert!(!verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, 0xdead_beef, ChaIpKind::RemoteClient),
            &sig
        )
        .unwrap());
        assert!(!verify_signature(
            &spki_b,
            &v2_message(&spki_a, CHALLENGE_FOR, REMOTE_IP, ChaIpKind::LocalClient),
            &sig
        )
        .unwrap());
    }

    #[test]
    fn truncated_and_malformed_packets_are_rejected() {
        let spki = hex(SPKI_A);
        let pub_packet = encode_public_key_packet(&spki).unwrap();
        let sig_packet = encode_signature_packet(&hex(SIG_V1), ChaIpKind::None).unwrap();
        let state_packet = encode_sec_ident_state_packet(SecureIdentState::SignatureNeeded, CHALLENGE_FOR).unwrap();
        assert_eq!(pub_packet[0] as usize, spki.len());
        assert_eq!(sig_packet[0] as usize, RSA_MODULUS_BYTES);
        assert_eq!(state_packet, [1, 0x68, 0x24, 0x57, 0x13]);

        assert_eq!(decode_public_key_packet(&pub_packet).unwrap(), spki.as_slice());
        assert_eq!(decode_signature_packet(&sig_packet, true).unwrap().kind, ChaIpKind::None);
        assert_eq!(
            decode_sec_ident_state_packet(&state_packet).unwrap(),
            (1, CHALLENGE_FOR)
        );
        assert_eq!(OP_PUBLICKEY, 0x85);
        assert_eq!(OP_SIGNATURE, 0x86);
        assert_eq!(OP_SECIDENTSTATE, 0x87);

        for len in 0..pub_packet.len() {
            assert!(decode_public_key_packet(&pub_packet[..len]).is_err());
        }
        for len in 0..sig_packet.len() {
            assert!(decode_signature_packet(&sig_packet[..len], true).is_err());
        }
        for len in 0..state_packet.len() {
            assert!(decode_sec_ident_state_packet(&state_packet[..len]).is_err());
        }
        let mut wrong_leader = pub_packet.clone();
        wrong_leader[0] = 42;
        assert!(decode_public_key_packet(&wrong_leader).is_err());
        let bad_v2 = encode_signature_packet(&hex(SIG_V1), ChaIpKind::LocalClient).unwrap();
        assert_eq!(
            decode_signature_packet(&bad_v2, false).unwrap_err(),
            SecureIdentError::MalformedPacket("signature length/kind mismatch")
        );
        assert_eq!(
            ChaIpKind::from_u8(99).unwrap_err(),
            SecureIdentError::UnsupportedIpKind(99)
        );
        assert_eq!(
            encode_sec_ident_state_packet(SecureIdentState::SignatureNeeded, 0).unwrap_err(),
            SecureIdentError::InvalidChallenge
        );
        assert!(verify_signature(&spki, &v1_message(&spki, 1), &hex(SIG_V1)[..47]).is_err());
        assert!(parse_spki(&spki[..40]).is_err());
    }

    #[test]
    fn unverified_credit_is_never_identified() {
        let mut credits = ClientCredits::new([0x11; 16]);
        assert_eq!(credits.get_current_ident_state(REMOTE_IP), IdentState::NotAvailable);
        assert!(!has_passed_secure_ident(&credits, REMOTE_IP, false));
        assert!(has_passed_secure_ident(&credits, REMOTE_IP, true));

        credits.set_secure_ident(&hex(SPKI_B)).unwrap();
        assert_eq!(credits.get_current_ident_state(REMOTE_IP), IdentState::IdNeeded);
        assert!(!has_passed_secure_ident(&credits, REMOTE_IP, true));
        // Like eMule, an unverified candidate can still be replaced.
        credits.set_secure_ident(&hex(SPKI_A)).unwrap();
        credits.set_secure_ident(&hex(SPKI_B)).unwrap();

        credits.record_verification(false, REMOTE_IP);
        assert_eq!(credits.get_current_ident_state(REMOTE_IP), IdentState::IdFailed);
        credits.record_verification(true, REMOTE_IP);
        assert_eq!(credits.get_current_ident_state(REMOTE_IP), IdentState::Identified);
        assert_eq!(credits.get_current_ident_state(0xdead_beef), IdentState::IdBadGuy);
        assert!(has_passed_secure_ident(&credits, REMOTE_IP, false));
        assert!(!has_passed_secure_ident(&credits, 0xdead_beef, false));
        assert_eq!(
            credits.set_secure_ident(&hex(SPKI_A)).unwrap_err(),
            SecureIdentError::KeyAlreadyPinned
        );

        let stored = ClientCredits::from_stored([0x22; 16], &hex(SPKI_B)).unwrap();
        assert_eq!(stored.get_current_ident_state(REMOTE_IP), IdentState::IdNeeded);
        assert!(!has_passed_secure_ident(&stored, REMOTE_IP, false));
    }

    #[test]
    fn replayed_challenge_is_rejected_even_from_another_ip() {
        let sig = hex(SIG_V1);
        let mut session = SecureIdentSession::new(1);
        session.state = SecureIdentState::SignatureNeeded;
        let mut credits = ClientCredits::new([0x33; 16]);
        credits.set_secure_ident(&hex(SPKI_B)).unwrap();
        // Give the verifier its own challenge; this is the value the peer signed.
        credits.challenge_for = CHALLENGE_FOR;

        let packet = encode_signature_packet(&sig, ChaIpKind::None).unwrap();
        let c = ctx(1);
        assert!(session.on_signature(&mut credits, &local_key(), &packet, REMOTE_IP, &c).unwrap());
        assert_eq!(credits.get_current_ident_state(REMOTE_IP), IdentState::Identified);
        assert_eq!(credits.challenge_for(), 0, "challenge must be consumed");

        // Same IP: eMule's one-signature-per-IP flood guard.
        assert!(!session.on_signature(&mut credits, &local_key(), &packet, REMOTE_IP, &c).unwrap());
        // Different IP: the consumed challenge makes the replay fail too.
        let mut fresh = SecureIdentSession::new(1);
        fresh.state = SecureIdentState::SignatureNeeded;
        let mut replayed = credits.clone();
        replayed.challenge_for = 0;
        assert_eq!(
            fresh.on_signature(&mut replayed, &local_key(), &packet, 0xdead_beef, &c).unwrap_err(),
            SecureIdentError::InvalidChallenge
        );
        assert_eq!(credits.get_current_ident_state(0xdead_beef), IdentState::IdBadGuy);
    }

    #[test]
    fn full_handshake_dispatch_reaches_trusted_state() {
        let local = local_key();
        let peer = peer_key();
        let mut local_session = SecureIdentSession::new(1);
        let mut peer_session = SecureIdentSession::new(1);
        let mut local_credits = ClientCredits::new([0x44; 16]);
        let mut peer_credits = ClientCredits::new([0x55; 16]);
        let lctx = ctx(1);
        let pctx = ctx(1);

        // Local -> peer: OP_SECIDENTSTATE (state 2 = key and signature needed).
        let state_packet = local_session
            .make_sec_ident_state_packet(&local_credits, true, REMOTE_IP, CHALLENGE_FOR)
            .unwrap()
            .unwrap();
        let actions = peer_session.on_sec_ident_state(&mut peer_credits, &state_packet).unwrap();
        assert_eq!(
            actions,
            vec![IdentAction::SendPublicKey, IdentAction::SendSignature]
        );
        assert_eq!(peer_credits.challenge_from(), CHALLENGE_FOR);
        // The peer already knows our public key from an earlier exchange.
        peer_credits.set_secure_ident(local.public_key_der()).unwrap();

        // Peer -> local: OP_PUBLICKEY then OP_SIGNATURE. The verifier stayed in
        // IS_UNAVAILABLE after sending its own 0x87, so no signature is sent back.
        let pub_packet = peer_session.make_public_key_packet(&peer).unwrap();
        assert_eq!(peer_session.state(), SecureIdentState::SignatureNeeded);
        let actions = local_session.on_public_key(&mut local_credits, &pub_packet).unwrap();
        assert!(actions.is_empty());
        assert_eq!(local_credits.secure_ident(), peer.public_key_der());
        assert_eq!(local_credits.get_current_ident_state(REMOTE_IP), IdentState::IdNeeded);

        let sig_packet = peer_session.make_signature_packet(&peer_credits, &peer, &pctx).unwrap();
        local_credits.challenge_for = CHALLENGE_FOR; // set by our own 0x87 packet
        assert!(local_session
            .on_signature(&mut local_credits, &local, &sig_packet, REMOTE_IP, &lctx)
            .unwrap());
        assert_eq!(local_credits.get_current_ident_state(REMOTE_IP), IdentState::Identified);
        assert_eq!(local_credits.get_current_ident_state(1), IdentState::IdBadGuy);

        // Once identified, no further 0x87 is sent for the same IP.
        assert!(local_session
            .make_sec_ident_state_packet(&local_credits, true, REMOTE_IP, CHALLENGE_FOR)
            .unwrap()
            .is_none());
    }

    #[test]
    fn modular_inverse_matches_independently_generated_key() {
        let one = BigInt::one();
        let p = BigInt::from_be_bytes(&hex(P_A)).sub(&one);
        let q = BigInt::from_be_bytes(&hex(Q_A)).sub(&one);
        let phi = p.mul(&q);
        assert_eq!(
            big_mod_inverse(&BigInt::from_u64(17), &phi).unwrap(),
            BigInt::from_be_bytes(&hex(D_A))
        );
        assert_eq!(BigInt::from_be_bytes(&hex(P_A)).mul(&BigInt::from_be_bytes(&hex(Q_A))), BigInt::from_be_bytes(&hex(N_A)));
    }

    #[test]
    fn generated_keypair_signs_and_verifies_with_bounded_entropy() {
        let key = generate_keypair(0x5eed_1234_5678_9abc).unwrap();
        assert_eq!(key.public_key_der().len(), 76);
        assert_eq!(key.modulus_bytes().len(), RSA_MODULUS_BYTES);
        assert_eq!(key.public_exponent(), 17);
        let message = v1_message(hex(SPKI_B).as_slice(), CHALLENGE_FROM);
        let signature = key.sign(&message).unwrap();
        assert_eq!(signature.len(), RSA_MODULUS_BYTES);
        assert!(verify_signature(key.public_key_der(), &message, &signature).unwrap());
        let mut tampered = signature.clone();
        tampered[0] ^= 0x80;
        assert!(!verify_signature(key.public_key_der(), &message, &tampered).unwrap());
    }
}
