# Nexa Link

[English](README.md) | 한국어

**포트포워딩이나 VPN 없이 RDP · 화면 공유 · SSH · PowerShell을 내 PC에 직접 연결하는 P2P 터널.**

Nexa Link는 접속하는 PC와 접속받는 PC 양쪽에 작은 에이전트를 둡니다. 내 쪽에서는 이미 쓰는 원격 도구(원격 데스크톱 · 화면 공유 · `ssh`)로 `localhost`에 접속하고, 에이전트가 그 연결을 상대 PC까지 이어 줍니다. 두 에이전트는 서로를 찾아 NAT에 구멍을 뚫은(홀펀칭) 뒤 PC끼리 직접 통신합니다. 경로 정책은 **direct-only**입니다 — 세션 데이터는 직접 경로로 가고 릴레이는 그 내용을 읽을 수 없으며, 직접 경로를 만들 수 없으면 연결하지 않습니다. (예외는 하나입니다 — 직접 경로가 죽는 순간 암호화된 UDP가 기본값으로 64 KiB까지 릴레이로 나갈 수 있습니다. [PRIVACY.ko.md](PRIVACY.ko.md)에 적혀 있습니다.)

## 상태

**초기 판.** 설치본과 포터블 묶음이 [릴리스 페이지](https://github.com/SosomLab/nexa-link/releases)에 있습니다. 아직 코드 서명은 없습니다. 터미널에서 실행합니다.

지금 되는 것(한 PC에서 시험으로 확인 · 실제 `ssh` 클라이언트로 확인):

- `expose` / `connect`: TCP 서비스(`rdp` · `vnc` · `ssh` · `tcp:<port>`)와 UDP 흐름(`rdp` · `vnc` · `udp:<port>`)을 터널로 나릅니다.
- SSH `ProxyCommand`로 쓰는 `proxy`(실제 `ssh`로 확인) · `~/.ssh/config`에 넣을 블록을 출력하는 `ssh-config`.
- 허용 목록(`allow` · `revoke` · `allowed`). 실행 중인 `expose`가 다음 요청부터 바뀐 목록을 따르고, 회수하면 열린 세션도 5초 안에 끊깁니다.
- 설정 파일(`config`) · direct-only 강제 · 종료 신호 때 정상 닫기 · 끊긴 터널을 로컬 포트를 유지한 채 다시 잇는 `connect` 자동 재연결.

아직 없는 것:

- 창은 첫 미리보기뿐이고, 트레이 아이콘(Windows · macOS만)은 아직 손으로 써 보지 않았습니다([창](#창-미리보기) 참고): 상태를 보여 주고 버튼이 둘 있습니다. 그 밖의 일은 터미널에서 합니다.
- 릴레이는 쓰겠다고 해야 씁니다. 같은 LAN이거나 닿는 주소가 있으면 `--addr`로 연결합니다. 릴레이로 만나려면 양쪽 기기에서 SosomLab이 운영하는 공용 릴레이를 켜거나(`settings.conf`에 `net.public_relay=on` · 기본 꺼짐 · 켜면 릴레이가 보는 것은 [PRIVACY.ko.md](PRIVACY.ko.md)), `--relay <url>` / `net.relay`로 직접 정한 릴레이를 줍니다. 릴레이를 직접 운영하려면 [packaging/relay](packaging/relay/README.md)(설정 본보기 · systemd 서비스 · 점검 스크립트 · 영어)를 보세요. 서로 다른 망의 PC 2대는 한 조합(가정 공유기와 회사망 · 공용 릴레이 경유)에서 시험했습니다. 양쪽 방향 모두 직접 경로가 열렸고, 한 방향은 되걸기(아래)로만 열렸습니다. 다른 종류의 망은 시험하지 않았습니다.
- 실제 원격 데스크톱 · 화면 공유 프로그램으로는 아직 확인하지 않았습니다. SSH는 확인했습니다.
- 릴레이를 설정한 구성에서는 직접 경로가 선택돼 있는 동안에만 UDP를 보냅니다(`udp.direct_guard=selected`). 직접 경로가 죽는 순간에는 송신 대기열 하나만큼의 데이터그램(`udp.send_buffer_bytes` · 기본 64 KiB · 종단 간 암호화됨)이 릴레이로 나갈 수 있습니다. 이것을 막으려면 `udp.direct_guard=strict`로 두십시오. 그러면 릴레이 경로가 열려 있는 동안 UDP가 꺼지고 RDP · 화면 공유는 TCP로 동작합니다. 데이터그램이 나가기 시작하면 양쪽에 `udp sending <서비스> <기기>`가, `udp.direct_guard`가 막아 버려지기 시작하면 `udp held <서비스> ...`가 찍힙니다. UDP 세션에는 이쪽에서 마지막으로 보낸 결과도 `nexa-link status`와 창에 보입니다. 나가고 있으면 `sending`, 버려지고 있으면 `held (udp.direct_guard)`입니다. 이쪽에서 보낼 것이 생기기 전에는 아무것도 보이지 않습니다. 막힌 쪽이 접속하는 PC라면 그쪽 화면의 `udp held` 줄로만 알 수 있습니다. 직접 경로가 죽은 뒤에는 `sending`이 몇 초 남을 수 있습니다.
- 자기 쪽이 먼저 보내야만 직접 경로가 열리는 NAT가 있습니다. 그래서 `connect`나 `proxy`가 릴레이로 상대를 만났는데 `path.dial_back_secs`(기본 3초)가 지나도 직접 경로가 열리지 않으면 상대에게 되걸어 달라고 청합니다. `expose` 쪽이 그 연결 한 번만을 위한 일회용 기기 ID로 새 포트에서 이쪽으로 접속하고, 세션은 그 연결을 씁니다. `expose`에는 `dial-back to <기기>`, 접속하는 쪽에는 `dial-back from <기기>`가 찍힙니다. 허용 목록에 있는 기기에게만, 연결마다 한 번만 답합니다. 양쪽 모두 이 판 이상이어야 합니다. `expose`가 옛 판이면 결과는 전과 같고, 실패를 알기까지 `tunnel.header_timeout_secs`(기본 10초)만큼 더 걸립니다. 새 포트는 `net.bind`의 주소에(비어 있으면 모든 주소에), 또는 `net.dial_back_bind`에 적은 주소에 엽니다. `path.dial_back_secs=0`이면 그 기기는 두 역할 모두에서 끕니다. 청하지도 않고 되걸지도 않습니다. 되건 연결은 그 기기의 연결 하나로 더 세므로 `quic.max_conns_per_peer=1`이면 늘 거절됩니다. 등록한 기기 ID만 받는 릴레이는 일회용 ID를 거절하므로 그런 릴레이로는 되걸기가 되지 않습니다.
- 릴레이를 설정한 구성에서는 같은 기기의 둘째 접속(한 PC에서 `connect`를 둘 띄웠거나, 닫지 못하고 죽은 뒤 다시 접속했을 때)의 UDP가 처음에 막힙니다. 시험에서는 약 30초 안에 나가기 시작했습니다. 그때까지 RDP · 화면 공유는 TCP로 동작합니다. 릴레이가 없으면 생기지 않습니다. 접속을 받는 PC가 이 판 이상이어야 합니다. 그쪽이 옛 판이면 약 45초 뒤 터널이 스스로 다시 연결하면서 조용하던 세션이 끊길 수 있습니다.
- 릴레이는 기기 ID 하나에 자리 하나만 줍니다. 릴레이를 설정한 채 `expose`가 떠 있는 설정 폴더로 `connect`나 `proxy`를 켜면, 끌 때까지 다른 기기가 릴레이로 그 `expose`를 찾지 못할 수 있습니다(경고가 나옵니다). 나가는 접속에는 다른 `--home`을 쓰세요 — 기기 ID가 따로이므로 상대가 그 ID를 허용해야 합니다.
- 아래 실측은 한 PC(loopback · 망 흉내)에서 한 것입니다. 실제 망에서는 접속이 되는지만 봤고(위 참고) 속도는 재지 않았습니다.

대상 OS는 Windows · macOS · Linux입니다. 개발과 실측은 macOS에서 하고, CI가 Windows · Linux에서도 빌드 · 시험합니다.

## 설치

```bash
brew install kiros33/tap/nexa-link     # macOS · Linux: 명령줄 프로그램만(서비스 없음)
sudo apt install nexa-link             # Debian · Ubuntu: 시스템 서비스를 설치(아래 저장소를 먼저 등록)
```

```powershell
winget install SosomLab.NexaLink       # Windows: 명령줄 프로그램만(서비스 없음)
choco install nexa-link                # Windows: 명령줄 프로그램만(서비스 없음)
```

winget과 Chocolatey 패키지는 그 저장소들의 검수를 지난 뒤부터 위 명령이 됩니다. apt는 SosomLab 저장소를 한 번 등록합니다:

```bash
sudo curl -fsSLo /usr/share/keyrings/sosomlab-archive-keyring.gpg https://pkg.sosomlab.com/sosomlab-archive-keyring.gpg
sudo curl -fsSLo /etc/apt/sources.list.d/sosomlab.sources https://pkg.sosomlab.com/apt/sosomlab.sources
sudo apt update
```

dnf(Fedora · RHEL 계열)는 저장소를 한 번 등록한 뒤 설치합니다:

```bash
sudo curl -fsSLo /etc/yum.repos.d/sosomlab.repo https://pkg.sosomlab.com/rpm/sosomlab.repo
sudo dnf install nexa-link             # apt 패키지처럼 시스템 서비스를 설치
```

Windows · macOS에서 시스템 서비스를 등록하는 설치본과 세 OS의 포터블 묶음은 [릴리스 페이지](https://github.com/SosomLab/nexa-link/releases)에 있습니다. 아직 코드 서명은 없습니다.

## 빌드

`rustup`으로 설치한 Rust 도구 체인이 필요합니다. 채널과 구성 요소는 [rust-toolchain.toml](rust-toolchain.toml)에 고정돼 있습니다(stable · 최소 Rust 1.91).

```bash
cargo build --release -p nexa-link
./target/release/nexa-link --version
```

인자 없이 `nexa-link`를 실행하면 사용법이 나옵니다. 이렇게 만든 실행 파일에는 빌드한 PC의 경로(계정 이름 포함)가 들어 있습니다 — 남에게 줄 파일은 `bash scripts/release-build.sh`나 아래의 패키지 스크립트로 만드세요(경로를 지웁니다).

### 설치본

설치본은 [릴리스 페이지](https://github.com/SosomLab/nexa-link/releases)에 있고, 내려받은 파일을 대조할 `SHA256SUMS`가 함께 있습니다(`shasum -a 256 <파일>` · `sha256sum <파일>` · `certutil -hashfile <파일> SHA256`). **아직 코드 서명이 없습니다**: Windows SmartScreen이 내려받은 파일을 막을 수 있고(*추가 정보* → *실행*), macOS는 서명 없는 패키지를 두 번 눌러 열지 못하게 합니다(아래의 `installer` 명령을 쓰세요). 설치본마다 함께 쓴 오픈소스 crate의 라이선스 고지문 `THIRD-PARTY.txt`가 들어 있습니다. 같은 설치본을 이 저장소에서 만들 수도 있습니다:

| OS | 만들기 | 설치 | 제거 |
| --- | --- | --- | --- |
| Linux(Debian · Ubuntu) | `bash packaging/linux/build-deb.sh` | `sudo dpkg -i nexa-link_<버전>_<arch>.deb` | `sudo dpkg --purge nexa-link`(`--remove`는 기기 신원을 남깁니다) |
| macOS | `bash packaging/macos/build-pkg.sh` | `sudo installer -pkg nexa-link-<버전>-macos-<arch>.pkg -target /` | `sudo /opt/nexa-link/uninstall.sh [--purge]` |
| Windows | `bash packaging/windows/build-zip.sh`(Git Bash) | 압축을 풀고 `install.cmd`를 관리자로 실행 | 관리자로 `"%ProgramFiles%\Nexa Link\uninstall.cmd" [/purge]` |

설치하면 시스템 서비스가 등록되고 바로 뜹니다(아래 `autostart --system` 참고) — 아무도 로그인하지 않은 PC에도 접속할 수 있습니다. 기기를 허용하기 전에는 아무도 붙지 못합니다: `sudo nexa-link --system allow <기기 ID> <서비스>`. 설치본은 코드 서명이 없어 macOS와 Windows가 경고를 띄웁니다. macOS에서는 이런 관리자 명령을 전체 경로(`sudo /opt/nexa-link/bin/nexa-link --system …`)로 실행하세요. PATH의 `nexa-link`는 `/usr/local/bin`의 연결인데, 그 폴더는 일반 사용자의 것일 수 있습니다.

### 포터블 사용 (설치 · 서비스 등록 없이)

시스템 서비스는 내 PC에 밖에서 들어오기 위한 것입니다. 빌려 쓰는 PC나 PC방에서 집에 있는 내 PC로 접속하는 쪽은 설치할 것이 없습니다 — 프로그램은 파일 하나입니다.

| OS | 만들기 | 묶음 |
| --- | --- | --- |
| macOS · Linux | `bash packaging/portable/build-portable.sh` | `nexa-link-<버전>-<os>-<arch>-portable.tar.gz` |
| Windows | 같은 스크립트(Git Bash) | `nexa-link-<버전>-windows-<arch>-portable.zip` |

아무 데나(USB도 됩니다) 풀고 그 폴더에서 `./nexa-link`를 실행합니다. 묶음에는 프로그램 옆에 `nexa-link-data` 폴더가 들어 있습니다. **이 폴더가 있는 동안 그것이 설정 폴더입니다**: 신원 키 · 허용 목록 · `settings.conf`가 프로그램과 함께 다니고, 쓰고 있는 PC의 사용자 설정 폴더에는 아무것도 쓰지 않습니다. 실행할 때마다 그 사실을 알립니다(`using the portable folder …` · `proxy`만 조용합니다). 프로그램 사본 어느 것이든 옆에 이 폴더를 만들면 같은 방식으로 동작합니다. `--home`과 `NLINK_HOME`이 여전히 우선이고 `--system`은 이 폴더를 보지 않습니다.

1. **집을 나서기 전에** 묶음을 한 번 실행하고(`./nexa-link id`) 그 ID를 집 PC에서 허용합니다 — 서비스 하나만, 되도록 기한을 두고: `nexa-link allow <id> rdp --for 8h`(집 PC가 설치본의 시스템 서비스로 돌면 관리자로 `nexa-link --system allow …` — macOS의 전체 경로는 위 참고). 새로 생긴 신원은 밖에서 허용할 방법이 없으니, 나서기 전에 한 번 접속해 봅니다.
2. 묶음이 집 PC를 찾을 길을 넣어 둡니다: `nexa-link-data/settings.conf`의 `net.relay=…` 또는 `--addr`에 줄 주소.
3. 빌려 쓰는 PC에서: `./nexa-link connect <집 PC ID> rdp`. 폴더를 그 PC에 복사하지 말고 USB에서 바로 실행합니다.
4. 끝나면(USB를 잃었다면 반드시) 집 PC에서: `nexa-link revoke <id>`(서비스면 `--system revoke`).

`nexa-link-data/identity.key`를 가진 사람은 그 기기로 접속할 수 있습니다. 공용 PC는 믿을 수 없습니다 — 키 입력과 화면을 기록할 수 있고, USB가 꽂혀 있는 동안 키를 복사할 수 있습니다. "아무것도 쓰지 않는다"는 Nexa Link의 설정 이야기입니다 — 원격 데스크톱 · ssh 프로그램은 접속 기록을 남길 수 있으니 그 PC에 암호를 저장하지 마세요. 묶음은 코드 서명이 없습니다. macOS에서 내려받은 사본은 한 번 `xattr -d com.apple.quarantine ./nexa-link`가 필요할 수 있습니다. 아직 확인하지 못한 것: OS별 실제 USB(파일이 모두에게 읽히는 것으로 보이는 FAT/exFAT 마운트는 Linux에서 거절됩니다) · macOS의 브라우저 내려받기.

### 창 (미리보기)

`nexa-link-ui`는 이미 떠 있는 에이전트(`nexa-link expose` 또는 설치된 서비스)를 보는 작은 창입니다. `nexa-link status`와 같은 로컬 제어 통로로 에이전트와 이야기하며, 명령줄로 할 수 없는 일은 하지 못합니다.

```bash
cd crates/nlink-ui
cargo build --release          # 이 저장소 옆에 형제 저장소 ../nexa-ui가 있어야 합니다
../../target/ui/release/nexa-link-ui [--home <dir> | --system]
```

- 에이전트가 떠 있는지, 기기 ID, 릴레이, 열린 세션, 허용 목록을 보여 주고 2초마다 새로 읽습니다. 마우스 휠로 굴립니다.
- **Start**(에이전트가 꺼져 있을 때 보임)는 그 폴더로 `nexa-link expose`를 띄웁니다. 창 프로그램 옆의 것을 쓰고, 없으면 `PATH`의 것을 씁니다. 설치된 서비스(`--system`)는 띄우지 않습니다. 설정 파일만으로 `expose`를 띄웁니다: 앞서 명령줄로 준 옵션(`--relay` · `--bind` · `--allow`)은 이어지지 않으니, 필요한 것은 `settings.conf`에 적어 두세요. `settings.conf`의 값이 틀려 에이전트가 곧바로 끝나면 창이 그 줄을 보여 줍니다. 그 밖의 까닭이면 터미널에서 `nexa-link expose`를 실행해 보라고 안내합니다.
- **Stop**은 에이전트를 끝내고, 허용 목록 줄 옆의 **Revoke**는 그 줄의 서비스를 거둡니다(`nexa-link revoke`처럼 그 기기가 그 서비스로 연 세션도 끊깁니다). Stop과 Revoke는 두 번째 누름에 동작합니다: 첫 누름은 버튼을 빨갛게 바꾸고 3초(`ui.confirm_ms`) 동안 차오르는 게이지를 보이며, 그 안에 다시 눌러야 동작합니다. 다른 곳을 누르거나 `Esc`를 누르거나 게이지가 다 차면 처음으로 돌아갑니다. 결과는 첫 줄에 나옵니다.
- **허용된 기기** 구획의 끝에는 기기를 더하는 줄이 있습니다: 기기 ID를 적거나 붙여 넣고(`nexa-link alias`로 붙인 이름이나 아는 ID의 앞부분도 됩니다) 서비스(`rdp` · `vnc` · `ssh`)를 고른 뒤 **Add**나 `Enter`를 누릅니다. 그러면 `nexa-link allow <기기> <서비스들>`을 돌리며, 결과는 버튼 옆에 나옵니다. 둘째 칸은 비워도 됩니다: 거기 적은 이름은 허용이 된 뒤 그 기기에 붙고(`nexa-link alias <이름> <기기>` · 이름 규칙도 같습니다) 목록에 그 이름으로 보입니다. 그 이름이 다른 기기에 붙어 있었으면 이 기기로 옮겨 오고 알림이 어느 기기에 있었는지 알려 줍니다. 이름만 붙이지 못하면 기기는 허용된 채로 남고 알림이 까닭을 말해 줍니다. `Tab`으로 두 칸을 오갑니다. 이 줄은 에이전트가 떠 있고 목록을 읽었을 때만 나옵니다 — 에이전트가 꺼져 있을 때는 명령줄 `nexa-link allow`를 쓰세요. 기한(`--for`)을 주고 허용한 기기를 여기서 다시 더하면 기한이 없어지고 계속 허용됩니다(명령줄 `nexa-link allow`와 같습니다). 그 밖의 서비스(`tcp:<포트>` · `udp:<포트>`)와 기한(`--for`)은 명령줄로 줍니다.
- 기기는 이 PC에서 붙인 이름(`nexa-link alias`)으로 보이고, 이름이 없으면 ID의 앞 8글자(예: `nlab3cde`)로 보입니다. 기기가 나오는 줄마다 복사 버튼이 둘 있습니다: **alias**(별칭)는 줄에 보이는 것을, **full**(전체)은 전체 ID를 복사합니다. 복사하면 버튼이 잠깐 체크 표시로 바뀌고 짧은 알림이 뜹니다. 이 기기 자신의 ID를 남에게 건넬 때는 **full**을 쓰세요. 줄인 ID는 이 기기를 이미 아는 PC에서만 통합니다. 그 밖의 버튼은 줄에 무엇이 보이든 늘 전체 ID를 에이전트에 보냅니다. 복사는 OS의 도구를 쓰고(macOS `pbcopy` · Windows `clip.exe` · Linux `wl-copy` · `xclip` · `xsel` — Linux에는 이 가운데 하나가 설치돼 있어야 합니다) ASCII 글만 받습니다(ID와 이름은 늘 ASCII입니다).
- *기기에 연결* 아래 서비스 옆의 **Connect**는 그 기기의 서비스(rdp · vnc — ssh는 기본 로컬 포트가 없어 `nexa-link link <peer-id> ssh --port <포트>`나 `proxy`로 씁니다)를 로컬 포트로 가져와 계속 이어 두라고 에이전트에 맡깁니다(`nexa-link link`와 같습니다). 나오는 기기는 허용 목록의 기기들입니다. 그 줄은 *나가는 연결*로 옮겨 가 로컬 주소(`127.0.0.1:<포트>`) · 상태 · 이 OS에서 그 주소를 여는 명령을 보이고, **Disconnect**(Stop처럼 두 번 눌러)로 거둡니다(`nexa-link unlink`). 이 OS에 정해진 프로그램이 있으면(Windows의 원격 데스크톱 · macOS에서 rdp는 Windows App, vnc는 화면 공유) 명령 줄의 **Open**이 그 주소로 띄워 줍니다(`nexa-link open`과 같습니다). 그 밖의 조합(ssh · Linux · Windows의 vnc)은 원격 프로그램을 그 주소로 직접 띄웁니다. 그 밖의 기기 · 서비스 · 포트는 명령줄로 합니다.
- 오른쪽 위의 **Settings**(설정)는 따로 뜨는 설정 창을 엽니다. 왼쪽에 검색 상자와 나무꼴 분류(*일반* › 모양 · 언어 / *동작* › 확인 · 복사와 알림 · 스크롤과 메뉴 / *시작* / *네트워크* — 큰 분류를 고르면 그 아래가 모두 보입니다), 오른쪽에 항목마다 카드가 있고 기본값은 컨트롤 줄의 오른쪽 끝에 적힙니다. 적용 버튼은 없습니다. 창 자신의 설정은 고르는 대로 설정 폴더의 `ui.conf`에 저장됩니다(`--system`이면 본인 설정 폴더). 값이 기본값과 다른 카드에는 기본값으로 되돌리는 **Reset**(초기화) 버튼이 있습니다. 언어와 테마의 첫 선택지는 *시스템*이고, "시스템 (한국어)"처럼 지금 값을 괄호에 보입니다.

  | 키 | 값 | 기본값 | 하는 일 |
  | --- | --- | --- | --- |
  | `ui.lang` | `system`, `en`, `ko` | `system` | 창의 언어: 영어 또는 한국어 |
  | `ui.theme` | `system`, `light`, `dark` | `system` | 라이트 또는 다크. `system`은 창이 보이는 동안 OS를 따릅니다: Windows는 레지스트리의 앱 테마를 읽고(2초마다 다시), macOS는 창이 알림을 받고, Linux는 데스크톱이 창에 알려 주지 않으면 `gsettings`(GNOME `color-scheme` · `default`는 라이트로 봄)에 묻고 dconf 폴더를 지켜봅니다. 아무도 알려 주지 않으면 다크입니다 |
  | `ui.dock_icon` | `on`, `off` | `on` | macOS 전용: `off`면 Dock과 Cmd+Tab에서 앱이 사라집니다(메뉴 막대 아이콘이 있는 동안만) |
  | `ui.close_to_tray` | `on`, `off` | `on` | 트레이 아이콘이 있는 동안 창을 닫으면 숨습니다. `off`면 닫을 때 창이 끝납니다(에이전트는 계속 실행) |
  | `ui.transparency` | 0-90 (%) | 5 | 포커스가 있는 동안의 창 투명도(0 = 불투명). 설정 창은 늘 이 값을 씁니다 |
  | `ui.transparency_blur` | 0-90 (%) | 10 | 다른 프로그램에 포커스가 있는 동안 주 창의 투명도 |
  | `ui.dialog_keeps_active` | `on`, `off` | `on` | 켜면 설정 창에 포커스가 있는 동안 주 창이 포커스 있을 때의 투명도를 유지 |
  | `ui.blur_grace_ms` | 0-2000 (ms) | 150 | 주 창이 포커스를 잃고 포커스 없을 때의 투명도로 바뀌기까지 기다리는 시간 |
  | `ui.scrollbars` | `auto`, `always` | `auto` | `auto` = 설정 창의 스크롤바가 스크롤할 때만 가늘게 보이고(마우스를 올리면 굵어지고 끌 수 있음) 잠시 뒤 숨음. `always` = 항상 표시 |
  | `ui.scrollbar_hide_ms` | 500-10000 (ms) | 2000 | 마지막 스크롤 뒤 스크롤바가 숨기까지의 시간 |
  | `ui.menus_close_on_blur` | `on`, `off` | `on` | 켜면 설정 창이 포커스를 잃을 때 열린 드롭다운 목록을 닫음 |
  | `ui.settings_nav_width` | 140-600 (px) | 190 | 설정 창 왼쪽 분류 목록의 폭. 두 쪽 사이의 선을 끌어도 바뀜(놓을 때 저장) |
  | `ui.settings_advanced` | on / off | off | 설정 창의 **고급** 스위치(창이 스스로 적습니다 · 카드는 없음) |
  | `ui.confirm_ms` | 1000-30000 | 3000 | Stop · Revoke · Disconnect가 두 번째 누름을 기다리는 시간(ms) |
  | `ui.copy_feedback_ms` | 300-10000 | 2000 | 복사 버튼이 체크 표시를 보이는 시간(ms) |
  | `ui.flash_hold_ms` | 0-30000 | 2000 | "복사했습니다" 같은 알림이 사라지기 전에 머무는 시간(ms · 0 = 뜨자마자 사라지기 시작) |
  | `ui.flash_ms` | 200-30000 | 3000 | 그 알림이 사라지는 데 걸리는 시간(ms) |
  | `ui.flash_shape` | `rect`, `rounded`, `none` | `rounded` | 그 알림의 배경 상자: 직사각형 · 둥근 모서리 · 없음(글만) |

  투명도는 Windows · macOS · X11을 쓰는 Linux에서 동작하고, Wayland에서는 적용되지 않습니다. 창 없이 `nexa-link-ui --set ui.confirm_ms=5000`으로도 같은 설정을 바꿀 수 있고, 파일을 고친 뒤 창을 다시 열어도 됩니다(쓸 수 없는 값은 첫 줄에 알리고 기본값을 씁니다. 그 뒤 설정 창에서 무엇이든 골라 저장하면 그런 줄은 지워집니다). `--dump`와 `--press`는 언제나 영어로 찍고, 에이전트나 OS가 준 글(오류 내용 · 서비스 이름)은 그대로 보입니다.
- 설정 창 맨 아래 막대에는 스위치 둘과 버튼 넷이 있습니다. **고급**은 드물게 쓰는 설정(알림과 포커스의 시간 · 스크롤 막대가 숨는 시간 · 분류 목록의 폭)을 보여 주고, 꺼져 있는 동안에는 카드 위의 한 줄이 몇 개가 숨었는지 알립니다. **변경**은 켜는 순간 기본값과 달랐던 설정을 분류와 무관하게 모두 보여 줍니다. **내보내기…**와 **가져오기…**는 창의 설정을 JSON 파일로 적고 다시 읽어 들입니다(예: 다른 PC로 옮길 때). 둘 다 설정 창 안에서 파일을 고르는 화면을 엽니다(Esc나 취소로 돌아가고, 이미 있는 파일에 저장하려면 한 번 더 눌러야 합니다). **JSON 편집…**은 설정을 모두 `ui.conf` 옆의 `ui.json`에 적어 OS가 `.json`에 이어 둔 프로그램으로 엽니다. 설정 창이 열려 있는 동안 그 파일을 저장하면 그 파일에서 고친 줄이 반영됩니다 — 그동안 창에서 바꾼 값은 그대로 남습니다(설정 자체는 그대로 `ui.conf`에 있습니다). 누를 때마다 `ui.json`을 새로 적습니다: 이미 있는 `ui.json`은 묻지 않고 덮어쓰니, 따로 둘 사본은 다른 이름으로 두세요. **닫기**는 창을 닫습니다. 결과는 막대 바로 위 줄에 나옵니다. 내보낸 파일에는 위 표의 설정이 들어가되 이 창의 모양 둘(분류 목록의 폭 · 고급 스위치)은 빠지고, 터널의 것(`settings.conf` · 릴레이 토큰 · 로그인 항목)은 어떤 경우에도 들어가지 않습니다. 가져오기는 아는 설정의 받을 수 있는 값만 받아 달라지는 것만 저장하고, 몇 개를 건너뛰었는지와 그 키를 알립니다. 창 없이도 같습니다 — `nexa-link-ui --export <파일>`(`-`면 화면에 찍음) · `nexa-link-ui --import <파일>`. 내보내기는 창 자신의 `ui.conf`와 읽지 못하는 `ui.conf`를 거절합니다. 그 밖의 이미 있는 파일은 셸의 `>`처럼 덮어쓰고 연결 파일은 따라갑니다. 파일을 고르는 화면은 고르기만 합니다: 이름 바꾸기 · 휴지통으로 보내기 · 삭제는 할 수 없습니다(키로도 메뉴로도). 내보낼 때는 저장할 새 폴더를 만들 수 있습니다. 카드의 복사 버튼은 그 키를 복사합니다. Shift나 Cmd(macOS) · Ctrl과 함께 누르면 지금 보이는 설정 전부를 글로 복사합니다 — 설정마다 두 줄(`# Category > Name`과 `key=value` · 클립보드가 ASCII만 받아 이름은 영어로 적습니다).
- 설정의 *시작*에는 로그인할 때의 스위치가 둘 있습니다 — **이 창 열기**와 **에이전트 시작**. 창은 트레이 아이콘만 띄운 채 시작하고(`nexa-link-ui --hidden`), 에이전트 스위치는 `nexa-link autostart --enable`과 같은 일을 합니다(Windows에서는 콘솔 창이 남지 않게 창 프로그램이 에이전트를 띄웁니다 — `nexa-link-ui --start-agent`. 이 명령을 Windows에서 직접 돌릴 때는 출력을 파이프로 받지 마세요: 띄운 에이전트가 그 파이프를 쥐고 있어, 받는 쪽이 에이전트가 끝날 때까지 기다리게 됩니다). 둘 다 다음 로그인부터 적용되고 사용자별이며, 개발 빌드에서는 거절됩니다. 설치된 서비스를 보는 창(`--system`)에는 창 스위치만 있습니다. 실제 로그인으로 확인한 적은 아직 없습니다. **시스템 서비스** 카드는 서비스가 등록돼 있는지와 그것을 바꾸는 명령을 보여 주기만 합니다.
- 설정의 *네트워크*에는 카드가 하나 있습니다 — **릴레이 서버**. SosomLab 공용 릴레이(`nlink.sosomlab.com`) · **없음** · 직접 입력한 주소(`https://`를 빼면 붙여 줍니다) 가운데 고릅니다. 창이 아니라 터널의 설정이라, 창은 `nexa-link config --set`을 돌릴 뿐 `settings.conf`를 직접 고치지 않습니다. 공용 릴레이는 `net.relay=`(비움) 뒤 `net.public_relay=on`, 없음은 `net.public_relay=off` 뒤 `net.relay=`, 직접 입력한 주소는 `net.relay=<주소>`만 정합니다. 바꾼 뒤에는 따라오는 것을 카드에 알리고(공용 릴레이면 릴레이가 보는 것과 상대 PC도 켜야 한다는 것 · 떠 있는 에이전트는 멈췄다가 다시 시작해야 한다는 것), 떠 있는 에이전트가 지금 쓰는 릴레이도 보여 줍니다. 토큰이 필요한 릴레이는 `settings.conf`에 `net.relay_token`을 직접 적어야 합니다. 창은 그 값을 보이지도 바꾸지도 않습니다. 설정을 읽지 못하면(예: `settings.conf`에 틀린 줄이 있을 때) 고르기가 잠깁니다.
- `--dump`는 같은 줄을 글로 찍고 창 없이 끝납니다.
- Windows와 macOS에서는 트레이 아이콘이 함께 뜹니다(사선이 두 마디를 잇는 흰 N이 든 둥근 아이콘: 초록 = 떠 있음, 진한 초록에 마디 불빛 = 세션이 열려 있음, 회색 = 꺼져 있음, 주황 = 상태를 알 수 없거나 UDP 세션이 막혀 있음). 아이콘이 있으면 창을 닫아도 숨기만 합니다(`ui.close_to_tray`를 `off`로 두면 닫을 때 끝납니다). 아이콘으로 다시 열고, 설정 창을 열거나 창 프로그램을 끝내려면 아이콘의 메뉴를 씁니다(에이전트는 계속 돕니다). 그 메뉴의 맨 윗줄은 창 프로그램의 판 번호입니다. `--no-tray`를 주면 아이콘을 띄우지 않고, 창을 닫으면 끝납니다. Linux에는 아직 트레이 아이콘이 없습니다. 창은 설정 폴더마다 하나만 뜹니다. 떠 있는(또는 트레이 아이콘 뒤에 숨은) 동안 다시 실행하면 그렇다는 안내만 남기고 끝납니다(콘솔이 없는 Windows에서는 설정 폴더의 `nexa-link-ui-error.txt`에 남습니다).
- 창의 아이콘은 트레이 아이콘과 같은 그림과 색으로 에이전트의 상태를 따라갑니다: Windows는 제목 막대와 작업 표시줄, macOS는 Dock, X11을 쓰는 Linux는 창 아이콘입니다(Wayland에서는 바뀌지 않습니다). 개발 빌드는 제목에 "(Debug)"가 붙습니다.

아직 설치본과 포터블 묶음에 들어 있지 않습니다. 기기를 허용하는 일은 여전히 명령줄(`nexa-link allow …`)로 합니다. 지금까지는 화면 밖 버퍼에 그리고 실제 에이전트를 움직이는 시험으로 확인했고, 세 OS의 CI 러너에서 창이 뜨고 "not running" 화면과, 에이전트가 떠 있을 때의 허용 목록 · 버튼이 그려지는 것을 화면 그림으로 확인했습니다. 트레이 아이콘은 Windows · macOS 러너에서 올라오는 것까지 확인했습니다. 손으로 눌러 본 것은 macOS의 개발 빌드뿐입니다. Windows와 Linux의 복사 · 투명도 · 아이콘 갱신은 실제 PC에서 아직 확인하지 않았습니다.

## 빠른 사용

PC 두 대: **A**에 서비스(예: SSH 서버)가 있고 **B**가 A에 접속합니다.

1. 두 PC에서 기기 ID를 봅니다. 처음 실행할 때 설정 폴더에 신원 키를 만듭니다.

   ```bash
   nexa-link id
   ```

2. A에서 B의 ID에 나눌 서비스를 허용하고 제공을 시작합니다.

   ```bash
   nexa-link allow <B의-peer-id> ssh,rdp
   nexa-link expose
   ```

   `expose`는 `id …`, 로컬 주소마다 `listen <ip:port>` 한 줄(`net.external_addr`에 적은 주소는 `external <ip:port>` 줄), `ready`를 찍습니다. 띄워 둡니다. 이번 실행에만 허용하려면 `expose --allow <peer-id>=<service>[,<service>...]`를 씁니다(허용 목록 파일은 바뀌지 않습니다).

3. B에서 접속합니다. RDP · 화면 공유는 `connect`가 로컬 포트를 열고 쓸 클라이언트 명령을 알려 줍니다.

   ```bash
   nexa-link connect <A의-peer-id> rdp --addr 192.0.2.10:<port>
   # forward 127.0.0.1:13389 rdp …
   # hint: mstsc /v:127.0.0.1:13389   (Windows 기준 · macOS · Linux는 그 OS의 안내)
   ```

   `--addr`에는 A가 찍은 `listen` 주소 중 하나를 줍니다(여러 번 줄 수 있음). `--addr` 대신 양쪽이 같은 `--relay https://relay.example`을 주면 랑데부 릴레이로 서로를 찾습니다.

4. SSH는 로컬 포트가 필요 없습니다. `proxy`를 `ProxyCommand`로 쓰거나, `ssh-config`로 `~/.ssh/config`에 넣을 블록을 출력합니다(파일은 고치지 않습니다).

   ```bash
   ssh -o ProxyCommand='nexa-link proxy <A의-peer-id> ssh --addr 192.0.2.10:<port>' user@a
   nexa-link ssh-config <A의-peer-id> --name office --addr 192.0.2.10:<port>
   # Host office
   #     ProxyCommand … proxy <A의-peer-id> ssh --addr 192.0.2.10:<port>
   #     HostKeyAlias nexa-link-<A의-peer-id>
   ssh office
   ```

   A의 SSH 서버가 다른 포트를 쓰면 `ssh` 대신 `tcp:<port>`를 씁니다. SSH 방식 PowerShell 원격(`Enter-PSSession -HostName <별칭>`)은 같은 별칭을 쓰도록 설계했지만 아직 확인하지 않았습니다.

### 서비스

| 서비스 | 제공 측 PC에서 붙는 곳 | 접속 측 기본 로컬 포트 | 비고 |
| --- | --- | --- | --- |
| `rdp` | TCP · UDP 3389 | 13389 | 3389를 피합니다. Windows Home은 RDP 서버가 될 수 없습니다. |
| `vnc` | TCP · UDP 5900 | 15900 | 화면 공유 / VNC. 5900을 피합니다. |
| `ssh` | TCP 22 | 없음(`proxy` 사용) | |
| `tcp:<port>` | TCP `<port>` | 없음(`--port` 지정) | 임의 TCP 서비스. |
| `udp:<port>` | UDP `<port>` | 없음(`--port` 지정) | 임의 UDP 서비스. |

기본 로컬 포트가 쓰이는 중이면 `connect`가 다음 빈 포트로 옮기고 알려 줍니다(`local.port_tries`). `--port`로 준 포트는 옮기지 않습니다.

### 명령

| 명령 | 하는 일 |
| --- | --- |
| `id` | 이 PC의 기기 ID를 출력합니다. |
| `config` | 설정 파일 경로와 모든 키의 현재 값 · 받는 값 · 설명을 출력합니다. |
| `config --set <key>=<value>` | `settings.conf`의 설정 하나를 바꿉니다. 다른 줄은 그대로 둡니다. 모르는 키와 받지 않는 값은 거절하고 파일을 건드리지 않습니다. `net.relay_token`도 거절합니다(비밀 값이 셸 기록에 남지 않도록 — 파일에 직접 적습니다). 떠 있는 `expose`는 멈췄다가 다시 띄울 때까지 옛 설정으로 돕니다. `settings.conf`가 연결 파일(심볼릭 · 하드 링크)이면 거절합니다 — 그 자리에 보통 파일을 두세요. |
| `allow <peer-id> <service>[,...] [--for <시간>]` | 허용 목록 파일에 기기의 서비스를 더합니다. `--for 30m` · `2h` · `7d`처럼 주면 그 시간이 지나 스스로 만료되고, 열려 있던 세션도 그때 끊깁니다. |
| `revoke <peer-id> [<service>[,...]]` | 서비스를 뺍니다. 서비스를 주지 않으면 그 기기를 통째로 뺍니다. |
| `allowed` | 허용 목록 파일을 보여 줍니다. |
| `alias <name> <peer-id>` · `unalias <name>` · `aliases` | 이 PC에서 기기에 이름을 붙입니다. 이 표의 모든 `<peer-id>` 자리에 그 이름을 칠 수 있습니다(`nexa-link connect office rdp`). 이름은 a-z · 0-9 · `-`로 쓰고 글자로 시작하며, 이 PC에만 남습니다(설정 폴더의 `aliases.conf`). 상대 기기로 보내고, 허용 목록에 적고, 비교하는 것은 늘 기기 ID 전체입니다. 이름을 붙이지 않은 기기는 ID의 앞부분(6글자 이상)으로 칠 수 있습니다 — 이 PC가 이미 아는 기기(허용 목록 · 링크 · 이름 붙인 기기)일 때만이고, 두 기기에 맞으면 명령을 거절합니다. 이 PC가 아직 모르는 기기는 한 번은 ID 전체가 필요합니다. 이름이나 앞부분으로 치면 그것이 가리키는 기기를 표준 오류에 한 줄 보입니다(`office = nl…` · `proxy`는 보이지 않음). `expose --allow`는 ID 전체만 받습니다. `status` · `allowed` · `link` · `unlink`는 지금처럼 ID 전체를 찍고 줄 끝에 이름을 덧붙입니다(`  # office` — 링크의 상태를 읽는 스크립트는 마지막 낱말이 아니라 다섯째 낱말을 보세요). 창은 이름 붙인 기기를 `office (nl…)`로 보입니다. |
| `expose [--background] [--allow <peer-id>=<service>[,...]]...` | 허용된 기기에게 서비스를 엽니다. `--background`를 주면 콘솔 창 없이 · 터미널에 매이지 않게 띄우고, 답하면 돌아옵니다(`started <기기 ID>`). 터미널을 닫아도 계속 돕니다. 이때 출력은 보이지 않습니다 — 곧바로 끝났으면 그렇게 알리고 1로 끝납니다(까닭은 `--background` 없이 돌려 봅니다). `status` · `stop`과 함께 씁니다. |
| `connect <peer-id> <service> [--port <local-port>] [--addr <ip:port>]...` | 상대의 서비스를 이 PC의 loopback 포트로 가져옵니다. `rdp`일 때 `--rdp-file <경로>`를 주면 그 포트를 여는 `.rdp` 파일도 쓴다(주소만 · 사용자가 손본 파일은 덮어쓰지 않는다). |
| `proxy <peer-id> <service> [--addr <ip:port>]...` | 서비스를 표준 입출력으로 나릅니다(SSH `ProxyCommand`). |
| `ssh-config <peer-id> [<service>] [--name <alias>] [--addr <ip:port>]...` | `~/.ssh/config` 블록을 출력합니다. |
| `link <peer-id> <service> [--port <local-port>] [--addr <ip:port>]...` | 이 홈으로 떠 있는 `expose`에게 상대의 서비스를 이 PC의 loopback 포트로 가져와 계속 이어 두라고 맡깁니다(끊기면 스스로 다시 잇습니다). `connect`와 달리 둘째 프로그램이 필요 없고 에이전트의 릴레이 자리를 함께 쓰므로 들어오는 접속이 그대로 됩니다. 링크는 `unlink`할 때까지 갑니다 — 설정 폴더의 `links.conf`에 남아, 에이전트가 다시 뜨면 같은 포트로 되살아납니다. `link <peer-id> <service> 127.0.0.1:<포트> <상태>`를 찍습니다. 그 뒤의 상태는 `status`가 보입니다: `connecting` · `opening` · `direct` · `retrying`, 그리고 그 포트를 써 본 뒤에는 `refused`(상대가 이 기기나 서비스를 허용하지 않음) · `unavailable`(상대 PC에서 그 서비스가 꺼져 있음). `stopped`는 에이전트가 뜰 때 되살리지 못한 저장된 링크입니다(로컬 포트를 다른 프로그램이 쓰는 중) — 다음에 뜰 때 다시 해 봅니다. |
| `unlink <peer-id> [<service>]` | 링크를 거둡니다(서비스를 주지 않으면 그 기기로 가는 것 모두). 로컬 포트가 닫힙니다. |
| `open <peer-id> <service>` | 링크를 이 OS의 원격 프로그램으로 엽니다: Windows는 원격 데스크톱(`mstsc`), macOS는 `rdp`에 Windows App · `vnc`에 화면 공유. `opened <service> 127.0.0.1:<포트> (<상태>)`를 찍습니다. 그 밖의 조합(ssh · Linux · Windows의 vnc)은 아무것도 띄우지 않고 손으로 할 명령을 알려 줍니다. 링크가 먼저 있어야 합니다(`link`). Windows에서 출력을 파이프로 받는 스크립트는 원격 데스크톱 창이 닫힐 때까지 기다릴 수 있습니다. 실제 Windows PC에서는 아직 써 보지 않았고, macOS에서는 주소가 Windows App으로 이어지는 것까지만 확인했습니다(실제 세션은 아직). |
| `verify <peer-id>` | 이 기기와 그 상대의 안전번호를 출력합니다. 양쪽이 같은 숫자(다섯 자리 열두 묶음)를 보면 주고받은 ID가 중간에 바뀌지 않은 것입니다. |
| `status` | 이 홈으로 떠 있는 `expose`에게 기기 ID · 떠 있은 시간 · 프로그램 버전 · 릴레이 연결 상태 · 열린 세션 · 링크를 묻습니다 |
| `stop` | 이 홈으로 떠 있는 `expose`를 정상 종료시킵니다. 사라진 뒤에 `stopped`를 찍으므로 곧바로 같은 홈으로 다시 띄울 수 있습니다 `autostart` 정의로 띄운 `expose`는 실패했을 때만 다시 뜨고 `stop` 뒤에는 다시 뜨지 않습니다. 한 홈에는 `expose`가 하나만 뜹니다 — 둘째는 먼저 뜬 것이 끝날 때까지 거절됩니다. |
| `doctor` | 이 기기 쪽 망 상태(주소 · 릴레이)를 점검해 무엇이 문제이고 어떤 설정을 해 볼지 알려 줍니다. 문제가 있으면 1로 끝납니다. |
| `relay-id [<peer-id>]` | 기기 ID를 릴레이 서버의 허용 목록이 받는 표기로 출력합니다(생략하면 이 기기). |
| `autostart` | 로그인할 때 `expose`를 띄우는 이 OS의 정의(LaunchAgent · systemd 사용자 유닛 · `schtasks` 줄)를 출력합니다. 아무것도 설치하지 않습니다. |
| `autostart --enable` / `--disable` / `--state` | 로그인할 때 `expose`가 뜨게 합니다(`--enable` · 내 계정에만 · 관리자 권한 없이) · 되돌립니다(`--disable`) · `on`/`off`를 출력합니다(`--state`). 다음 로그인부터 적용됩니다 — 지금 띄우거나 내리지 않습니다. 등록한 뒤 프로그램을 옮기거나 지우면(예: 포터블 폴더) 로그인 항목은 옛 자리를 가리킨 채 남아 아무것도 뜨지 않습니다: 그때는 `--state`가 그 사실을 함께 알리고, 새 자리에서 `--enable`을 다시 하면 고쳐집니다. LaunchAgent 파일(macOS) · systemd 사용자 유닛과 `default.target.wants` 연결(Linux) · 내 레지스트리 `Run` 키의 값(Windows — `--background`를 붙여 적으므로 콘솔 창이 남지 않습니다. 로그인할 때 창이 잠깐 비칠 수 있고, 실제 로그인에서는 아직 보지 못했습니다. 앞 판이 적은 값은 `--enable`을 다시 해야 바뀝니다)을 씁니다. `--enable`과 함께 준 `--home` · `--bind` · `--relay`가 거기에 적힙니다. 개발 산출물(`target/` 아래)은 등록하지 않습니다. 쓰는 자리는 `autostart`가 출력한 정의를 손으로 두는 자리와 같습니다 — `--enable`은 거기에 고쳐 둔 정의를 덮어쓰고(덮었다고 알립니다) `--disable`은 지웁니다. `--state`는 그 파일이나 값이 있는지만 봅니다 — OS 설정에서 꺼 둔 로그인 항목(macOS의 로그인 항목 · Windows의 시작 앱)은 `on`으로 나옵니다. Windows에서는 명령 전체가 260자 안에 들어야 합니다. |
| `autostart --system` | 부팅할 때(로그인 전부터) `expose`를 띄우는 **시스템 서비스** 정의를 출력합니다 — RDP로 들어갈 PC에 필요합니다. LaunchDaemon · systemd 시스템 유닛(권한 없는 계정 · 샌드박스) · 부팅 때 도는 `schtasks` 작업과 방화벽 규칙. 아무것도 설치하지 않으며 등록은 관리자가 합니다. 서비스는 기기 공용 설정 폴더를 쓰고 `--system`으로 관리합니다(예: `sudo nexa-link --system allow <기기 ID> rdp`). 세 OS 모두 CI 러너에 실제 등록해 확인했으며, 실제 PC에서 재부팅 뒤 기동은 아직 확인하지 못했습니다. Windows는 Windows 서비스가 아니라 작업 스케줄러 작업이라 실패해도 다시 뜨지 않습니다. |
| `autostart --system --enable` · `--disable` · `--state` | **시스템 서비스**를 직접 등록해 띄우고, 해제하고, 등록돼 있는지(`on` / `off`) 봅니다 — 설치본이 하는 일과 같습니다. `--enable`과 `--disable`은 관리자 권한이 필요하고(`sudo` 또는 관리자 권한 명령 프롬프트) `--state`는 필요 없습니다 — 다만 Windows에서는 일반 사용자가 그 작업을 보지 못할 수 있고, 그때는 `off` 대신 알 수 없다고 알립니다. 서비스는 일반 사용자가 바꿀 수 있는 자리의 프로그램을 띄우지 않습니다. Linux: `/etc/systemd/system/nexa-link.service`를 씁니다(패키지의 유닛이 있으면 그것을 켭니다) — 프로그램은 root만 바꿀 수 있는 자리(예: `/usr/local/bin`)에 있어야 합니다. macOS: 역할 계정 `_nexalink`를 만들고 프로그램 사본을 `/opt/nexa-link/bin`에 두고 LaunchDaemon을 등록합니다. Windows: 프로그램 사본을 `%ProgramFiles%\Nexa Link`에 두고 설정 폴더를 관리자만 열게 한 뒤 부팅 때 도는 작업과 방화벽 규칙을 만듭니다. `--enable`을 다시 돌리면 새 옵션으로 서비스를 다시 띄웁니다. `--disable`은 서비스를 멈추고 등록을 지웁니다 — 기기 공용 설정 폴더(신원 · 허용 목록)는 남기고, 프로그램 사본(macOS · Windows)과 macOS의 계정도 남깁니다. |

공통 옵션: `--home <dir>`(설정 폴더 · 기본 = `NLINK_HOME`, 없으면 프로그램 옆의 `nexa-link-data` 폴더(있을 때), 없으면 사용자별 설정 폴더) · `--system`(시스템 서비스의 기기 공용 설정 폴더를 씀 — `/var/lib/nexa-link` · `/Library/Application Support/nexa-link` · `%ProgramData%\nexa-link` · 관리자 권한으로 · `--home`과 함께 못 씀) · `--bind <ip:port>`(터널 끝점의 로컬 UDP 주소 · 여러 번) · `--relay <url>`(랑데부 릴레이 · 여러 번 · 세션 데이터는 나르지 않음) · `-V` / `--version`.

## 보호의 기본선

다음은 끌 수 없습니다. 끄는 설정 자체가 없고, 시험이 이를 고정합니다.

- **상호 인증**: PC마다 자기 기기 키가 있고, 상대는 기기 ID로 식별합니다.
- **종단 간 암호화**: 두 에이전트 사이.
- **허용 목록**: 상대는 허용된 서비스에만 닿습니다. 모르는 기기 · 허용하지 않은 서비스는 거절합니다.
- **loopback 한정**: 접속 측의 로컬 리스너는 `127.0.0.1`에만 묶이고, 제공 측은 자기 loopback의 서비스에만 붙습니다.

허용 목록은 요청마다 다시 읽으므로 `allow` · `revoke`가 실행 중인 `expose`에 바로 반영됩니다. 열린 세션은 `acl.recheck_secs`(기본 5초)마다 다시 확인해 회수되면 닫습니다.

## 설정

설정은 설정 폴더(macOS `~/Library/Application Support/nexa-link` · Linux `$XDG_CONFIG_HOME/nexa-link` 또는 `~/.config/nexa-link` · Windows `%APPDATA%\nexa-link`)의 `settings.conf`에 있고, 같은 폴더에 `identity.key` · `allow.conf`(`link`를 쓰면 `links.conf`도)가 있습니다. 전체 목록은 `nexa-link config`로 봅니다. 대표 키:

| 키 | 기본값 | 뜻 |
| --- | --- | --- |
| `path.policy` | `direct-only` | 세션 데이터는 직접 경로로만 갑니다([PRIVACY.ko.md](PRIVACY.ko.md)의 UDP 예외 하나를 빼고). `limited`는 예약만 돼 있고 구현되지 않았습니다. |
| `net.relay` | 비어 있음 | 상대를 찾는 데 쓰는 랑데부 릴레이. `https://` 주소여야 하며, 평문 `http://`는 이 PC에 있는 릴레이(`http://127.0.0.1:…`)일 때만 받습니다. |
| `net.public_relay` | `off` | `on` = SosomLab이 운영하는 공용 릴레이로 상대를 찾습니다. `net.relay`가 비어 있을 때만 쓰입니다 — 거기에(또는 `--relay`로) 적은 릴레이가 그 자리를 대신합니다. 릴레이는 기기 ID와 IP 주소, 찾는 상대를 보지만 세션 내용은 읽을 수 없습니다([PRIVACY.ko.md](PRIVACY.ko.md)). `net.relay_token`은 여기로 보내지 않습니다. `nexa-link config`는 스위치를 적힌 대로 보이고 어느 릴레이를 뜻하는지 알려 줍니다. |
| `net.relay_token` | 비어 있음 | 릴레이에 보내는 접근 토큰(토큰을 가진 쪽만 받는 릴레이용). `https` 릴레이에서만 씁니다. `config`는 이 값을 보여 주지 않습니다. `config --set net.relay=…`(창의 릴레이 카드도 같음)로 릴레이 주소를 바꾸면 이 값은 지워집니다 — 옛 릴레이의 토큰이 새 주소로 가지 않게. 새 릴레이의 토큰은 편집기로 다시 적습니다. |
| `net.relay_quic_port` | `7842` | 릴레이가 주소 발견("밖에서 내 주소가 무엇으로 보이느냐")에 답하는 UDP 포트. 릴레이가 다른 포트를 쓸 때만 바꾸고, 릴레이가 주소 발견을 껐다면 `0`(묻지 않음)으로 둡니다: 답하지 않는 포트로 물으면 `expose`를 켠 뒤 약 3초가 지나야 릴레이로 찾을 수 있습니다(맞으면 1초 미만 · `connect`와 `proxy`는 느려지지 않습니다). `0`이면 릴레이에게서 공인 주소를 알아내지 못해 NAT 뒤에서 직접 경로를 열기 어려워질 수 있습니다. `net.relay`의 모든 릴레이에 같이 적용됩니다. |
| `audit.file` | 비어 있음 | `expose`가 접속 사건마다 한 줄(UTC 시각 · 전체 기기 ID · 서비스 · 결과 · 바이트)을 이 파일에 덧붙입니다. 상대 경로는 홈 폴더 기준입니다. 시스템 서비스의 설정 폴더로 `expose`를 root로 직접 띄우지 마십시오. 그 폴더는 서비스 계정의 것이라, 그 계정이 가리키는 경로에 root가 쓰게 됩니다. |
| `audit.max_bytes` | `1048576` | 기록 파일이 이 크기에 닿으면 `<파일>.1`로 넘기고 새로 시작합니다. |
| `mem.reclaim_idle_secs` | `5` | 통신이 이만큼(초) 멈추면 에이전트가 더 쓰지 않는 메모리를 OS에 돌려줍니다(`0` = 끔). |
| `quic.receive_window_bytes` | `4194304` | 연결 하나가 받았지만 아직 읽지 않은 채 둘 수 있는 바이트(모든 스트림 합 · `0` = 상한 없음). 핸드셰이크만 마친 기기가 붙들 수 있는 메모리의 상한입니다. |
| `quic.max_streams` | `64` | 상대가 한 연결에 함께 열 수 있는 스트림 수(터널을 지나는 TCP 연결 하나가 스트림 하나를 씁니다). |
| `net.bind` | 비어 있음 | 터널 끝점의 로컬 UDP 주소. |
| `net.external_addr` | 비어 있음 | 밖에서 이 기기에 닿는 주소(`ip:port` · 쉼표로 구분): 공인 주소나 공유기에서 손으로 넘긴 포트. 기기가 스스로 찾은 주소와 함께 상대에게 직접 경로 후보로 알립니다 — 주소를 알아내려고 서버를 쓸 필요가 없습니다. 다만 두 기기가 처음 만나는 길은 여전히 릴레이나 `--addr`입니다 — 넘긴 주소를 `--addr`에 직접 적는다면 이 키는 필요 없습니다. `net.bind`로 포트를 고정해서 함께 씁니다. 그 주소가 정말 이 기기에 닿는지는 프로그램이 확인하지 않습니다. |
| `net.initial_mtu` | `1280` | 연결이 처음 쓰는 패킷 크기(UDP 본문 · 바이트). 더 큰 크기는 스스로 찾습니다. 작은 패킷만 지나가는 망(일부 VPN 안 · 일부 PPPoE 회선)에서 큰 전송이 느리면 `1200`으로 해 보세요. 대신 처음에는 RDP의 UDP 패킷이 실리지 않아 RDP가 TCP로만 시작할 수 있습니다. |
| `acl.recheck_secs` | `5` | 열린 세션을 허용 목록과 다시 대조하는 간격(초). |
| `quic.max_conns_per_peer` | `16` | 기기 하나가 함께 맺어 둘 수 있는 연결 수(`connect` · `proxy` 한 번 실행이 연결 하나). 넘치는 연결은 곧바로 닫습니다. |
| `acl.max_unknown_conns` | `4` | **허용 목록에 없는 기기들**이 모두 합쳐 함께 맺어 둘 수 있는 연결 수. 허용된 기기는 세지 않으므로 모르는 기기가 자리를 차지해 밀어낼 수 없습니다. `0` = 허용되지 않은 기기는 "허용 안 됨" 응답 없이 끊깁니다. |
| `acl.silent_deny` | `off` | `on` = 허용되지 않은 요청에 거절 응답을 보내지 않고 스트림만 끊습니다. 상대는 "허용 안 됨"과 네트워크 장애를 구분하지 못합니다. 이쪽 기록에는 남습니다. |
| `acl.hours` | 비어 있음 | `expose`가 하루 중 이 시간대에만 접속을 받습니다. 예: `09:00-18:00+09:00`(시간대 차이를 안 적으면 UTC · 자정을 넘겨도 됩니다). 시간대가 끝나면 열린 세션도 끊깁니다. 시간대 차이는 고정값이라 서머타임을 따라가지 않습니다. |
| `connect.reconnect_max_secs` | `30` | 터널이 끊겼을 때 재연결 시도 사이의 최대 대기(초 · 0 = 재연결 없이 끝냄). |
| `connect.redial_on_change` | `off` | `on`: `connect`나 링크가 재연결을 기다리는 동안 망이 달라지면(새 로컬 주소 · 릴레이가 다시 붙음) 남은 대기를 채우지 않고 최소 1초 뒤에 다시 겁니다. 대기 길이는 전처럼 늘어나고, 살아 있는 연결은 건드리지 않습니다. 실제 망에서 재기 전이라 기본은 꺼짐입니다. |
| `udp.direct_guard` | `selected` | `selected`는 직접 경로가 선택돼 있는 동안 UDP를 보내고, `strict`는 릴레이 경로가 열려 있지 않을 때만 보냅니다. |
| `quic.congestion` | `bbr` | 혼잡 제어(`default` · `cubic` · `newreno` · `bbr`). |

## 실측

macOS PC 한 대의 loopback과 망 흉내(`scripts/netem.sh`)에서 잰 값입니다. 실제 망 실측이 아니며, 그것은 아직입니다.

| 항목 | 결과 |
| --- | --- |
| 릴리스 실행 파일 크기 | 약 4 MB(3.99 MB) |
| 상주 메모리 · 유휴 `expose` | 약 3.7 MB |
| 부하 뒤 상주 메모리 | 약 11.5 MB |
| 터널이 더하는 왕복 지연(중앙값) | 약 0.17 ms · 20 Mbps 부하 중에도 같음 · 포화 전송 중 약 12 ms |
| 터널 처리량(loopback) | 약 450 Mbps |
| 전송 중 릴레이를 지난 양(릴레이 구성 · 같은 PC의 시험용 릴레이) | 탐침 패킷 0~4.3 KB(보낸 8 MiB의 0.05% 이하 · 세션 데이터 아님) · 연결 준비에 약 11~16 KB · 유휴 5초에 약 30바이트 |
| 망 흉내 · 왕복 50 ms · 50 Mbps | 35 Mbps · 대량 전송 중 작은 왕복 초과분 약 1.5 ms(BBR) · 손실 1%에서 7 Mbps |
| 망 흉내 · 손실 3% · 10 ms 간격 흐름의 90분위 | UDP 데이터그램 52.3 ms · TCP 스트림 104.9 ms |

`scripts/measure.sh`가 `scripts/budget.conf`의 예산을 지킵니다.

## 개발

개발 문서는 한국어입니다: [docs/README.md](docs/README.md)(색인) · [docs/STATUS.md](docs/STATUS.md)(현황) · [docs/18-build-and-test.md](docs/18-build-and-test.md)(빌드 · 시험).

```bash
bash scripts/gate.sh quick   # 형식 · clippy(호스트 · Windows · Linux) · 시험 · 스모크
bash scripts/gate.sh full    # + 릴레이 시험 · 릴리스 크기 · 예산 대조
bash scripts/measure.sh      # loopback 측정 → scripts/budget.conf 대조
bash scripts/netem.sh        # 망 흉내(기본 왕복 50 ms · 50 Mbps · --delay-ms · --mbps · --loss-pct)
bash scripts/e2e-ssh.sh      # 실제 ssh 클라이언트로 터널 확인
```

게이트는 요약을 찍고 판정 줄 하나로 끝납니다(`★ GATE OK(quick)` 또는 실패한 단계 이름이 붙은 실패 줄).

크레이트: `nlink-core`(신원 · 허용 목록 · 경로 정책 · 서비스 표 · OS · 런타임 의존 없음) · `nlink-iroh`(iroh 위의 전송 어댑터 · QUIC · 홀펀칭) · `nlink-plat`(OS 결합 — 홈 폴더 · 파일 권한 · 제어 통로 · 신호 · 자동 시작) · `nlink-agent`(스트림 중계 · 터널 제공 · 설정) · `nexa-link`(명령줄 프로그램).

## 개인정보

Nexa Link는 개발자에게 아무것도 보내지 않고, 내가 설정하지 않은 서버를 쓰지 않습니다. 네트워크로 보내는 것 전부와 받는 쪽, 덜 보내는 방법은 [PRIVACY.ko.md](PRIVACY.ko.md)에 있습니다([영어 원본](PRIVACY.md)).

## 라이선스

[PolyForm Noncommercial 1.0.0](LICENSE.md) — 개인·비상업 무료, 상업적 사용은 별도 라이선스. ([한국어](LICENSE.ko.md))

Copyright (c) 2026 SosomLab.
