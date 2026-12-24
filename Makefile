VERSION ?= 0.1.0
DEV_ENV := scripts/dev-instance-env.sh

ifeq ($(OS),Windows_NT)
SHELL := C:/msys64/usr/bin/bash.exe
DEV_ENV := C:/msys64/usr/bin/bash.exe scripts/dev-instance-env.sh
endif

.PHONY: help dev-env archcar cli build build-release check release tag publish-tag \
	desktop-install desktop-dev desktop-build desktop-package desktop-package-linux \
	ios-test ios-theme ios-device rune-dev rune-check rune-snap

help:
	@printf '%s\n' \
		'make archcar                  Run archcar sidecar in branch-scoped dev mode' \
		'make cli                      Run CLI in branch-scoped dev mode' \
		'make dev-env                  Print branch-scoped dev environment' \
		'make build                    Build workspace in dev mode' \
		'make build-release            Build workspace in release mode' \
		'make check                    Run fmt, clippy, and tests' \
		'make release VERSION=x.y.z    Run local release gate and build packages' \
		'make tag VERSION=x.y.z        Create git tag vVERSION' \
		'make publish-tag VERSION=x.y.z Push git tag vVERSION' \
		'make desktop-install          Install Electron UI deps (pnpm)' \
		'make desktop-dev              Run Electron UI in dev mode (restarts branch sidecar)' \
		'make desktop-build            Build Electron UI bundles' \
		'make desktop-package          Build sidecars + package all installers' \
		'make desktop-package-linux    Build sidecars + Linux installers only' \
		'make rune-dev                 Run the Rune desktop app against the branch dev daemon' \
		'make rune-check               Rune desktop: fmt, clippy, tests (what CI runs)' \
		'make rune-snap                Rune desktop: render fixtures to a PNG, no daemon'

dev-env:
	@$(DEV_ENV) --print

archcar:
	$(DEV_ENV) cargo run --bin archcar

cli:
	$(DEV_ENV) cargo run --bin archductor --

# The desktop UI is the Electron app: run `make desktop-dev` (it auto-spawns
# archcar). The old `make dev`/`gtk`/`run` GTK targets were retired with gtk-app.

build:
	cargo build --workspace

build-release:
	cargo build --workspace --release --locked

check:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets --locked -- -D warnings
	cargo test --workspace --locked

release:
	scripts/release-readiness.sh --version $(VERSION) --package

tag:
	git tag -a v$(VERSION) -m "v$(VERSION)"

publish-tag:
	git push origin v$(VERSION)

# ---- Rune desktop UI (crates/rune-desktop; will replace the Electron app) ----
# Its own Cargo workspace on its own toolchain, so every target runs from its
# directory. See docs/rune/ARCHITECTURE.md.

RUNE_DIR := crates/rune-desktop

# The app starts the daemon on demand. DEV_ENV points it at this checkout's
# archcar and at the branch-scoped dev data, never the installed app's.
rune-dev:
	$(DEV_ENV) cargo build --bin archcar
	$(DEV_ENV) bash -c 'cd $(RUNE_DIR) && cargo run'

rune-check:
	cd $(RUNE_DIR) && cargo fmt -- --check
	cd $(RUNE_DIR) && cargo clippy --all-targets --locked -- -D warnings
	cd $(RUNE_DIR) && RUNE_CPU_FIRST=only cargo test --locked

rune-snap:
	cd $(RUNE_DIR) && RUNE_CPU_FIRST=only cargo run -- --settle \
		--snap target/rune-snapshots/app.png --tree target/rune-snapshots/app.tree.json
	@printf '%s\n' '$(RUNE_DIR)/target/rune-snapshots/app.png'

# ---- Electron desktop UI (replaces the GTK app) ----

desktop-install:
	cd archive/desktop && pnpm install

# Dev mode needs a concrete archcar binary. Restart the branch-scoped sidecar
# before rebuilding so Electron cannot reconnect to a stale daemon.
desktop-dev:
	$(DEV_ENV) scripts/stop-dev-archcar.sh
	$(DEV_ENV) cargo build --bin archcar
	$(DEV_ENV) bash -lc 'cd archive/desktop && pnpm dev'

desktop-build:
	cd archive/desktop && pnpm build

# Package needs the release sidecars (archcar, archductor) staged into
# target/release before electron-builder bundles them via extraResources.
desktop-package: build-release
	cd archive/desktop && pnpm run dist

desktop-package-linux: build-release
	cd archive/desktop && pnpm run dist:linux

# ArchcarKit carries the iOS app's protocol/transport/state logic and builds for
# macOS too, so its tests run on the host. The live-daemon suite in it needs the
# debug archcar binary, which is why this builds it first.
ios-test:
	cargo build -p archcar
	cd ios/ArchcarKit && swift test

# Rewrites ios Theme.swift from the Rune desktop app's theme tokens. The same
# test, run without the variable, fails in the Rune lane when the file is stale.
ios-theme:
	cd $(RUNE_DIR) && ARCHDUCTOR_UPDATE_IOS_THEME=1 RUNE_CPU_FIRST=only \
		cargo test --locked --lib theme::ios_export

# Builds and installs on a plugged-in iPhone. DEVICE is the UDID from
# `xcrun devicectl list devices`; TEAM is your Apple developer team id
# (`security find-certificate -c "Apple Development" -p | openssl x509 -noout -subject`
# prints it as OU=...).
ios-device:
	cd ios && xcodegen generate
	cd ios && xcodebuild -project Archductor.xcodeproj -scheme Archductor \
		-destination 'platform=iOS,id=$(DEVICE)' -derivedDataPath build/device \
		-configuration Release \
		-allowProvisioningUpdates DEVELOPMENT_TEAM=$(TEAM) CODE_SIGN_STYLE=Automatic build
	xcrun devicectl device install app --device $(DEVICE) \
		ios/build/device/Build/Products/Release-iphoneos/Archductor.app
