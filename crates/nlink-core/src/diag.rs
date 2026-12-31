//! 연결 진단 — 직접 경로를 못 만들었을 때 **왜**인지 가린다(DR-19 · docs/01 §4-5의 0단).
//!
//! 관측값(`NetFacts`)을 받아 원인 후보를 낸다. 망 · OS · 시계를 모르는 순수 함수이고, 사람이 읽을 문구와
//! 권할 설정 키는 wrapper가 붙인다. 모르는 것은 아는 척하지 않는다 — 여기 있는 관측값으로 가를 수 없는
//! 것(UDP 차단인지 NAT 유형인지)은 한 원인(`PunchFailed`)으로 묶어 둔다.

use crate::policy::PathState;

/// 릴레이와의 연결 상태(여러 대면 가장 좋은 것 하나로 본다).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RelayLink {
    /// 붙는 중이다(아직 결과가 없다).
    Connecting,
    /// 붙지 못했다(다시 시도하는 중).
    Failing,
    /// 릴레이가 접근을 거절했다.
    Refused,
    /// 붙어 있지만 자리를 같은 신원의 다른 프로그램에 내줬다(릴레이가 이 프로그램에게는 아무것도 전하지 않는다).
    Displaced,
    /// 붙어 있다.
    Connected,
}

impl RelayLink {
    /// 여러 릴레이의 상태를 하나로 — 하나라도 붙었으면 붙은 것이다. 릴레이가 없으면 `None`.
    pub fn best(links: impl IntoIterator<Item = Self>) -> Option<Self> {
        links.into_iter().max()
    }
}

/// 실패한 시점에 아는 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetFacts {
    /// 끝날 때의 경로(연결 자체를 못 맺었으면 `None`).
    pub path: PathState,
    /// 설정된 릴레이들의 상태(릴레이를 쓰지 않으면 `None`).
    pub relay: Option<RelayLink>,
    /// 상대의 직접 주소를 알고 시작했는가(`--addr` 등).
    pub peer_addrs_known: bool,
    /// 이 PC에 loopback이 아닌 주소가 하나라도 있는가.
    pub local_routable: bool,
}

/// 원인 후보.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// 이 PC가 망에 붙어 있지 않다.
    Offline,
    /// 상대를 찾을 방법이 없다 — 릴레이도 상대의 주소도 없다.
    NoWayToFindPeer,
    /// 릴레이가 이 기기를 거절했다(토큰).
    RelayRefused,
    /// 릴레이에 닿지 못한다(망이 막았거나 릴레이가 내려가 있다).
    RelayUnreachable,
    /// 릴레이에 아직 붙는 중이었다 — 너무 일찍 포기했을 수 있다.
    RelayNotReady,
    /// 릴레이의 자리를 같은 신원의 다른 프로그램이 가져갔다(같은 설정 폴더로 뜬 다른 `nexa-link`).
    RelaySeatTaken,
    /// 릴레이에는 붙었는데 상대가 거기 없다(상대가 꺼져 있거나 다른 릴레이를 쓴다).
    PeerNotFound,
    /// 알고 있던 상대의 주소로 닿지 않는다(상대가 꺼져 있거나 주소가 바뀌었거나 UDP가 막혔다).
    PeerAddrsUnreachable,
    /// 상대와 릴레이로는 만났는데 직접 경로를 뚫지 못했다(UDP 차단이나 양쪽 NAT).
    PunchFailed,
    /// 릴레이를 쓰지 않는다 — 고장은 아니지만 상대는 이 기기의 주소를 따로 알아야 한다.
    NoRelay,
}

impl Cause {
    /// 고장이 아니라 알아 둘 것인가.
    #[must_use]
    pub fn is_note(self) -> bool {
        self == Self::NoRelay
    }
}

/// 상대 없이 이 기기 쪽만 본 점검(`doctor`). 문제가 없으면 비어 있다.
#[must_use]
pub fn check_local(relay: Option<RelayLink>, local_routable: bool) -> Vec<Cause> {
    if !local_routable {
        return vec![Cause::Offline];
    }
    match relay {
        None => vec![Cause::NoRelay],
        Some(RelayLink::Refused) => vec![Cause::RelayRefused],
        Some(RelayLink::Failing) => vec![Cause::RelayUnreachable],
        Some(RelayLink::Connecting) => vec![Cause::RelayNotReady],
        Some(RelayLink::Displaced) => vec![Cause::RelaySeatTaken],
        Some(RelayLink::Connected) => Vec::new(),
    }
}

/// 원인 후보를 가능성이 높은 순서로 낸다. 직접 경로가 있으면 비어 있다.
#[must_use]
pub fn diagnose(facts: &NetFacts) -> Vec<Cause> {
    let mut out = Vec::new();
    match facts.path {
        PathState::Direct => return out,
        PathState::RelayOnly => {
            out.push(Cause::PunchFailed);
            return out;
        }
        PathState::None => {}
    }
    if !facts.local_routable {
        out.push(Cause::Offline);
        return out;
    }
    match facts.relay {
        None if !facts.peer_addrs_known => out.push(Cause::NoWayToFindPeer),
        None => {}
        Some(RelayLink::Refused) => out.push(Cause::RelayRefused),
        Some(RelayLink::Failing) => out.push(Cause::RelayUnreachable),
        Some(RelayLink::Connecting) => out.push(Cause::RelayNotReady),
        Some(RelayLink::Displaced) => out.push(Cause::RelaySeatTaken),
        Some(RelayLink::Connected) => out.push(Cause::PeerNotFound),
    }
    if facts.peer_addrs_known {
        out.push(Cause::PeerAddrsUnreachable);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{check_local, diagnose, Cause, NetFacts, RelayLink};
    use crate::policy::PathState;

    fn facts(path: PathState, relay: Option<RelayLink>, addrs: bool, routable: bool) -> NetFacts {
        NetFacts {
            path,
            relay,
            peer_addrs_known: addrs,
            local_routable: routable,
        }
    }

    #[test]
    fn best_relay_link_wins() {
        use RelayLink::{Connected, Connecting, Failing, Refused};
        assert_eq!(RelayLink::best([]), None);
        assert_eq!(
            RelayLink::best([Failing, Connected, Refused]),
            Some(Connected)
        );
        assert_eq!(RelayLink::best([Connecting, Failing]), Some(Failing));
        assert_eq!(RelayLink::best([Failing, Refused]), Some(Refused));
        // 자리를 내준 릴레이는 거절보다는 낫고 붙은 것보다는 못하다.
        assert_eq!(
            RelayLink::best([Refused, RelayLink::Displaced]),
            Some(RelayLink::Displaced)
        );
        assert_eq!(
            RelayLink::best([RelayLink::Displaced, Connected]),
            Some(Connected)
        );
    }

    #[test]
    fn local_check_names_one_thing_or_nothing() {
        use RelayLink::{Connected, Connecting, Failing, Refused};
        assert_eq!(check_local(Some(Connected), false), [Cause::Offline]);
        assert_eq!(check_local(Some(Connected), true), []);
        assert_eq!(check_local(None, true), [Cause::NoRelay]);
        assert_eq!(check_local(Some(Refused), true), [Cause::RelayRefused]);
        assert_eq!(check_local(Some(Failing), true), [Cause::RelayUnreachable]);
        assert_eq!(check_local(Some(Connecting), true), [Cause::RelayNotReady]);
        assert_eq!(
            check_local(Some(RelayLink::Displaced), true),
            [Cause::RelaySeatTaken]
        );
        assert!(Cause::NoRelay.is_note() && !Cause::Offline.is_note());
    }

    /// 조건마다 그것만 바꿔 결과가 달라지는 짝을 둔다(MC/DC).
    #[test]
    fn each_fact_changes_the_answer_on_its_own() {
        use Cause::*;
        use PathState::{Direct, None as NoPath, RelayOnly};
        let ok = Some(RelayLink::Connected);
        let table: &[(NetFacts, &[Cause])] = &[
            // 경로: 직접이면 원인 없음 · 릴레이만이면 뚫기 실패 하나(다른 값은 보지 않는다).
            (facts(Direct, None, false, false), &[]),
            (facts(RelayOnly, ok, false, true), &[PunchFailed]),
            (facts(RelayOnly, None, true, false), &[PunchFailed]),
            // 이 PC가 망에 없으면 그것 하나.
            (facts(NoPath, ok, true, false), &[Offline]),
            (
                facts(NoPath, ok, true, true),
                &[PeerNotFound, PeerAddrsUnreachable],
            ),
            // 릴레이 상태가 첫 원인을 정한다.
            (facts(NoPath, ok, false, true), &[PeerNotFound]),
            (
                facts(NoPath, Some(RelayLink::Refused), false, true),
                &[RelayRefused],
            ),
            (
                facts(NoPath, Some(RelayLink::Failing), false, true),
                &[RelayUnreachable],
            ),
            (
                facts(NoPath, Some(RelayLink::Connecting), false, true),
                &[RelayNotReady],
            ),
            (
                facts(NoPath, Some(RelayLink::Displaced), false, true),
                &[RelaySeatTaken],
            ),
            // 릴레이가 없을 때: 주소도 없으면 찾을 길이 없고, 주소가 있으면 그 주소가 안 닿는 것이다.
            (facts(NoPath, None, false, true), &[NoWayToFindPeer]),
            (facts(NoPath, None, true, true), &[PeerAddrsUnreachable]),
        ];
        for (f, want) in table {
            assert_eq!(diagnose(f).as_slice(), *want, "{f:?}");
        }
    }
}
