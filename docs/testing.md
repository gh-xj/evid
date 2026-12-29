# From a question to a test

[exam.jsonl](exam.jsonl) holds what real use has asked of evid, a question on each line: `id`, `area`,
`weight`, `title`, `must` (the sentence that has to hold), `example` (given, when, then). evid answers
it with tests, or with a line in [not-done.md](not-done.md). The three there now are invented.

1. Take a question that is left: `cargo test --test exam -- --nocapture` lists them.
2. Write its tests in a file directly under `tests/` that begins with `#![cfg(test)]` and
   `mod common;`. [tests/common/mod.rs](../tests/common/mod.rs) is all that a test is written with.
3. Name a test after its question, `e9001_` for E-9001, and then after what holds. Above it, as a
   comment, copy the sentence from `must`, or the part of it that this test holds, word for word.
   A test without that comment, or under `#[ignore]`, counts for nothing.
4. In the test: given a `World` and what lies in it, when evid is run, then what it said and what is
   on the disk. A test knows command lines, exit codes, words and bytes, never the inside of evid.
5. A question that evid is not going to answer gets a line in not-done.md instead:
   `- E-9003: why not. Route: the way that remains.`

E-9001 has two tests. The first, from [tests/sample.rs](../tests/sample.rs):

```rust
// Asked for help where nothing was ever set up, evid answers on standard output with exit
// code 0, says nothing on standard error and writes no file
#[test]
fn e9001_help_is_answered_where_nothing_was_set_up_and_no_file_is_written() {
    let world = World::empty();
    world.write("work/letter.txt", b"dear reader\n");
    let before = world.listing("");

    let said = run(world.evid("work", ["--help"]));

    assert_eq!((said.end, said.err()), (End::Exit(0), ""), "{said:?}");
    assert!(!said.out().is_empty(), "{said:?}");
    assert_eq!(world.listing(""), before);
}
```

Every `cargo test` says where the exam stands: `exam: 3 must hold: tested 2, not done for a written
reason 1, left 0; loose ends 0`. A loose end is a test or a line that is tied to no question. A release
is to run the tests with `EVID_EXAM_COMPLETE=1`: then they are red until nothing is left or loose.
