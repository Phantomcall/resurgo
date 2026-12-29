//! Makes text fit in 80 columns, which every terminal has.

const WIDTH: usize = 80;

/// Breaks a line at spaces where it gets too long. What follows is moved in by `indent`. A single word, such as a path,
/// is never broken, because somebody may want to copy it.
pub(super) fn fit(line: &str, indent: usize) -> String {
    let words = line.trim_start_matches(' ');
    let mut out = " ".repeat(line.len() - words.len());
    let mut column = out.len();
    for (n, word) in words.split(' ').enumerate() {
        let length = word.chars().count();
        if n > 0 && column + 1 + length > WIDTH {
            out += &format!("\n{:indent$}", "");
            column = indent;
        } else if n > 0 {
            out.push(' ');
            column += 1;
        }
        out += word;
        column += length;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn only_a_line_that_is_too_long_is_broken() {
        let exactly = format!("  {} {}", "a".repeat(38), "b".repeat(39));
        assert_eq!(exactly.len(), 80);
        assert_eq!(fit(&exactly, 4), exactly);
        assert_eq!(fit(&format!("{exactly}b c"), 4), format!("  {}\n    {}b c", "a".repeat(38), "b".repeat(39)));
    }

    #[test]
    fn a_path_stays_whole() {
        let path = "/a".repeat(60);
        assert_eq!(fit(&format!("cannot read {path}: why"), 0), format!("cannot read\n{path}:\nwhy"));
    }
}
