//! 客户端间 source exchange（SX2 v1-v4）编解码，eMule 0.60d 线格式。
//!
//! 依据 `srchybrid` @ `eMule_v0.60d-community` / `033762b`：
//! - `Opcodes.h`: `OP_REQUESTSOURCES2=0x83`, `OP_ANSWERSOURCES2=0x84`,
//!   `SOURCEEXCHANGE2_VERSION=4`。
//! - `DownloadClient.cpp::SendBlockRequests`: 请求负载 =
//!   `<version u8><options u16><fileID 16>`（共 19 B，0xC5 帧）。
//! - `KnownFile.cpp::CreateSrcInfoPacket` / `PartFile.cpp::CreateSrcInfoPacket`:
//!   应答负载 = `<version u8><fileID 16><count u16>` +
//!   v1 `<id4><port2><serverIP4><serverPort2>` =
//!   v2/3 再加 `<userHash16>` =
//!   v4 再加 `<cryptOptions1>`。
//! - `PartFile.cpp` v3/v4 用 hybrid ID：`GetUserIDHybrid() = ntohl(inet_addr)`，
//!   读取端再 `htonl`；因此人类点分 IP `a.b.c.d` 在 v3/v4 的 ID 字段写成
//!   `u32::from_be_bytes([a,b,c,d]).to_le_bytes()`（即反转 4 字节）。
//!   `serverIP` 是 `inet_addr` 网络序整数，按小端写出后正好是 `a,b,c,d`。
//!
//! 这不是 KAD 源字典（0x44/0x34）；那是索引节点发布，这里是客户端之间交换源。

use crate::wire::Hash16;

pub const VERSION: u8 = 4;
pub const OP_REQUESTSOURCES2: u8 = 0x83;
pub const OP_ANSWERSOURCES2: u8 = 0x84;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRecord {
    /// v3/v4 的 hybrid client ID（host-order 整数；高 ID 是点分 IP 的 BE 整数）。
    pub client_id: u32,
    pub port: u16,
    /// `inet_addr` 形式的 server IP；小端写出即人类点分顺序。
    pub server_ip: u32,
    pub server_port: u16,
    pub user_hash: Hash16,
    /// v4 的 1 字节 crypt options；0 = 不支持/不要求。
    pub crypt_options: u8,
}

impl SourceRecord {
    /// 从人类可读 IP 构造高 ID 源；`server_ip` 传 `None` 时与客户端 IP 相同。
    pub fn from_ip(
        ip: [u8; 4],
        port: u16,
        server_ip: Option<[u8; 4]>,
        server_port: u16,
        user_hash: Hash16,
        crypt_options: u8,
    ) -> Self {
        let server = server_ip.unwrap_or(ip);
        SourceRecord {
            client_id: u32::from_be_bytes(ip),
            port,
            server_ip: u32::from_le_bytes(server),
            server_port,
            user_hash,
            crypt_options,
        }
    }

    /// 低 ID 由服务器转发，不在客户端间交换；这里只保留高 ID 候选。
    pub fn is_high_id(&self) -> bool {
        !is_low_id(self.client_id)
    }

    pub fn ip_bytes(&self) -> Option<[u8; 4]> {
        if !self.is_high_id() { return None; }
        Some(self.client_id.to_be_bytes())
    }

    pub fn server_ip_bytes(&self) -> [u8; 4] {
        self.server_ip.to_le_bytes()
    }

    fn encoded_len(version: u8) -> usize {
        match version {
            1 => 12,
            2 | 3 => 28,
            4 => 29,
            _ => 0,
        }
    }

    fn encode(&self, version: u8, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.client_id.to_le_bytes());
        out.extend_from_slice(&self.port.to_le_bytes());
        out.extend_from_slice(&self.server_ip.to_le_bytes());
        out.extend_from_slice(&self.server_port.to_le_bytes());
        if version >= 2 {
            out.extend_from_slice(&self.user_hash);
        }
        if version >= 4 {
            out.push(self.crypt_options);
        }
    }

    fn decode(version: u8, b: &[u8]) -> Result<Self, String> {
        if b.len() != Self::encoded_len(version) {
            return Err(format!("SX2 v{version} source len {} != {}", b.len(), Self::encoded_len(version)));
        }
        let client_id = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let port = u16::from_le_bytes([b[4], b[5]]);
        let server_ip = u32::from_le_bytes([b[6], b[7], b[8], b[9]]);
        let server_port = u16::from_le_bytes([b[10], b[11]]);
        let mut pos = 12;
        let mut user_hash = [0u8; 16];
        if version >= 2 {
            user_hash.copy_from_slice(&b[pos..pos + 16]);
            pos += 16;
        }
        let crypt_options = if version >= 4 { b[pos] } else { 0 };
        Ok(SourceRecord { client_id, port, server_ip, server_port, user_hash, crypt_options })
    }
}

pub fn is_low_id(id: u32) -> bool {
    // eMule 0.60d OtherFunctions.h::IsLowID: id < 0x01000000u。
    id < 0x0100_0000
}

/// `OP_REQUESTSOURCES2` 负载：`<version u8><options u16><fileID 16>`。
pub fn request_payload(file_id: &Hash16, version: u8, options: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(19);
    out.push(version);
    out.extend_from_slice(&options.to_le_bytes());
    out.extend_from_slice(file_id);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRequest {
    pub version: u8,
    pub options: u16,
    pub file_id: Hash16,
}

pub fn parse_request(payload: &[u8]) -> Result<SourceRequest, String> {
    if payload.len() != 19 {
        return Err(format!("SX2 request len {} != 19", payload.len()));
    }
    let version = payload[0];
    if version == 0 || version > VERSION {
        return Err(format!("SX2 request version {version} unsupported"));
    }
    let options = u16::from_le_bytes([payload[1], payload[2]]);
    let mut file_id = [0u8; 16];
    file_id.copy_from_slice(&payload[3..19]);
    Ok(SourceRequest { version, options, file_id })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceAnswer {
    pub version: u8,
    pub file_id: Hash16,
    pub sources: Vec<SourceRecord>,
}

/// `OP_ANSWERSOURCES2` 负载：`<version u8><fileID 16><count u16>[source]`。
pub fn answer_payload(file_id: &Hash16, sources: &[SourceRecord], version: u8) -> Result<Vec<u8>, String> {
    if version == 0 || version > VERSION {
        return Err(format!("SX2 answer version {version} unsupported"));
    }
    let high: Vec<&SourceRecord> = sources.iter().filter(|s| s.is_high_id()).take(500).collect();
    let mut out = Vec::with_capacity(19 + high.len() * SourceRecord::encoded_len(version));
    out.push(version);
    out.extend_from_slice(file_id);
    out.extend_from_slice(&(high.len() as u16).to_le_bytes());
    for s in high {
        s.encode(version, &mut out);
    }
    Ok(out)
}

pub fn parse_answer(payload: &[u8]) -> Result<SourceAnswer, String> {
    if payload.len() < 19 {
        return Err(format!("SX2 answer len {} < 19", payload.len()));
    }
    let version = payload[0];
    if version == 0 || version > VERSION {
        return Err(format!("SX2 answer version {version} unsupported"));
    }
    let mut file_id = [0u8; 16];
    file_id.copy_from_slice(&payload[1..17]);
    let count = u16::from_le_bytes([payload[17], payload[18]]) as usize;
    let len = SourceRecord::encoded_len(version);
    let expected = 19 + count * len;
    if payload.len() != expected {
        return Err(format!("SX2 answer len {} != {expected} (v{version}, count {count})", payload.len()));
    }
    let mut sources = Vec::with_capacity(count);
    for i in 0..count {
        sources.push(SourceRecord::decode(version, &payload[19 + i * len..19 + (i + 1) * len])?);
    }
    Ok(SourceAnswer { version, file_id, sources })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(ip: [u8; 4], port: u16, hash: u8) -> SourceRecord {
        SourceRecord::from_ip(ip, port, Some([10, 0, 0, 1]), 4661, [hash; 16], 0b0000_0011)
    }

    #[test]
    fn sx2_request_wire_is_19_bytes() {
        let id = [0x42u8; 16];
        let req = request_payload(&id, VERSION, 0);
        assert_eq!(req.len(), 19);
        assert_eq!(req[0], 4);
        assert_eq!(&req[3..], &id);
        assert_eq!(parse_request(&req).unwrap().file_id, id);
    }

    #[test]
    fn sx2_v4_answer_roundtrip_preserves_hybrid_ip_byte_order() {
        let id = [0x11u8; 16];
        let src = rec([192, 168, 1, 209], 31969, 7);
        // 高 ID 在 v3/v4 是 BE 整数，写出时反转字节；server IP 保持点分顺序。
        assert_eq!(src.client_id.to_le_bytes(), [209, 1, 168, 192]);
        assert_eq!(src.server_ip.to_le_bytes(), [10, 0, 0, 1]);
        let answer = answer_payload(&id, &[src.clone()], VERSION).unwrap();
        let parsed = parse_answer(&answer).unwrap();
        assert_eq!(parsed.file_id, id);
        assert_eq!(parsed.sources.len(), 1);
        assert_eq!(parsed.sources[0], src);
        assert_eq!(parsed.sources[0].ip_bytes(), Some([192, 168, 1, 209]));
        assert_eq!(parsed.sources[0].server_ip_bytes(), [10, 0, 0, 1]);
    }

    #[test]
    fn sx2_drops_low_id_and_caps_500() {
        let id = [0u8; 16];
        let low = SourceRecord { client_id: 0x00FF_FF01, port: 1, server_ip: 0, server_port: 0, user_hash: [1; 16], crypt_options: 0 };
        assert!(!low.is_high_id());
        let many: Vec<SourceRecord> = (0..501).map(|i| rec([203, 0, 113, i as u8], 4662, i as u8)).collect();
        let payload = answer_payload(&id, &[many, vec![low]].concat(), VERSION).unwrap();
        assert_eq!(parse_answer(&payload).unwrap().sources.len(), 500);
    }

    #[test]
    fn sx2_rejects_wrong_record_length() {
        let mut payload = answer_payload(&[0u8; 16], &[rec([1, 2, 3, 4], 4662, 1)], VERSION).unwrap();
        payload.pop();
        assert!(parse_answer(&payload).is_err());
    }
}
