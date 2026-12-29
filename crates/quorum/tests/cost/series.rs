//! The order of the measurements has to be fair.

use std::collections::BTreeSet;

use resurgo_quorum::run::cost::measurement::Case;
use resurgo_quorum::run::cost::series::{CLIENTS, series};

#[test]
fn three_rounds_put_each_case_in_each_place() {
    let all = series(3);
    assert_eq!(all.len(), 18);
    for clients in CLIENTS {
        let mut places = BTreeSet::new();
        for round in 1..=3 {
            let these = all.iter().filter(|one| (one.round, one.clients) == (round, clients));
            places.extend(these.enumerate().map(|(place, one)| (place, one.case)));
        }
        assert_eq!(places.len(), 9, "{clients} clients: {places:?}");
    }
    // Neither number of clients is always first.
    assert_eq!([0, 6, 12].map(|first| all[first].clients), [8, 64, 8]);
    assert_eq!(all[0].case, Case::Without);
    assert!(series(0).is_empty());
}
