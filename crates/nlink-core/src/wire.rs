//! 터널 요청 · 응답 형식 — 스트림 첫머리에 주고받는 작은 머리말.
//!
//! ```text
//! 요청:  'N' 'L' | 판(1) | 종류(1) | 이름 길이(1) | 서비스 이름(ASCII · 1~32)
//! 응답:  'N' 'L' | 판(1) | 결과(1)
//! ```
//! 머리말 뒤로는 원격 프로그램의 바이트가 그대로 흐른다. 주 판이 다르면 연결 협상 이름(ALPN)부터 달라
//! 여기까지 오지 않는다 — 이 판 바이트는 같은 주 판 안의 구분용이다.

use core::fmt;

use crate::service::{Service, MAX_SERVICE_NAME};

/// 연결 협상 이름(ALPN) — 주 판을 담는다.
pub const ALPN: &[u8] = b"nexa-link/1";
/// 머리말 판.
pub const VERSION: u8 = 1;
const MAGIC: [u8; 2] = *b"NL";
/// 요청 머리말의 최대 길이.
pub const MAX_REQUEST_LEN: usize = 5 + MAX_SERVICE_NAME;
/// 응답 머리말의 길이.
pub const RESPONSE_LEN: usize = 4;

/// 흐름의 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// TCP 스트림(신뢰 · 순서).
    Stream,
    /// UDP 흐름(데이터그램 · 밀리면 최신 우선).
    Datagram,
    /// 되걸기 청 — 서비스를 여는 요청이 아니다. 접속 측이 "직접 경로가 열리지 않으니 그쪽에서 내게
    /// 걸어 달라"고 청한다([`Request::dial_back`]). 받은 쪽이 들어주면 응답 `Ok` 뒤에 [`DIAL_BACK_ID_LEN`]
    /// 바이트(되거는 끝점의 일회용 기기 ID)를 붙여 보내고, 그 ID로 접속 측에 연결을 건다.
    DialBack,
}

/// 되걸기 응답 `Ok` 뒤에 붙는 일회용 기기 ID의 길이.
pub const DIAL_BACK_ID_LEN: usize = 32;

/// 데이터그램 흐름 번호의 길이(바이트 · 큰 끝 먼저).
///
/// `Kind::Datagram` 요청은 머리말 바로 뒤에 흐름 번호를 붙여 보낸다. 그 뒤로 이 연결의 데이터그램은
/// 모두 `흐름 번호 ‖ 내용` 모양이다. 요청을 보낸 스트림이 열려 있는 동안만 그 흐름이 살아 있다.
pub const FLOW_ID_LEN: usize = 4;

/// 데이터그램 하나를 만든다 — `흐름 번호 ‖ 내용`.
pub fn datagram_frame(flow: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(FLOW_ID_LEN + payload.len());
    out.extend_from_slice(&flow.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// 데이터그램에서 흐름 번호와 내용을 나눈다. 흐름 번호보다 짧으면 `None`.
pub fn split_datagram(frame: &[u8]) -> Option<(u32, &[u8])> {
    let (head, payload) = frame.split_first_chunk::<FLOW_ID_LEN>()?;
    Some((u32::from_be_bytes(*head), payload))
}

/// 터널 요청.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    /// 흐름의 종류.
    pub kind: Kind,
    /// 열려는 서비스.
    pub service: Service,
}

/// 응답 결과.
///
/// 거절 사유는 뭉뚱그린다 — 허용 목록에 없는 기기에게 "기기는 모르지만 서비스는 있다" 같은 단서를 주지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// 열렸다. 이제 바이트가 흐른다.
    Ok,
    /// 허용하지 않는다(기기 또는 서비스).
    Denied,
    /// 대상 서비스에 붙지 못했다(꺼져 있음).
    Unavailable,
    /// 요청을 읽지 못했다.
    BadRequest,
    /// 이 종류의 흐름을 지원하지 않는다.
    Unsupported,
}

/// 머리말을 읽지 못한 이유.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireError {
    /// 머리 두 글자가 다르다.
    BadMagic,
    /// 모르는 판.
    BadVersion(u8),
    /// 모르는 종류 · 결과 값.
    BadCode(u8),
    /// 이름 길이가 0이거나 상한을 넘는다.
    BadLength,
    /// 서비스 이름을 읽지 못했다.
    BadService,
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => f.write_str("not a nexa-link stream"),
            Self::BadVersion(v) => write!(f, "unsupported header version {v}"),
            Self::BadCode(c) => write!(f, "unknown code {c}"),
            Self::BadLength => f.write_str("bad service name length"),
            Self::BadService => f.write_str("bad service name"),
        }
    }
}

impl std::error::Error for WireError {}

impl Request {
    /// 되걸기 청. 요청 형식에 서비스 이름 자리가 있어 `ssh`를 채워 보낸다 — 받는 쪽은 그 값을 쓰지 않는다
    /// (자리만 채운다 · 옛 판은 종류 3을 몰라 "요청을 읽지 못했다"로 답하고, 접속 측은 그것을 "되걸기 없음"으로 읽는다).
    pub const fn dial_back() -> Self {
        Self {
            kind: Kind::DialBack,
            service: Service::Ssh,
        }
    }

    /// 바이트로 쓴다.
    pub fn encode(&self) -> Vec<u8> {
        let name = self.service.to_string();
        let mut out = Vec::with_capacity(5 + name.len());
        out.extend_from_slice(&MAGIC);
        out.push(VERSION);
        out.push(match self.kind {
            Kind::Stream => 1,
            Kind::Datagram => 2,
            Kind::DialBack => 3,
        });
        // 서비스 이름은 MAX_SERVICE_NAME(32) 이하다(service 시험이 고정).
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out
    }

    /// 바이트에서 읽는다. 아직 다 오지 않았으면 `Ok(None)`, 읽었으면 요청과 쓴 길이.
    /// 잘못된 머리말은 더 읽지 않고 곧바로 오류다(상한 `MAX_REQUEST_LEN`을 넘겨 기다리지 않는다).
    pub fn decode(buf: &[u8]) -> Result<Option<(Self, usize)>, WireError> {
        check_prefix(buf)?;
        if buf.len() < 5 {
            return Ok(None);
        }
        let kind = match buf[3] {
            1 => Kind::Stream,
            2 => Kind::Datagram,
            3 => Kind::DialBack,
            other => return Err(WireError::BadCode(other)),
        };
        let len = usize::from(buf[4]);
        if len == 0 || len > MAX_SERVICE_NAME {
            return Err(WireError::BadLength);
        }
        let Some(name) = buf.get(5..5 + len) else {
            return Ok(None);
        };
        let service = core::str::from_utf8(name)
            .ok()
            .and_then(|s| s.parse::<Service>().ok())
            .ok_or(WireError::BadService)?;
        Ok(Some((Self { kind, service }, 5 + len)))
    }
}

impl Reply {
    /// 바이트로 쓴다.
    pub fn encode(&self) -> [u8; RESPONSE_LEN] {
        let code = match self {
            Self::Ok => 0,
            Self::Denied => 1,
            Self::Unavailable => 2,
            Self::BadRequest => 3,
            Self::Unsupported => 4,
        };
        [MAGIC[0], MAGIC[1], VERSION, code]
    }

    /// 바이트에서 읽는다. 아직 다 오지 않았으면 `Ok(None)`.
    pub fn decode(buf: &[u8]) -> Result<Option<Self>, WireError> {
        check_prefix(buf)?;
        if buf.len() < RESPONSE_LEN {
            return Ok(None);
        }
        Ok(Some(match buf[3] {
            0 => Self::Ok,
            1 => Self::Denied,
            2 => Self::Unavailable,
            3 => Self::BadRequest,
            4 => Self::Unsupported,
            other => return Err(WireError::BadCode(other)),
        }))
    }
}

/// 온 만큼만 머리 글자와 판을 확인한다(틀린 것은 한 바이트라도 일찍 거른다).
fn check_prefix(buf: &[u8]) -> Result<(), WireError> {
    for (i, want) in MAGIC.iter().enumerate() {
        match buf.get(i) {
            Some(b) if b != want => return Err(WireError::BadMagic),
            _ => {}
        }
    }
    match buf.get(2) {
        Some(&v) if v != VERSION => Err(WireError::BadVersion(v)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_bytes() {
        // 형식 고정용 — 이 바이트가 바뀌면 서로 다른 판의 에이전트가 말을 못 한다.
        let req = Request {
            kind: Kind::Stream,
            service: Service::Ssh,
        };
        assert_eq!(req.encode(), b"NL\x01\x01\x03ssh");
        let req = Request {
            kind: Kind::Datagram,
            service: Service::Port(3389),
        };
        assert_eq!(req.encode(), b"NL\x01\x02\x08tcp:3389");
        assert_eq!(Request::dial_back().encode(), b"NL\x01\x03\x03ssh");
        assert_eq!(
            Request::decode(b"NL\x01\x03\x03ssh"),
            Ok(Some((Request::dial_back(), 8)))
        );
        assert_eq!(Reply::Ok.encode(), *b"NL\x01\x00");
        assert_eq!(Reply::Denied.encode(), *b"NL\x01\x01");
        assert_eq!(ALPN, b"nexa-link/1");
    }

    #[test]
    fn request_round_trips_and_reports_consumed_length() {
        for kind in [Kind::Stream, Kind::Datagram] {
            for service in [
                Service::Rdp,
                Service::Vnc,
                Service::Ssh,
                Service::Port(65535),
            ] {
                let req = Request { kind, service };
                let mut bytes = req.encode();
                assert!(bytes.len() <= MAX_REQUEST_LEN);
                let n = bytes.len();
                bytes.extend_from_slice(b"payload-after-header");
                assert_eq!(Request::decode(&bytes), Ok(Some((req, n))));
            }
        }
    }

    #[test]
    fn partial_input_asks_for_more() {
        let bytes = Request {
            kind: Kind::Stream,
            service: Service::Rdp,
        }
        .encode();
        for cut in 0..bytes.len() {
            assert_eq!(Request::decode(&bytes[..cut]), Ok(None), "cut {cut}");
        }
        let reply = Reply::Ok.encode();
        for cut in 0..reply.len() {
            assert_eq!(Reply::decode(&reply[..cut]), Ok(None), "cut {cut}");
        }
    }

    #[test]
    fn reply_round_trips() {
        for r in [
            Reply::Ok,
            Reply::Denied,
            Reply::Unavailable,
            Reply::BadRequest,
            Reply::Unsupported,
        ] {
            assert_eq!(Reply::decode(&r.encode()), Ok(Some(r)));
        }
        assert_eq!(Reply::decode(b"NL\x01\x09"), Err(WireError::BadCode(9)));
    }

    #[test]
    fn bad_input_fails_early() {
        assert_eq!(Request::decode(b"X"), Err(WireError::BadMagic));
        assert_eq!(Request::decode(b"NX"), Err(WireError::BadMagic));
        assert_eq!(Request::decode(b"NL\x02"), Err(WireError::BadVersion(2)));
        assert_eq!(
            Request::decode(b"NL\x01\x07\x03ssh"),
            Err(WireError::BadCode(7))
        );
        assert_eq!(
            Request::decode(b"NL\x01\x01\x00"),
            Err(WireError::BadLength)
        );
        assert_eq!(
            Request::decode(b"NL\x01\x01\x21"),
            Err(WireError::BadLength)
        );
        assert_eq!(
            Request::decode(b"NL\x01\x01\x03xyz"),
            Err(WireError::BadService)
        );
        assert_eq!(
            Request::decode(b"NL\x01\x01\x02\xff\xfe"),
            Err(WireError::BadService)
        );
        // SSH 클라이언트가 실수로 붙은 경우 같은 다른 프로토콜도 첫 바이트에서 걸러진다.
        assert_eq!(
            Request::decode(b"SSH-2.0-OpenSSH"),
            Err(WireError::BadMagic)
        );
    }

    #[test]
    fn datagram_frames() {
        let frame = datagram_frame(0x0102_0304, b"abc");
        assert_eq!(frame, [1, 2, 3, 4, b'a', b'b', b'c']);
        assert_eq!(split_datagram(&frame), Some((0x0102_0304, &b"abc"[..])));
        assert_eq!(split_datagram(&datagram_frame(7, b"")), Some((7, &b""[..])));
        assert_eq!(split_datagram(&[1, 2, 3]), None);
    }
}
