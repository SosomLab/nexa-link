#!/bin/sh
# Removes Nexa Link: stops the system service and deletes the installed files.
# The device identity and allow list (/Library/Application Support/nexa-link) and the service
# account are kept so a reinstall is the same device; pass --purge to delete them too.
# Usage: sudo /opt/nexa-link/uninstall.sh [--purge]
if [ "$(id -u)" != "0" ]; then
  echo "run with sudo" >&2
  exit 1
fi
LABEL=com.sosomlab.nexa-link.system
/bin/launchctl bootout "system/${LABEL}" >/dev/null 2>&1 || true
rm -f "/Library/LaunchDaemons/${LABEL}.plist"
# Remove the command-line link only if it is ours.
if [ "$(/usr/bin/readlink /usr/local/bin/nexa-link 2>/dev/null)" = "/opt/nexa-link/bin/nexa-link" ]; then
  rm -f /usr/local/bin/nexa-link
fi
if [ "$1" = "--purge" ]; then
  rm -rf "/Library/Application Support/nexa-link"
  /bin/sh /opt/nexa-link/account.sh delete
fi
rm -rf /opt/nexa-link
/usr/sbin/pkgutil --forget com.sosomlab.nexa-link >/dev/null 2>&1 || true
echo "nexa-link removed"
