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

def read(*parts):
    return Path(*parts).read_bytes()
def sha(data):
    return hashlib.sha256(data).hexdigest()
def stamp(text):
    return datetime.fromisoformat(text.replace("Z", "+00:00"))

def digits(path):  # in the name of an original, or None
    m = DIGITS.search(os.path.basename(path))
    return m and m.group(1)

def scan(store):
    """Every file below the store: path -> original, notes, view, laid, cut or other."""
    found = {}
    for folder, dirs, names in os.walk(store):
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

def judge(good, found):
    """For each path the lines that tell of it: [line, whether it counts there, its time]."""
    lies = lambda path: found.get(path) == "original"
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
        gone = [p for p in alike(path) if not lies(p)]
        copies = [p for p in alike(path) if os.path.basename(p) == os.path.basename(path)]
        lines = {}
        for n, is_good, own in (line for p in gone or copies for line in at[p]):
            new = [n, is_good and counts(n, None, path), own]
            old = lines.get(n["id"], new)
            lines[n["id"]] = max(old, new, key=lambda line: line[1:])
        if lines:
            passed[path] = list(lines.values())
    at.update(passed)
    for path in (p for p in at if not lies(p)):  # moved: a mistake if it is one wherever it lies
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

def said(text, begin, end):
    """The words in quotation marks right behind the citation that stands there, or None."""
    line = text[text.rfind("\n", 0, begin) + 1:begin]
    lead = re.match(r"[ \t>#*+\-/;%|]*", line).group().strip()  # of a quotation, of a comment
    own = lambda rest: re.sub(rf"^[ \t]*{re.escape(lead)}", "", rest) if lead else rest
    closed = " \t\r`*_)]>）】》"
    rest = text[end:].lstrip(closed)
    if rest.startswith("\n"):
        rest = own(rest[1:]).lstrip(closed)
    if rest.startswith('\\"'):  # in a string of JSON or YAML
        inner = re.match(r'((?:[^"\\]|\\\\\\"|\\[^"])*?)\\"', rest[2:])
        if not inner or re.search(r"\n\s*\n", inner[1]):
            return None
        try:
            return json.loads('"' + re.sub(r"\s*\n\s*", " ", inner[1]) + '"').replace('\\"', '"')
        except ValueError:
            return inner[1]
    if rest[:1] not in PAIRS:
        return None
    first, last, out, inner = rest[0], PAIRS[rest[0]], "", 0
    for number, line in enumerate(rest[1:].split("\n")):
        line = own(line) if number else line
        if number and not line.strip():
            return None  # the paragraph ends, and they never closed
        out += "\n" if number else ""
        for sign in re.findall(r'\\"|.', line, re.S):
            if sign == last and not inner:
                return out
            inner += (first != last) * ((sign == first) - (sign == last))
            out += '"' if sign == '\\"' else sign
    return None

def cites(name):
    file = os.path.realpath(os.path.expanduser(name))
    text = read(file).decode("utf-8", "replace")
    out = []
    for m in CITE.finditer(text):
        path = (m["q"] or m["b"]).replace("'\\''", "'")
        before, _, below = path.partition(".evid/")
        if not before.endswith("/"):  # no part of the path, as the mark in `_.evid/...`
            path = ".evid/" + below
        wanted, end, lines, words, holds = digits(path), m.end(), None, None, None
        hashed = re.compile(r"#(\d+)(?:-(\d+))?").match(text, end)
        if hashed:
            end, lines = hashed.end(), [int(hashed[1]), int(hashed[2] or hashed[1])]
        closer = PAIRS.get(text[m.start() - 1:m.start()])
        closer = '\\"' if text[:m.start()].endswith('\\"') else closer
        if closer and text.startswith(closer, end):
            end += len(closer)  # the quotation marks were around the path, they do not open words
        words = plain(said(text, m.start(), end) or "") or None
        example = wanted == "0" * 16
        means, store = (None, None) if example else resolve(path, os.path.dirname(file), wanted)
        body = seen(store, scan(store), means) if means and words is not None else None
        if body is not None:
            if lines:
                body = "\n".join(body.split("\n")[max(lines[0] - 1, 0):lines[1]])
            holds = any(is_whole(w, plain(body)) for w in (words, words.replace("''", "'")))
        out.append({"line": text.count("\n", 0, m.start()) + 1, "cite": path, "means": means,
                    "store": store, "lines": lines, "words": words, "holds": holds})
    return out

def main(store, me, now, *texts):
    store, now = os.path.expanduser(store), stamp(now)
    found = scan(store)
    good, damaged = notes(store, found)
    at = judge(good, found)
    lost = gone(store, found, at, me, now)
    versions, tried, soon, rank = {}, {}, now + timedelta(days=1), {}
    told = [(n, path, t) for path, lines in at.items() for n, is_good, t in lines
            if is_good and "name" in n]
    told.sort(key=lambda one: (one[2] <= soon, one[2], one[0]["at_"], one[0]["id"]))
    for number, (n, path, _) in enumerate(told):
        key = os.path.dirname(path) + "/" + n["name"]
        into = tried if n.get("exit", 0) != 0 else versions
        into[key] = [p for p in into.get(key, []) if p != path] + [path]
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
        "gone": lost, "unknown": sorted(unknown), "cites": {t: cites(t) for t in texts},
    }, sort_keys=True, indent=1, ensure_ascii=False))

if __name__ == "__main__":
    main(*sys.argv[1:])
