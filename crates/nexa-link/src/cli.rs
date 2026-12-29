//! 명령줄 읽기 — 순수 함수(입출력 없음).

use std::net::SocketAddr;

use nlink_core::acl::AccessList;
use nlink_core::alias::PeerRef;
use nlink_core::service::Service;

/// 사용법(영어 — 프로그램 안에 박히는 글).
pub(crate) const USAGE: &str = "\
Usage:
  nexa-link id
  nexa-link config [--set <key>=<value>]
      (prints the settings in effect; --set changes one in the settings file, e.g. --set net.public_relay=on.
       A running 'expose' reads the file when it starts: stop and start it to apply.)
  nexa-link allow <peer-id> <service>[,<service>...] [--for <time>]
      (--for 30m, 2h, 7d ...: the permission expires after that time; open sessions are cut then)
  nexa-link revoke <peer-id> [<service>[,<service>...]]
  nexa-link allowed
  nexa-link alias <name> <peer-id>
      (names a device on this PC, so that a <peer-id> in these commands can be typed as that
       name (not in 'expose --allow');
       the name stays on this PC, and the whole device ID is what is sent, stored and compared.
       Without a name, the first characters of the ID (6 or more) work for a device this PC
       already knows: one in the allow list, a link, or a named one)
  nexa-link unalias <name>
  nexa-link aliases
  nexa-link expose [--background] [--allow <peer-id>=<service>[,<service>...]]...
      (--background starts it without a console window and returns once it answers;
       it keeps running after this terminal is closed. See 'status' and 'stop'.)
    nexa-link connect <peer-id> <service> [--port <local-port>] [--addr <ip:port>]...
      (with the rdp service, --rdp-file <path> also writes a .rdp file that opens the tunnel's local port)
  nexa-link proxy <peer-id> <service> [--addr <ip:port>]...
      (carries the service over stdin/stdout, e.g. ssh -o ProxyCommand='nexa-link proxy <peer-id> ssh')
  nexa-link ssh-config <peer-id> [<service>] [--name <alias>] [--addr <ip:port>]...
            (prints a block for ~/.ssh/config; it does not edit the file; <service> defaults to ssh,
       use tcp:<port> when the peer's SSH server listens on another port)
    nexa-link verify <peer-id>
      (prints a safety number; if both sides read the same number, the device IDs were not swapped on the way)
  nexa-link link <peer-id> <service> [--port <local-port>] [--addr <ip:port>]...
      (asks the running 'expose' of this home to bring the peer's service to a local port and keep it
       connected; unlike 'connect' it needs no second program and shares the relay seat)
  nexa-link unlink <peer-id> [<service>]
  nexa-link open <peer-id> <service>
      (opens a link in this OS's remote program: Remote Desktop on Windows, the Windows App or
       Screen Sharing on macOS; for other pairs it prints what to run by hand)
  nexa-link status
      (asks the running 'expose' of this home: device ID, uptime, open sessions, links)
  nexa-link stop
      (asks the running 'expose' of this home to shut down cleanly; prints 'stopped' once it is gone)
  nexa-link doctor
      (checks this device's side of the network: addresses, relay; says what is wrong and which setting to try)
  nexa-link relay-id [<peer-id>]
      (prints a device ID in the form a relay server's allow list takes; this device when omitted)
  nexa-link autostart [--system] [--program <path>]
      (prints how to start 'expose' when you log in on this OS; it does not install anything)
  nexa-link autostart --enable | --disable | --state
      (--enable makes 'expose' start when you log in, from the next login on, for your account only;
       --disable undoes it; --state prints on or off. Nothing is started or stopped now.)
  nexa-link autostart --system --enable | --disable | --state
      (the system service, which starts at boot before anyone logs in; needs an administrator
       (sudo, or an elevated Command Prompt). --enable registers and starts it, --disable stops and
       removes it and keeps its settings folder, --state prints on or off; --state needs no
       administrator, except that on Windows an ordinary user may not be able to tell.)

Common options:
  --home <dir>       settings folder (default: NLINK_HOME, then a 'nexa-link-data' folder beside
                     this program if there is one (portable use), then the per-user settings folder)
                     holds identity.key and settings.conf (see 'nexa-link config' for keys)
  --system           use the device-wide settings folder of the system service instead
                     (run as administrator/root; not together with --home)
  --bind <ip:port>   local UDP address for the tunnel endpoint (repeatable)
  --relay <url>      rendezvous relay used to find the peer (repeatable; never carries session data)
  -V, --version      print version

Services: rdp, vnc, ssh, tcp:<port>, udp:<port>  (rdp and vnc also carry their UDP side when possible)
";

/// 어느 명령에나 붙는 옵션.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Common {
    pub(crate) home: Option<String>,
    /// 기기 공용 설정 폴더를 쓴다(시스템 서비스의 홈).
    pub(crate) system: bool,
    pub(crate) bind: Vec<SocketAddr>,
    pub(crate) relay: Vec<String>,
}

/// `autostart`가 로그인 항목에 할 일.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Login {
    Enable,
    Disable,
    State,
}

/// 읽어 낸 명령.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Version,
    Smoke,
    Id(Common),
    Config(Common),
    /// 설정 파일의 키 하나를 바꾼다(`config --set`).
    ConfigSet {
        common: Common,
        key: String,
        value: String,
    },
    /// 로그인 때(`--system`이면 부팅 때) `expose`를 띄우는 정의를 출력한다.
    Autostart {
        common: Common,
        /// 정의에 적을 프로그램 경로(없으면 지금 도는 이 프로그램). 설치본을 만들 때 쓴다 —
        /// 빌드 폴더의 프로그램으로 "설치될 자리"의 정의를 낸다.
        program: Option<String>,
        /// 출력하지 않고 로그인 항목을 등록 · 해제 · 확인한다(이 사용자 것만).
        login: Option<Login>,
    },
    /// 허용 목록 파일에 더한다.
    Allow {
        common: Common,
        peer: PeerRef,
        services: Vec<Service>,
        /// 지금부터 이 초만큼만 허용한다(`--for`). 없으면 기한 없음.
        for_secs: Option<u64>,
    },
    /// 허용 목록 파일에서 뺀다. `services`가 비면 그 기기를 통째로.
    Revoke {
        common: Common,
        peer: PeerRef,
        services: Vec<Service>,
    },
    /// 허용 목록 파일을 보여 준다.
    Allowed(Common),
    /// 기기에 이 PC에서만 쓰는 이름을 붙인다.
    Alias {
        common: Common,
        name: String,
        peer: PeerRef,
    },
    /// 이름을 뗀다.
    Unalias {
        common: Common,
        name: String,
    },
    /// 붙인 이름과, 이름 없이 앞부분으로 칠 수 있는 기기를 보여 준다.
    Aliases(Common),
    /// 떠 있는 `expose`에게 나가는 접속을 맡긴다.
    Link {
        common: Common,
        peer: PeerRef,
        service: Service,
        port: Option<u16>,
        addrs: Vec<SocketAddr>,
    },
    /// 맡긴 접속을 거둔다(`service`가 없으면 그 기기로 가는 것 모두).
    Unlink {
        common: Common,
        peer: PeerRef,
        service: Option<Service>,
    },
    /// 맡긴 접속을 OS의 기본 원격 프로그램으로 연다.
    Open {
        common: Common,
        peer: PeerRef,
        service: Service,
    },
    /// 떠 있는 `expose`의 상태를 보여 준다.
    Status(Common),
    Stop(Common),
    /// 이 기기 쪽 망 상태를 점검한다.
    Doctor(Common),
    /// 상대 기기와의 안전번호를 출력한다.
    Verify {
        common: Common,
        peer: PeerRef,
    },
    /// 기기 ID를 릴레이 서버 설정이 받는 표기로 출력한다(`peer`가 없으면 이 기기).
    RelayId {
        common: Common,
        peer: Option<PeerRef>,
    },
    Expose {
        common: Common,
        allow: AccessList,
        /// 뒤에서 돌게 다시 띄우고 곧 끝난다(`--background`).
        background: bool,
    },
    Connect {
        common: Common,
        peer: PeerRef,
        service: Service,
        port: Option<u16>,
        addrs: Vec<SocketAddr>,
        /// 접속 정보를 적어 둘 `.rdp` 파일(서비스가 rdp일 때만).
        rdp_file: Option<std::path::PathBuf>,
    },
    /// ssh 설정 블록을 출력한다.
    SshConfig {
        common: Common,
        peer: PeerRef,
        service: Service,
        name: Option<String>,
        addrs: Vec<SocketAddr>,
    },
    Proxy {
        common: Common,
        peer: PeerRef,
        service: Service,
        addrs: Vec<SocketAddr>,
    },
}

/// 가장 긴 허용 기간(10년) — 그보다 길면 기한 없는 허용을 쓰라는 뜻이다.
const MAX_FOR_SECS: u64 = 10 * 365 * 86_400;

/// `--for` 값: `<수><단위>` · 단위는 `s` · `m` · `h` · `d` · 1초 이상 10년 이하.
fn duration_secs(text: &str) -> Option<u64> {
    let unit = match text.as_bytes().last()? {
        b's' => 1,
        b'm' => 60,
        b'h' => 3600,
        b'd' => 86_400,
        _ => return None,
    };
    let digits = &text[..text.len() - 1];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let secs = digits.parse::<u64>().ok()?.checked_mul(unit)?;
    (1..=MAX_FOR_SECS).contains(&secs).then_some(secs)
}

fn value<'a>(flag: &str, it: &mut impl Iterator<Item = &'a str>) -> Result<&'a str, String> {
    it.next().ok_or_else(|| format!("{flag} needs a value"))
}

/// 인자 목록(프로그램 이름 제외)을 명령으로 읽는다. 오류 글은 영어.
pub(crate) fn parse(args: &[&str]) -> Result<Command, String> {
    let mut common = Common::default();
    let mut allow_lines = String::new();
    let mut port = None;
    let mut program = None;
    let mut set = None;
    let mut login = None;
    let mut addrs = Vec::new();
    let mut name = None;
    let mut rdp_file = None;
    let mut for_secs = None;
    let mut background = false;
    let mut words = Vec::new();
    let mut it = args.iter().copied();
    while let Some(arg) = it.next() {
        match arg {
            "-V" | "--version" => return Ok(Command::Version),
            "--smoke" => return Ok(Command::Smoke),
            "--home" => common.home = Some(value(arg, &mut it)?.to_owned()),
            "--system" => common.system = true,
            "--bind" => {
                let v = value(arg, &mut it)?;
                common.bind.push(
                    v.parse()
                        .map_err(|_| format!("--bind: not an ip:port: {v}"))?,
                );
            }
            "--relay" => common.relay.push(value(arg, &mut it)?.to_owned()),
            "--allow" => {
                let v = value(arg, &mut it)?;
                let (id, services) = v
                    .split_once('=')
                    .ok_or("--allow needs <peer-id>=<service>[,...]")?;
                allow_lines.push_str(&format!("allow {id} {services}\n"));
            }
            "--program" => program = Some(value(arg, &mut it)?.to_owned()),
            "--set" => {
                let pair = value(arg, &mut it)?;
                let (key, val) = pair.split_once('=').ok_or_else(|| {
                    // 값을 다른 글자로 붙여 쓴 경우(`key:value`) 그 값이 비밀일 수 있다 — 키 부분만 찍는다.
                    let key = nlink_agent::settings::key_part(pair);
                    format!("--set {key}: write it as <key>=<value>")
                })?;
                if set.is_some() {
                    return Err("--set takes one setting at a time".to_owned());
                }
                set = Some((key.trim().to_owned(), val.to_owned()));
            }
            "--enable" | "--disable" | "--state" => {
                if login.is_some() {
                    return Err("use only one of --enable, --disable and --state".to_owned());
                }
                login = Some(match arg {
                    "--enable" => Login::Enable,
                    "--disable" => Login::Disable,
                    _ => Login::State,
                });
            }
            "--background" => background = true,
            "--port" => {
                let v = value(arg, &mut it)?;
                port = Some(
                    v.parse()
                        .map_err(|_| format!("--port: not a port number: {v}"))?,
                );
            }
            "--for" => {
                let v = value(arg, &mut it)?;
                for_secs = Some(duration_secs(v).ok_or_else(|| {
                    format!("--for: not a duration: {v} (use a number and s, m, h or d, like 30m or 2h)")
                })?);
            }
            "--name" => name = Some(value(arg, &mut it)?.to_owned()),
            "--rdp-file" => rdp_file = Some(std::path::PathBuf::from(value(arg, &mut it)?)),
            "--addr" => {
                let v = value(arg, &mut it)?;
                addrs.push(
                    v.parse()
                        .map_err(|_| format!("--addr: not an ip:port: {v}"))?,
                );
            }
            _ if arg.starts_with('-') => return Err(format!("unknown option: {arg}")),
            _ => words.push(arg),
        }
    }
    let only_for = |cmd: &str, what: &str, used: bool| {
        if used {
            Err(format!("{what} is not an option of '{cmd}'"))
        } else {
            Ok(())
        }
    };
    if background && words.first() != Some(&"expose") {
        return Err("--background is an option of 'expose' only".to_owned());
    }
    if program.is_some() && words.first() != Some(&"autostart") {
        return Err("--program is an option of 'autostart' only".to_owned());
    }
    if set.is_some() && words.first() != Some(&"config") {
        return Err("--set is an option of 'config' only".to_owned());
    }
    if set.is_some() && (!common.bind.is_empty() || !common.relay.is_empty()) {
        // 섞어 주면 무엇이 파일에 적히는지 헷갈린다 — `--set net.bind=…`처럼 키로 준다.
        return Err(
            "with --set, give --bind and --relay as settings (net.bind, net.relay)".to_owned(),
        );
    }
    if login.is_some() && words.first() != Some(&"autostart") {
        return Err("--enable, --disable and --state are options of 'autostart' only".to_owned());
    }
    if common.system && common.home.is_some() {
        return Err("--system and --home cannot be used together".to_owned());
    }
    if for_secs.is_some() && words.first() != Some(&"allow") {
        return Err("--for is an option of 'allow' only".to_owned());
    }
    // 명령 고유 옵션을 하나도 받지 않는 명령용.
    let no_extra = |cmd: &str| {
        only_for(cmd, "--allow", !allow_lines.is_empty())?;
        only_for(cmd, "--port", port.is_some())?;
        only_for(cmd, "--addr", !addrs.is_empty())
    };
    if name.is_some() && words.first() != Some(&"ssh-config") {
        return Err("--name is only an option of 'ssh-config'".to_owned());
    }
    if rdp_file.is_some() && !matches!(words.as_slice(), ["connect", _, "rdp"]) {
        return Err("--rdp-file is only an option of 'connect <peer-id> rdp'".to_owned());
    }
    match words.as_slice() {
        ["id"] => {
            only_for("id", "--allow", !allow_lines.is_empty())?;
            only_for("id", "--port", port.is_some())?;
            only_for("id", "--addr", !addrs.is_empty())?;
            Ok(Command::Id(common))
        }
        ["autostart"] => {
            no_extra("autostart")?;
            Ok(Command::Autostart {
                common,
                program,
                login,
            })
        }
        ["config"] => {
            only_for("config", "--allow", !allow_lines.is_empty())?;
            only_for("config", "--port", port.is_some())?;
            only_for("config", "--addr", !addrs.is_empty())?;
            Ok(match set {
                Some((key, value)) => Command::ConfigSet { common, key, value },
                None => Command::Config(common),
            })
        }
        ["allow", peer, services] | ["revoke", peer, services] => {
            no_extra(words[0])?;
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            let services = services
                .split(',')
                .map(|name| {
                    name.trim()
                        .parse()
                        .map_err(|e| format!("service '{name}': {e}"))
                })
                .collect::<Result<Vec<Service>, String>>()?;
            Ok(if words[0] == "allow" {
                Command::Allow {
                    common,
                    peer,
                    services,
                    for_secs,
                }
            } else {
                Command::Revoke {
                    common,
                    peer,
                    services,
                }
            })
        }
        ["revoke", peer] => {
            no_extra("revoke")?;
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            Ok(Command::Revoke {
                common,
                peer,
                services: Vec::new(),
            })
        }
        ["verify", peer] => {
            no_extra("verify")?;
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            Ok(Command::Verify { common, peer })
        }
        ["status"] => {
            no_extra("status")?;
            Ok(Command::Status(common))
        }
        ["stop"] => {
            no_extra("stop")?;
            Ok(Command::Stop(common))
        }
        ["doctor"] => {
            no_extra("doctor")?;
            Ok(Command::Doctor(common))
        }
        ["relay-id"] => {
            no_extra("relay-id")?;
            Ok(Command::RelayId { common, peer: None })
        }
        ["relay-id", peer] => {
            no_extra("relay-id")?;
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            Ok(Command::RelayId {
                common,
                peer: Some(peer),
            })
        }
        ["allowed"] => {
            no_extra("allowed")?;
            Ok(Command::Allowed(common))
        }
        ["alias", name, peer] => {
            no_extra("alias")?;
            let name = name.to_ascii_lowercase();
            nlink_core::alias::check_name(&name).map_err(|e| format!("name: {e}"))?;
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            Ok(Command::Alias { common, name, peer })
        }
        ["unalias", name] => {
            no_extra("unalias")?;
            Ok(Command::Unalias {
                common,
                name: name.to_ascii_lowercase(),
            })
        }
        ["aliases"] => {
            no_extra("aliases")?;
            Ok(Command::Aliases(common))
        }
        ["link", peer, service] => {
            only_for("link", "--allow", !allow_lines.is_empty())?;
            if addrs.len() > nlink_core::control::MAX_LINK_ADDRS {
                return Err(format!(
                    "link takes at most {} --addr",
                    nlink_core::control::MAX_LINK_ADDRS
                ));
            }
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            let service = service.parse().map_err(|e| format!("service: {e}"))?;
            Ok(Command::Link {
                common,
                peer,
                service,
                port,
                addrs,
            })
        }
        ["unlink", peer] | ["unlink", peer, _] => {
            no_extra("unlink")?;
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            let service = match words.get(2) {
                Some(service) => Some(service.parse().map_err(|e| format!("service: {e}"))?),
                None => None,
            };
            Ok(Command::Unlink {
                common,
                peer,
                service,
            })
        }
        ["open", peer, service] => {
            no_extra("open")?;
            Ok(Command::Open {
                common,
                peer: peer.parse().map_err(|e| format!("peer id: {e}"))?,
                service: service.parse().map_err(|e| format!("service: {e}"))?,
            })
        }
        ["expose"] => {
            only_for("expose", "--port", port.is_some())?;
            only_for("expose", "--addr", !addrs.is_empty())?;
            let allow = AccessList::parse(&allow_lines).map_err(|e| format!("--allow: {e}"))?;
            Ok(Command::Expose {
                common,
                allow,
                background,
            })
        }
        ["connect", peer, service] => {
            only_for("connect", "--allow", !allow_lines.is_empty())?;
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            let service = service.parse().map_err(|e| format!("service: {e}"))?;
            Ok(Command::Connect {
                common,
                peer,
                service,
                port,
                addrs,
                rdp_file,
            })
        }
        ["proxy", peer, service] => {
            only_for("proxy", "--allow", !allow_lines.is_empty())?;
            only_for("proxy", "--port", port.is_some())?;
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            let service = service.parse().map_err(|e| format!("service: {e}"))?;
            Ok(Command::Proxy {
                common,
                peer,
                service,
                addrs,
            })
        }
        ["ssh-config", peer] | ["ssh-config", peer, _] => {
            only_for("ssh-config", "--allow", !allow_lines.is_empty())?;
            only_for("ssh-config", "--port", port.is_some())?;
            let peer = peer.parse().map_err(|e| format!("peer id: {e}"))?;
            let service = match words.get(2) {
                Some(name) => name.parse().map_err(|e| format!("service: {e}"))?,
                None => Service::Ssh,
            };
            Ok(Command::SshConfig {
                common,
                peer,
                service,
                name,
                addrs,
            })
        }
        [] => Err("missing command".to_owned()),
        [cmd, ..]
            if !matches!(
                *cmd,
                "id" | "config"
                    | "autostart"
                    | "relay-id"
                    | "doctor"
                    | "status"
                    | "stop"
                    | "verify"
                    | "allow"
                    | "revoke"
                    | "allowed"
                    | "link"
                    | "unlink"
                    | "open"
                    | "expose"
                    | "connect"
                    | "proxy"
                    | "ssh-config"
            ) =>
        {
            Err(format!("unknown command: {cmd}"))
        }
        _ => Err("wrong number of arguments".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nlink_core::acl::Decision;
    use nlink_core::id::PeerId;

    fn id_text(b: u8) -> String {
        PeerId::from_bytes([b; 32]).to_string()
    }

    #[test]
    fn rdp_file_belongs_to_connect_rdp_only() {
        let id = PeerId::from_bytes([7; 32]).to_string();
        let got = parse(&["connect", &id, "rdp", "--rdp-file", "office.rdp"]);
        let Ok(Command::Connect { rdp_file, .. }) = got else {
            panic!("{got:?}")
        };
        assert_eq!(
            rdp_file.as_deref(),
            Some(std::path::Path::new("office.rdp"))
        );
        for args in [
            &["connect", &id, "vnc", "--rdp-file", "x.rdp"][..],
            &["connect", &id, "tcp:3389", "--rdp-file", "x.rdp"],
            &["proxy", &id, "rdp", "--rdp-file", "x.rdp"],
            &["expose", "--rdp-file", "x.rdp"],
        ] {
            let err = parse(args).expect_err("must be refused");
            assert!(
                err.contains("--rdp-file is only an option"),
                "{args:?}: {err}"
            );
        }
        assert!(parse(&["connect", &id, "rdp", "--rdp-file"]).is_err());
    }

    #[test]
    fn version_and_smoke() {
        assert_eq!(parse(&["--version"]), Ok(Command::Version));
        assert_eq!(parse(&["-V"]), Ok(Command::Version));
        assert_eq!(parse(&["--smoke"]), Ok(Command::Smoke));
    }

    #[test]
    fn id_with_home() {
        let want = Common {
            home: Some("/x".into()),
            ..Common::default()
        };
        assert_eq!(
            parse(&["id", "--home", "/x"]),
            Ok(Command::Id(want.clone()))
        );
        assert_eq!(parse(&["--home", "/x", "id"]), Ok(Command::Id(want)));
    }

    #[test]
    fn expose_collects_allow_entries() {
        let (a, b) = (id_text(1), id_text(2));
        let (ea, eb) = (format!("{a}=rdp,ssh"), format!("{b}=tcp:8080"));
        let got = parse(&[
            "expose",
            "--allow",
            &ea,
            "--allow",
            &eb,
            "--bind",
            "127.0.0.1:0",
        ]);
        let Ok(Command::Expose {
            common,
            allow,
            background: false,
        }) = got
        else {
            panic!("{got:?}")
        };
        assert_eq!(common.bind, vec!["127.0.0.1:0".parse().expect("addr")]);
        assert_eq!(
            allow.decide(&PeerId::from_bytes([1; 32]), Service::Ssh),
            Decision::Allow
        );
        assert_eq!(
            allow.decide(&PeerId::from_bytes([2; 32]), Service::Port(8080)),
            Decision::Allow
        );
        assert_eq!(
            allow.decide(&PeerId::from_bytes([2; 32]), Service::Rdp),
            Decision::DenyService
        );
    }

    #[test]
    fn expose_without_allow_admits_nobody() {
        let Ok(Command::Expose { allow, .. }) = parse(&["expose"]) else {
            panic!()
        };
        assert!(allow.is_empty());
    }

    #[test]
    fn connect_reads_peer_service_port_and_addrs() {
        let a = id_text(7);
        let got = parse(&[
            "connect",
            &a,
            "rdp",
            "--port",
            "0",
            "--addr",
            "127.0.0.1:4000",
            "--addr",
            "[::1]:4001",
        ]);
        let Ok(Command::Connect {
            peer: PeerRef::Id(peer),
            service,
            port,
            addrs,
            ..
        }) = got
        else {
            panic!("{got:?}")
        };
        assert_eq!(peer, PeerId::from_bytes([7; 32]));
        assert_eq!(service, Service::Rdp);
        assert_eq!(port, Some(0));
        assert_eq!(addrs.len(), 2);
    }

    #[test]
    fn proxy_reads_peer_service_and_addrs() {
        let a = id_text(7);
        let got = parse(&["proxy", &a, "ssh", "--addr", "127.0.0.1:4000"]);
        let Ok(Command::Proxy {
            peer: PeerRef::Id(peer),
            service,
            addrs,
            ..
        }) = got
        else {
            panic!("{got:?}")
        };
        assert_eq!(
            (peer, service, addrs.len()),
            (PeerId::from_bytes([7; 32]), Service::Ssh, 1)
        );
        assert!(parse(&["proxy", &a, "ssh", "--port", "22"]).is_err());
        assert!(parse(&["proxy", &a]).is_err());
    }

    #[test]
    fn background_is_an_option_of_expose_only() {
        assert!(matches!(
            parse(&["expose", "--background"]),
            Ok(Command::Expose {
                background: true,
                ..
            })
        ));
        assert!(matches!(
            parse(&["expose"]),
            Ok(Command::Expose {
                background: false,
                ..
            })
        ));
        assert!(parse(&["status", "--background"]).is_err());
        assert!(parse(&["connect", "x", "rdp", "--background"]).is_err());
    }

    #[test]
    fn link_and_unlink() {
        let peer = PeerId::from_bytes([7; 32]);
        let id = peer.to_string();
        assert_eq!(
            parse(&["link", &id, "rdp", "--port", "13400"]),
            Ok(Command::Link {
                common: Common::default(),
                peer: PeerRef::Id(peer),
                service: "rdp".parse().unwrap(),
                port: Some(13400),
                addrs: Vec::new(),
            })
        );
        assert_eq!(
            parse(&["unlink", &id]),
            Ok(Command::Unlink {
                common: Common::default(),
                peer: PeerRef::Id(peer),
                service: None,
            })
        );
        assert_eq!(
            parse(&["unlink", &id, "ssh"]),
            Ok(Command::Unlink {
                common: Common::default(),
                peer: PeerRef::Id(peer),
                service: Some("ssh".parse().unwrap()),
            })
        );
        assert_eq!(
            parse(&["open", &id, "vnc"]),
            Ok(Command::Open {
                common: Common::default(),
                peer: PeerRef::Id(peer),
                service: "vnc".parse().unwrap(),
            })
        );
        assert!(parse(&["open", &id]).is_err());
        assert!(parse(&["open", &id, "rdp", "--port", "1"]).is_err());
        assert!(parse(&["link", &id]).is_err());
        let four = ["--addr", "192.0.2.1:1"].repeat(4);
        assert!(parse(&[&["link", id.as_str(), "rdp"][..], &four[..]].concat()).is_err());
        assert!(parse(&["unlink", &id, "rdp", "--port", "1"]).is_err());
    }

    #[test]
    fn allow_revoke_allowed() {
        let a = id_text(5);
        let peer = PeerId::from_bytes([5; 32]);
        assert_eq!(
            parse(&["allow", &a, "rdp, tcp:8080"]),
            Ok(Command::Allow {
                common: Common::default(),
                peer: PeerRef::Id(peer),
                services: vec![Service::Rdp, Service::Port(8080)],
                for_secs: None,
            })
        );
        assert_eq!(
            parse(&["revoke", &a, "ssh"]),
            Ok(Command::Revoke {
                common: Common::default(),
                peer: PeerRef::Id(peer),
                services: vec![Service::Ssh]
            })
        );
        assert_eq!(
            parse(&["revoke", &a]),
            Ok(Command::Revoke {
                common: Common::default(),
                peer: PeerRef::Id(peer),
                services: Vec::new()
            })
        );
        assert_eq!(parse(&["allowed"]), Ok(Command::Allowed(Common::default())));
        assert!(parse(&["allow", &a]).is_err());
        assert!(parse(&["allow", &a, "rdp,telnet"]).is_err());
        assert!(parse(&["allow", &a, ""]).is_err());
        assert!(parse(&["allowed", "--port", "1"]).is_err());
    }

    #[test]
    fn ssh_config_reads_name_and_addrs() {
        let a = id_text(7);
        let got = parse(&[
            "ssh-config",
            &a,
            "--name",
            "office",
            "--addr",
            "127.0.0.1:4000",
        ]);
        let Ok(Command::SshConfig {
            peer: PeerRef::Id(peer),
            service,
            name,
            addrs,
            ..
        }) = got
        else {
            panic!("{got:?}")
        };
        assert_eq!(service, Service::Ssh);
        let other = parse(&["ssh-config", &a, "tcp:2222"]);
        assert!(
            matches!(
                other,
                Ok(Command::SshConfig {
                    service: Service::Port(2222),
                    ..
                })
            ),
            "{other:?}"
        );
        assert!(parse(&["ssh-config", &a, "telnet"]).is_err());
        assert_eq!(
            (peer, name.as_deref(), addrs.len()),
            (PeerId::from_bytes([7; 32]), Some("office"), 1)
        );
        assert!(parse(&["ssh-config"]).is_err());
        assert!(parse(&["id", "--name", "x"]).is_err());
    }
    #[test]
    fn system_flag_selects_the_device_wide_folder_and_excludes_home() {
        let want = Common {
            system: true,
            ..Common::default()
        };
        assert_eq!(
            parse(&["allowed", "--system"]),
            Ok(Command::Allowed(want.clone()))
        );
        assert_eq!(parse(&["--system", "id"]), Ok(Command::Id(want)));
        assert!(parse(&["id", "--system", "--home", "/x"]).is_err());
    }

    #[test]
    fn config_set_takes_one_pair_and_only_with_config() {
        assert!(matches!(
            parse(&["config", "--set", "net.public_relay=on", "--home", "h"]),
            Ok(Command::ConfigSet { key, value, .. }) if key == "net.public_relay" && value == "on"
        ));
        // 값은 비울 수 있다(기본으로 되돌린다) · `=`가 든 값은 첫 `=`에서만 나눈다.
        assert!(matches!(
            parse(&["config", "--set", "net.relay="]),
            Ok(Command::ConfigSet { value, .. }) if value.is_empty()
        ));
        assert!(matches!(
            parse(&["config", "--set", "audit.file=a=b"]),
            Ok(Command::ConfigSet { value, .. }) if value == "a=b"
        ));
        assert!(parse(&["config", "--set", "net.public_relay"]).is_err());
        let err = parse(&["config", "--set", "net.relay_token:s3cret"]).expect_err("no =");
        assert!(
            err.contains("net.relay_token") && !err.contains("s3cret"),
            "{err}"
        );
        assert!(parse(&["config", "--set", "a=1", "--set", "b=2"]).is_err());
        assert!(parse(&["status", "--set", "a=1"]).is_err());
        assert!(parse(&["config", "--set", "a=1", "--relay", "https://relay.example"]).is_err());
    }

    #[test]
    fn autostart_takes_only_common_options() {
        assert!(matches!(
            parse(&["autostart", "--home", "h"]),
            Ok(Command::Autostart { program: None, .. })
        ));
        assert!(matches!(
            parse(&["autostart", "--system", "--program", "/usr/bin/nexa-link"]),
            Ok(Command::Autostart { program: Some(p), .. }) if p == "/usr/bin/nexa-link"
        ));
        assert!(parse(&["id", "--program", "/x"]).is_err());
        assert!(parse(&["autostart", "rdp"]).is_err());
        assert!(parse(&["autostart", "--port", "1"]).is_err());
        assert!(matches!(
            parse(&["autostart", "--enable", "--home", "h"]),
            Ok(Command::Autostart {
                login: Some(Login::Enable),
                ..
            })
        ));
        assert!(matches!(
            parse(&["autostart", "--state"]),
            Ok(Command::Autostart {
                login: Some(Login::State),
                ..
            })
        ));
        assert!(parse(&["autostart", "--enable", "--disable"]).is_err());
        // 시스템 서비스도 같은 낱말로 등록 · 해제 · 확인한다(`--system`).
        assert!(matches!(
            parse(&["autostart", "--enable", "--system"]),
            Ok(Command::Autostart {
                common: Common { system: true, .. },
                login: Some(Login::Enable),
                ..
            })
        ));
        assert!(parse(&["status", "--state"]).is_err());
    }
    /// 기기를 가리키는 자리는 전체 ID · 이름 · ID 앞부분을 받는다(푸는 것은 홈 폴더를 아는 `run::peer`).
    /// 이름을 붙이는 명령은 이름 규칙을 여기서 본다.
    #[test]
    fn a_peer_may_be_typed_as_a_name_or_the_start_of_its_id() {
        let whole = PeerId::from_bytes([7; 32]).to_string();
        let word = |w: &str| PeerRef::Word(w.to_owned());
        assert!(matches!(
            parse(&["connect", "Office", "rdp"]),
            Ok(Command::Connect { peer, .. }) if peer == word("office")
        ));
        assert!(matches!(
            parse(&["allow", &whole[..10], "ssh"]),
            Ok(Command::Allow { peer, .. }) if peer == word(&whole[..10])
        ));
        for command in ["revoke", "verify", "relay-id", "unlink"] {
            assert!(parse(&[command, "office"]).is_ok(), "{command}");
        }
        for command in ["link", "open", "proxy", "ssh-config"] {
            assert!(
                parse(&[command, "office", "ssh", "--port", "1"]).is_ok()
                    || parse(&[command, "office", "ssh"]).is_ok(),
                "{command}"
            );
        }
        // 다 친 전체 ID의 오타는 앞부분으로 넘어가지 않는다.
        let typo = format!(
            "{}{}",
            &whole[..56],
            if whole.ends_with('a') { 'b' } else { 'a' }
        );
        assert!(parse(&["connect", &typo, "rdp"]).is_err());
        assert!(matches!(
            parse(&["alias", "Office", &whole]),
            Ok(Command::Alias { name, peer, .. })
                if name == "office" && peer == PeerRef::Id(PeerId::from_bytes([7; 32]))
        ));
        assert!(matches!(
            parse(&["alias", "office", &whole[..10]]),
            Ok(Command::Alias { peer, .. }) if peer == word(&whole[..10])
        ));
        for bad in [
            &["alias", "office"][..],
            &["alias", "nlab", &whole],
            &["alias", "my_pc", &whole],
            &["alias", "office", &whole, "extra"],
            &["unalias"],
            &["aliases", "extra"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert!(matches!(
            parse(&["unalias", "office"]),
            Ok(Command::Unalias { name, .. }) if name == "office"
        ));
        assert!(matches!(parse(&["aliases"]), Ok(Command::Aliases(_))));
    }

    #[test]
    fn verify_needs_exactly_one_peer() {
        let a = PeerId::from_bytes([7; 32]).to_string();
        assert!(matches!(
            parse(&["verify", &a]),
            Ok(Command::Verify { peer, .. }) if peer == PeerRef::Id(PeerId::from_bytes([7; 32]))
        ));
        assert!(parse(&["verify"]).is_err());
        assert!(parse(&["verify", "no_pe"]).is_err());
        assert!(parse(&["verify", &a, &a]).is_err());
    }

    #[test]
    fn status_takes_only_common_options() {
        assert!(matches!(parse(&["status"]), Ok(Command::Status(_))));
        assert!(parse(&["status", "now"]).is_err());
        assert!(matches!(parse(&["doctor"]), Ok(Command::Doctor(_))));
        assert!(parse(&["doctor", "now"]).is_err());
        assert!(parse(&["status", "--port", "1"]).is_err());
        assert!(matches!(parse(&["stop"]), Ok(Command::Stop(_))));
        assert!(parse(&["stop", "now"]).is_err());
    }

    #[test]
    fn relay_id_takes_an_optional_peer() {
        let a = PeerId::from_bytes([7; 32]).to_string();
        assert!(matches!(
            parse(&["relay-id"]),
            Ok(Command::RelayId { peer: None, .. })
        ));
        assert!(matches!(
            parse(&["relay-id", &a]),
            Ok(Command::RelayId { peer: Some(p), .. }) if p == PeerRef::Id(PeerId::from_bytes([7; 32]))
        ));
        assert!(parse(&["relay-id", "not_an_id"]).is_err());
        assert!(parse(&["relay-id", &a, "extra"]).is_err());
    }

    #[test]
    fn mistakes_are_refused() {
        let a = id_text(7);
        for bad in [
            &[][..],
            &["frobnicate"],
            &["expose", "extra"],
            &["connect", &a],
            &["connect", "not_an_id", "rdp"],
            &["connect", &a, "telnet"],
            &["connect", &a, "rdp", "--port", "70000"],
            &["connect", &a, "rdp", "--allow", "x=rdp"],
            &["expose", "--allow", "no-equals"],
            &["expose", "--allow", "bad=rdp"],
            &["expose", "--port", "1"],
            &["id", "--addr", "127.0.0.1:1"],
            &["id", "--bind"],
            &["id", "--bind", "localhost"],
            &["id", "--wat"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn allow_takes_a_duration_and_other_commands_do_not() {
        let a = PeerId::from_bytes([7; 32]).to_string();
        assert!(matches!(
            parse(&["allow", &a, "rdp", "--for", "2h"]),
            Ok(Command::Allow {
                for_secs: Some(7200),
                ..
            })
        ));
        assert!(matches!(
            parse(&["allow", &a, "rdp"]),
            Ok(Command::Allow { for_secs: None, .. })
        ));
        for bad in [
            "0s",
            "2",
            "h",
            "2w",
            "-1h",
            "1.5h",
            "3651d",
            "99999999999999999999d",
        ] {
            assert!(parse(&["allow", &a, "rdp", "--for", bad]).is_err(), "{bad}");
        }
        assert_eq!(duration_secs("3650d"), Some(MAX_FOR_SECS));
        assert!(parse(&["revoke", &a, "rdp", "--for", "2h"]).is_err());
        assert!(parse(&["expose", "--for", "2h"]).is_err());
    }
}
