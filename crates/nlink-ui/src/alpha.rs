//! 창 투명도 — 포커스가 있을 때와 없을 때의 값(`ui.transparency` · `ui.transparency_blur` · 투명도 % · 0 = 불투명).
//! 형제 저장소(nexa-clip `transparency.rs` · nexa-dir3 · nexa-sql)와 같은 규칙이다:
//!
//! - 포커스를 얻으면 곧바로 "있을 때" 값, 잃으면 **잠깐 뒤에**([`GRACE`]) "없을 때" 값 — 주 창에서 설정 창으로
//!   넘어가는 사이에 깜빡이지 않게. 설정 창이 포커스를 쥔 동안은 주 창도 "있을 때" 값이다(같은 프로그램을 쓰는 중).
//! - 설정 창은 늘 "있을 때" 값이다.
//! - OS에 거는 일은 형제 `nexa-ui`의 `nexa_sys::window_alpha`가 한다(Windows = 레이어드 알파 · macOS = 창 틀 뷰의
//!   알파 — 창 알파를 낮추면 화면 캡처 도구가 그 창을 건너뛰어서다). Linux X11은 `_NET_WM_WINDOW_OPACITY`를 여기서
//!   건다(아래 `x11`). Wayland에는 창 투명도를 청할 길이 없어 그대로 둔다.

use std::time::{Duration, Instant};

use winit::window::Window;

/// 포커스를 잃고 "없을 때" 값으로 바꾸기까지의 시간의 기본값(`ui.blur_grace_ms` — 형제 nexa-sql의
/// `window.blur_grace_ms`와 같다).
#[cfg(test)]
pub(crate) const GRACE: Duration = Duration::from_millis(150);

/// 두 창의 포커스와, 주 창이 지금 어느 값을 쓰는가.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Focus {
    main: bool,
    settings: bool,
    /// 포커스를 모두 잃었다 — 이때가 되면 "없을 때" 값으로 바꾼다.
    blur_at: Option<Instant>,
    /// 주 창이 "없을 때" 값을 쓰는 중인가.
    blurred: bool,
    /// 포커스를 잃고 "없을 때" 값으로 바꾸기까지 기다리는 시간(`ui.blur_grace_ms`).
    grace: Duration,
    /// 설정 창이 포커스를 쥔 동안 주 창을 활성으로 볼 것인가(`ui.dialog_keeps_active`).
    keep: bool,
}

impl Focus {
    /// 설정값을 받는다(처음과, 설정이 바뀔 때). 주 창에 걸 값이 바뀌었으면 `true`.
    pub(crate) fn configure(&mut self, grace_ms: u64, keep: bool, now: Instant) -> bool {
        self.grace = Duration::from_millis(grace_ms);
        self.keep = keep;
        self.changed(now)
    }

    /// 주 창의 포커스가 바뀌었다. 주 창에 걸 값이 바뀌었으면 `true`.
    pub(crate) fn set_main(&mut self, focused: bool, now: Instant) -> bool {
        self.main = focused;
        self.changed(now)
    }

    /// 설정 창의 포커스가 바뀌었다(닫힌 것도 잃은 것이다 — 닫힌 창은 잃었다고 알리지 않을 수 있다).
    pub(crate) fn set_settings(&mut self, focused: bool, now: Instant) -> bool {
        self.settings = focused;
        self.changed(now)
    }

    fn changed(&mut self, now: Instant) -> bool {
        if self.main || (self.keep && self.settings) {
            self.blur_at = None;
            std::mem::take(&mut self.blurred)
        } else {
            if !self.blurred && self.blur_at.is_none() {
                self.blur_at = Some(now + self.grace);
            }
            false
        }
    }

    /// 시각을 알린다 — 기다린 시간이 지났으면 "없을 때" 값으로 넘어간다. 넘어갔으면 `true`.
    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        if self.blur_at.is_some_and(|at| now >= at) {
            self.blur_at = None;
            self.blurred = true;
            return true;
        }
        false
    }

    /// 다시 깨어나야 할 때(기다리는 중일 때만).
    pub(crate) fn due(&self) -> Option<Instant> {
        self.blur_at
    }

    /// 주 창에 걸 투명도(%).
    pub(crate) fn main_pct(&self, focused: u64, blurred: u64) -> u64 {
        if self.blurred {
            blurred
        } else {
            focused
        }
    }
}

/// 창에 투명도(%)를 건다. 걸었으면 `true`(Wayland · 모르는 창 종류는 `false` — 부르는 쪽은 조용히 넘긴다).
pub(crate) fn apply(win: &Window, pct: u64) -> bool {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let alpha = nexa_sys::window_alpha::alpha_of(u32::try_from(pct).unwrap_or(u32::MAX));
    match win.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => {
            nexa_sys::window_alpha::set_hwnd_alpha(h.hwnd.get(), alpha)
        }
        Ok(RawWindowHandle::AppKit(h)) => {
            nexa_sys::window_alpha::set_ns_view_alpha(h.ns_view.as_ptr(), alpha)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        Ok(RawWindowHandle::Xlib(h)) => u32::try_from(h.window).is_ok_and(|w| x11::set(w, alpha)),
        #[cfg(all(unix, not(target_os = "macos")))]
        Ok(RawWindowHandle::Xcb(h)) => x11::set(h.window.get(), alpha),
        _ => false,
    }
}

/// Linux X11(XWayland 포함) — `_NET_WM_WINDOW_OPACITY`(CARDINAL · `alpha × 0x01010101` · 255면 속성을 지운다 · 합성
/// 창 관리자가 반영한다). 형제 nexa-clip `nclip-plat/src/opacity.rs`의 `x11_link`를 옮겼다.
///
/// ★ 연결은 프로세스에 하나를 두고 요청마다 답을 기다린다(`check`). 매번 새 연결을 열어 쓰고 바로 닫으면 연결
/// 종료가 버퍼의 요청 처리와 겨뤄 쓰기가 가끔 버려진다(nexa-dir3 GAP-028 — GNOME 실기 · 빠른 창 전환에서 잦았다).
/// 요청이 실패하면(X 재시작 · 끊김) 연결을 버리고 다음에 다시 연다.
#[cfg(all(unix, not(target_os = "macos")))]
mod x11 {
    use std::sync::Mutex;

    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    struct Link {
        conn: RustConnection,
        opacity: u32,
    }

    static LINK: Mutex<Option<Link>> = Mutex::new(None);

    fn open() -> Option<Link> {
        // `DISPLAY`가 없으면 X 서버가 없다(Wayland만 있는 자리).
        if !std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) {
            return None;
        }
        let (conn, _) = RustConnection::connect(None).ok()?;
        let opacity = conn
            .intern_atom(false, b"_NET_WM_WINDOW_OPACITY")
            .ok()?
            .reply()
            .ok()?
            .atom;
        Some(Link { conn, opacity })
    }

    fn write(link: &Link, win: u32, alpha: u8) -> bool {
        if alpha == u8::MAX {
            link.conn
                .delete_property(win, link.opacity)
                .is_ok_and(|sent| sent.check().is_ok())
        } else {
            let value = u32::from(alpha) * 0x0101_0101;
            link.conn
                .change_property32(
                    PropMode::REPLACE,
                    win,
                    link.opacity,
                    AtomEnum::CARDINAL,
                    &[value],
                )
                .is_ok_and(|sent| sent.check().is_ok())
        }
    }

    pub(super) fn set(win: u32, alpha: u8) -> bool {
        let Ok(mut guard) = LINK.lock() else {
            return false;
        };
        if guard.is_none() {
            *guard = open();
        }
        let done = guard.as_ref().is_some_and(|link| write(link, win, alpha));
        if !done {
            // 끊긴 연결은 버린다 — 다음 부름이 다시 연다.
            *guard = None;
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn losing_focus_waits_a_moment_and_moving_to_the_settings_window_does_not_blur() {
        let t0 = Instant::now();
        let mut f = Focus::default();
        f.configure(150, true, Instant::now());
        assert_eq!(f.main_pct(5, 10), 5, "starts with the focused value");
        assert!(!f.set_main(true, t0));
        // 주 창에서 설정 창으로: 잃고 곧 얻는다 — 그 사이에 흐려지지 않는다.
        assert!(!f.set_main(false, t0));
        assert_eq!(f.due(), Some(t0 + GRACE));
        assert!(!f.tick(t0 + GRACE / 2));
        assert!(!f.set_settings(true, t0 + GRACE / 2));
        assert_eq!(f.due(), None);
        assert!(!f.tick(t0 + GRACE * 4));
        assert_eq!(f.main_pct(5, 10), 5);
        // 둘 다 잃으면 기다린 뒤에 흐려진다 — 그 전에는 아니다.
        assert!(!f.set_settings(false, t0 + GRACE * 4));
        assert!(!f.tick(t0 + GRACE * 4 + GRACE / 2));
        assert_eq!(f.main_pct(5, 10), 5);
        assert!(f.tick(t0 + GRACE * 5));
        assert_eq!((f.main_pct(5, 10), f.due()), (10, None));
        assert!(!f.tick(t0 + GRACE * 9), "once");
        // 흐려진 채로 또 잃었다고 와도 다시 기다리지 않는다.
        assert!(!f.set_main(false, t0 + GRACE * 9));
        assert_eq!(f.due(), None);
        // 돌아오면 곧바로 또렷해진다.
        assert!(f.set_main(true, t0 + GRACE * 10));
        assert_eq!(f.main_pct(5, 10), 5);
    }

    #[test]
    fn the_delay_and_whether_the_settings_window_keeps_the_main_one_active_are_settings() {
        let t0 = Instant::now();
        // 끄면 설정 창이 포커스를 쥐어도 주 창은 "없을 때" 값으로 간다 — 기다리는 시간도 설정대로.
        let mut f = Focus::default();
        f.configure(400, false, t0);
        f.set_main(true, t0);
        assert!(!f.set_main(false, t0));
        assert!(!f.set_settings(true, t0));
        assert!(!f.tick(t0 + Duration::from_millis(399)));
        assert!(f.tick(t0 + Duration::from_millis(400)));
        assert_eq!(f.main_pct(5, 10), 10);
        // 켜면 곧바로 돌아온다.
        assert!(f.configure(400, true, t0 + Duration::from_millis(500)));
        assert_eq!(f.main_pct(5, 10), 5);
    }
}
