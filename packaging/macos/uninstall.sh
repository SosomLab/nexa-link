#!/bin/sh
# Removes Nexa Link: stops the system service and deletes the installed files.
# The device identity and allow list (/Library/Application Support/nexa-link) are kept so a
# reinstall is the same device; pass --purge to delete them too.
# Usage: sudo /usr/local/share/nexa-link/uninstall.sh [--purge]
if [ "$(id -u)" != "0" ]; then
  echo "run with sudo" >&2
  exit 1
fi
LABEL=com.sosomlab.nexa-link.system
/bin/launchctl bootout "system/${LABEL}" >/dev/null 2>&1 || true
rm -f "/Library/LaunchDaemons/${LABEL}.plist" /usr/local/bin/nexa-link
rm -rf /usr/local/share/nexa-link
/usr/sbin/pkgutil --forget com.sosomlab.nexa-link >/dev/null 2>&1 || true
if [ "$1" = "--purge" ]; then
  rm -rf "/Library/Application Support/nexa-link"
fi
echo "nexa-link removed"
