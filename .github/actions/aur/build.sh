#!/usr/bin/env bash
set -euo pipefail

pacman -Syu --noconfirm --needed base-devel >&2
useradd -m builder
build=$(mktemp -d)
cp /recipe/PKGBUILD "$build/"
find /recipe -maxdepth 1 -name '*.install' -exec cp {} "$build/" \;
chown -R builder "$build"
cd "$build"
as_builder() { runuser -u builder -- "$@"; }

as_builder makepkg --printsrcinfo >.SRCINFO
if [ -d /files ]; then
    while read -r name url; do
        for file in "$name" "${url##*/}"; do
            [ ! -f "/files/$file" ] || install -o builder "/files/$file" "$name"
        done
    done < <(sed -nE 's/^\tsource(_\w+)? = //p' .SRCINFO | awk -F:: '{ url = $NF; name = $1; if (NF == 1) sub(/.*\//, "", name); print name, url }')
fi

while read -r name; do
    if pacman -Sp "$name" >/dev/null 2>&1; then
        pacman -S --noconfirm --needed --asdeps "$name" >&2
    else
        echo "Arch does not carry $name, so it must be in the AUR first"
    fi
done < <(sed -nE "s/^\t(make|check)?depends(_$(uname -m))? = ([^<>=]+).*/\3/p" .SRCINFO)

as_builder makepkg --nodeps --noconfirm >&2
mapfile -t built < <(as_builder makepkg --packagelist | grep -v -- '-debug-')
pacman -Udd --noconfirm "${built[@]}" >&2
pacman -Qlp "${built[@]}" | awk '!/\/$/ { print $2 }'

install -m 644 --owner="$(stat -c %u /recipe)" --group="$(stat -c %g /recipe)" .SRCINFO /recipe/.SRCINFO
