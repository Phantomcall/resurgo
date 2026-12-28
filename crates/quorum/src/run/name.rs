//! A run's name: when it was planned, such as r-20261228-143000. Everything that a run makes in the cluster has it.

use jiff::Timestamp;
use jiff::civil::DateTime;

const FORMAT: &str = "r-%Y%m%d-%H%M%S";

/// For a run that begins now.
pub fn new() -> String {
    Timestamp::now().strftime(FORMAT).to_string()
}

/// Whether only Quorum gives such a name. Somebody else's machine may well be called r-something.
pub(super) fn is_a_runs(name: &str) -> bool {
    DateTime::strptime(FORMAT, name).is_ok_and(|time| time.strftime(FORMAT).to_string() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runs_name_is_known_again() {
        assert!(is_a_runs(&new()));
        assert!(is_a_runs("r-20261228-143000"));
        for other in ["shop", "r-shop", "r-2026", "r-20261228-143000-direct", "r-20261328-143000", "r-20261228-1430 0"]
        {
            assert!(!is_a_runs(other), "{other}");
        }
    }
}
