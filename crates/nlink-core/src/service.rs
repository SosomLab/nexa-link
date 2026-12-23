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
    /// 임의 UDP 포트(데이터그램 흐름만).
    UdpPort(u16),
}

/// 서비스 이름을 읽지 못한 이유.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceError {
    /// 모르는 이름.
    Unknown,
    /// `tcp:` · `udp:` 뒤가 1~65535의 수가 아니다.
    BadPort,
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => {
                f.write_str("unknown service (expected rdp, vnc, ssh, tcp:<port>, or udp:<port>)")
            }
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
            Self::Port(p) | Self::UdpPort(p) => *p,
        }
    }

    /// TCP 스트림으로 열 수 있는 서비스인지.
    pub const fn has_tcp(&self) -> bool {
        !matches!(self, Self::UdpPort(_))
    }

    /// UDP 흐름(데이터그램 중계)으로 열 때 대상 PC에서 붙을 포트. UDP를 쓰지 않는 서비스는 `None`.
    ///
    /// RDP는 TCP와 같은 포트의 UDP로 화면 · 입력을 옮겨 간다(손실 허용 전송). 화면 공유의 고성능 모드도 UDP를 쓴다.
    pub const fn udp_port(&self) -> Option<u16> {
        match self {
            Self::Rdp => Some(3389),
            Self::Vnc => Some(5900),
            Self::UdpPort(p) => Some(*p),
            Self::Ssh | Self::Port(_) => None,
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
            Self::Ssh | Self::Port(_) | Self::UdpPort(_) => None,
        }
    }

    /// 흐름 성격의 기본값.
    pub const fn nature(&self) -> Nature {
        match self {
            Self::Rdp | Self::Vnc | Self::Ssh | Self::UdpPort(_) => Nature::Interactive,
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
            Self::UdpPort(p) => write!(f, "udp:{p}"),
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
                let (port, udp) = match (s.strip_prefix("tcp:"), s.strip_prefix("udp:")) {
                    (Some(port), _) => (port, false),
                    (_, Some(port)) => (port, true),
                    _ => return Err(ServiceError::Unknown),
                };
                // 앞자리 0 · 부호 · 공백을 받지 않는다 — 같은 서비스의 이름은 하나뿐이어야 한다.
                if port.is_empty()
                    || port.starts_with('0')
                    || !port.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(ServiceError::BadPort);
                }
                match port.parse::<u16>() {
                    Ok(p) if p != 0 && udp => Ok(Self::UdpPort(p)),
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
            Service::UdpPort(3389),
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

    #[test]
    fn udp_table() {
        assert_eq!("udp:3389".parse(), Ok(Service::UdpPort(3389)));
        assert_eq!("udp:0".parse::<Service>(), Err(ServiceError::BadPort));
        assert_eq!("udp:".parse::<Service>(), Err(ServiceError::BadPort));
        assert_eq!(Service::Rdp.udp_port(), Some(3389));
        assert_eq!(Service::Vnc.udp_port(), Some(5900));
        assert_eq!(Service::UdpPort(7000).udp_port(), Some(7000));
        assert_eq!(Service::Ssh.udp_port(), None);
        assert_eq!(Service::Port(7000).udp_port(), None);
        assert!(Service::Rdp.has_tcp() && Service::Port(1).has_tcp());
        assert!(!Service::UdpPort(1).has_tcp());
        assert_eq!(Service::UdpPort(7000).default_local_port(), None);
        // tcp:7000과 udp:7000은 다른 서비스다 — 하나를 허용해도 다른 하나는 열리지 않는다.
        assert_ne!(Service::Port(7000), Service::UdpPort(7000));
    }
}
