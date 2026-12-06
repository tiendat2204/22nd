//! `22nd-gpui`: the gpui frontend. Shares the data root and the daemon with the egui `22nd`;
//! only one of them runs at a time (the instance lock).

use twenty2nd_core::daemon::wiring::parse_args;
use twenty2nd_gpui::app::{start, Boot};
use twenty2nd_proto::paths::Paths;

fn main() {
    let args = parse_args(std::env::args().skip(1));
    let paths = match Paths::from_env() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("22nd-gpui: cannot locate the data directory: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = paths.ensure() {
        eprintln!("22nd-gpui: cannot create {}: {e}", paths.root.display());
    }
    gpui_platform::application().run(move |cx| start(Boot::production(paths, args), cx));
}
