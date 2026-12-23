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

/// 제어 통로의 소켓 파일 이름(홈 폴더 안 · 홈은 본인만 들어갈 수 있다).
#[cfg(unix)]
const CONTROL_SOCKET: &str = "control.sock";

/// 제어 통로 요청 하나를 기다리는 시간(서버) · 답을 기다리는 시간(클라이언트).
#[cfg(unix)]
const CONTROL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// 제어 통로를 연다 — 요청 한 줄마다 `answer`가 돌려준 글을 답하고 연결을 닫는다. 런타임 안에서 부른다.
///
/// 유닉스: 홈 폴더의 소켓(본인만 · 0600). 같은 홈으로 이미 떠 있는 에이전트가 듣고 있으면 건드리지 않고
/// `AddrInUse`. 그 밖의 OS는 아직 없다 — `Unsupported`(조용히 넘기지 않는다).
#[cfg(unix)]
pub(crate) fn control_serve(
    home: &Path,
    max_request: usize,
    answer: impl Fn(&str) -> String + Send + Sync + 'static,
) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let path = home.join(CONTROL_SOCKET);
    if std::os::unix::net::UnixStream::connect(&path).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            "another agent is already running with this home",
        ));
    }
    // 죽은 에이전트가 남긴 소켓 파일.
    let _ = fs::remove_file(&path);
    let listener = tokio::net::UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let answer = std::sync::Arc::new(answer);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let answer = std::sync::Arc::clone(&answer);
            tokio::spawn(async move {
                // 한 줄만 읽는다 — 길거나 느린 요청은 버린다.
                let read = async {
                    let mut line = Vec::new();
                    let mut byte = [0u8; 1];
                    while line.len() < max_request {
                        match stream.read(&mut byte).await {
                            Ok(1) if byte[0] != b'\n' => line.push(byte[0]),
                            Ok(1) => return Some(line),
                            _ => return None,
                        }
                    }
                    None
                };
                let Ok(Some(line)) = tokio::time::timeout(CONTROL_TIMEOUT, read).await else {
                    return;
                };
                let reply = answer(&String::from_utf8_lossy(&line));
                let _ = stream.write_all(reply.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn control_serve(
    _home: &Path,
    _max_request: usize,
    _answer: impl Fn(&str) -> String + Send + Sync + 'static,
) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// 끝날 때 제어 통로의 흔적(소켓 파일)을 치운다.
pub(crate) fn control_cleanup(home: &Path) {
    #[cfg(unix)]
    let _ = fs::remove_file(home.join(CONTROL_SOCKET));
    #[cfg(not(unix))]
    let _ = home;
}

/// 떠 있는 에이전트에게 요청 한 줄을 보내고 답 전체를 받는다(런타임 없이 · 기다림에 상한).
#[cfg(unix)]
pub(crate) fn control_ask(home: &Path, request: &str) -> io::Result<String> {
    use std::io::{Read, Write};
    let mut stream = std::os::unix::net::UnixStream::connect(home.join(CONTROL_SOCKET))?;
    stream.set_read_timeout(Some(CONTROL_TIMEOUT))?;
    stream.set_write_timeout(Some(CONTROL_TIMEOUT))?;
    stream.write_all(request.as_bytes())?;
    let mut reply = String::new();
    // 답은 작다(세션마다 한 줄) — 그래도 끝없이 읽지는 않는다.
    stream.take(1 << 20).read_to_string(&mut reply)?;
    Ok(reply)
}

#[cfg(not(unix))]
pub(crate) fn control_ask(_home: &Path, _request: &str) -> io::Result<String> {
    Err(io::ErrorKind::Unsupported.into())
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
