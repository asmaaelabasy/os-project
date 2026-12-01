#!/bin/sh
# Removes everything install.sh added. Run: sudo ./uninstall.sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "Please run with sudo: sudo ./uninstall.sh" >&2
    exit 1
fi

rm -f /usr/local/bin/lpm
rm -f /usr/local/share/applications/lpm.desktop
rm -f /usr/local/share/applications/lpm-admin.desktop

echo "LPM removed."
