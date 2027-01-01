//! Questions about privacy and git: what reaches version control, what survives it, who may read.
#![cfg(test)]

mod common;

use common::{End, Said, World, at_once, run, run_with_stdin};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

const GIT: &str = "git -c user.name=ana -c user.email=ana@example.org";

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

/// Runs evid in `work`, with the words separated by blanks.
fn evid(world: &World, line: &str) -> Said {
    run(world.evid("work", line.split(' ')))
}

fn sh(world: &World, folder: &str, line: &str) -> Said {
    run(world.sh(folder, &line.replace("GIT", GIT)))
}

/// Writes a file into `work/in` and stores it; gives the citation.
fn keep(world: &World, place: &str, name: &str, bytes: &[u8]) -> String {
    world.write(&format!("work/in/{name}"), bytes);
    let said = run(world.evid("work", ["add", &format!("in/{name}"), "--in", place]));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().trim().to_owned()
}

fn cat(world: &World, cite: &str) -> Vec<u8> {
    run(world.evid("work", ["cat", cite])).stdout
}

fn things(said: &Said) -> Vec<Value> {
    said.json()["things"].as_array().unwrap().clone()
}

// every storing of an original finishes within a few seconds without waiting for a lock held by
// another, none fails or loses a file, and none changes anything another one stored.
#[test]
fn e173_eleven_store_and_commit_at_once_and_each_file_is_kept() {
    let world = world();
    assert_eq!(sh(&world, "work", "git init -q").end, End::Exit(0));
    let before = keep(&world, "T-1", "before.txt", b"before\n");
    for n in 0..11 {
        world.write(&format!("work/{n}.txt"), format!("agent {n}\n").as_bytes());
    }

    let started = Instant::now();
    let commit = |n: u32| {
        format!("evid add {n}.txt --in T-1 || exit 9; GIT add -A; GIT commit -qm x; exit 0")
    };
    let said = at_once((0..11).map(|n| world.sh("work", &commit(n).replace("GIT", GIT))));

    assert!(started.elapsed() < Duration::from_secs(8));
    for (n, said) in said.iter().enumerate() {
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        let cite = said.out().lines().next().unwrap();
        assert_eq!(cat(&world, cite), format!("agent {n}\n").as_bytes());
    }
    assert_eq!(cat(&world, &before), b"before\n");
    assert_eq!(evid(&world, "check").end, End::Exit(0));
}

// without waiting for a lock held by another
#[test]
fn e173_a_lock_left_in_the_repository_does_not_hold_up_a_storing() {
    let world = world();
    assert_eq!(sh(&world, "work", "git init -q").end, End::Exit(0));
    world.write("work/.git/index.lock", b"");
    world.write("work/a.txt", b"a\n");

    let started = Instant::now();
    let said = evid(&world, "add a.txt --in T-1");

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(started.elapsed() < Duration::from_secs(15));
}

// For a stored thing that must not be held, the tool names every place under its care that holds
// those bytes, and once the owner has had it taken out a citation to it answers that it existed and
// has been taken out, with day and reason, distinct from the answers for never stored and for
// damaged.
#[test]
fn e174_both_places_are_named_and_a_taken_out_thing_says_so_with_day_and_reason() {
    let world = world();
    let cites = [
        keep(&world, "A", "s.txt", b"must not be held\n"),
        keep(&world, "B", "s.txt", b"must not be held\n"),
    ];
    let named = run(world.evid("work", ["ls", &cites[0]]));
    assert!(format!("{}{}", named.out(), named.err()).contains(&cites[1]), "{named:?}");
    let day = || sh(&world, "work", "date -u +%F").out().trim().to_owned();
    let before = day();
    for cite in &cites {
        assert_eq!(
            run(world.evid("work", ["add", cite, "--wrong", "holds a secret"])).end,
            End::Exit(0)
        );
        fs::remove_file(world.path(&format!("work/{cite}"))).unwrap();
    }

    let said = run(world.evid("work", ["cat", &cites[0], "--json"]));

    assert_eq!(said.end, End::Exit(1), "{said:?}");
    assert_eq!(things(&said)[0]["bytes"], "taken out", "{said:?}");
    let all = said.out();
    assert!(
        all.contains("holds a secret") && (all.contains(&before) || all.contains(&day())),
        "{said:?}"
    );
}

// the tool names every place under its care that holds those bytes
#[test]
fn e174_a_copy_in_the_home_store_is_named_from_the_project() {
    let world = world();
    let cite = keep(&world, "A", "s.txt", b"must not be held\n");
    world.write("home/elsewhere/s.txt", b"must not be held\n");
    let home = run(world.evid("home/elsewhere", ["add", "s.txt"]));
    assert!(home.out().starts_with("~/.evid/"), "{home:?}");

    let said = run(world.evid("work", ["ls", &cite]));

    assert!(format!("{}{}", said.out(), said.err()).contains("~/.evid/"), "{said:?}");
}

/// Thirty originals in a repository, none of them tracked.
fn thirty(world: &World) -> Vec<String> {
    assert_eq!(sh(world, "work", "git init -q").end, End::Exit(0));
    for n in 0..30 {
        world.write(&format!("work/in/{n}.txt"), format!("original {n}\n").as_bytes());
    }
    let said = evid(world, "add in --in T-1");
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().lines().map(str::to_owned).collect()
}

// After the version tool's ordinary removal of untracked files has been run once and twice in the
// project, before and after the first commit, every stored original is still present with the same
// bytes and can still be read and cited.
#[test]
fn e176_git_clean_once_and_twice_before_and_after_a_commit_keeps_all_thirty() {
    for flags in ["-fd", "-fdx"] {
        let world = world();
        let cites = thirty(&world);
        let held = || {
            world.write("work/doc.md", cites.join("\n").as_bytes());
            let said = evid(&world, "check doc.md --json");
            assert_eq!(said.end, End::Exit(0), "{flags}: {said:?}");
            assert_eq!(things(&said).len(), 30);
        };
        for first in ["true", "echo r > r && git add r && GIT commit -qm x"] {
            assert_eq!(sh(&world, "work", first).end, End::Exit(0));
            for _ in 0..2 {
                assert_eq!(sh(&world, "work", &format!("git clean -q {flags}")).end, End::Exit(0));
                held();
            }
        }
        assert!(cat(&world, &cites[7]).starts_with(b"original "), "{flags}");
    }
}

/// Stores `f.txt` from `work/p` and tells where it went, below the world.
fn stored_from(world: &World, folder: &str, path: Option<&str>) -> String {
    world.write(&format!("{folder}/f.txt"), b"f\n");
    let mut add = world.evid(folder, ["add", "f.txt", "--in", "T-7"]);
    if let Some(path) = path {
        add.env("PATH", path);
    }
    let said = run(add);
    assert_eq!(said.end, End::Exit(0), "{folder}: {said:?}");
    said.out().trim().to_owned()
}

// In a project folder with broken, missing or unusual version-control state (a second working
// folder, repository data elsewhere, an incomplete copy, behind a link) a file is stored under the
// place the caller named exactly as in a folder with none
#[test]
fn e177_every_state_of_git_stores_as_a_folder_without_it() {
    let states = [
        "true",
        "echo 'gitdir: /nowhere/at/all' > .git",
        "mkdir .git",
        "git init -q --separate-git-dir ../data",
        "git init -q && GIT commit -qm a --allow-empty && GIT worktree add -q ../second && cp -R .evid ../second/ && rm -r .git && mv ../second/.git .git",
        "git init -q && echo 0000000000000000000000000000000000000000 > .git/shallow",
    ];
    let mut cites = Vec::new();
    for state in states {
        let world = World::empty();
        world.folder("work/p/.evid");
        assert_eq!(sh(&world, "work/p", state).end, End::Exit(0), "{state}");
        cites.push(stored_from(&world, "work/p", None));
        assert!(world.path(&format!("work/p/{}", cites.last().unwrap())).is_file(), "{state}");
    }
    let world = World::empty();
    world.folder("work/p/.evid");
    let alone = Path::new(env!("CARGO_BIN_EXE_evid")).parent().unwrap().display().to_string();
    cites.push(stored_from(&world, "work/p", Some(&alone)));
    assert!(cites.iter().all(|c| c == &cites[0]), "{cites:?}");
}

// it never lands under a different project
#[test]
fn e177_through_a_link_and_with_git_variables_it_stays_in_its_own_project() {
    let world = World::empty();
    world.folder("work/a/.evid");
    world.folder("work/b/.evid");
    std::os::unix::fs::symlink(world.path("work/b"), world.path("work/a/to-b")).unwrap();
    world.write("work/b/f.txt", b"f\n");

    let mut add = world.evid("work/a/to-b", ["add", "f.txt", "--in", "T-7"]);
    add.env("GIT_DIR", world.path("work/a/.git")).env("GIT_WORK_TREE", world.path("work/a"));
    let said = run(add);

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(world.path(&format!("work/b/{}", said.out().trim())).is_file(), "{said:?}");
    assert_eq!(world.listing("work/a/.evid"), "");
}

// For an original whose file name holds a private name, the citation and every file the tool means
// to be committed contain neither that name nor a part of it.
#[test]
fn e178_under_a_given_name_neither_the_citation_nor_git_holds_the_private_one() {
    let world = world();
    assert_eq!(sh(&world, "work", "git init -q").end, End::Exit(0));
    world.write("home/letter-from-PERSON-X.pdf", b"%PDF letter\n");
    let from = world.path("home/letter-from-PERSON-X.pdf");

    let said = run(world.evid(
        "work",
        [
            "add".as_ref(),
            from.as_os_str(),
            "--name".as_ref(),
            "letter.pdf".as_ref(),
            "--in".as_ref(),
            "T-1".as_ref(),
        ],
    ));
    world.write("work/doc.md", said.out().as_bytes());

    assert!(!said.out().contains("PERSON") && said.out().contains("letter."), "{said:?}");
    assert_eq!(evid(&world, "check doc.md").end, End::Exit(0));
    let committed =
        sh(&world, "work", "git add -A && git diff --cached --name-only && git diff --cached");
    assert!(committed.out().contains("doc.md"), "{committed:?}");
    assert!(
        !committed.out().contains("PERSON") && !committed.out().contains(".evid/T-1/letter-from"),
        "{committed:?}"
    );
}

// A program that knows only the written layout finds every stored original in every place, the
// external disk included, and the number it finds equals the number the tool itself gives.
#[test]
fn e180_find_by_the_layout_counts_what_evid_counts() {
    let world = world();
    world.folder("work/disk/.evid");
    keep(&world, "T-1", "a.txt", b"a\n");
    keep(&world, "T-1/deep/er", "Ærø née.tar.gz", b"b\n");
    keep(&world, "T-2", "noext", b"a\n");
    let marked = keep(&world, "T-2", "m.txt", b"m\n");
    assert_eq!(run(world.evid("work", ["add", &marked, "--wrong", "no"])).end, End::Exit(0));
    run(world.evid("work", ["add", "--in", "T-3", "--", "sh", "-c", "echo o; echo e >&2; exit 1"]));
    run(world.evid("work/disk", ["add", "../in/a.txt", "--in", "film"]));
    let layout = r"find .evid -type f ! -path '*/.*/*' ! -name '.*' | grep -E '/([^/]*\.)?[0-9a-f]{16}(\.[A-Za-z0-9]{1,10})?$' | while read f; do cat $f >/dev/null && echo $f; done";

    for (store, count) in [("work", 6), ("work/disk", 1)] {
        let found = sh(&world, store, layout);
        let own = run(world.evid(store, ["check", "--json"]));
        assert_eq!(found.out().lines().count(), count, "{found:?}");
        let say = own.json()["say"][0].as_str().unwrap().to_owned();
        assert!(say.split_whitespace().any(|w| w == count.to_string()), "{own:?}");
    }
}

/// A page stored under a name that says it was masked; gives the citation.
fn masked(world: &World) -> String {
    world.write("work/page.html", b"<p>account ....</p>");
    let said = evid(world, "add page.html --name page-MASKED.html --in T-1");
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().trim().to_owned()
}

// A thing stored after being cut or masked carries a statement of that, and every citation of it
// shows that it is an altered copy
#[test]
fn e181_the_name_and_the_citation_say_masked() {
    let world = world();

    let cite = masked(&world);

    assert!(cite.contains("page-MASKED."), "{cite}");
    let thing = things(&evid(&world, "ls T-1 --json"))[0].clone();
    assert_eq!(thing["name"], "page-MASKED.html", "{thing}");
}

// every citation of it shows that it is an altered copy and not what came from outside.
#[test]
fn e181_the_short_citation_shows_it_too() {
    let world = world();
    let cite = masked(&world);
    let digits = cite.split('.').find(|p| p.len() == 16).unwrap();
    world.write("work/doc.md", format!(".evid/{digits}\n").as_bytes());

    let said = evid(&world, "check doc.md --text");

    assert!(format!("{}{}", said.out(), said.err()).contains("MASKED"), "{said:?}");
}

// After a storing, what was stored is complete and can be cited, also from the other computer
// through the shared folder alone, with no step in version control needed
#[test]
fn e182_the_shared_folder_alone_opens_the_citations_on_another_computer() {
    let (here, there) = (world(), World::empty());
    assert_eq!(sh(&here, "work", "git init -q").end, End::Exit(0));
    let cites: Vec<String> = (0..3)
        .map(|n| keep(&here, "T-1", &format!("{n}.txt"), format!("{n}\n").as_bytes()))
        .collect();
    here.write("work/doc.md", cites.join("\n").as_bytes());

    let copy = format!("cp -R '{}'/.evid '{0}'/doc.md .", here.path("work").display());
    assert_eq!(sh(&there, "work", &copy).end, End::Exit(0));

    let said = evid(&there, "check doc.md --json");
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert_eq!(things(&said).len(), 3);
    assert_eq!(cat(&there, &cites[2]), b"2\n");
}

/// Every folder below the store, with the number by which the disk knows it.
fn folders(world: &World) -> Vec<(String, u64)> {
    let listing = world.listing("work/.evid");
    listing
        .lines()
        .filter_map(|l| l.strip_suffix('/'))
        .map(|l| {
            (l.to_owned(), fs::metadata(world.path(&format!("work/.evid/{l}"))).unwrap().ino())
        })
        .collect()
}

// after every operation of the tool, a rebuild or move included, every folder that existed before
// is the same folder and not a replacement, and it still carries that restriction and any mark
// another program set there.
#[test]
fn e183_marks_and_folders_survive_storing_rebuilding_and_moving_in() {
    let world = world();
    let cite = keep(&world, "T-1", "p.html", b"<p>word</p>");
    world.write("work/.evid/T-1/.stays-here", b"do not copy off this machine\n");
    world.set_mode("work/.evid/T-1", 0o750);
    let before = folders(&world);

    fs::remove_file(
        world.path(&format!("work/.evid/.text-3/{}.txt", cite.strip_prefix(".evid/").unwrap())),
    )
    .unwrap();
    assert_eq!(evid(&world, "search word").end, End::Exit(0));
    keep(&world, "T-1", "q.txt", b"q\n");
    world.write("work/.evid/T-1/.~evid-cut", b"cut short\n");
    assert_eq!(evid(&world, "add .evid/T-1/.~evid-cut --in T-1").end, End::Exit(0));
    assert_eq!(evid(&world, "check").end, End::Exit(0));

    let after = folders(&world);
    assert!(before.iter().all(|f| after.contains(f)), "{before:?} {after:?}");
    let mark = fs::read(world.path("work/.evid/T-1/.stays-here")).unwrap();
    assert_eq!(mark, b"do not copy off this machine\n");
    assert_eq!(
        fs::metadata(world.path("work/.evid/T-1")).unwrap().permissions().mode() & 0o777,
        0o750
    );
}

// no word of that line or address (no access code from a web address, no searched words, no
// password) appears in a name the tool makes up, in a list meant to be shared beyond the store, or
// in an answer that did not ask for it
#[test]
fn e184_an_access_code_stays_out_of_names_git_and_unasked_answers() {
    let world = world();
    assert_eq!(sh(&world, "work", "git init -q").end, End::Exit(0));
    let code = "INVENTED123";
    let page = format!("https://example.org/p?k={code}");
    let add = |body: &[u8], name: &str| {
        run_with_stdin(
            world.evid("work", ["add", "-", "--in", "T-1", "--name", name, "--from", &page]),
            body,
        )
    };
    let first = add(b"page one\n", "p.html");
    world.write("work/doc.md", first.out().as_bytes());
    let mut answers = vec![first, add(b"page two\n", "q.html")];

    for line in [
        "ls",
        "ls T-1",
        "ls T-1 --json",
        "search page",
        "search page --json",
        "check doc.md --json",
        "check --json",
    ] {
        answers.push(evid(&world, line));
    }

    for said in &answers {
        assert!(!format!("{}{}", said.out(), said.err()).contains(code), "{said:?}");
    }
    let git = sh(&world, "work", "git add -A && git diff --cached");
    assert!(git.out().contains("doc.md") && !git.out().contains(code), "{git:?}");
    let asked = evid(&world, "ls T-1/p.html");
    assert!(asked.out().contains(code), "{asked:?}");
}

// no word of that line or address (no access code from a web address, no searched words, no
// password) appears in a name the tool makes up
#[test]
fn e184_the_words_of_a_command_stay_out_of_names_and_unasked_answers() {
    let world = world();
    let words = ["add", "--in", "T-1", "--json", "--", "sh", "-c", "echo out", "INVENTED456"];
    let added = run(
        world.evid("work", ["add", "--in", "T-1", "--", "sh", "-c", "echo out", "INVENTED456"])
    );
    let cite = added.out().trim().to_owned();
    world.write("work/doc.md", cite.as_bytes());
    let mut answers = vec![added];

    for line in ["ls", "search out", "search out --json", "check doc.md --json", "check --json"] {
        answers.push(evid(&world, line));
    }
    answers.push(run(world.evid(
        "work",
        words[..4].iter().chain(&["--dry-run", "--", "true", "INVENTED456"]).collect::<Vec<_>>(),
    )));

    for said in &answers {
        assert!(!format!("{}{}", said.out(), said.err()).contains("INVENTED456"), "{said:?}");
    }
}

// An output can be produced once, looked at, and then stored, and the stored bytes are exactly the
// bytes that were looked at.
#[test]
fn e186_what_was_looked_at_is_what_is_stored_and_nothing_runs_again() {
    let world = world();
    let made = sh(&world, "work", "echo run >> runs; printf 'n %s\\r\\nno end' $$ > out; cat out");

    let dry = run(world
        .evid("work", ["add", "--dry-run", "--in", "T-1", "--", "sh", "-c", "echo run >> runs"]));
    let piped = run_with_stdin(world.evid("work", ["add", "-", "--in", "T-1"]), &made.stdout);
    let filed = evid(&world, "add out --in T-2");

    assert_eq!((dry.end, piped.end, filed.end), (End::Exit(0), End::Exit(0), End::Exit(0)));
    assert_eq!(cat(&world, piped.out().trim()), made.stdout);
    assert_eq!(cat(&world, filed.out().trim()), made.stdout);
    assert_eq!(fs::read(world.path("work/runs")).unwrap(), b"run\n");
}

// Every file and folder the tool creates in a store is readable by the owning user only.
#[test]
fn e187_nothing_in_a_store_is_open_to_others_even_under_an_open_umask() {
    let world = world();
    world.write("work/p.html", b"<p>word</p>");
    world.write("home/q.txt", b"q\n");
    assert_eq!(
        sh(
            &world,
            "work",
            "umask 000; evid add p.html --in T-1/deep; echo x | evid add - --in T-2"
        )
        .end,
        End::Exit(0)
    );
    assert_eq!(sh(&world, "home", "umask 000; evid add q.txt").end, End::Exit(0));

    for store in ["work/.evid", "home/.evid"] {
        let mut open = Vec::new();
        for line in world.listing(store).lines() {
            let path = world.path(&format!("{store}/{}", line.trim_end_matches('/')));
            let mode = fs::metadata(path).unwrap().permissions().mode();
            if mode & 0o077 != 0 {
                open.push(format!("{line} {mode:o}"));
            }
        }
        assert!(open.is_empty(), "{store}: {open:?}");
    }
    assert_eq!(fs::metadata(world.path("home/.evid")).unwrap().permissions().mode() & 0o077, 0);
}

/// An evid that keeps its views in a new folder guards that too, and nothing was taken away.
#[test]
fn a_new_folder_for_views_is_no_sign_that_something_was_gone() {
    let world = World::empty();
    world.folder("work/.evid");
    world.write("work/a.txt", b"The fee is waived.\n");
    world.write("work/b.html", b"<p>The fee is <b>40</b>.\n");
    let line = |line: &str| {
        let said = run(world.sh("work", line));
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        said.err().to_owned()
    };
    line("evid add a.txt --in T-1 && evid add b.html --in T-2");
    for before in ["", "evid search fee && "] {
        let said = line(&format!("rm -r .evid/.text-*; {before}evid add a.txt --in T-1"));
        assert!(!said.contains("gone"), "{said}");
        assert!(line("ls -a .evid/.text-*").is_empty());
        line("for views in .evid/.text-*; do test -f \"$views/.git/HEAD\"; done");
    }
    let said = line("rm -r .evid/T-2/.git; evid add a.txt --in T-1");
    assert!(said.contains("is back"), "{said}");
    // Who copies a store with `*` loses the notes too.
    let said = line("rm -r .evid/.notes .evid/.gitignore; evid add a.txt --in T-1");
    assert!(said.contains("is back"), "{said}");
    let said = line("mkdir -p new/.evid/T-1; cd new; evid add ../a.txt --in T-1");
    assert!(!said.contains("is back"), "{said}");
}
