//! Windows 실행 파일의 아이콘 · 버전 정보(T-92 ⑧) — 리소스 글과 래퍼 만들기를 OS와 상관없이 본다.
//! 실제로 실행 파일에 들어갔는지는 Windows에서만 알 수 있다(CI의 Windows 작업이 버전 정보를 읽어 알린다).

#[allow(dead_code)]
mod winres {
    include!("../../../packaging/windows/winres.rs");

    #[test]
    fn the_wrapper_carries_the_cargo_version_and_includes_the_resource_file() {
        let dir = std::env::temp_dir().join(format!("nlink-winres-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("scratch folder");
        let rc = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/windows/nexa-link.rc");
        let wrapper = write_wrapper(&dir, &rc, "nexa-link").expect("wrapper");
        let text = fs::read_to_string(&wrapper).expect("read");
        fs::remove_dir_all(&dir).expect("clean up");
        let ver = env!("CARGO_PKG_VERSION");
        let mut parts = ver.split('-').next().unwrap_or("").split('.');
        for name in ["MAJOR", "MINOR", "PATCH"] {
            let n = parts.next().expect("three numbers");
            assert!(
                text.contains(&format!("#define NLINK_VER_{name} {n}\n")),
                "{text}"
            );
        }
        assert!(text.contains(&format!("#define NLINK_VER_STR \"{ver}\"\n")));
        // 원본은 절대 경로 · 슬래시로 — rc.exe가 읽지 못하는 `\\?\` 접두와 역슬래시가 없다.
        let include = text.lines().last().expect("include line");
        assert!(include.starts_with("#include \"") && include.ends_with("/nexa-link.rc\""));
        assert!(
            !include.contains('\\') && !include.contains("//?/"),
            "{include}"
        );
    }
}

fn read(rel: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .replace("\r\n", "\n")
}

#[test]
fn each_executable_has_its_own_resource_file_with_its_own_name() {
    for (rc, exe, build) in [
        ("nexa-link.rc", "nexa-link.exe", "crates/nexa-link/build.rs"),
        (
            "nexa-link-ui.rc",
            "nexa-link-ui.exe",
            "crates/nlink-ui/build.rs",
        ),
    ] {
        let text = read(&format!("packaging/windows/{rc}"));
        assert!(
            text.contains(&format!("VALUE \"OriginalFilename\", \"{exe}\\0\"")),
            "{rc}"
        );
        assert!(
            text.contains("VALUE \"ProductName\",      \"Nexa Link\\0\""),
            "{rc}"
        );
        assert!(
            text.contains("VALUE \"CompanyName\",      \"SosomLab\\0\""),
            "{rc}"
        );
        assert!(text.contains("FILEVERSION     NLINK_VER_MAJOR,NLINK_VER_MINOR,NLINK_VER_PATCH,0"));
        assert!(
            text.contains("1 ICON \"../branding/nexa-link.ico\""),
            "{rc}"
        );
        // 리소스 컴파일러는 코드 페이지를 타므로 값은 ASCII만 둔다(주석은 `//` 줄).
        for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
            assert!(line.is_ascii(), "{rc}: {line}");
        }
        let build = read(build);
        let stem = exe.trim_end_matches(".exe");
        assert!(build.contains(&format!("embed_windows_resources(\"{rc}\", \"{stem}\")")));
    }
}

#[test]
fn other_systems_are_left_alone_and_a_missing_compiler_is_not_an_error() {
    let src = read("packaging/windows/winres.rs");
    let gate = src.find("!= Ok(\"windows\")").expect("the target check");
    let work = src.find("write_wrapper(&out_dir").expect("the work");
    assert!(gate < work, "the target check comes before any work");
    // 빌드를 멈추는 길이 없다 — 도구가 없으면 리소스 없이 짓는다.
    assert!(!src.contains("panic!") && !src.contains(".expect(") && !src.contains(".unwrap()"));
    // 아이콘은 ICO 머리(0 · 1 · 장 수)를 갖는다.
    let ico = include_bytes!("../../../packaging/branding/nexa-link.ico");
    assert_eq!(&ico[..4], [0, 0, 1, 0]);
}
