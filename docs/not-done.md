# Not done

What was asked of evid and is not done. One line for each no: the question of [exam.jsonl](exam.jsonl),
why not, and after `Route:` the way that remains. A question that has a line here needs no test.
The count in [tests/exam](../tests/exam/main.rs) reads the lines that begin with `- E-`.

- E-9003: evid fetches nothing from the net, it keeps what was fetched (README, "Not its job"). Route: fetch the page with a program that is made for it, as in `curl -sS -o terms.html https://example.com/terms`, and hand the file to evid.
