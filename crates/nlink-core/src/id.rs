//! 기기 ID — 기기 공개키(32바이트)와 그 글자 표기.
//!
//! 표기 = `nl` + base32(공개키 32바이트 ‖ 검사합 2바이트) = 57글자. 사람이 옮겨 적는 값이라
//! 검사합(CRC-16)으로 오타를 잡는다. 읽을 때는 대소문자 · 공백 · 하이픈을 너그럽게 받는다.

use core::fmt;
use core::str::FromStr;

/// 공개키 길이(바이트).
pub const PEER_ID_LEN: usize = 32;

const PREFIX: &str = "nl";
const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
const PAYLOAD_LEN: usize = PEER_ID_LEN + 2;
/// 본문 글자 수 = ceil(34 * 8 / 5).
const BODY_CHARS: usize = 55;

/// 기기 ID(공개키).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerId([u8; PEER_ID_LEN]);

/// 기기 ID 글자 표기를 읽지 못한 이유.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerIdError {
    /// `nl`로 시작하지 않는다.
    MissingPrefix,
    /// 허용하지 않는 글자.
    BadChar(char),
    /// 글자 수가 맞지 않는다.
    BadLength,
    /// 검사합이 맞지 않는다(오타).
    BadChecksum,
}

impl fmt::Display for PeerIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingPrefix => f.write_str("peer id must start with \"nl\""),
            Self::BadChar(c) => write!(f, "peer id has an invalid character {c:?}"),
            Self::BadLength => f.write_str("peer id has the wrong length"),
            Self::BadChecksum => f.write_str("peer id checksum mismatch (typo?)"),
        }
    }
}

impl std::error::Error for PeerIdError {}

impl PeerId {
    /// 공개키 바이트로 만든다.
    pub const fn from_bytes(bytes: [u8; PEER_ID_LEN]) -> Self {
        Self(bytes)
    }

    /// 공개키 바이트.
    pub const fn as_bytes(&self) -> &[u8; PEER_ID_LEN] {
        &self.0
    }

    /// 로그용 짧은 표기(앞 10글자). 전체 ID를 로그에 남기지 않기 위한 것.
    pub fn short(&self) -> String {
        let mut s = self.to_string();
        s.truncate(PREFIX.len() + 8);
        s
    }
}

impl fmt::Display for PeerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut payload = [0u8; PAYLOAD_LEN];
        payload[..PEER_ID_LEN].copy_from_slice(&self.0);
        payload[PEER_ID_LEN..].copy_from_slice(&crc16(&self.0).to_be_bytes());
        f.write_str(PREFIX)?;
        let (mut acc, mut bits) = (0u32, 0u32);
        for &b in &payload {
            acc = (acc << 8) | u32::from(b);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                f.write_str(char_at((acc >> bits) & 31))?;
            }
        }
        if bits > 0 {
            f.write_str(char_at((acc << (5 - bits)) & 31))?;
        }
        Ok(())
    }
}

impl fmt::Debug for PeerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PeerId({}…)", self.short())
    }
}

impl FromStr for PeerId {
    type Err = PeerIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut chars = s
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_lowercase());
        for want in PREFIX.chars() {
            if chars.next() != Some(want) {
                return Err(PeerIdError::MissingPrefix);
            }
        }
        let mut payload = [0u8; PAYLOAD_LEN];
        let (mut acc, mut bits, mut out, mut n) = (0u32, 0u32, 0usize, 0usize);
        for c in chars {
            let v = value_of(c).ok_or(PeerIdError::BadChar(c))?;
            n += 1;
            if n > BODY_CHARS {
                return Err(PeerIdError::BadLength);
            }
            acc = (acc << 5) | v;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                // out < PAYLOAD_LEN: 55글자 = 275비트 = 34바이트 + 3비트.
                payload[out] = ((acc >> bits) & 0xff) as u8;
                out += 1;
            }
        }
        if n != BODY_CHARS {
            return Err(PeerIdError::BadLength);
        }
        // 남은 3비트는 0이어야 한다(같은 ID의 표기는 하나뿐).
        if acc & ((1 << bits) - 1) != 0 {
            return Err(PeerIdError::BadChecksum);
        }
        let mut key = [0u8; PEER_ID_LEN];
        key.copy_from_slice(&payload[..PEER_ID_LEN]);
        let want = u16::from_be_bytes([payload[PEER_ID_LEN], payload[PEER_ID_LEN + 1]]);
        if crc16(&key) != want {
            return Err(PeerIdError::BadChecksum);
        }
        Ok(Self(key))
    }
}

fn char_at(v: u32) -> &'static str {
    const TABLE: &str = "abcdefghijklmnopqrstuvwxyz234567";
    let i = (v & 31) as usize;
    &TABLE[i..=i]
}

fn value_of(c: char) -> Option<u32> {
    ALPHABET
        .iter()
        .position(|&a| a as char == c)
        .map(|p| p as u32)
}

/// CRC-16/CCITT-FALSE(다항식 0x1021 · 초깃값 0xFFFF).
fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(seed: u8) -> PeerId {
        let mut b = [0u8; PEER_ID_LEN];
        for (i, x) in b.iter_mut().enumerate() {
            *x = seed.wrapping_mul(31).wrapping_add(i as u8 * 7);
        }
        PeerId::from_bytes(b)
    }

    #[test]
    fn crc16_known_vector() {
        // CRC-16/CCITT-FALSE("123456789") = 0x29B1.
        assert_eq!(crc16(b"123456789"), 0x29B1);
    }

    #[test]
    fn display_is_fixed_length_and_round_trips() {
        for seed in 0..=255u8 {
            let id = sample(seed);
            let text = id.to_string();
            assert_eq!(text.len(), PREFIX.len() + BODY_CHARS);
            assert!(text.starts_with(PREFIX));
            assert_eq!(text.parse::<PeerId>().unwrap(), id);
        }
    }

    #[test]
    fn golden_all_zero_key() {
        // 형식 고정용 — 이 값이 바뀌면 이미 주고받은 ID가 전부 깨진다.
        let id = PeerId::from_bytes([0u8; PEER_ID_LEN]);
        assert_eq!(
            id.to_string(),
            "nlaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaapcta"
        );
    }

    #[test]
    fn parse_is_lenient_about_case_spaces_and_hyphens() {
        let id = sample(9);
        let text = id.to_string();
        let messy = format!(" {}-{} ", text[..20].to_ascii_uppercase(), &text[20..]);
        assert_eq!(messy.parse::<PeerId>().unwrap(), id);
    }

    #[test]
    fn parse_rejects_typos_and_bad_shapes() {
        let text = sample(3).to_string();
        // 한 글자 바꿈 → 검사합 불일치.
        let mut typo: Vec<char> = text.chars().collect();
        typo[10] = if typo[10] == 'a' { 'b' } else { 'a' };
        let typo: String = typo.into_iter().collect();
        assert_eq!(typo.parse::<PeerId>(), Err(PeerIdError::BadChecksum));
        assert_eq!(text[2..].parse::<PeerId>(), Err(PeerIdError::MissingPrefix));
        assert_eq!(
            text[..text.len() - 1].parse::<PeerId>(),
            Err(PeerIdError::BadLength)
        );
        assert_eq!(
            format!("{text}a").parse::<PeerId>(),
            Err(PeerIdError::BadLength)
        );
        assert_eq!(
            format!("{}1{}", &text[..5], &text[6..]).parse::<PeerId>(),
            Err(PeerIdError::BadChar('1'))
        );
        assert_eq!("".parse::<PeerId>(), Err(PeerIdError::MissingPrefix));
    }

    #[test]
    fn short_and_debug_do_not_print_the_whole_id() {
        let id = sample(1);
        assert_eq!(id.short().len(), 10);
        assert!(format!("{id:?}").len() < 30);
    }
}
