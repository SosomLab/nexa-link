//! 창의 설정 — 화면에만 관한 것(테마 · 언어 · 확인 대기 시간). 터널의 설정(`settings.conf` · `nexa-link config`)과
//! 섞지 않는다: 에이전트는 모르는 키마다 경고를 찍고, 창은 터널을 제어 통로로만 다룬다(DR-8 · DR-18).
//!
//! 파일 = 설정 폴더의 `ui.conf`(`key=value` 한 줄씩 · 형제 `nexa-conf` 형식). 기기 공용 폴더(`--system`)는
//! 일반 사용자가 쓸 수 없으므로 그때는 사용자 폴더의 것을 쓴다(부르는 쪽이 자리를 정한다 — `main::prefs_path`).
//! 모르는 키는 지우지 않고 그대로 되쓴다(옛 판이 저장해도 새 판의 키가 남게).

use std::io;
use std::path::Path;

/// 설정 파일 이름.
pub(crate) const FILE: &str = "ui.conf";

pub(crate) const KEY_THEME: &str = "ui.theme";
pub(crate) const KEY_LANG: &str = "ui.lang";
pub(crate) const KEY_CONFIRM_MS: &str = "ui.confirm_ms";
pub(crate) const KEY_COPY_MS: &str = "ui.copy_feedback_ms";
pub(crate) const KEY_FLASH_HOLD_MS: &str = "ui.flash_hold_ms";
pub(crate) const KEY_FLASH_MS: &str = "ui.flash_ms";
pub(crate) const KEY_FLASH_SHAPE: &str = "ui.flash_shape";
pub(crate) const KEY_DOCK_ICON: &str = "ui.dock_icon";
pub(crate) const KEY_CLOSE_TO_TRAY: &str = "ui.close_to_tray";
pub(crate) const KEY_TRANSPARENCY: &str = "ui.transparency";
pub(crate) const KEY_TRANSPARENCY_BLUR: &str = "ui.transparency_blur";
pub(crate) const KEY_DIALOG_KEEPS_ACTIVE: &str = "ui.dialog_keeps_active";
pub(crate) const KEY_BLUR_GRACE_MS: &str = "ui.blur_grace_ms";
pub(crate) const KEY_SETTINGS_NAV_WIDTH: &str = "ui.settings_nav_width";
pub(crate) const KEY_SETTINGS_ADVANCED: &str = "ui.settings_advanced";
pub(crate) const KEY_SCROLLBARS: &str = "ui.scrollbars";
pub(crate) const KEY_SCROLLBAR_HIDE_MS: &str = "ui.scrollbar_hide_ms";
pub(crate) const KEY_MENUS_CLOSE_ON_BLUR: &str = "ui.menus_close_on_blur";
/// 설정 창의 분류 목록 폭(논리 px).
pub(crate) const SETTINGS_NAV_WIDTH_DEFAULT: u64 = 190;
/// 스크롤 막대가 마지막 굴림 뒤 숨기까지의 시간(ms · 형제 nexa-ui의 기본값과 같다).
pub(crate) const SCROLLBAR_HIDE_MS_DEFAULT: u64 = nexa_ctl::controls::scroll::DEFAULT_HIDE_MS;
/// 포커스를 잃고 "없을 때" 투명도로 바꾸기까지의 시간(ms · 형제 nexa-sql의 `window.blur_grace_ms`와 같다).
pub(crate) const BLUR_GRACE_MS_DEFAULT: u64 = 150;
/// 창 투명도의 기본값(% · 형제 저장소와 같다: 포커스가 있을 때 5 · 없을 때 10).
pub(crate) const TRANSPARENCY_DEFAULT: u64 = 5;
pub(crate) const TRANSPARENCY_BLUR_DEFAULT: u64 = 10;

/// 기본값(범위와 기본값의 원천은 항목 표 `registry` — 시험이 둘을 대조한다).
pub(crate) const COPY_MS_DEFAULT: u64 = nexa_ctl::controls::COPY_FEEDBACK_MS;
/// "복사했습니다" 알림이 그대로 보이는 시간과 사라지는 데 걸리는 시간(ms).
pub(crate) const FLASH_HOLD_MS_DEFAULT: u64 = 2000;
pub(crate) const FLASH_MS_DEFAULT: u64 = 3000;
/// 확인 대기 시간(사용자 2026-12-27: 10초는 길다 · 3000ms).
pub(crate) const CONFIRM_MS_DEFAULT: u64 = 3000;

/// 테마 고르기.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ThemeMode {
    /// OS의 밝게/어둡게를 따른다.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub(crate) const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.code() == code)
    }
}

/// 알림("복사했습니다")의 배경 상자 모양 — 형제 nexa-sql · nexa-dir3 · nexa-clip의 `ui.flash_shape`와 같은 값.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FlashShape {
    /// 직사각형.
    Rect,
    /// 둥근 모서리(기본).
    #[default]
    Rounded,
    /// 상자 없이 글만(알림 자체는 뜬다).
    None,
}

impl FlashShape {
    /// 형제와 같은 차례.
    pub(crate) const ALL: [Self; 3] = [Self::Rect, Self::Rounded, Self::None];

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Rounded => "rounded",
            Self::None => "none",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.code() == code)
    }

    /// 알림에 모양과 색을 건다(`radius` = 둥근 모서리의 반지름 · 물리 px).
    ///
    /// 색은 형제 nexa-sql `project_panel.rs` · nexa-dir3 `flashmsg.rs`(`snackbar_colors`)와 같은 역상 표면이다 —
    /// 밝은 테마 = 진회색 상자에 흰 글 · 어두운 테마 = 밝은 상자에 진한 글 · 테두리 없음(사용자 확정 2026-12-31).
    /// 상자가 없는 `none`은 색을 걸지 않는다(알림의 색조 그대로 — 복사 알림은 테마의 확인 색) — 역상의 글 색은 상자 없이 바탕에 묻힌다.
    pub(crate) fn apply(self, flash: &mut nexa_ctl::controls::Flash, radius: i32, dark: bool) {
        flash.set_background(self != Self::None);
        flash.set_radius(if self == Self::Rounded { radius } else { 0 });
        flash.set_border(false);
        flash.set_colors((self != Self::None).then(|| snackbar_colors(dark)));
    }
}

/// 알림의 역상 표면 `(배경, 글)`.
pub(crate) fn snackbar_colors(dark: bool) -> (nexa_ctl::Color, nexa_ctl::Color) {
    use nexa_ctl::Color;
    if dark {
        (Color(0x00E8_EAED), Color(0x0020_2124))
    } else {
        (Color(0x0032_3232), Color(0x00FF_FFFF))
    }
}

/// 언어 고르기.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LangMode {
    /// OS의 언어를 따른다(없는 언어면 영어).
    #[default]
    System,
    En,
    Ko,
}

impl LangMode {
    pub(crate) const ALL: [Self; 3] = [Self::System, Self::En, Self::Ko];

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::En => "en",
            Self::Ko => "ko",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.code() == code)
    }
}

/// 창의 설정 값.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Prefs {
    pub(crate) theme: ThemeMode,
    pub(crate) lang: LangMode,
    pub(crate) confirm_ms: u64,
    pub(crate) copy_ms: u64,
    pub(crate) flash_hold_ms: u64,
    pub(crate) flash_ms: u64,
    /// 알림의 배경 상자 모양.
    pub(crate) flash_shape: FlashShape,
    /// Dock 아이콘을 보일 것인가(macOS · 끄면 트레이 아이콘이 있는 동안 Dock과 ⌘Tab에서 사라진다).
    pub(crate) dock_icon: bool,
    /// 트레이 아이콘이 있는 동안 창 닫기 = 숨기기(끄면 닫을 때 끝난다).
    pub(crate) close_to_tray: bool,
    /// 창 투명도(% · 0 = 불투명) — 포커스가 있을 때 · 없을 때.
    pub(crate) transparency: u64,
    pub(crate) transparency_blur: u64,
    /// 설정 창이 포커스를 쥔 동안 주 창을 활성으로 볼 것인가.
    pub(crate) dialog_keeps_active: bool,
    /// 포커스를 잃고 "없을 때" 투명도로 바꾸기까지의 시간(ms).
    pub(crate) blur_grace_ms: u64,
    /// 설정 창의 분류 목록 폭(논리 px · 경계를 끌면 바뀐다).
    pub(crate) settings_nav_width: u64,
    /// 설정 창의 Advanced 스위치(고급 항목을 보일 것인가 — 창이 스스로 적는다).
    pub(crate) settings_advanced: bool,
    /// 스크롤 막대를 늘 보일 것인가(끄면 굴릴 때만) · 숨기까지의 시간(ms).
    pub(crate) scrollbars_always: bool,
    pub(crate) scrollbar_hide_ms: u64,
    /// 창이 포커스를 잃으면 열린 목록을 닫을 것인가.
    pub(crate) menus_close_on_blur: bool,
    /// 이 판이 모르는 키 — 그대로 되쓴다.
    unknown: Vec<(String, String)>,
    /// 읽으면서 쓰지 못한 것(틀린 값 · 읽지 못한 파일) — 창이 알린다. 파일에 쓰이지 않는다.
    pub(crate) problems: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeMode::default(),
            lang: LangMode::default(),
            confirm_ms: CONFIRM_MS_DEFAULT,
            copy_ms: COPY_MS_DEFAULT,
            flash_hold_ms: FLASH_HOLD_MS_DEFAULT,
            flash_ms: FLASH_MS_DEFAULT,
            flash_shape: FlashShape::default(),
            dock_icon: true,
            close_to_tray: true,
            transparency: TRANSPARENCY_DEFAULT,
            transparency_blur: TRANSPARENCY_BLUR_DEFAULT,
            dialog_keeps_active: true,
            blur_grace_ms: BLUR_GRACE_MS_DEFAULT,
            settings_nav_width: SETTINGS_NAV_WIDTH_DEFAULT,
            settings_advanced: false,
            scrollbars_always: false,
            scrollbar_hide_ms: SCROLLBAR_HIDE_MS_DEFAULT,
            menus_close_on_blur: true,
            unknown: Vec::new(),
            problems: Vec::new(),
        }
    }
}

impl Prefs {
    /// 파일의 글에서 읽는다. 실패하지 않는다 — 틀린 값은 기본값으로 두고 모르는 키는 간직한다.
    pub(crate) fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for (key, value) in nexa_conf::parse(text).pairs {
            match out.set(&key, &value) {
                Ok(()) => {}
                // 아는 키인데 값이 틀렸다 — 기본값으로 두고 알린다(말없이 넘기면 고친 줄 알게 된다).
                Err(why) if Self::knows(&key) => out.problems.push(why),
                Err(_) => out.unknown.push((key, value)),
            }
        }
        out
    }

    fn knows(key: &str) -> bool {
        crate::registry::find(key).is_some()
    }

    /// 키 하나를 정한다. 모르는 키나 틀린 값이면 까닭(영어 — 로그용). 무엇이 맞는 값인지는 항목 표
    /// (`registry`)가 정한다 — 여기는 맞다고 본 값을 제 자리에 넣기만 한다.
    pub(crate) fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let value = value.trim();
        crate::registry::check(key, value)?;
        let number = || value.parse::<u64>().unwrap_or_default();
        match key {
            KEY_THEME => self.theme = ThemeMode::from_code(value).unwrap_or_default(),
            KEY_LANG => self.lang = LangMode::from_code(value).unwrap_or_default(),
            KEY_CONFIRM_MS => self.confirm_ms = number(),
            KEY_COPY_MS => self.copy_ms = number(),
            KEY_FLASH_HOLD_MS => self.flash_hold_ms = number(),
            KEY_FLASH_MS => self.flash_ms = number(),
            KEY_FLASH_SHAPE => {
                self.flash_shape = FlashShape::from_code(value)
                    .ok_or_else(|| format!("unknown flash shape '{value}'"))?;
            }
            KEY_DOCK_ICON => self.dock_icon = value == "on",
            KEY_CLOSE_TO_TRAY => self.close_to_tray = value == "on",
            KEY_TRANSPARENCY => self.transparency = number(),
            KEY_TRANSPARENCY_BLUR => self.transparency_blur = number(),
            KEY_DIALOG_KEEPS_ACTIVE => self.dialog_keeps_active = value == "on",
            KEY_BLUR_GRACE_MS => self.blur_grace_ms = number(),
            KEY_SETTINGS_NAV_WIDTH => self.settings_nav_width = number(),
            KEY_SETTINGS_ADVANCED => self.settings_advanced = value == "on",
            KEY_SCROLLBARS => self.scrollbars_always = value == "always",
            KEY_SCROLLBAR_HIDE_MS => self.scrollbar_hide_ms = number(),
            KEY_MENUS_CLOSE_ON_BLUR => self.menus_close_on_blur = value == "on",
            _ => return Err(format!("unknown setting '{key}'")),
        }
        Ok(())
    }

    /// 키의 지금 값(파일에 적는 꼴). 모르는 키면 `None`.
    pub(crate) fn get(&self, key: &str) -> Option<String> {
        Some(match key {
            KEY_THEME => self.theme.code().to_owned(),
            KEY_LANG => self.lang.code().to_owned(),
            KEY_CONFIRM_MS => self.confirm_ms.to_string(),
            KEY_COPY_MS => self.copy_ms.to_string(),
            KEY_FLASH_HOLD_MS => self.flash_hold_ms.to_string(),
            KEY_FLASH_MS => self.flash_ms.to_string(),
            KEY_FLASH_SHAPE => self.flash_shape.code().to_owned(),
            KEY_DOCK_ICON => if self.dock_icon { "on" } else { "off" }.to_owned(),
            KEY_CLOSE_TO_TRAY => if self.close_to_tray { "on" } else { "off" }.to_owned(),
            KEY_TRANSPARENCY => self.transparency.to_string(),
            KEY_TRANSPARENCY_BLUR => self.transparency_blur.to_string(),
            KEY_DIALOG_KEEPS_ACTIVE => if self.dialog_keeps_active {
                "on"
            } else {
                "off"
            }
            .to_owned(),
            KEY_BLUR_GRACE_MS => self.blur_grace_ms.to_string(),
            KEY_SETTINGS_NAV_WIDTH => self.settings_nav_width.to_string(),
            KEY_SETTINGS_ADVANCED => if self.settings_advanced { "on" } else { "off" }.to_owned(),
            KEY_SCROLLBARS => if self.scrollbars_always {
                "always"
            } else {
                "auto"
            }
            .to_owned(),
            KEY_SCROLLBAR_HIDE_MS => self.scrollbar_hide_ms.to_string(),
            KEY_MENUS_CLOSE_ON_BLUR => if self.menus_close_on_blur {
                "on"
            } else {
                "off"
            }
            .to_owned(),
            _ => return None,
        })
    }

    /// 파일에 쓸 글 — 기본값과 다른 키만 적는다(형제 nexa-sql과 같다: 기본값이 바뀌는 판으로 올려도 사용자가
    /// 고르지 않은 값이 옛 기본값으로 굳지 않는다).
    pub(crate) fn serialize(&self) -> String {
        let changed: Vec<(&str, String)> = crate::registry::stored_entries()
            .filter_map(|e| Some((e.key, self.get(e.key)?)))
            .filter(|(key, value)| crate::registry::find(key).is_some_and(|e| e.default != value))
            .collect();
        let pairs: Vec<(&str, &str)> = changed.iter().map(|(k, v)| (*k, v.as_str())).collect();
        nexa_conf::serialize(&pairs, &self.unknown)
    }

    /// 파일에서 읽는다 — 없거나 읽을 수 없으면 기본값(창을 띄울 때 — 보여 주기만 한다).
    pub(crate) fn load(path: &Path) -> Self {
        Self::read(path).unwrap_or_else(|e| Self {
            problems: vec![format!("cannot read {}: {e}", path.display())],
            ..Self::default()
        })
    }

    /// 고쳐 쓰려고 읽는다 — 파일이 없으면 기본값이고, **있는데 읽지 못하면 오류**다(권한 · 깨진 글자).
    /// 그때 기본값으로 덮어쓰면 읽지 못한 설정을 지우게 된다.
    pub(crate) fn read(path: &Path) -> io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// 파일을 다시 읽어 `changes`만 고쳐 저장하고, 저장한 설정을 돌려준다 — 설정 화면과 `--set`의 한 길.
    /// 창이 떠 있는 동안 밖에서 바뀐 값(다른 키 · 새 판의 모르는 키)을 옛 값으로 덮지 않는다.
    pub(crate) fn update(path: &Path, changes: &[(&str, &str)]) -> Result<Self, String> {
        let mut prefs =
            Self::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        for (key, value) in changes {
            prefs.set(key, value)?;
        }
        prefs
            .save(path)
            .map_err(|e| format!("cannot save {}: {e}", path.display()))?;
        Ok(prefs)
    }

    /// 파일에 쓴다(임시 파일 → 이름 바꾸기 · 본인만 읽게). 폴더가 없으면 본인만 들어가는 폴더로 만든다.
    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            nlink_plat::platform::create_private_dir(dir)?;
        }
        nexa_conf::write_atomic(path, &self.serialize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 알림 색은 테마 바탕과 반대쪽이다(형제 nexa-sql · nexa-dir3의 역상 표면과 같은 값) — 어두운 테마에서 밝은 상자.
    #[test]
    fn the_notice_box_is_the_reverse_of_the_theme() {
        let lum = |c: nexa_ctl::Color| (c.0 & 0xFF) + ((c.0 >> 8) & 0xFF) + ((c.0 >> 16) & 0xFF);
        let (dark_bg, dark_fg) = snackbar_colors(true);
        let (light_bg, light_fg) = snackbar_colors(false);
        assert!(
            lum(dark_bg) > 600 && lum(dark_fg) < 150,
            "light box on a dark theme"
        );
        assert!(
            lum(light_bg) < 200 && lum(light_fg) > 700,
            "dark box on a light theme"
        );
        assert_eq!((dark_bg.0, light_bg.0), (0x00E8_EAED, 0x0032_3232));
    }

    #[test]
    fn an_update_rereads_the_file_and_never_overwrites_one_it_could_not_read() {
        let dir =
            std::env::temp_dir().join(format!("nlink-ui-prefs-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(FILE);
        // 파일이 없으면 기본값에서 시작한다.
        let first = Prefs::update(&path, &[(KEY_THEME, "dark")]).expect("first");
        assert_eq!(first.theme, ThemeMode::Dark);
        // 밖에서 바뀐 값과 모르는 키가 다음 저장에 남는다.
        std::fs::write(&path, "ui.theme=dark\nui.lang=ko\nui.future=1\n").expect("outside");
        let next = Prefs::update(&path, &[(KEY_CONFIRM_MS, "5000")]).expect("next");
        assert_eq!((next.lang, next.confirm_ms), (LangMode::Ko, 5000));
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(
            text.contains("ui.lang=ko") && text.contains("ui.future=1"),
            "{text}"
        );
        // 틀린 값이면 저장하지 않는다.
        assert!(Prefs::update(&path, &[(KEY_THEME, "pink")]).is_err());
        assert_eq!(std::fs::read_to_string(&path).expect("read"), text);
        // 있는데 읽지 못하면(깨진 글자) 덮어쓰지 않는다.
        std::fs::write(&path, [0xff_u8, 0xfe, b'\n']).expect("broken");
        let refused = Prefs::update(&path, &[(KEY_THEME, "light")]);
        assert!(refused.is_err_and(|e| e.contains("cannot read")));
        assert_eq!(std::fs::read(&path).expect("read"), [0xff_u8, 0xfe, b'\n']);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn defaults_and_a_round_trip() {
        let prefs = Prefs::default();
        assert_eq!(prefs.theme, ThemeMode::System);
        assert_eq!(prefs.lang, LangMode::System);
        assert_eq!(prefs.confirm_ms, 3000);
        let mut changed = prefs.clone();
        changed.set(KEY_THEME, "light").expect("theme");
        changed.set(KEY_LANG, " ko ").expect("lang");
        changed.set(KEY_CONFIRM_MS, "5000").expect("confirm");
        changed.set(KEY_DOCK_ICON, "off").expect("dock");
        assert_eq!(Prefs::parse(&changed.serialize()), changed);
        assert_ne!(changed, prefs);
        // 기본값과 같은 키는 적지 않는다 — 고른 것만 남는다.
        assert_eq!(prefs.serialize(), "_schema=1\n");
        let text = changed.serialize();
        assert_eq!(
            text,
            "_schema=1\nui.theme=light\nui.dock_icon=off\nui.lang=ko\nui.confirm_ms=5000\n"
        );
        // 기본값으로 되돌리면 그 줄이 사라진다.
        changed.set(KEY_THEME, "system").expect("back");
        assert!(!changed.serialize().contains("ui.theme"));
        // 항목 표의 기본값이 이 구조체의 기본값이다.
        for e in crate::registry::stored_entries() {
            assert_eq!(prefs.get(e.key).as_deref(), Some(e.default), "{}", e.key);
        }
    }

    #[test]
    fn bad_values_keep_the_default_and_unknown_keys_survive() {
        let prefs = Prefs::parse(
            "ui.theme=purple\nui.lang=xx\nui.confirm_ms=0\nui.later=kept\nnot a line\n",
        );
        assert_eq!(prefs.theme, ThemeMode::System);
        assert_eq!(prefs.lang, LangMode::System);
        assert_eq!(prefs.confirm_ms, CONFIRM_MS_DEFAULT);
        assert!(prefs.serialize().contains("ui.later=kept\n"));
        // 틀린 값의 줄은 되쓸 때 사라진다(기본값이라 적지 않는다).
        assert_eq!(prefs.serialize().matches("ui.theme=").count(), 0);
        // 틀린 값 셋은 알릴 것으로 남는다(모르는 키와 줄이 아닌 것은 아니다) · 파일에는 쓰이지 않는다.
        assert_eq!(prefs.problems.len(), 3, "{:?}", prefs.problems);
        assert!(prefs.problems[0].contains("ui.theme") && prefs.problems[0].contains("purple"));
        assert!(!prefs.serialize().contains("purple"));
        assert!(Prefs::parse("ui.theme=dark\nui.later=1\n")
            .problems
            .is_empty());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_reported_and_a_missing_one_is_not() {
        let dir = std::env::temp_dir().join(format!("nlink-ui-prefs-load-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(FILE);
        assert!(
            Prefs::load(&path).problems.is_empty(),
            "no file is the normal first run"
        );
        std::fs::write(&path, [0xff_u8, 0xfe]).expect("broken");
        let broken = Prefs::load(&path);
        assert_eq!(broken.theme, ThemeMode::System);
        assert!(
            broken.problems.iter().any(|p| p.contains("cannot read")),
            "{:?}",
            broken.problems
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 확인 대기 시간은 버튼이 두 번째 누름을 받을 수 있는 범위여야 한다.
    #[test]
    fn the_confirm_time_is_bounded() {
        let mut prefs = Prefs::default();
        for bad in ["0", "999", "30001", "-1", "3s", ""] {
            assert!(prefs.set(KEY_CONFIRM_MS, bad).is_err(), "{bad}");
        }
        for good in ["1000", "3000", "30000"] {
            prefs.set(KEY_CONFIRM_MS, good).expect(good);
        }
        assert!(prefs.set("tunnel.thing", "1").is_err());
    }

    #[test]
    fn saving_makes_the_folder_and_loading_reads_it_back() {
        let dir = std::env::temp_dir().join(format!("nlink-ui-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("home").join(FILE);
        assert_eq!(Prefs::load(&path), Prefs::default());
        let mut prefs = Prefs::default();
        prefs.set(KEY_THEME, "dark").expect("theme");
        prefs.save(&path).expect("save");
        assert_eq!(Prefs::load(&path), prefs);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
