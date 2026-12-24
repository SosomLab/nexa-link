//! OS 분기는 이 파일에만 둔다(docs/15 §2).

use std::fs;
use std::io;
use std::path::Path;

use crate::home::OsKind;

/// 이 빌드의 설정 폴더 규칙.
pub const OS_KIND: OsKind = if cfg!(windows) {
    OsKind::Windows
} else if cfg!(target_os = "macos") {
    OsKind::MacOs
} else {
    OsKind::Xdg
};

/// 본인만 들어갈 수 있는 폴더를 만든다(이미 있으면 그대로 둔다).
/// Windows는 사용자 프로필 아래 폴더의 기본 권한(본인 · 시스템 · 관리자)을 그대로 쓴다.
pub fn create_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// 방금 만든 파일을 **그것이 든 폴더의 주인**에게 넘긴다.
///
/// 시스템 서비스의 홈은 서비스 계정의 것인데, 관리자(root)가 `allow` 같은 명령으로 그 안에 파일을
/// 만들면 root 소유 · 0600이라 서비스가 읽지 못한다(허용했는데 거절되거나, 서비스가 뜨지 못한다).
/// 폴더 주인과 파일 주인이 다를 때만 넘긴다 — 평소(자기 폴더)에는 아무 일도 하지 않는다.
/// 넘길 권한이 없으면(관리자가 아님) 그대로 둔다: 그 경우는 이 함수가 생기기 전과 같다.
#[cfg(unix)]
pub fn hand_to_folder_owner(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(());
    };
    let (folder, file) = (fs::metadata(folder)?, fs::symlink_metadata(path)?);
    if (folder.uid(), folder.gid()) == (file.uid(), file.gid()) {
        return Ok(());
    }
    match std::os::unix::fs::lchown(path, Some(folder.uid()), Some(folder.gid())) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(()),
        other => other,
    }
}

/// Windows는 폴더의 권한을 새 파일이 물려받는다 — 넘길 것이 없다.
#[cfg(not(unix))]
pub fn hand_to_folder_owner(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// 본인만 읽고 쓸 수 있는 새 파일을 만든다. 이미 있으면 실패한다(덮어쓰지 않는다).
pub fn create_private_file(path: &Path) -> io::Result<fs::File> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(path)?;
    hand_to_folder_owner(path)?;
    Ok(file)
}

/// 본인만 읽고 쓸 수 있는 파일을 덧붙이기 모드로 연다. 없으면 만든다.
pub fn append_private_file(path: &Path) -> io::Result<fs::File> {
    let mut opts = fs::OpenOptions::new();
    opts.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(path)?;
    hand_to_folder_owner(path)?;
    Ok(file)
}

/// 제어 통로의 소켓 파일 이름(홈 폴더 안 · 홈은 본인만 들어갈 수 있다).
#[cfg(unix)]
const CONTROL_SOCKET: &str = "control.sock";

/// 제어 통로 요청 하나를 기다리는 시간(서버) · 답을 기다리는 시간(클라이언트).
#[cfg(unix)]
const CONTROL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// 제어 통로가 한꺼번에 받아 주는 연결 수. 넘는 연결은 답 없이 닫는다.
#[cfg(unix)]
const CONTROL_MAX_CLIENTS: usize = 16;
/// 받기(accept)가 실패했을 때(파일 핸들 고갈 등) 다시 받기 전에 쉬는 시간.
#[cfg(unix)]
const CONTROL_ACCEPT_BACKOFF: std::time::Duration = std::time::Duration::from_millis(200);

const AGENT_LOCK_FILE: &str = "agent.lock";

/// "이 홈으로 떠 있는 에이전트는 하나"를 지키는 잠금. 쥐고 있는 동안만 유효하고, 프로세스가 어떻게
/// 끝나든(강제 종료 포함) OS가 풀어 준다 — 파일은 남아도 된다(잠금은 파일이 아니라 열린 핸들에 있다).
#[derive(Debug)]
pub struct AgentLock {
    _file: fs::File,
}

/// 에이전트 잠금을 잡는다. 이미 다른 프로세스가 쥐고 있으면 기다리지 않고 `AddrInUse`.
pub fn agent_lock(home: &Path) -> io::Result<AgentLock> {
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(home.join(AGENT_LOCK_FILE))?;
    // 관리자의 `stop`이 먼저 만든 잠금 파일을 서비스가 열지 못하는 일이 없게.
    hand_to_folder_owner(&home.join(AGENT_LOCK_FILE))?;
    match file.try_lock() {
        Ok(()) => Ok(AgentLock { _file: file }),
        Err(fs::TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            "another agent is already running with this home",
        )),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

/// 제어 통로를 연다 — 요청 한 줄마다 `answer`가 돌려준 글을 답하고 연결을 닫는다. 런타임 안에서 부른다.
///
/// 유닉스: 홈 폴더의 소켓(본인만 · 0600). 에이전트 잠금을 쥔 쪽만 부를 수 있다 — 그래서 남아 있는
/// 소켓 파일은 죽은 에이전트의 것이 확실하고, 지우고 다시 여는 사이에 끼어드는 다른 에이전트가 없다.
/// 그 밖의 OS는 아직 없다 — `Unsupported`(조용히 넘기지 않는다).
#[cfg(unix)]
pub fn control_serve(
    _held: &AgentLock,
    home: &Path,
    max_request: usize,
    answer: impl Fn(&str) -> String + Send + Sync + 'static,
) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let path = home.join(CONTROL_SOCKET);
    // 죽은 에이전트가 남긴 소켓 파일(잠금을 쥐고 있으므로 산 에이전트의 것일 수 없다).
    let _ = fs::remove_file(&path);
    // 소켓은 만들어지는 순간 umask 권한을 갖는다. 0600으로 바꾸기 전에 남이 붙는 틈이 없도록, 본인만
    // 들어갈 수 있는 임시 폴더(0700) 안에서 만들고 권한을 바꾼 뒤 제자리로 옮긴다(옮겨도 같은 소켓이다).
    let nursery = home.join(format!(".ctl-{}", std::process::id()));
    let _ = fs::remove_dir_all(&nursery);
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&nursery)?;
    }
    let newborn = nursery.join("s");
    let opened = tokio::net::UnixListener::bind(&newborn).and_then(|listener| {
        fs::set_permissions(&newborn, fs::Permissions::from_mode(0o600))?;
        fs::rename(&newborn, &path)?;
        Ok(listener)
    });
    let _ = fs::remove_dir_all(&nursery);
    let listener = opened?;
    let answer = std::sync::Arc::new(answer);
    let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(CONTROL_MAX_CLIENTS));
    tokio::spawn(async move {
        loop {
            // 받기 실패 한 번으로 통로를 닫지 않는다 — 닫히면 살아 있는 에이전트가 "없는 것"으로 보인다.
            let Ok((mut stream, _)) = listener.accept().await else {
                tokio::time::sleep(CONTROL_ACCEPT_BACKOFF).await;
                continue;
            };
            let Ok(slot) = std::sync::Arc::clone(&slots).try_acquire_owned() else {
                continue;
            };
            let answer = std::sync::Arc::clone(&answer);
            tokio::spawn(async move {
                let _slot = slot;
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
                // 답을 읽지 않는 상대에게 붙잡히지 않는다.
                let _ = tokio::time::timeout(CONTROL_TIMEOUT, async {
                    let _ = stream.write_all(reply.as_bytes()).await;
                    let _ = stream.shutdown().await;
                })
                .await;
            });
        }
    });
    Ok(())
}

#[cfg(not(unix))]
pub fn control_serve(
    _held: &AgentLock,
    _home: &Path,
    _max_request: usize,
    _answer: impl Fn(&str) -> String + Send + Sync + 'static,
) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// 끝날 때 제어 통로의 흔적(소켓 파일)을 치운다.
pub fn control_cleanup(home: &Path) {
    #[cfg(unix)]
    let _ = fs::remove_file(home.join(CONTROL_SOCKET));
    #[cfg(not(unix))]
    let _ = home;
}

/// 떠 있는 에이전트에게 요청 한 줄을 보내고 답 전체를 받는다(런타임 없이 · 기다림에 상한).
#[cfg(unix)]
pub fn control_ask(home: &Path, request: &str) -> io::Result<String> {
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
pub fn control_ask(_home: &Path, _request: &str) -> io::Result<String> {
    Err(io::ErrorKind::Unsupported.into())
}

/// 끝내라는 신호가 올 때까지 기다린다 — Ctrl-C, 그리고 유닉스에서는 SIGTERM · SIGHUP
/// (ssh는 끝날 때 `ProxyCommand` 프로세스에 SIGHUP을 보낸다).
/// 신호를 받을 수 없는 환경이면 영원히 기다린다(신호 없이도 동작은 한다).
pub async fn shutdown_signal() {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 자기 폴더 안에서는 넘길 것이 없다 — 파일이 그대로 만들어지고 오류도 없다.
    #[test]
    fn files_in_ones_own_folder_are_left_alone() {
        let dir = std::env::temp_dir().join(format!("nlink-plat-own-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        create_private_dir(&dir).expect("dir");
        let path = dir.join("f");
        drop(create_private_file(&path).expect("file"));
        hand_to_folder_owner(&path).expect("hand over");
        drop(append_private_file(&dir.join("g")).expect("append"));
        drop(agent_lock(&dir).expect("lock"));
        // 폴더 없는 이름(부모가 빈 경로)은 건드리지 않는다.
        hand_to_folder_owner(Path::new("lonely")).expect("no parent");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let (d, f) = (
                fs::metadata(&dir).expect("d"),
                fs::metadata(&path).expect("f"),
            );
            assert_eq!((d.uid(), f.mode() & 0o777), (f.uid(), 0o600));
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
