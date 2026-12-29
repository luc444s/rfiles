#!/bin/sh
# Synchronize rGUI sources (including rgui-iconc) in two independent sibling repositories.
set -eu

if [ "$#" -gt 1 ]; then
    echo "Usage: $0 [commit message]" >&2
    exit 2
fi

here=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
upstream=$(CDPATH= cd -- "$here/../rGUI" 2>/dev/null && pwd) || {
    echo "Missing sibling repository: $here/../rGUI" >&2
    exit 1
}
message=${1:-"Sync rGUI source between rfiles and rGUI"}

for repo in "$here" "$upstream"; do
    if [ -n "$(git -C "$repo" diff --cached --name-only)" ]; then
        echo "Staged changes in $repo; commit or unstage them first." >&2
        exit 1
    fi
    git -C "$repo" remote get-url origin >/dev/null
done

# Plan every operation before copying anything. Git detects which side changed
# since its own HEAD; equal changes are safe, divergent changes must be resolved
# by hand. New files are included; deletions are never propagated implicitly.
python3 - "$here" "$upstream" <<'PY'
import subprocess
import sys
from pathlib import Path

local, remote = map(Path, sys.argv[1:])
names = ("rgui-core", "rgui-draw", "rgui-fontc", "rgui-iconc", "rgui-icons",
         "rgui-wayland", "rgui-win32", "rgui-x11")

def changed(repo, prefix):
    tracked = subprocess.check_output(
        ["git", "-C", str(repo), "diff", "HEAD", "--name-only", "-z", "--", prefix]
    )
    untracked = subprocess.check_output(
        ["git", "-C", str(repo), "ls-files", "--others", "--exclude-standard",
         "-z", "--", prefix]
    )
    return {p.decode() for p in (tracked + untracked).split(b"\0") if p}

operations = []
conflicts = []
for name in names:
    left_prefix = f"vendor/{name}/src"
    right_prefix = f"crates/{name}/src"
    left_dir, right_dir = local / left_prefix, remote / right_prefix
    left_changed = changed(local, left_prefix)
    right_changed = changed(remote, right_prefix)
    files = {p.relative_to(left_dir) for p in left_dir.rglob("*.rs")}
    files |= {p.relative_to(right_dir) for p in right_dir.rglob("*.rs")}
    for rel in sorted(files):
        left, right = left_dir / rel, right_dir / rel
        a = left.read_bytes() if left.is_file() else None
        b = right.read_bytes() if right.is_file() else None
        if a == b:
            continue
        lc = f"{left_prefix}/{rel}" in left_changed
        rc = f"{right_prefix}/{rel}" in right_changed
        if a is None or b is None:
            # Only a genuinely new source file can be copied automatically.
            if (a is not None and lc and not rc and not right.exists()
                    or b is not None and rc and not lc and not left.exists()):
                operations.append((left if a is not None else right,
                                   right if a is not None else left))
            else:
                conflicts.append(str(rel))
        elif lc and not rc:
            operations.append((left, right))
        elif rc and not lc:
            operations.append((right, left))
        else:
            conflicts.append(str(rel))

if conflicts:
    print("Conflicting rGUI sources (no files copied):", file=sys.stderr)
    for name in conflicts:
        print(f"  {name}", file=sys.stderr)
    sys.exit(1)
for source, destination in operations:
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(source.read_bytes())
    print(f"{source} -> {destination}")
PY

git -C "$upstream" add -A -- crates/rgui-core/src crates/rgui-draw/src \
    crates/rgui-fontc/src crates/rgui-iconc/src crates/rgui-icons/src crates/rgui-wayland/src crates/rgui-win32/src crates/rgui-x11/src
git -C "$here" add -A -- vendor/rgui-core/src vendor/rgui-draw/src \
    vendor/rgui-fontc/src vendor/rgui-iconc/src vendor/rgui-icons/src vendor/rgui-wayland/src vendor/rgui-win32/src vendor/rgui-x11/src

if ! git -C "$upstream" diff --cached --quiet; then
    git -C "$upstream" commit -m "$message"
fi
if ! git -C "$here" diff --cached --quiet; then
    git -C "$here" commit -m "$message"
fi

git -C "$upstream" push origin HEAD
git -C "$here" push origin HEAD
