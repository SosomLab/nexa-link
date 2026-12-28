//! OS 분기는 이 파일에만 둔다(docs/15 §2).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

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

/// 이 프로그램 파일의 실제 경로 — 포터블 폴더(실행 파일 옆)를 찾는 기준.
///
/// 유닉스는 연결을 푼다: PATH에 건 연결이 놓인 폴더(남이 쓸 수 있는 자리일 수 있다)가 아니라 실행 파일이
/// 있는 폴더를 보게. 풀지 못하면 받은 경로를 그대로 쓴다 — 조용히 포터블을 포기하면 빌려 쓰는 PC에
/// 새 신원이 생긴다.
#[cfg(unix)]
pub fn program_path() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(fs::canonicalize(&exe).unwrap_or(exe))
}

/// Windows는 풀지 않는다: 경로 풀기가 볼륨 이름을 OS에 물어 일부 가상 · RAM 디스크에서 실패할 수 있고
/// (그러면 포터블이 조용히 꺼진다), 결과가 `\\?\` 꼴이라 안내에 그대로 찍힌다. 연결을 만드는 데 보통
/// 관리자 권한이 필요해 잃는 보호는 작다.
#[cfg(not(unix))]
pub fn program_path() -> io::Result<PathBuf> {
    std::env::current_exe()
}

/// 방금 연 파일을 **그것이 든 폴더의 주인**에게 넘긴다.
///
/// 시스템 서비스의 홈은 서비스 계정의 것인데, 관리자(root)가 `allow` 같은 명령으로 그 안에 파일을
/// 만들면 root 소유 · 0600이라 서비스가 읽지 못한다(허용했는데 거절되거나, 서비스가 뜨지 못한다).
/// 폴더 주인과 파일 주인이 다를 때만 넘긴다 — 평소(자기 폴더)에는 아무 일도 하지 않는다.
/// 넘길 권한이 없으면(관리자가 아님) 그대로 둔다.
///
/// 경로가 아니라 **연 파일**로 넘긴다: 그 폴더의 주인(서비스 계정)은 파일을 만든 직후에 같은 이름을
/// 딴 파일의 하드 링크로 바꿔 놓을 수 있다 — 경로로 넘기면 root가 그 딴 파일의 소유권을 넘겨준다.
/// 같은 까닭으로 다른 이름이 더 붙은 파일(링크 수 ≠ 1)은 넘기지 않는다.
#[cfg(unix)]
fn hand_to_folder_owner(file: &fs::File, path: &Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(());
    };
    let (folder, meta) = (fs::metadata(folder)?, file.metadata()?);
    if (folder.uid(), folder.gid()) == (meta.uid(), meta.gid()) || meta.nlink() != 1 {
        return Ok(());
    }
    match std::os::unix::fs::fchown(file, Some(folder.uid()), Some(folder.gid())) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(()),
        other => other,
    }
}

/// Windows는 폴더의 권한을 새 파일이 물려받는다 — 넘길 것이 없다.
#[cfg(not(unix))]
fn hand_to_folder_owner(_file: &fs::File, _path: &Path) -> io::Result<()> {
    Ok(())
}

/// 홈 폴더의 파일을 얼마나 엄하게 볼 것인가.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard {
    /// 이 프로그램이 0600으로 만드는 비밀(신원 키): 남이 읽을 수도 쓸 수도 없어야 한다.
    Secret,
    /// 이 프로그램이 0600으로 만들지만 비밀은 아닌 것(허용 목록): 남이 쓸 수 없어야 한다.
    Ours,
    /// 사용자가 손으로 만드는 것(설정 파일): 모르는 남(other)이 쓸 수 없어야 한다 — 그룹 쓰기는
    /// 사용자별 그룹을 쓰는 배포판에서 흔한 기본값이라 막지 않는다.
    UserMade,
}

/// 권한 비트만으로 보는 판정(순수 계산). 문제가 있으면 그 까닭.
///
/// `file` · `folder` = 권한 비트 · `same_owner` = 파일의 주인이 폴더의 주인이거나 root인가.
/// 폴더를 남이 쓸 수 있으면(끈적 비트 없이) 파일 권한이 아무리 좁아도 파일을 통째로 바꿔치울 수 있다.
#[must_use]
pub fn guard_problem(
    guard: Guard,
    file: u32,
    folder: u32,
    same_owner: bool,
) -> Option<&'static str> {
    let writable = match guard {
        Guard::Secret | Guard::Ours => 0o022,
        Guard::UserMade => 0o002,
    };
    if folder & 0o022 != 0 && folder & 0o1000 == 0 {
        Some("its folder is writable by other users")
    } else if !same_owner {
        Some("it belongs to another user")
    } else if file & writable != 0 {
        Some("it is writable by other users")
    } else if guard == Guard::Secret && file & 0o044 != 0 {
        Some("it is readable by other users")
    } else {
        None
    }
}

/// 홈 폴더의 파일을 믿어도 되는가 — 믿을 수 없으면 `PermissionDenied`(까닭과 고치는 법을 담아).
/// 파일이 아직 없어도 폴더는 본다 — 남이 쓸 수 있는 폴더에 새로 만들지 않게. 폴더도 없으면 통과
/// (부르는 쪽이 본인만 쓰는 폴더로 만든다).
///
/// 한계: 연결 파일이면 파일은 가리키는 곳을, 폴더는 연결이 놓인 곳을 본다(가리키는 쪽 폴더는 보지 않는다).
/// 손으로 만드는 파일(`UserMade`)은 주인을 보지 않는다: 시스템 서비스의 설정 파일은 관리자(root)가
/// 쓰는데, systemd가 서비스의 폴더를 ID 매핑으로 붙이면 서비스 안에서 root가 다른 번호로 보인다.
#[cfg(unix)]
pub fn check_guarded(path: &Path, guard: Guard) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(());
    };
    let folder = match fs::metadata(folder) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    // 파일이 없으면 폴더만 본다(파일 쪽은 문제없는 값으로 둔다).
    let (mode, same_owner) = match fs::metadata(path) {
        Ok(file) => (
            file.mode(),
            guard == Guard::UserMade || file.uid() == folder.uid() || file.uid() == 0,
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (0, true),
        Err(e) => return Err(e),
    };
    match guard_problem(guard, mode, folder.mode(), same_owner) {
        None => Ok(()),
        Some(problem) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} is not safe to use: {problem} (make it yours alone: chmod 600 on the file, chmod 700 on its folder)",
                path.display()
            ),
        )),
    }
}

/// Windows는 권한을 비트가 아니라 목록(DACL)으로 정한다 — 읽으려면 OS 호출이 필요해 아직 보지 않는다
/// (기기 공용 폴더는 등록 명령이 검사한다 · `autostart --system`).
#[cfg(not(unix))]
pub fn check_guarded(_path: &Path, _guard: Guard) -> io::Result<()> {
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
    hand_to_folder_owner(&file, path)?;
    Ok(file)
}

/// 본인만 읽고 쓸 수 있는 파일을 덧붙이기 모드로 연다. 없으면 만든다.
///
/// 소유권은 **이번에 새로 만들었을 때만** 폴더 주인에게 넘긴다. 이미 있는 파일은 연결 파일일 수 있고
/// (기록 파일 자리를 `/var/log` 쪽으로 걸어 두는 것은 정상 쓰임이다) 그때 연 파일은 연결이 가리키는
/// 파일이다 — 넘기면 그 파일을 통째로 내주게 된다. 우리가 만든 파일은 만들 때 이미 넘어가 있다.
pub fn append_private_file(path: &Path) -> io::Result<fs::File> {
    let mut fresh = fs::OpenOptions::new();
    fresh.append(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fresh.mode(0o600);
    }
    match fresh.open(path) {
        Ok(file) => {
            hand_to_folder_owner(&file, path)?;
            Ok(file)
        }
        // 이미 있다(끊긴 연결도 여기로 온다) — 만들지 않고 열기만 한다: 가리키는 곳에 새 파일을 만들지 않는다.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            fs::OpenOptions::new().append(true).open(path)
        }
        Err(e) => Err(e),
    }
}

/// 제어 통로의 소켓 파일 이름(홈 폴더 안 · 홈은 본인만 들어갈 수 있다).
#[cfg(unix)]
const CONTROL_SOCKET: &str = "control.sock";

/// 제어 통로의 파이프 이름을 적어 두는 파일(Windows · 홈 폴더 안). 이름은 뜰 때마다 새로 짓는다.
#[cfg(windows)]
const CONTROL_PIPE_FILE: &str = "control.pipe";
/// 파이프 이름의 앞부분.
#[cfg(windows)]
const CONTROL_PIPE_PREFIX: &str = r"\\.\pipe\nexa-link-";
/// 통로의 파이프가 모두 쓰이는 중일 때 붙기를 다시 해 보는 횟수 · 간격.
#[cfg(windows)]
const CONTROL_BUSY_TRIES: u32 = 20;
#[cfg(windows)]
const CONTROL_BUSY_WAIT: std::time::Duration = std::time::Duration::from_millis(50);

/// 제어 통로 요청 하나를 기다리는 시간(서버) · 답을 기다리는 시간(클라이언트).
#[cfg(any(unix, windows))]
const CONTROL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// 묻는 쪽이 받아 주는 답의 크기 상한.
#[cfg(unix)]
const CONTROL_MAX_REPLY: usize = 1 << 20;

/// 제어 통로가 한꺼번에 받아 주는 연결 수. 넘는 연결은 답 없이 닫는다.
#[cfg(any(unix, windows))]
const CONTROL_MAX_CLIENTS: usize = 16;
/// 받기(accept)가 실패했을 때(파일 핸들 고갈 등) 다시 받기 전에 쉬는 시간.
#[cfg(any(unix, windows))]
const CONTROL_ACCEPT_BACKOFF: std::time::Duration = std::time::Duration::from_millis(200);

const AGENT_LOCK_FILE: &str = "agent.lock";

/// 연결 파일을 따라가지 않고 · 막히지 않게 여는 플래그(`O_NOFOLLOW | O_NONBLOCK`). 값은 OS · CPU마다
/// 다르다 — 아는 조합만 적고, 모르는 조합은 0(플래그 없이 열고 연 뒤의 검사에만 기댄다).
#[cfg(target_os = "macos")]
const OPEN_NOFOLLOW_NONBLOCK: i32 = 0x0100 | 0x0004;
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "x86")))]
const OPEN_NOFOLLOW_NONBLOCK: i32 = 0o400_000 | 0o4_000;
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const OPEN_NOFOLLOW_NONBLOCK: i32 = 0o100_000 | 0o4_000;
#[cfg(all(
    unix,
    not(target_os = "macos"),
    not(all(
        target_os = "linux",
        any(
            target_arch = "x86_64",
            target_arch = "x86",
            target_arch = "aarch64",
            target_arch = "arm"
        )
    ))
))]
const OPEN_NOFOLLOW_NONBLOCK: i32 = 0;

/// 잠금 파일을 연다(없으면 만든다 · 내용은 쓰지 않는다).
///
/// 관리자(root)가 **서비스 계정의 홈**에서 부르기도 하는 자리다(`--system stop` · `allow`). 서비스
/// 계정이 이 이름에 무엇을 심어 두었든 root가 딴 일을 하게 되면 안 된다:
/// - 연결 파일(symlink)이면 따라가지 않는다 — 따라가면 root가 임의 경로에 빈 파일을 만든다.
/// - 이름 있는 파이프(FIFO) 같은 것이면 여는 데서 멈추지 않고(O_NONBLOCK), 일반 파일이 아니면 거절한다.
/// - 다른 이름이 더 붙은 파일(하드 링크)이면 거절한다 — 소유권을 넘기면 그 딴 이름의 파일이 넘어간다.
/// - 소유권은 경로가 아니라 **연 파일**로 넘긴다(연 뒤에 이름이 바뀌어도 딴 파일을 건드리지 않는다).
#[cfg(unix)]
fn open_lock_file(path: &Path, mode: u32) -> io::Result<fs::File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let refused = |what: &str| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} {what}; remove it and try again", path.display()),
        )
    };
    // 플래그를 모르는 조합에서도 흔한 경우는 막는다(여는 순간과의 틈은 남는다).
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(refused("is a link, not a lock file"));
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(mode)
        .custom_flags(OPEN_NOFOLLOW_NONBLOCK)
        .open(path)
        .map_err(|e| {
            // 연결 파일을 따라가지 않아 생긴 오류(ELOOP) · 읽는 쪽 없는 파이프를 쓰기로 열 때의 오류(ENXIO)를
            // 알아볼 수 있는 글로 바꾼다.
            match fs::symlink_metadata(path) {
                Ok(m) if m.file_type().is_symlink() => refused("is a link, not a lock file"),
                Ok(m) if !m.file_type().is_file() => refused("is not a regular file"),
                _ => e,
            }
        })?;
    let meta = file.metadata()?;
    if !meta.file_type().is_file() {
        return Err(refused("is not a regular file"));
    }
    if meta.nlink() != 1 {
        return Err(refused("has another name (hard link)"));
    }
    // 관리자가 먼저 만든 잠금 파일을 서비스 계정이 열지 못하는 일이 없게 — 폴더 주인에게 넘긴다.
    hand_to_folder_owner(&file, path)?;
    Ok(file)
}

/// 고쳐 쓰려고 읽는 파일을 연다 — 연결 파일(심볼릭 · 하드)이면 거절한다. 없으면 `None`.
///
/// 읽은 글을 그대로 새 파일에 옮겨 적는 흐름(`config --set`)에서 쓴다: 링크를 따라가 읽으면 **다른 파일의
/// 내용**이 새 파일에 실리고, 그 파일은 폴더 주인에게 넘어간다(관리자가 기기 공용 폴더를 고칠 때 — 폴더
/// 주인인 서비스 계정이 root만 읽는 파일을 걸어 둘 수 있다). 경로로 검사하고 다시 여는 방식은 그 사이에
/// 바꿔치기할 틈이 남으므로, 따라가지 않고 **연 파일**에서 확인하고 그 파일에서 읽는다.
#[cfg(unix)]
pub fn read_unlinked_text(path: &Path) -> io::Result<Option<String>> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let refused = |what: &str| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} {what}; put a regular file there (or edit the file it points to)",
                path.display()
            ),
        )
    };
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(refused("is a link"));
    }
    let mut file = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(OPEN_NOFOLLOW_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(match fs::symlink_metadata(path) {
                Ok(m) if m.file_type().is_symlink() => refused("is a link"),
                _ => e,
            })
        }
    };
    let meta = file.metadata()?;
    if !meta.file_type().is_file() {
        return Err(refused("is not a regular file"));
    }
    if meta.nlink() != 1 {
        return Err(refused("has another name (hard link)"));
    }
    // 하드 링크를 걸어 두고, 연 뒤 확인하기 전에 그 이름을 지우면 위의 검사를 지나간다. 그 경우 연 파일은
    // 폴더 주인의 것이 아니다 — 폴더 주인이 읽을 수 없는 남의 파일이면 읽지 않는다(관리자가 만든, 누구나
    // 읽는 설정 파일은 그대로 된다).
    if let Some(folder) = path.parent().and_then(|dir| fs::metadata(dir).ok()) {
        if foreign_and_closed(meta.uid(), folder.uid(), meta.mode()) {
            return Err(refused(
                "belongs to another user and the owner of its folder may not read it",
            ));
        }
    }
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok(Some(text))
}

/// 폴더 주인의 것이 아니면서 남(other)이 읽을 수 없는 파일인가(순수).
#[cfg(unix)]
fn foreign_and_closed(file_uid: u32, folder_uid: u32, mode: u32) -> bool {
    file_uid != folder_uid && mode & 0o004 == 0
}

#[cfg(all(test, unix))]
mod unlinked_tests {
    use super::foreign_and_closed;

    #[test]
    fn only_a_file_of_another_user_that_others_cannot_read_is_refused() {
        // 폴더 주인의 파일: 권한이 무엇이든 읽는다.
        assert!(!foreign_and_closed(501, 501, 0o600));
        assert!(!foreign_and_closed(501, 501, 0o644));
        // 남의 파일: 누구나 읽는 것은 되고(관리자가 만든 설정 파일), 닫힌 것은 안 된다(root만 읽는 파일).
        assert!(!foreign_and_closed(0, 501, 0o644));
        assert!(foreign_and_closed(0, 501, 0o600));
        assert!(foreign_and_closed(0, 501, 0o640));
    }
}

/// Windows: 연결 파일을 만들려면 보통 관리자 권한이 필요하다 — 심볼릭 링크만 거절한다.
#[cfg(not(unix))]
pub fn read_unlinked_text(path: &Path) -> io::Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "{} is a link; put a regular file there (or edit the file it points to)",
                    path.display()
                ),
            ))
        }
        Ok(m) if !m.file_type().is_file() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a regular file", path.display()),
            ))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        _ => {}
    }
    fs::read_to_string(path).map(Some)
}

/// Windows는 새 파일이 폴더의 권한을 물려받고, 연결 파일을 만들려면 보통 관리자 권한이 필요하다
/// (개발자 모드에서는 아니다 — 여기서는 따로 막지 않는다).
#[cfg(not(unix))]
fn open_lock_file(path: &Path, _mode: u32) -> io::Result<fs::File> {
    fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

/// 허용 목록을 고치는 동안 쥐는 잠금(파일 `allow.lock`). 놓으면(버리면) 풀린다.
#[derive(Debug)]
pub struct EditLock {
    _file: fs::File,
}

/// 허용 목록 수정 잠금 파일.
const EDIT_LOCK_FILE: &str = "allow.lock";
/// 잠금을 기다리는 횟수 · 간격(기다리는 쪽 = 명령줄) — 수정은 읽고 고쳐 쓰는 짧은 일이라 길게 기다릴
/// 까닭이 없다. 합쳐서 0.5초.
const EDIT_LOCK_TRIES: u32 = 10;
const EDIT_LOCK_WAIT: std::time::Duration = std::time::Duration::from_millis(50);

/// 허용 목록 수정 잠금을 잡는다 — 읽기부터 쓰기까지를 한 프로세스만 하게 한다. 둘이 겹치면 먼저 읽은 쪽의
/// 쓰기가 나중 쪽의 변경을 지운다(회수가 지워지면 거둔 허용이 되살아난다). 에이전트 잠금과는 따로다:
/// 그쪽은 "이 홈에 에이전트 하나"라는 뜻이고 떠 있는 내내 쥐고 있다.
///
/// `patient`이면 잠깐(합쳐 0.5초) 기다려 보고, 아니면 한 번만 시도한다 — 에이전트는 기다리는 동안 터널
/// 중계까지 멈추므로 기다리지 않는다(요청한 쪽이 다시 하면 된다). 못 잡으면 `WouldBlock`.
/// 홈 폴더가 아직 없으면 만든다(처음 쓰는 홈에서 `allow`부터 하는 경우).
pub fn edit_lock(home: &Path, patient: bool) -> io::Result<EditLock> {
    create_private_dir(home)?;
    // 본인만 열 수 있게 — 읽기로만 열어도 잠금을 쥘 수 있어서, 남이 열 수 있으면 수정(회수)을 막을 수 있다.
    let file = open_lock_file(&home.join(EDIT_LOCK_FILE), 0o600)?;
    let mut tries = 0;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(EditLock { _file: file }),
            Err(fs::TryLockError::WouldBlock) if patient && tries < EDIT_LOCK_TRIES => {
                tries += 1;
                std::thread::sleep(EDIT_LOCK_WAIT);
            }
            Err(fs::TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "it is being changed by another nexa-link; try again",
                ))
            }
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// 뒤에서 돌 프로그램을 띄울 준비를 한다 — 창(GUI)이 에이전트를 띄울 때 쓰는 **한 곳**이다.
///
/// - 표준 입출력을 모두 닫는다(부모의 터미널 · 파이프에 매이지 않게 — 부모가 끝나도 쓰기 오류가 나지 않는다).
/// - Windows: 콘솔(까만 창)을 띄우지 않고 부모의 Ctrl-C 묶음에서 뺀다. `cmd /C`를 거치지 않는다.
/// - 유닉스: 새 프로세스 묶음에 둔다(부모 터미널의 Ctrl-C가 함께 끝내지 않게).
pub fn background_command(program: &Path) -> std::process::Command {
    use std::process::Stdio;
    // spawn-ok: 깔때기 자체.
    let mut command = std::process::Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW` | `CREATE_NEW_PROCESS_GROUP`.
        const QUIET: u32 = 0x0800_0000 | 0x0000_0200;
        command.creation_flags(QUIET);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

/// "이 홈을 보는 창은 하나"를 지키는 잠금. 쥐고 있는 동안만 유효하고 프로세스가 끝나면 OS가 푼다.
#[derive(Debug)]
pub struct WindowLock {
    _file: fs::File,
}

const WINDOW_LOCK_FILE: &str = "nexa-link-ui.lock";

/// 창 잠금을 잡는다 — 다른 창이 쥐고 있으면 `Ok(None)`. 홈 폴더를 만들지 않는다(창은 보여 주기만
/// 한다 — 폴더가 없으면 오류이고, 부르는 쪽은 막지 않고 띄우면 된다). 다른 잠금 파일처럼 연결 파일 ·
/// 다른 이름이 붙은 파일 · 파이프는 거절한다(관리자가 서비스 계정의 홈으로 창을 띄울 수 있다). 본인만
/// 열 수 있게 한다 — 읽기로만 열어도 잠금을 쥘 수 있어서, 남이 열 수 있으면 창을 못 뜨게 막을 수 있다.
pub fn window_lock(home: &Path) -> io::Result<Option<WindowLock>> {
    if !home.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the settings folder does not exist",
        ));
    }
    let file = open_lock_file(&home.join(WINDOW_LOCK_FILE), 0o600)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(WindowLock { _file: file })),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

/// "이 홈으로 떠 있는 에이전트는 하나"를 지키는 잠금. 쥐고 있는 동안만 유효하고, 프로세스가 어떻게
/// 끝나든(강제 종료 포함) OS가 풀어 준다 — 파일은 남아도 된다(잠금은 파일이 아니라 열린 핸들에 있다).
#[derive(Debug)]
pub struct AgentLock {
    _file: fs::File,
}

/// 에이전트 잠금을 잡는다. 이미 다른 프로세스가 쥐고 있으면 기다리지 않고 `AddrInUse`.
pub fn agent_lock(home: &Path) -> io::Result<AgentLock> {
    let file = open_lock_file(&home.join(AGENT_LOCK_FILE), 0o644)?;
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
    let opened = socket_path_fits(&newborn).and_then(|()| tokio::net::UnixListener::bind(&newborn));
    let opened = opened.and_then(|listener| {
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

/// 파이프 이름에 붙일 예측할 수 없는 글(16진 32자). 표준 라이브러리의 해시 씨앗은 OS 난수에서 온다.
#[cfg(windows)]
fn random_hex() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2_u64)
        .map(|i| {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u64(i);
            format!("{:016x}", hasher.finish())
        })
        .collect()
}

/// 우리가 지은 파이프 이름인가(이름 파일이 다른 것을 가리키게 고쳐졌을 때 따라가지 않는다).
#[cfg(windows)]
fn is_our_pipe_name(name: &str) -> bool {
    name.strip_prefix(CONTROL_PIPE_PREFIX)
        .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Windows의 제어 통로 — 이름 있는 파이프. 유닉스 소켓(0600)과 같은 보호를 이렇게 맞춘다:
/// - 파이프의 접근 권한 = 만든 계정 · 시스템 · 관리자만(`winpipe` — 기본 권한은 모든 사용자에게 읽기를 준다).
/// - 이름은 뜰 때마다 새로 짓는 예측할 수 없는 글이고 홈 폴더(본인만 들어간다)의 파일에 적는다 — 남이 같은
///   이름을 먼저 만들어 가짜 통로를 세울 수 없다. 첫 파이프는 "그 이름의 첫 것"이어야만 만들어진다.
/// - 다른 PC에서는 붙지 못한다.
#[cfg(windows)]
pub fn control_serve(
    _held: &AgentLock,
    home: &Path,
    max_request: usize,
    answer: impl Fn(&str) -> String + Send + Sync + 'static,
) -> io::Result<()> {
    use std::io::Write;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let name = format!("{CONTROL_PIPE_PREFIX}{}", random_hex());
    let security = crate::winpipe::PipeSecurity::owner_only()?;
    let mut listening = security.create(&name, true, CONTROL_MAX_CLIENTS)?;
    // 이름을 알린다. 앞선 에이전트가 남긴 파일은 지우고 새로 만든다(잠금을 쥐었으니 그 에이전트는 없다).
    let note = home.join(CONTROL_PIPE_FILE);
    let _ = fs::remove_file(&note);
    create_private_file(&note)?.write_all(name.as_bytes())?;
    let answer = std::sync::Arc::new(answer);
    tokio::spawn(async move {
        loop {
            if listening.connect().await.is_err() {
                tokio::time::sleep(CONTROL_ACCEPT_BACKOFF).await;
                if let Ok(fresh) = security.create(&name, false, CONTROL_MAX_CLIENTS) {
                    listening = fresh;
                }
                continue;
            }
            // 붙은 것은 넘겨주고 다음 연결을 받을 파이프를 연다. 자리가 다 찼으면(동시 연결 상한) 날 때까지
            // 기다린다 — 그동안 새로 붙으려는 쪽은 "바쁨"을 받고 다시 해 본다.
            let next = loop {
                match security.create(&name, false, CONTROL_MAX_CLIENTS) {
                    Ok(next) => break next,
                    Err(_) => tokio::time::sleep(CONTROL_ACCEPT_BACKOFF).await,
                }
            };
            let mut stream = std::mem::replace(&mut listening, next);
            let answer = std::sync::Arc::clone(&answer);
            tokio::spawn(async move {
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
                let _ = tokio::time::timeout(CONTROL_TIMEOUT, async {
                    let _ = stream.write_all(reply.as_bytes()).await;
                    let _ = stream.flush().await;
                    // 파이프는 이쪽이 먼저 닫으면 상대가 아직 읽지 않은 답을 잃을 수 있다 — 상대가 다 읽고
                    // 닫을 때까지 기다렸다가 닫는다(상대는 답의 끝 줄을 보고 닫는다).
                    let mut rest = [0u8; 1];
                    let _ = stream.read(&mut rest).await;
                })
                .await;
            });
        }
    });
    Ok(())
}

#[cfg(not(any(unix, windows)))]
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
    #[cfg(windows)]
    let _ = fs::remove_file(home.join(CONTROL_PIPE_FILE));
    #[cfg(not(any(unix, windows)))]
    let _ = home;
}

/// 유닉스 소켓 경로가 들어가는 칸의 크기(끝의 0까지 — macOS · BSD 104 · 그 밖 108).
#[cfg(unix)]
const SOCKET_PATH_ROOM: usize = if cfg!(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)) {
    104
} else {
    108
};

/// 소켓 경로가 OS의 칸에 들어가는가. 넘으면 **사용자가 할 일을 적은** 오류를 낸다 — OS의 원문
/// ("path must be shorter than SUN_LEN")으로는 무엇을 고쳐야 하는지 알 수 없다(포터블 묶음을 깊은 폴더에
/// 풀었을 때 `status` · `stop`이 그 문구로 실패했다 — T-71).
#[cfg(unix)]
fn socket_path_fits(path: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let len = path.as_os_str().as_bytes().len();
    if len < SOCKET_PATH_ROOM {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "the settings folder path is too long for the control channel ({len} bytes, at most {} fit); \
             'status', 'stop' and the window need it: move the folder (or the portable bundle) to a \
             shorter path, or point --home at one",
            SOCKET_PATH_ROOM - 1
        ),
    ))
}

/// 떠 있는 에이전트에게 요청 한 줄을 보내고 답 전체를 받는다(런타임 없이 · 기다림에 상한).
#[cfg(unix)]
pub fn control_ask(home: &Path, request: &str) -> io::Result<String> {
    use std::io::{Read, Write};
    let path = home.join(CONTROL_SOCKET);
    socket_path_fits(&path)?;
    let mut stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(CONTROL_TIMEOUT))?;
    stream.set_write_timeout(Some(CONTROL_TIMEOUT))?;
    stream.write_all(request.as_bytes())?;
    // 시간 제한은 답 전체에 건다 — 읽기 한 번마다 걸면 조금씩 흘려보내는 상대가 부르는 쪽(창 · 명령줄)을
    // 얼마든지 붙잡는다. 답은 작다(세션마다 한 줄) — 그래도 끝없이 읽지는 않는다.
    let deadline = std::time::Instant::now() + CONTROL_TIMEOUT;
    let mut reply = Vec::new();
    let mut chunk = [0u8; 4096];
    while reply.len() < CONTROL_MAX_REPLY {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        // macOS는 상대가 이미 닫은 소켓에 제한을 다시 걸면 EINVAL을 낸다 — 그때는 읽기가 바로 돌아오므로
        // (남은 답 또는 끝) 앞서 건 제한으로 충분하다.
        let _ = stream.set_read_timeout(Some(left));
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => reply.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            // 읽기 제한이 다 된 것을 OS마다 다르게 알린다(WouldBlock · TimedOut) — 하나로 모은다.
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                return Err(io::ErrorKind::TimedOut.into());
            }
            Err(e) => return Err(e),
        }
    }
    reply.truncate(CONTROL_MAX_REPLY);
    String::from_utf8(reply).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Windows에서 묻기. 가짜 통로에 말려들지 않게 셋을 확인한다: 이름 파일이 우리가 지은 이름을 담고 있고 ·
/// 에이전트가 실제로 살아 있고(잠금) · 붙을 때 상대가 이쪽 권한으로 행세하지 못하게 한다.
#[cfg(windows)]
pub fn control_ask(home: &Path, request: &str) -> io::Result<String> {
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    /// `SECURITY_IDENTIFICATION` — 파이프의 서버가 이쪽이 누구인지 알 수는 있어도 이쪽 권한으로 일할 수는 없다.
    const IDENTIFY_ONLY: u32 = 0x0001_0000;
    /// `ERROR_PIPE_BUSY` — 통로의 자리가 모두 쓰이는 중이다.
    const PIPE_BUSY: i32 = 231;
    let name = fs::read_to_string(home.join(CONTROL_PIPE_FILE))?;
    if !is_our_pipe_name(&name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the control pipe note in this home is not one this program wrote",
        ));
    }
    // 에이전트가 죽으며 남긴 이름 파일이면 그 이름을 남이 다시 만들 수 있다 — 잠금이 잡히면 에이전트는 없다.
    match agent_lock(home) {
        Ok(_free) => return Err(io::ErrorKind::NotFound.into()),
        Err(e) if e.kind() != io::ErrorKind::AddrInUse => return Err(e),
        Err(_) => {}
    }
    let mut tries = 0;
    let mut pipe = loop {
        let opened = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(IDENTIFY_ONLY)
            .open(&name);
        match opened {
            Ok(pipe) => break pipe,
            Err(e) if e.raw_os_error() == Some(PIPE_BUSY) && tries < CONTROL_BUSY_TRIES => {
                tries += 1;
                std::thread::sleep(CONTROL_BUSY_WAIT);
            }
            Err(e) => return Err(e),
        }
    };
    // 파이프 읽기에는 시간 제한을 걸 길이 없다 — 따로 읽게 하고 정해진 시간만 기다린다.
    let request_line = request.to_owned();
    let request = request.to_owned();
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let asked = (|| {
            pipe.write_all(request.as_bytes())?;
            let mut reply = Vec::new();
            let mut chunk = [0u8; 4096];
            // 답의 끝 줄을 보면 그만 읽는다(서버는 이쪽이 닫을 때까지 기다린다). 끊기면 받은 데까지.
            while reply.len() < (1 << 20)
                && !nlink_core::control::is_complete(&String::from_utf8_lossy(&reply))
            {
                match pipe.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => reply.extend_from_slice(&chunk[..n]),
                }
            }
            Ok::<_, io::Error>(String::from_utf8_lossy(&reply).into_owned())
        })();
        let _ = done.send(asked);
    });
    let reply = wait
        .recv_timeout(CONTROL_TIMEOUT * 2)
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    // 앞의 생존 확인과 붙기 사이에 에이전트가 죽었으면, 그 이름을 남이 다시 만들어 답했을 수 있다 —
    // 답을 받은 뒤에도 잠금이 잡혀 있어야(에이전트가 살아 있어야) 그 답을 믿는다. 끝내라는 요청만은
    // 예외다: 제대로 답한 에이전트는 곧 끝나므로 잠금이 풀려 있는 것이 정상이다.
    let stopping = matches!(
        nlink_core::control::Request::parse(&request_line),
        Ok(nlink_core::control::Request::Stop)
    );
    if !stopping {
        // 앞의 생존 확인과 같은 기준 — 잠금이 "쥐어져 있다"고 확인될 때만 믿는다(확인하지 못하면 믿지 않는다).
        match agent_lock(home) {
            Ok(_free) => {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "the agent went away while it was being asked",
                ))
            }
            Err(e) if e.kind() != io::ErrorKind::AddrInUse => return Err(e),
            Err(_) => {}
        }
    }
    Ok(reply)
}

#[cfg(not(any(unix, windows)))]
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
mod guard_tests {
    use super::{guard_problem, Guard};

    #[test]
    fn guard_problem_mcdc() {
        // 기준: 0600 파일 · 0700 폴더 · 같은 주인 → 문제 없음(세 수준 모두).
        for guard in [Guard::Secret, Guard::Ours, Guard::UserMade] {
            assert_eq!(guard_problem(guard, 0o100_600, 0o40_700, true), None);
        }
        // 폴더만 뒤집는다: 남이 쓸 수 있으면 문제 — 끈적 비트가 있으면(/tmp 같은 곳) 아니다.
        assert!(guard_problem(Guard::Ours, 0o600, 0o777, true).is_some());
        assert!(guard_problem(Guard::Ours, 0o600, 0o770, true).is_some());
        assert_eq!(guard_problem(Guard::Ours, 0o600, 0o1777, true), None);
        // 주인만 뒤집는다.
        assert_eq!(
            guard_problem(Guard::Ours, 0o600, 0o700, false),
            Some("it belongs to another user")
        );
        // 쓰기 비트만 뒤집는다 — 손으로 만드는 파일은 그룹 쓰기를 봐주고 other 쓰기는 막는다.
        assert!(guard_problem(Guard::Ours, 0o620, 0o700, true).is_some());
        assert!(guard_problem(Guard::Secret, 0o602, 0o700, true).is_some());
        assert_eq!(guard_problem(Guard::UserMade, 0o664, 0o700, true), None);
        assert!(guard_problem(Guard::UserMade, 0o666, 0o700, true).is_some());
        // 읽기 비트만 뒤집는다 — 비밀만 막는다.
        assert_eq!(
            guard_problem(Guard::Secret, 0o640, 0o700, true),
            Some("it is readable by other users")
        );
        assert_eq!(guard_problem(Guard::Ours, 0o644, 0o700, true), None);
        assert_eq!(guard_problem(Guard::UserMade, 0o644, 0o700, true), None);
    }
}

#[cfg(all(test, unix))]
mod append_tests {
    use super::append_private_file;
    use std::io::Write;

    /// 이미 있는 파일은 그대로 덧붙이고(연결이면 가리키는 파일에), 끊긴 연결이 가리키는 곳에는 만들지 않는다.
    #[test]
    fn appending_follows_an_existing_link_but_never_creates_through_one() {
        let dir = std::env::temp_dir().join(format!("nlink-append-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        // 새 파일: 만들어지고 본인만 읽는다.
        let log = dir.join("audit.log");
        append_private_file(&log)
            .expect("new")
            .write_all(b"one\n")
            .expect("write");
        append_private_file(&log)
            .expect("again")
            .write_all(b"two\n")
            .expect("write");
        assert_eq!(std::fs::read_to_string(&log).expect("read"), "one\ntwo\n");
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&log).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // 정상 쓰임: 다른 자리의 파일로 걸어 둔 연결 — 그 파일에 덧붙는다.
        std::fs::write(dir.join("real.log"), "kept\n").expect("write");
        std::os::unix::fs::symlink(dir.join("real.log"), dir.join("linked.log")).expect("symlink");
        append_private_file(&dir.join("linked.log"))
            .expect("linked")
            .write_all(b"more\n")
            .expect("write");
        assert_eq!(
            std::fs::read_to_string(dir.join("real.log")).expect("read"),
            "kept\nmore\n"
        );
        // 끊긴 연결: 가리키는 곳에 새 파일을 만들지 않는다.
        std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("dangling.log")).expect("symlink");
        assert!(append_private_file(&dir.join("dangling.log")).is_err());
        assert!(!dir.join("nowhere").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod edit_lock_tests {
    use super::edit_lock;

    /// 플래그 자체를 본다: 사전 검사 없이 그 플래그만으로 연결 파일을 열면 따라가지 않고 실패한다
    /// (값이 틀리면 조용히 따라갈 수 있다 — 여는 순간의 틈을 막는 것은 이 플래그뿐이다).
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn the_open_flags_really_refuse_links() {
        use std::os::unix::fs::OpenOptionsExt;
        assert_ne!(
            super::OPEN_NOFOLLOW_NONBLOCK,
            0,
            "this target needs its own flag values"
        );
        let dir = std::env::temp_dir().join(format!("nlink-nofollow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let (target, link) = (dir.join("target"), dir.join("link"));
        std::os::unix::fs::symlink(&target, &link).expect("symlink");
        let opened = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .custom_flags(super::OPEN_NOFOLLOW_NONBLOCK)
            .open(&link);
        assert!(opened.is_err(), "the link was followed");
        assert!(
            !target.exists(),
            "the link was followed far enough to create its target"
        );
        // 같은 플래그로 보통 파일은 열린다(틀린 값이 딴 뜻의 플래그가 되어 막지 않는다).
        std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .custom_flags(super::OPEN_NOFOLLOW_NONBLOCK)
            .open(dir.join("plain"))
            .expect("a plain file opens");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 자식 프로세스는 깔때기(`background_command`)로만 띄운다 — 표시(`spawn-ok:`가 바로 윗줄이나 그 줄에
    /// 있음) 없는 `Command::new`가 시험 밖에 생기면 실패한다(docs/15 §2-7 · Windows에서 까만 창이 뜨지 않게).
    #[test]
    fn child_processes_start_only_through_the_funnel() {
        let needle = concat!("Command", "::new");
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in std::fs::read_dir(&src).expect("src") {
            let path = entry.expect("entry").path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read");
            // 첫 시험 모듈 앞까지만 본다(시험은 도구를 직접 띄워도 된다).
            let code = text.split("#[cfg(test)]").next().unwrap_or("");
            let lines: Vec<&str> = code.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                let marked = line.contains("spawn-ok:")
                    || i.checked_sub(1)
                        .is_some_and(|p| lines[p].contains("spawn-ok:"));
                assert!(
                    !line.contains(needle) || marked,
                    "{}:{}: start child processes with background_command",
                    path.display(),
                    i + 1
                );
            }
        }
    }

    #[test]
    fn one_window_lock_per_home_and_no_folder_is_made() {
        let dir = std::env::temp_dir().join(format!("nlink-winlock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // 폴더가 없으면 만들지 않고 오류.
        assert!(super::window_lock(&dir).is_err());
        assert!(!dir.exists());
        super::create_private_dir(&dir).expect("mkdir");
        let first = super::window_lock(&dir).expect("lock");
        assert!(first.is_some());
        assert!(super::window_lock(&dir).expect("second").is_none());
        // 먼저 뜬 창이 끝나면 자리가 난다(파일은 남아도 된다).
        drop(first);
        // 곧바로 안 날 수도 있다: 같은 시험 프로그램의 다른 시험이 그사이 자식 프로세스를 띄우면, 그 자식이
        // 제 프로그램으로 바뀌기 전 잠깐 이 잠금 파일의 사본을 쥔다(유닉스의 fork — CI에서 가끔 걸렸다).
        let again = (0..50).any(|_| {
            let free = super::window_lock(&dir).expect("again").is_some();
            if !free {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            free
        });
        assert!(again);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 잠금 파일 자리에 심어 둔 것(연결 파일 · 다른 이름이 붙은 파일 · 파이프)에 말려들지 않는다.
    #[cfg(unix)]
    #[test]
    fn planted_lock_files_are_refused_without_touching_anything_else() {
        let dir = std::env::temp_dir().join(format!("nlink-planted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("home");
        super::create_private_dir(&home).expect("mkdir");
        // 연결 파일: 따라가면 가리키는 곳에 빈 파일이 생긴다 — 생기지 않아야 한다.
        let target = dir.join("made-by-following-the-link");
        std::os::unix::fs::symlink(&target, home.join("allow.lock")).expect("symlink");
        std::os::unix::fs::symlink(&target, home.join("agent.lock")).expect("symlink");
        std::os::unix::fs::symlink(&target, home.join("nexa-link-ui.lock")).expect("symlink");
        assert!(edit_lock(&home, false).is_err());
        assert!(super::agent_lock(&home).is_err());
        assert!(super::window_lock(&home).is_err());
        assert!(!target.exists(), "the link must not be followed");
        // 다른 이름이 붙은 파일(하드 링크): 소유권이 딴 이름으로 넘어가지 않게 거절한다.
        std::fs::remove_file(home.join("allow.lock")).expect("rm");
        std::fs::write(dir.join("victim"), "keep").expect("write");
        std::fs::hard_link(dir.join("victim"), home.join("allow.lock")).expect("hard link");
        let err = edit_lock(&home, false).expect_err("hard link");
        assert!(err.to_string().contains("another name"), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir.join("victim")).expect("read"),
            "keep"
        );
        // 이름 있는 파이프: 멈추지 않고 거절한다(도구가 없으면 이 부분은 건너뛴다).
        std::fs::remove_file(home.join("allow.lock")).expect("rm");
        let made = std::process::Command::new("mkfifo")
            .arg(home.join("allow.lock"))
            .status()
            .is_ok_and(|s| s.success());
        if made {
            let err = edit_lock(&home, false).expect_err("fifo");
            assert!(err.to_string().contains("not a regular file"), "{err}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_one_editor_holds_the_allow_list_at_a_time() {
        let dir = std::env::temp_dir().join(format!("nlink-editlock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // 홈 폴더가 아직 없어도 잡힌다(폴더를 만든다).
        let first = edit_lock(&dir, true).expect("first editor");
        // 쥐고 있는 동안 다른 손은 물러난다(같은 프로세스의 다른 핸들도 막힌다) — 기다리든 아니든.
        for patient in [true, false] {
            let second = edit_lock(&dir, patient).expect_err("second editor must not get in");
            assert_eq!(second.kind(), std::io::ErrorKind::WouldBlock);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("allow.lock"))
                .expect("lock file")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "only the owner may open the lock file");
        }
        drop(first);
        let _again = edit_lock(&dir, false).expect("free again");
        let _ = std::fs::remove_dir_all(&dir);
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
        let made = create_private_file(&path).expect("file");
        hand_to_folder_owner(&made, &path).expect("hand over");
        drop(made);
        drop(append_private_file(&dir.join("g")).expect("append"));
        drop(agent_lock(&dir).expect("lock"));
        // 폴더 없는 이름(부모가 빈 경로)은 건드리지 않는다.
        let again = fs::File::open(&path).expect("open");
        hand_to_folder_owner(&again, Path::new("lonely")).expect("no parent");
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

    /// 답을 조금씩 흘리며 끝내지 않는 상대에게 붙잡히지 않는다 — 시간 제한은 읽기 한 번이 아니라 답 전체에 걸린다.
    /// (macOS 임시 폴더는 경로가 길어 소켓 이름 상한을 넘는다 — `/tmp` 아래 짧은 이름을 쓴다.)
    #[cfg(unix)]
    #[test]
    fn control_ask_gives_up_on_a_dripping_peer() {
        use std::io::Write as _;
        let dir = Path::new("/tmp").join(format!("nlink-drip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        create_private_dir(&dir).expect("dir");
        let listener =
            std::os::unix::net::UnixListener::bind(dir.join(CONTROL_SOCKET)).expect("bind");
        std::thread::spawn(move || {
            let Ok((mut peer, _)) = listener.accept() else {
                return;
            };
            // 읽기 한 번의 제한보다 짧은 간격으로 계속 보낸다.
            while peer.write_all(b"x").is_ok() {
                std::thread::sleep(CONTROL_TIMEOUT / 6);
            }
        });
        let asked = std::time::Instant::now();
        // 경로가 길면 OS의 원문 대신 할 일을 적은 오류가 난다(묻는 쪽 · 여는 쪽 모두 같은 글).
        let deep = dir.join("d".repeat(SOCKET_PATH_ROOM));
        let long = control_ask(&deep, "x\n").expect_err("too long");
        assert_eq!(long.kind(), io::ErrorKind::InvalidInput);
        assert!(long.to_string().contains("shorter path"), "{long}");
        assert!(socket_path_fits(Path::new(&"p".repeat(SOCKET_PATH_ROOM - 1))).is_ok());
        assert!(socket_path_fits(Path::new(&"p".repeat(SOCKET_PATH_ROOM))).is_err());
        let got = control_ask(&dir, "x\n");
        let took = asked.elapsed();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(got.expect_err("gave up").kind(), io::ErrorKind::TimedOut);
        assert!(took < CONTROL_TIMEOUT * 2, "{took:?}");
    }

    /// Windows 제어 통로 — 파이프로 묻고 답을 받는다 · 에이전트가 없으면(잠금이 풀려 있으면) 남은 이름
    /// 파일을 믿지 않는다 · 우리가 짓지 않은 이름은 따라가지 않는다.
    #[cfg(windows)]
    #[test]
    fn windows_control_pipe_answers_only_while_the_agent_lives() {
        let dir = std::env::temp_dir().join(format!("nlink-plat-pipe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        create_private_dir(&dir).expect("dir");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let lock = agent_lock(&dir).expect("lock");
        let asked = runtime.block_on(async {
            control_serve(&lock, &dir, 64, |line| format!("ok 1\necho {line}\nend\n"))
                .expect("serve");
            let home = dir.clone();
            let mut replies = Vec::new();
            // 여러 번 물어도 된다(연결마다 새 파이프가 열린다).
            for word in ["one", "two"] {
                let home = home.clone();
                let reply =
                    tokio::task::spawn_blocking(move || control_ask(&home, &format!("{word}\n")))
                        .await
                        .expect("join");
                replies.push(reply.expect("ask"));
            }
            replies
        });
        assert_eq!(asked, ["ok 1\necho one\nend\n", "ok 1\necho two\nend\n"]);
        let name = fs::read_to_string(dir.join(CONTROL_PIPE_FILE)).expect("note");
        assert!(is_our_pipe_name(&name), "{name}");
        assert!(!is_our_pipe_name(r"\\.\pipe\someone-else"));
        assert!(!is_our_pipe_name(&format!("{CONTROL_PIPE_PREFIX}short")));

        // 에이전트가 끝났다(잠금이 풀렸다) — 이름 파일이 남아 있어도 묻지 않는다.
        drop(runtime);
        drop(lock);
        let gone = control_ask(&dir, "x\n").expect_err("no agent");
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
        // 이름 파일이 다른 것을 가리키면 따라가지 않는다.
        fs::write(dir.join(CONTROL_PIPE_FILE), r"\\.\pipe\someone-else").expect("write");
        let odd = control_ask(&dir, "x\n").expect_err("foreign name");
        assert_eq!(odd.kind(), io::ErrorKind::InvalidData);
        control_cleanup(&dir);
        assert!(!dir.join(CONTROL_PIPE_FILE).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
