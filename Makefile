# dawOS — top-level entry points.
#
# This Makefile only drives Buildroot and the helper scripts; it holds no
# build logic of its own. Run "make help" for the list of targets.

SHELL := /bin/bash
.DEFAULT_GOAL := help

TOP := $(CURDIR)
BR_DIR := $(TOP)/buildroot
EXT_DIR := $(TOP)/external

# Overridable from the command line or the environment.
O ?= $(TOP)/output
DL ?= $(TOP)/dl
DEFCONFIG ?= dawos_x86_64_dev_defconfig
# Number of parallel compile jobs. Empty means Buildroot's default, one
# more than the CPUs it sees. Lower it when RAM is short, about one job
# per GiB: "make image JOBS=6". "make check-env" suggests a value.
JOBS ?=

# markdownlint-cli2 release used by "make lint" and by the lint workflow.
# 0.17.2 is the last line that runs on Node.js 18, the version packaged by
# Ubuntu 24.04; newer releases need Node.js 20 or 22.
MARKDOWNLINT_VERSION := 0.17.2

# Every shell script of the project, wherever it lives.
OVERLAY_DIR := $(EXT_DIR)/board/dawos/x86_64/rootfs-overlay
SHELL_SOURCES := $(wildcard tools/*.sh) \
	$(wildcard $(EXT_DIR)/board/dawos/x86_64/*.sh) \
	$(wildcard $(OVERLAY_DIR)/usr/libexec/dawos/*) \
	$(wildcard $(OVERLAY_DIR)/usr/bin/*) \
	$(wildcard $(OVERLAY_DIR)/usr/lib/systemd/system-generators/*) \
	$(wildcard $(OVERLAY_DIR)/etc/profile.d/*.sh)

# Buildroot refuses paths with spaces, and so do we, early and clearly.
ifneq ($(word 2,$(TOP)),)
$(error The repository path contains spaces: move it, e.g. to ~/daw-os)
endif

# One place for the Buildroot invocation: out-of-tree build, our external
# tree, download cache kept outside the output so "make distclean" keeps it.
BR_MAKE = $(MAKE) -C $(BR_DIR) BR2_EXTERNAL=$(EXT_DIR) O=$(O) BR2_DL_DIR=$(DL) \
	$(if $(JOBS),BR2_JLEVEL=$(JOBS))

.PHONY: help
help: ## Show this help
	@awk 'BEGIN { FS = ":.*## " } /^[a-zA-Z0-9_%-]+:.*## / { printf "  %-18s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

.PHONY: check-env
check-env: ## Check that this machine can build and run dawOS (step P0.1)
	@tools/check-env.sh

# The submodule is not fetched by a plain "git clone".
$(BR_DIR)/Makefile:
	@echo "Buildroot submodule missing: run 'git submodule update --init'" >&2
	@exit 1

# The Buildroot configuration follows the defconfig: it is (re)created when
# missing and whenever the defconfig is newer, for example after "git pull".
# Local "make menuconfig" changes are lost at that point: save them first.
$(O)/.config: $(EXT_DIR)/configs/$(DEFCONFIG) | $(BR_DIR)/Makefile
	$(BR_MAKE) $(DEFCONFIG)

.PHONY: config
config: | $(BR_DIR)/Makefile ## (Re)apply the defconfig, discarding local menuconfig changes
	$(BR_MAKE) $(DEFCONFIG)

# Buildroot does not rebuild a package whose options changed. systemd is
# the one we reconfigure as the system grows (boot loader, updates, ...),
# and util-linux gains a tool now and then: when the options of one of
# them differ from those of its last build it is cleaned here, so that
# "make image" rebuilds it. See tools/package-options.sh.
# Each entry reads "package:prefix of its options in .config".
WATCHED_PACKAGES := systemd:BR2_PACKAGE_SYSTEMD util-linux:BR2_PACKAGE_UTIL_LINUX

# --- The audio engine (crates/) ---------------------------------------------------
# cargo is always run inside crates/, where rust-toolchain.toml fixes the
# compiler, with the sources of the external crates taken from
# crates/vendor and never from the network.
CRATES_DIR := $(TOP)/crates
ENGINE_VENDOR := $(CRATES_DIR)/vendor/.dawos-vendored
ENGINE_CARGO = cd $(CRATES_DIR) && cargo --config cargo/vendored.toml

# The external crates, downloaded once and checked against the checksums
# of Cargo.lock; again whenever Cargo.lock changes.
$(ENGINE_VENDOR): $(CRATES_DIR)/Cargo.lock
	cd $(CRATES_DIR) && cargo vendor --locked vendor > /dev/null
	touch $@

.PHONY: engine-vendor
engine-vendor: $(ENGINE_VENDOR) ## Download the external crates of the engine into crates/vendor (needs the network, once)

.PHONY: engine
engine: $(ENGINE_VENDOR) ## Build the engine on this PC (crates/target/release/dawos-engine)
	$(ENGINE_CARGO) build --offline --locked --release

.PHONY: engine-test
engine-test: $(ENGINE_VENDOR) ## Run the tests of the engine on this PC
	$(ENGINE_CARGO) test --offline --locked

.PHONY: model-speed
model-speed: $(ENGINE_VENDOR) ## Measure what the model of the project costs on this PC
	$(ENGINE_CARGO) run --offline --locked --release -q -p dawos-model --example model-speed

.PHONY: command-speed
command-speed: $(ENGINE_VENDOR) ## Measure what a command costs before the disk, on this PC
	$(ENGINE_CARGO) run --offline --locked --release -q -p dawos-command --example command-speed

.PHONY: journal-speed
journal-speed: $(ENGINE_VENDOR) ## Measure what the journal costs on a disk of this PC (DIR=folder, default the temporary one)
	$(ENGINE_CARGO) run --offline --locked --release -q -p dawos-journal --example journal-speed -- $(DIR)

.PHONY: session-build
session-build: $(ENGINE_VENDOR) ## Build dawos-session and dawos-ctl for this PC (crates/target/release)
	$(ENGINE_CARGO) build --offline --locked --release -p dawos-session

.PHONY: session-speed
session-speed: $(ENGINE_VENDOR) ## Measure what a command costs through the session, and opening and closing a project (DIR=folder, default the temporary one)
	$(ENGINE_CARGO) run --offline --locked --release -q -p dawos-session --example session-speed -- $(DIR)

.PHONY: engine-lint
engine-lint: $(ENGINE_VENDOR) ## Check the Rust code: formatting, and clippy without a single warning
	cd $(CRATES_DIR) && cargo fmt --all --check
	$(ENGINE_CARGO) clippy --offline --locked --all-targets -- -D warnings

# Packages whose source is a directory of this repository: Buildroot
# copies it once and never again, so "make image" has them copied and
# built anew every time. Each rebuilds only what changed.
LOCAL_SOURCE_PACKAGES := dawos-engine

.PHONY: image
image: $(O)/.config $(ENGINE_VENDOR) ## Build the whole image (output/images/disk.img); JOBS=N limits parallelism
	@for entry in $(WATCHED_PACKAGES); do \
		package=$${entry%%:*}; prefix=$${entry#*:}; \
		if tools/package-options.sh changed "$(O)" "$${package}" "$${prefix}"; then \
			echo "make image: the options of $${package} changed since it was built: rebuilding it (several minutes)"; \
			$(BR_MAKE) "$${package}-dirclean" || exit 1; \
		fi; \
	done
	$(BR_MAKE) $(addsuffix -rebuild,$(LOCAL_SOURCE_PACKAGES))
	$(BR_MAKE) all
	@for entry in $(WATCHED_PACKAGES); do \
		tools/package-options.sh record "$(O)" "$${entry%%:*}" "$${entry#*:}"; \
	done

.PHONY: menuconfig
menuconfig: $(O)/.config ## Edit the Buildroot configuration
	$(BR_MAKE) menuconfig

.PHONY: linux-menuconfig
linux-menuconfig: $(O)/.config ## Edit the kernel configuration (then update the fragments by hand)
	$(BR_MAKE) linux-menuconfig

# Buildroot writes a minimal defconfig without comments. Ours is commented
# and maintained by hand, so the result goes to a side file to be merged.
.PHONY: savedefconfig
savedefconfig: $(O)/.config ## Write the current configuration to output/defconfig.saved
	$(BR_MAKE) savedefconfig BR2_DEFCONFIG=$(O)/defconfig.saved
	@echo "Compare with: diff <(grep -v '^#' external/configs/$(DEFCONFIG) | grep .) $(O)/defconfig.saved"

.PHONY: qemu
qemu: ## Boot the image in QEMU with a serial console (exit: Ctrl-A then X)
	@tools/run-qemu.sh

.PHONY: qemu-test
qemu-test: ## Boot the image in QEMU and check the boot report (PASS/FAIL)
	@tools/run-qemu.sh --test --expect secureboot=1 --expect verity=1 --expect profile=generic --expect tune=off --expect timers=none --expect var=state

.PHONY: qemu-profile-test
qemu-profile-test: ## Boot a machine profile in a virtual machine shaped after it: PROFILE=<name> (default 285k) [EXPECT="key=value ..."]
	@tools/run-qemu.sh --test --profile $(or $(PROFILE),285k) --expect secureboot=1 --expect verity=1 --expect timers=none --expect var=state \
		$(foreach expected,$(EXPECT),--expect $(expected))

.PHONY: qemu-tamper-test
qemu-tamper-test: ## Change one byte in a copy of the image: the boot must stop. WHAT=root (default), verity or uki
	@tools/run-qemu.sh --test --tamper $(or $(WHAT),root)

.PHONY: qemu-ab-test
qemu-ab-test: ## Two system images on one disk. WHAT=bad (default): slot B damaged; WHAT=unit: a unit fails in slot B; in both slot A must take over. WHAT=good: slot B must boot
	@tools/run-qemu.sh --test --ab-test $(or $(WHAT),bad)

.PHONY: qemu-update-test
qemu-update-test: ## The machine updates itself from a local server. WHAT=good (default): the new image must boot; WHAT=tampered: the update must be refused
	@tools/run-qemu.sh --test --update-test $(or $(WHAT),good)

.PHONY: qemu-audio-test
qemu-audio-test: ## The audio engine on a software sound card in a virtual machine: tone out and back, xrun, card lost, stuck thread
	@tools/run-qemu.sh --test --audio-test --profile $(or $(PROFILE),285k)

.PHONY: qemu-installer
qemu-installer: ## Rehearse the installation: boot the stick image with a blank NVMe disk
	@tools/run-qemu.sh --installer

.PHONY: qemu-target
qemu-target: ## Boot the disk installed by the rehearsal (exit: Ctrl-A then X)
	@tools/run-qemu.sh --target

.PHONY: qemu-target-test
qemu-target-test: ## Boot the disk installed by the rehearsal and check the boot report
	@tools/run-qemu.sh --target --test --expect secureboot=1 --expect verity=1 --expect profile=generic --expect tune=off --expect timers=none --expect var=state

.PHONY: remote-test
remote-test: ## Check a real machine over SSH: make remote-test HOST=<address> [PROFILE=<boot profile it must be running>] [SECUREBOOT=0] [EXPECT="key=value ..."]
	@tools/remote-check.sh $(HOST) --expect secureboot=$(or $(SECUREBOOT),1) --expect verity=1 \
		--expect profile=$(or $(PROFILE),generic) --expect tune=$(if $(filter-out generic,$(PROFILE)),ok,off) \
		--expect timers=none --expect var=state $(foreach expected,$(EXPECT),--expect $(expected))

.PHONY: remote-update
remote-update: ## Send the last build to a real machine, which installs it in its free slot: make remote-update HOST=<address> [REBOOT=1]
	@tools/remote-update.sh $(HOST) $(if $(REBOOT),--reboot)

.PHONY: measure-prepare
measure-prepare: ## After every boot of a machine: copy the tools, keep results on disk: make measure-prepare HOST=<address>
	@tools/prepare-measure.sh $(HOST)

.PHONY: measure-fetch
measure-fetch: ## Copy measurement results from a machine: make measure-fetch HOST=<address>
	@tools/fetch-measure.sh $(HOST)

# The script is copied at every call: the image under test is frozen, so
# the campaign lives in tools/ and not in the image.
.PHONY: campaign
campaign: ## Step P0.7 on a real machine: make campaign HOST=<address> DO="--start trial" (or "--start short", "--start long", --stop, --cleanup; nothing: --status)
	@ssh -o ConnectTimeout=10 root@$(HOST) 'mkdir -p /var/lib/dawos && cat > /var/lib/dawos/campaign.sh.new && mv /var/lib/dawos/campaign.sh.new /var/lib/dawos/campaign.sh' < tools/campaign.sh
	@ssh -o ConnectTimeout=10 root@$(HOST) sh /var/lib/dawos/campaign.sh $(or $(DO),--status)

.PHONY: campaign-net
campaign-net: ## Network traffic for the campaign, from this PC, until the campaign ends: make campaign-net HOST=<address> [ONE=N: through N fixed SSH connections]
	@$(if $(ONE),ONE=$(ONE)) tools/campaign-net.sh $(HOST)

.PHONY: test-home
test-home: ## Step P2.0b on a real machine: the encrypted home of the projects, and the load of the reference session in it: make test-home HOST=<address> [DO="--create" | "--open" | "--close" | "--start LABEL" | "--stop"] [TRACKS=256] [RUN_SECONDS=300] (nothing: what is there, and the last load)
	@ssh -o ConnectTimeout=10 root@$(HOST) 'mkdir -p /var/lib/dawos && cat > /var/lib/dawos/test-home.sh.new && mv /var/lib/dawos/test-home.sh.new /var/lib/dawos/test-home.sh' < tools/test-home.sh
	@ssh -o ConnectTimeout=10 root@$(HOST) $(if $(TRACKS),TRACKS=$(TRACKS)) $(if $(PLAY_SECONDS),PLAY_SECONDS=$(PLAY_SECONDS)) $(if $(RUN_SECONDS),RUN_SECONDS=$(RUN_SECONDS)) $(if $(CASES),CASES='"$(CASES)"') sh /var/lib/dawos/test-home.sh $(or $(DO),--status)

.PHONY: session-disk
session-disk: ## Step P2.2f on a real machine: the session and the journal on the disk of the encrypted home, and the checks of the session as a service: make session-disk HOST=<address> [DO="--run LABEL"] [RUNS=3] (nothing: the last summary)
	@ssh -o ConnectTimeout=10 root@$(HOST) 'mkdir -p /var/lib/dawos && cat > /var/lib/dawos/session-disk.sh.new && mv /var/lib/dawos/session-disk.sh.new /var/lib/dawos/session-disk.sh' < tools/session-disk.sh
	@ssh -o ConnectTimeout=10 root@$(HOST) $(if $(RUNS),RUNS=$(RUNS)) sh /var/lib/dawos/session-disk.sh $(DO)

.PHONY: session-cut
session-cut: ## Step P2.2f on a real machine: the machine stopped at once while the session writes, and what is found after: make session-cut HOST=<address> [ROUNDS=5] [HOW=sysrq|power]
	@tools/session-cut.sh $(if $(ROUNDS),--rounds $(ROUNDS)) $(if $(HOW),--how $(HOW)) $(HOST)

.PHONY: audio-hours
audio-hours: ## Steps P1.6e and P1.7g on a real machine: the engine on the sound card for hours, in the background: make audio-hours HOST=<address> DO="--start LABEL" [CASES="swap"] [RATE=48000] [REQUIRE_CAMPAIGN=1] [ASAP=1] [BUS_LOOK=0] [BUS_EVERY=900] [SECONDS_JUDGED=86400] (or DO=--stop; nothing: the status)
	@ssh -o ConnectTimeout=10 root@$(HOST) 'mkdir -p /var/lib/dawos && cat > /var/lib/dawos/audio-hours.sh.new && mv /var/lib/dawos/audio-hours.sh.new /var/lib/dawos/audio-hours.sh' < tools/audio-hours.sh
	@ssh -o ConnectTimeout=10 root@$(HOST) $(if $(CASES),CASES='"$(CASES)"') $(if $(RATE),RATE=$(RATE)) $(if $(SECONDS_JUDGED),SECONDS_JUDGED=$(SECONDS_JUDGED)) $(if $(REQUIRE_CAMPAIGN),REQUIRE_CAMPAIGN=$(REQUIRE_CAMPAIGN)) $(if $(ASAP),ASAP=$(ASAP)) $(if $(BUS_LOOK),BUS_LOOK=$(BUS_LOOK)) $(if $(BUS_EVERY),BUS_EVERY=$(BUS_EVERY)) sh /var/lib/dawos/audio-hours.sh $(or $(DO),--status)

.PHONY: lint
lint: engine-lint ## Run shellcheck, markdownlint, rustfmt and clippy, and look for addresses that must not be committed
	shellcheck $(SHELL_SOURCES)
	tools/check-private.sh
	npx --yes markdownlint-cli2@$(MARKDOWNLINT_VERSION)

# Pass any other target straight to Buildroot, e.g. "make br-linux-rebuild".
br-%: $(O)/.config
	$(BR_MAKE) $*

.PHONY: clean
clean: | $(BR_DIR)/Makefile ## Remove build results, keep configuration and downloads
	$(BR_MAKE) clean

.PHONY: distclean
distclean: ## Remove the whole output tree (downloads in dl/ are kept)
	rm -rf $(O)
