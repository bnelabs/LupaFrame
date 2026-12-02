"""Stage, sign, and archive the macOS clinic build."""

import argparse
from collections import defaultdict
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


LOAD_COMMANDS = {
    "LC_LOAD_DYLIB", "LC_LOAD_WEAK_DYLIB", "LC_REEXPORT_DYLIB",
    "LC_LOAD_UPWARD_DYLIB", "LC_LAZY_LOAD_DYLIB",
}
MACH_TYPES = {2: "EXECUTE", 6: "DYLIB", 8: "BUNDLE"}


def run(*command):
    result = subprocess.run(command, text=True, capture_output=True)
    if result.returncode:
        raise ValueError(result.stderr.strip() or result.stdout.strip() or f"{command[0]} failed.")
    return result.stdout


def mach_type(path):
    if path.is_symlink() or not path.is_file():
        return None
    with path.open("rb") as source:
        header = source.read(16)
    if header[:4] == bytes.fromhex("cffaedfe"):
        kind = int.from_bytes(header[12:16], "little")
        if kind not in MACH_TYPES:
            raise ValueError(f"Unsupported Mach-O file: {path}")
        return MACH_TYPES[kind]
    if header[:4] in (bytes.fromhex("cafebabe"), bytes.fromhex("cafebabf")):
        line = run("/usr/bin/otool", "-hv", "-arch", "arm64", path).splitlines()[-1]
        return line.split()[4]
    return None


def library_rewrites(binary, layout, libraries):
    destination = layout[binary]
    command = ""
    rewrites = {}
    for line in run("/usr/bin/otool", "-l", "-arch", "all", binary).splitlines():
        tag, _, value = line.strip().partition(" ")
        if tag == "cmd":
            command = value
        if tag != "name" or command not in LOAD_COMMANDS:
            continue
        name = value.rsplit(" (offset ", 1)[0]
        if name.startswith(("/usr/lib/", "/System/Library/")):
            continue
        prefix, _, relative = name.partition("/")
        if prefix == "@loader_path":
            dependency = layout.get((binary.parent / relative).resolve())
        elif prefix == "@rpath" and len(libraries[relative]) == 1:
            dependency = libraries[relative][0]
        else:
            dependency = None
        if dependency is None:
            raise ValueError(f"Could not locate {name} required by {binary.name} in the bundled runtime.")
        new_name = "@loader_path/" + os.path.relpath(dependency, destination.parent)
        if name != new_name:
            rewrites[name] = new_name
    return [argument for pair in rewrites.items() for argument in ("-change", *pair)]


def relocate_runtime(contents):
    runtime = contents / "Resources/scan-python"
    scripts = contents / "Resources/scan-prep"
    frameworks = contents / "Frameworks"
    frameworks.mkdir(exist_ok=True)
    macos = contents / "MacOS"
    interpreter = runtime / "bin/python3"
    original_python = interpreter.resolve(strict=True)
    layout, libraries, extensions = {}, defaultdict(list), {}

    for binary in sorted(runtime.rglob("*")):
        kind = mach_type(binary)
        if kind is None:
            continue
        parent = macos if kind == "EXECUTE" else frameworks
        filename = "scan-python3" if binary == original_python else binary.name
        destination = parent / filename
        if destination in layout.values() or os.path.lexists(destination):
            digest = sha256(bytes(binary.relative_to(runtime))).hexdigest()[:12]
            destination = parent / f"{digest}-{filename}"
        if destination in layout.values() or os.path.lexists(destination):
            raise ValueError(f"Duplicate destination for {binary.name}.")
        layout[binary] = destination
        if kind == "DYLIB":
            libraries[binary.name].append(destination)
        relative_parts = binary.relative_to(runtime).parts
        if kind == "BUNDLE" and "site-packages" in relative_parts:
            parts = relative_parts[relative_parts.index("site-packages") + 1:]
            module = ".".join((*parts[:-1], parts[-1].split(".", 1)[0]))
            if module in extensions:
                raise ValueError(f"Duplicate native Python module {module}.")
            extensions[module] = destination.name

    if layout.get(original_python) != macos / "scan-python3":
        raise ValueError("Build with the bundled scan runtime before packaging.")
    links = [link for link in runtime.rglob("*") if link.is_symlink() and link.resolve() in layout]
    rewrites = {binary: library_rewrites(binary, layout, libraries) for binary in layout}
    for link in links:
        link.unlink()
    for binary, destination in layout.items():
        binary.rename(destination)
        if rewrites[binary]:
            run("/usr/bin/install_name_tool", *rewrites[binary], destination)

    shutil.copyfile(Path(__file__).with_name("run-packaged-preparation.py"),
                    scripts / "run-packaged-preparation.py")
    with (scripts / "scan-extensions.json").open("x", encoding="utf-8") as output:
        json.dump(extensions, output, sort_keys=True)
    return len(layout)


def signing_identity(selection):
    if selection is None:
        return "-"
    keychain = run("/usr/bin/security", "find-identity", "-v", "-p", "codesigning")
    valid = re.findall(r'^\s*\d+\) ([0-9A-F]+) "(Developer ID Application:[^"]+)"', keychain, re.M)
    for fingerprint, name in valid:
        if selection == name or selection.upper() == fingerprint:
            return fingerprint
    raise ValueError("Choose a Developer ID Application signing identity available in the keychain.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--identity", help="Developer ID Application identity for distribution prep")
    args = parser.parse_args()
    source = args.app.resolve(strict=True)
    archive = args.archive.parent.resolve(strict=True) / args.archive.name
    if not (source / "Contents/MacOS/lupa-prepare").is_file():
        parser.error("Choose the LupaFrame app containing the scan preparation tool.")
    if archive.suffix.lower() != ".zip" or os.path.lexists(archive):
        parser.error("Choose an unused .zip path.")
    if archive.parent.is_relative_to(source):
        parser.error("Place the output outside the app bundle.")

    identity = signing_identity(args.identity)
    sign = ["/usr/bin/codesign", "--force", "--sign", identity]
    sign += ["--timestamp=none"] if identity == "-" else ["--timestamp", "--options", "runtime"]
    with tempfile.TemporaryDirectory(prefix=".lupaframe-package-", dir=archive.parent) as temporary:
        stage = Path(temporary)
        app = stage / "LupaFrame.app"
        run("/usr/bin/ditto", source, app)
        contents = app / "Contents"
        if (contents / "Resources/scan-python/bin/python3").is_file():
            count = relocate_runtime(contents)
            print(f"Relocated {count} native files into the app's code directories.")
        elif not (contents / "MacOS/scan-python3").is_file():
            raise ValueError("Build with the bundled scan runtime before packaging.")
        for directory in (contents / "Frameworks", contents / "MacOS"):
            for binary in sorted(directory.iterdir()):
                if binary.name != "LupaFrame" and mach_type(binary) is not None:
                    run(*sign, binary)
        run(*sign, app)
        run("/usr/bin/codesign", "--verify", "--deep", "--strict", app)
        packed = stage / archive.name
        run("/usr/bin/ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", app, packed)
        os.link(packed, archive)
    print(archive)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        raise SystemExit(str(error)) from error
