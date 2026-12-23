//! 안전번호 — 두 기기가 서로의 ID를 **바르게** 갖고 있는지 사람이 견줘 보는 짧은 숫자.
//!
//! 기기 ID는 공개키라 연결 자체는 속일 수 없다. 남는 틈은 ID를 주고받는 길(메신저 · 메일)에서 누군가
//! ID를 자기 것으로 바꿔치기하는 것이다. 양쪽이 이 숫자를 목소리로 견줘 같으면 두 사람이 본 ID 쌍이
//! 같다는 뜻이다. 두 ID 중 하나라도 다르면 숫자가 달라진다.

use crate::id::PeerId;
use crate::sha256::sha256;

/// 계산에 섞는 이름표 — 같은 해시를 다른 쓰임과 헷갈리지 않게 하고, 뒤에 방식을 바꿀 때 판을 올린다.
const LABEL: &[u8] = b"nexa-link safety number v1\0";

/// 묶음 수 × 묶음마다 다섯 자리(= 서른 자리 · 약 100비트).
const GROUPS: usize = 6;

/// 두 기기의 안전번호(`12345 67890 …` 여섯 묶음). 어느 쪽에서 계산해도 같다.
pub fn safety_number(a: &PeerId, b: &PeerId) -> String {
    // 순서를 없앤다: 작은 ID를 앞에.
    let (lo, hi) = if a.as_bytes() <= b.as_bytes() {
        (a, b)
    } else {
        (b, a)
    };
    let mut input = Vec::with_capacity(LABEL.len() + 64);
    input.extend_from_slice(LABEL);
    input.extend_from_slice(lo.as_bytes());
    input.extend_from_slice(hi.as_bytes());
    let digest = sha256(&input);
    // 다섯 바이트(40비트)마다 다섯 자리 — 10만으로 나눈 나머지(치우침은 2^40에 견줘 무시할 만하다).
    let groups: Vec<String> = digest
        .as_chunks::<5>()
        .0
        .iter()
        .take(GROUPS)
        .map(|chunk| {
            let value = chunk.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
            format!("{:05}", value % 100_000)
        })
        .collect();
    groups.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(n: u8) -> PeerId {
        PeerId::from_bytes([n; 32])
    }

    #[test]
    fn same_on_both_sides_and_shaped_as_six_groups_of_five_digits() {
        let (a, b) = (peer(1), peer(2));
        let number = safety_number(&a, &b);
        assert_eq!(number, safety_number(&b, &a));
        let groups: Vec<&str> = number.split(' ').collect();
        assert_eq!(groups.len(), 6, "{number}");
        assert!(groups
            .iter()
            .all(|g| g.len() == 5 && g.bytes().all(|c| c.is_ascii_digit())));
    }

    #[test]
    fn changes_when_either_id_changes() {
        let base = safety_number(&peer(1), &peer(2));
        assert_ne!(base, safety_number(&peer(1), &peer(3)));
        assert_ne!(base, safety_number(&peer(4), &peer(2)));
        // 한 비트만 달라도 달라진다.
        let mut bytes = [2u8; 32];
        bytes[31] ^= 1;
        assert_ne!(base, safety_number(&peer(1), &PeerId::from_bytes(bytes)));
    }

    /// 값이 바뀌면 이미 견줘 본 사용자들의 숫자가 달라진다 — 계산 방식을 못박는다.
    #[test]
    fn value_is_pinned() {
        assert_eq!(safety_number(&peer(1), &peer(2)), PINNED);
    }

    const PINNED: &str = "48777 82134 64281 18076 98099 44662";
}
