#!/usr/bin/env python3
"""Real-process thumbnail memory/latency benchmark and stress dataset generator.

Measures RSS, PSS, PSS_Anon, PSS_Shmem, VmHWM, threads, open descriptors,
idle CPU ticks, cache bytes reported by --trace, first-thumbnail latency and
peak sampled memory. Geometry and RFILES_SCALE are identical for every mode.
"""
import argparse
import os
import queue
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

FIXTURES = [
    ("sample.jpg", ".jpg"),
    ("orientation6.jpg", ".jpg"),
    ("alpha.png", ".png"),
    ("large.png", ".png"),
    ("sample.bmp", ".bmp"),
    ("anim.gif", ".gif"),
    ("sample.webp", ".webp"),
]


def generate(base, sizes, repo):
    fixtures = os.path.join(repo, "tests", "fixtures")
    for n in sizes:
        directory = os.path.join(base, str(n))
        os.makedirs(directory, exist_ok=True)
        for i in range(n):
            src_name, ext = FIXTURES[i % len(FIXTURES)]
            name = f"item_{i:06d}{ext}"
            dst = os.path.join(directory, name)
            if not os.path.lexists(dst):
                # Symlinks keep the stress datasets tiny while still exercising
                # full directory scans and real decodes of the target files.
                os.symlink(os.path.join(fixtures, src_name), dst)
        print(f"generated {directory}: {n} files")


def read_smaps(pid):
    out = {}
    try:
        with open(f"/proc/{pid}/smaps_rollup") as f:
            for line in f:
                parts = line.split()
                if len(parts) >= 2 and parts[0].endswith(":"):
                    key = parts[0][:-1]
                    if key in ("Rss", "Pss", "Pss_Anon", "Pss_File", "Pss_Shmem"):
                        out[key] = int(parts[1])
    except OSError:
        pass
    try:
        with open(f"/proc/{pid}/status") as f:
            for line in f:
                if line.startswith("VmHWM:"):
                    out["VmHWM"] = int(line.split()[1])
                elif line.startswith("Threads:"):
                    out["Threads"] = int(line.split()[1])
    except OSError:
        pass
    return out


def read_ticks(pid):
    try:
        with open(f"/proc/{pid}/stat") as f:
            fields = f.read().split()
        return int(fields[13]) + int(fields[14])
    except (OSError, ValueError, IndexError):
        return 0


def read_fds(pid):
    try:
        return len(os.listdir(f"/proc/{pid}/fd"))
    except OSError:
        return -1


def run_mode(binary, directory, mode, disk_cache=False, idle_seconds=2.5, scale="2", expect_geometry=None):
    root = tempfile.mkdtemp(prefix="rfiles-thumb-bench-")
    config = os.path.join(root, "config")
    cache = os.path.join(root, "cache")
    os.makedirs(os.path.join(config, "rfiles"))
    os.makedirs(cache)
    with open(os.path.join(config, "rfiles", "view"), "w") as f:
        f.write("Grid\n")
    with open(os.path.join(config, "rfiles", "zoom"), "w") as f:
        f.write("2\n")
    with open(os.path.join(config, "rfiles", "thumbnails.conf"), "w") as f:
        f.write(f"quality={mode}\ndisk_cache={1 if disk_cache else 0}\ndisk_cache_mb=32\n")
    env = os.environ.copy()
    env["XDG_CONFIG_HOME"] = config
    env["XDG_CACHE_HOME"] = cache
    env["RFILES_SCALE"] = scale
    started = time.perf_counter()
    proc = subprocess.Popen(
        [binary, directory, "--trace"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
        env=env,
    )
    lines = queue.Queue()

    def reader():
        for line in proc.stderr:
            lines.put((time.perf_counter() - started, line.strip()))

    thread = threading.Thread(target=reader, daemon=True)
    thread.start()
    trace = []
    first_load = None
    first_thumb = None
    idle_at = None
    geometry_mismatch = False
    peak = {k: 0 for k in ("Rss", "Pss", "Pss_Anon", "Pss_Shmem", "VmHWM", "Threads")}
    deadline = started + 25.0
    try:
        last_activity = started
        while time.perf_counter() < deadline:
            got_line = False
            while True:
                try:
                    ts, line = lines.get_nowait()
                except queue.Empty:
                    break
                got_line = True
                trace.append((ts, line))
                if line.startswith("rfiles load") and first_load is None:
                    first_load = ts
                if line.startswith("rfiles thumb") and first_thumb is None:
                    first_thumb = ts
            now = time.perf_counter()
            if got_line:
                last_activity = now
            snap = read_smaps(proc.pid)
            for key in peak:
                peak[key] = max(peak[key], snap.get(key, 0))
            if trace and now - last_activity >= idle_seconds:
                last_thumb_line = next(
                    (line for _, line in reversed(trace) if line.startswith("rfiles thumb")),
                    None,
                )
                if mode == "Disabled" or (
                    last_thumb_line is not None
                    and "queued=0 worker_alive=false" in last_thumb_line
                ):
                    break
            if proc.poll() is not None:
                break
            time.sleep(0.02)
        snap0 = read_smaps(proc.pid)
        ticks0 = read_ticks(proc.pid)
        idle_start = time.perf_counter()
        while time.perf_counter() - idle_start < 3.0:
            snap = read_smaps(proc.pid)
            for key in peak:
                peak[key] = max(peak[key], snap.get(key, 0))
            time.sleep(0.1)
            if proc.poll() is not None:
                break
        final = read_smaps(proc.pid)
        ticks1 = read_ticks(proc.pid)
        fds = read_fds(proc.pid)
        idle_cpu_ticks = ticks1 - ticks0
        alive = proc.poll() is None
    finally:
        if proc.poll() is None:
            proc.send_signal(signal.SIGTERM)
            try:
                proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
        thread.join(timeout=0.5)
        time.sleep(0.25)
    if os.environ.get("THUMB_BENCH_DEBUG"):
        print("TRACE", trace, file=sys.stderr)
    # Last trace metrics (cache bytes, worker starts/exits, decode temp peak).
    last_thumb = next((line for _, line in reversed(trace) if line.startswith("rfiles thumb")), "")
    kvs = dict(re.findall(r"(\w+)=([^\s]+)", last_thumb))
    geom_line = next((line for _, line in reversed(trace) if " list_w=" in line), "")
    gkv = dict(re.findall(r"(\w+)=([^\s]+)", geom_line))
    if "list_w" not in kvs and "list_w" in gkv:
        kvs["list_w"] = gkv["list_w"]
        kvs["list_h"] = gkv["list_h"]
    disk_files = 0
    disk_bytes = 0
    for dirpath, _dirs, files in os.walk(cache):
        for name in files:
            disk_files += 1
            try:
                disk_bytes += os.path.getsize(os.path.join(dirpath, name))
            except OSError:
                pass
    shutil.rmtree(root, ignore_errors=True)
    return {
        "mode": mode,
        "disk_cache": disk_cache,
        "rss": final.get("Rss", 0),
        "pss": final.get("Pss", 0),
        "pss_anon": final.get("Pss_Anon", 0),
        "pss_shmem": final.get("Pss_Shmem", 0),
        "vmhwm": peak["VmHWM"],
        "peak_rss": peak["Rss"],
        "peak_pss": peak["Pss"],
        "peak_anon": peak["Pss_Anon"],
        "threads_final": final.get("Threads", 0),
        "threads_peak": peak["Threads"],
        "fds": fds,
        "idle_cpu_ticks_3s": idle_cpu_ticks,
        "first_load_ms": round((first_load or 0) * 1000, 1),
        "first_thumb_ms": round((first_thumb or 0) * 1000, 1),
        "cache_entries": int(kvs.get("cache_entries", 0) or 0),
        "cache_bytes": int(kvs.get("cache_bytes", 0) or 0),
        "cache_budget": int(kvs.get("cache_budget", 0) or 0),
        "temp_max": int(kvs.get("temp_max", 0) or 0),
        "worker_starts": int(kvs.get("worker_starts", 0) or 0),
        "worker_exits": int(kvs.get("worker_exits", 0) or 0),
        "disk_hits": int(kvs.get("disk_hits", 0) or 0),
        "disk_files": disk_files,
        "disk_bytes": disk_bytes,
        "list_w": int(kvs.get("list_w", 0) or 0),
        "list_h": int(kvs.get("list_h", 0) or 0),
        "alive_at_measure": alive,
        "geometry_mismatch": geometry_mismatch,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", default=os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    parser.add_argument("--binary", default=None)
    parser.add_argument("--generate", metavar="BASE")
    parser.add_argument("--sizes", default="100,1000,10000,30000,100000")
    parser.add_argument("--dataset", default=None)
    parser.add_argument("--modes", default="Disabled,Economy,Balanced,HighQuality")
    parser.add_argument("--disk-cache", action="store_true")
    parser.add_argument("--geometry", default=None, help="retry until list_w x list_h matches WxH")
    args = parser.parse_args()
    repo = args.repo
    if args.generate:
        generate(args.generate, [int(x) for x in args.sizes.split(",")], repo)
        return
    if not args.dataset:
        parser.error("--dataset or --generate is required")
    binary = args.binary or os.path.join(repo, "target", "release", "rfiles")
    expect = None
    if args.geometry:
        w, h = args.geometry.lower().split("x")
        expect = (int(w), int(h))
    for mode in args.modes.split(","):
        for attempt in range(10):
            result = run_mode(
                binary, args.dataset, mode, disk_cache=args.disk_cache,
                expect_geometry=expect,
            )
            if not expect or (result.get("list_w"), result.get("list_h")) == expect:
                break
        result.pop("geometry_mismatch", None)
        print(" ".join(f"{k}={v}" for k, v in result.items()))


if __name__ == "__main__":
    main()
