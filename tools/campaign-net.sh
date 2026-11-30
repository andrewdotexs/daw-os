#!/usr/bin/env bash
# Network traffic for the measurement campaign of step P0.7.
#
# Usage: campaign-net.sh HOST [MIB]
#        ONE=N campaign-net.sh HOST
#
# It runs on the development PC while tools/campaign.sh runs on the
# machine. The frozen image has no iperf3, so the traffic is made with
# what both ends have: two SSH streams at a time, one in each direction,
# of MIB mebibytes of zeros each (default 4096), round after round. On
# the machine the packets arrive on the CPUs of the io domain and sshd
# works on those of the system domain: never on a live CPU.
#
# It stops by itself when the campaign ends. If the machine cannot be
# reached it says so, with the time, and tries again: a link that went
# down is something the campaign wants to know about (open point A-36).
# The machine counts what really passed: this script only reports what
# it saw from its side, and never prints the address.
#
# With ONE=N the whole traffic goes through N SSH connections (ONE=1:
# a single one), opened once and kept until the campaign ends: zeros to
# the machine on the input of each, zeros from the machine on its
# output. One connection carried 52 GiB an hour each way in step P1.9b,
# half of what the rounds carry: one process ciphers both streams. Two
# fixed connections are the traffic of the campaign of step P1.10. The rounds above open
# three connections each. Every new connection makes sshd load a filter
# of system calls (a classic BPF program), and on the processor of the
# reference machine the kernel then has every CPU forget its branch
# predictions, the live ones too (open point A-76): the traffic of the
# campaign was disturbing what the campaign measures. Step P1.9a compares
# the two ways.

set -uo pipefail

host=${1:-}
mib=${2:-4096}
if [[ -z ${host} || ${host} == -* || ! ${mib} =~ ^[0-9]+$ ]]; then
	echo "usage: ${0##*/} HOST [MIB]" >&2
	exit 1
fi

ssh_options=(-o ConnectTimeout=10 -o ServerAliveInterval=5 -o ServerAliveCountMax=3
	-o Compression=no -o BatchMode=yes)

now() {
	date +%H:%M:%S
}

if [[ -n ${ONE:-} ]]; then
	if [[ ! ${ONE} =~ ^[1-8]$ ]]; then
		echo "ONE=${ONE}: the number of fixed connections, from 1 to 8" >&2
		exit 1
	fi
	echo "$(now) traffic for the campaign: ${ONE} fixed connection(s), both directions, until the campaign ends; a connection that breaks is opened again; stop with Ctrl-C"
	started=$(date +%s)
	# On the machine: zeros out in the background, and whatever comes in
	# thrown away by the command in front: in a shell without job control
	# a background command reads from /dev/null whatever it is told (the
	# first version had the reader in the background, and in two hours of
	# step P1.9a nothing went to the machine). A third command looks
	# every ten seconds whether the campaign is still there, and ends the
	# other two.
	one_connection() {
		# shellcheck disable=SC2016 # the variables are for the shell of the machine
		dd if=/dev/zero bs=1M status=none |
			ssh "${ssh_options[@]}" "root@${host}" '
				systemctl is-active --quiet dawos-campaign || { echo "no campaign is running on the machine" >&2; exit 3; }
				dd if=/dev/zero bs=1M 2> /dev/null &
				down=$!
				(
					while systemctl is-active --quiet dawos-campaign && kill -0 "$$" 2> /dev/null; do sleep 10; done
					kill -0 "$$" 2> /dev/null || exit 0
					kill "${down}" 2> /dev/null
					pkill -P "$$" -x cat 2> /dev/null
				) < /dev/null > /dev/null 2>&1 &
				cat > /dev/null
				exit 0' > /dev/null 2>&1
		return "${PIPESTATUS[1]}"
	}
	# A connection that breaks is opened again, until the campaign ends:
	# in 24 hours a network goes away for a while (twice, in step P1.10b,
	# and each time the traffic stopped for good). Every time is said,
	# with the hour. The machine counts what really passed, and the
	# threshold of the campaign judges it. A connection opened again is a
	# new connection, with its cost on the live CPUs (open point A-76):
	# that is why each one is said.
	RETRY_SECONDS=${RETRY_SECONDS:-15}
	keep_one() {
		local number=$1 status began lasted note worked=0 breaks=0 down_since=0 away=0
		while :; do
			began=$(date +%s)
			status=0
			# After a break: say so once the connection has held.
			note=
			if [[ ${down_since} -gt 0 ]]; then
				(
					sleep 31
					echo "$(now) connection ${number}: back since $(date -d "@${began}" +%H:%M:%S), after $((began - down_since)) s"
				) &
				note=$!
			fi
			one_connection || status=$?
			[[ -n ${note} ]] && kill "${note}" 2> /dev/null
			lasted=$(($(date +%s) - began))
			# It carried traffic if it lasted longer than a failed
			# attempt to connect can: the time before it was time away.
			if [[ ${status} -eq 0 || ${lasted} -gt 30 ]]; then
				worked=1
				if [[ ${down_since} -gt 0 ]]; then
					away=$((away + began - down_since))
					down_since=0
				fi
			fi
			if [[ ${status} -eq 0 ]]; then
				echo "$(now) connection ${number}: the campaign ended; broken ${breaks} time(s), ${away} s without traffic"
				return 0
			fi
			if [[ ${status} -eq 3 ]]; then
				[[ ${worked} -eq 1 ]] || return 3
				echo "$(now) connection ${number}: the campaign ended while the machine could not be reached; broken ${breaks} time(s)"
				return 0
			fi
			if [[ ${down_since} -eq 0 ]]; then
				down_since=$(date +%s)
				breaks=$((breaks + 1))
				echo "$(now) connection ${number}: broke after ${lasted} s (status ${status}), ${breaks} time(s) so far: trying again every ${RETRY_SECONDS} s"
			fi
			sleep "${RETRY_SECONDS}"
		done
	}
	connections=()
	for ((number = 1; number <= ONE; number++)); do
		keep_one "${number}" &
		connections+=($!)
	done
	worst=0
	for pid in "${connections[@]}"; do
		status=0
		wait "${pid}" || status=$?
		[[ ${status} -gt ${worst} ]] && worst=${status}
	done
	elapsed=$(($(date +%s) - started))
	case "${worst}" in
	0) echo "$(now) the campaign ended: ${ONE} connection(s) for ${elapsed} s" ;;
	3) echo "$(now) no campaign is running on the machine: nothing sent" ;;
	*) echo "$(now) a connection ended after ${elapsed} s with status ${worst}" ;;
	esac
	exit 0
fi

echo "$(now) traffic for the campaign: rounds of ${mib} MiB in each direction; stop with Ctrl-C"
round=0
unreachable=0
while :; do
	status=0
	ssh "${ssh_options[@]}" "root@${host}" systemctl is-active --quiet dawos-campaign || status=$?
	if [[ ${status} -eq 255 ]]; then
		unreachable=$((unreachable + 1))
		echo "$(now) the machine cannot be reached (${unreachable} times so far): trying again in 10 s"
		if [[ ${round} -eq 0 && ${unreachable} -eq 1 ]]; then
			echo "         (if it never answers: 'ssh root@HOST true' must work without asking for anything)"
		fi
		sleep 10
		continue
	fi
	if [[ ${status} -ne 0 ]]; then
		echo "$(now) no campaign is running on the machine: done after ${round} rounds"
		break
	fi

	round=$((round + 1))
	started=$(date +%s.%N)
	dd if=/dev/zero bs=1M count="${mib}" status=none |
		ssh "${ssh_options[@]}" "root@${host}" 'cat > /dev/null' &
	up=$!
	# shellcheck disable=SC2029 # the count is meant to expand here
	ssh "${ssh_options[@]}" "root@${host}" "dd if=/dev/zero bs=1M count=${mib} 2> /dev/null" > /dev/null &
	down=$!
	failed=
	wait "${up}" || failed="to the machine"
	wait "${down}" || failed="${failed:+${failed} and }from the machine"
	elapsed=$(awk -v start="${started}" -v end="$(date +%s.%N)" 'BEGIN { printf "%.1f", end - start }')
	if [[ -n ${failed} ]]; then
		echo "$(now) round ${round}: the stream ${failed} broke after ${elapsed} s"
		sleep 5
	else
		echo "$(now) round ${round}: ${mib} MiB each way in ${elapsed} s, $(awk -v mib="${mib}" -v s="${elapsed}" 'BEGIN { printf "%.0f", mib / s }') MiB/s per direction"
	fi
done
