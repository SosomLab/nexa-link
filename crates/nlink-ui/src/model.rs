//! 화면이 보여 줄 상태(순수 값). 제어 통로의 답을 읽어 만들고, 화면과 글 덤프가 같은 줄 목록을 쓴다 —
//! 화면에만 있는 정보가 없게(DR-18) · 창을 띄우지 않고도 시험할 수 있게.

use std::path::{Path, PathBuf};

use nlink_core::control::{self, Request, Status};
use nlink_core::wire::Kind;

/// 에이전트의 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Agent {
    /// 이 홈으로 떠 있는 에이전트가 없다(또는 답하지 않는다). 안의 글 = 까닭.
    NotRunning(String),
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
            Err(e) => Agent::NotRunning(not_running(&e)),
            Ok(reply) => match Status::parse(&reply) {
                Err(e) => Agent::NotRunning(format!(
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
    pub(crate) fn lines(&self) -> Vec<(Tone, String)> {
        let mut out = vec![
            (Tone::Head, "Agent".to_owned()),
            (Tone::Dim, format!("folder  {}", self.home.display())),
        ];
        match &self.agent {
            Agent::NotRunning(why) => {
                out.push((Tone::Bad, "not running".to_owned()));
                out.push((Tone::Dim, why.clone()));
                out.push((Tone::Dim, "start it with: nexa-link expose".to_owned()));
            }
            Agent::Running { status, rules } => {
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
                    out.push((
                        Tone::Text,
                        format!(
                            "{}  {kind}  {}  {}",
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
                        out.extend(rows.into_iter().map(|l| (Tone::Text, l.to_owned())));
                    }
                }
            }
        }
        out
    }

    /// 글 덤프 — 줄마다 성격 글자 하나 + 내용(시험과 `--dump`가 본다).
    pub(crate) fn dump(&self) -> String {
        self.lines()
            .into_iter()
            .map(|(tone, text)| {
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

/// 에이전트에 닿지 못한 까닭을 사람이 읽는 글로.
fn not_running(e: &std::io::Error) -> String {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
            "no running 'nexa-link expose' answers for this folder".to_owned()
        }
        ErrorKind::Unsupported => "the control channel is not available on this OS yet".to_owned(),
        _ => format!("could not reach the agent: {e}"),
    }
}

/// 초를 사람이 읽는 길이로(큰 단위 둘까지): `45s` · `30m` · `1h59m` · `2d3h`(명령줄 `status`와 같은 꼴).
fn duration(secs: u64) -> String {
    let parts = [
        (secs / 86_400, "d"),
        (secs % 86_400 / 3600, "h"),
        (secs % 3600 / 60, "m"),
        (secs % 60, "s"),
    ];
    let text: String = parts
        .iter()
        .skip_while(|(n, _)| *n == 0)
        .take(2)
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if text.is_empty() {
        "0s".to_owned()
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
            }],
        }
    }

    #[test]
    fn a_missing_agent_is_shown_with_what_to_do() {
        let model = Model::load(Path::new("/nowhere"), |_| {
            Err(std::io::ErrorKind::NotFound.into())
        });
        let dump = model.dump();
        assert!(dump.contains("! not running\n"), "{dump}");
        assert!(
            dump.contains(". start it with: nexa-link expose\n"),
            "{dump}"
        );
        assert!(!dump.contains("Sessions"), "{dump}");
    }

    #[test]
    fn a_running_agent_lists_relays_sessions_and_allowed_devices() {
        let peer = PeerId::from_bytes([9; 32]);
        let acl = format!("# comment\n{peer} = rdp\n");
        let model = Model::load(Path::new("/home"), |request| {
            if request == Request::Status.encode() {
                Ok(status().encode())
            } else {
                Ok(control::encode_rules(&acl))
            }
        });
        let dump = model.dump();
        assert!(dump.contains("+ running  1h2m\n"), "{dump}");
        assert!(
            dump.contains("# Relays (1)\n! refused  https://relay.example/\n"),
            "{dump}"
        );
        assert!(
            dump.contains(&format!("# Sessions (1)\n  rdp  udp  1m5s  {peer}\n")),
            "{dump}"
        );
        assert!(
            dump.contains(&format!("# Allowed devices (1)\n  {peer} = rdp\n")),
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
    fn a_reply_this_window_cannot_read_is_not_shown_as_running() {
        let model = Model::load(Path::new("/home"), |_| Ok("garbage\n".to_owned()));
        assert!(matches!(model.agent, Agent::NotRunning(_)));
    }
}
