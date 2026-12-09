#!/usr/bin/env bash
# session-cut.sh — the machine stopped at once while the session writes,
# and what is found when it comes back (step P2.2f, criterion 5).
#
# Usage: session-cut.sh [--rounds N] [--how sysrq|power] [--port PORT] HOST
#
# Runs on the development PC. Each round:
#
# 1. on the machine, the session is started on a project in the
#    encrypted home (tools/session-disk.sh --cut-start), and four
#    clients send it commands, each waited for until the session says
#    it is safe on the disk;
# 2. the answers of one client come back here over SSH: the last
#    revision seen here is one the session said was safe before the
#    machine stopped;
# 3. after some seconds, chosen at random, the machine is stopped:
#    --how sysrq (the default) has the kernel restart at once, without
#    syncing or unmounting anything (what is lost is what the kernel
#    had not yet given to the disk); --how power asks you to cut the
#    power by hand (what is lost is also what the disk had not yet
#    written), and to turn the machine on again;
# 4. when the machine answers again, the home is opened and the session
#    started: the project must open, and at a revision not before the
#    last one seen here.
#
# A round fails if the project does not open, or opens at an earlier
# revision: that would be a command answered as safe and lost.
#
# The report is printed, and copied to the machine as
# /var/lib/dawos/measure/session-cut-<time>/summary.txt, where "make
# measure-fetch" finds it. The address of the machine is in none of it.

set -euo pipefail

rounds=5
how=sysrq
port=22
host=
while [[ $# -gt 0 ]]; do
	case "$1" in
	--rounds)
		rounds=${2:?--rounds needs a number}
		shift 2
		;;
	--how)
		how=${2:?--how needs sysrq or power}
		shift 2
		;;
	--port)
		port=${2:?--port needs a port}
		shift 2
		;;
	-h | --help)
		sed -n '2,/^$/s/^# \{0,1\}//p' "$0"
		exit 0
		;;
	-*)
		echo "usage: ${0##*/} [--rounds N] [--how sysrq|power] [--port PORT] HOST" >&2
		exit 1
		;;
	*)
		host=$1
		shift
		;;
	esac
done
[[ -n ${host} && ${rounds} =~ ^[0-9]+$ && (${how} == sysrq || ${how} == power) ]] || {
	echo "usage: ${0##*/} [--rounds N] [--how sysrq|power] [--port PORT] HOST" >&2
	exit 1
}

repo_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
remote_script=/var/lib/dawos/session-disk.sh
work=$(mktemp -d)
trap 'rm -rf "${work}"' EXIT
report="${work}/summary.txt"

# A connection that notices within seconds that the machine is gone.
remote() {
	ssh -p "${port}" -o ConnectTimeout=10 -o ServerAliveInterval=2 -o ServerAliveCountMax=2 \
		"root@${host}" "$@"
}

say() {
	echo "$*" | tee -a "${report}"
}

# Wait until the machine answers: $1 seconds at the most.
wait_back() {
	local limit=$1 waited=0
	until remote true 2> /dev/null; do
		sleep 5
		waited=$((waited + 5))
		if [[ ${waited} -ge ${limit} ]]; then
			return 1
		fi
	done
}

# Start the session on the machine; sets "found" (the revision) and
# "opened" (the line the session wrote).
start() {
	local out
	if ! out=$(remote sh "${remote_script}" --cut-start 2>&1); then
		say "  the session did not start: ${out}"
		return 1
	fi
	found=$(sed -n 's/^found-revision \([0-9]*\)$/\1/p' <<< "${out}")
	opened=$(grep -E 'dawos-session: (made|opened)' <<< "${out}" | tail -n 1 || true)
	[[ -n ${found} ]]
}

# The two scripts the machine runs, copied and made safe on its disk:
# again after every stop, since a file written just before one may be
# among what was lost.
push_tools() {
	remote 'mkdir -p /var/lib/dawos && cat > /var/lib/dawos/session-disk.sh' < "${repo_dir}/tools/session-disk.sh"
	remote 'cat > /var/lib/dawos/test-home.sh && sync' < "${repo_dir}/tools/test-home.sh"
}

push_tools

say "dawOS, the machine stopped at once while the session writes (step P2.2f)"
say "  how: ${how}; rounds: ${rounds}"
# shellcheck disable=SC2016
say "  image: $(remote '. /etc/os-release && echo "${IMAGE_VERSION:-unknown}"'); kernel: $(remote uname -r)"
say

remote sh "${remote_script}" --cut-clean > /dev/null 2>&1 || true
failed=0
start || {
	say "no first start: nothing was tried"
	exit 1
}
say "start: ${opened}"

for ((round = 1; round <= rounds; round++)); do
	seen="${work}/seen-${round}.txt"
	: > "${seen}"
	delay=$((5 + RANDOM % 16))
	# The witness: its answers arrive here as the session gives them.
	remote sh "${remote_script}" --cut-write > "${seen}" 2> /dev/null &
	writer=$!
	if [[ ${how} == sysrq ]]; then
		sleep "${delay}"
		remote sh "${remote_script}" --cut-now > /dev/null 2>&1 || true
	else
		sleep 5
		echo ">>> round ${round}: CUT THE POWER of the machine now, at a moment of your choice"
	fi
	# The connection of the witness ends when the machine is gone.
	wait "${writer}" 2> /dev/null || true
	last=$(sed -n 's/.*"revision": \([0-9]*\).*/\1/p' "${seen}" | tail -n 1)
	answers=$(grep -c '"revision":' "${seen}" || true)
	if [[ -z ${last} ]]; then
		say "round ${round}: FAILED: no answer arrived before the machine stopped"
		failed=$((failed + 1))
	fi
	if [[ ${how} == power ]]; then
		echo ">>> round ${round}: turn the machine ON again"
	fi
	sleep 5
	if ! wait_back 900; then
		say "round ${round}: FAILED: the machine did not come back in fifteen minutes"
		failed=$((failed + 1))
		break
	fi
	# The machine answers before it has finished starting: three tries.
	push_tools || true
	started=no
	for _ in 1 2 3; do
		if start; then
			started=yes
			break
		fi
		sleep 10
	done
	if [[ ${started} == no ]]; then
		say "round ${round}: FAILED: the project did not open (last revision seen safe: ${last:-none})"
		failed=$((failed + 1))
		break
	fi
	if [[ -n ${last} && ${found} -ge ${last} ]]; then
		say "round ${round}: ok: ${answers} answers seen, the last safe at revision ${last}; found at ${found} ($((found - last)) more)"
	elif [[ -n ${last} ]]; then
		say "round ${round}: FAILED: revision ${last} was answered as safe, and the project is at ${found}"
		failed=$((failed + 1))
	fi
	say "  ${opened}"
done

remote sh "${remote_script}" --cut-clean > /dev/null 2>&1 || true
say
if [[ ${failed} -eq 0 ]]; then
	say "cut: all ${rounds} rounds passed"
else
	say "cut: ${failed} FAILED"
fi

stamp=$(date -u +%Y%m%dT%H%M%SZ)
remote "mkdir -p /var/lib/dawos/measure/session-cut-${stamp} && cat > /var/lib/dawos/measure/session-cut-${stamp}/summary.txt" < "${report}"
echo
echo "Report on the machine: /var/lib/dawos/measure/session-cut-${stamp}/summary.txt"
[[ ${failed} -eq 0 ]]
