import argparse
import io
import os
import re
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "crates" / "java" / "src" / "generator-classes.txt"
RELEASES = ["26.1", "26.2", "26.3", "26.4"]
HOMES = r"world/level/(levelgen|biome)/|util/valueproviders/|server/level/WorldGenRegion"
GENERATOR = re.compile(rf"net/minecraft/({HOMES}).*\.class")


def jars_dir():
    if "MCSEEDR_JARS_DIR" in os.environ:
        return Path(os.environ["MCSEEDR_JARS_DIR"])
    return Path(os.environ["LOCALAPPDATA"]) / "MCSEEDR" / "jars"


def mark(name, crc):
    value = 0x811C9DC5
    for byte in f"{name} {crc:08x}".encode():
        value = (value ^ byte) * 0x01000193 % 2**32
    return f"{value:08x}"


def marks(version):
    with zipfile.ZipFile(jars_dir() / version / f"server-{version}.jar") as bundle:
        inner = bundle.read(f"META-INF/versions/{version}/server-{version}.jar")
    with zipfile.ZipFile(io.BytesIO(inner)) as jar:
        entries = [entry for entry in jar.infolist() if GENERATOR.fullmatch(entry.filename)]
    return sorted(mark(entry.filename, entry.CRC) for entry in entries)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    check = parser.parse_args().check
    text = "".join(f"{version} {' '.join(marks(version))}\n" for version in RELEASES)
    if check:
        same = TABLE.read_text(encoding="utf-8") == text
        print("The generator class table is up to date." if same else "The table is out of date.")
        sys.exit(0 if same else 1)
    TABLE.write_text(text, encoding="utf-8", newline="\n")
    print(f"Wrote {len(RELEASES)} releases to {TABLE.relative_to(ROOT)}.")


if __name__ == "__main__":
    main()
