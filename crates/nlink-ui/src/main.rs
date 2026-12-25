//! `nexa-link-ui` — Nexa Link의 창(M8 첫 조각 · DR-8 · DR-9 · DR-18).
//!
//! 에이전트(`nexa-link expose`)의 **제어 통로로만** 동작한다: 터널 내부를 모르고, 명령줄 `status` ·
//! `allowed`가 보여 주는 것과 같은 정보를 창에 그린다. 창에만 있는 기능은 없다.
//!
//!   nexa-link-ui [--home <dir> | --system]     창을 띄운다
//!   nexa-link-ui --dump [--home <dir> | --system]   창 없이 같은 내용을 글로 찍고 끝난다(시험 · 스크립트용)
// Windows에서 까만 콘솔 창을 함께 띄우지 않는다(표준 출력을 다른 곳으로 돌리면 `--dump`는 그대로 찍힌다).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod model;
mod view;
mod window;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use nlink_plat::{home, platform};

const USAGE: &str = "usage: nexa-link-ui [--dump] [--home <dir> | --system]

  --dump         print what the window would show and exit (no window)
  --home <dir>   settings folder of the agent to watch
                 (default: NLINK_HOME, then a 'nexa-link-data' folder beside
                 this program, then the per-user folder)
  --system       watch the device-wide agent (the installed service)
";

/// 명령줄에서 읽은 것.
#[derive(Debug, Default, PartialEq, Eq)]
struct Args {
    dump: bool,
    home: Option<String>,
    system: bool,
}

fn parse(args: &[&str]) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match *arg {
            "--dump" => out.dump = true,
            "--system" => out.system = true,
            "--home" => {
                let dir = it.next().ok_or("--home needs a folder")?;
                out.home = Some((*dir).to_owned());
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    if out.system && out.home.is_some() {
        return Err("--home and --system cannot be used together".to_owned());
    }
    Ok(out)
}

/// 볼 에이전트의 홈 폴더 — 명령줄 `nexa-link`와 같은 차례로 정한다(같은 에이전트를 가리키게).
fn home_dir(args: &Args) -> Result<PathBuf, String> {
    let env = |name: &str| std::env::var(name).ok();
    if args.system {
        return home::system_home(env, platform::OS_KIND)
            .ok_or_else(|| "cannot find the device-wide settings folder (ProgramData)".to_owned());
    }
    let portable = platform::program_path()
        .ok()
        .and_then(|exe| home::portable_home(&exe, |dir| dir.is_dir()));
    home::resolve_home(args.home.as_deref(), env, portable, platform::OS_KIND).ok_or_else(|| {
        "cannot find a settings folder; pass --home <dir> or set NLINK_HOME".to_owned()
    })
}

/// 제어 통로에 물어 상태를 만든다.
fn load(home: &Path) -> model::Model {
    model::Model::load(home, |request| platform::control_ask(home, request))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if args.iter().any(|a| matches!(*a, "--help" | "-h")) {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let args = match parse(&args) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("nexa-link-ui: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let home = match home_dir(&args) {
        Ok(home) => home,
        Err(e) => {
            eprintln!("nexa-link-ui: {e}");
            return ExitCode::from(1);
        }
    };
    if args.dump {
        print!("{}", load(&home).dump());
        return ExitCode::SUCCESS;
    }
    match window::run(home) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nexa-link-ui: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_read_and_conflicts_refused() {
        assert_eq!(parse(&[]), Ok(Args::default()));
        assert_eq!(
            parse(&["--dump", "--home", "/x"]),
            Ok(Args {
                dump: true,
                home: Some("/x".to_owned()),
                system: false
            })
        );
        assert!(parse(&["--home"]).is_err());
        assert!(parse(&["--home", "/x", "--system"]).is_err());
        assert!(parse(&["--nope"]).is_err());
    }
}
