//! Font bytes and their licences.

use twenty2nd_design::fonts::cap_text;

#[test]
fn cap_text_uppercases() {
    assert_eq!(cap_text("worktrees"), "WORKTREES");
    assert_eq!(cap_text("dự án"), "DỰ ÁN");
}

#[test]
fn licences_present() {
    for text in [
        include_str!("../assets/fonts/OFL-Doto.txt"),
        include_str!("../assets/fonts/OFL-IBMPlexMono.txt"),
    ] {
        assert!(text.contains("SIL OPEN FONT LICENSE"));
    }
}
