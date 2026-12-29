//! 설정 화면 — 창의 설정(`ui.conf`)을 고르는 자리. 머리띠의 버튼으로 열고 닫는다.
//!
//! 고른 것은 곧바로 화면에 반영되고 저장된다(저장 버튼이 없다 — 고를 것이 셋뿐이고 모두 되돌릴 수 있다).
//! 여기 있는 것은 모두 `ui.conf`를 고치는 일이다: 창 없이도 같은 일을 할 수 있다
//! (`nexa-link-ui --set <key>=<value>` · DR-18). 터널의 설정(`settings.conf`)은 하나만 다룬다 — 공용 릴레이
//! 스위치(`net.public_relay` · DR-29). 그것도 파일을 직접 고치지 않고 `nexa-link config --set`에 맡긴다.

use nexa_ctl::controls::button::Button;
use nexa_ctl::controls::radio::{RadioGroup, RadioOption};
use nexa_ctl::controls::switch::Switch;
use nexa_ctl::controls::Control;
use nexa_ctl::draw::DrawCtx;
use nexa_ctl::event::InputEvent;
use nexa_ctl::geom::Rect;
use nexa_ctl::theme::Theme;
use nexa_ctl::widget::{Invalidations, Widget};

use crate::i18n::{t, tf, Msg};
use crate::prefs::{self, LangMode, Prefs, ThemeMode};
use nlink_plat::login::Item;

/// 고를 수 있는 확인 대기 시간(ms). 설정 파일에 다른 값이 적혀 있으면 그것도 고를 것에 넣는다.
const CONFIRM_CHOICES: [u64; 4] = [2000, 3000, 5000, 10_000];

/// 화면에서 고른 것 — 설정 키와 값(`Prefs::set`에 그대로 넘긴다).
pub(crate) type Change = (&'static str, String);

#[derive(Debug)]
pub(crate) struct Pane {
    open: bool,
    toggle: Button,
    theme: RadioGroup,
    lang: RadioGroup,
    confirm: RadioGroup,
    /// 로그인할 때 띄우기(DR-30 — 창과 에이전트를 따로). 설정 파일이 아니라 OS의 로그인 항목이다.
    window_login: Switch,
    agent_login: Switch,
    /// 에이전트 스위치를 보일 것인가 — 설치된 서비스(`--system`)를 보는 창에서는 숨긴다(부팅 때 이미 뜬다).
    agent_switch: bool,
    /// 공용 릴레이 스위치(`net.public_relay`) — 터널의 설정이다. 지금 값을 읽지 못했으면 숨긴다.
    relay: Switch,
    relay_switch: bool,
    /// 마지막 저장이 되지 않은 까닭(되면 지운다) — 안내 줄 자리에 보인다.
    problem: Option<String>,
    /// 시스템 서비스가 등록돼 있는가(`None` = 아직 보지 않았다 — 그 구역을 그리지 않는다).
    service: Option<bool>,
    /// 알릴 것(실패는 아니다 — 예: 다른 정의를 덮었다). `problem`이 없을 때 안내 줄 자리에 보인다.
    remark: Option<String>,
    /// 로그인 항목이 이제 없는 프로그램을 가리킨다(포터블 폴더를 옮겼다) — 스위치 아래에 알린다.
    login_lost: bool,
    /// 위로 밀어 올린 만큼(px) — 창이 모니터보다 커질 수 없어 몸통이 잘릴 때 휠로 민다(평소 0).
    shift: i32,
    /// 마지막으로 그렸을 때 창 아래로 넘친 만큼(px) = 밀 수 있는 끝.
    over: i32,
    /// 그리고 보니 민 것이 끝을 넘어 있었다(창이 커졌다) — 한 장 더 그려야 한다.
    stale: bool,
}

/// 머리띠 아래(`top`)에 온전히 놓이는 글만 그린다 — 밀려 올라간 줄이 머리띠 위에 겹쳐 그려지지 않게.
fn text_below(
    dc: &mut dyn DrawCtx,
    top: i32,
    (x, y): (i32, i32),
    clip: Rect,
    text: &str,
    color: nexa_ctl::theme::Color,
) {
    if y >= top {
        dc.text(x, y, clip, text, color);
    }
}

/// 밀려 올라가 머리띠에 걸린 컨트롤의 자리 — 넓이가 없어 눌리지 않는다.
fn gone() -> Rect {
    Rect::new(0, 0, 0, 0)
}

/// 긴 글을 폭에 맞춰 낱말 단위로 나눈다(많아야 `max_lines`줄 — 넘는 것은 마지막 줄에 이어 붙어 잘린다).
/// 안내 줄의 실패 까닭은 "어떻게 하라"가 뒤에 온다 — 한 줄로 그리면 그 부분이 창 밖으로 나간다.
fn wrap(
    text: &str,
    max_w: i32,
    max_lines: usize,
    width: &mut dyn FnMut(&str) -> i32,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) => {
                let longer = format!("{line} {word}");
                if width(&longer) <= max_w || lines.len() >= max_lines {
                    *lines.last_mut().expect("a line") = longer;
                } else {
                    lines.push(word.to_owned());
                }
            }
            None => lines.push(word.to_owned()),
        }
    }
    lines
}

/// 설정 화면에서 일어난 일.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    /// 다시 그려야 하는가.
    pub(crate) redraw: bool,
    /// 이번에 열렸는가(닫혀 있다가).
    pub(crate) opened: bool,
    /// 고른 설정들.
    pub(crate) changes: Vec<Change>,
    /// 켜거나 끈 로그인 항목.
    pub(crate) logins: Vec<(Item, bool)>,
    /// 켜거나 끈 공용 릴레이 스위치.
    pub(crate) relay: Option<bool>,
}

fn toggle_label(open: bool) -> &'static str {
    t(if open { Msg::Back } else { Msg::Settings })
}

fn seconds(ms: u64) -> String {
    if ms % 1000 == 0 {
        format!("{} s", ms / 1000)
    } else {
        format!("{ms} ms")
    }
}

impl Pane {
    /// 지금 설정으로 만든다(글은 지금 언어로 — 언어를 바꾸면 다시 만든다).
    pub(crate) fn new(prefs: &Prefs, open: bool) -> Self {
        let pick = |options: Vec<RadioOption>, value: &str| {
            let mut group = RadioGroup::new(options, 0);
            group.select_value(value);
            group
        };
        let theme_label = |m: ThemeMode| match m {
            ThemeMode::System => t(Msg::FollowOs),
            ThemeMode::Light => t(Msg::Light),
            ThemeMode::Dark => t(Msg::Dark),
        };
        let lang_label = |m: LangMode| match m {
            LangMode::System => t(Msg::FollowOs),
            // 언어 이름은 그 언어로 적는다(읽을 수 없는 언어로 바꿔도 돌아올 수 있게).
            LangMode::En => "English",
            LangMode::Ko => "한국어",
        };
        let mut times = CONFIRM_CHOICES.to_vec();
        if !times.contains(&prefs.confirm_ms) {
            times.push(prefs.confirm_ms);
            times.sort_unstable();
        }
        Self {
            open,
            toggle: Button::new(toggle_label(open)),
            theme: pick(
                ThemeMode::ALL
                    .iter()
                    .map(|m| RadioOption::new(m.code(), theme_label(*m)))
                    .collect(),
                prefs.theme.code(),
            ),
            lang: pick(
                LangMode::ALL
                    .iter()
                    .map(|m| RadioOption::new(m.code(), lang_label(*m)))
                    .collect(),
                prefs.lang.code(),
            ),
            confirm: pick(
                times
                    .iter()
                    .map(|ms| RadioOption::new(ms.to_string(), seconds(*ms)))
                    .collect(),
                &prefs.confirm_ms.to_string(),
            ),
            window_login: Switch::new(t(Msg::OpenWindowAtLogin), false),
            agent_login: Switch::new(t(Msg::StartAgentAtLogin), false),
            agent_switch: true,
            relay: Switch::new(t(Msg::UsePublicRelay), false),
            relay_switch: false,
            problem: None,
            service: None,
            remark: None,
            login_lost: false,
            shift: 0,
            over: 0,
            stale: false,
        }
    }

    /// 로그인 항목의 지금 상태를 스위치에 올린다(`agent` = `None`이면 에이전트 스위치를 숨긴다).
    pub(crate) fn set_logins(&mut self, agent: Option<bool>, window: bool) {
        self.agent_switch = agent.is_some();
        self.agent_login.set_on(agent.unwrap_or(false));
        self.window_login.set_on(window);
    }

    /// 로그인 항목이 이제 없는 프로그램을 가리키는지 올린다.
    pub(crate) fn set_login_lost(&mut self, lost: bool) {
        self.login_lost = lost;
    }

    /// 공용 릴레이 스위치의 지금 값을 올린다(`None` = 읽지 못했다 — 스위치를 숨긴다).
    pub(crate) fn set_relay(&mut self, on: Option<bool>) {
        self.relay_switch = on.is_some();
        self.relay.set_on(on.unwrap_or(false));
    }

    /// 시스템 서비스의 지금 상태를 올린다. 창은 그것을 바꾸지 않는다(관리자 권한이 필요하고 창은 권한을
    /// 얻지 않는다) — 상태와 실행할 명령을 보여 준다.
    pub(crate) fn set_service(&mut self, registered: Option<bool>) {
        self.service = registered;
    }

    pub(crate) fn set_problem(&mut self, problem: Option<String>) {
        self.problem = problem;
    }

    pub(crate) fn set_remark(&mut self, remark: Option<String>) {
        self.remark = remark;
    }

    /// 시각을 알린다(여닫는 버튼의 밝기). 다시 그려야 하면 `true`.
    pub(crate) fn tick(&mut self, now_ms: u64) -> bool {
        self.toggle.tick(now_ms)
    }

    /// 밝기를 옮기는 중인가 — 그동안 창이 자주 깨어난다.
    pub(crate) fn animating(&self) -> bool {
        self.toggle.is_animating()
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// 닫는다. 열려 있었으면 `true`.
    pub(crate) fn close(&mut self) -> bool {
        let was = self.open;
        self.set_open(false);
        was
    }

    fn set_open(&mut self, open: bool) {
        self.open = open;
        self.shift = 0;
        self.toggle.set_label(toggle_label(open));
    }

    /// 휠을 굴렸다(`dy` px · 아래로 = 양수). 몸통이 창에 다 들어가 있으면 아무 일도 없다. `true` = 다시 그린다.
    pub(crate) fn wheel(&mut self, dy: i32) -> bool {
        let to = self.shift.saturating_add(dy).clamp(0, self.over);
        let moved = self.open && to != self.shift;
        if moved {
            self.shift = to;
        }
        moved
    }

    /// 민 자리(위로 올린 만큼 · 넘친 만큼) — 화면을 다시 만들 때 넘겨준다.
    pub(crate) fn scrolled(&self) -> (i32, i32) {
        (self.shift, self.over)
    }

    /// 넘겨받은 민 자리로 둔다(끝을 넘어 있으면 다음에 그릴 때 고쳐진다).
    pub(crate) fn set_scrolled(&mut self, (shift, over): (i32, i32)) {
        if self.open {
            self.shift = shift;
            self.over = over;
        }
    }

    /// 방금 그린 장이 낡았는가(민 것이 끝을 넘어 있어 고쳤다) — 한 번 묻고 나면 지운다.
    pub(crate) fn take_stale(&mut self) -> bool {
        std::mem::take(&mut self.stale)
    }

    /// 입력을 넘긴다.
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> Outcome {
        let mut inv = Invalidations::default();
        self.toggle.on_event(ev, &mut inv);
        // 누른 버튼에 포커스 테가 남지 않게(`view::Controls::input`과 같은 까닭).
        self.toggle.set_focused(false);
        let mut redraw = false;
        let mut opened = false;
        if self.toggle.take_clicked() {
            self.set_open(!self.open);
            opened = self.open;
            redraw = true;
        }
        let mut changes = Vec::new();
        let mut logins = Vec::new();
        let mut relay = None;
        if self.open {
            if self.relay_switch {
                self.relay.on_event(ev, &mut inv);
                relay = self.relay.take_toggled();
            }
            self.window_login.on_event(ev, &mut inv);
            if let Some(on) = self.window_login.take_toggled() {
                logins.push((Item::Window, on));
            }
            if self.agent_switch {
                self.agent_login.on_event(ev, &mut inv);
                if let Some(on) = self.agent_login.take_toggled() {
                    logins.push((Item::Agent, on));
                }
            }
            for (key, group) in [
                (prefs::KEY_THEME, &mut self.theme),
                (prefs::KEY_LANG, &mut self.lang),
                (prefs::KEY_CONFIRM_MS, &mut self.confirm),
            ] {
                group.on_event(ev, &mut inv);
                if let Some(value) = group.take_changed() {
                    changes.push((key, value));
                }
            }
        }
        Outcome {
            redraw: redraw || !inv.is_empty(),
            opened,
            changes,
            logins,
            relay,
        }
    }

    /// 머리띠 오른쪽의 여닫는 버튼을 그린다(상태 화면 · 설정 화면 모두).
    pub(crate) fn paint_toggle(&mut self, dc: &mut dyn DrawCtx, theme: &Theme, w: i32, scale: f32) {
        #[allow(clippy::cast_possible_truncation)]
        let px = |v: f32| (v * scale).round() as i32;
        let line_h = dc.text_height() + px(6.0);
        let width = dc.text_width(self.toggle.label()) + px(24.0);
        let mut inv = Invalidations::default();
        self.toggle.set_scale(scale);
        self.toggle.set_bounds(
            Rect::new(w - px(14.0) - width, px(5.0), width, line_h),
            &mut inv,
        );
        self.toggle.paint(dc, theme);
    }

    /// 설정 화면의 몸통을 그린다(머리띠 아래 — 머리띠와 바탕은 `view::paint`가 그린 것 위에).
    /// 돌려주는 값 = 그린 것의 아래 끝(px) — 창이 그보다 낮으면 창이 스스로 키운다(구역이 늘어도 잘리지 않게).
    /// 창이 더 커질 수 없으면(모니터보다 길다) 넘친 만큼을 휠로 민다(`wheel`).
    pub(crate) fn paint_body(
        &mut self,
        dc: &mut dyn DrawCtx,
        theme: &Theme,
        w: i32,
        h: i32,
        scale: f32,
    ) -> i32 {
        #[allow(clippy::cast_possible_truncation)]
        let px = |v: f32| (v * scale).round() as i32;
        let pad = px(14.0);
        let line_h = dc.text_height() + px(6.0);
        let full = Rect::new(0, 0, w, h);
        // 머리띠의 아래 끝 — 밀려 이 위로 올라간 것은 그리지 않는다(줄 단위로 사라진다).
        let top = line_h + px(10.0);
        let mut y = top + px(10.0) - self.shift;
        text_below(dc, top, (pad, y), full, t(Msg::Settings), theme.accent);
        y += line_h + px(4.0);
        let mut inv = Invalidations::default();
        for (label, group) in [
            (Msg::Theme, &mut self.theme),
            (Msg::Language, &mut self.lang),
            (Msg::ConfirmTime, &mut self.confirm),
        ] {
            text_below(dc, top, (pad + px(10.0), y), full, t(label), theme.text_dim);
            y += line_h;
            group.set_scale(scale);
            group.set_horizontal(Some(132));
            let height = group.preferred_height();
            if y >= top {
                group.set_bounds(
                    Rect::new(pad + px(10.0), y, w - 2 * pad - px(10.0), height),
                    &mut inv,
                );
                group.paint(dc, theme);
            } else {
                group.set_bounds(gone(), &mut inv);
            }
            y += height + px(12.0);
        }
        text_below(
            dc,
            top,
            (pad + px(10.0), y),
            full,
            t(Msg::AtLogin),
            theme.text_dim,
        );
        y += line_h;
        let mut switches = vec![&mut self.window_login];
        if self.agent_switch {
            switches.push(&mut self.agent_login);
        }
        for switch in switches {
            switch.set_scale(scale);
            let width = switch.wanted_width(dc);
            if y >= top {
                switch.set_bounds(Rect::new(pad + px(10.0), y, width, line_h), &mut inv);
                switch.paint(dc, theme);
            } else {
                switch.set_bounds(gone(), &mut inv);
            }
            y += line_h + px(4.0);
        }
        if self.login_lost {
            let room = w - 2 * pad - px(10.0);
            for line in wrap(t(Msg::LoginLost), room, 2, &mut |s| dc.text_width(s)) {
                text_below(dc, top, (pad + px(10.0), y), full, &line, theme.warn);
                y += line_h;
            }
        }
        if self.relay_switch {
            y += px(8.0);
            text_below(
                dc,
                top,
                (pad + px(10.0), y),
                full,
                t(Msg::FindingPeers),
                theme.text_dim,
            );
            y += line_h;
            self.relay.set_scale(scale);
            let width = self.relay.wanted_width(dc);
            if y >= top {
                self.relay
                    .set_bounds(Rect::new(pad + px(10.0), y, width, line_h), &mut inv);
                self.relay.paint(dc, theme);
            } else {
                self.relay.set_bounds(gone(), &mut inv);
            }
            y += line_h + px(4.0);
        }
        let room = w - 2 * pad - px(10.0);
        if let Some(registered) = self.service {
            y += px(8.0);
            // 창이 낮다 — 구역 이름과 상태를 한 줄에 적는다.
            let [state, how] = service_lines(registered, cfg!(windows));
            text_below(dc, top, (pad + px(10.0), y), full, &state, theme.text_dim);
            y += line_h;
            for line in wrap(&how, room, 2, &mut |s| dc.text_width(s)) {
                text_below(dc, top, (pad + px(10.0), y), full, &line, theme.text_dim);
                y += line_h;
            }
        }
        y += px(8.0);
        let (note, color) = match (&self.problem, &self.remark) {
            (Some(why), _) => (why.as_str(), theme.danger),
            (None, Some(remark)) => (remark.as_str(), theme.warn),
            (None, None) => (t(Msg::SettingsNote), theme.text_dim),
        };
        for line in wrap(note, room, 4, &mut |s| dc.text_width(s)) {
            text_below(dc, top, (pad + px(10.0), y), full, &line, color);
            y += line_h;
        }
        // 알리는 아래 끝은 밀기 전의 것이다(창은 이 값으로 높이를 맞춘다).
        let bottom = y + self.shift + pad;
        self.over = (bottom - h).max(0);
        if self.shift > self.over {
            self.shift = self.over;
            self.stale = true;
        }
        bottom
    }
}

/// 시스템 서비스 구역의 두 줄: 지금 상태 · 바꾸려면 돌릴 명령(명령줄의 `autostart --system`과 같은 일).
fn service_lines(registered: bool, windows: bool) -> [String; 2] {
    let sudo = if windows { "" } else { "sudo " };
    if registered {
        let command = format!("{sudo}nexa-link autostart --system --disable");
        [
            tf(Msg::ServiceOn, &[&t(Msg::SystemService)]),
            tf(Msg::ServiceHowOff, &[&command]),
        ]
    } else {
        let command = format!("{sudo}nexa-link autostart --system --enable");
        [
            tf(Msg::ServiceOff, &[&t(Msg::SystemService)]),
            tf(Msg::ServiceHowOn, &[&command]),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_lines_say_the_state_and_the_command_that_changes_it() {
        let [state, how] = service_lines(false, false);
        assert!(state.starts_with(t(Msg::SystemService)), "{state}");
        assert!(
            how.ends_with("sudo nexa-link autostart --system --enable"),
            "{how}"
        );
        let [state, how] = service_lines(true, true);
        assert_ne!(state, service_lines(false, true)[0]);
        assert!(
            how.ends_with(": nexa-link autostart --system --disable"),
            "{how}"
        );
    }

    /// 그린 글의 자리만 받아 적는 가짜.
    #[derive(Default)]
    struct Probe {
        lowest: i32,
        highest: i32,
    }

    impl DrawCtx for Probe {
        fn fill_rect(&mut self, _rect: Rect, _color: nexa_ctl::theme::Color) {}
        fn text_opaque(
            &mut self,
            x: i32,
            y: i32,
            clip: Rect,
            text: &str,
            fg: nexa_ctl::theme::Color,
            _bg: nexa_ctl::theme::Color,
        ) {
            self.text(x, y, clip, text, fg);
        }
        fn text(&mut self, _x: i32, y: i32, _c: Rect, _t: &str, _fg: nexa_ctl::theme::Color) {
            self.lowest = self.lowest.max(y);
            self.highest = self.highest.min(y);
        }
        fn text_width(&mut self, text: &str) -> i32 {
            i32::try_from(text.chars().count()).unwrap_or(i32::MAX) * 7
        }
    }

    /// 몸통이 알려 주는 아래 끝은 가장 아래에 그린 글보다 아래다 — 구역이 다 켜지고(스위치 셋 · 시스템 서비스)
    /// 안내가 네 줄이어도. 창은 이 값으로 스스로 높이를 맞춘다(`window::App::paint`).
    #[test]
    fn the_body_reports_a_bottom_below_everything_it_draws() {
        let mut pane = Pane::new(&Prefs::default(), true);
        let mut dc = Probe::default();
        let theme = Theme::dark();
        let small = pane.paint_body(&mut dc, &theme, 640, 560, 1.0);
        assert!(
            small > dc.lowest + dc.text_height(),
            "{small} {}",
            dc.lowest
        );
        pane.set_logins(Some(true), true);
        pane.set_relay(Some(false));
        pane.set_service(Some(false));
        pane.set_login_lost(true);
        pane.set_problem(Some("word ".repeat(200)));
        let mut dc = Probe::default();
        let full = pane.paint_body(&mut dc, &theme, 640, 560, 1.0);
        assert!(full > small);
        assert!(full > dc.lowest + dc.text_height(), "{full} {}", dc.lowest);
        // 배율이 커지면 함께 커진다.
        assert!(pane.paint_body(&mut Probe::default(), &theme, 1280, 1120, 2.0) > full);
    }

    /// 창이 몸통보다 낮으면(모니터가 작아 더 커지지 못한다) 넘친 만큼만 밀 수 있고, 밀어도 머리띠 위로는
    /// 아무것도 그리지 않으며 알리는 아래 끝은 그대로다. 창이 넉넉하면 밀리지 않고, 커지면 민 것이 풀린다.
    #[test]
    fn a_body_taller_than_the_window_scrolls_by_what_is_cut_and_no_further() {
        let mut pane = Pane::new(&Prefs::default(), true);
        pane.set_logins(Some(true), true);
        pane.set_relay(Some(false));
        pane.set_service(Some(false));
        let theme = Theme::dark();
        let mut dc = Probe::default();
        let needed = pane.paint_body(&mut dc, &theme, 640, 2000, 1.0);
        assert!(!pane.wheel(40), "a body that fits does not move");
        let low = needed - 150;
        assert_eq!(pane.paint_body(&mut dc, &theme, 640, low, 1.0), needed);
        assert!(pane.wheel(60));
        assert!(pane.wheel(10_000));
        assert!(!pane.wheel(1), "it stops at the end");
        let mut dc = Probe {
            lowest: 0,
            highest: i32::MAX,
        };
        assert_eq!(pane.paint_body(&mut dc, &theme, 640, low, 1.0), needed);
        let top = dc.text_height() + 6 + 10;
        assert!(dc.highest >= top, "{} above the header {top}", dc.highest);
        // 밀린 끝에서는 맨 아래 줄이 창 안에 있다.
        assert!(dc.lowest + dc.text_height() < low, "{} {low}", dc.lowest);
        assert!(!pane.take_stale());
        // 창이 커지면 민 것이 풀리고 한 장 더 그리라고 알린다.
        pane.paint_body(&mut dc, &theme, 640, 2000, 1.0);
        assert!(pane.take_stale());
        assert!(!pane.wheel(-1) && !pane.wheel(40));
        // 닫았다 열면 처음부터 본다.
        pane.paint_body(&mut dc, &theme, 640, low, 1.0);
        assert!(pane.wheel(60));
        pane.close();
        assert!(!pane.wheel(-60));
    }

    #[test]
    fn the_pane_starts_from_the_saved_settings() {
        let mut saved = Prefs::default();
        saved.set(prefs::KEY_THEME, "light").expect("theme");
        saved.set(prefs::KEY_CONFIRM_MS, "4500").expect("ms");
        let pane = Pane::new(&saved, false);
        assert!(!pane.is_open());
        assert_eq!(pane.theme.selected_value(), Some("light"));
        assert_eq!(pane.lang.selected_value(), Some("system"));
        // 고를 것에 없는 값이 적혀 있으면 그것도 보인다(고른 적 없는 값으로 바뀌어 보이지 않게).
        assert_eq!(pane.confirm.selected_value(), Some("4500"));
        assert_eq!(seconds(3000), "3 s");
        assert_eq!(seconds(4500), "4500 ms");
    }

    #[test]
    fn a_long_note_is_split_at_words_and_never_past_the_line_limit() {
        // 글자 하나 = 폭 1로 센다.
        let mut width = |s: &str| i32::try_from(s.chars().count()).expect("short");
        assert_eq!(
            wrap("one two three", 7, 4, &mut width),
            ["one two", "three"]
        );
        assert_eq!(wrap("short", 80, 4, &mut width), ["short"]);
        // 줄 수가 다 차면 마지막 줄에 이어 붙인다(줄을 더 늘리지 않는다).
        assert_eq!(wrap("a b c d", 1, 2, &mut width), ["a", "b c d"]);
        // 폭보다 긴 낱말은 쪼개지 않는다.
        assert_eq!(wrap("looooong x", 3, 4, &mut width), ["looooong", "x"]);
        assert!(wrap("", 10, 4, &mut width).is_empty());
    }

    #[test]
    fn the_login_switches_show_what_the_os_has_and_the_agent_one_hides_for_the_service() {
        let mut pane = Pane::new(&Prefs::default(), true);
        assert!(!pane.window_login.is_on() && !pane.agent_login.is_on());
        pane.set_logins(Some(true), false);
        assert!(pane.agent_switch && pane.agent_login.is_on() && !pane.window_login.is_on());
        // 설치된 서비스를 보는 창: 에이전트 스위치가 없다.
        pane.set_logins(None, true);
        assert!(!pane.agent_switch && pane.window_login.is_on());
    }

    #[test]
    fn the_relay_switch_shows_only_when_its_value_could_be_read() {
        let mut pane = Pane::new(&Prefs::default(), true);
        assert!(!pane.relay_switch, "hidden until the value is known");
        pane.set_relay(Some(true));
        assert!(pane.relay_switch && pane.relay.is_on());
        pane.set_relay(Some(false));
        assert!(pane.relay_switch && !pane.relay.is_on());
        pane.set_relay(None);
        assert!(!pane.relay_switch && !pane.relay.is_on());
    }

    #[test]
    fn every_choice_is_a_value_the_settings_file_takes() {
        let pane = Pane::new(&Prefs::default(), true);
        let mut prefs = Prefs::default();
        for mode in ThemeMode::ALL {
            prefs.set(prefs::KEY_THEME, mode.code()).expect("theme");
        }
        for mode in LangMode::ALL {
            prefs.set(prefs::KEY_LANG, mode.code()).expect("lang");
        }
        for ms in CONFIRM_CHOICES {
            prefs
                .set(prefs::KEY_CONFIRM_MS, &ms.to_string())
                .expect("confirm time");
        }
        assert_eq!(pane.confirm.selected_value(), Some("3000"));
    }

    /// 실제 글꼴로 그려 본다: 설정 화면에는 머리띠 아래에 글과 고를 것이 그려진다(밝게 · 어둡게 모두).
    #[test]
    fn the_pane_draws_its_choices_in_both_themes() {
        use nexa_ctl::raster::RasterCtx;
        use nexa_gfx::{Font, Surface};
        let found = nexa_font::system_ui_font().expect("this test needs a system UI font");
        let font = Font::from_static(found.data, found.index).expect("font");
        for theme in [Theme::dark(), Theme::light()] {
            let (w, h) = (640_usize, 400_usize);
            let mut buf = vec![0_u32; w * h];
            let mut pane = Pane::new(&Prefs::default(), true);
            {
                let mut gfx = Surface::new(&mut buf, w, h);
                let mut dc = RasterCtx::new(&mut gfx, &font, 1.0);
                let frame = crate::view::Frame {
                    w: 640,
                    h: 400,
                    scale: 1.0,
                    skip: 0,
                };
                let mut controls = crate::view::Controls::default();
                crate::view::paint(&mut dc, &theme, &[], &mut controls, frame);
                pane.paint_body(&mut dc, &theme, 640, 400, 1.0);
                pane.paint_toggle(&mut dc, &theme, 640, 1.0);
            }
            let body = &buf[w * 60..w * 300];
            let mut colors: Vec<u32> = body.to_vec();
            colors.sort_unstable();
            colors.dedup();
            assert!(colors.len() > 8, "only {} distinct colors", colors.len());
            // 고를 것 세 묶음의 경계가 창 안에 있다.
            for group in [&pane.theme, &pane.lang, &pane.confirm] {
                let b = group.bounds();
                assert!(b.y > 30 && b.y + b.h < 400 && b.w > 300, "{b:?}");
            }
        }
    }
}
