//! 창의 설정 항목 — 설정 창의 카드 · 검색 · `--set`의 도움말 · 값 검증이 모두 이 표 하나에서 나온다
//! (형제 nexa-sql의 설정 레지스트리와 같은 생각: 항목 하나 = 줄 하나). 설정 파일(`ui.conf`)에 적히는 키와,
//! 파일이 아닌 곳(OS의 로그인 항목 · 시스템 서비스 · 터널의 `settings.conf`)을 보이는 항목이 함께 있다 —
//! 뒤의 것은 `stored`가 거짓이고 `--set`으로 바꾸지 않는다.

use crate::i18n::{t, Msg};

/// 설정 창 왼쪽의 분류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cat {
    General,
    Behavior,
    Startup,
    Network,
}

impl Cat {
    pub(crate) const ALL: [Self; 4] = [Self::General, Self::Behavior, Self::Startup, Self::Network];

    pub(crate) fn label(self) -> Msg {
        match self {
            Self::General => Msg::CatGeneral,
            Self::Behavior => Msg::CatBehavior,
            Self::Startup => Msg::CatStartup,
            Self::Network => Msg::CatNetwork,
        }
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
    Transparency,
    TransparencyBlur,
    DialogKeepsActive,
    BlurGraceMs,
    Scrollbars,
    ScrollbarHideMs,
    MenusCloseOnBlur,
    SettingsNavWidth,
    ConfirmMs,
    CopyMs,
    FlashHoldMs,
    FlashMs,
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
    }
}

/// 알림이 보이는 · 사라지는 시간의 범위(ms).
const FLASH: Kind = Kind::Int {
    min: 200,
    max: 10_000,
};

/// 창 투명도의 범위(% · 0 = 불투명 · 90을 넘으면 창이 거의 보이지 않아 되돌리기 어렵다 — 형제 저장소와 같다).
const TRANSPARENCY: Kind = Kind::Int { min: 0, max: 90 };

/// 모든 항목(설정 창에 보이는 차례).
pub(crate) const ENTRIES: &[Entry] = &[
    stored(
        Id::Lang,
        "ui.lang",
        Cat::General,
        (Msg::Language, Msg::LanguageDesc),
        Kind::Lang(&["system", "en", "ko"]),
        "system",
    ),
    stored(
        Id::Theme,
        "ui.theme",
        Cat::General,
        (Msg::Theme, Msg::ThemeDesc),
        Kind::Choice(&["system", "light", "dark"]),
        "system",
    ),
    Entry {
        macos_only: true,
        ..stored(
            Id::Dock,
            "ui.dock_icon",
            Cat::General,
            (Msg::DockIcon, Msg::DockIconDesc),
            Kind::Bool,
            "on",
        )
    },
    stored(
        Id::Transparency,
        "ui.transparency",
        Cat::General,
        (Msg::Transparency, Msg::TransparencyDesc),
        TRANSPARENCY,
        "5",
    ),
    stored(
        Id::TransparencyBlur,
        "ui.transparency_blur",
        Cat::General,
        (Msg::TransparencyBlur, Msg::TransparencyBlurDesc),
        TRANSPARENCY,
        "10",
    ),
    stored(
        Id::DialogKeepsActive,
        "ui.dialog_keeps_active",
        Cat::General,
        (Msg::DialogKeepsActive, Msg::DialogKeepsActiveDesc),
        Kind::Bool,
        "on",
    ),
    stored(
        Id::BlurGraceMs,
        "ui.blur_grace_ms",
        Cat::General,
        (Msg::BlurGraceMs, Msg::BlurGraceMsDesc),
        Kind::Int { min: 0, max: 2000 },
        "150",
    ),
    stored(
        Id::Scrollbars,
        "ui.scrollbars",
        Cat::General,
        (Msg::Scrollbars, Msg::ScrollbarsDesc),
        Kind::Choice(&["auto", "always"]),
        "auto",
    ),
    stored(
        Id::ScrollbarHideMs,
        "ui.scrollbar_hide_ms",
        Cat::General,
        (Msg::ScrollbarHideMs, Msg::ScrollbarHideMsDesc),
        Kind::Int {
            min: 500,
            max: 10_000,
        },
        "2000",
    ),
    stored(
        Id::MenusCloseOnBlur,
        "ui.menus_close_on_blur",
        Cat::General,
        (Msg::MenusCloseOnBlur, Msg::MenusCloseOnBlurDesc),
        Kind::Bool,
        "on",
    ),
    stored(
        Id::SettingsNavWidth,
        "ui.settings_nav_width",
        Cat::General,
        (Msg::SettingsNavWidth, Msg::SettingsNavWidthDesc),
        Kind::Int { min: 140, max: 600 },
        "190",
    ),
    stored(
        Id::ConfirmMs,
        "ui.confirm_ms",
        Cat::Behavior,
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
        Cat::Behavior,
        (Msg::CopyTime, Msg::CopyTimeDesc),
        Kind::Int {
            min: nexa_ctl::controls::COPY_FEEDBACK_MS_MIN,
            max: nexa_ctl::controls::COPY_FEEDBACK_MS_MAX,
        },
        "2000",
    ),
    stored(
        Id::FlashHoldMs,
        "ui.flash_hold_ms",
        Cat::Behavior,
        (Msg::FlashHold, Msg::FlashHoldDesc),
        FLASH,
        "1200",
    ),
    stored(
        Id::FlashMs,
        "ui.flash_ms",
        Cat::Behavior,
        (Msg::FlashFade, Msg::FlashFadeDesc),
        FLASH,
        "600",
    ),
    outside(
        Id::LoginWindow,
        "",
        Cat::Startup,
        (Msg::OpenWindowAtLogin, Msg::OpenWindowDesc),
        Kind::Bool,
    ),
    outside(
        Id::LoginAgent,
        "",
        Cat::Startup,
        (Msg::StartAgentAtLogin, Msg::StartAgentDesc),
        Kind::Bool,
    ),
    outside(
        Id::Service,
        "",
        Cat::Startup,
        (Msg::ServiceTitle, Msg::ServiceDesc),
        Kind::Info,
    ),
    outside(
        Id::Relay,
        "net.relay",
        Cat::Network,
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
    let long = format!("{} {}", t(entry.desc), t(entry.cat.label()));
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
}
