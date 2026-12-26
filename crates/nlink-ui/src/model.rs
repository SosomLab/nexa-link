//! 화면이 보여 줄 상태(순수 값). 제어 통로의 답을 읽어 만들고, 화면과 글 덤프가 같은 줄 목록을 쓴다 —
//! 화면에만 있는 정보가 없게(DR-18) · 창을 띄우지 않고도 시험할 수 있게.

use std::path::{Path, PathBuf};

use nlink_core::control::{self, Changes, ControlError, Request, Status};
use nlink_core::id::PeerId;
use nlink_core::service::Service;
use nlink_core::wire::Kind;

/// 에이전트의 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Agent {
    /// 아직 묻지 않았다(창이 막 떴다).
    Loading,
    /// 이 홈으로 떠 있는 에이전트가 없다. 안의 글 = 까닭.
    NotRunning(String),
    /// 떠 있는지 알 수 없다 — 닿긴 했는데 답을 못 받았거나(시간 초과 · 권한) 읽지 못했다. "떠 있지 않다"고
    /// 말하지 않는다(떠 있는 에이전트를 다시 띄우라고 안내하지 않게).
    Unknown(String),
    /// 떠 있다 — 상태와 허용 목록(읽지 못했으면 까닭).
    Running {
        status: Status,
        rules: Result<String, String>,
    },
}

/// 화면 한 장의 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Model {
    pub(crate) home: PathBuf,
    pub(crate) agent: Agent,
}

/// 줄에 붙는 동작 — 창에서는 그 줄 오른쪽의 버튼, 덤프에서는 꼬리표. 모두 명령줄에도 있는 것이다
/// (`nexa-link stop` · `nexa-link revoke` — 창에만 있는 기능은 없다 · DR-18).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// 에이전트를 띄운다(명령줄 `nexa-link expose`와 같다 — 창이 그 프로그램을 대신 띄운다).
    Start,
    /// 에이전트를 끝낸다.
    Stop,
    /// 그 줄의 허용을 거둔다.
    Revoke {
        peer: PeerId,
        services: Vec<Service>,
    },
}

impl Action {
    /// 버튼에 적는 글.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Stop => "Stop",
            Self::Revoke { .. } => "Revoke",
        }
    }

    /// 두 번 눌러야 하는가 — 열린 세션을 끊는 것(끝내기 · 거두기)만. 띄우기는 잃는 것이 없어 한 번에 한다.
    pub(crate) fn confirms(&self) -> bool {
        !matches!(self, Self::Start)
    }

    /// 보낼 요청들. 요청 하나가 실을 수 있는 서비스 수에는 상한이 있다(`control::MAX_SERVICES`) — 허용 목록의
    /// 한 줄은 그보다 길 수 있으므로(같은 기한의 서비스가 모두 한 줄에 모인다) 나눠 보낸다.
    fn requests(&self) -> Vec<Request> {
        match self {
            Self::Start => Vec::new(),
            Self::Stop => vec![Request::Stop],
            Self::Revoke { peer, services } => services
                .chunks(control::MAX_SERVICES)
                .map(|part| Request::Revoke {
                    peer: *peer,
                    services: part.to_vec(),
                })
                .collect(),
        }
    }

    /// 제어 통로로 요청을 보내고 답을 사람이 읽는 한 줄로 돌려준다(`Err` = 되지 않았거나 됐는지 알 수 없다).
    ///
    /// 되지 않은 것과 알 수 없는 것을 가른다: 통로가 없거나 에이전트가 거절했으면 "되지 않았다", 요청이 닿은
    /// 뒤일 수 있는 실패(시간 초과 · 끊긴 답 · 읽지 못한 답)는 "확인하지 못했다"로 적는다 — 이미 거둬졌을 수 있는
    /// 것을 "거두지 않았다"고 말하지 않는다.
    pub(crate) fn perform(
        &self,
        ask: impl Fn(&str) -> std::io::Result<String>,
    ) -> Result<String, String> {
        use std::io::ErrorKind;
        // 결과 줄은 맨 위에 오른다 — 확인할 곳은 그 아래다.
        let where_ = match self {
            Self::Start | Self::Stop => "status",
            Self::Revoke { .. } => "list",
        };
        let send = |request: &Request| {
            ask(&request.encode()).map_err(|e| match e.kind() {
                ErrorKind::NotFound
                | ErrorKind::ConnectionRefused
                | ErrorKind::PermissionDenied => {
                    format!("not done; could not reach the agent: {e}")
                }
                _ => format!("could not confirm ({e}); check the {where_} below"),
            })
        };
        let failed = |e: ControlError| match e {
            ControlError::Refused(why) => format!("not done; the agent answered: {why}"),
            other => format!("could not confirm ({other}); check the {where_} below"),
        };
        match self {
            // 띄우기는 제어 통로의 요청이 아니다(받을 에이전트가 아직 없다) — `main::start_agent`가 한다.
            Self::Start => Err("not done; starting is not a request to a running agent".to_owned()),
            Self::Stop => {
                let reply = send(&Request::Stop)?;
                control::parse_ack(&reply)
                    .map(|()| "the agent is stopping".to_owned())
                    .map_err(failed)
            }
            Self::Revoke { peer, .. } => {
                let who = peer.short();
                let mut names: Vec<String> = Vec::new();
                let mut whole_peer = false;
                for request in self.requests() {
                    let step =
                        send(&request).and_then(|reply| Changes::parse(&reply).map_err(failed));
                    match step {
                        Ok(changed) => {
                            whole_peer |= changed.whole_peer;
                            names.extend(changed.services.iter().map(ToString::to_string));
                        }
                        // 앞 요청이 이미 거둔 것이 있으면 그것도 적는다("되지 않았다"만 적으면 거짓이 된다).
                        Err(why) if names.is_empty() => return Err(why),
                        Err(why) => {
                            return Err(format!(
                                "only partly done (revoked {} for {who}); then: {why}",
                                names.join(",")
                            ))
                        }
                    }
                }
                Ok(match (names.is_empty(), whole_peer) {
                    (false, _) => format!("revoked {} for {who}", names.join(",")),
                    (true, true) => format!("revoked everything for {who}"),
                    (true, false) => format!("nothing to revoke for {who} (it was already gone)"),
                })
            }
        }
    }
}

/// 창이 다루는 줄 수의 상한. 에이전트의 답은 믿을 수 없는 입력이다(답의 크기는 1 MiB까지) — 망가지거나 가짜인
/// 통로가 수만 줄을 보내도 창이 버벅이지 않게 한다. 넘으면 넘은 줄 수를 적는다.
const MAX_ROWS: usize = 2000;

/// 한 줄의 글자 수 상한(같은 까닭 — 아주 긴 줄은 그릴 때마다 넓이를 재느라 느려진다).
const MAX_LINE_CHARS: usize = 512;

/// 너무 긴 글은 앞을 남기고 자른다.
fn capped(text: String) -> String {
    match text.char_indices().nth(MAX_LINE_CHARS) {
        None => text,
        Some((at, _)) => format!("{}...", &text[..at]),
    }
}

/// 동작이 붙는 줄들(줄 번호 · 동작 · 줄 번호가 커지는 차례).
type Marks = Vec<(usize, Action)>;

/// 화면의 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) tone: Tone,
    pub(crate) text: String,
    /// 이 줄에서 할 수 있는 일(없으면 버튼도 없다).
    pub(crate) action: Option<Action>,
}

impl Row {
    pub(crate) fn new(tone: Tone, text: impl Into<String>) -> Self {
        Self {
            tone,
            text: text.into(),
            action: None,
        }
    }
}

/// 허용 목록의 한 줄(`allow <기기> <서비스들> [until=<초>]`)을 화면의 줄로 — 서비스를 앞에 둔다(기기 ID가
/// 길어 뒤가 잘려도 무엇을 허용했는지는 보이게). 읽지 못한 줄은 그대로 보여 주고 버튼을 달지 않는다.
fn rule_row(line: &str, now: u64) -> Row {
    let mut words = line.split_whitespace();
    let parsed = match (words.next(), words.next(), words.next()) {
        (Some("allow"), Some(peer), Some(names)) => peer.parse::<PeerId>().ok().and_then(|peer| {
            let services: Option<Vec<Service>> = names.split(',').map(|n| n.parse().ok()).collect();
            services.map(|services| (peer, names, services))
        }),
        _ => None,
    };
    let Some((peer, names, services)) = parsed else {
        return Row::new(Tone::Text, line);
    };
    // 기한은 남은 시간으로(명령줄 `allowed`처럼). 읽지 못한 기한은 적힌 그대로 둔다.
    let text = match words.next() {
        None => format!("{names}  {peer}"),
        Some(expiry) => {
            let left = expiry
                .strip_prefix("until=")
                .and_then(|t| t.parse::<u64>().ok())
                .map_or_else(
                    || expiry.to_owned(),
                    |until| match until.checked_sub(now) {
                        None | Some(0) => "expired".to_owned(),
                        Some(secs) => format!("{} left", duration(secs)),
                    },
                );
            format!("{names}  {left}  {peer}")
        }
    };
    Row {
        tone: Tone::Text,
        text,
        action: Some(Action::Revoke { peer, services }),
    }
}

/// 줄의 성격 — 화면에서는 색과 굵기, 덤프에서는 앞 글자.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    /// 구역 제목.
    Head,
    /// 보통 값.
    Text,
    /// 덜 중요한 설명.
    Dim,
    /// 정상임을 알리는 값.
    Good,
    /// 문제를 알리는 값.
    Bad,
}

impl Model {
    /// 제어 통로에 물어 상태를 만든다. `ask(요청 한 줄) -> 답 전체`는 주입한다(시험은 가짜를 넣는다).
    pub(crate) fn load(home: &Path, ask: impl Fn(&str) -> std::io::Result<String>) -> Self {
        let agent = match ask(&Request::Status.encode()) {
            Err(e) => unreachable_agent(&e),
            Ok(reply) => match Status::parse(&reply) {
                Err(e) => Agent::Unknown(format!(
                    "the agent answered in a way this window cannot read: {e}"
                )),
                Ok(status) => {
                    let rules = ask(&Request::Allowed.encode())
                        .map_err(|e| e.to_string())
                        .and_then(|text| control::parse_rules(&text).map_err(|e| e.to_string()));
                    Agent::Running { status, rules }
                }
            },
        };
        Self {
            home: home.to_path_buf(),
            agent,
        }
    }

    /// 화면과 덤프가 함께 쓰는 줄 목록.
    pub(crate) fn rows(&self) -> Vec<Row> {
        self.rows_at(nlink_core::acl::unix_now())
    }

    /// `now`(유닉스 초) 기준의 줄 목록 — 기한의 남은 시간이 여기에 달렸다.
    pub(crate) fn rows_at(&self, now: u64) -> Vec<Row> {
        let (lines, actions) = self.build(now);
        let total = lines.len();
        // 동작은 줄 번호가 커지는 차례로 쌓인다 — 줄마다 처음부터 찾지 않는다.
        let mut actions = actions.into_iter().peekable();
        let mut rows: Vec<Row> = lines
            .into_iter()
            .enumerate()
            .map(|(i, (tone, text))| Row {
                tone,
                text: capped(text),
                action: actions
                    .next_if(|(at, _)| *at == i)
                    .map(|(_, action)| action),
            })
            .take(MAX_ROWS)
            .collect();
        if total > MAX_ROWS {
            rows.push(Row::new(
                Tone::Bad,
                format!("... {} more lines are not shown", total - MAX_ROWS),
            ));
        }
        rows
    }

    /// 줄 목록과, 동작이 붙는 줄(줄 번호 · 동작).
    fn build(&self, now: u64) -> (Vec<(Tone, String)>, Marks) {
        let mut actions = Vec::new();
        let mut out = vec![
            (Tone::Head, "Agent".to_owned()),
            (Tone::Dim, format!("folder  {}", self.home.display())),
        ];
        match &self.agent {
            Agent::Loading => out.push((Tone::Dim, "asking the agent...".to_owned())),
            Agent::Unknown(why) => {
                out.push((Tone::Bad, "cannot tell whether it is running".to_owned()));
                out.push((Tone::Dim, why.clone()));
            }
            Agent::NotRunning(why) => {
                actions.push((out.len(), Action::Start));
                out.push((Tone::Bad, "not running".to_owned()));
                out.push((Tone::Dim, why.clone()));
                out.push((
                    Tone::Dim,
                    "Start runs 'nexa-link expose' for this folder".to_owned(),
                ));
            }
            Agent::Running { status, rules } => {
                actions.push((out.len(), Action::Stop));
                out.push((
                    Tone::Good,
                    format!("running  {}", duration(status.uptime_secs)),
                ));
                out.push((Tone::Text, format!("id  {}", status.id)));
                if !status.version.is_empty() {
                    out.push((Tone::Dim, format!("version  {}", status.version)));
                }
                out.push((Tone::Head, format!("Relays ({})", status.relays.len())));
                if status.relays.is_empty() {
                    out.push((
                        Tone::Dim,
                        "none set (peers need this device's address)".to_owned(),
                    ));
                }
                for r in &status.relays {
                    let tone = match r.health {
                        control::RelayHealth::Connected => Tone::Good,
                        control::RelayHealth::Connecting => Tone::Dim,
                        _ => Tone::Bad,
                    };
                    out.push((tone, format!("{}  {}", r.health.word(), r.url)));
                }
                out.push((Tone::Head, format!("Sessions ({})", status.sessions.len())));
                if status.sessions.is_empty() {
                    out.push((Tone::Dim, "no one is connected".to_owned()));
                }
                for s in &status.sessions {
                    let kind = match s.kind {
                        Kind::Stream => "tcp",
                        Kind::Datagram => "udp",
                    };
                    // UDP 세션은 마지막으로 보낸 결과를 덧붙인다 — 막힌 것은 눈에 띄게.
                    let (tone, udp) = match s.udp_sending {
                        Some(true) => (Tone::Text, "  sending"),
                        Some(false) => (Tone::Bad, "  held (udp.direct_guard)"),
                        None => (Tone::Text, ""),
                    };
                    out.push((
                        tone,
                        format!(
                            "{}  {kind}{udp}  {}  {}",
                            s.service,
                            duration(s.age_secs),
                            s.peer
                        ),
                    ));
                }
                match rules {
                    Err(why) => {
                        out.push((Tone::Head, "Allowed devices".to_owned()));
                        out.push((Tone::Bad, format!("could not read the allow list: {why}")));
                    }
                    Ok(text) => {
                        let rows: Vec<&str> = text
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty() && !l.starts_with('#'))
                            .collect();
                        out.push((Tone::Head, format!("Allowed devices ({})", rows.len())));
                        if rows.is_empty() {
                            out.push((
                                Tone::Dim,
                                "no device is allowed yet (nexa-link allow <id> <service>)"
                                    .to_owned(),
                            ));
                        }
                        for line in rows {
                            let row = rule_row(line, now);
                            if let Some(action) = row.action {
                                actions.push((out.len(), action));
                            }
                            out.push((row.tone, row.text));
                        }
                    }
                }
            }
        }
        (out, actions)
    }

    /// 글 덤프 — 줄마다 성격 글자 하나 + 내용(시험과 `--dump`가 본다). 버튼이 붙는 줄은 끝에
    /// `[<차례> <버튼 글>]`을 단다(차례 = `--press`에 주는 수).
    pub(crate) fn dump(&self) -> String {
        self.dump_at(nlink_core::acl::unix_now())
    }

    /// `now` 기준의 글 덤프.
    pub(crate) fn dump_at(&self, now: u64) -> String {
        let mut nth = 0;
        self.rows_at(now)
            .into_iter()
            .map(|Row { tone, text, action }| {
                let text = match action {
                    None => text,
                    Some(action) => {
                        nth += 1;
                        format!("{text}  [{nth} {}]", action.label())
                    }
                };
                let mark = match tone {
                    Tone::Head => '#',
                    Tone::Text => ' ',
                    Tone::Dim => '.',
                    Tone::Good => '+',
                    Tone::Bad => '!',
                };
                format!("{mark} {text}\n")
            })
            .collect()
    }
}

/// 에이전트에 닿지 못했을 때의 상태. 통로 자체가 없을 때만 "떠 있지 않다"이고, 그 밖(시간 초과 · 권한 거부 ·
/// 지원하지 않는 OS)은 "알 수 없다"다.
fn unreachable_agent(e: &std::io::Error) -> Agent {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
            Agent::NotRunning("no running 'nexa-link expose' answers for this folder".to_owned())
        }
        ErrorKind::PermissionDenied => Agent::Unknown(
            "this user may not talk to that agent (the device-wide agent needs an administrator)"
                .to_owned(),
        ),
        ErrorKind::Unsupported => {
            Agent::Unknown("the control channel is not available on this OS yet".to_owned())
        }
        // 유닉스 소켓 경로의 길이 상한을 넘었다(OS의 오류 글은 "path must be shorter than SUN_LEN" —
        // 사용자가 읽을 글이 아니다). 에이전트도 같은 까닭으로 통로를 열지 못했을 것이다.
        ErrorKind::InvalidInput => Agent::Unknown(
            "the settings folder path is too long for the control channel; use a shorter --home"
                .to_owned(),
        ),
        _ => Agent::Unknown(format!("could not reach the agent: {e}")),
    }
}

/// 초를 사람이 읽는 길이로(큰 단위 둘까지 · 초는 싣지 않는다): `<1m` · `30m` · `1h59m` · `2d3h`.
/// 명령줄 `status`는 초까지 적지만 창은 2초마다 다시 묻는다 — 초를 실으면 줄이 매번 달라져 유휴에도 계속
/// 다시 그리게 된다.
fn duration(secs: u64) -> String {
    let parts = [
        (secs / 86_400, "d"),
        (secs % 86_400 / 3600, "h"),
        (secs % 3600 / 60, "m"),
    ];
    let text: String = parts
        .iter()
        .skip_while(|(n, _)| *n == 0)
        .take(2)
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if text.is_empty() {
        "<1m".to_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nlink_core::control::{RelayHealth, RelayInfo, SessionInfo};
    use nlink_core::id::PeerId;
    use nlink_core::service::Service;

    fn status() -> Status {
        let peer = PeerId::from_bytes([9; 32]);
        Status {
            id: peer,
            uptime_secs: 3720,
            version: "0.1.0".to_owned(),
            relays: vec![RelayInfo {
                url: "https://relay.example/".to_owned(),
                health: RelayHealth::Refused,
            }],
            sessions: vec![SessionInfo {
                peer,
                service: Service::Rdp,
                kind: Kind::Datagram,
                age_secs: 65,
                udp_sending: None,
            }],
        }
    }

    #[test]
    fn a_missing_agent_is_shown_with_what_to_do() {
        let model = Model::load(Path::new("/nowhere"), |_| {
            Err(std::io::ErrorKind::NotFound.into())
        });
        let dump = model.dump();
        assert!(dump.contains("! not running  [1 Start]\n"), "{dump}");
        assert!(
            dump.contains(". Start runs 'nexa-link expose' for this folder\n"),
            "{dump}"
        );
        // 띄우기는 한 번에 한다(잃는 것이 없다) — 끝내기 · 거두기만 두 번 누른다.
        assert!(!Action::Start.confirms());
        assert!(Action::Stop.confirms());
        assert!(!dump.contains("Sessions"), "{dump}");
    }

    #[test]
    fn a_running_agent_lists_relays_sessions_and_allowed_devices() {
        let peer = PeerId::from_bytes([9; 32]);
        let acl =
            format!("# comment\nallow {peer} rdp,ssh\nallow {peer} tcp:8080 until=4102444800\n");
        let model = Model::load(Path::new("/home"), |request| {
            if request == Request::Status.encode() {
                Ok(status().encode())
            } else {
                Ok(control::encode_rules(&acl))
            }
        });
        let dump = model.dump_at(4_102_444_800 - 7200);
        assert!(dump.contains("+ running  1h2m  [1 Stop]\n"), "{dump}");
        assert!(
            dump.contains("# Relays (1)\n! refused  https://relay.example/\n"),
            "{dump}"
        );
        assert!(
            dump.contains(&format!("# Sessions (1)\n  rdp  udp  1m  {peer}\n")),
            "{dump}"
        );
        // UDP 세션이 보낸 결과가 줄에 붙는다 — 막힌 것은 나쁜 일의 색(덤프에서는 '!')이다.
        let session_line = |sending| {
            let mut status = status();
            status.sessions[0].udp_sending = Some(sending);
            Model {
                home: PathBuf::from("/x"),
                agent: Agent::Running {
                    status,
                    rules: Ok(String::new()),
                },
            }
            .dump_at(0)
        };
        assert!(
            session_line(true).contains(&format!("\n  rdp  udp  sending  1m  {peer}\n")),
            "{}",
            session_line(true)
        );
        assert!(
            session_line(false).contains(&format!(
                "\n! rdp  udp  held (udp.direct_guard)  1m  {peer}\n"
            )),
            "{}",
            session_line(false)
        );
        assert!(
            dump.contains(&format!(
                "# Allowed devices (2)\n  rdp,ssh  {peer}  [2 Revoke]\n  tcp:8080  2h left  {peer}  [3 Revoke]\n"
            )),
            "{dump}"
        );
    }

    #[test]
    fn an_unreadable_allow_list_does_not_hide_the_status() {
        let model = Model::load(Path::new("/home"), |request| {
            if request == Request::Status.encode() {
                Ok(status().encode())
            } else {
                Err(std::io::ErrorKind::TimedOut.into())
            }
        });
        let dump = model.dump();
        assert!(dump.contains("+ running"), "{dump}");
        assert!(dump.contains("! could not read the allow list"), "{dump}");
    }

    #[test]
    fn a_reply_this_window_cannot_read_is_neither_running_nor_not_running() {
        let model = Model::load(Path::new("/home"), |_| Ok("garbage\n".to_owned()));
        assert!(matches!(model.agent, Agent::Unknown(_)));
    }

    /// 닿지 못한 까닭마다의 상태(분기 전부): 통로가 없을 때만 "떠 있지 않다" + 띄우는 법 안내.
    #[test]
    fn only_a_missing_channel_counts_as_not_running() {
        use std::io::ErrorKind as K;
        for (kind, not_running) in [
            (K::NotFound, true),
            (K::ConnectionRefused, true),
            (K::PermissionDenied, false),
            (K::TimedOut, false),
            (K::Unsupported, false),
            (K::InvalidInput, false),
        ] {
            let model = Model::load(Path::new("/home"), |_| Err(kind.into()));
            let dump = model.dump();
            assert!(!dump.contains("SUN_LEN"), "{dump}");
            assert_eq!(
                dump.contains("use a shorter --home"),
                kind == K::InvalidInput,
                "{dump}"
            );
            assert_eq!(
                dump.contains("! not running  [1 Start]\n"),
                not_running,
                "{kind:?}: {dump}"
            );
            assert_eq!(dump.contains("[1 Start]"), not_running, "{kind:?}: {dump}");
            assert_eq!(
                dump.contains("! cannot tell whether it is running\n"),
                !not_running,
                "{kind:?}: {dump}"
            );
        }
    }

    /// 허용 목록의 줄은 서비스를 앞에 두고, 그 줄만 거두는 버튼이 붙는다. 읽지 못한 줄은 그대로 · 버튼 없이.
    #[test]
    fn an_allow_line_carries_the_button_that_revokes_just_that_line() {
        let peer = PeerId::from_bytes([9; 32]);
        let row = rule_row(&format!("allow {peer} rdp,ssh"), 0);
        assert_eq!(row.text, format!("rdp,ssh  {peer}"));
        assert_eq!(
            row.action,
            Some(Action::Revoke {
                peer,
                services: vec![Service::Rdp, Service::Ssh]
            })
        );
        let line = format!("allow {peer} tcp:8080 until=4102444800");
        let timed = rule_row(&line, 4_102_444_800 - 90);
        assert_eq!(timed.text, format!("tcp:8080  1m left  {peer}"));
        for now in [4_102_444_800, 4_102_444_801] {
            assert_eq!(
                rule_row(&line, now).text,
                format!("tcp:8080  expired  {peer}")
            );
        }
        let odd = rule_row(&format!("allow {peer} ssh until=soon"), 0);
        assert_eq!(odd.text, format!("ssh  until=soon  {peer}"));
        assert_eq!(
            timed.action,
            Some(Action::Revoke {
                peer,
                services: vec![Service::Port(8080)]
            })
        );
        for odd in [
            "allow nobody rdp".to_owned(),
            format!("allow {peer} nonsense"),
            format!("deny {peer} rdp"),
            format!("allow {peer}"),
        ] {
            assert_eq!(rule_row(&odd, 0), Row::new(Tone::Text, odd.clone()));
        }
    }

    /// 버튼이 보내는 요청은 명령줄과 같은 것이고, 답을 한 줄로 읽는다(해내지 못하면 까닭).
    #[test]
    fn a_button_sends_the_same_request_as_the_command_line_and_reads_the_answer() {
        let peer = PeerId::from_bytes([9; 32]);
        let revoke = Action::Revoke {
            peer,
            services: vec![Service::Ssh],
        };
        let asked = std::cell::RefCell::new(Vec::new());
        let answer = |reply: String| {
            let asked = &asked;
            move |request: &str| {
                asked.borrow_mut().push(request.to_owned());
                Ok(reply.clone())
            }
        };
        assert_eq!(
            Action::Stop.perform(answer(control::encode_ack())),
            Ok("the agent is stopping".to_owned())
        );
        let who = peer.short();
        for (changes, want) in [
            (
                Changes {
                    whole_peer: false,
                    services: vec![Service::Ssh],
                },
                format!("revoked ssh for {who}"),
            ),
            (
                Changes {
                    whole_peer: true,
                    services: vec![],
                },
                format!("revoked everything for {who}"),
            ),
        ] {
            assert_eq!(revoke.perform(answer(changes.encode())), Ok(want));
        }
        asked.borrow_mut().truncate(2);
        assert_eq!(
            revoke.perform(answer(Changes::default().encode())),
            Ok(format!("nothing to revoke for {who} (it was already gone)"))
        );
        assert_eq!(
            *asked.borrow(),
            [
                Request::Stop.encode(),
                Request::Revoke {
                    peer,
                    services: vec![Service::Ssh]
                }
                .encode(),
                Request::Revoke {
                    peer,
                    services: vec![Service::Ssh]
                }
                .encode(),
            ]
        );
        // 되지 않은 것(거절 · 통로 없음)과 됐는지 알 수 없는 것(끊긴 답 · 시간 초과)을 가른다.
        let refused = control::encode_failure("the allow list is locked");
        for action in [&Action::Stop, &revoke] {
            let e = action
                .perform(answer(refused.clone()))
                .expect_err("refused");
            assert_eq!(e, "not done; the agent answered: the allow list is locked");
            let e = action.perform(answer("ok".to_owned())).expect_err("cut");
            let below = if *action == Action::Stop {
                "); check the status below"
            } else {
                "); check the list below"
            };
            assert!(
                e.starts_with("could not confirm (") && e.ends_with(below),
                "{e}"
            );
            for (kind, sure) in [
                (std::io::ErrorKind::NotFound, true),
                (std::io::ErrorKind::ConnectionRefused, true),
                (std::io::ErrorKind::PermissionDenied, true),
                (std::io::ErrorKind::TimedOut, false),
                (std::io::ErrorKind::UnexpectedEof, false),
            ] {
                let e = action.perform(|_| Err(kind.into())).expect_err("no answer");
                assert_eq!(
                    e.starts_with("not done; could not reach the agent"),
                    sure,
                    "{e}"
                );
                assert_eq!(e.starts_with("could not confirm ("), !sure, "{e}");
            }
        }
    }

    /// 초는 싣지 않는다 — 1분 안에서는 같은 글이어야 다시 그리지 않는다.
    #[test]
    fn a_length_of_time_never_shows_seconds() {
        for (secs, want) in [
            (0, "<1m"),
            (59, "<1m"),
            (60, "1m"),
            (119, "1m"),
            (3600, "1h"),
            (3720, "1h2m"),
            (86_400 + 59, "1d"),
            (2 * 86_400 + 3 * 3600 + 240, "2d3h"),
        ] {
            assert_eq!(duration(secs), want, "{secs}");
        }
    }

    /// 한 줄의 서비스가 요청 하나의 상한(8개)보다 많으면 나눠 보낸다 — 그대로 보내면 에이전트가 거절해
    /// 그 줄은 창에서 거둘 수 없다(독립 보안 검토 M-1).
    #[test]
    fn a_line_with_more_services_than_one_request_carries_is_revoked_in_parts() {
        let peer = PeerId::from_bytes([9; 32]);
        let names: Vec<String> = (1..=9).map(|n| format!("tcp:{n}")).collect();
        let row = rule_row(&format!("allow {peer} {}", names.join(",")), 0);
        let action = row.action.expect("a revoke button");
        let asked = std::cell::RefCell::new(Vec::new());
        // 에이전트처럼 답한다: 받은 서비스를 그대로 "바뀜"으로 · 9개 이상이면 거절.
        let agent = |request: &str| {
            asked.borrow_mut().push(request.to_owned());
            Ok(match Request::parse(request.trim_end()) {
                Ok(Request::Revoke { services, .. }) => Changes {
                    whole_peer: false,
                    services,
                }
                .encode(),
                other => control::encode_failure(&format!("{other:?}")),
            })
        };
        assert_eq!(
            action.perform(agent),
            Ok(format!("revoked {} for {}", names.join(","), peer.short()))
        );
        let sizes: Vec<usize> = asked
            .borrow()
            .iter()
            .map(|r| match Request::parse(r.trim_end()) {
                Ok(Request::Revoke { services, .. }) => services.len(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(sizes, [8, 1]);

        // 둘째 요청이 안 되면 첫 요청이 거둔 것을 숨기지 않는다.
        let calls = std::cell::Cell::new(0);
        let half = |request: &str| {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                agent(request)
            } else {
                Ok(control::encode_failure("the allow list is locked"))
            }
        };
        let e = action.perform(half).expect_err("the second part fails");
        assert!(e.starts_with("only partly done (revoked tcp:1,"), "{e}");
        assert!(
            e.ends_with("then: not done; the agent answered: the allow list is locked"),
            "{e}"
        );
    }

    /// 에이전트의 답은 믿을 수 없는 입력이다 — 줄 수와 줄 길이에 상한을 둔다.
    #[test]
    fn a_huge_answer_is_cut_to_what_the_window_can_handle() {
        let junk: String = (0..MAX_ROWS + 500).map(|i| format!("junk {i}\n")).collect();
        let model = Model::load(Path::new("/home"), |request| {
            if request == Request::Status.encode() {
                Ok(status().encode())
            } else {
                Ok(control::encode_rules(&junk))
            }
        });
        let rows = model.rows_at(0);
        assert_eq!(rows.len(), MAX_ROWS + 1);
        let last = rows.last().expect("rows");
        assert_eq!(last.tone, Tone::Bad);
        assert!(
            last.text.ends_with("more lines are not shown"),
            "{}",
            last.text
        );
        // 버튼은 여전히 제 줄에 붙는다(줄 번호로 맞춘다).
        assert_eq!(rows.iter().filter(|r| r.action.is_some()).count(), 1);
        assert!(rows
            .iter()
            .any(|r| r.action == Some(Action::Stop) && r.text.starts_with("running")));

        let long = "x".repeat(MAX_LINE_CHARS * 4);
        assert_eq!(capped(long).chars().count(), MAX_LINE_CHARS + 3);
        assert_eq!(capped("short".to_owned()), "short");
        let wide = "한".repeat(MAX_LINE_CHARS + 1);
        assert!(capped(wide).ends_with("한..."));
    }
}
