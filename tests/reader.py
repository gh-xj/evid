#!/usr/bin/env python3
"""Read a .evid store as the page format.md tells it. Usage: reader.py STORE ME NOW [TEXT ...]"""
import hashlib, html, json, os, re, sys
from datetime import datetime, timedelta
from pathlib import Path

DIGITS = re.compile(r"(?:^|\.)([0-9a-f]{16})(?:\.[A-Za-z0-9]{1,10})?$")
KEYS = set("id kind at evid by file sha256 size name path dated from when quote ran exit errors "
           "with line why".split())
LAID = re.compile(r"\.gitignore|\.ignore|[^/]+/\.git/(HEAD|config|objects/keep|refs/keep)")
END = r"(?<=[./])[0-9a-f]{16}(?:\.[A-Za-z0-9]{1,10})?(?![A-Za-z0-9])"  # where a name ends
BARE = r"""[^\s'"`()<>\[\]“”「」]*"""
QUOTED = r"(?:[^'\n]|'\\'')*"  # as in a shell
CITE = re.compile(rf"'(?P<q>{QUOTED}\.evid/[^'\n]*?{END})'|(?P<b>{BARE}?\.evid/{BARE}{END})")
PAIRS = {'"': '"', "“": "”", "「": "」"}
# what may part one quote from the next
BETWEEN = re.compile(r"(?=[ \t\r]*(?:[,;:/…、，；：]|\.{3}))(?:[ \t\r,;:/…、，；：]|\.{3})+")
# no word begins there
NO_WORD = re.compile(r"(?!\.{3})\.*(?:[\s\",;:!?)\]}>|，。、；：！？）】》」”]|$)")
JSON = json.JSONDecoder(parse_constant=int)  # which refuses `NaN`: that is none

def read(*parts):
    return Path(*parts).read_bytes()
def sha(data):
    return hashlib.sha256(data).hexdigest()
def stamp(text):
    return datetime.fromisoformat(text.replace("Z", "+00:00"))

def digits(path):  # in the name of an original, or None
    m = DIGITS.search(os.path.basename(path))
    return m and m.group(1)

def linked(store):
    """Places right below the store that are links to one right below another `.evid`."""
    out = []
    for name in os.listdir(store) if os.path.isdir(store) else []:
        full = os.path.join(store, name)
        if os.path.islink(full) and not name.startswith("."):
            to, place = os.path.split(os.path.normpath(os.path.join(store, os.readlink(full))))
            if (os.path.basename(to) == ".evid" and not place.startswith(".") and os.path.realpath(to) != os.path.realpath(store)
                    and (os.path.isdir(full) or not os.path.exists(full))):
                out.append(name)
    return out

def away(store):
    return {name for name in linked(store) if not os.path.isdir(os.path.join(store, name))}

def scan(store):
    """Every file below the store: path -> original, notes, view, laid, cut or other."""
    found, links = {}, linked(store)
    roots = [store] + [os.path.join(store, name) for name in links]  # walk does not follow links
    for folder, dirs, names in (step for root in roots for step in os.walk(root)):
        if folder == store:
            names = [n for n in names if n not in links]
            dirs[:] = [d for d in dirs if d not in links]
        for name in names + [d for d in dirs if os.path.islink(os.path.join(folder, d))]:
            full = os.path.join(folder, name)
            rel = os.path.relpath(full, store)
            top, *below = rel.split("/")
            if os.path.islink(full) or not os.path.isfile(full):
                found[rel] = "other"
            elif name.startswith(".~evid-"):
                found[rel] = "cut"
            elif below and digits(name) and not any(p.startswith(".") for p in [top] + below):
                found[rel] = "original"
            elif re.fullmatch(r"notes\..*@.*\.jsonl", name):
                found[rel] = "notes"
            elif below and re.fullmatch(r"\..*\d", top):
                found[rel] = "view"
            else:
                found[rel] = "laid" if LAID.fullmatch(rel) else "other"
    return found

def moment(text, zone):
    """A day, or a day and a time -> the last millisecond of what it tells; None if unreadable."""
    m = re.fullmatch(r"([\d-]{10})(?:[T ](\d\d:\d\d)(:\d\d)?(\.\d+)?)?(Z|[+-]\d\d:\d\d)?",
                     str(text))
    if not m:
        return None
    day, minute, second, fraction, z = m.groups()
    clock = minute + (second or ":59") if minute else "23:59:59"
    ms = (fraction[1:] + "00")[:3] if fraction else "999"
    try:
        t = stamp(f"{day}T{clock}.{ms}{z or ''}")
        return t if z else t.replace(tzinfo=zone)
    except ValueError:
        return None

def notes(store, found):
    """Good lines by id, and where damaged lines stand that have no good twin."""
    good, bad = {}, []
    for rel in sorted(r for r, k in found.items() if k == "notes"):
        pc = re.search(r"-([0-9a-f]{4})(?![0-9A-Za-z])[^/]*$", rel)
        here, once = [], set()
        for number, raw in enumerate(read(store, rel).split(b"\n"), 1):
            if not raw.strip():
                continue
            try:
                note = json.loads(raw.decode("utf-8"))
                code, at = sha(raw[25:raw.rfind(b"}") + 1])[:16], stamp(note["at"])
                if note["id"] != code or not at.tzinfo or not isinstance(note["kind"], str):
                    raise ValueError("not a note")
                note["at_"] = at
            except (ValueError, KeyError, TypeError, AttributeError):
                bad.append((raw, f"{rel}:{number}"))
                continue
            note = good.setdefault(note["id"], note)
            note.setdefault("by_", set()).add(pc and pc.group(1))
            if not rel.startswith("."):  # a folder that was renamed brings its notes along
                note.setdefault("in_", set()).add(os.path.dirname(rel))
            if note["id"] not in once:  # found twice in a file: the upper one
                here.append(note)
                once.add(note["id"])
        low = None  # the earliest `at` below the line in this file
        for note in reversed(here):
            note.setdefault("lows", []).append(low)
            low = min(low or note["at_"], note["at_"])
    for note in good.values():
        lows = note.pop("lows")
        if all(low and low < note["at_"] for low in lows):
            note["cap"] = max(lows)
    twin = lambda raw: any(raw.startswith(b'{"id":"%s"' % i.encode()) for i in good)
    return good, sorted(at for raw, at in bad if not twin(raw))

def judge(good, found, far=frozenset()):
    """For each path the lines that tell of it: [line, whether it counts there, its time]."""
    lies = lambda path: found.get(path) == "original"
    is_away = lambda path: path.split("/")[0] in far  # not known to be gone
    def told(n):
        """What it tells in each folder where it stands: folder -> path."""
        file = n["file"] if isinstance(n.get("file"), str) else ""
        named, _, rest = file.partition("/")
        return {f: file if f == named else f + "/" + rest for f in n.get("in_") or {named}}
    wrongs = [(w, *at) for w in good.values() if w["kind"] == "wrong" for at in told(w).items()]
    done = {}
    def names(wrong, n, folder, path):
        w, beside, to = wrong
        if "line" in w:
            return w["line"] == n["id"] and beside == folder
        hit = path.startswith(to) if to.endswith("/") else path == to
        return hit and n["kind"] == "came" and n["at_"] <= w["at_"]
    def counts(n, folder, path):
        key = (n["id"], folder, path)
        if key not in done:
            done[key] = True  # guards against a ring
            done[key] = not any(names(w, n, folder, path) and counts(*w)
                                for w in wrongs if w[0] is not n)
        return done[key]
    at, latest = {}, {}
    for n in sorted(good.values(), key=lambda n: (n["at_"], n["id"])):
        if n["kind"] != "came" or not isinstance(n.get("file"), str):
            continue
        file, folders = n["file"], told(n)
        there = {p: counts(n, f, p) for f, p in folders.items() if p == file or lies(p)}
        if file not in there and not lies(file):  # the old path of what is in a renamed folder
            there[file] = any(there.values()) if there else counts(n, None, file)
        t = min(moment(n.get("when"), n["at_"].tzinfo) or n["at_"], n["at_"])
        t = min(t, n["cap"] - timedelta(milliseconds=1)) if "cap" in n else t
        for path, is_good in there.items():
            own = t
            if is_good and "dated" in n:
                key = (path, n.get("name"), stamp(n["dated"]))
                own = t if "when" in n else latest.get(key, t)  # an old copy
                latest[key] = max(own, latest.get(key, own))
            at.setdefault(path, []).append([n, is_good, own])
    alike = lambda path: [p for p in at if digits(p) == digits(path)]
    passed = {}
    for path in (r for r, k in found.items() if k == "original" and r not in at):
        gone = [p for p in alike(path) if not lies(p) and not is_away(p)]
        copies = [p for p in alike(path) if os.path.basename(p) == os.path.basename(path)]
        lines = {}
        for n, is_good, own in (line for p in gone or copies for line in at[p]):
            new = [n, is_good and counts(n, None, path), own]
            old = lines.get(n["id"], new)
            lines[n["id"]] = max(old, new, key=lambda line: line[1:])
        if lines:
            passed[path] = list(lines.values())
    at.update(passed)
    for path in (p for p in at if not lies(p) and not is_away(p)):  # moved: a mistake if it is one wherever it lies
        now = [line for p in alike(path) if lies(p) for line in at[p]]
        for line in at[path]:
            line[1] = line[1] and any([is_good for n, is_good, _ in now if n is line[0]] or [True])
    return at

def gone(store, found, at, me, now):
    out = {}
    for path in sorted(at):
        if os.path.lexists(os.path.join(store, path)):
            continue
        told = {(n.get("size"), n.get("sha256")) for n, _, _ in at[path]}
        same = []
        for r, k in found.items():
            full = os.path.join(store, r)
            if k in ("original", "other") and os.path.isfile(full):
                if (os.path.getsize(full), sha(read(full))) in told:
                    same.append(r)
        live = [n for n, is_good, _ in at[path] if is_good]
        new = all(me not in n["by_"] and n["at_"] >= now - timedelta(days=3) for n in live)
        rest = "taken out" if not live else "not here yet" if new else "lost"
        out[path] = "moved to " + min(same) if same else rest
    return out

def seen(store, found, rel):
    """The text of an original as a reader sees it, or None if that cannot be told."""
    view = re.compile(r"\.(?:[^/]*\D)?(\d+)/" + re.escape(rel + ".txt"))
    views = [(int(m[1]), r) for r, k in found.items() if k == "view" and (m := view.fullmatch(r))]
    data = read(store, max(views)[1] if views else rel)
    if b"\0" in data or data.startswith(b"%PDF"):
        return None
    text = data.decode("utf-8", "replace")
    if not views and rel.lower().endswith((".html", ".htm")):
        text = html.unescape(re.sub(r"(?is)<(script|style)\b.*?</\1>|<!--.*?-->|<[^>]*>", "", text))
    return text

def data(store, rel):
    """What a page holds as data, unseen: its scripts and the values in its tags."""
    if not rel.lower().endswith((".html", ".htm")):
        return []
    text = re.sub(r"(?s)<!--.*?-->", "", read(store, rel).decode("utf-8", "replace"))
    out = re.findall(r"(?is)<script\b[^>]*>(.*?)</script>", text)
    for tag in re.findall(r"""<[A-Za-z](?:[^<>"']|"[^"]*"|'[^']*')*>""", text):
        out += [a or b for a, b in re.findall(r"""=\s*(?:"([^"]*)"|'([^']*)')""", tag)]
    return [html.unescape(piece) for piece in out]

def holds(store, wanted):
    """Every file of a store with these digits, by its name or by its bytes; originals first."""
    found = scan(store)
    named = [r for r, k in found.items() if k == "original" and digits(r) == wanted]
    came = [n["file"] for n in notes(store, found)[0].values() if n["kind"] == "came"]
    if any(digits(file) == wanted for file in came):  # one that lost its name
        named += [r for r, k in found.items() if k == "other" and os.path.isfile(os.path.join(store, r))
                  and sha(read(store, r)).startswith(wanted)]
    return named, any(digits(file) == wanted for file in came)

CHINESE = "\u3040-\u30ff\u3400-\u9fff"
MARKS = "\u3001-\u303f\uff01-\uffef"

def plain(text):
    """Blanks in a row are one; beside a Chinese letter or mark, none."""
    text = re.sub(r"\s+", " ", text).strip()
    return re.sub(f"(?<=[{CHINESE}{MARKS}]) | (?=[{CHINESE}{MARKS}])", "", text)

def is_whole(words, text):
    """Whether words stand there that are no part of a longer word or number."""
    letter, part = f"[^\\W_{CHINESE}]", re.escape(words)
    before = f"(?<!{letter})" if re.match(letter, words) else ""
    behind = f"(?!{letter})" if re.search(letter + "$", words) else ""
    return any(not (re.match(r"\d", words) and re.search(r"\d[.,/:]$|-$", text[:m.start()])
                    or re.search(r"\d$", words) and re.match(r"[.,/:-]\d|%", text[m.end():]))
               for m in re.finditer(before + part + behind, text))

def resolve(path, folder, wanted):  # -> (path below its store, the store), or (None, None)
    if path.startswith(".evid/"):
        rest, own = path[6:], Path(os.path.expanduser("~/.evid")).resolve()
        above = [d / ".evid" for d in [Path(folder), *Path(folder).parents]]
        stores = [str(s) for s in above if s.is_dir() and s.resolve() != own]
    else:
        full = os.path.join(folder, os.path.expanduser(path))
        cut = full.rfind("/.evid/") + 6
        stores, rest = [full[:cut]], full[cut + 1:]
    for store in stores:
        same, is_known = holds(store, wanted)
        for r in sorted(same, key=lambda r: (r != os.path.normpath(rest), r)):  # the path leads
            if sha(read(store, r)).startswith(wanted):
                return r, os.path.realpath(store)
        if same or is_known:
            break  # the nearest store that has the digits, and holds other bytes now
    return None, None

def quoted(rest, own, nests=True):
    """The words whose opening mark begins `rest`, and what follows them; None if they never close."""
    if rest.startswith('\\"'):  # in a string, as JSON writes it
        inner = re.match(r'((?:[^"\\]|\\\\\\"|\\[^"])*?)\\"', rest[2:])
        if not inner or re.search(r"\n\s*\n", inner[1]):
            return None
        after = rest[2 + inner.end():]
        try:
            words = json.loads('"' + re.sub(r"\s*\n\s*", " ", inner[1]) + '"')
        except ValueError:
            return inner[1], after
        return words.replace('\\"', '"'), after
    first, last, out, inner = rest[0], PAIRS[rest[0]], "", 0
    lines = rest[1:].split("\n")
    for number, line in enumerate(lines):
        line = own(line) if number else line
        if number and not line.strip():
            break  # the paragraph ends, and they never closed
        out += "\n" if number else ""
        for m in re.finditer(r'\\"|.', line, re.S):
            sign, behind = m[0], line[m.end():]
            begins = sign == first and (first != last or nests and not NO_WORD.match(behind) and
                                        re.search(r"(?:^|[\s(\[{<=/:–—-])$", out))
            if sign == last and not inner and not begins:
                own_marks = first == last and re.fullmatch('"([^"]+)"', out)  # each is there twice
                return own_marks[1] if own_marks else out, "\n".join([behind, *lines[number + 1:]])
            inner += 1 if begins else -1 if sign == last else 0
            out += '"' if sign == '\\"' else sign
    return quoted(rest, own, False) if nests and first == last else None

def leads(text, at):
    """What stands before every line there, each as a pattern: of a quotation, of a comment."""
    begin = text.rfind("\n", 0, at) + 1
    line, above = text[begin:at].lstrip(" \t"), text[:begin].split("\n")[:-1]
    while above and above[-1].lstrip().startswith("*"):
        above.pop()
    first = line if line.startswith("/*") else above[-1].lstrip() if above else ""
    out = []
    if first.startswith("/*") and re.match(r"/?\*", line):  # else a `*` begins an item of a list
        line, out = re.sub(r"^/?\**", "", line), [r"\*"]
    for mark, blank in re.findall(r"(>|\||#+|//+|;+|%+|--+|\+\++|[-+*/])([ \t]*)",
                                  re.match(r"[ \t>|#*+\-/;%]*", line).group()):
        if mark in ">|" or mark.startswith("//") or mark in "-+" and not blank:
            out.append(re.escape(mark))
        elif mark not in "-+*/":  # one that begins an item stands before no other line
            out.append(re.escape(mark) + (r"(?!\S)" if blank else ""))
    return out

def is_open(line, behind, kind):
    """Whether a quotation mark of this kind is open at the end of a line that goes on so."""
    if len(kind) > 1:
        return line.count(kind) % 2
    out = False
    for m in re.finditer(r'(?<!\\)"', line):
        before, rest = line[:m.start()], line[m.end():].lstrip('"') or behind
        last = "" if before.endswith('":') else before[-1:]  # it opens the value of a key
        is_end = last.isnumeric() or last and NO_WORD.match(rest) and (
            last.isalpha() or last in ",;:.!?)]}>|，。、；：！？）】》」”")
        out = not out and not is_end  # one behind a word opens none, as in `12" pipe`
    return out

def inner(text, is_table):
    """The texts that stand in a text and are read by themselves: where each begins and ends, and
    what it says. That is a cell of a table, in marks, and a string in an object or a list of JSON."""
    out, at = [], 0
    if is_table:
        cells = re.finditer(r'(?:^|(?<=[\n,;\t])) *"((?:[^"]|"")*)"(?= *(?:[,;\t\r\n]|$))', text)
        out += [(*m.span(1), m[1].replace('""', '"'), True) for m in cells]
    while m := re.compile(r"[\[{]").search(text, at):
        at = m.end()
        try:
            at = JSON.raw_decode(text, m.start())[1]
        except ValueError:
            continue
        strings = re.compile(r'"(?:[^"\\]|\\.)*"').finditer(text, m.start(), at)
        out += [(s.start() + 1, s.end() - 1, json.loads(s[0]), False) for s in strings]
    return out

def said(text, begin, end, is_alone):
    """The words in quotation marks behind the citation that stands there, each quote by itself."""
    marks = leads(text, begin)
    head = text[text.rfind("\n", 0, begin) + 1:begin]
    near = head.lstrip(" \t")
    if '"' in near or "\\n" in near:  # in a string a line begins behind its mark, or behind `\n`
        first = re.split(r'\\n|"', near)[-1]
        marks += leads(first, len(first))
    closer = '\\"' if head.endswith('\\"') else {**PAIRS, "'": "'"}.get(head[-1:])
    around = closer if closer and text.startswith(closer, end) else ""
    end += len(around)  # these marks were around the path, they do not open words
    colon = "" if is_alone or around else ":："
    def own(rest):
        for mark in marks:
            rest = re.sub(rf"^[ \t]*{mark}", "", rest)
        return rest
    def below(rest):  # nothing, if the next item of a list begins
        line = own(rest[1:]) if rest.startswith("\n") else rest
        if re.match(r'\\n(?!\s*")', rest):  # the end of a line in a string
            line = own(rest[2:])
        return "" if line != rest and re.match(r"[ \t]*\*[ \t]", line) else line
    past = lambda rest: rest.lstrip(" \t\r`*_)]>）】》" + colon)  # what may stand before words
    rest = past(text[end:])
    gap = text[end:len(text) - len(rest)]
    kind = '\\"' if rest.startswith('\\"') else '"'
    if rest.startswith(kind):
        bare = rest[2:] if len(kind) > 1 else rest.lstrip('"')
        opened = re.search("[:：]", gap) and is_open(head, text[begin:], kind)
        if opened and not bare[:1].isalnum() and not bare.startswith("..."):
            return []  # it closes what was opened before
        if not gap[-1:].isspace() and (NO_WORD.match(bare) or bare.startswith("\\n")):
            return []
    rest = past(below(rest))
    mark, out = '\\"' if rest.startswith('\\"') else rest[:1], []
    while mark in PAIRS or mark == '\\"':
        if CITE.match(rest.lstrip('\\"“「')):  # marks around a path hold no words: the next citation
            break
        one = quoted(rest, own)
        if one is None:
            return []  # one is open: none count
        out += [one[0]] if one[0].strip() else []
        after = one[1]
        rest = after.lstrip(" \t\r")
        if parts := BETWEEN.match(rest):  # a line end only behind a sign
            rest = below(rest[parts.end():]).lstrip(" \t\r")
        is_apart = rest != after or mark in ("“", "「")
        if not rest.startswith(mark) or not is_apart and not rest[len(mark):len(mark) + 1].isalnum():
            break
    return out

def cites(name):
    file = os.path.realpath(os.path.expanduser(name))
    text = read(file).decode("utf-8", "replace")
    return cites_in(text, file, file.lower().endswith((".csv", ".tsv")))

def cites_in(text, file, is_table=False):
    out, texts, past = [], inner(text, is_table), 0
    for m in CITE.finditer(text):
        at = m.start() + m[0].index(".evid/")
        if at < past:
            continue
        path, begin = (m["q"] or m["b"]).replace("'\\''", "'"), m.start()
        before, _, below = path.partition(".evid/")
        if not before.endswith("/"):  # no part of the path, as the mark in `_.evid/...`
            path, begin = ".evid/" + below, at
        wanted, end, lines = digits(path), m.end(), None
        hashed = re.compile(r"#(\d+)(?:-(\d+))?(?![-a-zA-Z0-9]|[,.]\d)").match(text, end)
        odd = re.compile(r"#(?:[-\w]|[,.:](?=\w))+").match(text, end)
        if hashed:
            end, lines = hashed.end(), [int(hashed[1]), int(hashed[2] or hashed[1])]
        elif odd:  # it names no line: as if it were not there
            end = odd.end()
        own = next((one for one in texts if one[0] <= at < one[1]), None)
        if own and own[:2] != (begin, end):  # one that is a mere path stands in marks
            first = text.count("\n", 0, own[0])
            out += [{**cite, "line": first + (cite["line"] if own[3] else 1)}
                    for cite in cites_in(own[2], file)]
            past = own[1]
            continue
        quotes = [{"words": w, "holds": None}
                  for w in map(plain, said(text, begin, end, bool(m["q"]))) if w]
        example = wanted == "0" * 16
        means, store = (None, None) if example else resolve(path, os.path.dirname(file), wanted)
        body = seen(store, scan(store), means) if means and quotes else None
        if body is not None:
            part = body
            if lines:
                part = "\n".join(body.split("\n")[max(lines[0] - 1, 0):lines[1]])
            unseen = data(store, means)
            for q in quotes:
                has = lambda t: any(is_whole(w, plain(t))
                                    for w in (q["words"], q["words"].replace("''", "'")))
                lone = q["words"].isascii() and " " not in q["words"]  # in any script or tag
                in_data = not lines and not lone and any(map(has, unseen))  # in doubt, but there
                q["holds"] = has(part) or in_data
        each = [q["holds"] for q in quotes]
        holds = False if False in each else None if None in each or not each else True
        words = quotes[0]["words"] if quotes else None
        out.append({"line": text.count("\n", 0, m.start()) + 1, "cite": path, "means": means,
                    "store": store, "lines": lines, "words": words, "holds": holds,
                    "quotes": quotes})
    return out

def main(store, me, now, *texts):
    store, now = os.path.expanduser(store), stamp(now)
    found = scan(store)
    good, damaged = notes(store, found)
    far = away(store)
    at = judge(good, found, far)
    lost = gone(store, found, at, me, now)
    hidden = sorted(p for p in lost  # not gone: its place is away; not lost: it may be on that disk
                    if p.split("/")[0] in far or far and lost[p] == "lost")
    for path in hidden:
        del lost[path]
    versions, tried, soon, rank = {}, {}, now + timedelta(days=1), {}
    told = [(n, path, t) for path, lines in at.items() for n, is_good, t in lines
            if is_good and "name" in n]
    told.sort(key=lambda one: (one[2] <= soon, one[2], one[0]["at_"], one[0]["id"]))
    for number, (n, path, _) in enumerate(told):
        key = os.path.dirname(path) + "/" + n["name"]
        into = tried if n.get("exit", 0) != 0 else versions
        into[key] = [p for p in into.get(key, []) if p != path] + [path]
        if into is versions:  # the same file may be what a failed command printed too
            rank[key, path] = number
    for key, paths in versions.items():  # each digits once: at the path where they lie now
        here = {digits(p): p for p in paths if p not in lost}
        versions[key] = [p for p in paths if here.get(digits(p), p) == p]
    leads = {}  # names whose versions are all gone, the last one moved: whose versions are meant
    for key, old in versions.items():
        last = old[-1]
        there = [r for r, k in found.items() if k == "original" and digits(r) == digits(last)]
        if not there or not all(p in lost for p in old):
            continue
        leads[key] = [] if lost[last].startswith("moved") else [key]  # what lies there is damaged
        for r in there:  # of several the page prefers none
            to = os.path.dirname(r) + "/" + os.path.basename(key)
            new = versions.get(to, old)[-1]
            is_newer = digits(new) != digits(last) and rank[to, new] > rank[key, last]
            leads[key].append(to if is_newer else key)
    unknown = {n["kind"] for n in good.values()} - {"came", "wrong"}
    unknown |= {k for n in good.values() for k in n} - KEYS - {"at_", "by_", "in_", "cap"}
    counts = {n["id"] for lines in at.values() for n, is_good, _ in lines if is_good}
    originals = {r: "whole" if sha(read(store, r)).startswith(digits(r)) else "damaged"
                 for r, k in found.items() if k == "original"}
    print(json.dumps({
        "originals": originals, "counts": sorted(counts), "damaged_lines": damaged,
        "others": sorted(r for r, k in found.items() if k == "other"),
        "cut": sorted(r for r, k in found.items() if k == "cut"),
        "versions": versions, "leads": leads, "tried": {k: sorted(v) for k, v in tried.items()},
        "gone": lost, "away": hidden, "unknown": sorted(unknown), "cites": {t: cites(t) for t in texts},
    }, sort_keys=True, indent=1, ensure_ascii=False))

if __name__ == "__main__":
    main(*sys.argv[1:])
