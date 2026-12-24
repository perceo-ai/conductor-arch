# Packaging

Packaging is not the product-readiness gate. These commands validate release
artifacts, but public release readiness depends on the app workflow in
`docs/manual-testing-checklist.md`.

Do not call packaging release-ready until the app workflow has been manually
validated on the announced platform: repository onboarding/settings, workspace creation,
embedded agent sessions, terminal/runtime, diff/review/checks/todos, PR
merge/archive, history, provider/MCP status, customization settings, and known
gaps documented. Native Windows now has intentional process, PTY, path, shell,
IPC, compile, and ZIP packaging boundaries, but the ZIP remains preview-only
until its real Windows checklist passes. macOS is not a release target.

## Build packages locally

## Typography assets

The app theme uses the bundled `Mona Sans` variable font for UI text and
`Commit Mono` for code-like surfaces. Native packages install these fonts into
their platform font-data location; the Windows portable bundle loads its font
directory privately when the app starts.

Do not replace the app CSS with `Inter`, `Geist`, or other generic SaaS font
defaults when packaging. The runtime CSS already includes the fallback stacks
needed for systems where Mona Sans or Commit Mono are not installed.

Install [nfpm](https://nfpm.goreleaser.com/):

```bash
# Linux
curl -fsSL https://github.com/goreleaser/nfpm/releases/download/v2.38.0/nfpm_2.38.0_Linux_x86_64.tar.gz \
  | tar -xz -C /usr/local/bin nfpm
```

Build the release binary first:

```bash
cargo build --workspace --release --locked
```

Or run the local release-readiness gate from the repository root. Package mode
only creates artifacts on Linux; on other platforms, use the tag-driven CI
workflow for Linux artifacts.

```bash
scripts/release-readiness.sh --version 0.1.0
scripts/release-readiness.sh --version 0.1.0 --package
```

### .deb (Ubuntu / Debian)

```bash
VERSION=0.1.0 nfpm package --packager deb --target dist/
sudo dpkg -i dist/archductor_0.1.0-1_amd64.deb
```

### .rpm (Fedora / openSUSE)

```bash
VERSION=0.1.0 nfpm package --packager rpm --target dist/
sudo rpm -i dist/archductor-0.1.0-1.x86_64.rpm
```

### AppImage

```bash
# Install appimagetool
curl -fsSL -o /usr/local/bin/appimagetool \
  https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
chmod +x /usr/local/bin/appimagetool

# Copy binary into AppDir
install -Dm755 target/release/archductor \
  packaging/appimage/archductor.AppDir/usr/bin/archductor

# Build AppImage
appimagetool --appimage-extract-and-run \
  packaging/appimage/archductor.AppDir \
  dist/archductor-0.1.0-x86_64.AppImage
```

The AppImage runs the `archductor` CLI and forwards any arguments to it, for
example:

```bash
./dist/archductor-0.1.0-x86_64.AppImage doctor
```

### AUR (Arch Linux)

The AUR package builds the Rust sidecars **and** the desktop app, so it
installs the full product: the `archductor` CLI, the `archcar` daemon, and the
`archductor-desktop` GUI (with a `.desktop` launcher entry and icon). The
desktop app is the Rune app in `crates/rune-desktop`, a Cargo workspace of its
own, so the build is two `cargo build` runs and needs only the Rust toolchain;
cargo fetches the Rune crates from their git repository during the build.

Arch builds with its own `rust` package, which does not read the repository's
`rust-toolchain.toml` pins. It has to be at least the version
`crates/rune-desktop/rust-toolchain.toml` names.

```bash
scripts/update-aur-checksum.sh 0.1.0 <64-character-sha256>
cd packaging/aur
makepkg -si
```

Layout after install:

- `/usr/bin/archductor` — CLI
- `/usr/bin/archcar` — daemon
- `/usr/bin/archductor-desktop` → `/opt/archductor/bin/archductor-desktop` — GUI
- `/opt/archductor/share/archductor-desktop/bin/{archcar,archductor}` — links to
  the two programs above, where the app looks for its sidecars
- `/usr/share/applications/archductor.desktop`, icon under `hicolor/256x256`

### Nix

```bash
nix build
nix run .#archductor -- doctor
```

Use `nix develop` for a Rust development shell.

### Homebrew Tap (Linuxbrew)

```bash
brew tap perceo-ai/tap
brew install archductor
archductor doctor
```

The formula source lives in `packaging/homebrew/Formula/archductor.rb`; the
tag-driven publish workflow copies it to `perceo-ai/homebrew-tap`.

### Flatpak (experimental)

The Flatpak build requires `flatpak-builder`, the GNOME 50 SDK, and the Rust SDK
extension:

```bash
flatpak install flathub org.gnome.Platform//50 org.gnome.Sdk//50
flatpak install flathub org.freedesktop.Sdk.Extension.rust-stable//25.08

# Refresh Rust crate sources after Cargo.lock changes
flatpak-cargo-generator.py Cargo.lock -o packaging/flatpak/cargo-sources.json

# Build and install locally
flatpak-builder --install --user --force-clean \
  build-dir \
  packaging/flatpak/ai.perceo.Archductor.yml

# Run
flatpak run ai.perceo.Archductor
```

> **Note:** The Flatpak sandbox requires `--filesystem=host` to access arbitrary
> repository paths. The app works best installed from AppImage or native packages.
>
> **Pending Electron conversion:** this manifest predates the Electron GUI — it
> still builds only the `archductor` CLI against the GNOME runtime and sets it as
> the launch `command`, so `flatpak run` starts the CLI, not the desktop app. A
> real GUI Flatpak needs the `org.freedesktop.Platform` runtime plus
> `flatpak-node-generator`-vendored offline npm sources for the `desktop/` build.
> That conversion must be validated with `flatpak-builder` before it ships, so it
> is tracked as follow-up work rather than bundled into the AUR GUI fix. Use the
> AUR package, AppImage, or `.deb`/`.rpm` for the desktop GUI today.

### Windows portable ZIP (preview)

The tag workflow builds `archductor-<version>-windows-x86_64.zip` with the CLI
and archcar sidecar. The workflow also emits `SHA256SUMS-windows.txt`. The
Archductor desktop app is packaged separately as an Electron app.

Before promotion beyond preview, validate extraction, CLI doctor,
project/workspace creation, PTY sessions, provider sessions, stop/restart,
upgrade-over-extracted-install, and checksum verification on real Windows.

## CI release

Push a tag to trigger the publish workflow:

```bash
git tag v0.1.0
git push origin v0.1.0
```

The workflow builds tarball + .deb + .rpm + AppImage on `ubuntu-24.04` and the
portable Windows ZIP on `windows-2025`, then attaches the artifacts to the
GitHub release.

For a manual dry run from the Actions UI, run the `Publish` workflow with an
explicit version such as `0.1.0`. Manual dispatch does not create a GitHub
release unless it runs on a tag, but it still builds and uploads package
artifacts for inspection.

Release readiness requires more than attached artifacts. The Perceo-owned APT
and DNF repositories are published from `perceo-site` at
`https://www.perceo.ai/apt` and `https://www.perceo.ai/rpm`; the Homebrew tap is
`perceo-ai/homebrew-tap` and installs the CLI/headless package. Use
`packaging/public-repositories.md` for the APT, DNF, and Homebrew listing
checklist and `scripts/check-public-repository-listing.sh` for the local
metadata/artifact gate. Official Debian, Ubuntu, Fedora, and Homebrew/core
submissions remain human-owned. Each channel should be tag-driven where
supported, publish checksums where supported, and have documented rollback or
yanking steps.

The release pipeline must also keep the `perceo.ai` site and static package
repository files current. Treat the site build as a required release gate when
package commands, repository hostnames, supported channels, known limits, or
GitHub release artifact names change.
