#!/usr/bin/env bash
# For the tests in this folder: starts a program, waits for its window, takes a
# picture, says which parts of WebKit run, and ends it.
#
#   open-window.sh <start of the title> <picture> <seconds to wait> <command...>
title="$1" picture="$2" seconds="$3"
shift 3
"$@" >/tmp/window.log 2>&1 &
for _ in $(seq 60); do
    sleep 1
    kill -0 $! 2>/dev/null || { echo "it ended"; break; }
    if xwininfo -root -tree | grep -q "\"$title"; then
        sleep "$seconds"
        xwd -root -silent | convert xwd:- "$picture"
        ps -eo args | grep -o '[W]ebKit[A-Za-z]*Process' | sort -u
        kill -0 $! 2>/dev/null && echo opened
        kill $!
        cat /tmp/window.log
        exit
    fi
done
xwininfo -root -tree
cat /tmp/window.log
exit 1
