# From a question to a test

[exam.jsonl](exam.jsonl) holds what real use has asked of evid and of the program before it, retold with
made-up names; a question on each line: `id`, `area`, `weight`, `title`, `must` (the sentence that has to
hold), `example`. evid answers it with tests, or with a line in [not-done.md](not-done.md).

1. `cargo test --test exam -- --nocapture` lists the questions that are left.
2. Write the tests in a file directly under `tests/` that begins with `#![cfg(test)]` and `mod common;`.
   [tests/common/mod.rs](../tests/common/mod.rs) is all that a test is written with.
3. Name a test after its question, `e017_` for E-017, and then after what holds. Above it, as a comment,
   copy the sentence from `must`, or the part of it that this test holds, word for word. A test without that
   comment, or under `#[ignore]`, counts for nothing.
4. In the test: given a `World` and what lies in it, when evid is run, then what it said and what is on the
   disk. A test knows command lines, exit codes, the keys of `--json`, citations and bytes; never how a
   sentence is worded, and never the inside of evid.
5. A question that evid is not going to answer gets a line in not-done.md: `- E-017: why not. Route: the
   way that remains.` If it is a part of `must` that evid does not do, `- E-017, in part: …`; the rest
   needs a test.

One of the tests of E-002, from [tests/store.rs](../tests/store.rs):

```rust
#[test]
fn e002_a_trial_run_prints_no_line_to_cite_by_and_stores_nothing() {
    let world = World::empty();
    world.folder("work/.evid");
    world.write("work/receipt-a.txt", b"40 USD\n");
    let before = world.listing("");

    let said = run(world.evid("work", ["add", "receipt-a.txt", "--in", "T-1", "--dry-run"]));

    assert_eq!((said.end, said.out()), (End::Exit(0), ""), "{said:?}");
    assert_eq!(world.listing(""), before);
}
```

Every `cargo test` says where the exam stands: `exam: 188 must hold: tested 44, not done for a written
reason 84, left 60; loose ends 0`. A loose end is a test or a line that is tied to no question. A release runs
the tests with `EVID_EXAM_COMPLETE=1`: then they are red until nothing is left or loose. After one that changes
how a store is read, [tests/kept/make.sh](../tests/kept/make.sh) makes a folder of which all later ones say the same.
