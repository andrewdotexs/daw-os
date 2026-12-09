#!/bin/sh
# session-disk.sh — the session of the DAW on the real disk (step P2.2f):
# what the journal and a command cost in the encrypted home, who may
# talk to the session, and the parts of the power-cut test that run on
# the machine.
#
# Meant to run on the machine under test, with the encrypted home open
# ("make test-home HOST=<address> DO=--open"); "make session-disk
# HOST=<address>" copies it there and runs it:
#
#   --run [LABEL]   measure and check, in the foreground (about two
#                   minutes): results in
#                   /var/lib/dawos/measure/session-<time>-LABEL
#   (nothing)       the summary of the last run
#
# What --run does:
#
#   speed    dawos-journal-speed and dawos-session-speed (the programs
#            of "make journal-speed" and "make session-speed") in the
#            encrypted home, RUNS times (default 3), and once on the
#            "state" partition, which is not encrypted, to tell what
#            the three layers of the home cost. On the CPUs of the
#            system domain, where the session will live.
#   checks   a session started as systemd will start it (a transient
#            unit, group "dawos", system domain), and then: the socket
#            belongs to the group and nobody else; a client of another
#            user in the group is served, and the journal names that
#            user as the author; a client outside the group cannot
#            connect; only the user of the session closes it; a second
#            session on the same project does not start; stopped by
#            systemd, the session closes the project as it should.
#
# For tools/session-cut.sh, which runs on the development PC and calls
# these over SSH:
#
#   --cut-start     open the home if it is not, start the session on
#                   the project of the test (made the first time), say
#                   the revision and how the project had been left
#   --cut-write     send commands, each waited for until it is safe,
#                   from four clients; the answers of the first go to
#                   the output, one "revision" a line
#   --cut-now       restart the machine at once: nothing is synced,
#                   nothing is unmounted, no process is told
#   --cut-clean     stop the session and remove the project of the test
#
# In the environment: RUNS; CUT_EVERY (a restore point every so many
# revisions in the test of the cut, default 25).

set -u

PROG=session-disk.sh
BASE=/var/lib/dawos/measure
HOME_DIR=/run/dawos-home/home
STATE_DIR=/var/lib/dawos
TEST_HOME=/var/lib/dawos/test-home.sh
RUNS=${RUNS:-3}
CHECK_UNIT=dawos-session-check
CHECK_SOCKET=/run/dawos/check.sock
CUT_UNIT=dawos-session-cut
CUT_SOCKET=/run/dawos/cut.sock
CUT_PROJECT="${HOME_DIR}/session-cut.dawos"
# A restore point every so many revisions in the test of the cut: often,
# so that the machine stops while one is being made (step P2.3a).
CUT_EVERY=${CUT_EVERY:-25}

die() {
	echo "${PROG}: $*" >&2
	exit 1
}

usage() {
	sed -n '2,/^$/s/^# \{0,1\}//p' "$0"
}

# The CPUs of a domain, as the profile wrote them ("16-19"), or nothing.
domain() {
	sed -n "s/^ *\"$1\": \"\\([0-9,-]*\\)\".*/\\1/p" /run/dawos/topology.json 2> /dev/null | head -n 1
}

need_programs() {
	for program in dawos-session dawos-ctl dawos-session-speed dawos-journal-speed; do
		command -v "${program}" > /dev/null 2>&1 ||
			die "no ${program} in this image: it is older than step P2.2f"
	done
}

need_home() {
	mountpoint -q "${HOME_DIR}" 2> /dev/null ||
		die "the encrypted home is not open: make test-home HOST=<address> DO=--open"
}

# Run a program on the CPUs of the system domain, if the profile names
# them.
in_system() {
	if [ -n "${system_cpus}" ]; then
		taskset -c "${system_cpus}" "$@"
	else
		"$@"
	fi
}

# Start a session as a transient unit of systemd: $1 the unit, $2 the
# socket, then the options of dawos-session. Waits until it listens.
start_session() {
	unit=$1
	socket=$2
	shift 2
	mkdir -p /run/dawos
	systemctl reset-failed "${unit}" 2> /dev/null
	# shellcheck disable=SC2086
	systemd-run --quiet --unit="${unit}" --collect \
		--description="dawOS, a session for the tests of step P2.2f" \
		--property=Group=dawos ${system_cpus:+--property=CPUAffinity=${system_cpus}} \
		/usr/bin/dawos-session --socket "${socket}" "$@" || return 1
	tries=0
	until dawos-ctl --socket "${socket}" status > /dev/null 2>&1; do
		tries=$((tries + 1))
		if [ "${tries}" -gt 300 ] || ! systemctl is-active --quiet "${unit}"; then
			return 1
		fi
		sleep 0.1 2> /dev/null || sleep 1
	done
	return 0
}

# One line of the checks: $1 "ok" or anything else, $2 what was checked.
checked() {
	if [ "$1" = ok ]; then
		echo "  ok      $2" >> "${dir}/checks.txt"
	else
		echo "  FAILED  $2: $1" >> "${dir}/checks.txt"
		failed=$((failed + 1))
	fi
}

# A client run by another user: $1 the user, $2 its group (empty: the
# group of the user), then the words of dawos-ctl. Its output on the
# output, its status returned.
client_as() {
	user=$1
	group=$2
	shift 2
	# shellcheck disable=SC2086
	systemd-run --quiet --wait --pipe --collect \
		--property=User="${user}" ${group:+--property=Group=${group}} \
		/usr/bin/dawos-ctl --socket "${CHECK_SOCKET}" "$@"
}

run_checks() {
	project="${HOME_DIR}/session-check-$$.dawos"
	failed=0
	: > "${dir}/checks.txt"
	other=$(id -u nobody 2> /dev/null)
	if ! getent group dawos > /dev/null 2>&1 && ! grep -q '^dawos:' /etc/group; then
		checked "no group dawos in this image" "the group of the clients"
		return
	fi
	if ! start_session "${CHECK_UNIT}" "${CHECK_SOCKET}" --project "${project}" --create "Check"; then
		checked "it did not start: $(journalctl -b -u "${CHECK_UNIT}" -o cat 2> /dev/null | tail -n 1)" \
			"a session started as a unit of systemd, group dawos"
		return
	fi
	checked ok "a session started as a unit of systemd, group dawos"

	# From ls, which every image has: "srw-rw---- 1 root dawos ...".
	# shellcheck disable=SC2012
	found=$(ls -ld "${CHECK_SOCKET}" 2> /dev/null | awk '{ print $3 ":" $4, $1 }')
	if [ "${found}" = "root:dawos srw-rw----" ]; then
		checked ok "the socket is root:dawos 660"
	else
		checked "it is ${found}" "the socket is root:dawos 660"
	fi

	affinity=$(taskset -cp "$(systemctl show -p MainPID --value "${CHECK_UNIT}")" 2> /dev/null | sed 's/.*: //')
	if [ -z "${system_cpus}" ] || [ "${affinity}" = "${system_cpus}" ]; then
		checked ok "the session runs on the system domain (${affinity})"
	else
		checked "it runs on ${affinity}" "the session runs on the system domain (${system_cpus})"
	fi

	if dawos-ctl --socket "${CHECK_SOCKET}" --safe cmd track.add name=Root > "${dir}/check-root.txt" 2>&1; then
		checked ok "a command of root is done"
	else
		checked "$(tail -n 1 "${dir}/check-root.txt")" "a command of root is done"
	fi

	if [ -z "${other}" ]; then
		checked "no user nobody in this image" "a second user to try"
	else
		if client_as nobody dawos --safe cmd track.add name=Nobody > "${dir}/check-other.txt" 2>&1; then
			checked ok "a command of another user in the group is done"
		else
			checked "$(tail -n 1 "${dir}/check-other.txt")" "a command of another user in the group is done"
		fi
		client_as nobody "" status > "${dir}/check-outside.txt" 2>&1
		status=$?
		if [ "${status}" -eq 2 ]; then
			checked ok "a client outside the group cannot connect"
		else
			checked "dawos-ctl ended with ${status}" "a client outside the group cannot connect"
		fi
		client_as nobody dawos stop > "${dir}/check-stop.txt" 2>&1
		status=$?
		if [ "${status}" -eq 2 ] && grep -q not_allowed "${dir}/check-stop.txt" &&
			dawos-ctl --socket "${CHECK_SOCKET}" status > /dev/null 2>&1; then
			checked ok "another user cannot close the session"
		else
			checked "dawos-ctl ended with ${status}" "another user cannot close the session"
		fi
	fi

	in_system dawos-session --project "${project}" --socket /run/dawos/check-second.sock \
		> "${dir}/check-second.txt" 2>&1
	status=$?
	if [ "${status}" -eq 1 ] && [ ! -e /run/dawos/check-second.sock ]; then
		checked ok "a second session on the same project does not start"
	else
		checked "it ended with ${status}" "a second session on the same project does not start"
	fi

	systemctl stop "${CHECK_UNIT}"
	dawos-ctl log "${project}" 20 > "${dir}/check-log.txt" 2>&1
	if tail -n 1 "${dir}/check-log.txt" | grep -q 'session     closed'; then
		checked ok "stopped by systemd, the session closes the project"
	else
		checked "the last record is: $(tail -n 1 "${dir}/check-log.txt")" \
			"stopped by systemd, the session closes the project"
	fi
	if grep -q 'commit      user 0  track.add' "${dir}/check-log.txt"; then
		checked ok "the journal names root as the author of its command"
	else
		checked "not found in the journal" "the journal names root as the author of its command"
	fi
	if [ -n "${other}" ]; then
		if grep -q "commit      user ${other}  track.add" "${dir}/check-log.txt"; then
			checked ok "the journal names the other user (${other}) as the author of its command"
		else
			checked "not found in the journal" "the journal names the other user (${other}) as the author of its command"
		fi
	fi
	[ -e "${CHECK_SOCKET}" ] && checked "it is still there" "the socket is removed"
	rm -rf "${project}"
}

run_all() {
	label=$1
	need_programs
	need_home
	system_cpus=$(domain system)
	dir="${BASE}/session-$(date -u +%Y%m%dT%H%M%SZ)-${label}"
	mkdir -p "${dir}" || die "could not make ${dir}"
	{
		# shellcheck source=/dev/null
		echo "image: $(. /etc/os-release && echo "${IMAGE_VERSION:-unknown}")"
		echo "kernel: $(uname -r)"
		echo "system_cpus: ${system_cpus:-none named}"
		echo "home: $(df -hP "${HOME_DIR}" | awk 'NR == 2 { print $2 " in all, " $4 " free" }')"
		echo "dm_crypt: $(dmsetup table dawos-test-home 2> /dev/null | cut -d ' ' -f 1-4,6-)"
		echo "runs: ${RUNS}"
	} > "${dir}/meta.txt"

	echo "speed: the journal and the session in the encrypted home, ${RUNS} times"
	run=1
	while [ "${run}" -le "${RUNS}" ]; do
		in_system dawos-journal-speed "${HOME_DIR}" > "${dir}/journal-home-${run}.txt" 2>&1 ||
			echo "note: dawos-journal-speed failed in the home, run ${run}" >> "${dir}/notes.txt"
		in_system dawos-session-speed "${HOME_DIR}" > "${dir}/session-home-${run}.txt" 2>&1 ||
			echo "note: dawos-session-speed failed in the home, run ${run}" >> "${dir}/notes.txt"
		run=$((run + 1))
	done
	echo "speed: the same on the state partition, once"
	in_system dawos-journal-speed "${STATE_DIR}" > "${dir}/journal-state.txt" 2>&1 ||
		echo "note: dawos-journal-speed failed on the state partition" >> "${dir}/notes.txt"
	in_system dawos-session-speed "${STATE_DIR}" > "${dir}/session-state.txt" 2>&1 ||
		echo "note: dawos-session-speed failed on the state partition" >> "${dir}/notes.txt"

	echo "checks: who may talk to the session"
	run_checks

	{
		echo "dawOS, the session on the real disk (step P2.2f)"
		sed 's/^/  /' "${dir}/meta.txt"
		run=1
		while [ "${run}" -le "${RUNS}" ]; do
			echo
			echo "In the encrypted home, run ${run}:"
			sed '1d; s/^/  /' "${dir}/journal-home-${run}.txt"
			sed '1d; s/^/  /' "${dir}/session-home-${run}.txt"
			run=$((run + 1))
		done
		echo
		echo "On the state partition, not encrypted:"
		sed '1d; s/^/  /' "${dir}/journal-state.txt"
		sed '1d; s/^/  /' "${dir}/session-state.txt"
		echo
		echo "Checks:"
		cat "${dir}/checks.txt"
		echo
		if [ "${failed}" -eq 0 ]; then
			echo "checks: all passed"
		else
			echo "checks: ${failed} FAILED"
		fi
		[ -r "${dir}/notes.txt" ] && cat "${dir}/notes.txt"
	} > "${dir}/summary.txt"
	cat "${dir}/summary.txt"
	echo
	echo "Results in ${dir}"
}

cut_start() {
	need_programs
	system_cpus=$(domain system)
	if ! mountpoint -q "${HOME_DIR}" 2> /dev/null; then
		[ -r "${TEST_HOME}" ] || die "no ${TEST_HOME}: run make test-home HOST=<address> once"
		sh "${TEST_HOME}" --open || die "the home does not open"
	fi
	systemctl is-active --quiet "${CUT_UNIT}" && die "the session of the test is running already"
	rm -f "${CUT_SOCKET}"
	if [ -d "${CUT_PROJECT}" ]; then
		start_session "${CUT_UNIT}" "${CUT_SOCKET}" --checkpoint-every "${CUT_EVERY}" --project "${CUT_PROJECT}" ||
			die "the session did not start: $(journalctl -b -u "${CUT_UNIT}" -o cat | tail -n 1)"
	else
		start_session "${CUT_UNIT}" "${CUT_SOCKET}" --checkpoint-every "${CUT_EVERY}" --project "${CUT_PROJECT}" --create "Taglio" ||
			die "the session did not start: $(journalctl -b -u "${CUT_UNIT}" -o cat | tail -n 1)"
	fi
	# How the project was found: the line the session wrote on opening.
	journalctl -b -u "${CUT_UNIT}" -o cat 2> /dev/null | grep -E 'dawos-session: (made|opened)' | tail -n 1 |
		sed "s|${CUT_PROJECT}|the project|"
	revision=$(dawos-ctl --socket "${CUT_SOCKET}" status | sed -n 's/.*"revision": \([0-9]*\).*/\1/p')
	echo "found-revision ${revision}"
}

# Commands without end, one JSON object a line: $1 goes in the names.
commands() {
	count=0
	while :; do
		count=$((count + 1))
		echo "{\"cmd\": \"project.rename\", \"args\": {\"name\": \"$1 ${count}\"}}"
	done
}

cut_write() {
	[ -S "${CUT_SOCKET}" ] || die "no session of the test: --cut-start first"
	for writer in B C D; do
		commands "${writer}" | dawos-ctl --socket "${CUT_SOCKET}" --safe send > /dev/null 2>&1 &
	done
	# The witness: every answer it prints was safe on the disk before
	# it was printed.
	commands A | dawos-ctl --socket "${CUT_SOCKET}" --safe send
}

cut_now() {
	if [ -w /proc/sysrq-trigger ]; then
		echo b > /proc/sysrq-trigger
	fi
	# Without the SysRq of the kernel: the same call, made by systemd.
	systemctl reboot --force --force --no-sync
}

cut_clean() {
	systemctl stop "${CUT_UNIT}" 2> /dev/null
	rm -rf "${CUT_PROJECT}" "${CUT_SOCKET}"
	echo "removed"
}

case "${1:-}" in
-h | --help)
	usage
	;;
'')
	last=$(find "${BASE}" -maxdepth 1 -type d -name 'session-2*' 2> /dev/null | sort | tail -n 1)
	if [ -n "${last}" ] && [ -r "${last}/summary.txt" ]; then
		cat "${last}/summary.txt"
		echo
		echo "Results in ${last}"
	else
		echo "nothing measured yet: --run measures"
	fi
	;;
--run)
	[ "$(id -u)" -eq 0 ] || die "must be run as root"
	run_all "${2:-run}"
	;;
--cut-start) cut_start ;;
--cut-write) cut_write ;;
--cut-now) cut_now ;;
--cut-clean) cut_clean ;;
*) die "unknown option '$1' (--help says what there is)" ;;
esac
