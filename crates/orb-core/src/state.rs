#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OrbState {
    #[default]
    Collapsed,
    Expanded,
    Searching,
    Dragging,
    GamingHidden,
}

impl OrbState {
    pub fn is_open(self) -> bool {
        matches!(self, Self::Expanded | Self::Searching)
    }
}

/// Every way the state may change. There is deliberately no hover trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Click,
    SearchHotkey,
    QueryEntered,
    QueryCleared,
    Dismiss,
    DragStart,
    DragEnd,
    GameEntered,
    GameExited,
}

pub fn next(state: OrbState, trigger: Trigger) -> OrbState {
    use OrbState::*;
    use Trigger as T;

    if state == GamingHidden {
        return if trigger == T::GameExited {
            Collapsed
        } else {
            state
        };
    }
    match (state, trigger) {
        (_, T::GameEntered) => GamingHidden,
        (Collapsed, T::Click) => Expanded,
        (Expanded | Searching, T::Click) => Collapsed,
        (Dragging, T::SearchHotkey | T::DragStart) => Dragging,
        (_, T::SearchHotkey) => Searching,
        (Expanded, T::QueryEntered) => Searching,
        (Searching, T::QueryCleared) => Expanded,
        (Expanded | Searching, T::Dismiss) => Collapsed,
        (_, T::DragStart) => Dragging,
        (Dragging, T::DragEnd) => Collapsed,
        _ => state,
    }
}

#[derive(Debug, Default)]
pub struct StateMachine {
    state: OrbState,
}

impl StateMachine {
    pub fn state(&self) -> OrbState {
        self.state
    }

    /// Returns `(from, to)` only when the state actually changed.
    pub fn fire(&mut self, trigger: Trigger) -> Option<(OrbState, OrbState)> {
        let from = self.state;
        self.state = next(from, trigger);
        (from != self.state).then_some((from, self.state))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_toggles_and_dismiss_closes() {
        let mut m = StateMachine::default();
        m.fire(Trigger::Click);
        assert_eq!(m.state(), OrbState::Expanded);
        m.fire(Trigger::QueryEntered);
        assert_eq!(m.state(), OrbState::Searching);
        m.fire(Trigger::Dismiss);
        assert_eq!(m.state(), OrbState::Collapsed);
    }

    #[test]
    fn hotkey_opens_search_without_a_click() {
        assert_eq!(
            next(OrbState::Collapsed, Trigger::SearchHotkey),
            OrbState::Searching
        );
    }

    #[test]
    fn a_drag_never_ends_expanded() {
        let mut m = StateMachine::default();
        m.fire(Trigger::DragStart);
        m.fire(Trigger::Click);
        m.fire(Trigger::DragEnd);
        assert_eq!(m.state(), OrbState::Collapsed);
    }

    #[test]
    fn only_game_exit_leaves_gaming_hidden() {
        use Trigger::*;
        for t in [
            Click,
            SearchHotkey,
            QueryEntered,
            Dismiss,
            DragStart,
            DragEnd,
            GameEntered,
        ] {
            assert_eq!(next(OrbState::GamingHidden, t), OrbState::GamingHidden);
        }
        assert_eq!(
            next(OrbState::GamingHidden, GameExited),
            OrbState::Collapsed
        );
    }
}
