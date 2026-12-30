//! Which measurements are made, and in which order.
//!
//! The rented host is slower at some times than at others. So each case comes first, second and third equally often, and
//! a slow minute can't always hit the same one.

use super::measurement::Case;

/// In strict mode the proxy sends one write after the other, so more clients only wait longer. One number alone would not
/// show that.
pub const CLIENTS: [usize; 2] = [8, 64];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct One {
    /// Counted from 1.
    pub round: u32,
    pub clients: usize,
    pub case: Case,
}

pub fn series(rounds: u32) -> Vec<One> {
    let round = |number: u32| {
        let (mut cases, mut clients) = (Case::ALL, CLIENTS);
        cases.rotate_left(number as usize % Case::ALL.len());
        if number % 2 == 1 {
            clients.reverse();
        }
        clients.into_iter().flat_map(move |clients| cases.map(|case| One { round: number + 1, clients, case }))
    };
    (0..rounds).flat_map(round).collect()
}
