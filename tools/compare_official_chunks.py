#!/usr/bin/env python3
"""Compare our generated 26.3 chunks with official server region files.

Reads official Anvil region chunks (including block state properties) and our
`mcseedr terrain --json --blocks` output, then reports per-chunk and global
feature counts, mismatched feature positions and all block-state differences.
"""

import argparse
import collections
import gzip
import json
import os
import re
import struct
import subprocess
import sys
import zlib
from pathlib import Path

FEATURES = [
    "cactus",
    "cactus_flower",
    "dead_bush",
    "short_grass",
    "tall_grass",
    "fern",
    "large_fern",
    "poppy",
    "dandelion",
    "oxeye_daisy",
    "cornflower",
    "azure_bluet",
    "allium",
    "red_tulip",
    "orange_tulip",
    "white_tulip",
    "pink_tulip",
    "lily_of_the_valley",
    "sunflower",
    "lilac",
    "rose_bush",
    "peony",
    "sugar_cane",
    "lily_pad",
    "pumpkin",
    "carved_pumpkin",
    "melon",
    "melon_stem",
    "attached_melon_stem",
    "pumpkin_stem",
    "attached_pumpkin_stem",
    "brown_mushroom",
    "red_mushroom",
    "oak_sapling",
    "spruce_sapling",
    "birch_sapling",
    "jungle_sapling",
    "acacia_sapling",
    "dark_oak_sapling",
    "cherry_sapling",
    "snow",
    "bamboo",
    "sweet_berry_bush",
    "bush",
    "firefly_bush",
    "leaf_litter",
    "wildflowers",
    "pitcher_plant",
    "torchflower",
    "cocoa",
    "nether_wart",
    "brown_mushroom_block",
    "red_mushroom_block",
    "vine",
    "glow_lichen",
    "wheat",
    "carrots",
    "potatoes",
    "beetroots",
    "farmland",
]

AIR_NAMES = {"minecraft:air", "minecraft:cave_air", "minecraft:void_air"}


def rd_str(b, p):
    n = struct.unpack_from(">H", b, p)[0]
    return b[p + 2 : p + 2 + n].decode("utf-8"), p + 2 + n


def read_payload(b, p, t):
    if t == 1:
        return struct.unpack_from(">b", b, p)[0], p + 1
    if t == 2:
        return struct.unpack_from(">h", b, p)[0], p + 2
    if t == 3:
        return struct.unpack_from(">i", b, p)[0], p + 4
    if t == 4:
        return struct.unpack_from(">q", b, p)[0], p + 8
    if t == 5:
        return struct.unpack_from(">f", b, p)[0], p + 4
    if t == 6:
        return struct.unpack_from(">d", b, p)[0], p + 8
    if t == 7:
        n = struct.unpack_from(">i", b, p)[0]
        return (b[p + 4 : p + 4 + n], p + 4 + n)
    if t == 8:
        return rd_str(b, p)
    if t == 9:
        et = b[p]
        n = struct.unpack_from(">i", b, p + 1)[0]
        p += 5
        out = []
        for _ in range(n):
            v, p = read_payload(b, p, et)
            out.append(v)
        return out, p
    if t == 10:
        d = {}
        while True:
            tt = b[p]
            p += 1
            if tt == 0:
                return d, p
            name, p = rd_str(b, p)
            v, p = read_payload(b, p, tt)
            d[name] = v
    if t == 11:
        n = struct.unpack_from(">i", b, p)[0]
        return (list(struct.unpack_from(">%di" % n, b, p + 4)), p + 4 + 4 * n)
    if t == 12:
        n = struct.unpack_from(">i", b, p)[0]
        return (list(struct.unpack_from(">%dq" % n, b, p + 4)), p + 4 + 8 * n)
    raise ValueError("unsupported NBT tag %d at %d" % (t, p))


def read_nbt(raw):
    assert raw[0] == 10, raw[0]
    _, p = rd_str(raw, 1)
    value, _ = read_payload(raw, p, 10)
    return value


def load_official_chunk(region_dir, cx, cz):
    rx, rz = cx >> 5, cz >> 5
    lx, lz = cx & 31, cz & 31
    path = Path(region_dir) / ("r.%d.%d.mca" % (rx, rz))
    data = path.read_bytes()
    loc = struct.unpack_from(">I", data, 4 * (lx + lz * 32))[0]
    off = (loc >> 8) * 4096
    if off == 0:
        raise FileNotFoundError("official chunk %d,%d missing from %s" % (cx, cz, path))
    length = struct.unpack_from(">I", data, off)[0]
    comp = data[off + 4]
    raw = data[off + 5 : off + 4 + length]
    if comp == 2:
        raw = zlib.decompress(raw)
    elif comp == 1:
        raw = gzip.decompress(raw)
    elif comp != 3:
        raise ValueError("unsupported region compression %d" % comp)
    root = read_nbt(raw)
    if "sections" not in root and "level" in root:
        root = root["level"]
    return root


def canonical_state(entry):
    if isinstance(entry, str):
        return entry
    if "" in entry:
        return canonical_state(entry[""])
    if "Name" in entry:
        name = entry["Name"]
        props = entry.get("Properties") or {}
    else:
        name = entry.get("id") or entry.get("name")
        props = entry.get("properties") or {}
    if not props:
        return name
    return "%s[%s]" % (name, ",".join("%s=%s" % (k, props[k]) for k in sorted(props)))


def canonical_text(text):
    i = text.find("[")
    if i < 0:
        return text
    name = text[:i]
    body = text[i + 1 : text.rfind("]")]
    props = []
    for item in body.split(","):
        if "=" in item:
            k, v = item.split("=", 1)
            props.append((k, v))
    return "%s[%s]" % (name, ",".join("%s=%s" % (k, v) for k, v in sorted(props)))


def ceil_log2(n):
    return max(1, (n - 1).bit_length())


def section_states(sec):
    bs = sec.get("block_states")
    if not bs:
        return None
    palette = [canonical_state(e) for e in bs.get("palette", [])]
    if not palette:
        return None
    if len(palette) == 1:
        return palette[0]
    bits = max(4, ceil_log2(len(palette)))
    per_long = 64 // bits
    mask = (1 << bits) - 1
    longs = [v & ((1 << 64) - 1) for v in bs.get("data", [])]
    out = []
    for i in range(4096):
        li = i // per_long
        shift = (i % per_long) * bits
        idx = (longs[li] >> shift) & mask if li < len(longs) else 0
        out.append(palette[idx] if idx < len(palette) else "minecraft:air")
    return out


def read_section_blocks(root, cx, cz):
    out = {}
    for sec in root.get("sections", []):
        sy = sec.get("Y")
        if sy is None:
            continue
        states = section_states(sec)
        if states is None:
            continue
        if isinstance(states, str):
            if states in AIR_NAMES:
                continue
            for i in range(4096):
                lx, lz, ly = i & 15, (i >> 4) & 15, (i >> 8) & 15
                out[(cx * 16 + lx, sy * 16 + ly, cz * 16 + lz)] = states
        else:
            for i, state in enumerate(states):
                if state in AIR_NAMES:
                    continue
                lx, lz, ly = i & 15, (i >> 4) & 15, (i >> 8) & 15
                out[(cx * 16 + lx, sy * 16 + ly, cz * 16 + lz)] = state
    return out


def read_our_blocks(exe, version, seed, cx, cz, cache_dir=None, server_jar=None, allow_download=False):
    cmd = [
        str(exe),
        "terrain",
        "--version",
        version,
        "--seed",
        seed,
        "--chunk-x",
        str(cx),
        "--chunk-z",
        str(cz),
        "--json",
        "--blocks",
    ]
    if cache_dir:
        cmd += ["--cache-dir", str(cache_dir)]
    if server_jar:
        cmd += ["--server-jar", str(server_jar)]
    if allow_download:
        cmd.append("--allow-download")
    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError("ours failed for %d,%d: %s" % (cx, cz, proc.stderr.strip() or proc.stdout[-500:]))
    payload = json.loads(proc.stdout)
    out = {}
    for x, y, z, state in payload["chunk"].get("blocks", []):
        state = canonical_text(state)
        if state not in AIR_NAMES:
            out[(x, y, z)] = state
    return out, payload["chunk"]


def short_name(state):
    return state.split("[", 1)[0]


def path_name(state):
    name = short_name(state)
    return name.rsplit(":", 1)[-1] if ":" in name else name


def mismatch_kind(official, ours):
    if official == ours:
        return None
    if ours is None:
        return "missing"
    if official is None:
        return "extra"
    if short_name(official) == short_name(ours):
        return "state"
    return "replaced"


def compare_chunk(official, ours):
    keys = set(official) | set(ours)
    diffs = []
    for key in sorted(keys):
        o = official.get(key)
        w = ours.get(key)
        if o != w:
            diffs.append(
                {
                    "x": key[0],
                    "y": key[1],
                    "z": key[2],
                    "official": o,
                    "ours": w,
                    "kind": mismatch_kind(o, w),
                }
            )
    return diffs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default="26.3")
    parser.add_argument("--seed", default="dasboot")
    parser.add_argument(
        "--world",
        default=os.path.join(os.environ.get("TEMP", "/tmp"), "mcseedr-official-263", "world"),
        help="official world directory containing dimensions/minecraft/overworld/region",
    )
    parser.add_argument("--exe", default="target/release/mcseedr.exe")
    parser.add_argument("--cache-dir")
    parser.add_argument("--server-jar")
    parser.add_argument("--allow-download", action="store_true")
    parser.add_argument(
        "--chunks",
        nargs="+",
        help="chunk coordinates as cx,cz e.g. 1,9 2,9; use --chunks=-53,268 or --chunks-file for negative coordinates. Defaults to the standard dasboot set.",
    )
    parser.add_argument(
        "--chunks-file",
        help="text file containing cx cz lines or cx,cz tokens",
    )
    parser.add_argument("--features", nargs="+", default=FEATURES)
    parser.add_argument("--json-out")
    args = parser.parse_args()

    region_dir = Path(args.world)
    if not (region_dir / "region").is_dir():
        region_dir = region_dir / "dimensions" / "minecraft" / "overworld"
    if not (region_dir / "region").is_dir():
        raise SystemExit("cannot find region directory under %s" % args.world)

    chunks = []
    if args.chunks:
        for token in args.chunks:
            if "," in token:
                cx, cz = token.split(",", 1)
            else:
                raise SystemExit("bad chunk token %s" % token)
            chunks.append((int(cx), int(cz)))
    if args.chunks_file:
        text = Path(args.chunks_file).read_text()
        for line in text.splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            parts = re.split(r"[,\s]+", line)
            if len(parts) >= 2 and parts[0].lstrip("-").isdigit():
                chunks.append((int(parts[0]), int(parts[1])))
    if not chunks:
        chunks = [(0, 0), (1, 8), (1, 9), (1, 10), (2, 8), (2, 9), (2, 10), (3, 9), (3, 10), (3, 11)]

    exe = Path(args.exe)
    official_all = {}
    ours_all = {}
    chunk_reports = []
    for cx, cz in chunks:
        root = load_official_chunk(region_dir / "region", cx, cz)
        official = read_section_blocks(root, cx, cz)
        ours, chunk_meta = read_our_blocks(
            exe,
            args.version,
            args.seed,
            cx,
            cz,
            cache_dir=args.cache_dir,
            server_jar=args.server_jar,
            allow_download=args.allow_download,
        )
        diffs = compare_chunk(official, ours)
        chunk_reports.append(
            {
                "chunk": [cx, cz],
                "official_non_air": len(official),
                "ours_non_air": len(ours),
                "diffs": len(diffs),
                "diff_pairs": [
                    {"official": k, "ours": v, "count": c}
                    for (k, v), c in collections.Counter(
                        (d["official"], d["ours"]) for d in diffs
                    ).most_common()
                ],
                "details": diffs,
                "elapsed_seconds": chunk_meta.get("elapsed_seconds"),
            }
        )
        for key, state in official.items():
            if key in ours or key not in official_all:
                official_all[(cx, cz, key)] = state
        for key, state in ours.items():
            ours_all[(cx, cz, key)] = state

    feature_reports = []
    for feature in args.features:
        full = "minecraft:" + feature
        off = {k: v for k, v in official_all.items() if short_name(v) == full}
        our = {k: v for k, v in ours_all.items() if short_name(v) == full}
        keys = set(off) | set(our)
        mismatches = []
        for key in sorted(keys):
            o = off.get(key)
            w = our.get(key)
            if o != w:
                mismatches.append(
                    {
                        "x": key[2][0],
                        "y": key[2][1],
                        "z": key[2][2],
                        "official": o,
                        "ours": w,
                        "kind": mismatch_kind(o, w),
                    }
                )
        if off or our or mismatches:
            feature_reports.append(
                {
                    "feature": feature,
                    "official": len(off),
                    "ours": len(our),
                    "mismatches": len(mismatches),
                    "mismatch_kinds": dict(
                        sorted(collections.Counter(m["kind"] for m in mismatches).items())
                    ),
                    "positions": mismatches,
                }
            )

    total_diffs = sum(c["diffs"] for c in chunk_reports)
    all_pairs = collections.Counter()
    for c in chunk_reports:
        for detail in c["details"]:
            all_pairs[(detail["official"], detail["ours"])] += 1
    report = {
        "version": args.version,
        "seed": args.seed,
        "world": str(region_dir),
        "chunks": chunk_reports,
        "features": feature_reports,
        "total_diffs": total_diffs,
        "diff_pairs": [
            {"official": k[0], "ours": k[1], "count": c}
            for k, c in all_pairs.most_common()
        ],
    }
    if args.json_out:
        Path(args.json_out).write_text(json.dumps(report, indent=2))
    print("version %s seed %s chunks %d" % (args.version, args.seed, len(chunks)))
    for c in chunk_reports:
        print(
            "chunk %d,%d official=%d ours=%d diffs=%d"
            % (c["chunk"][0], c["chunk"][1], c["official_non_air"], c["ours_non_air"], c["diffs"])
        )
    print("feature official ours mismatches")
    for f in feature_reports:
        print(
            "%-24s %6d %6d %6d %s"
            % (f["feature"], f["official"], f["ours"], f["mismatches"], f["mismatch_kinds"])
        )
    print("total diffs %d" % total_diffs)
    for pair in report["diff_pairs"][:20]:
        print(
            "  %5d  official=%s ours=%s"
            % (pair["count"], pair["official"], pair["ours"])
        )
    for c in chunk_reports:
        if c["details"]:
            print("chunk %d,%d detail (first 20):" % tuple(c["chunk"]))
            for d in c["details"][:20]:
                print(
                    "  %d %d %d %s official=%s ours=%s"
                    % (d["x"], d["y"], d["z"], d["kind"], d["official"], d["ours"])
                )


if __name__ == "__main__":
    main()
