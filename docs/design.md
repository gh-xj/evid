# evid: the design, second version

One picture: a folder of files that never change, each named by its own bytes, and a list of who brought what.
All else is worked out when somebody asks. `format.md` says what lies on the disk, `help.txt` what a user
reads, `not-done.md` what was left out and the way that remains. This page says how the five commands answer;
what `format.md` says already is not said again.

## 1. Answers
- Standard output carries what was asked for; standard error what else is worth knowing. `add` prints one
  citation for each thing on standard output and nothing else, so `CITE=$(evid add ...)` works. `ls`, `search`
  and `check` begin standard output with one sentence that is the whole answer: it names the store (and the
  place), so that it survives `| head -1` and a lost standard error. That of `search` and `check` begins with
  `yes`, `no` or `could not look`.
- Exit: 0 yes; 1 no (nothing found, something does not hold, words not in it); 2 not understood, and nothing
  was done; 3 could not look, or could not store; so too if what was stored was printed by a command that
  failed, because it may be no answer.
- What was missed is named, with why, and spoils only an answer that it could have changed: one hit is a
  `yes`, one citation that does not hold is a `no`; but `no` to a search and `yes` to a check need all of it,
  else 3. A picture, a sound, a film, a thing in a format that nothing here reads has no words: it is looked
  at by its name and notes, counted, and spoils nothing. Nor does a part of a letter, or a packed string, that
  nothing here reads spoil a search, for almost every mailbox has one: its first sentence counts them. A check
  that does not find its words there could not look. One that should have words and gives none (a PDF under a
  password) was missed. So was a text that is not UTF-8 and does not say rightly what it is, or that is broken
  in places, as a log with two bytes for a letter to which somebody added a line with one: it is read by a
  guess (UTF-8 with what is broken in it, GB18030 or windows-1252), so that what is found in it is there, and
  what is not found may be. A file, an original or notes, whose bytes are not on this computer (a sync service
  holds them) is never opened: missed.
- `--json` prints the same answer as one object: `answer`, `exit`, `evid` (the build), `store`, `say` (the
  sentences), `missed` (`what`, `why`), and `things`, all of them where a sentence names only some; of a check
  also `doubtful`, how many things or citations are in doubt (not with `--every`, which reads none). Of an
  original: the keys of its note, and of the store's own knowledge `cite`, `doubts` (a list), `bytes` (of `ls`
  only if it is not simply there), `lies` (the path where its bytes are, if that is another), `wrong` with the
  reason if it was called a mistake, `newer` with the citation of the newest version if this is not it,
  `version` (its number among those of the name asked for), `tried` with the citation of a later try that
  failed, `exit` if the command that printed it failed, `errors` with the citation of what it wrote as errors,
  `strange` (what a newer evid wrote of it), `note` (`none`). Of a citation in a text: `at` (`FILE:LINE`),
  `cite`, `bytes`, `means` (the path where its bytes lie), `words`, `places` (how many times they stand
  there), `why`, `text` (with `--text`), `quotes` (each quote with its own `words`, `places`, `why` and
  `text`; those of the citation are the worst of them), and what is worth knowing of the original; `cite` is
  `null` for a text without any, for one that is not whole or an example (`path`), for what only names a place
  or a file of evid's own (`place`), and for a web address that nothing stored came from (`from`). Of a place
  `lies` is where a link leads. (The recipe for a gate stands in the [README](../README.md).) Order is by
  path, then line; of `search` newest first. From the first release on, commands, flags, keys and these words
  are only ever added, and none changes its meaning.
  - `bytes`: `good` `moved` `damaged` `lost` `taken out` `not here yet` `never stored` `a mistake` (a name
    under which nothing else came) `could not look`; and for what is no original `cut short` (a `.~evid-…`),
    `not evid's`; of a line of the notes `damaged`, and of a view (its `file`) whose words were changed; of a
    path in a list of hashes (its `file`, and the `list` that names it) `damaged` or `lost`.
  - `words`: `there` `nearly` `absent` `none given` `could not look`. A citation has one of each: that it
    opens and that its words stand in it are two questions.
- `--dry-run` goes with whatever stores: it says what would happen, reads the files, runs no command, writes
  nothing; the citation that it would get it prints behind `would be`, on standard error.
- A sentence that contains a command ends with it. It runs as printed from any folder (full paths, quoted),
  writes over nothing and takes nothing away. What is not understood gets the form that works, the build of
  this program, and that what you read may be for another one; exit 2: an unknown word, flag or form of a
  value; a flag given twice (but `--quote`); an empty value or word, as a variable gives that is not set; a
  value that is itself a flag (behind `=` it is taken); an argument that is not text; and whatever would else
  be dropped without a word.
- Nothing is printed of a content but by `cat`, by the lines that `search` found, by `add` (its first words,
  or what stands around those of `--quote`) and by `check --text`: without `--text` a check says only that
  this shows more. Of an address, what follows `?` or `#` is shown only by `ls` of the thing itself; the words
  of a command only by `ls`, elsewhere its program alone.
- What holds of several things is said once, with how many.

## 2. The store, PLACE and WHAT
- The store is the nearest `.evid` in the folder where you really stand (links followed) or above it, short of
  the home folder. If something of that name is there that cannot be looked into, that is said (3), and
  nothing higher up is taken. If there is none it is `~/.evid`, which stays on this computer: `add` says so
  each time, and that `mkdir .evid`, at the top of the project, gives it its own; but not where `.git` is a
  file (a work tree or a submodule), because git throws such a folder away whole: there it says to name the
  store of the main one. evid makes no store but `~/.evid`: one that is named and not there could not be
  looked into (3).
- PLACE is a path of folders below the store: `T-12`, `bank/2031`; or one in another store, `~/.evid/bank`,
  `/mnt/big/.evid/film`. Without `--in` it is `inbox`. A new place is made, and that is said. One that would
  not lie on the disk as typed (`shop:T-22`, `tax 2031`, a dot in front), and the path of an original, are not
  understood (2), with the one that is there and the same but for hyphens, blanks and underscores, or else the
  nearest that would; nor is one on whose way there is a link, with the path where that leads, but for one to
  a place on another disk (section 7). One that differs from a place that is there only in capitals or in the
  form of an accent is taken for that one, and that is said. Places that are alike are named: the same but for
  hyphens, blanks and underscores, or but for what stands in front (`108`, `garden/108`), or with the same
  number (`T-40`, `task-40`); so they are, the closest first, with how much is in each, where no such place is
  found; and `ls 108` names `garden/108` too. A search in a place that is not there could not look (3).
- WHAT is a citation, with or without `#` and words; 16 digits, of a thing or of a line; a place; `.evid`, the
  whole; or a name as it was given, `T-12/fee-table.html` or `fee-table.html` alone: its newest version. A
  name that was given just so goes before one that differs in capitals, in width, or as the disk writes it
  (`a b.txt`, `a_b.txt`), also if all that came by it was a mistake or printed by a command that failed. Two
  names may have the same bytes, and so one original: each has its own versions, and every answer speaks of
  the name that was asked for. A name that begins with 16 digits itself, as that of a card does
  (`1234567890123456 receipt.pdf`), is meant if more than a line and words stands behind them and no original
  has them. If it fits two things, evid names them and does nothing (2). Where a name leads nowhere, the
  nearest names are given (1), and what came by that name but by mistake, and the other stores that have it. A
  place, or a path, of which a line tells is known, though nothing lies there any more.
- What somebody moved or renamed by hand is one thing: it is listed, counted, searched and read where it lies
  now, and the old path leads to it. An old version that was put aside stays an old one; the name in a place
  that was renamed leads to what came to the new one since. A folder of the store that was renamed or copied
  has its notes in it, and tells its own story: its own versions, and its own mistakes, whatever comes under
  the old name. A folder within one has none, nor has a single file: they tell what is known of the original.
  One that lost its digits is known by its bytes alone: it stays in the list of its old place, which names the
  file where it lies now. A damaged line of the notes that has no whole twin could change any answer on what
  is newest: `ls`, `cat`, and `check --every` name it as missed.
- `add` cites by `.evid/...` what went to the nearest store, however that was named, by `~/.evid/...` what
  went home, and by the whole path all else.

## 3. add
- **Things.** Files. Folders: each file in them, folders in them as folders in PLACE; nothing in a `.evid` or
  a `.git`; links to files are followed, links to folders and whatever is no plain file are named and not
  stored. `-`: standard input, once; if nothing came, that is stored, and evid ends with 3: what writes into
  it may have failed. After `--`: a command, run once, here, without a shell; its standard output is the
  thing; its standard error, if any, a second one with `-STDERR` in the name; if it does not end with 0, the
  first has `-EXIT1` or `-SIGNAL9`, and evid ends with 3 (what has no name is called just `EXIT1`, `STDERR`).
  An `--in` that stands only behind the `--` was meant for evid: nothing is run (2). A failed one is no
  version of its name, and is told wherever that name is asked for. Handed over again from where it lies, it
  stays one, in any place and by any name: the notes of its store tell. Files given before the `--` are stored
  too and stand in its note under `with`: the script, and what it read. A file that is named as an original
  is, with its own digits, gets the name before them; one that is called by them alone, as a picture in some
  archives, keeps them as its name.
- `--name` gives the name of the one thing handed over, for a file too (when its own name should not show);
  with several it is not understood. Where a command or `-` is among them it is the name of that one, and the
  files keep theirs; the errors of a command take it with `-STDERR`. Without a name (a command, standard
  input) the original is its digits alone, and has no versions.
- **It prints** the citation, with the words of `--quote` when they are in it. Then, on standard error, only
  what holds: the store, if it is `~/.evid`; its size and the first words that a reader sees; the size of the
  version before, when that came and from which folder; that the file is a day older than now, by its own date
  (read then? `--when` says so); that this is *not* the newest version, with which one is and what would make
  it so (`--when`), or that bytes which had a newer version are the newest again, with the command that calls
  this an old copy; already here since that day; that what came again unchanged, by its own date too, counts
  as of then (read there now? `--when` says so: a job that looks each day has to); of a table or JSON lines,
  how many lines were not in the version before; the same bytes lie also there; the last five other things
  with the same `--from`, and whether their bytes differ (`ls` of a thing says it too); new place, and places
  that are alike; every sentence in which the quoted words stand; the doubts of section 6; that nothing says
  where it is from; that what keeps git out was gone and is back. Of an empty thing it never says that it is
  here already or lies elsewhere too. For more than one thing: how many, how big together, how many new, how
  many already here, how many of what was meant were not stored, and why; and of up to twenty, size and first
  words of each.
- `--quote`: if the words are not in it, the thing is stored, the citation is printed without them, the
  nearest passage is shown, and the exit is 1. It may be given again and again. Of several things handed over
  at once it is enough that one has the words, and in the notes they stand with those that have them; but what
  a command prints, or what comes on standard input, has to have them itself, whatever stands in files that
  came along.
- `--when` takes a day, or a day and a time, with or without a zone, as it was told; or `now`, written down as
  the time that it is. A time that lies ahead is not understood (2), before a byte is read.
- **Order:** understand all of it; see that the store can be written; then read or run; originals first, then
  notes; then the disk is told to keep them; then the citation is printed. A cut at any moment leaves whole
  originals, at worst without a note, and handing the same over again completes it.
- **What exists only once** (standard input, the output of a command) is written beside its place like all
  else. If that breaks off (full, away, read-only), what had come and what still comes is stored in `~/.evid`
  under the same place, with its note; that citation is printed, and the exit is 3. If neither can be written,
  nothing is read or run (3); if both break off, the answer says where the piece lies. If the disk went away
  with what had come, there are two pieces, and the answer says where each lies (3).
- A file whose size or date changed while it was read is not stored (3). Bytes that are not on this computer
  (a placeholder of a sync service) are not fetched (3). If the name is taken by a damaged file, evid says so,
  names it, and does not store there (3): under another `--name` the good bytes are stored, and every citation
  of them holds again. What exists only once goes to `~/.evid` then, as if the disk had failed.
- A `.~evid-...` that was cut short in a store, handed over by its path, is moved to its name instead of
  copied: the only file that evid ever takes away, and only once its bytes lie whole under a name (what is
  called so elsewhere is somebody's own, and is copied). That says `-CUT`, and like what a failed command
  printed it is no version and no look: nobody knows whether it is whole. While another evid is at work in
  that store (it holds a lock on the folder `.evid`), nothing there is called cut short, and nothing taken
  (3).
- `add WHAT... --wrong "WHY"`: a citation or a name: all that came as that so far was a mistake, but not what
  came by another name that has the same file, nor a copy in another folder; a place: all that lies below it;
  the 16 digits of a line, as `ls` of the thing prints them: that line alone, also a line `wrong`, which takes
  the mistake back. It needs the line, not the file, and takes nothing with it but `--dry-run`. The answer
  says what changed (which version is the newest now) and ends with the command that takes it back. A WHAT of
  which no line speaks, or a mistake noted already, is said (1).

## 4. ls, cat, search
- `ls`: how many places and things; then the places: things, size, last look, last new thing, how many are
  marked wrong, in doubt, without a `by`. `ls PLACE`: every original below it, newest of a name first and its
  older versions under it, each with citation, time, size, and where it came from, or every command that
  printed it, in quotes where a shell needs them (`commands`); of what came through a pipe, how it begins;
  what is gone or was printed by a command that failed stands there too, and says so; what is wrong is
  only counted. `ls` of a thing: every hand-over with its digits: when it came, the time it tells, its file's
  own date, by whom, from where, what was said of it, and what was called a mistake, by whom and why; and
  where else its bytes lie, also in the other stores that can be meant here.
- `cat` compares the bytes with the digits first; if they differ, and no other original in the store has the
  right ones, it gives out none (1). On standard error: when it came, from where, by whom; which version it
  is, of how many; a later one of its name, also one that failed, is wrong or is not here; that it moved, and
  what lies at the cited name now; the mistakes, with why; its doubts. A name that only failed commands
  printed has no version: evid names the last of these, and gives out nothing (1). For bytes that were taken
  out: the day and the reason of the `wrong` line (to take something out: `--wrong` first, then delete the
  file). `#88` gives that line of the file, and says of how many; `#120-134` those lines, as for one letter in
  a mailbox; what else stands behind a `#` is not understood (2). `--text` is what a reader sees. To a screen
  it writes no more than 1 MB and nothing that is not text, but says where the file lies, its size, and
  `> FILE`. A file into which all of the original went, and nothing else, gets its date: stored again, it is
  an old copy and not a new version.
- `search` looks at lines: a row of a table or of JSON lines, a message, a paragraph of a page. It finds those
  that have all the words, at least one of them in the line itself, the others there or in the name of the
  thing or its notes; and a thing that has them all in its name and notes alone. Words in quotes are one
  phrase, also over line ends: then the `#` names its lines from the first to the last. Capitals, width and
  accents do not matter; a word or a number does not match inside a longer one, but Chinese needs no blanks. A
  comma parts two numbers in a table (`.csv`, if its rows agree on their commas more than on `;` or tabs; not
  `.tsv`) and in a list of JSON, but not between quotation marks; and where the digits between more than one
  are not grouped as those of a number are. Of several versions it takes the newest, of a place that was asked
  the newest there, and with `--when` also the newest of those that came then; `--in T-12/fee-table.html`
  looks into every version of that name, each with its time. For each line: the citation with its `#`, the
  line (at most 2,000 characters round the words; what was cut is marked, and `cat` of the citation gives
  all), when, from whom. A letter in a mailbox is a line here, and so are an event in a calendar, one of
  several address cards, and a row of a table whose cell goes over lines: the `#` names the lines from its
  first to its last. Newest first, by the time that the line tells, else that of the thing. Without words it
  lists what fits the conditions: the lines that tell a time or a sender, and how many others there are beside
  them; a thing without any such line as a whole.
- `--from` and `--when` go by the notes, and by the sender and the time that a message tells: in a mail `From`
  and `Date`; in a JSON line `from`, `sender`, `author` or `name`, and `time`, `date`, `timestamp`,
  `created_at` or `at`; no other line tells one, as of a log. Asked for both, the notes answer with one and
  the same hand-over; if that is not the last, the line tells of it too. DAY alone is that day, `09:15` on a
  day that minute, each as it is written there: a day is the same day on every computer. With a zone behind it
  a time is that moment everywhere.
- Its first sentence: how many lines in how many things; of which store and place, from which day to which
  day; the words as they were understood; how many older versions and how many mistakes were passed over; how
  many things could not be read, and how many parts of them nobody here reads (attachments of letters, packed
  strings). The bytes are compared on the way: a line of a file that is not what it was is not shown, and the
  file is named as missed. With `--in` also how many outside it have the words. Then the lines, newest first;
  of more than 20 only so many, and it says so: of each folder of the store in turn the newest that is left,
  and within a folder again in turns, down to the thing. So what comes in every hour does not hide what came
  once. `--json` gives all.
- Nothing found? It goes on by itself, one condition less each time: older versions, inside longer words, in
  the data of a page (its scripts, the values of its tags), another time (the nearest first), another sender,
  another place, the path from which a thing came; and if all that finds nothing, some of the words (Chinese
  in pairs). Of each the five best are shown, equally good ones in the same turns, marked with what was
  loosened, and the exit stays 1. A `no` names a word of the newest thing in reach that the same pass did
  find, `--when` and `--from` left out, which it says; if it found none, or if DAY lies after the last look
  into the place, or if nothing ever came from WHOM, it could not look (3).

## 5. check
- **Of the store or a place** (no TEXT; with nothing in it, there is nothing to check, 3): every original is
  read again and compared, the notes of a place are compared with their twins (the next `add` writes back what
  one of them lacks). `no` is for what a line promises and is not so: damaged, lost. Its first sentence also
  counts what was called a mistake or taken out. After a `yes` it still names what is not here yet, moved, cut
  short (last written when, how big, and the command that stores it), not named yet by an evid that is at
  work, somebody else's, in doubt, damaged in the notes, a line that is ahead of now, or a name whose last try
  failed. What lies on a disk that is away is counted as not seen (3), and is never lost.
- **`--every 31d`,** always with `--in PLACE`: is it in time? `no` (1) if the last look into PLACE or below it
  is older, or if there never was one; with `1d/7d` also if nothing new came in seven days. A look is a line
  `came` that counts, at its time, but not one that tells of a failed command, or of a standard input in which
  nothing came: `job | evid add -` hears no more than that of a job that failed; something new is one with
  digits that were not in the place before, but not if it is empty, nor what a command wrote as errors. It
  lists the folders below PLACE with their last look, the oldest first, so that a silent one shows: one that
  must not be silent gets a check of its own. A name that was tried since it was last got is a `no` too (what
  a command wrote as errors is no try of its own). The limit is asked with, and stands nowhere in the store:
  the host's list of jobs holds it.
- **Of texts** (files, or folders with all in them but `.git` and `.evid`; each file once, however many of the
  paths lead to it; in UTF-8, or in UTF-16 if its first two bytes say so; what is no plain file is named as
  not read, with what it is): a string with `.evid/` in it is taken for a citation, a line of a diff
  (`+.evid/…`) too; so are 16 digits that stand alone, if an original here has them. One that is not whole was
  missed (3), and is named with its line: a line or words stand behind it; or no folder there is called so,
  and some of the digits are in it (eight or more, a number and a letter among them) or it ends as the name of
  a file does (`fee.txt`). What only names a place, or a file of evid's own, be it with a line of it, is no
  citation: it is listed apart, and spoils nothing. The path of a view means its original, and no line of it.
  The first sentence names what was read and of which store, and counts: files; citations; how many open; how
  many hold their words; how many have none; how many have a doubt (called a mistake since, printed by a
  command that failed, gone from the newest version); and how many are not whole. Then a line for each that
  does not hold, `FILE:LINE`, what and why. `--text` also prints the text: for absent words the passage of the
  original that is nearest, for words that hold the whole sentence and in how many places they stand. Then
  what is worth knowing of the others: which have no words behind them (more than 20 are only counted); moved;
  wrong; a newer version, and whether the words, or the cited line, still stand in it (if a reader sees the
  same in both, that is said instead); printed by a command that failed; its doubts. Then the texts without a
  citation, by name, and how many files are no text; and the web addresses in the texts that nothing stored
  came from, all of them: one that only begins like a stored one is another page.
- A text, or a folder, without any citation: `could not look: nothing to check` (3). An argument that is no
  file, and in which a citation stands, is a text itself, `the command line`; `-` is one from standard input.
- **Words** are compared in full with what a reader sees, worked out from the original there and then, not
  from a view: a run of blanks and line ends counts as one blank, and beside a Chinese letter or mark as none
  (a wrapped line, `第 3 条` and `第3条`), though a number ends there; a word or a number does not match inside a
  longer one: `0` not in `10`, `0.5`, `-0`, `0%`, `1,000`, `1’000`, `10_000`, `1/0`, `5–0`; `3` not in `3万`,
  `$5` not in `-$5`, `Mu` not in `Müller`, however that is written, nor an address at their end that goes on,
  as `…/terms` does in `…/terms-old` (but Thai, Lao, Burmese and Khmer set no blanks between words). Nor do
  they hold where a hyphen, `_`, `+`, `#` or `'t` makes them a part of more, which a search does find:
  `refundable` in `non-refundable`, `admin` in `not_admin`, `BBB` in `BBB+`, `can` in `can't`. Where a hyphen
  touches one word only, as in `BBB-`, in `pre- and post-sale`, or in `non-` with `refundable` below it,
  nobody can tell whether that word, or the one behind it, is whole: could not look; and they hold with what
  stands on the other side of the hyphen. The word that it parts holds as a whole, with the hyphen and
  without. A line that ends behind any dash or a slash (`1990–` above `1995`) has no blank there, in the
  original or in the quote; but nobody reads on over the end of a cell, a row, an item, a field of a letter's
  head or a paragraph. Each such place is read as the quote has it; but a search does not put together what a
  line end parts. All else must be equal. Of a thing without words they are `could not look`, never `absent`;
  so are words not found in what was read by a guess, or in a letter or in JSON with a part that nothing here
  reads (an attached PDF, a packed string that is not read; a picture is none). A letter in several forms is
  read in each: which one a reader saw nobody knows, and one may say what the others leave out. Where two
  parts of a page touch, such as two links, or a word and its price, nobody can tell whether a reader sees a
  blank between them: each such place, too, is read as the quote has it. A number and the raised one of its
  footnote are two. Of a PDF the lines stand twice, by its columns and as they lie on the page. In words from
  YAML `''` is `'` too, and in a text of JSON `\u5e74` is the letter and `\n` a line end; a packed string (§7)
  counts in full, and what it holds stands behind its line. Lines of a page are read after all that stands
  before them, which may hide them. Found only without regard to capitals, width or the form of quotation
  marks: `nearly`, exit 1. Behind a `#` they must stand in those lines; a line that the thing does not have is
  a `no`. Quotation marks that never close before an empty line, the end of the string they stand in, or
  10,000 bytes: could not look. So too where a letter touches the straight mark that seems to close the words,
  and more follow before the next citation: in `"all "gold"cards"`, and often in Chinese, it may be one of
  them. `“…”`, or `\"` for those in the words, says it clearly.
- Several quotes may stand behind a citation, as `"…", "…"` or `“…”“…”` ([format.md](format.md) says how);
  marks in them that open and close (`"the "red" lamp"`) are a part of the words, and what begins each line of
  a quotation, a table or a comment, also of one behind code, is not. Each is compared, and one that is not
  there is a `no`, by its words, and with how to part from them what the writer says. In a list of citations
  the next one is no quote, also if it is only digits that are known here. A text says the same by itself, in
  a string of JSON, and in a cell of a table that writes each mark twice: an object or a list of JSON in any
  text, and a table by its name, are read as their format has it, and each string or cell is a text by itself.
  All else is read as it stands: whether it looks like a string, as in code, nobody can tell for sure.
- Words that a reader does not see, but that an HTML page has in one of its scripts or in one value of a tag,
  are `there` with a doubt that says so: many a page has its text only there, for a script to show. One word
  alone proves nothing in them. Behind a `#` only what a reader sees in those lines counts.
- An original that is what `shasum -a 256` prints speaks of bytes held elsewhere: each path in it is looked
  at, through links as by whoever made it, and said to be the same there, changed, gone (its folder is there,
  and it is not), or could not look. In a list that came as a file, or through a pipe, a path that begins with
  no `/` is looked for from the folder where that file lay, or evid ran (if that was in a store, from where
  the notes there say that it came, and so on; what was called a mistake there is asked only if nothing else
  tells); if nothing is there, nobody can say whether that is the right folder (3), nor if no note tells of
  the list. If the same list came from several folders, it speaks of each that is still there, and the answer
  names them. Here too the digits decide and the path only leads: if an original of the store has those digits
  and those bytes, as of a folder that was stored with the list of its hashes, they are there, whatever became
  of the path. A check of the list says where; one of the store counts the files listed by hash, and names
  those that are not there. A list that was called a mistake promises nothing.

## 6. What is said, and never decided
- Doubts, worked out each time: it is empty; words that it should have are absent; the words relied on stand
  in the command itself; a stream or an output ends at a multiple of 4,096 bytes (cut?); another version has a
  time on the same day, and only the day is known; the same bytes are wrong elsewhere in this store, or were
  printed there by a command that failed. They are said when it is stored, listed, given out or cited, and
  counted in every total. They stop no storing and change no `yes` to `no`. Words quoted later that do stand
  in it answer the doubt; a second look that brings the same proves nothing.
- evid shows sizes and first words, and judges neither. It concludes nothing from a name, and never says that
  a content is clean, right or complete.

## 7. Where things lie
- **Two computers, one synced folder:** each adds to its own notes; the name of an original follows from its
  bytes; there is no counter, nothing that waits for another, and no file that is for good and that two of
  them write. A notes file that the sync service doubled is read like the others, and by its four digits is
  still of its computer. One that got lost is written anew from its twin, above the next line that is added.
- **On this computer only:** `~/.evid`. **On a big disk:** a store there, cited by its full path; or the bytes
  stay where they are, and what `shasum` prints of them is stored.
- **A place that moves to a big disk** goes into a store there, and a link takes its place:
  `mv .evid/film /mnt/big/.evid/`, `ln -s /mnt/big/.evid/film .evid/film`. A citation says which one it is,
  and where that lies is a detail: all commands go on as before, and so do the old citations. While the disk
  is away, what lies there could not be looked at (3), nor whether somebody looked in time; nothing is made in
  its stead, and other places go on. What is not where it lay may have been moved there: nothing is `lost`
  until the disk is back. Only a link right in the store to a place right in another is followed, as that
  place has its own notes; any other is not evid's. git, `rg` and `find` do not follow one (`rg -L` does), so
  `ls` and `check` name each. A clone or a second computer without that disk could not look. The lines that
  came through a link lack their twin in the store of the disk until something is added there.
- evid renames, moves and removes no folder and no file but its own `.~evid-...`, so what somebody puts beside
  the originals (a mark, a rule of access) stays.
- **git:** nothing in it adds, commits or stashes what lies in a store, and `git clean -fdx` takes only
  `.gitignore` and `.ignore` (then `git add -A` stops until the next `evid add` puts them back). What does
  take all of it is `git clean -ffdx`, and `git worktree remove` of a work tree that has a store of its own.
- **A clone** has no store: a citation in it is answered with "could not look: no .evid above this text".
- **A view of the words** (`.text-4`) is made by `add`, and by any command that wants one where it is missing,
  for HTML, mail, calendars, JSON with escapes or packed strings, what is not UTF-8 and says what it is, and,
  through `pdftotext` or `textutil` if they are there, for PDF (its rows once more at the end), RTF and Word.
  What is no text shows in its first 8 KB: every fourth byte there is a zero, or some are and the rest is no
  UTF-8. A few zeros in a log do no harm. Before each letter of a mailbox stands `[lines 120-134]`, the lines
  of the original that it is. A view serves `rg` and `search` only. In JSON a search looks into the view
  first, and reads the original only if the words can stand in it: that one without them was damaged, `check`
  finds out. `check` of a store or a place works the words out once more and names a view that has others, but
  not one that `pdftotext` or `textutil` made: their next version may read the same page in another way. Views
  that an older evid made (`.text-3`) are read no more, and `check` names their folder.
- **A calendar, or address cards** (the first line is `BEGIN:VCALENDAR` or `BEGIN:VCARD`): a line that was
  folded is whole, and `\,` is `,`. Each of several events or cards stands behind `[lines 12-30]`, as a letter
  does.
- **What hangs on a letter** is read like a file of its name, whatever the letter calls its kind, if it is
  text in UTF-8, in UTF-16 or in what it says itself: a table, a page, JSON, another letter. Where the empty
  line was lost between the head of a letter and its text, this begins with the first line that is no field;
  one that is none above a field, as notes above a letter are, is shown with the text; and what is called a
  letter and has no head is all text, as is a letter below notes and an empty line, with a word that what is
  packed in it is not read. All else is named `[attached: NAME, not read]`: a PDF, a text that is not UTF-8
  and does not say so, one that is locked (PGP); a picture, a sound or a film `no text`.
- **Held in memory** are of the notes the lines that a question is about, and of a text a part of about 1 MB
  for each processor. What must be held whole (a long line, a letter, a page) waits until all processors
  together hold no more than 64 MB of such; what is bigger goes alone. Beside 60,000 originals of 18 GB a
  command about one small thing takes 50 MB, a search 300, a check of all 700 (measured). A question that
  leads to more holds more: `ls` of one thing out of a hundred thousand that are all from one source 190; and
  mistakes and lines with keys of a newer evid are always held, a hundred thousand of them in 130 to 200.
- **A packed string** of JSON is all base64 (with `+/` or with `-_`, perhaps behind `data:…;base64,` or broken
  by `\n`) or all hex, whatever escapes its signs are written with, as short as it can be, and holds a text, a
  list of properties (`bplist00`) or more than 64 bytes: shorter other bytes are a hash, a key or an id. Its
  line stays one line, and behind it stands `[unpacked: WORDS]`: a letter, a page or JSON in it read as such,
  four deep; of a list its strings; of other bytes their runs of text, without the bytes before them that tell
  their length. Where less than a third is text, or it is no UTF-8, or lies deeper, it is
  `[packed, N bytes: RUNS, not read]`; a picture or a sound adds nothing, and what has three small letters in
  five signs, but no text in it, is a path or a name. Of a packing that was read, and of a picture, the view,
  a search and `cat --text` show 40 signs if it has more than 64 bytes, then `[...]`: a search finds what it
  holds, and only `check` compares its own signs to the end.
- **JSON** is what a name says that ends in `.json`, `.jsonl`, `.ndjson` or `.har`, and what begins with `{"`,
  `[{`, `["` or `[[`; else a text whose first lines are each a whole list or string, but for a `.csv`.

## 8. Known, and left so
- A stored "nothing found" has the words that were searched for. The next search finds that finding, and its
  line shows that it is one.
- The first `look.txt` in a place counts once as something new there, because its bytes are.
- Words behind a citation are seen in text, Markdown, comments, and strings of JSON. Behind an HTML tag
  (`</code> "..."`) they are not, and the check says "no words stand behind it".
- Of two quotes behind a citation between which there is nothing but a line end, the second is not compared:
  it may begin the writer's next sentence. A comma at the end of the line says that it belongs there.
- A line that begins with `#` is a heading in one text, and in another a comment that goes on below. So a word
  at its end that ends in a hyphen is in doubt, as in any line.
- What a page hides from the eye (`hidden`, `display: none`) is read like the rest: only its styles could
  tell.
- One comma between digits in plain text (`3,50`) makes one number of them, also in a list of two.
- A blank between the digits of a number (`5 000`) parts them: whether a table has two numbers there or one
  nobody can tell. So `5` is found in it, and with `total 5` around the sentence shows what follows.
- A clock that was ahead by less than a day, and was set right: what this computer adds later counts as newer
  all the same, because its lines stand below. What another computer adds in that time does not.
- Stopped with Ctrl-C while a command runs, evid stores nothing of what the command had printed. That lies
  beside its place as `.~evid-...`, and `evid check` names it with the command that stores it.
- Two copies of one store on one computer, both added to, have notes files of the same name: whoever puts one
  over the other loses its lines. The originals stay, and the check names those of which no note tells.
