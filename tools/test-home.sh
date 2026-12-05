#!/bin/sh
# test-home.sh — the encrypted home the projects of Phase 2 live in, made
# by hand until systemd-homed makes it (Phase 6), and the load of the
# reference session run inside it (step P2.0b, question D-37).
#
# Meant to run on the machine under test; "make test-home HOST=<address>"
# copies it there and runs it:
#
#   --create [--size-gib N]   make the home: an image file of N GiB
#                             (default 250) on the "homes" partition,
#                             LUKS2 inside it, XFS with reflink inside
#                             that; then open it
#   --open                    attach, unlock and mount a home made before
#                             (after a reboot)
#   --close                   unmount, lock, detach
#   --destroy --yes           close it and remove the image and its key
#   --start LABEL             run the load of the reference session in
#                             the open home, in the background
#   --stop                    stop that load
#   (nothing)                 say what is there, and the last load
#
# The home is what systemd-homed will make (ADR 0004): the image is a
# file on XFS, attached through a loop device with direct I/O; dm-crypt
# is opened without its two work queues, and that is written in the
# LUKS2 header for good. The key is 64 random bytes made here, kept in
# /var/lib/dawos (the "state" partition) and never copied anywhere: it
# protects nothing, and is not meant to. What this home is for is the
# cost of the three layers under every read and write, not their
# secrecy.
#
# The load, with fio (io_uring, O_DIRECT, registered buffers and files),
# on the CPUs of the io domain:
#
#   play     one thread reading TRACKS files in turn (default 256), 768 kB
#            a second each: the stereo tracks of the reference session at
#            96 kHz in 32-bit float, 197 MB a second in all; real-time
#            I/O class
#   record   one thread writing 16 files in turn, 6.5 MB a second in all,
#            into space reserved but never written, each write followed
#            by fdatasync; real-time I/O class
#   journal  4 KiB appended ten times a second to a file written before,
#            each followed by fdatasync: the journal of the project
#   cache    one thread reading as fast as the disk gives, best-effort
#            I/O class: the anticipative cache at its greediest
#
# in three cases of RUN_SECONDS each (default 300):
#
#   quiet      play, record and journal; no I/O scheduler (as today)
#   greedy     the same with cache; no I/O scheduler
#   deadline   the same with cache; mq-deadline on the disk and on the
#              loop device, the scheduler that reads I/O classes
#
# and four more, to tell what in "deadline" does the work (CASES names
# the ones to run):
#
#   deadline-quiet   mq-deadline on both, no cache: what the scheduler
#                    costs when nobody is greedy
#   deadline-disk    mq-deadline on the disk only, with cache
#   deadline-loop    mq-deadline on the loop device only, with cache
#   deadline-same    mq-deadline on both, with cache in the real-time
#                    class like the others: is it the classes, or the
#                    scheduler by itself?
#
# and two with no scheduler and a reader that holds itself back, as the
# disk process of the DAW can:
#
#   polite   cache with two reads in flight at the most, not sixteen
#   capped   cache held to 400 MB a second
#
# What is read at the end: how long the reads of "play" took (a read
# that takes two seconds is an empty buffer), how long the fdatasync of
# "record" and of "journal" took, how busy each CPU of the io domain
# was. Results go to /var/lib/dawos/measure/home-<time>-LABEL.
#
# In the environment: HOMES_DEVICE (default /dev/disk/by-partlabel/homes),
# TRACKS, PLAY_SECONDS (length of each track, default 300), RUN_SECONDS,
# RECORD_MIB (size of each recorded file, default 128), CACHE_MIB (the
# file "cache" reads, default 4096), CASES.

set -u

PROG=test-home.sh
UNIT=dawos-home-load
BASE=/var/lib/dawos/measure
RUN=/run/dawos-home
KEY=/var/lib/dawos/test-home.key
MAPPING=dawos-test-home
IMAGE_NAME=dawos-test-home.img
OUTER="${RUN}/outer"
HOME_DIR="${RUN}/home"
HOMES_DEVICE=${HOMES_DEVICE:-/dev/disk/by-partlabel/homes}
TRACKS=${TRACKS:-256}
PLAY_SECONDS=${PLAY_SECONDS:-300}
RUN_SECONDS=${RUN_SECONDS:-300}
RECORD_MIB=${RECORD_MIB:-128}
CACHE_MIB=${CACHE_MIB:-4096}
CASES=${CASES:-quiet greedy deadline}
# Bytes a second of one stereo track at 96 kHz in 32-bit float.
TRACK_RATE=768000
# Bytes a second of the 16 recorded tracks: fifteen mono and one stereo.
RECORD_RATE=6528000

die() {
	echo "${PROG}: $*" >&2
	exit 1
}

usage() {
	sed -n '2,/^$/s/^# \{0,1\}//p' "$0"
}

is_number() {
	case "$1" in
	'' | *[!0-9]*) return 1 ;;
	esac
	return 0
}

is_open() {
	mountpoint -q "${HOME_DIR}" 2> /dev/null
}

# The CPUs of a domain, as the profile wrote them ("20-23"), or nothing.
domain() {
	sed -n "s/^ *\"$1\": \"\\([0-9,-]*\\)\".*/\\1/p" /run/dawos/topology.json 2> /dev/null | head -n 1
}

mount_outer() {
	mkdir -p "${OUTER}" "${HOME_DIR}"
	mountpoint -q "${OUTER}" && return 0
	[ -e "${HOMES_DEVICE}" ] || die "no ${HOMES_DEVICE}: is this the machine with the \"homes\" partition?"
	mount "${HOMES_DEVICE}" "${OUTER}" || die "could not mount ${HOMES_DEVICE}"
}

# Attach, unlock, mount. The two options of dm-crypt come from the
# header, where --create wrote them for good.
open_home() {
	is_open && return 0
	[ -r "${KEY}" ] || die "no key (${KEY}): the home was never made here; --create makes it"
	mount_outer
	[ -f "${OUTER}/${IMAGE_NAME}" ] || die "no image in \"homes\": --create makes it"
	loop=$(losetup --find --show --direct-io=on "${OUTER}/${IMAGE_NAME}") || die "could not attach the image"
	echo "${loop}" > "${RUN}/loop"
	cryptsetup open --key-file "${KEY}" "${loop}" "${MAPPING}" || {
		losetup -d "${loop}"
		die "could not unlock the image"
	}
	mount "/dev/mapper/${MAPPING}" "${HOME_DIR}" || {
		cryptsetup close "${MAPPING}"
		losetup -d "${loop}"
		die "could not mount the home"
	}
}

close_home() {
	if systemctl is-active --quiet "${UNIT}" 2> /dev/null; then
		die "the load is running: --stop first"
	fi
	if mountpoint -q "${HOME_DIR}" 2> /dev/null; then
		umount "${HOME_DIR}" || die "could not unmount the home: is something using it?"
	fi
	[ -e "/dev/mapper/${MAPPING}" ] && cryptsetup close "${MAPPING}"
	if [ -r "${RUN}/loop" ]; then
		losetup -d "$(cat "${RUN}/loop")" 2> /dev/null
		rm -f "${RUN}/loop"
	fi
	mountpoint -q "${OUTER}" 2> /dev/null && umount "${OUTER}"
	return 0
}

create_home() {
	size_gib=$1
	is_open && die "a home is open already: --close and --destroy --yes first"
	mount_outer
	[ -e "${OUTER}/${IMAGE_NAME}" ] && die "an image is there already: --open opens it, --destroy --yes removes it"
	free_kib=$(df -Pk "${OUTER}" | awk 'NR == 2 { print $4 }')
	if [ "${free_kib}" -lt "$((size_gib * 1024 * 1024 + 1024 * 1024))" ]; then
		die "\"homes\" has $((free_kib / 1024 / 1024)) GiB free: not enough for ${size_gib}"
	fi
	mkdir -p "${KEY%/*}"
	(
		umask 077
		dd if=/dev/urandom of="${KEY}" bs=64 count=1 2> /dev/null
	) || die "could not make the key"
	echo "reserving ${size_gib} GiB in \"homes\""
	fallocate -l "$((size_gib * 1024 * 1024 * 1024))" "${OUTER}/${IMAGE_NAME}" || die "could not reserve the image"
	loop=$(losetup --find --show --direct-io=on "${OUTER}/${IMAGE_NAME}") || die "could not attach the image"
	echo "${loop}" > "${RUN}/loop"
	# The key is random: stretching it would only make every opening slow.
	cryptsetup luksFormat --batch-mode --type luks2 --cipher aes-xts-plain64 --key-size 512 \
		--pbkdf pbkdf2 --pbkdf-force-iterations 1000 --label "${MAPPING}" --key-file "${KEY}" "${loop}" ||
		die "could not format the image as LUKS2"
	cryptsetup open --key-file "${KEY}" --perf-no_read_workqueue --perf-no_write_workqueue --persistent \
		"${loop}" "${MAPPING}" || die "could not unlock the image"
	mkfs.xfs -q -f -K -m reflink=1 -L dawos-home "/dev/mapper/${MAPPING}" || die "could not make the file system"
	mount "/dev/mapper/${MAPPING}" "${HOME_DIR}" || die "could not mount the home"
	echo "made and open"
}

status() {
	if is_open; then
		echo "the home is open at ${HOME_DIR}"
		df -h "${HOME_DIR}" | sed 's/^/  /'
		echo "  loop device: $(cat "${RUN}/loop" 2> /dev/null), direct I/O $(losetup -n -O DIO "$(cat "${RUN}/loop" 2> /dev/null)" 2> /dev/null | tr -d ' ')"
		# The table without its fifth field, which is the key.
		echo "  dm-crypt: $(dmsetup table "${MAPPING}" 2> /dev/null | cut -d ' ' -f 1-4,6-)"
		echo "  file system: $(xfs_info "${HOME_DIR}" 2> /dev/null | grep -o 'reflink=[01]')"
	elif [ -r "${KEY}" ]; then
		echo "a home was made here and is closed: --open opens it"
	else
		echo "no home here: --create makes it"
	fi
	if systemctl is-active --quiet "${UNIT}" 2> /dev/null; then
		last=$(cat "${RUN}/load-dir" 2> /dev/null)
		echo "the load is running: ${last}"
		[ -r "${last}/now.txt" ] && cat "${last}/now.txt"
		return 0
	fi
	last=$(find "${BASE}" -maxdepth 1 -type d -name 'home-*' 2> /dev/null | sort | tail -n 1)
	if [ -n "${last}" ] && [ -r "${last}/summary.txt" ]; then
		echo
		echo "no load is running. Last one: ${last}"
		echo
		cat "${last}/summary.txt"
	fi
}

# Percentage of time each CPU was not idle between two copies of
# /proc/stat, for the CPUs of the list $3 ("20-23", "0-3,8-15").
cpu_use() {
	awk -v list="$3" '
		BEGIN {
			n = split(list, parts, ",")
			for (i = 1; i <= n; i++) {
				m = split(parts[i], ends, "-")
				for (cpu = ends[1]; cpu <= (m > 1 ? ends[2] : ends[1]); cpu++) wanted["cpu" cpu] = 1
			}
		}
		$1 in wanted {
			total = 0
			for (i = 2; i <= NF; i++) total += $i
			if (FNR == NR) { all[$1] = total; idle[$1] = $5 + $6; next }
			span = total - all[$1]
			if (span > 0) printf "%s %.1f%%  ", $1, 100 * (span - ($5 + $6 - idle[$1])) / span
		}
		END { print "" }' "$1" "$2"
}

set_scheduler() {
	for queue in "$@"; do
		[ -w "${queue}/scheduler" ] && echo "${wanted_scheduler}" > "${queue}/scheduler" 2> /dev/null
	done
}

# What one job of fio said, from its report in words: the lines with
# the amount, the time of the reads or writes, the time of the syncs,
# and the percentiles asked for.
job_lines() {
	awk -v job="$1" '
		$0 ~ "^" job ": \\(groupid" { on = 1; next }
		on && /^[a-z0-9_-]+: \(groupid/ { on = 0 }
		on && /^Run status/ { on = 0 }
		on && /(read|write): IOPS=|clat \(|sync \(|percentiles|th=\[/ { sub(/^ +/, "    "); print }
	' "$2"
}

run_load() {
	dir=$1
	io_cpus=$(domain io)
	live_cpus=$(domain live)
	play_bytes=$((TRACK_RATE * PLAY_SECONDS))
	loop=$(cat "${RUN}/loop")
	disk=$(lsblk -n -o PKNAME "$(readlink -f "${HOMES_DEVICE}")" 2> /dev/null | head -n 1)
	queues="/sys/block/${loop##*/}/queue${disk:+ /sys/block/${disk}/queue}"
	work="${HOME_DIR}/dawos-home-load"
	mkdir -p "${work}"
	wanted_scheduler=none
	# shellcheck disable=SC2086
	trap 'wanted_scheduler=none; set_scheduler ${queues}' EXIT
	trap 'exit 1' INT TERM

	run_fio() {
		if [ -n "${io_cpus}" ]; then
			taskset -c "${io_cpus}" fio "$@"
		else
			fio "$@"
		fi
	}
	common="--ioengine=io_uring --direct=1 --thread --percentile_list=50:99:99.9:99.99"

	# ---- The files of the session, written once and kept.
	echo "writing ${TRACKS} tracks of ${PLAY_SECONDS} s: $((TRACKS * play_bytes / 1048576)) MiB" > "${dir}/now.txt"
	# shellcheck disable=SC2086
	run_fio --name=global ${common} --directory="${work}" \
		--name=play --rw=write --bs=1M --iodepth=8 --nrfiles="${TRACKS}" --filesize="${play_bytes}" \
		--openfiles=16 --file_service_type=sequential --overwrite=0 --end_fsync=1 \
		--name=cache --stonewall --rw=write --bs=1M --iodepth=8 --size="${CACHE_MIB}M" --end_fsync=1 \
		--name=journal --stonewall --rw=write --bs=1M --size=64M --end_fsync=1 \
		> "${dir}/prepare.txt" 2> "${dir}/prepare.err" || echo "note: writing the tracks failed" >> "${dir}/notes.txt"

	for case in ${CASES}; do
		# Scheduler of the loop device, of the disk, and the greedy
		# reader: no, be (best-effort class) or rt (real-time class).
		case "${case}" in
		quiet) on_loop=none on_disk=none cache=no ;;
		greedy) on_loop=none on_disk=none cache=be ;;
		deadline) on_loop=mq-deadline on_disk=mq-deadline cache=be ;;
		deadline-quiet) on_loop=mq-deadline on_disk=mq-deadline cache=no ;;
		deadline-disk) on_loop=none on_disk=mq-deadline cache=be ;;
		deadline-loop) on_loop=mq-deadline on_disk=none cache=be ;;
		deadline-same) on_loop=mq-deadline on_disk=mq-deadline cache=rt ;;
		polite) on_loop=none on_disk=none cache=two ;;
		capped) on_loop=none on_disk=none cache=cap ;;
		*)
			echo "note: no case called ${case}" >> "${dir}/notes.txt"
			continue
			;;
		esac
		wanted_scheduler=${on_loop}
		set_scheduler "/sys/block/${loop##*/}/queue"
		wanted_scheduler=${on_disk}
		[ -n "${disk}" ] && set_scheduler "/sys/block/${disk}/queue"
		schedulers=
		for queue in ${queues}; do
			schedulers="${schedulers}$(echo "${queue}" | cut -d/ -f4): $(cat "${queue}/scheduler" 2> /dev/null); "
		done
		# Fresh files to record into: space reserved, never written.
		rm -f "${work}"/record.*
		echo "case ${case}: ${RUN_SECONDS} s, since $(date -u +%H:%M:%SZ)" > "${dir}/now.txt"
		greedy=
		[ "${cache}" = be ] && greedy="--name=cache --rw=randread --bs=1M --iodepth=16 --size=${CACHE_MIB}M --prioclass=2 --prio=7"
		[ "${cache}" = two ] && greedy="--name=cache --rw=randread --bs=1M --iodepth=2 --size=${CACHE_MIB}M --prioclass=2 --prio=7"
		[ "${cache}" = cap ] && greedy="--name=cache --rw=randread --bs=1M --iodepth=16 --size=${CACHE_MIB}M --rate=400m --prioclass=2 --prio=7"
		[ "${cache}" = rt ] && greedy="--name=cache --rw=randread --bs=1M --iodepth=16 --size=${CACHE_MIB}M --prioclass=1 --prio=4"
		cat /proc/stat > "${RUN}/stat-before"
		# shellcheck disable=SC2086
		run_fio --name=global ${common} --directory="${work}" --time_based --runtime="${RUN_SECONDS}" \
			--name=play --rw=read --bs=256k --iodepth=32 --nrfiles="${TRACKS}" --filesize="${play_bytes}" \
			--openfiles="${TRACKS}" --file_service_type=roundrobin --rate="$((TRACKS * TRACK_RATE))" \
			--fixedbufs --registerfiles --prioclass=1 --prio=4 \
			--name=record --rw=write --bs=256k --iodepth=1 --nrfiles=16 --filesize="${RECORD_MIB}M" \
			--file_service_type=roundrobin --fallocate=native --fdatasync=1 --rate="${RECORD_RATE}" \
			--prioclass=1 --prio=4 \
			--name=journal --rw=write --bs=4k --iodepth=1 --size=64M --overwrite=1 --fdatasync=1 \
			--rate_iops=10 --prioclass=1 --prio=4 \
			${greedy} > "${dir}/fio-${case}.txt" 2> "${dir}/fio-${case}.err" ||
			echo "note: ${case}: fio ended with an error" >> "${dir}/notes.txt"
		cat /proc/stat > "${RUN}/stat-after"
		{
			echo "== ${case}: ${RUN_SECONDS} s; schedulers: ${schedulers}cache reader: ${cache} =="
			for job in play record journal cache; do
				lines=$(job_lines "${job}" "${dir}/fio-${case}.txt")
				[ -n "${lines}" ] || continue
				echo "  ${job}:"
				echo "${lines}"
			done
			echo "  CPUs of the io domain, busy: $(cpu_use "${RUN}/stat-before" "${RUN}/stat-after" "${io_cpus:-0}")"
			[ -n "${live_cpus}" ] && echo "  live CPUs, busy: $(cpu_use "${RUN}/stat-before" "${RUN}/stat-after" "${live_cpus}")"
			[ -s "${dir}/fio-${case}.err" ] && sed 's/^/  stderr: /' "${dir}/fio-${case}.err" | head -n 6
			echo
		} >> "${dir}/summary.txt"
		sleep 5
	done
	rm -f "${work}"/record.*
	[ -s "${dir}/notes.txt" ] && cat "${dir}/notes.txt" >> "${dir}/summary.txt"
	echo "finished_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "${dir}/summary.txt"
	rm -f "${dir}/now.txt"
}

[ "$(id -u)" = 0 ] || die "must run as root"
for number in "${TRACKS}" "${PLAY_SECONDS}" "${RUN_SECONDS}" "${RECORD_MIB}" "${CACHE_MIB}"; do
	is_number "${number}" || die "TRACKS, PLAY_SECONDS, RUN_SECONDS, RECORD_MIB and CACHE_MIB are numbers"
done
mkdir -p "${RUN}"

case "${1:-}" in
'' | --status) status ;;
-h | --help) usage ;;
--create)
	size=250
	if [ "${2:-}" = --size-gib ]; then
		size=${3:-}
	fi
	is_number "${size}" || die "--size-gib takes a number of GiB"
	for tool in cryptsetup losetup mkfs.xfs fallocate; do
		command -v "${tool}" > /dev/null || die "${tool} is not in this image"
	done
	create_home "${size}"
	status
	;;
--open)
	open_home
	status
	;;
--close)
	close_home
	echo "closed"
	;;
--destroy)
	[ "${2:-}" = --yes ] || die "--destroy removes the image, every file in it and the key: say --destroy --yes"
	close_home
	mount_outer
	rm -f "${OUTER}/${IMAGE_NAME}" "${KEY}"
	umount "${OUTER}"
	echo "removed"
	;;
--start)
	label=${2:-}
	case "${label}" in
	'' | *[!A-Za-z0-9_-]*) die "--start takes a label of letters, digits, - and _" ;;
	esac
	is_open || die "the home is not open: --open (or --create) first"
	command -v fio > /dev/null || die "fio is not in this image"
	systemctl is-active --quiet "${UNIT}" 2> /dev/null && die "a load is running already"
	need_mib=$((TRACKS * TRACK_RATE * PLAY_SECONDS / 1048576 + CACHE_MIB + 16 * RECORD_MIB + 64 + 256))
	free_mib=$(df -Pm "${HOME_DIR}" | awk 'NR == 2 { print $4 }')
	if [ ! -d "${HOME_DIR}/dawos-home-load" ] && [ "${free_mib}" -lt "${need_mib}" ]; then
		die "the home has ${free_mib} MiB free, the load needs ${need_mib}"
	fi
	dir="${BASE}/home-$(date -u +%Y%m%dT%H%M%SZ)-${label}"
	mkdir -p "${dir}" || die "cannot create ${dir}"
	{
		echo "started_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
		echo "label: ${label}"
		# shellcheck source=/dev/null
		echo "image: $(. /etc/os-release && echo "${IMAGE_VERSION:-unknown}")"
		echo "kernel: $(uname -r)"
		echo "tracks: ${TRACKS} of ${PLAY_SECONDS} s; run_seconds: ${RUN_SECONDS}; cases: ${CASES}"
		echo "io_cpus: $(domain io)"
		echo "luks: $(cryptsetup luksDump "$(cat "${RUN}/loop")" 2> /dev/null | grep -E 'cipher:|sector:|Flags:' | tr -s ' \t' ' ' | tr '\n' ';')"
		echo "dm_crypt: $(dmsetup table "${MAPPING}" 2> /dev/null | cut -d ' ' -f 1-4,6-)"
		echo "fio: $(fio --version)"
	} > "${dir}/meta.txt"
	echo "${dir}" > "${RUN}/load-dir"
	copy="${RUN}/test-home.sh"
	cat "$0" > "${copy}"
	systemd-run --quiet --unit="${UNIT}" --collect \
		--description="dawOS, the load of the reference session in the encrypted home (P2.0b)" \
		--setenv=TRACKS="${TRACKS}" --setenv=PLAY_SECONDS="${PLAY_SECONDS}" --setenv=RUN_SECONDS="${RUN_SECONDS}" \
		--setenv=RECORD_MIB="${RECORD_MIB}" --setenv=CACHE_MIB="${CACHE_MIB}" --setenv=CASES="${CASES}" \
		--setenv=HOMES_DEVICE="${HOMES_DEVICE}" \
		/bin/sh "${copy}" --run "${dir}" || die "could not start the load"
	cases=0
	for _ in ${CASES}; do cases=$((cases + 1)); done
	echo "Load started: ${CASES}"
	echo "It takes about $((cases * (RUN_SECONDS + 10) / 60 + 1)) minutes, plus the time to write the tracks the first time."
	echo "Results in ${dir}"
	;;
--run)
	run_load "${2:-}"
	;;
--stop)
	systemctl stop "${UNIT}" 2> /dev/null
	echo "stopped"
	;;
*) die "unknown option '$1' (--help says what there is)" ;;
esac
