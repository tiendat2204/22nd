//! zsh `ZDOTDIR` wrapper (Track W).
//!
//! 22nd starts zsh with `ZDOTDIR=<root>/shell/zsh`. zsh reads that dir's `.zshenv`, which
//! restores the owner's `ZDOTDIR` (saved in [`USER_ZDOTDIR_ENV`]) so the rest of the startup
//! files come from the owner's usual place, then installs a `precmd` hook that puts
//! [`SHIM_DIR_ENV`] back at the front of `path` before every prompt, after the owner's rc files
//! (and `path_helper`) have reordered it.
//!
//! v2: with `TWENTY2ND_SHELL_MARKS=1` (set by core's `feature_env` when the shell-marks
//! feature is on; the wrapper reads and unsets it) the same startup also installs prompt marks:
//! `precmd` emits OSC 133 `D;<status>` (only after a command ran) and OSC 7
//! (`file://localhost<percent-encoded $PWD>`), and wraps `PS1` in `%{..133;A..%}` / `%{..133;B..%}`
//! afresh on every `precmd`; `preexec` emits 133 `C`. Both hooks re-assert their position last.
//! On every prompt the owner's `PS1` and hooks are checked, and the marks stand down (no double
//! emit) once something else emits OSC 133. Without the variable the script is the v1 one.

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
  unset TWENTY2ND_SHELL_MARKS   # read once; children (and nested shells) do not see it
  typeset -g _twenty2nd_ae=; [[ -o allexport ]] && _twenty2nd_ae=1
  builtin setopt noallexport   # the owner's allexport must not export our variables
  typeset -g +x _twenty2nd_off= _twenty2nd_ran=
  typeset -g +x _twenty2nd_a=$'%{\e]133;A;aid=22nd\a%}' _twenty2nd_b=$'%{\e]133;B;aid=22nd\a%}'   # `aid=22nd` tells our marks from the owner's
  _twenty2nd_marks_precmd() {
    builtin local st=$?
    builtin setopt localoptions extendedglob noshwordsplit noallexport
    builtin local LC_ALL=C
    # our marks carry `aid=22nd`: take them out wherever they are (a venv or conda prompt may
    # have been put in front of or behind them), then judge what is left
    PS1=${PS1//"$_twenty2nd_a"/}
    PS1=${PS1//"$_twenty2nd_b"/}
    # the owner already emits 133 (prompt marks in PS1, or a known integration hook): stand down
    if [[ $PS1 == *$'\e]133;'* || -n ${(M)precmd_functions:#(__vsc_*|_ghostty_*|iterm2_*|__wezterm_*|_kitty_*|_ksi_*)} ]]; then
      _twenty2nd_off=1
      precmd_functions=(${precmd_functions:#_twenty2nd_marks_precmd})
      preexec_functions=(${preexec_functions:#_twenty2nd_marks_preexec})
      return
    fi
    precmd_functions=(${precmd_functions:#_twenty2nd_marks_precmd} _twenty2nd_marks_precmd)   # stay last
    # output may still be captured (p10k instant prompt): leave the prompt unmarked this time
    [[ -t 1 ]] || return
    builtin local out=
    if [[ -n $_twenty2nd_ran ]]; then out=$'\e]133;D;'$st$'\a'; fi
    _twenty2nd_ran=
    out+=$'\e]7;file://localhost'${PWD//(#m)[^A-Za-z0-9_.~\/-]/%${(l:2::0:)$(( [##16] #MATCH ))}}$'\a'
    if [[ -o promptpercent ]]; then
      PS1=$_twenty2nd_a$PS1$_twenty2nd_b   # A and B always travel with the prompt
    else
      out+=$'\e]133;A;aid=22nd\a'
    fi
    builtin print -rn -- $out
  }
  _twenty2nd_marks_preexec() {
    builtin setopt localoptions noallexport
    _twenty2nd_ran=1
    [[ -t 1 ]] && builtin print -rn -- $'\e]133;C\a'
    preexec_functions=(${preexec_functions:#_twenty2nd_marks_preexec} _twenty2nd_marks_preexec)
  }
  autoload -Uz add-zsh-hook
  add-zsh-hook precmd _twenty2nd_marks_precmd
  add-zsh-hook preexec _twenty2nd_marks_preexec
  [[ -n $_twenty2nd_ae ]] && builtin setopt allexport
  unset _twenty2nd_ae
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
