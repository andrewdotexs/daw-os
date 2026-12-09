#!/bin/sh
# session-try.sh — dawos-session and dawos-ctl tried by hand, on this PC.
#
# Makes a project in a temporary folder, sends it commands, kills the
# session with the signal nothing can catch, starts it again and shows
# that everything is there; then has it close the project. What the
# automatic tests do (crates/dawos-session/tests/programs.rs), shown.
#
# Usage: tools/session-try.sh [FOLDER]
#
# FOLDER is where the temporary folder is made (default: $TMPDIR or
# /tmp): the disk tried is the one FOLDER is on. Needs the two programs
# built: make session-build.

set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
bin="${root}/crates/target/release"
for program in dawos-session dawos-ctl; do
	if [ ! -x "${bin}/${program}" ]; then
		echo "session-try: ${bin}/${program} is missing: run 'make session-build' first" >&2
		exit 1
	fi
done

place=$(mktemp -d "${1:-${TMPDIR:-/tmp}}/dawos-try.XXXXXX")
socket="${place}/s.sock"
session=""

cleanup() {
	if [ -n "${session}" ]; then
		kill "${session}" 2>/dev/null || true
	fi
	rm -rf "${place}"
}
trap cleanup EXIT

ctl() {
	"${bin}/dawos-ctl" --socket "${socket}" "$@"
}

# Start a session and wait until it listens.
start() {
	"${bin}/dawos-session" --project "${place}/song" --socket "${socket}" "$@" &
	session=$!
	tries=0
	until ctl status >/dev/null 2>&1; do
		tries=$((tries + 1))
		if [ "${tries}" -gt 500 ]; then
			echo "session-try: the session does not listen" >&2
			exit 1
		fi
		sleep 0.01
	done
}

echo "== a new project"
start --create "Prova" --rate 48000
ctl --safe cmd bus.add name=Master channels=2
ctl --safe cmd track.add name=Voce
ctl --safe cmd track.add name=Basso
echo "== a command that is refused (dawos-ctl ends with 1)"
ctl cmd project.rename name= || echo "ended with $?"
echo "== the session is killed"
kill -KILL "${session}"
wait "${session}" 2>/dev/null || true
echo "== started again"
start
ctl status
echo "== the last command undone, and the session asked to close"
ctl --safe cmd history.undo
ctl project
ctl stop
wait "${session}"
session=""
echo "== started once more, and ended as the system ends it"
start
kill -TERM "${session}"
wait "${session}"
session=""
echo "== done"
