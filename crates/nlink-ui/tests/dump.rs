//! 실제 에이전트(`nexa-link expose`)를 띄우고 창 없이(`--dump`) 같은 내용을 읽는다 — 제어 통로를 거쳐
//! 화면에 오를 값이 맞는지 본다. 격리 홈 · loopback · 내가 띄운 프로세스만 끝낸다.
//!
//! 터널 실행 파일은 다른 작업 공간의 것이라 게이트가 `NLINK_BIN`으로 경로를 준다(`scripts/gate.sh`의 ui 단계가
//! `--ignored`로 부른다 — 경로 없이 부르면 실패한다).

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const UI: &str = env!("CARGO_BIN_EXE_nexa-link-ui");

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn dump(home: &str) -> String {
    let out = Command::new(UI)
        .args(["--dump", "--home", home])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run nexa-link-ui");
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).expect("utf-8")
}

fn press(home: &str, nth: &str) -> String {
    let out = Command::new(UI)
        .args(["--press", nth, "--home", home])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run nexa-link-ui");
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).expect("utf-8")
}

#[test]
#[ignore = "needs NLINK_BIN (scripts/gate.sh runs it)"]
fn the_dump_follows_the_real_agent_through_the_control_channel() {
    let bin = std::env::var("NLINK_BIN").expect("set NLINK_BIN to the nexa-link program");
    // 유닉스 소켓 경로에는 길이 상한이 있다(약 100자) — `..`을 풀고 이름을 짧게 둔다.
    let tmp = std::fs::canonicalize(env!("CARGO_TARGET_TMPDIR")).expect("target tmp dir");
    let home: PathBuf = tmp.join(format!("u{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let home_text = home.to_str().expect("utf-8 path").to_owned();
    let run = |args: &[&str]| {
        let out = Command::new(&bin)
            .args(args)
            .env_remove("NLINK_HOME")
            .output()
            .expect("run nexa-link");
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout)
            .expect("utf-8")
            .trim()
            .to_owned()
    };

    // 떠 있는 에이전트가 없을 때.
    let id = run(&["id", "--home", &home_text]);
    let before = dump(&home_text);
    assert!(before.contains("! not running  [1 Start]\n"), "{before}");

    // 띄운 뒤 — 같은 홈의 상태 · 허용 목록이 보인다.
    run(&["allow", &id, "ssh", "--home", &home_text]);
    let mut child = Command::new(&bin)
        .args(["expose", "--home", &home_text, "--bind", "127.0.0.1:0"])
        .env_remove("NLINK_HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn expose");
    let stdout = child.stdout.take().expect("stdout");
    let agent = Killed(child);
    // 읽기는 따로 도는 스레드가 한다 — `ready`가 끝내 안 나와도 시험이 매달리지 않게 기다림에 끝을 둔다.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line == "ready" {
                let _ = tx.send(());
                break;
            }
        }
    });
    assert!(
        rx.recv_timeout(Duration::from_secs(30)).is_ok(),
        "expose did not get ready in 30 seconds"
    );
    // 제어 통로는 `ready` 뒤에 열린다 — 잠깐 다시 물을 수 있다.
    let until = Instant::now() + Duration::from_secs(10);
    let running = loop {
        let text = dump(&home_text);
        if text.contains("+ running") || Instant::now() > until {
            break text;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(running.contains("+ running"), "{running}");
    // 화면에는 ID의 앞 8글자만 보인다(전체는 복사 버튼으로).
    let short: String = id.chars().take(8).collect();
    assert!(running.contains(&format!("  id  {short}\n")), "{running}");
    assert!(running.contains("# Sessions (0)\n"), "{running}");
    assert!(running.contains("# Allowed devices (1)\n"), "{running}");
    assert!(running.contains(&short), "{running}");

    // 버튼이 하는 일을 창 없이 — 2번(허용 거두기) 뒤에는 목록이 비고, 1번(끝내기) 뒤에는 에이전트가 끝난다.
    assert!(running.contains("[1 Stop]\n"), "{running}");
    assert!(
        running.contains(&format!("  ssh  {short}  [2 Revoke]\n")),
        "{running}"
    );
    let short: String = id.chars().take(10).collect();
    assert_eq!(
        press(&home_text, "2"),
        format!("Revoke: revoked ssh for {short}\n")
    );
    let revoked = dump(&home_text);
    assert!(revoked.contains("# Allowed devices (0)\n"), "{revoked}");
    assert!(!revoked.contains("Revoke"), "{revoked}");
    assert_eq!(run(&["allowed", "--home", &home_text]), "");
    assert_eq!(press(&home_text, "1"), "Stop: the agent is stopping\n");
    let mut agent = agent;
    let until = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = agent.0.try_wait().expect("wait for expose") {
            break Some(status);
        }
        if Instant::now() > until {
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(
        status.is_some_and(|s| s.success()),
        "expose did not stop cleanly: {status:?}"
    );

    // 끝난 뒤 — 다시 "떠 있지 않다" · 버튼은 Start 하나다.
    drop(agent);
    let after = dump(&home_text);
    assert!(after.contains("! not running  [1 Start]\n"), "{after}");
    let none = Command::new(UI)
        .args(["--press", "2", "--home", &home_text])
        .env_remove("NLINK_HOME")
        .output()
        .expect("run nexa-link-ui");
    assert_eq!(none.status.code(), Some(1), "{none:?}");

    // 설정 파일이 틀리면 Start는 되지 않고, 에이전트가 곧바로 끝난 까닭을 보인다(터미널을 열지 않아도 알게).
    std::fs::write(home.join("settings.conf"), "net.bind=not-an-address\n").expect("bad settings");
    let refused = Command::new(UI)
        .args(["--press", "1", "--home", &home_text])
        .env_remove("NLINK_HOME")
        .env("NLINK_BIN", &bin)
        .output()
        .expect("run nexa-link-ui");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(
        why.contains("ended right away: ") && why.contains("bad value for 'net.bind'"),
        "{why}"
    );

    // Start — 창이 에이전트를 띄운다(이 시험의 프로그램으로 · loopback에만 묶이게 설정해 둔다).
    std::fs::write(home.join("settings.conf"), "net.bind=127.0.0.1:0\n").expect("settings");
    // 출력은 파이프가 아니라 **파일**로 받는다. Windows에서는 창이 띄운 에이전트가 창의 표준 출력 손잡이를
    // 물려받는다(자식의 표준 입출력을 null로 줘도 물려줄 수 있는 손잡이는 함께 간다) — 파이프로 받으면
    // 에이전트가 사는 동안 끝(EOF)이 오지 않아 `.output()`이 돌아오지 않고, 에이전트를 끝내는 Stop은 그다음
    // 줄이라 서로 기다린다(CI의 Windows 러너에서 이 단계가 30분 넘게 멈췄다 — T-73).
    let (out_at, err_at) = (home.join("press.out"), home.join("press.err"));
    let started = Command::new(UI)
        .args(["--press", "1", "--home", &home_text])
        .env_remove("NLINK_HOME")
        .env("NLINK_BIN", &bin)
        .stdin(std::process::Stdio::null())
        .stdout(std::fs::File::create(&out_at).expect("out file"))
        .stderr(std::fs::File::create(&err_at).expect("err file"))
        .status()
        .expect("run nexa-link-ui");
    let said = std::fs::read_to_string(&out_at).expect("out");
    assert!(
        started.success(),
        "{started:?}: {said} {}",
        std::fs::read_to_string(&err_at).unwrap_or_default()
    );
    assert!(
        said.starts_with("Start: the agent is running (") && said.contains(bin.as_str()),
        "{said}"
    );
    let again = dump(&home_text);
    assert!(again.contains("[1 Stop]\n"), "{again}");
    // 창이 띄운 에이전트를 창으로 끝낸다(남기지 않는다).
    assert_eq!(press(&home_text, "1"), "Stop: the agent is stopping\n");
    let until = Instant::now() + Duration::from_secs(10);
    while !dump(&home_text).contains("! not running") {
        assert!(Instant::now() < until, "the started agent did not stop");
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&home);
}
