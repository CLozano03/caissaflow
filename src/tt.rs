//! Transposition table: one entry per slot, always-replace.

use crate::types::Move;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bound {
    Exact,
    Lower,
    Upper,
}

#[derive(Clone, Copy)]
pub struct Entry {
    key: u64,
    pub mv: Move,
    pub score: i32,
    pub depth: u32,
    pub bound: Bound,
}

const EMPTY: Entry = Entry {
    key: 0,
    mv: Move::NONE,
    score: 0,
    depth: 0,
    bound: Bound::Exact,
};

pub struct Tt {
    slots: Vec<Entry>,
}

impl Tt {
    /// A table of about `mb` megabytes; 0 disables it.
    pub fn new(mb: usize) -> Tt {
        Tt {
            slots: vec![EMPTY; mb * 1024 * 1024 / size_of::<Entry>()],
        }
    }

    pub fn resize(&mut self, mb: usize) {
        *self = Tt::new(mb);
    }

    pub fn clear(&mut self) {
        self.slots.fill(EMPTY);
    }

    fn index(&self, key: u64) -> usize {
        (key % self.slots.len() as u64) as usize
    }

    pub fn probe(&self, key: u64) -> Option<Entry> {
        if self.slots.is_empty() {
            return None;
        }
        Some(self.slots[self.index(key)]).filter(|e| e.key == key)
    }

    pub fn store(&mut self, key: u64, mv: Move, score: i32, depth: u32, bound: Bound) {
        if !self.slots.is_empty() {
            let i = self.index(key);
            self.slots[i] = Entry {
                key,
                mv,
                score,
                depth,
                bound,
            };
        }
    }
}
