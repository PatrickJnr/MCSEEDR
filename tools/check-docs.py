import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MARKDOWN = sorted(ROOT.glob("*.md")) + sorted((ROOT / "docs").rglob("*.md"))
PICTURES = {".png", ".jpg", ".jpeg", ".gif", ".webp"}
LINK = re.compile(r"\[[^\]]*\]\(([^)]+)\)|(?:src|href)=\"([^\"]+)\"")
failures = []


def check_links():
    used = set()
    for path in MARKDOWN:
        text = path.read_text(encoding="utf-8")
        for match in LINK.finditer(text):
            target = (match[1] or match[2]).strip().split("#", 1)[0]
            if not target or target.startswith(("http://", "https://", "mailto:")):
                continue
            resolved = (path.parent / target).resolve()
            used.add(resolved)
            if not resolved.exists():
                failures.append(f"broken link {path.relative_to(ROOT)} -> {target}")
    for path in sorted((ROOT / "docs").rglob("*")):
        if path.suffix.lower() in PICTURES and path.resolve() not in used:
            failures.append(f"picture {path.relative_to(ROOT)} is not used by any document")


def ui_source():
    src = ROOT / "crates" / "ui" / "src"
    return "\n".join(path.read_text(encoding="utf-8") for path in sorted(src.rglob("*.rs")))


def check_csv_headers():
    source = ui_source()
    headers = re.findall(r'String::from\("((?:[a-z_]+)(?:,[a-z_]+)+)\\n"\)', source)
    if not headers:
        failures.append("no CSV header found in UI source")
    for header in headers:
        columns = header.split(",")
        if len(columns) != len(set(columns)):
            failures.append(f"duplicate CSV columns in header: {header}")
    if "kind,x,z,distance,status,dimension" not in headers:
        failures.append("structure CSV header changed")


def check_version_matrix():
    docs = (ROOT / "docs" / "VERSION_SUPPORT.md").read_text(encoding="utf-8")
    registry = (ROOT / "crates" / "core" / "src" / "version.rs").read_text(encoding="utf-8")
    start = registry.index("pub static VERSIONS: &[VersionEntry] = &[")
    body = registry[start:].split("\n];", 1)[0]
    entries = (
        body.count("cubiomes!(")
        + body.count("VersionEntry {")
        + body.count("bedrock_biomes!(")
        + body.count("bedrock_pending!(")
    )
    rows = 0
    in_matrix = False
    for line in docs.splitlines():
        if line.startswith("| Version | Backend |"):
            in_matrix = True
            continue
        if in_matrix:
            if line.startswith("| ---"):
                continue
            if line.startswith("| ") and not line.startswith("| Version"):
                rows += 1
            elif not line.startswith("|"):
                in_matrix = False
    if entries != rows:
        failures.append(f"VERSION_SUPPORT.md has {rows} matrix rows but registry has {entries} entries")


def check_notices():
    lock = set(re.findall(r'name = "([^"]+)"\nversion = "([^"]+)"\nsource', (ROOT / "Cargo.lock").read_text(encoding="utf-8")))
    notices = (ROOT / "THIRD_PARTY_NOTICES.md").read_text(encoding="utf-8")
    listed = re.findall(r"(?m)^\| `([^`]+)` \| (\d[^ ]*) \|", notices)
    stale = [f"{name} {version}" for name, version in listed if (name, version) not in lock]
    if stale or not listed:
        failures.append(f"THIRD_PARTY_NOTICES.md is older than Cargo.lock, run tools/notices.py: {', '.join(stale)}")


def main():
    check_links()
    check_notices()
    check_csv_headers()
    check_version_matrix()
    if failures:
        for failure in failures:
            print(f"FAIL: {failure}")
        return 1
    print(f"docs and UI consistency checks passed ({len(MARKDOWN)} markdown files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
