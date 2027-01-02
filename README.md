# evid

Agents write conclusions; months later somebody asks what one of them rests on, and the page is gone. `evid`
keeps the original behind it, byte for byte. It gives you a line to cite it by, finds it again when you no
longer know where it was, and says whether the words you relied on stand in it. The name is short for *evidence*.

One binary for macOS and Linux. No network, no daemon, no database, no model. It never changes or deletes what
it holds, nor what you hand it.

## Two minutes

```sh
mkdir .evid                     # at the top of your project; without one, things go to ~/.evid

evid add fee-table.html --in T-12 --from https://example.org/fees --quote "The annual fee is waived"
```

prints a line for your report, `T-12` being whatever the page belongs to:

    .evid/T-12/fee-table.0000000000000000.html "The annual fee is waived"

The path is where the file lies, and the digits are the first 16 of its SHA-256 (here only an example). Later:

```sh
evid check report.md            # does each citation open, and hold the words behind it?
evid search annual fee          # which lines of all that is kept have these words?
evid ls T-12                    # what belongs to it, the newest version of each, and where it came from
evid add --in T-12 --name orders.txt -- sqlite3 shop.db "select count(*) from orders"
evid check --in bank --every 31d     # for a daily job: 1 if nobody has looked there for so long
```

`evid --help` is 25 lines, and all there is to learn. Exit codes: 0 yes, 1 no, 2 not understood, 3 could not
look. Every command also answers in `--json`.

## Get it

Archives for macOS and Linux (Apple silicon, ARM and Intel), each with its SHA-256, are on the
[releases page](https://github.com/gh-xj/evid/releases). Or, with Rust 1.95 or later:

```sh
cargo install --locked --git https://github.com/gh-xj/evid
```

An agent needs no skill or plugin for it. One line in its instructions is enough, such as: *Whatever you take
from outside and rely on, store with `evid add` and cite by the line that it prints; `evid --help` says how.*

## In a gate, and when it grows

This lets a text pass only if each citation is whole, each quote stands there, and nothing is in doubt:

```sh
evid check --json report.md | jq -e '.exit == 0 and .doubtful == 0
  and all(.things[] | select(.cite or .path); .words == "there")'
```

A place that has grown too big moves to a store on another disk, and a link takes its place. The citations stay
as they are:

```sh
mkdir -p /mnt/big/.evid && mv .evid/film /mnt/big/.evid/ && ln -s /mnt/big/.evid/film .evid/film
```

While that disk is away the answer is "could not look", never "gone" (`rg` finds what lies there with `-L`). What
is too big or too private to be copied at all stays where it is: store what `shasum -a 256` prints of it, and
`evid check` looks whether it is still the same there.

evid never cleans up, and nothing in it expires: when a thing comes, nobody knows yet who will lean on it. To take
something out, first say why, `evid add WHAT --wrong "WHY"`, then delete the file: whoever follows the citation
reads when and why. What is only for now goes into a place of its own, `--in tmp`: its citations show that, and it
can be cleaned as a whole, `evid add tmp --wrong "a trial"` and then its files.

## What it holds to

In one sentence: **what comes in is what stays; later it can be found, and it still matches.** Each belief has a
test that goes red without it ([TASTE.md](docs/TASTE.md) names them):

1. **Originals are not touched.** Added, never changed, never deleted. A store that is killed halfway leaves a
   thing either whole or not stored at all.
2. **The hash says which one it is; a name only leads there.** Rename and move the files as you like: every
   citation still finds its bytes.
3. **Only what was seen at the time is written down:** when it came, from where, who stored it. All else is
   worked out when somebody asks.
4. **Storing has no threshold.** Any file, any format, nothing to declare first. When in doubt it stores, and
   says so.
5. **It works without the program.** Plain files in plain folders: `rg WORD .evid` finds what is in them, also
   in pages, letters and PDFs. [One page](docs/format.md) describes it all, and is enough to write another reader.
6. **It does not pretend.** "It is not there", "I could not look" and "I found it only after loosening what you
   asked for" are three different answers.
7. **General ideas, stingy with features.** Five commands, eighteen flags, one page of format. There are
   ceilings, and above one the tests are red.

What it does not do: fetch things, understand them, look for passwords in them, run by itself, be the backup.
So a store is as private as what you put into it: evid keeps git out of it, and the rest is up to you.

## Why you might believe it

- What real use asked of the program before it is its [exam](docs/exam.jsonl): 190 questions that must hold, each
  with a test or a [written reason](docs/not-done.md) why not.
- On a simulated disk the power goes after every single step, and every step fails once. The real program is
  seen to make the same steps.
- A second reader, written by somebody who had seen nothing but the page on the format, is asked the same
  questions as evid, on stores thrown together by chance.

[The design](docs/design.md) says how each command answers. Faults that lose data or give a wrong answer come
before everything else: please [tell](https://github.com/gh-xj/evid/issues).

## If you use keep

`evid` comes after [keep](https://github.com/gh-xj/keep). It is a fresh start and does not read a store of `keep`.
Nothing happens to that store: it is plain files in plain folders, and `keep` goes on opening it. What you want to
have in `evid` you hand to it, for example a folder at a time: `evid add FOLDER --in PLACE --when DAY`.

## Licence

MIT
