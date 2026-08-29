#!/usr/bin/env python3
"""Make a Mach-O binary self-contained: bundle its non-system dylibs into an .app.

Usage: macos_bundle_dylibs.py <main-binary> <frameworks-dir>

Walks `otool -L` from the main binary, copies every dependency outside /usr/lib and /System
(typically the Homebrew FFmpeg stack) into <frameworks-dir>, rewrites all load commands to
@rpath, adds an @executable_path/../Frameworks rpath to the binary, and ad-hoc re-signs every
file it modified (editing load commands invalidates the existing signature on arm64).

Only the staged copies are modified; the originals under /opt/homebrew (or wherever) and the
development tree are never touched.
"""

import os
import subprocess
import sys

SYSTEM_PREFIXES = ("/usr/lib/", "/System/")


def run(*command):
    return subprocess.run(command, capture_output=True, text=True, check=True).stdout


def load_commands(binary):
    """Dependency install names as recorded in the binary, excluding its own id line."""
    lines = run("otool", "-L", binary).splitlines()[1:]
    names = [line.strip().split(" (")[0] for line in lines if line.strip()]
    own_id = own_install_name(binary)
    return [name for name in names if name != own_id]


def own_install_name(binary):
    out = run("otool", "-D", binary).splitlines()
    return out[1].strip() if len(out) > 1 else None


_rpath_cache = {}


def rpaths(binary):
    """LC_RPATH entries recorded in a Mach-O file."""
    if binary not in _rpath_cache:
        entries = []
        lines = run("otool", "-l", binary).splitlines()
        for index, line in enumerate(lines):
            if line.strip() == "cmd LC_RPATH" and index + 2 < len(lines):
                path_line = lines[index + 2].strip()
                if path_line.startswith("path "):
                    entries.append(path_line[len("path ") :].split(" (offset")[0])
        _rpath_cache[binary] = entries
    return _rpath_cache[binary]


def resolve(name, referrer):
    """Turn a recorded install name into a real on-disk file, or None for system libs."""
    if name.startswith(SYSTEM_PREFIXES):
        return None
    loader_dir = os.path.dirname(referrer)
    if name.startswith("@loader_path/"):
        candidates = [os.path.join(loader_dir, name[len("@loader_path/") :])]
    elif name.startswith("@rpath/"):
        # Substitute the referrer's own LC_RPATH entries (Homebrew's webp references its
        # sibling libsharpyuv this way), and fall back to the referrer's directory.
        suffix = name[len("@rpath/") :]
        candidates = [
            os.path.join(entry.replace("@loader_path", loader_dir), suffix)
            for entry in rpaths(referrer)
            if not entry.startswith("@executable_path")
        ]
        candidates.append(os.path.join(loader_dir, suffix))
    elif name.startswith("@executable_path/"):
        return None
    else:
        candidates = [name]
    for candidate in candidates:
        if os.path.exists(candidate):
            return os.path.realpath(candidate)
    return None


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    binary, frameworks = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    os.makedirs(frameworks, exist_ok=True)

    # Phase 1: discover the closure. realpath -> bundled file name (from the first install
    # name that referenced it, so libavcodec.61.dylib keeps its versioned public name).
    bundled_names = {}
    queue = [binary]
    visited = set()
    while queue:
        current = queue.pop()
        if current in visited:
            continue
        visited.add(current)
        for name in load_commands(current):
            real = resolve(name, current)
            if real is None:
                continue
            if real not in bundled_names:
                bundled_names[real] = os.path.basename(name)
                queue.append(real)

    collisions = {}
    for real, name in bundled_names.items():
        collisions.setdefault(name, []).append(real)
    for name, sources in collisions.items():
        if len(sources) > 1:
            sys.exit(f"error: two different libraries both want to be {name}: {sources}")

    # Phase 2: copy the closure into Frameworks (writable copies; content, not symlinks).
    staged = {}  # realpath -> staged path
    for real, name in sorted(bundled_names.items()):
        destination = os.path.join(frameworks, name)
        subprocess.run(["cp", "-f", real, destination], check=True)
        os.chmod(destination, 0o755)
        staged[real] = destination

    # Phase 3: rewrite ids and references inside every staged dylib, then in the binary.
    for real, destination in sorted(staged.items()):
        # Resolution context must stay the original directory, so re-resolve against `real`.
        changes = ["-id", f"@rpath/{os.path.basename(destination)}"]
        for name in load_commands(destination):
            resolved = resolve(name, real)
            if resolved in staged:
                changes += ["-change", name, f"@rpath/{bundled_names[resolved]}"]
        subprocess.run(["install_name_tool", *changes, destination], check=True)
        subprocess.run(
            ["codesign", "--force", "--sign", "-", destination],
            check=True,
            capture_output=True,
        )

    changes = []
    for name in load_commands(binary):
        real = resolve(name, binary)
        if real in staged:
            changes += ["-change", name, f"@rpath/{bundled_names[real]}"]
    if changes:
        subprocess.run(["install_name_tool", *changes, binary], check=True)
    subprocess.run(
        ["install_name_tool", "-add_rpath", "@executable_path/../Frameworks", binary],
        check=False,
        capture_output=True,
    )
    subprocess.run(
        ["codesign", "--force", "--sign", "-", binary], check=True, capture_output=True
    )

    print(f"bundled {len(staged)} dylibs into {frameworks}")

    # Fail loudly if anything outside the bundle or the system is still referenced.
    leftovers = [
        name
        for name in load_commands(binary)
        if not name.startswith(SYSTEM_PREFIXES) and not name.startswith("@rpath/")
    ]
    if leftovers:
        sys.exit(f"error: unresolved non-system references remain: {leftovers}")


if __name__ == "__main__":
    main()
