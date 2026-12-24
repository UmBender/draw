//! The panel of all pages, opened from the page number (T251).

use std::collections::HashMap;

use draw_gfx::gpu::{Color, Gpu};
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::editor::{Editor, PageStamp};
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::{InputEvent, PointerButton};
use crate::shell::drawings_screen::{TAP_SLOP_DP, cut, upload};
use crate::shell::page_image;
use crate::shell::render::hex_color;
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::{Handedness, safe_rect};
use crate::shell::ui_shapes::Icon;
use crate::shell::{ui_shapes, ui_text};
use crate::theme;

const PAD_DP: f32 = 16.0;
const GAP_DP: f32 = 12.0;
const HEADER_DP: f32 = 56.0;
const FOOTER_DP: f32 = 64.0;
/// The smallest thing to tap.
const TARGET_DP: f32 = 48.0;
/// The row under a preview, with the number and the menu button.
const LABEL_DP: f32 = TARGET_DP;
/// The height of a preview by its width.
const SHAPE: f32 = PREVIEW_SIZE.1 as f32 / PREVIEW_SIZE.0 as f32;
/// The widest window with two columns.
const NARROW_DP: f32 = 540.0;
const MAX_WIDTH_DP: f32 = 760.0;
const MENU_DP: f32 = 220.0;
const DOTS_DP: f32 = 200.0;
const CLEAR_DP: f32 = 250.0;
/// Width of the dark paper switches.
const DARK_DP: f32 = 180.0;
const WHEEL_DP: f32 = 60.0;
const RADIUS: f32 = 14.0;
const ICON_DP: f32 = 20.0;
const TEXT_PX: u16 = 16;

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
        match self {
            Self::AddAfter => "Blank page after",
            Self::Duplicate => "Duplicate",
            Self::MoveEarlier => "Move earlier",
            Self::MoveLater => "Move later",
            Self::Export => "Export this page",
            Self::Clear => "Clear the page",
            Self::Delete => "Delete page",
        }
    }

    /// The icon of the row.
    #[must_use]
    pub fn icon(self) -> Icon {
        match self {
            Self::AddAfter => Icon::Plus,
            Self::Duplicate => Icon::Duplicate,
            Self::MoveEarlier => Icon::ChevronLeft,
            Self::MoveLater => Icon::ChevronRight,
            Self::Export => Icon::Export,
            Self::Clear => Icon::ClearPage,
            Self::Delete => Icon::Delete,
        }
    }

    /// Whether the row does anything for `page`.
    #[must_use]
    pub fn is_enabled(self, page: usize, editor: &Editor) -> bool {
        match self {
            Self::MoveEarlier => page > 0,
            Self::MoveLater => page + 1 < editor.page_count(),
            Self::Clear => editor.page_has_shapes(page),
            Self::Delete => editor.page_count() > 1,
            Self::AddAfter | Self::Duplicate | Self::Export => true,
        }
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
    /// Show the image of the current page as dark paper, or as it is (T254).
    DarkPaper(bool),
    /// The same for every page with an image (T254).
    DarkPaperAll(bool),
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
        let mut panel = Self {
            scroll: 0.0,
            menu: None,
            press: None,
        };
        panel.show_page(editor.page(), editor, viewport, insets, hand);
        panel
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
        let grid = Grid::new(editor, viewport, insets, hand);
        let top = grid.row_top(page);
        self.scroll = self
            .scroll
            .min(top)
            .max(top + grid.card.y - grid.clip.height())
            .clamp(0.0, grid.max_scroll);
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
        let max = Grid::new(editor, viewport, insets, hand).max_scroll;
        let mut changed = self.scroll_to(self.scroll, max);
        if self.menu.is_some_and(|page| page >= editor.page_count()) {
            self.menu = None;
            changed = true;
        }
        let mut request = None;
        match *event {
            InputEvent::PointerDown {
                pos,
                button: PointerButton::Left,
                ..
            } => {
                self.press = Some(Press {
                    start: pos,
                    last: pos,
                    scrolling: false,
                });
            }
            InputEvent::PointerMove { pos, .. } => changed |= self.drag(pos, max),
            InputEvent::PointerUp {
                pos,
                button: PointerButton::Left,
                ..
            } => {
                if let Some(press) = self.press.take().filter(|press| !press.scrolling) {
                    let found = layout(self, editor, viewport, insets, hand);
                    let target = self.target(&found, editor, press.start);
                    if target == self.target(&found, editor, pos) {
                        request = self.tap(target, editor);
                        changed = true;
                    }
                }
            }
            InputEvent::Scroll { delta, .. } if self.menu.is_none() => {
                changed |= self.scroll_to(self.scroll - delta * WHEEL_DP, max);
            }
            InputEvent::PointerDown { .. }
            | InputEvent::PointerUp { .. }
            | InputEvent::Scroll { .. }
            | InputEvent::KeyDown { .. }
            | InputEvent::KeyUp { .. }
            | InputEvent::Char { .. }
            | InputEvent::Pressure { .. }
            | InputEvent::Paste(_)
            | InputEvent::PasteGrid(_)
            | InputEvent::Resize { .. } => {}
        }
        (changed, request)
    }

    /// Scrolls to `scroll`, kept within `max`; whether it moved.
    fn scroll_to(&mut self, scroll: f32, max: f32) -> bool {
        let scroll = scroll.clamp(0.0, max);
        let moved = (scroll - self.scroll).abs() > f32::EPSILON;
        self.scroll = scroll;
        moved
    }

    /// Follows the finger: past the slop it scrolls, unless a menu is open.
    fn drag(&mut self, pos: Vec2, max: f32) -> bool {
        let Some(press) = &mut self.press else {
            return false;
        };
        press.scrolling |= (pos - press.start).length() > TAP_SLOP_DP;
        if !press.scrolling {
            return false;
        }
        let by = press.last.y - pos.y;
        press.last = pos;
        self.menu.is_none() && self.scroll_to(self.scroll + by, max)
    }

    /// What is at `pos`.
    fn target(&self, found: &PanelLayout, editor: &Editor, pos: Vec2) -> Target {
        if let (Some(rows), Some(page)) = (found.menu, self.menu) {
            return rows
                .iter()
                .find(|(_, row)| row.contains(pos))
                .map_or(Target::CloseMenu, |&(action, _)| Target::Row(action, page));
        }
        if found.dots.contains(pos) {
            return Target::Ask(PagesRequest::ToggleDots);
        }
        if found.clear_background.is_some_and(|r| r.contains(pos)) {
            return Target::Ask(PagesRequest::ClearBackground);
        }
        if let Some(image) = editor.background()
            && found.dark_page.is_some_and(|r| r.contains(pos))
        {
            return Target::Ask(PagesRequest::DarkPaper(!image.is_dark()));
        }
        if found.dark_all.is_some_and(|r| r.contains(pos)) {
            // On while some image is not dark.
            let on = papers(editor).any(|dark| !dark);
            return Target::Ask(PagesRequest::DarkPaperAll(on));
        }
        if !found.frame.contains(pos) {
            return Target::Ask(PagesRequest::Close);
        }
        if !found.clip.contains(pos) {
            return Target::Nothing;
        }
        if found.add.is_some_and(|r| r.contains(pos)) {
            let last = editor.page_count() - 1;
            return Target::Ask(PagesRequest::Menu(PageMenuAction::AddAfter, last));
        }
        found
            .cards
            .iter()
            .find(|card| card.card.contains(pos))
            .map_or(Target::Nothing, |card| {
                if card.more.contains(pos) {
                    Target::More(card.page)
                } else {
                    Target::Ask(PagesRequest::Show(card.page))
                }
            })
    }

    /// Acts on a tap on `target`.
    fn tap(&mut self, target: Target, editor: &Editor) -> Option<PagesRequest> {
        match target {
            Target::Nothing => None,
            Target::CloseMenu => {
                self.menu = None;
                None
            }
            Target::More(page) => {
                self.menu = Some(page);
                None
            }
            Target::Row(action, page) => action.is_enabled(page, editor).then(|| {
                self.menu = None;
                PagesRequest::Menu(action, page)
            }),
            Target::Ask(request) => Some(request),
        }
    }

    /// Closes the menu of a page; `false` when none is open.
    pub fn close_top(&mut self) -> bool {
        self.menu.take().is_some()
    }

    /// Forgets the finger that is down.
    pub fn cancel_press(&mut self) {
        self.press = None;
    }
}

/// What a finger is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Nothing,
    CloseMenu,
    More(usize),
    Row(PageMenuAction, usize),
    Ask(PagesRequest),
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
    /// *Dark paper*, when the current page has an image (T254).
    pub dark_page: Option<Aabb>,
    /// *On all pages*, when some page has an image (T254).
    pub dark_all: Option<Aabb>,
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
    let grid = Grid::new(editor, viewport, insets, hand);
    let (frame, clip) = (grid.frame, grid.clip);
    let scroll = panel.scroll.clamp(0.0, grid.max_scroll);
    let count = editor.page_count();
    let shows = |card: &Aabb| card.max.y > clip.min.y && card.min.y < clip.max.y;
    let cards = (0..count)
        .map(|page| (page, grid.cell(page, scroll)))
        .filter(|(_, card)| shows(card))
        .map(|(page, card)| {
            let below = card.max.y - LABEL_DP;
            PageCard {
                page,
                card,
                preview: Aabb {
                    min: card.min,
                    max: Vec2::new(card.max.x, below),
                },
                more: area(card.max.x - TARGET_DP, below, TARGET_DP, TARGET_DP),
                current: page == editor.page(),
            }
        })
        .collect();
    let add = Some(grid.cell(count, scroll)).filter(shows);
    let menu = panel.menu.filter(|&page| page < count).map(|page| {
        let card = grid.cell(page, scroll);
        menu_rows(card.max, safe_rect(viewport, insets))
    });
    let (left, low) = (clip.min.x, frame.max.y - TARGET_DP - PAD_DP * 0.5);
    let dots = area(left, low, DOTS_DP, TARGET_DP);
    let clear_background = editor
        .background()
        .map(|_| area(left + DOTS_DP + GAP_DP, low, CLEAR_DP, TARGET_DP));
    PanelLayout {
        frame,
        clip,
        columns: grid.columns,
        max_scroll: grid.max_scroll,
        cards,
        add,
        menu,
        dots,
        clear_background,
        dark_page: editor
            .background()
            .map(|_| area(left, low - TARGET_DP - GAP_DP, DARK_DP, TARGET_DP)),
        dark_all: papers(editor).next().map(|_| {
            let x = left + DARK_DP + GAP_DP;
            area(x, low - TARGET_DP - GAP_DP, DARK_DP, TARGET_DP)
        }),
    }
}

/// Whether each image of the drawing is dark paper, by page with an image.
fn papers(editor: &Editor) -> impl Iterator<Item = bool> {
    (0..editor.page_count()).filter_map(|page| {
        let image = editor.page_document(page)?.background()?;
        Some(image.is_dark())
    })
}

/// The footer has a second row, for dark paper, when some page has an image.
fn footer_height(editor: &Editor) -> f32 {
    if papers(editor).next().is_some() {
        FOOTER_DP + TARGET_DP + GAP_DP
    } else {
        FOOTER_DP
    }
}

/// The rows of the menu of the card that ends at `corner`: under its
/// button, else above it, always inside `safe`.
fn menu_rows(corner: Vec2, safe: Aabb) -> [(PageMenuAction, Aabb); 7] {
    let height = TARGET_DP * PageMenuAction::ALL.len() as f32;
    let x = (corner.x - MENU_DP)
        .min(safe.max.x - MENU_DP)
        .max(safe.min.x);
    let above = corner.y - TARGET_DP - height;
    let mut y = if corner.y + height <= safe.max.y {
        corner.y
    } else {
        above
    };
    y = y.min(safe.max.y - height).max(safe.min.y);
    PageMenuAction::ALL.map(|action| {
        let row = area(x, y, MENU_DP, TARGET_DP);
        y += TARGET_DP;
        (action, row)
    })
}

fn area(x: f32, y: f32, width: f32, height: f32) -> Aabb {
    let min = Vec2::new(x, y);
    Aabb {
        min,
        max: min + Vec2::new(width, height),
    }
}

/// The measures of the grid: it does not depend on the scroll.
struct Grid {
    // The footer is taller with the dark paper row (T254).
    frame: Aabb,
    clip: Aabb,
    columns: usize,
    card: Vec2,
    max_scroll: f32,
}

impl Grid {
    fn new(editor: &Editor, viewport: Vec2, insets: SafeInsets, _hand: Handedness) -> Self {
        let safe = safe_rect(viewport, insets);
        let width = (safe.width() - PAD_DP).min(MAX_WIDTH_DP);
        let height = safe.height() - PAD_DP;
        let frame = area(
            safe.center().x - width * 0.5,
            safe.min.y + PAD_DP * 0.5,
            width,
            height,
        );
        let clip = area(
            frame.min.x + PAD_DP,
            frame.min.y + HEADER_DP,
            width - PAD_DP * 2.0,
            (height - HEADER_DP - footer_height(editor)).max(0.0),
        );
        let columns: usize = if viewport.x <= NARROW_DP { 2 } else { 3 };
        let wide = (clip.width() - GAP_DP * (columns - 1) as f32) / columns as f32;
        let card = Vec2::new(wide, wide * SHAPE + LABEL_DP);
        // The pages and the *Blank page* card after them.
        let rows = editor.page_count() / columns + 1;
        let whole = rows as f32 * (card.y + GAP_DP) - GAP_DP;
        let max_scroll = (whole - clip.height()).max(0.0);
        Self {
            frame,
            clip,
            columns,
            card,
            max_scroll,
        }
    }

    /// The top of the row of cell `index`, from the top of the grid.
    fn row_top(&self, index: usize) -> f32 {
        (index / self.columns) as f32 * (self.card.y + GAP_DP)
    }

    fn cell(&self, index: usize, scroll: f32) -> Aabb {
        let column = (index % self.columns) as f32;
        area(
            self.clip.min.x + column * (self.card.x + GAP_DP),
            self.clip.min.y + self.row_top(index) - scroll,
            self.card.x,
            self.card.y,
        )
    }
}

/// One preview that was asked for.
struct Kept<G: Gpu> {
    /// `None` when it failed: it is not tried again.
    texture: Option<G::Texture>,
    /// The clock of the last step that wanted it.
    used: u64,
}

/// Whether `page` can be drawn with its image.
fn image_ready<G: Gpu>(ctx: &RenderCtx<G>, editor: &Editor, page: usize) -> bool {
    let document = editor.page_document(page);
    ctx.background_ready(document.and_then(|document| document.background()))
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
        self.clock += 1;
        let mut missing = None;
        for &page in pages {
            let Some(stamp) = editor.page_stamp(page) else {
                continue;
            };
            match self.kept.get_mut(&stamp) {
                Some(kept) => kept.used = self.clock,
                None if missing.is_none() && image_ready(ctx, editor, page) => {
                    missing = Some((page, stamp));
                }
                None => {}
            }
        }
        let Some((page, stamp)) = missing else {
            return false;
        };
        let texture = page_image::thumbnail(ctx, editor, page, PREVIEW_SIZE, samples)
            .ok()
            .and_then(|image| upload(ctx, PREVIEW_SIZE, &image.rgba));
        let used = self.clock;
        self.kept.insert(stamp, Kept { texture, used });
        self.rendered += 1;
        while self.kept.len() > KEPT_PREVIEWS {
            let oldest = self
                .kept
                .iter()
                .filter(|(_, kept)| kept.used < used)
                .min_by_key(|(_, kept)| kept.used)
                .map(|(&stamp, _)| stamp);
            let Some(oldest) = oldest else { break };
            self.kept.remove(&oldest);
        }
        true
    }

    /// The first of `pages` whose preview waits for its background image.
    #[must_use]
    pub fn wants_image(
        &self,
        ctx: &RenderCtx<G>,
        editor: &Editor,
        pages: &[usize],
    ) -> Option<usize> {
        pages.iter().copied().find(|&page| {
            editor
                .page_stamp(page)
                .is_some_and(|stamp| !self.kept.contains_key(&stamp))
                && !image_ready(ctx, editor, page)
        })
    }

    /// The preview of the content with `stamp`.
    #[must_use]
    pub fn texture(&self, stamp: PageStamp) -> Option<&G::Texture> {
        self.kept.get(&stamp)?.texture.as_ref()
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

/// Draws the dark paper switches, ringed when on.
fn draw_paper_switch<G: Gpu>(ctx: &mut RenderCtx<G>, found: &PanelLayout, editor: &Editor) {
    let dark = editor
        .background()
        .is_some_and(crate::core::background::BackgroundImage::is_dark);
    let all_dark = papers(editor).all(|dark| dark);
    for (rect, name, on) in [
        (found.dark_page, "Dark paper", dark),
        (found.dark_all, "On all pages", all_dark),
    ] {
        let Some(rect) = rect else { continue };
        boxed(ctx, rect);
        if on {
            ui_shapes::ring(ctx, rect, RADIUS, 2.0, hex_color(theme::TOOLBAR_ACTIVE));
        }
        centred(ctx, name, rect, hex_color(theme::TOOLBAR_TEXT));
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
    let found = layout(panel, editor, viewport, insets, hand);
    let text = hex_color(theme::TOOLBAR_TEXT);
    let dim = hex_color(theme::MENU_DIM_TEXT);
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    let island = hex_color(theme::MENU_ISLAND);
    let canvas = hex_color(theme::CANVAS);
    boxed(ctx, found.frame);
    for card in &found.cards {
        ui_shapes::fill(ctx, card.preview, 0.0, canvas);
        match editor.page_stamp(card.page) {
            Some(stamp) => {
                if let Some(texture) = previews.texture(stamp) {
                    ctx.draw_texture_quad(texture, card.preview, false);
                }
            }
            None => centred(ctx, "empty", card.preview, dim),
        }
        if card.current {
            ui_shapes::ring(ctx, card.card, RADIUS, 3.0, accent);
        } else {
            ui_shapes::ring(ctx, card.card, RADIUS, 1.0, hex_color(theme::MENU_BORDER));
        }
        let number = (card.page + 1).to_string();
        label(
            ctx,
            &number,
            card.card.min.x + PAD_DP,
            card.more.center().y,
            text,
        );
        icon(ctx, Icon::Overflow, card.more.center(), text);
    }
    if let Some(add) = found.add {
        boxed(ctx, add);
        icon(ctx, Icon::Plus, add.center() - Vec2::new(0.0, 16.0), text);
        let low = Aabb {
            min: Vec2::new(add.min.x, add.center().y),
            max: Vec2::new(add.max.x, add.center().y + 24.0),
        };
        centred(ctx, "Blank page", low, text);
    }

    // The header and the footer cover the cards scrolled under them.
    let (frame, clip) = (found.frame, found.clip);
    let header = Aabb {
        min: frame.min,
        max: Vec2::new(frame.max.x, clip.min.y),
    };
    let footer = Aabb {
        min: Vec2::new(frame.min.x, clip.max.y),
        max: frame.max,
    };
    ui_shapes::fill(ctx, header, 0.0, island);
    ui_shapes::fill(ctx, footer, 0.0, island);
    label(ctx, "Pages", clip.min.x, header.center().y, text);
    boxed(ctx, found.dots);
    if editor.helpers().grid_snap {
        ui_shapes::ring(ctx, found.dots, RADIUS, 2.0, accent);
    }
    centred(ctx, "Dots on the canvas", found.dots, text);
    if let Some(clear) = found.clear_background {
        boxed(ctx, clear);
        centred(ctx, "Remove the background image", clear, text);
    }
    draw_paper_switch(ctx, &found, editor);

    if let Some((rows, page)) = found.menu.zip(panel.menu) {
        let whole = Aabb {
            min: rows[0].1.min,
            max: rows[rows.len() - 1].1.max,
        };
        boxed(ctx, whole);
        for (action, row) in rows {
            let color = match action {
                _ if !action.is_enabled(page, editor) => dim,
                PageMenuAction::Delete => hex_color(theme::RED),
                PageMenuAction::AddAfter
                | PageMenuAction::Duplicate
                | PageMenuAction::MoveEarlier
                | PageMenuAction::MoveLater
                | PageMenuAction::Export
                | PageMenuAction::Clear => text,
            };
            let middle = row.center().y;
            icon(
                ctx,
                action.icon(),
                Vec2::new(row.min.x + 24.0, middle),
                color,
            );
            label(ctx, action.label(), row.min.x + 48.0, middle, color);
        }
    }
}

/// A rounded box with a border.
fn boxed<G: Gpu>(ctx: &mut RenderCtx<G>, rect: Aabb) {
    ui_shapes::fill(ctx, rect, RADIUS, hex_color(theme::MENU_ISLAND));
    ui_shapes::ring(ctx, rect, RADIUS, 1.0, hex_color(theme::MENU_BORDER));
}

fn icon<G: Gpu>(ctx: &mut RenderCtx<G>, icon: Icon, center: Vec2, color: Color) {
    let size = Vec2::new(ICON_DP, ICON_DP);
    let rect = area(
        center.x - ICON_DP * 0.5,
        center.y - ICON_DP * 0.5,
        size.x,
        size.y,
    );
    ui_shapes::icon(ctx, icon, rect, 2.0, color);
}

/// `text` with its left end at `x`, centred on the height `middle`.
fn label<G: Gpu>(ctx: &mut RenderCtx<G>, text: &str, x: f32, middle: f32, color: Color) {
    let y = middle + ui_text::measure("A", TEXT_PX).offset_y * 0.5;
    ctx.draw_menu_label(text, x, y, TEXT_PX, color);
}

fn centred<G: Gpu>(ctx: &mut RenderCtx<G>, text: &str, rect: Aabb, color: Color) {
    let text = cut(text, TEXT_PX, rect.width());
    let x = rect.center().x - ui_text::measure(&text, TEXT_PX).width * 0.5;
    label(ctx, &text, x, rect.center().y, color);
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

    /// T254 AC-6.
    #[test]
    fn dark_paper_switch_can_apply_to_all() {
        // Assert: no image, no switch.
        let mut editor = paged(2, 0, false);
        let found = laid(&opened(&editor), &editor);
        assert_eq!((found.dark_page, found.dark_all), (None, None));

        let png = must(encode_png(2, 2, &[200; 16]).ok(), "PNG");
        let image = must(
            BackgroundImage::from_png(png, Vec2::ZERO, 1.0).ok(),
            "image",
        );
        editor.load_background(image);
        for dark in [false, true] {
            editor.set_dark_paper(dark);
            for view in [VIEW, Vec2::new(540.0, 900.0)] {
                let insets = SafeInsets::default();
                let panel = PagesPanel::open(&editor, view, insets, HAND);
                let found = layout(&panel, &editor, view, insets, HAND);
                let page = must(found.dark_page, "dark paper");
                let all = must(found.dark_all, "on all pages");
                let clear = must(found.clear_background, "remove the background");
                let targets = [page, all, clear, found.dots];
                for (index, &target) in targets.iter().enumerate() {
                    assert!(is_target(target) && inside(found.frame, target));
                    assert!(apart(target, found.clip));
                    for &other in &targets[index + 1..] {
                        assert!(apart(target, other), "{view:?}");
                    }
                }
            }

            // Act, Assert: the opposite of what the page has.
            let mut panel = opened(&editor);
            let found = laid(&panel, &editor);
            for (target, request) in [
                (found.dark_page, PagesRequest::DarkPaper(!dark)),
                (found.dark_all, PagesRequest::DarkPaperAll(!dark)),
            ] {
                let pos = must(target, "switch").center();
                assert_eq!(tap(&mut panel, &editor, pos), Some(request));
            }
        }

        // Assert: from a page with no image, only the one for all pages, which
        // turns the dark paper off when every image has it.
        editor.apply(Command::GoToPage(1));
        let mut panel = opened(&editor);
        let found = laid(&panel, &editor);
        assert_eq!(found.dark_page, None);
        let all = must(found.dark_all, "on all pages").center();
        let request = PagesRequest::DarkPaperAll(false);
        assert_eq!(tap(&mut panel, &editor, all), Some(request));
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

    /// T256 AC-2.
    #[test]
    fn preview_waits_for_every_image() {
        // Arrange: the second of three pages has an image and a background.
        let mut editor = paged(3, 1, true);
        let image = |grey: u8| {
            let png = must(encode_png(2, 2, &[grey; 16]).ok(), "PNG");
            must(
                BackgroundImage::from_png(png, Vec2::ZERO, 1.0).ok(),
                "image",
            )
        };
        let (shape, background) = (image(200), image(100));
        assert!(editor.set_background(Some(shape.clone())));
        assert!(editor.background_to_image());
        assert!(editor.set_background(Some(background.clone())));
        let all = [0, 1, 2];
        let mut ctx = ctx();
        ctx.set_decode_ahead(true);
        let mut previews = PagePreviews::new();
        assert_eq!(step_all(&mut previews, &mut ctx, &editor, &all), 2);

        // Act, Assert: the background alone is not enough.
        assert!(ctx.put_background(&must(background.decode().ok(), "pixels")));
        assert_eq!(step_all(&mut previews, &mut ctx, &editor, &all), 0);
        assert_eq!(previews.wants_image(&ctx, &editor, &all), Some(1));

        // Act, Assert
        assert!(ctx.put_background(&must(shape.decode().ok(), "pixels")));
        assert_eq!(step_all(&mut previews, &mut ctx, &editor, &all), 1);
        assert!(has_texture(&previews, &editor, 1));
        assert_eq!(previews.wants_image(&ctx, &editor, &all), None);
    }

    /// T252 AC-2.
    #[test]
    fn preview_waits_for_its_image() {
        // Arrange: the second of three pages has an image.
        let mut editor = paged(3, 1, true);
        let png = must(encode_png(2, 2, &[200; 16]).ok(), "PNG");
        let image = must(
            BackgroundImage::from_png(png, Vec2::ZERO, 1.0).ok(),
            "image",
        );
        assert!(editor.set_background(Some(image.clone())));
        let all = [0, 1, 2];

        // Act, Assert: with no worker nothing waits.
        let mut desktop = ctx();
        let mut previews = PagePreviews::new();
        assert_eq!(previews.wants_image(&desktop, &editor, &all), None);
        assert_eq!(step_all(&mut previews, &mut desktop, &editor, &all), 3);

        // Act, Assert: with one, the others are made and this one is asked for.
        let mut ctx = ctx();
        ctx.set_decode_ahead(true);
        let mut previews = PagePreviews::new();
        assert_eq!(step_all(&mut previews, &mut ctx, &editor, &all), 2);
        assert_eq!(previews.rendered(), 2);
        assert!(!has_texture(&previews, &editor, 1));
        assert_eq!(previews.wants_image(&ctx, &editor, &all), Some(1));
        assert_eq!(previews.wants_image(&ctx, &editor, &[0, 2, 99]), None);

        // Act, Assert: the image arrives.
        assert!(ctx.put_background(&must(image.decode().ok(), "pixels")));
        assert_eq!(step_all(&mut previews, &mut ctx, &editor, &all), 1);
        assert!(has_texture(&previews, &editor, 1));

        // Act, Assert: the preview stays when the image goes.
        ctx.retain_backgrounds(&[]);
        assert_eq!(previews.wants_image(&ctx, &editor, &all), None);
        assert_eq!(step_all(&mut previews, &mut ctx, &editor, &all), 0);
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
