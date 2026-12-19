//! Pure-Rust streaming FIPS 180-4 SHA-256 digest implementation.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const BLOCK_BYTES: usize = 64;
const DIGEST_BYTES: usize = 32;
const STREAM_CHUNK_BYTES: usize = 8192;

const INITIAL_HASH: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

const ROUND_KEYS: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Incremental SHA-256 hasher.
#[derive(Debug, Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buffer: [u8; BLOCK_BYTES],
    buffer_len: usize,
    total_bytes: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    /// Creates a new SHA-256 hasher initialized to the FIPS 180-4 IV.
    pub const fn new() -> Self {
        Self {
            state: INITIAL_HASH,
            buffer: [0; BLOCK_BYTES],
            buffer_len: 0,
            total_bytes: 0,
        }
    }

    /// Feeds `data` into the hasher state, compressing full 64-byte blocks.
    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);
        if self.buffer_len > 0 {
            data = self.fill_buffered_block(data);
        }
        while data.len() >= BLOCK_BYTES {
            let (block, rest) = data.split_at(BLOCK_BYTES);
            compress_block(&mut self.state, block);
            data = rest;
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffer_len = data.len();
        }
    }

    /// Completes padding and returns the raw 32-byte digest.
    pub fn finalize(mut self) -> [u8; DIGEST_BYTES] {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.buffer[self.buffer_len] = 0x80;
        self.buffer_len += 1;
        if self.buffer_len > BLOCK_BYTES - 8 {
            self.buffer[self.buffer_len..].fill(0);
            compress_block(&mut self.state, &self.buffer);
            self.buffer_len = 0;
        }
        self.buffer[self.buffer_len..BLOCK_BYTES - 8].fill(0);
        self.buffer[BLOCK_BYTES - 8..].copy_from_slice(&bit_len.to_be_bytes());
        compress_block(&mut self.state, &self.buffer);
        state_to_bytes(&self.state)
    }

    /// Completes padding and returns the lowercase hexadecimal digest.
    pub fn finalize_hex(self) -> String {
        encode_hex(&self.finalize())
    }

    fn fill_buffered_block<'a>(&mut self, data: &'a [u8]) -> &'a [u8] {
        let take = (BLOCK_BYTES - self.buffer_len).min(data.len());
        self.buffer[self.buffer_len..self.buffer_len + take].copy_from_slice(&data[..take]);
        self.buffer_len += take;
        if self.buffer_len == BLOCK_BYTES {
            compress_block(&mut self.state, &self.buffer);
            self.buffer_len = 0;
        }
        &data[take..]
    }
}

/// Computes the lowercase hex SHA-256 digest of an in-memory byte slice.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize_hex()
}

/// Streams a file from disk and returns its lowercase hex SHA-256 digest.
pub fn sha256_file_hex(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; STREAM_CHUNK_BYTES];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(hasher.finalize_hex())
}

fn compress_block(state: &mut [u32; 8], block: &[u8]) {
    let schedule = build_schedule(block);
    let mut w = *state;
    for (&word, &key) in schedule.iter().zip(ROUND_KEYS.iter()) {
        run_round(&mut w, word, key);
    }
    for (slot, delta) in state.iter_mut().zip(w.iter()) {
        *slot = slot.wrapping_add(*delta);
    }
}

fn build_schedule(block: &[u8]) -> [u32; 64] {
    let mut schedule = [0u32; 64];
    for (idx, &chunk) in block.as_chunks::<4>().0.iter().enumerate() {
        schedule[idx] = u32::from_be_bytes(chunk);
    }
    for idx in 16..64 {
        let s0 = small_sigma0(schedule[idx - 15]);
        let s1 = small_sigma1(schedule[idx - 2]);
        schedule[idx] = schedule[idx - 16]
            .wrapping_add(s0)
            .wrapping_add(schedule[idx - 7])
            .wrapping_add(s1);
    }
    schedule
}

fn run_round(w: &mut [u32; 8], word: u32, key: u32) {
    let s1 = big_sigma1(w[4]);
    let ch = (w[4] & w[5]) ^ ((!w[4]) & w[6]);
    let t1 = w[7]
        .wrapping_add(s1)
        .wrapping_add(ch)
        .wrapping_add(key)
        .wrapping_add(word);
    let s0 = big_sigma0(w[0]);
    let maj = (w[0] & w[1]) ^ (w[0] & w[2]) ^ (w[1] & w[2]);
    let t2 = s0.wrapping_add(maj);
    *w = [
        t1.wrapping_add(t2),
        w[0],
        w[1],
        w[2],
        w[3].wrapping_add(t1),
        w[4],
        w[5],
        w[6],
    ];
}

fn big_sigma0(x: u32) -> u32 {
    x.rotate_right(2) ^ x.rotate_right(13) ^ x.rotate_right(22)
}

fn big_sigma1(x: u32) -> u32 {
    x.rotate_right(6) ^ x.rotate_right(11) ^ x.rotate_right(25)
}

fn small_sigma0(x: u32) -> u32 {
    x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3)
}

fn small_sigma1(x: u32) -> u32 {
    x.rotate_right(17) ^ x.rotate_right(19) ^ (x >> 10)
}

fn state_to_bytes(state: &[u32; 8]) -> [u8; DIGEST_BYTES] {
    let mut out = [0u8; DIGEST_BYTES];
    for (idx, word) in state.iter().enumerate() {
        out[idx * 4..(idx + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::{Sha256, sha256_file_hex, sha256_hex};

    #[test]
    fn sha256_matches_nist_vectors_and_streams_files() {
        let vectors: [(&[u8], &str); 3] = [
            (
                b"",
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            (
                b"abc",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
            (
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
                "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
            ),
        ];
        for (input, expected) in vectors {
            assert_eq!(sha256_hex(input), expected);
        }
        assert_streamed_and_file_match(&vec![b'a'; 10_000]);
    }

    fn assert_streamed_and_file_match(payload: &[u8]) {
        let mut streamed = Sha256::new();
        for chunk in payload.chunks(37) {
            streamed.update(chunk);
        }
        let expected = sha256_hex(payload);
        assert_eq!(streamed.finalize_hex(), expected);
        let tmp = TempDir::new().expect("tempdir");
        let file = tmp.path().join("payload.bin");
        fs::write(&file, payload).expect("write payload");
        assert_eq!(sha256_file_hex(&file).expect("hash file"), expected);
    }
}
