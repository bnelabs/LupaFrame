# LupaFrame prereleases

LupaFrame is a work in progress. Use the bundled public practice cases to try the builds. Independent clinician review and the clinic pilot are pending.

## Install

Download files for the same version from [GitHub Releases](https://github.com/bnelabs/LupaFrame/releases). On Linux, `amd64` and `x86_64` mean the same architecture, as do `arm64` and `aarch64`.

| System | Asset | Start |
| --- | --- | --- |
| Apple silicon Mac | `*-macos-arm64.zip` | Extract the ZIP and open `LupaFrame.app`. The preview targets macOS 14 or later. |
| Windows x86-64 or ARM64 | `*-windows-*.zip` | Extract the whole folder. Double-click `Launch LupaFrame.cmd` to start the local viewer in your browser. |
| Ubuntu 24.04 or later | `*.deb` | Run `sudo apt install ./<file>.deb`, then `lupaframe`. |
| Fedora | `*.rpm` | Run `sudo dnf install ./<file>.rpm`, then `lupaframe`. The release check uses Fedora 44. |
| Arch and Arch Linux ARM | `*.pkg.tar.zst` | Run `sudo pacman -U ./<file>.pkg.tar.zst`, then `lupaframe`. |
| Other glibc Linux | `*-linux-*.tar.gz` | Extract the archive and run `./lupa-host --open` from the extracted directory. The binary needs glibc 2.39 or later. |

See [First-launch warnings](#first-launch-warnings) if macOS or Windows asks you to confirm the publisher.

Keep the terminal open while using the browser viewer. If the browser does not open, use the local URL printed in the terminal. The default URL is `http://127.0.0.1:4380`. Use `Ctrl+C` to stop the viewer. For another port, append it to the command, for example `lupaframe 4381`.

Windows and Linux packages include the browser viewer and both practice cases. The native consultation, case approval, PACS, and offline scan preparation workflows are in the macOS app. The separate ReMIND-017 and sub-olf01 packages are available for [source builds with those reference files](prototype-guide.md#procedure-library).

## First-launch warnings

Download from the [LupaFrame release page](https://github.com/bnelabs/LupaFrame/releases) and [verify the ZIP’s SHA-256](#verify-a-download) before approving a publisher warning. Stop if the checksum differs or the system reports malware.

### macOS

The app uses an ad hoc signature. Apple Developer ID signing and notarization are pending, so Gatekeeper may say it cannot verify the developer.

1. Extract the ZIP and try opening `LupaFrame.app` once in Finder.
2. Open **System Settings → Privacy & Security**, then scroll to **Security** and select **Open Anyway**.
3. Authenticate if prompted, then select **Open** to confirm.

[Apple’s instructions and screenshot of Open Anyway](https://support.apple.com/en-us/102445)

### Windows

The executable is unsigned. Microsoft Defender SmartScreen may show **Windows protected your PC**.

1. Extract the whole ZIP to a folder and open `Launch LupaFrame.cmd` from that folder.
2. If SmartScreen shows the publisher warning, select **More info**.
3. Select **Run anyway** if the option is available and the ZIP matched the release checksum.

Some Windows 11 systems enforce Smart App Control, and managed devices can block unsigned apps. If your device offers no per-app option, contact your administrator. [Microsoft’s SmartScreen steps](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/publish-first-app) · [Smart App Control](https://support.microsoft.com/en-us/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions)

## Linux packaging

### Arch recipe

The `*-aur-recipe.tar.gz` asset contains a `PKGBUILD` and `.SRCINFO` for both architectures. Extract it and put the matching `*-linux-*.tar.gz` asset beside `PKGBUILD`. Run `makepkg -si` as your normal user. `makepkg` checks the archive hash from the recipe. Download both files from the same release. Use the matching packages above for direct installation. [Arch package guidelines](https://wiki.archlinux.org/title/AUR_submission_guidelines)

## Verify a download

Compare each downloaded file with its corresponding entry in `SHA256SUMS.txt`. Use `sha256sum FILE` on Linux, `shasum -a 256 FILE` on macOS, or `Get-FileHash FILE -Algorithm SHA256` in PowerShell.

## Cut a prerelease

1. Choose a fresh `0.Y.Z-alpha.N`, `0.Y.Z-beta.N`, or `0.Y.Z-rc.N` version. For another build of the same milestone, increment the prerelease number. Update the shared version in `Cargo.toml`, refresh `Cargo.lock`, and add a dated entry in `CHANGELOG.md`. Run `python3 tools/release.py downloads` for the README table. [Semantic Versioning](https://semver.org/)
2. Merge the release changes. Run the **WIP prerelease** workflow on `main` with **Publish the prerelease** selected, or push a matching `v` tag. Running it with publication cleared builds the packages for inspection.
3. The workflow checks package architectures and starts the packaged viewer on Windows and Linux. It checks the Ubuntu and Fedora installs, the Arch package contents, and the signed Apple silicon ZIP. GitHub publishes the version only after all package jobs pass. Check the release page for the files and checksums.
