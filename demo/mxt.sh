#!/bin/sh
# mxt as the tapes run it: the binary and the directories come from record.sh,
# so the demo never touches your own session. The tapes run in this directory.
set -eu
export HOME="$MXT_DEMO_HOME"
export XDG_CONFIG_HOME="$HOME/config" XDG_DATA_HOME="$HOME/data"
export XDG_CACHE_HOME="$HOME/cache" XDG_STATE_HOME="$HOME/state"
export TZ=UTC
exec "$MXT_DEMO_BIN" --config config.toml
