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
//!        session <기기 ID> <서비스> <tcp|udp> <열린 지 몇 초>     (세션마다 한 줄)
//!        end
//! 오류:  err <까닭>
//! ```

use core::fmt;

use crate::id::PeerId;
use crate::service::Service;
use crate::wire::Kind;

/// 요청 첫 낱말.
pub const MAGIC: &str = "nlctl";
/// 이 형식의 판.
pub const VERSION: u32 = 1;
/// 요청 한 줄의 최대 길이(바이트 · 줄바꿈 포함). 넘으면 읽지 않고 끊는다.
pub const MAX_REQUEST_LEN: usize = 64;

/// 요청.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// 지금 상태(기기 ID · 떠 있은 시간 · 열린 세션).
    Status,
    /// 정상 종료(열린 세션을 닫고 끝낸다).
    Stop,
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
    pub fn encode(self) -> String {
        match self {
            Self::Status => format!("{MAGIC} {VERSION} status\n"),
            Self::Stop => format!("{MAGIC} {VERSION} stop\n"),
        }
    }

    /// 요청 한 줄을 읽는다(끝의 줄바꿈은 있어도 없어도 된다).
    pub fn parse(line: &str) -> Result<Self, ControlError> {
        let mut words = line.trim_end_matches(['\r', '\n']).split(' ');
        let (Some(MAGIC), Some(version), Some(verb), None) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            return Err(ControlError::Malformed);
        };
        let version: u32 = version.parse().map_err(|_| ControlError::Malformed)?;
        if version != VERSION {
            return Err(ControlError::Version(version));
        }
        match verb {
            "status" => Ok(Self::Status),
            "stop" => Ok(Self::Stop),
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
}

impl RelayHealth {
    /// 글 형식의 낱말.
    pub fn word(self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Refused => "refused",
            Self::Failing => "failing",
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
}

/// 한 줄의 낱말 하나로 실을 수 있는 글인가(비어 있지 않고 빈칸 · 제어 문자가 없다).
fn is_word(text: &str) -> bool {
    !text.is_empty() && !text.contains(|c: char| c.is_whitespace() || c.is_control())
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Stream => "tcp",
        Kind::Datagram => "udp",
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
                out.push_str(&format!("relay {} {}\n", r.url, r.health.word()));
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
                    });
                }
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
                },
                SessionInfo {
                    peer: PeerId::from_bytes([2; 32]),
                    service: Service::Rdp,
                    kind: Kind::Datagram,
                    age_secs: 60,
                },
                SessionInfo {
                    peer: PeerId::from_bytes([3; 32]),
                    service: Service::Port(8080),
                    kind: Kind::Stream,
                    age_secs: 0,
                },
            ],
        }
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
}
