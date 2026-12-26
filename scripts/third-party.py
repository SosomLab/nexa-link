#!/usr/bin/env python3
"""Write THIRD-PARTY.txt: the license notices of every third-party crate linked into nexa-link.

MIT, BSD, ISC and Apache-2.0 ask that their notice travels with a distributed program, so every package
and bundle carries this file (packaging/lib.sh). The crates are those of all release targets together:
one file fits every package. No tool besides cargo is needed.

Usage: python3 scripts/third-party.py <output file>
It fails when a crate ships no license file and its declared license is not one this script can state
itself (see STATED) - look at that crate by hand before adding its license here.
"""
import hashlib
import json
import pathlib
import subprocess
import sys

TARGETS = ["x86_64-apple-darwin", "aarch64-apple-darwin", "x86_64-unknown-linux-gnu",
           "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"]
PREFIXES = ("license", "licence", "copying", "notice", "copyright", "unlicense")
# Licenses this script may state for a crate that ships no license file of its own.
STATED = {"MIT", "Apache-2.0", "Zlib"}

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""

ZLIB = """This software is provided 'as-is', without any express or implied warranty. In
no event will the authors be held liable for any damages arising from the use
of this software.

Permission is granted to anyone to use this software for any purpose,
including commercial applications, and to alter it and redistribute it freely,
subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not claim
   that you wrote the original software. If you use this software in a product,
   an acknowledgment in the product documentation would be appreciated but is
   not required.
2. Altered source versions must be plainly marked as such, and must not be
   misrepresented as being the original software.
3. This notice may not be removed or altered from any source distribution."""


def cargo(*args):
    return subprocess.check_output(["cargo", *args], text=True, encoding="utf-8")


def license_ids(expression):
    words = (expression or "").replace("(", " ").replace(")", " ").replace("/", " OR ").split()
    return {w for w in words if w not in ("OR", "AND", "WITH")}


def main(out):
    meta = json.loads(cargo("metadata", "--format-version", "1", "--locked"))
    by_key = {(p["name"], p["version"]): p for p in meta["packages"] if p["source"]}
    used = set()
    for target in TARGETS:
        tree = cargo("tree", "--locked", "-p", "nexa-link", "-e", "normal",
                     "--target", target, "--prefix", "none", "-f", "{p}")
        for line in tree.splitlines():
            words = line.split()
            if len(words) >= 2 and (words[0], words[1].lstrip("v")) in by_key:
                used.add((words[0], words[1].lstrip("v")))
    texts, missing, unknown = {}, [], []
    for key in sorted(used):
        root = pathlib.Path(by_key[key]["manifest_path"]).parent
        files = sorted(f for f in root.rglob("*") if f.is_file() and f.name.lower().startswith(PREFIXES)
                       and f.suffix.lower() not in (".rs", ".py", ".toml")
                       and len(f.relative_to(root).parts) <= 3)
        if not files:
            missing.append(key)
            if not license_ids(by_key[key]["license"]) or not license_ids(by_key[key]["license"]) <= STATED:
                unknown.append(key)
        for f in files:
            body = f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            who = f"{key[0]} {key[1]} ({f.relative_to(root).as_posix()})"
            texts.setdefault(hashlib.sha256(body.encode()).hexdigest(), (body, []))[1].append(who)
    if unknown:
        for name, version in unknown:
            print(f"third-party: {name} {version} ships no license file and declares "
                  f"'{by_key[(name, version)]['license']}' - check it by hand", file=sys.stderr)
        return 1
    rule = "=" * 78
    with open(out, "w", encoding="utf-8", newline="\n") as o:
        o.write("Third-party software in Nexa Link\n\n"
                "Nexa Link itself is licensed under the PolyForm Noncommercial License 1.0.0 (LICENSE.md).\n"
                "It is built with the open-source Rust crates below. Each is listed with the license it\n"
                "declares; the notices that come with the crates follow the list.\n\n")
        for name, version in sorted(used):
            o.write(f"- {name} {version}: {by_key[(name, version)]['license']}\n")
        for body, who in texts.values():
            o.write(f"\n{rule}\nUsed by:\n" + "".join(f"  {w}\n" for w in who) + "\n" + body + "\n")
        if missing:
            o.write(f"\n{rule}\nThe crates below ship no license file of their own. Their notice is stated here\n"
                    "from what each crate declares (license, authors, source).\n")
            for name, version in missing:
                p = by_key[(name, version)]
                authors = ", ".join(p.get("authors") or []) or f"the {name} authors"
                o.write(f"\n  {name} {version}\n    License: {p['license']}\n    Copyright (c) {authors}\n"
                        f"    Source: {p.get('repository') or 'https://crates.io/crates/' + name}\n")
            ids = set().union(*(license_ids(by_key[k]["license"]) for k in missing))
            if "MIT" in ids:
                o.write(f"\n{rule}\nMIT License (for the crates above that declare MIT)\n\n{MIT}\n")
            if "Zlib" in ids:
                o.write(f"\n{rule}\nzlib License (for the crates above that declare Zlib)\n\n{ZLIB}\n")
            if "Apache-2.0" in ids:
                o.write(f"\n{rule}\nApache License 2.0 (for the crates above that declare Apache-2.0):\n"
                        "the full text is included earlier in this file.\n")
    print(f"third-party: crates={len(used)} notices={len(texts)} stated={len(missing)}")
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    sys.exit(main(sys.argv[1]))
