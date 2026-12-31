#![cfg(test)]
//! How citations are found in a text: whatever stands in their paths, and whatever the text is.

mod common;

use common::{End, Said, World, run};

fn sh(world: &World, line: &str) -> Said {
    run(world.sh("work", line))
}

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world.write("work/fee.txt", b"The fee is waived.\nSecond line.\n");
    world
}

/// Stores the file in this place, and gives the citation that was printed.
fn stored(world: &World, place: &str) -> String {
    let said = run(world.evid("work", ["add", "fee.txt", "--in", place]));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().trim().to_owned()
}

/// Writes the text, and checks it.
fn checked(world: &World, text: &[u8]) -> Said {
    world.write("work/text.md", text);
    sh(world, "evid check text.md")
}

#[test]
fn a_printed_citation_leads_back_whatever_the_folder_of_the_store_is_called() {
    let world = world();
    for folder in [
        "James' files",
        "it's here",
        "it's",
        "a 'b' c",
        "'",
        "R&D (2), x [old]",
        "ค่าธรรมเนียม",
        "कर्म फल",
        "Zu\u{308}rich",
        "$HOME `x`",
    ] {
        world.folder(&format!("work/{folder}/.evid"));
        let cite = stored(&world, &world.path(&format!("work/{folder}/.evid/T")).to_string_lossy());
        // In a text, as one word of a command line, and as a shell reads it.
        let good = checked(&world, format!("See {cite} \"fee is waived\", and more.\n").as_bytes());
        assert_eq!(good.end, End::Exit(0), "{folder}: {cite}: {good:?}");
        assert!(good.out().contains("; open: 1, words there: 1"), "{good:?}");
        let bad = checked(&world, format!("{cite} \"fee is due\"\n").as_bytes());
        assert_eq!(bad.end, End::Exit(1), "{folder}: {bad:?}");
        let bare = cite.trim_matches('\'').replace("'\\''", "'");
        assert_eq!(run(world.evid("work", ["check", &bare, "is waived"])).end, End::Exit(0));
        if !cite.contains(['$', '`']) || cite.starts_with('\'') {
            let read = sh(&world, &format!("evid cat {cite}"));
            assert_eq!(read.out(), "The fee is waived.\nSecond line.\n", "{cite}");
        }
    }
}

#[test]
fn a_mark_as_in_its_closes_no_path_that_was_written_by_hand() {
    let world = world();
    world.folder("work/it's here/.evid");
    let cite = stored(&world, &world.path("work/it's here/.evid/T").to_string_lossy());
    let by_hand = cite.replace("'\\''", "'");
    let said = checked(&world, format!("it's '{cite}' {by_hand} \"is waived\"\n").as_bytes());
    assert!(said.out().contains("words there: 1"), "{said:?}");
}

#[test]
fn the_lines_of_a_diff_cite_like_any_others() {
    let world = world();
    world.folder("other/.evid");
    let near = stored(&world, "T");
    let far = stored(&world, &world.path("other/.evid/T").to_string_lossy());
    let beside = far.replace(&*world.path("other").to_string_lossy(), "../other");
    for cite in [near, far, beside] {
        for sign in ["+", "-", " ", "> ", ""] {
            let text = format!("@@ -1 +1 @@\n{sign}{cite} \"fee is waived\"\n");
            let said = checked(&world, text.as_bytes());
            assert_eq!(said.end, End::Exit(0), "{sign}{cite}: {said:?}");
            assert!(said.out().contains("words there: 1"), "{said:?}");
        }
    }
}

/// The texts of a repository name what lies in it from its top, wherever they stand themselves.
#[test]
fn a_path_starts_at_the_folder_of_the_text_or_at_one_above_it() {
    let world = world();
    world.folder("work/part/.evid");
    world.folder("work/notes/deep");
    let here = stored(&world, "T");
    let part = run(world.sh("work/part", "evid add ../fee.txt --in T-2"));
    let digits = part.out().trim().to_owned();
    for text in ["work/a.md", "work/notes/b.md", "work/notes/deep/c.md"] {
        world.write(text, format!("part/{digits} \"fee is waived\"\n").as_bytes());
    }
    let said = sh(&world, "evid check a.md notes");
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(said.out().contains("open: 3, words there: 3"), "{said:?}");
    // The nearest that has it is meant, and one that is nowhere is still named.
    world.write("work/notes/b.md", format!("away/{here}\n").as_bytes());
    let said = sh(&world, "evid check notes/b.md");
    assert_eq!(said.end, End::Exit(3), "{said:?}");
    assert!(said.err().contains("there is no such store"), "{said:?}");
}

#[test]
fn a_text_in_utf_16_is_read_and_not_passed_over() {
    let world = world();
    let cite = stored(&world, "T");
    let text = format!("\u{feff}Siehe {cite} \"The fee is due\".\n");
    for bytes in [u16::to_le_bytes, u16::to_be_bytes] {
        let bytes: Vec<u8> = text.encode_utf16().flat_map(bytes).collect();
        let said = checked(&world, &bytes);
        assert_eq!(said.end, End::Exit(1), "{said:?}");
        assert!(said.out().contains("words absent"), "{said:?}");
    }
}

#[test]
fn lines_that_a_thing_does_not_have_are_said_to_be_missing() {
    let world = world();
    let cite = stored(&world, "T");
    for (lines, exit) in [("#1", 0), ("#2", 0), ("#1-2", 0), ("#3", 1), ("#1-99", 1), ("#2-3", 1)] {
        let said = checked(&world, format!("{cite}{lines}\n").as_bytes());
        assert_eq!(said.end, End::Exit(exit), "{lines}: {said:?}");
        assert_eq!(exit == 1, said.out().contains("it has no such line"), "{said:?}");
    }
}
