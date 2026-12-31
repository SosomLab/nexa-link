//! "시스템" 테마를 따를 때 OS의 밝게/어둡게를 어디서 알고, 언제 다시 보는가.
//!
//! 형제 nexa-sql `crates/nexa-sql/src/theme.rs` · nexa-dir3 `crates/nexa-dir/src/theme.rs`(`system_dark` · `resolve` ·
//! `needs_poll`) · nexa-dir3 `crates/nexa-dir/src/app/menus.rs`(`theme_tick` · `THEME_POLL_MS`)를 옮겼다.
//!
//! - 아는 길은 둘이다: **창의 값**(winit의 `Window::theme()` · `ThemeChanged`)과 **OS에 직접 물은 값**(Windows =
//!   레지스트리 — 형제 `nexa-ui`의 `nexa_sys::os_theme` · macOS `defaults` · Linux `gsettings` — `nlink-plat`의 `theme`).
//! - Windows는 OS에 물은 값이 먼저다: winit 0.30.13의 창 값은 창을 만들 때 고정돼, 어둡게 뜬 창을 "시스템"으로 바꿔도
//!   계속 어둡고 OS 테마가 바뀌어도 `ThemeChanged`가 오지 않을 수 있다. 그래서 가끔 다시 읽는다([`POLL`]).
//! - 그 밖의 OS는 창의 값이 먼저고, 그것이 없을 때만 OS에 묻는다(자식 프로세스라 일꾼 스레드에서). Linux에서 값이
//!   바뀌는 것은 dconf 폴더를 지켜보다가 안다([`Watch`]) — 상주하는 자식 프로세스를 두지 않는다.
//! - **숨긴 창은 보지 않는다**: 숨어 있는 동안에는 다시 읽지도 지켜보지도 않고(유휴에 깨어나지 않게), 다시 보일 때
//!   한 번 본다. 형제는 창을 숨겨 두는 프로그램이 아니어서 이 구분이 없다.
//!
//! 끝내 아무도 모르면 어둡게 그린다 — 그 값은 [`crate::settings::system_is_dark`] 한 곳에 있다(창의 테마 · 설정 창의
//! "System (…)" 글 · 알림 색이 함께 본다).

use std::time::Duration;

/// Windows에서 OS의 값을 다시 읽고, Linux에서 지켜보던 것을 확인하는 간격(형제 nexa-dir3 `THEME_POLL_MS`).
pub(crate) const POLL: Duration = Duration::from_millis(2000);

/// 이 OS에서는 OS에 물은 값을 창의 값보다 먼저 보는가(Windows만).
pub(crate) const OS_FIRST: bool = cfg!(windows);

/// 이 OS에서는 "시스템"을 따르는 동안 가끔 다시 봐야 하는가 — Windows(창의 값이 고정된다)와 Linux(지켜보던 폴더의
/// 신호를 거둔다). macOS는 `ThemeChanged`가 온다.
pub(crate) const OS_POLLS: bool = cfg!(any(windows, target_os = "linux"));

/// "시스템"일 때 OS는 어두운가(순수): `os_first`면 OS에 물은 값 → 창의 값, 아니면 창의 값 → OS에 물은 값.
/// 둘 다 모르면 `None`(그때의 값은 `system_is_dark`가 정한다).
pub(crate) fn system_dark(os: Option<bool>, window: Option<bool>, os_first: bool) -> Option<bool> {
    if os_first {
        os.or(window)
    } else {
        window.or(os)
    }
}

/// OS에 물어야 하는가(순수): "시스템"을 따를 때만, 그리고 OS의 값이 먼저인 OS이거나 창이 값을 주지 않을 때만
/// (테마를 정해 둔 창은 OS를 보지 않는다 · 창의 값으로 충분한 OS에서는 프로세스를 띄우지 않는다).
pub(crate) fn asks(system_mode: bool, window: Option<bool>, os_first: bool) -> bool {
    system_mode && (os_first || window.is_none())
}

/// 가끔 다시 볼 것인가(순수): "시스템"을 따르고, 창이 보이고, 다시 봐야 하는 OS일 때만.
pub(crate) fn polls(system_mode: bool, hidden: bool, os_polls: bool) -> bool {
    system_mode && !hidden && os_polls
}

/// Linux: GNOME이 설정을 적는 dconf 폴더를 지켜본다(형제 nexa-sql `theme.rs`의 `set_watch` · `poll_changed`) —
/// 그 안이 바뀌면 "무언가 바뀌었다"이고, 그때 `gsettings`로 한 번 다시 묻는다. 다른 OS에서는 아무 일도 하지 않는다.
#[derive(Default)]
pub(crate) struct Watch {
    #[cfg(target_os = "linux")]
    dir: Option<nexa_fs::dirwatch::DirWatch>,
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch").field("on", &self.is_on()).finish()
    }
}

impl Watch {
    /// 지켜보는 중인가.
    pub(crate) fn is_on(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.dir.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    /// 지켜보기를 켜거나 끈다(끄면 감시 스레드와 inotify가 닫힌다). dconf를 쓰지 않는 데스크톱에서는 켜지지 않는다 —
    /// 그때도 묻기는 그대로 된다.
    pub(crate) fn set(&mut self, on: bool) {
        #[cfg(target_os = "linux")]
        {
            if !on {
                self.dir = None;
                return;
            }
            if self.dir.is_some() {
                return;
            }
            let var = |name| std::env::var_os(name).map(std::path::PathBuf::from);
            let (config, home) = (var("XDG_CONFIG_HOME"), var("HOME"));
            if let Some(dir) = nlink_plat::theme::dconf_dir(config.as_deref(), home.as_deref()) {
                self.watch_dir(dir);
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = on;
        }
    }

    /// 이 폴더를 지켜본다(없는 폴더면 켜지지 않는다). 시험은 임시 폴더를 준다.
    #[cfg(target_os = "linux")]
    fn watch_dir(&mut self, dir: std::path::PathBuf) {
        if !dir.is_dir() {
            return;
        }
        self.dir = nexa_fs::dirwatch::DirWatch::spawn(
            &[dir],
            nexa_fs::dirwatch::DirWatchOpts {
                exclude_names: Vec::new(),
                debounce_ms: 300,
            },
        );
    }

    /// 지난번에 본 뒤로 그 폴더가 바뀌었는가(쌓인 신호를 모두 거둔다).
    pub(crate) fn changed(&mut self) -> bool {
        #[cfg(target_os = "linux")]
        {
            let Some(dir) = &self.dir else { return false };
            let mut any = false;
            while dir.try_recv().is_some() {
                any = true;
            }
            any
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 조건마다 결과를 혼자 바꾸는 쌍(MC/DC).
    #[test]
    fn the_os_answer_leads_only_where_the_window_value_is_stuck() {
        let (dark, light) = (Some(true), Some(false));
        // OS가 먼저(Windows): 물은 값이 있으면 그것 · 없으면 창의 값.
        assert_eq!(system_dark(light, dark, true), light);
        assert_eq!(system_dark(None, dark, true), dark);
        // 창이 먼저(그 밖): 창의 값이 있으면 그것 · 없으면 물은 값.
        assert_eq!(system_dark(light, dark, false), dark);
        assert_eq!(system_dark(light, None, false), light);
        // 아무도 모르면 모른다 — 그때는 어둡게 그린다(한 곳에서 정한다).
        assert_eq!(system_dark(None, None, true), None);
        assert_eq!(system_dark(None, None, false), None);
        assert!(crate::settings::system_is_dark(system_dark(
            None, None, false
        )));
    }

    #[test]
    fn the_os_is_asked_only_when_following_it_and_the_window_cannot_tell() {
        // "시스템"이 아니면 묻지 않는다.
        assert!(!asks(false, None, true) && !asks(false, None, false));
        // OS가 먼저인 OS는 창의 값이 있어도 묻는다.
        assert!(asks(true, Some(true), true));
        // 그 밖에서는 창이 값을 주면 묻지 않고(프로세스를 띄우지 않는다), 주지 않을 때만 묻는다.
        assert!(!asks(true, Some(false), false));
        assert!(asks(true, None, false));
    }

    #[test]
    fn a_hidden_window_or_a_fixed_theme_never_looks_again() {
        assert!(polls(true, false, true));
        assert!(!polls(false, false, true), "a theme was picked");
        assert!(!polls(true, true, true), "hidden: no wake-ups");
        assert!(!polls(true, false, false), "the OS sends an event");
        assert_eq!(POLL, Duration::from_millis(2000));
    }

    /// 지켜보기는 켜고 끌 수 있고, 꺼져 있으면 신호가 없다. 실제 OS 설정은 건드리지 않는다.
    #[test]
    fn the_watch_is_off_until_asked_and_off_again_when_dropped() {
        let mut watch = Watch::default();
        assert!(!watch.is_on() && !watch.changed());
        watch.set(false);
        assert!(!watch.is_on());
        if !cfg!(target_os = "linux") {
            watch.set(true);
            assert!(!watch.is_on(), "only Linux watches a folder");
        }
    }

    /// Linux: 폴더를 지켜보면 그 안의 파일이 바뀔 때 신호가 오고, 끄면 그친다. 임시 폴더만 쓴다(실제 dconf는 건드리지 않는다).
    #[cfg(target_os = "linux")]
    #[test]
    fn a_watched_folder_reports_a_changed_file_until_the_watch_is_turned_off() {
        let dir = std::env::temp_dir().join(format!("nlink-ostheme-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let mut watch = Watch::default();
        watch.watch_dir(dir.join("missing"));
        assert!(!watch.is_on(), "a folder that is not there is not watched");
        watch.watch_dir(dir.clone());
        assert!(watch.is_on());
        std::fs::write(dir.join("user"), b"one").expect("write");
        let seen = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            watch.changed()
        });
        watch.set(false);
        let off = !watch.is_on() && !watch.changed();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(seen, "the change was not reported within 10 seconds");
        assert!(off, "a watch turned off reports nothing");
    }

    /// 배선: 창은 OS 호출을 스스로 하지 않고(형제 `nexa-sys` · `nlink-plat`의 함수만 부른다), 명령으로 묻는 것은
    /// 일꾼 스레드에서 하며, 숨길 때 지켜보기를 끈다.
    #[test]
    fn the_window_asks_through_the_shared_functions_and_off_the_ui_thread() {
        let window = include_str!("window.rs").replace("\r\n", "\n");
        assert!(window.contains("nexa_sys::os_theme::prefers_dark()"));
        let asked = window
            .split("fn ask_os(&mut self)")
            .nth(1)
            .and_then(|rest| rest.split("\n    fn ").next())
            .expect("ask_os");
        let (thread, command) = (
            asked.find("std::thread::Builder::new()"),
            asked.find("nlink_plat::theme::prefers_dark("),
        );
        assert!(
            matches!((thread, command), (Some(a), Some(b)) if a < b),
            "{asked}"
        );
        let veil = window
            .split("fn veil(&mut self)")
            .nth(1)
            .and_then(|rest| rest.split("\n    fn ").next())
            .expect("veil");
        assert!(veil.contains("self.theme_watch.set(false)"));
        let mine = include_str!("ostheme.rs").replace("\r\n", "\n");
        assert!(
            !mine.contains(concat!("Command", "::new")) && !mine.contains(concat!("un", "safe "))
        );
    }
}
