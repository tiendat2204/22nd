//! Function → plate and state → badge, in one place (docs/design/m4/components/README.md,
//! direction A). Every button in the app is a `plate_button` whose variant and icon come from
//! [`spec`]; every status is a `badge` whose kind comes from the mappers below.

use eframe::egui::{self, Align, Layout, Rect, Response, Ui, UiBuilder};
use twenty2nd_accounts::AccountStatus;
use twenty2nd_proto::AgentState as ProtoState;
use twenty2nd_ui::badge::{AgentState, BadgeKind};
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::plate::{PlateButton, Variant};

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    // primary: the one step forward
    CreateWorktree,
    AddRepo,
    AddAccount,
    LogIn,
    // secondary
    Cancel,
    // destructive: loses data or kills work
    DeleteWorktree,
    RemoveAccount,
    StopAgentTerminal,
    // warning
    Reshare,
    // ghost: inline row actions and hints
    AddRepoRow,
    /// The picker's add-account row (the picker's one primary is log in).
    AddAccountRow,
    LogInInline,
    RefreshInline,
    /// Opens the Accounts screen.
    ManageAccounts,
    /// Accounts screen: make this the default account of its tool.
    SetDefault,
    /// Accounts screen: sign the account out (keeps the account).
    LogOutInline,
    /// Accounts screen: leave for the workspace.
    BackFromScreen,
    /// Accounts screen: ask for fresh quota numbers.
    RefreshQuota,
    // ghost·danger: inline remove
    RemoveAccountInline,
    // icon-only
    SplitRight,
    SplitDown,
    NewTab,
    CloseTab,
    /// Close a tab group: its tabs move to the group beside it (nothing stops).
    CloseGroup,
    /// A narrow bar's `…`: the group's plates in a menu.
    GroupMenu,
    NewWorktreeRow,
    RefreshIcon,
    // icon-only·danger: close with a running agent, row-hover delete, stop the pane's agent
    CloseTabWithAgent,
    DeleteWorktreeRow,
    StopPane,
}

/// Variant, icon and label of `action`'s plate.
pub fn spec(action: Action) -> (Variant, Icon, &'static str) {
    use Action as A;
    use Variant as V;
    match action {
        A::CreateWorktree => (V::Primary, Icon::GitBranchPlus, "create"),
        A::AddRepo => (V::Primary, Icon::FolderPlus, "add repo"),
        A::AddAccount => (V::Primary, Icon::UserPlus, "add account"),
        A::LogIn => (V::Primary, Icon::LogIn, "log in"),
        A::Cancel => (V::Secondary, Icon::X, "cancel"),
        A::DeleteWorktree => (V::Destructive, Icon::Trash2, "delete"),
        A::RemoveAccount => (V::Destructive, Icon::UserX, "remove"),
        A::StopAgentTerminal => (V::Destructive, Icon::CircleStop, "stop"),
        A::Reshare => (V::Warning, Icon::Link2, "re-share"),
        A::AddRepoRow => (V::Ghost, Icon::FolderPlus, "add repo"),
        A::AddAccountRow => (V::Secondary, Icon::UserPlus, "add account"),
        A::LogInInline => (V::Ghost, Icon::LogIn, "log in"),
        A::RefreshInline => (V::Ghost, Icon::RefreshCw, "refresh"),
        A::ManageAccounts => (V::Ghost, Icon::UserRound, "manage"),
        A::SetDefault => (V::Ghost, Icon::Check, "set default"),
        A::LogOutInline => (V::Ghost, Icon::LogOut, "log out"),
        A::BackFromScreen => (V::Secondary, Icon::CornerDownLeft, "back"),
        A::RefreshQuota => (V::Secondary, Icon::RefreshCw, "refresh"),
        A::RemoveAccountInline => (V::GhostDanger, Icon::UserX, "remove"),
        A::SplitRight => (V::IconOnly, Icon::Columns2, "split right"),
        A::SplitDown => (V::IconOnly, Icon::Rows2, "split down"),
        A::NewTab => (V::IconOnly, Icon::Plus, "new tab"),
        A::CloseTab => (V::IconOnly, Icon::X, "close tab"),
        A::CloseGroup => (V::IconOnly, Icon::X, "close group"),
        A::GroupMenu => (V::IconOnly, Icon::Ellipsis, "group actions"),
        A::NewWorktreeRow => (V::IconOnly, Icon::GitBranchPlus, "new worktree"),
        A::RefreshIcon => (V::IconOnly, Icon::RefreshCw, "refresh"),
        A::CloseTabWithAgent => (V::IconOnlyDanger, Icon::X, "close tab"),
        A::DeleteWorktreeRow => (V::IconOnlyDanger, Icon::Trash2, "delete worktree"),
        A::StopPane => (V::IconOnlyDanger, Icon::CircleStop, "close pane"),
    }
}

/// The plate for `action`, with `label` instead of the default one when given.
pub fn plate(action: Action, label: Option<&str>) -> PlateButton<'_> {
    let (variant, icon, default) = spec(action);
    PlateButton::new(variant, label.unwrap_or(default)).icon(icon)
}

/// Show `action`'s plate (22 px when `small`).
pub fn button(ui: &mut Ui, action: Action, small: bool) -> Response {
    let p = plate(action, None);
    let p = if small { p.small() } else { p };
    p.show(ui).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The agent badge for a pane or worktree: waiting or attention → WAIT, running → RUN,
/// no agent → IDLE.
pub fn agent_state(state: ProtoState, attention: bool) -> AgentState {
    match (state, attention) {
        (ProtoState::Waiting, _) | (_, true) => AgentState::Wait,
        (ProtoState::Running, _) => AgentState::Run,
        (ProtoState::NoAgent, false) => AgentState::Idle,
    }
}

/// The account status badge: signed in, signed out, or unknown (also while checking).
pub fn account_badge(status: Option<&AccountStatus>) -> BadgeKind<'static> {
    match status {
        Some(AccountStatus::SignedIn { .. }) => BadgeKind::SignedIn,
        Some(AccountStatus::SignedOut) => BadgeKind::SignedOut,
        Some(AccountStatus::Checking | AccountStatus::Unknown) | None => BadgeKind::AccountUnknown,
    }
}

/// Δ column: a plate for a known count (Δ0 has none), nothing when unknown.
pub fn dirty_badge(dirty: Option<u32>) -> Option<BadgeKind<'static>> {
    dirty.map(BadgeKind::Dirty)
}

/// Sync badges: ahead always when tracking an upstream, behind only when non-zero.
pub fn sync_badges(has_upstream: bool, ahead: u32, behind: u32) -> Vec<BadgeKind<'static>> {
    if !has_upstream {
        return Vec::new();
    }
    let mut out = vec![BadgeKind::Ahead(ahead)];
    if behind > 0 {
        out.push(BadgeKind::Behind(behind));
    }
    out
}

/// Run `add` in a child of `ui` filling `rect`, laid out with `layout` (vertically centred).
pub fn in_rect<R>(
    ui: &mut Ui,
    rect: Rect,
    right_to_left: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let layout = if right_to_left {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let clip = rect.intersect(ui.clip_rect());
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(clip);
    add(&mut child)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The README's FUNCTION → VARIANT / ICON table.
    #[test]
    fn variants_follow_the_readme_table() {
        use Action as A;
        use Variant as V;
        let cases = [
            (A::CreateWorktree, V::Primary, Icon::GitBranchPlus),
            (A::AddRepo, V::Primary, Icon::FolderPlus),
            (A::AddAccount, V::Primary, Icon::UserPlus),
            (A::LogIn, V::Primary, Icon::LogIn),
            (A::Cancel, V::Secondary, Icon::X),
            (A::RefreshInline, V::Ghost, Icon::RefreshCw),
            (A::DeleteWorktree, V::Destructive, Icon::Trash2),
            (A::RemoveAccount, V::Destructive, Icon::UserX),
            (A::StopAgentTerminal, V::Destructive, Icon::CircleStop),
            (A::Reshare, V::Warning, Icon::Link2),
            (A::AddRepoRow, V::Ghost, Icon::FolderPlus),
            (A::RemoveAccountInline, V::GhostDanger, Icon::UserX),
            (A::SplitRight, V::IconOnly, Icon::Columns2),
            (A::SplitDown, V::IconOnly, Icon::Rows2),
            (A::NewTab, V::IconOnly, Icon::Plus),
            (A::CloseTab, V::IconOnly, Icon::X),
            (A::CloseGroup, V::IconOnly, Icon::X),
            (A::CloseTabWithAgent, V::IconOnlyDanger, Icon::X),
            (A::DeleteWorktreeRow, V::IconOnlyDanger, Icon::Trash2),
        ];
        for (action, variant, icon) in cases {
            let (v, i, _) = spec(action);
            assert_eq!((v, i), (variant, icon), "{action:?}");
        }
    }

    /// Red only where work or data is lost.
    #[test]
    fn only_losing_actions_are_red() {
        use Action as A;
        let red = [
            A::DeleteWorktree,
            A::RemoveAccount,
            A::StopAgentTerminal,
            A::RemoveAccountInline,
            A::CloseTabWithAgent,
            A::DeleteWorktreeRow,
            A::StopPane,
        ];
        for a in red {
            assert!(matches!(
                spec(a).0,
                Variant::Destructive | Variant::GhostDanger | Variant::IconOnlyDanger
            ));
        }
        for a in [
            A::Cancel,
            A::AddRepo,
            A::LogIn,
            A::Reshare,
            A::NewTab,
            A::CloseGroup,
        ] {
            assert!(!matches!(
                spec(a).0,
                Variant::Destructive | Variant::GhostDanger | Variant::IconOnlyDanger
            ));
        }
    }

    #[test]
    fn agent_badge_per_state() {
        assert_eq!(agent_state(ProtoState::Running, false), AgentState::Run);
        assert_eq!(agent_state(ProtoState::Running, true), AgentState::Wait);
        assert_eq!(agent_state(ProtoState::Waiting, false), AgentState::Wait);
        assert_eq!(agent_state(ProtoState::NoAgent, true), AgentState::Wait);
        assert_eq!(agent_state(ProtoState::NoAgent, false), AgentState::Idle);
    }

    #[test]
    fn account_badge_per_status() {
        let signed_in = AccountStatus::SignedIn {
            email: None,
            org: None,
            plan: None,
        };
        assert_eq!(account_badge(Some(&signed_in)), BadgeKind::SignedIn);
        assert_eq!(
            account_badge(Some(&AccountStatus::SignedOut)),
            BadgeKind::SignedOut
        );
        assert_eq!(
            account_badge(Some(&AccountStatus::Checking)),
            BadgeKind::AccountUnknown
        );
        assert_eq!(account_badge(None), BadgeKind::AccountUnknown);
    }

    #[test]
    fn dirty_and_sync_badges() {
        assert_eq!(dirty_badge(None), None);
        assert_eq!(dirty_badge(Some(0)), Some(BadgeKind::Dirty(0)));
        assert_eq!(dirty_badge(Some(3)), Some(BadgeKind::Dirty(3)));
        assert!(sync_badges(false, 2, 1).is_empty());
        assert_eq!(sync_badges(true, 2, 0), vec![BadgeKind::Ahead(2)]);
        assert_eq!(
            sync_badges(true, 0, 4),
            vec![BadgeKind::Ahead(0), BadgeKind::Behind(4)]
        );
    }
}
