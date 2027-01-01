"""Protected sheets against a judge of its own. Usage: challenge_locks.py PROGRAM [random count]"""
import base64, hashlib, json, os, random, subprocess, sys, tempfile, time, zipfile

PROGRAM = sys.argv[1]
COUNT = int(sys.argv[2]) if len(sys.argv) > 2 else 400
HERE = tempfile.mkdtemp(prefix="locks-")
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PACK = "http://schemas.openxmlformats.org/package/2006"
number = 0


def xf(locked=None, fmt=0):
    inner = "" if locked is None else f'<protection locked="{locked}"/>'
    return f'<xf numFmtId="{fmt}" fontId="0" fillId="0" borderId="0" xfId="0">{inner}</xf>'


# 0 plain, 1 unlocked, 2 locked in words, 3 text, 4 text unlocked
FORMATS = [xf(), xf(0), xf(1), xf(None, 49), xf(0, 49)]


def book(sheets, formats=FORMATS):
    global number
    number += 1
    path = os.path.join(HERE, f"b{number}.xlsx")
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        kinds = "".join(
            f'<Override PartName="/xl/worksheets/sheet{i+1}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
            for i in range(len(sheets)))
        z.writestr("[Content_Types].xml", f'<Types xmlns="{PACK}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>{kinds}</Types>')
        z.writestr("_rels/.rels", f'<Relationships xmlns="{PACK}/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>')
        listed = "".join(f'<sheet name="{n}" sheetId="{i+1}" r:id="rId{i+1}"/>' for i, (n, _) in enumerate(sheets))
        z.writestr("xl/workbook.xml", f'<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets>{listed}</sheets></workbook>')
        rels = "".join(f'<Relationship Id="rId{i+1}" Type="{REL}/worksheet" Target="worksheets/sheet{i+1}.xml"/>' for i in range(len(sheets)))
        z.writestr("xl/_rels/workbook.xml.rels", f'<Relationships xmlns="{PACK}/relationships">{rels}<Relationship Id="rId99" Type="{REL}/styles" Target="styles.xml"/></Relationships>')
        z.writestr("xl/styles.xml", f'<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0"/></cellStyleXfs><cellXfs count="{len(formats)}">{"".join(formats)}</cellXfs></styleSheet>')
        for i, (_, inside) in enumerate(sheets):
            z.writestr(f"xl/worksheets/sheet{i+1}.xml", f'<worksheet xmlns="{MAIN}">{inside}</worksheet>')
    return path


def edit(path, edits, *more, password=None, save=True):
    place = os.path.join(HERE, "edits.json")
    with open(place, "w") as f:
        json.dump(edits, f)
    out = os.path.join(HERE, "out.xlsx")
    if os.path.exists(out):
        os.remove(out)
    command = [PROGRAM, "edit", path, "--edits", place, "--json", *more]
    if password is not None:
        where = os.path.join(HERE, "password.txt")
        with open(where, "wb") as f:
            f.write(password.encode() + b"\n")
        command += ["--password-file", where]
    if save:
        command += ["--output", out]
    ran = subprocess.run(command, capture_output=True, text=True, timeout=300)
    try:
        report = json.loads(ran.stdout)
    except ValueError:
        return ran.returncode, [ran.stderr[:300]], None
    problems = report.get("problems", [])
    saved = None
    if os.path.exists(out):
        with zipfile.ZipFile(out) as z:
            saved = [z.read(n).decode() for n in sorted(z.namelist()) if "worksheets/sheet" in n and n.endswith(".xml")]
    return ran.returncode, [p["code"] + ": " + p["message"] for p in problems], saved


def write(target, value=5):
    return {"action": "writeCells", "target": target, "values": value}


def one(name, *args, **more):
    code, problems, saved = edit(*args, **more)
    print(f"{name}: exit {code} {problems[:2]}", flush=True)
    return saved


# ---- passwords, with hashlib as the judge
def salted(password, salt, rounds):
    h = hashlib.sha512(salt + password.encode("utf-16-le")).digest()
    for i in range(rounds):
        h = hashlib.sha512(h + i.to_bytes(4, "little")).digest()
    return h


def old(password):
    def turn(v):
        return ((v << 1) | (v >> 14)) & 0x7FFF
    h = 0
    data = password.encode("cp1252")
    for b in reversed(data):
        h = turn(h) ^ b
    return turn(h) ^ len(data) ^ 0xCE4B


def passwords():
    rng = random.Random(7)
    wrong = tried = 0
    texts = ["test", "", " ", "a b", "pässwörd", "\u20ac5", "日本語", "😀x", "x" * 255, "tab\t", "end ", "ends\r"]
    for text in texts:
        for rounds in (0, 1, 1000):
            salt = rng.randbytes(rng.choice([1, 8, 16, 32]))
            b64 = lambda b: base64.b64encode(b).decode()
            attributes = f'algorithmName="SHA-512" hashValue="{b64(salted(text, salt, rounds))}" saltValue="{b64(salt)}" spinCount="{rounds}"'
            path = book([("Data", f'<sheetData/><sheetProtection {attributes} sheet="1"/>')])
            for typed, right in ((text, True), (text + "!", False), (text.upper() + "?", False)):
                tried += 1
                code, problems, _ = edit(path, [write("Data!A1")], "--unlock", "Data", password=typed)
                if (code == 0) != right:
                    wrong += 1
                    print("  PASSWORD", repr(text), rounds, repr(typed), code, problems)
    for text in ["test", "a", "pässwörd", "0123456789", "\u20ac5", "fifteen letters"]:
        path = book([("Data", f'<sheetData/><sheetProtection password="{old(text):04X}" sheet="1"/>')])
        for typed, right in ((text, True), (text + "!", False)):
            tried += 1
            code, problems, _ = edit(path, [write("Data!A1")], "--unlock", "Data", password=typed)
            if (code == 0) != right:
                wrong += 1
                print("  OLD PASSWORD", repr(text), repr(typed), code, problems)
    print(f"passwords: {tried} tried, {wrong} wrong", flush=True)


# ---- random locks
LETTERS = "ABCDEFGH"


def story(seed):
    rng = random.Random(seed)
    formats = list(FORMATS)
    if rng.random() < 0.2:
        formats[0] = xf(0)
    if rng.random() < 0.3:
        formats[3] = xf(1, 49)
    locked = ['locked="0"' not in f for f in formats]
    sheets, models = [], []
    for name in ("Data", "Other"):
        runs, column = [], {}
        at = 1
        while at <= 8 and rng.random() < 0.7:
            last = min(8 if rng.random() < 0.8 else 16384, at + rng.randrange(4))
            style = rng.randrange(5)
            runs.append(f'<col min="{at}" max="{last}" width="9" style="{style}"/>')
            column.update({c: style for c in range(at, last + 1)})
            at = last + 1 + rng.randrange(2)
        cells, rows = {}, []
        for r in sorted(rng.sample(range(1, 12), rng.randrange(1, 7))):
            text = ""
            for c in sorted(rng.sample(range(1, 9), rng.randrange(1, 6))):
                style = rng.randrange(5)
                cells[(r, c)] = style
                mark = f' s="{style}"' if style or rng.random() < 0.5 else ""
                value = rng.choice(["", "<v>3</v>", "<f>1+1</f><v>2</v>"])
                text += f'<c r="{LETTERS[c-1]}{r}"{mark}>{value}</c>'
            rows.append(f'<row r="{r}">{text}</row>')
        protected = rng.random() < 0.75
        inside = (f"<cols>{''.join(runs)}</cols>" if runs else "") + f"<sheetData>{''.join(rows)}</sheetData>"
        inside += '<sheetProtection sheet="1"/>' if protected else ""
        sheets.append((name, inside))
        models.append((name, protected, column, cells))

    def is_closed(model, r, c):
        _, protected, column, cells = model
        style = cells.get((r, c), column.get(c, 0))
        return protected and locked[style]

    def area(model):
        r, c = rng.randrange(1, 16), rng.randrange(1, 9)
        h, w = rng.choice([(1, 1), (1, 1), (2, 1), (1, 2), (3, 2)])
        w = min(w, 9 - c)
        text = f"{LETTERS[c-1]}{r}" + ("" if (h, w) == (1, 1) else f":{LETTERS[c+w-2]}{r+h-1}")
        return f"{model[0]}!{text}", [(r + i, c + j) for i in range(h) for j in range(w)]

    edits, closed = [], False
    for _ in range(rng.choice([1, 1, 2, 3])):
        model = rng.choice(models)
        target, hit = area(model)
        kind = rng.randrange(6)
        if kind == 0:
            edits.append({"action": "clearCells", "target": target})
        elif kind == 1:
            edits.append({"action": "enterText", "target": target, "text": "0012"})
        elif kind == 2:
            source, _ = area(rng.choice(models))
            source = source.split(":")[0]
            edits.append({"action": "copyCells", "source": source, "target": target, "parts": ["content"]})
        elif kind == 3:
            # A whole column: every cell of it counts, also the blank ones.
            c = rng.randrange(1, 9)
            target = f"{model[0]}!{LETTERS[c-1]}:{LETTERS[c-1]}"
            hit = [(r, c) for r in range(1, 20)]
            edits.append({"action": "clearCells", "target": target})
        else:
            edits.append(write(target))
        closed |= any(is_closed(model, r, c) for r, c in hit)
    return book(sheets, formats), edits, closed, sheets


def stories():
    bad = {}
    opened = refused = 0
    for seed in range(COUNT):
        path, edits, closed, sheets = story(seed)
        code, problems, saved = edit(path, edits)
        is_refused = any(p.startswith("protected-sheet") for p in problems)
        opened += code == 0
        refused += code != 0
        if (code == 0 and closed) or is_refused != closed or code not in (0, 4):
            kind = "OPENED" if code == 0 else "CLOSED" if not closed else "OTHER"
            bad.setdefault(kind, []).append(seed)
            if len(bad[kind]) <= 4:
                print("  ", kind, seed, json.dumps(edits), problems[:2], [s for _, s in sheets])
        if code == 0 and saved:
            for (_, before), after in zip(sheets, saved):
                if ("<sheetProtection" in before) != ("<sheetProtection" in after):
                    print("   PROTECTION LOST", seed)
        os.remove(path)
    print(f"stories: {COUNT}, {opened} saved, {refused} refused, different:", {k: len(v) for k, v in bad.items()}, flush=True)


def aimed():
    lock = '<sheetProtection sheet="1"/>'
    cell = '<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>'
    far = '<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576" s="1"/></row></sheetData>'
    print("-- a far formatted blank cell on a protected sheet, edit on ANOTHER sheet")
    path = book([("Data", cell), ("Far", far + lock)])
    one("writeCells Data!A1", path, [write("Data!A1")])
    one("the same with --unlock Far", path, [write("Data!A1")], "--unlock", "Far")
    one("write Far!A1", path, [write("Far!A1")])

    print("-- a row for text, no protection: what is saved for a typed 0012?")
    row = '<sheetData><row r="1" s="3" customFormat="1"><c r="A1"><v>1</v></c></row></sheetData>'
    for where in ("B1", "A1"):
        saved = one(f"enterText {where}", book([("Data", row)]), [{"action": "enterText", "target": f"Data!{where}", "text": "0012"}])
        print("   ", saved and saved[0].split("<sheetData>")[1][:260])
    print("-- the same in a column for text")
    column = '<cols><col min="1" max="3" width="9" style="3"/></cols><sheetData/>'
    saved = one("enterText B1", book([("Data", column)]), [{"action": "enterText", "target": "Data!B1", "text": "0012"}])
    print("   ", saved and saved[0].split("<sheetData>")[1][:260])

    print("-- old password 0000 and an empty one")
    for attribute in ('password="0000"', 'password=""', 'password="0"'):
        path = book([("Data", cell + f'<sheetProtection sheet="1" {attribute}/>')])
        one(f"{attribute} --unlock, none given", path, [write("Data!A1")], "--unlock", "Data")
        one(f"{attribute} --unlock, empty given", path, [write("Data!A1")], "--unlock", "Data", password="")

    print("-- two sheets, two passwords; the same sheet twice; not protected; not there")
    two = [(n, cell + f'<sheetProtection sheet="1" password="{old(p):04X}"/>') for n, p in (("One", "first"), ("Two", "second"))]
    path = book(two)
    one("both with the first's password", path, [write("One!A1"), write("Two!A1")], "--unlock", "One", "--unlock", "Two", password="first")
    one("one twice", path, [write("One!A1")], "--unlock", "One", "--unlock", "one", password="first")
    one("not protected", book([("Data", cell)]), [write("Data!A1")], "--unlock", "Data")
    one("not there", book([("Data", cell)]), [write("Data!A1")], "--unlock", "Nope")

    print("-- row 1 with the plain format in words, on a protected sheet with an unlocked cell")
    row = '<sheetData><row r="5" s="0" customFormat="1"><c r="A5"><v>1</v></c></row><row r="6"><c r="A6" s="1"/></row></sheetData>'
    one("write A6", book([("Data", row + lock)]), [write("Data!A6")])

    print("-- a merge: its first cell unlocked, the others locked")
    merge = '<sheetData><row r="1"><c r="A1" s="1"/><c r="B1" s="0"/></row></sheetData>' + lock + '<mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells>'
    one("write A1", book([("Data", merge)]), [write("Data!A1")])
    one("write B1", book([("Data", merge)]), [write("Data!B1")])

    print("-- growth: many runs of all columns on one sheet")
    for count in (2000, 4000, 8000):
        runs = "".join(f'<col min="1" max="16384" width="9" style="{i % 2 + 1}"/>' for i in range(count))
        path = book([("Data", f"<cols>{runs}</cols>{cell}")])
        start = time.time()
        code, problems, _ = edit(path, [write("Data!A1")])
        print(f"{count} runs: {time.time() - start:.2f} s, exit {code} {problems[:1]}", flush=True)


aimed()
passwords()
stories()
