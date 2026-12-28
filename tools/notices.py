"""Writes the licences of the crates in the Windows programs into THIRD_PARTY_NOTICES.md.

Run it after every change of Cargo.lock: python tools/notices.py
"""

import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FILE = ROOT / "THIRD_PARTY_NOTICES.md"
START = "<!-- crates: written by tools/notices.py -->"
TARGET = "x86_64-pc-windows-msvc"
LICENCE = re.compile(r"(?i)^(licen[cs]e|copying|notice|unlicense|.*-licen[cs]e|ofl|ufl|hack-regular)[^/]*$")
NOTICE = re.compile(r"^(?:Portions )?(?:Copyright (?:\(c\)|\(C\)|©|\d{4}|The |[A-Z][a-z]+)|©).*")
KNOWN = {"Apache-2.0": "apache license version 2 0 january 2004", "BSL-1.0": "boost software license"}
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""


def cargo(*arguments):
    return subprocess.run(
        ["cargo", *arguments], cwd=ROOT, check=True, capture_output=True, encoding="utf-8"
    ).stdout


def linked():
    tree = cargo("tree", "--workspace", "--locked", "-e", "normal,no-proc-macro", "--target", TARGET, "--prefix", "none", "--format", "{p}")
    return {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}


def key(text):
    return re.sub(r"[^a-z0-9]+", " ", text.lower()).strip()


def owners(text):
    lines = (line.strip().strip("*").strip() for line in text.splitlines())
    return [re.sub(r"\s*<[^>]*@[^>]*>", "", line) for line in lines if NOTICE.match(line)]


def files(folder):
    found = [p for p in folder.rglob("*") if p.is_file() and LICENCE.match(p.name) and p.suffix.lower() in ("", ".txt", ".md", ".mit", ".apache")]
    return sorted(p for p in found if len(p.relative_to(folder).parts) <= 2)


def texts(package):
    licence = package["license"] or ""
    found = [p.read_text(encoding="utf-8", errors="replace") for p in files(Path(package["manifest_path"]).parent)]
    if " AND " in licence or not re.search(r" OR |/", licence):
        return found
    for words in ("permission is hereby granted free of charge", KNOWN["Apache-2.0"]):
        chosen = [text for text in found if words in key(text)]
        if chosen:
            return chosen
    return found


def main():
    metadata = json.loads(cargo("metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET))
    wanted = linked()
    packages = [p for p in metadata["packages"] if p["source"] and (p["name"], "v" + p["version"]) in wanted]
    packages.sort(key=lambda p: (p["name"], p["version"]))
    groups, table, bare = {}, [], []
    for package in packages:
        name = f"{package['name']} {package['version']}"
        table.append(f"| `{package['name']}` | {package['version']} | {(package['license'] or '').replace('/', ' OR ')} |")
        found = texts(package)
        if not found:
            bare.append((name, package))
        for text in found:
            words = key(text)
            if len(words) < 1400 and "permission is hereby granted free of charge" in words and "the above copyright notice" in words:
                group = groups.setdefault("MIT", (MIT, {}))
            elif KNOWN["Apache-2.0"] in words and 8000 < len(words) < 11500:
                group = groups.setdefault("Apache-2.0", (text, {}))
            else:
                group = groups.setdefault(words, (text, {}))
            group[1].setdefault(name, []).extend(owners(text) if len(words) < 11500 else [])
    for name, package in bare:
        holders = ", ".join(re.sub(r"\s*<[^>]*>", "", author) for author in package["authors"]) or f"the authors of {package['name']}"
        licence = package["license"]
        if "MIT" in licence:
            group = groups["MIT"]
        else:
            group = next(g for words, g in groups.items() if KNOWN[licence] in key(g[0]))
        group[1][name] = [f"Copyright (c) {holders}"]
    out = [START, "", f"The Windows programs link {len(packages)} crates from crates.io:", "", "| Crate | Version | Licence |", "| --- | --- | --- |", *table, ""]
    for title, (text, users) in sorted(groups.items(), key=lambda g: (g[0] not in ("MIT", "Apache-2.0"), min(g[1][1]))):
        names = [name.split()[0] for name in users]
        shared = title in ("MIT", "Apache-2.0")
        heading = title if shared else names[0] if len(names) == 1 else f"{names[0]} and {names[1]}" if len(names) == 2 else f"{names[0]} and {len(names) - 1} more"
        out += [f"### {heading}", "", "```text"]
        if shared:
            out += [f"{name}: {'; '.join(dict.fromkeys(lines))}" if lines else name for name, lines in sorted(users.items())]
        else:
            out += sorted(users)
        out += ["", "\n".join(line.rstrip() for line in text.replace("\ufeff", "").splitlines()).strip("\n"), "```", ""]
    head = FILE.read_text(encoding="utf-8").split(START)[0].rstrip()
    FILE.write_text(head + "\n\n" + "\n".join(out).rstrip() + "\n", encoding="utf-8", newline="\n")
    print(f"{len(packages)} crates, {len(groups)} licence texts")


if __name__ == "__main__":
    main()
