#!/usr/bin/env bash
# Checks a Nexa Link relay from outside: the HTTPS health answer, and how long the certificate lasts.
# It does not check UDP 7842 (address discovery); `nexa-link doctor` on a device set to use the relay does.
#
#   bash check.sh relay.example
set -u
HOST="${1:-}"
if [ -z "${HOST}" ]; then
  echo "usage: bash check.sh <relay host name>" >&2
  exit 2
fi
FAIL=0
BODY="$(curl -fsS --max-time 10 "https://${HOST}/healthz" 2>&1)" || { echo "FAIL healthz: ${BODY}"; FAIL=1; }
if [ "${FAIL}" -eq 0 ]; then
  case "${BODY}" in
    *'"status":"ok"'*) echo "PASS healthz: ${BODY}" ;;
    *) echo "FAIL healthz: unexpected answer: ${BODY}"; FAIL=1 ;;
  esac
fi
if command -v openssl >/dev/null 2>&1; then
  END="$(echo | openssl s_client -connect "${HOST}:443" -servername "${HOST}" 2>/dev/null \
    | openssl x509 -noout -enddate 2>/dev/null | cut -d= -f2)"
  if [ -n "${END}" ]; then
    echo "INFO certificate valid until: ${END}"
  else
    echo "FAIL certificate: could not read it"; FAIL=1
  fi
fi
if [ "${FAIL}" -eq 0 ]; then echo "RELAY OK"; else echo "RELAY NOT OK"; fi
exit "${FAIL}"
