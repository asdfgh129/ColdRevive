//! P1-06 — Handling policy for opcodes that eMule 0.60d declares but does not use.
//!
//! Source baseline: `D:/Source/eMule0.60d-Sources/srchybrid/` (eMule 0.60d).
//! This module is a **policy/decision table only**: it never parses a payload,
//! never invents a wire semantic, and never produces a reply packet.
//!
//! # Verified source facts
//!
//! ## 1. ED2K "client <-> UDP server" declarations (Opcodes.h:189-205)
//!
//! | Opcode | Value | Source | eMule behaviour | Project policy |
//! |---|---|---|---|---|
//! | `OP_GLOBCALLBACKREQ` | 0x9C | `Opcodes.h:199` | Declared only: no sender and no receiver in the whole 0.60d tree | `Ignore` |
//! | `OP_INVALID_LOWID` | 0x9E | `Opcodes.h:200` | Declared only: no sender and no receiver | `Ignore` |
//! | `OP_SERVER_LIST_REQ` | 0xA0 | `Opcodes.h:201` | Declared only: no sender and no receiver | `Ignore` |
//! | `OP_SERVER_LIST_RES` | 0xA1 | `Opcodes.h:202` | Declared only: no sender and no receiver | `Ignore` |
//! | `OP_SERVER_LIST_REQ2` | 0xA4 | `Opcodes.h:205` | Declared only: no sender and no receiver | `Ignore` |
//!
//! A whole-tree name search finds these five macros **only** in `Opcodes.h`.
//! An inbound packet with one of these bytes has no handler: it reaches
//! `UDPSocket.cpp:509-512` `default:`, which optionally debug-logs and
//! returns `false`. No exception, no response. Treating them as a protocol
//! error would be stricter than eMule; this module classifies them as inert.
//!
//! ## 2. Kad1 inbound no-op block (KademliaUDPListener.cpp:396-408)
//!
//! The comment is "old Kad1 opcodes which we don't handle any more"; every
//! listed case falls through to a bare `break;` at line 408 — silently
//! ignored, no reply. The `default:` at lines 409-414 throws
//! `CString("Unknown opcode %02x")` for opcodes outside the list.
//!
//! Declared-but-unused members of that block (declaration + no-op case only):
//!
//! | Opcode | Value | Declaration | eMule behaviour | Project policy |
//! |---|---|---|---|---|
//! | `KADEMLIA_BOOTSTRAP_REQ_DEPRECATED` | 0x00 | `Opcodes.h:564` | Declared unused / inbound ignored | `Ignore` |
//! | `KADEMLIA_BOOTSTRAP_RES_DEPRECATED` | 0x08 | `Opcodes.h:567` | Declared unused / inbound ignored | `Ignore` |
//! | `KADEMLIA_HELLO_REQ_DEPRECATED` | 0x10 | `Opcodes.h:570` | Declared unused / inbound ignored | `Ignore` |
//! | `KADEMLIA_HELLO_RES_DEPRECATED` | 0x18 | `Opcodes.h:573` | Declared unused / inbound ignored | `Ignore` |
//! | `KADEMLIA_REQ_DEPRECATED` | 0x20 | `Opcodes.h:576` | Declared unused / inbound ignored | `Ignore` |
//! | `KADEMLIA_RES_DEPRECATED` | 0x28 | `Opcodes.h:581` | Declared unused / inbound ignored | `Ignore` |
//! | `KADEMLIA_PUBLISH_NOTES_REQ_DEPRECATED` | 0x42 | `Opcodes.h:598` | Declared unused / inbound ignored | `Ignore` |
//! | `KADEMLIA_PUBLISH_NOTES_RES_DEPRECATED` | 0x4A | `Opcodes.h:605` | Declared unused / inbound ignored | `Ignore` |
//!
//! **Correction to the initial assumption:** three opcodes in the same no-op
//! block are *not* unused — eMule 0.60d actively sends them:
//!
//! | Opcode | Value | Declaration | Send site | eMule behaviour | Project policy |
//! |---|---|---|---|---|---|
//! | `KADEMLIA_SEARCH_REQ` | 0x30 | `Opcodes.h:584` | `Search.cpp:521,571` | Send-only; inbound ignored at `KademliaUDPListener.cpp:405` | `Ignore`, classified `SendOnlyInboundIgnored` |
//! | `KADEMLIA_SEARCH_NOTES_REQ` | 0x32 | `Opcodes.h:586` | `Search.cpp:608` | Send-only; inbound ignored at `KademliaUDPListener.cpp:407` | `Ignore`, classified `SendOnlyInboundIgnored` |
//! | `KADEMLIA_PUBLISH_REQ` | 0x40 | `Opcodes.h:596` | `KademliaUDPListener.cpp:203` | Send-only; inbound ignored at `KademliaUDPListener.cpp:406` | `Ignore`, classified `SendOnlyInboundIgnored` |
//!
//! Their presence in the no-op list means "we do not process inbound copies",
//! not "nobody emits this opcode". No inbound handler is derived from the
//! fact that this client sends them.
//!
//! ## 3. Same byte values, different protocol domain (Opcodes.h:272-280)
//!
//! The bytes 0x9C/0x9E/0xA0/0xA1/0xA4 are **reused** in the "client <-> client"
//! section and are actively used in 0.60d:
//!
//! | Opcode | Value | Source of use |
//! |---|---|---|
//! | `OP_AICHANSWER` | 0x9C | `DownloadClient.cpp:2203,2216` (send), `ListenSocket.cpp:1634` (recv) |
//! | `OP_AICHFILEHASHREQ` | 0x9E | `DownloadClient.cpp:343,422` (send), `ListenSocket.cpp:1046` (recv) |
//! | `OP_BUDDYPONG` | 0xA0 | `ListenSocket.cpp:1527` (send), `1533` (recv) |
//! | `OP_COMPRESSEDPART_I64` | 0xA1 | `UploadDiskIOThread.cpp:520` (send), `ListenSocket.cpp:1729,1751` (recv) |
//! | `OP_MULTIPACKET_EXT` | 0xA4 | `DownloadClient.cpp:350` (send), `ListenSocket.cpp:931` (recv) |
//!
//! A byte-only classifier would wrongly silence these. Therefore the decision
//! function is domain-aware: in `Domain::Ed2kClientTcp` this module returns
//! `PolicyAction::OutOfScope` and leaves dispatch to the normal TCP path.
//!
//! # Policy invariants
//!
//! - `Ignore` means "drop, no reply, not an error" — it is never a rejection.
//! - No `PolicyAction` variant can carry or request a response packet.
//! - `Unknown` is distinct from `Ignore`: it means "not declared in this
//!   domain", so the caller may apply its own unknown-opcode accounting.
//!   eMule's Kad `default:` throws; this module reports and does not throw.

/// Wire context of an opcode byte. The same numeric value has different
/// meanings in different sections of `Opcodes.h`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Domain {
    /// `Opcodes.h` "client <-> UDP server" (ED2K global/server UDP).
    Ed2kServerUdp,
    /// `Opcodes.h` "KADEMLIA (opcodes) (udp)" — Kad1/Kad2 UDP.
    KademliaUdp,
    /// `Opcodes.h` "client <-> client" (ED2K TCP/extended protocol).
    /// Outside this module's scope; listed only to prevent misclassification.
    Ed2kClientTcp,
}

/// Observed role of an opcode in eMule 0.60d. Descriptive, not prescriptive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Usage {
    /// Declared in `Opcodes.h`, with no producer or consumer in the 0.60d tree.
    DeclaredUnused,
    /// This client sends the opcode, but does not process inbound copies.
    SendOnlyInboundIgnored,
    /// Declared and actively sent/received; this module has no say in it.
    InUse,
    /// No declaration for this byte in the given domain.
    Unknown,
}

/// Result of an inbound decision. Deliberately contains no response payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyAction {
    /// Silently drop. No handler, no reply, and not an error.
    Ignore,
    /// Not this module's protocol domain; hand back to normal dispatch.
    OutOfScope,
    /// Not declared in this domain; caller decides how to account for it.
    Unknown,
}

/// One entry of a constant table, tied to its source location.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpcodeEntry {
    pub name: &'static str,
    pub opcode: u8,
    pub domain: Domain,
    pub usage: Usage,
    /// `eMule0.60d-Sources/srchybrid/...` location of the declaration.
    pub source: &'static str,
}

/// The five ED2K server-UDP opcodes declared in `Opcodes.h:199-205` but never
/// referenced anywhere else in eMule 0.60d.
pub const DECLARED_UNUSED_SERVER_UDP: &[OpcodeEntry] = &[
    OpcodeEntry { name: "OP_GLOBCALLBACKREQ", opcode: 0x9C, domain: Domain::Ed2kServerUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:199" },
    OpcodeEntry { name: "OP_INVALID_LOWID", opcode: 0x9E, domain: Domain::Ed2kServerUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:200" },
    OpcodeEntry { name: "OP_SERVER_LIST_REQ", opcode: 0xA0, domain: Domain::Ed2kServerUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:201" },
    OpcodeEntry { name: "OP_SERVER_LIST_RES", opcode: 0xA1, domain: Domain::Ed2kServerUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:202" },
    OpcodeEntry { name: "OP_SERVER_LIST_REQ2", opcode: 0xA4, domain: Domain::Ed2kServerUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:205" },
];

/// The eleven Kad1 opcodes listed in the no-op block at
/// `KademliaUDPListener.cpp:396-408`. Eight are declared-unused; three are
/// send-only (see module docs) and still have no inbound handler.
pub const KAD1_IGNORED_INBOUND: &[OpcodeEntry] = &[
    OpcodeEntry { name: "KADEMLIA_BOOTSTRAP_REQ_DEPRECATED", opcode: 0x00, domain: Domain::KademliaUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:564" },
    OpcodeEntry { name: "KADEMLIA_BOOTSTRAP_RES_DEPRECATED", opcode: 0x08, domain: Domain::KademliaUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:567" },
    OpcodeEntry { name: "KADEMLIA_HELLO_REQ_DEPRECATED", opcode: 0x10, domain: Domain::KademliaUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:570" },
    OpcodeEntry { name: "KADEMLIA_HELLO_RES_DEPRECATED", opcode: 0x18, domain: Domain::KademliaUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:573" },
    OpcodeEntry { name: "KADEMLIA_REQ_DEPRECATED", opcode: 0x20, domain: Domain::KademliaUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:576" },
    OpcodeEntry { name: "KADEMLIA_RES_DEPRECATED", opcode: 0x28, domain: Domain::KademliaUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:581" },
    OpcodeEntry { name: "KADEMLIA_SEARCH_REQ", opcode: 0x30, domain: Domain::KademliaUdp, usage: Usage::SendOnlyInboundIgnored, source: "Opcodes.h:584" },
    OpcodeEntry { name: "KADEMLIA_SEARCH_NOTES_REQ", opcode: 0x32, domain: Domain::KademliaUdp, usage: Usage::SendOnlyInboundIgnored, source: "Opcodes.h:586" },
    OpcodeEntry { name: "KADEMLIA_PUBLISH_REQ", opcode: 0x40, domain: Domain::KademliaUdp, usage: Usage::SendOnlyInboundIgnored, source: "Opcodes.h:596" },
    OpcodeEntry { name: "KADEMLIA_PUBLISH_NOTES_REQ_DEPRECATED", opcode: 0x42, domain: Domain::KademliaUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:598" },
    OpcodeEntry { name: "KADEMLIA_PUBLISH_NOTES_RES_DEPRECATED", opcode: 0x4A, domain: Domain::KademliaUdp, usage: Usage::DeclaredUnused, source: "Opcodes.h:605" },
];

/// Client-domain opcodes that reuse the same byte values as
/// `DECLARED_UNUSED_SERVER_UDP`. They are in active use in 0.60d and must
/// never be silenced by this module.
pub const CLIENT_DOMAIN_COLLISIONS: &[OpcodeEntry] = &[
    OpcodeEntry { name: "OP_AICHANSWER", opcode: 0x9C, domain: Domain::Ed2kClientTcp, usage: Usage::InUse, source: "Opcodes.h:272" },
    OpcodeEntry { name: "OP_AICHFILEHASHREQ", opcode: 0x9E, domain: Domain::Ed2kClientTcp, usage: Usage::InUse, source: "Opcodes.h:274" },
    OpcodeEntry { name: "OP_BUDDYPONG", opcode: 0xA0, domain: Domain::Ed2kClientTcp, usage: Usage::InUse, source: "Opcodes.h:276" },
    OpcodeEntry { name: "OP_COMPRESSEDPART_I64", opcode: 0xA1, domain: Domain::Ed2kClientTcp, usage: Usage::InUse, source: "Opcodes.h:277" },
    OpcodeEntry { name: "OP_MULTIPACKET_EXT", opcode: 0xA4, domain: Domain::Ed2kClientTcp, usage: Usage::InUse, source: "Opcodes.h:280" },
];

pub const OP_GLOBCALLBACKREQ: u8 = 0x9C;
pub const OP_INVALID_LOWID: u8 = 0x9E;
pub const OP_SERVER_LIST_REQ: u8 = 0xA0;
pub const OP_SERVER_LIST_RES: u8 = 0xA1;
pub const OP_SERVER_LIST_REQ2: u8 = 0xA4;

pub const KADEMLIA_BOOTSTRAP_REQ_DEPRECATED: u8 = 0x00;
pub const KADEMLIA_BOOTSTRAP_RES_DEPRECATED: u8 = 0x08;
pub const KADEMLIA_HELLO_REQ_DEPRECATED: u8 = 0x10;
pub const KADEMLIA_HELLO_RES_DEPRECATED: u8 = 0x18;
pub const KADEMLIA_REQ_DEPRECATED: u8 = 0x20;
pub const KADEMLIA_RES_DEPRECATED: u8 = 0x28;
pub const KADEMLIA_SEARCH_REQ: u8 = 0x30;
pub const KADEMLIA_SEARCH_NOTES_REQ: u8 = 0x32;
pub const KADEMLIA_PUBLISH_REQ: u8 = 0x40;
pub const KADEMLIA_PUBLISH_NOTES_REQ_DEPRECATED: u8 = 0x42;
pub const KADEMLIA_PUBLISH_NOTES_RES_DEPRECATED: u8 = 0x4A;

pub const OP_AICHANSWER: u8 = 0x9C;
pub const OP_AICHFILEHASHREQ: u8 = 0x9E;
pub const OP_BUDDYPONG: u8 = 0xA0;
pub const OP_COMPRESSEDPART_I64: u8 = 0xA1;
pub const OP_MULTIPACKET_EXT: u8 = 0xA4;

/// Look up an opcode in the tables for `domain`.
pub fn entry(domain: Domain, opcode: u8) -> Option<&'static OpcodeEntry> {
    let table: &'static [OpcodeEntry] = match domain {
        Domain::Ed2kServerUdp => DECLARED_UNUSED_SERVER_UDP,
        Domain::KademliaUdp => KAD1_IGNORED_INBOUND,
        Domain::Ed2kClientTcp => CLIENT_DOMAIN_COLLISIONS,
    };
    table.iter().find(|e| e.opcode == opcode)
}

/// Classify an opcode in a specific wire domain.
pub fn classify(domain: Domain, opcode: u8) -> Usage {
    match domain {
        Domain::Ed2kClientTcp => {
            if entry(domain, opcode).is_some() { Usage::InUse } else { Usage::Unknown }
        }
        Domain::Ed2kServerUdp | Domain::KademliaUdp => {
            entry(domain, opcode).map_or(Usage::Unknown, |e| e.usage)
        }
    }
}

/// Domain-aware inbound decision. Never generates a response.
pub fn handle_incoming_in(domain: Domain, opcode: u8) -> PolicyAction {
    match domain {
        Domain::Ed2kClientTcp => PolicyAction::OutOfScope,
        Domain::Ed2kServerUdp | Domain::KademliaUdp => match classify(domain, opcode) {
            Usage::DeclaredUnused | Usage::SendOnlyInboundIgnored => PolicyAction::Ignore,
            Usage::InUse | Usage::Unknown => PolicyAction::Unknown,
        },
    }
}

/// Inbound decision for an ED2K "client <-> UDP server" opcode.
///
/// This is the `Domain::Ed2kServerUdp` convenience entry point. Do **not** use
/// it for client-to-client TCP packets: the same byte values are live there.
pub fn handle_incoming(opcode: u8) -> PolicyAction {
    handle_incoming_in(Domain::Ed2kServerUdp, opcode)
}

/// Counters for packets run through the policy gate. The gate never changes a
/// packet body and never generates a reply; it only records what the caller
/// must do with the opcode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DispatchStats {
    pub ignored: usize,
    pub out_of_scope: usize,
    pub unknown: usize,
}

impl DispatchStats {
    /// Record one decision and return it unchanged to the caller.
    pub fn record(&mut self, action: PolicyAction) -> PolicyAction {
        match action {
            PolicyAction::Ignore => self.ignored += 1,
            PolicyAction::OutOfScope => self.out_of_scope += 1,
            PolicyAction::Unknown => self.unknown += 1,
        }
        action
    }
}

/// Domain-aware inbound gate for a packet dispatcher.
///
/// Call this before an opcode-specific `match`: `Ignore` means the caller
/// must drop the packet; `OutOfScope` means the normal (e.g. client TCP)
/// dispatcher keeps it; `Unknown` is left to the caller's own accounting.
/// The return value deliberately cannot carry a response payload.
pub fn dispatch_inbound(domain: Domain, opcode: u8, stats: &mut DispatchStats) -> PolicyAction {
    stats.record(handle_incoming_in(domain, opcode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_declared_unused_ed2k_opcode_is_ignored() {
        for e in DECLARED_UNUSED_SERVER_UDP {
            assert_eq!(e.usage, Usage::DeclaredUnused, "{}", e.name);
            assert_eq!(e.domain, Domain::Ed2kServerUdp, "{}", e.name);
            assert_eq!(handle_incoming(e.opcode), PolicyAction::Ignore, "{}", e.name);
            assert_eq!(classify(Domain::Ed2kServerUdp, e.opcode), Usage::DeclaredUnused);
        }
        assert_eq!(DECLARED_UNUSED_SERVER_UDP.len(), 5);
    }

    #[test]
    fn opcode_values_match_emule_opcodes_h() {
        assert_eq!(OP_GLOBCALLBACKREQ, 0x9C);
        assert_eq!(OP_INVALID_LOWID, 0x9E);
        assert_eq!(OP_SERVER_LIST_REQ, 0xA0);
        assert_eq!(OP_SERVER_LIST_RES, 0xA1);
        assert_eq!(OP_SERVER_LIST_REQ2, 0xA4);
    }

    #[test]
    fn every_kad1_noop_opcode_is_ignored_inbound() {
        for e in KAD1_IGNORED_INBOUND {
            assert_eq!(e.domain, Domain::KademliaUdp, "{}", e.name);
            assert_eq!(
                handle_incoming_in(Domain::KademliaUdp, e.opcode),
                PolicyAction::Ignore,
                "{}",
                e.name
            );
        }
        assert_eq!(KAD1_IGNORED_INBOUND.len(), 11);
        assert_eq!(
            KAD1_IGNORED_INBOUND
                .iter()
                .filter(|e| e.usage == Usage::DeclaredUnused)
                .count(),
            8
        );
        assert_eq!(
            KAD1_IGNORED_INBOUND
                .iter()
                .filter(|e| e.usage == Usage::SendOnlyInboundIgnored)
                .count(),
            3
        );
    }

    #[test]
    fn kad1_send_only_opcodes_are_not_mislabelled_as_unused() {
        for opcode in [KADEMLIA_SEARCH_REQ, KADEMLIA_SEARCH_NOTES_REQ, KADEMLIA_PUBLISH_REQ] {
            assert_eq!(
                classify(Domain::KademliaUdp, opcode),
                Usage::SendOnlyInboundIgnored,
                "opcode 0x{:02X}",
                opcode
            );
            // Inbound copies are still ignored; no handler is synthesised.
            assert_eq!(
                handle_incoming_in(Domain::KademliaUdp, opcode),
                PolicyAction::Ignore,
                "opcode 0x{:02X}",
                opcode
            );
        }
    }

    #[test]
    fn unknown_opcode_is_not_treated_as_ignored_or_as_an_error() {
        assert_eq!(classify(Domain::Ed2kServerUdp, 0x7F), Usage::Unknown);
        assert_eq!(handle_incoming(0x7F), PolicyAction::Unknown);
        assert_eq!(classify(Domain::KademliaUdp, 0x9C), Usage::Unknown);
        assert_eq!(handle_incoming_in(Domain::KademliaUdp, 0x9C), PolicyAction::Unknown);
        assert_ne!(handle_incoming(0x7F), PolicyAction::Ignore);
    }

    #[test]
    fn client_domain_senders_are_out_of_scope_not_ignored() {
        for opcode in [
            OP_AICHANSWER,
            OP_AICHFILEHASHREQ,
            OP_BUDDYPONG,
            OP_COMPRESSEDPART_I64,
            OP_MULTIPACKET_EXT,
        ] {
            assert_eq!(classify(Domain::Ed2kClientTcp, opcode), Usage::InUse);
            assert_eq!(
                handle_incoming_in(Domain::Ed2kClientTcp, opcode),
                PolicyAction::OutOfScope,
                "opcode 0x{:02X}",
                opcode
            );
        }
        // The byte-only helper is scoped to server UDP; client traffic must
        // go through the domain-aware entry point instead.
        assert_eq!(handle_incoming(OP_AICHANSWER), PolicyAction::Ignore);
        assert_eq!(
            handle_incoming_in(Domain::Ed2kClientTcp, OP_AICHANSWER),
            PolicyAction::OutOfScope
        );
    }

    #[test]
    fn tables_carry_source_locations_and_unique_entries() {
        for table in [
            DECLARED_UNUSED_SERVER_UDP,
            KAD1_IGNORED_INBOUND,
            CLIENT_DOMAIN_COLLISIONS,
        ] {
            for e in table {
                assert!(e.source.contains(':'), "{}", e.name);
                assert!(!e.name.is_empty());
                assert_eq!(entry(e.domain, e.opcode), Some(e), "{}", e.name);
            }
        }
        for e in KAD1_IGNORED_INBOUND {
            assert!(e.source.starts_with("Opcodes.h:"), "{}", e.name);
        }
    }

    #[test]
    fn dispatch_gate_records_decisions_without_generating_replies() {
        let mut stats = DispatchStats::default();
        assert_eq!(
            dispatch_inbound(Domain::Ed2kServerUdp, OP_GLOBCALLBACKREQ, &mut stats),
            PolicyAction::Ignore
        );
        assert_eq!(
            dispatch_inbound(Domain::KademliaUdp, 0x30, &mut stats),
            PolicyAction::Ignore
        );
        assert_eq!(
            dispatch_inbound(Domain::Ed2kServerUdp, 0x7F, &mut stats),
            PolicyAction::Unknown
        );
        assert_eq!(
            dispatch_inbound(Domain::Ed2kClientTcp, OP_GLOBCALLBACKREQ, &mut stats),
            PolicyAction::OutOfScope
        );
        assert_eq!(stats, DispatchStats { ignored: 2, unknown: 1, out_of_scope: 1 });
    }
}
