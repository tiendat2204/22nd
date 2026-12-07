//! Layout rebuild (R2 plan, R6 flow): after a daemon restart or a reboot the saved layout is
//! kept and each pane gets a fresh shell in its last directory (`LayoutFile::pane_cwd`). Off
//! (`Features::rebuild_layout`): today's code path.
//!
//! Scaffold (A0): empty; R2 / R6 fill it.
