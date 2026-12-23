//! 서비스 표 — 터널로 열 수 있는 원격 방식.
//!
//! 요청이 고를 수 있는 것은 서비스 **이름**뿐이다. 대상 호스트는 언제나 대상 PC 자신(127.0.0.1)이고,
//! 포트는 이 표가 정한다(임의 포트는 `tcp:<포트>`로 이름에 드러난다 — 허용 목록에 그대로 올라야 열린다).

use core::fmt;
use core::str::FromStr;

/// 서비스 이름의 최대 길이(와이어 형식의 상한과 같다).
pub const MAX_SERVICE_NAME: usize = 32;

/// 흐름의 성격 — 우선순위의 기본값으로 쓴다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Nature {
    /// 작고 급한 흐름(화면 · 입력 · 셸).
    Interactive,
    /// 크고 밀려도 되는 흐름.
    Bulk,
}

/// 터널로 열 수 있는 서비스.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Service {
    /// Windows 원격 데스크톱.
    Rdp,
    /// macOS 화면 공유(VNC).
    Vnc,
    /// SSH(PowerShell 원격도 이 길로 간다).
    Ssh,
    /// 임의 TCP 포트.
    Port(u16),
}

/// 서비스 이름을 읽지 못한 이유.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceError {
    /// 모르는 이름.
    Unknown,
    /// `tcp:` 뒤가 1~65535의 수가 아니다.
    BadPort,
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("unknown service (expected rdp, vnc, ssh, or tcp:<port>)"),
            Self::BadPort => f.write_str("port must be a number from 1 to 65535"),
        }
    }
}

impl std::error::Error for ServiceError {}

impl Service {
    /// 대상 PC에서 붙을 포트(127.0.0.1).
    pub const fn target_port(&self) -> u16 {
        match self {
            Self::Rdp => 3389,
            Self::Vnc => 5900,
            Self::Ssh => 22,
            Self::Port(p) => *p,
        }
    }

    /// 접속 측 로컬 리스너의 기본 포트.
    ///
    /// 표준 포트를 피한다 — Windows의 mstsc는 loopback 3389를, macOS 화면 공유는 자기 자신 접속을 막는다.
    /// SSH는 표준 입출력 프록시가 기본이라 로컬 포트가 없다.
    pub const fn default_local_port(&self) -> Option<u16> {
        match self {
            Self::Rdp => Some(13389),
            Self::Vnc => Some(15900),
            Self::Ssh | Self::Port(_) => None,
        }
    }

    /// 흐름 성격의 기본값.
    pub const fn nature(&self) -> Nature {
        match self {
            Self::Rdp | Self::Vnc | Self::Ssh => Nature::Interactive,
            Self::Port(_) => Nature::Bulk,
        }
    }
}

impl fmt::Display for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rdp => f.write_str("rdp"),
            Self::Vnc => f.write_str("vnc"),
            Self::Ssh => f.write_str("ssh"),
            Self::Port(p) => write!(f, "tcp:{p}"),
        }
    }
}

impl FromStr for Service {
    type Err = ServiceError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "rdp" => Ok(Self::Rdp),
            "vnc" => Ok(Self::Vnc),
            "ssh" => Ok(Self::Ssh),
            _ => {
                let port = s.strip_prefix("tcp:").ok_or(ServiceError::Unknown)?;
                // 앞자리 0 · 부호 · 공백을 받지 않는다 — 같은 서비스의 이름은 하나뿐이어야 한다.
                if port.is_empty()
                    || port.starts_with('0')
                    || !port.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(ServiceError::BadPort);
                }
                match port.parse::<u16>() {
                    Ok(p) if p != 0 => Ok(Self::Port(p)),
                    _ => Err(ServiceError::BadPort),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for s in [
            Service::Rdp,
            Service::Vnc,
            Service::Ssh,
            Service::Port(1),
            Service::Port(8080),
            Service::Port(65535),
        ] {
            let name = s.to_string();
            assert!(name.len() <= MAX_SERVICE_NAME);
            assert_eq!(name.parse::<Service>().unwrap(), s);
        }
    }

    #[test]
    fn ports_follow_the_table() {
        assert_eq!(Service::Rdp.target_port(), 3389);
        assert_eq!(Service::Vnc.target_port(), 5900);
        assert_eq!(Service::Ssh.target_port(), 22);
        assert_eq!(Service::Port(8443).target_port(), 8443);
        // 기본 로컬 포트는 표준 포트와 달라야 한다.
        for s in [Service::Rdp, Service::Vnc] {
            assert_ne!(s.default_local_port(), Some(s.target_port()));
        }
        assert_eq!(Service::Ssh.default_local_port(), None);
    }

    #[test]
    fn rejects_bad_names() {
        assert_eq!("".parse::<Service>(), Err(ServiceError::Unknown));
        assert_eq!("RDP".parse::<Service>(), Err(ServiceError::Unknown));
        assert_eq!("telnet".parse::<Service>(), Err(ServiceError::Unknown));
        for bad in [
            "tcp:",
            "tcp:0",
            "tcp:080",
            "tcp:65536",
            "tcp:-1",
            "tcp:+80",
            "tcp: 80",
            "tcp:8o",
        ] {
            assert_eq!(bad.parse::<Service>(), Err(ServiceError::BadPort), "{bad}");
        }
    }

    #[test]
    fn built_ins_are_interactive() {
        assert_eq!(Service::Ssh.nature(), Nature::Interactive);
        assert_eq!(Service::Port(9000).nature(), Nature::Bulk);
    }
}
