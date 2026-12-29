//! Tells the person at the terminal how far the run is.

use std::io::stdout;

use jiff::ZonedDateTime;

use super::fit::fit;

/// How something stands out, where the terminal can show it. The words alone have to say it too.
#[derive(Clone, Copy)]
pub enum Tone {
    Strong,
    Good,
    Bad,
}

pub fn say(text: &str) {
    let time = ZonedDateTime::now().strftime("[%H:%M:%S] ").to_string();
    println!("{}", fit(&format!("{time}{text}"), time.len()));
}

/// The heading of a part of `quorum demo`.
pub(super) fn part(number: u8, title: &str) {
    println!("\n{}", paint(Tone::Strong, &format!("{number}. {title}")));
}

pub fn paint(tone: Tone, text: &str) -> String {
    let code = match tone {
        Tone::Strong => "1",
        Tone::Good => "1;32",
        Tone::Bad => "1;31",
    };
    if resurgo_report::colour(&stdout()) { format!("\x1b[{code}m{text}\x1b[0m") } else { text.to_owned() }
}
