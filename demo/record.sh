#!/usr/bin/env bash
# Records docs/demo.gif, the README's demo: a throwaway Continuwuity in Docker,
# filled by seed.py, and mxt built from this checkout, driven by kbdcast
# through login.tape and demo.tape, then drawn by agg.
#
# Linux only. Needs docker, python3, cargo, curl, kbdcast (its bin/kbdcast,
# https://github.com/kisepichu/kbdcast) and agg 1.9 on PATH, or their paths in
# KBDCAST and AGG.
set -euo pipefail

demo=$(cd "$(dirname "$0")" && pwd)
repo=$(dirname "$demo")
kbdcast=${KBDCAST:-kbdcast}
agg=${AGG:-agg}
for tool in "$kbdcast" "$agg"; do
  command -v "$tool" >/dev/null || { echo "record.sh: $tool not found" >&2; exit 1; }
done

image=ghcr.io/continuwuity/continuwuity:v26.11.0
container=mxt-demo-homeserver
port=18008 # demo/config.toml has it too
emoji_font=NotoColorEmoji.ttf
emoji_url=https://github.com/googlefonts/noto-emoji/raw/v2.047/fonts/NotoColorEmoji.ttf
emoji_sha256=39ee3c587e10e89669b9ff32703261d10d5f9c4dd5ad147b6b5a1c5200591817

work=$(mktemp -d)
cleanup() {
  docker rm -f "$container" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

cargo build --release --locked -p mxt --manifest-path "$repo/Cargo.toml"
export MXT_DEMO_BIN="$repo/target/release/mxt"
export MXT_DEMO_HOME="$work/home"
mkdir "$MXT_DEMO_HOME"

# The admin account comes first, so the demo account gets no admin room.
docker run -d --rm --name "$container" -p "127.0.0.1:$port:8008" \
  --tmpfs /var/lib/continuwuity \
  -e CONTINUWUITY_SERVER_NAME=example.org \
  -e CONTINUWUITY_DATABASE_PATH=/var/lib/continuwuity \
  -e CONTINUWUITY_ADDRESS=0.0.0.0 \
  -e CONTINUWUITY_PORT=8008 \
  -e CONTINUWUITY_ALLOW_FEDERATION=false \
  -e CONTINUWUITY_ALLOW_REGISTRATION=true \
  -e CONTINUWUITY_REGISTRATION_TOKEN=demo \
  -e 'CONTINUWUITY_ADMIN_EXECUTE=["users create-user admin demo-password"]' \
  "$image" >/dev/null
python3 "$demo/seed.py" "http://127.0.0.1:$port"

# agg draws emoji in color with this font, kept across runs where kbdcast's
# README puts it.
fonts="${XDG_CACHE_HOME:-$HOME/.cache}/kbdcast-fonts"
if ! echo "$emoji_sha256  $fonts/$emoji_font" | sha256sum --check --status 2>/dev/null; then
  mkdir -p "$fonts"
  curl -fsSL -o "$fonts/$emoji_font" "$emoji_url"
  echo "$emoji_sha256  $fonts/$emoji_font" | sha256sum --check --status
fi

"$kbdcast" rec "$demo/login.tape" >/dev/null
"$kbdcast" rec "$demo/demo.tape" >"$work/demo.cast"
"$kbdcast" overlay "$work/demo.cast" >"$work/demo.keys.cast"
"$agg" --font-dir "$fonts" "$work/demo.keys.cast" "$repo/docs/demo.gif"
