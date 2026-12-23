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
