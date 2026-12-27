# RPM 명세 — 이미 만든 실행 파일을 스테이징에서 담기만 한다(.deb와 같은 내용 · packaging/lib.sh의 pkg_stage_linux).
# build-rpm.sh가 넘기는 매크로: _version · _stagedir(그 아래에 usr/ 가 있다).
# 출처 = ../nexa-beep/packaging/linux/nexa-beep.spec. 디버그 정보 추출과 다시 strip은 끈다(Rust 실행 파일을
# rpm이 다시 만지지 않게). 패키지에 박히는 글은 영어다(docs/16 §5).
%global debug_package %{nil}
%global __strip /bin/true
%global __os_install_post %{nil}

Name:           nexa-link
Version:        %{_version}
Release:        1
Summary:        Peer-to-peer tunnel for RDP, Screen Sharing, SSH, and PowerShell
License:        PolyForm-Noncommercial-1.0.0
URL:            https://github.com/SosomLab/nexa-link
# glibc의 하한은 rpm이 실행 파일에서 스스로 읽는다(자동 의존성).
Requires:       systemd

%description
No port forwarding or VPN required. An agent on each PC punches a direct
path between them; you connect your usual remote-desktop or SSH client to
a local port.

Installing this package registers and starts a system service (expose)
that runs as an unprivileged account. Nobody can connect until you allow a
device:  sudo nexa-link --system allow <peer-id> <service>

Free for personal and noncommercial use (PolyForm Noncommercial 1.0.0).

%prep
# no sources: the staged files are copied as they are

%build

%install
rm -rf %{buildroot}
mkdir -p %{buildroot}
cp -a %{_stagedir}/usr %{buildroot}/

# $1 = how many versions of the package are installed once the step is over.
# A fresh install enables and starts the service; an upgrade restarts it only if it was running
# (an administrator who disabled the service keeps it disabled).
%post
if [ -d /run/systemd/system ]; then
  systemctl daemon-reload || :
  if [ "$1" -eq 1 ]; then
    if systemctl enable --now nexa-link.service; then
      echo "nexa-link: the system service is running. Nobody can connect until you allow a device:"
    else
      echo "nexa-link: the system service did not start (sudo systemctl status nexa-link). Once it runs, allow a device:"
    fi
    echo "  sudo nexa-link --system id"
    echo "  sudo nexa-link --system allow <peer-id> <service>"
  fi
fi

%preun
if [ "$1" -eq 0 ] && [ -d /run/systemd/system ]; then
  systemctl disable --now nexa-link.service || :
fi

# Removing the package keeps the device identity and allow list (/var/lib/nexa-link), so a
# reinstall is the same device. Delete that folder yourself to forget them.
%postun
if [ -d /run/systemd/system ]; then
  systemctl daemon-reload || :
  if [ "$1" -ge 1 ]; then
    systemctl try-restart nexa-link.service || :
  fi
fi

%files
%{_bindir}/nexa-link
%{_prefix}/lib/systemd/system/nexa-link.service
# 라이선스와 제3자 고지문은 %license로 둔다 — 문서를 빼고 설치하는 설정(컨테이너 이미지의 `tsflags=nodocs`)에서도
# 프로그램과 함께 놓여야 한다.
%license %{_docdir}/nexa-link/LICENSE.md
%license %{_docdir}/nexa-link/LICENSE.ko.md
%license %{_docdir}/nexa-link/THIRD-PARTY.txt
%license %{_docdir}/nexa-link/copyright
%doc %{_docdir}/nexa-link/README.md
%doc %{_docdir}/nexa-link/PRIVACY.md
%doc %{_docdir}/nexa-link/PRIVACY.ko.md
