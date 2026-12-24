//! Nexa Link 에이전트 — wrapper(DR-8): core를 감싸 CLI · 백그라운드 서비스로 만든다.

mod audit_log;
mod cli;
mod hint;
mod run;

use std::path::PathBuf;
use std::process::ExitCode;

use cli::Command;
use nlink_plat::{autostart, home, platform};

fn home_dir(common: &cli::Common) -> Result<PathBuf, String> {
    let env = |name: &str| std::env::var(name).ok();
    if common.system {
        // 명시한 --system은 NLINK_HOME을 이긴다(관리자 셸에 남은 환경 변수로 엉뚱한 폴더를 고치지 않게).
        return home::system_home(env, platform::OS_KIND)
            .ok_or_else(|| "cannot find the device-wide settings folder (ProgramData)".to_owned());
    }
    home::resolve_home(common.home.as_deref(), env, platform::OS_KIND).ok_or_else(|| {
        "cannot find a settings folder; pass --home <dir> or set NLINK_HOME".to_owned()
    })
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
        Command::Autostart { common, program } => run::autostart(&common, program.as_deref()),
        Command::Verify { common, peer } => {
            home_dir(&common).and_then(|dir| run::verify(&dir, peer))
        }
        Command::Status(common) => home_dir(&common).and_then(|dir| run::status(&dir)),
        Command::Stop(common) => home_dir(&common).and_then(|dir| run::stop(&dir)),
        Command::Doctor(common) => home_dir(&common).and_then(|dir| run::doctor(&dir, &common)),
        Command::RelayId { common, peer } => match peer {
            Some(peer) => run::relay_id(peer),
            None => home_dir(&common)
                .and_then(|dir| run::id_of(&dir))
                .and_then(run::relay_id),
        },
        Command::Config(common) => home_dir(&common).and_then(|dir| run::config(&dir, &common)),
        Command::Allow {
            common,
            peer,
            services,
            for_secs,
        } => home_dir(&common).and_then(|dir| run::allow(&dir, peer, &services, for_secs)),
        Command::Revoke {
            common,
            peer,
            services,
        } => home_dir(&common).and_then(|dir| run::revoke(&dir, peer, &services)),
        Command::Allowed(common) => home_dir(&common).and_then(|dir| run::allowed(&dir)),
        Command::SshConfig {
            common,
            peer,
            service,
            name,
            addrs,
        } => run::ssh_config(&common, peer, service, name.as_deref(), &addrs),
        Command::Id(common) => home_dir(&common).and_then(|dir| run::id(&dir)),
        Command::Expose { common, allow } => {
            home_dir(&common).and_then(|dir| run::expose(&dir, &common, allow))
        }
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
                peer,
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
        } => home_dir(&common).and_then(|dir| run::proxy(&dir, &common, peer, service, addrs)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nexa-link: {e}");
            ExitCode::from(1)
        }
    }
}
