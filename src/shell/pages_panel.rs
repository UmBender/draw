//! The panel of all pages, opened from the page number (T251).

use std::collections::HashMap;

use draw_gfx::gpu::Gpu;
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::editor::{Editor, PageStamp};
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::InputEvent;
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::Handedness;
use crate::shell::ui_shapes::Icon;

/// The size in pixels of the preview of a page.
pub const PREVIEW_SIZE: (u32, u32) = (320, 200);

/// The most previews kept: a drawing may have hundreds of pages.
pub const KEPT_PREVIEWS: usize = 64;

/// A row of the menu of one page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageMenuAction {
    /// A blank page after this one.
    AddAfter,
    /// A copy of this page after it.
    Duplicate,
    /// Swap with the page before.
    MoveEarlier,
    /// Swap with the page after.
    MoveLater,
    /// Export this page.
    Export,
    /// Remove every shape of the page.
    Clear,
    /// Remove the page.
    Delete,
}

impl PageMenuAction {
    /// Every row, in the order of the menu.
    pub const ALL: [Self; 7] = [
        Self::AddAfter,
        Self::Duplicate,
        Self::MoveEarlier,
        Self::MoveLater,
        Self::Export,
        Self::Clear,
        Self::Delete,
    ];

    /// The text of the row.
    #[must_use]
    pub fn label(self) -> &'static str {
        todo!()
    }

    /// The icon of the row.
    #[must_use]
    pub fn icon(self) -> Icon {
        todo!()
    }

    /// Whether the row does anything for `page`.
    #[must_use]
    pub fn is_enabled(self, page: usize, editor: &Editor) -> bool {
        todo!()
    }
}

/// What the panel asks of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagesRequest {
    /// Show this page and close the panel.
    Show(usize),
    /// Run a menu row on a page. The *Blank page* card is
    /// `Menu(AddAfter, last)`.
    Menu(PageMenuAction, usize),
    /// Turn the dots on the canvas on or off.
    ToggleDots,
    /// Remove the background image of the current page.
    ClearBackground,
    /// Close the panel.
    Close,
}

/// A finger that is down on the panel.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    start: Vec2,
    last: Vec2,
    scrolling: bool,
}

/// The state of the open panel.
#[derive(Debug, Clone, PartialEq)]
pub struct PagesPanel {
    /// How far the grid is scrolled, in dp.
    pub scroll: f32,
    /// The page whose menu is open.
    pub menu: Option<usize>,
    press: Option<Press>,
}

impl PagesPanel {
    /// The panel, scrolled to the current page.
    #[must_use]
    pub fn open(editor: &Editor, viewport: Vec2, insets: SafeInsets, hand: Handedness) -> Self {
        todo!()
    }

    /// Scrolls `page` into view.
    pub fn show_page(
        &mut self,
        page: usize,
        editor: &Editor,
        viewport: Vec2,
        insets: SafeInsets,
        hand: Handedness,
    ) {
        todo!()
    }

    /// Takes one event, which never reaches anything below the panel.
    /// Returns whether to draw again and what was asked.
    pub fn handle(
        &mut self,
        event: &InputEvent,
        editor: &Editor,
        viewport: Vec2,
        insets: SafeInsets,
        hand: Handedness,
    ) -> (bool, Option<PagesRequest>) {
        todo!()
    }

    /// Closes the menu of a page; `false` when none is open.
    pub fn close_top(&mut self) -> bool {
        todo!()
    }

    /// Forgets the finger that is down.
    pub fn cancel_press(&mut self) {
        todo!()
    }
}

/// The card of one page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageCard {
    /// The index of the page.
    pub page: usize,
    /// The whole card.
    pub card: Aabb,
    /// Where the preview goes.
    pub preview: Aabb,
    /// The button that opens the menu.
    pub more: Aabb,
    /// Whether it is the page shown.
    pub current: bool,
}

/// Where everything of the panel is.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelLayout {
    /// The panel.
    pub frame: Aabb,
    /// The part of the panel where the grid shows.
    pub clip: Aabb,
    /// Cards in a row.
    pub columns: usize,
    /// The largest scroll.
    pub max_scroll: f32,
    /// The cards that meet `clip`.
    pub cards: Vec<PageCard>,
    /// The *Blank page* card, when it meets `clip`.
    pub add: Option<Aabb>,
    /// The rows of the open menu.
    pub menu: Option<[(PageMenuAction, Aabb); 7]>,
    /// *Dots on the canvas*.
    pub dots: Aabb,
    /// *Remove the background image*, when the current page has one.
    pub clear_background: Option<Aabb>,
}

/// Where `panel` puts everything.
#[must_use]
pub fn layout(
    panel: &PagesPanel,
    editor: &Editor,
    viewport: Vec2,
    insets: SafeInsets,
    hand: Handedness,
) -> PanelLayout {
    todo!()
}

/// One preview that was asked for.
struct Kept<G: Gpu> {
    /// `None` when it failed: it is not tried again.
    texture: Option<G::Texture>,
    /// The clock of the last step that wanted it.
    used: u64,
}

/// The previews of the pages, by the stamp of their content.
pub struct PagePreviews<G: Gpu> {
    kept: HashMap<PageStamp, Kept<G>>,
    clock: u64,
    rendered: u32,
}

impl<G: Gpu> PagePreviews<G> {
    /// No preview yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            kept: HashMap::new(),
            clock: 0,
            rendered: 0,
        }
    }

    /// Makes at most one preview that is missing among `pages`; `false` when
    /// none was.
    pub fn step(
        &mut self,
        ctx: &mut RenderCtx<G>,
        editor: &Editor,
        pages: &[usize],
        samples: u8,
    ) -> bool {
        todo!()
    }

    /// The preview of the content with `stamp`.
    #[must_use]
    pub fn texture(&self, stamp: PageStamp) -> Option<&G::Texture> {
        todo!()
    }

    /// How many previews were made so far.
    #[must_use]
    pub fn rendered(&self) -> u32 {
        self.rendered
    }

    /// How many previews are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.kept.len()
    }

    /// Whether no preview is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }
}

impl<G: Gpu> Default for PagePreviews<G> {
    fn default() -> Self {
        Self::new()
    }
}

/// Draws the panel.
pub fn draw<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    panel: &PagesPanel,
    editor: &Editor,
    previews: &PagePreviews<G>,
    viewport: Vec2,
    insets: SafeInsets,
    hand: Handedness,
) {
    todo!()
}

#[cfg(test)]
mod tests {
    use super::{
        KEPT_PREVIEWS, PREVIEW_SIZE, PageCard, PageMenuAction, PagePreviews, PagesPanel,
        PagesRequest, PanelLayout, layout,
    };
    use crate::core::background::BackgroundImage;
    use crate::core::command::{Command, PageAction, Tool};
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Modifiers, PointerButton};
    use crate::shell::export::encode_png;
    use crate::shell::recording::RecordingGpu;
    use crate::shell::render_ctx::RenderCtx;
    use crate::shell::tablet_ui::Handedness;
    use draw_sys::android::lifecycle::SafeInsets;

    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);
    const NONE: Modifiers = Modifiers::NONE;
    const HAND: Handedness = Handedness::RightHanded;
    const SAMPLES: u8 = 4;

    fn must<T>(value: Option<T>, what: &str) -> T {
        value.unwrap_or_else(|| panic!("no {what}"))
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.1
    }

    /// Whether `inner` is in `outer`, but for rounding.
    fn inside(outer: Aabb, inner: Aabb) -> bool {
        inner.min.x >= outer.min.x - 0.1
            && inner.min.y >= outer.min.y - 0.1
            && inner.max.x <= outer.max.x + 0.1
            && inner.max.y <= outer.max.y + 0.1
    }

    fn apart(a: Aabb, b: Aabb) -> bool {
        a.max.x <= b.min.x || b.max.x <= a.min.x || a.max.y <= b.min.y || b.max.y <= a.min.y
    }

    /// Whether a finger can hit `area`: 48 dp on both sides.
    fn is_target(area: Aabb) -> bool {
        area.width() >= 47.9 && area.height() >= 47.9
    }

    fn down(pos: Vec2) -> InputEvent {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn moved(pos: Vec2) -> InputEvent {
        InputEvent::PointerMove { pos, mods: NONE }
    }

    fn up(pos: Vec2) -> InputEvent {
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    /// Draws one more rectangle on the page shown.
    fn draw_rect(editor: &mut Editor) {
        let len = editor.document().len();
        editor.apply(Command::SetTool(Tool::Rect));
        editor.handle(down(Vec2::new(320.0, 320.0)));
        editor.handle(moved(Vec2::new(500.0, 460.0)));
        editor.handle(up(Vec2::new(500.0, 460.0)));
        assert_eq!(editor.document().len(), len + 1);
    }

    /// `count` pages, a rectangle on each when `drawn`, showing `current`.
    fn paged(count: usize, current: usize, drawn: bool) -> Editor {
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: VIEW });
        for page in 0..count {
            editor.apply(Command::GoToPage(page));
            if drawn {
                draw_rect(&mut editor);
            }
        }
        editor.apply(Command::GoToPage(current));
        assert_eq!((editor.page_count(), editor.page()), (count, current));
        editor
    }

    fn opened(editor: &Editor) -> PagesPanel {
        PagesPanel::open(editor, VIEW, SafeInsets::default(), HAND)
    }

    fn laid(panel: &PagesPanel, editor: &Editor) -> PanelLayout {
        layout(panel, editor, VIEW, SafeInsets::default(), HAND)
    }

    fn card(panel: &PagesPanel, editor: &Editor, page: usize) -> PageCard {
        let found = laid(panel, editor);
        must(found.cards.into_iter().find(|c| c.page == page), "card")
    }

    /// Sends `events`, which the panel takes; the only request they made.
    fn send(
        panel: &mut PagesPanel,
        editor: &Editor,
        events: &[InputEvent],
    ) -> Option<PagesRequest> {
        let mut asked = None;
        for event in events {
            let (_, request) = panel.handle(event, editor, VIEW, SafeInsets::default(), HAND);
            assert!(asked.is_none() || request.is_none(), "two requests");
            asked = asked.or(request);
        }
        asked
    }

    fn tap(panel: &mut PagesPanel, editor: &Editor, pos: Vec2) -> Option<PagesRequest> {
        send(panel, editor, &[down(pos), up(pos)])
    }

    fn row(panel: &PagesPanel, editor: &Editor, action: PageMenuAction) -> Vec2 {
        let menu = must(laid(panel, editor).menu, "menu");
        let row = menu.into_iter().find(|(found, _)| *found == action);
        must(row, "row").1.center()
    }

    /// A point of the window beside the panel.
    fn beside(frame: Aabb) -> Vec2 {
        let middle = frame.center();
        let points = [
            Vec2::new(frame.min.x - 4.0, middle.y),
            Vec2::new(frame.max.x + 4.0, middle.y),
            Vec2::new(middle.x, frame.min.y - 4.0),
        ];
        let window = |p: &Vec2| p.x > 0.0 && p.y > 0.0 && p.x < VIEW.x;
        must(points.into_iter().find(window), "room beside the panel")
    }

    // ---- AC-3 panel ---------------------------------------------------------

    #[test]
    fn panel_opens_at_the_current_page() {
        for page in [0, 29, 39] {
            let editor = paged(40, page, false);

            let panel = opened(&editor);

            let found = laid(&panel, &editor);
            let shown = card(&panel, &editor, page);
            assert!(inside(found.clip, shown.card), "{page}: {shown:?}");
            assert!(shown.current);
            assert_eq!(found.cards.iter().filter(|c| c.current).count(), 1);
            assert!(found.max_scroll > 0.0);
            assert!((0.0..=found.max_scroll).contains(&panel.scroll), "{page}");
            assert_eq!(near(panel.scroll, 0.0), page == 0, "{page}");
            assert_eq!(panel.menu, None);
        }
    }

    #[test]
    fn panel_fits_every_window() {
        let edges = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 12.0,
            right: 12.0,
        };
        let editor = paged(40, 0, false);
        for (width, height, columns) in [
            (1280.0, 800.0, 3),
            (1440.0, 900.0, 3),
            (800.0, 1280.0, 3),
            (540.0, 900.0, 2),
        ] {
            for insets in [SafeInsets::default(), edges] {
                for hand in [Handedness::RightHanded, Handedness::LeftHanded] {
                    let label = format!("{width}x{height} {insets:?} {hand:?}");
                    let view = Vec2::new(width, height);
                    let safe = Aabb {
                        min: Vec2::new(insets.left, insets.top),
                        max: Vec2::new(width - insets.right, height - insets.bottom),
                    };
                    let mut panel = PagesPanel::open(&editor, view, insets, hand);
                    panel.menu = Some(0);

                    let found = layout(&panel, &editor, view, insets, hand);

                    assert_eq!(found.columns, columns, "{label}");
                    assert!(inside(safe, found.frame), "{label}");
                    assert!(inside(found.frame, found.clip), "{label}");
                    assert!(inside(found.frame, found.dots), "{label}");
                    assert!(is_target(found.dots) && apart(found.dots, found.clip));
                    assert!(found.cards.len() > columns, "{label}");
                    for (index, card) in found.cards.iter().enumerate() {
                        assert_eq!(card.page, index, "{label}");
                        assert!(!apart(card.card, found.clip), "{label}: {index}");
                        assert!(inside(card.card, card.preview), "{label}");
                        assert!(inside(card.card, card.more), "{label}");
                        assert!(is_target(card.more), "{label}");
                        let ratio = card.preview.width() / card.preview.height();
                        let wanted = PREVIEW_SIZE.0 as f32 / PREVIEW_SIZE.1 as f32;
                        assert!((ratio - wanted).abs() < 0.02, "{label}: {ratio}");
                        for other in &found.cards[..index] {
                            assert!(apart(card.card, other.card), "{label}: {index}");
                        }
                        if index % columns > 0 {
                            let left = found.cards[index - 1].card;
                            assert!(near(card.card.min.y, left.min.y), "{label}");
                            assert!(card.card.min.x > left.max.x, "{label}");
                        }
                    }
                    let menu = must(found.menu, "menu");
                    for (index, (_, rect)) in menu.iter().enumerate() {
                        assert!(is_target(*rect) && inside(safe, *rect), "{label}");
                        assert!(menu[..index].iter().all(|(_, other)| apart(*rect, *other)));
                    }
                }
            }
        }
    }

    #[test]
    fn a_drag_scrolls_and_opens_nothing() {
        // Arrange
        let editor = paged(40, 0, false);
        let mut panel = opened(&editor);
        let found = laid(&panel, &editor);
        let x = found.clip.center().x;
        let low = Vec2::new(x, found.clip.max.y - 10.0);
        let high = Vec2::new(x, found.clip.min.y + 10.0);
        let max = found.max_scroll;

        // Act, Assert: the content follows the finger; back is still no tap.
        let to = low - Vec2::new(0.0, 100.0);
        assert_eq!(send(&mut panel, &editor, &[down(low), moved(to)]), None);
        assert!((80.0..=100.1).contains(&panel.scroll), "{}", panel.scroll);
        assert_eq!(send(&mut panel, &editor, &[moved(low), up(low)]), None);

        // Act, Assert: it stops at both ends, by finger and by wheel.
        for (from, to, delta, end) in [(low, high, -100.0, max), (high, low, 100.0, 0.0)] {
            for _ in 0..40 {
                let drag = [down(from), moved(to), up(to)];
                assert_eq!(send(&mut panel, &editor, &drag), None);
            }
            assert!(near(panel.scroll, end), "{} {end}", panel.scroll);
            panel.scroll = max / 2.0;
            for _ in 0..40 {
                let wheel = InputEvent::Scroll { pos: low, delta };
                assert_eq!(send(&mut panel, &editor, &[wheel]), None);
            }
            assert!(near(panel.scroll, end), "{} {end}", panel.scroll);
        }

        // Act, Assert: a cancelled press does nothing.
        let pos = card(&panel, &editor, 0).preview.center();
        assert_eq!(send(&mut panel, &editor, &[down(pos)]), None);
        panel.cancel_press();
        assert_eq!(send(&mut panel, &editor, &[up(pos)]), None);
    }

    #[test]
    fn tap_shows_the_page_and_closes() {
        // Arrange
        let editor = paged(3, 0, true);
        let mut panel = opened(&editor);
        let [first, second] = [0, 1].map(|page| card(&panel, &editor, page).preview.center());

        // Act, Assert: a finger that shakes still taps. The app closes.
        let shaken = second + Vec2::new(4.0, 4.0);
        let events = [down(second), moved(shaken), up(shaken)];
        assert_eq!(
            send(&mut panel, &editor, &events),
            Some(PagesRequest::Show(1))
        );
        assert_eq!(tap(&mut panel, &editor, first), Some(PagesRequest::Show(0)));

        // Act, Assert: up on another card is no tap.
        let slid = [down(first), up(second)];
        assert_eq!(send(&mut panel, &editor, &slid), None);
    }

    #[test]
    fn a_tap_outside_closes_the_menu_then_the_panel() {
        let editor = paged(3, 0, true);
        let mut panel = opened(&editor);
        let outside = beside(laid(&panel, &editor).frame);
        let more = card(&panel, &editor, 1).more.center();

        assert_eq!(tap(&mut panel, &editor, more), None);
        assert_eq!(panel.menu, Some(1));
        assert_eq!(tap(&mut panel, &editor, outside), None);
        assert_eq!(panel.menu, None);
        assert_eq!(tap(&mut panel, &editor, outside), Some(PagesRequest::Close));

        panel.menu = Some(1);
        assert!(panel.close_top());
        assert_eq!(panel.menu, None);
        assert!(!panel.close_top());

        // The menu of a page that is gone closes.
        panel.menu = Some(7);
        assert_eq!(laid(&panel, &editor).menu, None);
        send(&mut panel, &editor, &[moved(outside)]);
        assert_eq!(panel.menu, None);
    }

    #[test]
    fn blank_page_card_adds_at_the_end() {
        for count in [1, 3, 40] {
            let editor = paged(count, 0, false);
            let mut panel = opened(&editor);
            panel.scroll = laid(&panel, &editor).max_scroll;

            let found = laid(&panel, &editor);
            let add = must(found.add, "blank page card");
            let last = card(&panel, &editor, count - 1).card;
            assert!(inside(found.clip, add), "{count}");
            assert!(apart(add, last) && (add.min.x > last.max.x || add.min.y > last.max.y));

            let asked = PagesRequest::Menu(PageMenuAction::AddAfter, count - 1);
            assert_eq!(tap(&mut panel, &editor, add.center()), Some(asked));
        }
    }

    #[test]
    fn footer_keeps_dots_and_background() -> Result<(), String> {
        // Arrange
        let mut editor = paged(2, 0, false);
        let mut panel = opened(&editor);

        // Act, Assert
        let found = laid(&panel, &editor);
        assert_eq!(found.clear_background, None);
        assert_eq!(
            tap(&mut panel, &editor, found.dots.center()),
            Some(PagesRequest::ToggleDots)
        );

        let png = encode_png(64, 32, &[200; 64 * 32 * 4]).map_err(|e| format!("{e:?}"))?;
        let image = BackgroundImage::from_png(png, Vec2::ZERO, 1.0);
        editor.load_background(image.map_err(|e| format!("{e:?}"))?);
        let found = laid(&panel, &editor);
        let clear = must(found.clear_background, "remove the background");
        assert!(is_target(clear) && inside(found.frame, clear));
        assert!(apart(clear, found.dots) && apart(clear, found.clip));
        assert_eq!(
            tap(&mut panel, &editor, clear.center()),
            Some(PagesRequest::ClearBackground)
        );

        // It is about the current page only.
        editor.apply(Command::GoToPage(1));
        assert_eq!(laid(&panel, &editor).clear_background, None);
        Ok(())
    }

    // ---- AC-4 page menu -----------------------------------------------------

    #[test]
    fn page_menu_lists_the_actions() {
        use PageMenuAction::{AddAfter, Clear, Delete, Duplicate, Export, MoveEarlier, MoveLater};

        // Arrange: shapes on the first and the last of three pages.
        let mut drawn = paged(3, 0, false);
        draw_rect(&mut drawn);
        drawn.apply(Command::GoToPage(2));
        draw_rect(&mut drawn);
        let blank = paged(1, 0, false);

        let labels = PageMenuAction::ALL.map(PageMenuAction::label);
        assert_eq!(
            labels,
            [
                "Blank page after",
                "Duplicate",
                "Move earlier",
                "Move later",
                "Export this page",
                "Clear the page",
                "Delete page",
            ]
        );
        for (editor, page, off) in [
            (&drawn, 0, vec![MoveEarlier]),
            (&drawn, 1, vec![Clear]),
            (&drawn, 2, vec![MoveLater]),
            (&blank, 0, vec![MoveEarlier, MoveLater, Clear, Delete]),
        ] {
            let mut panel = opened(editor);
            panel.menu = Some(page);
            let menu = must(laid(&panel, editor).menu, "menu");
            let order = [
                AddAfter,
                Duplicate,
                MoveEarlier,
                MoveLater,
                Export,
                Clear,
                Delete,
            ];
            assert_eq!(menu.map(|(action, _)| action), order);
            for action in order {
                let enabled = !off.contains(&action);
                assert_eq!(
                    action.is_enabled(page, editor),
                    enabled,
                    "{page} {action:?}"
                );

                // Act, Assert: a row that is off does nothing.
                let mut panel = panel.clone();
                let pos = row(&panel, editor, action);
                let asked = enabled.then_some(PagesRequest::Menu(action, page));
                assert_eq!(tap(&mut panel, editor, pos), asked, "{page} {action:?}");
                assert_eq!(panel.menu, (!enabled).then_some(page));
            }
        }
    }

    #[test]
    fn page_menu_runs_the_operation() {
        let editor = paged(3, 0, true);
        for action in PageMenuAction::ALL {
            let mut panel = opened(&editor);
            let more = card(&panel, &editor, 1).more.center();
            assert_eq!(tap(&mut panel, &editor, more), None);
            let pos = row(&panel, &editor, action);
            assert_eq!(
                tap(&mut panel, &editor, pos),
                Some(PagesRequest::Menu(action, 1))
            );
            assert_eq!(panel.menu, None);
        }
    }

    // ---- AC-5 previews ------------------------------------------------------

    fn ctx() -> RenderCtx<RecordingGpu> {
        RenderCtx::new(RecordingGpu::new())
    }

    fn has_texture(previews: &PagePreviews<RecordingGpu>, editor: &Editor, page: usize) -> bool {
        let stamp = must(editor.page_stamp(page), "stamp");
        previews.texture(stamp).is_some()
    }

    /// Steps until nothing is missing; how many steps did something.
    fn step_all(
        previews: &mut PagePreviews<RecordingGpu>,
        ctx: &mut RenderCtx<RecordingGpu>,
        editor: &Editor,
        pages: &[usize],
    ) -> usize {
        let steps = (0..=pages.len()).take_while(|_| previews.step(ctx, editor, pages, SAMPLES));
        let steps = steps.count();
        assert!(steps <= pages.len(), "it never ends");
        steps
    }

    #[test]
    fn previews_fill_in_one_per_frame() {
        // Arrange: 40 drawn pages and a blank one.
        let mut editor = paged(40, 0, true);
        editor.apply(Command::GoToPage(40));
        let mut ctx = ctx();
        let mut previews = PagePreviews::new();
        let _panel = opened(&editor);
        assert_eq!((previews.rendered(), previews.len()), (0, 0));

        // Act, Assert
        let view = [3, 4, 5];
        for made in 1..=3 {
            assert!(previews.step(&mut ctx, &editor, &view, SAMPLES));
            assert_eq!(previews.rendered(), made);
        }
        ctx.gpu_mut().take_calls();
        assert!(!previews.step(&mut ctx, &editor, &view, SAMPLES));
        assert_eq!(ctx.gpu_mut().take_calls().len(), 0);
        assert!(
            view.iter()
                .all(|&page| has_texture(&previews, &editor, page))
        );
        assert!(!has_texture(&previews, &editor, 6));

        // Act, Assert: a blank page and a missing one ask for nothing.
        assert!(!previews.step(&mut ctx, &editor, &[40, 99], SAMPLES));
        assert_eq!(previews.rendered(), 3);
    }

    #[test]
    fn previews_are_kept_until_the_page_changes() {
        // Arrange
        let mut editor = paged(3, 0, true);
        let mut ctx = ctx();
        let mut previews = PagePreviews::new();
        let all = [0, 1, 2];
        assert_eq!(step_all(&mut previews, &mut ctx, &editor, &all), 3);

        // Act, Assert: another order and another page shown.
        editor.apply(Command::Page(PageAction::MoveLater, Some(0)));
        editor.apply(Command::GoToPage(2));
        assert_eq!(step_all(&mut previews, &mut ctx, &editor, &all), 0);

        // Act, Assert: an edit makes one, for that page.
        draw_rect(&mut editor);
        assert!(!has_texture(&previews, &editor, 2));
        assert_eq!(step_all(&mut previews, &mut ctx, &editor, &all), 1);
        assert!(has_texture(&previews, &editor, 2));
        assert_eq!(previews.rendered(), 4);
    }

    #[test]
    fn previews_kept_are_limited() {
        // Arrange
        let count = KEPT_PREVIEWS + 12;
        let editor = paged(count, 0, true);
        let mut ctx = ctx();
        let mut previews = PagePreviews::new();

        // Act: page 0 is in view all the time, the others in turn.
        for page in 1..count {
            step_all(&mut previews, &mut ctx, &editor, &[0, page]);
            assert!(previews.len() <= KEPT_PREVIEWS);
            assert!(has_texture(&previews, &editor, 0), "{page}");
            assert!(has_texture(&previews, &editor, page), "{page}");
        }

        // Assert: those used longest ago went.
        assert_eq!(previews.len(), KEPT_PREVIEWS);
        assert!(!has_texture(&previews, &editor, 1));
        assert!(has_texture(&previews, &editor, count - 2));
    }
}
