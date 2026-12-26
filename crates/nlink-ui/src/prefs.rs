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

/// 확인 대기 시간의 범위(ms). 아래쪽은 버튼이 빠른 두 번 누름을 버리는 시간(350ms)보다 넉넉히 길어야 한다 —
/// 짧으면 두 번째 누름이 닿기 전에 물려 Stop · Revoke가 동작할 수 없다.
pub(crate) const CONFIRM_MS_MIN: u64 = 1000;
pub(crate) const CONFIRM_MS_MAX: u64 = 30_000;
/// 기본값(사용자 2026-12-27: 10초는 길다 · 3000ms).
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
    /// 이 판이 모르는 키 — 그대로 되쓴다.
    unknown: Vec<(String, String)>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeMode::default(),
            lang: LangMode::default(),
            confirm_ms: CONFIRM_MS_DEFAULT,
            unknown: Vec::new(),
        }
    }
}

impl Prefs {
    /// 파일의 글에서 읽는다. 실패하지 않는다 — 틀린 값은 기본값으로 두고 모르는 키는 간직한다.
    pub(crate) fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for (key, value) in nexa_conf::parse(text).pairs {
            if out.set(&key, &value).is_err() && !Self::knows(&key) {
                out.unknown.push((key, value));
            }
        }
        out
    }

    fn knows(key: &str) -> bool {
        matches!(key, KEY_THEME | KEY_LANG | KEY_CONFIRM_MS)
    }

    /// 키 하나를 정한다. 모르는 키나 틀린 값이면 까닭(영어 — 로그용)을 돌려준다.
    pub(crate) fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let value = value.trim();
        match key {
            KEY_THEME => {
                self.theme = ThemeMode::from_code(value)
                    .ok_or_else(|| format!("{key}: '{value}' is not system, light or dark"))?;
            }
            KEY_LANG => {
                self.lang = LangMode::from_code(value)
                    .ok_or_else(|| format!("{key}: '{value}' is not system, en or ko"))?;
            }
            KEY_CONFIRM_MS => {
                self.confirm_ms = value
                    .parse::<u64>()
                    .ok()
                    .filter(|ms| (CONFIRM_MS_MIN..=CONFIRM_MS_MAX).contains(ms))
                    .ok_or_else(|| {
                        format!(
                            "{key}: '{value}' is not a number from {CONFIRM_MS_MIN} to {CONFIRM_MS_MAX}"
                        )
                    })?;
            }
            _ => return Err(format!("unknown setting '{key}'")),
        }
        Ok(())
    }

    /// 파일에 쓸 글.
    pub(crate) fn serialize(&self) -> String {
        let confirm = self.confirm_ms.to_string();
        nexa_conf::serialize(
            &[
                (KEY_THEME, self.theme.code()),
                (KEY_LANG, self.lang.code()),
                (KEY_CONFIRM_MS, &confirm),
            ],
            &self.unknown,
        )
    }

    /// 파일에서 읽는다 — 없거나 읽을 수 없으면 기본값.
    pub(crate) fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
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
        assert_eq!(Prefs::parse(&changed.serialize()), changed);
        assert_ne!(changed, prefs);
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
        // 틀린 값의 줄은 되쓸 때 아는 키의 기본값 한 줄만 남는다(같은 키 두 줄 금지).
        assert_eq!(prefs.serialize().matches("ui.theme=").count(), 1);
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
