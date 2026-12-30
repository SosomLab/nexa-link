//! 클립보드에 글을 올리고 읽는다 — 창의 복사 버튼(기기 ID · 설정 키)과 설정 창 글 상자의 붙여넣기가 쓴다.
//!
//! OS 호출(`unsafe`) 없이 OS가 주는 도구에 글을 흘려 넣는다(DR-17의 `unsafe` 예외를 늘리지 않으려고):
//! macOS `pbcopy` · Windows `clip.exe` · Linux `wl-copy` → `xclip` → `xsel`. 띄우는 길은 깔때기
//! [`crate::platform::background_command`] 하나다(Windows에서 까만 창이 뜨지 않는다).
//!
//! **ASCII 글만 받는다.** `clip.exe`는 들어온 바이트를 콘솔 코드 페이지로 읽어서 그 밖의 글자가 깨진다 —
//! 깨진 글을 올리느니 거절한다. 지금 복사하는 것(기기 ID와 그 앞부분)은 모두 ASCII다.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// 올릴 수 있는 글의 상한(바이트) — 기기 ID는 100바이트 안쪽이다. 도구에 큰 글을 흘려 넣다 막히지 않게 한다.
const MAX_BYTES: usize = 4096;

/// 이 OS에서 차례로 해 볼 도구와 인자.
fn tools() -> Vec<(PathBuf, &'static [&'static str])> {
    if cfg!(target_os = "macos") {
        vec![(PathBuf::from("/usr/bin/pbcopy"), &[])]
    } else if cfg!(windows) {
        // 이름만으로 부르지 않는다(프로그램이 든 폴더의 `clip.exe`가 먼저 잡히지 않게 — `login.rs`의 `reg.exe`와 같다).
        let system = std::env::var_os("SystemRoot")
            .filter(|root| !root.is_empty())
            .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        vec![(system.join("System32").join("clip.exe"), &[])]
    } else {
        let mut out: Vec<(PathBuf, &'static [&'static str])> = Vec::new();
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
            out.push((PathBuf::from("wl-copy"), &[]));
        }
        out.push((PathBuf::from("xclip"), &["-selection", "clipboard"]));
        out.push((PathBuf::from("xsel"), &["--clipboard", "--input"]));
        out
    }
}

/// 받을 수 있는 글인가(비어 있지 않은 ASCII · 제어 글자 없음 · 상한 안). `lines`면 줄바꿈(`\n`)은 받는다.
fn acceptable(text: &str, lines: bool) -> Result<(), &'static str> {
    if text.is_empty() {
        Err("nothing to copy")
    } else if text.len() > MAX_BYTES {
        Err("too long to copy")
    } else if !text
        .bytes()
        .all(|b| b.is_ascii_graphic() || b == b' ' || (lines && b == b'\n'))
    {
        Err("only plain ASCII text can be copied")
    } else {
        Ok(())
    }
}

fn feed(program: &Path, args: &[&str], text: &str) -> io::Result<()> {
    let mut child = crate::platform::background_command(program)
        .args(args)
        .stdin(Stdio::piped())
        .spawn()?;
    let fed = child
        .stdin
        .take()
        .map_or(Ok(()), |mut stdin| stdin.write_all(text.as_bytes()));
    // 입력을 닫은 뒤 기다린다(`xclip`은 스스로 뒤로 물러나고 부모는 곧 끝난다).
    let status = child.wait()?;
    fed?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{} ended with {status}",
            program.display()
        )))
    }
}

/// 글을 클립보드에 올린다. 실패 = 받을 수 없는 글이거나, 쓸 도구가 없거나(Linux), 도구가 실패했다.
pub fn set_text(text: &str) -> io::Result<()> {
    set(text, false)
}

/// 여러 줄의 글을 클립보드에 올린다 — [`set_text`]와 같되 줄바꿈(`\n`)을 받는다(그 밖의 제어 글자와 ASCII 밖의
/// 글자는 여전히 거절한다).
pub fn set_lines(text: &str) -> io::Result<()> {
    set(text, true)
}

fn set(text: &str, lines: bool) -> io::Result<()> {
    acceptable(text, lines).map_err(|why| io::Error::new(io::ErrorKind::InvalidInput, why))?;
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no clipboard tool");
    for (program, args) in tools() {
        match feed(&program, args, text) {
            Ok(()) => return Ok(()),
            Err(e) => last = e,
        }
    }
    if cfg!(all(unix, not(target_os = "macos"))) {
        return Err(io::Error::new(
            last.kind(),
            format!("install wl-clipboard, xclip or xsel to copy ({last})"),
        ));
    }
    Err(last)
}

/// 클립보드를 읽을 도구와 인자(이 OS에서 차례로 해 본다).
fn readers() -> Vec<(PathBuf, &'static [&'static str])> {
    if cfg!(target_os = "macos") {
        vec![(PathBuf::from("/usr/bin/pbpaste"), &[])]
    } else if cfg!(windows) {
        // 이름만으로 부르지 않는다(위 `tools`와 같은 까닭).
        let system = std::env::var_os("SystemRoot")
            .filter(|root| !root.is_empty())
            .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        vec![(
            system
                .join("System32")
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("powershell.exe"),
            &["-NoProfile", "-NonInteractive", "-Command", "Get-Clipboard"],
        )]
    } else {
        let mut out: Vec<(PathBuf, &'static [&'static str])> = Vec::new();
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
            out.push((PathBuf::from("wl-paste"), &["--no-newline"]));
        }
        out.push((PathBuf::from("xclip"), &["-selection", "clipboard", "-o"]));
        out.push((PathBuf::from("xsel"), &["--clipboard", "--output"]));
        out
    }
}

/// 도구가 내놓은 글에서 붙여 넣을 것을 고른다(순수): 첫 줄만 · 제어 글자는 버린다 · 상한까지. `ascii_only`
/// (Windows — 도구가 콘솔 코드 페이지로 내놓아 그 밖의 글자는 깨져 있다)면 ASCII만 남긴다.
fn pasted(raw: &[u8], ascii_only: bool) -> String {
    let text = String::from_utf8_lossy(&raw[..raw.len().min(MAX_BYTES)]);
    text.lines()
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control() && *c != char::REPLACEMENT_CHARACTER)
        .filter(|c| !ascii_only || c.is_ascii())
        .collect()
}

/// 클립보드의 글을 읽는다(한 줄 — 창의 글 상자에 붙여 넣을 것). 사용자가 붙여넣기를 눌렀을 때만 부른다.
/// 실패 = 쓸 도구가 없거나(Linux) 도구가 실패했다. 글이 아닌 것이 올라 있으면 빈 글이다.
pub fn get_text() -> io::Result<String> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no clipboard tool");
    for (program, args) in readers() {
        let out = crate::platform::background_command(&program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output();
        match out {
            Ok(out) if out.status.success() => return Ok(pasted(&out.stdout, cfg!(windows))),
            Ok(out) => {
                last = io::Error::other(format!("{} ended with {}", program.display(), out.status));
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_short_plain_ascii_is_taken() {
        assert!(acceptable("nlab3cde", false).is_ok());
        assert!(acceptable("", false).is_err());
        assert!(
            acceptable("한글", false).is_err(),
            "clip.exe would garble it"
        );
        assert!(acceptable("a\nb", false).is_err());
        assert!(acceptable(&"a".repeat(MAX_BYTES + 1), false).is_err());
        // 여러 줄로 올릴 때는 줄바꿈만 더 받는다(다른 제어 글자 · ASCII 밖의 글자는 그대로 거절).
        assert!(acceptable("# a > b\nk=v\n", true).is_ok());
        assert!(acceptable("a\tb", true).is_err() && acceptable("a\r\nb", true).is_err());
        assert!(acceptable("한글\n", true).is_err() && acceptable("", true).is_err());
        assert_eq!(
            set_lines("a\u{1}\n").map_err(|e| e.kind()),
            Err(io::ErrorKind::InvalidInput)
        );
        // 받을 수 없는 글은 도구를 띄우기 전에 거절된다(시험이 사용자의 클립보드를 건드리지 않는다).
        assert_eq!(
            set_text("\u{1}").map_err(|e| e.kind()),
            Err(io::ErrorKind::InvalidInput)
        );
    }

    #[test]
    fn every_os_has_a_tool_and_windows_names_it_by_its_full_path() {
        // 시험은 도구를 띄우지 않는다(사용자의 클립보드를 읽지도 쓰지도 않는다) — 무엇을 띄울지만 본다.
        for tools in [tools(), readers()] {
            assert!(!tools.is_empty());
            if cfg!(any(windows, target_os = "macos")) {
                assert!(tools.iter().all(|(p, _)| p.is_absolute()));
            }
        }
    }

    #[test]
    fn what_is_pasted_is_one_clean_line() {
        assert_eq!(pasted(b"relay.example\r\n", false), "relay.example");
        assert_eq!(pasted(b"first\nsecond\n", false), "first");
        assert_eq!(pasted(b"a\tb\x01c", false), "abc");
        assert_eq!(pasted("확인 a".as_bytes(), false), "확인 a");
        assert_eq!(
            pasted("확인 a".as_bytes(), true),
            " a",
            "Windows: ASCII only"
        );
        assert_eq!(
            pasted(&[0xff, b'a'], false),
            "a",
            "broken bytes are dropped"
        );
        assert_eq!(pasted(&vec![b'a'; MAX_BYTES + 10], false).len(), MAX_BYTES);
        assert_eq!(pasted(b"", false), "");
    }
}
