import argparse
import os
import re
import struct
import sys
import zipfile
from concurrent.futures import ProcessPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SOURCES = [os.path.join(ROOT, "crates", "java", "src", part) for part in ("zoo", "jvm")]
TABLE = os.path.join(ROOT, "crates", "java", "src", "jvm", "names.txt")
BASE = os.path.join(os.environ.get("LOCALAPPDATA") or os.path.expanduser("~"), "MCSEEDR")
SHELVES = ("Blocks", "Items", "DataComponents")
USERS = re.compile(
    r"net/minecraft/(client/(renderer/entity|model)/"
    r"|world/entity/(projectile|vehicle|item)/"
    r"|world/entity/animal/(\w+/)?(MushroomCow|Wolf|Horse|Llama)\b)"
)
CLASS_ALIASES = {
    "Identifier": ["ResourceLocation"],
    "Enderman": ["EnderMan"],
    "RenderTypes": ["RenderType"],
    "EntityTypes": ["EntityType"],
    "PaintingVariant": ["Motive"],
    "PaintingVariants": ["Motive"],
    "ItemDisplayContext": ["ItemTransforms$TransformType"],
    "AbstractCubeMob": ["Slime"],
    "VillagerMetadataSection$Hat": ["VillagerMetaDataSection$Hat"],
}
MEMBER_ALIASES = {
    "RenderTypes.entityCutoutCull": ["entityCutoutCull"],
    "RenderTypes.entityTranslucentCull": [
        "entityTranslucentCull",
        "entityTranslucentCullItemTarget",
    ],
    "Equippable.assetId": ["assetId", "model"],
    "VertexConsumer.addVertex": ["addVertex", "vertex"],
    "VertexConsumer.setColor": ["setColor", "color"],
    "VertexConsumer.setUv": ["setUv", "uv"],
    "VertexConsumer.setUv1": ["setUv1", "overlayCoords"],
    "VertexConsumer.setUv2": ["setUv2", "uv2"],
    "VertexConsumer.setOverlay": ["setOverlay", "overlayCoords"],
    "VertexConsumer.setLight": ["setLight", "uv2"],
    "VertexConsumer.setNormal": ["setNormal", "normal"],
}
FORMER_CUTOUTS = {
    "RenderTypes.entityCutoutCull": "entityCutout",
    "RenderTypes.entityCutout": "entityCutoutNoCull",
    "RenderTypes.entityCutoutZOffset": "entityCutoutNoCullZOffset",
}
PRIMITIVES = {
    "void": "V",
    "int": "I",
    "long": "J",
    "float": "F",
    "double": "D",
    "boolean": "Z",
    "byte": "B",
    "char": "C",
    "short": "S",
}


def read_class(data, wants_refs):
    count = struct.unpack_from(">H", data, 8)[0]
    pool = [None] * count
    at, index = 10, 1
    while index < count:
        tag = data[at]
        if tag == 1:
            size = struct.unpack_from(">H", data, at + 1)[0]
            pool[index] = data[at + 3 : at + 3 + size].decode("utf-8", "replace")
            at += 3 + size
        elif tag in (3, 4, 9, 10, 11, 12, 17, 18):
            pool[index] = (tag, *struct.unpack_from(">HH", data, at + 1))
            at += 5
        elif tag in (5, 6):
            at += 9
            index += 1
        elif tag in (7, 8, 16, 19, 20):
            pool[index] = (tag, struct.unpack_from(">H", data, at + 1)[0])
            at += 3
        elif tag == 15:
            at += 4
        else:
            raise ValueError(tag)
        index += 1
    refs = set()
    if wants_refs:
        for entry in pool:
            if isinstance(entry, tuple) and entry[0] == 9:
                owner = pool[pool[entry[1]][1]]
                refs.add((owner, pool[pool[entry[2]][1]]))
    at += 6
    at += 2 + 2 * struct.unpack_from(">H", data, at)[0]
    members = []
    for method in (False, True):
        total = struct.unpack_from(">H", data, at)[0]
        at += 2
        for _ in range(total):
            _, name, kind, attributes = struct.unpack_from(">HHHH", data, at)
            members.append((pool[name], pool[kind], method))
            at += 8
            for _ in range(attributes):
                at += 6 + struct.unpack_from(">I", data, at + 2)[0]
    return members, refs


def descriptor(kind, renamed):
    depth = kind.count("[]")
    kind = kind.replace("[]", "")
    if kind in PRIMITIVES:
        return "[" * depth + PRIMITIVES[kind]
    path = kind.replace(".", "/")
    return "[" * depth + "L" + renamed.get(path, path) + ";"


def read_mappings(path):
    renamed, blocks, block = {}, [], None
    with open(path, encoding="utf-8") as lines:
        for line in lines:
            if line.startswith("#") or line.startswith("    #"):
                continue
            if not line.startswith(" "):
                clear, real = line.rstrip().rstrip(":").split(" -> ")
                clear, real = clear.replace(".", "/"), real.replace(".", "/")
                renamed[clear] = real
                block = []
                blocks.append((clear, block))
            else:
                block.append(line)
    classes = {}
    for clear, block in blocks:
        members = []
        for line in block:
            left, real = line.strip().split(" -> ")
            left = left.split(":")[-1]
            kind, name = left.split(" ", 1)
            if "(" in name:
                name, given = name.rstrip(")").split("(")
                given = [part for part in given.split(",") if part]
                shape = "".join(descriptor(part, renamed) for part in given)
                shape = f"({shape}){descriptor(kind, renamed)}"
                members.append((name, real, shape))
            else:
                members.append((name, real, ""))
        classes[clear] = (renamed[clear], members)
    return classes


def shortest(classes):
    short = {}
    for path in classes:
        name = path.rsplit("/", 1)[-1]
        if "/references/" in path:
            continue
        if name not in short or len(path) < len(short[name]):
            short[name] = path
    return short


def survey(job):
    version, jar, mappings, keys = job
    classes = {}
    refs = set()
    with zipfile.ZipFile(jar) as archive:
        if mappings:
            classes = read_mappings(mappings)
            back = {real: clear for clear, (real, _) in classes.items()}
            files = {clear: real for clear, (real, _) in classes.items()}
        else:
            back = None
            files = {}
            for name in archive.namelist():
                if name.endswith(".class") and name.startswith(("net/minecraft", "com/mojang")):
                    files[name[:-6]] = name[:-6]
        users = {path for path in files if USERS.match(path)}
        wanted = set(users)
        short = shortest(files)
        needed = {key.split(".")[0] for key in keys}
        for name in list(needed):
            needed.update(CLASS_ALIASES.get(name, []))
        if not mappings:
            wanted |= {short[name] for name in needed if name in short}
        for path in wanted:
            data = archive.read(files[path] + ".class")
            members, used = read_class(data, path in users)
            refs |= used
            if not mappings:
                classes[path] = (
                    path,
                    [(name, name, kind if method else "") for name, kind, method in members],
                )
    shelf = {}
    for name in SHELVES:
        path = short.get(name)
        if path:
            fields = [member for member in classes.get(path, ("", []))[1] if not member[2]]
            shelf[files[path]] = (name, {real: clear for clear, real, _ in fields})
    used = set()
    for owner, field in refs:
        if owner in shelf:
            name, known = shelf[owner]
            clear = known.get(field, field if back is None else None)
            if clear and clear.isupper():
                used.add(f"{name}.{clear}")
    found = {}
    for key in sorted(set(keys) | used):
        owner, _, member = key.partition(".")
        path = next((short[n] for n in [owner, *CLASS_ALIASES.get(owner, [])] if n in short), None)
        if path is None:
            found[key] = None
            continue
        real, members = classes.get(path, (files[path], []))
        if not member:
            found[key] = real
            continue
        if member == "<init>":
            found[key] = "<init>"
            continue
        options = MEMBER_ALIASES.get(key, [member])
        if key in FORMER_CUTOUTS and any(name == "entityCutoutNoCull" for name, *_ in members):
            options = [FORMER_CUTOUTS[key]]
        cells = []
        for option in options:
            cells = sorted(
                ((own, shape) for name, own, shape in members if name == option),
                key=lambda cell: cell[1] != "",
            )
            if cells:
                break
        if not cells:
            found[key] = ""
            continue
        parts = []
        for own, shape in cells:
            clash = [one for one in members if one[1] == own and one[0] not in options]
            part = own + shape if shape and (clash or not all(kind for _, kind in cells)) else own
            if not shape and mappings:
                part = own + "="
            if part not in parts:
                parts.append(part)
        found[key] = " ".join(parts)
    return version, found, bool(mappings)


def literals():
    keys = set()
    pattern = re.compile(r'"([A-Z][A-Za-z0-9]*(?:\$[A-Za-z0-9]+)*(?:\.(?:<init>|[A-Za-z_][A-Za-z0-9_$]*))?)"')
    for folder in SOURCES:
        for name in sorted(os.listdir(folder)):
            if name.endswith(".rs"):
                with open(os.path.join(folder, name), encoding="utf-8") as text:
                    keys.update(pattern.findall(text.read()))
    return keys


def order(version):
    return [int(part) for part in version.split(".")]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--jars", default=os.path.join(BASE, "jars"))
    parser.add_argument("--mappings", default=os.path.join(BASE, "mappings"))
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    keys = literals()
    keys |= {key.split(".")[0] for key in keys}
    jobs = []
    for folder in os.listdir(args.jars):
        jar = os.path.join(args.jars, folder, f"client-{folder}.jar")
        if not os.path.isfile(jar):
            continue
        with zipfile.ZipFile(jar) as archive:
            if "version.json" not in archive.namelist():
                continue
            version = re.search(rb'"id"\s*:\s*"([^"]+)"', archive.read("version.json"))[1].decode()
            clear = any(name.endswith("/EntityRenderers.class") for name in archive.namelist())
        if order(version) < [1, 18, 2]:
            continue
        mappings = os.path.join(args.mappings, version, "client-mappings.txt")
        if clear:
            jobs.append((version, jar, None, keys))
        elif os.path.isfile(mappings):
            jobs.append((version, jar, mappings, keys))
        else:
            print(f"{version}: no mapping file")
    jobs.sort(key=lambda job: order(job[0]))
    with ProcessPoolExecutor() as pool:
        results = list(pool.map(survey, jobs))
    versions = [version for version, _, _ in results]
    known = {key.split(".")[0] for _, found, _ in results for key, cell in found.items() if cell}
    rows = []
    for key in sorted(set().union(*(found for _, found, _ in results))):
        owner, _, member = key.partition(".")
        if owner not in known:
            continue
        cells = []
        for _, found, mapped in results:
            cell = found.get(key) or ""
            plain = cell.rsplit("/", 1)[-1] == owner if not member else cell == member
            cells.append("" if member == "<init>" or (plain and not mapped) else cell)
        absent = [version for version, found, _ in results if not found.get(key) and key in keys]
        if absent and args.check:
            state = "never" if len(absent) == len(versions) else "not in " + " ".join(absent)
            print(f"{key}: {state}")
        if any(cells):
            rows.append("\t".join([key, *cells]).rstrip("\t"))
    with open(TABLE, "w", encoding="utf-8", newline="\n") as table:
        table.write("\n".join(["\t".join(["name", *versions]), *rows]) + "\n")
    print(f"{len(rows)} names, {len(versions)} versions, {os.path.getsize(TABLE)} bytes")


if __name__ == "__main__":
    sys.exit(main())
