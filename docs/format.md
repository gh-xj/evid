# evid on disk: all lies in plain files, and this page is enough to make a second reader or writer
A store is a folder named `.evid`. Nothing else marks one, and nothing lists them.

    .evid/
      T-12/                                      a place: what things belong to; it may hold folders
        fee-table.6aaa0d79836759d5.html          an original
        runs/orders-EXIT1.1121cfccd5913f0a.txt   one more: what a command printed that failed
        notes.ana@laptop-3f2a.jsonl              what one computer saw of all that is in T-12
        .git/                                    a repository that no git can read: see the end
      .notes/notes.ana@laptop-3f2a.jsonl         the same lines once more, of all places together
      .text-4/T-12/fee-table.6aaa0d79836759d5.html.txt    a view: the words of that page
      .gitignore (`*`)  .ignore (`!*`, `.git`, `/.notes/`, `.~evid-*`, one a line)   for git, for rg
- **For good:** originals, written once, and notes, which only grow. The owner may move or delete.
- **Made again at any time:** views, all that evid works out itself, in folders that begin with a
  dot and end in a number (the highest counts), gone when their original is; and what keeps git out.
- A place right below `.evid` may be a link to one right below another, on a larger disk: a writer
  locks both. While that is away nothing in it is gone, and nothing at all *lost*. `rg` needs `-L`.
- Another file or link is not evid's, and a check names it. No place or original begins with a dot.

## An original
is a file in a place, named `[stem.]digits[.ext]`. evid gives it mode 0400 (all else 0600, 0700).
- **digits**: the first 16 hex digits, small, of the SHA-256 of its bytes; of several, the last.
- **stem** and **ext** only help the eye. `ext` is what follows the last dot of the given name, if
  that is 1 to 10 of A-Z, a-z, 0-9; `stem` is what stands before, or all, a long one cut in its
  middle to 60 characters (180 bytes). In it, and in the name of a folder, letters with their marks
  and digits of any script stay (as NFC), and `. _ + @ -`; others are `_`, a dot in front too.
- The same bytes under another name or in another place lie there again: each cited path exists.
- What is not the thing itself says so: `-EXIT1`, `-SIGNAL9`, `-STDERR`, `-CUT` (piece), `-RETOLD`.
- Written where it will lie, as `.~evid-…`, it gets its name in one step, never over other bytes,
  and is flushed to the disk with its note before its citation is printed. While evid stores, it has
  a lock on `.evid` itself; without one a `.~evid-…` was cut short: a piece; `evid add` takes it.

## A note
is one line of JSON, added with one write, behind a line end, to `notes.USER@COMPUTER.jsonl` in the
outermost folder of the place, and to the same file in `.notes/`, so that one lost file loses
nothing. The four digits stand for a computer, whatever its name is later; it alone adds to it. A
reader takes each `notes.*@*.jsonl` that is no original; a line found twice is one, the upper one.

    {"id":"bb3bbdc7732c96c6","kind":"came","at":"2031-05-03T18:20:05.113+02:00",
    "evid":"0.1.0+3f9c2ab1","by":"ana","file":"T-12/fee-table.6aaa0d79836759d5.html",
    "sha256":"6aaa0d79836759d5b476063cdbad24e94c39e99991087b8cd3b904c0f492f48d","size":99,
    "name":"fee-table.html","path":"/home/ana/Downloads/fee-table.html",
    "dated":"2031-05-03T18:19:47+02:00","from":"https://example.org/fees","when":"2031-05-03",
    "quote":["The annual fee is waived in year one"]}                         (one line on the disk)
- Each has `id`, `kind`, `at`, `evid` (the exact build), and `by` if the caller said who it is. `id`
  is 16 digits of the SHA-256 of the line from its 26th byte to its last `}`. A line that does not
  fit its id is damaged: say so, and whether a whole one with that id is there. That one counts.
- `came`: a thing was handed over. `file` (its path in the store), `sha256`, `size`, `name` (as
  given, in NFC; of errors with `-STDERR`). Seen: `path` (where it lay, or evid ran), `dated` (the
  file's own date); of a command `ran` (its words), `exit` (of a signal 128 more; of a piece -1),
  `errors` (the `file` of these), `with` (`file`s that came along). Told: `from`, `when` (read there
  then: a day, or a day and a time), `quote` (words relied on). Lists: `ran`, `with`, `quote`.
- `wrong`: what came as `file` up to this `at` was a mistake (all below it, if it ends in `/`); with
  `line`, only the one with that id in its folder; `why`. Name a key or kind that you do not know.

## A citation: the path of an original in a text; behind it perhaps a line, and the words relied on

    .evid/T-12/fee-table.0000000000000000.html "The annual fee is waived in year one"
    .evid/chat/2031-05.0000000000000000.jsonl#88  its line 88; #1-9 those; #2,3, #L3: none, so all
    ~/.evid/bank/statement.0000000000000000.pdf   in the store of this computer's user
    .evid/0000000000000000                        short (22 characters), or to show no name
- A path is a run of letters with their marks, digits and `. _ + @ - ~ /`, or stands in `'…'` as in
  a shell (there `'\''` is `'`). It ends where the name of an original does. What stands before
  `.evid/` is of it only if it ends in `/`, and starts at the folder of the text or one above. Else
  the nearest `.evid` with the digits is meant, where the text really is or above, not `~/.evid`.
- Words stand in `"…"`, `""…""`, `“…”`, `「…」` or `\"…\"` (pairs or `\"` inside), over lines, less
  `>`, `|`, `//`, `# ` or, in `/* */`, `*` before each. Before them blanks, a backtick, `*_)]>）】》`,
  `:：` (not for `"PATH"`), a line end or `\n`, no list item. A mark closes that touches the path and
  no word; or, behind a colon, no letter or digit, if one is open in the line. More in such marks
  touch them (a letter behind) or follow blanks or `,;:/…、，；：`, `...`, a line end; none count if one
  is open at an empty line. They are whole (no `0` in `10`; blanks are one, by Chinese none; `''` is
  `'`) in the lines named, if none are anywhere, in doubt in script or tag (no lone ASCII word).
- Each string in JSON `{}` or `[]` and cell in marks (`.csv`, `.tsv`) is its own text, if no path.
- The digits decide, the path only leads: where nothing lies, or other bytes, any original of that
  store is meant that has them, or where one with a note was *moved*. Sixteen zeros are an example.

## What follows, and is worked out each time
- A line **counts** unless a `wrong` line that counts names it. The **time** of a `came` line is the
  last moment of what `when` tells (that day, minute or second; in the zone of `at` if it has none),
  or else `at`; never later than `at`, nor than a millisecond before the earliest `at` below it in
  its file (of several, where that is latest or none is below). One without `when` is an old copy if
  earlier ones that count have its path, `name`, `dated`: it keeps their latest time. More than a
  day ahead is the oldest, and named. Of equal ones the later `at` wins, then the greater `id`.
- The **versions** of a name are what the counting lines with that `name` in one folder tell of,
  there or gone, each digits once (an `exit` but 0 makes none); the **newest** has the latest time.
  If none lies there any more and the last was moved, a newer one where it lies now is meant.
- **Gone**: a line tells of it, and nothing lies there. The first that fits: *moved*, its bytes lie
  in another file (a mistake, if it is one wherever it lies); *taken out*, no line on it counts;
  *not here yet*, only other computers wrote those that do, in the last three days; *lost*.
- Notes tell of the folder they lie in: if it was renamed or copied, of the same path below it where
  something lies; then the old path, empty, leads there. An original without a line has those of the
  gone ones with its digits, or else those of copies with its name, mistakes too.

## Without evid
    rg WORD .evid                          originals, notes and views; rg needs the path
    find .evid -name '*6aaa0d79836759d5*'  what a citation means, wherever it lies now
    shasum -a 256 FILE                     begins with the digits in its name (Linux: sha256sum)
`.git/` in each folder right below `.evid` has `HEAD` (`ref: refs/heads/none`), `config` (`[core]`,
`repositoryformatversion = 1`; `[extensions]`, `evid-keeps-originals-here = true`), `objects/keep`,
`refs/keep`: git takes nothing in, even by force. `clean -ffdx` and `worktree remove` delete all.
