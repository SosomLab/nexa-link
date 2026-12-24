#!/bin/sh
# Creates or deletes the role account the Nexa Link system service runs as. Run as root.
# Usage: account.sh create | delete
# A role account: hidden, no login shell, no password, no home of its own.
NAME=_nexalink
DSCL=/usr/bin/dscl
taken() {
  "$DSCL" . -list "$1" "$2" 2>/dev/null | /usr/bin/awk '{print $2}' | /usr/bin/grep -qx "$3"
}
case "${1:-}" in
create)
  # Complete already? (dscl reports success for a record that exists but lacks the key, so look at the values.)
  have_uid="$("$DSCL" . -read "/Users/$NAME" UniqueID 2>/dev/null | /usr/bin/awk '/^UniqueID:/ {print $2}')"
  have_gid="$("$DSCL" . -read "/Groups/$NAME" PrimaryGroupID 2>/dev/null | /usr/bin/awk '/^PrimaryGroupID:/ {print $2}')"
  if [ -n "$have_uid" ] && [ -n "$have_gid" ] && /usr/bin/id "$NAME" >/dev/null 2>&1; then exit 0; fi
  # Half-made by an interrupted run: start over.
  "$DSCL" . -delete "/Users/$NAME" >/dev/null 2>&1
  # The same number for the user and its group, from the range macOS keeps for role accounts.
  id=450
  while [ "$id" -lt 500 ]; do
    if ! taken /Users UniqueID "$id" && ! taken /Groups PrimaryGroupID "$id"; then break; fi
    id=$((id + 1))
  done
  [ "$id" -lt 500 ] || { echo "nexa-link: no free account number between 450 and 499" >&2; exit 1; }
  gid="$have_gid"
  if [ -z "$gid" ]; then
    gid="$id"
    "$DSCL" . -delete "/Groups/$NAME" >/dev/null 2>&1
    "$DSCL" . -create "/Groups/$NAME" || exit 1
    "$DSCL" . -create "/Groups/$NAME" PrimaryGroupID "$gid" || exit 1
    "$DSCL" . -create "/Groups/$NAME" RealName "Nexa Link service"
    "$DSCL" . -create "/Groups/$NAME" Password "*"
  fi
  "$DSCL" . -create "/Users/$NAME" || exit 1
  "$DSCL" . -create "/Users/$NAME" UniqueID "$id" || exit 1
  "$DSCL" . -create "/Users/$NAME" PrimaryGroupID "$gid" || exit 1
  "$DSCL" . -create "/Users/$NAME" UserShell /usr/bin/false
  "$DSCL" . -create "/Users/$NAME" NFSHomeDirectory /var/empty
  "$DSCL" . -create "/Users/$NAME" RealName "Nexa Link service"
  "$DSCL" . -create "/Users/$NAME" Password "*"
  "$DSCL" . -create "/Users/$NAME" IsHidden 1
  /usr/bin/id "$NAME" >/dev/null 2>&1 || { echo "nexa-link: the account $NAME was not created" >&2; exit 1; }
  ;;
delete)
  "$DSCL" . -delete "/Users/$NAME" >/dev/null 2>&1
  "$DSCL" . -delete "/Groups/$NAME" >/dev/null 2>&1
  if /usr/bin/id "$NAME" >/dev/null 2>&1; then
    echo "nexa-link: the account $NAME could not be deleted" >&2
    exit 1
  fi
  exit 0
  ;;
*)
  echo "usage: account.sh create | delete" >&2
  exit 2
  ;;
esac
