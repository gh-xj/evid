//! The bytes on the disk. Nothing in here knows what a layout, a note or a command is: it
//! knows bytes, their hash, names, files and folders. So far it knows the hash.

mod hash;

pub use hash::{Hash, NotAHash, Prefix, hash_stream};
