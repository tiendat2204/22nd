//! Accounts and quota without a UI framework: the panel that runs every `AccountsHome` call
//! off the UI thread, the picker and band state, the Accounts page model, the quota maths and
//! which account each running agent was launched with. Frontends draw them.

pub mod panel;
pub mod quota;
pub mod screen;
pub mod session_accounts;
pub mod view;
