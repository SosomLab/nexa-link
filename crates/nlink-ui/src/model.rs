//! 화면이 보여 줄 상태(순수 값). 제어 통로의 답을 읽어 만들고, 화면과 글 덤프가 같은 줄 목록을 쓴다 —
//! 화면에만 있는 정보가 없게(DR-18) · 창을 띄우지 않고도 시험할 수 있게.

use crate::i18n::{t, tf, Msg};
use std::path::{Path, PathBuf};

use nlink_core::alias::Aliases;
use nlink_core::control::{self, Changes, ControlError, LinkState, Request, Status};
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
    /// 이 PC에서 기기에 붙인 이름(`nexa-link alias`) — **보여 줄 때만** 쓴다. 버튼이 내는 요청은
    /// 전체 ID로 나간다(`Action`은 `PeerId`만 가진다).
    pub(crate) names: Aliases,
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
    /// 그 기기의 서비스를 이 PC의 로컬 포트로 가져온다(`nexa-link link` — 에이전트가 맡아 이어 둔다).
    Link { peer: PeerId, service: Service },
    /// 맡긴 연결을 거둔다(`nexa-link unlink`).
    Unlink { peer: PeerId, service: Service },
    /// 맡긴 연결의 로컬 포트를 OS의 기본 원격 프로그램으로 연다(`nexa-link open` — 제어 통로의 요청이 아니다).
    Open { service: Service, port: u16 },
}

/// 창이 "연결" 버튼을 내놓는 서비스들 — 기본 로컬 포트가 있는 것만(시험이 지킨다). 포트 없이 맡기면 에이전트가
/// 거절한다 — ssh는 기본 포트가 없어 명령줄 `link <ID> ssh --port <포트>`나 `proxy`로 쓴다.
const LINKABLE: [Service; 2] = [Service::Rdp, Service::Vnc];

impl Action {
    /// 버튼에 적는 글.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Start => t(Msg::Start),
            Self::Stop => t(Msg::Stop),
            Self::Revoke { .. } => t(Msg::Revoke),
            Self::Link { .. } => t(Msg::Connect),
            Self::Unlink { .. } => t(Msg::Disconnect),
            Self::Open { .. } => t(Msg::Open),
        }
    }

    /// 두 번 눌러야 하는가 — 열린 세션을 끊는 것(끝내기 · 거두기 · 끊기)만. 띄우기 · 연결은 잃는 것이 없어
    /// 한 번에 한다(열기도 — 원격 프로그램의 창이 하나 뜰 뿐이다).
    pub(crate) fn confirms(&self) -> bool {
        !matches!(self, Self::Start | Self::Link { .. } | Self::Open { .. })
    }

    /// 보낼 요청들. 요청 하나가 실을 수 있는 서비스 수에는 상한이 있다(`control::MAX_SERVICES`) — 허용 목록의
    /// 한 줄은 그보다 길 수 있으므로(같은 기한의 서비스가 모두 한 줄에 모인다) 나눠 보낸다.
    fn requests(&self) -> Vec<Request> {
        match self {
            Self::Start | Self::Open { .. } => Vec::new(),
            Self::Stop => vec![Request::Stop],
            Self::Revoke { peer, services } => services
                .chunks(control::MAX_SERVICES)
                .map(|part| Request::Revoke {
                    peer: *peer,
                    services: part.to_vec(),
                })
                .collect(),
            Self::Link { peer, service } => vec![Request::Link {
                peer: *peer,
                service: *service,
                port: None,
                addrs: Vec::new(),
            }],
            Self::Unlink { peer, service } => vec![Request::Unlink {
                peer: *peer,
                service: Some(*service),
            }],
        }
    }

    /// 제어 통로로 요청을 보내고 답을 사람이 읽는 한 줄로 돌려준다(`Err` = 되지 않았거나 됐는지 알 수 없다).
    ///
    /// 되지 않은 것과 알 수 없는 것을 가른다: 통로가 없거나 에이전트가 거절했으면 "되지 않았다", 요청이 닿은
    /// 뒤일 수 있는 실패(시간 초과 · 끊긴 답 · 읽지 못한 답)는 "확인하지 못했다"로 적는다 — 이미 거둬졌을 수 있는
    /// 것을 "거두지 않았다"고 말하지 않는다.
    #[cfg(test)]
    pub(crate) fn perform(
        &self,
        ask: impl Fn(&str) -> std::io::Result<String>,
    ) -> Result<String, String> {
        self.perform_with(None, ask, launch)
    }

    /// `perform`과 같되 결과 줄에 적을 기기 이름을 받는다(`who` — 목록에 보이는 그대로).
    pub(crate) fn perform_as(
        &self,
        who: Option<&str>,
        ask: impl Fn(&str) -> std::io::Result<String>,
    ) -> Result<String, String> {
        self.perform_with(who, ask, launch)
    }

    /// 결과 줄에 적을 기기 — 붙인 이름, 없으면 ID 앞 8글자(기기가 없는 동작은 `None`).
    pub(crate) fn who(&self, names: &Aliases) -> Option<String> {
        match self {
            Self::Revoke { peer, .. } | Self::Link { peer, .. } | Self::Unlink { peer, .. } => {
                Some(peer_label(names, peer))
            }
            Self::Start | Self::Stop | Self::Open { .. } => None,
        }
    }

    /// `perform`의 몸통 — 원격 프로그램을 띄우는 일(`launch`)을 밖에서 받는다. 시험은 가짜를 넣는다:
    /// 시험이 이 PC에 실제 프로그램(원격 데스크톱 · 화면 공유)을 띄우는 일이 없게.
    fn perform_with(
        &self,
        who: Option<&str>,
        ask: impl Fn(&str) -> std::io::Result<String>,
        launch: impl Fn(Service, std::net::SocketAddr) -> Result<(), String>,
    ) -> Result<String, String> {
        use std::io::ErrorKind;
        // 결과 줄은 맨 위에 오른다 — 확인할 곳은 그 아래다.
        let where_ = match self {
            Self::Start | Self::Stop => t(Msg::WhereStatus),
            Self::Revoke { .. } => t(Msg::WhereList),
            Self::Link { .. } | Self::Unlink { .. } | Self::Open { .. } => t(Msg::WhereLinks),
        };
        let send = |request: &Request| {
            ask(&request.encode()).map_err(|e| match e.kind() {
                ErrorKind::NotFound
                | ErrorKind::ConnectionRefused
                | ErrorKind::PermissionDenied => tf(Msg::NotReached, &[&e]),
                _ => tf(Msg::NotConfirmed, &[&e, &where_]),
            })
        };
        let failed = |e: ControlError| match e {
            ControlError::Refused(why) => tf(Msg::Refused, &[&why]),
            other => tf(Msg::NotConfirmed, &[&other, &where_]),
        };
        match self {
            // 띄우기는 제어 통로의 요청이 아니다(받을 에이전트가 아직 없다) — `main::start_agent`가 한다.
            Self::Start => Err(t(Msg::StartIsNoRequest).to_owned()),
            // 열기도 요청이 아니다 — 이 PC에서 프로그램을 띄운다(`main::act`).
            // 누르는 순간 상태를 다시 묻는다 — 화면이 낡았을 수 있다(에이전트가 막 끝났다면 그 포트를 다른
            // 프로그램이 잡았을 수 있다). 그 연결이 없거나 멈췄으면 띄우지 않는다(명령줄 `open`과 같다).
            Self::Open { service, port } => {
                let reply = send(&Request::Status)?;
                let status = control::Status::parse(&reply).map_err(failed)?;
                let live = status.links.iter().any(|l| {
                    l.service == *service && l.port == *port && l.state != LinkState::Stopped
                });
                if !live {
                    return Err(tf(Msg::NotOpened, &[&t(Msg::LinkGone)]));
                }
                let local = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, *port));
                launch(*service, local)
                    .map(|()| tf(Msg::Opened, &[service, &local]))
                    .map_err(|why| tf(Msg::NotOpened, &[&why]))
            }
            Self::Stop => {
                let reply = send(&Request::Stop)?;
                control::parse_ack(&reply)
                    .map(|()| t(Msg::Stopping).to_owned())
                    .map_err(failed)
            }
            Self::Revoke { peer, .. } => {
                let who = who.map_or_else(|| short_id(&peer.to_string()).to_owned(), str::to_owned);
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
                            return Err(tf(Msg::PartlyRevoked, &[&names.join(","), &who, &why]))
                        }
                    }
                }
                Ok(match (names.is_empty(), whole_peer) {
                    (false, _) => tf(Msg::Revoked, &[&names.join(","), &who]),
                    (true, true) => tf(Msg::RevokedAll, &[&who]),
                    (true, false) => tf(Msg::NothingToRevoke, &[&who]),
                })
            }
            Self::Link { peer, service } | Self::Unlink { peer, service } => {
                let who = who.map_or_else(|| short_id(&peer.to_string()).to_owned(), str::to_owned);
                let reply = send(&self.requests()[0])?;
                let links = control::parse_links(&reply).map_err(failed)?;
                Ok(match (self, links.first()) {
                    (Self::Link { .. }, Some(link)) => tf(
                        Msg::Linked,
                        &[
                            service,
                            &who,
                            &format!("127.0.0.1:{}", link.port),
                            &crate::i18n::link_word(link.state),
                        ],
                    ),
                    // 맡았다는 답에 줄이 없다 — 됐는지 알 수 없다.
                    (Self::Link { .. }, None) => {
                        return Err(tf(Msg::NotConfirmed, &[&t(Msg::NoLinkLine), &where_]))
                    }
                    (_, Some(_)) => tf(Msg::Unlinked, &[service, &who]),
                    (_, None) => tf(Msg::NothingToUnlink, &[&who]),
                })
            }
        }
    }
}

/// 맡긴 연결을 OS의 원격 프로그램으로 연다(`nlink_plat::open` — 띄우는 한 곳).
#[cfg(not(test))]
fn launch(service: Service, local: std::net::SocketAddr) -> Result<(), String> {
    nlink_plat::open::open(service, local, nlink_plat::platform::OS_KIND)
}

/// 시험 빌드에서는 띄우지 않는다 — 본보기 상태에 링크를 더한 시험이 `perform`을 불러도 프로그램이 뜨지 않는다.
#[cfg(test)]
fn launch(_service: Service, _local: std::net::SocketAddr) -> Result<(), String> {
    Err("a test does not start programs".to_owned())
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
/// 줄 번호와 그 줄이 줄여 보이는 기기(복사 버튼이 붙는다).
type Copies = Vec<(usize, CopyOf)>;

/// 기기 ID의 약어 — 앞 8글자(사용자 2026-12-30: 8자리 · 줄임표 없이). 그대로 명령줄에서 기본 별칭으로 쓸 수 있다
/// (DR-35 — 앞부분 6글자 이상).
pub(crate) fn short_id(id: &str) -> &str {
    id.char_indices().nth(8).map_or(id, |(at, _)| &id[..at])
}

/// 화면에 보일 기기 — 붙인 이름이 있으면 이름, 없으면 ID의 약어(사용자 2026-12-30). **보이는 글만**이다:
/// 버튼의 요청과 복사 버튼의 "전체"는 전체 ID로 나간다(DR-35).
fn peer_label(names: &Aliases, peer: &PeerId) -> String {
    names
        .name_of(peer)
        .map_or_else(|| short_id(&peer.to_string()).to_owned(), str::to_owned)
}

/// 화면의 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) tone: Tone,
    pub(crate) text: String,
    /// 이 줄에서 할 수 있는 일(없으면 버튼도 없다).
    pub(crate) action: Option<Action>,
    /// 이 줄이 줄여 보이는 기기 — 있으면 복사 버튼 둘(별칭 · 전체)이 붙는다.
    pub(crate) copy: Option<CopyOf>,
    /// 허용 목록에 기기를 더하는 줄 — 창에서는 글 대신 기기 칸 · 서비스 상자 · Add 버튼이 놓인다
    /// (`adddev.rs` · 명령줄 `nexa-link allow`와 같은 일).
    pub(crate) add: bool,
}

/// 줄에 보이는 기기의 두 표기. 다른 기기의 줄이면 둘 다 이 PC의 명령줄 `<peer>` 자리에 그대로 넣을 수 있다(DR-35).
/// 이 기기 자신의 ID 줄은 다르다 — 앞 8글자는 이 PC가 풀지 못하고(자신은 아는 기기 목록에 없다), 상대 PC에서도
/// 그 PC가 이 기기를 알 때만 풀린다. 남에게 건넬 것은 전체 ID다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CopyOf {
    /// 줄에 보이는 것 — 붙인 이름, 없으면 ID 앞 8글자(기본 별칭).
    pub(crate) alias: String,
    /// 전체 ID.
    pub(crate) full: String,
}

impl CopyOf {
    fn of(names: &Aliases, peer: &PeerId) -> Self {
        Self {
            alias: peer_label(names, peer),
            full: peer.to_string(),
        }
    }
}

impl Row {
    pub(crate) fn new(tone: Tone, text: impl Into<String>) -> Self {
        Self {
            tone,
            text: text.into(),
            action: None,
            copy: None,
            add: false,
        }
    }
}

/// 허용 목록의 한 줄(`allow <기기> <서비스들> [until=<초>]`)을 화면의 줄로 — 서비스를 앞에 둔다(기기 ID가
/// 길어 뒤가 잘려도 무엇을 허용했는지는 보이게). 읽지 못한 줄은 그대로 보여 주고 버튼을 달지 않는다.
fn rule_row(line: &str, now: u64, shown: &Aliases) -> Row {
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
        None => format!("{names}  {}", peer_label(shown, &peer)),
        Some(expiry) => {
            let left = expiry
                .strip_prefix("until=")
                .and_then(|t| t.parse::<u64>().ok())
                .map_or_else(
                    || expiry.to_owned(),
                    |until| match until.checked_sub(now) {
                        None | Some(0) => t(Msg::Expired).to_owned(),
                        Some(secs) => tf(Msg::TimeLeft, &[&duration(secs)]),
                    },
                );
            format!("{names}  {left}  {}", peer_label(shown, &peer))
        }
    };
    Row {
        tone: Tone::Text,
        text,
        copy: Some(CopyOf::of(shown, &peer)),
        action: Some(Action::Revoke { peer, services }),
        add: false,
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
                Err(e) => Agent::Unknown(tf(Msg::Unreadable, &[&e])),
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
            // 읽지 못하면 이름 없이 ID로 보인다(까닭은 명령줄 `aliases`가 말해 준다).
            names: nlink_plat::home::load_aliases(home).unwrap_or_default(),
        }
    }

    /// 화면과 덤프가 함께 쓰는 줄 목록.
    pub(crate) fn rows(&self) -> Vec<Row> {
        self.rows_at(nlink_core::acl::unix_now())
    }

    /// `now`(유닉스 초) 기준의 줄 목록 — 기한의 남은 시간이 여기에 달렸다.
    pub(crate) fn rows_at(&self, now: u64) -> Vec<Row> {
        let (lines, actions, copies, add_at) = self.build(now);
        let mut copies = copies.into_iter().peekable();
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
                copy: copies.next_if(|(at, _)| *at == i).map(|(_, id)| id),
                add: add_at == Some(i),
            })
            .take(MAX_ROWS)
            .collect();
        if total > MAX_ROWS {
            rows.push(Row::new(
                Tone::Bad,
                tf(Msg::MoreNotShown, &[&(total - MAX_ROWS)]),
            ));
        }
        rows
    }

    /// 줄 목록과, 동작이 붙는 줄(줄 번호 · 동작).
    fn build(&self, now: u64) -> (Vec<(Tone, String)>, Marks, Copies, Option<usize>) {
        let mut add_at = None;
        let mut actions = Vec::new();
        let mut copies = Copies::new();
        let mut out = vec![
            (Tone::Head, t(Msg::Agent).to_owned()),
            (Tone::Dim, tf(Msg::Folder, &[&self.home.display()])),
        ];
        match &self.agent {
            Agent::Loading => out.push((Tone::Dim, t(Msg::Asking).to_owned())),
            Agent::Unknown(why) => {
                out.push((Tone::Bad, t(Msg::CannotTell).to_owned()));
                out.push((Tone::Dim, why.clone()));
            }
            Agent::NotRunning(why) => {
                actions.push((out.len(), Action::Start));
                out.push((Tone::Bad, t(Msg::NotRunning).to_owned()));
                out.push((Tone::Dim, why.clone()));
                out.push((Tone::Dim, t(Msg::StartHint).to_owned()));
            }
            Agent::Running { status, rules } => {
                actions.push((out.len(), Action::Stop));
                out.push((
                    Tone::Good,
                    tf(Msg::Running, &[&duration(status.uptime_secs)]),
                ));
                // 이 기기의 이름은 이 PC의 `aliases.conf`에 없다 — 늘 ID 앞부분이다.
                copies.push((
                    out.len(),
                    CopyOf {
                        alias: short_id(&status.id.to_string()).to_owned(),
                        full: status.id.to_string(),
                    },
                ));
                out.push((
                    Tone::Text,
                    tf(Msg::Id, &[&short_id(&status.id.to_string())]),
                ));
                if !status.version.is_empty() {
                    out.push((Tone::Dim, tf(Msg::Version, &[&status.version])));
                }
                out.push((Tone::Head, tf(Msg::Relays, &[&status.relays.len()])));
                if status.relays.is_empty() {
                    out.push((Tone::Dim, t(Msg::NoRelay).to_owned()));
                }
                for r in &status.relays {
                    let tone = match r.health {
                        control::RelayHealth::Connected => Tone::Good,
                        control::RelayHealth::Connecting => Tone::Dim,
                        _ => Tone::Bad,
                    };
                    out.push((
                        tone,
                        format!("{}  {}", crate::i18n::relay_word(r.health), r.url),
                    ));
                }
                out.push((Tone::Head, tf(Msg::Sessions, &[&status.sessions.len()])));
                if status.sessions.is_empty() {
                    out.push((Tone::Dim, t(Msg::NoOne).to_owned()));
                }
                for s in &status.sessions {
                    let kind = match s.kind {
                        Kind::Stream => "tcp",
                        Kind::Datagram => "udp",
                        Kind::DialBack => "dial",
                    };
                    // UDP 세션은 마지막으로 보낸 결과를 덧붙인다 — 막힌 것은 눈에 띄게.
                    let (tone, udp) = match s.udp_sending {
                        Some(true) => (Tone::Text, t(Msg::UdpSending)),
                        Some(false) => (Tone::Bad, t(Msg::UdpHeld)),
                        None => (Tone::Text, ""),
                    };
                    copies.push((out.len(), CopyOf::of(&self.names, &s.peer)));
                    out.push((
                        tone,
                        format!(
                            "{}  {kind}{udp}  {}  {}",
                            s.service,
                            duration(s.age_secs),
                            peer_label(&self.names, &s.peer)
                        ),
                    ));
                }
                if !status.links.is_empty() {
                    out.push((Tone::Head, tf(Msg::Links, &[&status.links.len()])));
                }
                for link in &status.links {
                    let tone = match link.state {
                        LinkState::Direct => Tone::Good,
                        LinkState::Retrying
                        | LinkState::Refused
                        | LinkState::Unavailable
                        | LinkState::Stopped => Tone::Bad,
                        LinkState::Connecting | LinkState::Opening => Tone::Dim,
                    };
                    copies.push((out.len(), CopyOf::of(&self.names, &link.peer)));
                    actions.push((
                        out.len(),
                        Action::Unlink {
                            peer: link.peer,
                            service: link.service,
                        },
                    ));
                    out.push((
                        tone,
                        format!(
                            "{}  127.0.0.1:{}  {}  {}",
                            link.service,
                            link.port,
                            crate::i18n::link_word(link.state),
                            peer_label(&self.names, &link.peer)
                        ),
                    ));
                    // 그 주소를 여는 명령(명령줄의 `hint:` 줄과 같은 글). OS가 정해 둔 프로그램이 있는 조합이고
                    // 로컬 포트가 열려 있으면 그 줄에 Open 버튼이 붙는다(`nexa-link open`과 같은 일).
                    let local =
                        std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, link.port));
                    if let Some(hint) = nlink_plat::open::connect_hint(
                        link.service,
                        local,
                        nlink_plat::platform::OS_KIND,
                    ) {
                        let root = std::env::var("SystemRoot").ok();
                        let opens = nlink_plat::open::open_command(
                            link.service,
                            local,
                            nlink_plat::platform::OS_KIND,
                            root.as_deref(),
                        )
                        .is_some();
                        if opens && link.state != LinkState::Stopped {
                            actions.push((
                                out.len(),
                                Action::Open {
                                    service: link.service,
                                    port: link.port,
                                },
                            ));
                        }
                        out.push((Tone::Dim, hint));
                    }
                }
                match rules {
                    Err(why) => {
                        out.push((Tone::Head, t(Msg::Allowed).to_owned()));
                        out.push((Tone::Bad, tf(Msg::AllowListUnread, &[&why])));
                    }
                    Ok(text) => {
                        let rows: Vec<&str> = text
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty() && !l.starts_with('#'))
                            .collect();
                        out.push((Tone::Head, tf(Msg::AllowedCount, &[&rows.len()])));
                        if rows.is_empty() {
                            out.push((Tone::Dim, t(Msg::NoneAllowed).to_owned()));
                        }
                        for line in rows {
                            let row = rule_row(line, now, &self.names);
                            if let Some(action) = row.action {
                                actions.push((out.len(), action));
                            }
                            if let Some(id) = row.copy {
                                copies.push((out.len(), id));
                            }
                            out.push((row.tone, row.text));
                        }
                        // 기기를 더하는 줄 — 목록이 비어 있어도 있다(명령줄 `nexa-link allow`와 같은 일).
                        add_at = Some(out.len());
                        out.push((Tone::Dim, t(Msg::AddLine).to_owned()));
                        // 연결할 수 있는 곳 — 허용 목록의 기기들(내 기기끼리는 서로 허용해 둔다). 이미 맡긴
                        // 것은 위 "나가는 연결"에 있으므로 뺀다. 목록에 없는 기기 · 다른 서비스는 명령줄
                        // `nexa-link link`로 건다.
                        let mut peers: Vec<PeerId> = Vec::new();
                        for line in text.lines() {
                            let mut words = line.split_whitespace();
                            if let (Some("allow"), Some(Ok(peer))) =
                                (words.next(), words.next().map(str::parse::<PeerId>))
                            {
                                if !peers.contains(&peer) {
                                    peers.push(peer);
                                }
                            }
                        }
                        let offers: Vec<(PeerId, Service)> = peers
                            .iter()
                            .flat_map(|peer| LINKABLE.iter().map(move |s| (*peer, *s)))
                            .filter(|(peer, service)| {
                                !status
                                    .links
                                    .iter()
                                    .any(|l| l.peer == *peer && l.service == *service)
                            })
                            .collect();
                        if !offers.is_empty() {
                            out.push((Tone::Head, t(Msg::ConnectTo).to_owned()));
                        }
                        for (peer, service) in offers {
                            copies.push((out.len(), CopyOf::of(&self.names, &peer)));
                            actions.push((out.len(), Action::Link { peer, service }));
                            out.push((
                                Tone::Text,
                                format!("{service}  {}", peer_label(&self.names, &peer)),
                            ));
                        }
                    }
                }
            }
        }
        (out, actions, copies, add_at)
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
            .map(
                |Row {
                     tone,
                     text,
                     action,
                     add,
                     ..
                 }| {
                    let text = match action {
                        // 더하는 줄의 버튼은 차례가 없다 — 적을 것이 있어야 하므로 `--press`로 누르지 않는다.
                        None if add => format!("{text}  [{}]", t(Msg::Add)),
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
                },
            )
            .collect()
    }
}

/// 에이전트에 닿지 못했을 때의 상태. 통로 자체가 없을 때만 "떠 있지 않다"이고, 그 밖(시간 초과 · 권한 거부 ·
/// 지원하지 않는 OS)은 "알 수 없다"다.
fn unreachable_agent(e: &std::io::Error) -> Agent {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
            Agent::NotRunning(t(Msg::NoAnswer).to_owned())
        }
        ErrorKind::PermissionDenied => Agent::Unknown(t(Msg::NotPermitted).to_owned()),
        ErrorKind::Unsupported => Agent::Unknown(t(Msg::NoChannelOnOs).to_owned()),
        // 유닉스 소켓 경로의 길이 상한을 넘었다(OS의 오류 글은 "path must be shorter than SUN_LEN" —
        // 사용자가 읽을 글이 아니다). 에이전트도 같은 까닭으로 통로를 열지 못했을 것이다.
        ErrorKind::InvalidInput => Agent::Unknown(t(Msg::PathTooLong).to_owned()),
        _ => Agent::Unknown(tf(Msg::CouldNotReach, &[&e])),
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
            links: Vec::new(),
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
        let p8 = short_id(&peer.to_string()).to_owned();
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
            dump.contains(&format!("# Sessions (1)\n  rdp  udp  1m  {p8}\n")),
            "{dump}"
        );
        // UDP 세션이 보낸 결과가 줄에 붙는다 — 막힌 것은 나쁜 일의 색(덤프에서는 '!')이다.
        let session_line = |sending| {
            let mut status = status();
            status.sessions[0].udp_sending = Some(sending);
            Model {
                names: Default::default(),
                home: PathBuf::from("/x"),
                agent: Agent::Running {
                    status,
                    rules: Ok(String::new()),
                },
            }
            .dump_at(0)
        };
        assert!(
            session_line(true).contains(&format!("\n  rdp  udp  sending  1m  {p8}\n")),
            "{}",
            session_line(true)
        );
        assert!(
            session_line(false).contains(&format!(
                "\n! rdp  udp  held (udp.direct_guard)  1m  {p8}\n"
            )),
            "{}",
            session_line(false)
        );
        assert!(
            dump.contains(&format!(
                "# Allowed devices (2)\n  rdp,ssh  {p8}  [2 Revoke]\n  tcp:8080  2h left  {p8}  [3 Revoke]\n"
            )),
            "{dump}"
        );
    }

    /// 허용 목록 구획에는 기기를 더하는 줄이 늘 있다 — 목록이 비어 있어도, 줄이 있어도 그 끝에 하나.
    /// 덤프에는 `[Add]`로 보인다(차례가 없다 — `--press`로 누르는 버튼이 아니다).
    #[test]
    fn the_allow_list_ends_with_the_line_that_adds_a_device_even_when_it_is_empty() {
        let peer = PeerId::from_bytes([5; 32]);
        let with = |rules: String| Model {
            names: Default::default(),
            home: PathBuf::from("/x"),
            agent: Agent::Running {
                status: status(),
                rules: Ok(rules),
            },
        };
        let add = "add a device: ID or name, a name to give it (optional), then rdp / vnc / ssh (nexa-link allow, alias)  [Add]";
        let empty = with(String::new());
        assert!(
            empty.dump_at(0).contains(&format!(
                "# Allowed devices (0)\n. no device is allowed yet (nexa-link allow <id> <service>)\n. {add}\n"
            )),
            "{}",
            empty.dump_at(0)
        );
        let one = with(format!("allow {peer} ssh\n"));
        let dump = one.dump_at(0);
        let list = dump.find("# Allowed devices (1)").expect("the list");
        let line = dump.find(add).expect("the add line");
        let offers = dump.find("# Connect to a device").expect("the offers");
        assert!(list < line && line < offers, "{dump}");
        // 줄 하나만 더하는 줄이고, 버튼(동작)은 붙지 않는다.
        for model in [&empty, &one] {
            let adds: Vec<Row> = model.rows_at(0).into_iter().filter(|r| r.add).collect();
            assert_eq!(adds.len(), 1);
            assert!(adds[0].action.is_none() && adds[0].copy.is_none());
        }
        // 허용 목록을 읽지 못했거나 에이전트가 없으면 그 줄도 없다(보일 목록이 없다).
        let unread = Model {
            names: Default::default(),
            home: PathBuf::from("/x"),
            agent: Agent::Running {
                status: status(),
                rules: Err("no".into()),
            },
        };
        let off = Model {
            names: Default::default(),
            home: PathBuf::from("/x"),
            agent: Agent::NotRunning("no".into()),
        };
        assert!(unread.rows_at(0).iter().all(|r| !r.add));
        assert!(off.rows_at(0).iter().all(|r| !r.add));
    }

    /// 이름을 붙인 기기는 이름과 ID 앞부분으로 보인다 — 보이는 글만 바뀌고, 버튼이 내는 요청은 전체 ID다.
    #[test]
    fn a_named_device_is_shown_by_its_name_and_acted_on_by_its_whole_id() {
        use nlink_core::control::LinkInfo;
        let (named, plain) = (PeerId::from_bytes([5; 32]), PeerId::from_bytes([8; 32]));
        let mut names = Aliases::new();
        assert_eq!(names.set("office", named), Ok(None));
        let mut status = status();
        status.links = vec![LinkInfo {
            peer: named,
            service: Service::Rdp,
            port: 13389,
            state: LinkState::Direct,
        }];
        let model = Model {
            names,
            home: PathBuf::from("/x"),
            agent: Agent::Running {
                status,
                rules: Ok(format!("allow {named} ssh\nallow {plain} ssh\n")),
            },
        };
        let dump = model.dump_at(0);
        let shown = "office";
        assert!(dump.contains(&format!("direct  {shown}  [")), "{dump}");
        assert!(dump.contains(&format!("ssh  {shown}  [")), "{dump}");
        assert!(dump.contains(&format!("vnc  {shown}  [")), "{dump}");
        // 이름 없는 기기는 ID의 앞 8글자로 보인다.
        let plain8 = short_id(&plain.to_string()).to_owned();
        assert!(dump.contains(&format!("ssh  {plain8}  [")), "{dump}");
        assert!(!dump.contains(&plain.to_string()), "{dump}");
        // 줄에 붙는 복사 버튼은 보이는 것(이름 · 앞 8글자)과 전체 ID를 쥔다.
        let copies: Vec<CopyOf> = model
            .rows_at(0)
            .into_iter()
            .filter_map(|r| r.copy)
            .collect();
        assert!(copies.contains(&CopyOf {
            alias: "office".to_owned(),
            full: named.to_string()
        }));
        assert!(copies.contains(&CopyOf {
            alias: plain8,
            full: plain.to_string()
        }));
        // 이름 붙인 기기의 전체 ID는 화면에 없지만, 줄에 붙은 동작은 그 전체 ID를 쥐고 있다.
        assert!(!dump.contains(&named.to_string()), "{dump}");
        let (_, actions, _, _) = model.build(0);
        assert!(actions
            .iter()
            .any(|(_, a)| matches!(a, Action::Unlink { peer, .. } if *peer == named)));
        assert!(actions
            .iter()
            .any(|(_, a)| matches!(a, Action::Revoke { peer, .. } if *peer == named)));
        assert!(actions
            .iter()
            .any(|(_, a)| matches!(a, Action::Link { peer, .. } if *peer == named)));
    }

    /// 나가는 연결: 맡긴 것은 끊기 버튼과 함께 보이고, 허용 목록의 기기마다 아직 맡기지 않은 서비스에 연결
    /// 버튼이 붙는다. 버튼은 명령줄 `link` · `unlink`와 같은 요청을 보낸다.
    #[test]
    fn links_are_listed_with_disconnect_and_allowed_devices_offer_connect() {
        use nlink_core::control::LinkInfo;
        let peer = PeerId::from_bytes([9; 32]);
        let p8 = short_id(&peer.to_string()).to_owned();
        let mut status = status();
        status.links = vec![LinkInfo {
            peer,
            service: Service::Rdp,
            port: 13389,
            state: LinkState::Direct,
        }];
        let model = Model {
            names: Default::default(),
            home: PathBuf::from("/x"),
            agent: Agent::Running {
                status,
                rules: Ok(format!("allow {peer} ssh\n")),
            },
        };
        let dump = model.dump_at(0);
        assert!(
            dump.contains(&format!(
                "# Outgoing connections (1)\n+ rdp  127.0.0.1:13389  direct  {p8}  [2 Disconnect]\n"
            )),
            "{dump}"
        );
        // 그 아래에 그 주소를 여는 명령이 붙는다(OS마다 다른 글 — macOS의 rdp 주소는 콜론을 %3A로 적으므로
        // 포트가 들어 있는지만 본다).
        let hint = dump
            .lines()
            .skip_while(|l| !l.contains("[2 Disconnect]"))
            .nth(1)
            .unwrap_or_default();
        assert!(hint.starts_with(". ") && hint.contains("13389"), "{dump}");
        // OS가 정해 둔 프로그램이 있는 곳(Windows · macOS의 RDP)에서는 그 줄에 열기 버튼이 붙는다.
        let opens = cfg!(any(windows, target_os = "macos"));
        assert_eq!(hint.ends_with("[3 Open]"), opens, "{dump}");
        let open = Action::Open {
            service: Service::Rdp,
            port: 13389,
        };
        assert_eq!(open.label(), "Open");
        assert!(!open.confirms());
        // rdp는 이미 맡겼으므로 빠진다.
        let n = if opens { 5 } else { 4 };
        assert!(
            dump.ends_with(&format!(
                "# Connect to a device\n  vnc  {p8}  [{n} Connect]\n"
            )),
            "{dump}"
        );
        // 로컬 포트가 닫힌 연결(stopped)에는 열기 버튼이 없다.
        let mut stopped = model;
        if let Agent::Running { status, .. } = &mut stopped.agent {
            status.links[0].state = LinkState::Stopped;
        }
        assert!(!stopped.dump_at(0).contains("Open]"));
        // 누르는 순간 그 연결이 없으면(화면이 낡았다) 아무것도 띄우지 않는다.
        let gone = open.perform(|request| {
            assert_eq!(request, Request::Status.encode());
            Ok(self::status().encode())
        });
        assert_eq!(
            gone,
            Err("not opened: that connection is no longer there".to_owned())
        );
        // 그 연결이 살아 있으면 그 주소로 띄운다(띄우는 일은 가짜 — 받은 서비스와 주소를 본다).
        let live = || {
            let mut status = self::status();
            status.links = vec![LinkInfo {
                peer,
                service: Service::Rdp,
                port: 13389,
                state: LinkState::Opening,
            }];
            Ok(status.encode())
        };
        let asked = std::cell::Cell::new(None);
        let opened = open.perform_with(
            None,
            |_| live(),
            |service, local| {
                asked.set(Some((service, local)));
                Ok(())
            },
        );
        assert_eq!(
            opened,
            Ok("opened rdp at 127.0.0.1:13389 in this PC's remote program".to_owned())
        );
        assert_eq!(
            asked.get(),
            Some((Service::Rdp, "127.0.0.1:13389".parse().unwrap()))
        );
        // 띄우지 못한 까닭은 그대로 보인다. 시험 빌드의 `perform`은 살아 있는 연결에도 아무것도 띄우지 않는다.
        assert_eq!(
            open.perform_with(None, |_| live(), |_, _| Err("no such program".to_owned())),
            Err("not opened: no such program".to_owned())
        );
        assert_eq!(
            open.perform(|_| live()),
            Err("not opened: a test does not start programs".to_owned())
        );
        // 내놓는 서비스는 포트 없이 맡겨도 에이전트가 받는 것뿐이다(ssh를 내놓으면 누를 때마다 거절된다).
        assert!(LINKABLE.iter().all(|s| s.default_local_port().is_some()));
        let link = Action::Link {
            peer,
            service: Service::Vnc,
        };
        let unlink = Action::Unlink {
            peer,
            service: Service::Rdp,
        };
        assert!(!link.confirms());
        assert!(unlink.confirms());
        let made = LinkInfo {
            peer,
            service: Service::Vnc,
            port: 15900,
            state: LinkState::Connecting,
        };
        let said = link.perform(|request| {
            assert_eq!(request, format!("nlctl 1 link {peer} vnc\n"));
            Ok(control::encode_links(&[made]))
        });
        assert_eq!(
            said,
            Ok(format!(
                "vnc of {} is at 127.0.0.1:15900 on this PC (connecting)",
                short_id(&peer.to_string())
            ))
        );
        let said = unlink.perform(|request| {
            assert_eq!(request, format!("nlctl 1 unlink {peer} rdp\n"));
            Ok(control::encode_links(&[]))
        });
        assert_eq!(
            said,
            Ok(format!(
                "nothing to disconnect for {} (it was already gone)",
                short_id(&peer.to_string())
            ))
        );
        // 에이전트가 거절하면(포트 사용 중 등) 그 까닭이 그대로 나온다.
        let refused = link.perform(|_| Ok(control::encode_failure("local port 10022: in use")));
        assert!(refused.unwrap_err().contains("local port 10022"), "refused");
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
        let p8 = short_id(&peer.to_string()).to_owned();
        let row = rule_row(&format!("allow {peer} rdp,ssh"), 0, &Aliases::new());
        assert_eq!(row.text, format!("rdp,ssh  {p8}"));
        assert_eq!(
            row.action,
            Some(Action::Revoke {
                peer,
                services: vec![Service::Rdp, Service::Ssh]
            })
        );
        let line = format!("allow {peer} tcp:8080 until=4102444800");
        let timed = rule_row(&line, 4_102_444_800 - 90, &Aliases::new());
        assert_eq!(timed.text, format!("tcp:8080  1m left  {p8}"));
        for now in [4_102_444_800, 4_102_444_801] {
            assert_eq!(
                rule_row(&line, now, &Aliases::new()).text,
                format!("tcp:8080  expired  {p8}")
            );
        }
        let odd = rule_row(&format!("allow {peer} ssh until=soon"), 0, &Aliases::new());
        assert_eq!(odd.text, format!("ssh  until=soon  {p8}"));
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
            assert_eq!(
                rule_row(&odd, 0, &Aliases::new()),
                Row::new(Tone::Text, odd.clone())
            );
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
        let who = short_id(&peer.to_string()).to_owned();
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
        let row = rule_row(
            &format!("allow {peer} {}", names.join(",")),
            0,
            &Aliases::new(),
        );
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
            Ok(format!(
                "revoked {} for {}",
                names.join(","),
                short_id(&peer.to_string())
            ))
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

    #[test]
    fn the_result_line_names_the_device_as_the_list_does() {
        let peer: PeerId = PeerId::from_bytes([7; 32]);
        let revoke = Action::Revoke {
            peer,
            services: vec![Service::Rdp],
        };
        // 이름이 없으면 ID 앞 8글자, 있으면 그 이름 — 기기가 없는 동작은 적을 것이 없다.
        assert_eq!(
            revoke.who(&Aliases::new()),
            Some(short_id(&peer.to_string()).to_owned())
        );
        assert_eq!(Action::Stop.who(&Aliases::new()), None);
        let said = revoke.perform_with(
            Some("office"),
            |_| Ok(Changes::default().encode()),
            |_, _| Ok(()),
        );
        assert!(said.is_ok_and(|line| line.contains("office")));
    }
}
