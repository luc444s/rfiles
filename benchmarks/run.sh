#!/usr/bin/env bash
set -euo pipefail
# Reproducible Phase-1 matrix. Requires a running Wayland session.
root="$(cd "$(dirname "$0")/../.." && pwd)"
datasets="${TMPDIR:-/tmp}/rfiles-bench"
python3 "$root/rfiles/benchmarks/generate.py" "$datasets" >/dev/null
cd "$root"
cargo build --release -p rfiles
for n in 100 1000 10000; do
    for scale in 1 2; do
        echo "=== entries=$n scale=${scale}x ==="
        RFILES_SCALE="$scale" benchmarks/measure.sh rfiles 5 '' "$datasets/$n" \
            | grep -E 'rfiles:|binary_bytes|threads=|shm_mapped_kb|Rss:|Pss:|Pss_Anon|Pss_File|Pss_Shmem|stat_|context_switches_delta'
        RFILES_SCALE="$scale" python3 - "$datasets/$n" <<'PY'
import os, subprocess, sys, time
start = time.perf_counter()
p = subprocess.Popen(
    ["target/release/rfiles", sys.argv[1], "--trace"],
    stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
)
line = ""
for output in p.stderr:
    if output.startswith("rfiles load"):
        line = output.strip()
        break
wall_ms = (time.perf_counter() - start) * 1000
p.terminate()
p.wait()
print(f"open: {line} launch_to_rendered_ms={wall_ms:.1f}")
PY
    done
done
