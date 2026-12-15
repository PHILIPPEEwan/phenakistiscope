//! The screens the user went through, so that Back retraces them.

/// A stack of places, never empty: its first entry, the root, can't be left
/// with Back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History<T> {
    entries: Vec<T>,
}

impl<T> History<T> {
    pub fn new(root: T) -> Self {
        Self {
            entries: vec![root],
        }
    }

    pub fn current(&self) -> &T {
        self.entries
            .last()
            .expect("a history always holds its root")
    }

    pub fn is_at_root(&self) -> bool {
        self.entries.len() == 1
    }

    /// Goes forward to `entry`.
    pub fn push(&mut self, entry: T) {
        self.entries.push(entry);
    }

    /// Swaps the current entry for `entry`, so that Back skips the one it
    /// replaced, as when one episode follows another.
    pub fn replace(&mut self, entry: T) {
        *self
            .entries
            .last_mut()
            .expect("a history always holds its root") = entry;
    }

    /// Goes back one entry and returns the one left, or `None` at the root.
    pub fn pop(&mut self) -> Option<T> {
        if self.is_at_root() {
            None
        } else {
            self.entries.pop()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_its_root() {
        let history = History::new("home");
        assert_eq!(*history.current(), "home");
        assert!(history.is_at_root());
    }

    #[test]
    fn goes_back_the_way_it_came() {
        let mut history = History::new("home");
        history.push("library");
        history.push("player");
        assert_eq!(history.pop(), Some("player"));
        assert_eq!(*history.current(), "library");
        assert_eq!(history.pop(), Some("library"));
        assert_eq!(*history.current(), "home");
    }

    #[test]
    fn replacing_skips_the_replaced_entry_on_the_way_back() {
        let mut history = History::new("home");
        history.push("library");
        history.push("episode 1");
        history.replace("episode 2");
        assert_eq!(*history.current(), "episode 2");
        assert_eq!(history.pop(), Some("episode 2"));
        assert_eq!(*history.current(), "library");
    }

    #[test]
    fn never_leaves_its_root() {
        let mut history = History::new("home");
        assert_eq!(history.pop(), None);
        assert_eq!(*history.current(), "home");
    }
}
