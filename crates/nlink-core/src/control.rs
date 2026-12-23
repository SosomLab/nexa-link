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

/// `status`의 답.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// 이 기기의 ID.
    pub id: PeerId,
    /// 에이전트가 떠 있은 시간(초).
    pub uptime_secs: u64,
    /// 열린 세션.
    pub sessions: Vec<SessionInfo>,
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
        for line in lines {
            let mut words = line.split(' ');
            match (words.next(), ended) {
                (_, true) => return Err(bad()),
                (Some("end"), _) => ended = words.next().is_none(),
                (Some("id"), _) => id = words.next().and_then(|w| w.parse().ok()),
                (Some("uptime"), _) => uptime = words.next().and_then(|w| w.parse().ok()),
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
                sessions,
            }),
            _ => Err(bad()),
        }
    }
}

/// 오류 답 한 줄.
pub fn encode_error(error: &ControlError) -> String {
    format!("err {error}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_round_trips_and_rejects_other_shapes() {
        assert_eq!(Request::Status.encode(), "nlctl 1 status\n");
        assert_eq!(Request::parse("nlctl 1 status\n"), Ok(Request::Status));
        assert_eq!(Request::parse("nlctl 1 status"), Ok(Request::Status));
        assert_eq!(
            Request::parse("nlctl 2 status"),
            Err(ControlError::Version(2))
        );
        assert_eq!(
            Request::parse("nlctl 1 stop"),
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
        // 같은 판에서 더해진 모르는 줄은 건너뛴다.
        let more = text.replace("uptime ", "future 1 2 3\nuptime ");
        assert_eq!(Status::parse(&more), Ok(status()));
    }
}
