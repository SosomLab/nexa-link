//! 설정 폴더와 기기 신원(비밀키) 파일.
//!
//! 폴더 우선순위 = `--home` → `NLINK_HOME` → 실행 파일 옆의 포터블 폴더 → 사용자 설정 폴더.
//! 시험은 격리 홈(`NLINK_HOME`)만 쓴다.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use nlink_core::acl::AccessList;
use nlink_core::alias::Aliases;

use crate::platform;

/// 폴더 이름(사용자 설정 폴더 아래).
const APP_DIR: &str = "nexa-link";
/// 신원 파일 이름. 내용 = 비밀키 32바이트의 16진 글 64자.
const IDENTITY_FILE: &str = "identity.key";
/// 설정 파일 이름(`key=value` 글 · 없으면 기본값).
pub const SETTINGS_FILE: &str = "settings.conf";
/// 허용 목록 파일 이름(한 줄 = `allow <기기 ID> <서비스,서비스>`).
const ALLOW_FILE: &str = "allow.conf";
/// 에이전트가 맡은 나가는 접속 목록 파일 이름(한 줄 = `link <기기 ID> <서비스> <로컬 포트> [<주소>...]`).
const LINKS_FILE: &str = "links.conf";
/// 기기 별칭 파일 이름(한 줄 = `alias <이름> <기기 ID>`). 이 PC에서만 쓰는 이름표다.
const ALIAS_FILE: &str = "aliases.conf";

/// 사용자 설정 폴더 규칙이 갈리는 OS 갈래.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsKind {
    Windows,
    MacOs,
    /// Linux와 그 밖의 유닉스(XDG 규칙).
    Xdg,
}

/// 포터블 표지 — 실행 파일 옆에 이 이름의 폴더가 있으면 그것이 설정 폴더다.
///
/// 설치 · 서비스 등록 없이 실행 파일만 들고 다니며 쓰는 경우(빌려 쓰는 PC · USB)를 위한 것이다:
/// 신원 · 허용 목록 · 설정이 실행 파일과 함께 다니고, 그 PC의 사용자 폴더에는 아무것도 남지 않는다.
pub const PORTABLE_DIR: &str = "nexa-link-data";

/// 실행 파일 옆의 포터블 폴더(있을 때만). `exe`는 연결을 푼 실제 경로여야 한다 —
/// PATH에 건 연결이 놓인 폴더(남이 쓸 수 있는 자리일 수 있다)가 아니라 실행 파일이 있는 폴더를 본다.
pub fn portable_home(exe: &Path, is_dir: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let dir = exe.parent()?.join(PORTABLE_DIR);
    is_dir(&dir).then_some(dir)
}

/// 설정 폴더를 정한다(순수 함수 — 환경 변수는 `env`로, 포터블 폴더는 `portable`로 받는다).
pub fn resolve_home(
    flag: Option<&str>,
    env: impl Fn(&str) -> Option<String>,
    portable: Option<PathBuf>,
    os: OsKind,
) -> Option<PathBuf> {
    let set = |name: &str| env(name).filter(|v| !v.is_empty());
    if let Some(dir) = flag.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if let Some(dir) = set("NLINK_HOME") {
        return Some(PathBuf::from(dir));
    }
    if let Some(dir) = portable {
        return Some(dir);
    }
    let base = match os {
        OsKind::Windows => PathBuf::from(set("APPDATA")?),
        OsKind::MacOs => Path::new(&set("HOME")?)
            .join("Library")
            .join("Application Support"),
        OsKind::Xdg => match set("XDG_CONFIG_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => Path::new(&set("HOME")?).join(".config"),
        },
    };
    Some(base.join(APP_DIR))
}

/// 기기 공용 설정 폴더 — 시스템 서비스로 도는 에이전트의 홈(로그인한 사용자가 없어도 있는 자리).
///
/// - Windows: `%ProgramData%\nexa-link`
/// - macOS: `/Library/Application Support/nexa-link`
/// - Linux: `/var/lib/nexa-link`(신원 · 허용 목록은 프로그램이 쓰는 상태라 `/etc`가 아니다 · systemd의
///   `StateDirectory=nexa-link`가 가리키는 자리와 같다)
pub fn system_home(env: impl Fn(&str) -> Option<String>, os: OsKind) -> Option<PathBuf> {
    match os {
        OsKind::Windows => {
            let base = env("PROGRAMDATA").filter(|v| !v.is_empty())?;
            Some(PathBuf::from(base).join(APP_DIR))
        }
        OsKind::MacOs => Some(PathBuf::from("/Library/Application Support").join(APP_DIR)),
        OsKind::Xdg => Some(PathBuf::from("/var/lib").join(APP_DIR)),
    }
}

fn to_hex(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// 신원을 읽는다. 없으면 `generate`로 새로 만들어 본인만 읽을 수 있는 파일로 적는다.
/// 있는데 읽을 수 없으면(깨짐) 덮어쓰지 않고 오류를 낸다 — 기기 ID가 조용히 바뀌면 안 된다.
pub fn load_or_create_identity(
    home: &Path,
    generate: impl FnOnce() -> [u8; 32],
) -> io::Result<[u8; 32]> {
    let path = home.join(IDENTITY_FILE);
    // 남이 읽었을 수 있는 키 · 남이 바꿔 놓았을 수 있는 키로는 뜨지 않는다.
    platform::check_guarded(&path, platform::Guard::Secret)?;
    match fs::File::open(&path) {
        Ok(mut file) => {
            let mut text = String::new();
            file.read_to_string(&mut text)?;
            from_hex(&text).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "identity file is damaged")
            })
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            platform::create_private_dir(home)?;
            let secret = generate();
            let mut file = platform::create_private_file(&path)?;
            file.write_all(to_hex(&secret).as_bytes())?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            Ok(secret)
        }
        Err(e) => Err(e),
    }
}

/// 허용 목록 파일을 읽는다. 없으면 빈 목록(아무도 붙지 못한다).
/// 한 줄이라도 틀리면 통째로 거부한다 — 반쯤 읽힌 허용 목록으로 서비스를 열지 않는다.
pub fn load_acl(home: &Path) -> io::Result<AccessList> {
    // 남이 쓸 수 있는 허용 목록은 "누가 붙어도 되는가"를 남이 정하게 둔다 — 읽지 않는다
    // (부르는 쪽은 읽지 못한 목록을 "아무도 허용 안 됨"으로 다룬다).
    platform::check_guarded(&home.join(ALLOW_FILE), platform::Guard::Ours)?;
    match fs::read_to_string(home.join(ALLOW_FILE)) {
        Ok(text) => AccessList::parse(&text)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(AccessList::new()),
        Err(e) => Err(e),
    }
}

/// 설정 파일을 통째로 바꿔 쓴다(`config --set`) — 허용 목록과 같은 방식: 본인만 읽는 임시 파일에 다 쓴 뒤
/// 이름을 바꾼다(쓰다 죽어도 앞의 파일이 남는다).
pub fn save_settings_text(home: &Path, text: &str) -> io::Result<()> {
    save_private_text(home, SETTINGS_FILE, text)
}

/// 링크 목록 파일의 글을 읽는다. 없으면 빈 글. 남이 쓸 수 있는 파일은 읽지 않는다 — 그 파일은 "이 PC가
/// 누구에게 붙고 어느 로컬 포트를 여는가"를 정한다.
pub fn load_links_text(home: &Path) -> io::Result<String> {
    platform::check_guarded(&home.join(LINKS_FILE), platform::Guard::Ours)?;
    match fs::read_to_string(home.join(LINKS_FILE)) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e),
    }
}

/// 링크 목록 파일을 통째로 바꿔 쓴다(쓰는 쪽은 떠 있는 에이전트 하나뿐이다 — 에이전트 잠금).
pub fn save_links_text(home: &Path, text: &str) -> io::Result<()> {
    save_private_text(home, LINKS_FILE, text)
}

/// 별칭 파일을 읽는다. 없으면 빈 목록. 남이 쓸 수 있는 파일은 읽지 않는다 — 그 파일은 "이 이름이 어느 기기인가"를
/// 정하므로, 남이 고치면 사용자가 엉뚱한 기기에 접속을 걸거나 엉뚱한 기기를 허용하게 된다.
/// 한 줄이라도 틀리면 통째로 거부한다.
pub fn load_aliases(home: &Path) -> io::Result<Aliases> {
    platform::check_guarded(&home.join(ALIAS_FILE), platform::Guard::Ours)?;
    match fs::read_to_string(home.join(ALIAS_FILE)) {
        Ok(text) => Aliases::parse(&text)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Aliases::new()),
        Err(e) => Err(e),
    }
}

/// 별칭 파일을 통째로 바꿔 쓴다(허용 목록과 같은 방식 · 부르는 쪽이 수정 잠금을 쥔다).
pub fn save_aliases(home: &Path, aliases: &Aliases) -> io::Result<()> {
    save_private_text(home, ALIAS_FILE, &aliases.to_text())
}

/// 홈 폴더의 글 파일 하나를 통째로 바꿔 쓴다 — 본인만 읽는 임시 파일에 다 쓴 뒤 이름을 바꾼다.
fn save_private_text(home: &Path, name: &str, text: &str) -> io::Result<()> {
    platform::create_private_dir(home)?;
    let tmp = home.join(format!("{name}.tmp-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let written = (|| {
        let mut file = platform::create_private_file(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, home.join(name))
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// 허용 목록 파일을 쓴다 — 임시 파일에 다 쓴 뒤 이름을 바꿔, 쓰다 죽어도 앞의 파일이 남게 한다.
pub fn save_acl(home: &Path, acl: &AccessList) -> io::Result<()> {
    platform::create_private_dir(home)?;
    let tmp = home.join(format!("{ALLOW_FILE}.tmp-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let written = (|| {
        let mut file = platform::create_private_file(&tmp)?;
        file.write_all(acl.to_text().as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, home.join(ALLOW_FILE))
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_home_is_a_fixed_device_wide_folder_per_os() {
        let none = |_: &str| None;
        assert_eq!(
            system_home(none, OsKind::Xdg),
            Some(PathBuf::from("/var/lib/nexa-link"))
        );
        assert_eq!(
            system_home(none, OsKind::MacOs),
            Some(PathBuf::from("/Library/Application Support/nexa-link"))
        );
        // Windows는 %ProgramData%가 있어야 한다(없으면 추측하지 않는다).
        assert_eq!(system_home(none, OsKind::Windows), None);
        let pd = |name: &str| (name == "PROGRAMDATA").then(|| "C:\\ProgramData".to_owned());
        assert_eq!(
            system_home(pd, OsKind::Windows),
            Some(PathBuf::from("C:\\ProgramData").join("nexa-link"))
        );
        // 사용자 환경(HOME · NLINK_HOME)은 보지 않는다.
        let user = |name: &str| matches!(name, "HOME" | "NLINK_HOME").then(|| "/u".to_owned());
        assert_eq!(
            system_home(user, OsKind::Xdg),
            Some(PathBuf::from("/var/lib/nexa-link"))
        );
    }

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    #[test]
    fn flag_beats_env_beats_default() {
        let e = [("NLINK_HOME", "/env"), ("HOME", "/h")];
        assert_eq!(
            resolve_home(Some("/flag"), env(&e), None, OsKind::Xdg),
            Some("/flag".into())
        );
        assert_eq!(
            resolve_home(None, env(&e), None, OsKind::Xdg),
            Some("/env".into())
        );
        assert_eq!(
            resolve_home(Some(""), env(&[("HOME", "/h")]), None, OsKind::Xdg),
            Some("/h/.config/nexa-link".into())
        );
    }

    /// 포터블 폴더는 명시한 것(--home · NLINK_HOME)에는 지고, 사용자 폴더는 이긴다.
    #[test]
    fn portable_folder_sits_between_explicit_and_default() {
        let port = || Some(PathBuf::from("/usb/nexa-link-data"));
        let e = [("NLINK_HOME", "/env"), ("HOME", "/h")];
        assert_eq!(
            resolve_home(Some("/flag"), env(&e), port(), OsKind::Xdg),
            Some("/flag".into())
        );
        assert_eq!(
            resolve_home(None, env(&e), port(), OsKind::Xdg),
            Some("/env".into())
        );
        for os in [OsKind::Windows, OsKind::MacOs, OsKind::Xdg] {
            // 사용자 폴더를 찾을 수 없는 환경(HOME 없음)에서도 포터블 폴더면 된다.
            assert_eq!(resolve_home(None, env(&[]), port(), os), port());
            assert_eq!(
                resolve_home(None, env(&[("HOME", "/h"), ("APPDATA", "/r")]), port(), os),
                port()
            );
        }
    }

    /// 표지 폴더는 실행 파일이 있는 폴더에서만 찾고, 폴더일 때만 쓴다.
    #[test]
    fn portable_home_is_the_folder_beside_the_program() {
        let exe = Path::new("/usb/tools/nexa-link");
        let want = Path::new("/usb/tools").join(PORTABLE_DIR);
        assert_eq!(portable_home(exe, |p| p == want).as_ref(), Some(&want));
        assert_eq!(portable_home(exe, |_| false), None);
        // 부모가 없는 경로(뿌리)는 옆 폴더도 없다.
        assert_eq!(portable_home(Path::new("/"), |_| true), None);
    }

    #[test]
    fn per_os_default_folder() {
        let e = [
            ("HOME", "/h"),
            ("APPDATA", "/roaming"),
            ("XDG_CONFIG_HOME", "/xdg"),
        ];
        assert_eq!(
            resolve_home(None, env(&e), None, OsKind::Windows),
            Some(Path::new("/roaming").join("nexa-link"))
        );
        assert_eq!(
            resolve_home(None, env(&e), None, OsKind::MacOs),
            Some("/h/Library/Application Support/nexa-link".into())
        );
        assert_eq!(
            resolve_home(None, env(&e), None, OsKind::Xdg),
            Some("/xdg/nexa-link".into())
        );
    }

    #[test]
    fn nowhere_to_put_it_is_none() {
        for os in [OsKind::Windows, OsKind::MacOs, OsKind::Xdg] {
            assert_eq!(
                resolve_home(None, env(&[("NLINK_HOME", "")]), None, os),
                None
            );
        }
    }

    #[test]
    fn hex_round_trip_and_rejects() {
        let mut key = [0u8; 32];
        for (i, b) in key.iter_mut().enumerate() {
            *b = (i * 7) as u8;
        }
        assert_eq!(from_hex(&to_hex(&key)), Some(key));
        assert_eq!(from_hex(&format!("{}\n", to_hex(&key))), Some(key));
        assert_eq!(from_hex("abcd"), None);
        assert_eq!(from_hex(&"zz".repeat(32)), None);
    }

    #[test]
    fn identity_is_created_once_then_reused_and_never_overwritten() {
        // 시험 산출물은 작업공간의 target/ 아래 한 폴더에만 둔다.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-home")
            .join(format!("unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let first = load_or_create_identity(&dir, || [9; 32]).expect("create");
        assert_eq!(first, [9; 32]);
        let again =
            load_or_create_identity(&dir, || panic!("must not generate again")).expect("reuse");
        assert_eq!(again, first);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join(IDENTITY_FILE))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        fs::write(dir.join(IDENTITY_FILE), "garbage").expect("damage");
        let damaged =
            load_or_create_identity(&dir, || panic!("must not replace a damaged identity"));
        assert_eq!(
            damaged.map_err(|e| e.kind()),
            Err(io::ErrorKind::InvalidData)
        );
        fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn acl_file_round_trips_and_damage_is_refused() {
        use nlink_core::acl::Decision;
        use nlink_core::id::PeerId;
        use nlink_core::service::Service;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-home")
            .join(format!("acl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(load_acl(&dir).expect("missing file").is_empty());
        let peer = PeerId::from_bytes([3; 32]);
        let mut acl = AccessList::new();
        acl.allow(peer, Service::Rdp);
        save_acl(&dir, &acl).expect("save");
        acl.allow(peer, Service::Ssh);
        save_acl(&dir, &acl).expect("save again");
        let back = load_acl(&dir).expect("load");
        assert_eq!(back.decide(&peer, Service::Ssh), Decision::Allow);
        assert_eq!(
            fs::read_dir(&dir).expect("dir").count(),
            1,
            "no temp file may be left behind"
        );
        fs::write(
            dir.join(ALLOW_FILE),
            format!("{}allow nonsense rdp\n", acl.to_text()),
        )
        .expect("damage");
        assert_eq!(
            load_acl(&dir).map(|_| ()).map_err(|e| e.kind()),
            Err(io::ErrorKind::InvalidData)
        );
        fs::remove_dir_all(&dir).expect("cleanup");
    }
}
