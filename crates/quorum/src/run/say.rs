//! Tells the person at the terminal how far the run is.

use jiff::ZonedDateTime;

pub fn say(text: &str) {
    println!("[{}] {text}", ZonedDateTime::now().strftime("%H:%M:%S"));
}
