"""Build or check LupaFrame prerelease artifacts without installing them locally."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import socket
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parent.parent
PACKAGING = ROOT / "packaging"
LINUX = PACKAGING / "linux"
ARCHITECTURES = ("x86_64", "aarch64")
ELF = {"x86_64": 0x3E, "aarch64": 0xB7}
PE = {"x86_64": 0x8664, "aarch64": 0xAA64}
PRERELEASE = re.compile(r"(0\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*))-(alpha|beta|rc)\.([1-9][0-9]*)\Z")
REPOSITORY = "https://github.com/bnelabs/LupaFrame"
WIP = "Work in progress. Use the bundled practice cases for engineering evaluation."


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def release_parts(version):
    match = PRERELEASE.fullmatch(version)
    if match is None:
        raise ValueError("Use a 0.Y.Z-alpha.N, beta.N, or rc.N prerelease version.")
    return match.groups()


def upstream_version():
    metadata = json.loads(
        run("cargo", "metadata", "--no-deps", "--locked", "--format-version", "1",
            cwd=ROOT, stdout=subprocess.PIPE).stdout
    )
    versions = {package["version"] for package in metadata["packages"]}
    if len(versions) != 1:
        raise ValueError("Workspace crates must share a version.")
    version = versions.pop()
    release_parts(version)
    return version


def download_rows(version):
    return (
        ("macOS 14+ (Apple silicon)", "ZIP", None, f"lupaframe-{version}-macos-arm64.zip"),
        ("Windows", "ZIP", *(f"{browser_name(version, 'windows', arch)}.zip" for arch in ARCHITECTURES)),
        ("Ubuntu 24.04+", "DEB", *(f"lupaframe_{version}_{arch}.deb" for arch in ("amd64", "arm64"))),
        ("Fedora", "RPM", *(f"lupaframe-{version}-1.{arch}.rpm" for arch in ARCHITECTURES)),
        ("Arch / Arch Linux ARM", "PKG", *(f"lupaframe-bin-{arch_version(version)}-1-{arch}.pkg.tar.zst"
                                          for arch in ARCHITECTURES)),
        ("Linux portable", "TAR.GZ", *(f"{browser_name(version, 'linux', arch)}.tar.gz" for arch in ARCHITECTURES)),
    )


def download_url(version, filename):
    return f"{REPOSITORY}/releases/download/v{version}/{filename}"


def download_table(version):
    lines = ["| Platform | x86-64 | ARM64 |", "| --- | --- | --- |"]
    for platform, label, x86, arm in download_rows(version):
        x86_link = f"[{label}]({download_url(version, x86)})" if x86 else "—"
        lines.append(f"| {platform} | {x86_link} | [{label}]({download_url(version, arm)}) |")
    return "\n".join(lines)


def notes(version):
    text = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    entry = re.search(rf"^## \[{re.escape(version)}\] - \d{{4}}-\d{{2}}-\d{{2}}\n"
                      r"(.*?)(?=^## |\n\[[^\n]+\]: |\Z)", text, re.MULTILINE | re.DOTALL)
    if entry is None or not entry[1].strip():
        raise ValueError(f"Add a dated changelog entry for {version}.")

    # alpha.1 is covered by the Education License on main.
    source_ref = "main" if version == "0.1.0-alpha.1" else f"v{version}"
    release_source = f"{REPOSITORY}/blob/{source_ref}"
    checksums = download_url(version, "SHA256SUMS.txt")
    arch_recipe = download_url(version, f"lupaframe-{version}-aur-recipe.tar.gz")
    return (
        f"**{WIP}**\n\n"
        f"## Downloads\n\n{download_table(version)}\n\n"
        f"[Install guide]({release_source}/docs/releases.md) · "
        f"[SHA-256 checksums]({checksums}) · [AUR recipe]({arch_recipe})\n\n"
        "**First launch.** The Mac app uses an ad hoc signature. Apple Developer ID signing "
        "and notarization are pending, and the Windows executable is unsigned. You may see a "
        f"publisher warning. [How to verify and open the app]({REPOSITORY}/blob/main/docs/releases.md#first-launch-warnings)\n\n"
        "## Try a practice case\n\n"
        "- **Mac** · Open LupaFrame and choose **Inspect MRI** on either bundled procedure. "
        "Use the axial, coronal, or sagittal view to locate the finding.\n"
        "- **Windows and Linux** · Open LupaFrame, pick a case, turn the 3D model, "
        "and move through the MRI slices.\n\n"
        f"[Watch the bundled meningioma preview]({release_source}/native/assets/meningioma-resection.mp4)\n\n"
        f"## Changes in {version}\n\n{entry[1].strip()}\n\n"
        "Free for education. Commercial use requires a separate paid agreement. "
        f"[Education License]({release_source}/LICENSE)\n"
    )


def digest(file):
    sha256 = hashlib.sha256()
    with file.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            sha256.update(chunk)
    return sha256.hexdigest()


def verify_machine(binary, system, arch):
    with binary.open("rb") as source:
        header = source.read(64)
        if system == "windows":
            source.seek(struct.unpack_from("<I", header, 0x3C)[0])
            signature, machine = struct.unpack("<4sH", source.read(6))
            valid = header[:2] == b"MZ" and signature == b"PE\0\0" and machine == PE[arch]
        elif system == "linux":
            machine = struct.unpack_from("<H", header, 18)[0]
            valid = header[:6] == b"\x7fELF\x02\x01" and machine == ELF[arch]
        else:
            signature, machine = struct.unpack_from("<II", header)
            valid = signature == 0xFEEDFACF and machine == 0x0100000C and arch == "aarch64"
    if not valid:
        raise ValueError(f"{binary} is not a native {system} {arch} binary.")


def smoke_host(binary, system, arch, version):
    binary = binary.resolve()
    verify_machine(binary, system, arch)
    version_output = run(binary, "--version", capture_output=True, text=True).stdout.strip()
    if version_output != f"LupaFrame {version} (work in progress)":
        raise ValueError(f"Unexpected host version: {version_output}")

    with tempfile.TemporaryDirectory(prefix="lupa-smoke-") as scratch:
        log = Path(scratch) / "host.log"
        with log.open("wb") as output:
            server = subprocess.Popen([binary, "--no-open", "0"], cwd=scratch,
                                      stdout=output, stderr=subprocess.STDOUT)
            try:
                for _ in range(100):
                    log_text = log.read_text(encoding="utf-8")
                    address = re.search(r"http://127\.0\.0\.1:\d+", log_text)
                    if address:
                        break
                    if server.poll() is not None:
                        raise ValueError(f"Host exited before listening: {log_text}")
                    time.sleep(0.2)
                else:
                    raise ValueError(f"Host startup timed out: {log_text}")

                def fetch(path, first=None, media_type=None):
                    with urllib.request.urlopen(address[0] + path, timeout=10) as response:
                        if media_type and response.headers.get_content_type() != media_type:
                            raise ValueError(f"Unexpected media type for {path}.")
                        return response.read() if first is None else response.read(first)

                if b"Work in progress" not in fetch("/") or not fetch("/pkg/lupa_viewer.js"):
                    raise ValueError("The release viewer did not serve its HTML and JavaScript.")
                if fetch("/pkg/lupa_viewer_bg.wasm", 4, "application/wasm") != b"\0asm":
                    raise ValueError("The bundled WebAssembly module did not load.")
                for folder in ("/case", "/case/schwannoma"):
                    fetch(folder + "/demo.json")
                    if fetch(folder + "/volume.gz", 2) != b"\x1f\x8b":
                        raise ValueError(f"The bundled scan in {folder} did not load.")
            finally:
                if server.poll() is None:
                    server.terminate()
                    server.wait(timeout=10)
    print(f"Verified {system} {arch} {version}: native executable and packaged assets.")


def smoke_desktop(binary, system, arch, launcher=None):
    verify_machine(binary, system, arch)
    verify_workbench(binary.resolve().parent / "workbench")
    for mri_only in (False, True):
        check_desktop_window(launcher or binary, system, arch, mri_only)


def check_desktop_window(app_binary, system, arch, mri_only):
    mode = "MRI-only fallback" if mri_only else "standard view"
    with tempfile.TemporaryDirectory(prefix="lupa-desktop-smoke-") as scratch:
        directory = Path(scratch).resolve()
        report = directory / "result.json"
        log = directory / "app.log"
        with log.open("wb") as output:
            try:
                app = subprocess.run([app_binary.resolve(), "--smoke-report", report],
                                     cwd=directory, stdout=output, stderr=subprocess.STDOUT,
                                     timeout=120, env={**os.environ, "LUPA_SMOKE_MRI_ONLY": str(int(mri_only))})
            except subprocess.TimeoutExpired as error:
                raise ValueError(f"The desktop window did not close.\n{log.read_text(errors='replace')}") from error
        evidence = json.loads(report.read_text(encoding="utf-8")) if report.is_file() else {}
        if app.returncode or not evidence:
            raise ValueError(f"The desktop {mode} smoke test failed ({app.returncode}). "
                             f"{evidence}\n{log.read_text(errors='replace')}")
        expected = {
            "initialCase": "Meningioma consultation",
            "workbenchTitle": "LupaFrame workbench",
            "case": "VS-SEG-101 · CC BY 4.0",
            "source": "https://doi.org/10.7937/TCIA.9YTJ-5Q73",
            "sourceVisible": True,
            "sourceHeldDuringSwitch": True,
            "sourceFocused": True,
            "reviewWorkflow": True,
            "before": "Axial slice 26 of 105 · RAS 24.2, 16.5, -28.6 mm",
            "after": "Axial slice 27 of 105 · RAS 24.2, 16.5, -27.1 mm",
            "returned": "Axial slice 26 of 105 · RAS 24.2, 16.5, -28.6 mm",
            "planeReturns": {
                "coronal": "Coronal slice 202 of 425 · RAS 24.2, 16.5, -28.6 mm",
                "sagittal": "Sagittal slice 233 of 349 · RAS 24.2, 16.5, -28.6 mm",
            },
            "hasScan": True,
            "printSlice": "Slice 27 / 105",
        }
        if mri_only:
            expected["webgl2"] = False
        viewer = evidence["viewer"]
        if (any(viewer.get(key) != value for key, value in expected.items())
                or evidence["bytes"] != 7_929_684 or evidence["triangles"] != 158_592):
            raise ValueError(f"The packaged MRI or STL differed from the practice case. {evidence}")
        address = re.fullmatch(r"http://127\.0\.0\.1:(\d+)", evidence["url"])
        if not address:
            raise ValueError("The desktop viewer did not use a loopback listener.")
        port = int(address[1])
        if system == "windows":
            # Windows may silently drop a probe to the closed ephemeral port.
            table = run("netstat", "-an", "-p", "tcp", capture_output=True, text=True).stdout
            endpoints = {"TCP 127.0.0.1:" + str(port) + " 0.0.0.0:0",
                         "TCP 0.0.0.0:" + str(port) + " 0.0.0.0:0"}
            if any(" ".join(line.split()[:3]) in endpoints for line in table.splitlines()):
                raise ValueError(f"The local viewer still has a listener after the app closed. {evidence}")
        else:
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=2):
                    raise ValueError(f"The local viewer still accepts connections after the app closed. {evidence}")
            except ConnectionRefusedError:
                pass
        print(f"Verified {system} {arch} desktop window and listener shutdown ({mode}). "
              f"{json.dumps(evidence, ensure_ascii=True)}")


def browser_name(version, system, arch):
    return f"lupaframe-{version}-{system}-{arch}"


def write_notices(destination):
    destination.mkdir(parents=True, exist_ok=True)
    shutil.copy2(ROOT / "CHANGELOG.md", destination)
    shutil.copy2(ROOT / "docs/data-sources.md", destination)
    shutil.copy2(ROOT / "LICENSE", destination)
    shutil.copy2(PACKAGING / "NOTICE.txt", destination)
    shutil.copy2(PACKAGING / "craft-libs-MIT.txt", destination)


def verify_workbench(workbench):
    required = ("index.html", "app.css", "cases.json", "pkg/lupa_workbench.js",
                "case/volume.gz", "case/schwannoma/volume.gz")
    for relative in required:
        if not (workbench / relative).is_file():
            raise ValueError(f"The standalone workbench is missing {relative}.")
    with (workbench / "pkg/lupa_workbench_bg.wasm").open("rb") as module:
        if module.read(4) != b"\0asm":
            raise ValueError("The standalone workbench module is invalid.")


def write_desktop_files(stage, desktop, workbench, system):
    stage.mkdir()
    executable = stage / ("LupaFrame.exe" if system == "windows" else "lupaframe")
    shutil.copy2(desktop, executable)
    shutil.copytree(workbench, stage / "workbench")
    if system == "windows":
        write_notices(stage)
        (stage / "Launch LupaFrame.cmd").write_bytes(
            b'@echo off\r\nstart "" "%~dp0LupaFrame.exe" %*\r\n'
        )
    else:
        write_notices(stage / "share/doc/lupaframe")
        (stage / "bin").mkdir()
        shutil.copy2(LINUX / "lupaframe", stage / "bin")
        (stage / "bin/lupaframe").chmod(0o755)
        (stage / "share/applications").mkdir()
        shutil.copy2(LINUX / "lupaframe.desktop", stage / "share/applications")
        icons = stage / "share/icons/hicolor/scalable/apps"
        icons.mkdir(parents=True)
        shutil.copy2(ROOT / "native/assets/lupaframe-icon.svg", icons / "lupaframe.svg")
        licenses = stage / "share/licenses/lupaframe"
        licenses.mkdir(parents=True)
        shutil.copy2(ROOT / "LICENSE", licenses)
        shutil.copy2(PACKAGING / "NOTICE.txt", licenses)
        shutil.copy2(PACKAGING / "craft-libs-MIT.txt", licenses)
        shutil.copy2(ROOT / "web/fonts/OFL.txt", licenses)


def portable_desktop(desktop, workbench, output, system, arch, version):
    name = browser_name(version, system, arch)
    output.mkdir(parents=True, exist_ok=True)
    verify_workbench(workbench)
    with tempfile.TemporaryDirectory(prefix="lupa-package-") as scratch:
        scratch = Path(scratch)
        stage = scratch / name
        write_desktop_files(stage, desktop, workbench, system)
        if system == "windows":
            archive = Path(shutil.make_archive(str(output / name), "zip", scratch, name))
            unpacked = scratch / "unpacked"
            with zipfile.ZipFile(archive) as zip_file:
                zip_file.extractall(unpacked)
        else:
            archive = output / f"{name}.tar.gz"
            with tarfile.open(archive, "w:gz", compresslevel=3) as tar:
                tar.add(stage, arcname=name)
            unpacked = scratch / "unpacked"
            unpacked.mkdir()
            run("tar", "-xzf", archive, "-C", unpacked)
        staged = unpacked / name
        if system == "windows":
            smoke_desktop(staged / "LupaFrame.exe", system, arch)
        else:
            verify_machine(staged / "lupaframe", system, arch)
            verify_workbench(staged / "workbench")
    return archive


def deb_package(archive, output, version, arch):
    core, channel, number = release_parts(version)
    deb_version = f"{core}~{channel}.{number}-1"
    deb_arch = {"x86_64": "amd64", "aarch64": "arm64"}[arch]
    package = output / f"lupaframe_{version}_{deb_arch}.deb"

    with tempfile.TemporaryDirectory(prefix="lupa-deb-") as scratch:
        root = Path(scratch) / "package"
        runtime = root / "usr/lib/lupaframe"
        runtime.mkdir(parents=True)
        run("tar", "-xzf", archive, "--strip-components=1", "-C", runtime)
        for folder in ("bin", "share"):
            (runtime / folder).rename(root / "usr" / folder)
        control = root / "DEBIAN"
        control.mkdir()
        (control / "control").write_text(
            f"Package: lupaframe\nVersion: {deb_version}\nArchitecture: {deb_arch}\n"
            "Maintainer: LupaFrame contributors <noreply@github.com>\n"
            "Section: graphics\nPriority: optional\n"
            "Depends: libc6 (>= 2.39), libgcc-s1, libwebkit2gtk-4.1-0, librsvg2-common, xdg-utils\n"
            "Homepage: https://github.com/bnelabs/LupaFrame\n"
            "Description: Work-in-progress desktop MRI viewer\n"
            " Open MRI and 3D findings for bundled public practice cases.\n",
            encoding="utf-8",
        )
        run("dpkg-deb", "--root-owner-group", "--build", root, package)
        unpacked = Path(scratch) / "unpacked"
        run("dpkg-deb", "--extract", package, unpacked)
        verify_machine(unpacked / "usr/lib/lupaframe/lupaframe", "linux", arch)
        verify_workbench(unpacked / "usr/lib/lupaframe/workbench")


def rpm_package(archive, output, version, arch):
    core, channel, number = release_parts(version)
    rpm_version = f"{core}~{channel}.{number}"
    with tempfile.TemporaryDirectory(prefix="lupa-rpm-") as scratch:
        root = Path(scratch)
        (root / "SOURCES").mkdir()
        shutil.copy2(archive, root / "SOURCES")
        run("rpmbuild", "-bb", "--target", arch,
            "--define", f"_topdir {root}", "--define", f"lf_version {rpm_version}",
            "--define", f"lf_archive {archive.name}", LINUX / "lupaframe.spec")
        package = root / "RPMS" / arch / f"lupaframe-{rpm_version}-1.{arch}.rpm"
        shutil.copy2(package, output / f"lupaframe-{version}-1.{arch}.rpm")


def arch_version(version):
    core, channel, number = release_parts(version)
    return f"{core}{channel}{number}"


def write_arch_recipe(version, directory, archives):
    template = (LINUX / "PKGBUILD.in").read_text(encoding="utf-8")
    source_lines = []
    for arch, archive in archives.items():
        source_lines.extend((f"source_{arch}=('{archive.name}')",
                             f"sha256sums_{arch}=('{digest(archive)}')"))
    script = (template.replace("@VERSION@", version)
              .replace("@ARCH_VERSION@", arch_version(version))
              .replace("@ARCHITECTURES@", " ".join(f"'{arch}'" for arch in archives))
              .replace("@ARCH_SOURCES@", "\n".join(source_lines)))
    (directory / "PKGBUILD").write_text(script, encoding="utf-8")


def arch_package(archive, output, version, arch):
    with tempfile.TemporaryDirectory(prefix="lupa-makepkg-") as scratch:
        work = Path(scratch)
        shutil.copy2(archive, work)
        write_arch_recipe(version, work, {arch: archive})
        env = dict(os.environ, PKGDEST=str(output), PKGEXT=".pkg.tar.zst", CARCH=arch)
        run("makepkg", "--nodeps", "--noconfirm", cwd=work, env=env)
        package = output / f"lupaframe-bin-{arch_version(version)}-1-{arch}.pkg.tar.zst"
        unpacked = work / "unpacked"
        unpacked.mkdir()
        run("tar", "--zstd", "-xf", package, "-C", unpacked)
        verify_machine(unpacked / "usr/lib/lupaframe/lupaframe", "linux", arch)
        verify_workbench(unpacked / "usr/lib/lupaframe/workbench")


def macos(app, output, version, build):
    core, _, _ = release_parts(version)
    contents = app / "Contents"
    info = contents / "Info.plist"
    settings = plistlib.loads(info.read_bytes())
    settings.update(CFBundleShortVersionString=core, CFBundleVersion=str(build),
                    CFBundleDisplayName="LupaFrame (WIP)", LupaFrameVersion=version)
    info.write_bytes(plistlib.dumps(settings))
    write_notices(contents / "Resources")
    output.mkdir(parents=True, exist_ok=True)
    archive = output / f"lupaframe-{version}-macos-arm64.zip"
    run(sys.executable, ROOT / "tools/package-clinic-app.py", app, archive)

    with tempfile.TemporaryDirectory(prefix="lupa-macos-") as scratch:
        run("ditto", "-x", "-k", archive, scratch)
        staged = Path(scratch) / app.name
        binary = staged / "Contents/MacOS/LupaFrame"
        verify_machine(binary, "macos", "aarch64")
        run("codesign", "--verify", "--deep", "--strict", staged)
        run(binary, "--check-case-review")
        bundle = staged / "Contents"
        runtime = bundle / "MacOS/scan-python3"
        script = Path(scratch) / "check-runtime.py"
        script.write_text("import gdcm, nibabel, nrrd, pydicom, skimage\n", encoding="utf-8")
        run(runtime, "-P", "-s", "-B", "-X", "utf8",
            bundle / "Resources/scan-prep/run-packaged-preparation.py", script,
            env={"PYTHONHOME": str(bundle / "Resources/scan-python"),
                 "PYTHONPATH": str(bundle / "Frameworks")})


def finalize(version, assets, notes_path):
    expected = {file for _, _, *files in download_rows(version) for file in files if file}
    archives = {arch: assets / f"{browser_name(version, 'linux', arch)}.tar.gz" for arch in ARCHITECTURES}
    observed = {file.name for file in assets.iterdir() if file.is_file() and file.stat().st_size}
    if observed != expected:
        raise ValueError(f"Unexpected release asset set. Missing {expected - observed}. Extra {observed - expected}.")
    recipe = assets / f"lupaframe-{version}-aur-recipe.tar.gz"
    with tempfile.TemporaryDirectory(prefix="lupa-arch-recipe-") as scratch:
        directory = Path(scratch)
        write_arch_recipe(version, directory, archives)
        with (directory / ".SRCINFO").open("wb") as source_info:
            run("makepkg", "--printsrcinfo", cwd=directory, stdout=source_info)
        with tarfile.open(recipe, "w:gz") as tar:
            for name in ("PKGBUILD", ".SRCINFO"):
                tar.add(directory / name, arcname=name)
    (assets / "SHA256SUMS.txt").write_text(
        "".join(f"{digest(file)}  {file.name}\n" for file in sorted(assets.iterdir())
                if file.is_file()), encoding="utf-8",
    )
    notes_path.write_text(notes(version), encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    validate = commands.add_parser("validate")
    validate.add_argument("--tag")
    commands.add_parser("downloads")

    desktop = commands.add_parser("desktop")
    desktop.add_argument("system", choices=("windows", "linux"))
    desktop.add_argument("arch", choices=ARCHITECTURES)
    desktop.add_argument("app", type=Path)
    desktop.add_argument("workbench", type=Path)
    desktop.add_argument("output", type=Path)

    smoke = commands.add_parser("smoke")
    smoke.add_argument("system", choices=("windows", "linux"))
    smoke.add_argument("arch", choices=ARCHITECTURES)
    smoke.add_argument("binary", type=Path)
    smoke.add_argument("--version")

    window = commands.add_parser("smoke-desktop")
    window.add_argument("system", choices=("windows", "linux"))
    window.add_argument("arch", choices=ARCHITECTURES)
    window.add_argument("app", type=Path)
    window.add_argument("--launcher", type=Path)

    apple = commands.add_parser("macos")
    apple.add_argument("app", type=Path)
    apple.add_argument("output", type=Path)
    apple.add_argument("build", type=int)

    publish = commands.add_parser("finalize")
    publish.add_argument("assets", type=Path)
    publish.add_argument("notes", type=Path)

    args = parser.parse_args()
    if args.command == "smoke-desktop":
        smoke_desktop(args.app, args.system, args.arch, args.launcher)
        return
    if args.command == "smoke" and args.version:
        version = args.version
        release_parts(version)
    else:
        version = upstream_version()
    if args.command == "validate":
        notes(version)
        if args.tag and args.tag != f"v{version}":
            parser.error(f"Tag {args.tag} does not match workspace version v{version}.")
        print(version)
    elif args.command == "downloads":
        print(download_table(version))
    elif args.command == "desktop":
        output = args.output.resolve()
        archive = portable_desktop(args.app, args.workbench, output, args.system, args.arch, version)
        if args.system == "linux":
            deb_package(archive, output, version, args.arch)
            rpm_package(archive, output, version, args.arch)
            arch_package(archive, output, version, args.arch)
    elif args.command == "smoke":
        smoke_host(args.binary, args.system, args.arch, version)
    elif args.command == "macos":
        if args.build < 1:
            parser.error("Use a positive build number.")
        macos(args.app.resolve(), args.output.resolve(), version, args.build)
    else:
        finalize(version, args.assets.resolve(), args.notes.resolve())


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
