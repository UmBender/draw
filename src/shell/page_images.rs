//! The images of the pages near the current one, decoded on a worker thread
//! (ADR-T252-1).

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use draw_gfx::background::{Picture, page_pictures};
use draw_gfx::gpu::Gpu;

use crate::core::background::{DecodedImage, ImageKey, nearby_pages};
use crate::core::editor::Editor;
use crate::shell::render_ctx::RenderCtx;

/// How soon to look again for a decode that runs.
const POLL: Duration = Duration::from_millis(16);

/// What one [`PageImages::step`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImagesTurn {
    /// The image of the page shown arrived.
    pub changed: bool,
    /// How soon to step again: while a decode runs, or waits for the extra
    /// texture to go.
    pub wake: Option<Duration>,
}

/// Keeps the images of the current page and its neighbours ready, one decode
/// at a time on a thread of its own.
#[derive(Debug)]
pub struct PageImages {
    /// The images to decode. The worker ends when this is dropped.
    jobs: Sender<Picture>,
    /// What the worker made: `None` for an image that failed.
    done: Receiver<Option<DecodedImage>>,
    /// The image being decoded.
    running: Option<ImageKey>,
    /// The images that failed, which are not tried again.
    failed: Vec<ImageKey>,
}

impl PageImages {
    /// Decodes with [`Picture::decode`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_decoder(|image| image.decode().ok())
    }

    /// Decodes with `decode`, on the worker thread.
    #[must_use]
    pub fn with_decoder<D>(decode: D) -> Self
    where
        D: Fn(&Picture) -> Option<DecodedImage> + Send + 'static,
    {
        let (jobs, todo) = channel::<Picture>();
        let (finished, done) = channel();
        let worker = std::thread::Builder::new().name("page-images".to_owned());
        // It ends when either channel closes. Nobody waits for it.
        let started = worker.spawn(move || {
            for image in todo {
                if finished.send(decode(&image)).is_err() {
                    break;
                }
            }
        });
        if let Err(err) = started {
            // The channels are closed: every image stays its paper.
            eprintln!("page images: {err}");
        }
        Self {
            jobs,
            done,
            running: None,
            failed: Vec::new(),
        }
    }

    /// One loop turn, before the frame: takes in a finished decode, drops the
    /// textures that are not wanted and starts the next decode. `extra` is
    /// one more page whose image is wanted, after the pages nearby.
    pub fn step<G: Gpu>(
        &mut self,
        ctx: &mut RenderCtx<G>,
        editor: &Editor,
        extra: Option<usize>,
    ) -> ImagesTurn {
        let pictures_of = |page| -> Vec<Picture> {
            editor
                .page_document(page)
                .map_or_else(Vec::new, page_pictures)
        };
        let mut near: Vec<Picture> = Vec::new();
        let mut keep: Vec<ImageKey> = Vec::new();
        for image in nearby_pages(editor.page(), editor.page_count()).flat_map(pictures_of) {
            if !keep.contains(&image.key()) {
                keep.push(image.key());
                near.push(image);
            }
        }
        let extra: Vec<Picture> = extra.map_or_else(Vec::new, pictures_of);

        // An extra texture of an earlier turn goes before the pages nearby
        // are decoded.
        let arrived = self.take_done();
        if self.first_missing(ctx, &near).is_none() {
            keep.extend(extra.iter().map(Picture::key));
        }
        ctx.retain_backgrounds(&keep);

        let mut turn = ImagesTurn::default();
        let mut extra_arrived = false;
        if let Some(image) = arrived {
            // A picture of a page nearby is not an extra one.
            let is_extra = extra.iter().any(|extra| extra.key() == image.key)
                && !near.iter().any(|near| near.key() == image.key);
            if is_extra || keep.contains(&image.key) {
                if ctx.put_background(&image) {
                    extra_arrived = is_extra;
                    turn.changed = page_pictures(editor.document())
                        .iter()
                        .any(|shown| shown.key() == image.key);
                } else {
                    self.failed.push(image.key);
                }
            }
        }

        let next = self
            .first_missing(ctx, &near)
            .or_else(|| self.first_missing(ctx, &extra));
        if let Some(image) = next
            && self.running.is_none()
            && !extra_arrived
        {
            self.start(image);
        }
        turn.wake = (self.running.is_some() || next.is_some()).then_some(POLL);
        turn
    }

    /// The first of `images` that has no texture and did not fail.
    fn first_missing<'a, G: Gpu>(
        &self,
        ctx: &RenderCtx<G>,
        images: &'a [Picture],
    ) -> Option<&'a Picture> {
        images
            .iter()
            .find(|image| !ctx.picture_ready(image) && !self.failed.contains(&image.key()))
    }

    /// Hands `image` to the worker.
    fn start(&mut self, image: &Picture) {
        if self.jobs.send(image.clone()).is_ok() {
            self.running = Some(image.key());
        } else {
            self.failed.push(image.key());
        }
    }

    /// The decode that ended since the last turn, if it went well.
    fn take_done(&mut self) -> Option<DecodedImage> {
        let image = match self.done.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(image) => image,
            // The worker is gone.
            Err(TryRecvError::Disconnected) => None,
        };
        let key = self.running.take();
        if image.is_none() {
            self.failed.extend(key);
        }
        image
    }
}

impl Default for PageImages {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use super::{ImagesTurn, PageImages};
    use crate::core::background::{BackgroundImage, ImageKey};
    use crate::core::camera::Camera;
    use crate::core::command::Command;
    use crate::core::editor::Editor;
    use crate::core::geom::Vec2;
    use crate::shell::export::encode_png;
    use crate::shell::recording::{GpuCall, RecordingGpu};
    use crate::shell::render_ctx::RenderCtx;
    use crate::shell::retained::RetainedScene;
    use draw_gfx::gpu::{Command as GpuCommand, Geometry};

    type Ctx = RenderCtx<RecordingGpu>;

    /// Turns of one millisecond before a test gives up.
    const TURNS: usize = 10_000;

    /// A context of the tablet interface.
    fn ahead() -> Ctx {
        let mut ctx = RenderCtx::new(RecordingGpu::new());
        ctx.set_decode_ahead(true);
        ctx
    }

    /// A 2 × 2 image of one colour.
    fn image(rgba: [u8; 4]) -> BackgroundImage {
        let png = encode_png(2, 2, &rgba.repeat(4)).unwrap_or_else(|err| panic!("{err}"));
        BackgroundImage::from_png(png, Vec2::ZERO, 1.0).unwrap_or_else(|err| panic!("{err}"))
    }

    /// An editor with these images, one on each page, showing `current`.
    fn with_images(images: Vec<BackgroundImage>, current: usize) -> Editor {
        let mut editor = Editor::new();
        let count = images.len();
        for (page, image) in images.into_iter().enumerate() {
            editor.apply(Command::GoToPage(page));
            assert!(editor.set_background(Some(image)));
        }
        editor.apply(Command::GoToPage(current));
        assert_eq!((editor.page_count(), editor.page()), (count, current));
        editor
    }

    /// `count` pages with different images.
    fn paged(count: u8, current: usize) -> Editor {
        with_images((0..count).map(|i| image([i, 0, 0, 255])).collect(), current)
    }

    fn on_page(editor: &Editor, page: usize) -> &BackgroundImage {
        editor
            .page_document(page)
            .and_then(|document| document.background())
            .unwrap_or_else(|| panic!("no image on page {page}"))
    }

    fn key(editor: &Editor, page: usize) -> ImageKey {
        on_page(editor, page).key()
    }

    /// The pages whose image is ready to be drawn.
    fn ready(ctx: &Ctx, editor: &Editor) -> Vec<usize> {
        (0..editor.page_count())
            .filter(|&page| ctx.background_ready(Some(on_page(editor, page))))
            .collect()
    }

    /// Steps until nothing is left to do; whether the page shown changed.
    fn settle(
        images: &mut PageImages,
        ctx: &mut Ctx,
        editor: &Editor,
        extra: Option<usize>,
        mut each: impl FnMut(&Ctx, &ImagesTurn),
    ) -> bool {
        let mut changed = false;
        for _ in 0..TURNS {
            let turn = images.step(ctx, editor, extra);
            changed |= turn.changed;
            each(ctx, &turn);
            if turn.wake.is_none() {
                return changed;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("it never settles");
    }

    /// The other side of a decoder that waits for the test.
    struct Held {
        started: Receiver<ImageKey>,
        /// `true` lets one decode end, `false` makes one fail.
        release: Sender<bool>,
    }

    fn held() -> (PageImages, Held) {
        let (start, started) = channel();
        let (release, gate) = channel::<bool>();
        let images = PageImages::with_decoder(move |image| {
            start.send(image.key()).ok()?;
            if gate.recv().ok()? {
                image.decode().ok()
            } else {
                None
            }
        });
        (images, Held { started, release })
    }

    impl Held {
        fn let_go(&self, ok: bool) {
            assert!(self.release.send(ok).is_ok(), "the worker is gone");
        }

        /// Steps until a decode starts: its image, and whether the page
        /// shown changed on the way.
        fn next(
            &self,
            images: &mut PageImages,
            ctx: &mut Ctx,
            editor: &Editor,
            extra: Option<usize>,
        ) -> (ImageKey, bool) {
            let mut changed = false;
            for _ in 0..TURNS {
                changed |= images.step(ctx, editor, extra).changed;
                if let Ok(key) = self.started.recv_timeout(Duration::from_millis(1)) {
                    return (key, changed);
                }
            }
            panic!("no decode starts");
        }

        /// No decode has started since the last one that was seen.
        fn is_quiet(&self) -> bool {
            let wait = Duration::from_millis(20);
            self.started.recv_timeout(wait).is_err()
        }
    }

    /// How the image of the page shown is drawn: with a texture or not, and
    /// in which colour; `None` when nothing is drawn.
    fn drawn(ctx: &mut Ctx, editor: &Editor) -> Option<(bool, [u8; 4])> {
        let camera = Camera::default();
        let mut found = Vec::new();
        for world in [false, true] {
            ctx.gpu_mut().take_calls();
            if world {
                ctx.draw_background_world(editor.background(), &camera);
            } else {
                ctx.draw_background(editor.background(), &camera);
            }
            let calls = ctx.gpu_mut().take_calls();
            let draws = calls.iter().filter_map(|call| match call {
                GpuCall::Submit { commands } => Some(commands),
                _ => None,
            });
            let mut draws = draws.flatten().filter_map(|command| match command {
                GpuCommand::Draw {
                    texture,
                    geometry: Geometry::Inline { vertices, .. },
                    ..
                } => {
                    let color = vertices[0].color;
                    assert!(vertices.iter().all(|vertex| vertex.color == color));
                    Some((texture.is_some(), color))
                }
                _ => None,
            });
            found.push(draws.next());
            assert_eq!(draws.next(), None, "one draw at most");
        }
        assert_eq!(found[0], found[1], "both renderers draw the same");
        found[0]
    }

    // ---- AC-1 memory --------------------------------------------------------

    #[test]
    fn only_nearby_pages_are_decoded() {
        // Arrange: the sizes are counted as if each page were A4 at 200 dpi.
        const PAGE_BYTES: usize = 1654 * 2339 * 4;
        let mut editor = paged(40, 0);
        let mut ctx = ahead();
        let mut images = PageImages::new();
        let check = |ctx: &Ctx, turn: &ImagesTurn| {
            let decoding = if turn.wake.is_some() { 2 } else { 0 };
            let textures = ctx.background_count();
            assert!(textures <= 4, "{textures}");
            assert!((textures + decoding) * PAGE_BYTES < 80_000_000);
        };

        for current in 0..40 {
            // Act
            editor.apply(Command::GoToPage(current));
            settle(&mut images, &mut ctx, &editor, None, check);

            // Assert
            let nearby: Vec<usize> = (0..40_usize)
                .filter(|page| page.abs_diff(current) <= 1)
                .collect();
            assert_eq!(ready(&ctx, &editor), nearby);
            assert_eq!(ctx.background_count(), nearby.len());

            // Act, Assert: one more for the panel.
            let far = (current + 10) % 40;
            settle(&mut images, &mut ctx, &editor, Some(far), check);
            assert!(ctx.background_ready(Some(on_page(&editor, far))));
            assert_eq!(ctx.background_count(), nearby.len() + 1);
        }
    }

    #[test]
    fn extra_image_is_dropped_before_the_next_decode() {
        // Arrange: pages 4 to 6 are ready and page 9 is being decoded.
        let mut editor = paged(10, 5);
        let mut ctx = ahead();
        let (mut images, held) = held();
        (0..3).for_each(|_| held.let_go(true));
        settle(&mut images, &mut ctx, &editor, None, |_, _| {});
        assert_eq!(held.started.try_iter().count(), 3);
        let (extra, _) = held.next(&mut images, &mut ctx, &editor, Some(9));
        assert_eq!(extra, key(&editor, 9));

        // Act: another page is shown, and then the extra image arrives.
        editor.apply(Command::GoToPage(2));
        held.let_go(true);
        let mut turn = images.step(&mut ctx, &editor, Some(9));
        for _ in 0..TURNS {
            if ctx.background_ready(Some(on_page(&editor, 9))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
            turn = images.step(&mut ctx, &editor, Some(9));
        }

        // Assert: it can be used in this turn, and the page shown waits.
        assert_eq!(ready(&ctx, &editor), [9]);
        assert!(held.is_quiet());
        assert!(turn.wake.is_some(), "there is more to decode");
        assert!(!turn.changed);

        // Act, Assert
        let (next, _) = held.next(&mut images, &mut ctx, &editor, None);
        assert_eq!(next, key(&editor, 2));
        assert_eq!(ctx.background_count(), 0);
    }

    // ---- AC-2 turning pages -------------------------------------------------

    #[test]
    fn page_turn_never_waits_for_a_decode() {
        // Arrange: the second page has dark paper.
        let dark = image([1, 0, 0, 255]).with_dark(true);
        let paper = dark.paper().unwrap_or_else(|| panic!("it is opaque"));
        let mut editor = with_images(vec![image([0, 0, 0, 255]), dark], 0);
        let mut ctx = ahead();
        let (mut images, held) = held();

        // Act, Assert: the decoder is blocked, and the page is its paper.
        let turn = images.step(&mut ctx, &editor, None);
        assert!(!turn.changed && turn.wake.is_some());
        assert_eq!(drawn(&mut ctx, &editor), Some((false, [255; 4])));
        assert_eq!(ctx.background_count(), 0);

        // Act, Assert: the same after a page turn.
        editor.apply(Command::GoToPage(1));
        let turn = images.step(&mut ctx, &editor, None);
        assert!(!turn.changed && turn.wake.is_some());
        assert_eq!(drawn(&mut ctx, &editor), Some((false, paper)));

        // Act, Assert: once released, a later step has the image.
        held.let_go(true);
        held.let_go(true);
        assert!(settle(&mut images, &mut ctx, &editor, None, |_, _| {}));
        assert_eq!(drawn(&mut ctx, &editor), Some((true, [255; 4])));
        assert!(!images.step(&mut ctx, &editor, None).changed, "only once");
    }

    #[test]
    fn image_with_holes_shows_nothing_before_it_is_ready() {
        let editor = with_images(vec![image([9, 9, 9, 100])], 0);
        let mut ctx = ahead();
        assert_eq!(drawn(&mut ctx, &editor), None);
        assert!(settle(
            &mut PageImages::new(),
            &mut ctx,
            &editor,
            None,
            |_, _| {}
        ));
        assert_eq!(drawn(&mut ctx, &editor), Some((true, [255; 4])));
    }

    #[test]
    fn desktop_draws_the_image_at_once() {
        // Arrange: no worker, as before.
        let mut editor = paged(3, 0);
        let mut ctx = RenderCtx::new(RecordingGpu::new());
        for page in 0..3 {
            editor.apply(Command::GoToPage(page));

            // Act, Assert
            assert!(ctx.background_ready(editor.background()));
            assert_eq!(drawn(&mut ctx, &editor), Some((true, [255; 4])));
            assert_eq!(ctx.background_count(), 1);
        }
    }

    #[test]
    fn neighbours_are_decoded_after_the_current_page() {
        // Arrange
        let mut editor = paged(10, 4);
        let mut ctx = ahead();
        let (mut images, held) = held();

        // Act, Assert: current, next, previous, the panel's; one at a time.
        for (page, shown_arrived) in [(4, false), (5, true), (3, false), (8, false)] {
            let next = held.next(&mut images, &mut ctx, &editor, Some(8));
            assert_eq!(next, (key(&editor, page), shown_arrived), "page {page}");
            images.step(&mut ctx, &editor, Some(8));
            assert!(held.is_quiet(), "one at a time");
            held.let_go(true);
        }
        settle(&mut images, &mut ctx, &editor, Some(8), |_, _| {});
        assert_eq!(ready(&ctx, &editor), [3, 4, 5, 8]);

        // Act, Assert: a turn to a neighbour decodes only the new one.
        editor.apply(Command::GoToPage(5));
        let next = held.next(&mut images, &mut ctx, &editor, None);
        assert_eq!(next, (key(&editor, 6), false));
        held.let_go(true);
        assert!(!settle(&mut images, &mut ctx, &editor, None, |_, _| {}));
        assert!(held.is_quiet());
        assert_eq!(ready(&ctx, &editor), [4, 5, 6]);
    }

    #[test]
    fn late_image_of_a_left_page_is_dropped() {
        // Arrange: page 0 is being decoded when another is shown.
        let mut editor = paged(10, 0);
        let mut ctx = ahead();
        let (mut images, held) = held();
        let (first, _) = held.next(&mut images, &mut ctx, &editor, None);
        assert_eq!(first, key(&editor, 0));
        editor.apply(Command::GoToPage(7));

        // Act
        held.let_go(true);
        let next = held.next(&mut images, &mut ctx, &editor, None);

        // Assert
        assert_eq!(next, (key(&editor, 7), false));
        assert_eq!(ctx.background_count(), 0);

        // Act, Assert: one that is wanted again when it arrives is used.
        editor.apply(Command::GoToPage(0));
        images.step(&mut ctx, &editor, None);
        editor.apply(Command::GoToPage(7));
        held.let_go(true);
        let next = held.next(&mut images, &mut ctx, &editor, None);
        assert_eq!(next, (key(&editor, 8), true));
    }

    #[test]
    fn failed_decode_is_not_repeated() {
        // Arrange
        let mut editor = paged(2, 0);
        let mut ctx = ahead();
        let (mut images, held) = held();
        let (first, _) = held.next(&mut images, &mut ctx, &editor, None);
        assert_eq!(first, key(&editor, 0));

        // Act
        held.let_go(false);
        let next = held.next(&mut images, &mut ctx, &editor, None);
        held.let_go(true);

        // Assert: the next one has its turn, and the failed one stays paper.
        assert_eq!(next, (key(&editor, 1), false));
        assert!(!settle(&mut images, &mut ctx, &editor, None, |_, _| {}));
        assert_eq!(drawn(&mut ctx, &editor), Some((false, [255; 4])));
        for page in [1, 0] {
            editor.apply(Command::GoToPage(page));
            settle(&mut images, &mut ctx, &editor, None, |_, _| {});
            assert!(held.is_quiet());
        }
        assert_eq!(ctx.background_count(), 1);
    }

    // ---- T256 images that are shapes ----------------------------------------

    /// Puts `images` (bottom to top) and then `background` on the page shown.
    fn fill(editor: &mut Editor, images: &[BackgroundImage], background: Option<BackgroundImage>) {
        for image in images.iter().rev() {
            assert!(editor.set_background(Some(image.clone())));
            assert!(editor.background_to_image());
        }
        if background.is_some() {
            assert!(editor.set_background(background));
        }
    }

    /// How the image shapes of the page shown are drawn, as in [`drawn`].
    fn drawn_images(ctx: &mut Ctx, editor: &Editor) -> Vec<(bool, [u8; 4])> {
        let camera = Camera::default();
        let shapes: Vec<_> = editor.document().shapes().collect();
        let mut found = Vec::new();
        for retained in [false, true] {
            ctx.gpu_mut().take_calls();
            if retained {
                let port = Vec2::new(800.0, 600.0);
                RetainedScene::new().draw(ctx, &shapes, &[], &camera, port);
            } else {
                for (_, shape) in &shapes {
                    ctx.draw_image(shape, &camera);
                }
            }
            let mut draws = Vec::new();
            for call in ctx.gpu_mut().take_calls() {
                let GpuCall::Submit { commands } = call else {
                    continue;
                };
                for command in commands {
                    if let GpuCommand::Draw {
                        texture,
                        geometry: Geometry::Inline { vertices, .. },
                        ..
                    } = command
                    {
                        draws.push((texture.is_some(), vertices[0].color));
                    }
                }
            }
            found.push(draws);
        }
        assert_eq!(found[0], found[1], "both renderers draw the same");
        found.remove(0)
    }

    #[test]
    fn same_image_uploads_once() {
        // Arrange: twice on a page, as its background and on the next page.
        let same = image([1, 0, 0, 255]);
        let dark = same.clone().with_dark(true);
        for (next, textures) in [(same.clone(), 1), (dark, 2)] {
            let mut editor = Editor::new();
            fill(
                &mut editor,
                &[same.clone(), same.clone()],
                Some(same.clone()),
            );
            editor.apply(Command::GoToPage(1));
            fill(&mut editor, &[next], None);
            editor.apply(Command::GoToPage(0));
            let mut ctx = ahead();

            // Act
            settle(&mut PageImages::new(), &mut ctx, &editor, None, |_, _| {});

            // Assert
            assert_eq!(ctx.background_count(), textures);
            let calls = ctx.gpu_mut().take_calls();
            let uploads = calls
                .iter()
                .filter(|call| matches!(call, GpuCall::CreateTexture { .. }));
            assert_eq!(uploads.count(), textures);
            assert_eq!(drawn_images(&mut ctx, &editor), [(true, [255; 4]); 2]);
        }
    }

    #[test]
    fn only_images_of_nearby_pages_are_kept() {
        // Arrange: a background and two images on each of six pages.
        let mut editor = Editor::new();
        for page in 0..6_u8 {
            editor.apply(Command::GoToPage(usize::from(page)));
            let [a, b, c] = [0, 1, 2].map(|i| image([page, i, 0, 255]));
            fill(&mut editor, &[a, b], Some(c));
        }
        let mut ctx = ahead();
        let mut images = PageImages::new();
        for current in 0..6_usize {
            // Act
            editor.apply(Command::GoToPage(current));
            settle(&mut images, &mut ctx, &editor, None, |ctx, _| {
                assert!(ctx.background_count() <= 9);
            });

            // Assert
            let nearby: Vec<usize> = (0..6).filter(|p| current.abs_diff(*p) <= 1).collect();
            let ready: Vec<usize> = (0..6)
                .filter(|page| ctx.page_ready(editor.page_document(*page)))
                .collect();
            assert_eq!(ready, nearby);
            assert_eq!(ctx.background_count(), 3 * nearby.len());
        }

        // Act, Assert: every picture of the extra page.
        settle(&mut images, &mut ctx, &editor, Some(0), |_, _| {});
        assert!(ctx.page_ready(editor.page_document(0)));
        assert_eq!(ctx.background_count(), 9);
    }

    #[test]
    fn background_is_decoded_before_the_images() {
        // Arrange
        let [back, low, high, next_back, next_low] = [1, 2, 3, 4, 5].map(|i| image([i, 0, 0, 255]));
        let mut editor = Editor::new();
        fill(
            &mut editor,
            &[low.clone(), high.clone()],
            Some(back.clone()),
        );
        editor.apply(Command::GoToPage(1));
        fill(
            &mut editor,
            std::slice::from_ref(&next_low),
            Some(next_back.clone()),
        );
        editor.apply(Command::GoToPage(0));
        let mut ctx = ahead();
        let (mut images, held) = held();

        // Act, Assert: each one of the page shown changes it when it arrives.
        let order = [
            (back, false),
            (low, true),
            (high, true),
            (next_back, true),
            (next_low, false),
        ];
        for (wanted, shown_arrived) in order {
            let next = held.next(&mut images, &mut ctx, &editor, None);
            assert_eq!(next, (wanted.key(), shown_arrived));
            held.let_go(true);
        }
        assert!(!settle(&mut images, &mut ctx, &editor, None, |_, _| {}));
        assert!(held.is_quiet());
    }

    #[test]
    fn image_shows_its_paper_until_it_is_ready() {
        // Arrange
        let dark = image([1, 0, 0, 255]).with_dark(true);
        let paper = dark.paper().unwrap_or_else(|| panic!("it is opaque"));
        let holes = image([9, 9, 9, 100]);
        for (image, before) in [(dark, vec![(false, paper)]), (holes, Vec::new())] {
            let mut editor = Editor::new();
            fill(&mut editor, &[image], None);
            let mut ctx = ahead();

            // Act, Assert
            assert_eq!(drawn_images(&mut ctx, &editor), before);
            let mut images = PageImages::new();
            assert!(settle(&mut images, &mut ctx, &editor, None, |_, _| {}));
            assert_eq!(drawn_images(&mut ctx, &editor), [(true, [255; 4])]);
        }
    }

    /// AC-5.
    #[test]
    fn images_return_after_device_loss() {
        let mut editor = Editor::new();
        let [a, b] = [1, 2].map(|i| image([i, 0, 0, 255]));
        fill(&mut editor, &[a, b], None);
        let mut images = PageImages::new();
        for _ in 0..2 {
            // A new device; `drawn_images` makes a new scene.
            let mut ctx = ahead();
            assert_eq!(drawn_images(&mut ctx, &editor), [(false, [255; 4]); 2]);
            assert!(settle(&mut images, &mut ctx, &editor, None, |_, _| {}));
            assert_eq!(drawn_images(&mut ctx, &editor), [(true, [255; 4]); 2]);
        }
    }

    // ---- Edge cases ---------------------------------------------------------

    #[test]
    fn same_image_on_two_pages_is_decoded_once() {
        let same = image([1, 0, 0, 255]);
        let dark = same.clone().with_dark(true);
        let editor = with_images(vec![same.clone(), same, dark], 1);
        let mut ctx = ahead();
        let (mut images, held) = held();
        (0..3).for_each(|_| held.let_go(true));
        settle(&mut images, &mut ctx, &editor, None, |_, _| {});
        let started: Vec<ImageKey> = held.started.try_iter().collect();
        assert_eq!(started, [key(&editor, 1), key(&editor, 2)]);
        assert_eq!(ready(&ctx, &editor), [0, 1, 2]);
        assert_eq!(ctx.background_count(), 2);
    }

    #[test]
    fn lost_textures_are_asked_for_again() {
        let editor = paged(3, 1);
        let mut images = PageImages::new();
        for _ in 0..2 {
            // A new device has no texture.
            let mut ctx = ahead();
            assert!(settle(&mut images, &mut ctx, &editor, None, |_, _| {}));
            assert_eq!(ready(&ctx, &editor), [0, 1, 2]);
        }
    }

    #[test]
    fn pages_with_no_image_ask_for_nothing() {
        let mut ctx = ahead();
        let (mut images, held) = held();
        for extra in [None, Some(0), Some(99)] {
            let turn = images.step(&mut ctx, &Editor::new(), extra);
            assert!(!turn.changed && turn.wake.is_none());
        }
        assert!(held.is_quiet());
        assert!(ctx.background_ready(None));
    }

    #[test]
    fn dropping_it_does_not_wait_for_the_worker() {
        let editor = paged(1, 0);
        let (mut images, held) = held();
        held.next(&mut images, &mut ahead(), &editor, None);
        // The decoder is still blocked: this would hang.
        drop(images);
        held.let_go(true);
    }
}
