#!/usr/bin/env python3
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

LISTED = [
    ("village", "Village"),
    ("stronghold", "Stronghold"),
    ("monument", "Ocean Monument"),
    ("ancient_city", "Ancient City"),
    ("trial_chambers", "Trial Chambers"),
    ("world_spawn", "World Spawn"),
    ("mansion", "Woodland Mansion"),
    ("outpost", "Pillager Outpost"),
    ("trail_ruins", "Trail Ruins"),
    ("desert_pyramid", "Desert Temple"),
    ("jungle_temple", "Jungle Temple"),
    ("swamp_hut", "Witch Hut"),
    ("igloo", "Igloo"),
    ("abandoned_camp", "Abandoned Camp"),
    ("shipwreck", "Shipwreck"),
    ("ocean_ruin", "Ocean Ruins"),
    ("buried_treasure", "Buried Treasure"),
    ("mineshaft", "Mineshaft"),
    ("ruined_portal", "Ruined Portal"),
    ("geode", "Amethyst Geode"),
    ("dungeon", "Dungeon"),
    ("ravine", "Ravine"),
    ("blue_ice_iceberg", "Blue Ice Iceberg"),
]

NON_STRUCTURES = ["geode", "dungeon", "ravine", "blue_ice_iceberg"]

CHUNKER = [
    ("1.18", "1.18.2"),
    ("1.19", "1.19"),
    ("1.19.2", "1.19.2"),
    ("1.19.3", "1.19.3"),
    ("1.19.4", "1.19.4"),
    ("1.20.1", "1.20.1"),
    ("1.20.4", "1.20.4"),
    ("1.20", "1.20.6"),
    ("1.21.1", "1.21.1"),
    ("1.21.3", "1.21.3"),
    ("1.21.4", "1.21.4"),
    ("1.21.5", "1.21.5"),
    ("1.21.6", "1.21.6"),
    ("1.21.7", "1.21.7"),
    ("1.21.8", "1.21.8"),
    ("1.21.9", "1.21.9"),
    ("1.21.10", "1.21.10"),
    ("1.21.11", "1.21.11"),
    ("26.1", "26.1"),
    ("26.2", "26.2"),
    ("26.3", "26.3"),
    ("26.4", "26.4"),
    ("26.4.1", "26.4.1"),
]

BASE_COMMON = {
    "village",
    "stronghold",
    "desert_pyramid",
    "jungle_temple",
    "swamp_hut",
    "igloo",
    "ocean_ruin",
    "shipwreck",
    "monument",
    "mansion",
    "outpost",
    "ruined_portal",
    "ruined_portal_nether",
    "buried_treasure",
    "mineshaft",
    "fortress",
    "bastion",
    "end_city",
}


def expected_kinds(version_id, label):
    kinds = set(BASE_COMMON)
    if version_id != "1.18":
        kinds.add("ancient_city")
    if version_id not in ("1.18", "1.19", "1.19.2", "1.19.3", "1.19.4"):
        kinds.add("trail_ruins")
    if version_id not in (
        "1.18",
        "1.19",
        "1.19.2",
        "1.19.3",
        "1.19.4",
        "1.20.1",
        "1.20.4",
        "1.20",
    ):
        kinds.add("trial_chambers")
    if version_id in ("26.3", "26.4", "26.4.1"):
        kinds.add("abandoned_camp")
    return kinds


def run(cmd, timeout=600):
    try:
        return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(cmd, 124, "", f"timeout after {timeout}s")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", default=os.path.join("target", "release", "mcseedr.exe"))
    parser.add_argument("--seed", default="dasboot")
    parser.add_argument("--versions", default="1.18,1.20.4,1.21.4,26.3")
    parser.add_argument("--list-all", action="store_true")
    parser.add_argument("--export-check", action="store_true")
    parser.add_argument("--report", default=os.path.join("target", "structure-verification.json"))
    args = parser.parse_args()

    exe = os.path.abspath(args.exe)
    version_labels = dict(CHUNKER)
    list_versions = CHUNKER if args.list_all else [(v, version_labels.get(v, v)) for v in args.versions.split(",")]
    failures = []
    report = {"seed": args.seed, "versions": {}}

    cache = os.path.join(os.environ.get("LOCALAPPDATA", ""), "MCSEEDR", "cache") if os.name == "nt" else os.path.expanduser("~/.local/share/mcseedr/cache")
    for vid, label in list_versions:
        if os.name == "nt":
            jar = os.path.join(cache, label, f"server-{label}.jar")
        else:
            jar = os.path.join(cache, label, f"server-{label}.jar")
        if not os.path.isfile(jar):
            failures.append(f"{label}: no cached server jar at {jar}")
            print(f"SKIP {label}: no cached server jar at {jar}")
            continue
        proc = run([exe, "structures", "--version", vid, "--seed", args.seed, "--list", "--json"])
        if proc.returncode != 0:
            failures.append(f"{label} list failed: {proc.stderr.strip()}")
            continue
        data = json.loads(proc.stdout)
        ids = [row["id"] for row in data["structures"]]
        not_ids = [row["id"] for row in data.get("not_structures", [])]
        expected = expected_kinds(vid, label) | {"world_spawn"}
        if set(ids) != expected:
            failures.append(f"{label} list mismatch: got {sorted(ids)} expected {sorted(expected)}")
        for non in NON_STRUCTURES:
            if non not in not_ids:
                failures.append(f"{label} missing not_structures entry {non}")
        for non in NON_STRUCTURES:
            proc = run([exe, "structures", "--version", vid, "--seed", args.seed, "--kind", non, "--limit", "1", "--json"])
            if proc.returncode == 0 or "not a structure" not in proc.stderr.lower():
                failures.append(f"{label} {non} did not reject clearly: {proc.stderr.strip()}")
                break
        print(f"LIST {label}: {len(ids)} searchable entries, {len(not_ids)} non-structure notes")
        if vid not in args.versions.split(","):
            report["versions"].setdefault(label, {})["list"] = ids
            continue
        report["versions"].setdefault(label, {})["list"] = ids
        report["versions"][label]["not_structures"] = not_ids
        report["versions"][label]["results"] = {}
        for kind, display in LISTED:
            if kind in NON_STRUCTURES:
                report["versions"][label]["results"][kind] = {
                    "label": display,
                    "kind": "not_a_structure",
                    "note": next((row["note"] for row in data.get("not_structures", []) if row["id"] == kind), ""),
                }
                continue
            if kind not in ids:
                report["versions"][label]["results"][kind] = {
                    "label": display,
                    "kind": "absent_in_jar",
                    "note": "not present in this version's jar structure data; hidden from the finder",
                }
                print(f"ABSENT {label} {kind}")
                continue
            radius = 1024 if kind in ("buried_treasure", "mineshaft") else 4096
            proc = None
            sites = None
            for attempt in range(2):
                cmd = [
                    exe, "structures", "--version", vid, "--seed", args.seed,
                    "--kind", kind, "--radius", str(radius), "--limit", "1", "--verify", "--json",
                ]
                proc = run(cmd, timeout=1200)
                if proc.returncode == 0:
                    sites = json.loads(proc.stdout)
                    if sites.get("results"):
                        break
                radius = 8192
            if proc is None or proc.returncode != 0:
                failures.append(f"{label} {kind} search failed: {proc.stderr.strip() if proc else 'no run'}")
                print(f"FAIL {label} {kind}: {proc.stderr.strip() if proc else 'no run'}")
                continue
            results = sites.get("results", [])
            verification = sites.get("verification")
            if not results:
                failures.append(f"{label} {kind}: no result within {radius} blocks")
                print(f"NONE {label} {kind}")
                continue
            if not verification or not verification.get("confirmed"):
                failures.append(f"{label} {kind}: unconfirmed at {results[0]} verification={verification}")
                print(f"UNCONFIRMED {label} {kind} {results[0]}")
                continue
            row = results[0]
            entry = {
                "label": display,
                "kind": "verified",
                "x": row["x"],
                "y": row.get("y"),
                "z": row["z"],
                "dimension": row["dimension"],
                "radius": radius,
                "structure_id": row.get("structure_id"),
                "status": row["status"],
                "verification": verification,
            }
            if args.export_check:
                out_dir = tempfile.mkdtemp(prefix="mcseedr-struct-export-")
                try:
                    exp = run([
                        exe, "--seed", args.seed, "--ver", vid, "--dimension", row["dimension"],
                        "--chunksize", "2", "--pos", f"{row['x']},{row['z']}", "--out", out_dir,
                        "--no-download", "--threads", "2",
                    ], timeout=600)
                    pngs = []
                    for root, _, files in os.walk(out_dir):
                        for name in files:
                            if name.lower().endswith(".png"):
                                p = os.path.join(root, name)
                                pngs.append(p)
                    if exp.returncode != 0 or not pngs or os.path.getsize(pngs[0]) <= 0:
                        failures.append(f"{label} {kind}: export check failed rc={exp.returncode} pngs={len(pngs)}")
                        entry["export_check"] = "failed"
                        print(f"EXPORT FAIL {label} {kind}: {exp.stderr.strip()[:200]}")
                    else:
                        entry["export_check"] = {"file": os.path.basename(pngs[0]), "bytes": os.path.getsize(pngs[0])}
                finally:
                    shutil.rmtree(out_dir, ignore_errors=True)
            report["versions"][label]["results"][kind] = entry
            print(f"OK {label} {kind} ({row['x']},{row.get('y')},{row['z']}) {verification.get('matched_blocks', [])[:3]}")

    os.makedirs(os.path.dirname(args.report) or ".", exist_ok=True)
    with open(args.report, "w", encoding="utf-8") as f:
        json.dump(report, f, indent=2)
    print(f"report: {args.report}")
    if failures:
        print("FAILURES:")
        for failure in failures:
            print(" -", failure)
        return 1
    print("ALL STRUCTURE CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
