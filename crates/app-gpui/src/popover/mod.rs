//! The status line's and the sidebar's popovers, on the kit's [`crate::kit::popover`]: the ⚙
//! "Accounts & quota" popover ([`quota::QuotaPopover`]) and the notify chip's menu
//! ([`chip_menu::chip_menu`]).

pub mod chip_menu;
pub mod quota;

pub use quota::{PopoverEvent, QuotaPopover};
