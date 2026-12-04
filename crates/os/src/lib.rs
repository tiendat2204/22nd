//! Platform abstraction layer for 22nd: the single place that knows about OS differences.

pub mod job;
pub mod perms;
pub mod which;
pub mod winpath;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    Mac,
    Windows,
}

impl Platform {
    /// The platform this binary was built for (Linux, unsupported, maps to `Mac` rules).
    pub const CURRENT: Platform = if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Mac
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_current_matches_cfg() {
        assert_eq!(Platform::CURRENT == Platform::Windows, cfg!(windows));
    }
}
