#!/usr/bin/env python3
"""Create deterministic 100/1000/10000-entry datasets for rfiles benchmarks."""
import os
import sys

base = sys.argv[1] if len(sys.argv) > 1 else "/tmp/rfiles-bench"
os.makedirs(base, exist_ok=True)
for n in (100, 1000, 10000):
    directory = os.path.join(base, str(n))
    os.makedirs(directory, exist_ok=True)
    for i in range(n):
        is_dir = i % 10 == 0
        name = f"{'Folder' if is_dir else 'Document'}_{i:05d}"
        if i % 17 == 0:
            name += "_long_name_for_truncation_check"
        path = os.path.join(directory, name)
        if is_dir:
            os.makedirs(path, exist_ok=True)
        elif not os.path.exists(path):
            with open(path, "wb") as handle:
                handle.write(b"x" * (i % 4096))

edge = os.path.join(base, "100")
with open(os.path.join(edge, ".hidden_example"), "wb") as handle:
    handle.write(b"hidden")
with open(os.path.join(os.fsencode(edge), b"non-utf8-\xff-name.txt"), "wb") as handle:
    handle.write(b"nonutf8")
for label, target in (
    ("link_to_file", "Document_00001"),
    ("link_to_directory", base),
    ("broken_link", "missing-target"),
):
    try:
        os.symlink(target, os.path.join(edge, label))
    except FileExistsError:
        pass
print(base)
