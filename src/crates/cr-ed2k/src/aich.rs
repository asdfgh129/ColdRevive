//! eMule 0.60d AICH：SHA-1 哈希树与 `OP_AICHREQUEST/OP_AICHANSWER` 线格式。
//!
//! 字节依据（`srchybrid` @ `eMule_v0.60d-community` / `033762b`）：
//! - `Opcodes.h`: `PARTSIZE=9728000`, `EMBLOCKSIZE=184320`,
//!   `OP_AICHREQUEST=0x9B`, `OP_AICHANSWER=0x9C`, `HASHSIZE=20`。
//! - `SHAHashSet.cpp::CAICHHashTree::FindHash/ReCalculateHash/SetBlockHash`：
//!   叶节点是每 `EMBLOCKSIZE` 字节的 SHA-1；内部节点是 `SHA1(left||right)`；
//!   根节点（文件 > PARTSIZE 时先是 PARTSIZE 子树，再是 EMBLOCKSIZE 子树）即 master hash。
//! - `SHAHashSet.cpp::CreatePartRecoveryData/WriteHash/WriteLowestLevelHashes`：
//!   hash identifier 是从根开始的二进制路径，根 = 1，左孩子追加 1、右孩子追加 0。
//!   恢复数据 = `<count u16>[<id u16><hash 20>]<count32 u16=0>`。
//! - `DownloadClient.cpp::SendAICHRequest/ProcessAICHAnswer/ProcessAICHRequest`：
//!   请求负载 = `<fileID 16><part u16><master 20>`；应答正常时同头 + 恢复数据，
//!   拒绝时只有 16 字节 fileID。
//!
//! >4 GiB 的 32-bit hash identifier 不在此实现内（与现有 I64 边界一致）。

use crate::wire::Hash16;
use cr_hash::sha1;

pub const PART_SIZE: u64 = 9_728_000;
pub const EMBLOCK_SIZE: u64 = 184_320;
pub const HASH_SIZE: usize = 20;
pub const OP_AICHREQUEST: u8 = 0x9B;
pub const OP_AICHANSWER: u8 = 0x9C;

type AichHash = [u8; HASH_SIZE];

#[derive(Clone, Debug)]
struct Node {
    start: u64,
    size: u64,
    id: u32,
    left: Option<Box<Node>>,
    right: Option<Box<Node>>,
    hash: Option<AichHash>,
}

impl Node {
    fn base(size: u64) -> u64 {
        if size <= PART_SIZE { EMBLOCK_SIZE } else { PART_SIZE }
    }

    /// 只建结构，不读数据。验证恢复数据时用：master 由对端提供，不能从待验字节重算。
    fn skeleton(start: u64, size: u64, is_left: bool, id: u32, _depth: u32) -> Node {
        let base = Self::base(size);
        let (left, right) = if size <= base {
            (None, None)
        } else {
            // eMule FindHash: nLeft = ((nBlocks + is_left) / 2) * base。
            let blocks = size / base + u64::from(size % base != 0);
            let n_left = ((blocks + u64::from(is_left)) / 2) * base;
            let n_right = size - n_left;
            let left_id = (id << 1) | 1;
            let right_id = id << 1;
            (
                Some(Box::new(Node::skeleton(start, n_left, true, left_id, _depth + 1))),
                Some(Box::new(Node::skeleton(start + n_left, n_right, false, right_id, _depth + 1))),
            )
        };
        Node { start, size, id, left, right, hash: None }
    }

    fn fill_hashes(&mut self, data: &[u8]) -> Result<(), String> {
        if self.left.is_none() && self.right.is_none() {
            let s = self.start as usize;
            let e = (self.start + self.size) as usize;
            if e > data.len() {
                return Err(format!("AICH leaf {s}..{e} exceeds data len {}", data.len()));
            }
            self.hash = Some(sha1(&data[s..e]));
            return Ok(());
        }
        let left = self.left.as_mut().ok_or("AICH tree missing left child")?;
        let right = self.right.as_mut().ok_or("AICH tree missing right child")?;
        left.fill_hashes(data)?;
        right.fill_hashes(data)?;
        let l = left.hash.ok_or("AICH left hash missing")?;
        let r = right.hash.ok_or("AICH right hash missing")?;
        let mut all = Vec::with_capacity(2 * HASH_SIZE);
        all.extend_from_slice(&l);
        all.extend_from_slice(&r);
        self.hash = Some(sha1(&all));
        Ok(())
    }

    fn find_range(&self, start: u64, size: u64) -> Option<(&Node, u32)> {
        if self.start == start && self.size == size {
            return Some((self, 0));
        }
        let left = self.left.as_ref()?;
        if start >= left.start && start + size <= left.start + left.size {
            return left.find_range(start, size).map(|(n, d)| (n, d + 1));
        }
        let right = self.right.as_ref()?;
        if start >= right.start && start + size <= right.start + right.size {
            return right.find_range(start, size).map(|(n, d)| (n, d + 1));
        }
        None
    }

    fn find_id_mut(&mut self, id: u32) -> Option<&mut Node> {
        if self.id == id {
            return Some(self);
        }
        if let Some(left) = self.left.as_mut() {
            if let Some(n) = left.find_id_mut(id) {
                return Some(n);
            }
        }
        if let Some(right) = self.right.as_mut() {
            return right.find_id_mut(id);
        }
        None
    }

    fn collect_siblings(&self, start: u64, size: u64, out: &mut Vec<(u32, AichHash)>) -> Result<(), String> {
        if self.start == start && self.size == size {
            return Ok(());
        }
        let left = self.left.as_ref().ok_or("AICH tree missing left child")?;
        let right = self.right.as_ref().ok_or("AICH tree missing right child")?;
        if start >= left.start && start + size <= left.start + left.size {
            out.push((right.id, right.hash.ok_or("AICH sibling hash missing")?));
            return left.collect_siblings(start, size, out);
        }
        if start >= right.start && start + size <= right.start + right.size {
            out.push((left.id, left.hash.ok_or("AICH sibling hash missing")?));
            return right.collect_siblings(start, size, out);
        }
        Err(format!("AICH part range {start}..{} not in node {}..{}", start + size, self.start, self.start + self.size))
    }

    fn collect_leaves(&self, out: &mut Vec<(u32, AichHash)>) -> Result<(), String> {
        if self.left.is_none() && self.right.is_none() {
            out.push((self.id, self.hash.ok_or("AICH leaf hash missing")?));
            return Ok(());
        }
        self.left.as_ref().ok_or("AICH tree missing left child")?.collect_leaves(out)?;
        self.right.as_ref().ok_or("AICH tree missing right child")?.collect_leaves(out)
    }

    /// 按 eMule `ReCalculateHash` 的三态语义重算：返回 `None` 表示该子树没有可用 hash。
    /// 恢复数据只包含「根到目标 part 的路径兄弟 + 目标 part 的最低层叶子」，
    /// 因此不能对已有 hash 的兄弟子树继续索取叶子。
    fn recalculate(&self) -> Result<Option<AichHash>, String> {
        let (left, right) = match (&self.left, &self.right) {
            (Some(l), Some(r)) => (l, r),
            _ => return Ok(self.hash),
        };
        let l = left.recalculate()?;
        let r = right.recalculate()?;
        if let Some(have) = self.hash {
            if let (Some(lh), Some(rh)) = (l, r) {
                let mut all = Vec::with_capacity(2 * HASH_SIZE);
                all.extend_from_slice(&lh);
                all.extend_from_slice(&rh);
                if sha1(&all) != have {
                    return Err(format!("AICH hash mismatch at identifier {:#x}", self.id));
                }
            }
            return Ok(Some(have));
        }
        if let (Some(lh), Some(rh)) = (l, r) {
            let mut all = Vec::with_capacity(2 * HASH_SIZE);
            all.extend_from_slice(&lh);
            all.extend_from_slice(&rh);
            return Ok(Some(sha1(&all)));
        }
        Ok(None)
    }
}

/// eMule 0.60d 的 AICH 恢复哈希集。
#[derive(Clone, Debug)]
pub struct AichHashSet {
    root: Node,
    data_size: u64,
}

impl AichHashSet {
    /// 从完整内容建树（发送端/自查用）。
    pub fn new(data: &[u8]) -> Result<Self, String> {
        let mut set = Self::from_size(data.len() as u64);
        set.root.fill_hashes(data)?;
        Ok(set)
    }

    /// 只建树结构，hash 全空（接收恢复数据时用）。
    pub fn from_size(data_size: u64) -> Self {
        let root = Node::skeleton(0, data_size, true, 1, 0);
        AichHashSet { root, data_size }
    }

    pub fn data_size(&self) -> u64 { self.data_size }

    pub fn master_hash(&self) -> Result<AichHash, String> {
        self.root.hash.ok_or_else(|| "AICH master hash not computed".into())
    }

    pub fn part_count(&self) -> u32 {
        if self.data_size == 0 { 0 } else { ((self.data_size - 1) / PART_SIZE + 1) as u32 }
    }

    pub fn part_size(&self, part: u32) -> Result<u64, String> {
        let start = u64::from(part) * PART_SIZE;
        if part >= self.part_count() || start >= self.data_size {
            return Err(format!("AICH part {part} out of range"));
        }
        Ok((self.data_size - start).min(PART_SIZE))
    }

    /// AICH part hash（文件 <= PARTSIZE 时等于 master hash）。
    pub fn part_hashes(&self) -> Result<Vec<AichHash>, String> {
        let mut out = Vec::with_capacity(self.part_count() as usize);
        for part in 0..self.part_count() {
            let size = self.part_size(part)?;
            let start = u64::from(part) * PART_SIZE;
            let (node, _) = self.root.find_range(start, size)
                .ok_or_else(|| format!("AICH node for part {part} not found"))?;
            out.push(node.hash.ok_or_else(|| format!("AICH part {part} hash missing"))?);
        }
        Ok(out)
    }

    /// 生成 0x9C 的恢复数据负载（不含 fileID/part/master 头）。
    pub fn part_recovery_data(&self, part: u32) -> Result<Vec<u8>, String> {
        if self.master_hash().is_err() {
            return Err("AICH recovery data requires a computed hash set".into());
        }
        let size = self.part_size(part)?;
        let start = u64::from(part) * PART_SIZE;
        let (node, depth) = self.root.find_range(start, size)
            .ok_or_else(|| format!("AICH node for part {part} not found"))?;

        let mut pairs = Vec::new();
        self.root.collect_siblings(start, size, &mut pairs)?;
        node.collect_leaves(&mut pairs)?;
        let expected = depth as usize + (size / EMBLOCK_SIZE + u64::from(size % EMBLOCK_SIZE != 0)) as usize;
        if pairs.len() != expected {
            return Err(format!("AICH recovery count {} != expected {expected}", pairs.len()));
        }
        if pairs.iter().any(|(id, _)| *id > u16::MAX as u32) {
            return Err("AICH 32-bit identifiers (>4 GiB) not implemented".into());
        }

        let mut out = Vec::with_capacity(2 + pairs.len() * (2 + HASH_SIZE) + 2);
        push_u16(&mut out, pairs.len() as u16);
        for (id, hash) in pairs {
            push_u16(&mut out, id as u16);
            out.extend_from_slice(&hash);
        }
        push_u16(&mut out, 0); // no 32-bit identifiers
        Ok(out)
    }

    /// 用给定的 master hash 校验恢复数据，并逐块核对已收字节的 SHA-1。
    /// `part_data` 必须是该 part 的完整字节（长度 == part_size）。
    pub fn verify_part_recovery(
        &self,
        part: u32,
        part_data: &[u8],
        recovery: &[u8],
        expected_master: &AichHash,
    ) -> Result<AichVerification, String> {
        let size_u64 = self.part_size(part)?;
        let size = size_u64 as usize;
        if part_data.len() != size {
            return Err(format!("AICH part data len {} != {size}", part_data.len()));
        }
        let pairs = parse_recovery_pairs(recovery)?;
        if pairs.is_empty() {
            return Err("AICH recovery data has no hashes".into());
        }
        let start = u64::from(part) * PART_SIZE;
        let (_, depth) = self.root.find_range(start, size_u64)
            .ok_or_else(|| format!("AICH node for part {part} not found"))?;
        let expected = depth as usize
            + (size_u64 / EMBLOCK_SIZE + u64::from(size_u64 % EMBLOCK_SIZE != 0)) as usize;
        if pairs.len() != expected {
            return Err(format!("AICH recovery count {} != expected {expected}", pairs.len()));
        }
        if pairs.iter().any(|(id, _)| *id == 1) {
            return Err("AICH recovery data tried to overwrite master hash".into());
        }
        let mut set = AichHashSet::from_size(self.data_size);
        set.root.hash = Some(*expected_master);
        for (id, hash) in pairs {
            let node = set.root.find_id_mut(id)
                .ok_or_else(|| format!("AICH identifier {:#x} not in tree", id))?;
            if let Some(have) = node.hash {
                if have != hash {
                    return Err(format!("AICH conflicting hash for identifier {:#x}", id));
                }
            } else {
                node.hash = Some(hash);
            }
        }
        let computed_master = set.root.recalculate()?
            .ok_or_else(|| "AICH recovery data does not reproduce master hash".to_string())?;
        if computed_master != *expected_master {
            return Err("AICH recovery data does not reproduce master hash".into());
        }
        let (part_node, _) = set.root.find_range(start, size_u64)
            .ok_or_else(|| format!("AICH node for part {part} not found"))?;
        let mut leaves = Vec::new();
        part_node.collect_leaves(&mut leaves)?;
        let mut offset = 0usize;
        for (id, hash) in leaves {
            let end = (offset + EMBLOCK_SIZE as usize).min(size);
            let actual = sha1(&part_data[offset..end]);
            if actual != hash {
                return Err(format!("AICH block at offset {offset} (id {id:#x}) SHA-1 mismatch"));
            }
            offset = end;
        }
        if offset != size {
            return Err(format!("AICH leaves cover {offset} of {size} bytes"));
        }
        Ok(AichVerification { part, master: *expected_master, leaves_verified: (size / EMBLOCK_SIZE as usize) + usize::from(size % EMBLOCK_SIZE as usize != 0) })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AichVerification {
    pub part: u32,
    pub master: AichHash,
    pub leaves_verified: usize,
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn parse_recovery_pairs(payload: &[u8]) -> Result<Vec<(u32, AichHash)>, String> {
    if payload.len() < 4 {
        return Err("AICH recovery too short".into());
    }
    let count = u16::from_le_bytes([payload[0], payload[1]]) as usize;
    let need = 2 + count * (2 + HASH_SIZE) + 2;
    if payload.len() < need {
        return Err(format!("AICH recovery len {} < {need}", payload.len()));
    }
    let mut out = Vec::with_capacity(count);
    let mut pos = 2;
    for _ in 0..count {
        let id = u16::from_le_bytes([payload[pos], payload[pos + 1]]) as u32;
        pos += 2;
        let mut hash = [0u8; HASH_SIZE];
        hash.copy_from_slice(&payload[pos..pos + HASH_SIZE]);
        pos += HASH_SIZE;
        out.push((id, hash));
    }
    let count32 = u16::from_le_bytes([payload[pos], payload[pos + 1]]);
    if count32 != 0 {
        return Err("AICH 32-bit identifiers not implemented".into());
    }
    if pos + 2 != payload.len() {
        return Err(format!("AICH recovery trailing bytes {} != 0", payload.len() - pos - 2));
    }
    Ok(out)
}

/// `OP_AICHREQUEST` 负载：`<fileID 16><part u16><master 20>`。
pub fn aich_request_payload(file_id: &Hash16, part: u16, master: &AichHash) -> Vec<u8> {
    let mut out = Vec::with_capacity(38);
    out.extend_from_slice(file_id);
    push_u16(&mut out, part);
    out.extend_from_slice(master);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AichRequest {
    pub file_id: Hash16,
    pub part: u16,
    pub master: AichHash,
}

pub fn parse_aich_request(payload: &[u8]) -> Result<AichRequest, String> {
    if payload.len() != 38 {
        return Err(format!("AICH request len {} != 38", payload.len()));
    }
    let mut file_id = [0u8; 16];
    file_id.copy_from_slice(&payload[..16]);
    let part = u16::from_le_bytes([payload[16], payload[17]]);
    let mut master = [0u8; HASH_SIZE];
    master.copy_from_slice(&payload[18..38]);
    Ok(AichRequest { file_id, part, master })
}

/// `OP_AICHANSWER` 负载：正常为 `<fileID 16><part u16><master 20><recovery>`，
/// 拒绝时只有 `<fileID 16>`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AichAnswer {
    pub file_id: Hash16,
    pub part: Option<u16>,
    pub master: Option<AichHash>,
    pub recovery: Vec<u8>,
}

pub fn aich_answer_payload(file_id: &Hash16, part: u16, master: &AichHash, recovery: &[u8]) -> Vec<u8> {
    let mut out = aich_request_payload(file_id, part, master);
    out.extend_from_slice(recovery);
    out
}

pub fn aich_deny_payload(file_id: &Hash16) -> Vec<u8> {
    file_id.to_vec()
}

pub fn parse_aich_answer(payload: &[u8]) -> Result<AichAnswer, String> {
    if payload.len() < 16 {
        return Err(format!("AICH answer len {} < 16", payload.len()));
    }
    let mut file_id = [0u8; 16];
    file_id.copy_from_slice(&payload[..16]);
    if payload.len() == 16 {
        return Ok(AichAnswer { file_id, part: None, master: None, recovery: Vec::new() });
    }
    if payload.len() < 38 {
        return Err(format!("AICH answer len {} < 38", payload.len()));
    }
    let part = u16::from_le_bytes([payload[16], payload[17]]);
    let mut master = [0u8; HASH_SIZE];
    master.copy_from_slice(&payload[18..38]);
    Ok(AichAnswer { file_id, part: Some(part), master: Some(master), recovery: payload[38..].to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        // 跨两个 EMBLOCKSIZE 的确定性样本，避免全零掩盖哈希错误。
        (0..(EMBLOCK_SIZE as usize * 2 + 37)).map(|i| ((i * 31 + 17) % 251) as u8).collect()
    }

    #[test]
    fn aich_tree_master_uses_sha1_left_right() {
        let data = sample();
        let set = AichHashSet::new(&data).unwrap();
        let leaf0 = sha1(&data[..EMBLOCK_SIZE as usize]);
        let leaf1 = sha1(&data[EMBLOCK_SIZE as usize..EMBLOCK_SIZE as usize * 2]);
        let leaf2 = sha1(&data[EMBLOCK_SIZE as usize * 2..]);
        let mut l01 = Vec::new();
        l01.extend_from_slice(&leaf0);
        l01.extend_from_slice(&leaf1);
        let n01 = sha1(&l01);
        let mut all = Vec::new();
        all.extend_from_slice(&n01);
        all.extend_from_slice(&leaf2);
        assert_eq!(set.master_hash().unwrap(), sha1(&all));
    }

    #[test]
    fn aich_recovery_roundtrip_verifies_blocks() {
        let data = sample();
        let set = AichHashSet::new(&data).unwrap();
        let recovery = set.part_recovery_data(0).unwrap();
        let verified = set.verify_part_recovery(0, &data, &recovery, &set.master_hash().unwrap()).unwrap();
        assert_eq!(verified.part, 0);
        assert_eq!(verified.leaves_verified, 3);
    }

    #[test]
    fn aich_recovery_roundtrip_multipart_partial_tree() {
        // 跨 PARTSIZE 后，恢复数据只含路径兄弟与目标 part 叶子；
        // 校验器不得向兄弟子树索取未发送的叶子。
        let data: Vec<u8> = (0..(PART_SIZE as usize + EMBLOCK_SIZE as usize + 7))
            .map(|i| ((i * 37 + 11) % 251) as u8)
            .collect();
        let set = AichHashSet::new(&data).unwrap();
        let master = set.master_hash().unwrap();
        assert_eq!(set.part_count(), 2);
        for part in 0..set.part_count() {
            let recovery = set.part_recovery_data(part).unwrap();
            let start = part as usize * PART_SIZE as usize;
            let size = (data.len() - start).min(PART_SIZE as usize);
            let verified = AichHashSet::from_size(data.len() as u64)
                .verify_part_recovery(part, &data[start..start + size], &recovery, &master)
                .unwrap();
            assert_eq!(verified.part, part);
            assert!(verified.leaves_verified > 0);
        }
    }

    #[test]
    fn aich_request_answer_wire_roundtrip() {
        let id = [0x11u8; 16];
        let master = [0x22u8; HASH_SIZE];
        let req = aich_request_payload(&id, 3, &master);
        assert_eq!(req.len(), 38);
        let parsed = parse_aich_request(&req).unwrap();
        assert_eq!((parsed.file_id, parsed.part, parsed.master), (id, 3, master));

        let answer = aich_answer_payload(&id, 3, &master, &[0x05, 0x00, 0x02, 0x00, 7, 7, 0x00, 0x00]);
        let parsed = parse_aich_answer(&answer).unwrap();
        assert_eq!(parsed.part, Some(3));
        assert_eq!(parsed.recovery, &[0x05, 0x00, 0x02, 0x00, 7, 7, 0x00, 0x00]);
        assert!(parse_aich_answer(&aich_deny_payload(&id)).unwrap().part.is_none());
    }

    #[test]
    fn aich_rejects_corrupt_recovery() {
        let data = sample();
        let set = AichHashSet::new(&data).unwrap();
        let mut recovery = set.part_recovery_data(0).unwrap();
        recovery[5] ^= 0x01;
        assert!(set.verify_part_recovery(0, &data, &recovery, &set.master_hash().unwrap()).is_err());
    }
}
