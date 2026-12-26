//! 트레이 아이콘에 올릴 것(그림 · 툴팁 · 메뉴)을 만든다. OS 호출은 형제 `nexa-ui`의 `nexa-tray`가 한다(DR-25) —
//! 여기는 "무엇을 보일까"만 정하므로 창 없이 시험할 수 있다.
//!
//! 트레이는 보기만 한다: 상태를 색으로 보이고, 창을 다시 열고, 창 프로그램을 끝낸다. 에이전트를 끝내거나 허용을
//! 거두는 일은 창 안의 버튼(= 명령줄에도 있는 것)에만 있다 — 메뉴에서 한 번 눌러 되돌릴 수 없는 일이 일어나지 않게.

use nexa_tray::{TrayContent, TrayItem};

use crate::model::Agent;

/// 메뉴 "창 열기".
pub(crate) const OPEN: u32 = 1;
/// 메뉴 "창 프로그램 끝내기"(에이전트는 그대로 돈다).
pub(crate) const QUIT: u32 = 2;

/// 아이콘 한 변(픽셀).
const SIDE: u32 = 32;

/// 상태의 한 줄 요약(툴팁 · 메뉴 머리말)과 점의 색(RGB).
fn summary(agent: &Agent) -> (&'static str, [u8; 3]) {
    match agent {
        Agent::Loading => ("asking the agent...", [140, 140, 140]),
        Agent::NotRunning(_) => ("the agent is not running", [140, 140, 140]),
        Agent::Unknown(_) => ("the agent's state is unknown", [224, 168, 0]),
        Agent::Running { .. } => ("the agent is running", [46, 184, 92]),
    }
}

/// 색을 채운 둥근 점 하나(가장자리는 알파로 부드럽게). RGBA · straight alpha.
fn dot(side: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    let center = f64::from(side) / 2.0;
    let radius = center - 2.0;
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (f64::from(x) + 0.5 - center, f64::from(y) + 0.5 - center);
            // 가장자리 한 픽셀에 걸쳐 1 → 0으로 옅어진다.
            let cover = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let alpha = (cover * 255.0).round() as u8;
            out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], alpha]);
        }
    }
    out
}

/// 지금 상태로 트레이에 올릴 것.
pub(crate) fn content(agent: &Agent) -> TrayContent {
    let (state, rgb) = summary(agent);
    TrayContent {
        rgba: dot(SIDE, rgb),
        side: SIDE,
        tooltip: format!("{} - {state}", crate::view::TITLE),
        items: vec![
            TrayItem::Action {
                id: 0,
                label: format!("{}: {state}", crate::view::TITLE),
                enabled: false,
            },
            TrayItem::Separator,
            TrayItem::Action {
                id: OPEN,
                label: "Open window".to_owned(),
                enabled: true,
            },
            TrayItem::Action {
                id: QUIT,
                label: "Quit this window (the agent keeps running)".to_owned(),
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

    #[test]
    fn each_state_has_its_own_words_and_the_running_one_its_own_colour() {
        let states = [
            Agent::Loading,
            Agent::NotRunning("no".to_owned()),
            Agent::Unknown("?".to_owned()),
        ];
        let tips: Vec<String> = states.iter().map(|a| content(a).tooltip).collect();
        assert_eq!(tips[0], "Nexa Link - asking the agent...");
        assert_eq!(tips[1], "Nexa Link - the agent is not running");
        assert_eq!(tips[2], "Nexa Link - the agent's state is unknown");
        // 모름은 꺼짐과 다른 색이다("떠 있지 않다"고 말하지 않는다).
        assert_ne!(content(&states[1]).rgba, content(&states[2]).rgba);
    }

    #[test]
    fn the_menu_only_opens_and_quits() {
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
        assert_eq!(enabled, [OPEN, QUIT], "nothing that changes the agent");
    }

    #[test]
    fn the_dot_is_a_full_picture_with_clear_corners_and_a_solid_middle() {
        let px = dot(SIDE, [1, 2, 3]);
        assert_eq!(px.len(), (SIDE * SIDE * 4) as usize);
        assert_eq!(px[3], 0, "the corner is transparent");
        let mid = ((SIDE / 2) * SIDE + SIDE / 2) as usize * 4;
        assert_eq!(&px[mid..mid + 4], &[1, 2, 3, 255]);
    }
}
