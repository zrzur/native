#!/usr/bin/env sh
# Feeds a repro file to a running development build of Zrzur.
#   tests/repro/run.sh <file.txt> [commands file]
# The commands file is the one the app was started with
# (ZRZUR_DEV_COMMANDS=<path>); it defaults to $ZRZUR_DEV_COMMANDS.
# Lines: a dev command (apps/desktop/src/devtools.rs), `wait <seconds>`,
# `# comment` or blank. One command every 0.5 s: the app reads the file
# every 300 ms and empties it after reading.
set -eu
file=${1:?usage: run.sh <repro file> [commands file]}
cmds=${2:-${ZRZUR_DEV_COMMANDS:?set ZRZUR_DEV_COMMANDS or pass the commands file}}
while IFS= read -r line || [ -n "$line" ]; do
  line=$(printf '%s' "$line" | tr -d '\r')
  case "$line" in
    ''|'#'*) continue ;;
    'wait '*) sleep "${line#wait }" ;;
    *) printf '%s\n' "$line" >> "$cmds"; echo "> $line"; sleep 0.5 ;;
  esac
done < "$file"
