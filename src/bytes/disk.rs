//! What evid asks of the system and std leaves out. Every such call stands in this file.
//! So far these are the calls of a reader.

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::Path;

use rustix::fs::{Mode, OFlags};

/// Opens a file for reading. It follows no link that stands at the name, and it does not
/// wait if a pipe has come to stand there: whoever opens looks afterwards at what was opened.
pub(super) fn open_no_link(path: &Path) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    Ok(File::from(rustix::fs::open(path, flags, Mode::empty())?))
}

/// Whether only a placeholder is on this computer: a file-syncing service keeps the bytes
/// elsewhere, and to read would fetch them. On macOS the flags of a file say so (SF_DATALESS;
/// a real one showed 0x40000060 and no blocks), and to look at flags fetches nothing.
#[cfg(target_os = "macos")]
pub(super) fn is_placeholder(seen: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    seen.st_flags() & 0x4000_0000 != 0
}

/// No other system has such a mark that evid knows of: there a placeholder is not seen, and
/// reading it fetches the bytes.
#[cfg(not(target_os = "macos"))]
pub(super) fn is_placeholder(_: &fs::Metadata) -> bool {
    false
}

/// Whether an error says that the bytes are with a file-syncing service which did not hand
/// them over: macOS answers such a read with EDEADLK.
pub(super) fn is_kept_elsewhere(error: &io::Error) -> bool {
    cfg!(target_os = "macos") && error.kind() == ErrorKind::Deadlock
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{FileTypeExt, symlink};
    use std::process::Command;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use rustix::io::Errno;

    use super::super::tests::Scratch;
    use super::*;

    #[test]
    fn no_link_is_followed_to_be_read() {
        let scratch = Scratch::new("disk-no-link");
        let at = |name: &str| scratch.path().join(name);
        fs::write(at("file"), b"a file").unwrap();
        symlink(at("file"), at("link")).unwrap();
        symlink(at("nowhere"), at("dangling")).unwrap();
        assert!(open_no_link(&at("file")).is_ok());
        for link in ["link", "dangling"] {
            let refused = open_no_link(&at(link)).unwrap_err();
            let too_many_links = Errno::LOOP.raw_os_error();
            assert_eq!(refused.raw_os_error(), Some(too_many_links), "{link}");
        }
    }

    #[test]
    fn a_pipe_at_the_name_is_opened_without_waiting_for_somebody_to_write_into_it() {
        let scratch = Scratch::new("disk-pipe");
        let pipe = scratch.path().join("pipe");
        assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        // In a thread of its own: if the open waits, it waits for ever, and the test says so.
        let (say, hear) = mpsc::channel();
        thread::spawn(move || say.send(open_no_link(&pipe)).unwrap());
        let opened = hear.recv_timeout(Duration::from_secs(10)).expect("the open waits");
        assert!(opened.unwrap().metadata().unwrap().file_type().is_fifo());
    }
}
