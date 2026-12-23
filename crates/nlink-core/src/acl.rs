//! 허용 목록 — 어느 기기가 어느 서비스에 들어올 수 있는가.
//!
//! 기본값은 "아무도 · 아무것도"다. 판정은 순수 함수이고, 대상 측은 이 판정이 `Allow`일 때만 서비스에 붙는다.
//!
//! 허용에는 만료 시각(유닉스 초)을 달 수 있다(기한부 허가). 만료된 허용은 없는 것과 같다.

use core::fmt;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::id::PeerId;
use crate::service::Service;

/// 판정 결과.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// 허용.
    Allow,
    /// 등록되지 않은 기기.
    DenyUnknownPeer,
    /// 기기는 등록돼 있으나 이 서비스는 허용하지 않았다.
    DenyService,
}

/// 접근 판정 포트 — 제공 측은 요청마다 이것에 묻는다.
///
/// 고정 목록([`AccessList`])도, 실행 중에 바뀌는 출처(파일 · 제어 통로)도 같은 자리에 꽂는다.
/// 구현은 판정할 수 없을 때(출처를 읽지 못함 등) 반드시 거절해야 한다.
pub trait Access: Send + Sync + core::fmt::Debug {
    /// `peer`가 `service`에 붙어도 되는가.
    fn decide(&self, peer: &PeerId, service: Service) -> Decision;
}

impl Access for AccessList {
    fn decide(&self, peer: &PeerId, service: Service) -> Decision {
        AccessList::decide(self, peer, service)
    }
}

/// 허용 목록.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccessList {
    /// 기기 → 서비스 → 만료 시각(유닉스 초 · `None` = 기한 없음).
    entries: BTreeMap<PeerId, BTreeMap<Service, Option<u64>>>,
}

/// 지금 시각(유닉스 초). 시계를 읽지 못하면 가장 먼 미래로 본다 — 기한부 허용이 전부 만료로 판정된다
/// (판정할 수 없으면 닫는다).
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(u64::MAX, |d| d.as_secs())
}

/// 만료 시각이 `now`에 아직 살아 있는가.
fn live(until: Option<u64>, now: u64) -> bool {
    until.is_none_or(|t| now < t)
}

/// 허용 목록 글을 읽지 못한 이유(1부터 세는 줄 번호와 함께).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AclParseError {
    /// 문제가 난 줄(1부터).
    pub line: usize,
    /// 무엇이 문제인지.
    pub kind: AclParseErrorKind,
}

/// 허용 목록 글의 오류 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AclParseErrorKind {
    /// `allow <기기 ID> <서비스>[,<서비스>…]` 모양이 아니다.
    BadShape,
    /// 기기 ID를 읽지 못했다.
    BadPeerId,
    /// 서비스 이름을 읽지 못했다.
    BadService,
    /// 만료 시각(`until=<유닉스 초>`)을 읽지 못했다.
    BadExpiry,
}

impl fmt::Display for AclParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            AclParseErrorKind::BadShape => {
                "expected: allow <peer-id> <service>[,<service>...] [until=<unix-seconds>]"
            }
            AclParseErrorKind::BadExpiry => "invalid expiry (expected until=<unix-seconds>)",
            AclParseErrorKind::BadPeerId => "invalid peer id",
            AclParseErrorKind::BadService => "invalid service name",
        };
        write!(f, "access list line {}: {what}", self.line)
    }
}

impl std::error::Error for AclParseError {}

impl AccessList {
    /// 빈 목록(아무도 들어올 수 없다).
    pub fn new() -> Self {
        Self::default()
    }

    /// 기기에 서비스를 기한 없이 허용한다. 목록이 바뀌었으면 `true`.
    pub fn allow(&mut self, peer: PeerId, service: Service) -> bool {
        self.allow_until(peer, service, None)
    }

    /// 기기에 서비스를 `until`(유닉스 초)까지 허용한다(`None` = 기한 없음). 이미 있던 허용의 기한은
    /// 새 값으로 바뀐다. 목록이 바뀌었으면 `true`.
    pub fn allow_until(&mut self, peer: PeerId, service: Service, until: Option<u64>) -> bool {
        self.entries.entry(peer).or_default().insert(service, until) != Some(until)
    }

    /// 기기의 서비스 하나를 거둔다. 남은 서비스가 없으면 기기도 지운다. 있었으면 `true`.
    pub fn revoke(&mut self, peer: &PeerId, service: Service) -> bool {
        let Some(map) = self.entries.get_mut(peer) else {
            return false;
        };
        let removed = map.remove(&service).is_some();
        if map.is_empty() {
            self.entries.remove(peer);
        }
        removed
    }

    /// 기기를 통째로 지운다(기기 폐기). 있었으면 `true`.
    pub fn revoke_peer(&mut self, peer: &PeerId) -> bool {
        self.entries.remove(peer).is_some()
    }

    /// 만료된 허용을 지운다(`now` = 유닉스 초). 지운 수를 돌려준다.
    pub fn prune(&mut self, now: u64) -> usize {
        let mut removed = 0;
        self.entries.retain(|_, map| {
            let before = map.len();
            map.retain(|_, until| live(*until, now));
            removed += before - map.len();
            !map.is_empty()
        });
        removed
    }

    /// 지금 시각으로 판정한다([`Self::decide_at`]).
    pub fn decide(&self, peer: &PeerId, service: Service) -> Decision {
        self.decide_at(peer, service, unix_now())
    }

    /// 판정(`now` = 유닉스 초) — 등록된 기기이고 그 서비스의 허용이 살아 있을 때만 `Allow`.
    /// 만료된 허용은 없는 것과 같다: 살아 있는 허용이 하나도 없는 기기는 모르는 기기다.
    pub fn decide_at(&self, peer: &PeerId, service: Service, now: u64) -> Decision {
        let Some(map) = self.entries.get(peer) else {
            return Decision::DenyUnknownPeer;
        };
        match map.get(&service) {
            Some(until) if live(*until, now) => Decision::Allow,
            _ if map.values().any(|until| live(*until, now)) => Decision::DenyService,
            _ => Decision::DenyUnknownPeer,
        }
    }

    /// 등록된 기기 수.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 비어 있는가.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 등록된 기기와 허용한 서비스(기기 ID 순).
    pub fn iter(&self) -> impl Iterator<Item = (&PeerId, impl Iterator<Item = &Service>)> {
        self.entries.iter().map(|(p, s)| (p, s.keys()))
    }

    /// 글에서 읽는다 — 한 줄에 `allow <기기 ID> <서비스>[,<서비스>…] [until=<유닉스 초>]` · `#` 뒤는
    /// 주석 · 빈 줄 무시. `until`은 그 줄의 서비스 전부에 걸린다.
    /// 한 줄이라도 잘못이면 전체를 거부한다(일부만 적용된 목록으로 문을 열지 않는다).
    pub fn parse(text: &str) -> Result<Self, AclParseError> {
        let mut list = Self::new();
        for (i, raw) in text.lines().enumerate() {
            let err = |kind| AclParseError { line: i + 1, kind };
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let mut parts = line.split_whitespace();
            let (Some("allow"), Some(peer), Some(services), expiry, None) = (
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
            ) else {
                return Err(err(AclParseErrorKind::BadShape));
            };
            let until = match expiry {
                None => None,
                Some(word) => Some(
                    word.strip_prefix("until=")
                        .ok_or_else(|| err(AclParseErrorKind::BadShape))?
                        .parse::<u64>()
                        .ok()
                        .filter(|_| word.bytes().skip(6).all(|b| b.is_ascii_digit()))
                        .ok_or_else(|| err(AclParseErrorKind::BadExpiry))?,
                ),
            };
            let peer: PeerId = peer
                .parse()
                .map_err(|_| err(AclParseErrorKind::BadPeerId))?;
            for name in services.split(',') {
                let service: Service = name
                    .parse()
                    .map_err(|_| err(AclParseErrorKind::BadService))?;
                list.allow_until(peer, service, until);
            }
        }
        Ok(list)
    }

    /// 글로 쓴다(`parse`가 그대로 읽는 모양 · 기기 ID 순 · 서비스 순).
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (peer, services) in &self.entries {
            // 기한이 같은 서비스끼리 한 줄(기한 없는 것 먼저 · 그다음 이른 기한 순).
            let mut by_expiry: BTreeMap<Option<u64>, Vec<String>> = BTreeMap::new();
            for (service, until) in services {
                by_expiry
                    .entry(*until)
                    .or_default()
                    .push(service.to_string());
            }
            for (until, names) in by_expiry {
                let names = names.join(",");
                match until {
                    None => out.push_str(&format!("allow {peer} {names}\n")),
                    Some(t) => out.push_str(&format!("allow {peer} {names} until={t}\n")),
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(n: u8) -> PeerId {
        PeerId::from_bytes([n; 32])
    }

    #[test]
    fn default_denies_everyone() {
        let list = AccessList::new();
        assert!(list.is_empty());
        assert_eq!(
            list.decide(&peer(1), Service::Ssh),
            Decision::DenyUnknownPeer
        );
    }

    /// MC/DC — 조건 A(기기가 등록됨) · B(서비스가 허용됨). Allow = A ∧ B.
    /// (A,B) = (T,T) → Allow / (F,·) → A만 뒤집어 DenyUnknownPeer / (T,F) → B만 뒤집어 DenyService.
    #[test]
    fn decide_mcdc() {
        let mut list = AccessList::new();
        list.allow(peer(1), Service::Ssh);
        assert_eq!(list.decide(&peer(1), Service::Ssh), Decision::Allow);
        assert_eq!(
            list.decide(&peer(2), Service::Ssh),
            Decision::DenyUnknownPeer
        );
        assert_eq!(list.decide(&peer(1), Service::Rdp), Decision::DenyService);
    }

    #[test]
    fn custom_port_must_be_listed_exactly() {
        let mut list = AccessList::new();
        list.allow(peer(1), Service::Port(8080));
        assert_eq!(list.decide(&peer(1), Service::Port(8080)), Decision::Allow);
        assert_eq!(
            list.decide(&peer(1), Service::Port(8081)),
            Decision::DenyService
        );
        // tcp:22는 ssh와 다른 이름이다 — 이름으로 허용한 것만 열린다.
        list.allow(peer(1), Service::Ssh);
        assert_eq!(
            list.decide(&peer(1), Service::Port(22)),
            Decision::DenyService
        );
    }

    #[test]
    fn revoke_closes_the_door() {
        let mut list = AccessList::new();
        assert!(list.allow(peer(1), Service::Ssh));
        assert!(!list.allow(peer(1), Service::Ssh));
        list.allow(peer(1), Service::Rdp);
        assert!(list.revoke(&peer(1), Service::Ssh));
        assert!(!list.revoke(&peer(1), Service::Ssh));
        assert_eq!(list.decide(&peer(1), Service::Ssh), Decision::DenyService);
        assert!(list.revoke(&peer(1), Service::Rdp));
        // 마지막 서비스를 거두면 기기도 사라진다.
        assert_eq!(
            list.decide(&peer(1), Service::Rdp),
            Decision::DenyUnknownPeer
        );
        list.allow(peer(2), Service::Vnc);
        assert!(list.revoke_peer(&peer(2)));
        assert!(!list.revoke_peer(&peer(2)));
        assert!(list.is_empty());
    }

    #[test]
    fn text_round_trips() {
        let mut list = AccessList::new();
        list.allow(peer(2), Service::Rdp);
        list.allow(peer(2), Service::Port(8080));
        list.allow(peer(1), Service::Ssh);
        let text = list.to_text();
        assert_eq!(AccessList::parse(&text).unwrap(), list);
        assert_eq!(text.lines().count(), 2);
        assert_eq!(list.len(), 2);
        assert_eq!(list.iter().map(|(_, s)| s.count()).sum::<usize>(), 3);
    }

    #[test]
    fn parse_ignores_comments_and_blank_lines() {
        let text = format!("# 집 PC\n\n  allow {} ssh,rdp   # 노트북\n", peer(7));
        let list = AccessList::parse(&text).unwrap();
        assert_eq!(list.decide(&peer(7), Service::Rdp), Decision::Allow);
    }

    #[test]
    fn parse_rejects_the_whole_text_on_any_bad_line() {
        let good = format!("allow {} ssh\n", peer(1));
        let cases = [
            (format!("{good}deny x y\n"), 2, AclParseErrorKind::BadShape),
            (
                format!("{good}allow {}\n", peer(2)),
                2,
                AclParseErrorKind::BadShape,
            ),
            (
                format!("{good}allow {} ssh extra\n", peer(2)),
                2,
                AclParseErrorKind::BadShape,
            ),
            (
                format!("allow nlxyz ssh\n{good}"),
                1,
                AclParseErrorKind::BadPeerId,
            ),
            (
                format!("{good}\nallow {} ssh,telnet\n", peer(2)),
                3,
                AclParseErrorKind::BadService,
            ),
        ];
        for (text, line, kind) in cases {
            assert_eq!(
                AccessList::parse(&text),
                Err(AclParseError { line, kind }),
                "{text}"
            );
        }
    }

    /// 기한부 허가의 판정(MC/DC): 기한 없음 · 기한 전 · 기한 정각 · 기한 뒤 × 다른 서비스의 상태.
    #[test]
    fn expiring_grants_decide_by_time() {
        let mut list = AccessList::new();
        assert!(list.allow_until(peer(1), Service::Rdp, Some(100)));
        assert!(list.allow(peer(1), Service::Ssh));
        assert!(list.allow_until(peer(2), Service::Rdp, Some(100)));
        // 기한 전에는 허용 · 기한 정각부터 거절.
        assert_eq!(list.decide_at(&peer(1), Service::Rdp, 99), Decision::Allow);
        assert_eq!(
            list.decide_at(&peer(1), Service::Rdp, 100),
            Decision::DenyService
        );
        // 기한 없는 허용은 언제나.
        assert_eq!(
            list.decide_at(&peer(1), Service::Ssh, u64::MAX),
            Decision::Allow
        );
        // 살아 있는 허용이 하나도 없으면 모르는 기기와 같다.
        assert_eq!(list.decide_at(&peer(2), Service::Rdp, 99), Decision::Allow);
        assert_eq!(
            list.decide_at(&peer(2), Service::Rdp, 100),
            Decision::DenyUnknownPeer
        );
        // 시계를 읽지 못한 경우(가장 먼 미래)에는 기한부 허용이 전부 닫힌다.
        assert_eq!(
            list.decide_at(&peer(2), Service::Rdp, u64::MAX),
            Decision::DenyUnknownPeer
        );
    }

    #[test]
    fn allowing_again_replaces_the_expiry_and_prune_drops_the_expired() {
        let mut list = AccessList::new();
        assert!(list.allow_until(peer(1), Service::Rdp, Some(100)));
        assert!(!list.allow_until(peer(1), Service::Rdp, Some(100)));
        assert!(list.allow_until(peer(1), Service::Rdp, Some(200)));
        assert!(list.allow_until(peer(1), Service::Ssh, Some(50)));
        assert!(list.allow_until(peer(2), Service::Vnc, Some(50)));
        assert_eq!(list.prune(60), 2);
        assert_eq!(list.len(), 1);
        assert_eq!(list.decide_at(&peer(1), Service::Rdp, 60), Decision::Allow);
        // 기한 없는 허용으로 바꾸면 만료되지 않는다.
        assert!(list.allow(peer(1), Service::Rdp));
        assert_eq!(list.prune(u64::MAX), 0);
    }

    #[test]
    fn expiry_round_trips_through_text_and_bad_expiry_is_rejected() {
        let mut list = AccessList::new();
        list.allow(peer(1), Service::Ssh);
        list.allow_until(peer(1), Service::Rdp, Some(1_900_000_000));
        list.allow_until(peer(1), Service::Vnc, Some(1_900_000_000));
        list.allow_until(peer(1), Service::Port(8080), Some(5));
        let text = list.to_text();
        assert_eq!(text.lines().count(), 3, "{text}");
        assert!(text.contains(" rdp,vnc until=1900000000\n"), "{text}");
        assert_eq!(AccessList::parse(&text), Ok(list));
        let id = peer(1);
        for bad in [
            "until=",
            "until=soon",
            "until=-1",
            "until=+5",
            "until=99999999999999999999",
        ] {
            assert_eq!(
                AccessList::parse(&format!("allow {id} rdp {bad}")).map_err(|e| e.kind),
                Err(AclParseErrorKind::BadExpiry),
                "{bad}"
            );
        }
        assert_eq!(
            AccessList::parse(&format!("allow {id} rdp until=5 extra")).map_err(|e| e.kind),
            Err(AclParseErrorKind::BadShape)
        );
    }
}
