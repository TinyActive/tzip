//! Password based encryption of TZIP blocks and index (Argon2id + XChaCha20-Poly1305).

use super::spec::{corrupt, Header, KDF_MAX_LANES, TAG_LEN};
use crate::error::{ArchiveError, Result};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

const KEY_CHECK_PLAIN: [u8; 16] = *b"tzip-key-check-1";
const CTR_KEY_CHECK: u64 = u64::MAX;
const CTR_INDEX: u64 = u64::MAX - 1;

pub const DEFAULT_M_COST_KIB: u32 = 19 * 1024;
pub const DEFAULT_T_COST: u32 = 2;
pub const DEFAULT_P_COST: u32 = 1;

pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| ArchiveError::io("cannot read system randomness", std::io::Error::other(e.to_string())))?;
    Ok(b)
}

pub struct Crypto {
    cipher: XChaCha20Poly1305,
    file_id: [u8; 16],
    aad_base: [u8; 16],
}

fn derive_key(password: &str, h: &Header) -> Result<Zeroizing<[u8; 32]>> {
    use argon2::{Algorithm, Argon2, Params, Version};
    debug_assert!(h.p_cost <= KDF_MAX_LANES);
    let params = Params::new(h.m_cost, h.t_cost, h.p_cost, Some(32))
        .map_err(|e| ArchiveError::Unsupported(format!("TZIP key derivation parameters: {e}")))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), &h.salt, key.as_mut())
        .map_err(|e| ArchiveError::Unsupported(format!("cannot derive the key: {e}")))?;
    Ok(key)
}

impl Crypto {
    fn with_key(key: &[u8; 32], h: &Header) -> Result<Self> {
        let cipher = XChaCha20Poly1305::new_from_slice(key).map_err(|_| corrupt("invalid key length"))?;
        Ok(Self { cipher, file_id: h.file_id, aad_base: h.aad_base() })
    }

    /// Creates the key and the key-check blob for a new archive; the header's KDF fields must be set.
    pub fn create(password: &str, h: &mut Header) -> Result<Self> {
        let key = derive_key(password, h)?;
        let c = Self::with_key(&key, h)?;
        let blob = c.seal(CTR_KEY_CHECK, b'K', &[], &KEY_CHECK_PLAIN)?;
        h.key_check.copy_from_slice(&blob);
        Ok(c)
    }

    /// Opens an existing archive; a wrong password gives `InvalidPassword`.
    pub fn open(password: &str, h: &Header) -> Result<Self> {
        let key = derive_key(password, h)?;
        let c = Self::with_key(&key, h)?;
        match c.open_with(CTR_KEY_CHECK, b'K', &[], &h.key_check) {
            Ok(p) if p == KEY_CHECK_PLAIN => Ok(c),
            _ => Err(ArchiveError::InvalidPassword),
        }
    }

    fn nonce(&self, counter: u64) -> XNonce {
        let mut n = [0u8; 24];
        n[..16].copy_from_slice(&self.file_id);
        n[16..].copy_from_slice(&counter.to_le_bytes());
        XNonce::from(n)
    }

    fn aad(&self, domain: u8, extra: &[u8]) -> Vec<u8> {
        let mut a = Vec::with_capacity(17 + extra.len());
        a.extend_from_slice(&self.aad_base);
        a.push(domain);
        a.extend_from_slice(extra);
        a
    }

    fn seal(&self, counter: u64, domain: u8, extra: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
        let aad = self.aad(domain, extra);
        self.cipher
            .encrypt(&self.nonce(counter), Payload { msg: plain, aad: &aad })
            .map_err(|_| ArchiveError::Io { context: "encryption failed".into(), source: std::io::Error::other("AEAD error") })
    }

    fn open_with(&self, counter: u64, domain: u8, extra: &[u8], data: &[u8]) -> std::result::Result<Vec<u8>, ()> {
        if data.len() < TAG_LEN {
            return Err(());
        }
        let aad = self.aad(domain, extra);
        self.cipher.decrypt(&self.nonce(counter), Payload { msg: data, aad: &aad }).map_err(|_| ())
    }

    fn block_extra(raw_len: u32, flags: u8) -> [u8; 5] {
        let mut e = [0u8; 5];
        e[..4].copy_from_slice(&raw_len.to_le_bytes());
        e[4] = flags;
        e
    }

    pub fn seal_block(&self, block_no: u64, raw_len: u32, flags: u8, plain: &[u8]) -> Result<Vec<u8>> {
        let mut extra = Vec::with_capacity(13);
        extra.extend_from_slice(&block_no.to_le_bytes());
        extra.extend_from_slice(&Self::block_extra(raw_len, flags));
        self.seal(block_no, b'B', &extra, plain)
    }

    pub fn open_block(&self, block_no: u64, raw_len: u32, flags: u8, data: &[u8]) -> std::result::Result<Vec<u8>, ()> {
        let mut extra = Vec::with_capacity(13);
        extra.extend_from_slice(&block_no.to_le_bytes());
        extra.extend_from_slice(&Self::block_extra(raw_len, flags));
        self.open_with(block_no, b'B', &extra, data)
    }

    pub fn seal_index(&self, plain: &[u8]) -> Result<Vec<u8>> {
        self.seal(CTR_INDEX, b'I', &[], plain)
    }

    pub fn open_index(&self, data: &[u8]) -> std::result::Result<Vec<u8>, ()> {
        self.open_with(CTR_INDEX, b'I', &[], data)
    }
}
