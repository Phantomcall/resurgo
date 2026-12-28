//! Reads good histories and logs, then ones that are damaged in one way each. Every damage has to be refused, with a
//! message that says where it is.

use resurgo_quorum::history::{Answer, Call, Stored, Totals, calls, stored};

/// Two clients. c1's second write got no answer the first time, so it was sent again.
const GOOD: [&str; 5] = [
    r#"{"run":"r-1","client":"c1","seq":1,"op":"write","start_ns":10,"end_ns":20,"result":"ok","index":0}"#,
    r#"{"run":"r-1","client":"c2","seq":1,"op":"write","start_ns":12,"end_ns":22,"result":"failed","index":null}"#,
    r#"{"run":"r-1","client":"c1","seq":2,"op":"write","start_ns":21,"end_ns":30,"result":"unknown","index":null}"#,
    r#"{"run":"r-1","client":"c1","seq":2,"op":"write","start_ns":31,"end_ns":40,"result":"ok","index":1}"#,
    r#"{"run":"r-1","client":"c2","seq":1,"op":"write","start_ns":32,"end_ns":41,"result":"ok","index":2}"#,
];

/// What the clients counted while they made the good history.
const COUNTED: Totals = Totals { confirmed: 3, failed: 1, unknown: 1 };

fn read(lines: &[&str]) -> Result<Vec<Call>, String> {
    read_counted(COUNTED, lines)
}

fn read_counted(counted: Totals, lines: &[&str]) -> Result<Vec<Call>, String> {
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    calls("history.jsonl", "r-1", counted, text.as_bytes()).map_err(|damage| damage.to_string())
}

/// What is said about the good history when `from` is replaced by `to` in one line.
fn refused(line: usize, from: &str, to: &str) -> String {
    let changed = GOOD[line - 1].replacen(from, to, 1);
    assert_ne!(changed, GOOD[line - 1], "the test changed nothing");
    let mut lines = GOOD;
    lines[line - 1] = &changed;
    read(&lines).unwrap_err()
}

#[test]
fn a_good_history_is_read_in_order() {
    let read = read(&GOOD).unwrap();
    let first = Call { client: "c1".into(), seq: 1, start_ns: 10, end_ns: 20, answer: Answer::Confirmed { index: 0 } };
    assert_eq!(read[0], first);
    let answers: Vec<_> = read.iter().map(|call| (call.client.as_str(), call.seq, call.answer)).collect();
    assert_eq!(
        answers,
        [
            ("c1", 1, Answer::Confirmed { index: 0 }),
            ("c2", 1, Answer::Failed),
            ("c1", 2, Answer::Unknown),
            ("c1", 2, Answer::Confirmed { index: 1 }),
            ("c2", 1, Answer::Confirmed { index: 2 }),
        ]
    );
}

#[test]
fn an_empty_history_is_not_damaged() {
    assert_eq!(read_counted(Totals::default(), &[]), Ok(vec![]));
}

#[test]
fn a_damaged_line_is_refused() {
    assert_eq!(refused(3, r#""seq":2,"#, ""), "history.jsonl, line 3: not in the agreed format: missing field `seq`");
    assert_eq!(
        refused(2, r#","index":null"#, ""),
        "history.jsonl, line 2: not in the agreed format: missing field `index`"
    );
    assert!(refused(1, r#""op":"write""#, r#""op":"delete""#).contains("unknown variant `delete`"));
    assert!(refused(1, r#""result":"ok""#, r#""result":"fine""#).contains("unknown variant `fine`"));
    assert!(read(&[GOOD[0], ""]).unwrap_err().starts_with("history.jsonl, line 2: not in the agreed format"));
    let not_text = calls("history.jsonl", "r-1", COUNTED, &b"\xff\xfe\n"[..]).unwrap_err();
    assert!(not_text.to_string().starts_with("history.jsonl, line 1: cannot read it"), "{not_text}");
}

#[test]
fn a_file_that_was_cut_off_is_refused() {
    let whole = GOOD.map(|line| format!("{line}\n")).concat();
    // Even when only the newline is gone: the writer was stopped, so later calls may be missing too.
    for cut in [1, 30] {
        let damage = calls("history.jsonl", "r-1", COUNTED, &whole.as_bytes()[..whole.len() - cut]).unwrap_err();
        assert_eq!(damage.place, "history.jsonl, line 5");
        assert!(damage.what.contains("ends in the middle of this line"), "{damage}");
    }
}

#[test]
fn a_missing_line_is_noticed() {
    let [first, failed, unknown, second, last] = GOOD;
    assert_eq!(
        read(&[failed, unknown, second, last]).unwrap_err(),
        "history.jsonl, line 2: c1 sent write 2 when write 1 was due, so lines are missing"
    );
    // A confirmed write is sent only once.
    assert_eq!(
        read(&[first, first]).unwrap_err(),
        "history.jsonl, line 2: c1 sent write 1 when write 2 was due, so lines are missing"
    );
    // A write that was not confirmed is always tried again.
    assert!(refused(4, r#""seq":2"#, r#""seq":3"#).contains("c1 sent write 3 when write 2 was due"));
}

/// Every line in these is good, and so is their order. Only the count shows that some are gone.
#[test]
fn a_history_that_looks_whole_is_counted() {
    let [first, failed, unknown, second, last] = GOOD;
    assert_eq!(
        read(&[first, failed, unknown, second]).unwrap_err(),
        "history.jsonl: it has 2 confirmed, 1 failed, 1 unknown, but the clients counted 3 confirmed, 1 failed, 1 unknown"
    );
    let without_c2 = read(&[first, unknown, second]).unwrap_err();
    assert!(without_c2.contains("it has 2 confirmed, 0 failed, 1 unknown"), "{without_c2}");
    // Calls that were not confirmed count too. An unknown one may explain a write that the service has.
    let without_failed = read(&[first, unknown, second, last]).unwrap_err();
    assert!(without_failed.contains("it has 3 confirmed, 0 failed, 1 unknown"), "{without_failed}");
    let without_unknown = read(&[first, failed, second, last]).unwrap_err();
    assert!(without_unknown.contains("it has 3 confirmed, 1 failed, 0 unknown"), "{without_unknown}");
    // More lines than calls are as wrong as fewer.
    assert!(read_counted(Totals { confirmed: 2, ..COUNTED }, &GOOD).is_err());
    assert!(read(&[]).is_err());
}

#[test]
fn a_line_that_contradicts_itself_is_refused() {
    assert!(refused(1, r#""index":0"#, r#""index":null"#).contains("is confirmed, but has no index"));
    assert!(refused(2, r#""index":null"#, r#""index":7"#).contains("is not confirmed, but has an index"));
    assert!(refused(3, r#""index":null"#, r#""index":7"#).contains("is not confirmed, but has an index"));
    assert_eq!(refused(2, "r-1", "r-2"), "history.jsonl, line 2: it belongs to run r-2, not r-1");
}

#[test]
fn a_clock_that_was_set_back_is_noticed() {
    assert!(refused(1, r#""end_ns":20"#, r#""end_ns":9"#).contains("the call ends before it starts"));
    assert!(refused(4, r#""start_ns":31"#, r#""start_ns":29"#).contains("c1 made this call before its last one ended"));
    // Calls of different clients overlap all the time.
    assert!(read(&GOOD).is_ok());
}

/// Its texts are 8 bytes long.
const LOG: &str =
    r#"[{"index":0,"client":"c1","seq":1,"value":"c1-1-xxx"},{"index":1,"client":"c2","seq":1,"value":"c2-1-xxx"}]"#;

fn log_refused(from: &str, to: &str) -> String {
    let changed = LOG.replacen(from, to, 1);
    assert_ne!(changed, LOG, "the test changed nothing");
    stored("stored.json", 8, &changed).unwrap_err().to_string()
}

#[test]
fn a_good_log_is_read() {
    let write = |index, client: &str, seq| Stored { index, client: client.into(), seq, intact: true };
    assert_eq!(stored("stored.json", 8, LOG).unwrap(), [write(0, "c1", 1), write(1, "c2", 1)]);
    assert_eq!(stored("stored.json", 8, "[]").unwrap(), []);
}

/// The file is good, so it is read. What the service did to the write is for the checks to judge.
#[test]
fn a_write_with_the_wrong_text_is_marked() {
    // Other data, another write's text, one letter changed, cut short, and too long.
    for wrong in ["garbage", "c1-1-xxx", "c2-1-xxy", "c2-1-xx", "c2-1-xxxx", ""] {
        let changed = LOG.replacen("c2-1-xxx", wrong, 1);
        let intact: Vec<_> = stored("stored.json", 8, &changed).unwrap().iter().map(|write| write.intact).collect();
        assert_eq!(intact, [true, false], "with the text {wrong:?}");
    }
    // A name that is already longer than the texts should be is not filled up.
    let short = LOG.replace("xxx", "");
    assert!(stored("stored.json", 4, &short).unwrap().iter().all(|write| write.intact));
}

#[test]
fn a_damaged_log_is_refused() {
    assert_eq!(log_refused(r#""index":1"#, r#""index":2"#), "stored.json, write 1: it has index 2");
    assert_eq!(log_refused(r#""index":0"#, r#""index":1"#), "stored.json, write 0: it has index 1");
    assert_eq!(log_refused("c2", "c1"), "stored.json, write 1: write 1 of c1 is stored twice");
    assert!(log_refused(r#","seq":1"#, "").ends_with("not in the agreed format: missing field `seq`"));
    assert!(log_refused(r#","value":"c1-1-xxx""#, "").ends_with("not in the agreed format: missing field `value`"));
    assert!(log_refused("]", "").starts_with("stored.json, column "));
}
