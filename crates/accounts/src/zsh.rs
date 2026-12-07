//! zsh `ZDOTDIR` wrapper (Track W).
//!
//! 22nd starts zsh with `ZDOTDIR=<root>/shell/zsh`. zsh reads that dir's `.zshenv`, which
//! restores the owner's `ZDOTDIR` (saved in [`USER_ZDOTDIR_ENV`]) so the rest of the startup
//! files come from the owner's usual place, then installs a `precmd` hook that puts
//! [`SHIM_DIR_ENV`] back at the front of `path` before every prompt, after the owner's rc files
//! (and `path_helper`) have reordered it.
//!
//! v2: with `TWENTY2ND_SHELL_MARKS=1` (set by core's `feature_env` when the shell-marks
//! feature is on) the same startup also installs prompt marks: `precmd` emits OSC 133 `D;<status>`
//! (only after a command ran), OSC 7 (`file://localhost<percent-encoded $PWD>`) and 133 `A`; a
//! `%{..133;B..%}` suffix is re-applied to `PS1` on every `precmd`; `preexec` emits 133 `C`.
//! Both hooks re-assert their position last. The marks stay off (no double emit) when the
//! owner's own setup already emits OSC 133. Without the variable the script is the v1 one.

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
    r#"# 22nd zsh wrapper v2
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
if [[ ${TWENTY2ND_SHELL_MARKS-} == 1 ]]; then
  _twenty2nd_b=$'%{\e]133;B\a%}'
  _twenty2nd_marks_first() {   # first hook: keeps the status of the command that just ran
    _twenty2nd_status=$?
    precmd_functions=(_twenty2nd_marks_first ${precmd_functions:#_twenty2nd_marks_first})
  }
  _twenty2nd_marks_precmd() {
    setopt localoptions extendedglob noshwordsplit
    local LC_ALL=C
    if [[ -z ${_twenty2nd_off-} && -z ${_twenty2nd_seen-} ]]; then
      _twenty2nd_seen=1   # first prompt, before our suffix exists: does the owner emit 133?
      if [[ $PS1 == *'133;'* || -n ${(M)precmd_functions:#(__vsc_*|_ghostty_*|iterm2_*|__wezterm_*|_kitty_*)} ]]; then
        _twenty2nd_off=1
      fi
    fi
    if [[ -n ${_twenty2nd_off-} ]]; then
      precmd_functions=(${precmd_functions:#_twenty2nd_marks_(first|precmd)})
      preexec_functions=(${preexec_functions:#_twenty2nd_marks_preexec})
      return
    fi
    PS1=${PS1%"$_twenty2nd_b"}   # drop our suffix; the owner's setup may have rebuilt PS1
    local out=
    if [[ -n ${_twenty2nd_ran-} ]]; then out=$'\e]133;D;'$_twenty2nd_status$'\a'; fi
    _twenty2nd_ran=
    out+=$'\e]7;file://localhost'${PWD//(#m)[^A-Za-z0-9_.~\/-]/%${(l:2::0:)$(( [##16] #MATCH ))}}$'\a'
    out+=$'\e]133;A\a'
    print -rn -- $out
    PS1=$PS1$_twenty2nd_b
    precmd_functions=(${precmd_functions:#_twenty2nd_marks_precmd} _twenty2nd_marks_precmd)   # stay last
  }
  _twenty2nd_marks_preexec() {
    _twenty2nd_ran=1
    print -rn -- $'\e]133;C\a'
    preexec_functions=(${preexec_functions:#_twenty2nd_marks_preexec} _twenty2nd_marks_preexec)
  }
  autoload -Uz add-zsh-hook
  add-zsh-hook precmd _twenty2nd_marks_first
  add-zsh-hook precmd _twenty2nd_marks_precmd
  add-zsh-hook preexec _twenty2nd_marks_preexec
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
