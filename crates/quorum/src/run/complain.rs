//! Shows an error, and what to do about it. That is always its last line, or the last one of each thing in a list, and
//! begins with "Next:". The commands in it are for the repository's folder.

use anyhow::{Error, anyhow};

use super::fit::fit;

pub fn complain(error: &Error) {
    eprintln!("{}", shown(error));
}

fn shown(error: &Error) -> String {
    let text = format!("Error: {error:#}");
    let indent = |line: &str| match line.trim_start() {
        item if item.starts_with("- ") => 2,
        next => line.len() - next.len(),
    };
    text.lines().map(|line| fit(line, indent(line))).collect::<Vec<_>>().join("\n")
}

/// Says what to do about an error that doesn't say it itself.
pub fn advise(error: Error, next: &str) -> Error {
    let text = format!("{error:#}");
    if text.contains("Next: ") { error } else { anyhow!("{text}\nNext: {next}") }
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::{advise, shown};

    #[test]
    fn an_error_says_once_what_to_do() {
        let error = advise(anyhow!("no answer").context("cannot ask"), "try again");
        assert_eq!(shown(&error), "Error: cannot ask: no answer\nNext: try again");
        assert_eq!(shown(&advise(error, "give up")), "Error: cannot ask: no answer\nNext: try again");
    }

    #[test]
    fn a_long_list_fits() {
        let long = "word ".repeat(20);
        let error = anyhow!("not ready:\n- {long}\n  Next: scripts/power on ctl-0\n- short");
        let expected = format!(
            "Error: not ready:\n- {}\n  {}\n  Next: scripts/power on ctl-0\n- short",
            "word ".repeat(15).trim_end(),
            "word ".repeat(5)
        );
        assert_eq!(shown(&error), expected);
    }
}
