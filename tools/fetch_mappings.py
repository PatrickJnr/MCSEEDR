#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor


def cache_dir():
    base = os.environ.get("LOCALAPPDATA") or os.path.expanduser("~")
    return os.path.join(base, "MCSEEDR", "mappings")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--versions", nargs="*", default=[])
    parser.add_argument("--all-cached", action="store_true")
    args = parser.parse_args()
    manifest_url = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
    with urllib.request.urlopen(manifest_url, timeout=60) as response:
        manifest = json.load(response)
    versions = {entry["id"]: entry for entry in manifest["versions"]}
    targets = list(args.versions)
    if args.all_cached:
        jars = os.path.join(os.path.dirname(cache_dir()), "jars")
        cached = []
        if os.path.isdir(jars):
            cached += os.listdir(jars)
        client_cache = os.path.join(os.path.dirname(cache_dir()), "cache")
        if os.path.isdir(client_cache):
            for name in os.listdir(client_cache):
                if os.path.isfile(
                    os.path.join(client_cache, name, f"client-{name}.jar")
                ) and name not in cached:
                    cached.append(name)
        targets += cached
    targets = sorted(set(targets))

    def fetch(version):
        if version not in versions:
            return version, "missing in manifest"
        if version.startswith("26."):
            return version, "unobfuscated"
        folder = os.path.join(cache_dir(), version)
        path = os.path.join(folder, "client-mappings.txt")
        if os.path.isfile(path) and os.path.getsize(path) > 0:
            return version, f"cached {os.path.getsize(path)}"
        try:
            meta_url = versions[version]["url"]
            with urllib.request.urlopen(meta_url, timeout=60) as response:
                meta = json.load(response)
            entry = meta.get("downloads", {}).get("client_mappings")
            if not entry:
                return version, "no client_mappings"
            expected = entry.get("sha1", "")
            expected_size = entry.get("size", 0)
            if not expected or not isinstance(expected_size, int) or expected_size <= 0:
                return version, "error metadata lacks sha1 or size"
            os.makedirs(folder, exist_ok=True)
            with urllib.request.urlopen(entry["url"], timeout=180) as response:
                data = response.read()
            if hashlib.sha1(data).hexdigest() != expected:
                return version, "error sha1 mismatch"
            if len(data) != expected_size:
                return version, "error size mismatch"
            tmp = path + ".tmp"
            try:
                with open(tmp, "wb") as out:
                    out.write(data)
                os.replace(tmp, path)
            except Exception:
                if os.path.exists(tmp):
                    os.remove(tmp)
                raise
            return version, f"downloaded {len(data)}"
        except Exception as exc:
            return version, f"error {exc}"

    failed = False
    with ThreadPoolExecutor(max_workers=6) as pool:
        for version, status in pool.map(fetch, targets):
            print(f"{version}: {status}", flush=True)
            if status.startswith("error") or status == "missing in manifest":
                failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
