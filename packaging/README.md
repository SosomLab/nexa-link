# packaging — 설치본

골격은 형제 저장소(`../nexa-sql` · `../nexa-dir3` · `../nexa-beep`의 `packaging/`)의 공통분을 따른다: OS별 폴더 + 공용 `lib.sh` · 버전의 원천은 `Cargo.toml` · 산출물은 `target/packaging/` · 포장 도구는 OS 기본 도구(`dpkg-deb` · `pkgbuild`)를 직접 쓴다.

| OS | 스크립트 | 산출물 | 설치하면 |
| --- | --- | --- | --- |
| Linux | `linux/build-deb.sh`(+ `postinst` · `prerm` · `postrm`) | `nexa-link_<버전>_<arch>.deb` | `/usr/bin/nexa-link` · systemd 시스템 유닛 등록 + 기동 |
| macOS | `macos/build-pkg.sh`(+ `scripts/preinstall` · `postinstall` · `account.sh` · `uninstall.sh`) | `nexa-link-<버전>-macos-<arch>.pkg` | `/opt/nexa-link/bin/nexa-link`(root만 쓰는 자리 · `/usr/local/bin`에는 명령줄용 연결만) · 역할 계정 `_nexalink` 생성 · LaunchDaemon 등록 + 기동(DR-22) |
| Windows | `windows/build-zip.sh`(+ `install.cmd` · `uninstall.cmd`) | `nexa-link-<버전>-windows-<arch>.zip`(arm64는 CI 실험 작업 — 지원 대상 아님) | `%ProgramFiles%\Nexa Link` · 부팅 작업 + 방화벽 규칙 + 공용 폴더 권한 |
| 3-OS(포터블) | `portable/build-portable.sh`(+ `PORTABLE.txt` · `data-README.txt`) | `nexa-link-<버전>-<os>-<arch>-portable.tar.gz`(Windows는 `.zip`) | 설치하지 않는다 — 풀어서 그 자리에서 실행 · 옆의 `nexa-link-data/`가 설정 폴더(서비스 등록 · 관리자 권한 없음) |

규칙:

- **서비스 정의는 손으로 쓴 사본을 두지 않는다.** 유닛 · plist · 등록 명령 줄은 프로그램이 낸 글 그대로다(`nexa-link autostart --system [--program <설치될 경로>]`) — 정의를 고치면 설치본도 같이 바뀐다.
- **제거는 신원을 남기고, 완전 제거는 지운다.** `dpkg --remove` / `uninstall.sh` / `uninstall.cmd`는 기기 신원과 허용 목록(기기 공용 폴더)을 남겨 다시 설치해도 같은 기기다. `--purge` · `/purge`가 그것까지 지운다.
- **패키지에 박히는 글은 영어**(설명 · 설치 스크립트의 안내 · docs/16 §5).
- **검증은 CI 러너에서 실제로 설치해 본다**: `scripts/system-service-<os>.sh`에 `NLINK_PKG=<설치본>`을 주면 설치 → 서비스 응답 → 터널 왕복 → 제거 → 잔여 0을 확인한다(개인 PC에서는 돌리지 않는다 — `NLINK_CI_SYSTEM=1` 필요). 로컬 게이트(`gate.sh full`의 `package` 단계)는 만들기까지만 한다.
- **포터블 묶음은 설치본과 따로 둔다.** 설치 zip에 표지 폴더(`nexa-link-data/`)를 섞으면 설치하려던 사람의 설정 폴더가 바뀐다. 묶음 스크립트는 만든 것을 풀어 실제로 돌려 본다(신원이 옆 폴더에 생기고 가짜 사용자 폴더는 비어 있는지).
- **Mac은 아키텍처별 묶음이다**(유니버설 아님). `NLINK_TARGET=x86_64-apple-darwin`(또는 `aarch64-apple-darwin`)을 주면 포터블 묶음을 그 대상으로 교차 빌드한다 — CI는 Apple Silicon 러너에서 Intel용도 만들어 돌려 본다. 이 기기에서 돌지 않는 대상은 `NOT RUN` 줄을 내고 만들기만 한다.
- **Fedora 계열 설치본(`linux/build-rpm.sh` · `linux/nexa-link.spec`)**: .deb와 같은 내용(`lib.sh`의 `pkg_stage_linux`)을 rpmbuild로 포장한다 · 자산 이름 `nexa-link-<version>-1.x86_64.rpm` · 설치하면 서비스 등록 · 기동, 지워도 신원은 남는다(rpm에는 purge가 없다 — `/var/lib/nexa-link`를 손으로 지운다) · 라이선스와 제3자 고지문은 `%license`(문서를 빼고 설치하는 설정에서도 놓인다). 확인 = `scripts/rpm-check.sh <rpm>`(Docker — Fedora · Rocky Linux 9 컨테이너에 설치: systemd 없이 한 번, systemd가 도는 컨테이너에서 서비스 기동 · 응답 · 제거 · 재설치까지 · 판정 줄 `★ RPM-CHECK OK`). CI와 릴리스 작업의 Linux 단계가 만들고 확인한다.
- **패키지 매니저(`homebrew/` · `winget/` · `choco/` · `render-manifests.sh`)**: 릴리스에 붙은 파일을 가리키는 정의의 틀과 그것을 채우는 스크립트(체크섬은 자산에서 계산 · 판정 줄 `★ MANIFESTS OK`). 릴리스 작업이 끝나면 `.github/workflows/publish-packages.yml`이 Homebrew 탭(`kiros33/homebrew-tap` · `TAP_TOKEN`만 있으면 자동) · Chocolatey(저장소 변수 `CHOCO_PUSH=true`) · winget(`WINGET_PUBLISH=true`)에 낸다. 세 채널 모두 **명령줄 프로그램만** 놓는다(서비스 등록 없음). Homebrew는 포터블 tar.gz에서 실행 파일만 꺼내고, Windows 두 채널은 설치 zip의 실행 파일을 쓴다 — 포터블의 표지 폴더(`nexa-link-data`)가 함께 놓이면 신원이 패키지 폴더에 생겨 판을 올릴 때 사라진다. 출처 = `../nexa-beep`의 beepd 게시.
- **릴레이 서버(`relay/`)**: 직접 운영하려는 사람을 위한 `iroh-relay` 1.7.0의 설정 본보기 · systemd 서비스 정의 · 밖에서 보는 점검 스크립트 · 안내문(영어 · DR-29). 실행 파일은 싣지 않는다(iroh 릴리스에서 받아 해시를 대조한다). 설치본 · 포터블 묶음에는 들어가지 않는다 — 저장소에서 본다. 근거와 판단은 [docs/19](../docs/19-relay-operations.md).
- **아직 없는 것**: 코드 서명 · 공증(개발자 인증서 필요) · aarch64용 rpm · Windows 설치기(MSI/NSIS) · macOS 유니버설 · 오래된 glibc용 빌드(지금 하한 = 빌드한 러너의 glibc).
- **릴리스**: 버전 태그(`v<Cargo.toml의 version>`)를 올리면 `.github/workflows/release.yml`이 위 스크립트로 3-OS 설치본과 포터블 묶음을 만들고, 러너에 실제로 설치해 본 뒤, `SHA256SUMS`와 함께 GitHub 릴리스에 정식 릴리스로 붙인다(DR-32). 릴리스 글 = `RELEASE-NOTES.md`(영어). 태그는 사용자 승인 뒤에만 올린다(DR-5).
