//! The few sums the report needs.

/// Median and worst of some measurements. `None` is a run where the thing never happened: it is
/// worse than any number, and it is never left out.
#[derive(Debug, PartialEq, Eq)]
pub struct Spread {
    pub median: Option<u64>,
    pub worst: Option<u64>,
}

pub fn spread(values: impl IntoIterator<Item = Option<u64>>) -> Option<Spread> {
    let mut values: Vec<_> = values.into_iter().collect();
    values.sort_by_key(|v| (v.is_none(), *v));
    let worst = *values.last()?;
    let (low, high) = (values[(values.len() - 1) / 2], values[values.len() / 2]);
    let median = low.zip(high).map(|(low, high)| low.midpoint(high));
    Some(Spread { median, worst })
}

/// `11170` becomes `11.2 s`.
pub fn seconds(ms: u64) -> String {
    let tenths = (ms + 50) / 100;
    format!("{}.{} s", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_of_odd_and_even_counts() {
        assert_eq!(spread([Some(3), Some(1), Some(2)]), Some(Spread { median: Some(2), worst: Some(3) }));
        assert_eq!(
            spread([Some(10), Some(20), Some(40), Some(30)]),
            Some(Spread { median: Some(25), worst: Some(40) })
        );
        assert_eq!(spread([]), None);
    }

    #[test]
    fn a_run_that_never_came_back_is_the_worst() {
        assert_eq!(spread([None, Some(1), Some(2)]), Some(Spread { median: Some(2), worst: None }));
        assert_eq!(spread([None, Some(1)]), Some(Spread { median: None, worst: None }));
    }

    #[test]
    fn seconds_round_to_a_tenth() {
        assert_eq!(seconds(0), "0.0 s");
        assert_eq!(seconds(11_149), "11.1 s");
        assert_eq!(seconds(11_170), "11.2 s");
        assert_eq!(seconds(9_950), "10.0 s");
    }
}
