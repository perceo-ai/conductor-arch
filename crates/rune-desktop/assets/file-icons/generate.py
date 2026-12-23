#!/usr/bin/env python3
"""Rebuild icons.tsv and names.tsv from the material-icon-theme npm package.

    python3 generate.py <path to node_modules/material-icon-theme>

icons.tsv   one icon per line: id, tab, the SVG on one line.
names.tsv   one rule per line: kind, tab, name, tab, icon id. Kinds are
            f (whole file name), e (extension), d (folder), o (open folder,
            only where it is not the folder's icon id plus "-open").

Both are read by src/ui/file_icons.rs. Run this when bumping the package and
update VERSION beside it.
"""

import json
import pathlib
import re
import sys

package = pathlib.Path(sys.argv[1])
here = pathlib.Path(__file__).parent
theme = json.loads((package / "dist" / "material-icons.json").read_text())
version = json.loads((package / "package.json").read_text())["version"]

rules = []
for kind, table in (("f", "fileNames"), ("e", "fileExtensions"), ("d", "folderNames")):
    rules += [(kind, name.lower(), icon) for name, icon in theme[table].items()]
folders = theme["folderNames"]
rules += [
    ("o", name.lower(), icon)
    for name, icon in theme["folderNamesExpanded"].items()
    if icon != folders.get(name, "") + "-open"
]
used = {icon for _, _, icon in rules}
used |= {icon + "-open" for kind, _, icon in rules if kind == "d"}
used |= {theme["file"], theme["folder"], theme["folderExpanded"]}

icons = []
for icon in sorted(used):
    definition = theme["iconDefinitions"].get(icon)
    if definition is None:
        continue
    path = package / "icons" / pathlib.Path(definition["iconPath"]).name
    svg = re.sub(r">\s+<", "><", " ".join(path.read_text().split()))
    icons.append(f"{icon}\t{svg}")

(here / "icons.tsv").write_text("\n".join(icons) + "\n")
(here / "names.tsv").write_text(
    "\n".join("\t".join(rule) for rule in sorted(set(rules))) + "\n"
)
(here / "VERSION").write_text(f"material-icon-theme {version}\n")
(here / "LICENSE").write_text((package / "LICENSE").read_text())
print(f"{len(icons)} icons, {len(rules)} rules, version {version}")
