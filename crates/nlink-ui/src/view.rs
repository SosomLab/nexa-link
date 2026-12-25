//! 상태를 그린다. 그리는 대상은 `nexa_ctl`의 그리기 인터페이스라 창이 없어도(시험의 기록용 가짜에) 그릴 수 있다.

use nexa_ctl::draw::DrawCtx;
use nexa_ctl::geom::Rect;
use nexa_ctl::theme::Theme;

use crate::model::Tone;

/// 창 제목.
pub(crate) const TITLE: &str = "Nexa Link";

/// 화면 한 장을 그린다. `lines` = 모델의 줄 목록 · `w` · `h` = 그릴 넓이(픽셀) · `scale` = 화면 배율.
///
/// 창보다 긴 내용은 아직 굴릴 수 없다 — 다 그리지 못하면 마지막 줄 자리에 남은 줄 수를 적는다(잘린 것을
/// 모르고 지나치지 않게).
pub(crate) fn paint(
    dc: &mut dyn DrawCtx,
    theme: &Theme,
    lines: &[(Tone, String)],
    w: i32,
    h: i32,
    scale: f32,
) {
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

    let mut y = header_h + px(6.0);
    for (i, (tone, text)) in lines.iter().enumerate() {
        // 이 줄 다음에도 줄이 남는데 다음 줄이 들어갈 자리가 없으면, 이 자리에 남은 줄 수를 적고 끝낸다.
        let gap = if *tone == Tone::Head { px(8.0) } else { 0 };
        let last_slot = y + gap + 2 * line_h > h;
        if last_slot && i + 1 < lines.len() {
            let more = format!(
                "... {} more lines (make the window taller)",
                lines.len() - i
            );
            dc.text(pad, y, full, &more, theme.text_dim);
            break;
        }
        if y + gap + line_h > h {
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
        dc.text(pad + indent, y, full, text, color);
        y += line_h;
    }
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

    fn lines() -> Vec<(Tone, String)> {
        Model {
            home: "/home".into(),
            agent: Agent::NotRunning(
                "no running 'nexa-link expose' answers for this folder".into(),
            ),
        }
        .lines()
    }

    #[test]
    fn every_line_of_the_model_is_drawn_in_order_with_its_tone() {
        let theme = Theme::dark();
        let mut dc = Recorder::default();
        paint(&mut dc, &theme, &lines(), 480, 600, 1.0);
        let drawn: Vec<&str> = dc.texts.iter().map(|(t, _, _)| t.as_str()).collect();
        let mut want = vec![TITLE.to_owned()];
        want.extend(lines().into_iter().map(|(_, t)| t));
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
            &format!(
                "... {} more lines (make the window taller)",
                all.len() - shown
            )
        );
    }

    #[test]
    fn a_window_that_fits_everything_has_no_such_note() {
        let mut dc = Recorder::default();
        paint(&mut dc, &Theme::dark(), &lines(), 480, 600, 1.0);
        assert!(dc.texts.iter().all(|(t, _, _)| !t.contains("more lines")));
    }
}
