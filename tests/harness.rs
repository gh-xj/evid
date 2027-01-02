//! The proof that tests/common does what it says. A harness that is wrong makes every test
//! that is written with it say something false, so each of its functions is tried here, on
//! programs that every machine has.
#![cfg(test)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::{Duration, Instant};

use common::{
    End, Stop, World, at_once, drive, kill_after, kill_at_line, moment, run, run_with_stdin,
};

#[test]
fn a_world_is_three_empty_folders_and_is_gone_when_its_test_has_ended_well() {
    let world = World::empty();
    let root = world.path("");
    assert_eq!(world.listing(""), "home/\ntmp/\nwork/\n");
    drop(world);
    let made = root.parent().unwrap();
    assert!(!made.exists(), "{} is still there", made.display());
}

#[test]
fn a_test_can_have_two_worlds_and_they_share_nothing() {
    let (one, other) = (World::empty(), World::empty());
    one.write("work/letter.txt", b"dear reader\n");
    assert_eq!(
        (one.listing("work"), other.listing("work")),
        ("letter.txt\n".to_owned(), String::new())
    );
}

#[test]
fn a_second_run_of_these_tests_waits_until_the_first_has_ended() {
    // This run holds the lock from its first world on.
    let _world = World::empty();
    let mut second = Command::new(std::env::current_exe().unwrap());
    second.args(["--exact", "a_test_can_have_two_worlds_and_they_share_nothing"]);
    let said = kill_after(second, 500);
    assert_eq!(said.end, End::KILLED, "it did not wait: {said:?}");
    assert!(said.err().contains("another run of these tests is at work"), "{said:?}");
}

#[test]
fn a_command_gets_the_home_of_its_world_and_nothing_of_the_real_machine() {
    let world = World::empty();
    let said = run(world.sh("work", "pwd && command -v evid && env | sort"));
    let (home, tmp, work) = (world.path("home"), world.path("tmp"), world.path("work"));
    let evid = env!("CARGO_BIN_EXE_evid");
    let built = evid.strip_suffix("/evid").unwrap();
    // PWD, OLDPWD, SHLVL and _ are the shell's own: it sets them for whatever it starts.
    let own = |line: &&str| {
        !["PWD=", "OLDPWD=", "SHLVL=", "_="].iter().any(|name| line.starts_with(name))
    };
    let seen: Vec<&str> = said.out().lines().filter(own).collect();
    let expected = [
        format!("{}", work.display()),
        evid.to_owned(),
        format!("HOME={}", home.display()),
        "LANG=C".to_owned(),
        "LC_ALL=C".to_owned(),
        format!("PATH={built}:/usr/bin:/bin"),
        format!("TMPDIR={}", tmp.display()),
        "TZ=UTC".to_owned(),
    ];
    assert_eq!(seen, expected, "{said:?}");
}

#[test]
#[should_panic(expected = "is no name inside a world")]
fn a_name_that_leads_out_of_the_world_is_refused() {
    World::empty().path("work/../../elsewhere");
}

#[test]
fn the_listing_is_sorted_and_tells_a_folder_and_a_link_from_a_file() {
    let world = World::empty();
    world.write("work/b/inner.txt", b"");
    world.write("work/b-side.txt", b"");
    world.write("work/a.txt", b"");
    fs::create_dir(world.path("work/empty")).unwrap();
    std::os::unix::fs::symlink("../elsewhere", world.path("work/link")).unwrap();
    let expected = "a.txt\nb-side.txt\nb/\nb/inner.txt\nempty/\nlink -> ../elsewhere\n";
    assert_eq!(world.listing("work"), expected);
    assert_eq!(world.listing("work/b"), "inner.txt\n");
}

#[test]
fn a_file_has_the_bytes_the_time_and_the_permissions_it_was_given() {
    let world = World::empty();
    world.write("work/scan.pdf", &[0, 159, 255, b'\n']);
    world.set_modified("work/scan.pdf", moment("2026-01-31T23:59:59Z"));
    world.set_mode("work/scan.pdf", 0o440);
    let seen = fs::metadata(world.path("work/scan.pdf")).unwrap();
    assert_eq!(fs::read(world.path("work/scan.pdf")).unwrap(), [0, 159, 255, b'\n']);
    assert_eq!(seen.modified().unwrap(), moment("2026-01-31T23:59:59Z"));
    assert_eq!(seen.permissions().mode() & 0o7777, 0o440);
    // The same moment as the system's own `date` writes it.
    let said = run(world.sh("work", "date -u -r scan.pdf +%Y-%m-%dT%H:%M:%SZ"));
    assert_eq!(said.out(), "2026-01-31T23:59:59Z\n", "{said:?}");
}

#[test]
fn a_moment_is_counted_from_1970_through_leap_years() {
    let seconds =
        |time| moment(time).duration_since(moment("1970-01-01T00:00:00Z")).unwrap().as_secs();
    assert_eq!(seconds("1970-01-01T00:00:00Z"), 0);
    assert_eq!(seconds("2000-02-29T12:00:00Z"), 951_825_600);
    assert_eq!(seconds("2000-03-01T00:00:00Z"), 951_868_800);
    assert_eq!(seconds("2100-03-01T00:00:00Z"), 4_107_542_400);
}

#[test]
#[should_panic(expected = "\"2026-01-31 23:59:59\" is not a time like 2026-01-31T23:59:59Z")]
fn a_time_that_is_written_another_way_is_refused() {
    moment("2026-01-31 23:59:59");
}

#[test]
#[should_panic(expected = "\"2026-13-01T00:00:00Z\" is not a time like 2026-01-31T23:59:59Z")]
fn a_time_that_no_calendar_has_is_refused() {
    moment("2026-13-01T00:00:00Z");
}

#[test]
fn a_flipped_bit_is_one_bit_and_nothing_else_about_the_file_changes() {
    let world = World::empty();
    world.write("work/original", b"abc");
    world.set_modified("work/original", moment("2026-01-31T23:59:59Z"));
    world.set_mode("work/original", 0o444);

    world.flip_bit("work/original", 9);

    let seen = fs::metadata(world.path("work/original")).unwrap();
    assert_eq!(fs::read(world.path("work/original")).unwrap(), [b'a', b'b' ^ 0b10, b'c']);
    assert_eq!(seen.modified().unwrap(), moment("2026-01-31T23:59:59Z"));
    assert_eq!(seen.permissions().mode() & 0o7777, 0o444);
}

#[test]
fn what_was_taken_away_comes_back_as_it_was() {
    let world = World::empty();
    world.write("home/place/original", b"abc");
    world.set_mode("home/place/original", 0o444);
    let before = world.listing("");

    world.take_away("home/place");
    assert_eq!(world.listing("home"), "");
    world.bring_back("home/place");

    assert_eq!(world.listing(""), before);
    assert_eq!(fs::read(world.path("home/place/original")).unwrap(), b"abc");
    let mode = fs::metadata(world.path("home/place/original")).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o444);
}

#[test]
fn a_world_that_a_test_locked_with_permissions_is_removed_all_the_same() {
    let world = World::empty();
    let root = world.path("");
    world.write("work/locked/inner/file", b"abc");
    world.set_mode("work/locked/inner", 0o000);
    world.set_mode("work/locked", 0o500);
    world.take_away("work");
    drop(world);
    let made = root.parent().unwrap();
    assert!(!made.exists(), "{} is still there", made.display());
}

#[test]
fn a_command_is_handed_standard_input_and_gives_back_both_streams_and_its_exit_code() {
    let world = World::empty();
    let said = run_with_stdin(world.sh("work", "cat; echo no >&2; exit 3"), &[b'a', 0xff, b'\n']);
    assert_eq!(
        (said.stdout.as_slice(), said.err(), said.end),
        (&[b'a', 0xff, b'\n'][..], "no\n", End::Exit(3))
    );
    let nothing = run(world.sh("work", "cat"));
    assert_eq!((nothing.out(), nothing.err(), nothing.end), ("", "", End::Exit(0)));
}

#[test]
fn a_command_that_does_not_read_its_standard_input_ends_all_the_same() {
    let world = World::empty();
    let said = run_with_stdin(world.sh("work", "echo done"), &vec![b'x'; 1 << 20]);
    assert_eq!((said.out(), said.end), ("done\n", End::Exit(0)), "{said:?}");
}

#[test]
fn much_output_on_both_streams_comes_back_whole() {
    let world = World::empty();
    let line = "yes | head -c 300000; yes no | head -c 300000 >&2";
    let said = run(world.sh("work", line));
    assert_eq!((said.stdout.len(), said.stderr.len(), said.end), (300_000, 300_000, End::Exit(0)));
}

#[test]
fn a_kill_at_a_line_lands_while_the_command_is_still_at_work() {
    let world = World::empty();
    let started = Instant::now();
    let said = kill_at_line(world.sh("work", "echo one; echo two >&2; exec sleep 10"), "two");
    assert_eq!((said.out(), said.err(), said.end), ("one\n", "two\n", End::KILLED), "{said:?}");
    assert!(started.elapsed() < Duration::from_secs(5), "it was not killed, it ended");
}

#[test]
fn a_kill_after_some_milliseconds_lands_then_and_not_before() {
    let world = World::empty();
    let started = Instant::now();
    let said = kill_after(world.sh("work", "echo begun; exec sleep 10"), 1000);
    assert_eq!((said.out(), said.end), ("begun\n", End::KILLED), "{said:?}");
    let took = started.elapsed();
    assert!(Duration::from_millis(1000) <= took && took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_command_that_was_quicker_than_its_kill_is_said_to_have_ended_by_itself() {
    let world = World::empty();
    let after = kill_after(world.sh("work", "echo quick; exit 4"), 10_000);
    assert_eq!((after.out(), after.end), ("quick\n", End::Exit(4)), "{after:?}");
    let at_line = kill_at_line(world.sh("work", "echo quick; exit 4"), "never printed");
    assert_eq!((at_line.out(), at_line.end), ("quick\n", End::Exit(4)), "{at_line:?}");
}

#[test]
#[should_panic(expected = "had not ended and closed its output after 300ms")]
fn a_command_that_hangs_fails_its_test_at_the_limit() {
    let world = World::empty();
    drive(
        world.sh("work", "echo waiting; exec sleep 10"),
        b"",
        &Stop::Never,
        Duration::from_millis(300),
    );
}

#[test]
fn two_dozen_commands_run_at_the_same_time() {
    let world = World::empty();
    // Each leaves a file, and ends only when it sees the files of all: one after the other,
    // the first would wait for ever.
    let line = ": > here.$0; until [ $(ls | wc -l) -eq 24 ]; do sleep 0.01; done; echo $0";
    let said = at_once((0..24).map(|number| {
        let mut sh = world.sh("work", line);
        sh.arg(number.to_string());
        sh
    }));
    let numbers: Vec<String> = said.iter().map(|said| said.out().trim().to_owned()).collect();
    assert_eq!(numbers, (0..24).map(|number| number.to_string()).collect::<Vec<_>>());
}
