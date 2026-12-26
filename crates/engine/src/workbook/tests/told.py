"""Prints the shrunk stories of a log compactly: python3 told.py LOG [most]"""
import json
import re
import sys

lines = open(sys.argv[1], errors="replace").read().splitlines()
most = int(sys.argv[2]) if len(sys.argv) > 2 else 99
inside, count = False, 0
for line in lines:
    if line.startswith("== "):
        count += 1
        inside = count <= most
        if inside:
            print("\n" + line)
        continue
    if line.startswith("## ") or line.startswith("!!"):
        inside = inside and line.startswith("!!")
        continue
    if not inside:
        continue
    found = re.match(r'\s+Edit\((".*")\)$', line)
    if not found:
        print("  ", line.strip()[:420])
        continue
    print("   edit")
    for edit in json.loads(json.loads(found[1])):
        values = edit.get("values")
        if values:
            value = values[0][0]
            print("     ", edit["target"], value["formula"] if isinstance(value, dict) else value)
        else:
            print("     ", " ".join(str(part) for part in edit.values()))
