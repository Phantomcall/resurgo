//! How a run ended, and the exit code that says so. A script that makes many runs goes by that code.

use anyhow::Result;

use crate::judge::Judgement;

pub struct Ended {
    /// An error means that there is no verdict: something of ours failed, and not Resurgo. When Resurgo fails, that is a
    /// verdict.
    pub verdict: Result<Judgement>,
    /// What went wrong with cleaning up, and what to do about it. The verdict is as good as without it.
    pub left: Option<String>,
}

/// `passed` is `None` if there is no verdict. Something that is left in the cluster comes first, because the next run
/// can't begin before it is gone. The verdict is saved, so nobody needs the code for it.
pub fn code(passed: Option<bool>, left: bool) -> u8 {
    match (left, passed) {
        (true, _) => 3,
        (false, None) => 2,
        (false, Some(false)) => 1,
        (false, Some(true)) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::code;

    #[test]
    fn each_end_has_its_code() {
        assert_eq!([Some(true), Some(false), None].map(|passed| code(passed, false)), [0, 1, 2]);
        assert_eq!([Some(true), Some(false), None].map(|passed| code(passed, true)), [3, 3, 3]);
    }
}
