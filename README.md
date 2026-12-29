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

Written down before the code. Each of these is an aim until a test stands behind it.

1. **Three things never change.** An original stays byte for byte as it came: things are added, never altered or
   deleted. The hash of its bytes says which one it is. A small note says when it came, from where, and who
   stored it.
2. **Everything else can be thrown away and made again** from those three: the text of a PDF, an index, a list
   of what is new. Another search engine or a hundred times the data must not touch what is stored.
3. **Storing asks no questions.** Any file, any format. How to read it is a matter for the day somebody reads it.
4. **It works without the program.** Plain files in plain folders that `rg` and `cat` can read. The path in a
   citation is a path you can find on the disk.
5. **Search does not pretend.** It says so when it loosened what you asked for, and it keeps "it is not there"
   apart from "I could not look".
6. **General ideas, few features.** A feature comes in when somebody really needed it, and then something else goes.

## If you use keep

Go on using it until there is something here. `evid` will not read a store of `keep`. Nothing happens to that
store: it is plain files in plain folders, and `keep` goes on opening it. What you want to have in `evid`, you add
to it when it is ready.

## Licence

MIT
