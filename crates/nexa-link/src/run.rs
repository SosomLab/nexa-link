//! 명령 실행 — 전송 어댑터와 에이전트 런타임을 잇는다.
//!
//! 표준 출력 = 다른 프로그램이 읽는 고정 줄(`id` · `listen` · `ready` · `relay ready` · `forward` · `path`),
//! 표준 오류 = 사람이 읽는 기록. 둘 다 영어.

use std::path::Path;
use std::sync::Arc;

use nlink_agent::tunnel::{
    bind_loopback_near, bind_loopback_udp, forward, proxy as proxy_stream, serve_sharing, Audit,
    DialBacks, ForwardConfig, Listeners, ServeConfig, StreamReport, TunnelEnd,
};
use nlink_core::acl::AccessList;
use nlink_core::alias::{self, Aliases, PeerRef};
use nlink_core::control;
use nlink_core::id::PeerId;
use nlink_core::policy::{EndReason, PathState, Route};
use nlink_core::service::Service;
use nlink_core::transport::{Connection, PeerAddr, Transport};
use nlink_iroh::{BindOptions, IrohTransport};

use nlink_agent::settings::Settings;

use crate::audit_log;
use crate::cli::Common;
use crate::hint;
use crate::home;
use crate::platform;

/// 기록을 표준 출력 · 표준 오류로 내보낸다. 기기 ID는 줄여 적는다. `file`이 있으면 같은 일을 파일에도
/// 남긴다(시각 + 줄이지 않은 기기 ID · 옵션 `audit.file`).
#[derive(Debug)]
struct ConsoleAudit {
    /// 표준 출력이 데이터 통로일 때(`proxy`)는 고정 줄도 표준 오류로 보낸다.
    stdout_is_data: bool,
    file: Option<audit_log::AuditFile>,
    /// 화면에 내는 거절 줄 · 경로 줄의 속도 제한(제공 측만 — 허용되지 않은 기기도 이 줄들을 얼마든지
    /// 만들 수 있다. 접속 측의 상대는 사용자가 고른 기기 하나라 걸지 않는다).
    limits: Option<ConsoleLimits>,
}

#[derive(Debug)]
struct ConsoleLimits {
    refusals: audit_log::Limited,
    paths: audit_log::Limited,
}

const CONSOLE: ConsoleAudit = ConsoleAudit {
    stdout_is_data: false,
    file: None,
    limits: None,
};

impl ConsoleAudit {
    /// 이 줄을 화면에 내도 되는가. 앞 창에서 넘친 것이 있으면 그 수를 먼저 한 줄로 알린다.
    fn admit(&self, pick: fn(&ConsoleLimits) -> &audit_log::Limited) -> bool {
        let Some(limits) = &self.limits else {
            return true;
        };
        let (write, note) = pick(limits).admit(nlink_core::acl::unix_now());
        if let Some(note) = note {
            eprintln!("note: {note}");
        }
        write
    }
}

/// UDP가 나가기 시작했는지 막혔는지를 알리는 한 줄(뒤에 상대 기기가 붙는다).
fn udp_gate_line(service: &str, open: bool) -> String {
    if open {
        format!("udp sending {service}")
    } else {
        format!("udp held {service} (held back by udp.direct_guard; datagrams are dropped)")
    }
}

impl Audit for ConsoleAudit {
    fn route_ready(&self, peer: PeerId, route: Route) {
        let name = match route {
            Route::Direct => "direct",
            Route::RelayLimited => "relay-limited",
        };
        if !self.admit(|l| &l.paths) {
            // 화면에는 내지 않는다 — 파일은 제 창으로 따로 센다.
        } else if self.stdout_is_data {
            eprintln!("path {name} {}", peer.short());
        } else {
            println!("path {name} {}", peer.short());
        }
        if let Some(file) = &self.file {
            file.append_path(&format!("path {name} peer={peer}"));
        }
    }

    fn stream_closed(&self, r: &StreamReport) {
        if !audit_log::is_refusal(r) || self.admit(|l| &l.refusals) {
            eprintln!("{}", audit_log::stream_line(r, &r.peer.short()));
        }
        if let Some(file) = &self.file {
            let line = audit_log::stream_line(r, &r.peer.to_string());
            if audit_log::is_refusal(r) {
                file.append_refusal(&line);
            } else {
                file.append(&line);
            }
        }
    }

    fn dialed_back(&self, peer: PeerId, asked: bool) {
        // 제공 측: 청을 받아 되걸기 시작 · 접속 측: 되걸려 온 연결로 옮겨 탐.
        let line = if asked {
            "dial-back to"
        } else {
            "dial-back from"
        };
        if self.stdout_is_data {
            eprintln!("{line} {}", peer.short());
        } else {
            println!("{line} {}", peer.short());
        }
    }

    fn datagram_gate(&self, peer: PeerId, service: Service, open: bool) {
        let line = udp_gate_line(&service.to_string(), open);
        if self.admit(|l| &l.paths) {
            eprintln!("{line} {}", peer.short());
        }
        if let Some(file) = &self.file {
            file.append_path(&format!("{line} peer={peer}"));
        }
    }

    fn path_ended(&self, peer: PeerId, reason: EndReason) {
        if self.admit(|l| &l.paths) {
            eprintln!("{}", audit_log::path_ended_line(&peer.short(), reason));
            // 제공 측(`expose` — 속도 제한이 걸린 쪽)에서는 까닭도 알린다: 접속 측은 스스로 `cause:` 줄을
            // 내지만, 이 PC의 주인은 "상대가 왔다가 끊겼다"만 보고 무엇을 고칠지 모른다. 같은 속도 제한 안이다.
            if self.limits.is_some() {
                if let Some(hint) = hint::serve_end_hint(reason) {
                    eprintln!("cause: {hint}");
                }
            }
        }
        if let Some(file) = &self.file {
            file.append_path(&audit_log::path_ended_line(&peer.to_string(), reason));
        }
    }
}

fn identity(home_dir: &Path) -> Result<[u8; 32], String> {
    home::load_or_create_identity(home_dir, nlink_iroh::generate_secret)
        .map_err(|e| format!("identity in {}: {e}", home_dir.display()))
}

/// 쓸 설정: 적힌 설정([`stored_settings`])에 공용 릴레이 스위치를 적용한 것 — 스위치가 켜져 있고 직접 정한
/// 릴레이가 없으면 공용 릴레이가 릴레이 목록에 들어간다(DR-29 · 기본은 꺼짐 — 그때는 아무 데도 보내지 않는다).
fn settings(home_dir: &Path, common: &Common) -> Result<Settings, String> {
    let mut settings = stored_settings(home_dir, common)?;
    settings.apply_public_relay();
    Ok(settings)
}

/// 설정 파일을 읽고(없으면 기본값) 명령줄 옵션을 덮어쓴다. 명령줄이 파일을 이긴다.
fn stored_settings(home_dir: &Path, common: &Common) -> Result<Settings, String> {
    let path = home_dir.join(home::SETTINGS_FILE);
    // 남이 쓸 수 있는 설정 파일은 릴레이 · 기록 파일 자리 같은 것을 남이 정하게 둔다 — 쓰지 않는다.
    platform::check_guarded(&path, platform::Guard::UserMade).map_err(|e| e.to_string())?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let (mut settings, unknown) =
        Settings::from_text(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    for key in unknown {
        eprintln!(
            "warning: {}: unknown setting '{key}' ignored",
            path.display()
        );
    }
    if !common.bind.is_empty() {
        settings.bind.clone_from(&common.bind);
    }
    if !common.relay.is_empty() {
        // 명령줄로 준 주소도 설정 파일과 같은 검사를 지난다.
        if let Some(bad) = common
            .relay
            .iter()
            .find(|u| !nlink_agent::settings::relay_url_ok(u))
        {
            return Err(format!(
                "--relay {bad}: use an https:// address (plain http:// is accepted only for this machine, e.g. http://127.0.0.1:3340)"
            ));
        }
        settings.relay.clone_from(&common.relay);
    }
    Ok(settings)
}

/// `config` — 지금 적용되는 설정을 설정 파일 형식으로 보여 준다.
pub(crate) fn config(home_dir: &Path, common: &Common) -> Result<(), String> {
    // 적힌 대로 보인다(스위치를 주소로 바꿔 적지 않는다 — 이 출력을 설정 파일로 되쓸 수 있게).
    let settings = stored_settings(home_dir, common)?;
    println!(
        "# settings file: {}",
        home_dir.join(home::SETTINGS_FILE).display()
    );
    if settings.uses_public_relay() {
        println!(
            "# net.public_relay=on: peers are found through {}",
            nlink_agent::settings::PUBLIC_RELAY_URL
        );
    } else if settings.public_relay {
        println!("# net.public_relay=on has no effect: net.relay names your own relays");
    }
    // 비밀 값(릴레이 토큰)은 가려서 보여 준다.
    print!("{}", settings.to_display_text());
    Ok(())
}

/// `config --set` — 설정 파일의 키 하나를 바꾼다(다른 줄은 그대로). 읽기부터 쓰기까지 수정 잠금을 쥔다
/// (창의 스위치와 명령줄이 겹쳐도 한쪽의 변경이 지워지지 않게 — 허용 목록과 같은 잠금).
pub(crate) fn config_set(home_dir: &Path, key: &str, value: &str) -> Result<(), String> {
    let path = home_dir.join(home::SETTINGS_FILE);
    let _editing = platform::edit_lock(home_dir, true)
        .map_err(|e| format!("settings in {}: {e}", home_dir.display()))?;
    // 남이 쓸 수 있는 설정 파일은 고쳐 쓰지도 않는다(읽을 때와 같은 검사).
    platform::check_guarded(&path, platform::Guard::UserMade).map_err(|e| e.to_string())?;
    // 연결 파일은 따라가지 않는다 — 읽은 글을 그대로 새 파일에 옮겨 적으므로, 따라가면 다른 파일의 내용이
    // 새 설정 파일에 실린다(그리고 폴더 주인에게 넘어간다).
    let text = platform::read_unlinked_text(&path)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let changed = nlink_agent::settings::set_in_text(&text, key, value)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if changed == text {
        println!("unchanged: {key}={} ({})", value.trim(), path.display());
        return Ok(());
    }
    home::save_settings_text(home_dir, &changed).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("saved {key}={} ({})", value.trim(), path.display());
    // 주소가 바뀌어 옛 릴레이의 토큰을 지웠다 — 조용히 넘기지 않는다.
    if nlink_agent::settings::drops_relay_token(&text, &changed) {
        println!("note: net.relay_token was removed: it belonged to the relay address you replaced (if the new relay needs a token, put it in the settings file with an editor)");
    }
    // 켰는데 쓰이지 않는 경우를 조용히 넘기지 않는다(직접 정한 릴레이가 그 자리를 대신한다).
    if Settings::from_text(&changed).is_ok_and(|(s, _)| s.public_relay && !s.relay.is_empty()) {
        println!("note: net.public_relay=on has no effect: net.relay names your own relays");
    }
    // 떠 있는 에이전트는 시작할 때 읽은 설정으로 돈다 — 조용히 넘기지 않는다.
    if platform::control_ask(home_dir, &control::Request::Status.encode()).is_ok() {
        println!("note: the running 'expose' keeps its old settings until it is stopped and started again");
    }
    Ok(())
}

/// 이 시간 안에 어느 릴레이에도 붙지 못하면 한 번 경고한다(시험용 릴레이에서는 약 3초에 붙는다).
/// 닿지 않는 릴레이는 상태 보고에 아예 나타나지 않으므로(홈 릴레이를 고르지 못한다) 시간으로 알아챈다.
const RELAY_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// 릴레이에 붙었는지 · 거절됐는지를 알린다(상태가 바뀔 때만 · 주기적으로 깨어나지 않는다).
/// 붙으면 고정 줄 `relay ready <url>`, 붙지 못하면 표준 오류에 경고. 런타임 안에서 불러야 한다.
fn announce_relays(transport: &IrohTransport, settings: &Settings, stdout_is_data: bool) {
    announce_relays_into(transport, settings, stdout_is_data, None);
}

/// 릴레이 상태를 함께 쓰는 자리 — 알림 작업이 채우고 제어 통로의 `status`가 읽는다.
type RelayBoard = Arc<std::sync::Mutex<Vec<control::RelayInfo>>>;

/// 망이 달라졌을 때 다시 걸기를 기다리는 고리에게 알릴 한 줄(주소는 적지 않는다).
const NET_CHANGED: &str = "network changed; trying again now";

/// 망이 달라지는 것을 지켜보는 태스크를 띄우고 신호를 내는 쪽을 돌려준다 — `connect.redial_on_change`가
/// 켜져 있을 때만(꺼져 있으면 태스크도 없다). 무엇이 "달라졌다"인지는 `worth_redialing`이 정한다. 안내 줄은
/// 기다리는 고리가 있을 때만, 링크가 여럿이어도 한 번 낸다.
fn watch_changes(
    transport: &IrohTransport,
    settings: &Settings,
) -> Option<Arc<nlink_agent::redial::Changes>> {
    if !settings.redial_on_change {
        return None;
    }
    let changes = Arc::new(nlink_agent::redial::Changes::new());
    let tell = Arc::clone(&changes);
    let mut before: Option<nlink_core::redial::NetView> = None;
    tokio::spawn(transport.watch_net(move |now| {
        let worth = before
            .as_ref()
            .is_some_and(|before| nlink_core::redial::worth_redialing(before, now));
        if worth && tell.notify() {
            eprintln!("{NET_CHANGED}");
        }
        before = Some(now.clone());
    }));
    Some(changes)
}

fn announce_relays_into(
    transport: &IrohTransport,
    settings: &Settings,
    stdout_is_data: bool,
    board: Option<RelayBoard>,
) {
    use std::sync::atomic::{AtomicBool, Ordering};
    if settings.relay.is_empty() {
        return;
    }
    // 무언가 알렸는가(붙었다 · 거절됐다 · 오류) — 알린 것이 없을 때만 시간 경고를 낸다.
    let said = Arc::new(AtomicBool::new(false));
    let mut last: Vec<(String, std::mem::Discriminant<nlink_iroh::RelayState>)> = Vec::new();
    let told = Arc::clone(&said);
    tokio::spawn(transport.watch_relays(move |reports| {
        let now: Vec<_> = reports
            .iter()
            .map(|r| (r.url.clone(), std::mem::discriminant(&r.state)))
            .collect();
        if let Some(board) = &board {
            *board
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = reports
                .iter()
                .map(|r| control::RelayInfo {
                    url: r.url.clone(),
                    health: match r.state {
                        nlink_iroh::RelayState::Connecting => control::RelayHealth::Connecting,
                        nlink_iroh::RelayState::Connected => control::RelayHealth::Connected,
                        nlink_iroh::RelayState::Displaced => control::RelayHealth::Displaced,
                        nlink_iroh::RelayState::Denied(_) => control::RelayHealth::Refused,
                        nlink_iroh::RelayState::Failed(_) => control::RelayHealth::Failing,
                    },
                })
                .collect();
        }
        for (report, key) in reports.iter().zip(&now) {
            if last.contains(key) {
                continue;
            }
            match hint::relay_line(&report.url, &report.state) {
                Some((true, line)) if !stdout_is_data => println!("{line}"),
                Some((_, line)) => eprintln!("{line}"),
                None => continue,
            }
            told.store(true, Ordering::Relaxed);
        }
        last = now;
    }));
    let urls = settings.relay.join(", ");
    tokio::spawn(async move {
        tokio::time::sleep(RELAY_WAIT).await;
        if !said.load(Ordering::Relaxed) {
            eprintln!(
                "warning: no relay connected after {}s ({urls}); peers cannot find this device through a relay until one connects (still trying)",
                RELAY_WAIT.as_secs()
            );
        }
    });
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    // 스레드 하나 — 상주 메모리 · 유휴 깨어남을 줄인다(DR-7). 처리량이 모자라면 실측 뒤 바꾼다.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("runtime: {e}"))
}

/// 일이 지나간 뒤 조용해지면 쓰지 않는 메모리를 OS에 돌려준다(`mem.reclaim_idle_secs` · DR-17).
/// 주기마다 한 번 깨어나 누적 활동량만 본다 — 일이 없던 유휴에는 아무것도 부르지 않는다.
fn spawn_reclaim(secs: u64) {
    if secs == 0 {
        return;
    }
    tokio::spawn(async move {
        let mut reclaim = nlink_core::idle::Reclaim::new();
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(secs));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if reclaim.tick(nlink_agent::activity::total()) {
                let _ = nlink_plat::memory::release_unused();
            }
        }
    });
}

async fn endpoint(home_dir: &Path, settings: &Settings) -> Result<IrohTransport, String> {
    endpoint_at(home_dir, settings, settings.bind.clone()).await
}

/// `net.bind`에 포트를 못 박아 둔 채 그 포트를 이미 쓰는 프로그램(떠 있는 `expose`)이 있을 때 `doctor`가 대신
/// 묶을 주소(순수) — 같은 IP에 아무 포트. 포트를 정한 주소가 하나도 없으면 다시 해 볼 것이 없다(`None`).
fn any_port_binds(bind: &[std::net::SocketAddr]) -> Option<Vec<std::net::SocketAddr>> {
    bind.iter().any(|addr| addr.port() != 0).then(|| {
        bind.iter()
            .map(|addr| std::net::SocketAddr::new(addr.ip(), 0))
            .collect()
    })
}

async fn endpoint_at(
    home_dir: &Path,
    settings: &Settings,
    bind_addrs: Vec<std::net::SocketAddr>,
) -> Result<IrohTransport, String> {
    spawn_reclaim(settings.mem_reclaim_idle_secs);
    let secret = identity(home_dir)?;
    let opts = BindOptions {
        relay_urls: settings.relay.clone(),
        relay_token: settings.relay_token.get().map(str::to_owned),
        relay_quic_port: Some(settings.relay_quic_port),
        bind_addrs,
        dial_back_bind: settings.dial_back_bind.clone(),
        external_addrs: settings.external_addr.clone(),
        datagram_send_buffer: Some(settings.udp_send_buffer_bytes),
        initial_mtu: Some(settings.initial_mtu),
        datagram_guard: settings.udp_direct_guard,
        stream_receive_window: settings.stream_window_bytes,
        send_window: settings.send_window_bytes,
        receive_window: settings.receive_window_bytes,
        max_streams: Some(settings.max_streams),
        congestion: settings.congestion,
        idle_timeout_secs: Some(settings.idle_timeout_secs),
    };
    IrohTransport::bind(secret, opts)
        .await
        .map_err(|e| e.to_string())
}

/// 직접 경로를 못 만들었을 때 원인 후보를 `cause:` 줄로 알린다(DR-19 · docs/01 §4-5의 0단 — 감지 · 설명).
fn explain_no_path(
    transport: &IrohTransport,
    settings: &Settings,
    target: &PeerAddr,
    path: PathState,
) {
    use nlink_core::diag::{diagnose, NetFacts};
    let facts = NetFacts {
        path,
        relay: relay_link(transport, settings),
        peer_addrs_known: !target.direct.is_empty(),
        local_routable: is_routable(transport, settings),
    };
    for line in hint::cause_lines(&diagnose(&facts)) {
        eprintln!("cause: {line}");
    }
}

fn relay_link(
    transport: &IrohTransport,
    settings: &Settings,
) -> Option<nlink_core::diag::RelayLink> {
    use nlink_core::diag::RelayLink;
    (!settings.relay.is_empty()).then(|| {
        RelayLink::best(transport.relays().iter().map(|r| match r.state {
            nlink_iroh::RelayState::Connecting => RelayLink::Connecting,
            nlink_iroh::RelayState::Connected => RelayLink::Connected,
            nlink_iroh::RelayState::Displaced => RelayLink::Displaced,
            nlink_iroh::RelayState::Denied(_) => RelayLink::Refused,
            nlink_iroh::RelayState::Failed(_) => RelayLink::Failing,
        }))
        .unwrap_or(RelayLink::Connecting)
    })
}

/// 터널이 끝난 까닭을 알린다(표준 오류) — 이쪽 경로 정책이 끝냈으면 관측값으로 가리고, 상대가
/// "직접 경로를 만들지 못했다"며 먼저 닫았으면 뚫기 실패로 알린다(닫힘이 왔다는 것은 릴레이로는 닿았다는
/// 뜻이다). 양쪽이 같은 시간만큼 기다리다 거의 동시에 포기해서, 어느 쪽이 먼저든 같은 안내가 나와야 한다.
fn explain_end(
    transport: &IrohTransport,
    settings: &Settings,
    target: &PeerAddr,
    path: PathState,
    end: &TunnelEnd,
) {
    if matches!(end, TunnelEnd::Path(_)) {
        explain_no_path(transport, settings, target, path);
    } else if nlink_agent::tunnel::peer_found_no_direct_path(end) {
        for line in hint::cause_lines(&[nlink_core::diag::Cause::PunchFailed]) {
            eprintln!("cause: {line}");
        }
    }
}

/// 이 기기에 loopback 말고 쓸 주소가 있는가(진단의 "이 PC는 망에 닿아 있는가").
///
/// 알리는 주소 목록에는 사용자가 적은 바깥 주소(`net.external_addr`)도 섞여 있어, 그것만 보면 loopback에만
/// 묶인 끝점도 "닿아 있다"로 보인다 — 묶을 주소를 정했고 그것이 모두 loopback이면 목록을 보지 않고 거짓이다.
/// "바깥 주소와 같은 것을 빼고 센다"는 쓰지 않는다: 공인 주소가 인터페이스에 바로 붙은 PC가 그 주소를
/// 적으면 멀쩡한데 고장으로 보인다. 한계: 묶을 주소를 정하지 않았고 망이 끊긴 PC에 바깥 주소가 적혀 있으면 놓친다.
fn routable(direct: &[std::net::SocketAddr], bind: &[std::net::SocketAddr]) -> bool {
    if !bind.is_empty() && bind.iter().all(|a| a.ip().is_loopback()) {
        return false;
    }
    direct.iter().any(|a| !a.ip().is_loopback())
}

fn is_routable(transport: &IrohTransport, settings: &Settings) -> bool {
    routable(&transport.local_addr().direct, &settings.bind)
}

/// 이 기기가 알리는 주소를 찍는다: 실제로 듣는 주소는 `listen`, 사용자가 적은 바깥 주소는 `external`
/// (듣는 주소가 아니다 — `listen` 줄은 사용자가 `--addr`에 옮겨 적는 줄이라 섞지 않는다).
fn print_addrs(transport: &IrohTransport, settings: &Settings) {
    for addr in transport.local_addr().direct {
        if settings.external_addr.contains(&addr) {
            println!("external {addr}");
        } else {
            println!("listen {addr}");
        }
    }
}

/// `doctor` — 이 기기 쪽 망 상태를 점검해 알린다(DR-19 · docs/01 §4-5의 0단). 상대 없이 이쪽만 본다:
/// 묶인 주소 · 릴레이에 붙는지. 고장이 있으면 `cause:` 줄과 함께 실패로 끝난다(스크립트가 판정할 수 있게).
/// UDP가 밖으로 나가는지 · NAT 유형은 아직 재지 않는다 — 그렇다고 적는다.
pub(crate) fn doctor(home_dir: &Path, common: &Common) -> Result<(), String> {
    use nlink_core::diag::{check_local, RelayLink};
    let settings = settings(home_dir, common)?;
    runtime()?.block_on(async {
        // 붙기 전에 알린다 — 붙는 순간부터 떠 있는 expose가 자리를 내준다.
        if let Some(line) = shared_seat_notice(home_dir, &settings, true) {
            println!("{line}");
        }
        // `net.bind`의 포트를 떠 있는 `expose`가 쓰고 있으면 같은 IP의 다른 포트로 본다(T-80) — 점검은 그
        // 포트가 아니어도 할 수 있다. 다른 포트로도 묶이지 않으면 처음의 까닭을 그대로 알린다.
        let transport = match endpoint(home_dir, &settings).await {
            Ok(transport) => transport,
            Err(why) => {
                let Some(bind) = any_port_binds(&settings.bind) else {
                    return Err(why);
                };
                let Ok(transport) = endpoint_at(home_dir, &settings, bind).await else {
                    return Err(why);
                };
                println!(
                    "note: could not bind the net.bind address ({why}) - a running agent may be using its port; checking from another port on the same address"
                );
                transport
            }
        };
        println!("id {}", transport.local_id());
        print_addrs(&transport, &settings);
        // 릴레이는 결과가 날 때까지만 기다린다(붙었다 · 거절 · 실패 — 길어도 RELAY_WAIT).
        let deadline = std::time::Instant::now() + RELAY_WAIT;
        let mut link = relay_link(&transport, &settings);
        while link == Some(RelayLink::Connecting) && std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            link = relay_link(&transport, &settings);
        }
        // 기다릴 만큼 기다렸는데도 붙는 중이면 닿지 않는 것으로 본다.
        if link == Some(RelayLink::Connecting) {
            link = Some(RelayLink::Failing);
        }
        for report in transport.relays() {
            if let Some((_, line)) = hint::relay_line(&report.url, &report.state) {
                println!("{line}");
            }
        }
        let causes = check_local(link, is_routable(&transport, &settings));
        transport.close().await;
        let mut problems = 0;
        for (cause, line) in causes.iter().zip(hint::cause_lines(&causes)) {
            if cause.is_note() {
                println!("note: {line}");
            } else {
                problems += 1;
                eprintln!("cause: {line}");
            }
        }
        if problems > 0 {
            return Err(format!("{problems} problem(s) found on this device's side"));
        }
        println!("ok: nothing wrong found on this device's side (not checked: whether UDP gets out, NAT type)");
        Ok(())
    })
}

pub(crate) fn describe(end: &TunnelEnd) -> String {
    match end {
        TunnelEnd::Path(EndReason::NoDirectPath) => {
            "no direct path to the peer (direct-only: session data never goes through a relay)"
                .to_owned()
        }
        TunnelEnd::Path(reason) => format!("path policy ended the tunnel: {reason:?}"),
        TunnelEnd::Transport(e) => e.to_string(),
        TunnelEnd::Listener(kind) => format!("local listener failed: {kind:?}"),
        TunnelEnd::Unsupported(what) => (*what).to_owned(),
        TunnelEnd::NotLoopback => "local listener is not bound to loopback".to_owned(),
        TunnelEnd::Refused(Some(reply)) => format!("the peer refused the service: {reply:?}"),
        TunnelEnd::Refused(None) => "the peer closed the stream before answering".to_owned(),
    }
}

/// 일을 하다가 끝내라는 신호가 오면 `Ok(None)`으로 끝낸다 — 호출자가 끝점을 닫아 상대가 곧바로 알게 한다.
async fn until_signal<T>(
    work: impl std::future::Future<Output = Result<T, String>>,
) -> Result<Option<T>, String> {
    tokio::select! {
        done = work => done.map(Some),
        () = crate::platform::shutdown_signal() => Ok(None),
    }
}

/// `id` — 이 기기의 ID를 보여 준다(없으면 신원을 만든다).
pub(crate) fn id(home_dir: &Path) -> Result<(), String> {
    println!("{}", id_of(home_dir)?);
    Ok(())
}

/// 이 기기의 ID.
pub(crate) fn id_of(home_dir: &Path) -> Result<PeerId, String> {
    Ok(nlink_iroh::peer_id_of(&identity(home_dir)?))
}

/// `verify` — 이 기기와 `peer`의 안전번호. 양쪽이 같은 숫자를 보면 서로의 ID를 바르게 갖고 있다.
// 다른 명령과 같은 모양으로 받는다(`and_then`에 넘기는 값).
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn verify(home_dir: &Path, peer: PeerId) -> Result<(), String> {
    let own = id_of(home_dir)?;
    if own == peer {
        return Err("that is this device's own ID; give the other device's ID".to_owned());
    }
    println!(
        "safety-number {}",
        nlink_core::safety::safety_number(&own, &peer)
    );
    eprintln!(
        "Read this number to the other person (by voice or in person, not over the channel that carried the ID). They run 'nexa-link verify <your-id>' and must see the same number. If it differs, do not allow that device."
    );
    Ok(())
}

/// `relay-id` — 기기 ID를 릴레이 서버의 허용 · 차단 목록이 받는 표기로 출력한다.
// 깔때기 하나로 쓰려고 값으로 받는다(`and_then`에 그대로 넘긴다).
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn relay_id(peer: PeerId) -> Result<(), String> {
    let text = nlink_iroh::relay_id_of(&peer)
        .ok_or("this device ID is not a valid public key, so a relay cannot list it")?;
    println!("{text}");
    Ok(())
}

fn acl_file(home_dir: &Path) -> Result<AccessList, String> {
    home::load_acl(home_dir).map_err(|e| format!("allow list in {}: {e}", home_dir.display()))
}

/// 허용 목록을 읽고 고쳐 쓰는 동안 쥐는 잠금 — 명령줄 둘, 또는 명령줄과 에이전트가 겹쳐도 한쪽의 변경이
/// 사라지지 않게 한다.
/// `patient` = 잠깐 기다려 보는가(명령줄) — 에이전트는 기다리지 않는다(그동안 터널 중계가 멈춘다).
fn edit_lock(home_dir: &Path, patient: bool) -> Result<platform::EditLock, String> {
    platform::edit_lock(home_dir, patient)
        .map_err(|e| format!("allow list in {}: {e}", home_dir.display()))
}

fn save_acl(home_dir: &Path, acl: &AccessList) -> Result<(), String> {
    home::save_acl(home_dir, acl).map_err(|e| format!("allow list in {}: {e}", home_dir.display()))
}

/// 허용 목록 파일에 더한다 — 실제로 새로 들어가거나 기한이 바뀐 서비스를 돌려준다. 명령줄과 제어 통로가
/// 같이 쓴다(출력은 부르는 쪽이 한다).
fn apply_allow(
    home_dir: &Path,
    peer: PeerId,
    services: &[Service],
    for_secs: Option<u64>,
    patient: bool,
) -> Result<control::Changes, String> {
    let _editing = edit_lock(home_dir, patient)?;
    let mut acl = acl_file(home_dir)?;
    let now = nlink_core::acl::unix_now();
    // 지난 허용은 이참에 치운다(판정에는 이미 없는 것과 같다). 시계를 읽지 못했을 때는 치우지
    // 않는다 — 그때는 모든 기한이 지난 것으로 보여, 살아 있는 허용까지 파일에서 지우게 된다.
    if now != u64::MAX {
        acl.prune(now);
    }
    let until = match for_secs {
        None => None,
        // 시계를 읽지 못했으면(now = 최댓값) 기한을 셈할 수 없다 — 기한 없는 허용으로 바꿔 주지 않는다.
        Some(secs) => Some(
            now.checked_add(secs)
                .ok_or("cannot read the clock, so an expiry cannot be set")?,
        ),
    };
    let changed = services
        .iter()
        .copied()
        .filter(|service| acl.allow_until(peer, *service, until))
        .collect();
    save_acl(home_dir, &acl)?;
    Ok(control::Changes {
        whole_peer: false,
        services: changed,
    })
}

/// 허용 목록 파일에서 뺀다(서비스가 비면 그 기기를 통째로) — 실제로 빠진 것을 돌려준다.
fn apply_revoke(
    home_dir: &Path,
    peer: PeerId,
    services: &[Service],
    patient: bool,
) -> Result<control::Changes, String> {
    let _editing = edit_lock(home_dir, patient)?;
    let mut acl = acl_file(home_dir)?;
    let now = nlink_core::acl::unix_now();
    if now != u64::MAX {
        acl.prune(now);
    }
    let changes = if services.is_empty() {
        control::Changes {
            whole_peer: acl.revoke_peer(&peer),
            services: Vec::new(),
        }
    } else {
        control::Changes {
            whole_peer: false,
            services: services
                .iter()
                .copied()
                .filter(|service| acl.revoke(&peer, *service))
                .collect(),
        }
    };
    save_acl(home_dir, &acl)?;
    Ok(changes)
}

/// 이 홈으로 떠 있는 `expose`가 있으면 그쪽에 시킨다 — 파일을 쓰는 손이 하나가 되고(에이전트 계정이 쓴다)
/// UI와 같은 길을 탄다(DR-18). 에이전트가 없거나 · 이 OS에 통로가 없거나 · 옛 판이라 요청을 모르면 `None`
/// (부르는 쪽이 파일을 직접 고친다 — 같은 일을 두 번 해도 결과는 같다).
fn via_agent(
    home_dir: &Path,
    request: &control::Request,
) -> Option<Result<control::Changes, String>> {
    let reply = platform::control_ask(home_dir, &request.encode()).ok()?;
    match control::Changes::parse(&reply) {
        Ok(changes) => Some(Ok(changes)),
        Err(control::ControlError::Refused(why))
            if why != control::ControlError::UnknownRequest.to_string() =>
        {
            Some(Err(why))
        }
        Err(_) => None,
    }
}

/// 서비스를 제어 통로의 한 요청이 싣는 수(`control::MAX_SERVICES`)씩 나눠 시킨다 — 한꺼번에 보내면
/// 떠 있는 에이전트가 "malformed control message"로 거절한다(파일을 직접 고칠 때는 되던 명령이
/// 에이전트가 떠 있다는 까닭만으로 안 되면 안 된다). 조각마다 에이전트에 먼저 묻고(`ask`), 에이전트가
/// 없으면 직접 한다(`direct`). 빈 목록(기기를 통째로)은 요청 하나다. 도중에 실패하면 거기서 멈추고
/// 그때까지 된 것은 그대로 남는다 — 다시 돌려도 결과는 같다.
fn in_parts(
    services: &[Service],
    ask: impl Fn(&[Service]) -> Option<Result<control::Changes, String>>,
    direct: impl Fn(&[Service]) -> Result<control::Changes, String>,
) -> Result<control::Changes, String> {
    let mut all = control::Changes {
        whole_peer: false,
        services: Vec::new(),
    };
    let mut parts: Vec<&[Service]> = services.chunks(control::MAX_SERVICES).collect();
    if parts.is_empty() {
        parts.push(&[]);
    }
    for part in parts {
        let done = match ask(part) {
            Some(done) => done,
            None => direct(part),
        };
        let done = done.map_err(|why| {
            if all.services.is_empty() {
                why
            } else {
                format!(
                    "only partly done ({} of them); then: {why}",
                    all.services.len()
                )
            }
        })?;
        all.whole_peer |= done.whole_peer;
        all.services.extend(done.services);
    }
    Ok(all)
}

/// `allow` — 허용 목록에 기기 × 서비스를 더한다. `for_secs`를 주면 지금부터 그 초만큼만 허용한다
/// (기한부 허가). 떠 있는 `expose`가 있으면 제어 통로로 시키고, 없으면 파일을 직접 고친다.
pub(crate) fn allow(
    home_dir: &Path,
    peer: PeerId,
    services: &[Service],
    for_secs: Option<u64>,
) -> Result<(), String> {
    let changes = in_parts(
        services,
        |part| {
            let request = control::Request::Allow {
                peer,
                services: part.to_vec(),
                for_secs,
            };
            via_agent(home_dir, &request)
        },
        |part| apply_allow(home_dir, peer, part, for_secs, true),
    )?;
    for service in &changes.services {
        match for_secs {
            None => println!("allowed {} {service}", peer.short()),
            Some(secs) => println!(
                "allowed {} {service} for {}",
                peer.short(),
                hint::duration(secs)
            ),
        }
    }
    Ok(())
}

/// `revoke` — 허용 목록에서 뺀다. 서비스를 주지 않으면 그 기기를 통째로 뺀다.
pub(crate) fn revoke(home_dir: &Path, peer: PeerId, services: &[Service]) -> Result<(), String> {
    let changes = in_parts(
        services,
        |part| {
            let request = control::Request::Revoke {
                peer,
                services: part.to_vec(),
            };
            via_agent(home_dir, &request)
        },
        |part| apply_revoke(home_dir, peer, part, true),
    )?;
    if changes.whole_peer {
        println!("revoked {}", peer.short());
    }
    for service in &changes.services {
        println!("revoked {} {service}", peer.short());
    }
    Ok(())
}

/// 보여 줄 때 쓰는 이름 — 별칭 파일을 읽지 못하면 이름 없이 보이고 한 줄 알린다(보는 명령을 멈추지 않는다).
fn names_to_show(home_dir: &Path) -> Aliases {
    alias_file(home_dir).unwrap_or_else(|e| {
        eprintln!("warning: names are not shown ({e})");
        Aliases::new()
    })
}

fn alias_file(home_dir: &Path) -> Result<Aliases, String> {
    home::load_aliases(home_dir).map_err(|e| format!("names in {}: {e}", home_dir.display()))
}

/// 이 PC가 이미 아는 기기 — 허용 목록과 맡긴 나가는 연결. ID 앞부분은 이 안에서만 풀린다.
/// 파일을 읽지 못하면 멈춘다: 후보가 줄어든 채 풀면 둘에 맞아 거절돼야 할 앞부분이 하나로 풀릴 수 있다.
fn known_peers(home_dir: &Path) -> Result<Vec<PeerId>, String> {
    let mut known: Vec<PeerId> = acl_file(home_dir)?.iter().map(|(peer, _)| *peer).collect();
    let links = home::load_links_text(home_dir)
        .map_err(|e| format!("links in {}: {e}", home_dir.display()))?;
    let (saved, unread) = crate::links::parse_saved(&links);
    // 읽지 못한 줄에 앞부분이 겹치는 기기가 있을 수 있다 — 모르는 채로 고르지 않는다.
    if !unread.is_empty() {
        return Err(format!(
            "links in {}: {} line(s) cannot be read",
            home_dir.display(),
            unread.len()
        ));
    }
    known.extend(saved.iter().map(crate::links::Saved::peer));
    Ok(known)
}

/// 명령줄에서 가리킨 말(전체 ID · 붙인 이름 · ID 앞부분)을 **전체 ID로 푼다**. 이 함수가 별칭이 닿는 마지막
/// 자리다 — 이 뒤의 송신 · 수신 · 허용 판정 · 저장 · 기록은 전체 ID만 쓴다(사용자 확정 2026-12-29).
/// `note` = 이름이나 앞부분으로 가리켰을 때 실제 기기를 표준 오류로 한 줄 보인다(별칭 파일이 바뀌었으면
/// 눈에 띄게) — `proxy`만 조용하다(ssh가 접속할 때마다 그 줄을 화면에 내보낸다).
pub(crate) fn peer(home_dir: &Path, peer: &PeerRef, note: bool) -> Result<PeerId, String> {
    if let PeerRef::Id(id) = peer {
        return Ok(*id);
    }
    let aliases = alias_file(home_dir)?;
    // 붙인 이름은 별칭 파일만으로 풀린다 — 아는 기기 목록(허용 목록 · 링크)은 앞부분일 때만 읽는다
    // (그 파일이 깨져도 이름으로 가리킨 명령은 돌게).
    let named = matches!(peer, PeerRef::Word(word) if aliases.get(word).is_some());
    let known = if named {
        Vec::new()
    } else {
        known_peers(home_dir).map_err(|e| {
            format!("{e}; the start of a device ID is not looked up, give the whole ID or a name")
        })?
    };
    let id = alias::resolve(peer, &aliases, known).map_err(|e| e.to_string())?;
    if note {
        eprintln!("{peer} = {id}");
    }
    Ok(id)
}

/// `alias` — 기기에 이름을 붙인다(같은 이름이 있으면 바꾼다). 기기는 전체 ID로 적어 둔다.
pub(crate) fn alias(home_dir: &Path, name: &str, target: &PeerRef) -> Result<(), String> {
    let _lock = edit_lock(home_dir, true)?;
    let id = peer(home_dir, target, false)?;
    let mut aliases = alias_file(home_dir)?;
    let before = aliases.set(name, id).map_err(|e| format!("name: {e}"))?;
    home::save_aliases(home_dir, &aliases)
        .map_err(|e| format!("names in {}: {e}", home_dir.display()))?;
    match before {
        Some(old) if old != id => println!("{name} = {id} (was {old})"),
        _ => println!("{name} = {id}"),
    }
    Ok(())
}

/// `unalias` — 이름을 뗀다. 허용 목록과 나가는 연결은 그대로다(그것들은 전체 ID로 적혀 있다).
pub(crate) fn unalias(home_dir: &Path, name: &str) -> Result<(), String> {
    let _lock = edit_lock(home_dir, true)?;
    let mut aliases = alias_file(home_dir)?;
    let Some(id) = aliases.remove(name) else {
        return Err(format!("no device is named \"{name}\" on this PC"));
    };
    home::save_aliases(home_dir, &aliases)
        .map_err(|e| format!("names in {}: {e}", home_dir.display()))?;
    println!("removed the name {name} (it was {id})");
    Ok(())
}

/// `aliases` — 붙인 이름을 파일 형식 그대로 보여 주고, 이름이 없는 아는 기기는 주석으로 보인다
/// (그 기기는 ID 앞부분으로 칠 수 있다).
pub(crate) fn aliases(home_dir: &Path) -> Result<(), String> {
    let aliases = alias_file(home_dir)?;
    print!("{}", aliases.to_text());
    // 붙인 이름은 이미 보였다 — 아는 기기를 읽지 못해도 이 명령은 성공이고, 못 보인 것만 알린다.
    let mut unnamed = known_peers(home_dir).unwrap_or_else(|e| {
        eprintln!("warning: devices without a name are not listed ({e})");
        Vec::new()
    });
    unnamed.sort_unstable();
    unnamed.dedup();
    for id in unnamed.iter().filter(|id| aliases.name_of(id).is_none()) {
        println!(
            "# no name: {id}  (type its first characters, e.g. {})",
            id.short()
        );
    }
    Ok(())
}

/// `allowed` — 허용 목록 파일을 그 형식 그대로 보여 준다. 기한부 허용에는 남은 시간을 주석으로 단다
/// (주석이라 출력을 그대로 파일로 써도 읽힌다).
pub(crate) fn allowed(home_dir: &Path) -> Result<(), String> {
    let now = nlink_core::acl::unix_now();
    let names = names_to_show(home_dir);
    for line in acl_file(home_dir)?.to_text().lines() {
        print!(
            "{}",
            hint::with_names(&hint::with_expiry_note(line, now), &names)
        );
    }
    Ok(())
}

/// `ssh-config` — `~/.ssh/config`에 붙여 넣을 블록을 출력한다(파일은 고치지 않는다).
pub(crate) fn ssh_config(
    common: &Common,
    peer: PeerId,
    service: Service,
    name: Option<&str>,
    addrs: &[std::net::SocketAddr],
) -> Result<(), String> {
    let default_name = format!("nl-{}", peer.short());
    let alias = name.unwrap_or(&default_name);
    if !hint::valid_ssh_alias(alias) {
        return Err(format!(
            "--name: '{alias}' cannot be an ssh host alias (use letters, digits, '.', '_', '-')"
        ));
    }
    let exe =
        std::env::current_exe().map_err(|e| format!("cannot find this program's path: {e}"))?;
    let exe = exe
        .to_str()
        .ok_or("this program's path is not valid UTF-8")?;
    // proxy가 같은 설정으로 뜨도록, 이번에 준 공통 옵션을 그대로 넘긴다.
    let mut extra = Vec::new();
    if let Some(home) = &common.home {
        // ssh는 어느 폴더에서든 불린다 — 상대 경로를 절대 경로로 바꿔 적는다.
        let abs = std::path::absolute(home).map_err(|e| format!("--home {home}: {e}"))?;
        let abs = abs.to_str().ok_or("--home path is not valid UTF-8")?;
        extra.extend(["--home".to_owned(), abs.to_owned()]);
    }
    for addr in addrs {
        extra.extend(["--addr".to_owned(), addr.to_string()]);
    }
    for bind in &common.bind {
        extra.extend(["--bind".to_owned(), bind.to_string()]);
    }
    for relay in &common.relay {
        extra.extend(["--relay".to_owned(), relay.clone()]);
    }
    print!(
        "{}",
        hint::ssh_config(alias, exe, &peer, service, &extra, platform::OS_KIND)
    );
    Ok(())
}

/// `autostart` — 로그인 때 `expose`를 띄우는 이 OS의 정의를 출력한다(아무것도 설치하지 않는다).
///
/// `--enable` · `--disable` · `--state`는 출력하는 대신 이 사용자의 로그인 항목을 등록 · 해제 · 확인한다
/// (DR-30 — 창의 설정 화면에 있는 스위치와 같은 일 · 다음 로그인부터 듣는다).
pub(crate) fn autostart(
    common: &Common,
    program: Option<&str>,
    login: Option<crate::cli::Login>,
) -> Result<(), String> {
    use crate::cli::Login;
    use nlink_plat::login::{self, Item};
    use nlink_plat::service;
    // 시스템 서비스(`--system`): 로그인 항목이 아니라 부팅 때 도는 서비스를 등록 · 해제 · 확인한다
    // (관리자 권한 — 설치본이 하는 일과 같다).
    match login {
        Some(Login::State) if common.system => {
            let on = service::state(crate::platform::OS_KIND)
                .map_err(|e| format!("autostart --system --state: {e}"))?;
            println!("{}", if on { "on" } else { "off" });
            return Ok(());
        }
        Some(Login::Disable) if common.system => {
            service::disable(crate::platform::OS_KIND)
                .map_err(|e| format!("autostart --system --disable: {e}"))?;
            println!("off: the system service is stopped and no longer starts at boot (its settings folder is kept)");
            return Ok(());
        }
        _ => {}
    }
    match login {
        Some(Login::State) => {
            println!(
                "{}",
                if login::is_registered(Item::Agent) {
                    "on"
                } else {
                    "off"
                }
            );
            // 포터블 폴더를 옮기거나 지우면 항목은 옛 경로를 가리킨 채 남는다 — 답("on")은 그대로 두고 알린다.
            if let Some(gone) = login::lost_program(Item::Agent) {
                eprintln!(
                    "note: the login item starts {}, which is no longer there; run 'nexa-link autostart --enable' again from where the program is now",
                    gone.display()
                );
            }
            return Ok(());
        }
        Some(Login::Disable) => {
            login::unregister(Item::Agent).map_err(|e| format!("autostart --disable: {e}"))?;
            println!("off: 'expose' no longer starts when you log in (a running one keeps running; see 'stop')");
            return Ok(());
        }
        Some(Login::Enable) | None => {}
    }
    // 설치본을 만들 때는 "설치될 자리"를 적는다(`--program`) — 그 밖에는 지금 도는 이 프로그램.
    let exe = match program {
        Some(path) => std::path::PathBuf::from(path),
        None => {
            std::env::current_exe().map_err(|e| format!("cannot find this program's path: {e}"))?
        }
    };
    if !exe.is_absolute() {
        return Err("--program must be an absolute path".to_owned());
    }
    let exe = exe
        .to_str()
        .ok_or("this program's path is not valid UTF-8")?;
    // 자동 시작은 어느 폴더에서 뜰지 모른다 — 상대 경로를 절대 경로로 바꿔 적는다.
    let mut args = Vec::new();
    if starts_in_background(crate::platform::OS_KIND, common.system) {
        args.push("--background".to_owned());
    }
    if common.system {
        // 시스템 서비스: 홈 = 기기 공용 폴더(서비스에는 사용자 환경이 없다 · --home과 함께 쓸 수 없다).
        args.push("--system".to_owned());
    }
    // 홈이 환경 변수(NLINK_HOME)로 정해져 있어도 적는다 — 자동 시작에는 이 셸의 환경이 없어서,
    // 빼먹으면 기본 폴더에서 새 신원으로 뜬다(기기 ID가 달라진다).
    let home = common
        .home
        .clone()
        .or_else(|| {
            std::env::var("NLINK_HOME")
                .ok()
                .filter(|dir| !dir.is_empty())
        })
        .filter(|_| !common.system);
    if let Some(home) = &home {
        let abs = std::path::absolute(home).map_err(|e| format!("--home {home}: {e}"))?;
        let abs = abs.to_str().ok_or("--home path is not valid UTF-8")?;
        args.extend(["--home".to_owned(), abs.to_owned()]);
    }
    for bind in &common.bind {
        args.extend(["--bind".to_owned(), bind.to_string()]);
    }
    for relay in &common.relay {
        args.extend(["--relay".to_owned(), relay.clone()]);
    }
    if login.is_some() && common.system {
        let done = service::enable(crate::platform::OS_KIND, exe, &args)
            .map_err(|e| format!("autostart --system --enable: {e}"))?;
        for note in &done.notes {
            println!("note: {note}");
        }
        println!(
            "on: the system service is registered and was started ({}); see 'nexa-link --system status'",
            done.program
        );
        println!("nobody can connect until you allow a device: nexa-link --system allow <peer-id> <service>");
        return Ok(());
    }
    if login.is_some() {
        let replaced = login::register(Item::Agent, std::path::Path::new(exe), &args)
            .map_err(|e| format!("autostart --enable: {e}"))?;
        if let Some(path) = replaced {
            // 그 자리는 `autostart`가 안내하는 손 등록 자리와 같다 — 고쳐 둔 정의였을 수 있다.
            println!(
                "note: replaced a different definition at {}",
                path.display()
            );
        }
        println!("on: 'expose' starts when you log in, from the next login on (start it now with 'nexa-link expose')");
        if crate::platform::OS_KIND == nlink_plat::home::OsKind::Windows {
            println!("note: it starts in the background (no console window stays open); a console window may flash at login. End it with 'nexa-link stop'");
        }
        return Ok(());
    }
    let text = if common.system {
        crate::autostart::system_definition(crate::platform::OS_KIND, exe, &args)
    } else {
        crate::autostart::definition(crate::platform::OS_KIND, exe, &args)
    };
    print!("{text}");
    Ok(())
}

/// 로그인할 때 뜨는 `expose`를 뒤로 보낼 것인가(`--background`) — Windows의 사용자 로그인 항목만.
///
/// Windows의 `expose`는 콘솔 프로그램이라 로그인 때 뜨면 콘솔 창이 남고, 닫으면 에이전트가 끝난다.
/// macOS(launchd) · Linux(systemd)는 창이 없고 프로세스를 직접 지켜보므로 앞에서 돌아야 한다. Windows의
/// 부팅 작업(`--system`)도 작업 스케줄러가 그 프로세스를 지켜보므로 그대로 둔다.
fn starts_in_background(os: nlink_plat::home::OsKind, system: bool) -> bool {
    os == nlink_plat::home::OsKind::Windows && !system
}

/// 실행 중에 바뀌는 허용 목록 — 판정할 때마다 파일을 다시 읽는다.
///
/// 판정은 연결 요청(스트림 열기 · UDP 흐름 열기)마다 한 번뿐이고 파일은 작다. 변경 감시(시각 ·
/// 크기 비교)는 놓치는 경우가 생기므로 쓰지 않는다 — 회수가 반영되지 않는 것은 보호의 실패다.
/// 파일을 읽지 못하거나 형식이 틀리면 파일 몫은 전부 거절한다(`--allow`로 준 것만 남는다).
#[derive(Debug)]
struct LiveAcl {
    home_dir: std::path::PathBuf,
    extra: AccessList,
    /// 접속을 받는 시간대(옵션). 밖이면 `--allow`로 준 것도 포함해 전부 거절한다.
    hours: Option<nlink_core::acl::Hours>,
    /// 읽기 실패를 이미 알렸는가(같은 경고를 요청마다 되풀이하지 않게).
    broken: std::sync::atomic::AtomicBool,
}

impl nlink_core::acl::Access for LiveAcl {
    fn decide(&self, peer: &PeerId, service: Service) -> nlink_core::acl::Decision {
        use nlink_core::acl::Decision;
        use std::sync::atomic::Ordering;
        // 열린 세션의 재확인도 이 판정을 지나므로, 시간대가 끝나면 열린 세션도 끊긴다.
        if self
            .hours
            .is_some_and(|h| !h.contains(nlink_core::acl::unix_now()))
        {
            return Decision::DenyOutsideHours;
        }
        let extra = self.extra.decide(peer, service);
        if extra == Decision::Allow {
            return Decision::Allow;
        }
        let file = match home::load_acl(&self.home_dir) {
            Ok(file) => {
                self.broken.store(false, Ordering::Relaxed);
                file.decide(peer, service)
            }
            Err(e) => {
                if !self.broken.swap(true, Ordering::Relaxed) {
                    eprintln!("warning: allow list unreadable, refusing everyone in it: {e}");
                }
                Decision::DenyUnknownPeer
            }
        };
        merge_decisions(extra, file)
    }
}

/// `--allow`로 준 목록의 판정과 파일의 판정을 하나로 합친다(순수 계산 · 시간대 판정은 이 앞에서 끝났다).
///
/// 어느 한쪽이 허용하면 허용이다. 아니면 **어느 한쪽이라도 그 기기를 알면** "서비스만 안 됨"이다 — 전에는
/// 파일의 답을 그대로 돌려줘, `--allow`로만 준 기기가 다른 서비스를 물으면 모르는 기기로 세었다(모르는
/// 기기의 연결 상한에 걸리고 되걸기도 받지 못했다).
fn merge_decisions(
    extra: nlink_core::acl::Decision,
    file: nlink_core::acl::Decision,
) -> nlink_core::acl::Decision {
    use nlink_core::acl::Decision;
    if extra == Decision::Allow || file == Decision::Allow {
        Decision::Allow
    } else if extra == Decision::DenyService || file == Decision::DenyService {
        Decision::DenyService
    } else {
        file
    }
}

/// `expose` — 허용된 기기에게 이 PC의 서비스를 연다.
pub(crate) fn expose(home_dir: &Path, common: &Common, extra: AccessList) -> Result<(), String> {
    let settings = settings(home_dir, common)?;
    // 허용 목록 = 파일 ∪ 이번 실행의 --allow(파일은 바꾸지 않는다). 파일은 요청마다 다시 읽으므로
    // 실행 중의 allow · revoke가 다음 요청부터 반영된다. 시작할 때 한 번 읽어 오류를 일찍 알린다.
    // "아무도 없다"는 지금 살아 있는 허용으로 센다(기한이 지난 줄만 남은 파일도 아무도 없는 것이다).
    let mut live = acl_file(home_dir)?;
    live.prune(nlink_core::acl::unix_now());
    let nobody = live.is_empty() && extra.is_empty();
    let acl = LiveAcl {
        home_dir: home_dir.to_owned(),
        extra,
        hours: settings.acl_hours,
        broken: std::sync::atomic::AtomicBool::new(false),
    };
    // 한 홈에 에이전트 하나 — 같은 신원으로 끝점이 둘 뜨면 서로의 경로를 밀어내고, 둘째는 `status` ·
    // `stop`에도 보이지 않는다. 끝점을 만들기 전에 잠금부터 잡는다(홈 폴더는 신원을 읽으며 생긴다).
    identity(home_dir)?;
    // 잠금은 `stop` · `status`가 "에이전트가 살아 있는가"를 볼 때 잠깐 쥐었다 놓기도 한다 — 그 틈에 걸려
    // 헛되이 거절되지 않게 몇 번 다시 잡아 본다(진짜로 떠 있는 에이전트는 놓지 않으므로 결과는 같다).
    let mut tries = 0;
    let lock = loop {
        match platform::agent_lock(home_dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && tries < LOCK_TRIES => {
                tries += 1;
                std::thread::sleep(LOCK_RETRY);
            }
            other => break other,
        }
    };
    let lock = lock.map_err(|e| match e.kind() {
        std::io::ErrorKind::AddrInUse => format!(
            "another 'nexa-link expose' is already running with this home ({}); stop it first ('nexa-link stop')",
            home_dir.display()
        ),
        _ => format!("{}: {e}", home_dir.display()),
    })?;
    runtime()?.block_on(async {
        let transport = Arc::new(endpoint(home_dir, &settings).await?);
        let relay_board = RelayBoard::default();
        announce_relays_into(&transport, &settings, false, Some(Arc::clone(&relay_board)));
        println!("id {}", transport.local_id());
        print_addrs(&transport, &settings);
        if nobody {
            eprintln!("warning: nobody is allowed yet (run 'nexa-link allow <peer-id> <service>')");
        }
        // 제어 통로(`nexa-link status`가 붙는다). 열지 못해도 터널은 돈다.
        let sessions = Arc::new(nlink_agent::sessions::Sessions::default());
        let (id, started) = (transport.local_id(), std::time::Instant::now());
        let asked = Arc::clone(&sessions);
        // `nexa-link stop`이 오면 깨운다(허가 하나를 남기므로 기다리기 전에 와도 놓치지 않는다).
        let stop = Arc::new(tokio::sync::Notify::new());
        let stop_asked = Arc::clone(&stop);
        let ctl_home = home_dir.to_path_buf();
        // 접속 기록 파일(옵션): 상대 경로는 홈 폴더 기준.
        let file = (!settings.audit_file.is_empty()).then(|| {
            audit_log::AuditFile::new(
                home_dir.join(&settings.audit_file),
                settings.audit_max_bytes,
            )
        });
        let audit: Arc<dyn Audit> = Arc::new(ConsoleAudit {
            stdout_is_data: false,
            file,
            limits: Some(ConsoleLimits {
                refusals: audit_log::Limited::refusals(),
                paths: audit_log::Limited::paths(),
            }),
        });
        // 나가는 접속도 이 끝점이 맡는다(`link`) — 되걸려 온 연결은 받는 고리가 등록부로 넘겨 준다.
        let backs = Arc::new(DialBacks::new());
        let links = crate::links::Links::new(crate::links::LinkSetup {
            transport: Arc::clone(&transport),
            backs: Arc::clone(&backs),
            tunnel: settings.tunnel(),
            relay: settings.relay.first().cloned(),
            port_tries: settings.port_tries,
            retry_max_secs: settings.reconnect_max_secs,
            changes: watch_changes(&transport, &settings),
            audit: Arc::clone(&audit),
            home: home_dir.to_path_buf(),
        });
        links.restore();
        let linked = Arc::clone(&links);
        let opened =
            platform::control_serve(&lock, home_dir, control::MAX_REQUEST_LEN, move |line| {
                match control::Request::parse(line) {
                    Ok(control::Request::Status) => control::Status {
                        id,
                        uptime_secs: started.elapsed().as_secs(),
                        version: env!("CARGO_PKG_VERSION").to_owned(),
                        relays: relay_board
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .clone(),
                        sessions: asked
                            .snapshot()
                            .iter()
                            .map(|s| control::SessionInfo {
                                peer: s.peer,
                                service: s.service,
                                kind: s.kind,
                                age_secs: s.age.as_secs(),
                                udp_sending: s.udp_sending,
                            })
                            .collect(),
                        links: linked.snapshot(),
                    }
                    .encode(),
                    Ok(control::Request::Link {
                        peer,
                        service,
                        port,
                        addrs,
                    }) => match linked.open(peer, service, port, addrs) {
                        Ok(link) => control::encode_links(&[link]),
                        Err(why) => control::encode_failure(&why),
                    },
                    Ok(control::Request::Unlink { peer, service }) => {
                        control::encode_links(&linked.close(peer, service))
                    }
                    Ok(control::Request::Stop) => {
                        stop_asked.notify_one();
                        control::encode_ack()
                    }
                    // 쓰기 요청 — 통로(소켓 0600)에 닿을 수 있는 쪽은 허용 목록 파일도 고칠 수 있는 쪽이다.
                    // 파일을 고치면 판정(`LiveAcl`)이 그 파일을 다시 읽어 따른다.
                    Ok(control::Request::Allow {
                        peer,
                        services,
                        for_secs,
                    }) => match apply_allow(&ctl_home, peer, &services, for_secs, false) {
                        Ok(changes) => {
                            for service in &changes.services {
                                eprintln!("control: allowed {} {service}", peer.short());
                            }
                            changes.encode()
                        }
                        Err(why) => control::encode_failure(&why),
                    },
                    Ok(control::Request::Revoke { peer, services }) => {
                        match apply_revoke(&ctl_home, peer, &services, false) {
                            Ok(changes) => {
                                if changes.whole_peer {
                                    eprintln!("control: revoked {}", peer.short());
                                }
                                for service in &changes.services {
                                    eprintln!("control: revoked {} {service}", peer.short());
                                }
                                changes.encode()
                            }
                            Err(why) => control::encode_failure(&why),
                        }
                    }
                    Ok(control::Request::Allowed) => match acl_file(&ctl_home) {
                        Ok(acl) => control::encode_rules(&acl.to_text()),
                        Err(why) => control::encode_failure(&why),
                    },
                    Err(e) => control::encode_error(&e),
                }
            });
        let control_open = opened.is_ok();
        match opened {
            Ok(()) => {}
            // 이 OS에는 아직 제어 통로가 없다 — `status` 명령이 그렇게 알린다.
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {}
            Err(e) => eprintln!("warning: 'nexa-link status' will not work for this run: {e}"),
        }
        println!("ready");
        let cfg = ServeConfig {
            acl: Arc::new(acl),
            sessions: Arc::clone(&sessions),
            tunnel: settings.tunnel(),
            audit,
        };
        let serving = serve_sharing(Arc::clone(&transport), Arc::new(cfg), backs);
        tokio::pin!(serving);
        let served = until_signal(async {
            tokio::select! {
                end = &mut serving => Err::<(), _>(describe(&end)),
                () = stop.notified() => {
                    // 승낙 답이 통로로 나갈 틈을 준 뒤 끝낸다(답은 요청을 처리한 태스크가 쓴다).
                    tokio::time::sleep(STOP_GRACE).await;
                    Ok(())
                }
            }
        })
        .await;
        links.close_all();
        transport.close().await;
        if served.is_ok() {
            // 멈춤이나 신호로 끝난다: 끝점을 닫았으니 열려 있던 세션이 곧 끝난다 — 그 끝이 로그와 접속 기록
            // 파일에 남도록 제공 고리가 스스로 돌아올 때까지 둔다(고리가 상한을 지킨다 · 여유를 조금 더 준다).
            let _ = tokio::time::timeout(STOP_DRAIN, &mut serving).await;
        }
        if control_open {
            platform::control_cleanup(home_dir);
        }
        served.map(|_| ())
    })
}

/// 뒤에서 띄운 `expose`가 답하기를 기다리는 한도 · 다시 물어보는 간격.
const BACKGROUND_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
const BACKGROUND_POLL: std::time::Duration = std::time::Duration::from_millis(100);

/// `expose --background` — 같은 프로그램을 콘솔 창 없이 · 이 터미널에 매이지 않게 다시 띄우고, 제어 통로가
/// 답하면 끝난다. `args` = 이 프로그램이 받은 인자 그대로(`--background`만 뺀다).
///
/// 뒤에서 도는 프로그램의 출력은 버려진다 — 곧바로 끝났으면 그 사실과 까닭을 보는 방법을 알리고 실패로 끝난다.
pub(crate) fn expose_background(home_dir: &Path, args: &[&str]) -> Result<(), String> {
    let status = control::Request::Status.encode();
    if platform::control_ask(home_dir, &status).is_ok() {
        return Err(format!(
            "another 'nexa-link expose' is already running with this home ({})",
            home_dir.display()
        ));
    }
    let program =
        platform::program_path().map_err(|e| format!("cannot find this program's path: {e}"))?;
    let mut child = platform::background_command(&program)
        .args(args.iter().filter(|a| **a != "--background"))
        .spawn()
        .map_err(|e| format!("cannot run {}: {e}", program.display()))?;
    let asked = std::time::Instant::now();
    loop {
        if let Ok(Some(code)) = child.try_wait() {
            return Err(format!(
                "'expose' ended right away ({code}); run it without --background to see why"
            ));
        }
        if let Ok(reply) = platform::control_ask(home_dir, &status) {
            // 답한 것이 방금 띄운 것인지는 묻지 않는다 — 홈 잠금이 하나만 뜨게 한다.
            let id = control::Status::parse(&reply)
                .map(|s| format!(" {}", s.id))
                .unwrap_or_default();
            println!("started{id}");
            eprintln!("note: it runs in the background; see 'nexa-link status', end it with 'nexa-link stop'");
            return Ok(());
        }
        if asked.elapsed() >= BACKGROUND_WAIT {
            return Err(
                "'expose' was started but does not answer yet; check 'nexa-link status'".to_owned(),
            );
        }
        std::thread::sleep(BACKGROUND_POLL);
    }
}

/// `stop` 요청을 받은 뒤 끝내기 전에 승낙 답이 나가도록 두는 틈.
const STOP_GRACE: std::time::Duration = std::time::Duration::from_millis(50);
/// 끝점을 닫은 뒤 열려 있던 세션들이 끝을 기록하기를 기다리는 한도(제공 고리의 상한보다 조금 길게).
const STOP_DRAIN: std::time::Duration = std::time::Duration::from_secs(3);
/// `stop`이 승낙을 받은 뒤 에이전트가 실제로 사라지기를 기다리는 한도 · 다시 물어보는 간격.
/// 에이전트는 끝점을 닫고(상대에게 알림) 나서야 끝나므로 넉넉히 둔다.
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
/// 에이전트 잠금을 다시 잡아 보는 횟수 · 간격(`expose`를 띄울 때).
const LOCK_TRIES: u32 = 3;
const LOCK_RETRY: std::time::Duration = std::time::Duration::from_millis(50);
const STOP_POLL: std::time::Duration = std::time::Duration::from_millis(50);

/// 떠 있는 `expose`에게 요청 하나를 보내고 답 글을 받는다(오류는 명령 이름을 붙여 사람이 읽을 글로).
fn ask_agent(home_dir: &Path, what: &str, request: &control::Request) -> Result<String, String> {
    use std::io::ErrorKind;
    platform::control_ask(home_dir, &request.encode()).map_err(|e| match e.kind() {
        ErrorKind::Unsupported => format!("'{what}' is not available on this OS yet"),
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => format!(
            "no running 'nexa-link expose' answers for this home ({})",
            home_dir.display()
        ),
        _ => format!("{what}: {e}"),
    })
}

/// `stop` — 이 홈으로 떠 있는 `expose`를 정상 종료시킨다. 승낙을 받은 뒤 실제로 사라질 때까지 기다려
/// `stopped`를 찍으므로, 이 명령이 0으로 끝나면 곧바로 같은 홈으로 다시 띄워도 된다.
pub(crate) fn stop(home_dir: &Path) -> Result<(), String> {
    use std::io::ErrorKind;
    let reply = ask_agent(home_dir, "stop", &control::Request::Stop)?;
    control::parse_ack(&reply).map_err(|e| format!("stop: {e}"))?;
    let asked = std::time::Instant::now();
    loop {
        // 에이전트 잠금이 잡히면 그 프로세스는 끝난 것이다(잠금은 곧바로 놓는다 — 이 값은 버려진다).
        match platform::agent_lock(home_dir) {
            Ok(_released) => {
                println!("stopped");
                return Ok(());
            }
            Err(e) if e.kind() != ErrorKind::AddrInUse => return Err(format!("stop: {e}")),
            Err(_) if asked.elapsed() >= STOP_WAIT => {
                return Err("stop: the agent accepted the request but is still running".to_owned());
            }
            _ => std::thread::sleep(STOP_POLL),
        }
    }
}

/// `status` — 이 홈으로 떠 있는 `expose`에게 물어 지금 상태를 보여 준다.
pub(crate) fn status(home_dir: &Path) -> Result<(), String> {
    let reply = ask_agent(home_dir, "status", &control::Request::Status)?;
    let status = control::Status::parse(&reply).map_err(|e| format!("status: {e}"))?;
    let text = hint::status_text(&status);
    print!("{}", hint::with_names(&text, &names_to_show(home_dir)));
    Ok(())
}

/// `link` — 떠 있는 `expose`에게 나가는 접속을 맡긴다. 맡은 줄(`link <ID> <서비스> 127.0.0.1:<포트> <상태>`)을 찍는다.
pub(crate) fn link(
    home_dir: &Path,
    peer: PeerId,
    service: Service,
    port: Option<u16>,
    addrs: Vec<std::net::SocketAddr>,
) -> Result<(), String> {
    let request = control::Request::Link {
        peer,
        service,
        port,
        addrs,
    };
    let reply = ask_agent(home_dir, "link", &request)?;
    let links = control::parse_links(&reply).map_err(|e| format!("link: {e}"))?;
    for link in &links {
        print!(
            "{}",
            hint::with_names(&hint::link_line(link), &names_to_show(home_dir))
        );
        if let Some(hint) = hint::connect_hint(
            link.service,
            std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, link.port)),
            crate::platform::OS_KIND,
        ) {
            eprintln!("hint: {hint}");
        }
    }
    Ok(())
}

/// `unlink` — 맡긴 접속을 거둔다. 거둔 줄마다 찍고, 없었으면 그렇게 알린다(오류는 아니다).
pub(crate) fn unlink(
    home_dir: &Path,
    peer: PeerId,
    service: Option<Service>,
) -> Result<(), String> {
    let reply = ask_agent(
        home_dir,
        "unlink",
        &control::Request::Unlink { peer, service },
    )?;
    let links = control::parse_links(&reply).map_err(|e| format!("unlink: {e}"))?;
    if links.is_empty() {
        eprintln!("note: no such link");
    }
    for link in &links {
        let line = format!("unlinked {} {}", link.peer, link.service);
        print!("{}", hint::with_names(&line, &names_to_show(home_dir)));
    }
    Ok(())
}

/// `open` — 맡긴 접속을 OS의 기본 원격 프로그램으로 연다(창의 Open 버튼과 같은 일 · DR-18). 맡긴 것이 없거나
/// 로컬 포트가 닫혀 있는 상태(`stopped`)면 띄우지 않는다. 그 밖의 상태는 연다 — 길이 아직 열리는 중이어도
/// 로컬 포트는 받고 있다(거절 · 없음은 원격 프로그램이 스스로 알린다).
pub(crate) fn open(home_dir: &Path, peer: PeerId, service: Service) -> Result<(), String> {
    let reply = ask_agent(home_dir, "open", &control::Request::Status)?;
    let status = control::Status::parse(&reply).map_err(|e| format!("open: {e}"))?;
    let link = status
        .links
        .iter()
        .find(|l| l.peer == peer && l.service == service)
        .ok_or_else(|| {
            format!("open: no link for that; make one first: nexa-link link {peer} {service}")
        })?;
    if link.state == control::LinkState::Stopped {
        return Err(format!(
            "open: the link is stopped (local port {} was taken when the agent started)",
            link.port
        ));
    }
    let local = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, link.port));
    nlink_plat::open::open(service, local, crate::platform::OS_KIND)
        .map_err(|e| format!("open: {e}"))?;
    println!("opened {service} {local} ({})", link.state.word());
    Ok(())
}

/// `.rdp` 파일을 쓴다. 이미 있는 파일은 우리가 쓴 것(loopback 주소 한 줄)일 때만 덮어쓴다.
fn write_rdp_file(path: &Path, local: std::net::SocketAddr) -> Result<(), String> {
    match std::fs::read_to_string(path) {
        Ok(existing) if !hint::rdp_file_is_ours(&existing) => {
            return Err(format!(
                "{} already exists and was not written by nexa-link; not overwriting it",
                path.display()
            ));
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", path.display())),
    }
    std::fs::write(path, hint::rdp_file(local)).map_err(|e| format!("{}: {e}", path.display()))
}

/// `connect` — 상대 PC의 서비스를 이 PC의 loopback 포트로 가져온다.
/// 릴레이는 신원 하나에 자리 하나만 준다 — 같은 신원이 또 붙으면 먼저 붙은 쪽을 쉬게 둔다
/// (iroh-relay 1.7.0 `server/clients.rs`). 그래서 `expose`가 떠 있는 홈으로 `connect` · `proxy`를 켜면
/// 그동안 다른 기기의 새 접속이 릴레이로 그 `expose`를 찾지 못한다(실측: 20초 뒤 시간 초과 · 이쪽을 끄면
/// 돌아온다). 막지는 않고 알린다 — 릴레이를 쓰지 않으면 해당 없고, 잠깐 쓰는 것은 사용자가 고를 일이다.
const SHARED_SEAT: &str =
    "warning: 'expose' is running from this settings folder and a relay is set. \
While this command runs, the relay may not deliver new connections to that 'expose' \
(one identity gets one relay seat). Use another --home for outgoing connections to avoid it \
(it has its own device ID, which the other side must allow).";

/// 위 경고를 낼 때인가 — 릴레이가 설정돼 있고, 이 홈의 에이전트가 떠 있을 때만.
fn shares_relay_seat(relay_set: bool, agent_running: bool) -> bool {
    relay_set && agent_running
}

/// `doctor`가 같은 처지일 때 내는 알림 — 점검도 같은 신원으로 릴레이에 붙으므로 그동안 떠 있는 `expose`가
/// 자리를 내준다(점검이 끝나면 돌아온다). 점검은 잠깐이라 경고가 아니라 알림이다.
const DOCTOR_SEAT: &str =
    "note: 'expose' is running from this settings folder and a relay is set: this check connects to the relay with the same identity, so that 'expose' gives up its relay seat for a moment (new connections may not find it through the relay until the check ends)";

/// 자리를 나눠 쓰게 될 때 낼 글 — 없으면 `None`. `checking` = 잠깐 붙는 점검(`doctor`)인가.
fn seat_notice(relay_set: bool, agent_running: bool, checking: bool) -> Option<&'static str> {
    shares_relay_seat(relay_set, agent_running).then_some(if checking {
        DOCTOR_SEAT
    } else {
        SHARED_SEAT
    })
}

/// 이 홈의 에이전트와 릴레이 자리를 나눠 쓰게 되는가를 보고 낼 글을 고른다.
fn shared_seat_notice(
    home_dir: &Path,
    settings: &Settings,
    checking: bool,
) -> Option<&'static str> {
    let relay_set = !settings.relay.is_empty();
    // 에이전트가 떠 있는지는 제어 통로에 물어 본다(잠금을 잡아 보면 그 틈에 뜨려는 expose를 막는다).
    let running =
        relay_set && platform::control_ask(home_dir, &control::Request::Status.encode()).is_ok();
    seat_notice(relay_set, running, checking)
}

fn warn_shared_seat(home_dir: &Path, settings: &Settings) {
    if let Some(line) = shared_seat_notice(home_dir, settings, false) {
        eprintln!("{line}");
    }
}

pub(crate) fn connect(
    home_dir: &Path,
    common: &Common,
    peer: PeerId,
    service: Service,
    port: Option<u16>,
    addrs: Vec<std::net::SocketAddr>,
    rdp_file: Option<&Path>,
) -> Result<(), String> {
    let settings = settings(home_dir, common)?;
    // 직접 고른 포트는 옮기지 않는다(그 포트를 기대하는 쪽이 있다). 기본 포트만 다음 빈 포트로 옮긴다.
    let (first, tries) = match (port, service.default_local_port()) {
        (Some(port), _) => (port, 1),
        (None, Some(port)) => (port, settings.port_tries),
        (None, None) => {
            return Err(format!(
                "service '{service}' has no default local port; pass --port <local-port>"
            ));
        }
    };
    runtime()?.block_on(async {
        warn_shared_seat(home_dir, &settings);
        let transport = endpoint(home_dir, &settings).await?;
        announce_relays(&transport, &settings, false);
        let target = PeerAddr {
            id: peer,
            relay: settings.relay.first().cloned(),
            direct: addrs,
        };
        let tunnel = settings.tunnel();
        let conn = match nlink_agent::tunnel::dial(&transport, &target, &tunnel, &CONSOLE).await {
            Ok(conn) => conn,
            Err(e) => {
                explain_no_path(&transport, &settings, &target, PathState::None);
                return Err(e.to_string());
            }
        };
        // TCP: 서비스가 TCP를 쓰면 리스너를 연다.
        let mut listeners = Listeners::default();
        let mut udp_port = first;
        if service.has_tcp() {
            let listener = bind_loopback_near(first, tries)
                .await
                .map_err(|e| format!("local port {first}: {e}"))?;
            let local = listener.local_addr().map_err(|e| e.to_string())?;
            println!("forward {local} {service} {peer}");
            if local.port() != first && first != 0 {
                eprintln!(
                    "note: local port {first} is not available; using {} instead",
                    local.port()
                );
            }
            if let Some(hint) = hint::connect_hint(service, local, crate::platform::OS_KIND) {
                eprintln!("hint: {hint}");
            }
            if let Some(path) = rdp_file {
                write_rdp_file(path, local)?;
                println!("rdp-file {}", path.display());
            }
            // 원격 프로그램은 TCP와 같은 번호의 UDP로 말을 건다.
            udp_port = local.port();
            listeners.tcp = Some(listener);
        }
        // UDP: 서비스가 UDP도 쓰고 이 연결이 데이터그램을 실을 수 있으면 같은 번호로 연다.
        // 열지 못해도 TCP가 있으면 계속한다 — 원격 프로그램은 UDP가 안 되면 TCP로 내려간다.
        if service.udp_port().is_some() {
            let opened = match conn.max_datagram_size() {
                Some(_) => bind_loopback_udp(udp_port)
                    .await
                    .map_err(|e| format!("local UDP port {udp_port}: {e}")),
                None => Err("this connection cannot carry datagrams".to_owned()),
            };
            match opened {
                Ok(socket) => {
                    let local = socket.local_addr().map_err(|e| e.to_string())?;
                    println!("forward-udp {local} {service} {peer}");
                    listeners.udp = Some(socket);
                }
                Err(e) if listeners.tcp.is_some() => {
                    eprintln!("note: UDP is off for this session ({e}); TCP only")
                }
                Err(e) => return Err(e),
            }
        }
        let cfg = ForwardConfig {
            service,
            tunnel: settings.tunnel(),
            audit: Arc::new(CONSOLE),
        };
        let (listeners, cfg) = (Arc::new(listeners), Arc::new(cfg));
        let max_wait = settings.reconnect_max_secs;
        let changes = watch_changes(&transport, &settings);
        let mut listener = changes.as_ref().map(|changes| changes.listen());
        let forwarded = until_signal(async {
            let mut conn = Arc::new(conn);
            loop {
                let end =
                    forward(Arc::clone(&conn), Arc::clone(&listeners), Arc::clone(&cfg)).await;
                explain_end(&transport, &settings, &target, conn.path_state(), &end);
                conn.close(nlink_agent::tunnel::path_close_reason(&end).unwrap_or("stopped"));
                if max_wait == 0 || !end.is_retryable() {
                    return Err::<(), _>(describe(&end));
                }
                // 로컬 포트는 그대로 둔 채 다시 잇는다 — 원격 프로그램은 같은 주소로 다시 붙으면 된다.
                eprintln!("tunnel ended: {}; reconnecting", describe(&end));
                println!("reconnecting");
                let mut backoff = nlink_core::redial::Backoff::new(max_wait);
                conn = loop {
                    // 망이 달라졌다는 신호로 일찍 깨어나도 기다림의 길이는 이어 간다(다음 것은 전처럼 두 배).
                    nlink_agent::redial::pause(&mut backoff, listener.as_mut()).await;
                    // 걸기 직전까지의 신호는 본 것으로 친다 — 걸고 있는 동안과 그 직후의 신호가 다음 기다림을 끝낸다.
                    if let Some(listener) = listener.as_mut() {
                        listener.mark_seen();
                    }
                    match nlink_agent::tunnel::dial(&transport, &target, &tunnel, &CONSOLE).await {
                        Ok(conn) => break Arc::new(conn),
                        Err(e) => {
                            eprintln!("reconnect failed: {e}; next try in {}s", backoff.upcoming());
                        }
                    }
                };
                println!("reconnected");
            }
        })
        .await;
        transport.close().await;
        forwarded.map(|_| ())
    })
}

/// `proxy` — 상대 PC의 서비스 하나를 이 프로세스의 표준 입출력에 잇는다(SSH `ProxyCommand`용).
/// 표준 출력에는 서비스의 바이트만 나간다.
pub(crate) fn proxy(
    home_dir: &Path,
    common: &Common,
    peer: PeerId,
    service: Service,
    addrs: Vec<std::net::SocketAddr>,
) -> Result<(), String> {
    let settings = settings(home_dir, common)?;
    let rt = runtime()?;
    let result = rt.block_on(async {
        warn_shared_seat(home_dir, &settings);
        let transport = endpoint(home_dir, &settings).await?;
        announce_relays(&transport, &settings, true);
        let target = PeerAddr {
            id: peer,
            relay: settings.relay.first().cloned(),
            direct: addrs,
        };
        // 까닭은 표준 오류로만 낸다 — 표준 출력은 서비스의 바이트가 지나는 통로다(ssh가 읽는다).
        let audit = Arc::new(ConsoleAudit {
            stdout_is_data: true,
            file: None,
            limits: None,
        });
        let tunnel = settings.tunnel();
        let dialed = nlink_agent::tunnel::dial(&transport, &target, &tunnel, audit.as_ref());
        let conn = match dialed.await {
            Ok(conn) => conn,
            Err(e) => {
                explain_no_path(&transport, &settings, &target, PathState::None);
                return Err(e.to_string());
            }
        };
        let cfg = ForwardConfig {
            service,
            tunnel,
            audit,
        };
        let conn = Arc::new(conn);
        let work = async {
            let ended = proxy_stream(
                Arc::clone(&conn),
                tokio::io::stdin(),
                tokio::io::stdout(),
                Arc::new(cfg),
            )
            .await;
            // 경로 상태는 닫기 전에 읽는다 — 닫은 뒤에는 "경로 없음"으로 보여 까닭이 틀어진다.
            let reason = match &ended {
                Err(end) => {
                    explain_end(&transport, &settings, &target, conn.path_state(), end);
                    nlink_agent::tunnel::path_close_reason(end)
                }
                Ok(_) => None,
            };
            conn.close(reason.unwrap_or("proxy ended"));
            match ended {
                Ok(o) if o.end == nlink_agent::relay::RelayEnd::Clean => Ok(()),
                Ok(o) => Err(format!("tunnel stream ended: {:?}", o.end)),
                Err(end) => Err(describe(&end)),
            }
        };
        let out = until_signal(work).await;
        conn.close("stopped");
        transport.close().await;
        out.map(|_| ())
    });
    // 표준 입력을 읽는 스레드는 입력이 닫히기 전에는 끝나지 않는다 — 기다리지 않고 내려간다.
    rt.shutdown_background();
    result
}

#[cfg(test)]
mod tests {
    use super::{control, Service};
    use super::{in_parts, routable};

    /// `doctor`가 대신 묶을 주소 — 포트를 정한 주소가 있을 때만, 모든 주소를 같은 IP의 아무 포트로(T-80).
    #[test]
    fn doctor_falls_back_to_any_port_only_when_a_port_was_fixed() {
        use super::any_port_binds;
        let at = |s: &str| s.parse::<std::net::SocketAddr>().expect("addr");
        assert_eq!(any_port_binds(&[]), None);
        assert_eq!(any_port_binds(&[at("192.0.2.1:0"), at("[::]:0")]), None);
        assert_eq!(
            any_port_binds(&[at("192.0.2.1:4433"), at("[::]:0")]),
            Some(vec![at("192.0.2.1:0"), at("[::]:0")])
        );
    }

    /// MC/DC — 조건 A(Windows인가) · B(시스템 서비스가 아닌가). 둘 다 참일 때만 뒤로 보낸다.
    #[test]
    fn only_the_windows_login_item_starts_in_the_background() {
        use super::starts_in_background;
        use nlink_plat::home::OsKind;
        assert!(starts_in_background(OsKind::Windows, false));
        assert!(!starts_in_background(OsKind::Windows, true));
        assert!(!starts_in_background(OsKind::MacOs, false));
        assert!(!starts_in_background(OsKind::Xdg, false));
    }

    /// MC/DC — 조건 A(한쪽이라도 허용) · B(한쪽이라도 그 기기를 안다). 각 조건을 `--allow` 쪽과 파일 쪽에서
    /// 따로 뒤집어 본다. 시간대 밖 답은 여기까지 오지 않는다.
    #[test]
    fn merged_decision_knows_a_device_from_either_list() {
        use super::merge_decisions as m;
        use nlink_core::acl::Decision::{Allow, DenyService, DenyUnknownPeer};
        assert_eq!(m(Allow, DenyUnknownPeer), Allow);
        assert_eq!(m(DenyUnknownPeer, Allow), Allow);
        assert_eq!(m(DenyService, Allow), Allow);
        // --allow로만 준 기기가 다른 서비스를 묻는다 — 아는 기기다(전에는 모르는 기기로 세었다).
        assert_eq!(m(DenyService, DenyUnknownPeer), DenyService);
        assert_eq!(m(DenyUnknownPeer, DenyService), DenyService);
        assert_eq!(m(DenyUnknownPeer, DenyUnknownPeer), DenyUnknownPeer);
    }
    use std::cell::RefCell;
    use std::net::SocketAddr;

    fn services(n: u16) -> Vec<Service> {
        (0..n)
            .map(|i| format!("tcp:{}", 9000 + i).parse().expect("service"))
            .collect()
    }

    fn echo(part: &[Service]) -> control::Changes {
        control::Changes {
            whole_peer: part.is_empty(),
            services: part.to_vec(),
        }
    }

    #[test]
    fn udp_gate_line_says_which_way_it_went() {
        assert_eq!(
            super::udp_gate_line("udp:3389", true),
            "udp sending udp:3389"
        );
        let held = super::udp_gate_line("udp:3389", false);
        assert!(held.starts_with("udp held udp:3389 "), "{held}");
        assert!(held.contains("udp.direct_guard"), "{held}");
    }

    /// 조건 둘(릴레이 설정 · 에이전트가 떠 있음)을 하나씩 뒤집는다.
    #[test]
    fn shares_relay_seat_mcdc() {
        assert!(super::shares_relay_seat(true, true));
        assert!(!super::shares_relay_seat(false, true));
        assert!(!super::shares_relay_seat(true, false));
    }

    /// 자리 알림 — 나눠 쓸 때만 나오고, 점검(`doctor`)은 경고가 아니라 "잠깐"이라는 알림을 낸다.
    #[test]
    fn the_seat_notice_differs_for_a_short_check() {
        let check = super::seat_notice(true, true, true).unwrap_or_default();
        assert!(
            check.starts_with("note: ") && check.contains("for a moment"),
            "{check}"
        );
        assert!(
            check.contains("'expose'") && check.contains("relay seat"),
            "{check}"
        );
        let long = super::seat_notice(true, true, false).unwrap_or_default();
        assert!(long.starts_with("warning: ") && long != check, "{long}");
        for checking in [true, false] {
            assert_eq!(super::seat_notice(false, true, checking), None, "no relay");
            assert_eq!(super::seat_notice(true, false, checking), None, "no agent");
        }
    }

    /// 서비스가 한 요청의 상한보다 많으면 나눠 시키고 결과를 합친다 · 빈 목록(통째로)은 요청 하나.
    #[test]
    fn in_parts_splits_by_the_request_limit_and_merges() {
        let asked = RefCell::new(Vec::new());
        let ask = |part: &[Service]| {
            asked.borrow_mut().push(part.len());
            Some(Ok(echo(part)))
        };
        let never = |_: &[Service]| -> Result<control::Changes, String> { panic!("direct") };
        let many = services(control::MAX_SERVICES as u16 * 2 + 1);
        let done = in_parts(&many, ask, never).expect("done");
        assert_eq!(done.services, many);
        assert!(!done.whole_peer);
        assert_eq!(
            *asked.borrow(),
            [control::MAX_SERVICES, control::MAX_SERVICES, 1]
        );
        asked.borrow_mut().clear();
        let done = in_parts(&[], ask, never).expect("done");
        assert!(done.whole_peer && done.services.is_empty());
        assert_eq!(*asked.borrow(), [0]);
    }

    /// 에이전트가 없으면(답 없음) 조각마다 직접 한다 · 도중의 거절은 그때까지 된 수와 함께 알린다.
    #[test]
    fn in_parts_falls_back_per_part_and_reports_partial_work() {
        let many = services(control::MAX_SERVICES as u16 + 2);
        let done = in_parts(&many, |_| None, |part| Ok(echo(part))).expect("done");
        assert_eq!(done.services, many);
        let calls = RefCell::new(0);
        let err = in_parts(
            &many,
            |part| {
                *calls.borrow_mut() += 1;
                Some(if *calls.borrow() == 1 {
                    Ok(echo(part))
                } else {
                    Err("no".to_owned())
                })
            },
            |_| panic!("direct"),
        )
        .expect_err("refused");
        assert_eq!(
            err,
            format!(
                "only partly done ({} of them); then: no",
                control::MAX_SERVICES
            )
        );
        let err = in_parts(&many, |_| Some(Err("no".to_owned())), |_| panic!("direct"))
            .expect_err("refused");
        assert_eq!(err, "no");
    }

    fn addrs(list: &[&str]) -> Vec<SocketAddr> {
        list.iter().map(|a| a.parse().expect("addr")).collect()
    }

    /// 조건 셋(묶을 주소를 정했는가 · 그것이 모두 loopback인가 · 목록에 loopback 아닌 주소가 있는가)을 하나씩 뒤집는다.
    #[test]
    fn routable_mcdc() {
        let lan = addrs(&["127.0.0.1:7000", "192.0.2.10:7000"]);
        let only_lo = addrs(&["127.0.0.1:7000"]);
        // 기준: 묶을 주소를 정하지 않음 + 목록에 LAN 주소 → 닿아 있다.
        assert!(routable(&lan, &[]));
        // 목록만 뒤집는다.
        assert!(!routable(&only_lo, &[]));
        // 묶을 주소를 loopback으로만 정하면, 목록에 (적어 준 바깥) 주소가 있어도 닿아 있지 않다.
        assert!(!routable(&lan, &addrs(&["127.0.0.1:0", "[::1]:0"])));
        // 묶을 주소 중 하나라도 loopback이 아니면 목록으로 판정한다.
        assert!(routable(&lan, &addrs(&["127.0.0.1:0", "192.0.2.10:0"])));
        assert!(!routable(&only_lo, &addrs(&["192.0.2.10:0"])));
    }
}
