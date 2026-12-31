//! 트레이 아이콘에 올릴 것(그림 · 툴팁 · 메뉴)을 만든다. OS 호출은 형제 `nexa-ui`의 `nexa-tray`가 한다(DR-25) —
//! 여기는 "무엇을 보일까"만 정하므로 창 없이 시험할 수 있다.
//!
//! 트레이는 보기만 한다: 상태를 아이콘의 색으로 보이고, 창을 다시 열고, 창 프로그램을 끝낸다. 에이전트를 끝내거나 허용을
//! 거두는 일은 창 안의 버튼(= 명령줄에도 있는 것)에만 있다 — 메뉴에서 한 번 눌러 되돌릴 수 없는 일이 일어나지 않게.

use nexa_tray::{TrayContent, TrayItem};

use crate::i18n::{t, Msg};
use crate::model::Agent;

/// 메뉴 "창 열기".
pub(crate) const OPEN: u32 = 1;
/// 메뉴 "창 프로그램 끝내기"(에이전트는 그대로 돈다).
pub(crate) const QUIT: u32 = 2;
/// 메뉴 "설정" — 주 창을 되살리고 설정 창을 연다(형제 nexa-clip · nexa-beep의 트레이 메뉴와 같은 자리: 열기와 끝내기 사이).
pub(crate) const SETTINGS: u32 = 3;

/// 아이콘 한 변(픽셀).
const SIDE: u32 = 32;

/// 아이콘의 배경색(RGB)과 마디 가운데의 색 — 상태가 곧 색이다(사용자 확정 2026-12-27의 시안 B2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Look {
    disc: [u8; 3],
    /// 마디 가운데의 점. 세션이 열려 있으면 밝은 불빛, 아니면 배경색(뚫린 고리로 보인다).
    eye: [u8; 3],
}

const GREEN: [u8; 3] = [34, 197, 94];
const DEEP_GREEN: [u8; 3] = [22, 163, 74];
const LIT: [u8; 3] = [187, 247, 208];
const GREY: [u8; 3] = [139, 139, 147];
const AMBER: [u8; 3] = [245, 158, 11];

const fn plain(disc: [u8; 3]) -> Look {
    Look { disc, eye: disc }
}

/// 상태의 한 줄 요약(툴팁 · 메뉴 머리말)과 아이콘의 모습.
/// 녹색 = 떠 있다 · 진한 녹색에 불빛 = 세션이 열려 있다 · 회색 = 꺼져 있다 · 주황 = 살펴볼 것이 있다.
fn summary(agent: &Agent) -> (Msg, Look) {
    match agent {
        Agent::Loading => (Msg::TrayAsking, plain(GREY)),
        Agent::NotRunning(_) => (Msg::TrayNotRunning, plain(GREY)),
        Agent::Unknown(_) => (Msg::TrayUnknown, plain(AMBER)),
        Agent::Running { status, .. } => {
            if status.sessions.iter().any(|s| s.udp_sending == Some(false)) {
                (Msg::TrayUdpHeld, plain(AMBER))
            } else if status
                .relays
                .iter()
                .any(|r| r.health == nlink_core::control::RelayHealth::Displaced)
            {
                // 붙어는 있지만 상대가 이 기기를 릴레이로 찾지 못한다 — 살펴볼 것이다.
                (Msg::TraySeatLost, plain(AMBER))
            } else if status.sessions.is_empty() {
                (Msg::TrayRunning, plain(GREEN))
            } else {
                (
                    Msg::TraySession,
                    Look {
                        disc: DEEP_GREEN,
                        eye: LIT,
                    },
                )
            }
        }
    }
}

/// 그림의 좌표계 한 변 — 아래 좌표는 이 크기의 판에 그린 것이고, 실제 크기로 줄여 그린다.
const GRID: f64 = 64.0;
/// N의 획: 왼 기둥 · 사선 · 오른 기둥. 사선의 두 끝이 마디(두 기기)다 — N이 둘을 잇는다.
const STROKES: [[(f64, f64); 2]; 3] = [
    [(20.0, 47.0), (20.0, 19.0)],
    [(20.0, 19.0), (44.0, 45.0)],
    [(44.0, 45.0), (44.0, 17.0)],
];
const NODES: [(f64, f64); 2] = [(20.0, 19.0), (44.0, 45.0)];
const STROKE_HALF: f64 = 3.5;
const NODE_RADIUS: f64 = 8.5;
const EYE_RADIUS: f64 = 3.6;

/// 점에서 선분까지의 거리.
fn to_segment(p: (f64, f64), [a, b]: [(f64, f64); 2]) -> f64 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
    (p.0 - a.0 - t * vx).hypot(p.1 - a.1 - t * vy)
}

fn mix(under: [f64; 3], over: [u8; 3], cover: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| under[i] + (f64::from(over[i]) - under[i]) * cover)
}

/// 아이콘: 판을 가득 채운 원 위에 흰 N, 사선의 두 끝에 마디(가장자리는 알파로 부드럽게). RGBA · straight alpha.
fn icon(side: u32, look: Look) -> Vec<u8> {
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    let unit = GRID / f64::from(side);
    // 안쪽으로 `inside`만큼 들어온 곳의 덮임 — 가장자리 한 픽셀에 걸쳐 0 → 1.
    let cover = |inside: f64| (inside / unit + 0.5).clamp(0.0, 1.0);
    let near = |p: (f64, f64), to: (f64, f64)| (p.0 - to.0).hypot(p.1 - to.1);
    for y in 0..side {
        for x in 0..side {
            let p = ((f64::from(x) + 0.5) * unit, (f64::from(y) + 0.5) * unit);
            let stroke = STROKES
                .iter()
                .map(|s| STROKE_HALF - to_segment(p, *s))
                .fold(f64::MIN, f64::max);
            let node = NODES
                .iter()
                .map(|n| NODE_RADIUS - near(p, *n))
                .fold(f64::MIN, f64::max);
            let eye = NODES
                .iter()
                .map(|n| EYE_RADIUS - near(p, *n))
                .fold(f64::MIN, f64::max);
            let mut rgb = look.disc.map(f64::from);
            rgb = mix(rgb, [255, 255, 255], cover(stroke.max(node)));
            rgb = mix(rgb, look.eye, cover(eye));
            let alpha = cover(GRID / 2.0 - near(p, (GRID / 2.0, GRID / 2.0)));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            out.extend(
                rgb.iter()
                    .chain([&(alpha * 255.0)])
                    .map(|v| v.round() as u8),
            );
        }
    }
    out
}

/// 지금 상태의 앱 아이콘(창 · 작업 표시줄 · Dock) — 트레이와 같은 그림이다. RGBA · straight alpha.
pub(crate) fn app_icon(agent: &Agent, side: u32) -> Vec<u8> {
    icon(side, summary(agent).1)
}

/// 메뉴 머리줄: 앱 이름과 지금 도는 판 — 설치본을 바꾼 뒤 어느 판이 떠 있는지 아이콘에서 바로 보인다
/// (형제 `nexa-clip`의 트레이 머리줄과 같다).
pub(crate) fn version_line() -> String {
    format!("{} v{}", crate::view::NAME, env!("CARGO_PKG_VERSION"))
}

/// 지금 상태로 트레이에 올릴 것.
pub(crate) fn content(agent: &Agent) -> TrayContent {
    let (state, look) = summary(agent);
    let state = t(state);
    TrayContent {
        rgba: icon(SIDE, look),
        side: SIDE,
        tooltip: format!("{} - {state}", crate::view::NAME),
        items: vec![
            TrayItem::Action {
                id: 0,
                label: version_line(),
                enabled: false,
            },
            TrayItem::Action {
                id: 0,
                label: state.to_owned(),
                enabled: false,
            },
            TrayItem::Separator,
            TrayItem::Action {
                id: OPEN,
                label: t(Msg::TrayOpen).to_owned(),
                enabled: true,
            },
            TrayItem::Action {
                id: SETTINGS,
                label: t(Msg::Settings).to_owned(),
                enabled: true,
            },
            TrayItem::Action {
                id: QUIT,
                label: t(Msg::TrayQuit).to_owned(),
                enabled: true,
            },
        ],
        // 색이 곧 상태다 — 메뉴 막대 색에 맞춘 단색으로 바꾸지 않는다.
        template: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows 실행 파일에 넣는 아이콘(`packaging/branding/nexa-link.ico`)의 원본 — 떠 있을 때의 그림.
    /// `NLINK_UI_ICON=<폴더> cargo test brand_icon`이 크기별 RGBA를 쓰고 `scripts/make-ico.py`가 묶는다.
    const ICO_SIDES: [u32; 5] = [16, 24, 32, 48, 256];

    #[test]
    fn brand_icon_frames_are_the_running_look_at_every_size_the_ico_carries() {
        for side in ICO_SIDES {
            let px = icon(side, plain(GREEN));
            assert_eq!(px.len(), (side * side * 4) as usize);
            // 한가운데는 불투명하고 모서리는 비어 있다(원이 판을 가득 채운다).
            assert_eq!(px[3], 0, "{side}: the corner is clear");
            let mid = ((side / 2 * side + side / 2) * 4 + 3) as usize;
            assert_eq!(px[mid], 255, "{side}: the middle is solid");
            if let Some(dir) = std::env::var_os("NLINK_UI_ICON") {
                let path = std::path::Path::new(&dir).join(format!("icon-{side}.rgba"));
                std::fs::write(path, &px).expect("write the frame");
            }
        }
        // 묶인 파일이 같은 크기들을 싣고 있다(ICO 머리: 0 · 1 · 장 수, 장마다 16바이트 · 너비 0 = 256).
        let ico = include_bytes!("../../../packaging/branding/nexa-link.ico");
        assert_eq!(&ico[..6], [0, 0, 1, 0, ICO_SIDES.len() as u8, 0]);
        let sides: Vec<u32> = (0..ICO_SIDES.len())
            .map(|i| match ico[6 + 16 * i] {
                0 => 256,
                n => u32::from(n),
            })
            .collect();
        assert_eq!(sides, ICO_SIDES);
    }

    #[test]
    fn each_state_has_its_own_words_and_the_running_one_its_own_colour() {
        let states = [
            Agent::Loading,
            Agent::NotRunning("no".to_owned()),
            Agent::Unknown("?".to_owned()),
        ];
        let tips: Vec<String> = states.iter().map(|a| content(a).tooltip).collect();
        // 트레이에는 제품의 이름만 — debug 표시는 창 제목에만 붙는다(형제 nexa-beep과 같다).
        let title = crate::view::NAME;
        assert_eq!(title, "Nexa Link");
        assert!(!version_line().contains("Debug") && version_line().starts_with("Nexa Link v"));
        assert_eq!(tips[0], format!("{title} - asking the agent..."));
        assert_eq!(tips[1], format!("{title} - the agent is not running"));
        assert_eq!(tips[2], format!("{title} - the agent's state is unknown"));
        assert_eq!(
            crate::view::TITLE.ends_with("(Debug)"),
            cfg!(debug_assertions)
        );
        // 모름은 꺼짐과 다른 색이다("떠 있지 않다"고 말하지 않는다).
        assert_ne!(content(&states[1]).rgba, content(&states[2]).rgba);
    }

    #[test]
    fn the_menu_only_opens_the_window_or_its_settings_and_quits() {
        let c = content(&Agent::Loading);
        let enabled: Vec<u32> = c
            .items
            .iter()
            .filter_map(|it| match it {
                TrayItem::Action {
                    id, enabled: true, ..
                } => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(
            enabled,
            [OPEN, SETTINGS, QUIT],
            "nothing that changes the agent"
        );
        // "설정"은 열기와 끝내기 사이에, 설정 창의 이름 그대로.
        assert!(c.items.iter().any(|it| matches!(it,
            TrayItem::Action { id: SETTINGS, label, .. } if label == t(Msg::Settings))));
        // 고르면 주 창을 되살린 뒤 설정 창을 연다(숨어 있던 창이면 설정 창이 기댈 창이 없다).
        let window = include_str!("window.rs").replace("\r\n", "\n");
        let arm = window
            .split("Item(crate::tray::SETTINGS) => {")
            .nth(1)
            .and_then(|rest| rest.split("Item(crate::tray::QUIT)").next())
            .expect("the settings arm");
        let (raise, open) = (
            arm.find("self.raise_main()"),
            arm.find("self.open_settings(el)"),
        );
        assert!(
            matches!((raise, open), (Some(a), Some(b)) if a < b),
            "{arm}"
        );
        // 맨 윗줄 = 앱 이름과 판, 그 아래 = 상태(둘 다 고를 수 없는 머리줄).
        let heads: Vec<&str> = c
            .items
            .iter()
            .map_while(|it| match it {
                TrayItem::Action {
                    label,
                    enabled: false,
                    ..
                } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(heads.len(), 2);
        assert!(heads[0].ends_with(concat!(" v", env!("CARGO_PKG_VERSION"))));
        assert_eq!(heads[1], "asking the agent...");
        // 앱 아이콘은 트레이와 같은 그림이고 상태를 따라 바뀐다.
        assert_eq!(app_icon(&Agent::Loading, SIDE), c.rgba);
        assert_ne!(
            app_icon(&Agent::Loading, 64),
            app_icon(&Agent::Unknown("?".to_owned()), 64)
        );
    }

    #[test]
    fn the_icon_is_a_full_disc_with_a_white_n_and_two_nodes() {
        let look = plain([1, 2, 3]);
        let px = icon(SIDE, look);
        assert_eq!(px.len(), (SIDE * SIDE * 4) as usize);
        assert_eq!(px[3], 0, "the corner is transparent");
        let at = |gx: f64, gy: f64| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (x, y) = (
                (gx / GRID * f64::from(SIDE)) as u32,
                (gy / GRID * f64::from(SIDE)) as u32,
            );
            let i = ((y * SIDE + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        // 원은 판을 가득 채운다(가장자리 가운데가 불투명하다).
        assert_eq!(at(32.0, 2.0), [1, 2, 3, 255]);
        // 기둥과 사선은 희다 · 마디 가운데는 배경색(뚫린 고리).
        assert_eq!(at(20.0, 34.0), [255, 255, 255, 255]);
        assert_eq!(at(32.5, 32.5), [255, 255, 255, 255]);
        assert_eq!(at(20.5, 19.5), [1, 2, 3, 255]);
        assert_eq!(at(20.5, 26.0), [255, 255, 255, 255]);
        // N의 빈 곳은 배경색이다.
        assert_eq!(at(34.0, 20.0), [1, 2, 3, 255]);
    }

    #[test]
    fn an_open_session_lights_the_nodes_and_a_held_udp_session_turns_it_amber() {
        use nlink_core::control::{SessionInfo, Status};
        use nlink_core::id::PeerId;
        use nlink_core::service::Service;
        use nlink_core::wire::Kind;
        let running = |sessions: Vec<SessionInfo>| Agent::Running {
            status: Status {
                id: PeerId::from_bytes([7; 32]),
                uptime_secs: 1,
                version: String::new(),
                relays: Vec::new(),
                sessions,
                links: Vec::new(),
            },
            rules: Ok(String::new()),
        };
        let session = |udp_sending| SessionInfo {
            peer: PeerId::from_bytes([7; 32]),
            service: Service::Rdp,
            kind: Kind::Datagram,
            age_secs: 1,
            udp_sending,
        };
        assert_eq!(summary(&running(vec![])).1, plain(GREEN));
        let (words, look) = summary(&running(vec![session(Some(true))]));
        assert_eq!(
            (words, look.disc, look.eye),
            (Msg::TraySession, DEEP_GREEN, LIT)
        );
        let (words, look) = summary(&running(vec![session(Some(true)), session(Some(false))]));
        assert_eq!((words, look), (Msg::TrayUdpHeld, plain(AMBER)));
    }

    /// 릴레이 자리를 다른 프로그램에 내준 에이전트는 주황이다(세션이 없어도 · 붙은 릴레이는 녹색 그대로).
    #[test]
    fn a_relay_seat_taken_by_another_program_turns_it_amber() {
        use nlink_core::control::{RelayHealth, RelayInfo, Status};
        use nlink_core::id::PeerId;
        let with = |health| Agent::Running {
            status: Status {
                id: PeerId::from_bytes([7; 32]),
                uptime_secs: 1,
                version: String::new(),
                relays: vec![RelayInfo {
                    url: "https://relay.example/".to_owned(),
                    health,
                }],
                sessions: Vec::new(),
                links: Vec::new(),
            },
            rules: Ok(String::new()),
        };
        assert_eq!(
            summary(&with(RelayHealth::Displaced)),
            (Msg::TraySeatLost, plain(AMBER))
        );
        assert_eq!(summary(&with(RelayHealth::Connected)).1, plain(GREEN));
    }
}
