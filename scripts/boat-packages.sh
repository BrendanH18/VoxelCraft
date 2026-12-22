#!/usr/bin/env bash
# Install missing Ubuntu packages inside Boat. Keep stdout for the caller.
set -euo pipefail
if ! command -v sfw >/dev/null; then
    npm install -g sfw >&2
fi
missing=()
for package in "$@"; do
    if ! dpkg-query -W -f='${Status}' "$package" 2>/dev/null | grep -q "install ok installed"; then
        missing+=("$package")
    fi
done
if [ "${#missing[@]}" = 0 ]; then exit 0; fi

echo "boat-check: Socket Firewall Free does not cover apt-get, even when wrapped." >&2
# The first run creates the npm wrapper's cache. If sudo creates it,
# later checks can't refresh the firewall when the warm snapshot ages.
sfw --version >&2
# The proxy rejects plain HTTP, which bare Boat images list, some through a
# mirror file and some as the archive's own address. Use the signed Ubuntu
# archive over HTTPS without editing system sources.
sources=$(mktemp --suffix=.sources)
trap 'rm -f -- "$sources"' EXIT
sed -E -e 's#mirror\+file:/etc/apt/boat-mirrors\.txt#https://archive.ubuntu.com/ubuntu/#g' \
    -e 's#http://(archive|security)\.ubuntu\.com/ubuntu/?#https://\1.ubuntu.com/ubuntu/#g' \
    /etc/apt/sources.list.d/ubuntu.sources >"$sources"
chmod 644 "$sources"
apt_args=(-o "Dir::Etc::sourcelist=$sources" -o "Dir::Etc::sourceparts=-" -o APT::Update::Error-Mode=any)
sudo env PATH="$PATH" sfw apt-get "${apt_args[@]}" update -qq --no-list-cleanup --allow-releaseinfo-change >&2
sudo env PATH="$PATH" DEBIAN_FRONTEND=noninteractive NEEDRESTART_SUSPEND=1 \
    sfw apt-get "${apt_args[@]}" install -y -qq "${missing[@]}" >/dev/null
