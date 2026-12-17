#!/usr/bin/env bash
# Take the reference pictures at one quality, and measure the GPU for each.
# Usage: scripts/shots.sh [quality] [out-dir]. Set RUN="xvfb-run -a" without a display, and
# MEASURE=0 to skip the measurements.
set -euo pipefail
quality=${1:-high}
out=${2:-shots/$quality}
studio=${STUDIO:-target/release/fauna-studio}
mkdir -p "$out"

views=(
  "forest|--scene forest --pitch 8 --yaw 30"
  "forest-backlit|--scene forest --pitch 8 --yaw 30 --sun 210 20"
  "meadow|--scene meadow --pitch 12"
  "desert|--scene land --at 720 2640 --pitch 10 --yaw 200"
  "taiga-far|--scene land --at 0 0 --pitch 6 --yaw 0"
  "golden-hour|--scene land --at 200 -300 --pitch 6 --yaw 40 --sun 220 7"
  "night|--scene land --at 200 -300 --pitch 6 --yaw 40 --night"
  "oak|--species oak --pitch 6"
)

for view in "${views[@]}"; do
  name=${view%%|*}
  read -ra options <<<"${view#*|}"
  ${RUN:-} "$studio" --bare --quality "$quality" "${options[@]}" --screenshot "$out/$name.png"
  if [ "${MEASURE:-1}" != 0 ]; then
    echo "== $name"
    ${RUN:-} "$studio" --bare --quality "$quality" "${options[@]}" --measure 6 2>&1 |
      grep -E "^[0-9]+ frames|^Stats" || true
  fi
done
echo "Pictures in $out"
