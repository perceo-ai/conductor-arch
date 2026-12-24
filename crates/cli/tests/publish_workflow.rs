use std::fs;
use std::path::PathBuf;

#[test]
fn publish_build_uses_ci_verified_release_packaging() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let publish = fs::read_to_string(repo_root.join(".github/workflows/publish.yml")).unwrap();
    let ci = fs::read_to_string(repo_root.join(".github/workflows/ci.yml")).unwrap();
    let nfpm = fs::read_to_string(repo_root.join("nfpm.yaml"))
        .unwrap()
        .replace("\r\n", "\n");
    let app_run =
        fs::read_to_string(repo_root.join("packaging/appimage/archductor.AppDir/AppRun")).unwrap();
    let flatpak =
        fs::read_to_string(repo_root.join("packaging/flatpak/ai.perceo.Archductor.yml")).unwrap();
    let aur = fs::read_to_string(repo_root.join("packaging/aur/PKGBUILD")).unwrap();
    let nix = fs::read_to_string(repo_root.join("flake.nix")).unwrap();
    let homebrew =
        fs::read_to_string(repo_root.join("packaging/homebrew/Formula/archductor.rb")).unwrap();

    let png = fs::read(repo_root.join("packaging/assets/archductor.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 256);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 256);
    let ico = fs::read(repo_root.join("packaging/assets/archductor.ico")).unwrap();
    assert_eq!(&ico[..6], &[0, 0, 1, 0, 1, 0]);
    for font in [
        "MonaSansVF.ttf",
        "CommitMono-400-Regular.otf",
        "CommitMono-400-Italic.otf",
        "CommitMono-700-Regular.otf",
        "CommitMono-700-Italic.otf",
    ] {
        assert!(repo_root
            .join("packaging/assets/fonts")
            .join(font)
            .is_file());
    }
    for (name, manifest, icon_tokens, font_tokens) in [
        (
            "nfpm",
            &nfpm,
            vec![
                "src: packaging/assets/archductor.png",
                "dst: /usr/share/icons/hicolor/256x256/apps/archductor.png",
            ],
            vec![
                "src: packaging/assets/fonts",
                "dst: /usr/share/fonts/archductor",
            ],
        ),
        (
            "flatpak",
            &flatpak,
            vec![
                "packaging/assets/archductor.png",
                "/app/share/icons/hicolor/256x256/apps/ai.perceo.Archductor.png",
            ],
            vec![
                "packaging/assets/fonts/*.ttf",
                "/app/share/fonts/archductor/",
            ],
        ),
        (
            "aur",
            &aur,
            vec![
                "packaging/assets/archductor.png",
                "usr/share/icons/hicolor/256x256/apps/archductor.png",
            ],
            vec!["packaging/assets/fonts", "usr/share/fonts/archductor"],
        ),
        (
            "nix",
            &nix,
            vec![
                "packaging/assets/archductor.png",
                "$out/share/icons/hicolor/256x256/apps/archductor.png",
            ],
            vec!["packaging/assets/fonts", "$out/share/fonts/archductor"],
        ),
        (
            "homebrew",
            &homebrew,
            vec![
                "(share/\"icons/hicolor/256x256/apps\").install \"packaging/assets/archductor.png\"",
            ],
            vec![
                "(share/\"fonts/archductor\").install Dir[\"packaging/assets/fonts/*.{ttf,otf,txt}\"]",
            ],
        ),
        (
            "publish",
            &publish,
            vec![
                "packaging/assets/archductor.png",
                "$BUNDLE/share/icons/hicolor/256x256/apps/archductor.png",
                "Copy-Item packaging\\assets\\archductor.png $bundle",
            ],
            vec![
                "packaging/assets/fonts/*.ttf",
                "$BUNDLE/share/fonts/archductor/",
                "Copy-Item packaging\\assets\\fonts \"$bundle\\fonts\" -Recurse",
            ],
        ),
        (
            "ci",
            &ci,
            vec![
                "packaging/assets/archductor.png",
                "$BUNDLE/share/icons/hicolor/256x256/apps/archductor.png",
                "Copy-Item packaging\\assets\\archductor.png $bundle",
            ],
            vec![
                "packaging/assets/fonts/*.ttf",
                "$BUNDLE/share/fonts/archductor/",
                "Copy-Item packaging\\assets\\fonts \"$bundle\\fonts\" -Recurse",
            ],
        ),
    ] {
        assert!(
            icon_tokens.iter().all(|token| manifest.contains(token)),
            "{name} should install the application icon from the expected source to the expected destination"
        );
        assert!(
            font_tokens.iter().all(|token| manifest.contains(token)),
            "{name} should install the font pack from the expected source to the expected destination"
        );
    }

    assert!(
        publish.contains("Verify Windows pkg-config"),
        "Windows release should smoke-test pkgconf before cargo build"
    );
    assert!(
        !publish.contains("continue-on-error: true"),
        "publish should stay strict; CI should catch package failures before release"
    );
    assert!(
        ci.contains("linux-release-packages:"),
        "CI should build Linux release artifacts before publish"
    );
    assert!(
        ci.contains("windows-release-package:"),
        "CI should build the Windows portable ZIP before publish"
    );
    assert!(
        ci.contains("      - linux-release-packages")
            && ci.contains("      - windows-release-package")
            && ci.contains("linux-release-packages=${{ needs.linux-release-packages.result }}")
            && ci.contains("windows-release-package=${{ needs.windows-release-package.result }}"),
        "release package preview jobs should be required by ci-gate"
    );
    assert!(
        ci.contains("Build .deb") && ci.contains("Build .rpm") && ci.contains("Build AppImage"),
        "CI should exercise Linux package creation before publish"
    );
    assert!(
        ci.contains("Assemble portable Windows bundle") && ci.contains("Compress-Archive"),
        "CI should exercise Windows ZIP assembly before publish"
    );
    assert!(
        ci.contains("Scan release artifacts with Trivy"),
        "CI should scan generated release artifacts before publish"
    );
    assert!(
        publish.contains("\"PKG_CONFIG=$pkgconf\"") && ci.contains("\"PKG_CONFIG=$pkgconf\""),
        "Windows workflows should use pkgconf from the actual MSYS2 install"
    );
    assert!(
        publish.contains("steps.msys2.outputs.msys2-location")
            && ci.contains("steps.msys2.outputs.msys2-location"),
        "Windows workflows should derive MSYS2 paths from setup-msys2 output"
    );
    assert!(
        publish.contains("CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER: gcc"),
        "Windows release should use the PATH-resolved UCRT64 gcc executable"
    );
    assert!(
        publish.contains("Validate AUR package")
            && publish.contains("makepkg --noconfirm")
            && publish.contains("pacman -U --noconfirm /pkg/archductor-*.pkg.tar.*"),
        "publish should build and install the AUR package before publishing"
    );
    // v1.0.0's AUR publish failed because the PKGBUILD still built the
    // Electron app from a folder that had moved to archive/.
    assert!(
        aur.contains("cargo build --release --locked --bin archductor-rune")
            && aur.contains("\"$pkgdir/opt/$pkgname/bin/archductor-desktop\"")
            && aur.contains("share/archductor-desktop/bin/archcar")
            && !aur.contains("pnpm")
            && !aur.contains("desktop/release"),
        "the AUR package should build and install the Rune desktop app, not the Electron one"
    );
    assert!(
        publish.contains("archductor-desktop --version"),
        "the AUR validation should start the installed desktop app"
    );
    assert!(
        publish.contains("Validate Homebrew formula")
            && publish.contains("brew audit --strict --online --formula")
            && publish.contains("git config --global user.name \"Archductor Release Bot\"")
            && publish.contains("brew tap-new perceo-ai/tap")
            && publish.contains("brew install --build-from-source perceo-ai/tap/archductor")
            && publish.contains("brew test perceo-ai/tap/archductor"),
        "publish should audit, install, and test the Homebrew formula before publishing"
    );
    assert!(
        aur.contains("export LIBSQLITE3_SYS_USE_PKG_CONFIG=1")
            && homebrew.contains("ENV[\"LIBSQLITE3_SYS_USE_PKG_CONFIG\"] = \"1\"")
            && nix.contains("LIBSQLITE3_SYS_USE_PKG_CONFIG = \"1\";"),
        "source-built package managers should use distro SQLite through pkg-config"
    );
    assert!(
        !publish.contains("PKG_CONFIG: C:\\msys64\\ucrt64\\bin\\pkgconf.exe")
            && !ci.contains("PKG_CONFIG: C:\\msys64\\ucrt64\\bin\\pkgconf.exe"),
        "absolute MSYS pkgconf paths failed to spawn in GitHub Actions"
    );
    assert!(
        !publish.contains("C:\\msys64\\ucrt64") && !ci.contains("C:\\msys64\\ucrt64"),
        "Windows workflows should not assume setup-msys2 installs under C:\\msys64"
    );
    for (name, manifest, archductor_tokens) in [
        (
            "nfpm",
            &nfpm,
            vec!["src: target/release/archductor\n    dst: /usr/bin/archductor"],
        ),
        (
            "AppRun",
            &app_run,
            vec!["exec \"$SELF_DIR/usr/bin/archductor\" \"$@\""],
        ),
        (
            "flatpak",
            &flatpak,
            vec!["install -Dm755 target/release/archductor /app/bin/archductor"],
        ),
        (
            "nix",
            &nix,
            vec!["install -Dm755 target/release/archductor \"$out/bin/archductor\""],
        ),
        (
            "homebrew",
            &homebrew,
            vec!["std_cargo_args(path: \"crates/cli\")"],
        ),
        (
            "publish",
            &publish,
            vec![
                "target/release/archductor \"$BUNDLE/bin/archductor\"",
                "install -Dm755 target/release/archductor \"$APPDIR/usr/bin/archductor\"",
                "Copy-Item target\\x86_64-pc-windows-gnu\\release\\archductor.exe $bundle",
            ],
        ),
        (
            "ci",
            &ci,
            vec![
                "cp target/debug/archductor ci-artifacts/bin/",
                "target/release/archductor \"$BUNDLE/bin/archductor\"",
                "install -Dm755 target/release/archductor \"$APPDIR/usr/bin/archductor\"",
                "Copy-Item target\\x86_64-pc-windows-gnu\\release\\archductor.exe $bundle",
            ],
        ),
    ] {
        assert!(
            archductor_tokens
                .iter()
                .all(|token| manifest.contains(token)),
            "{name} should ship the plain archductor binary through exact package paths or tokens"
        );
        assert!(
            !manifest.contains("archductor-gtk"),
            "{name} should no longer reference the retired archductor-gtk binary"
        );
        assert!(
            !manifest.contains("archductor-cli"),
            "{name} packaged CLI binary should remain archductor, not archductor-cli"
        );
    }

    // Every packager has to ship the daemon, not just the CLI. `.deb`, `.rpm`,
    // the AppImage, and the Flatpak all shipped only `archductor` at one point,
    // which produces an install where every command fails at
    // `archcar is not on PATH` and `service install` cannot write a unit.
    for (name, manifest, archcar_tokens) in [
        (
            "nfpm",
            &nfpm,
            vec!["src: target/release/archcar\n    dst: /usr/bin/archcar"],
        ),
        (
            "flatpak",
            &flatpak,
            vec!["install -Dm755 target/release/archcar /app/bin/archcar"],
        ),
        (
            "nix",
            &nix,
            vec!["install -Dm755 target/release/archcar \"$out/bin/archcar\""],
        ),
        (
            "aur",
            &aur,
            vec!["install -Dm755 target/release/archcar \"$pkgdir/usr/bin/archcar\""],
        ),
        (
            "homebrew",
            &homebrew,
            vec!["std_cargo_args(path: \"crates/archcar\")"],
        ),
        (
            "publish",
            &publish,
            vec![
                "target/release/archcar \"$BUNDLE/bin/archcar\"",
                "install -Dm755 target/release/archcar \"$APPDIR/usr/bin/archcar\"",
                "Copy-Item target\\x86_64-pc-windows-gnu\\release\\archcar.exe $bundle",
            ],
        ),
        (
            "ci",
            &ci,
            vec![
                "target/release/archcar \"$BUNDLE/bin/archcar\"",
                "install -Dm755 target/release/archcar \"$APPDIR/usr/bin/archcar\"",
            ],
        ),
    ] {
        assert!(
            archcar_tokens.iter().all(|token| manifest.contains(token)),
            "{name} should ship the archcar daemon alongside the CLI; without it the install \
             cannot start a daemon or register a background service"
        );
    }
}
