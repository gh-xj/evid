# TASTE: the charter of evid
For whoever writes code here, most of all agents. The seven beliefs, in bold, are the owner's; under each stands the test that goes red (`tests/NAME.rs`; `power` stands with the code, in `src/bytes`). What nothing can turn red does not stay on this page, and nothing is released before every test named here exists.

## Four nouns
Written once and, from the first release on, for good: the **original** (what was handed over, byte for byte), the **note** (who brought what, when and from where, with its hash) and the **citation** (the line in a text that points at an original or a part of it, such as one line). Originals and notes lie in a *place*, a plain folder. A change of mind is one more note. A new need is a new word in new notes; a reader that does not know a word names it and goes on.
Made again whenever that helps: every **view** (the text of a PDF, an index, "the newest", "what is missing"), and the program itself. Nothing of `keep`, the tool before, is carried along.

## Seven beliefs
1. **Originals are not touched.** Added, never changed, never deleted; a store is whole, or it did not happen. Only its owner takes one out, by hand; a note then says so, and its citation answers "taken out".
   `power`: on a simulated disk the power goes after every step, every step fails once, no sync can be left out; the real program makes the same calls. `source`: one file writes, and nothing but a view is ever deleted. `worlds`: every command line that evid prints as advice is run, works, and takes nothing away.
2. **The hash says which one it is; a name only leads there.** The same bytes are one original, however often and under whatever name they come, and each time is one more note; other bytes never pass for it. The program concludes nothing about an original from a name or a number in it: not whose it is, not whether it failed, not what is missing. So names may change without a word to the program, and each note keeps the one of its day.
   `worlds`: every file and folder gets another name; every citation still opens, and says so.
3. **Only what was seen at the time is written down:** who, when, from where, with which evid, what was said of it, how the command ended, which words asked for were not in it, that a look brought nothing. What can be worked out later is a view, and is not written.
   `worlds`: before every command, all views are deleted.
4. **Storing has no threshold.** Any bytes, no formats; nothing is declared first. It fails for two reasons only: the command line was not understood (said before a byte is read), or the thing could not be read and written whole (what had come by then stays on the disk, and the answer says where). Any other doubt is stored and said. Ask nothing at storing, help much at finding.
   `worlds`: every content becomes noise, nothing, a private key, one of evid's own notes, and is stored, opened and compared by hash as before. `gate`: every mix of flags, words and contents is stored, or refused before a byte is read.
5. **It works without the program.** `rg`, `cat` and `shasum` are enough: the path in a citation is on the disk, its digits are the file's.
   `reader`: a second reader in another language, written from `docs/format.md` alone, gives the same answers, on a folder kept from each release and on one made just now.
6. **It does not pretend.** "Not there", "could not look, and at what" and "only after loosening" are three answers with three exit codes; "not there" is said only when nothing was left out. Programs rely on exit codes and on facts with fixed names, never on a sentence.
   `gone`: every file and folder is deleted, locked and damaged once; each command answers as before, or names it.
7. **General ideas, stingy with features.** One kind of place, of note, of citation: general by knowing less, never by offering more. A feature comes in with a case: it really happened, and is retold as a test with made-up names.
   `gate`: no note has a kind or a key that `docs/format.md` does not name; every command and flag names its case in the table, and that case goes red without it.

`worlds` takes one long story through each world, also in another place: the same facts and exit codes come out.

## Staying small
At most **5** commands, **18** flags (`--help`, `--version` and settings too), **25** lines of help (all that is ever printed, 100 characters wide), **100** lines of `docs/format.md` (as wide), **40** crates in `Cargo.lock`, **60** seconds for all tests, **64** MB of memory for a command about one small thing beside a hundred thousand notes. The tests read the numbers from this page. The first three and the last are measured, the others are guesses. Lines of code have no ceiling: the owner took it away on 2026-12-29. Above a number something else goes first, in the same commit; only the owner raises one.
Before each release fresh models do every case from the help alone. A command or flag that they manage without goes, but for a guard against loss as long as a test shows what it catches. A case that they fail twice in three tries stops the release.
A change to this page, a number, a lint, the format or an answer that a test expects stands in a commit of its own, without code, and names who read it.
Not its job: fetching from the net (`source`: nothing opens a connection), understanding what it holds (reading out its text, lines and messages is a view), looking for passwords, knowing a task tracker, running by itself, being the backup.
