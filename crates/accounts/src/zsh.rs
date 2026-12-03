//! zsh `ZDOTDIR` wrapper (Track W).
//!
//! 22nd starts zsh with `ZDOTDIR=<root>/shell/zsh`. zsh reads that dir's `.zshenv`, which
//! restores the owner's `ZDOTDIR` (saved in [`USER_ZDOTDIR_ENV`]) so the rest of the startup
//! files come from the owner's usual place, then installs a `precmd` hook that puts
//! [`SHIM_DIR_ENV`] back at the front of `path` before every prompt, after the owner's rc files
//! (and `path_helper`) have reordered it.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use crate::layout::Layout;
use crate::model::AccountError;
use crate::shim::write_if_changed;

/// The shim dir the precmd hook keeps first on `PATH`.
pub const SHIM_DIR_ENV: &str = "TWENTY2ND_SHIM_DIR";
/// The owner's own `ZDOTDIR` (unset or empty when they had none).
pub const USER_ZDOTDIR_ENV: &str = "TWENTY2ND_USER_ZDOTDIR";

/// Contents of `<root>/shell/zsh/.zshenv`.
pub fn zshenv_script() -> String {
    r#"# 22nd zsh wrapper v1
if [[ -n ${TWENTY2ND_USER_ZDOTDIR-} ]]; then ZDOTDIR=$TWENTY2ND_USER_ZDOTDIR; else unset ZDOTDIR; fi
unset TWENTY2ND_USER_ZDOTDIR
[[ -r ${ZDOTDIR:-$HOME}/.zshenv ]] && source ${ZDOTDIR:-$HOME}/.zshenv
if [[ -n ${TWENTY2ND_SHIM_DIR-} ]]; then
  _twenty2nd_path() {
    path=("$TWENTY2ND_SHIM_DIR" ${path:#$TWENTY2ND_SHIM_DIR})
    precmd_functions=(${precmd_functions:#_twenty2nd_path} _twenty2nd_path)   # stay last
  }
  autoload -Uz add-zsh-hook && add-zsh-hook precmd _twenty2nd_path
fi
"#
    .to_owned()
}

/// Writes `<root>/shell/zsh/.zshenv` (0644) when its content differs.
pub fn install_zsh(layout: &Layout) -> Result<(), AccountError> {
    let dir = layout.zsh_dir();
    fs::create_dir_all(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
    write_if_changed(&dir.join(".zshenv"), &zshenv_script(), 0o644)
}
