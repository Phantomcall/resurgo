//! Reads what the clients were told: the test history, one line for each call. The direct writes are kept in the same
//! format, and [`line`] makes their lines.
//!
//! A line has to pass three checks, each in a file of its own: it is in the agreed format (`line`), it follows its
//! client's last call (`order`), and at the end the calls add up to what the clients counted (`totals`).

mod call;
mod line;
mod order;
mod totals;

use std::io::BufRead;

pub use call::{Answer, Call};
pub use line::line;
pub use totals::Totals;

use crate::damage::Damage;
use order::Order;

/// Reads the history of one run, in the order it was written. `file` is its name, for messages.
///
/// `counted` is what the load clients said they did. They say it only when they ended properly, so without it there is
/// nothing to judge. A history that lost its end, or all lines of one client, looks whole. Only the count shows it.
///
/// An empty history is not damaged. It says that nobody wrote anything, and what that proves is not decided here.
pub fn read(file: &str, run: &str, counted: Totals, mut text: impl BufRead) -> Result<Vec<Call>, Damage> {
    let mut calls = Vec::new();
    let mut found = Totals::default();
    let mut order = Order::default();
    let mut line = String::new();
    for number in 1_u64.. {
        let damage = |what| Damage { place: format!("{file}, line {number}"), what };
        line.clear();
        if text.read_line(&mut line).map_err(|error| damage(format!("cannot read it: {error}")))? == 0 {
            break;
        }
        // The clients end every line, so whoever wrote this one was stopped before it was done.
        if !line.ends_with('\n') {
            return Err(damage("the file ends in the middle of this line, so calls may be missing".into()));
        }
        let call = line::parse(&line, run).map_err(damage)?;
        order.follow(&call).map_err(damage)?;
        found.add(call.answer);
        calls.push(call);
    }
    if found != counted {
        return Err(Damage { place: file.into(), what: format!("it has {found}, but the clients counted {counted}") });
    }
    Ok(calls)
}
