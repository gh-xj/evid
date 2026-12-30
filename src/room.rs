//! Room for what is big: all that work at once hold only so much of it together, however many
//! they are and however big their things.

use std::cell::Cell;
use std::sync::{Condvar, Mutex, MutexGuard};

/// What is smaller than this is held without asking.
const SMALL: u64 = 2 << 20;
/// There is room for so many bytes. What is bigger gets all of it.
const ALL: u64 = 64 << 20;
/// So many pieces of memory are kept for the next who need some, and none that is smaller.
const KEPT: usize = 32;
const PIECE: usize = 512 << 10;

static TAKEN: Mutex<u64> = Mutex::new(0);
static LEFT: Condvar = Condvar::new();
static SPARE: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

thread_local! {
    /// Whether this thread has some. It gets no more then, and goes on without: two who waited
    /// for what the other one has would wait for ever.
    static HAS: Cell<bool> = const { Cell::new(false) };
}

/// Room for one thing. It is given back when this is dropped.
#[derive(Debug)]
pub struct Room(u64);

impl Room {
    /// Waits until there is room for a thing of so many bytes.
    pub fn take(bytes: u64) -> Room {
        if bytes < SMALL || HAS.replace(true) {
            return Room(0);
        }
        let (bytes, mut taken) = (bytes.min(ALL), taken());
        while *taken + bytes > ALL {
            taken = LEFT.wait(taken).unwrap_or_else(|stopped| stopped.into_inner());
        }
        *taken += bytes;
        Room(bytes)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        if self.0 > 0 {
            HAS.set(false);
            *taken() -= self.0;
            LEFT.notify_all();
        }
    }
}

/// Memory for so many bytes, with nothing in it: that of a big thing which is done with, if some
/// is left that is big enough. The system would keep what is given back to it, for whoever asks for
/// just as much, and of a thousand big things it would keep a thousand pieces.
pub fn memory(bytes: usize) -> Vec<u8> {
    if bytes < PIECE {
        return Vec::with_capacity(bytes);
    }
    let mut spare = lock(&SPARE);
    let fits = spare.iter().enumerate().filter(|(_, piece)| piece.capacity() >= bytes);
    let fits = fits.min_by_key(|(_, piece)| piece.capacity()).map(|(at, _)| at);
    let fits = fits.map(|at| spare.swap_remove(at));
    drop(spare);
    fits.unwrap_or_else(|| Vec::with_capacity(bytes.checked_next_power_of_two().unwrap_or(bytes)))
}

/// Takes back what `memory` gave.
pub fn spare(mut piece: Vec<u8>) {
    let mut spare = lock(&SPARE);
    if piece.capacity() >= PIECE && spare.len() < KEPT {
        piece.clear();
        spare.push(piece);
    }
}

fn taken() -> MutexGuard<'static, u64> {
    lock(&TAKEN)
}

fn lock<T>(all: &'static Mutex<T>) -> MutexGuard<'static, T> {
    all.lock().unwrap_or_else(|stopped| stopped.into_inner())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    use super::*;

    #[test]
    fn no_more_is_held_at_once_than_there_is_room_for_and_nobody_waits_for_ever() {
        let (held, most) = (AtomicU64::new(0), AtomicU64::new(0));
        thread::scope(|scope| {
            for number in 0..24_u64 {
                let (held, most) = (&held, &most);
                scope.spawn(move || {
                    for turn in 0..50 {
                        let bytes = ((number * 7 + turn) % 90) << 20;
                        let _room = Room::take(bytes);
                        // Who has room and asks for more goes on at once.
                        let _more = Room::take(ALL);
                        let counted = if bytes < SMALL { 0 } else { bytes.min(ALL) };
                        let now = held.fetch_add(counted, Ordering::SeqCst) + counted;
                        most.fetch_max(now, Ordering::SeqCst);
                        held.fetch_sub(counted, Ordering::SeqCst);
                    }
                });
            }
        });
        assert!(most.into_inner() <= ALL);
        assert_eq!(*taken(), 0);
    }
}
