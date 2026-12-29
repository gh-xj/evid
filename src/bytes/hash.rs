//! The hash that says which bytes these are: SHA-256, as `shasum -a 256` prints it.

use std::fmt;
use std::io::{self, Read};

use sha2::{Digest, Sha256};

/// How many digits of a hash are shown where all 64 would be too long.
const SHORT: usize = 16;

/// How many bytes of a stream are in memory at a time, however long the stream is.
const BUFFER: usize = 256 * 1024;

/// The SHA-256 of some bytes. There are two ways to come by one: hash the bytes, or read the
/// 64 digits that somebody wrote down. So a `Hash` is never a guess and never half a hash.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hash([u8; 32]);

impl Hash {
    /// The hash of bytes that are in memory.
    pub fn of(bytes: &[u8]) -> Hash {
        Hash(Sha256::digest(bytes).into())
    }

    /// Reads a hash as it is written: 64 digits, `0-9` and `a-f`. Capital letters are refused,
    /// so that one hash has one spelling.
    pub fn parse(text: &str) -> Result<Hash, NotAHash> {
        if text.len() != 64 {
            return Err(NotAHash);
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(text.as_bytes().chunks_exact(2)) {
            let [high, low] = pair else { return Err(NotAHash) };
            *byte = digit(*high)? << 4 | digit(*low)?;
        }
        Ok(Hash(bytes))
    }

    /// Its first 16 digits: how it is shown in short, and enough to look it up by.
    pub fn short(&self) -> Prefix {
        Prefix(self.to_string().chars().take(SHORT).collect())
    }
}

/// All 64 digits.
impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Hash({self})")
    }
}

/// The first digits of a hash, at least one: what a hash is looked up by. One prefix can fit
/// several hashes, and whoever looks one up has to say so when it does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Prefix(String);

impl Prefix {
    /// Reads a prefix as it is written: 1 to 64 digits, `0-9` and `a-f`.
    pub fn parse(text: &str) -> Result<Prefix, NotAHash> {
        if text.is_empty() || text.len() > 64 || text.bytes().any(|byte| digit(byte).is_err()) {
            return Err(NotAHash);
        }
        Ok(Prefix(text.to_owned()))
    }

    /// Whether the hash begins with these digits.
    pub fn fits(&self, hash: &Hash) -> bool {
        hash.to_string().starts_with(&self.0)
    }

    /// The digits, to find a name by that begins with them.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Prefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A text that was to be a hash, or the beginning of one, and is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAHash;

impl fmt::Display for NotAHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a hash is 64 digits, 0-9 and a-f, and its beginning is the first of them")
    }
}

impl std::error::Error for NotAHash {}

fn digit(byte: u8) -> Result<u8, NotAHash> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(NotAHash),
    }
}

/// Hashes all that a source gives, however much that is, and says how many bytes it was.
/// The only error is one of the source itself.
pub fn hash_stream(source: &mut dyn Read) -> io::Result<(Hash, u64)> {
    pour(source, &mut |_| Ok(())).map_err(|spilled| match spilled {
        Spilled::Source(cause) | Spilled::Sink(cause) => cause,
    })
}

/// Which side failed while bytes went from a source into a sink.
pub(super) enum Spilled {
    Source(io::Error),
    Sink(io::Error),
}

/// A hash in the making: the bytes go in piece by piece.
#[derive(Debug, Default)]
pub(super) struct Hashing(Sha256);

impl Hashing {
    pub(super) fn take(&mut self, piece: &[u8]) {
        self.0.update(piece);
    }

    pub(super) fn done(self) -> Hash {
        Hash(self.0.finalize().into())
    }
}

/// Reads a source to its end through one buffer, hands every piece to the sink, and returns
/// the hash and the number of the bytes that the sink was given.
pub(super) fn pour(
    source: &mut dyn Read,
    sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> Result<(Hash, u64), Spilled> {
    let mut buffer = vec![0; BUFFER];
    let mut hashing = Hashing::default();
    let mut size: u64 = 0;
    loop {
        let read = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(again) if again.kind() == io::ErrorKind::Interrupted => continue,
            Err(cause) => return Err(Spilled::Source(cause)),
        };
        // A source that says it gave more than it was asked for is broken. To believe it
        // would be to hash and to store bytes that it never gave.
        let Some(piece) = buffer.get(..read) else {
            let lie = "the source says it gave more bytes than there was room for";
            return Err(Spilled::Source(io::Error::other(lie)));
        };
        hashing.take(piece);
        sink(piece).map_err(Spilled::Sink)?;
        size += read as u64;
    }
    Ok((hashing.done(), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `shasum -a 256` says of nothing, of "abc", and of 4 GiB and one byte of zeros.
    const OF_NOTHING: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    const OF_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const OF_4_GIB_AND_ONE: &str =
        "fbb82f7b353676bb562eb82157fcf0ea42c36492ca13ee56dbf82c08b6802c5c";

    /// A source that gives its bytes in pieces of odd sizes and is interrupted in between.
    struct Stutters<'b> {
        left: &'b [u8],
        turn: usize,
    }

    impl Read for Stutters<'_> {
        fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
            self.turn += 1;
            if self.turn.is_multiple_of(3) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let take = (self.turn % 7 + 1).min(self.left.len()).min(room.len());
            let (now, later) = self.left.split_at(take);
            room[..take].copy_from_slice(now);
            self.left = later;
            Ok(take)
        }
    }

    #[test]
    fn it_is_the_sha256_that_other_programs_compute() {
        assert_eq!(Hash::of(b"").to_string(), OF_NOTHING);
        assert_eq!(Hash::of(b"abc").to_string(), OF_ABC);
        assert_eq!(hash_stream(&mut io::empty()).unwrap(), (Hash::of(b""), 0));
    }

    #[test]
    fn a_stream_has_the_hash_of_its_bytes_however_they_come() {
        let bytes: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let mut source = Stutters { left: &bytes, turn: 0 };
        assert_eq!(hash_stream(&mut source).unwrap(), (Hash::of(&bytes), 100_000));
        // More than one buffer, in pieces as large as the buffer takes.
        let long = vec![7; 3 * BUFFER + 1];
        assert_eq!(hash_stream(&mut &long[..]).unwrap(), (Hash::of(&long), long.len() as u64));
    }

    #[test]
    #[ignore = "long: hashes 4 GiB, about 2 seconds"]
    fn a_stream_longer_than_four_gigabytes_is_counted_and_hashed_right() {
        let len = (1u64 << 32) + 1;
        let (hash, counted) = hash_stream(&mut io::repeat(0).take(len)).unwrap();
        assert_eq!((hash.to_string().as_str(), counted), (OF_4_GIB_AND_ONE, len));
    }

    #[test]
    fn what_is_printed_reads_back_as_the_same_hash() {
        let hash = Hash::of(b"abc");
        assert_eq!(Hash::parse(&hash.to_string()), Ok(hash));
        assert_eq!(format!("{hash:?}"), format!("Hash({OF_ABC})"));
    }

    #[test]
    fn only_64_small_hex_digits_are_a_hash() {
        // The digits of a hash from one place up to another.
        let digits = |from, to| OF_ABC.chars().skip(from).take(to - from).collect::<String>();
        let refused = [
            String::new(),
            digits(0, 8),
            digits(0, 63),
            format!("{OF_ABC}0"),
            OF_ABC.to_uppercase(),
            OF_ABC.replace('b', "g"),
            format!(" {}", digits(1, 64)),
            format!("{}\n", digits(1, 64)),
            format!("sha256:{}", digits(7, 64)),
            // 64 bytes, and fewer letters.
            format!("{}é", digits(2, 64)),
        ];
        for text in refused {
            assert_eq!(Hash::parse(&text), Err(NotAHash), "{text:?}");
        }
    }

    #[test]
    fn a_hash_is_shown_in_short_by_its_first_16_digits() {
        let hash = Hash::of(b"abc");
        assert_eq!(hash.short().to_string(), "ba7816bf8f01cfea");
        assert!(hash.short().fits(&hash));
    }

    #[test]
    fn a_prefix_fits_the_hashes_that_begin_with_it_and_no_others() {
        let (abc, nothing) = (Hash::of(b"abc"), Hash::of(b""));
        for digits in ["b", "ba7", "ba7816bf8f01cfea", OF_ABC] {
            let prefix = Prefix::parse(digits).unwrap();
            assert!(prefix.fits(&abc) && !prefix.fits(&nothing), "{digits}");
            assert_eq!(prefix.as_str(), digits);
        }
        assert!(!Prefix::parse("ba8").unwrap().fits(&abc));
    }

    #[test]
    fn only_1_to_64_small_hex_digits_are_a_prefix() {
        for text in ["", "BA78", "ba 78", "xyz", "é", &format!("{OF_ABC}0")] {
            assert_eq!(Prefix::parse(text), Err(NotAHash), "{text:?}");
        }
    }

    #[test]
    fn an_error_of_the_source_comes_back_as_it_was() {
        struct Breaks;
        impl Read for Breaks {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::ConnectionReset.into())
            }
        }
        let error = hash_stream(&mut Breaks).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
    }

    #[test]
    fn a_source_that_lies_about_how_much_it_gave_is_an_error_and_no_panic() {
        struct Lies;
        impl Read for Lies {
            fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
                Ok(room.len() + 1)
            }
        }
        let error = hash_stream(&mut Lies).unwrap_err();
        assert!(error.to_string().contains("more bytes than there was room for"), "{error}");
    }
}
