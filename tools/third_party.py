#!/usr/bin/env python3
"""Writes THIRD_PARTY_LICENSES.txt for the libraries built into the Mac app.

Usage: third_party.py    (run from the repository root)"""
import glob, json, os, subprocess

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""

m = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "aarch64-apple-darwin"]))
pk = {p["id"]: p for p in m["packages"]}
nodes = {n["id"]: n for n in m["resolve"]["nodes"]}
seen, todo = set(), [m["resolve"]["root"]]
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    # Only libraries that end up in the app: not build scripts, tests or macros.
    for d in nodes[i]["deps"]:
        if any(k["kind"] is None for k in d["dep_kinds"]) and not any("proc-macro" in t["kind"] for t in pk[d["pkg"]]["targets"]):
            todo.append(d["pkg"])
seen.discard(m["resolve"]["root"])
texts, none = {}, []
for p in sorted((pk[i] for i in seen), key=lambda p: (p["name"], p["version"])):
    name = "%s %s (%s)" % (p["name"], p["version"], p["license"] or "see its license file")
    root = os.path.dirname(p["manifest_path"])
    found = [f for f in sorted(glob.glob(root + "/*")) + sorted(glob.glob(root + "/fonts/*")) if os.path.isfile(f) and any(w in os.path.basename(f).upper() for w in ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UFL", "OFL"))]
    if not found:
        none.append((name, p.get("repository") or "", ", ".join(p["authors"])))
    for f in found:
        t = "\n".join(l.rstrip() for l in open(f, encoding="utf-8", errors="replace").read().strip().splitlines())
        texts.setdefault(t, []).append(name)
out = ["Third-party software in GUIWeazle", "=================================", "",
       "The app is built with the open source Rust libraries below. Each license text", "is followed by the libraries it came with. Made by tools/third_party.py.", ""]
if none:
    out += ["These libraries name their license but don't include its text. All of them are", "offered under the MIT License, whose text follows the list:", ""] + ["  - %s  %s  %s" % x for x in none] + ["", MIT, ""]
    assert all("MIT" in x[0] for x in none)
for t, names in sorted(texts.items(), key=lambda x: x[1][0]):
    out += ["-" * 78, "Used by: " + ", ".join(dict.fromkeys(names)), "", t, ""]
out += ["-" * 78, "Used by: Sparkle, which installs updates (https://sparkle-project.org)", "", open("macos/Sparkle-LICENSE.txt", encoding="utf-8").read().strip(), ""]
open("THIRD_PARTY_LICENSES.txt", "w", encoding="utf-8").write("\n".join(out))
print(len(seen), "libraries,", len(texts), "texts,", len(none), "without a text:", [n[0] for n in none])
