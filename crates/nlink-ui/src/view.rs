//! 상태를 그린다. 그리는 대상은 `nexa_ctl`의 그리기 인터페이스라 창이 없어도(시험의 기록용 가짜에) 그릴 수 있다.

use std::time::{Duration, Instant};

use nexa_ctl::controls::button::{Button, ButtonTone};
use nexa_ctl::controls::timeout_button::TimeoutButton;
use nexa_ctl::controls::Control;
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::event::InputEvent;
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::widget::{Invalidations, Widget};

use crate::i18n::{tf, Msg};
use crate::model::{Action, Row, Tone};

/// 확인을 기다리는 시간의 기본값(ms). 한 번 눌러 둔 채 자리를 비운 버튼이 뒤늦은 한 번 누름으로 동작하지
/// 않게 한다 — 기다리는 동안 버튼은 차오르는 게이지를 보이고(nexa-ctl의 타임아웃 버튼), 다 되면 처음으로
/// 돌아간다(사용자 2026-12-27: 10초는 길다 · 3000ms · 글에 물음표를 붙이지 않는다).
pub(crate) use crate::prefs::CONFIRM_MS_DEFAULT;

/// 버튼이 다른 줄로 옮겨진 직후 누름을 받지 않는 시간. 줄은 2초마다 바뀔 수 있다(세션이 붙고 떨어짐 · 결과 줄)
/// — 누르려던 자리에 방금 다른 버튼이 와 있을 수 있다.
const QUIET_AFTER_MOVE: Duration = Duration::from_millis(500);

/// 줄에 붙은 버튼 하나.
#[derive(Debug)]
struct Slot {
    action: Action,
    button: Button,
    /// 이 버튼이 붙은 줄의 번호.
    row: usize,
}

/// 컨트롤에 알릴 시각(ms) — 처음 물은 때부터 흐른 시간(단조 · 밝기 옮기기에만 쓴다).
pub(crate) fn clock_ms(now: Instant) -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let start = *START.get_or_init(|| now);
    u64::try_from(now.saturating_duration_since(start).as_millis()).unwrap_or(u64::MAX)
}

/// 줄에 붙은 버튼들. 버튼은 **두 번 눌러야** 동작한다 — 첫 누름은 그 버튼을 차오르는 게이지로 바꾸기만 하고,
/// 같은 버튼을 다시 눌러야 동작을 낸다(끝내기 · 거두기는 열린 세션을 끊는다). 다른 곳을 누르거나, 그 버튼의
/// 줄이 옮겨지거나, 시간이 지나면 물린다.
///
/// 동작은 줄 번호가 아니라 값(기기 · 서비스)으로 나간다 — 화면에 되물은 줄과 다른 대상에 요청이 가지 않는다.
/// 시각은 밖에서 받는다(시험이 시간을 정한다).
#[derive(Debug, Default)]
pub(crate) struct Controls {
    slots: Vec<Slot>,
    /// 확인을 기다리는 동작과 기다리기 시작한 때.
    armed: Option<(Action, Instant)>,
    /// 확인을 기다리는 버튼의 모습(게이지) — 누름은 여전히 그 줄의 `Button`이 받는다(빠른 두 번 누름을
    /// 버리는 시계를 그대로 쓴다). 이것은 그리기와 남은 시간만 맡는다.
    /// ★ 이 컨트롤에 입력(특히 키)을 넘기거나 `take_fired`를 읽지 않는다 — Esc를 누름으로 치고 시간이 다 되면
    /// 스스로 눌리는 컨트롤이라, 그러면 물리려던 Esc나 기다림의 끝이 끝내기 · 거두기를 실행한다.
    gauge: Option<TimeoutButton>,
    /// 확인을 기다리는 시간(ms · `None` = 기본값).
    confirm_ms: Option<u64>,
    /// 이때까지는 누름을 받지 않는다.
    quiet_until: Option<Instant>,
    /// 빠른 두 번 누름을 버리는 시간(`None` = nexa-ctl 기본 · 시험만 0으로 끈다).
    guard_ms: Option<u64>,
}

impl Controls {
    /// 줄 목록의 동작에 버튼을 맞춘다(동작과 줄 번호가 그대로면 아무것도 하지 않는다).
    ///
    /// 남는 동작의 버튼은 그대로 쓴다(눌림 상태 · 빠른 두 번 누름을 버리는 시계를 잃지 않게). 버튼이 다른 줄로
    /// 옮겨졌으면 잠깐 누름을 받지 않고, 확인을 기다리던 버튼이 옮겨졌거나 사라졌으면 확인을 물린다.
    pub(crate) fn sync(&mut self, rows: &[Row], now: Instant) {
        let want: Vec<(usize, &Action)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.action.as_ref().map(|a| (i, a)))
            .collect();
        let same = want.len() == self.slots.len()
            && want
                .iter()
                .zip(&self.slots)
                .all(|((row, action), slot)| *row == slot.row && **action == slot.action);
        if same {
            return;
        }
        let mut old: Vec<Option<Slot>> = std::mem::take(&mut self.slots)
            .into_iter()
            .map(Some)
            .collect();
        let mut moved = false;
        let armed = self.armed.as_ref().map(|(a, _)| a.clone());
        let mut armed_stays = false;
        self.slots = want
            .into_iter()
            .map(|(row, action)| {
                let kept = old
                    .iter_mut()
                    .find(|slot| slot.as_ref().is_some_and(|s| s.action == *action))
                    .and_then(Option::take);
                match kept {
                    Some(slot) => {
                        if slot.row == row {
                            armed_stays |= armed.as_ref() == Some(action);
                        } else {
                            moved = true;
                        }
                        Slot { row, ..slot }
                    }
                    None => {
                        let mut button = Button::new(action.label());
                        button.set_click_guard_ms(self.guard_ms);
                        Slot {
                            action: action.clone(),
                            button,
                            row,
                        }
                    }
                }
            })
            .collect();
        if moved {
            self.quiet_until = Some(now + QUIET_AFTER_MOVE);
        }
        if !armed_stays {
            self.armed = None;
        }
        self.relabel();
    }

    fn relabel(&mut self) {
        let armed = self.armed.as_ref().map(|(a, _)| a);
        for slot in &mut self.slots {
            slot.button.set_tone(if armed == Some(&slot.action) {
                ButtonTone::Danger
            } else {
                ButtonTone::Default
            });
        }
        // 게이지는 기다리는 동작이 있을 때만 — 없으면 버리고, 새로 기다리기 시작했으면 만든다.
        match &self.armed {
            None => self.gauge = None,
            Some((action, _)) => {
                if self.gauge.is_none() {
                    let mut gauge = TimeoutButton::new(action.label(), self.confirm_ms())
                        .with_warn(true)
                        .with_show_remaining(false);
                    // 게이지의 시각은 기다리기 시작한 때부터 흐른 ms다(`tick`).
                    gauge.start(0);
                    self.gauge = Some(gauge);
                }
            }
        }
    }

    fn confirm_ms(&self) -> u64 {
        self.confirm_ms.unwrap_or(CONFIRM_MS_DEFAULT)
    }

    /// 확인을 기다리는 시간을 받아 만든다(창의 설정 `ui.confirm_ms`).
    pub(crate) fn with_confirm_ms(ms: u64) -> Self {
        Self {
            confirm_ms: Some(ms),
            ..Self::default()
        }
    }

    /// 확인을 기다리는 버튼이 있는가 — 있으면 창이 게이지를 움직이려고 자주 깨어난다.
    pub(crate) fn waiting(&self) -> bool {
        self.armed.is_some() || self.slots.iter().any(|s| s.button.is_animating())
    }

    /// 시각을 알린다: 다 기다렸으면 물리고, 기다리는 중이면 게이지를 옮긴다. 다시 그려야 하면 `true`.
    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        // 마우스가 올라오고 떠날 때의 밝기(버튼마다 — 모두 옮겨야 하므로 하나가 바뀌어도 끝까지 돈다).
        let at = clock_ms(now);
        let mut faded = false;
        for slot in &mut self.slots {
            faded |= slot.button.tick(at);
        }
        if self.expire(now) {
            return true;
        }
        let Some((_, since)) = &self.armed else {
            return faded;
        };
        if faded {
            // 게이지도 함께 옮긴다(아래) — 어느 쪽이든 다시 그린다.
            let elapsed = u64::try_from(now.saturating_duration_since(*since).as_millis())
                .unwrap_or(u64::MAX);
            if let Some(gauge) = self.gauge.as_mut() {
                gauge.tick(elapsed);
            }
            return true;
        }
        let elapsed =
            u64::try_from(now.saturating_duration_since(*since).as_millis()).unwrap_or(u64::MAX);
        self.gauge.as_mut().is_some_and(|g| g.tick(elapsed))
    }

    /// 확인을 기다리던 것을 물린다. 물린 것이 있었으면 `true`.
    pub(crate) fn disarm(&mut self) -> bool {
        let was = self.armed.take().is_some();
        if was {
            self.relabel();
        }
        was
    }

    /// 확인을 기다린 지 오래됐으면 물린다. 물렸으면 `true`.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let old = self.armed.as_ref().is_some_and(|(_, since)| {
            now.saturating_duration_since(*since) >= Duration::from_millis(self.confirm_ms())
        });
        old && self.disarm()
    }

    /// 입력을 버튼에 넘긴다. 돌려주는 것 = (다시 그려야 하는가 · 확인까지 끝나 실행할 동작).
    pub(crate) fn on_event(&mut self, ev: &InputEvent, now: Instant) -> (bool, Option<Action>) {
        let mut redraw = self.expire(now);
        // 버튼이 방금 옮겨졌으면 누름을 받지 않는다(뗌은 넘긴다 — 눌린 채 남는 버튼이 없게).
        let quiet = self.quiet_until.is_some_and(|until| now < until);
        if quiet && matches!(ev, InputEvent::MouseDown { .. }) {
            return (redraw, None);
        }
        let mut inv = Invalidations::default();
        let mut clicked = None;
        for slot in &mut self.slots {
            slot.button.on_event(ev, &mut inv);
            // 누른 버튼은 스스로 포커스를 쥐고 놓지 않는다 — 그대로 두면 누른 버튼마다 포커스 테가 남는다
            // (형제 저장소의 되풀이된 결함). 이 창에는 키보드로 옮겨 다니는 포커스가 없으므로 늘 끈다.
            slot.button.set_focused(false);
            if slot.button.take_clicked() {
                clicked = Some(slot.action.clone());
            }
        }
        redraw |= !inv.is_empty();
        let mut fire = None;
        if let Some(action) = clicked {
            if !action.confirms() || self.armed.as_ref().map(|(a, _)| a) == Some(&action) {
                // 확인이 필요 없는 동작(띄우기)은 한 번에 — 다른 버튼이 기다리던 확인은 물린다.
                self.armed = None;
                fire = Some(action);
            } else {
                self.armed = Some((action, now));
                // 다른 버튼으로 옮겨 갔어도 게이지는 처음부터.
                self.gauge = None;
            }
            self.relabel();
            redraw = true;
        } else if let InputEvent::MouseDown { x, y, .. } = *ev {
            let on_a_button = self
                .slots
                .iter()
                .any(|s| s.button.bounds().contains(Point { x, y }));
            if !on_a_button && self.disarm() {
                redraw = true;
            }
        }
        (redraw, fire)
    }
}

/// 창 제목.
/// 창 제목 · 트레이의 앱 이름. debug 빌드는 "(Debug)"를 붙인다 — 설치본과 개발 빌드를 제목으로 가른다
/// (형제 저장소 `nexa-clip` · `nexa-dir3` · `nexa-beep`의 `APP_TITLE`과 같은 규칙).
pub(crate) const TITLE: &str = if cfg!(debug_assertions) {
    "Nexa Link (Debug)"
} else {
    "Nexa Link"
};

/// 넓이 `max_w`에 들어가지 않는 글은 가운데를 `...`으로 줄인다 — 앞(무슨 줄인지)과 뒤(경로의 마지막
/// 폴더 · 기기 ID의 끝)가 함께 남게 뒤쪽을 더 많이 남긴다.
fn fit<'a>(dc: &mut dyn DrawCtx, text: &'a str, max_w: i32) -> std::borrow::Cow<'a, str> {
    if dc.text_width(text) <= max_w {
        return text.into();
    }
    let chars: Vec<char> = text.chars().collect();
    let shortened = |keep: usize| -> String {
        let head = keep / 3;
        let tail = keep - head;
        chars[..head]
            .iter()
            .chain("...".chars().collect::<Vec<_>>().iter())
            .chain(chars[chars.len() - tail..].iter())
            .collect()
    };
    // 들어가는 가장 긴 것을 찾는다(남기는 글자 수로 이분).
    let (mut lo, mut hi) = (0, chars.len().saturating_sub(1));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if dc.text_width(&shortened(mid)) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    shortened(lo).into()
}

/// 그릴 자리.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// 넓이(픽셀).
    pub(crate) w: i32,
    /// 높이(픽셀).
    pub(crate) h: i32,
    /// 화면 배율.
    pub(crate) scale: f32,
    /// 위에서 건너뛸 줄 수(굴린 만큼).
    pub(crate) skip: usize,
}

/// 굴린 상태.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Scroll {
    /// 위에서 건너뛸 줄 수.
    pub(crate) skip: usize,
    /// 아래로 가려진 줄 수 — 그릴 때마다 `paint`가 알려 준다.
    pub(crate) hidden: usize,
    /// 한 줄이 못 된 나머지. 터치패드는 한 번에 한 줄보다 적게 보낸다 — 버리면 천천히 굴릴 때 움직이지 않는다.
    frac: f64,
}

impl Scroll {
    /// 휠 입력(`lines` > 0 = 아래로 · 소수 가능). 화면이 움직였으면 `true`.
    ///
    /// 아래로는 가려진 줄이 있는 만큼만 간다. 다시 그리기 전에 입력이 거듭 와도 끝을 지나치지 않게, 내려간
    /// 만큼 가려진 줄 수도 바로 줄인다.
    pub(crate) fn wheel(&mut self, lines: f64) -> bool {
        // 수가 아닌 값이 한 번 들어와 나머지에 남으면 그 뒤 휠이 듣지 않는다.
        if lines.is_nan() {
            return false;
        }
        self.frac += lines;
        let whole = self.frac.trunc();
        self.frac -= whole;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let by = whole.abs() as usize;
        let before = self.skip;
        if whole > 0.0 {
            let by = by.min(self.hidden);
            self.skip += by;
            self.hidden -= by;
        } else {
            let by = by.min(self.skip);
            self.skip -= by;
            self.hidden += by;
        }
        // 끝에 닿았으면 나머지도 버린다(끝에서 모아 둔 것이 반대로 굴릴 때 먹히지 않게).
        if (whole > 0.0 && self.hidden == 0) || (whole < 0.0 && self.skip == 0) {
            self.frac = 0.0;
        }
        self.skip != before
    }
}

/// 화면 한 장을 그린다. `rows` = 모델의 줄 목록. 버튼의 자리는 여기서 정한다(그려지지 않은 줄의 버튼은
/// 자리가 없어 눌리지 않는다). 돌려주는 것 = 아래로 가려져 그리지 못한 줄 수(굴릴 수 있는 만큼).
///
/// 다 그리지 못하면 마지막 줄 자리에 남은 줄 수를, 굴려서 위가 가려졌으면 첫 줄 자리에 가려진 줄 수를 적는다
/// (잘린 것을 모르고 지나치지 않게).
pub(crate) fn paint(
    dc: &mut dyn DrawCtx,
    theme: &Theme,
    rows: &[Row],
    controls: &mut Controls,
    frame: Frame,
) -> usize {
    let Frame { w, h, scale, skip } = frame;
    let skip = skip.min(rows.len().saturating_sub(1));
    #[allow(clippy::cast_possible_truncation)]
    let px = |v: f32| (v * scale).round() as i32;
    let full = Rect::new(0, 0, w, h);
    dc.fill_rect(full, theme.window_bg);

    let pad = px(14.0);
    let line_h = dc.text_height() + px(6.0);
    let header_h = line_h + px(10.0);
    dc.fill_rect(Rect::new(0, 0, w, header_h), theme.chrome_bg);
    dc.text(pad, px(8.0), full, TITLE, theme.text);
    dc.fill_rect(Rect::new(0, header_h - 1, w, 1), theme.border);

    let mut inv = Invalidations::default();
    for slot in &mut controls.slots {
        slot.button.set_bounds(Rect::new(0, 0, 0, 0), &mut inv);
    }
    let Controls {
        slots,
        armed,
        gauge,
        ..
    } = controls;
    let armed = armed.as_ref().map(|(a, _)| a);
    let button_w = px(84.0);
    let mut y = header_h + px(6.0);
    if skip > 0 {
        let above = tf(Msg::LinesAbove, &[&skip]);
        dc.text(pad, y, full, &above, theme.text_dim);
        y += line_h;
    }
    let mut hidden = 0;
    for (i, row) in rows.iter().enumerate().skip(skip) {
        let (tone, text) = (&row.tone, &row.text);
        // 이 줄 다음에도 줄이 남는데 다음 줄이 들어갈 자리가 없으면, 이 자리에 남은 줄 수를 적고 끝낸다.
        let gap = if *tone == Tone::Head { px(8.0) } else { 0 };
        let last_slot = y + gap + 2 * line_h > h;
        if last_slot && i + 1 < rows.len() {
            hidden = rows.len() - i;
            let more = tf(Msg::LinesBelow, &[&hidden]);
            dc.text(pad, y, full, &more, theme.text_dim);
            break;
        }
        if y + gap + line_h > h {
            hidden = rows.len() - i;
            break;
        }
        let (color, indent) = match tone {
            Tone::Head => {
                // 구역 사이를 띄우고 제목 아래에 가는 줄을 긋는다.
                y += px(8.0);
                dc.fill_rect(
                    Rect::new(pad, y + line_h - px(2.0), w - 2 * pad, 1),
                    theme.border,
                );
                (theme.accent, 0)
            }
            Tone::Text => (theme.text, px(10.0)),
            Tone::Dim => (theme.text_dim, px(10.0)),
            Tone::Good => (theme.ok, px(10.0)),
            Tone::Bad => (theme.danger, px(10.0)),
        };
        let waiting = row.action.is_some() && row.action.as_ref() == armed;
        let button = row
            .action
            .as_ref()
            .and_then(|action| slots.iter_mut().find(|s| s.action == *action))
            .map(|slot| &mut slot.button);
        match button {
            None => {
                let text = fit(dc, text, w - pad - (pad + indent));
                dc.text(pad + indent, y, full, &text, color);
            }
            Some(button) => {
                // 글은 버튼 앞에서 자른다(긴 기기 ID가 버튼 밑으로 들어가지 않게).
                let x = w - pad - button_w;
                let text = fit(dc, text, x - px(8.0) - (pad + indent));
                dc.text(
                    pad + indent,
                    y,
                    Rect::new(0, 0, x - px(8.0), h),
                    &text,
                    color,
                );
                // 자리와 배율은 한 쌍이다 — 배율을 빼면 고배율 화면에서 모서리 · 테가 1배로 그려진다.
                button.set_scale(frame.scale);
                button.set_bounds(
                    // 줄보다 조금 낮게 — 이어진 줄의 버튼끼리, 구역 밑줄과 맞닿지 않게.
                    Rect::new(x, y - px(1.0), button_w, line_h - px(4.0)),
                    &mut inv,
                );
                match gauge.as_mut().filter(|_| waiting) {
                    Some(gauge) => {
                        gauge.set_scale(frame.scale);
                        gauge.set_bounds(button.bounds(), &mut inv);
                        gauge.paint(dc, theme);
                    }
                    None => button.paint(dc, theme),
                }
                dc.select_font(FontSlot::Base, false);
            }
        }
        y += line_h;
    }
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Agent, Model};
    use nexa_ctl::theme::Color;

    /// 그리기 호출을 받아 적기만 하는 가짜 — 글자와 그 색을 본다.
    #[derive(Default)]
    struct Recorder {
        texts: Vec<(String, Color, i32)>,
        fills: usize,
    }

    impl DrawCtx for Recorder {
        fn fill_rect(&mut self, _rect: Rect, _color: Color) {
            self.fills += 1;
        }
        fn text_opaque(&mut self, x: i32, y: i32, clip: Rect, text: &str, fg: Color, _bg: Color) {
            self.text(x, y, clip, text, fg);
        }
        fn text(&mut self, _x: i32, y: i32, _clip: Rect, text: &str, fg: Color) {
            self.texts.push((text.to_owned(), fg, y));
        }
        fn text_width(&mut self, text: &str) -> i32 {
            i32::try_from(text.chars().count()).unwrap_or(i32::MAX) * 7
        }
    }

    fn lines() -> Vec<Row> {
        Model {
            names: Default::default(),
            home: "/home".into(),
            agent: Agent::NotRunning(
                "no running 'nexa-link expose' answers for this folder".into(),
            ),
        }
        .rows()
    }

    fn paint(dc: &mut dyn DrawCtx, theme: &Theme, rows: &[Row], w: i32, h: i32, scale: f32) {
        let frame = Frame {
            w,
            h,
            scale,
            skip: 0,
        };
        super::paint(dc, theme, rows, &mut Controls::default(), frame);
    }

    #[test]
    fn every_line_of_the_model_is_drawn_in_order_with_its_tone() {
        let theme = Theme::dark();
        let mut dc = Recorder::default();
        paint(&mut dc, &theme, &lines(), 480, 600, 1.0);
        let drawn: Vec<&str> = dc.texts.iter().map(|(t, _, _)| t.as_str()).collect();
        let mut want = vec![TITLE.to_owned()];
        want.extend(lines().into_iter().map(|r| r.text));
        assert_eq!(drawn, want);
        let color_of = |needle: &str| {
            dc.texts
                .iter()
                .find(|(t, _, _)| t == needle)
                .map(|(_, c, _)| *c)
        };
        assert_eq!(color_of("not running"), Some(theme.danger));
        assert_eq!(color_of("Agent"), Some(theme.accent));
        // 아래로 내려가며 그린다(겹치지 않는다).
        assert!(dc.texts.windows(2).all(|p| p[0].2 < p[1].2));
        assert!(dc.fills >= 3);
    }

    /// 실제 그리기 경로(시스템 글꼴 + 래스터라이저)로 화면 밖 버퍼에 그린다 — 창은 띄우지 않는다.
    /// 글꼴이 없는 기기에서는 창도 뜨지 못하므로 건너뛰지 않고 실패한다.
    #[test]
    fn the_real_rasterizer_puts_text_pixels_into_an_offscreen_buffer() {
        use nexa_ctl::raster::RasterCtx;
        use nexa_gfx::{Font, Surface};
        let found = nexa_font::system_ui_font().expect("this test needs a system UI font");
        let font = Font::from_static(found.data, found.index).expect("load the system font");
        let (w, h) = (480_usize, 320_usize);
        let mut buf = vec![0_u32; w * h];
        {
            let mut gfx = Surface::new(&mut buf, w, h);
            let mut dc = RasterCtx::new(&mut gfx, &font, 1.0);
            paint(&mut dc, &Theme::dark(), &lines(), 480, 320, 1.0);
        }
        // 바탕 · 머리띠 · 줄 말고도 글자가 만든 색이 여럿 있어야 한다(가장자리가 섞여 색 수가 는다).
        let mut colors: Vec<u32> = buf.clone();
        colors.sort_unstable();
        colors.dedup();
        assert!(colors.len() > 8, "only {} distinct colors", colors.len());
        // 창 아래쪽 빈 곳은 바탕색 그대로다.
        let last = buf[w * h - 1];
        assert!(buf[w * (h - 1)..].iter().all(|p| *p == last));
    }

    #[test]
    fn a_window_too_short_says_how_many_lines_are_left_out() {
        let all = lines();
        let mut dc = Recorder::default();
        paint(&mut dc, &Theme::dark(), &all, 480, 70, 1.0);
        assert!(dc.texts.iter().all(|(_, _, y)| *y < 70));
        // 제목 + 그린 줄들 + 마지막에 남은 줄 수.
        let shown = dc.texts.len() - 2;
        assert!(shown < all.len());
        let last = &dc.texts.last().expect("something is drawn").0;
        assert_eq!(
            last,
            &format!("... {} more lines (scroll down)", all.len() - shown)
        );
    }

    #[test]
    fn a_window_that_fits_everything_has_no_such_note() {
        let mut dc = Recorder::default();
        paint(&mut dc, &Theme::dark(), &lines(), 480, 600, 1.0);
        assert!(dc.texts.iter().all(|(t, _, _)| !t.contains("more lines")));
    }

    fn peer() -> nlink_core::id::PeerId {
        nlink_core::id::PeerId::from_bytes([7; 32])
    }

    fn rows_with_buttons() -> Vec<Row> {
        vec![
            Row {
                tone: Tone::Good,
                text: "running  1m".into(),
                action: Some(Action::Stop),
            },
            Row::new(Tone::Dim, "no button here"),
            Row {
                tone: Tone::Text,
                text: "ssh  somebody".into(),
                action: Some(Action::Revoke {
                    peer: peer(),
                    services: vec![nlink_core::service::Service::Ssh],
                }),
            },
        ]
    }

    /// 그려 놓고 버튼 자리를 찾아 누른다(누름 + 뗌).
    struct Screen {
        rows: Vec<Row>,
        controls: Controls,
        /// 누름에 쓰는 시각(시험이 옮긴다).
        now: Instant,
    }

    /// 시험의 시각 — 한 기준에서 `ms` 뒤.
    fn t(ms: u64) -> Instant {
        static BASE: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        *BASE.get_or_init(Instant::now) + Duration::from_millis(ms)
    }

    impl Screen {
        fn new(h: i32) -> (Self, Recorder) {
            let mut screen = Self {
                rows: rows_with_buttons(),
                controls: Controls {
                    guard_ms: Some(0),
                    ..Controls::default()
                },
                now: t(0),
            };
            screen.controls.sync(&screen.rows, t(0));
            let dc = screen.draw(h);
            (screen, dc)
        }
        fn draw(&mut self, h: i32) -> Recorder {
            let mut dc = Recorder::default();
            let frame = Frame {
                w: 480,
                h,
                scale: 1.0,
                skip: 0,
            };
            super::paint(
                &mut dc,
                &Theme::dark(),
                &self.rows,
                &mut self.controls,
                frame,
            );
            dc
        }
        fn center(&self, nth: usize) -> (i32, i32) {
            let b = self.controls.slots[nth].button.bounds();
            (b.x + b.w / 2, b.y + b.h / 2)
        }
        fn click(&mut self, x: i32, y: i32) -> Option<Action> {
            let down = InputEvent::MouseDown {
                x,
                y,
                shift: false,
                primary: false,
            };
            let (_, a) = self.controls.on_event(&down, self.now);
            let (_, b) = self
                .controls
                .on_event(&InputEvent::MouseUp { x, y }, self.now);
            a.or(b)
        }
        /// 버튼의 글 — 확인을 기다리는 버튼에는 (시험에서만) `?`를 붙여 보인다. 화면의 글은 그대로다.
        fn labels(&self) -> Vec<String> {
            let armed = self.controls.armed.as_ref().map(|(a, _)| a);
            self.controls
                .slots
                .iter()
                .map(|s| {
                    let mark = if armed == Some(&s.action) { "?" } else { "" };
                    format!("{}{mark}", s.button.label())
                })
                .collect()
        }
    }

    #[test]
    fn a_button_acts_only_on_the_second_press() {
        let (mut screen, dc) = Screen::new(600);
        assert!(dc.texts.iter().any(|(t, _, _)| t == "Stop"));
        assert!(dc.texts.iter().any(|(t, _, _)| t == "Revoke"));
        let (x, y) = screen.center(1);
        assert_eq!(screen.click(x, y), None);
        assert_eq!(screen.labels(), ["Stop", "Revoke?"]);
        let dc = screen.draw(600);
        // 글은 그대로다(물음표를 붙이지 않는다) — 기다리는 모습은 게이지가 보인다.
        assert!(!dc.texts.iter().any(|(t, _, _)| t.contains('?')));
        assert!(screen.controls.gauge.is_some());
        assert_eq!(
            screen.click(x, y),
            Some(rows_with_buttons()[2].action.clone().expect("action"))
        );
        assert_eq!(screen.labels(), ["Stop", "Revoke"]);
    }

    #[test]
    fn pressing_elsewhere_or_another_button_takes_the_confirmation_back() {
        let (mut screen, _) = Screen::new(600);
        let (x, y) = screen.center(0);
        assert_eq!(screen.click(x, y), None);
        assert_eq!(screen.labels(), ["Stop?", "Revoke"]);
        // 빈 곳.
        assert_eq!(screen.click(5, 5), None);
        assert_eq!(screen.labels(), ["Stop", "Revoke"]);
        // 다른 버튼 — 그쪽이 확인을 기다리게 되고, 처음 것은 한 번 더 눌러도 실행되지 않는다.
        assert_eq!(screen.click(x, y), None);
        let (x2, y2) = screen.center(1);
        assert_eq!(screen.click(x2, y2), None);
        assert_eq!(screen.labels(), ["Stop", "Revoke?"]);
        assert_eq!(screen.click(x, y), None);
        assert_eq!(screen.labels(), ["Stop?", "Revoke"]);
        assert!(screen.controls.disarm());
        assert!(!screen.controls.disarm());
    }

    /// 버튼을 차례로 눌러도 포커스 테는 남지 않는다(버튼은 누르면 스스로 포커스를 쥐고 놓지 않는다 — 형제
    /// 저장소에서 되풀이된 "포커스 테가 여럿" 결함).
    #[test]
    fn no_button_keeps_the_focus_ring_after_it_was_pressed() {
        let (mut screen, _) = Screen::new(600);
        for nth in [0, 1, 0] {
            let (x, y) = screen.center(nth);
            screen.click(x, y);
            assert!(
                screen.controls.slots.iter().all(|s| !s.button.is_focused()),
                "after pressing button {nth}"
            );
        }
    }

    #[test]
    fn pressing_and_releasing_somewhere_else_does_nothing() {
        let (mut screen, _) = Screen::new(600);
        let (x, y) = screen.center(0);
        let down = InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        };
        screen.controls.on_event(&down, t(0));
        let (_, fired) = screen
            .controls
            .on_event(&InputEvent::MouseUp { x: 5, y: 5 }, t(0));
        assert_eq!(fired, None);
        assert_eq!(screen.labels(), ["Stop", "Revoke"]);
    }

    /// 마우스가 올라오면 밝기를 옮기는 동안만 깨어 있고, 다 옮기면 다시 조용해진다(유휴에는 깨어나지 않는다).
    #[test]
    fn hovering_wakes_the_window_only_while_the_brightness_moves() {
        let (mut screen, _) = Screen::new(600);
        assert!(!screen.controls.waiting(), "idle at first");
        let (x, y) = screen.center(0);
        for (place, what) in [((x, y), "onto the button"), ((-1, -1), "off the window")] {
            let (x, y) = place;
            screen
                .controls
                .on_event(&InputEvent::MouseMove { x, y }, t(0));
            assert!(screen.controls.waiting(), "moving {what} starts a fade");
            let mut redrawn = false;
            let mut ms = 0;
            while screen.controls.waiting() {
                ms += 33;
                assert!(ms < 5_000, "the fade never settled ({what})");
                redrawn |= screen.controls.tick(t(ms));
            }
            assert!(redrawn, "the fade is drawn ({what})");
            // 다 옮긴 뒤의 시각 알림은 다시 그리라고 하지 않는다.
            assert!(!screen.controls.tick(t(ms + 33)));
        }
        // 올라와 있기만 해서는 확인을 기다리지 않는다.
        assert_eq!(screen.labels(), ["Stop", "Revoke"]);
    }

    /// 마우스가 지나가는 것으로는 확인 대기가 풀리지 않는다(다른 버튼 위 · 빈 곳 · 창 밖 — 누름만 물린다).
    #[test]
    fn moving_the_mouse_does_not_take_back_a_pending_confirmation() {
        let (mut screen, _) = Screen::new(600);
        let (x, y) = screen.center(0);
        screen.click(x, y);
        assert_eq!(screen.labels(), ["Stop?", "Revoke"]);
        let (ox, oy) = screen.center(1);
        for (x, y) in [(ox, oy), (5, 5), (-1, -1), (x, y)] {
            let (_, fired) = screen
                .controls
                .on_event(&InputEvent::MouseMove { x, y }, t(0));
            assert_eq!(fired, None);
            assert_eq!(
                screen.labels(),
                ["Stop?", "Revoke"],
                "after moving to {x},{y}"
            );
        }
    }

    /// 창이 짧아 그려지지 않은 줄의 버튼은 자리가 없다(보이지 않는 버튼이 눌리지 않게).
    #[test]
    fn a_button_of_a_line_that_is_not_drawn_cannot_be_pressed() {
        let (screen, _) = Screen::new(70);
        assert!(screen.controls.slots[1].button.bounds().is_empty());
    }

    /// 줄이 그대로면 확인 대기를 지키고, 그 줄이 사라지면 물린다.
    #[test]
    fn a_refresh_keeps_the_confirmation_unless_its_line_is_gone() {
        let (mut screen, _) = Screen::new(600);
        let (x, y) = screen.center(1);
        screen.click(x, y);
        let same = rows_with_buttons();
        screen.controls.sync(&same, t(0));
        assert_eq!(screen.labels(), ["Stop", "Revoke?"]);
        screen.rows.truncate(2);
        let rows = screen.rows.clone();
        screen.controls.sync(&rows, t(0));
        assert_eq!(screen.labels(), ["Stop"]);
        assert!(!screen.controls.disarm());
    }

    /// 굴리면 위 줄을 건너뛰고(건너뛴 수를 적는다), 가려진 줄이 없어질 때까지만 내려간다.
    #[test]
    fn scrolling_skips_lines_at_the_top_and_stops_at_the_end() {
        let rows: Vec<Row> = (0..30)
            .map(|i| Row::new(Tone::Text, format!("line {i}")))
            .collect();
        let draw = |skip: usize| {
            let mut dc = Recorder::default();
            let frame = Frame {
                w: 480,
                h: 200,
                scale: 1.0,
                skip,
            };
            let hidden = super::paint(
                &mut dc,
                &Theme::dark(),
                &rows,
                &mut Controls::default(),
                frame,
            );
            let texts: Vec<String> = dc.texts.into_iter().map(|(t, _, _)| t).collect();
            (hidden, texts)
        };
        let (hidden, texts) = draw(0);
        assert!(hidden > 0);
        assert_eq!(texts[1], "line 0");
        assert_eq!(
            texts.last().map(String::as_str),
            Some(format!("... {hidden} more lines (scroll down)").as_str())
        );

        let (hidden_after, texts) = draw(5);
        assert_eq!(texts[1], "... 5 lines above (scroll up)");
        assert_eq!(texts[2], "line 5");
        assert!(hidden_after < hidden);

        // 끝까지: 그릴 때마다 가려진 줄 수를 받아 내려가면 마지막 줄이 보이고 더 내려가지 않는다.
        let mut scroll = Scroll::default();
        for _ in 0..40 {
            scroll.hidden = draw(scroll.skip).0;
            scroll.wheel(3.0);
        }
        let (hidden, texts) = draw(scroll.skip);
        assert_eq!(hidden, 0);
        assert_eq!(texts.last().map(String::as_str), Some("line 29"));
        scroll.hidden = hidden;
        assert!(!scroll.wheel(3.0));
        // 너무 큰 값은 마지막 줄에서 멈춘다(빈 화면이 되지 않는다).
        let (_, texts) = draw(1000);
        assert_eq!(texts.last().map(String::as_str), Some("line 29"));
    }

    #[test]
    fn the_wheel_moves_within_what_is_hidden() {
        let at = |skip, hidden| Scroll {
            skip,
            hidden,
            frac: 0.0,
        };
        let after = |mut s: Scroll, lines: f64| {
            let moved = s.wheel(lines);
            (s.skip, moved)
        };
        assert_eq!(after(at(0, 10), 3.0), (3, true));
        assert_eq!(after(at(0, 2), 3.0), (2, true));
        assert_eq!(after(at(0, 0), 3.0), (0, false));
        assert_eq!(after(at(5, 0), -3.0), (2, true));
        assert_eq!(after(at(2, 9), -3.0), (0, true));
        assert_eq!(after(at(4, 9), 0.0), (4, false));
        assert_eq!(after(at(4, 9), f64::NEG_INFINITY), (0, true));
        assert_eq!(after(at(4, 9), f64::NAN), (4, false));
        // 수가 아닌 값이 지나간 뒤에도 휠은 듣는다.
        let mut s = at(4, 9);
        s.wheel(f64::NAN);
        assert!(s.wheel(1.0));
    }

    /// 다시 그리기 전에 휠이 거듭 와도 끝을 지나치지 않는다(가려진 줄 수를 스스로 줄인다).
    #[test]
    fn several_wheel_turns_before_a_redraw_do_not_run_past_the_end() {
        let mut scroll = Scroll {
            hidden: 4,
            ..Scroll::default()
        };
        assert!(scroll.wheel(3.0));
        assert!(scroll.wheel(3.0));
        assert!(!scroll.wheel(3.0));
        assert_eq!((scroll.skip, scroll.hidden), (4, 0));
        // 바로 위로 굴리면 곧바로 움직인다.
        assert!(scroll.wheel(-1.0));
        assert_eq!(scroll.skip, 3);
    }

    /// 한 줄이 못 되는 입력(터치패드)은 모여서 한 줄이 된다.
    #[test]
    fn small_wheel_steps_add_up_to_a_line() {
        let mut scroll = Scroll {
            hidden: 10,
            ..Scroll::default()
        };
        let moved: Vec<bool> = (0..5).map(|_| scroll.wheel(0.4)).collect();
        assert_eq!(moved, [false, false, true, false, true]);
        assert_eq!(scroll.skip, 2);
        // 끝에서 모인 나머지는 버린다 — 반대로 굴릴 때 먹히지 않는다.
        let mut end = Scroll::default();
        assert!(!end.wheel(-0.9));
        assert!(!end.wheel(-0.9));
        end.hidden = 5;
        assert!(end.wheel(1.0));
    }

    /// 넘치는 글은 가운데가 줄고 앞뒤가 남는다 · 들어가는 글은 그대로다.
    #[test]
    fn a_line_too_wide_keeps_its_start_and_its_end() {
        let mut dc = Recorder::default();
        // 가짜의 글자 넓이 = 7.
        assert_eq!(fit(&mut dc, "short", 35), "short");
        let long = "folder  /a/very/long/path/that/does/not/fit/nexa-link-data";
        let cut = fit(&mut dc, long, 30 * 7);
        assert_eq!(cut.chars().count(), 30);
        assert!(cut.starts_with("folder  /"), "{cut}");
        assert!(cut.ends_with("fit/nexa-link-data"), "{cut}");
        assert!(cut.contains("..."), "{cut}");
        // 아주 좁아도 넘치지 않는다.
        assert_eq!(fit(&mut dc, long, 21), "...");
        assert_eq!(fit(&mut dc, long, 28), "...a");

        let mut dc = Recorder::default();
        let rows = vec![Row::new(Tone::Dim, long)];
        paint(&mut dc, &Theme::dark(), &rows, 200, 300, 1.0);
        let drawn = dc.texts[1].0.clone();
        assert!(
            drawn.contains("...") && drawn.ends_with("nexa-link-data"),
            "{drawn}"
        );
        assert!(dc.text_width(&drawn) <= 200 - 14 - 24);
    }

    /// 확인을 기다리던 버튼의 줄이 옮겨지면 확인을 물리고, 옮겨진 직후의 누름은 받지 않는다 — 누르려던
    /// 자리에 방금 다른 버튼이 와 있을 수 있다.
    #[test]
    fn a_button_that_moved_to_another_line_is_not_pressed_by_accident() {
        let (mut screen, _) = Screen::new(600);
        let (x, y) = screen.center(1);
        screen.click(x, y);
        assert_eq!(screen.labels(), ["Stop", "Revoke?"]);
        // 위에 줄이 하나 끼어 모든 줄이 한 칸 내려간다(세션이 붙었다 · 결과 줄이 생겼다).
        screen.rows.insert(0, Row::new(Tone::Text, "a new line"));
        let rows = screen.rows.clone();
        screen.controls.sync(&rows, t(1000));
        assert_eq!(screen.labels(), ["Stop", "Revoke"]);
        screen.draw(600);
        // 옮겨진 직후에는 눌러도 아무 일이 없다(되묻는 상태로도 가지 않는다).
        let (x, y) = screen.center(1);
        screen.now = t(1100);
        assert_eq!(screen.click(x, y), None);
        assert_eq!(screen.labels(), ["Stop", "Revoke"]);
        // 잠깐 뒤에는 평소대로 두 번에 동작한다.
        screen.now = t(1600);
        assert_eq!(screen.click(x, y), None);
        assert_eq!(screen.labels(), ["Stop", "Revoke?"]);
        screen.now = t(1700);
        assert!(screen.click(x, y).is_some());
    }

    /// 확인은 오래 기다리지 않는다 — 한 번 눌러 두고 한참 뒤에 누른 것은 첫 누름으로 친다.
    #[test]
    fn a_confirmation_left_waiting_expires() {
        let (mut screen, _) = Screen::new(600);
        let (x, y) = screen.center(0);
        screen.click(x, y);
        assert_eq!(screen.labels(), ["Stop?", "Revoke"]);
        // 기다리는 동안에는 게이지가 움직인다(다시 그린다) — 다 되면 처음으로 돌아간다.
        assert!(screen.controls.waiting());
        assert!(screen.controls.tick(t(1_000)));
        assert_eq!(screen.labels(), ["Stop?", "Revoke"]);
        assert!(!screen.controls.expire(t(2_900)));
        assert!(screen.controls.tick(t(3_000)));
        assert!(!screen.controls.waiting());
        assert!(screen.controls.gauge.is_none());
        assert!(!screen.controls.tick(t(3_100)));
        assert_eq!(screen.labels(), ["Stop", "Revoke"]);
        // 물리지 않은 채 늦게 누른 경우도 같다.
        screen.click(x, y);
        screen.now = t(60_000);
        assert_eq!(screen.click(x, y), None);
        assert_eq!(screen.labels(), ["Stop?", "Revoke"]);
    }

    /// 목록이 바뀌어 버튼을 다시 맞출 때 남는 버튼은 그대로 쓴다(눌린 상태를 잃지 않는다).
    #[test]
    fn buttons_that_stay_are_reused_when_the_list_changes() {
        let (mut screen, _) = Screen::new(600);
        let (x, y) = screen.center(0);
        let down = InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        };
        screen.controls.on_event(&down, t(0));
        assert!(screen.controls.slots[0].button.is_pressed());
        screen.rows.truncate(2);
        let rows = screen.rows.clone();
        screen.controls.sync(&rows, t(10));
        assert_eq!(screen.labels(), ["Stop"]);
        assert!(screen.controls.slots[0].button.is_pressed());
    }
}
