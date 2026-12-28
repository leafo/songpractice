#!/bin/bash
# Starts Song Practice on BananaOS. The menu runs this through
# /usr/libexec/banana/run-store-app, which sets HOME to /data/home.
APP_DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$APP_DIR" || exit 1
exec >"$APP_DIR/songpractice.log" 2>&1

# The buttons by their printed names.
export SDL_GAMECONTROLLERCONFIG="190000004b4800000111000000010000,retrogame_joypad,a:b1,b:b0,back:b8,dpdown:b14,dpleft:b15,dpright:b16,dpup:b13,leftshoulder:b4,leftstick:b11,lefttrigger:b6,leftx:a0,lefty:a1,rightshoulder:b5,rightstick:b12,righttrigger:b7,start:b9,x:b2,y:b3,platform:Linux,"

# Settings for development: ARGS="--timing" or an exported SONGPRACTICE_SCREENSHOT.
ARGS=""
[ -f "$HOME/songpractice/dev.sh" ] && . "$HOME/songpractice/dev.sh"

# A signal to quit reaches the app too. Wait for it, and light the screens in case it ended
# while they were off.
trap : TERM INT HUP
# shellcheck disable=SC2086
./songpractice $ARGS --library "$HOME/songpractice/songs"
status=$?
for power in /sys/class/backlight/*/bl_power; do
    echo 0 >"$power"
done
exit $status
