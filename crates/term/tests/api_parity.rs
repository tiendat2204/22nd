//! Every method the app and daemon call on `Session` exists, with one signature, on every
//! platform. Compile-only: the bindings are never called.
#![allow(clippy::type_complexity)]

use std::time::Duration;

use twenty2nd_term::program::{ProgramView, TermNotice};
use twenty2nd_term::{
    CommandSpec, EngineKind, Exit, Match, Screen, SearchOpts, Session, ShellState, Size, TermEvent,
};

#[test]
fn session_api_has_the_same_shape_on_every_platform() {
    let _: fn(CommandSpec, Size) -> anyhow::Result<Session> = Session::spawn;
    let _: fn(&Session, &[u8]) -> anyhow::Result<()> = Session::write;
    let _: fn(&Session, Size) -> anyhow::Result<()> = Session::resize;
    let _: fn(&Session) -> Screen = Session::screen;
    let _: fn(&Session, i32) = Session::scroll;
    let _: fn(&Session, &str, SearchOpts) -> Vec<Match> = Session::search;
    let _: for<'a> fn(
        &Session,
        &str,
        SearchOpts,
        &'a dyn Fn() -> bool,
    ) -> Option<(Vec<Match>, u64)> = Session::search_until;
    let _: fn(&Session) -> u64 = Session::scrolled_rows;
    let _: fn(&Session) -> usize = Session::history_size;
    let _: fn(&Session, i32) = Session::scroll_to;
    let _: fn(&Session) -> (Screen, u64) = Session::screen_counted;
    let _: fn(&Session, i32, u32) = Session::scroll_to_since;
    let _: fn(&Session) -> Option<Exit> = Session::exited;
    let _: fn(&Session) -> Option<i32> = Session::pid;
    let _: fn(&Session) -> Option<i32> = Session::foreground_pgid;
    let _: fn(&Session) -> Option<String> = Session::title;
    let _: fn(&Session) -> ShellState = Session::shell_state;
    let _: fn(&Session) -> Option<ProgramView> = Session::program;
    let _: fn(&Session) -> Option<String> = Session::cwd;
    let _: fn(&Session) -> Vec<TermNotice> = Session::take_notices;
    let _: fn(&Session) -> u64 = Session::report_gen;
    let _: fn(&Session) = Session::drop_live_records;
    let _: fn(&Session, i8) -> bool = Session::jump_prompt;
    let _: fn(&Session) -> EngineKind = Session::engine;
    let _: fn() -> EngineKind = twenty2nd_term::engine_for_new_sessions;
    let _: fn(&Session, Box<dyn Fn(TermEvent) + Send + Sync>) = Session::set_event_hook;
    let _: fn(&Session, Box<dyn Fn() + Send + Sync>) = Session::set_wakeup;
    let _: fn(&Session, Duration) -> bool = twenty2nd_term::kill::terminate_session;
    let _: fn() -> CommandSpec = CommandSpec::default_shell;
}
