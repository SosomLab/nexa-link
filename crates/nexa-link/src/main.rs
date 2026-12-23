//! Nexa Link 에이전트 — wrapper(DR-8): core를 감싸 CLI · 백그라운드 서비스로 만든다.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--version" | "-V") => {
            println!("nexa-link {}", nlink_core::VERSION);
            ExitCode::SUCCESS
        }
        // 게이트의 스모크 단계가 부른다 — 실행 파일이 뜨고 core에 닿는지만 본다.
        Some("--smoke") => {
            println!("smoke ok {}", nlink_core::VERSION);
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "nexa-link {} — not usable yet (early development)",
                nlink_core::VERSION
            );
            ExitCode::from(2)
        }
    }
}
