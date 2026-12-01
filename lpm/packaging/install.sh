#!/bin/sh
# Installs LPM for every user on this machine. Run: sudo ./install.sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "Please run with sudo: sudo ./install.sh" >&2
    exit 1
fi

cd "$(dirname "$0")"

# The program. The launchers and the administrator relaunch use this exact path.
install -D -m 755 lpm /usr/local/bin/lpm

# The app-menu launchers ("LPM" and "LPM (Administrator)").
install -D -m 644 lpm.desktop /usr/local/share/applications/lpm.desktop
install -D -m 644 lpm-admin.desktop /usr/local/share/applications/lpm-admin.desktop

echo "LPM installed. Start it with: lpm   (or from the app menu)"
echo "To remove it later: sudo ./uninstall.sh"
