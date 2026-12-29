#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Move(u32, usize),
    First,
    Last(Option<usize>),
    Parent,
    Open,
    Copy(usize),
    Cut(usize),
    Paste,
    Trash,
    Rename,
    Refresh,
    ViewList,
    ViewGrid,
    NextTab(Option<usize>),
    PreviousTab,
    Undo,
    Redo,
    Search,
    Command,
    Visual,
    VisualLine,
    ToggleSelection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    None,
    G,
    Y,
    D,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Normal,
    Visual,
    VisualLine,
    Command,
}

pub(crate) struct Vim {
    pub(crate) enabled: bool,
    pub(crate) mode: Mode,
    pub(crate) command: Option<String>,
    pub(crate) history: Vec<String>,
    pub(crate) history_index: usize,
    pending: Pending,
    count: usize,
    has_count: bool,
}

impl Vim {
    pub(crate) fn pending_label(&self) -> &'static str {
        match self.pending {
            Pending::None => "",
            Pending::G => "g",
            Pending::Y => "y",
            Pending::D => "d",
        }
    }
    pub(crate) fn pending_count(&self) -> Option<usize> {
        self.has_count.then_some(self.count)
    }
    pub(crate) fn from_environment() -> Self {
        Self {
            enabled: match std::env::var("RFILES_VIM").as_deref() {
                Ok("1" | "hybrid") => true,
                Ok("0" | "off") => false,
                _ => super::config::load(),
            },
            mode: Mode::Normal,
            command: None,
            history: Vec::new(),
            history_index: 0,
            pending: Pending::None,
            count: 0,
            has_count: false,
        }
    }
    pub(crate) fn cancel(&mut self) {
        self.pending = Pending::None;
        self.count = 0;
        self.has_count = false;
    }
    pub(crate) fn feed(&mut self, code: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Action> {
        if code == 1 && !ctrl && !alt {
            self.mode = Mode::Normal;
            self.cancel();
            return None;
        }
        if ctrl || alt {
            self.cancel();
            return None;
        }
        if self.mode != Mode::Normal {
            let action = match (code, shift) {
                (47, false) => Some(Action::Visual),
                (47, true) => Some(Action::VisualLine),
                (57, false) => Some(Action::ToggleSelection),
                (35..=38, false) => Some(Action::Move(code, 1)),
                _ => None,
            };
            if action.is_some() {
                return action;
            }
        }
        if self.pending == Pending::None
            && ((2..=10).contains(&code) || (code == 11 && self.has_count))
        {
            let digit = if code == 11 { 0 } else { (code - 1) as usize };
            // 1 and 2 are prefixes in Vim mode, not view switches.
            self.count = self
                .count
                .saturating_mul(10)
                .saturating_add(digit)
                .min(10_000);
            self.has_count = true;
            return None;
        }
        let count = if self.has_count { self.count.max(1) } else { 1 };
        let explicit = self.has_count.then_some(count);
        let result = match (self.pending, code, shift) {
            (Pending::None, 34, false) => {
                self.pending = Pending::G;
                return None;
            }
            (Pending::None, 21, false) => {
                self.pending = Pending::Y;
                return None;
            }
            (Pending::None, 32, false) => {
                self.pending = Pending::D;
                return None;
            }
            (Pending::G, 34, false) => Some(Action::First),
            (Pending::G, 20, false) => Some(Action::NextTab(explicit)),
            (Pending::G, 20, true) => Some(Action::PreviousTab),
            (Pending::G, 38, false) => Some(Action::ViewList),
            (Pending::G, 23, false) => Some(Action::ViewGrid),
            (Pending::G, 52, false) => Some(Action::Refresh),
            (Pending::Y, 21, false) => Some(Action::Copy(count)),
            (Pending::D, 32, false) => Some(Action::Cut(count)),
            (Pending::D, 32, true) => Some(Action::Trash),
            (Pending::None, 35..=38, false) => Some(Action::Move(code, count)),
            (Pending::None, 18, false) => Some(Action::Open),
            (Pending::None, 14, false) => Some(Action::Parent),
            (Pending::None, 34, true) => Some(Action::Last(explicit)),
            (Pending::None, 25, false) => Some(Action::Paste),
            (Pending::None, 19, false) => Some(Action::Rename),
            (Pending::None, 22, false) => Some(Action::Undo),
            (Pending::None, 19, true) => Some(Action::Redo),
            (Pending::None, 32, true) => Some(Action::Trash),
            (Pending::None, 53, false) => Some(Action::Search),
            (Pending::None, 39, true) | (Pending::None, 52, true) => Some(Action::Command),
            (Pending::None, 47, false) => Some(Action::Visual),
            (Pending::None, 47, true) => Some(Action::VisualLine),
            (Pending::None, 57, false) => Some(Action::ToggleSelection),
            _ => None,
        };
        self.cancel();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parser() -> Vim {
        Vim {
            enabled: true,
            mode: Mode::Normal,
            command: None,
            history: Vec::new(),
            history_index: 0,
            pending: Pending::None,
            count: 0,
            has_count: false,
        }
    }
    #[test]
    fn sequences_and_escape() {
        let mut v = parser();
        assert_eq!(v.feed(34, false, false, false), None);
        assert_eq!(v.feed(34, false, false, false), Some(Action::First));
        v.feed(21, false, false, false);
        assert_eq!(v.feed(1, false, false, false), None);
        assert_eq!(v.feed(21, false, false, false), None);
        assert_eq!(v.feed(21, false, false, false), Some(Action::Copy(1)));
        v.feed(32, false, false, false);
        assert_eq!(v.feed(32, false, false, false), Some(Action::Cut(1)));
    }
    #[test]
    fn prefix_is_bounded() {
        let mut v = parser();
        v.feed(6, false, false, false);
        assert_eq!(v.feed(36, false, false, false), Some(Action::Move(36, 5)));
        for _ in 0..20 {
            v.feed(10, false, false, false);
        }
        assert_eq!(
            v.feed(34, false, true, false),
            Some(Action::Last(Some(10_000)))
        );
    }
    #[test]
    fn command_and_visual_prefixes() {
        let mut v = parser();
        assert_eq!(v.feed(39, false, true, false), Some(Action::Command));
        assert_eq!(v.feed(52, false, true, false), Some(Action::Command));
        assert_eq!(v.feed(47, false, false, false), Some(Action::Visual));
        v.mode = Mode::Visual;
        assert_eq!(v.feed(36, false, false, false), Some(Action::Move(36, 1)));
        assert_eq!(v.feed(1, false, false, false), None);
        assert_eq!(v.mode, Mode::Normal);
    }

    #[test]
    fn h_is_a_motion_in_grid_and_keeps_its_count() {
        let mut v = parser();
        assert_eq!(v.feed(35, false, false, false), Some(Action::Move(35, 1)));
        assert_eq!(v.feed(4, false, false, false), None);
        assert_eq!(v.feed(35, false, false, false), Some(Action::Move(35, 3)));
        v.mode = Mode::Visual;
        assert_eq!(v.feed(35, false, false, false), Some(Action::Move(35, 1)));
    }
}
