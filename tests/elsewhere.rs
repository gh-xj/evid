#![cfg(test)]
//! Things that lie elsewhere, and a list of their hashes that lies here.

mod common;

use common::{End, Said, World, run};

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

fn sh(world: &World, line: &str) -> Said {
    run(world.sh("work", line))
}

/// Runs the line, which has to end so.
fn ends(world: &World, line: &str, end: i32) -> Said {
    let said = sh(world, line);
    assert_eq!(said.end, End::Exit(end), "{line}: {said:?}");
    said
}

// A list of hashes that came as a file is looked at from the folder where it lay, and what does
// not lie there is not said to be gone.
#[test]
fn e228_paths_in_a_list_that_came_as_a_file_start_where_it_lay() {
    let world = world();
    world.write("tapes/a.mov", b"one\n");
    let hash = "2c8b08da5ce60398e1f19af0e5dccc744df274b826abe585eaba68c525434806";
    for (name, path) in [("beside", "a.mov"), ("below", "tapes/a.mov")] {
        world.write(&format!("tapes/{name}.sha256"), format!("{hash}  {path}\n").as_bytes());
    }
    let add = |name: &str| {
        let cite = ends(&world, &format!("evid add ../tapes/{name}.sha256 --in T-1"), 0);
        cite.out().trim().to_owned()
    };
    let (beside, below) = (add("beside"), add("below"));
    ends(&world, &format!("evid check {beside}"), 0);
    let said = ends(&world, &format!("evid check {below}"), 3);
    assert!(said.err().contains("tapes/a.mov") || said.out().contains("tapes/a.mov"), "{said:?}");
    world.flip_bit("tapes/a.mov", 3);
    ends(&world, &format!("evid check {beside}"), 1);
}

/// The same list from two folders speaks of the files in both, and the answer says in which.
#[test]
fn a_list_that_came_from_two_folders_is_looked_at_in_each_that_is_there() {
    let world = world();
    for tape in ["one", "two"] {
        world.write(&format!("tapes/{tape}/a.mov"), b"one\n");
        ends(&world, &format!("cd ../tapes/{tape} && shasum -a 256 a.mov > SUMS"), 0);
    }
    let add = |tape: &str| {
        let line = format!("evid add ../tapes/{tape}/SUMS --in T-1 --from me");
        ends(&world, &line, 0).out().trim().to_owned()
    };
    let cite = add("one");
    assert_eq!(cite, add("two"));
    ends(&world, &format!("evid check {cite}"), 0);
    for tape in ["one", "two"] {
        world.flip_bit(&format!("tapes/{tape}/a.mov"), 3);
        let said = ends(&world, &format!("evid check {cite}"), 1);
        let other = said.err().lines().find(|line| line.contains("holds something else")).unwrap();
        assert!(other.contains(&format!("tapes/{tape}/a.mov")), "{said:?}");
        world.flip_bit(&format!("tapes/{tape}/a.mov"), 3);
    }
    // One that is gone as a whole says nothing against the other.
    world.take_away("tapes/one");
    let said = ends(&world, &format!("evid check {cite}"), 0);
    assert!(said.err().contains("tapes/two/a.mov: the same"), "{said:?}");
    world.take_away("tapes/two");
    let said = ends(&world, &format!("evid check {cite}"), 3);
    let missed = said.err().lines().find(|line| line.starts_with("missed: ")).unwrap();
    assert!(!missed.trim_end().ends_with(':'), "it says why: {said:?}");
}

/// `shasum` writes a line end in a name as `\n` and a backslash as `\\`, with one more in front.
#[test]
fn a_list_is_read_as_the_program_wrote_it() {
    let world = world();
    for name in ["new\nline", "back\\slash", "plain name"] {
        world.write(&format!("tapes/{name}"), name.as_bytes());
    }
    ends(&world, "cd ../tapes && shasum -a 256 -- new* back* plain* > SUMS && echo >> SUMS", 0);
    let cite = ends(&world, "evid add ../tapes/SUMS --in T-1 --from me", 0).out().trim().to_owned();
    let said = ends(&world, &format!("evid check {cite}"), 0);
    assert_eq!(said.err().matches(": the same\n").count(), 3, "{said:?}");
    assert!(!said.err().lines().any(|line| line.starts_with("line")), "{said:?}");
    world.flip_bit("tapes/new\nline", 3);
    ends(&world, &format!("evid check {cite}"), 1);
}
