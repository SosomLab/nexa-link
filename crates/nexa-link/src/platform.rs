//! OS 분기는 이 파일에만 둔다(docs/15 §2).

use std::fs;
use std::io;
use std::path::Path;

use crate::home::OsKind;

/// 이 빌드의 설정 폴더 규칙.
pub(crate) const OS_KIND: OsKind = if cfg!(windows) {
    OsKind::Windows
} else if cfg!(target_os = "macos") {
    OsKind::MacOs
} else {
    OsKind::Xdg
};

/// 본인만 들어갈 수 있는 폴더를 만든다(이미 있으면 그대로 둔다).
/// Windows는 사용자 프로필 아래 폴더의 기본 권한(본인 · 시스템 · 관리자)을 그대로 쓴다.
pub(crate) fn create_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// 본인만 읽고 쓸 수 있는 새 파일을 만든다. 이미 있으면 실패한다(덮어쓰지 않는다).
pub(crate) fn create_private_file(path: &Path) -> io::Result<fs::File> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

/// 본인만 읽고 쓸 수 있는 파일을 덧붙이기 모드로 연다. 없으면 만든다.
pub(crate) fn append_private_file(path: &Path) -> io::Result<fs::File> {
    let mut opts = fs::OpenOptions::new();
    opts.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

/// 끝내라는 신호가 올 때까지 기다린다 — Ctrl-C, 그리고 유닉스에서는 SIGTERM · SIGHUP
/// (ssh는 끝날 때 `ProxyCommand` 프로세스에 SIGHUP을 보낸다).
/// 신호를 받을 수 없는 환경이면 영원히 기다린다(신호 없이도 동작은 한다).
pub(crate) async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let (Ok(mut term), Ok(mut hup)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::hangup()),
        ) else {
            return std::future::pending().await;
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
            _ = hup.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}
