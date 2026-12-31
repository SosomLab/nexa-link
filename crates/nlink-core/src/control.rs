//! 제어 통로의 글 형식 — 명령줄 · UI가 떠 있는 에이전트에게 묻고 답을 받는 형식(판 1).
//!
//! 통로 자체(유닉스 소켓 · 이름 있는 파이프)는 wrapper의 일이고, 여기에는 **무엇을 주고받는가**만
//! 둔다(OS를 모른다 · docs/01 §6). 줄 단위 글이라 사람이 읽을 수 있고, 첫 줄에 판을 적어 뒤에 바꿀
//! 수 있다.
//!
//! ```text
//! 요청:  nlctl 1 status
//! 응답:  ok 1
//!        id <기기 ID>
//!        uptime <초>
//!        relay <URL> <connecting|connected|refused|failing>       (쓰는 릴레이마다 한 줄)
//!        seat lost                 (바로 앞 릴레이의 자리를 같은 신원의 다른 프로그램에 내줬다 — 그럴 때만 · 없을 수 있다)
//!        session <기기 ID> <서비스> <tcp|udp> <열린 지 몇 초>     (세션마다 한 줄)
//!        udp <sending|held>        (바로 앞 UDP 세션의 지금 모습 — 한 번이라도 보낸 뒤에만 · 없을 수 있다)
//!        link <기기 ID> <서비스> <로컬 포트> <connecting|opening|direct|refused|unavailable|retrying|stopped>   (에이전트가 맡은 나가는 접속마다 한 줄)
//!        end
//! 오류:  err <까닭>
//!
//! 요청:  nlctl 1 allow <기기 ID> <서비스>[,<서비스>...] [<초>]    (초 = 지금부터 그만큼만 허용)
//!        nlctl 1 revoke <기기 ID> [<서비스>[,<서비스>...]]        (서비스가 없으면 그 기기를 통째로)
//! 응답:  ok 1
//!        changed <서비스>      (실제로 바뀐 것마다 한 줄 · 기기를 통째로 뺐으면 `changed *`)
//!        end
//!
//! 요청:  nlctl 1 link <기기 ID> <서비스> [<로컬 포트>] [<ip:port>]...   (상대의 서비스를 이 PC의 loopback 포트로 — 에이전트가 맡는다 ·
//!                                                                   주소는 상대를 찾을 실마리 · 많아야 MAX_LINK_ADDRS개)
//!        nlctl 1 unlink <기기 ID> [<서비스>]                      (서비스가 없으면 그 기기로 가는 것 모두)
//! 응답:  ok 1
//!        link <기기 ID> <서비스> <로컬 포트> <상태>     (link: 맡은 것 한 줄 · unlink: 거둔 것마다 한 줄)
//!        end
//!
//! 요청:  nlctl 1 allowed
//! 응답:  ok 1
//!        rule <허용 목록 파일의 한 줄>
//!        end
//! ```
//!
//! 쓰기 요청(`allow` · `revoke`)을 받을지는 통로를 연 쪽이 정한다 — 통로의 접근 권한(소켓 0600)이
//! 허용 목록 파일의 권한과 같아야 한다(이 요청으로 얻는 힘이 파일을 직접 고치는 힘을 넘지 않게).

use core::fmt;
use std::net::SocketAddr;

use crate::id::PeerId;
use crate::service::Service;
use crate::wire::Kind;

/// 요청 첫 낱말.
pub const MAGIC: &str = "nlctl";
/// 이 형식의 판.
pub const VERSION: u32 = 1;
/// 요청 한 줄의 최대 길이(바이트 · 줄바꿈 포함). 넘으면 읽지 않고 끊는다.
pub const MAX_REQUEST_LEN: usize = 256;
/// `link` 요청에 실을 수 있는 주소 실마리 수(요청 한 줄의 상한 안에 든다).
pub const MAX_LINK_ADDRS: usize = 3;
/// 요청 하나에 적을 수 있는 서비스 수.
pub const MAX_SERVICES: usize = 8;

/// 요청.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// 지금 상태(기기 ID · 떠 있은 시간 · 열린 세션).
    Status,
    /// 정상 종료(열린 세션을 닫고 끝낸다).
    Stop,
    /// 허용 목록에 더한다(`for_secs` = 지금부터 그만큼만).
    Allow {
        /// 허용할 기기.
        peer: PeerId,
        /// 허용할 서비스(1개 이상).
        services: Vec<Service>,
        /// 기한(초). 없으면 기한 없음.
        for_secs: Option<u64>,
    },
    /// 허용 목록에서 뺀다(서비스가 비면 그 기기를 통째로).
    Revoke {
        /// 뺄 기기.
        peer: PeerId,
        /// 뺄 서비스.
        services: Vec<Service>,
    },
    /// 허용 목록을 보여 달라.
    Allowed,
    /// 상대의 서비스를 이 PC의 loopback 포트로 가져온다 — 에이전트가 그 접속을 맡아 계속 이어 둔다.
    Link {
        /// 상대 기기.
        peer: PeerId,
        /// 가져올 서비스.
        service: Service,
        /// 로컬 포트(없으면 서비스의 기본 포트 근처).
        port: Option<u16>,
        /// 상대의 주소 실마리(릴레이 없이 같은 망에서 만날 때).
        addrs: Vec<SocketAddr>,
    },
    /// 맡긴 접속을 거둔다(서비스가 없으면 그 기기로 가는 것 모두).
    Unlink {
        /// 상대 기기.
        peer: PeerId,
        /// 거둘 서비스.
        service: Option<Service>,
    },
}

fn service_list(services: &[Service]) -> String {
    services
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_services(text: &str) -> Result<Vec<Service>, ControlError> {
    let list: Vec<Service> = text
        .split(',')
        .map(|word| word.parse().map_err(|_| ControlError::Malformed))
        .collect::<Result<_, _>>()?;
    if list.len() > MAX_SERVICES {
        return Err(ControlError::Malformed);
    }
    Ok(list)
}

/// 형식 오류.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlError {
    /// 모양이 맞지 않는다.
    Malformed,
    /// 모르는 판이다.
    Version(u32),
    /// 모르는 요청이다.
    UnknownRequest,
    /// 상대가 오류로 답했다(까닭).
    Refused(String),
}

impl fmt::Display for ControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("malformed control message"),
            Self::Version(v) => write!(f, "unsupported control version {v}"),
            Self::UnknownRequest => f.write_str("unknown control request"),
            Self::Refused(why) => write!(f, "the agent answered: {why}"),
        }
    }
}

impl std::error::Error for ControlError {}

impl Request {
    /// 요청 한 줄(줄바꿈 포함).
    pub fn encode(&self) -> String {
        let head = format!("{MAGIC} {VERSION}");
        match self {
            Self::Status => format!("{head} status\n"),
            Self::Stop => format!("{head} stop\n"),
            Self::Allowed => format!("{head} allowed\n"),
            Self::Allow {
                peer,
                services,
                for_secs,
            } => {
                let list = service_list(services);
                match for_secs {
                    None => format!("{head} allow {peer} {list}\n"),
                    Some(secs) => format!("{head} allow {peer} {list} {secs}\n"),
                }
            }
            Self::Revoke { peer, services } if services.is_empty() => {
                format!("{head} revoke {peer}\n")
            }
            Self::Revoke { peer, services } => {
                format!("{head} revoke {peer} {}\n", service_list(services))
            }
            Self::Link {
                peer,
                service,
                port,
                addrs,
            } => {
                let mut line = format!("{head} link {peer} {service}");
                if let Some(port) = port {
                    line.push_str(&format!(" {port}"));
                }
                for addr in addrs {
                    line.push_str(&format!(" {addr}"));
                }
                line.push('\n');
                line
            }
            Self::Unlink {
                peer,
                service: None,
            } => format!("{head} unlink {peer}\n"),
            Self::Unlink {
                peer,
                service: Some(service),
            } => format!("{head} unlink {peer} {service}\n"),
        }
    }

    /// 요청 한 줄을 읽는다(끝의 줄바꿈은 있어도 없어도 된다).
    pub fn parse(line: &str) -> Result<Self, ControlError> {
        let words: Vec<&str> = line.trim_end_matches(['\r', '\n']).split(' ').collect();
        let [MAGIC, version, verb, args @ ..] = words.as_slice() else {
            return Err(ControlError::Malformed);
        };
        let version: u32 = version.parse().map_err(|_| ControlError::Malformed)?;
        if version != VERSION {
            return Err(ControlError::Version(version));
        }
        let peer = |word: &str| word.parse::<PeerId>().map_err(|_| ControlError::Malformed);
        match (*verb, args) {
            ("status", []) => Ok(Self::Status),
            ("stop", []) => Ok(Self::Stop),
            ("allowed", []) => Ok(Self::Allowed),
            ("allow", [id, list]) => Ok(Self::Allow {
                peer: peer(id)?,
                services: parse_services(list)?,
                for_secs: None,
            }),
            ("allow", [id, list, secs]) => {
                // 0초 허용은 뜻이 없다 — 받지 않는다(기한 없는 허용으로 읽히지 않게).
                let secs: u64 = secs.parse().map_err(|_| ControlError::Malformed)?;
                if secs == 0 {
                    return Err(ControlError::Malformed);
                }
                Ok(Self::Allow {
                    peer: peer(id)?,
                    services: parse_services(list)?,
                    for_secs: Some(secs),
                })
            }
            ("revoke", [id]) => Ok(Self::Revoke {
                peer: peer(id)?,
                services: Vec::new(),
            }),
            ("revoke", [id, list]) => Ok(Self::Revoke {
                peer: peer(id)?,
                services: parse_services(list)?,
            }),
            ("link", [id, service, rest @ ..]) => {
                // 로컬 포트는 숫자 하나 · 주소는 `:`이 들어 있다 — 포트가 먼저 온다.
                let (port, addrs) = match rest {
                    [port, addrs @ ..] if !port.contains(':') => (
                        Some(port.parse().map_err(|_| ControlError::Malformed)?),
                        addrs,
                    ),
                    addrs => (None, addrs),
                };
                if addrs.len() > MAX_LINK_ADDRS {
                    return Err(ControlError::Malformed);
                }
                Ok(Self::Link {
                    peer: peer(id)?,
                    service: service.parse().map_err(|_| ControlError::Malformed)?,
                    port,
                    addrs: addrs
                        .iter()
                        .map(|a| a.parse().map_err(|_| ControlError::Malformed))
                        .collect::<Result<_, _>>()?,
                })
            }
            ("unlink", [id]) => Ok(Self::Unlink {
                peer: peer(id)?,
                service: None,
            }),
            ("unlink", [id, service]) => Ok(Self::Unlink {
                peer: peer(id)?,
                service: Some(service.parse().map_err(|_| ControlError::Malformed)?),
            }),
            ("status" | "stop" | "allowed" | "allow" | "revoke" | "link" | "unlink", _) => {
                Err(ControlError::Malformed)
            }
            _ => Err(ControlError::UnknownRequest),
        }
    }
}

/// 열린 세션 하나.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    /// 상대 기기.
    pub peer: PeerId,
    /// 서비스.
    pub service: Service,
    /// TCP 스트림인가 UDP 흐름인가.
    pub kind: Kind,
    /// 열린 지 몇 초.
    pub age_secs: u64,
    /// UDP 세션이 마지막으로 보낸 결과 — `Some(true)` = 나가고 있다 · `Some(false)` = 직접 경로 보호
    /// (`udp.direct_guard`)에 막혀 버려진다 · `None` = TCP이거나 아직 보낸 적이 없다(옛 에이전트의 답도).
    /// "마지막으로 보낸 결과"라, 직접 경로가 죽은 뒤 한동안은 앞의 값이 남는다.
    pub udp_sending: Option<bool>,
}

/// 에이전트가 맡은 나가는 접속의 지금 모습.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// 상대를 찾아 붙는 중.
    Connecting,
    /// 붙었고 직접 경로를 여는 중(아직 쓸 수 없다).
    Opening,
    /// 직접 경로로 이어져 있다 — 로컬 포트를 쓸 수 있다.
    Direct,
    /// 이어져 있지만 마지막으로 연 흐름을 상대가 거절했다 — 상대의 허용 목록에 이 기기 · 서비스가 없다.
    Refused,
    /// 이어져 있지만 마지막으로 연 흐름에서 상대의 서비스에 닿지 못했다(상대 PC에서 꺼져 있다).
    Unavailable,
    /// 끊겼거나 붙지 못해 다시 해 보려고 기다리는 중.
    Retrying,
    /// 저장돼 있지만 돌지 않는다 — 에이전트가 뜰 때 되살리지 못했다(로컬 포트를 다른 프로그램이 쓰는 중 등).
    /// 에이전트가 다시 뜨면 또 해 본다.
    Stopped,
}

impl LinkState {
    /// 글 형식의 낱말.
    pub fn word(self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Opening => "opening",
            Self::Direct => "direct",
            Self::Refused => "refused",
            Self::Unavailable => "unavailable",
            Self::Retrying => "retrying",
            Self::Stopped => "stopped",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        [
            Self::Connecting,
            Self::Opening,
            Self::Direct,
            Self::Refused,
            Self::Unavailable,
            Self::Retrying,
            Self::Stopped,
        ]
        .into_iter()
        .find(|s| s.word() == word)
    }
}

/// 에이전트가 맡은 나가는 접속 하나.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkInfo {
    /// 상대 기기.
    pub peer: PeerId,
    /// 가져온 서비스.
    pub service: Service,
    /// 이 PC의 loopback 포트.
    pub port: u16,
    /// 지금 모습.
    pub state: LinkState,
}

impl LinkInfo {
    fn line(&self) -> String {
        format!(
            "link {} {} {} {}\n",
            self.peer,
            self.service,
            self.port,
            self.state.word()
        )
    }

    /// `link` 줄의 낱말들(첫 낱말 `link` 뒤)을 읽는다.
    fn from_words<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<Self> {
        let info = Self {
            peer: words.next()?.parse().ok()?,
            service: words.next()?.parse().ok()?,
            port: words.next()?.parse().ok()?,
            state: LinkState::from_word(words.next()?)?,
        };
        words.next().is_none().then_some(info)
    }
}

/// `link` · `unlink`의 답 — 맡은 것(하나) 또는 거둔 것들.
pub fn encode_links(links: &[LinkInfo]) -> String {
    let mut out = format!("ok {VERSION}\n");
    for link in links {
        out.push_str(&link.line());
    }
    out.push_str("end\n");
    out
}

/// `link` · `unlink`의 답을 읽는다(끝 줄 `end`가 있어야 한다 · 모르는 줄은 건너뛴다).
pub fn parse_links(text: &str) -> Result<Vec<LinkInfo>, ControlError> {
    parse_ack(text)?;
    Ok(text
        .lines()
        .filter_map(|line| {
            let mut words = line.split(' ');
            (words.next() == Some("link"))
                .then(|| LinkInfo::from_words(words))
                .flatten()
        })
        .collect())
}

/// 릴레이와의 연결 상태(제어 통로에 싣는 낱말).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayHealth {
    /// 붙는 중.
    Connecting,
    /// 붙었다.
    Connected,
    /// 릴레이가 이 기기를 받아 주지 않았다.
    Refused,
    /// 붙지 못하고 다시 시도하는 중.
    Failing,
    /// 붙어 있지만 자리를 내줬다 — 같은 신원의 다른 프로그램이 그 릴레이에 나중에 붙어, 상대가 이 기기를
    /// 릴레이로 찾지 못한다. 통로에는 `relay <URL> connected` 다음 줄 `seat lost`로 싣는다(이 낱말을 모르는
    /// 옛 프로그램은 그 줄을 건너뛰고 전처럼 "connected"로 읽는다).
    Displaced,
}

impl RelayHealth {
    /// 사람에게 보이는 낱말(통로의 `relay` 줄에 싣는 낱말은 [`Self::wire_word`]).
    pub fn word(self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Refused => "refused",
            Self::Failing => "failing",
            Self::Displaced => "displaced",
        }
    }

    /// 통로의 `relay` 줄에 싣는 낱말 — 자리를 내준 것은 "connected"에 `seat lost` 줄을 덧붙여 알린다.
    fn wire_word(self) -> &'static str {
        match self {
            Self::Displaced => Self::Connected.word(),
            other => other.word(),
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        [
            Self::Connecting,
            Self::Connected,
            Self::Refused,
            Self::Failing,
        ]
        .into_iter()
        .find(|h| h.word() == word)
    }
}

/// 릴레이 하나의 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayInfo {
    /// 릴레이 URL(빈칸 없는 글).
    pub url: String,
    /// 연결 상태.
    pub health: RelayHealth,
}

/// `status`의 답.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// 이 기기의 ID.
    pub id: PeerId,
    /// 에이전트가 떠 있은 시간(초).
    pub uptime_secs: u64,
    /// 에이전트 프로그램의 버전(낱말 하나). 이 줄을 모르는 옛 에이전트의 답이면 비어 있다.
    pub version: String,
    /// 쓰는 릴레이의 상태(릴레이를 쓰지 않거나 아직 고르지 못했으면 비어 있다).
    pub relays: Vec<RelayInfo>,
    /// 열린 세션.
    pub sessions: Vec<SessionInfo>,
    /// 에이전트가 맡은 나가는 접속(옛 에이전트의 답이면 비어 있다).
    pub links: Vec<LinkInfo>,
}

/// 한 줄의 낱말 하나로 실을 수 있는 글인가(비어 있지 않고 빈칸 · 제어 문자가 없다).
fn is_word(text: &str) -> bool {
    !text.is_empty() && !text.contains(|c: char| c.is_whitespace() || c.is_control())
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Stream => "tcp",
        Kind::Datagram => "udp",
        // 되걸기 청은 세션이 아니다 — 등록부에 오르지 않는다(읽는 쪽은 모르는 낱말로 거른다).
        Kind::DialBack => "dial",
    }
}

impl Status {
    /// 답 글(끝 줄 `end` 포함).
    pub fn encode(&self) -> String {
        let mut out = format!(
            "ok {VERSION}\nid {}\nuptime {}\n",
            self.id, self.uptime_secs
        );
        if is_word(&self.version) {
            out.push_str(&format!("version {}\n", self.version));
        }
        for r in &self.relays {
            // 한 줄 = 낱말 세 개여야 한다 — 빈칸 · 제어 문자가 든 URL은 싣지 않는다.
            if is_word(&r.url) {
                out.push_str(&format!("relay {} {}\n", r.url, r.health.wire_word()));
                if r.health == RelayHealth::Displaced {
                    out.push_str("seat lost\n");
                }
            }
        }
        for s in &self.sessions {
            out.push_str(&format!(
                "session {} {} {} {}\n",
                s.peer,
                s.service,
                kind_word(s.kind),
                s.age_secs
            ));
            // 세션 줄에 낱말을 더하면 옛 판이 그 줄을 못 읽는다 — 모르는 줄은 건너뛰므로 줄을 따로 둔다.
            if let (Kind::Datagram, Some(sending)) = (s.kind, s.udp_sending) {
                out.push_str(if sending {
                    "udp sending\n"
                } else {
                    "udp held\n"
                });
            }
        }
        for link in &self.links {
            out.push_str(&link.line());
        }
        out.push_str("end\n");
        out
    }

    /// 답 글을 읽는다. 끝 줄 `end`가 없으면(중간에 끊긴 답) 받지 않는다.
    pub fn parse(text: &str) -> Result<Self, ControlError> {
        let bad = || ControlError::Malformed;
        // 화면에 찍힐 글이다 — 줄바꿈 말고는 제어 문자를 받지 않는다(터미널 제어열이 섞이지 않게).
        if text.chars().any(|c| c.is_control() && c != '\n') {
            return Err(bad());
        }
        let mut lines = text.lines();
        let first = lines.next().ok_or_else(bad)?;
        if let Some(why) = first.strip_prefix("err ") {
            return Err(ControlError::Refused(why.to_owned()));
        }
        let version: u32 = first
            .strip_prefix("ok ")
            .and_then(|v| v.parse().ok())
            .ok_or_else(bad)?;
        if version != VERSION {
            return Err(ControlError::Version(version));
        }
        let (mut id, mut uptime, mut sessions, mut ended) = (None, None, Vec::new(), false);
        let (mut relays, mut program) = (Vec::new(), String::new());
        let mut links = Vec::new();
        for line in lines {
            let mut words = line.split(' ');
            match (words.next(), ended) {
                (_, true) => return Err(bad()),
                (Some("end"), _) => ended = words.next().is_none(),
                (Some("id"), _) => id = words.next().and_then(|w| w.parse().ok()),
                (Some("uptime"), _) => uptime = words.next().and_then(|w| w.parse().ok()),
                (Some("version"), _) => match (words.next(), words.next()) {
                    (Some(word), None) if is_word(word) => word.clone_into(&mut program),
                    _ => return Err(bad()),
                },
                (Some("relay"), _) => {
                    let (Some(url), Some(health), None) = (
                        words.next().filter(|w| !w.is_empty()),
                        words.next().and_then(RelayHealth::from_word),
                        words.next(),
                    ) else {
                        return Err(bad());
                    };
                    relays.push(RelayInfo {
                        url: url.to_owned(),
                        health,
                    });
                }
                // 바로 앞 릴레이의 자리 — 붙어 있는 것에만 뜻이 있다. 모르는 꼴은 건너뛴다.
                (Some("seat"), _) => {
                    if let ((Some("lost"), None), Some(last)) =
                        ((words.next(), words.next()), relays.last_mut())
                    {
                        if last.health == RelayHealth::Connected {
                            last.health = RelayHealth::Displaced;
                        }
                    }
                }
                (Some("session"), _) => {
                    let (Some(peer), Some(service), Some(kind), Some(age), None) = (
                        words.next().and_then(|w| w.parse().ok()),
                        words.next().and_then(|w| w.parse().ok()),
                        words.next(),
                        words.next().and_then(|w| w.parse().ok()),
                        words.next(),
                    ) else {
                        return Err(bad());
                    };
                    let kind = match kind {
                        "tcp" => Kind::Stream,
                        "udp" => Kind::Datagram,
                        _ => return Err(bad()),
                    };
                    sessions.push(SessionInfo {
                        peer,
                        service,
                        kind,
                        age_secs: age,
                        udp_sending: None,
                    });
                }
                // 바로 앞 UDP 세션에 붙는다. 붙을 데가 없거나 모르는 낱말이면 건너뛴다.
                (Some("udp"), _) => {
                    let state = match (words.next(), words.next()) {
                        (Some("sending"), None) => Some(true),
                        (Some("held"), None) => Some(false),
                        _ => None,
                    };
                    if let (Some(last), Some(_)) = (sessions.last_mut(), state) {
                        if last.kind == Kind::Datagram {
                            last.udp_sending = state;
                        }
                    }
                }
                // 모양이 다른 줄(뒤 판이 낱말을 더했다)은 건너뛴다.
                (Some("link"), _) => links.extend(LinkInfo::from_words(words)),
                // 모르는 줄은 건너뛴다 — 같은 판 안에서 줄을 더할 수 있게.
                _ => {}
            }
        }
        match (id, uptime, ended) {
            (Some(id), Some(uptime_secs), true) => Ok(Self {
                id,
                uptime_secs,
                version: program,
                relays,
                sessions,
                links,
            }),
            _ => Err(bad()),
        }
    }
}

/// 내용 없는 승낙 답(`stop`의 답) — `ok <판>` · `end`.
pub fn encode_ack() -> String {
    format!("ok {VERSION}\nend\n")
}

/// 승낙 답을 읽는다. 끝 줄 `end`가 없으면(중간에 끊긴 답) 받지 않는다 · 사이의 모르는 줄은 건너뛴다.
pub fn parse_ack(text: &str) -> Result<(), ControlError> {
    // 다른 답과 같은 규칙: 줄바꿈 말고 제어 문자가 든 답은 받지 않는다(거절 까닭이 터미널에 그대로 찍힌다).
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(ControlError::Malformed);
    }
    let mut lines = text.lines();
    let first = lines.next().ok_or(ControlError::Malformed)?;
    if let Some(why) = first.strip_prefix("err ") {
        return Err(ControlError::Refused(why.to_owned()));
    }
    let version: u32 = first
        .strip_prefix("ok ")
        .and_then(|v| v.parse().ok())
        .ok_or(ControlError::Malformed)?;
    if version != VERSION {
        return Err(ControlError::Version(version));
    }
    // `end`는 마지막 줄이어야 한다(상태 답과 같은 규칙).
    if lines.last() == Some("end") {
        Ok(())
    } else {
        Err(ControlError::Malformed)
    }
}

/// 오류 답 한 줄.
pub fn encode_error(error: &ControlError) -> String {
    format!("err {error}\n")
}

/// 요청은 읽었으나 해내지 못했을 때의 오류 답(까닭은 사람이 읽을 글 · 제어 문자는 빈칸으로).
pub fn encode_failure(why: &str) -> String {
    let clean: String = why
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    format!("err {clean}\n")
}

/// 답이 끝까지 왔는가 — `end` 줄로 끝났거나 오류 한 줄이다. 닫힘으로 끝을 알 수 없는 통로(Windows의
/// 파이프)에서 읽기를 멈출 때를 정한다.
#[must_use]
pub fn is_complete(reply: &str) -> bool {
    reply.ends_with("\nend\n") || (reply.starts_with("err ") && reply.ends_with('\n'))
}

/// 답의 머리(`ok <판>`)와 꼬리(`end`)를 확인하고 사이의 줄들을 돌려준다.
fn body(text: &str) -> Result<Vec<&str>, ControlError> {
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(ControlError::Malformed);
    }
    let mut lines: Vec<&str> = text.lines().collect();
    let first = *lines.first().ok_or(ControlError::Malformed)?;
    if let Some(why) = first.strip_prefix("err ") {
        return Err(ControlError::Refused(why.to_owned()));
    }
    let version: u32 = first
        .strip_prefix("ok ")
        .and_then(|v| v.parse().ok())
        .ok_or(ControlError::Malformed)?;
    if version != VERSION {
        return Err(ControlError::Version(version));
    }
    if lines.len() < 2 || lines.pop() != Some("end") {
        return Err(ControlError::Malformed);
    }
    lines.remove(0);
    Ok(lines)
}

/// `allow` · `revoke`가 실제로 바꾼 것.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// 기기를 통째로 뺐다.
    pub whole_peer: bool,
    /// 바뀐 서비스.
    pub services: Vec<Service>,
}

impl Changes {
    /// 답 글.
    pub fn encode(&self) -> String {
        let mut out = format!("ok {VERSION}\n");
        if self.whole_peer {
            out.push_str("changed *\n");
        }
        for service in &self.services {
            out.push_str(&format!("changed {service}\n"));
        }
        out.push_str("end\n");
        out
    }

    /// 답 글을 읽는다(모르는 줄은 건너뛴다 · `end`로 끝나야 한다).
    pub fn parse(text: &str) -> Result<Self, ControlError> {
        let mut out = Self::default();
        for line in body(text)? {
            match line.strip_prefix("changed ") {
                Some("*") => out.whole_peer = true,
                Some(word) => out
                    .services
                    .push(word.parse().map_err(|_| ControlError::Malformed)?),
                None => {}
            }
        }
        Ok(out)
    }
}

/// 허용 목록 답 — 파일 형식의 글(`acl::AccessList::to_text`)을 줄마다 `rule `을 붙여 싣는다.
pub fn encode_rules(acl_text: &str) -> String {
    let mut out = format!("ok {VERSION}\n");
    for line in acl_text.lines().filter(|l| !l.trim().is_empty()) {
        out.push_str("rule ");
        out.extend(line.chars().map(|c| if c.is_control() { ' ' } else { c }));
        out.push('\n');
    }
    out.push_str("end\n");
    out
}

/// 허용 목록 답을 읽어 파일 형식의 글로 되돌린다(`acl::AccessList::parse`가 읽는다).
pub fn parse_rules(text: &str) -> Result<String, ControlError> {
    let mut out = String::new();
    for line in body(text)? {
        if let Some(rule) = line.strip_prefix("rule ") {
            out.push_str(rule);
            out.push('\n');
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 버전 줄은 낱말 하나 — 없으면(옛 에이전트) 빈 글로 읽고, 빈칸이 든 버전은 싣지 않는다.
    #[test]
    fn version_line_is_optional_and_one_word() {
        let with = status();
        assert!(with.encode().contains("\nversion 0.1.0\n"));
        assert_eq!(Status::parse(&with.encode()), Ok(with.clone()));
        let old = with.encode().replace("version 0.1.0\n", "");
        assert_eq!(Status::parse(&old).map(|s| s.version), Ok(String::new()));
        let spaced = Status {
            version: "0.1.0 beta".to_owned(),
            ..with.clone()
        };
        assert!(!spaced.encode().contains("version"));
        let two = with
            .encode()
            .replace("version 0.1.0", "version 0.1.0 extra");
        assert_eq!(Status::parse(&two), Err(ControlError::Malformed));
    }

    #[test]
    fn ack_round_trips_and_a_cut_or_refused_answer_is_not_an_ack() {
        assert_eq!(encode_ack(), "ok 1\nend\n");
        assert_eq!(parse_ack(&encode_ack()), Ok(()));
        // 뒤에 줄이 더해져도(같은 판의 확장) 읽는다.
        assert_eq!(parse_ack("ok 1\nlater thing\nend\n"), Ok(()));
        assert_eq!(parse_ack("ok 1\n"), Err(ControlError::Malformed));
        assert_eq!(parse_ack("ok 1\nend\nmore\n"), Err(ControlError::Malformed));
        assert_eq!(parse_ack(""), Err(ControlError::Malformed));
        assert_eq!(parse_ack("ok 2\nend\n"), Err(ControlError::Version(2)));
        // 제어 문자가 든 답(거절 까닭에 터미널 제어열을 실은 가짜 통로)은 통째로 받지 않는다.
        assert_eq!(
            parse_ack("err \u{1b}[2Jgone\n"),
            Err(ControlError::Malformed)
        );
        assert_eq!(parse_ack("ok 1\r\nend\n"), Err(ControlError::Malformed));
        assert_eq!(
            parse_ack(&encode_error(&ControlError::UnknownRequest)),
            Err(ControlError::Refused("unknown control request".to_owned()))
        );
    }

    #[test]
    fn request_round_trips_and_rejects_other_shapes() {
        assert_eq!(Request::Status.encode(), "nlctl 1 status\n");
        assert_eq!(Request::parse("nlctl 1 status\n"), Ok(Request::Status));
        assert_eq!(Request::parse("nlctl 1 status"), Ok(Request::Status));
        assert_eq!(
            Request::parse("nlctl 2 status"),
            Err(ControlError::Version(2))
        );
        assert_eq!(Request::Stop.encode(), "nlctl 1 stop\n");
        assert_eq!(Request::parse("nlctl 1 stop\n"), Ok(Request::Stop));
        assert_eq!(
            Request::parse("nlctl 1 restart"),
            Err(ControlError::UnknownRequest)
        );
        for bad in [
            "",
            "status",
            "nlctl",
            "nlctl one status",
            "nlctl 1 status now",
            "GET / HTTP/1.1",
        ] {
            assert_eq!(Request::parse(bad), Err(ControlError::Malformed), "{bad}");
        }
        assert!(Request::Status.encode().len() <= MAX_REQUEST_LEN);
    }

    #[test]
    fn write_requests_round_trip_and_reject_bad_shapes() {
        let peer = PeerId::from_bytes([7; 32]);
        let ssh: Service = "ssh".parse().expect("service");
        let web: Service = "tcp:8080".parse().expect("service");
        let all = [
            Request::Allowed,
            Request::Allow {
                peer,
                services: vec![ssh],
                for_secs: None,
            },
            Request::Allow {
                peer,
                services: vec![ssh, web],
                for_secs: Some(3600),
            },
            Request::Revoke {
                peer,
                services: Vec::new(),
            },
            Request::Revoke {
                peer,
                services: vec![web],
            },
        ];
        for request in &all {
            let line = request.encode();
            assert!(line.len() <= MAX_REQUEST_LEN, "{line}");
            assert_eq!(Request::parse(&line).as_ref(), Ok(request), "{line}");
        }
        // 가장 긴 요청도 한 줄 상한 안에 든다.
        let longest = Request::Allow {
            peer,
            services: vec!["tcp:65535".parse().expect("service"); MAX_SERVICES],
            for_secs: Some(u64::MAX),
        };
        assert!(longest.encode().len() <= MAX_REQUEST_LEN);
        for bad in [
            format!("nlctl 1 allow {peer}"),
            format!("nlctl 1 allow {peer} ssh 0"),
            format!("nlctl 1 allow {peer} ssh soon"),
            format!("nlctl 1 allow {peer} ssh 60 more"),
            format!("nlctl 1 allow {peer} ssh,"),
            format!("nlctl 1 allow {peer} nope"),
            "nlctl 1 allow not-an-id ssh".to_owned(),
            format!("nlctl 1 revoke {peer} ssh extra"),
            "nlctl 1 revoke".to_owned(),
            "nlctl 1 allowed now".to_owned(),
            format!(
                "nlctl 1 allow {peer} {}",
                ["ssh"; MAX_SERVICES + 1].join(",")
            ),
        ] {
            assert_eq!(Request::parse(&bad), Err(ControlError::Malformed), "{bad}");
        }
    }

    #[test]
    fn change_and_rule_answers_round_trip() {
        let ssh: Service = "ssh".parse().expect("service");
        let changes = Changes {
            whole_peer: true,
            services: vec![ssh],
        };
        assert_eq!(changes.encode(), "ok 1\nchanged *\nchanged ssh\nend\n");
        assert_eq!(Changes::parse(&changes.encode()), Ok(changes));
        assert_eq!(Changes::parse("ok 1\nend\n"), Ok(Changes::default()));
        // 끊긴 답 · 오류 답 · 제어 문자.
        assert_eq!(
            Changes::parse("ok 1\nchanged ssh\n"),
            Err(ControlError::Malformed)
        );
        assert_eq!(
            Changes::parse("ok 1\nchanged nope\nend\n"),
            Err(ControlError::Malformed)
        );
        assert_eq!(
            Changes::parse(&encode_failure("disk\nfull")),
            Err(ControlError::Refused("disk full".to_owned()))
        );
        assert_eq!(
            Changes::parse("ok 1\nchanged ssh\u{1b}\nend\n"),
            Err(ControlError::Malformed)
        );

        // 답이 끝까지 왔는지: 모든 답 글이 그렇고, 중간에 끊긴 것은 아니다.
        for whole in [
            encode_ack(),
            Changes::default().encode(),
            encode_rules("allow a ssh\n"),
            encode_failure("no"),
            encode_error(&ControlError::UnknownRequest),
        ] {
            assert!(is_complete(&whole), "{whole}");
            assert!(!is_complete(&whole[..whole.len() - 1]), "{whole}");
        }
        assert!(!is_complete("") && !is_complete("ok 1\n") && !is_complete("end\n"));

        let text = "allow a ssh\nallow b rdp until=9\n";
        let answer = encode_rules(text);
        assert_eq!(
            answer,
            "ok 1\nrule allow a ssh\nrule allow b rdp until=9\nend\n"
        );
        assert_eq!(parse_rules(&answer).as_deref(), Ok(text));
        assert_eq!(parse_rules("ok 1\nend\n").as_deref(), Ok(""));
        assert_eq!(parse_rules("ok 1\nrule x\n"), Err(ControlError::Malformed));
    }

    #[test]
    fn link_requests_and_answers_round_trip() {
        let peer = PeerId::from_bytes([4; 32]);
        for request in [
            Request::Link {
                peer,
                service: Service::Rdp,
                port: None,
                addrs: Vec::new(),
            },
            Request::Link {
                peer,
                service: Service::Port(9000),
                port: Some(19000),
                addrs: vec!["192.0.2.7:4433".parse().unwrap()],
            },
            Request::Link {
                peer,
                service: Service::Ssh,
                port: None,
                addrs: vec![
                    "[2001:db8:ffff:ffff:ffff:ffff:ffff:ffff]:65535"
                        .parse()
                        .unwrap();
                    MAX_LINK_ADDRS
                ],
            },
            Request::Unlink {
                peer,
                service: None,
            },
            Request::Unlink {
                peer,
                service: Some(Service::Ssh),
            },
        ] {
            assert!(request.encode().len() <= MAX_REQUEST_LEN);
            assert_eq!(Request::parse(&request.encode()), Ok(request));
        }
        for bad in [
            format!("nlctl 1 link {peer}"),
            format!("nlctl 1 link {peer} rdp 70000"),
            format!("nlctl 1 link {peer} rdp 1 2"),
            format!("nlctl 1 link {peer} rdp 192.0.2.7:1 13389"),
            format!("nlctl 1 link {peer} rdp 192.0.2.7:1 192.0.2.7:2 192.0.2.7:3 192.0.2.7:4"),
            "nlctl 1 unlink".to_owned(),
            format!("nlctl 1 unlink {peer} nope"),
        ] {
            assert_eq!(Request::parse(&bad), Err(ControlError::Malformed), "{bad}");
        }
        let links = [
            LinkInfo {
                peer,
                service: Service::Rdp,
                port: 13389,
                state: LinkState::Connecting,
            },
            LinkInfo {
                peer,
                service: Service::Ssh,
                port: 10022,
                state: LinkState::Retrying,
            },
        ];
        let answer = encode_links(&links);
        assert!(is_complete(&answer));
        assert_eq!(parse_links(&answer).as_deref(), Ok(&links[..]));
        assert_eq!(parse_links(&encode_links(&[])).as_deref(), Ok(&[][..]));
        // 끊긴 답은 받지 않고, 모양이 다른 줄(뒤 판)은 건너뛴다.
        assert_eq!(parse_links("ok 1\nlink x\n"), Err(ControlError::Malformed));
        assert_eq!(
            parse_links(&format!("ok 1\nlink {peer} rdp 1 direct extra\nend\n")).as_deref(),
            Ok(&[][..])
        );
        // 옛 에이전트의 상태 답(link 줄 없음)은 빈 목록으로 읽힌다.
        let old = Status {
            links: Vec::new(),
            ..status()
        };
        assert_eq!(Status::parse(&old.encode()), Ok(old));
    }

    fn status() -> Status {
        Status {
            id: PeerId::from_bytes([1; 32]),
            uptime_secs: 3723,
            version: "0.1.0".to_owned(),
            relays: vec![
                RelayInfo {
                    url: "https://relay.example/".to_owned(),
                    health: RelayHealth::Connected,
                },
                RelayInfo {
                    url: "https://relay2.example/".to_owned(),
                    health: RelayHealth::Refused,
                },
            ],
            sessions: vec![
                SessionInfo {
                    peer: PeerId::from_bytes([2; 32]),
                    service: Service::Rdp,
                    kind: Kind::Stream,
                    age_secs: 61,
                    udp_sending: None,
                },
                SessionInfo {
                    peer: PeerId::from_bytes([2; 32]),
                    service: Service::Rdp,
                    kind: Kind::Datagram,
                    age_secs: 60,
                    udp_sending: Some(true),
                },
                SessionInfo {
                    peer: PeerId::from_bytes([3; 32]),
                    service: Service::Port(8080),
                    kind: Kind::Stream,
                    age_secs: 0,
                    udp_sending: None,
                },
            ],
            links: vec![LinkInfo {
                peer: PeerId::from_bytes([4; 32]),
                service: Service::Rdp,
                port: 13389,
                state: LinkState::Direct,
            }],
        }
    }

    #[test]
    fn the_udp_line_belongs_to_the_udp_session_just_before_it() {
        let id = PeerId::from_bytes([2; 32]);
        let text = |tail: &str| format!("ok 1\nid {id}\nuptime 1\n{tail}end\n");
        let state = |tail: &str| {
            Status::parse(&text(tail))
                .expect("parses")
                .sessions
                .iter()
                .map(|s| s.udp_sending)
                .collect::<Vec<_>>()
        };
        let udp = format!("session {id} rdp udp 5\n");
        let tcp = format!("session {id} rdp tcp 5\n");
        assert_eq!(state(&format!("{udp}udp held\n")), [Some(false)]);
        assert_eq!(state(&format!("{udp}udp sending\n")), [Some(true)]);
        assert_eq!(
            state(&udp),
            [None],
            "an agent that has not sent yet, or an older one"
        );
        assert_eq!(
            state(&format!("{tcp}udp held\n")),
            [None],
            "not a udp session"
        );
        assert_eq!(
            state(&format!("{udp}udp maybe\n")),
            [None],
            "an unknown word is skipped"
        );
        assert_eq!(state("udp held\n"), [], "nothing to belong to");
        // 뒤 세션의 줄이 앞 세션에 붙지 않는다.
        assert_eq!(state(&format!("{udp}{udp}udp held\n")), [None, Some(false)]);
    }

    #[test]
    fn status_round_trips() {
        let s = status();
        let text = s.encode();
        assert!(
            text.starts_with("ok 1\nid ") && text.ends_with("\nend\n"),
            "{text}"
        );
        assert_eq!(Status::parse(&text), Ok(s));
        let empty = Status {
            relays: Vec::new(),
            sessions: Vec::new(),
            ..status()
        };
        assert_eq!(Status::parse(&empty.encode()), Ok(empty));
    }

    #[test]
    fn status_rejects_cut_or_foreign_answers_and_skips_unknown_lines() {
        let text = status().encode();
        // 중간에 끊긴 답(끝 줄 없음)은 받지 않는다.
        let cut = text.strip_suffix("end\n").expect("end line");
        assert_eq!(Status::parse(cut), Err(ControlError::Malformed));
        assert_eq!(Status::parse(""), Err(ControlError::Malformed));
        assert_eq!(Status::parse("ok 2\nend\n"), Err(ControlError::Version(2)));
        assert_eq!(
            Status::parse(&format!("{text}extra\n")),
            Err(ControlError::Malformed)
        );
        assert_eq!(
            Status::parse(&text.replace(" tcp ", " sctp ")),
            Err(ControlError::Malformed)
        );
        assert_eq!(
            Status::parse(&encode_error(&ControlError::UnknownRequest)),
            Err(ControlError::Refused("unknown control request".to_owned()))
        );
        assert_eq!(
            Status::parse(&text.replace("/ connected\n", "/ happy\n")),
            Err(ControlError::Malformed)
        );
        // 빈칸이 든 URL은 줄을 깨뜨리므로 싣지 않는다.
        let mut odd = status();
        odd.relays[0].url = "https://relay.example/ connected\nid x".to_owned();
        let back = Status::parse(&odd.encode()).expect("still well-formed");
        assert_eq!(back.relays.len(), 1);
        // 같은 판에서 더해진 모르는 줄은 건너뛴다.
        let more = text.replace("uptime ", "future 1 2 3\nuptime ");
        assert_eq!(Status::parse(&more), Ok(status()));
    }
    /// 자리를 내준 릴레이는 `relay … connected` 다음 줄 `seat lost`로 오간다 — 그 줄을 모르는 옛 프로그램은
    /// 건너뛰고 "connected"로 읽는다(모르는 낱말을 `relay` 줄에 실으면 답 전체가 거절된다).
    #[test]
    fn a_displaced_relay_travels_as_connected_plus_a_seat_line() {
        let status = Status {
            id: PeerId::from_bytes([1; 32]),
            uptime_secs: 5,
            version: String::new(),
            relays: vec![
                RelayInfo {
                    url: "https://relay.example/".to_owned(),
                    health: RelayHealth::Displaced,
                },
                RelayInfo {
                    url: "https://relay2.example/".to_owned(),
                    health: RelayHealth::Refused,
                },
            ],
            sessions: Vec::new(),
            links: Vec::new(),
        };
        let text = status.encode();
        assert!(
            text.contains("relay https://relay.example/ connected\nseat lost\nrelay https://relay2.example/ refused\n"),
            "{text}"
        );
        assert!(
            !text.contains("displaced"),
            "old readers reject unknown relay words"
        );
        assert_eq!(Status::parse(&text).as_ref(), Ok(&status));
        // 옛 프로그램이 읽는 모습: `seat` 줄이 없는 것과 같다.
        let old = Status::parse(&text.replace("seat lost\n", "")).expect("parse");
        assert_eq!(old.relays[0].health, RelayHealth::Connected);
        // 붙지 않은 릴레이 뒤의 `seat lost` · 모르는 꼴 · 릴레이 없이 온 줄은 뜻이 없다.
        for odd in [
            "ok 1\nid ID\nuptime 1\nrelay https://relay.example/ failing\nseat lost\nend\n",
            "ok 1\nid ID\nuptime 1\nrelay https://relay.example/ connected\nseat kept\nend\n",
            "ok 1\nid ID\nuptime 1\nrelay https://relay.example/ connected\nseat lost now\nend\n",
            "ok 1\nid ID\nuptime 1\nseat lost\nend\n",
        ] {
            let odd = odd.replace("ID", &status.id.to_string());
            let parsed = Status::parse(&odd).expect("parse");
            assert!(
                parsed
                    .relays
                    .iter()
                    .all(|r| r.health != RelayHealth::Displaced),
                "{odd}"
            );
        }
        assert_eq!(RelayHealth::Displaced.word(), "displaced");
    }
}
