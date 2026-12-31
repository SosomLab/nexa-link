//! OS의 밝게/어둡게를 **외부 명령으로** 묻는다(macOS `defaults` · Linux `gsettings`) — 창이 스스로 알지 못할 때의 폴백.
//!
//! 형제 nexa-sql `crates/nexa-sql/src/theme.rs` · nexa-dir3 `crates/nexa-dir/src/theme.rs`의 macOS · Linux `imp`를
//! 옮겼다(같은 명령 · 같은 풀이). Windows는 명령이 아니라 레지스트리를 직접 읽는다 — 그 길은 형제 `nexa-ui`의
//! `nexa_sys::os_theme`에 있고 여기서는 `None`이다.
//!
//! 명령은 깔때기(`background_command`)로만 띄운다. 한 번에 수 ms~수십 ms가 걸리니 **화면 스레드에서 부르지 않는다**.
//! Linux에서 값이 바뀌는 것은 dconf 폴더([`dconf_dir`])를 지켜보다가 다시 물어 안다(`gsettings monitor`처럼 상주하는
//! 자식 프로세스를 두지 않는다 — 형제와 같은 까닭).

use std::path::{Path, PathBuf};

use crate::home::OsKind;

/// 물을 명령(프로그램, 인자) — 명령으로 묻지 않는 OS면 `None`.
pub fn query_command(os: OsKind) -> Option<(PathBuf, &'static [&'static str])> {
    match os {
        OsKind::Windows => None,
        OsKind::MacOs => Some((
            PathBuf::from("/usr/bin/defaults"),
            &["read", "-g", "AppleInterfaceStyle"],
        )),
        // 설치 자리가 배포판마다 달라 이름으로 찾는다(클립보드 도구와 같다).
        OsKind::Xdg => Some((
            PathBuf::from("gsettings"),
            &["get", "org.gnome.desktop.interface", "color-scheme"],
        )),
    }
}

/// 명령의 답을 푼다(순수): 어두우면 `Some(true)`, 밝으면 `Some(false)`, 알 수 없으면 `None`.
///
/// - macOS: 키가 없어 실패하면 밝게다(`AppleInterfaceStyle`은 어두울 때만 있다) · 있으면 값이 `Dark`인가.
/// - Linux: `prefer-dark`만 어둡게다. `prefer-light`와 `default`는 밝게 — GNOME은 밝은 쪽을 고르면 `default`를
///   적는다(설정 앱과 빠른 설정의 어두운 모드 스위치가 `default` ↔ `prefer-dark`를 오간다). 형제 nexa-sql · nexa-dir3은
///   `default`를 모름으로 두지만, 그러면 GNOME의 밝은 모드에서 창이 어둡게 남는다. 실패(GNOME이 아닌 데스크톱)만 모름.
pub fn parse(os: OsKind, success: bool, stdout: &str) -> Option<bool> {
    match os {
        OsKind::Windows => None,
        OsKind::MacOs => Some(success && stdout.trim() == "Dark"),
        OsKind::Xdg => {
            if !success {
                None
            } else if stdout.contains("prefer-dark") {
                Some(true)
            } else if stdout.contains("prefer-light") || stdout.contains("default") {
                Some(false)
            } else {
                None
            }
        }
    }
}

/// OS에 묻는다(자식 프로세스 하나 — 일꾼 스레드에서 부른다). 물을 길이 없거나 명령이 없으면 `None`.
pub fn prefers_dark(os: OsKind) -> Option<bool> {
    let (program, args) = query_command(os)?;
    let out = crate::platform::background_command(&program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    parse(
        os,
        out.status.success(),
        &String::from_utf8_lossy(&out.stdout),
    )
}

/// GNOME이 설정을 적는 폴더(`$XDG_CONFIG_HOME/dconf` · 없으면 `$HOME/.config/dconf`) — 그 안의 파일이 통째로 다시
/// 적히는 것이 "무언가 바뀌었다"는 신호다(순수 — 폴더가 실제로 있는지는 부르는 쪽이 본다). 빈 값은 없는 것으로 친다.
pub fn dconf_dir(config_home: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    let filled = |p: &&Path| !p.as_os_str().is_empty();
    let base = config_home
        .filter(filled)
        .map(Path::to_path_buf)
        .or_else(|| home.filter(filled).map(|h| h.join(".config")))?;
    Some(base.join("dconf"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_os_asks_with_the_command_its_siblings_use() {
        assert_eq!(
            query_command(OsKind::Windows),
            None,
            "the registry, not a command"
        );
        let (program, args) = query_command(OsKind::MacOs).expect("macOS");
        // 값을 바로 견준다 — `is_absolute()`는 Windows에서 드라이브 글자가 없는 경로를 절대 경로로 보지 않는다.
        assert_eq!(program, Path::new("/usr/bin/defaults"));
        assert_eq!(args, ["read", "-g", "AppleInterfaceStyle"]);
        let (program, args) = query_command(OsKind::Xdg).expect("Linux");
        assert_eq!(program, Path::new("gsettings"));
        assert_eq!(args, ["get", "org.gnome.desktop.interface", "color-scheme"]);
    }

    #[test]
    fn the_answer_is_read_the_way_each_os_writes_it() {
        // macOS: 값이 Dark면 어둡게 · 키가 없으면(실패) 밝게 · 다른 값도 밝게.
        assert_eq!(parse(OsKind::MacOs, true, "Dark\n"), Some(true));
        assert_eq!(parse(OsKind::MacOs, false, ""), Some(false));
        assert_eq!(parse(OsKind::MacOs, true, "Light\n"), Some(false));
        assert_eq!(parse(OsKind::MacOs, false, "Dark\n"), Some(false));
        // Linux: 따옴표가 붙어 나온다 · default는 밝게(GNOME의 밝은 모드) · 실패와 모르는 글은 모름.
        assert_eq!(parse(OsKind::Xdg, true, "'prefer-dark'\n"), Some(true));
        assert_eq!(parse(OsKind::Xdg, true, "'prefer-light'\n"), Some(false));
        assert_eq!(parse(OsKind::Xdg, true, "'default'\n"), Some(false));
        assert_eq!(parse(OsKind::Xdg, true, "'something-else'\n"), None);
        assert_eq!(parse(OsKind::Xdg, false, "'prefer-dark'\n"), None);
        assert_eq!(parse(OsKind::Windows, true, "Dark"), None);
    }

    #[test]
    fn the_dconf_folder_follows_the_xdg_rule() {
        let (xdg, home) = (Path::new("/x/cfg"), Path::new("/home/u"));
        assert_eq!(
            dconf_dir(Some(xdg), Some(home)),
            Some(PathBuf::from("/x/cfg/dconf"))
        );
        assert_eq!(
            dconf_dir(None, Some(home)),
            Some(PathBuf::from("/home/u/.config/dconf"))
        );
        // 빈 값은 없는 것이다.
        assert_eq!(
            dconf_dir(Some(Path::new("")), Some(home)),
            Some(PathBuf::from("/home/u/.config/dconf"))
        );
        assert_eq!(dconf_dir(None, None), None);
        assert_eq!(dconf_dir(Some(Path::new("")), Some(Path::new(""))), None);
    }
}
