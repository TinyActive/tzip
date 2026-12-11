//! Binary layout of the TZIP container (see docs/TZIP.md). All integers are little endian.

use crate::error::{ArchiveError, Result};

pub const MAGIC: [u8; 8] = [0x89, b'T', b'Z', b'I', b'P', 0x0D, 0x0A, 0x1A];
pub const END_MAGIC: [u8; 8] = *b"TZIPEND\0";
pub const VERSION_MAJOR: u8 = 1;
pub const VERSION_MINOR: u8 = 0;

pub const HEADER_LEN: usize = 108;
pub const HEADER_PREFIX_LEN: usize = 60;
pub const FOOTER_LEN: usize = 96;
pub const BLOCK_HEADER_LEN: usize = 32;
pub const BLOCK_SYNC: [u8; 4] = *b"TBK\x01";
pub const TAG_LEN: usize = 16;

pub const MIN_BLOCK_LOG2: u8 = 16;
pub const MAX_BLOCK_LOG2: u8 = 26;

pub const FLAG_ENCRYPTED: u16 = 1;
pub const BLOCK_STORED: u8 = 1;
pub const BLOCK_ENCRYPTED: u8 = 2;
pub const CODEC_STORE: u8 = 0;
pub const CODEC_ZSTD: u8 = 1;

pub const MAX_INDEX_PLAIN: u64 = 512 * 1024 * 1024;
pub const MAX_PATH_LEN: usize = 32 * 1024;
pub const NO_MTIME: i64 = i64::MIN;
pub const NO_MODE: u32 = u32::MAX;
const MIN_ENTRY_LEN: usize = 65;
const BLOCK_INFO_LEN: usize = 16;

pub const KDF_MAX_MEMORY_KIB: u32 = 256 * 1024;
pub const KDF_MAX_PASSES: u32 = 8;
pub const KDF_MAX_LANES: u32 = 8;

pub fn corrupt(msg: impl AsRef<str>) -> ArchiveError {
    ArchiveError::Corrupt(format!("TZIP: {}", msg.as_ref()))
}

pub fn hash16(data: &[u8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    out.copy_from_slice(&blake3::hash(data).as_bytes()[..16]);
    out
}

pub fn block_log2_for(size: u32) -> Option<u8> {
    (size.is_power_of_two() && (1u32 << MIN_BLOCK_LOG2..=1u32 << MAX_BLOCK_LOG2).contains(&size)).then(|| size.trailing_zeros() as u8)
}

#[derive(Debug, Clone)]
pub struct Header {
    pub flags: u16,
    pub codec: u8,
    pub level: i8,
    pub block_log2: u8,
    pub file_id: [u8; 16],
    pub salt: [u8; 16],
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
    pub key_check: [u8; 32],
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3], b[at + 4], b[at + 5], b[at + 6], b[at + 7]])
}

impl Header {
    pub fn encrypted(&self) -> bool {
        self.flags & FLAG_ENCRYPTED != 0
    }

    pub fn block_size(&self) -> usize {
        1usize << self.block_log2
    }

    pub fn prefix(&self) -> [u8; HEADER_PREFIX_LEN] {
        let mut b = [0u8; HEADER_PREFIX_LEN];
        b[..8].copy_from_slice(&MAGIC);
        b[8] = VERSION_MAJOR;
        b[9] = VERSION_MINOR;
        b[10..12].copy_from_slice(&self.flags.to_le_bytes());
        b[12] = self.codec;
        b[13] = self.level as u8;
        b[14] = self.block_log2;
        b[16..32].copy_from_slice(&self.file_id);
        b[32..48].copy_from_slice(&self.salt);
        b[48..52].copy_from_slice(&self.m_cost.to_le_bytes());
        b[52..56].copy_from_slice(&self.t_cost.to_le_bytes());
        b[56..60].copy_from_slice(&self.p_cost.to_le_bytes());
        b
    }

    /// Binds every encrypted structure to this exact header.
    pub fn aad_base(&self) -> [u8; 16] {
        hash16(&self.prefix())
    }

    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[..HEADER_PREFIX_LEN].copy_from_slice(&self.prefix());
        b[60..92].copy_from_slice(&self.key_check);
        let h = hash16(&b[..92]);
        b[92..].copy_from_slice(&h);
        b
    }

    pub fn decode(b: &[u8; HEADER_LEN]) -> Result<Self> {
        if b[..8] != MAGIC {
            return Err(corrupt("bad magic number"));
        }
        if b[8] != VERSION_MAJOR {
            return Err(ArchiveError::Unsupported(format!("TZIP format version {}.{} (this program reads {VERSION_MAJOR}.x)", b[8], b[9])));
        }
        if hash16(&b[..92]) != b[92..] {
            return Err(corrupt("the header is damaged"));
        }
        let flags = u16_at(b, 10);
        if flags & !FLAG_ENCRYPTED != 0 {
            return Err(ArchiveError::Unsupported(format!("TZIP feature flags {flags:#06x}")));
        }
        let codec = b[12];
        if codec != CODEC_STORE && codec != CODEC_ZSTD {
            return Err(ArchiveError::Unsupported(format!("TZIP codec {codec}")));
        }
        let block_log2 = b[14];
        if !(MIN_BLOCK_LOG2..=MAX_BLOCK_LOG2).contains(&block_log2) {
            return Err(corrupt("invalid block size"));
        }
        let mut file_id = [0u8; 16];
        file_id.copy_from_slice(&b[16..32]);
        let mut salt = [0u8; 16];
        salt.copy_from_slice(&b[32..48]);
        let mut key_check = [0u8; 32];
        key_check.copy_from_slice(&b[60..92]);
        let h = Header {
            flags,
            codec,
            level: b[13] as i8,
            block_log2,
            file_id,
            salt,
            m_cost: u32_at(b, 48),
            t_cost: u32_at(b, 52),
            p_cost: u32_at(b, 56),
            key_check,
        };
        if h.encrypted()
            && (h.m_cost == 0
                || h.m_cost > KDF_MAX_MEMORY_KIB
                || h.t_cost == 0
                || h.t_cost > KDF_MAX_PASSES
                || h.p_cost == 0
                || h.p_cost > KDF_MAX_LANES)
        {
            return Err(ArchiveError::Unsupported("TZIP key derivation parameters out of the supported range".into()));
        }
        Ok(h)
    }
}

#[derive(Debug, Clone)]
pub struct Footer {
    pub index_offset: u64,
    pub index_len: u64,
    pub index2_offset: u64,
    pub index_plain_len: u64,
    pub index_hash: [u8; 16],
    pub total_raw: u64,
    pub block_count: u64,
    pub entry_count: u64,
}

impl Footer {
    pub fn encode(&self) -> [u8; FOOTER_LEN] {
        let mut b = [0u8; FOOTER_LEN];
        b[0..8].copy_from_slice(&self.index_offset.to_le_bytes());
        b[8..16].copy_from_slice(&self.index_len.to_le_bytes());
        b[16..24].copy_from_slice(&self.index2_offset.to_le_bytes());
        b[24..32].copy_from_slice(&self.index_plain_len.to_le_bytes());
        b[32..48].copy_from_slice(&self.index_hash);
        b[48..56].copy_from_slice(&self.total_raw.to_le_bytes());
        b[56..64].copy_from_slice(&self.block_count.to_le_bytes());
        b[64..72].copy_from_slice(&self.entry_count.to_le_bytes());
        let h = hash16(&b[..72]);
        b[72..88].copy_from_slice(&h);
        b[88..].copy_from_slice(&END_MAGIC);
        b
    }

    pub fn decode(b: &[u8; FOOTER_LEN]) -> Result<Self> {
        if b[88..] != END_MAGIC {
            return Err(corrupt("the end of the archive is missing or damaged (truncated file?)"));
        }
        if hash16(&b[..72]) != b[72..88] {
            return Err(corrupt("the footer is damaged"));
        }
        let mut index_hash = [0u8; 16];
        index_hash.copy_from_slice(&b[32..48]);
        Ok(Footer {
            index_offset: u64_at(b, 0),
            index_len: u64_at(b, 8),
            index2_offset: u64_at(b, 16),
            index_plain_len: u64_at(b, 24),
            index_hash,
            total_raw: u64_at(b, 48),
            block_count: u64_at(b, 56),
            entry_count: u64_at(b, 64),
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BlockHeader {
    pub flags: u8,
    pub raw_len: u32,
    pub payload_len: u32,
    pub hash: [u8; 16],
}

impl BlockHeader {
    pub fn encode(&self) -> [u8; BLOCK_HEADER_LEN] {
        let mut b = [0u8; BLOCK_HEADER_LEN];
        b[..4].copy_from_slice(&BLOCK_SYNC);
        b[4] = self.flags;
        b[8..12].copy_from_slice(&self.raw_len.to_le_bytes());
        b[12..16].copy_from_slice(&self.payload_len.to_le_bytes());
        b[16..].copy_from_slice(&self.hash);
        b
    }

    pub fn decode(b: &[u8]) -> Result<Self> {
        if b.len() < BLOCK_HEADER_LEN || b[..4] != BLOCK_SYNC || b[5..8] != [0, 0, 0] {
            return Err(corrupt("block header damaged"));
        }
        let mut hash = [0u8; 16];
        hash.copy_from_slice(&b[16..32]);
        Ok(Self { flags: b[4], raw_len: u32_at(b, 8), payload_len: u32_at(b, 12), hash })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BlockInfo {
    pub offset: u64,
    pub payload_len: u32,
    pub raw_len: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TzKind {
    File,
    Dir,
}

#[derive(Debug, Clone)]
pub struct TzEntry {
    pub kind: TzKind,
    pub path: String,
    pub size: u64,
    pub mtime: Option<i64>,
    pub mode: Option<u32>,
    pub offset: u64,
    pub hash: [u8; 32],
}

pub fn encode_index(entries: &[TzEntry], blocks: &[BlockInfo]) -> Vec<u8> {
    let mut v = Vec::with_capacity(16 + entries.len() * 96 + blocks.len() * BLOCK_INFO_LEN);
    v.extend_from_slice(&(entries.len() as u64).to_le_bytes());
    v.extend_from_slice(&(blocks.len() as u64).to_le_bytes());
    for e in entries {
        v.push(if e.kind == TzKind::File { 0 } else { 1 });
        v.extend_from_slice(&(e.path.len() as u32).to_le_bytes());
        v.extend_from_slice(e.path.as_bytes());
        v.extend_from_slice(&e.size.to_le_bytes());
        v.extend_from_slice(&e.mtime.unwrap_or(NO_MTIME).to_le_bytes());
        v.extend_from_slice(&e.mode.unwrap_or(NO_MODE).to_le_bytes());
        v.extend_from_slice(&e.offset.to_le_bytes());
        v.extend_from_slice(&e.hash);
    }
    for b in blocks {
        v.extend_from_slice(&b.offset.to_le_bytes());
        v.extend_from_slice(&b.payload_len.to_le_bytes());
        v.extend_from_slice(&b.raw_len.to_le_bytes());
    }
    v
}

struct Cursor<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|e| *e <= self.b.len()).ok_or_else(|| corrupt("the index is truncated"))?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32_at(self.take(4)?, 0))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64_at(self.take(8)?, 0))
    }
}

pub fn decode_index(plain: &[u8]) -> Result<(Vec<TzEntry>, Vec<BlockInfo>)> {
    let mut c = Cursor { b: plain, pos: 0 };
    let entry_count = c.u64()?;
    let block_count = c.u64()?;
    let min_needed =
        entry_count.checked_mul(MIN_ENTRY_LEN as u64).and_then(|a| a.checked_add(block_count.checked_mul(BLOCK_INFO_LEN as u64)?));
    if min_needed.is_none_or(|n| n > plain.len() as u64) {
        return Err(corrupt("the index counts do not fit its size"));
    }
    let mut entries = Vec::with_capacity(entry_count as usize);
    for _ in 0..entry_count {
        let kind = match c.u8()? {
            0 => TzKind::File,
            1 => TzKind::Dir,
            k => return Err(corrupt(format!("unknown entry kind {k}"))),
        };
        let len = c.u32()? as usize;
        if len > MAX_PATH_LEN {
            return Err(corrupt("an entry path is too long"));
        }
        let path = std::str::from_utf8(c.take(len)?).map_err(|_| corrupt("an entry path is not valid UTF-8"))?.to_string();
        let size = c.u64()?;
        let mtime = c.u64()? as i64;
        let mode = c.u32()?;
        let offset = c.u64()?;
        let mut hash = [0u8; 32];
        hash.copy_from_slice(c.take(32)?);
        entries.push(TzEntry {
            kind,
            path,
            size,
            mtime: (mtime != NO_MTIME).then_some(mtime),
            mode: (mode != NO_MODE).then_some(mode),
            offset,
            hash,
        });
    }
    let mut blocks = Vec::with_capacity(block_count as usize);
    for _ in 0..block_count {
        blocks.push(BlockInfo { offset: c.u64()?, payload_len: c.u32()?, raw_len: c.u32()? });
    }
    if c.pos != plain.len() {
        return Err(corrupt("unexpected data after the index"));
    }
    Ok((entries, blocks))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encrypted_header(m_cost: u32, t_cost: u32, p_cost: u32) -> Header {
        Header {
            flags: FLAG_ENCRYPTED,
            codec: CODEC_ZSTD,
            level: 3,
            block_log2: 20,
            file_id: [1; 16],
            salt: [2; 16],
            m_cost,
            t_cost,
            p_cost,
            key_check: [3; 32],
        }
    }

    #[test]
    fn key_derivation_parameters_from_the_file_are_bounded() {
        assert!(Header::decode(&encrypted_header(19 * 1024, 2, 1).encode()).is_ok());
        assert!(Header::decode(&encrypted_header(KDF_MAX_MEMORY_KIB, KDF_MAX_PASSES, KDF_MAX_LANES).encode()).is_ok());
        for (m, t, p) in [
            (0, 2, 1),
            (KDF_MAX_MEMORY_KIB + 1, 2, 1),
            (u32::MAX, 2, 1),
            (19 * 1024, 0, 1),
            (19 * 1024, u32::MAX, 1),
            (19 * 1024, 2, 0),
            (19 * 1024, 2, u32::MAX),
        ] {
            assert!(Header::decode(&encrypted_header(m, t, p).encode()).is_err(), "{m} {t} {p}");
        }
    }

    const _: () = assert!(KDF_MAX_MEMORY_KIB <= 256 * 1024 && KDF_MAX_PASSES <= 8 && KDF_MAX_LANES <= 8);
}
