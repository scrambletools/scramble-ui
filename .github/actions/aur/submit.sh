#!/usr/bin/env bash
set -euo pipefail

action=$(cd "$(dirname "$0")" && pwd)
[ -n "$AUR_SSH_KEY" ] || { echo 'Refused: AUR_SSH_KEY is not set' >&2; exit 1; }
[[ $PACKAGE =~ ^[a-z0-9][a-z0-9@._+-]*$ ]] || { echo "Refused: $PACKAGE is not a package name" >&2; exit 1; }
python3 "$action/check.py" "$RECIPE" "$PACKAGE" "$VERSION"

command -v ssh >/dev/null || { sudo apt-get update -q && sudo apt-get install -qy openssh-client; } >&2

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(umask 077 && printf '%s\n' "$AUR_SSH_KEY" >"$work/key")
export GIT_SSH_COMMAND="ssh -i '$work/key' -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile='$action/known_hosts'"
git clone --quiet "${AUR_REMOTE:-ssh://aur@aur.archlinux.org}/$PACKAGE.git" "$work/aur"
find "$work/aur" -maxdepth 1 -name '*.install' -delete
cp "$RECIPE/PKGBUILD" "$RECIPE/.SRCINFO" "$work/aur/"
find "$RECIPE" -maxdepth 1 -name '*.install' -exec cp {} "$work/aur/" \;
cd "$work/aur"
git add -A
if git diff --cached --quiet; then
    echo "The AUR has $PACKAGE $VERSION already"
    exit 0
fi
git --no-pager diff --cached
git -c user.name='Scramble Tools' \
    -c user.email='162384439+scrambletoolsdev@users.noreply.github.com' \
    commit --quiet -m "$PACKAGE $VERSION"
git push --quiet origin HEAD:master
echo "Sent $PACKAGE $VERSION to the AUR"
