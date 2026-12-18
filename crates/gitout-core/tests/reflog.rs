//! Reading the reflog: everywhere HEAD has been, newest first.

mod common;

use common::*;

#[test]
fn head_history_lists_every_move_newest_first() {
    let t = TestRepo::new();
    let first = t.head();
    let a = t.commit_file("a.txt", "a\n", "add a");
    t.git(&["checkout", "-q", "-b", "side"]);
    t.git(&["reset", "-q", "--hard", &first]);

    let log = t.repo.reflog("HEAD", 100).unwrap();
    let msgs: Vec<&str> = log.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(msgs[0], format!("reset: moving to {first}"));
    assert_eq!(msgs[1], "checkout: moving from main to side");
    assert_eq!(msgs[2], "commit: add a");
    assert_eq!(log[0].id, first);
    assert_eq!(log[1].id, a, "checkout kept HEAD at a");
    assert_eq!(log[2].id, a);
    assert_eq!(log[2].summary, "add a", "the commit's summary");
    assert!(log[0].time > 0);
    assert!(log.iter().all(|e| e.exists));
    assert_eq!(t.repo.reflog("HEAD", 2).unwrap().len(), 2, "limited");
    assert!(t.repo.reflog("refs/heads/nope", 10).unwrap().is_empty());
}
