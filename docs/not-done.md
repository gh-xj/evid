# Not done

What real use has asked of evid and evid does not do, or does only in part: a line for each question of
[exam.jsonl](exam.jsonl), why not, and after `Route:` the way that remains. A question that has neither a
test nor a line here stops a release.

## Expectations stand with the host
evid writes down what was seen. How often a thing should come is a wish, so it is asked with, each time:
`evid check --in PLACE --every 31d`, one line for each place in the host's list of daily jobs, exit 1 as alarm.

- E-121: evid keeps no explanation of a gap that is over. Route: `evid ls` of a name shows every look with its time; the reason is a text of yours, stored in that place.
- E-122: evid does not tell "the origin does not have it" from "we missed it": who looked knows. Route: store what the look showed, `echo "not at the origin on 3 May" | evid add - --in PLACE`; what an origin no longer gives leaves the host's list.
- E-127: a part that fell silent in a place that is in time as a whole is shown with its last look, and makes no `no`: an old year is silent for good reason. Route: a line of the list for each part that must not be silent.
- E-128: evid does not know when a limit was changed, by whom and why. Route: the history of the host's list tells.
- E-129: evid does not call a delivery too small: any limit would be a guess. Route: `add` says how many things came and how big they are together; keep that number, and compare it with the next.
- E-130: "half of it is missing" is not seen, for the same reason. Route: as for E-129; the other ways to fail show as late, as a last try that failed, or as could not look.
- E-133: an answer about one thing does not also name the places that are overdue. Route: the host's list, run daily; `evid ls` shows the last look of every place.
- E-137: there is no overview for the start of the day. Route: the output of that list.
- E-138: evid does not run by itself and tells nobody. Route: the same.
- E-156: evid keeps no rhythm and no contact of an origin. Route: a place and a line of the list for each origin; whom to ask is a text stored there.
- E-193: a check does not end after a given time. Route: `evid check --in` one place after the other, the host keeps when each was done. (69 GB took 12 seconds on eight cores.)

## What a content means
evid reads the words out of a file. What they mean is for whoever asks.

- E-024: that an output is far smaller than a usable answer is not said, as any limit would be a guess. Route: `--quote` with words that a usable answer has; if they are not in it, that is said, and the exit is 1. (That it is empty, or ends at a multiple of 4,096 bytes, is said.)
- E-055: evid does not know which month a file is for. Route: its name, `2031-04.pdf`, or its folder.
- E-062: evid does not know what an owner typed. Route: whoever collects the conversations writes one file for each window, with who and when in each line; `evid search --from` finds it.
- E-063: that a line may have been typed by a relay is not said. Route: the same collector writes it into the line, and a search shows the line.
- E-093: a doubt cannot be put to rest by saying that it was looked at: evid works doubts out anew each time, and they stop nothing. Route: words quoted that do stand in the thing answer it; a judgment is a text stored in the same place.
- E-106: that a sentence stands in the part of a letter that quotes an earlier one is not said. Route: `evid cat WHAT --text` shows it with its `>`.
- E-117: evid does not ask a searcher what was not searched. Route: `echo "none; searched: ...; not searched: ..." | evid add - --in PLACE`.
- E-119: evid does not know what an origin holds. Route: `evid ls PLACE --json` gives the names of what is here, and `comm` compares them with a listing.
- E-123: `evid ls` tells when something was brought, not how new the news in it is. Route: `evid search --in PLACE` lists the lines with the newest first, by the time that each tells.
- E-124: which period a look covers is not said. Route: the time of a look is the moment that was told or seen, never more.
- E-132: lines have no identity of their own: a version is a whole file. Route: `evid search WORDS --in PLACE/NAME` looks into every version of it.
- E-134: evid says nothing of periods, at storing or later. Route: as for E-055.
- E-135: a remark of yours ("the columns are shifted") is not repeated in every count. Route: `--wrong`, if the thing cannot be relied on; else a text beside it.
- E-172: a time in a line that evid cannot read is not reported. Route: a search with `--when` finds the line by the time at which its file came.
- E-215: evid does not ring when a page changes. Route: a job of the host fetches it, stores it, and asks `evid check` whether the words still stand in the newest version.
- E-216: evid does not say that something is claimed by nobody. Route: whoever has the lists compares them.

## Who leans on this
A citation carries the digits of its original, so any search finds it: `rg -uu -g '!.evid' DIGITS FOLDER`.
evid keeps no list of the texts that cite.

- E-060: evid does not answer who cites an original. Route: that search; add `--stats` to see how many files it read.
- E-061: a fact said again without the digits, a value worked out from it, a copy that was sent out: no search for the digits finds these. Route: ask for them by their own words.
- E-064: a name, an address or a shortened hash in a text is not taken for a citation. Route: `rg -e DIGITS -e NAME -e ADDRESS FOLDER`; `evid check` lists the addresses that nothing stored came from.
- E-065: a label (`[a]`) that stands for a citation further down is not followed. Route: search for the digits, then for the label.
- E-068: evid does not know which texts nobody edits any more. Route: name the folders to search in.
- E-070: there is no list for one of several names. Route: the same bytes have the same digits under every name.
- E-074: a note that points at a note is not followed. Route: search for the name of the first note.
- E-077: a line of a text that names a folder of the store is listed apart, and is no citation. Route: `rg 'DIGITS#88'` finds what points at one line.
- E-081: evid does not list the originals that nothing cites. Route: `evid ls PLACE --json` gives their digits; search for each.
- E-082: evid does not find the sentence that repeats a fact without citing it. Route: cite where it is repeated too.
- E-212: evid does not find the old value where a text still has it. Route: `rg 'OLD VALUE'`; and that search for the digits of the original from which it came.

## Moving, and many at once
- E-007: the same bytes in another place or under another name lie there once more. Route: none is needed: a place can be copied, searched and read as a whole, and each cited path exists; for what is too big, see E-197.
- E-021: the piece that a killed storing leaves is not taken away by the next one: evid does not delete what could be the only copy. Route: `evid check` names it, with its size and the command that stores it; its owner may delete it.
- E-030: `--from` and `--when` hold for all that is handed over in one call. Route: one `evid add` for each origin and time.
- E-042: there is no command that copies things out under their old names. Route: `cp`; an original is a plain file.
- E-046: as E-007. Route: as E-007.
- E-051: evid does not say what is new since your last look. Route: keep `evid ls PLACE --json` of that day, and `diff` it with the one of today.
- E-071: a search takes one set of words. Route: one search for each set.
- E-108: there is no list of stores, because such a list goes stale without a word. Route: `find ~ -name .evid -type d -prune -exec evid check --in {} \;`
- E-136: one citation for hundreds of files is not made by itself. Route: `shasum -a 256 "$PWD"/FOLDER/* | evid add - --name all.sha256` is one original that names them all, and `evid check` looks at each.
- E-146: evid does not compare a store before and after somebody moved things in it. Route: `evid ls --json` before and after, and `diff`; `evid check` names what is lost.
- E-157: no command gives a whole stock another order. Route: `mv`; every citation still opens, by its digits, and says that the thing moved.
- E-197: evid does not manage the place where big files lie. Route: a store on that disk, and a link to a place in it where the place was; or `shasum -a 256 "$PWD/FILE" | evid add - --name FILE.sha256`, and the bytes stay where they are.

## What the host does
- E-006: if evid itself is killed while a command runs, what had come lies whole in a piece that `evid check` names, without the command and its end. Route: `evid add -- timeout 60 COMMAND`, not `timeout 60 evid add -- COMMAND`.
- E-015: evid cannot know which of several agents of one user asks: `evid check` names a piece to whoever checks. Route: it says when the piece was last written, and `EVID_BY` stands in the notes.
- E-036: evid does not fetch, so it does not know that an address was found through another. Route: `--from` with the address it was really fetched from; where the lead stood is a citation in your text.
- E-037: that each release is attacked by somebody who did not write it is no part of the program. Route: the tests of this repository do some of it.
- E-038: evid does not look for secrets. Route: a scanner reads the originals, which are plain files; run it before anything is shared.
- E-044: a citation of something that a failed command printed is no fault: it may be the very point. Route: the name says `-EXIT1`, and `evid check` names it.
- E-080: evid does not gather by itself what happened around one moment. Route: `evid search --when "2031-05-03 09:05..2031-05-03 09:25"`.
- E-110: a citation that is quoted from the text of another project is checked like any other. Route: write sixteen zeros in place of its digits.
- E-115: evid does not compare two versions of a table field by field. Route: `diff` or `jq` on the two paths.
- E-120: evid has no form of its own for a thing that was seen and may not be copied. Route: `echo "letter 4711 in Ann's mailbox" | evid add - --name letter-NOTHELD.txt`.
- E-159: evid knows no task tracker. Route: `evid ls --json` gives the places; whoever has the tracker compares.
- E-166: in a clone there are no originals, and the answer is "no .evid above this text", not on which computer they are. Route: ask on the computer where the project folder is; originals stay out of git on purpose.
- E-171: what is known of an original does not travel with its hash. Route: `evid ls WHAT --json`, by hand, where it is wanted.
- E-175: an original that somebody took out of the store and gave to git is not noticed. Route: `git ls-files '*.evid/*'` must be empty.
- E-179: evid compares bytes, not contents: the same text in another wrapping is another original, and no answer calls a content clean. Route: a rule that something stays on one computer is the host's, an exception a dated text stored there.
- E-185: a search always shows the lines it found. Route: `evid search WORDS | head -1` says how many, where and between which days, and nothing of them.
- E-188: this page does not speak of the repository. Route: gitleaks reads its history in every run of the tests.
- E-189: evid sets no rule on what may be stored. Route: the host writes one.
- E-190: a secret scanner may stop a text of yours. Route: the texts that evid writes for git hold no such string.
- E-200: evid cannot make itself known. Route: the instructions that every agent reads carry its first three lines of help.
- E-201: `--dry-run` runs no command, so it cannot say what its output would get. Route: run it into a file, and `evid add FILE --dry-run`.
- E-204: a store for trials is one like any other. Route: `mkdir -p trial/.evid`, work in `trial`, and delete it.
- E-208: evid does not install itself. Route: the package manager of the host; `evid --version` names the exact build.
- E-211: evid asks nobody to have it. Route: `rg`, `cat` and `shasum` are enough to follow a citation.
- E-214: whether it is used is not for evid to say. Route: the notes tell who stored what and when.
- E-217: evid does not run at each edit or before a text is sent. Route: a hook of the host calls `evid check TEXT`.
- E-218: evid stores nothing unasked. Route: a hook of the host calls `evid add`.
- E-219: evid fetches nothing. Route: `evid add --from ADDRESS --name terms.html -- curl -sS ADDRESS`.
- E-220: wishes that belong to other programs are not listed here. Route: this page, and the last lines of `evid --help`.
- E-221: evid is no backup and does not know of one. Route: a store is a folder; whatever copies folders copies it.
- E-222: evid does not cut or blacken. Route: whoever hands over chooses what; a cut thing says so in its name, `page-CUT.html`.
- E-223: evid cannot do what the system forbids. Route: each refusal says what was tried and what to write or do next.
- E-901: evid keeps every version, and nothing ages out. Route: what is wanted only in its newest state is not handed over.
- E-911: a shell that does not find the program is the host's. Route: install it where a shell without a login finds it, and read `evid --version` back from such a shell.

## In part
Of these a test holds what evid does, and the line here says what it does not.

- E-017, in part: evid looks for bytes that are held elsewhere at their path and in the store, not where else they may have been moved. Route: `shasum -a 256` of the file where it lies now, stored again.
- E-019, in part: the bound of time holds beside thousands of notes and a gigabyte. All notes are looked at, and few are held: beside a hundred thousand a command takes 0.15 s more, and 64 MB, or 200 where these are mistakes, or are from the same source as the thing that is asked about. Both grow with the notes, slowly. Route: another `.evid` for a big collection, on a larger disk or in its own project.
- E-067, in part: words packed in base64 or hex are read out, or counted as not read, only where they are a whole string of JSON: not in a table, in plain text, or inside a longer string. Route: `base64 -d` or `xxd -r -p` of it, stored beside it with `evid add - --in PLACE`.
- E-079, in part: where a text or a page writes words in a way that evid does not undo, they are not found as somebody sees them: the small letters above a word (`<ruby>`) stand behind it, between the words; words that stand behind a citation in YAML are not read over a line that ends with a backslash, nor are `\xE9` and its kin; and of a diff that is checked, the lines of a quote only if its citation stands right behind the `+`; words between `"` end at a mark that stands for inches, as in `12"`; a card of the old kind (vCard 2.1) is shown as it is written where it calls itself `QUOTED-PRINTABLE`, and a calendar whose lines end with a carriage return alone with its folds; and a word that a line end parts behind a hyphen is whole for a check, and not for a search. Route: quote a part that stands in one piece, and check the text and not its diff; in YAML, and where a `"` stands in them, write such words between `“` and `”`.
- E-087, in part: evid shows the whole line, and does not demand that words are all of it. Route: `evid cat CITE#88 | grep -qxF "TEXT"`.
- E-091, in part: evid does not see that a step in the middle of a shell line failed, nor that a zero means nothing. Route: `evid add -- bash -ec 'set -o pipefail; ...'`; and the same search for something that is known to be there, stored too and cited beside the zero.
- E-095, in part: evid calls no quote too short; it says how many times the words stand there. Route: `evid check --text` shows each sentence.
- E-100, in part: evid lists the web addresses that nothing stored came from, not the files: a path in a text may be anything. Route: store the file, and cite that.
- E-105, in part: evid keeps no description of a place, so none can be lost. Route: a text that you write is an original of the place like any other, `evid add ABOUT.md --in PLACE`.
- E-109, in part: evid names the place in each path, and gives no second verdict for the place where one stands. Route: `evid check --in PLACE`.
- E-112, in part: evid does not look into the folders of its own work, `.text-3/` and `.git/`. Route: `find .evid/.text-3 .evid/*/.git -type f`.
- E-125, in part: evid does not know when a first look is due. Route: the place goes on the host's list of daily checks on that day.
- E-126, in part: a look into one part of a place makes the place look watched. Route: one `evid check --in PLACE/PART --every 31d` for each part that must not be silent.
- E-161, in part: no test can make a real placeholder of a sync service; the tests simulate one. Route: `evid check` on the computer with the service, after a folder was made online-only.
- E-178, in part: evid cannot tell which name is private. Route: `--name` when it is stored, or a citation by the digits alone, `.evid/DIGITS`.
- E-192, in part: the tests store 48 megabytes, not gigabytes; the byte layer hashes a stream of 4 GB when its slow tests run. Route: `evid check` after a big thing was stored compares all of it.
- E-902, in part: a test cannot run on another system; each push runs all of them on macOS and on Linux. Route: the list of runs beside the release.
- E-912, in part: evid offers nothing to pick from, so nothing can stand there twice. Route: `evid ls PLACE`.
