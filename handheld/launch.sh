#!/bin/bash
# Starts Song Practice on BananaOS. The menu runs this through
# /usr/libexec/banana/run-store-app, which sets HOME to /data/home.
APP_DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$APP_DIR" || exit 1
exec >"$APP_DIR/songpractice.log" 2>&1

# The interface is on the bottom panel, so the top one stays dark while it runs.
. /usr/libexec/banana/one-panel
one_panel_dark bottom
trap one_panel_restore TERM INT HUP

# Settings for development: ARGS="--timing" or an exported SONGPRACTICE_SCREENSHOT.
ARGS=""
[ -f "$HOME/songpractice/dev.sh" ] && . "$HOME/songpractice/dev.sh"

# shellcheck disable=SC2086
./songpractice $ARGS --library "$HOME/songpractice/songs" &
pid=$!
wait $pid
status=$?
while kill -0 $pid 2>/dev/null; do
	wait $pid
	status=$?
done
one_panel_restore
exit $status
