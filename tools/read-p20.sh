#!/bin/sh
# read-p20.sh — what the machine says about itself at the start of
# Phase 2 (step P2.0a): reading only, nothing is changed.
#
# It runs ON the machine, from the development PC, and its output is the
# file kept in the repository:
#
#   ssh "root@${H}" sh -s < tools/read-p20.sh \
#       > docs/misure/fase-2/letture-raccordo.txt
#
# It collects what the plan of Phase 2 marks "to be verified" before any
# code is written:
#
#   - the disk: which I/O scheduler the kernel offers (per-request I/O
#     priorities need one that reads them, risk K-25), how much room
#     there is on "homes" and "shared", whether their file systems allow
#     reflink, what encryption costs the processor (risk K-35);
#   - io_uring: whether it is on;
#   - MIDI: where the USB devices are (open point A-53), how the Scarlett
#     carries MIDI (risk K-31), which MIDI devices the kernel made;
#   - the kernel's own virtual memory (open point A-78).
#
# Serial numbers and addresses are never printed: the lines of lsusb that
# carry them are left out, and the name the user gave the interface is
# never read.

set -u

section() {
	echo
	echo "== $1 =="
}

# The first CPU of the system domain: where the little work this script
# asks for is done, away from the live CPUs.
cpu=$(sed -n 's/^ *"system": "\([0-9]*\).*/\1/p' /run/dawos/topology.json 2> /dev/null | head -n 1)
cpu=${cpu:-0}

section "when and what"
date -u '+read_utc: %Y-%m-%dT%H:%M:%SZ'
# shellcheck source=/dev/null
echo "image: $(. /etc/os-release && echo "${IMAGE_VERSION:-unknown}")"
echo "kernel: $(uname -r)"
echo "uptime_s: $(cut -d. -f1 /proc/uptime)"

section "block devices"
lsblk -o NAME,SIZE,TYPE,FSTYPE,PARTLABEL,MOUNTPOINT 2> /dev/null

section "I/O schedulers (the one in brackets is in use)"
for queue in /sys/block/*/queue; do
	[ -r "${queue}/scheduler" ] || continue
	name=${queue%/queue}
	echo "${name##*/}: $(cat "${queue}/scheduler"); rotational $(cat "${queue}/rotational" 2> /dev/null); nr_requests $(cat "${queue}/nr_requests" 2> /dev/null)"
done

section "room"
df -h 2> /dev/null | awk 'NR == 1 || /shared|homes|\/var$|\/home/'

section "file systems of the data partitions"
for label in homes shared; do
	device="/dev/disk/by-partlabel/${label}"
	if [ ! -e "${device}" ]; then
		echo "${label}: no such partition"
		continue
	fi
	where=$(findmnt -n -o TARGET --source "$(readlink -f "${device}")" 2> /dev/null | head -n 1)
	echo "${label}: mounted at ${where:-nowhere}"
	# xfs_info reads a mounted file system by its mount point, and one
	# that is not mounted by its device: neither changes anything.
	xfs_info "${where:-${device}}" 2> /dev/null | grep -E 'reflink|bsize|sunit|agcount' | sed 's/^/  /'
done

section "encryption"
cryptsetup --version 2> /dev/null
grep -E '^(name|driver|priority) ' /proc/crypto 2> /dev/null | grep -B1 -A1 -E 'xts.*aes|xts-aes' | grep -E 'driver|priority' | sort -u | head -n 6
# Two seconds of work on one CPU of the system domain, in memory only.
if command -v taskset > /dev/null 2>&1; then
	taskset -c "${cpu}" cryptsetup benchmark -c aes-xts-plain64 -s 512 2> /dev/null | grep -i aes
else
	cryptsetup benchmark -c aes-xts-plain64 -s 512 2> /dev/null | grep -i aes
fi

section "io_uring"
echo "kernel.io_uring_disabled: $(cat /proc/sys/kernel/io_uring_disabled 2> /dev/null || echo 'no such setting')"

section "what this kernel was built with"
if [ -r /proc/config.gz ]; then
	zcat /proc/config.gz | grep -E '^(# )?CONFIG_(IOSCHED_BFQ|MQ_IOSCHED_DEADLINE|MQ_IOSCHED_KYBER|BLK_CGROUP_IOPRIO|IO_URING|BLK_DEV_LOOP|DM_CRYPT|XFS_FS|SND_SEQUENCER|SND_SEQ_UMP|SND_RAWMIDI|SND_UMP|SND_UMP_LEGACY_RAWMIDI|SND_USB_AUDIO_MIDI_V2|SND_VIRMIDI|SND_SEQ_VIRMIDI|USB_GADGET|VMAP_STACK)[ =]'
else
	echo "no /proc/config.gz in this kernel"
fi

section "USB: who is on which controller"
lsusb -t 2> /dev/null
echo
lsusb 2> /dev/null | sed 's/^Bus \([0-9]*\) Device \([0-9]*\): /bus \1 device \2: /'

section "USB: how the Scarlett carries MIDI"
# Vendor 1235 is Focusrite. Of the whole description only what tells the
# interfaces and their endpoints; the line with the serial number is out.
lsusb -v -d 1235: 2> /dev/null |
	grep -E 'bcdUSB|bInterfaceNumber|bAlternateSetting|bInterfaceClass|bInterfaceSubClass|bInterfaceProtocol|bcdMSC|bcdADC|MIDIStreaming|bJackType|bNumEmbMIDIJack|bEndpointAddress|bmAttributes|Transfer Type|wMaxPacketSize|bInterval|bNumGrpTrmBlock' |
	grep -v -i serial

section "ALSA: cards and MIDI devices"
sed 's/ at usb-.*//' /proc/asound/cards 2> /dev/null
echo
grep -i -E 'midi|ump|sequencer|timer' /proc/asound/devices 2> /dev/null
echo
for node in /dev/snd/*; do
	[ -e "${node}" ] && printf '%s ' "${node##*/}"
done
echo
for midi in /proc/asound/card*/midi*; do
	[ -r "${midi}" ] || continue
	echo "-- ${midi}"
	grep -v -i -E 'serial' "${midi}" | head -n 20
done
[ -d /proc/asound/seq ] && echo "the ALSA sequencer is in this kernel" || echo "no ALSA sequencer in this kernel"

section "the kernel's own virtual memory"
grep -E '^Vmalloc' /proc/meminfo
echo "areas by who asked for them (the ten largest counts):"
awk '{ for (i = 3; i <= NF; i++) if ($i ~ /\+0x/) { who = $i; sub(/\+0x.*/, "", who); count[who]++; break } }
	END { for (who in count) print count[who], who }' /proc/vmallocinfo 2> /dev/null | sort -rn | head -n 10 | sed 's/^/  /'
echo "kernel stacks in use (kB): $(awk '/^KernelStack/ { print $2 }' /proc/meminfo)"
echo "threads: $(awk '{ print $4 }' /proc/loadavg | cut -d/ -f2)"
