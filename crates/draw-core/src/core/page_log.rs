//! Undo and redo of the page operations, above the histories of the pages
//! (ADR-T250-1).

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
