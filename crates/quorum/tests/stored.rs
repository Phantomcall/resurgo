//! Reads a good log of the service, then damaged files, which have to be refused, and good files of a service that did
//! something wrong, which have to be read as they are.

use resurgo_quorum::stored::{self, Stored};

/// Its texts are 8 bytes long.
const LOG: &str =
    r#"[{"index":0,"client":"c1","seq":1,"value":"c1-1-xxx"},{"index":1,"client":"c2","seq":1,"value":"c2-1-xxx"}]"#;

fn log_refused(from: &str, to: &str) -> String {
    let changed = LOG.replacen(from, to, 1);
    assert_ne!(changed, LOG, "the test changed nothing");
    stored::read("stored.json", 8, &changed).unwrap_err().to_string()
}

#[test]
fn a_good_log_is_read() {
    let write = |index, client: &str, seq| Stored { index, client: client.into(), seq, intact: true };
    assert_eq!(stored::read("stored.json", 8, LOG).unwrap(), [write(0, "c1", 1), write(1, "c2", 1)]);
    assert_eq!(stored::read("stored.json", 8, "[]").unwrap(), []);
}

/// The file is good, so it is read. What the service did to the write is for the checks to judge.
#[test]
fn a_write_with_the_wrong_text_is_marked() {
    // Other data, another write's text, one letter changed, cut short, and too long.
    for wrong in ["garbage", "c1-1-xxx", "c2-1-xxy", "c2-1-xx", "c2-1-xxxx", ""] {
        let changed = LOG.replacen("c2-1-xxx", wrong, 1);
        let intact: Vec<_> =
            stored::read("stored.json", 8, &changed).unwrap().iter().map(|write| write.intact).collect();
        assert_eq!(intact, [true, false], "with the text {wrong:?}");
    }
    // A name that is already longer than the texts should be is not filled up.
    let short = LOG.replace("xxx", "");
    assert!(stored::read("stored.json", 4, &short).unwrap().iter().all(|write| write.intact));
}

/// An index that is missing and a write that is stored twice are the service's doing, so the judge has to see them.
#[test]
fn what_the_service_did_wrong_is_read() {
    let read = |text: &str| stored::read("stored.json", 8, text).unwrap();
    let gap = read(&LOG.replace(r#""index":1"#, r#""index":2"#));
    assert_eq!(gap.iter().map(|write| write.index).collect::<Vec<_>>(), [0, 2]);
    let twice = read(&LOG.replace("c2", "c1"));
    assert_eq!((&twice[1].client, twice[1].seq, twice[1].intact), (&twice[0].client, twice[0].seq, true));
}

#[test]
fn a_damaged_log_is_refused() {
    assert!(log_refused(r#","seq":1"#, "").ends_with("not in the agreed format: missing field `seq`"));
    assert!(log_refused(r#","value":"c1-1-xxx""#, "").ends_with("not in the agreed format: missing field `value`"));
    assert!(log_refused("]", "").starts_with("stored.json, column "));
}
