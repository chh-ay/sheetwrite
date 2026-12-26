"""Shrinks a story file with one process for each try: python3 shrink.py BINARY STORY 'text that must appear'"""
import os
import subprocess
import sys

binary, story, wanted = sys.argv[1:4]
lines = [line for line in open(story).read().split("\n") if line]
part = story + ".try"


def fails(some):
    open(part, "w").write("\n".join(some))
    ran = subprocess.run(
        [binary, "--nocapture", "--test-threads=1", "challenge_replay"],
        env={**os.environ, "CH_REPLAY": part},
        capture_output=True,
        text=True,
        errors="replace",
        timeout=120,
    )
    return wanted in ran.stdout + ran.stderr


if not fails(lines):
    sys.exit("the whole story doesn't show it")
smaller = True
while smaller:
    smaller = False
    index = len(lines) - 1
    while index >= 0:
        fewer = lines[:index] + lines[index + 1 :]
        if fails(fewer):
            lines, smaller = fewer, True
        index -= 1
    # An edit with several parts loses one at a time.
    for index, line in enumerate(lines):
        if not line.startswith("E ["):
            continue
        import json

        edits = json.loads(line[2:])
        at = len(edits) - 1
        while at >= 0 and len(edits) > 1:
            fewer = edits[:at] + edits[at + 1 :]
            tried = lines[:index] + ["E " + json.dumps(fewer, separators=(",", ":"))] + lines[index + 1 :]
            if fails(tried):
                edits, lines, smaller = fewer, tried, True
            at -= 1
open(story + ".small", "w").write("\n".join(lines))
print("\n".join(line[:900] for line in lines))
