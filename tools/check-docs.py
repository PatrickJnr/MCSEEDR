import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MARKDOWN = [ROOT / "README.md", ROOT / "README_TECH.md"] + sorted((ROOT / "docs").glob("*.md"))
LINK = re.compile(r"\[[^\]]*\]\(([^)]+)\)")
failures = []


def check_links():
    for path in MARKDOWN:
        text = path.read_text(encoding="utf-8")
        for target in LINK.findall(text):
            target = target.strip().split("#", 1)[0]
            if not target or target.startswith(("http://", "https://", "mailto:")):
                continue
            resolved = (path.parent / target).resolve()
            if not resolved.exists():
                failures.append(f"broken link {path.relative_to(ROOT)} -> {target}")


def check_readme_scope():
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    tech = (ROOT / "README_TECH.md").read_text(encoding="utf-8")
    if "README_TECH.md" not in readme:
        failures.append("README.md does not link README_TECH.md")
    if "AUTOPLAY" in readme or "### Release autoplay" in readme:
        failures.append("README.md contains technical autoplay detail owned by README_TECH.md")
    if "README.md" not in tech or "## Workspace architecture" not in tech:
        failures.append("README_TECH.md is missing its technical overview")
    if "docs/AUDIT.md" not in tech:
        failures.append("README_TECH.md does not link docs/AUDIT.md")
    if not (ROOT / "docs" / "AUDIT.md").is_file():
        failures.append("missing docs/AUDIT.md")
    for name in ["ARCHITECTURE.md", "ACCURACY.md", "DEVELOPMENT.md", "BEDROCK.md", "RESEARCH.md", "ENTITY_GALLERY.md", "VERSION_SUPPORT.md"]:
        if name not in tech:
            failures.append(f"README_TECH.md does not link docs/{name}")
        if not (ROOT / "docs" / name).is_file():
            failures.append(f"missing docs/{name}")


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
        failures.append("structure CSV header changed without updating the audit expectation")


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


def check_generated_icon():
    icon = ROOT / "assets" / "icon" / "mcseedr.ico"
    if not icon.is_file():
        failures.append("missing assets/icon/mcseedr.ico")
    for size in [16, 32, 48, 64, 128, 256, 512, 1024]:
        if not (ROOT / "assets" / "icon" / f"mcseedr-{size}.png").is_file():
            failures.append(f"missing icon size {size}")
    if not (ROOT / "docs" / "logo.png").is_file():
        failures.append("missing docs/logo.png")


def main():
    check_links()
    check_readme_scope()
    check_csv_headers()
    check_version_matrix()
    check_generated_icon()
    if failures:
        for failure in failures:
            print(f"FAIL: {failure}")
        return 1
    print(f"docs and UI consistency checks passed ({len(MARKDOWN)} markdown files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
