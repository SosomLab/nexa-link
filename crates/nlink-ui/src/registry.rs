//! 창의 설정 항목 — 설정 창의 카드 · 검색 · `--set`의 도움말 · 값 검증이 모두 이 표 하나에서 나온다
//! (형제 nexa-sql의 설정 레지스트리와 같은 생각: 항목 하나 = 줄 하나). 설정 파일(`ui.conf`)에 적히는 키와,
//! 파일이 아닌 곳(OS의 로그인 항목 · 시스템 서비스 · 터널의 `settings.conf`)을 보이는 항목이 함께 있다 —
//! 뒤의 것은 `stored`가 거짓이고 `--set`으로 바꾸지 않는다.

use crate::i18n::{t, Msg};

/// 설정 창 왼쪽 나무의 큰 분류(형제 nexa-dir3의 설정 창과 같은 짜임: 큰 분류 아래에 작은 분류).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    General,
    Behavior,
    Startup,
    Network,
}

/// 작은 분류 — 항목은 여기에 속한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cat {
    Appearance,
    Language,
    Confirmation,
    Notices,
    Scrolling,
    Login,
    Relay,
}

/// 나무의 차례 — 큰 분류와 그 아래 작은 분류들.
pub(crate) const TREE: &[(Group, &[Cat])] = &[
    (Group::General, &[Cat::Appearance, Cat::Language]),
    (
        Group::Behavior,
        &[Cat::Confirmation, Cat::Notices, Cat::Scrolling],
    ),
    (Group::Startup, &[Cat::Login]),
    (Group::Network, &[Cat::Relay]),
];

impl Group {
    pub(crate) fn label(self) -> Msg {
        match self {
            Self::General => Msg::CatGeneral,
            Self::Behavior => Msg::CatBehavior,
            Self::Startup => Msg::CatStartup,
            Self::Network => Msg::CatNetwork,
        }
    }
}

impl Cat {
    pub(crate) fn label(self) -> Msg {
        match self {
            Self::Appearance => Msg::CatAppearance,
            Self::Language => Msg::Language,
            Self::Confirmation => Msg::CatConfirmation,
            Self::Notices => Msg::CatNotices,
            Self::Scrolling => Msg::CatScrolling,
            Self::Login => Msg::CatLogin,
            Self::Relay => Msg::CatRelay,
        }
    }

    /// 이 작은 분류가 든 큰 분류.
    pub(crate) fn group(self) -> Group {
        TREE.iter()
            .find(|(_, cats)| cats.contains(&self))
            .map_or(Group::General, |(group, _)| *group)
    }
}

/// 항목의 종류 — 어떤 컨트롤로 보이고 어떤 값을 받는가.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// 정해진 값 가운데 하나(첫 값 = OS를 따름).
    Choice(&'static [&'static str]),
    /// 언어 — `Choice`와 같되 고를 것의 이름이 그 언어 자신의 말이다.
    Lang(&'static [&'static str]),
    /// 범위가 있는 정수(ms).
    Int { min: u64, max: u64 },
    /// 켬 · 끔(`on` · `off`).
    Bool,
    /// 릴레이 서버 고르기(터널의 설정 — `nexa-link config --set`을 거친다).
    Relay,
    /// 보여 주기만 한다.
    Info,
}

/// 항목을 가리키는 이름(키가 없는 항목도 있다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Id {
    Lang,
    Theme,
    Dock,
    CloseToTray,
    Transparency,
    TransparencyBlur,
    DialogKeepsActive,
    BlurGraceMs,
    Scrollbars,
    ScrollbarHideMs,
    MenusCloseOnBlur,
    SettingsNavWidth,
    SettingsAdvanced,
    ConfirmMs,
    CopyMs,
    FlashHoldMs,
    FlashMs,
    FlashShape,
    LoginWindow,
    LoginAgent,
    Service,
    Relay,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry {
    pub(crate) id: Id,
    /// 카드에 보이는 키(없으면 빈 글 — 설정 파일의 키가 아닌 항목).
    pub(crate) key: &'static str,
    pub(crate) cat: Cat,
    pub(crate) label: Msg,
    pub(crate) desc: Msg,
    pub(crate) kind: Kind,
    /// 기본값(파일에 적는 꼴 · `stored`가 아니면 빈 글).
    pub(crate) default: &'static str,
    /// `ui.conf`에 적히는 키인가(`--set`으로 바꿀 수 있는가).
    pub(crate) stored: bool,
    /// macOS에서만 보이는 항목인가.
    pub(crate) macos_only: bool,
    /// 고급 항목인가 — 설정 창의 Advanced 스위치가 꺼져 있으면 카드가 숨는다(값은 그대로 쓰인다).
    pub(crate) advanced: bool,
    /// 카드가 없는 항목인가 — 창이 스스로 적는 상태(설정 창의 스위치 등). 검색에도 나오지 않는다.
    pub(crate) internal: bool,
}

/// 고급 항목으로 표시한다.
const fn advanced(entry: Entry) -> Entry {
    Entry {
        advanced: true,
        ..entry
    }
}

const fn stored(
    id: Id,
    key: &'static str,
    cat: Cat,
    (label, desc): (Msg, Msg),
    kind: Kind,
    default: &'static str,
) -> Entry {
    Entry {
        id,
        key,
        cat,
        label,
        desc,
        kind,
        default,
        stored: true,
        macos_only: false,
        advanced: false,
        internal: false,
    }
}

const fn outside(
    id: Id,
    key: &'static str,
    cat: Cat,
    (label, desc): (Msg, Msg),
    kind: Kind,
) -> Entry {
    Entry {
        id,
        key,
        cat,
        label,
        desc,
        kind,
        default: "",
        stored: false,
        macos_only: false,
        advanced: false,
        internal: false,
    }
}

/// 알림이 머무는 시간 · 사라지는 시간의 범위(ms) — 형제 nexa-sql · nexa-dir3의 `ui.flash_hold_ms` · `ui.flash_ms`와
/// 같다(머무는 시간 0 = 뜨자마자 사라지기 시작한다).
const FLASH_HOLD: Kind = Kind::Int {
    min: 0,
    max: 30_000,
};
const FLASH_FADE: Kind = Kind::Int {
    min: 200,
    max: 30_000,
};

/// 창 투명도의 범위(% · 0 = 불투명 · 90을 넘으면 창이 거의 보이지 않아 되돌리기 어렵다 — 형제 저장소와 같다).
const TRANSPARENCY: Kind = Kind::Int { min: 0, max: 90 };

/// 모든 항목(설정 창에 보이는 차례 — 나무의 차례와 같다: 큰 분류를 고르면 그 아래 작은 분류의 카드가 이 차례로 나온다).
pub(crate) const ENTRIES: &[Entry] = &[
    stored(
        Id::Theme,
        "ui.theme",
        Cat::Appearance,
        (Msg::Theme, Msg::ThemeDesc),
        Kind::Choice(&["system", "light", "dark"]),
        "system",
    ),
    Entry {
        macos_only: true,
        ..stored(
            Id::Dock,
            "ui.dock_icon",
            Cat::Appearance,
            (Msg::DockIcon, Msg::DockIconDesc),
            Kind::Bool,
            "on",
        )
    },
    // 형제 nexa-clip · nexa-beep의 `ui.close_to_tray`와 같은 키(기본값은 nexa-clip과 같은 켬 — 사용자 확정 2026-12-31).
    stored(
        Id::CloseToTray,
        "ui.close_to_tray",
        Cat::Appearance,
        (Msg::CloseToTray, Msg::CloseToTrayDesc),
        Kind::Bool,
        "on",
    ),
    stored(
        Id::Transparency,
        "ui.transparency",
        Cat::Appearance,
        (Msg::Transparency, Msg::TransparencyDesc),
        TRANSPARENCY,
        "5",
    ),
    stored(
        Id::TransparencyBlur,
        "ui.transparency_blur",
        Cat::Appearance,
        (Msg::TransparencyBlur, Msg::TransparencyBlurDesc),
        TRANSPARENCY,
        "10",
    ),
    advanced(stored(
        Id::DialogKeepsActive,
        "ui.dialog_keeps_active",
        Cat::Appearance,
        (Msg::DialogKeepsActive, Msg::DialogKeepsActiveDesc),
        Kind::Bool,
        "on",
    )),
    advanced(stored(
        Id::BlurGraceMs,
        "ui.blur_grace_ms",
        Cat::Appearance,
        (Msg::BlurGraceMs, Msg::BlurGraceMsDesc),
        Kind::Int { min: 0, max: 2000 },
        "150",
    )),
    advanced(stored(
        Id::SettingsNavWidth,
        "ui.settings_nav_width",
        Cat::Appearance,
        (Msg::SettingsNavWidth, Msg::SettingsNavWidthDesc),
        Kind::Int { min: 140, max: 600 },
        "190",
    )),
    Entry {
        internal: true,
        ..stored(
            Id::SettingsAdvanced,
            "ui.settings_advanced",
            Cat::Appearance,
            (Msg::AdvancedSwitch, Msg::AdvancedSwitchDesc),
            Kind::Bool,
            "off",
        )
    },
    stored(
        Id::Lang,
        "ui.lang",
        Cat::Language,
        (Msg::Language, Msg::LanguageDesc),
        Kind::Lang(&["system", "en", "ko"]),
        "system",
    ),
    stored(
        Id::ConfirmMs,
        "ui.confirm_ms",
        Cat::Confirmation,
        (Msg::ConfirmTime, Msg::ConfirmDesc),
        // 아래쪽은 버튼이 빠른 두 번 누름을 버리는 시간(350ms)보다 넉넉히 길어야 한다 — 짧으면 두 번째 누름이
        // 닿기 전에 물려 Stop · Revoke가 동작할 수 없다.
        Kind::Int {
            min: 1000,
            max: 30_000,
        },
        "3000",
    ),
    stored(
        Id::CopyMs,
        "ui.copy_feedback_ms",
        Cat::Notices,
        (Msg::CopyTime, Msg::CopyTimeDesc),
        Kind::Int {
            min: nexa_ctl::controls::COPY_FEEDBACK_MS_MIN,
            max: nexa_ctl::controls::COPY_FEEDBACK_MS_MAX,
        },
        "2000",
    ),
    advanced(stored(
        Id::FlashHoldMs,
        "ui.flash_hold_ms",
        Cat::Notices,
        (Msg::FlashHold, Msg::FlashHoldDesc),
        FLASH_HOLD,
        "2000",
    )),
    advanced(stored(
        Id::FlashMs,
        "ui.flash_ms",
        Cat::Notices,
        (Msg::FlashFade, Msg::FlashFadeDesc),
        FLASH_FADE,
        "3000",
    )),
    stored(
        Id::FlashShape,
        "ui.flash_shape",
        Cat::Notices,
        (Msg::FlashShape, Msg::FlashShapeDesc),
        // 차례 = 형제와 같다.
        Kind::Choice(&["rect", "rounded", "none"]),
        "rounded",
    ),
    stored(
        Id::Scrollbars,
        "ui.scrollbars",
        Cat::Scrolling,
        (Msg::Scrollbars, Msg::ScrollbarsDesc),
        Kind::Choice(&["auto", "always"]),
        "auto",
    ),
    advanced(stored(
        Id::ScrollbarHideMs,
        "ui.scrollbar_hide_ms",
        Cat::Scrolling,
        (Msg::ScrollbarHideMs, Msg::ScrollbarHideMsDesc),
        Kind::Int {
            min: 500,
            max: 10_000,
        },
        "2000",
    )),
    advanced(stored(
        Id::MenusCloseOnBlur,
        "ui.menus_close_on_blur",
        Cat::Scrolling,
        (Msg::MenusCloseOnBlur, Msg::MenusCloseOnBlurDesc),
        Kind::Bool,
        "on",
    )),
    outside(
        Id::LoginWindow,
        "",
        Cat::Login,
        (Msg::OpenWindowAtLogin, Msg::OpenWindowDesc),
        Kind::Bool,
    ),
    outside(
        Id::LoginAgent,
        "",
        Cat::Login,
        (Msg::StartAgentAtLogin, Msg::StartAgentDesc),
        Kind::Bool,
    ),
    outside(
        Id::Service,
        "",
        Cat::Login,
        (Msg::ServiceTitle, Msg::ServiceDesc),
        Kind::Info,
    ),
    outside(
        Id::Relay,
        "net.relay",
        Cat::Relay,
        (Msg::RelayServer, Msg::RelayServerDesc),
        Kind::Relay,
    ),
];

/// `ui.conf`에 적히는 항목들.
pub(crate) fn stored_entries() -> impl Iterator<Item = &'static Entry> {
    ENTRIES.iter().filter(|e| e.stored)
}

/// 키로 `ui.conf`의 항목을 찾는다.
pub(crate) fn find(key: &str) -> Option<&'static Entry> {
    stored_entries().find(|e| e.key == key)
}

#[cfg(test)]
pub(crate) fn by_id(id: Id) -> &'static Entry {
    ENTRIES
        .iter()
        .find(|e| e.id == id)
        .expect("every id has an entry")
}

/// 값이 그 키에 맞는지 본다. 모르는 키나 틀린 값이면 까닭(영어 — 로그와 `--set`의 답).
pub(crate) fn check(key: &str, value: &str) -> Result<(), String> {
    let entry = find(key).ok_or_else(|| format!("unknown setting '{key}'"))?;
    let ok = match entry.kind {
        Kind::Choice(codes) | Kind::Lang(codes) => codes.contains(&value),
        Kind::Int { min, max } => value.parse::<u64>().is_ok_and(|n| (min..=max).contains(&n)),
        Kind::Bool => matches!(value, "on" | "off"),
        Kind::Relay | Kind::Info => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{key}: '{value}' is not {}", accepts(entry)))
    }
}

/// 그 항목이 받는 값을 말로(영어 · 도움말과 오류에 쓴다).
pub(crate) fn accepts(entry: &Entry) -> String {
    match entry.kind {
        Kind::Choice(codes) | Kind::Lang(codes) => match codes.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            _ => codes.join(""),
        },
        Kind::Int { min, max } => format!("a number from {min} to {max}"),
        Kind::Bool => "on or off".to_owned(),
        Kind::Relay | Kind::Info => String::new(),
    }
}

/// `--set`의 도움말에 넣을 줄들 — 키마다 받는 값과 기본값.
pub(crate) fn set_help() -> String {
    stored_entries()
        .map(|e| {
            format!(
                "                   {} = {} (default {})\n",
                e.key,
                accepts(e),
                e.default
            )
        })
        .collect()
}

/// 검색어가 그 항목에 맞는가(지금 언어의 글로 — 키 · 이름 / 설명 · 분류 이름).
pub(crate) fn hit(entry: &Entry, query: &str) -> bool {
    let short = format!("{} {}", entry.key, t(entry.label));
    let long = format!(
        "{} {} {}",
        t(entry.desc),
        t(entry.cat.group().label()),
        t(entry.cat.label())
    );
    nexa_ctl::controls::query_hit(query, &short, &long)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stored_key_is_unique_and_takes_its_own_default() {
        let mut seen = Vec::new();
        for e in stored_entries() {
            assert!(e.key.starts_with("ui."), "{}", e.key);
            assert!(!seen.contains(&e.key), "{} twice", e.key);
            seen.push(e.key);
            assert_eq!(check(e.key, e.default), Ok(()), "{}", e.key);
        }
        // 파일의 키가 아닌 항목은 `--set`으로 바꾸지 않는다(터널의 키는 `nexa-link config --set`의 몫).
        assert!(check("net.relay", "https://relay.example").is_err());
        assert!(check("ui.nothing", "1").is_err());
        for e in ENTRIES {
            assert_eq!(by_id(e.id).key, e.key);
        }
    }

    #[test]
    fn values_are_checked_by_kind_and_the_reason_names_what_is_taken() {
        assert_eq!(check("ui.theme", "dark"), Ok(()));
        let why = check("ui.theme", "pink").expect_err("pink");
        assert!(why.contains("system, light or dark"), "{why}");
        for bad in ["0", "999", "30001", "-1", "3s", ""] {
            let why = check("ui.confirm_ms", bad).expect_err(bad);
            assert!(why.contains("from 1000 to 30000"), "{why}");
        }
        assert_eq!(check("ui.confirm_ms", "1000"), Ok(()));
        // 알림의 시간 범위와 모양은 형제 nexa-sql · nexa-dir3와 같다: 머무는 시간 0~30000 · 사라지는 시간 200~30000.
        for ok in ["0", "1200", "30000"] {
            assert_eq!(check("ui.flash_hold_ms", ok), Ok(()), "{ok}");
        }
        assert!(check("ui.flash_hold_ms", "30001").is_err());
        for ok in ["200", "30000"] {
            assert_eq!(check("ui.flash_ms", ok), Ok(()), "{ok}");
        }
        for bad in ["0", "199", "30001"] {
            assert!(check("ui.flash_ms", bad).is_err(), "{bad}");
        }
        for ok in ["rect", "rounded", "none"] {
            assert_eq!(check("ui.flash_shape", ok), Ok(()), "{ok}");
        }
        assert!(check("ui.flash_shape", "round").is_err());
        let shape = find("ui.flash_shape").expect("entry");
        assert!(shape.stored && !shape.advanced && shape.default == "rounded");
        assert_eq!(check("ui.dock_icon", "off"), Ok(()));
        assert!(check("ui.dock_icon", "no").is_err());
    }

    #[test]
    fn the_help_names_every_stored_key_and_search_reads_key_name_and_category() {
        let help = set_help();
        for e in stored_entries() {
            assert!(help.contains(e.key), "{}", e.key);
        }
        assert!(!help.contains("net.relay"));
        let confirm = by_id(Id::ConfirmMs);
        assert!(hit(confirm, "confirm_ms"));
        assert!(hit(confirm, "behavior stop"), "category + label words");
        assert!(!hit(confirm, "relay"));
        assert!(hit(by_id(Id::Relay), "net.relay"));
        assert!(hit(by_id(Id::Relay), "network"));
    }

    #[test]
    fn every_entry_sits_in_the_tree_and_advanced_ones_are_stored_settings() {
        for e in ENTRIES {
            assert!(
                TREE.iter().any(|(_, cats)| cats.contains(&e.cat)),
                "{:?}",
                e.id
            );
            // 고급 · 카드 없는 항목은 파일의 설정이다(숨겨도 `--set`으로 바꿀 수 있어야 한다).
            assert!(!(e.advanced || e.internal) || e.stored, "{:?}", e.id);
        }
        // 작은 분류는 한 큰 분류에만 든다.
        for (group, cats) in TREE {
            for cat in *cats {
                assert_eq!(cat.group(), *group);
                assert_eq!(TREE.iter().filter(|(_, c)| c.contains(cat)).count(), 1);
            }
        }
        let advanced: Vec<&str> = ENTRIES
            .iter()
            .filter(|e| e.advanced)
            .map(|e| e.key)
            .collect();
        assert_eq!(
            advanced,
            [
                "ui.dialog_keeps_active",
                "ui.blur_grace_ms",
                "ui.settings_nav_width",
                "ui.flash_hold_ms",
                "ui.flash_ms",
                "ui.scrollbar_hide_ms",
                "ui.menus_close_on_blur",
            ]
        );
    }
}
