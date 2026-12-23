//! Undo and redo of the page operations, above the histories of the pages
//! (ADR-T250-1).

use std::collections::VecDeque;

use crate::core::editor::Page;
use crate::core::history::{HISTORY_BYTES, HISTORY_LIMIT};

/// The edit an entry of the log applies. `show` is the page shown
/// afterwards.
#[derive(Debug, Clone)]
pub(crate) enum PageEdit {
    /// Puts a page at `at`.
    Insert {
        /// The index the page gets.
        at: usize,
        /// The page, `None` for a blank one.
        page: Option<Box<Page>>,
        /// The page shown afterwards.
        show: usize,
    },
    /// Takes the page at `at` out.
    Remove {
        /// The page that goes.
        at: usize,
        /// The page shown afterwards.
        show: usize,
    },
    /// Puts a page in place of the one at `at` (deleting the only page).
    Replace {
        /// The page that is replaced.
        at: usize,
        /// The new page, `None` for a blank one.
        page: Option<Box<Page>>,
        /// The page shown afterwards.
        show: usize,
    },
    /// Swaps the pages `first` and `first + 1`.
    Swap {
        /// The lower of the two pages.
        first: usize,
        /// The page shown afterwards.
        show: usize,
    },
    /// One undo step in the history of `page`; the page shown stays.
    UndoIn {
        /// The page whose history steps.
        page: usize,
    },
    /// One redo step in the history of `page`; the page shown stays.
    RedoIn {
        /// The page whose history steps.
        page: usize,
    },
}

impl PageEdit {
    /// Estimated heap bytes: the page the edit holds, else 0.
    pub(crate) fn heap_bytes(&self) -> usize {
        match self {
            Self::Insert { page, .. } | Self::Replace { page, .. } => {
                page.as_deref().map_or(0, Page::heap_bytes)
            }
            Self::Remove { .. }
            | Self::Swap { .. }
            | Self::UndoIn { .. }
            | Self::RedoIn { .. } => 0,
        }
    }
}

/// The undo and redo stacks of the page operations.
#[derive(Debug, Clone)]
pub(crate) struct PageLog {
    /// Entries that revert, newest last.
    undo: VecDeque<PageEdit>,
    /// Entries that repeat, newest last.
    redo: VecDeque<PageEdit>,
    /// The most entries of the undo stack.
    limit: usize,
    /// The most heap bytes of both stacks together.
    budget: usize,
}

impl Default for PageLog {
    fn default() -> Self {
        Self::with_limits(HISTORY_LIMIT, HISTORY_BYTES)
    }
}

impl PageLog {
    /// An empty log that keeps up to `limit` undo entries, and both stacks
    /// within `budget` heap bytes.
    pub(crate) fn with_limits(limit: usize, budget: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            limit,
            budget,
        }
    }

    /// Adds the inverse of an operation just done and empties redo.
    pub(crate) fn record(&mut self, inverse: PageEdit) {
        self.redo.clear();
        self.push_undo(inverse);
    }

    /// Takes the latest entry that reverts.
    pub(crate) fn take_undo(&mut self) -> Option<PageEdit> {
        self.undo.pop_back()
    }

    /// Takes the latest entry that repeats.
    pub(crate) fn take_redo(&mut self) -> Option<PageEdit> {
        self.redo.pop_back()
    }

    /// Adds `edit` to the undo stack, keeping redo.
    pub(crate) fn push_undo(&mut self, edit: PageEdit) {
        self.undo.push_back(edit);
        while self.undo.len() > self.limit.max(1) {
            self.undo.pop_front();
        }
        self.trim(1, 0);
    }

    /// Adds `edit` to the redo stack.
    pub(crate) fn push_redo(&mut self, edit: PageEdit) {
        self.redo.push_back(edit);
        self.trim(0, 1);
    }

    /// Whether there is an entry that reverts.
    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether there is an entry that repeats.
    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Entries of the undo stack.
    #[cfg(test)]
    pub(crate) fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Estimated heap bytes of both stacks.
    pub(crate) fn bytes(&self) -> usize {
        let entries = self.undo.iter().chain(&self.redo);
        entries.map(PageEdit::heap_bytes).sum()
    }

    /// Empties both stacks.
    pub(crate) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Drops the oldest undo entries, then the oldest redo entries, until
    /// the budget holds, keeping the newest `kept_undo` and `kept_redo`.
    fn trim(&mut self, kept_undo: usize, kept_redo: usize) {
        let mut bytes = self.bytes();
        while bytes > self.budget {
            let dropped = if self.undo.len() > kept_undo {
                self.undo.pop_front()
            } else if self.redo.len() > kept_redo {
                self.redo.pop_front()
            } else {
                None
            };
            let Some(dropped) = dropped else {
                break;
            };
            bytes = bytes.saturating_sub(dropped.heap_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::document::{Document, tx_insert};
    use crate::core::editor::Page;
    use crate::core::geom::Vec2;
    use crate::core::palette::ColorId;
    use crate::core::shape::{Shape, Style};

    /// The bytes of the points of [`big`].
    const POINT_BYTES: usize = 1000 * std::mem::size_of::<Vec2>();

    fn small(at: usize) -> PageEdit {
        PageEdit::Remove { at, show: 0 }
    }

    /// An entry that holds a page with a stroke of 1000 points.
    fn big() -> PageEdit {
        let mut doc = Document::new();
        let stroke = Shape::Stroke {
            points: vec![Vec2::new(1.0, 2.0); 1000],
            widths: None,
            style: Style {
                color: ColorId::INK,
                width: 2.0,
            },
        };
        let tx = tx_insert(&mut doc, vec![stroke]);
        assert!(doc.apply(&tx).is_ok());
        PageEdit::Insert {
            at: 0,
            page: Some(Box::new(Page::with_document(doc))),
            show: 0,
        }
    }

    #[test]
    fn page_log_drops_the_oldest_over_its_limits() {
        // The entry limit: the newest three stay, latest first.
        let mut log = PageLog::with_limits(3, usize::MAX);
        for at in 0..5 {
            log.record(small(at));
        }
        assert_eq!(log.undo_len(), 3);
        for expected in [4, 3, 2] {
            let taken = log.take_undo();
            assert!(matches!(taken, Some(PageEdit::Remove { at, .. }) if at == expected));
        }
        assert!(log.take_undo().is_none() && !log.can_undo());

        // The byte budget: two of three stay.
        let one = big().heap_bytes();
        assert!(one >= POINT_BYTES);
        let mut log = PageLog::with_limits(10, one * 2);
        for _ in 0..3 {
            log.record(big());
        }
        assert_eq!((log.undo_len(), log.bytes()), (2, one * 2));

        // The newest one stays even over the budget.
        let mut log = PageLog::with_limits(10, 1);
        log.record(big());
        assert_eq!((log.undo_len(), log.bytes()), (1, one));
        log.record(small(0));
        assert_eq!((log.undo_len(), log.bytes()), (1, 0));
    }

    #[test]
    fn page_log_budget_covers_both_stacks() {
        let one = big().heap_bytes();
        let mut log = PageLog::with_limits(10, one);

        // A push to redo drops the undo entry, and the other way round.
        log.push_undo(big());
        log.push_redo(big());
        assert!(!log.can_undo() && log.can_redo());
        log.push_undo(big());
        assert!(log.can_undo() && !log.can_redo());
        assert_eq!(log.bytes(), one);
    }

    #[test]
    fn page_log_record_empties_redo_and_clear_empties_both() {
        let mut log = PageLog::default();
        log.push_redo(big());
        log.record(small(1));
        assert!(log.can_undo() && !log.can_redo());
        assert!(log.take_redo().is_none());
        assert_eq!(log.bytes(), 0);

        log.push_redo(big());
        log.clear();
        assert!(!log.can_undo() && !log.can_redo());
        assert_eq!((log.undo_len(), log.bytes()), (0, 0));
    }
}
