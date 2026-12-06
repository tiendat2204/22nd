//! The Lucide subset: one typed `Icon` per glyph.

use std::collections::BTreeSet;

use twenty2nd_design::icons::Icon;

#[test]
fn icon_table_is_the_readme_set() {
    assert_eq!(Icon::ALL.len(), 49);
    let names: BTreeSet<_> = Icon::ALL.iter().map(|i| i.name()).collect();
    let chars: BTreeSet<_> = Icon::ALL.iter().map(|i| i.char()).collect();
    assert_eq!(names.len(), 49, "names unique");
    assert_eq!(chars.len(), 49, "code points unique");
    for icon in Icon::ALL {
        assert!(
            ('\u{e000}'..='\u{f8ff}').contains(&icon.char()),
            "{icon:?} is in the private-use area"
        );
    }
    // Spot checks against lucide-static 1.73.0 font/codepoints.json (and the README).
    assert_eq!(Icon::Trash2.char(), '\u{e18e}');
    assert_eq!(Icon::GitBranch.char(), '\u{e0e2}');
    assert_eq!(Icon::GitBranchPlus.name(), "git-branch-plus");
    assert_eq!(Icon::LoaderCircle.char(), '\u{e10a}');
    assert_eq!(Icon::Settings.char(), '\u{e154}');
    assert_eq!(Icon::Command.name(), "command");
    assert_eq!(Icon::Play.to_string(), "\u{e13c}");
}

#[test]
fn lucide_licence_present() {
    let text = include_str!("../assets/fonts/LICENSE-Lucide.txt");
    assert!(text.contains("ISC License"));
    assert!(text.contains("Lucide"));
}
