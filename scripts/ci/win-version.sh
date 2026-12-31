#!/usr/bin/env bash
# Windows 실행 파일에 버전 정보가 들어갔는지 읽어 알린다(T-92 ⑧ · packaging/windows/winres.rs).
# 빌드는 리소스 컴파일러가 없으면 조용히 건너뛰므로 여기서 본다. 판정하지 않는다 — 비어 있으면 경고 줄만 낸다
# (러너에 rc.exe가 늘 있는지 지켜본 뒤 판정으로 올린다). 쓰임: win-version.sh <exe>...
set -u
case "$(uname -s)" in MINGW*|MSYS*) ;; *) echo "SKIP: needs Windows (Git Bash)"; exit 0 ;; esac
for exe in "$@"; do
  win="$(cygpath -w "$exe")"
  info="$(powershell -NoProfile -Command "\$v=(Get-Item '$win').VersionInfo; \"\$(\$v.ProductName)|\$(\$v.FileVersion)|\$(\$v.OriginalFilename)\"" | tr -d '\r')"
  echo "version info: $exe -> $info"
  case "$info" in
    "Nexa Link|"*"|$(basename "$exe")") ;;
    *) echo "::warning::$exe has no version resource (expected ProductName=Nexa Link, OriginalFilename=$(basename "$exe"))" ;;
  esac
done
exit 0
