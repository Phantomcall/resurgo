//! The table of all measurements.

use resurgo_quorum::run::cost::measurement::Case::{Strict, With, Without};
use resurgo_quorum::run::cost::table::table;

use crate::figures;

#[test]
fn the_middle_round_counts_and_the_others_are_shown() {
    let all = [
        figures(Without, 8, 4_000, 4),
        figures(With, 8, 3_800, 4),
        figures(Strict, 8, 25, 600),
        figures(Without, 8, 4_200, 5),
        figures(With, 8, 1_000, 40),
        figures(Strict, 8, 27, 580),
        figures(Without, 8, 100, 3),
        figures(With, 8, 3_840, 5),
        figures(Strict, 8, 24, 1_200),
        // Two rounds have no middle one, and nobody measured the machine alone.
        figures(With, 64, 20_000, 6),
        figures(With, 64, 30_000, 8),
    ];
    let expected = "\
What snapshots cost: 11 measurements of 2 s each, code 332681c

Clients  Case             Writes/s  Lowest-highest   Change    Reply  1 in 100
      8  without Resurgo     2,000      50.0-2,100        -   4.0 ms    4.0 ms
      8  with Resurgo        1,900       500-1,920    -5.0%   5.0 ms    5.0 ms
      8  strict mode          12.5       12.0-13.5   -99.4%   600 ms    600 ms
     64  with Resurgo       12,500   10,000-15,000        -   7.0 ms    7.0 ms
";
    let shown = table(&all);
    assert!(shown.starts_with(expected), "{shown}");
    assert!(shown.lines().all(|line| line.chars().count() <= 80), "{shown}");
    assert_eq!(table(&[]), "Nothing is measured yet.\n");
}
