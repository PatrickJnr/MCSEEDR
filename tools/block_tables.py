import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "vendor" / "chunker-data" / "data"
UPSTREAM = {"26.3", "26.4"}
JAR_NAMES = {"1.18.2": "1.18", "1.20.6": "1.20"}
MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"


def user_dir():
    if "MCSEEDR_CACHE_DIR" in os.environ:
        return Path(os.environ["MCSEEDR_CACHE_DIR"])
    return Path(os.environ["LOCALAPPDATA"]) / "MCSEEDR"


def number(version):
    return [int(part) for part in version.split(".")]


def stored(version, side):
    short = JAR_NAMES.get(version, version)
    return user_dir() / "jars" / short / f"{side}-{short}.jar"


def unpack_libraries(jar, folder):
    parts = []
    with zipfile.ZipFile(jar) as bundle:
        for name in bundle.namelist():
            if name.startswith("META-INF/libraries/") and name.endswith(".jar"):
                target = folder / Path(name).name
                target.write_bytes(bundle.read(name))
                parts.append(target)
    return parts


def fetched(address):
    with urlopen(address, timeout=60) as answer:
        return answer.read()


def official_bundle(version, folder):
    versions = json.loads(fetched(MANIFEST))["versions"]
    page = next(entry["url"] for entry in versions if entry["id"] == version)
    wanted = json.loads(fetched(page))["downloads"]["server"]
    data = fetched(wanted["url"])
    if hashlib.sha1(data).hexdigest() != wanted["sha1"]:
        raise SystemExit(f"broken download of the {version} server")
    path = folder / "bundle.zip"
    path.write_bytes(data)
    return path


def libraries_for(version, folder):
    parts = unpack_libraries(stored(version, "server"), folder)
    return parts or unpack_libraries(official_bundle(version, folder), folder)


def write_tables(version, out, java, part):
    names = user_dir() / "mappings" / version / "client-mappings.txt"
    with tempfile.TemporaryDirectory(prefix="mcseedr-tables-") as scratch:
        folder = Path(scratch)
        libraries = libraries_for(version, folder)
        path = os.pathsep.join(str(part) for part in [folder, stored(version, "client"), *libraries])
        source = ROOT / "tools" / "tables" / "BlockTables.java"
        compiler = str(Path(java).with_name("javac")) if Path(java).parent != Path(".") else "javac"
        subprocess.run([compiler, "-nowarn", "-d", scratch, str(source)], check=True)
        clear = "-" if version.startswith("26.") else str(names)
        command = [java, "-cp", path, "tables.BlockTables", str(out), clear, part]
        done = subprocess.run(command, cwd=scratch, capture_output=True, text=True)
        if done.returncode or "done" not in done.stdout:
            print(done.stdout, done.stderr, file=sys.stderr)
            raise SystemExit(f"{version} failed")


def main():
    parser = argparse.ArgumentParser(description="Read block, entity and item tables from the official server jars")
    parser.add_argument("versions", nargs="*", help="versions to read, all of them by default")
    parser.add_argument("--java", default="java", help="java of a JDK, 25 or newer")
    parser.add_argument("--out", type=Path, help="write below this folder and leave the repository alone")
    options = parser.parse_args()
    versions = options.versions or sorted((path.name for path in DATA.iterdir()), key=number)
    for version in versions:
        folder = (options.out or DATA) / version
        part = "spawns" if version in UPSTREAM else "all"
        write_tables(version, folder.resolve(), shutil.which(options.java) or options.java, part)
        print(f"{version}: {folder}")


if __name__ == "__main__":
    main()
