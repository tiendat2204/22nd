//! Lucide icons (ISC; Feather-derived glyphs MIT) as a typed enum over the bundled subset
//! `assets/fonts/lucide-22nd.ttf`.
//!
//! Source: npm `lucide-static@1.73.0` (tarball sha256
//! be3b73fa4fc10727c1c2c21dc11bd8d91a36012ce3aa9436eda4c2020021f4d1), `font/lucide.ttf` (sha256
//! 20213142b8e0c59a2d359be11eadc5c266ce331b682463dafe7b4f2e33432805) and `LICENSE` (as
//! `LICENSE-Lucide.txt`). Code points come from that package's `font/codepoints.json`. Subset with
//! fonttools 4.x:
//!
//! ```text
//! pyftsubset lucide.ttf --unicodes=<the code points below> --no-hinting --desubroutinize \
//!     --output-file=lucide-22nd.ttf
//! python3 -I scripts/patch-lucide-m.py   # U+006D -> glyph 1: gpui skips fonts without "m"
//! ```
//!
//! To add an icon: add a row to [`Icon`]'s table below, re-run the subset with the extra code
//! point and replace the TTF (`tests/icons.rs` checks the font holds exactly this table).

use std::fmt;

macro_rules! icons {
    ($($variant:ident = $cp:literal, $name:literal, $use:literal;)*) => {
        /// One glyph of the Lucide subset. `Display` writes the glyph itself, so an icon can sit
        /// inline in any galley: `format!("{} delete", Icon::Trash2)`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Icon {
            $(#[doc = concat!("`", $name, "`: ", $use, ".")] $variant,)*
        }

        impl Icon {
            /// Every icon in the subset, in the component sheet's order.
            pub const ALL: [Icon; [$(Icon::$variant),*].len()] = [$(Icon::$variant),*];

            /// The glyph's code point (Lucide private-use area).
            pub const fn char(self) -> char {
                match self {
                    $(Icon::$variant => $cp,)*
                }
            }

            /// Lucide's name for the icon (`"trash-2"`).
            pub const fn name(self) -> &'static str {
                match self {
                    $(Icon::$variant => $name,)*
                }
            }
        }
    };
}

icons! {
    Plus = '\u{e13d}', "plus", "new tab / add";
    FolderPlus = '\u{e0d9}', "folder-plus", "add repo";
    GitBranchPlus = '\u{e1f4}', "git-branch-plus", "create worktree";
    GitBranch = '\u{e0e2}', "git-branch", "branch";
    FolderGit2 = '\u{e40a}', "folder-git-2", "worktree";
    Folder = '\u{e0d7}', "folder", "repo / path";
    SquareTerminal = '\u{e20a}', "square-terminal", "shell tab";
    Bot = '\u{e1bb}', "bot", "agent tab";
    Play = '\u{e13c}', "play", "run agent";
    Columns2 = '\u{e098}', "columns-2", "split right";
    Rows2 = '\u{e439}', "rows-2", "split down";
    X = '\u{e1b2}', "x", "close / cancel";
    Trash2 = '\u{e18e}', "trash-2", "delete worktree";
    CircleStop = '\u{e083}', "circle-stop", "kill terminal";
    UserRound = '\u{e468}', "user-round", "account";
    UserPlus = '\u{e1a2}', "user-plus", "add account";
    UserX = '\u{e1a3}', "user-x", "remove account";
    Monitor = '\u{e11d}', "monitor", "system login";
    LogIn = '\u{e10d}', "log-in", "log in";
    LogOut = '\u{e10e}', "log-out", "log out";
    RefreshCw = '\u{e145}', "refresh-cw", "refresh";
    Link2 = '\u{e103}', "link-2", "re-share config";
    TriangleAlert = '\u{e193}', "triangle-alert", "warning";
    Check = '\u{e06c}', "check", "selected / ok";
    CircleCheck = '\u{e226}', "circle-check", "signed in";
    ChevronDown = '\u{e06d}', "chevron-down", "expanded";
    ChevronRight = '\u{e06f}', "chevron-right", "collapsed";
    ChevronUp = '\u{e070}', "chevron-up", "collapse";
    Search = '\u{e151}', "search", "filter branches";
    LoaderCircle = '\u{e10a}', "loader-circle", "busy";
    Unplug = '\u{e45d}', "unplug", "reconnecting";
    OctagonX = '\u{e128}', "octagon-x", "error";
    ArrowUp = '\u{e04a}', "arrow-up", "ahead";
    ArrowDown = '\u{e042}', "arrow-down", "behind";
    Diff = '\u{e30c}', "diff", "file changes";
    Activity = '\u{e038}', "activity", "agent RUN";
    BellDot = '\u{e42b}', "bell-dot", "agent WAIT";
    CircleDashed = '\u{e4b0}', "circle-dashed", "agent IDLE";
    CircleHelp = '\u{e082}', "circle-help", "unknown";
    CornerDownLeft = '\u{e0a1}', "corner-down-left", "confirm";
    Ellipsis = '\u{e0b6}', "ellipsis", "more";
    Settings = '\u{e154}', "settings", "settings";
    PanelLeft = '\u{e12a}', "panel-left", "toggle sidebar";
    Maximize2 = '\u{e113}', "maximize-2", "maximise pane";
    Minimize2 = '\u{e11b}', "minimize-2", "restore pane";
    ChevronsUpDown = '\u{e211}', "chevrons-up-down", "picker";
    Terminal = '\u{e181}', "terminal", "terminal";
    Eye = '\u{e0ba}', "eye", "view";
    Command = '\u{e09a}', "command", "command key";
}

impl fmt::Display for Icon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.char())
    }
}
