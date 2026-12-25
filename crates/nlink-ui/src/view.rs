//! 상태를 그린다. 그리는 대상은 `nexa_ctl`의 그리기 인터페이스라 창이 없어도(시험의 기록용 가짜에) 그릴 수 있다.

use nexa_ctl::controls::button::{Button, ButtonTone};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::event::InputEvent;
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::widget::{Invalidations, Widget};

use crate::model::{Action, Row, Tone};

/// 두 번째 누름을 기다리는 버튼에 적는 글 — 무엇을 확인하는지 남긴다(`Stop?` · `Revoke?`).
fn confirm(action: &Action) -> String {
    format!("{}?", action.label())
}

/// 줄에 붙은 버튼들. 버튼은 **두 번 눌러야** 동작한다 — 첫 누름은 그 버튼을 `Stop?`처럼 되묻는 글로 바꾸기만 하고,
/// 같은 버튼을 다시 눌러야 동작을 낸다(끝내기 · 거두기는 열린 세션을 끊는다). 다른 곳을 누르면 물린다.
#[derive(Debug, Default)]
pub(crate) struct Controls {
    buttons: Vec<(Action, Button)>,
    armed: Option<Action>,
    /// 빠른 두 번 누름을 버리는 시간(`None` = nexa-ctl 기본 · 시험만 0으로 끈다).
    guard_ms: Option<u64>,
}

impl Controls {
    /// 줄 목록의 동작에 버튼을 맞춘다(동작이 그대로면 아무것도 하지 않는다 — 눌림 상태를 지킨다).
    pub(crate) fn sync(&mut self, rows: &[Row]) {
        let want: Vec<&Action> = rows.iter().filter_map(|r| r.action.as_ref()).collect();
        if want.len() == self.buttons.len()
            && want.iter().zip(&self.buttons).all(|(a, (b, _))| *a == b)
        {
            return;
        }
        if self.armed.as_ref().is_some_and(|a| !want.contains(&a)) {
            self.armed = None;
        }
        self.buttons = want
            .into_iter()
            .map(|action| {
                let mut button = Button::new(action.label());
                button.set_click_guard_ms(self.guard_ms);
                (action.clone(), button)
            })
            .collect();
        self.relabel();
    }

    fn relabel(&mut self) {
        for (action, button) in &mut self.buttons {
            let armed = self.armed.as_ref() == Some(action);
            button.set_label(if armed {
                confirm(action)
            } else {
                action.label().to_owned()
            });
            button.set_tone(if armed {
                ButtonTone::Danger
            } else {
                ButtonTone::Default
            });
        }
    }

    /// 확인을 기다리던 것을 물린다. 물린 것이 있었으면 `true`.
    pub(crate) fn disarm(&mut self) -> bool {
        let was = self.armed.take().is_some();
        if was {
            self.relabel();
        }
        was
    }

    /// 입력을 버튼에 넘긴다. 돌려주는 것 = (다시 그려야 하는가 · 확인까지 끝나 실행할 동작).
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> (bool, Option<Action>) {
        let mut inv = Invalidations::default();
        let mut clicked = None;
        for (action, button) in &mut self.buttons {
            button.on_event(ev, &mut inv);
            if button.take_clicked() {
                clicked = Some(action.clone());
            }
        }
        let mut redraw = !inv.is_empty();
        let mut fire = None;
        if let Some(action) = clicked {
            if self.armed.as_ref() == Some(&action) {
                self.armed = None;
                fire = Some(action);
            } else {
                self.armed = Some(action);
            }
            self.relabel();
            redraw = true;
        } else if let InputEvent::MouseDown { x, y, .. } = *ev {
            let on_a_button = self
                .buttons
                .iter()
                .any(|(_, b)| b.bounds().contains(Point { x, y }));
            if !on_a_button && self.disarm() {
                redraw = true;
            }
        }
        (redraw, fire)
    }
}

/// 창 제목.
pub(crate) const TITLE: &str = "Nexa Link";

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
    for (_, button) in &mut controls.buttons {
        button.set_bounds(Rect::new(0, 0, 0, 0), &mut inv);
    }
    let button_w = px(84.0);
    let mut y = header_h + px(6.0);
    if skip > 0 {
        let above = format!("... {skip} lines above (scroll up)");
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
            let more = format!("... {hidden} more lines (scroll down)");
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
        let button = row
            .action
            .as_ref()
            .and_then(|action| controls.buttons.iter_mut().find(|(a, _)| a == action));
        match button {
            None => {
                let text = fit(dc, text, w - pad - (pad + indent));
                dc.text(pad + indent, y, full, &text, color);
            }
            Some((_, button)) => {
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
                button.set_bounds(
                    Rect::new(x, y - px(2.0), button_w, line_h - px(2.0)),
                    &mut inv,
                );
                button.paint(dc, theme);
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
    }

    impl Screen {
        fn new(h: i32) -> (Self, Recorder) {
            let mut screen = Self {
                rows: rows_with_buttons(),
                controls: Controls {
                    guard_ms: Some(0),
                    ..Controls::default()
                },
            };
            screen.controls.sync(&screen.rows);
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
            let b = self.controls.buttons[nth].1.bounds();
            (b.x + b.w / 2, b.y + b.h / 2)
        }
        fn click(&mut self, x: i32, y: i32) -> Option<Action> {
            let down = InputEvent::MouseDown {
                x,
                y,
                shift: false,
                primary: false,
            };
            let (_, a) = self.controls.on_event(&down);
            let (_, b) = self.controls.on_event(&InputEvent::MouseUp { x, y });
            a.or(b)
        }
        fn labels(&self) -> Vec<&str> {
            self.controls
                .buttons
                .iter()
                .map(|(_, b)| b.label())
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
        assert!(dc.texts.iter().any(|(t, _, _)| t == "Revoke?"));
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
        screen.controls.on_event(&down);
        let (_, fired) = screen
            .controls
            .on_event(&InputEvent::MouseUp { x: 5, y: 5 });
        assert_eq!(fired, None);
        assert_eq!(screen.labels(), ["Stop", "Revoke"]);
    }

    /// 창이 짧아 그려지지 않은 줄의 버튼은 자리가 없다(보이지 않는 버튼이 눌리지 않게).
    #[test]
    fn a_button_of_a_line_that_is_not_drawn_cannot_be_pressed() {
        let (screen, _) = Screen::new(70);
        assert!(screen.controls.buttons[1].1.bounds().is_empty());
    }

    /// 줄이 그대로면 확인 대기를 지키고, 그 줄이 사라지면 물린다.
    #[test]
    fn a_refresh_keeps_the_confirmation_unless_its_line_is_gone() {
        let (mut screen, _) = Screen::new(600);
        let (x, y) = screen.center(1);
        screen.click(x, y);
        let same = rows_with_buttons();
        screen.controls.sync(&same);
        assert_eq!(screen.labels(), ["Stop", "Revoke?"]);
        screen.rows.truncate(2);
        let rows = screen.rows.clone();
        screen.controls.sync(&rows);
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
}
