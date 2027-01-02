//! 실행 파일 두 개(제공 측 · 접속 측)를 한 PC에서 띄워 실제 전송으로 왕복시킨다(M2 끝 조건).
//!
//! - 격리 홈(`--home` = target/ 아래 임시 폴더) · loopback 주소만 · 릴레이 없음 · 화면 없음.
//! - 내가 띄운 프로세스만 끝낸다(Drop에서 kill).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_nexa-link");
const STEP: Duration = Duration::from_secs(30);

struct Agent {
    child: Child,
    lines: mpsc::Receiver<String>,
}

impl Agent {
    fn spawn(args: &[&str]) -> Self {
        let mut child = Command::new(BIN)
            .args(args)
            .env_remove("NLINK_HOME")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn agent");
        let stdout: ChildStdout = child.stdout.take().expect("stdout");
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self { child, lines }
    }

    /// `prefix`로 시작하는 줄이 나올 때까지 읽고 그 뒤쪽을 돌려준다. 그 전의 줄은 `seen`에 모은다.
    fn wait_line(&mut self, prefix: &str, seen: &mut Vec<String>) -> String {
        loop {
            let line = self.lines.recv_timeout(STEP).unwrap_or_else(|_| {
                panic!(
                    "no '{prefix}' line; saw {seen:?}; exit={:?}",
                    self.child.try_wait()
                )
            });
            if let Some(rest) = line.strip_prefix(prefix) {
                return rest.trim().to_owned();
            }
            seen.push(line);
        }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct TempHome(PathBuf);

impl TempHome {
    fn new(name: &str) -> Self {
        // 시험은 한 프로세스에서 나란히 돈다 — 이름이 겹쳐도 서로의 폴더를 지우지 않게 번호를 붙인다.
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("e2e-{}-{n}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Self(dir)
    }
    fn path(&self) -> &str {
        self.0.to_str().expect("utf-8 path")
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn agent_id(home: &TempHome) -> String {
    let out = Command::new(BIN)
        .args(["id", "--home", home.path()])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run id");
    assert!(
        out.status.success(),
        "id failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("utf-8")
        .trim()
        .to_owned()
}

/// 받은 것을 되돌리는 로컬 서비스.
fn echo_service() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind echo");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        for tcp in listener.incoming().map_while(Result::ok) {
            std::thread::spawn(move || {
                let mut rd = tcp.try_clone().expect("clone");
                let mut wr = tcp;
                let _ = std::io::copy(&mut rd, &mut wr);
                let _ = wr.shutdown(Shutdown::Write);
            });
        }
    });
    port
}

/// 접속 측을 띄우고 로컬 포워딩 주소를 돌려준다.
fn connect(home: &TempHome, peer: &str, service: &str, addr: &str) -> (Agent, String) {
    let mut agent = Agent::spawn(&[
        "connect",
        peer,
        service,
        "--port",
        "0",
        "--addr",
        addr,
        "--home",
        home.path(),
        "--bind",
        "127.0.0.1:0",
    ]);
    let line = agent.wait_line("forward ", &mut Vec::new());
    let local = line.split(' ').next().expect("forward address").to_owned();
    (agent, local)
}

fn round_trip(local: &str, payload: &[u8]) -> Vec<u8> {
    let mut app = TcpStream::connect(local).expect("connect local port");
    app.set_read_timeout(Some(STEP)).expect("timeout");
    let mut reader = app.try_clone().expect("clone");
    let read = std::thread::spawn(move || {
        let mut back = Vec::new();
        reader.read_to_end(&mut back).map(|_| back)
    });
    app.write_all(payload).expect("write");
    app.shutdown(Shutdown::Write).expect("shutdown");
    read.join().expect("reader thread").expect("read")
}

/// 거부된 연결에서 받은 바이트. 거부는 깨끗한 닫힘으로도, reset으로도 보일 수 있다
/// (읽지 않은 바이트가 남은 소켓을 닫으면 OS가 reset을 보낸다) — 어느 쪽이든 데이터는 0이어야 한다.
fn refused_bytes(local: &str, payload: &[u8]) -> usize {
    let mut app = TcpStream::connect(local).expect("connect local port");
    app.set_read_timeout(Some(STEP)).expect("timeout");
    let _ = app.write_all(payload);
    let mut back = Vec::new();
    match app.read_to_end(&mut back) {
        Ok(_) => back.len(),
        // Windows는 같은 일을 "연결이 중단됨"(10053)으로 알리기도 한다 — 끊긴 것이지 멈춘 것이 아니다.
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            ) =>
        {
            back.len()
        }
        Err(e) => panic!("refused connection must close, not hang: {e}"),
    }
}

#[test]
fn two_agents_carry_a_tcp_service_both_ways() {
    let (home_a, home_b, home_c) = (TempHome::new("a"), TempHome::new("b"), TempHome::new("c"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    assert_eq!(id_a.len(), 57);
    assert_ne!(id_a, id_b);
    assert_eq!(
        agent_id(&home_a),
        id_a,
        "identity must be stable across runs"
    );

    let port = echo_service();
    let service = format!("tcp:{port}");
    let allow = format!("{id_a}={service}");
    let mut exposer = Agent::spawn(&[
        "expose",
        "--allow",
        &allow,
        "--home",
        home_b.path(),
        "--bind",
        "127.0.0.1:0",
    ]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    assert!(seen.contains(&format!("id {id_b}")), "{seen:?}");
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();
    assert!(
        addr.starts_with("127.0.0.1:"),
        "must only listen where it was told: {seen:?}"
    );

    // 허용된 기기: 작은 것과 큰 것(8 MiB) 모두 그대로 돌아온다.
    let (mut conn, local) = connect(&home_a, &id_b, &service, &addr);
    assert!(
        local.starts_with("127.0.0.1:"),
        "local listener must be loopback: {local}"
    );
    assert_eq!(
        round_trip(&local, b"hello over a real tunnel"),
        b"hello over a real tunnel"
    );
    assert_eq!(
        conn.wait_line("path ", &mut Vec::new()).split(' ').next(),
        Some("direct")
    );
    let big: Vec<u8> = (0..8 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    assert!(
        round_trip(&local, &big) == big,
        "8 MiB must come back unchanged"
    );

    // 허용 목록에 없는 기기: 연결은 되지만 한 바이트도 오가지 않는다.
    let (_stranger, local_c) = connect(&home_c, &id_b, &service, &addr);
    assert_eq!(refused_bytes(&local_c, b"let me in"), 0);

    // 표준 입출력 프록시: 표준 출력에는 서비스의 바이트만 나온다.
    let mut proxy = Command::new(BIN)
        .args([
            "proxy",
            &id_b,
            &service,
            "--addr",
            &addr,
            "--home",
            home_a.path(),
            "--bind",
            "127.0.0.1:0",
        ])
        .env_remove("NLINK_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn proxy");
    let mut stdin = proxy.stdin.take().expect("stdin");
    stdin
        .write_all(b"SSH-2.0-over-stdio\r\n")
        .expect("write stdin");
    drop(stdin);
    let out = proxy.wait_with_output().expect("proxy output");
    assert_eq!(out.stdout, b"SSH-2.0-over-stdio\r\n");
    assert_eq!(out.status.code(), Some(0));

    // 프록시도 허용 목록을 넘지 못한다 — 표준 출력 0바이트 · 실패 종료.
    let denied = Command::new(BIN)
        .args([
            "proxy",
            &id_b,
            "ssh",
            "--addr",
            &addr,
            "--home",
            home_a.path(),
            "--bind",
            "127.0.0.1:0",
        ])
        .env_remove("NLINK_HOME")
        .stdin(Stdio::null())
        .output()
        .expect("run proxy");
    assert!(denied.stdout.is_empty());
    assert_eq!(denied.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&denied.stderr).contains("refused"));

    // 허용된 기기라도 허용 안 된 서비스는 열리지 않는다.
    let (_other, local_ssh) = connect(&home_a, &id_b, "ssh", &addr);
    assert_eq!(refused_bytes(&local_ssh, b"SSH-2.0-test\r\n"), 0);
}

#[test]
fn usage_errors_exit_with_2() {
    for args in [&["frobnicate"][..], &[], &["connect", "no_pe", "rdp"]] {
        let out = Command::new(BIN).args(args).output().expect("run");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("Usage:"));
    }
}

/// 별칭: 이름과 ID 앞부분은 명령을 받는 입구에서 전체 ID로 풀리고, 파일에는 전체 ID만 남는다.
/// 모르는 기기는 앞부분으로 가리킬 수 없다. 에이전트 없이 파일만 다룬다(망을 건드리지 않는다).
#[test]
fn a_name_or_the_start_of_an_id_stands_for_the_whole_id() {
    let home = TempHome::new("alias");
    let (office, other) = (TempHome::new("alias-b"), TempHome::new("alias-c"));
    let (office, other) = (agent_id(&office), agent_id(&other));
    let run = |args: &[&str]| {
        let out = Command::new(BIN)
            .args(args)
            .args(["--home", home.path()])
            .env_remove("NLINK_HOME")
            .output()
            .expect("run");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    // 이름을 하나도 붙이지 않은 PC: 보는 명령의 출력은 지금까지와 같다 — `allowed`는 파일 그대로다
    // (줄마다 줄바꿈 · 그대로 파일로 써도 읽힌다).
    assert_eq!(run(&["allow", &office, "ssh"]).0, Some(0));
    assert_eq!(run(&["allow", &other, "rdp,ssh"]).0, Some(0));
    let (_, out, _) = run(&["allowed"]);
    let allow_file = std::fs::read_to_string(home.0.join("allow.conf")).expect("allow.conf");
    assert_eq!(out, allow_file);
    assert_eq!(out.lines().count(), 2, "{out}");
    assert_eq!(run(&["revoke", &office]).0, Some(0));
    assert_eq!(run(&["revoke", &other]).0, Some(0));
    // 이름을 붙이고, 그 이름으로 허용한다 — 실제 기기를 한 줄 보이고 파일에는 전체 ID가 남는다.
    let (code, out, _) = run(&["alias", "Office", &office]);
    assert_eq!(
        (code, out.trim()),
        (Some(0), format!("office = {office}").as_str())
    );
    let (code, _, err) = run(&["allow", "office", "ssh"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains(&format!("office = {office}")), "{err}");
    let allow_file = std::fs::read_to_string(home.0.join("allow.conf")).expect("allow.conf");
    assert!(
        allow_file.contains(&format!("allow {office} ssh")),
        "{allow_file}"
    );
    assert!(
        !allow_file.contains("office"),
        "names never reach the allow list"
    );
    // 보여 주는 명령은 이름을 줄 끝의 주석으로만 단다(줄의 앞부분은 파일 형식 그대로).
    let (_, out, _) = run(&["allowed"]);
    assert!(
        out.contains(&format!("allow {office} ssh  # office\n")),
        "{out}"
    );
    // 모르는 기기는 앞부분으로 찾지 않는다 — 전체 ID로 한 번 알려 준 뒤에는 앞부분이 그 기기다.
    let short = &other[..10];
    let (code, _, err) = run(&["allow", short, "rdp"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("no device this PC knows starts with"), "{err}");
    assert_eq!(run(&["allow", &other, "rdp"]).0, Some(0));
    let (code, out, err) = run(&["revoke", short, "rdp"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("revoked"), "{out}");
    assert!(err.contains(&format!("{short} = {other}")), "{err}");
    // 목록: 붙인 이름은 파일 형식으로, 이름 없는 아는 기기는 주석으로.
    assert_eq!(run(&["allow", &other, "rdp"]).0, Some(0));
    let (_, out, _) = run(&["aliases"]);
    assert!(out.contains(&format!("alias office {office}\n")), "{out}");
    assert!(out.contains(&format!("# no name: {other}")), "{out}");
    // 너무 짧은 앞부분 · ID처럼 생긴 이름 · 없는 이름.
    assert!(run(&["allow", &other[..5], "rdp"]).2.contains("too short"));
    assert_eq!(run(&["alias", "nlab", &office]).0, Some(2));
    let (code, _, err) = run(&["connect", "nobody", "rdp"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("no device is named"), "{err}");
    // 링크 파일에 읽지 못한 줄이 있으면 앞부분은 풀지 않는다(그 줄의 기기와 겹치는지 알 수 없다) —
    // 붙인 이름과 전체 ID는 그대로 된다.
    std::fs::write(home.0.join("links.conf"), format!("link {other} rdp\n")).expect("links.conf");
    let (code, _, err) = run(&["revoke", short, "rdp"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("cannot be read"), "{err}");
    assert_eq!(run(&["allow", "office", "ssh"]).0, Some(0));
    assert_eq!(run(&["revoke", &other, "rdp"]).0, Some(0));
    let (code, out, err) = run(&["aliases"]);
    assert_eq!(code, Some(0), "listing names does not need the links file");
    assert!(out.contains("alias office "), "{out}");
    assert!(err.contains("not listed"), "{err}");
    std::fs::remove_file(home.0.join("links.conf")).expect("remove links.conf");
    // 이름을 떼도 허용은 그대로다(전체 ID로 적혀 있다) — 이름만 더는 풀리지 않는다.
    let (code, out, _) = run(&["unalias", "office"]);
    assert_eq!(code, Some(0));
    assert!(out.contains(&office), "{out}");
    assert_eq!(run(&["allow", "office", "rdp"]).0, Some(1));
    let (_, out, _) = run(&["allowed"]);
    assert!(out.contains(&format!("allow {office} ssh")), "{out}");
}

#[test]
fn connect_without_default_port_needs_port_flag() {
    let home = TempHome::new("p");
    let peer = agent_id(&home);
    let out = Command::new(BIN)
        .args(["connect", &peer, "ssh", "--home", home.path()])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--port"));
}

/// 직접 경로를 못 만들면 원인 후보를 알린다(DR-19 · docs/01 §4-5의 0단). 릴레이도 상대 주소도 없으면
/// 망을 건드리기 전에 끝나므로 빠르다.
#[test]
fn connect_failure_says_why() {
    let home = TempHome::new("why");
    let peer = agent_id(&TempHome::new("why-peer"));
    let out = Command::new(BIN)
        .args([
            "connect",
            &peer,
            "ssh",
            "--port",
            "0",
            "--home",
            home.path(),
        ])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("cause: there is no way to find the peer"),
        "{err}"
    );
    assert!(err.contains("'net.relay'"), "{err}");
}

/// 방금 복사한 실행 파일을 돌린다 — "Text file busy"면 잠깐 쉬고 다시 한다.
///
/// 시험은 한 프로세스에서 나란히 돈다: 복사하느라 실행 파일을 쓰기로 열어 둔 순간 다른 시험이 자식을
/// 띄우면, 그 자식이 exec 전까지 쓰기 fd를 물려받아 우리 exec가 ETXTBSY로 거절된다(Linux CI에서 가끔).
/// 제품이 아니라 시험의 사정이라 여기서만 다시 한다. 다른 오류는 그대로 실패한다.
trait OutputWhenNotBusy {
    fn output_when_not_busy(&mut self) -> std::process::Output;
}

impl OutputWhenNotBusy for Command {
    fn output_when_not_busy(&mut self) -> std::process::Output {
        for _ in 0..40 {
            match self.output() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                other => return other.expect("run the copied program"),
            }
        }
        panic!("the copied program stayed busy for 2 seconds");
    }
}

/// 포터블: 실행 파일 옆에 `nexa-link-data` 폴더가 있으면 신원이 거기에 생기고 사용자 폴더는 건드리지 않는다.
/// 폴더가 없으면 전처럼 사용자 폴더를 쓴다(여기서는 가짜 사용자 폴더 — 실제 폴더를 건드리지 않는다).
#[test]
fn a_data_folder_beside_the_program_makes_it_portable() {
    let sandbox = TempHome::new("portable");
    let dir = &sandbox.0;
    let user = dir.join("user");
    std::fs::create_dir_all(&user).expect("mkdir");
    let exe = dir.join(Path::new(BIN).file_name().expect("file name"));
    std::fs::copy(BIN, &exe).expect("copy program");
    let run_id = || {
        let out = Command::new(&exe)
            .arg("id")
            .env_remove("NLINK_HOME")
            .env("HOME", &user)
            .env("APPDATA", &user)
            .env("XDG_CONFIG_HOME", user.join(".config"))
            .output_when_not_busy();
        assert!(
            out.status.success(),
            "id failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        (
            String::from_utf8(out.stdout).expect("utf-8"),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let count_files = |root: &Path| {
        let mut stack = vec![root.to_path_buf()];
        let mut files = 0;
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).expect("read_dir").flatten() {
                if entry.path().is_dir() {
                    stack.push(entry.path());
                } else {
                    files += 1;
                }
            }
        }
        files
    };

    let data = dir.join("nexa-link-data");
    std::fs::create_dir(&data).expect("mkdir data");
    let (portable_id, note) = run_id();
    assert!(note.contains("using the portable folder"), "{note}");
    assert!(
        data.join("identity.key").is_file(),
        "identity beside the program"
    );
    assert_eq!(count_files(&user), 0, "nothing in the user's folder");
    assert_eq!(run_id().0, portable_id, "same device on the next run");

    // PATH에 건 연결로 실행해도 진짜 파일 옆을 본다 — 연결 옆에 심어 둔 폴더는 쓰지 않는다.
    #[cfg(unix)]
    {
        let links = dir.join("links");
        std::fs::create_dir_all(links.join("nexa-link-data")).expect("mkdir planted");
        let link = links.join("nexa-link");
        std::os::unix::fs::symlink(&exe, &link).expect("symlink");
        let out = Command::new(&link)
            .arg("id")
            .env_remove("NLINK_HOME")
            .env("HOME", &user)
            .env("XDG_CONFIG_HOME", user.join(".config"))
            .output_when_not_busy();
        assert_eq!(String::from_utf8_lossy(&out.stdout), portable_id);
        assert_eq!(count_files(&links.join("nexa-link-data")), 0);
    }

    // 표지 폴더를 치우면 사용자 폴더로 돌아간다 — 다른 기기다.
    std::fs::rename(&data, dir.join("put-away")).expect("rename");
    let (user_id, note) = run_id();
    assert!(note.is_empty(), "{note}");
    assert_ne!(user_id, portable_id);
    assert_eq!(count_files(&user), 1, "identity in the user's folder");
}

/// `proxy`(ssh의 ProxyCommand)도 같은 까닭을 알린다 — 표준 오류로만(표준 출력은 서비스 바이트의 통로다).
#[test]
fn proxy_failure_says_why_on_stderr_only() {
    let home = TempHome::new("pwhy");
    let peer = agent_id(&TempHome::new("pwhy-peer"));
    let out = Command::new(BIN)
        .args(["proxy", &peer, "ssh", "--home", home.path()])
        .env_remove("NLINK_HOME")
        .stdin(Stdio::null())
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("cause: there is no way to find the peer"),
        "{err}"
    );
    assert!(out.stdout.is_empty(), "stdout carries service bytes only");
}

/// `net.external_addr`로 적은 주소는 이 기기가 알리는 주소로 `doctor`에 보인다(`external` 줄). 잘못된 값은 설정 오류다.
#[test]
fn an_external_address_from_settings_is_listed_by_doctor() {
    let home = TempHome::new("ext");
    std::fs::create_dir_all(&home.0).expect("mkdir");
    let conf = home.0.join("settings.conf");
    std::fs::write(&conf, "net.external_addr=192.0.2.7:4242\n").expect("write");
    let out = Command::new(BIN)
        .args(["doctor", "--home", home.path(), "--bind", "127.0.0.1:0"])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run");
    let text = String::from_utf8_lossy(&out.stdout);
    // 듣는 주소가 아니므로 `listen`이 아니라 `external`로 나온다.
    assert!(text.contains("\nexternal 192.0.2.7:4242\n"), "{text}");
    assert!(!text.contains("listen 192.0.2.7"), "{text}");
    // 바깥 주소를 적었다고 loopback에만 묶인 끝점이 "닿아 있다"가 되지는 않는다.
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("cause: this device has no network address besides loopback"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    std::fs::write(&conf, "net.external_addr=0.0.0.0:4242\n").expect("write");
    let out = Command::new(BIN)
        .args(["doctor", "--home", home.path(), "--bind", "127.0.0.1:0"])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("net.external_addr"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `doctor` — loopback에만 묶으면 고장으로 알리고 1로 끝난다(망을 건드리지 않는 경우라 빠르다).
#[test]
fn doctor_reports_this_side_of_the_network() {
    let home = TempHome::new("doc");
    let lo = Command::new(BIN)
        .args(["doctor", "--home", home.path(), "--bind", "127.0.0.1:0"])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run");
    assert_eq!(lo.status.code(), Some(1));
    let err = String::from_utf8_lossy(&lo.stderr);
    assert!(
        err.contains("cause: this device has no network address besides loopback"),
        "{err}"
    );
    let out = String::from_utf8_lossy(&lo.stdout).into_owned();
    assert!(
        out.starts_with("id ") && out.contains("\nlisten 127.0.0.1:"),
        "{out}"
    );
}

/// `doctor` — `net.bind`의 포트를 다른 프로그램(떠 있는 `expose`)이 쓰고 있어도 같은 주소의 다른 포트로
/// 점검한다(T-80 — 전에는 "Failed to bind sockets"로 끝났다). 그렇게 했다는 것을 알린다.
#[test]
fn doctor_checks_from_another_port_when_the_bind_port_is_taken() {
    let home = TempHome::new("docb");
    let held = std::net::UdpSocket::bind("127.0.0.1:0").expect("hold a port");
    let taken = held.local_addr().expect("addr").to_string();
    let out = Command::new(BIN)
        .args(["doctor", "--home", home.path(), "--bind", &taken])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run");
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    );
    // 점검까지 갔다: loopback뿐이라는 까닭으로 1 — 묶지 못했다는 까닭으로 끝나지 않는다.
    assert_eq!(out.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stdout.starts_with("note: could not bind the net.bind address")
            && stdout.contains("\nid ")
            && stdout.contains("\nlisten 127.0.0.1:"),
        "{stdout}"
    );
    assert!(!stdout.contains(&format!("listen {taken}\n")), "{stdout}");
    assert!(
        stderr.contains("cause: this device has no network address besides loopback"),
        "{stderr}"
    );
    drop(held);
}

fn run_config(home: &TempHome, extra: &[&str]) -> std::process::Output {
    let mut args = vec!["config", "--home", home.path()];
    args.extend_from_slice(extra);
    Command::new(BIN)
        .args(&args)
        .env_remove("NLINK_HOME")
        .output()
        .expect("run config")
}

/// `acl.hours`: 시간대 밖이면 허용된 기기도 받지 않고, 안이면 평소대로 열린다.
#[test]
fn acl_hours_refuses_allowed_devices_outside_the_window() {
    // 지금(UTC)에서 `from`분 뒤부터 `to`분 뒤까지의 시간대 글.
    fn window(from: i64, to: i64) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs();
        let minute = i64::try_from(now / 60).expect("minutes");
        let at = |d: i64| {
            let m = (minute + d).rem_euclid(1440);
            format!("{:02}:{:02}", m / 60, m % 60)
        };
        format!("{}-{}Z", at(from), at(to))
    }
    let port = echo_service();
    let service = format!("tcp:{port}");
    for (hours, open) in [(window(120, 180), false), (window(-60, 60), true)] {
        let (home_a, home_b) = (TempHome::new("ha"), TempHome::new("hb"));
        let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
        run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
        std::fs::write(
            home_b.0.join("settings.conf"),
            format!("acl.hours={hours}\n"),
        )
        .expect("settings");
        let mut exposer =
            Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
        let mut seen = Vec::new();
        exposer.wait_line("ready", &mut seen);
        let addr = seen
            .iter()
            .find_map(|l| l.strip_prefix("listen "))
            .expect("listen line")
            .to_owned();
        let (_conn, local) = connect(&home_a, &id_b, &service, &addr);
        if open {
            assert_eq!(round_trip(&local, b"ping"), b"ping", "{hours}");
        } else {
            assert_eq!(refused_bytes(&local, b"ping"), 0, "{hours}");
        }
    }
}

/// 한 홈에 에이전트 하나(3-OS — 제어 통로가 없는 OS에서도 잠금은 걸린다): 둘째 `expose`는 아무 줄도
/// 찍지 않고 1로 끝나고, 먼저 뜬 것이 끝나면 다시 띄울 수 있다.
#[test]
fn second_expose_with_the_same_home_is_refused_until_the_first_ends() {
    let home = TempHome::new("lk");
    let _ = agent_id(&home);
    let args = ["expose", "--home", home.path(), "--bind", "127.0.0.1:0"];
    let mut first = Agent::spawn(&args);
    first.wait_line("ready", &mut Vec::new());

    let second = Command::new(BIN)
        .args(args)
        .env_remove("NLINK_HOME")
        .output()
        .expect("run second expose");
    assert_eq!(second.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&second.stderr).contains("already running"));
    assert!(second.stdout.is_empty());

    first.child.kill().expect("kill");
    first.child.wait().expect("wait");
    let mut again = Agent::spawn(&args);
    again.wait_line("ready", &mut Vec::new());
}

/// 제어 통로는 한 줄짜리 바른 요청에만 답한다 — 모르는 요청은 오류 한 줄, 긴 요청 · 끝나지 않는 요청은
/// 답 없이 닫는다(붙잡히지 않는다). 그 뒤에도 통로는 살아 있다.
#[cfg(unix)]
#[test]
fn control_channel_drops_long_and_unfinished_requests() {
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::UnixStream;
    let home = TempHome::new("cc");
    let _ = agent_id(&home);
    let mut exposer = Agent::spawn(&["expose", "--home", home.path(), "--bind", "127.0.0.1:0"]);
    exposer.wait_line("ready", &mut Vec::new());
    let sock = std::path::Path::new(home.path()).join("control.sock");
    let ask = |request: &[u8]| -> (String, std::time::Duration) {
        let started = std::time::Instant::now();
        let mut stream = UnixStream::connect(&sock).expect("connect");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .expect("timeout");
        // 서버가 먼저 닫으면 쓰기가 실패할 수 있다 — 보는 것은 답이다.
        let _ = stream.write_all(request);
        let mut reply = String::new();
        let _ = stream.read_to_string(&mut reply);
        (reply, started.elapsed())
    };

    let (unknown, _) = ask(b"nlctl 1 restart\n");
    assert_eq!(unknown, "err unknown control request\n");
    let (other_version, _) = ask(b"nlctl 9 status\n");
    assert!(
        other_version.starts_with("err unsupported control version 9"),
        "{other_version}"
    );

    // 상한(256바이트)을 넘는 줄: 줄바꿈이 있어도 답하지 않는다.
    let mut long = vec![b'x'; 400];
    long.push(b'\n');
    let (reply, _) = ask(&long);
    assert_eq!(reply, "");

    // 줄을 끝내지 않는 요청: 기다림 상한(3초) 뒤 답 없이 닫힌다.
    let (reply, took) = ask(b"nlctl 1 sta");
    assert_eq!(reply, "");
    assert!(took < std::time::Duration::from_secs(8), "{took:?}");

    assert!(run_ok(&["status", "--home", home.path()]).contains("sessions 0"));
}

/// 제어 통로의 쓰기 요청 — 떠 있는 에이전트가 허용 목록을 고치고(`allow` · `revoke`) 보여 준다(`allowed`).
/// 명령줄의 `allow` · `revoke`도 에이전트가 떠 있으면 이 길로 간다(출력은 그대로).
#[cfg(unix)]
#[test]
fn control_channel_edits_and_lists_the_allow_list() {
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::UnixStream;
    let home = TempHome::new("cw");
    let _ = agent_id(&home);
    let peer = agent_id(&TempHome::new("cw-peer"));
    let mut exposer = Agent::spawn(&["expose", "--home", home.path(), "--bind", "127.0.0.1:0"]);
    exposer.wait_line("ready", &mut Vec::new());
    let sock = std::path::Path::new(home.path()).join("control.sock");
    let ask = |request: String| -> String {
        let mut stream = UnixStream::connect(&sock).expect("connect");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .expect("timeout");
        stream.write_all(request.as_bytes()).expect("write");
        let mut reply = String::new();
        let _ = stream.read_to_string(&mut reply);
        reply
    };

    assert_eq!(ask("nlctl 1 allowed\n".to_owned()), "ok 1\nend\n");
    // 더하기: 바뀐 것만 답한다 — 같은 요청을 다시 하면 바뀐 것이 없다.
    let add = format!("nlctl 1 allow {peer} ssh,tcp:8080\n");
    assert_eq!(
        ask(add.clone()),
        "ok 1\nchanged ssh\nchanged tcp:8080\nend\n"
    );
    assert_eq!(ask(add), "ok 1\nend\n");
    assert_eq!(
        ask("nlctl 1 allowed\n".to_owned()),
        format!("ok 1\nrule allow {peer} ssh,tcp:8080\nend\n")
    );
    // 파일에도 그대로 있다(명령줄이 읽는 것과 같은 파일).
    let listed = run_ok(&["allowed", "--home", home.path()]);
    assert!(
        listed.contains(&format!("allow {peer} ssh,tcp:8080")),
        "{listed}"
    );

    // 명령줄도 같은 길로 가고 출력은 전과 같다.
    let out = run_ok(&["allow", &peer, "rdp", "--for", "1h", "--home", home.path()]);
    assert!(
        out.starts_with("allowed ") && out.contains(" rdp for 1h"),
        "{out}"
    );
    let out = run_ok(&["revoke", &peer, "ssh", "--home", home.path()]);
    assert!(
        out.starts_with("revoked ") && out.trim_end().ends_with(" ssh"),
        "{out}"
    );

    // 서비스가 한 요청의 상한(8개)보다 많아도 명령줄은 나눠 시킨다 — 에이전트가 떠 있다고 거절되지 않는다.
    let many: Vec<String> = (0..9).map(|i| format!("tcp:{}", 9100 + i)).collect();
    let list = many.join(",");
    let out = run_ok(&["allow", &peer, &list, "--home", home.path()]);
    assert_eq!(out.lines().count(), 9, "{out}");
    let listed = ask("nlctl 1 allowed\n".to_owned());
    for service in &many {
        assert!(listed.contains(service.as_str()), "{service}: {listed}");
    }
    let out = run_ok(&["revoke", &peer, &list, "--home", home.path()]);
    assert_eq!(out.lines().count(), 9, "{out}");
    assert!(!ask("nlctl 1 allowed\n".to_owned()).contains("tcp:91"));

    // 통째로 빼기 · 다시 빼면 바뀐 것이 없다.
    let drop_all = format!("nlctl 1 revoke {peer}\n");
    assert_eq!(ask(drop_all.clone()), "ok 1\nchanged *\nend\n");
    assert_eq!(ask(drop_all), "ok 1\nend\n");
    assert_eq!(ask("nlctl 1 allowed\n".to_owned()), "ok 1\nend\n");

    // 모양이 틀린 쓰기 요청은 아무것도 바꾸지 않고 오류 한 줄.
    for bad in [
        "nlctl 1 allow not-an-id ssh\n".to_owned(),
        format!("nlctl 1 allow {peer}\n"),
        format!("nlctl 1 allow {peer} ssh 0\n"),
    ] {
        assert_eq!(ask(bad.clone()), "err malformed control message\n", "{bad}");
    }
    assert_eq!(ask("nlctl 1 allowed\n".to_owned()), "ok 1\nend\n");
}

/// 에이전트가 떠 있지 않으면 `allow` · `revoke`는 전처럼 파일을 직접 고친다.
#[test]
fn allow_and_revoke_work_without_a_running_agent() {
    let home = TempHome::new("nw");
    let _ = agent_id(&home);
    let peer = agent_id(&TempHome::new("nw-peer"));
    let out = run_ok(&["allow", &peer, "ssh", "--home", home.path()]);
    assert!(
        out.starts_with("allowed ") && out.trim_end().ends_with(" ssh"),
        "{out}"
    );
    assert!(run_ok(&["allowed", "--home", home.path()]).contains(&format!("allow {peer} ssh")));
    let out = run_ok(&["revoke", &peer, "--home", home.path()]);
    assert!(out.starts_with("revoked "), "{out}");
    assert!(!run_ok(&["allowed", "--home", home.path()]).contains(&peer));
}

/// 연결 수 상한을 실제 전송으로 넘겨 본다: 허용 목록에 없는 기기의 자리(`acl.max_unknown_conns`)가 차면
/// 다음 모르는 기기의 연결은 받자마자 닫히고, 그래도 허용된 기기는 붙는다(모르는 기기가 밀어내지 못한다).
#[test]
fn strangers_beyond_the_limit_are_cut_off_but_allowed_devices_still_connect() {
    let (home_a, home_b) = (TempHome::new("la"), TempHome::new("lb"));
    let (home_c, home_d) = (TempHome::new("lc"), TempHome::new("ld"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    let port = echo_service();
    let service = format!("tcp:{port}");
    std::fs::write(
        Path::new(home_b.path()).join("settings.conf"),
        "acl.max_unknown_conns=1\n",
    )
    .expect("write settings");
    run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
    let mut exposer = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();

    // 첫 모르는 기기: 자리를 잡는다 — 연결은 유지되고 서비스는 거절된다.
    let (mut first, local_c) = connect(&home_c, &id_b, &service, &addr);
    assert_eq!(refused_bytes(&local_c, b"let me in"), 0);
    // 둘째 모르는 기기: 자리가 없어 받자마자 닫힌다 → 접속 측은 터널이 끝났다고 보고 다시 잇기를 시작한다.
    let (mut second, _local_d) = connect(&home_d, &id_b, &service, &addr);
    second.wait_line("reconnecting", &mut Vec::new());
    // 첫 기기의 연결은 그대로다(밀려나지 않았다).
    assert!(first.child.try_wait().expect("try_wait").is_none());
    assert_eq!(refused_bytes(&local_c, b"still here"), 0);
    // 허용된 기기는 모르는 기기의 자리와 상관없이 붙어서 왕복한다.
    let (_friend, local_a) = connect(&home_a, &id_b, &service, &addr);
    assert_eq!(round_trip(&local_a, b"friends get in"), b"friends get in");
}

/// 남이 읽을 수 있는 신원 키 · 남이 쓸 수 있는 허용 목록 · 설정 파일은 쓰지 않는다(까닭과 고치는 법을 말한다).
#[cfg(unix)]
#[test]
fn files_other_users_could_touch_are_refused() {
    use std::os::unix::fs::PermissionsExt as _;
    let home = TempHome::new("pm");
    let id = agent_id(&home);
    let dir = std::path::Path::new(home.path());
    let chmod = |name: &str, mode: u32| {
        std::fs::set_permissions(dir.join(name), std::fs::Permissions::from_mode(mode))
            .expect("chmod");
    };
    // 신원 키: 남이 읽을 수 있으면 거절 → 되돌리면 같은 ID.
    chmod("identity.key", 0o644);
    let err = run_err(&["id", "--home", home.path()]);
    assert!(
        err.contains("readable by other users") && err.contains("chmod 600"),
        "{err}"
    );
    chmod("identity.key", 0o600);
    assert_eq!(agent_id(&home), id);
    // 허용 목록: 남이 쓸 수 있으면 읽지 않는다.
    let peer = agent_id(&TempHome::new("pm-peer"));
    run_ok(&["allow", &peer, "ssh", "--home", home.path()]);
    chmod("allow.conf", 0o666);
    let err = run_err(&["allowed", "--home", home.path()]);
    assert!(err.contains("writable by other users"), "{err}");
    chmod("allow.conf", 0o600);
    assert!(run_ok(&["allowed", "--home", home.path()]).contains(&peer));
    // 설정 파일: 손으로 만든 0644는 받고, 모르는 남이 쓸 수 있으면 거절.
    std::fs::write(dir.join("settings.conf"), "acl.recheck_secs=7\n").expect("write settings");
    chmod("settings.conf", 0o644);
    assert!(run_ok(&["config", "--home", home.path()]).contains("acl.recheck_secs=7"));
    chmod("settings.conf", 0o666);
    let err = run_err(&["config", "--home", home.path()]);
    assert!(err.contains("writable by other users"), "{err}");
    // 남이 쓸 수 있는 폴더에는 신원을 새로 만들지도 않는다(파일이 아직 없어도 폴더를 본다).
    let open = format!("{}/open", home.path());
    std::fs::create_dir(&open).expect("mkdir");
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).expect("chmod");
    let err = run_err(&["id", "--home", &open]);
    assert!(err.contains("folder is writable by other users"), "{err}");
    assert!(!std::path::Path::new(&open).join("identity.key").exists());
}

/// 한 번도 쓰지 않은 홈(폴더가 아직 없다)에서 `allow`부터 해도 된다 — 수정 잠금이 폴더보다 먼저
/// 필요해져서 실패하던 적이 있다.
#[test]
fn allow_works_in_a_home_that_does_not_exist_yet() {
    let home = TempHome::new("nh");
    let peer = agent_id(&TempHome::new("nh-peer"));
    let fresh = format!("{}/not-made-yet", home.path());
    assert!(!std::path::Path::new(&fresh).exists());
    let out = run_ok(&["allow", &peer, "ssh", "--home", &fresh]);
    assert!(out.starts_with("allowed "), "{out}");
    assert!(run_ok(&["allowed", "--home", &fresh]).contains(&format!("allow {peer} ssh")));
    // 없는 홈에서 회수부터 해도 오류가 아니다(뺄 것이 없을 뿐).
    let other = format!("{}/also-not-made", home.path());
    run_ok(&["revoke", &peer, "--home", &other]);
}

/// 강제로 죽은 에이전트가 남긴 잠금 파일 · 소켓 파일은 다음 `expose`를 막지 않는다.
#[cfg(unix)]
#[test]
fn expose_starts_again_after_the_previous_one_was_killed() {
    let home = TempHome::new("sk");
    let _ = agent_id(&home);
    let mut first = Agent::spawn(&["expose", "--home", home.path(), "--bind", "127.0.0.1:0"]);
    first.wait_line("ready", &mut Vec::new());
    first.child.kill().expect("kill");
    first.child.wait().expect("wait");
    let dir = std::path::Path::new(home.path());
    assert!(
        dir.join("control.sock").exists(),
        "a killed agent leaves its socket file"
    );

    let mut second = Agent::spawn(&["expose", "--home", home.path(), "--bind", "127.0.0.1:0"]);
    second.wait_line("ready", &mut Vec::new());
    assert!(run_ok(&["status", "--home", home.path()]).contains("sessions 0"));
    assert_eq!(run_ok(&["stop", "--home", home.path()]), "stopped\n");
}

/// `stop`: 떠 있는 `expose`가 종료 코드 0으로 끝나고 통로 흔적을 치운다 — 끝난 뒤의 `stop` · `status`는 오류.
/// 제어 통로는 유닉스 소켓(macOS · Linux)과 이름 있는 파이프(Windows) 둘 다 이 시험을 지난다.
#[test]
fn stop_shuts_the_running_expose_down_cleanly() {
    let home = TempHome::new("st");
    let _ = agent_id(&home);
    let mut exposer = Agent::spawn(&["expose", "--home", home.path(), "--bind", "127.0.0.1:0"]);
    exposer.wait_line("ready", &mut Vec::new());

    // 같은 홈으로 하나 더 띄우면 끝점을 만들기 전에 거절된다(먼저 뜬 것은 그대로).
    let second = Command::new(BIN)
        .args(["expose", "--home", home.path(), "--bind", "127.0.0.1:0"])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run second expose");
    assert_eq!(second.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&second.stderr).contains("already running"));
    assert!(
        second.stdout.is_empty(),
        "second expose printed an id/ready line"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let sock = std::path::Path::new(home.path()).join("control.sock");
        let mode = std::fs::metadata(&sock)
            .expect("socket")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert!(run_ok(&["status", "--home", home.path()]).contains("sessions 0"));

    let out = run_ok(&["stop", "--home", home.path()]);
    assert_eq!(out, "stopped\n");
    // `stopped`가 찍혔으면 통로는 이미 없다. 프로세스도 곧 0으로 끝난다.
    let mut code = None;
    for _ in 0..100 {
        if let Some(status) = exposer.child.try_wait().expect("try_wait") {
            code = status.code();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(code, Some(0));
    let trace = if cfg!(windows) {
        "control.pipe"
    } else {
        "control.sock"
    };
    assert!(!std::path::Path::new(home.path()).join(trace).exists());

    for cmd in ["stop", "status"] {
        let again = Command::new(BIN)
            .args([cmd, "--home", home.path()])
            .env_remove("NLINK_HOME")
            .output()
            .expect("run");
        assert_eq!(again.status.code(), Some(1), "{cmd}");
        assert!(String::from_utf8_lossy(&again.stderr).contains("no running"));
    }
}

/// `status`: 떠 있는 `expose`가 열린 세션을 알려 준다 — 열려 있는 동안만 보이고, 에이전트가 없으면 오류.
#[test]
fn status_lists_open_sessions_of_the_running_expose() {
    use std::io::{Read as _, Write as _};
    let (home_a, home_b) = (TempHome::new("sa"), TempHome::new("sb"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    let port = echo_service();
    let service = format!("tcp:{port}");

    // 떠 있는 에이전트가 없으면 종료 코드 1.
    let none = Command::new(BIN)
        .args(["status", "--home", home_b.path()])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run status");
    assert_eq!(none.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&none.stderr).contains("no running"));

    run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
    let mut exposer = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();
    let idle = run_ok(&["status", "--home", home_b.path()]);
    assert!(idle.contains(&format!("id {id_b}\n")), "{idle}");
    assert!(idle.contains("\nsessions 0\n"), "{idle}");
    assert!(
        idle.contains(concat!("\nversion ", env!("CARGO_PKG_VERSION"), "\n")),
        "{idle}"
    );

    // 세션 하나를 열어 둔 채로 묻는다.
    let (_conn, local) = connect(&home_a, &id_b, &service, &addr);
    let mut app = std::net::TcpStream::connect(&local).expect("connect local");
    app.write_all(b"ping").expect("write");
    let mut back = [0u8; 4];
    app.read_exact(&mut back).expect("echo");
    let open = run_ok(&["status", "--home", home_b.path()]);
    assert!(open.contains("\nsessions 1\n"), "{open}");
    assert!(
        open.contains(&format!("session {id_a} {service} tcp ")),
        "{open}"
    );

    // 닫으면 사라진다.
    drop(app);
    let mut closed = String::new();
    for _ in 0..100 {
        closed = run_ok(&["status", "--home", home_b.path()]);
        if closed.contains("\nsessions 0\n") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(closed.contains("\nsessions 0\n"), "{closed}");
}

/// `expose --background`: 뒤에서 돌게 띄우고 곧 돌아온다 — 띄운 명령이 끝난 뒤에도 `status`가 답하고,
/// 같은 홈으로 또 띄우면 거절하고, `stop`으로 끝난다. 곧바로 끝나는 경우(틀린 설정)는 실패로 알린다.
#[test]
fn expose_in_the_background_returns_once_the_agent_answers() {
    let home = TempHome::new("bg");
    let id = agent_id(&home);
    // 뒤에서 도는 것은 이 시험의 자식이 아니다 — 중간에 실패해도 남지 않게 끝에 멈춘다.
    struct StopAtEnd<'a>(&'a str);
    impl Drop for StopAtEnd<'_> {
        fn drop(&mut self) {
            let _ = Command::new(BIN)
                .args(["stop", "--home", self.0])
                .env_remove("NLINK_HOME")
                .output();
        }
    }
    let _stop = StopAtEnd(home.path());
    // 출력은 파이프가 아니라 파일로 받는다 — Windows에서는 뒤에서 도는 프로그램이 띄운 쪽의 파이프
    // 핸들을 물려받아, 파이프로 받으면 그것이 끝날 때까지 읽기가 끝나지 않는다(T-87).
    let dir = std::path::Path::new(home.path());
    let start = || {
        let (out, err) = (dir.join("bg.out"), dir.join("bg.err"));
        let file =
            |path: &std::path::Path| std::fs::File::create(path).expect("create output file");
        let status = Command::new(BIN)
            .args(["expose", "--background", "--home", home.path()])
            .args(["--bind", "127.0.0.1:0"])
            .env_remove("NLINK_HOME")
            .stdin(Stdio::null())
            .stdout(file(&out))
            .stderr(file(&err))
            .status()
            .expect("run expose --background");
        let text =
            |path: &std::path::Path| std::fs::read_to_string(path).expect("read output file");
        (status.code(), text(&out), text(&err))
    };
    let (code, out, err) = start();
    assert_eq!(code, Some(0), "{out} {err}");
    assert_eq!(out, format!("started {id}\n"));
    let status = run_ok(&["status", "--home", home.path()]);
    assert!(status.contains(&format!("id {id}\n")), "{status}");
    // 이미 떠 있으면 또 띄우지 않는다.
    let (code, _, err) = start();
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("already running"), "{err}");
    assert_eq!(run_ok(&["stop", "--home", home.path()]), "stopped\n");

    // 곧바로 끝나면(틀린 설정 파일) 떴다고 하지 않는다.
    std::fs::write(
        std::path::Path::new(home.path()).join("settings.conf"),
        "path.direct_wait_secs=soon\n",
    )
    .expect("write settings");
    let (code, _, err) = start();
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("ended right away"), "{err}");
}

/// `link`: 떠 있는 `expose`가 나가는 접속을 맡는다 — 둘째 프로그램 없이 상대의 서비스가 로컬 포트로 오고,
/// `status`에 보이고, `unlink`로 거두면 포트가 닫힌다. 양쪽 모두 `expose`만 떠 있다.
#[test]
fn a_running_expose_takes_outgoing_links() {
    let (home_a, home_b) = (TempHome::new("la"), TempHome::new("lb"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    let service = format!("tcp:{}", echo_service());
    run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
    let mut b = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    b.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();

    // 에이전트가 없으면 맡길 곳이 없다.
    let none = Command::new(BIN)
        .args([
            "link",
            &id_b,
            &service,
            "--port",
            "0",
            "--home",
            home_a.path(),
        ])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run link");
    assert_eq!(none.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&none.stderr).contains("no running"));

    let mut a = Agent::spawn(&["expose", "--home", home_a.path(), "--bind", "127.0.0.1:0"]);
    a.wait_line("ready", &mut Vec::new());
    let link = |extra: &[&str]| {
        let mut args = vec!["link", id_b.as_str(), service.as_str()];
        args.extend_from_slice(extra);
        args.extend_from_slice(&["--addr", addr.as_str(), "--home", home_a.path()]);
        run_ok(&args)
    };
    let made = link(&["--port", "0"]);
    let words: Vec<&str> = made.split_whitespace().collect();
    assert_eq!(
        &words[..3],
        ["link", id_b.as_str(), service.as_str()],
        "{made}"
    );
    let local = words[3].to_owned();
    assert!(local.starts_with("127.0.0.1:"), "{made}");

    // 로컬 포트는 곧바로 열려 있다 — 붙는 동안 들어온 연결은 기다렸다가 이어진다.
    assert_eq!(
        round_trip(&local, b"through the agent"),
        b"through the agent"
    );
    let status = run_ok(&["status", "--home", home_a.path()]);
    assert!(
        status.contains(&format!("link {id_b} {service} {local} direct\n")),
        "{status}"
    );
    // 길은 열렸는데 상대가 허용하지 않은 서비스는 써 보면 드러난다 — `direct`가 아니라 `refused`.
    let made = run_ok(&[
        "link",
        &id_b,
        "tcp:9",
        "--port",
        "0",
        "--addr",
        &addr,
        "--home",
        home_a.path(),
    ]);
    let denied_at = made.split_whitespace().nth(3).expect("address").to_owned();
    assert_eq!(refused_bytes(&denied_at, b"x"), 0);
    let mut status = String::new();
    for _ in 0..100 {
        status = run_ok(&["status", "--home", home_a.path()]);
        if status.contains(&format!("link {id_b} tcp:9 {denied_at} refused\n")) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        status.contains(&format!("link {id_b} tcp:9 {denied_at} refused\n")),
        "{status}"
    );
    run_ok(&["unlink", &id_b, "tcp:9", "--home", home_a.path()]);

    // 같은 것을 또 청하면 있는 것을 알려 주고, 다른 포트로 청하면 거절한다.
    let again = link(&[]);
    assert!(again.contains(&format!(" {local} ")), "{again}");
    let moved = Command::new(BIN)
        .args([
            "link",
            &id_b,
            &service,
            "--port",
            "1",
            "--home",
            home_a.path(),
        ])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run link");
    assert_eq!(moved.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&moved.stderr).contains("already linked"));

    // 에이전트가 다시 떠도 링크는 같은 포트로 되살아난다(`links.conf`).
    run_ok(&["stop", "--home", home_a.path()]);
    drop(a);
    let mut a = Agent::spawn(&["expose", "--home", home_a.path(), "--bind", "127.0.0.1:0"]);
    a.wait_line("ready", &mut Vec::new());
    let status = run_ok(&["status", "--home", home_a.path()]);
    assert!(
        status.contains(&format!("link {id_b} {service} {local} ")),
        "{status}"
    );
    assert_eq!(round_trip(&local, b"after a restart"), b"after a restart");

    // 거두면 목록에서 빠지고 로컬 포트가 닫힌다.
    let gone = run_ok(&["unlink", &id_b, "--home", home_a.path()]);
    assert_eq!(gone, format!("unlinked {id_b} {service}\n"));
    let status = run_ok(&["status", "--home", home_a.path()]);
    assert!(!status.contains("\nlink "), "{status}");
    let mut closed = false;
    for _ in 0..100 {
        if TcpStream::connect(&local).is_err() {
            closed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(closed, "local port stays open after unlink");
    // 거둔 것은 파일에서도 빠진다 — 다시 떠도 돌아오지 않는다.
    let file = std::path::Path::new(home_a.path()).join("links.conf");
    assert_eq!(std::fs::read_to_string(&file).expect("links.conf"), "");

    // 사람이 고치다 틀린 줄은 버리지 않는다 — 다음에 파일을 다시 써도 그대로 남는다.
    run_ok(&["stop", "--home", home_a.path()]);
    drop(a);
    std::fs::write(&file, "link someone rdp 13389\n").expect("write links.conf");
    let mut a = Agent::spawn(&["expose", "--home", home_a.path(), "--bind", "127.0.0.1:0"]);
    a.wait_line("ready", &mut Vec::new());
    link(&["--port", "0"]);
    let saved = std::fs::read_to_string(&file).expect("links.conf");
    // 포트를 다른 프로그램이 쥐고 있어 되살리지 못한 링크는 `stopped`로 보이고, 거두면 파일에서 빠진다.
    run_ok(&["stop", "--home", home_a.path()]);
    drop(a);
    let held = TcpListener::bind("127.0.0.1:0").expect("hold a port");
    let port = held.local_addr().expect("addr").port();
    std::fs::write(&file, format!("link {id_b} ssh {port}\n")).expect("write links.conf");
    let mut a = Agent::spawn(&["expose", "--home", home_a.path(), "--bind", "127.0.0.1:0"]);
    a.wait_line("ready", &mut Vec::new());
    let status = run_ok(&["status", "--home", home_a.path()]);
    assert!(
        status.contains(&format!("link {id_b} ssh 127.0.0.1:{port} stopped\n")),
        "{status}"
    );
    assert_eq!(
        run_ok(&["unlink", &id_b, "ssh", "--home", home_a.path()]),
        format!("unlinked {id_b} ssh\n")
    );
    assert_eq!(std::fs::read_to_string(&file).expect("links.conf"), "");
    assert!(
        saved.starts_with(&format!("link {id_b} {service} ")),
        "{saved}"
    );
    assert!(saved.ends_with("\nlink someone rdp 13389\n"), "{saved}");
    run_ok(&["stop", "--home", home_a.path()]);
}

/// 접속 기록 파일(`audit.file`): 거절과 성공이 시각 · 줄이지 않은 기기 ID와 함께 남는다.
#[test]
fn audit_file_records_refusals_and_sessions_with_full_ids() {
    let (home_a, home_b) = (TempHome::new("aa"), TempHome::new("ab"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    let port = echo_service();
    let service = format!("tcp:{port}");
    std::fs::write(home_b.0.join("settings.conf"), "audit.file=audit.log\n").expect("settings");

    let mut exposer = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();
    let (_conn, local) = connect(&home_a, &id_b, &service, &addr);
    assert_eq!(refused_bytes(&local, b"not yet"), 0);
    run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
    assert_eq!(round_trip(&local, b"hello"), b"hello");

    // 기록은 스트림이 끝난 뒤에 쓰인다 — 두 줄이 다 나올 때까지 잠깐 기다린다.
    let file = home_b.0.join("audit.log");
    let mut text = String::new();
    for _ in 0..100 {
        text = std::fs::read_to_string(&file).unwrap_or_default();
        if text.contains("reply=Denied") && text.contains("reply=Ok") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let denied = text
        .lines()
        .find(|l| l.contains("reply=Denied"))
        .expect(&text);
    let ok = text.lines().find(|l| l.contains("reply=Ok")).expect(&text);
    for line in [denied, ok] {
        assert!(
            line.contains(&format!("peer={id_a} service={service}")),
            "{line}"
        );
        // 맨 앞은 UTC 시각(예: 2026-12-24T04:35:00Z).
        let stamp = line.split(' ').next().expect("stamp");
        assert!(
            stamp.len() == 20 && stamp.ends_with('Z') && stamp.contains('T'),
            "{line}"
        );
    }
    assert!(ok.contains("sent=5 received=5"), "{ok}");
}

/// 기한부 허가: `allow --for`로 준 허용은 기한이 지나면 스스로 닫힌다 — 실행 중인 `expose`가 다음
/// 요청부터 거절하고, `allowed`는 남은 시간을 주석으로 보여 준다.
#[test]
fn timed_permission_expires_by_itself_while_expose_is_running() {
    let (home_a, home_b) = (TempHome::new("ta"), TempHome::new("tb"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    let port = echo_service();
    let service = format!("tcp:{port}");

    let mut exposer = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();
    let (_conn, local) = connect(&home_a, &id_b, &service, &addr);

    let said = run_ok(&[
        "allow",
        &id_a,
        &service,
        "--for",
        "3s",
        "--home",
        home_b.path(),
    ]);
    assert!(said.contains("for 3s"), "{said}");
    let listed = run_ok(&["allowed", "--home", home_b.path()]);
    assert!(
        listed.contains(" until=") && listed.contains("# expires in "),
        "{listed}"
    );
    assert_eq!(round_trip(&local, b"in time"), b"in time");

    // 기한이 지나면 다음 요청부터 거절된다(목록 파일은 그대로 · 판정이 시각을 본다).
    std::thread::sleep(std::time::Duration::from_millis(3200));
    assert_eq!(refused_bytes(&local, b"too late"), 0);
    let listed = run_ok(&["allowed", "--home", home_b.path()]);
    assert!(listed.contains("# expired"), "{listed}");

    // 기한 없이 다시 허용하면 통하고, 지난 허용은 치워진다.
    run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
    assert_eq!(round_trip(&local, b"again"), b"again");
    let listed = run_ok(&["allowed", "--home", home_b.path()]);
    assert!(!listed.contains("until="), "{listed}");
}

/// `verify`: 두 기기가 서로를 넣어 계산한 안전번호는 같고, 다른 기기를 넣으면 다르다.
#[test]
fn verify_prints_the_same_safety_number_on_both_sides() {
    let (home_a, home_b, home_c) = (
        TempHome::new("va"),
        TempHome::new("vb"),
        TempHome::new("vc"),
    );
    let (id_a, id_b, id_c) = (agent_id(&home_a), agent_id(&home_b), agent_id(&home_c));
    let at_a = run_ok(&["verify", &id_b, "--home", home_a.path()]);
    let at_b = run_ok(&["verify", &id_a, "--home", home_b.path()]);
    assert_eq!(at_a, at_b);
    let number = at_a
        .trim()
        .strip_prefix("safety-number ")
        .expect("fixed line");
    assert_eq!(number.split(' ').count(), 12, "{number}");
    // 중간에 누가 ID를 바꿔치기했다면(B 대신 C) 숫자가 달라진다.
    assert_ne!(at_a, run_ok(&["verify", &id_c, "--home", home_a.path()]));
    // 자기 ID를 넣으면 오류.
    let own = Command::new(BIN)
        .args(["verify", &id_a, "--home", home_a.path()])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run");
    assert_eq!(own.status.code(), Some(1));
}

/// `relay-id`는 같은 기기 ID를 릴레이 서버가 받는 표기(64자리 소문자 16진)로 낸다.
#[test]
fn relay_id_prints_the_same_key_in_the_relay_servers_form() {
    let home = TempHome::new("rid");
    let own = agent_id(&home);
    let mine = run_ok(&["relay-id", "--home", home.path()]);
    let by_id = run_ok(&["relay-id", &own]);
    assert_eq!(mine, by_id);
    let text = mine.trim();
    assert_eq!(text.len(), 64, "{text}");
    assert!(text
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
}

/// `config`는 릴레이 토큰을 보여 주지 않는다.
#[test]
fn config_never_prints_the_relay_token() {
    let home = TempHome::new("tok");
    std::fs::create_dir_all(&home.0).expect("mkdir");
    std::fs::write(
        home.0.join("settings.conf"),
        "net.relay=https://relay.example\nnet.relay_token=s3cret-Token\n",
    )
    .expect("write settings");
    let out = run_config(&home, &[]);
    assert!(out.status.success());
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(!text.contains("s3cret-Token"), "{text}");
    assert!(text.contains("net.relay_token=<hidden>"), "{text}");
}

#[test]
fn settings_file_is_read_overridden_by_flags_and_bad_values_stop_the_program() {
    let home = TempHome::new("s");
    // 파일이 없으면 기본값.
    let out = run_config(&home, &[]);
    let text = String::from_utf8(out.stdout).expect("utf-8");
    assert!(text.contains("\npath.policy=direct-only\n"), "{text}");
    assert!(text.contains("\npath.direct_wait_secs=15\n"));

    std::fs::create_dir_all(&home.0).expect("mkdir");
    let file = home.0.join("settings.conf");
    std::fs::write(
        &file,
        "path.direct_wait_secs=42\nnet.bind=127.0.0.1:0\nfuture.key=1\n",
    )
    .expect("write");
    let out = run_config(&home, &[]);
    let text = String::from_utf8(out.stdout).expect("utf-8");
    assert!(text.contains("\npath.direct_wait_secs=42\n"), "{text}");
    assert!(text.contains("\nnet.bind=127.0.0.1:0\n"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown setting 'future.key'"));

    // 명령줄이 파일을 이긴다.
    let text =
        String::from_utf8(run_config(&home, &["--bind", "127.0.0.1:7"]).stdout).expect("utf-8");
    assert!(text.contains("\nnet.bind=127.0.0.1:7\n"), "{text}");

    // 틀린 값은 기본값으로 바꾸지 않고 멈춘다 — 어느 줄인지 알려 준다.
    std::fs::write(&file, "path.policy=direct-only\nrelay.buf_bytes=12\n").expect("write");
    let out = run_config(&home, &[]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("line 2") && err.contains("relay.buf_bytes"),
        "{err}"
    );
    let out = Command::new(BIN)
        .args(["expose", "--home", home.path()])
        .output()
        .expect("run expose");
    assert_eq!(
        out.status.code(),
        Some(1),
        "a bad settings file must stop expose too"
    );
}

/// 공용 릴레이 스위치(`net.public_relay` · DR-29): 기본은 꺼져 있고, 켠 것은 `config`에 적힌 대로 보이며
/// (주소로 바뀌어 적히지 않는다), 직접 정한 릴레이가 있으면 듣지 않는다고 알린다.
/// 이 시험은 아무 데도 붙지 않는다 — `config`는 설정을 읽어 보여 주기만 한다.
#[test]
fn the_public_relay_switch_is_off_by_default_and_config_shows_it_as_written() {
    let home = TempHome::new("pub");
    let conf = Path::new(home.path()).join("settings.conf");
    let config = || run_ok(&["config", "--home", home.path()]);
    let default = config();
    assert!(default.contains("net.public_relay=off\n"), "{default}");
    assert!(!default.contains("# net.public_relay"), "{default}");
    std::fs::create_dir_all(home.path()).expect("home");
    std::fs::write(&conf, "net.public_relay=on\n").expect("settings");
    let on = config();
    assert!(
        on.contains("# net.public_relay=on: peers are found through https://"),
        "{on}"
    );
    assert!(
        on.contains("net.public_relay=on\n") && on.contains("net.relay=\n"),
        "{on}"
    );
    std::fs::write(
        &conf,
        "net.public_relay=on\nnet.relay=https://relay.example\n",
    )
    .expect("settings");
    let own = config();
    assert!(own.contains("# net.public_relay=on has no effect"), "{own}");
    assert!(own.contains("net.relay=https://relay.example\n"), "{own}");
    std::fs::write(&conf, "net.public_relay=maybe\n").expect("settings");
    assert!(run_err(&["config", "--home", home.path()]).contains("net.public_relay"));
}

/// `config --set`: 설정 파일의 키 하나만 바꾼다(다른 줄 · 주석은 그대로) · 틀린 것은 파일을 건드리지 않고 거절한다.
#[test]
fn config_set_changes_one_setting_in_the_file_and_refuses_a_bad_one() {
    let home = TempHome::new("set");
    let conf = Path::new(home.path()).join("settings.conf");
    // 파일도 폴더도 없는 데서 시작한다.
    let saved = run_ok(&[
        "config",
        "--set",
        "net.public_relay=on",
        "--home",
        home.path(),
    ]);
    assert!(saved.starts_with("saved net.public_relay=on ("), "{saved}");
    assert_eq!(
        std::fs::read_to_string(&conf).expect("conf"),
        "net.public_relay=on\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&conf).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "the settings file is private");
    }
    // 있는 파일: 그 키의 줄만 바뀐다.
    std::fs::write(
        &conf,
        "# my notes\nacl.recheck_secs=7\nnet.public_relay=on\n",
    )
    .expect("write");
    run_ok(&[
        "config",
        "--set",
        "net.public_relay=off",
        "--home",
        home.path(),
    ]);
    assert_eq!(
        std::fs::read_to_string(&conf).expect("conf"),
        "# my notes\nacl.recheck_secs=7\nnet.public_relay=off\n"
    );
    let same = run_ok(&[
        "config",
        "--set",
        "net.public_relay=off",
        "--home",
        home.path(),
    ]);
    assert!(same.starts_with("unchanged: "), "{same}");
    // 거절: 틀린 값 · 모르는 키 · 비밀 값(값이 오류 글에 실리지 않는다) — 파일은 그대로.
    let before = std::fs::read_to_string(&conf).expect("conf");
    for (pair, says) in [
        ("net.public_relay=maybe", "off | on"),
        ("net.nope=1", "unknown setting"),
        ("net.relay_token=s3cret-Token", "secret"),
    ] {
        let err = run_err(&["config", "--set", pair, "--home", home.path()]);
        assert!(
            err.contains(says) && !err.contains("s3cret-Token"),
            "{pair}: {err}"
        );
    }
    assert_eq!(std::fs::read_to_string(&conf).expect("conf"), before);
    // 켰는데 쓰이지 않는 경우를 알린다(직접 정한 릴레이가 그 자리를 대신한다).
    std::fs::write(&conf, "net.relay=https://relay.example\n").expect("write");
    let unused = run_ok(&[
        "config",
        "--set",
        "net.public_relay=on",
        "--home",
        home.path(),
    ]);
    assert!(
        unused.contains("note: net.public_relay=on has no effect"),
        "{unused}"
    );
    // 연결 파일은 따라가지 않는다 — 다른 파일의 내용이 새 설정 파일에 실리지 않고, 둘 다 그대로다.
    #[cfg(unix)]
    {
        let elsewhere = Path::new(home.path()).join("elsewhere");
        std::fs::write(&elsewhere, "root:FAKEHASH:1::\n").expect("other file");
        for hard in [false, true] {
            std::fs::remove_file(&conf).expect("remove");
            if hard {
                std::fs::hard_link(&elsewhere, &conf).expect("hard link");
            } else {
                std::os::unix::fs::symlink(&elsewhere, &conf).expect("symlink");
            }
            let err = run_err(&[
                "config",
                "--set",
                "net.public_relay=on",
                "--home",
                home.path(),
            ]);
            assert!(err.contains("link"), "hard={hard}: {err}");
            assert_eq!(
                std::fs::read_to_string(&elsewhere).expect("other"),
                "root:FAKEHASH:1::\n"
            );
            let still_link = std::fs::symlink_metadata(&conf).expect("meta");
            assert_eq!(still_link.file_type().is_symlink(), !hard, "hard={hard}");
        }
        std::fs::remove_file(&conf).expect("remove");
        std::fs::remove_file(&elsewhere).expect("remove");
    }
    // 남은 임시 파일이 없다.
    let left: Vec<_> = std::fs::read_dir(home.path())
        .expect("home")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".tmp-"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// `autostart`는 정의를 출력만 한다 — 이 실행 파일의 절대 경로와 절대 경로로 바꾼 홈이 들어간다.
#[test]
fn autostart_prints_a_definition_with_absolute_paths_and_installs_nothing() {
    let out = run_ok(&[
        "autostart",
        "--home",
        "relative-home",
        "--relay",
        "https://relay.example",
    ]);
    let exe = std::fs::canonicalize(BIN).expect("bin");
    let name = exe.file_name().and_then(|n| n.to_str()).expect("name");
    assert!(out.contains(name), "{out}");
    assert!(out.contains("expose"), "{out}");
    assert!(out.contains("https://relay.example"), "{out}");
    let abs = std::path::absolute("relative-home").expect("abs");
    assert!(out.contains(abs.to_str().expect("utf-8")), "{out}");
    // 출력만 한다: 홈 폴더를 만들지 않는다.
    assert!(!abs.exists());
}

/// `autostart --enable`은 개발 산출물(`target/` 아래의 이 프로그램)을 로그인 항목으로 등록하지 않는다 —
/// 그래서 이 시험은 어느 OS에서도 실제 로그인 항목을 건드리지 않는다.
#[test]
fn autostart_enable_refuses_a_development_build() {
    let out = Command::new(BIN)
        .args(["autostart", "--enable"])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("development build"), "{err}");
}

/// 등록 · 확인 · 해제 — 가짜 사용자 폴더(`HOME`)에서만(실제 로그인 항목은 건드리지 않는다).
#[cfg(unix)]
#[test]
fn autostart_enable_state_and_disable_work_on_the_users_login_items() {
    let user = std::env::temp_dir().join(format!("nlink-e2e-login-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&user);
    std::fs::create_dir_all(&user).expect("sandbox");
    let run = |args: &[&str]| {
        let out = Command::new(BIN)
            .args(args)
            .env("HOME", &user)
            // 이것이 정해져 있으면 등록 자리가 HOME 밖(실제 사용자 설정 폴더)이 된다 — 반드시 지운다.
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("NLINK_HOME")
            .output()
            .expect("run");
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert_eq!(run(&["autostart", "--state"]).trim(), "off");
    let on = run(&[
        "autostart",
        "--enable",
        "--program",
        "/opt/nexa-link/bin/nexa-link",
        "--home",
        "/srv/my home",
    ]);
    assert!(on.starts_with("on:"), "{on}");
    assert_eq!(run(&["autostart", "--state"]).trim(), "on");
    // 사용자 폴더 어딘가에 그 프로그램과 홈을 적은 파일이 생겼다.
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read").flatten() {
            let path = entry.path();
            if path.is_symlink() {
                continue;
            }
            if path.is_dir() {
                files(&path, out);
            } else {
                out.push(path);
            }
        }
    }
    let mut found = Vec::new();
    files(&user, &mut found);
    assert_eq!(found.len(), 1, "{found:?}");
    let text = std::fs::read_to_string(&found[0]).expect("entry");
    assert!(text.contains("/opt/nexa-link/bin/nexa-link"), "{text}");
    assert!(
        text.contains("/srv/my home") || text.contains("/srv/my\\x20home"),
        "{text}"
    );
    assert!(text.contains("expose"), "{text}");
    assert!(run(&["autostart", "--disable"]).starts_with("off:"));
    assert_eq!(run(&["autostart", "--state"]).trim(), "off");
    run(&["autostart", "--disable"]);
    let _ = std::fs::remove_dir_all(&user);
}

/// 홈이 환경 변수로 정해져 있을 때도 `autostart`는 그 홈을 정의에 적는다(자동 시작에는 그 환경이 없다).
#[test]
fn autostart_writes_down_a_home_that_came_from_the_environment() {
    let out = Command::new(BIN)
        .arg("autostart")
        .env("NLINK_HOME", "env-home")
        .output()
        .expect("run");
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).expect("utf-8");
    let abs = std::path::absolute("env-home").expect("abs");
    assert!(text.contains("--home"), "{text}");
    assert!(text.contains(abs.to_str().expect("utf-8")), "{text}");
}

/// `autostart --system`: 시스템 서비스 정의 — 홈은 기기 공용 폴더(`--system`)이고, 이 셸의 `NLINK_HOME`은
/// 정의에 들어가지 않는다. `--home`과는 함께 쓸 수 없다.
#[test]
fn autostart_system_prints_a_boot_time_definition_for_the_device_wide_folder() {
    let out = Command::new(BIN)
        .args(["autostart", "--system", "--relay", "https://relay.example"])
        .env("NLINK_HOME", "env-home")
        .output()
        .expect("run");
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).expect("utf-8");
    assert!(text.contains("--system"), "{text}");
    assert!(text.contains("https://relay.example"), "{text}");
    assert!(!text.contains("env-home"), "{text}");
    let marker = if cfg!(windows) {
        "/SC ONSTART"
    } else if cfg!(target_os = "macos") {
        "/Library/LaunchDaemons/"
    } else {
        "DynamicUser=yes"
    };
    assert!(text.contains(marker), "{text}");

    // `--program`: 설치본을 만들 때 "설치될 자리"를 적는다 — 그 경로가 그대로 정의에 들어간다.
    let installed = if cfg!(windows) {
        "C:\\Program Files\\Nexa Link\\nexa-link.exe"
    } else {
        "/usr/bin/nexa-link"
    };
    let packaged = run_ok(&["autostart", "--system", "--program", installed]);
    assert!(packaged.contains(installed), "{packaged}");
    // 시험이 돌린 실행 파일(빌드 폴더 안)의 경로는 들어가지 않는다.
    assert!(!packaged.contains(BIN), "{packaged}");
    let relative = Command::new(BIN)
        .args(["autostart", "--program", "bin/nexa-link"])
        .output()
        .expect("run");
    assert_eq!(relative.status.code(), Some(1));

    let both = Command::new(BIN)
        .args(["autostart", "--system", "--home", "x"])
        .output()
        .expect("run");
    assert_eq!(both.status.code(), Some(2));
}

/// 실패해야 하는 명령을 돌리고 표준 오류를 돌려준다.
fn run_err(args: &[&str]) -> String {
    let out = Command::new(BIN)
        .args(args)
        .env_remove("NLINK_HOME")
        .output()
        .expect("run");
    assert!(!out.status.success(), "{args:?} should have failed");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn run_ok(args: &[&str]) -> String {
    let out = Command::new(BIN)
        .args(args)
        .env_remove("NLINK_HOME")
        .output()
        .expect("run");
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8")
}

#[test]
fn allow_list_file_pairs_devices_and_expose_honours_it() {
    let (home_a, home_b) = (TempHome::new("pa"), TempHome::new("pb"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    let port = echo_service();
    let service = format!("tcp:{port}");

    // 짝짓기 = 상대가 알려 준 기기 ID를 허용 목록 파일에 올린다.
    assert_eq!(run_ok(&["allowed", "--home", home_b.path()]), "");
    run_ok(&[
        "allow",
        &id_a,
        &format!("{service},ssh"),
        "--home",
        home_b.path(),
    ]);
    // 서비스 이름은 기기 ID를 뺀 글에서 찾는다 — ID는 무작위 글자라 그 안에 우연히 "ssh"가 들어 있을 수 있다
    // (그러면 거둔 뒤에도 "ssh"가 보여 이 시험이 드물게 실패했다).
    let listed = run_ok(&["allowed", "--home", home_b.path()]);
    let services = listed.replace(&id_a, "");
    assert!(
        listed.contains(&id_a) && services.contains(&service) && services.contains("ssh"),
        "{listed}"
    );
    run_ok(&["revoke", &id_a, "ssh", "--home", home_b.path()]);
    let listed = run_ok(&["allowed", "--home", home_b.path()]);
    let services = listed.replace(&id_a, "");
    assert!(
        listed.contains(&id_a) && services.contains(&service) && !services.contains("ssh"),
        "{listed}"
    );

    // expose는 --allow 없이 파일만으로 연다.
    let mut exposer = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();
    let (_conn, local) = connect(&home_a, &id_b, &service, &addr);
    assert_eq!(round_trip(&local, b"paired"), b"paired");
    drop(exposer);

    // 기기를 통째로 빼면 다시 띄운 expose는 받지 않는다.
    run_ok(&["revoke", &id_a, "--home", home_b.path()]);
    assert_eq!(run_ok(&["allowed", "--home", home_b.path()]), "");
    let mut exposer = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();
    let (_conn, local) = connect(&home_a, &id_b, &service, &addr);
    assert_eq!(refused_bytes(&local, b"paired?"), 0);
}

/// 받은 것을 보낸 곳으로 되돌리는 로컬 UDP 서비스.
#[test]
fn running_expose_follows_allow_and_revoke_without_restart() {
    let (home_a, home_b) = (TempHome::new("la"), TempHome::new("lb"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    let port = echo_service();
    let service = format!("tcp:{port}");

    // 아무도 허용하지 않은 채로 띄운다.
    let mut exposer = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();
    let (_conn, local) = connect(&home_a, &id_b, &service, &addr);
    assert_eq!(refused_bytes(&local, b"too early"), 0);

    // 실행 중에 허용 → 같은 터널의 다음 연결부터 통한다.
    run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
    assert_eq!(round_trip(&local, b"now allowed"), b"now allowed");

    // 실행 중에 회수 → 다음 연결부터 거절.
    run_ok(&["revoke", &id_a, "--home", home_b.path()]);
    assert_eq!(refused_bytes(&local, b"revoked"), 0);

    // 파일이 깨지면 전부 거절하고(프로그램은 계속 돈다), 고치면 다시 통한다.
    let file = std::path::Path::new(home_b.path()).join("allow.conf");
    std::fs::write(&file, "not a valid line\n").expect("write broken allow list");
    assert_eq!(refused_bytes(&local, b"broken"), 0);
    std::fs::remove_file(&file).expect("remove broken allow list");
    run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
    assert_eq!(round_trip(&local, b"repaired"), b"repaired");
}

/// 끝내라는 신호(SIGTERM)를 보내 정상 종료시킨다 — 상대가 닫힘을 곧바로 안다.
#[cfg(unix)]
fn terminate(agent: &mut Agent) {
    let pid = agent.child.id().to_string();
    assert!(Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .expect("kill")
        .success());
    let _ = agent.child.wait();
}

#[cfg(unix)]
#[test]
fn connect_keeps_its_local_port_and_redials_when_the_tunnel_drops() {
    let (home_a, home_b) = (TempHome::new("ra"), TempHome::new("rb"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    let port = echo_service();
    let service = format!("tcp:{port}");
    run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
    // 처음에는 OS가 고른 포트로 띄우고, 그 주소를 다시 띄울 때 그대로 쓴다(제공 측이 다시 떠도 같은 주소이게).
    // 빈 포트를 미리 얻어 놓고 그 번호로 띄우면, 놓은 뒤 띄우기 전에 함께 도는 시험이 그 포트를 가져가
    // 'ready'가 나오지 않는 일이 있었다(T-72). 다시 띄울 때의 짧은 틈은 남는다.
    let expose = |bind: &str| {
        let mut agent = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", bind]);
        let mut seen = Vec::new();
        agent.wait_line("ready", &mut seen);
        let addr = seen
            .iter()
            .find_map(|l| l.strip_prefix("listen "))
            .expect("listen line")
            .to_owned();
        (agent, addr)
    };

    let (mut exposer, bind) = expose("127.0.0.1:0");
    let (mut conn, local) = connect(&home_a, &id_b, &service, &bind);
    assert_eq!(round_trip(&local, b"first life"), b"first life");

    // 제공 측이 내려간다 → 접속 측은 끝나지 않고 다시 잇기를 시작한다.
    terminate(&mut exposer);
    conn.wait_line("reconnecting", &mut Vec::new());
    assert!(
        conn.child.try_wait().expect("try_wait").is_none(),
        "connect must stay up"
    );

    // 제공 측이 다시 뜬다 → 같은 로컬 포트로 다시 통한다.
    let (_exposer, again) = expose(&bind);
    assert_eq!(
        again, bind,
        "the restarted agent listens on the same address"
    );
    conn.wait_line("reconnected", &mut Vec::new());
    assert_eq!(round_trip(&local, b"second life"), b"second life");
}

#[test]
fn connect_rdp_writes_an_rdp_file_and_never_overwrites_a_users_file() {
    let (home_a, home_b) = (TempHome::new("fa"), TempHome::new("fb"));
    let id_b = agent_id(&home_b);
    let mut exposer = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();
    let file = Path::new(home_a.path()).join("office.rdp");
    let file_arg = file.to_str().expect("utf-8 path");
    let args = [
        "connect",
        &id_b,
        "rdp",
        "--port",
        "0",
        "--addr",
        &addr,
        "--home",
        home_a.path(),
        "--bind",
        "127.0.0.1:0",
        "--rdp-file",
        file_arg,
    ];

    // 처음: 파일이 생기고, 터널의 로컬 포트를 가리킨다.
    let mut conn = Agent::spawn(&args);
    let forward = conn.wait_line("forward ", &mut Vec::new());
    let local = forward.split(' ').next().expect("forward address");
    assert_eq!(conn.wait_line("rdp-file ", &mut Vec::new()), file_arg);
    assert_eq!(
        std::fs::read_to_string(&file).expect("rdp file"),
        format!("full address:s:{local}\r\n")
    );
    drop(conn);

    // 다시: 우리가 쓴 파일은 새 포트로 고쳐 쓴다.
    let mut conn = Agent::spawn(&args);
    let forward = conn.wait_line("forward ", &mut Vec::new());
    let local = forward
        .split(' ')
        .next()
        .expect("forward address")
        .to_owned();
    conn.wait_line("rdp-file ", &mut Vec::new());
    assert_eq!(
        std::fs::read_to_string(&file).expect("rdp file"),
        format!("full address:s:{local}\r\n")
    );
    drop(conn);

    // 사용자가 손본 파일은 덮어쓰지 않고 멈춘다.
    let edited = format!("full address:s:{local}\r\nusername:s:someone\r\n");
    std::fs::write(&file, &edited).expect("edit");
    let out = Command::new(BIN)
        .args(args)
        .env_remove("NLINK_HOME")
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not overwriting"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_to_string(&file).expect("rdp file"), edited);
}

fn udp_echo_service() -> u16 {
    let socket = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind udp echo");
    let port = socket.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 65_536];
        while let Ok((n, from)) = socket.recv_from(&mut buf) {
            let _ = socket.send_to(&buf[..n], from);
        }
    });
    port
}

#[test]
fn two_agents_carry_udp_datagrams_both_ways() {
    let (home_a, home_b) = (TempHome::new("ua"), TempHome::new("ub"));
    let (id_a, id_b) = (agent_id(&home_a), agent_id(&home_b));
    let port = udp_echo_service();
    let service = format!("udp:{port}");
    run_ok(&["allow", &id_a, &service, "--home", home_b.path()]);
    let mut exposer = Agent::spawn(&["expose", "--home", home_b.path(), "--bind", "127.0.0.1:0"]);
    let mut seen = Vec::new();
    exposer.wait_line("ready", &mut seen);
    let addr = seen
        .iter()
        .find_map(|l| l.strip_prefix("listen "))
        .expect("listen line")
        .to_owned();

    let mut conn = Agent::spawn(&[
        "connect",
        &id_b,
        &service,
        "--port",
        "0",
        "--addr",
        &addr,
        "--home",
        home_a.path(),
        "--bind",
        "127.0.0.1:0",
    ]);
    let line = conn.wait_line("forward-udp ", &mut Vec::new());
    let local = line
        .split(' ')
        .next()
        .expect("forward-udp address")
        .to_owned();
    assert!(
        local.starts_with("127.0.0.1:"),
        "local UDP socket must be loopback: {local}"
    );

    let app = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind app");
    app.connect(&local).expect("connect app");
    app.set_read_timeout(Some(STEP)).expect("timeout");
    let mut buf = vec![0u8; 65_536];
    // 작은 것 · RDP UDP가 쓰는 크기(1232바이트) 모두 그대로 돌아온다.
    for (i, size) in [1usize, 64, 500, 1232, 1232, 64].into_iter().enumerate() {
        let payload: Vec<u8> = (0..size).map(|b| (b + i) as u8).collect();
        app.send(&payload).expect("send");
        let n = app
            .recv(&mut buf)
            .unwrap_or_else(|e| panic!("no echo for datagram {i} ({size} bytes): {e}"));
        assert_eq!(&buf[..n], &payload[..], "datagram {i}");
    }

    // 허용 목록에 없는 UDP 서비스는 열리지 않는다(같은 번호의 TCP도 마찬가지).
    let other = format!("udp:{}", udp_echo_service());
    let mut refused = Agent::spawn(&[
        "connect",
        &id_b,
        &other,
        "--port",
        "0",
        "--addr",
        &addr,
        "--home",
        home_a.path(),
        "--bind",
        "127.0.0.1:0",
    ]);
    let line = refused.wait_line("forward-udp ", &mut Vec::new());
    let app2 = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind app");
    app2.connect(line.split(' ').next().expect("address"))
        .expect("connect app");
    app2.set_read_timeout(Some(Duration::from_millis(500)))
        .expect("timeout");
    app2.send(b"let me in").expect("send");
    assert!(
        app2.recv(&mut buf).is_err(),
        "a refused flow must carry nothing"
    );
}
