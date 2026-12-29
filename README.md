# evid

> **Not ready yet: there is nothing to install here.** Until a first release appears on this page, use
> [keep](https://github.com/gh-xj/keep), the program that `evid` will replace.

Agents write conclusions; months later somebody asks what one of them rests on, and the page is gone. `evid` is
going to keep the original behind it, give you a line to cite it by, and find it again when you no longer know
where it was. The name is short for *evidence*.

It comes after `keep`, but it is a fresh start and not a new version of it: written in Rust, with fewer ideas, a
search that helps, and nothing carried along for the sake of old files. It is written in the open, so what you see
here can still change.

## What it has to hold to

In one sentence: **what comes in is what stays; later it can be found, and it still matches.**

Written down before the code. Each of these is an aim until the check named under it stands behind it.

What never changes:

1. **Originals are not touched.** Things are added; nothing is ever changed or deleted.
   *The check:* the code has no place that changes or deletes an original, and a store that is killed halfway
   leaves a thing either whole or not stored at all.
2. **The hash says which one it is; a name only leads there.**
   *The check:* rename and move the files as you like, and every citation still finds its bytes.
3. **Only what was seen at the time is written down:** when it came, from where, who stored it. What can be
   worked out is not recorded, and can be made again.
   *The check:* delete everything that was worked out (text taken from a PDF, an index, a list of what is new),
   and every answer is the same, only slower.

How it treats whoever uses it:

4. **Storing has no threshold.** Any file, any format; nothing to declare first, nothing converted. When in
   doubt it stores first and says so.
   *The check:* turn every file into noise, and storing, spotting a repeat and checking still work.
5. **It works without the program.** Plain files in plain folders that `rg` and `cat` can read. The path in a
   citation is a path you can find on the disk.
   *The check:* a small reader, written in another language from the one page that describes the format, gives
   the same answers as the program.
6. **It does not pretend.** "It is not there", "I could not look" and "I found it only after loosening what you
   asked for" are three different answers.
   *The check:* take away the disk, the permission, the file, one after the other: every command has to say so,
   and none may report success with nothing to say.

How it grows:

7. **General ideas, stingy with features.** A feature comes in when somebody really needed it, and then
   something else goes.
   *The check:* there are ceilings on the number of ideas, commands and flags and on the length of the format
   page; over a ceiling, the checks go red.

Four nouns carry all of it: the *original*, the *note* that came with it, the *citation*, and the *view*
(text, an index, "the latest", "what is missing" are all views, and can be thrown away). Not its job: fetching
things from the net, understanding what is in them, looking for passwords in them, running by itself, being the
backup.

## If you use keep

Go on using it until there is something here. `evid` will not read a store of `keep`. Nothing happens to that
store: it is plain files in plain folders, and `keep` goes on opening it. What you want to have in `evid`, you add
to it when it is ready.

## Licence

MIT
