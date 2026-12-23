//! 경로 정책 — 지금 원격 데이터를 보내도 되는가.
//!
//! 판정은 순수 함수다. 전송 어댑터는 경로 상태와 시간을 넣어 판정을 받고 그대로 실행만 한다.
//! 기본 정책은 `DirectOnly`: 원격 데이터는 직접 경로로만 흐르고, 직접 경로가 없으면 보내지 않는다.

use core::time::Duration;

/// 경로 정책.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PathPolicy {
    /// 직접 경로로만 보낸다. 없으면 기다리다 실패한다(기본).
    #[default]
    DirectOnly,
    /// 직접 경로가 없으면 속도 상한을 건 릴레이를 허용한다(확장).
    Limited,
}

/// 지금 쓸 수 있는 경로.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathState {
    /// 어떤 경로도 없다.
    None,
    /// 릴레이 경로만 있다.
    RelayOnly,
    /// 직접 경로가 있다(릴레이 경로가 함께 있어도 이것이다).
    Direct,
}

/// 연결의 국면.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// 아직 원격 데이터를 보낸 적이 없다. `elapsed` = 연결을 시작한 뒤 지난 시간.
    Connecting {
        /// 연결 시작부터 지난 시간.
        elapsed: Duration,
    },
    /// 원격 데이터를 보내던 중이다. `lost_for` = 직접 경로를 잃은 뒤 지난 시간(직접 경로가 있으면 쓰지 않는다).
    Established {
        /// 직접 경로를 잃은 뒤 지난 시간.
        lost_for: Duration,
    },
}

/// 기다리는 시간의 상한.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathTimers {
    /// 연결 직후 직접 경로를 기다리는 시간.
    pub direct_wait: Duration,
    /// 직접 경로를 잃은 뒤 되돌아오기를 기다리는 시간(그동안 로컬 연결은 닫지 않는다).
    pub repunch_grace: Duration,
}

impl Default for PathTimers {
    fn default() -> Self {
        Self {
            direct_wait: Duration::from_secs(15),
            repunch_grace: Duration::from_secs(30),
        }
    }
}

/// 보낼 길.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// 직접 경로.
    Direct,
    /// 속도 상한을 건 릴레이 경로.
    RelayLimited,
}

/// 끝내는 이유.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    /// 직접 경로를 만들지 못했다(정책이 릴레이를 허용하지 않는다).
    NoDirectPath,
    /// 어떤 경로도 만들지 못했다.
    NoPath,
    /// 쓰던 직접 경로를 잃었고 유예 안에 돌아오지 않았다.
    DirectLost,
    /// 쓰던 경로를 모두 잃었고 유예 안에 돌아오지 않았다.
    PathLost,
}

/// 판정.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// 이 길로 보낸다.
    Send(Route),
    /// 보내지 않고 기다린다(로컬 연결은 유지).
    Hold,
    /// 끝낸다.
    End(EndReason),
}

/// 경로 정책 판정.
///
/// - 직접 경로가 있으면 언제나 직접 경로로 보낸다.
/// - `DirectOnly`는 어떤 경우에도 릴레이로 보내지 않는다.
/// - `Limited`는 직접 경로를 먼저 기다리고(`Connecting`), 보내던 중 잃으면 곧바로 릴레이로 잇는다.
pub fn decide(policy: PathPolicy, state: PathState, phase: Phase, timers: PathTimers) -> Action {
    if state == PathState::Direct {
        return Action::Send(Route::Direct);
    }
    let relay_ok = policy == PathPolicy::Limited && state == PathState::RelayOnly;
    match phase {
        Phase::Connecting { elapsed } => {
            if elapsed < timers.direct_wait {
                Action::Hold
            } else if relay_ok {
                Action::Send(Route::RelayLimited)
            } else if policy == PathPolicy::DirectOnly {
                Action::End(EndReason::NoDirectPath)
            } else {
                Action::End(EndReason::NoPath)
            }
        }
        Phase::Established { lost_for } => {
            if relay_ok {
                Action::Send(Route::RelayLimited)
            } else if lost_for < timers.repunch_grace {
                Action::Hold
            } else if policy == PathPolicy::DirectOnly {
                Action::End(EndReason::DirectLost)
            } else {
                Action::End(EndReason::PathLost)
            }
        }
    }
}

/// direct-only에서 데이터그램을 내보내도 되는지 가리는 방식.
///
/// 스트림은 전송이 경로에 묶어 주지만 데이터그램은 묶을 수 없는 전송이 있다(대기열이 연결에 하나).
/// 그때 "지금 보내도 릴레이로 나가지 않는가"를 보내기 직전에 판정하는데, 그 엄격함을 고른다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DatagramGuard {
    /// 열린 경로가 전부 직접 경로일 때만 보낸다. 릴레이 경로가 예비로라도 열려 있으면 보내지 않는다 —
    /// 릴레이로 나갈 수 있는 경우가 없다. 릴레이로 상대를 찾는 구성에서는 데이터그램이 사실상 꺼진다.
    #[default]
    Strict,
    /// 데이터를 싣도록 선택된 경로가 직접 경로일 때 보낸다. 릴레이 경로가 예비로 열려 있어도 된다.
    /// 직접 경로가 죽어 선택이 릴레이로 넘어가는 순간, 이미 대기열에 있던 것(최대 송신 대기열 크기)이
    /// 릴레이로 나갈 수 있다.
    Selected,
}

/// 혼잡 제어 방식(A-5) — 보내는 속도를 무엇으로 정하는가.
///
/// 전송이 그 방식을 갖고 있지 않으면 전송 기본값으로 돈다(동작의 옳고 그름과는 무관 · 성능만 다르다).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Congestion {
    /// 전송의 기본값을 그대로 쓴다.
    #[default]
    TransportDefault,
    /// 손실 기반(CUBIC) — 손실이 날 때까지 늘린다. 병목 대기열을 채우는 경향이 있다.
    Cubic,
    /// 손실 기반(NewReno) — CUBIC보다 느리게 늘린다.
    NewReno,
    /// 대역 · 지연 추정 기반(BBR) — 병목 대기열을 덜 채우는 쪽을 노린다.
    Bbr,
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: PathTimers = PathTimers {
        direct_wait: Duration::from_secs(10),
        repunch_grace: Duration::from_secs(20),
    };
    const fn connecting(secs: u64) -> Phase {
        Phase::Connecting {
            elapsed: Duration::from_secs(secs),
        }
    }
    const fn established(secs: u64) -> Phase {
        Phase::Established {
            lost_for: Duration::from_secs(secs),
        }
    }

    #[test]
    fn default_policy_is_direct_only() {
        assert_eq!(PathPolicy::default(), PathPolicy::DirectOnly);
    }

    #[test]
    fn direct_path_always_sends_direct() {
        for policy in [PathPolicy::DirectOnly, PathPolicy::Limited] {
            for phase in [
                connecting(0),
                connecting(999),
                established(0),
                established(999),
            ] {
                assert_eq!(
                    decide(policy, PathState::Direct, phase, T),
                    Action::Send(Route::Direct)
                );
            }
        }
    }

    /// 핵심 불변식 — DirectOnly는 어떤 입력에서도 릴레이로 보내지 않는다(전수).
    #[test]
    fn direct_only_never_sends_over_relay() {
        for state in [PathState::None, PathState::RelayOnly, PathState::Direct] {
            for secs in [0, 9, 10, 11, 19, 20, 21, 10_000] {
                for phase in [connecting(secs), established(secs)] {
                    let action = decide(PathPolicy::DirectOnly, state, phase, T);
                    assert_ne!(
                        action,
                        Action::Send(Route::RelayLimited),
                        "{state:?} {phase:?}"
                    );
                }
            }
        }
    }

    /// MC/DC(연결 중) — 조건 W(기다리는 중: elapsed < direct_wait) · L(정책 = Limited) · R(릴레이 경로 있음).
    /// 각 조건만 뒤집어 결과가 바뀌는 쌍을 둔다.
    #[test]
    fn connecting_mcdc() {
        // W: (T) Hold ↔ (F) End — 경계값 포함.
        assert_eq!(
            decide(
                PathPolicy::DirectOnly,
                PathState::RelayOnly,
                connecting(9),
                T
            ),
            Action::Hold
        );
        assert_eq!(
            decide(
                PathPolicy::DirectOnly,
                PathState::RelayOnly,
                connecting(10),
                T
            ),
            Action::End(EndReason::NoDirectPath)
        );
        // L: (F) End(NoDirectPath) ↔ (T) Send(RelayLimited) — R = T · W = F 고정.
        assert_eq!(
            decide(PathPolicy::Limited, PathState::RelayOnly, connecting(10), T),
            Action::Send(Route::RelayLimited)
        );
        // R: (T) Send(RelayLimited) ↔ (F) End(NoPath) — L = T · W = F 고정.
        assert_eq!(
            decide(PathPolicy::Limited, PathState::None, connecting(10), T),
            Action::End(EndReason::NoPath)
        );
        // Limited도 기다리는 동안은 릴레이로 보내지 않는다(직접 경로를 먼저 기다린다).
        assert_eq!(
            decide(PathPolicy::Limited, PathState::RelayOnly, connecting(9), T),
            Action::Hold
        );
        assert_eq!(
            decide(PathPolicy::DirectOnly, PathState::None, connecting(10), T),
            Action::End(EndReason::NoDirectPath)
        );
    }

    /// MC/DC(보내던 중) — 조건 G(유예 안: lost_for < repunch_grace) · L · R.
    #[test]
    fn established_mcdc() {
        // G: (T) Hold ↔ (F) End(DirectLost) — DirectOnly · 경계값 포함.
        assert_eq!(
            decide(
                PathPolicy::DirectOnly,
                PathState::RelayOnly,
                established(19),
                T
            ),
            Action::Hold
        );
        assert_eq!(
            decide(
                PathPolicy::DirectOnly,
                PathState::RelayOnly,
                established(20),
                T
            ),
            Action::End(EndReason::DirectLost)
        );
        assert_eq!(
            decide(PathPolicy::DirectOnly, PathState::None, established(0), T),
            Action::Hold
        );
        // L: (F) Hold ↔ (T) Send(RelayLimited) — R = T · G = T 고정.
        assert_eq!(
            decide(PathPolicy::Limited, PathState::RelayOnly, established(0), T),
            Action::Send(Route::RelayLimited)
        );
        // R: (T) Send ↔ (F) Hold/End(PathLost) — L = T 고정.
        assert_eq!(
            decide(PathPolicy::Limited, PathState::None, established(19), T),
            Action::Hold
        );
        assert_eq!(
            decide(PathPolicy::Limited, PathState::None, established(20), T),
            Action::End(EndReason::PathLost)
        );
        // Limited는 유예가 지나도 릴레이가 있으면 계속 보낸다.
        assert_eq!(
            decide(
                PathPolicy::Limited,
                PathState::RelayOnly,
                established(999),
                T
            ),
            Action::Send(Route::RelayLimited)
        );
    }

    #[test]
    fn default_timers_are_sane() {
        let t = PathTimers::default();
        assert!(t.direct_wait >= Duration::from_secs(5));
        assert!(t.repunch_grace >= t.direct_wait);
    }
}
