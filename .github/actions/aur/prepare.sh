#!/usr/bin/env bash
set -euo pipefail

action=$(cd "$(dirname "$0")" && pwd)
recipe=$(cd "$RECIPE" && pwd)
mounts=(-v "$action:/action:ro" -v "$recipe:/recipe")
[ -z "$FILES" ] || mounts+=(-v "$(cd "$FILES" && pwd):/files:ro")

docker run --rm "${mounts[@]}" ${AUR_DOCKER_OPTIONS:-} archlinux:base-devel bash /action/build.sh
python3 "$action/check.py" "$recipe" "$PACKAGE" "$VERSION" ${FILES:+"$FILES"}
