//! Nexa Link 에이전트 — wrapper(DR-8): core를 감싸 CLI · 백그라운드 서비스로 만든다.

mod audit_log;
mod cli;
mod hint;
mod links;
mod run;

use std::path::PathBuf;
use std::process::ExitCode;

use cli::Command;
use nlink_core::alias::PeerRef;
use nlink_plat::{autostart, home, platform};

fn home_dir(common: &cli::Common) -> Result<PathBuf, String> {
    home_dir_noted(common, true)
}

/// `note` = 포터블 폴더를 쓰게 되면 표준 오류로 한 줄 알린다. 실행 파일 옆 폴더는 스스로 알아채므로
/// (누가 심어 둔 폴더일 수도 있다) 어느 폴더를 쓰는지 보이게 한다 — `proxy`만 조용하다
/// (ssh가 접속할 때마다 그 줄을 화면에 내보낸다).
fn home_dir_noted(common: &cli::Common, note: bool) -> Result<PathBuf, String> {
    let env = |name: &str| std::env::var(name).ok();
    if common.system {
        // 명시한 --system은 NLINK_HOME을 이긴다(관리자 셸에 남은 환경 변수로 엉뚱한 폴더를 고치지 않게).
        return home::system_home(env, platform::OS_KIND)
            .ok_or_else(|| "cannot find the device-wide settings folder (ProgramData)".to_owned());
    }
    // 포터블: 실행 파일 옆에 표지 폴더가 있으면 그것이 홈이다. 연결을 푼 실제 경로로 찾는다 —
    // 설치본의 `/usr/local/bin` 연결이 놓인 폴더(일반 사용자의 폴더일 수 있다)를 보지 않게.
    // `--system`은 위에서 먼저 갈려 이 폴더를 보지 않는다.
    let portable = platform::program_path()
        .ok()
        .and_then(|exe| home::portable_home(&exe, |dir| dir.is_dir()));
    let dir = home::resolve_home(
        common.home.as_deref(),
        env,
        portable.clone(),
        platform::OS_KIND,
    )
    .ok_or_else(|| {
        "cannot find a settings folder; pass --home <dir> or set NLINK_HOME".to_owned()
    })?;
    if note && portable.as_deref() == Some(dir.as_path()) {
        eprintln!("nexa-link: using the portable folder {}", dir.display());
    }
    Ok(dir)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let command = match cli::parse(&args) {
        Ok(command) => command,
        Err(e) => {
            eprintln!("nexa-link: {e}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    let result = match command {
        Command::Version => {
            println!("nexa-link {}", nlink_core::VERSION);
            Ok(())
        }
        // 게이트의 스모크 단계가 부른다 — 실행 파일이 뜨고 core에 닿는지만 본다.
        Command::Smoke => {
            println!("smoke ok {}", nlink_core::VERSION);
            Ok(())
        }
        Command::Autostart {
            common,
            program,
            login,
        } => run::autostart(&common, program.as_deref(), login),
        Command::Verify { common, peer } => {
            home_dir(&common).and_then(|dir| run::verify(&dir, run::peer(&dir, &peer, true)?))
        }
        Command::Status(common) => home_dir(&common).and_then(|dir| run::status(&dir)),
        Command::Stop(common) => home_dir(&common).and_then(|dir| run::stop(&dir)),
        Command::Doctor(common) => home_dir(&common).and_then(|dir| run::doctor(&dir, &common)),
        Command::RelayId { common, peer } => match peer {
            // 전체 ID는 홈 폴더 없이도 된다(릴레이 서버에서 남의 ID를 옮겨 적을 때).
            Some(PeerRef::Id(id)) => run::relay_id(id),
            Some(peer) => {
                home_dir(&common).and_then(|dir| run::relay_id(run::peer(&dir, &peer, true)?))
            }
            None => home_dir(&common)
                .and_then(|dir| run::id_of(&dir))
                .and_then(run::relay_id),
        },
        Command::Config(common) => home_dir(&common).and_then(|dir| run::config(&dir, &common)),
        Command::ConfigSet { common, key, value } => {
            home_dir(&common).and_then(|dir| run::config_set(&dir, &key, &value))
        }
        Command::Allow {
            common,
            peer,
            services,
            for_secs,
        } => home_dir(&common)
            .and_then(|dir| run::allow(&dir, run::peer(&dir, &peer, true)?, &services, for_secs)),
        Command::Revoke {
            common,
            peer,
            services,
        } => home_dir(&common)
            .and_then(|dir| run::revoke(&dir, run::peer(&dir, &peer, true)?, &services)),
        Command::Allowed(common) => home_dir(&common).and_then(|dir| run::allowed(&dir)),
        Command::Alias { common, name, peer } => {
            home_dir(&common).and_then(|dir| run::alias(&dir, &name, &peer))
        }
        Command::Unalias { common, name } => {
            home_dir(&common).and_then(|dir| run::unalias(&dir, &name))
        }
        Command::Aliases(common) => home_dir(&common).and_then(|dir| run::aliases(&dir)),
        Command::Link {
            common,
            peer,
            service,
            port,
            addrs,
        } => home_dir(&common)
            .and_then(|dir| run::link(&dir, run::peer(&dir, &peer, true)?, service, port, addrs)),
        Command::Unlink {
            common,
            peer,
            service,
        } => home_dir(&common)
            .and_then(|dir| run::unlink(&dir, run::peer(&dir, &peer, true)?, service)),
        Command::Open {
            common,
            peer,
            service,
        } => home_dir(&common)
            .and_then(|dir| run::open(&dir, run::peer(&dir, &peer, true)?, service)),
        Command::SshConfig {
            common,
            peer,
            service,
            name,
            addrs,
        } => match peer {
            // 전체 ID는 홈 폴더 없이도 된다(앞 판과 같게 — 출력만 하는 명령이다).
            PeerRef::Id(id) => run::ssh_config(&common, id, service, name.as_deref(), &addrs),
            peer => home_dir(&common).and_then(|dir| {
                let id = run::peer(&dir, &peer, true)?;
                run::ssh_config(&common, id, service, name.as_deref(), &addrs)
            }),
        },
        Command::Id(common) => home_dir(&common).and_then(|dir| run::id(&dir)),
        Command::Expose {
            common,
            background: true,
            ..
        } => home_dir(&common).and_then(|dir| run::expose_background(&dir, &args)),
        Command::Expose {
            common,
            allow,
            background: false,
        } => home_dir(&common).and_then(|dir| run::expose(&dir, &common, allow)),
        Command::Connect {
            common,
            peer,
            service,
            port,
            addrs,
            rdp_file,
        } => home_dir(&common).and_then(|dir| {
            run::connect(
                &dir,
                &common,
                run::peer(&dir, &peer, true)?,
                service,
                port,
                addrs,
                rdp_file.as_deref(),
            )
        }),
        Command::Proxy {
            common,
            peer,
            service,
            addrs,
        } => home_dir_noted(&common, false).and_then(|dir| {
            run::proxy(
                &dir,
                &common,
                run::peer(&dir, &peer, false)?,
                service,
                addrs,
            )
        }),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nexa-link: {e}");
            ExitCode::from(1)
        }
    }
}
