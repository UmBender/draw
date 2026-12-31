//! The session with a study tool: turns to the page of a question, and writes
//! the document and a picture of each page to the addresses that the tool
//! lends (T232, ADR-T232-1).

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use std::{fmt, fs};

use draw_gfx::gpu::Gpu;
use draw_sys::android::session::{
    Address, AddressResult, AddressWrite, AddressWriteId, LentPage, Question, SessionMessage,
    SessionQueue, SessionStep,
};
use draw_sys::platform::Platform;

use crate::core::background::BackgroundImage;
use crate::core::camera::Camera;
use crate::core::command::Command;
use crate::core::editor::{Editor, PAGE_LIMIT};
use crate::core::file::DocFile;
use crate::core::shape::Shape;
use crate::core::snapshot_image::ImagePlan;
use crate::shell::app::TabletShell;
use crate::shell::drawing_store::DrawingStore;
use crate::shell::export::encode_png;
use crate::shell::message::Message;
use crate::shell::page_image::{self, Content, PageImage};
use crate::shell::pdf_chooser::{PdfDesk, PdfFlow, pdf_page_view};
use crate::shell::render_ctx::RenderCtx;
use crate::shell::{file, incoming};

/// The folder beside [`STATE_FILE`] for files on their way to an address.
const FOLDER: &str = "session";

/// Most pixels of the picture of a page.
pub const MAX_PICTURE_PIXELS: u64 = 4_000_000;

/// The file of the state folder with the id of the last session and, on the
/// next line, the path of its drawing.
const STATE_FILE: &str = "last-session";

/// The size of the picture of a page that `plan` shows: the same shape, never
/// larger than the plan, and at most [`MAX_PICTURE_PIXELS`].
#[must_use]
pub fn picture_size(plan: &ImagePlan) -> (u32, u32) {
    let (width, height) = plan.size;
    let pixels = u64::from(width) * u64::from(height);
    if pixels <= MAX_PICTURE_PIXELS {
        return plan.size;
    }
    let scale = (MAX_PICTURE_PIXELS as f64 / pixels as f64).sqrt();
    let side = |side: u32| ((f64::from(side) * scale) as u32).max(1);
    (side(width), side(height))
}

/// The drawing of the last session. It stays after the end, so that the same
/// id goes on in it.
#[derive(Debug)]
struct Link {
    id: String,
    /// [`DrawingStore::opened`] when it was open; `None` since draw started.
    opened: Option<u64>,
    /// Its file, once there is one. It follows a new name.
    drawing: Option<PathBuf>,
}

impl Link {
    fn is_open(&self, store: &DrawingStore) -> bool {
        self.opened == Some(store.opened())
            || (self.drawing.is_some() && self.drawing.as_deref() == store.path())
    }
}

/// The page of the last turn.
#[derive(Debug, Default)]
struct Shown {
    page: usize,
    /// The question of the page, when it is of one.
    about: Option<String>,
    /// The page, the page count and the revision it was read at.
    seen: Option<(usize, usize, u64)>,
}

/// The session that runs, in the drawing of the [`Link`].
#[derive(Debug)]
struct Running {
    /// The newest address for the document.
    document: Address,
    /// The address for the picture of each question, by reference.
    pictures: BTreeMap<String, Address>,
    shown: Shown,
}

/// What has to be written, and where.
#[derive(Debug, Default)]
struct Due {
    document: Option<Address>,
    /// The pages whose picture is due, by reference.
    pictures: BTreeMap<String, Address>,
}

impl Due {
    fn is_empty(&self) -> bool {
        self.document.is_none() && self.pictures.is_empty()
    }

    /// Adds `older`; what is here already is newer and stays.
    fn absorb(&mut self, older: Self) {
        self.document = self.document.take().or(older.document);
        for (about, address) in older.pictures {
            self.pictures.entry(about).or_insert(address);
        }
    }
}

/// The drawing and the pictures of one write, ready for the worker.
#[derive(Debug)]
struct Taken {
    what: Due,
    drawing: DocFile,
    pictures: Vec<(PageImage, Address)>,
    /// Why a picture could not be taken.
    error: Option<String>,
}

/// What the worker made: the files to copy, and the first error.
type Made = (Vec<AddressWrite>, Option<String>);

/// Where the one write that runs stands.
#[derive(Debug)]
enum Stage {
    /// The PNG, the text and the private files are being made; files of the
    /// desktop are written there too.
    Making(JoinHandle<Made>),
    /// The platform copies the private files to their addresses.
    Copying(Vec<(AddressWriteId, PathBuf)>),
}

/// The one write that runs.
#[derive(Debug)]
struct Writing {
    stage: Stage,
    /// What it writes: it is due again when the write fails.
    what: Due,
    /// The first thing that went wrong.
    error: Option<String>,
}

/// What a step works on.
struct Turn<'a, P: Platform, G: Gpu> {
    platform: &'a mut P,
    ctx: &'a mut RenderCtx<G>,
    pdf: &'a mut PdfDesk,
    shell: &'a mut TabletShell,
    store: &'a mut DrawingStore,
    editor: &'a mut Editor,
    samples: u8,
    now: Instant,
}

/// What the loop keeps to serve a study session.
#[derive(Debug)]
pub struct SessionDesk {
    state_file: Option<PathBuf>,
    /// Messages that wait for the pen.
    queue: SessionQueue,
    link: Option<Link>,
    running: Option<Running>,
    /// The session and the question that wait for a page of a PDF.
    lending: Option<(String, Question)>,
    /// Taken while another write runs.
    taken: VecDeque<Taken>,
    /// Waits for a turn with the pen up.
    due: Due,
    /// Failed, and waits for the next page change, pause or end.
    failed: Due,
    writing: Option<Writing>,
    /// draw is being paused: the next step writes at once.
    paused: bool,
}

impl SessionDesk {
    /// A desk with no session, which keeps the last one in `state_dir`.
    #[must_use]
    pub fn new(state_dir: Option<&Path>) -> Self {
        let state_file = state_dir.map(|dir| dir.join(STATE_FILE));
        let kept = state_file
            .as_ref()
            .and_then(|file| fs::read_to_string(file).ok());
        let link = kept
            .as_deref()
            .and_then(|kept| kept.split_once('\n'))
            .map(|(id, path)| Link {
                id: id.to_owned(),
                opened: None,
                drawing: Some(PathBuf::from(path)),
            });
        Self {
            state_file,
            queue: SessionQueue::default(),
            link,
            running: None,
            lending: None,
            taken: VecDeque::new(),
            due: Due::default(),
            failed: Due::default(),
            writing: None,
            paused: false,
        }
    }

    /// Adds a message of the command line.
    pub fn push(&mut self, message: SessionMessage) {
        self.queue.push(Ok(message));
    }

    /// `now_ms` while a session runs and its drawing is the open one, for
    /// [`Editor::set_wall_clock`]; else `None`.
    #[must_use]
    pub fn clock(&self, store: Option<&DrawingStore>, now_ms: u64) -> Option<u64> {
        (self.running.is_some() && self.is_open(store?)).then_some(now_ms)
    }

    fn is_open(&self, store: &DrawingStore) -> bool {
        self.link.as_ref().is_some_and(|link| link.is_open(store))
    }

    /// Takes the messages that arrived and writes what is due; `true` to draw
    /// again. It runs after the other desks. A picture has `samples` samples.
    #[allow(clippy::too_many_arguments)]
    pub fn step<P: Platform, G: Gpu>(
        &mut self,
        platform: &mut P,
        ctx: &mut RenderCtx<G>,
        pdf: &mut PdfDesk,
        shell: &mut TabletShell,
        store: Option<&mut DrawingStore>,
        editor: &mut Editor,
        files_dir: Option<&Path>,
        samples: u8,
        now: Instant,
    ) -> bool {
        while let Some(message) = platform.poll_session() {
            self.queue.push(message);
        }
        let (Some(store), Some(_)) = (store, files_dir) else {
            let mut changed = false;
            while let Some(message) = self.queue.pop() {
                if let Ok(SessionMessage {
                    step: SessionStep::Question(question),
                    ..
                }) = &message
                {
                    discard(question);
                }
                refuse(shell, "there is no folder for drawings", now);
                changed = true;
            }
            return changed;
        };
        let mut turn = Turn {
            platform,
            ctx,
            pdf,
            shell,
            store,
            editor,
            samples,
            now,
        };
        self.follow(turn.store);
        let mut turned = self.observe(&turn);
        let mut changed = false;
        if !incoming::is_held(turn.shell, turn.editor) {
            changed |= self.take_lent(&mut turn);
            while self.lending.is_none()
                && let Some(message) = self.queue.pop()
            {
                changed = true;
                match message {
                    Ok(message) => self.serve(message, &mut turn),
                    Err(error) => refuse(turn.shell, &error, now),
                }
                self.follow(turn.store);
                turned |= self.observe(&turn);
            }
        }
        let paused = std::mem::take(&mut self.paused);
        if paused && self.running.is_some() && self.is_open(turn.store) {
            self.ask_open_page();
        }
        self.move_write(&mut turn);
        let pen_up = turn.editor.active_gesture().is_none();
        let free = self.writing.is_none() && self.taken.is_empty();
        if paused || (pen_up && free && !turned) {
            self.take(&mut turn);
            self.move_write(&mut turn);
        }
        changed
    }

    /// Keeps the file of the drawing while it is open, in the state folder too.
    fn follow(&mut self, store: &DrawingStore) {
        let Some(link) = self.link.as_mut().filter(|link| link.is_open(store)) else {
            return;
        };
        link.opened = Some(store.opened());
        let Some(path) = store.path() else { return };
        if link.drawing.as_deref() == Some(path) {
            return;
        }
        link.drawing = Some(path.to_path_buf());
        if let Some(file) = &self.state_file {
            let text = format!("{}\n{}", link.id, path.to_string_lossy());
            // Without it, the session starts a new drawing after draw ends.
            let _ = file::write_atomic(file, &text);
        }
    }

    /// Reads which page is shown; when another one was left, it is due.
    fn observe<P: Platform, G: Gpu>(&mut self, turn: &Turn<'_, P, G>) -> bool {
        if !self.is_open(turn.store) {
            return false;
        }
        let Some(running) = &mut self.running else {
            return false;
        };
        let editor = &*turn.editor;
        let page = editor.page();
        let seen = Some((page, editor.page_count(), editor.document_revision()));
        if running.shown.seen == seen {
            return false;
        }
        let doc = editor.document();
        let about = doc.shapes().find_map(|(id, shape)| {
            let Shape::Text { text, .. } = shape else {
                return None;
            };
            let is_heading = running.pictures.contains_key(text) && doc.is_locked(id);
            is_heading.then(|| text.clone())
        });
        let new = Shown { page, about, seen };
        let old = std::mem::replace(&mut running.shown, new);
        // A page of a question may move; any other is known by its place.
        let left = match &old.about {
            Some(_) => old.about != running.shown.about,
            None => old.seen.is_some() && old.page != page,
        };
        if left {
            self.ask(old.about);
        }
        left
    }

    /// Makes the document and the picture of `about` due, and what failed.
    fn ask(&mut self, about: Option<String>) {
        let Some(running) = &self.running else { return };
        self.due.document = Some(running.document.clone());
        if let Some(about) = about
            && let Some(address) = running.pictures.get(&about)
        {
            self.due.pictures.insert(about, address.clone());
        }
        self.due.absorb(std::mem::take(&mut self.failed));
    }

    fn ask_open_page(&mut self) {
        let about = self
            .running
            .as_ref()
            .and_then(|run| run.shown.about.clone());
        self.ask(about);
    }

    /// Does what `message` asks.
    fn serve<P: Platform, G: Gpu>(&mut self, message: SessionMessage, turn: &mut Turn<'_, P, G>) {
        let SessionMessage { id, step } = message;
        match step {
            SessionStep::Start { document } => {
                self.open(&id, &document, turn);
            }
            SessionStep::Question(question) => self.turn_to(id, question, turn),
            SessionStep::End => {
                let is_this = self.link.as_ref().is_some_and(|link| link.id == id);
                if is_this && self.running.is_some() {
                    if self.is_open(turn.store) {
                        self.ask_open_page();
                    }
                    self.running = None;
                }
            }
        }
    }

    /// Opens the drawing of session `id`, which runs from here on. Says why
    /// when it cannot, and then nothing changed.
    fn open<P: Platform, G: Gpu>(
        &mut self,
        id: &str,
        document: &Address,
        turn: &mut Turn<'_, P, G>,
    ) -> bool {
        incoming::close_layers(turn.platform, turn.pdf, turn.shell, turn.editor);
        let same = self.link.as_ref().is_some_and(|link| link.id == id);
        if !same && self.is_open(turn.store) {
            // The other session ends here, before its drawing goes away.
            if self.running.is_some() {
                self.ask_open_page();
            }
            self.take(turn);
        }
        if !(same && self.is_open(turn.store)) {
            // A drawing that was deleted is started again.
            let drawing = self
                .link
                .as_ref()
                .filter(|_| same)
                .and_then(|link| link.drawing.clone())
                .filter(|path| path.exists());
            if let Err(error) = turn.store.switch(turn.editor, drawing.as_deref()) {
                refuse(turn.shell, &error, turn.now);
                return false;
            }
            if !same {
                self.running = None;
                self.failed = Due::default();
            }
            self.link = Some(Link {
                id: id.to_owned(),
                opened: Some(turn.store.opened()),
                drawing,
            });
        }
        if let Some(running) = &mut self.running {
            running.document = document.clone();
        } else {
            self.running = Some(Running {
                document: document.clone(),
                pictures: BTreeMap::new(),
                shown: Shown::default(),
            });
            // The page that is open now is the first one that can be left.
            self.observe(turn);
        }
        true
    }

    /// Turns to the page of `question`, which it gets when it has none.
    fn turn_to<P: Platform, G: Gpu>(
        &mut self,
        id: String,
        mut question: Question,
        turn: &mut Turn<'_, P, G>,
    ) {
        if !self.open(&id, &question.document, turn) {
            discard(&question);
            return;
        }
        if let Some(running) = &mut self.running {
            let (about, picture) = (question.reference.clone(), question.picture.clone());
            running.pictures.insert(about, picture);
            // The open page may be the one of this question.
            running.shown.seen = running
                .shown
                .seen
                .map(|(page, count, _)| (page, count, u64::MAX));
        }
        if let Some(page) = turn.editor.page_with_heading(&question.reference) {
            discard(&question);
            turn.editor.apply(Command::GoToPage(page));
            return;
        }
        if turn.editor.page_count() >= PAGE_LIMIT {
            discard(&question);
            add_page(&question.reference, None, turn);
            return;
        }
        let Some(LentPage { file, page }) = question.sheet.take() else {
            add_page(&question.reference, None, turn);
            return;
        };
        let lent = file
            .map_err(|failure| failure.to_string())
            .and_then(|file| {
                let lent = turn.pdf.lend(turn.platform, turn.shell, &file, page);
                // Still there only when it did not start.
                let _ = fs::remove_file(&file.path);
                lent.map_err(|error| error.to_string())
            });
        match lent {
            Ok(()) => self.lending = Some((id, question)),
            Err(reason) => add_page(&question.reference, Some(Err(reason)), turn),
        }
    }

    /// Gives the question that waits its page of the PDF, or a blank one.
    fn take_lent<P: Platform, G: Gpu>(&mut self, turn: &mut Turn<'_, P, G>) -> bool {
        let Some((id, question)) = self.lending.take() else {
            return false;
        };
        let lent = match turn.pdf.take_lent() {
            Some(lent) => lent,
            None if matches!(turn.shell.pdf, PdfFlow::Lending(..)) => {
                self.lending = Some((id, question));
                return false;
            }
            None => Err("it was closed".to_owned()),
        };
        // Another drawing may have been opened in the meantime.
        if self.open(&id, &question.document, turn) {
            add_page(&question.reference, Some(lent), turn);
        }
        self.follow(turn.store);
        true
    }

    /// Takes the drawing and the pictures that are due from the editor.
    fn take<P: Platform, G: Gpu>(&mut self, turn: &mut Turn<'_, P, G>) {
        if self.due.is_empty() {
            return;
        }
        let what = std::mem::take(&mut self.due);
        if !self.is_open(turn.store) {
            if self.running.is_some() {
                self.failed.absorb(what);
            } else {
                not_written(turn.shell, "its drawing was closed", turn.now);
            }
            return;
        }
        let mut error = None;
        let mut pictures = Vec::new();
        for (about, address) in &what.pictures {
            // A page that is gone has no picture.
            let Some(page) = turn.editor.page_with_heading(about) else {
                continue;
            };
            let plan = page_image::content_box(turn.editor, Content::Page(page))
                .and_then(page_image::plan);
            let Some(plan) = plan else { continue };
            let size = picture_size(&plan);
            match page_image::thumbnail(turn.ctx, turn.editor, page, size, turn.samples) {
                Ok(image) => pictures.push((image, address.clone())),
                Err(failure) => error = Some(failure.to_string()),
            }
        }
        self.taken.push_back(Taken {
            what,
            drawing: turn.editor.file(),
            pictures,
            error,
        });
    }

    /// Moves the write that runs on, and starts the next one.
    fn move_write<P: Platform, G: Gpu>(&mut self, turn: &mut Turn<'_, P, G>) {
        if self.writing.is_none()
            && let Some(taken) = self.taken.pop_front()
        {
            let Taken {
                what,
                drawing,
                pictures,
                error,
            } = taken;
            let folder = self
                .state_file
                .as_ref()
                .map(|file| file.with_file_name(FOLDER));
            let document = what.document.clone();
            let work = move || make(&drawing, document, pictures, folder.as_deref());
            let started = thread::Builder::new()
                .name("session".to_owned())
                .spawn(work);
            match started {
                Ok(worker) => {
                    let stage = Stage::Making(worker);
                    self.writing = Some(Writing { stage, what, error });
                }
                Err(failure) => {
                    self.failed.absorb(what);
                    not_written(turn.shell, &failure, turn.now);
                }
            }
        }
        let Some(mut writing) = self.writing.take() else {
            return;
        };
        writing.stage = match writing.stage {
            Stage::Making(worker) if worker.is_finished() => {
                let (writes, error) = worker
                    .join()
                    .unwrap_or_else(|_| (Vec::new(), Some("the writer stopped".to_owned())));
                writing.error = writing.error.or(error);
                let mut copies = Vec::new();
                for write in writes {
                    let from = write.from.clone();
                    match turn.platform.write_address(write) {
                        Ok(id) => copies.push((id, from)),
                        Err(failure) => {
                            let _ = fs::remove_file(from);
                            writing.error.get_or_insert(failure.to_string());
                        }
                    }
                }
                Stage::Copying(copies)
            }
            stage @ (Stage::Making(_) | Stage::Copying(_)) => stage,
        };
        if let Stage::Copying(copies) = &mut writing.stage {
            while let Some(AddressResult { id, result }) = turn.platform.poll_address() {
                let Some(at) = copies.iter().position(|(copy, _)| *copy == id) else {
                    continue;
                };
                let _ = fs::remove_file(copies.swap_remove(at).1);
                if let Err(failure) = result {
                    writing.error.get_or_insert(failure);
                }
            }
            if copies.is_empty() {
                if let Some(error) = writing.error {
                    not_written(turn.shell, &error, turn.now);
                    // What waits already is the next write.
                    if self.due.is_empty() {
                        self.failed.absorb(writing.what);
                    } else {
                        self.due.absorb(writing.what);
                    }
                }
                return;
            }
        }
        self.writing = Some(writing);
    }

    /// Says that draw is being paused: the next step writes the open page at
    /// once, without waiting for the pen.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Whether the loop has to come back.
    #[must_use]
    pub fn is_working(&self) -> bool {
        !self.due.is_empty() || !self.taken.is_empty() || self.writing.is_some()
    }
}

/// Turns to a new page for the question `about`, on the page of a PDF when
/// one was lent. Without it the page is blank, and a message says why.
fn add_page<P: Platform, G: Gpu>(
    about: &str,
    lent: Option<Result<BackgroundImage, String>>,
    turn: &mut Turn<'_, P, G>,
) {
    let (image, reason) = match lent {
        None => (None, None),
        Some(Ok(image)) => (Some(image), None),
        Some(Err(reason)) => (None, Some(reason)),
    };
    let camera = image.as_ref().map_or_else(Camera::default, |image| {
        let dock = turn.shell.ui.dock_edge;
        let viewport = turn.editor.viewport();
        pdf_page_view(image.bounds(), viewport, turn.shell.insets, dock)
    });
    let text = if turn.editor.add_headed_page(about, image, camera).is_none() {
        "The drawing has no room for more pages".to_owned()
    } else if let Some(reason) = reason {
        format!("Could not open the page of the PDF: {reason}")
    } else {
        return;
    };
    turn.shell.say(Message::failed(text), turn.now);
}

/// Makes the files of a write on the worker: those with a path go there, and
/// the others to `folder`, for the platform to copy.
fn make(
    drawing: &DocFile,
    document: Option<Address>,
    pictures: Vec<(PageImage, Address)>,
    folder: Option<&Path>,
) -> Made {
    let (mut writes, mut error) = (Vec::new(), None);
    let mut put = |name: String, bytes: &[u8], to: Address| {
        let done = match &to {
            Address::File(path) => write_whole(path, bytes),
            Address::Content(_) => folder
                .ok_or_else(|| "there is no private folder".to_owned())
                .and_then(|folder| {
                    let from = folder.join(name);
                    fs::create_dir_all(folder)
                        .and_then(|()| fs::write(&from, bytes))
                        .map_err(|err| err.to_string())?;
                    writes.push(AddressWrite { from, to });
                    Ok(())
                }),
        };
        if let Err(failure) = done {
            error.get_or_insert(failure);
        }
    };
    if let Some(to) = document {
        put("document".to_owned(), drawing.to_text().as_bytes(), to);
    }
    let mut unmade = None;
    for (at, (image, to)) in pictures.into_iter().enumerate() {
        match encode_png(image.size.0, image.size.1, &image.rgba) {
            Ok(png) => put(format!("picture-{at}"), &png, to),
            Err(failure) => unmade = Some(failure.to_string()),
        }
    }
    (writes, error.or(unmade))
}

/// Writes `bytes` beside `path` first, so a reader never sees half a file.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(name);
    fs::write(&temporary, bytes)
        .and_then(|()| fs::rename(&temporary, path))
        .map_err(|err| {
            let _ = fs::remove_file(&temporary);
            format!("{}: {err}", path.display())
        })
}

/// Removes the copy of the PDF that `question` does not need. One that cannot
/// be removed is in the cache, which the system empties.
fn discard(question: &Question) {
    if let Some(LentPage { file: Ok(file), .. }) = &question.sheet {
        let _ = fs::remove_file(&file.path);
    }
}

fn refuse(shell: &mut TabletShell, reason: impl fmt::Display, now: Instant) {
    let text = format!("Could not start the session: {reason}");
    shell.say(Message::failed(text), now);
}

fn not_written(shell: &mut TabletShell, reason: impl fmt::Display, now: Instant) {
    let text = format!("Could not write for the study tool: {reason}");
    shell.say(Message::failed(text), now);
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, VecDeque};
    use std::fs;
    use std::future::Future;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use draw_sys::android::incoming::{IncomingFailure, IncomingFile, IncomingKind};
    use draw_sys::android::pdf::{
        PdfError, PdfEvent, PdfFailure, PdfId, PdfInfo, PdfOpen, PdfPageRequest, PdfPageSize,
        PdfRequests, PdfScale,
    };
    use draw_sys::android::session::{
        Address, AddressResult, AddressWrite, AddressWriteId, LentPage, Question, SessionError,
        SessionMessage, SessionQueue, SessionStep,
    };
    use draw_sys::android::storage::FileRequestError;
    use draw_sys::platform::{Platform, RawEvent, WindowMetrics};

    use super::{MAX_PICTURE_PIXELS, SessionDesk, picture_size};
    use crate::core::background::BackgroundImage;
    use crate::core::command::{Command, PageAction, Tool};
    use crate::core::document::Document;
    use crate::core::editor::{Editor, PAGE_LIMIT};
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Modifiers, PointerButton};
    use crate::shell::app::TabletShell;
    use crate::shell::drawing_store::DrawingStore;
    use crate::shell::export::encode_png;
    use crate::shell::file::{self, Opened};
    use crate::shell::message::MessageKind;
    use crate::shell::page_image::{self, Content};
    use crate::shell::pdf_chooser::{PdfDesk, PdfFlow, PdfImport};
    use crate::shell::recording::{GpuCall, RecordingGpu};
    use crate::shell::render_ctx::RenderCtx;

    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);
    const NOW_MS: u64 = 1_798_650_000_000;
    const TREE: &str = "content://study/";

    fn must<T>(value: Option<T>, what: &str) -> T {
        value.unwrap_or_else(|| panic!("no {what}"))
    }

    fn write_file(path: &Path, bytes: &[u8]) {
        fs::write(path, bytes).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    }

    fn content(name: &str) -> Address {
        Address::Content(format!("{TREE}{name}"))
    }

    fn message(id: &str, step: SessionStep) -> SessionMessage {
        SessionMessage {
            id: id.to_owned(),
            step,
        }
    }

    fn start(id: &str) -> SessionMessage {
        let document = content("document");
        message(id, SessionStep::Start { document })
    }

    fn end(id: &str) -> SessionMessage {
        message(id, SessionStep::End)
    }

    /// Question `about`, with the addresses `document` and `picture-{about}`.
    fn question_at(id: &str, about: &str, address: impl Fn(&str) -> Address) -> SessionMessage {
        message(
            id,
            SessionStep::Question(Question {
                reference: about.to_owned(),
                document: address("document"),
                picture: address(&format!("picture-{about}")),
                sheet: None,
            }),
        )
    }

    fn question(id: &str, about: &str) -> SessionMessage {
        question_at(id, about, content)
    }

    /// Question `about` of session `a`, on page `page` (from 0) of `file`.
    fn question_on(
        about: &str,
        file: Result<IncomingFile, IncomingFailure>,
        page: usize,
    ) -> SessionMessage {
        let mut message = question("a", about);
        if let SessionStep::Question(question) = &mut message.step {
            question.sheet = Some(LentPage { file, page });
        }
        message
    }

    fn info(pages: usize) -> PdfInfo {
        let a4 = PdfPageSize {
            width: 595.0,
            height: 842.0,
        };
        PdfInfo {
            name: "List.pdf".to_owned(),
            pages: vec![a4; pages],
        }
    }

    fn event(kind: &str, x: f32, y: f32) -> InputEvent {
        let (pos, button, mods) = (Vec2::new(x, y), PointerButton::Left, Modifiers::NONE);
        match kind {
            "down" => InputEvent::PointerDown { pos, button, mods },
            "move" => InputEvent::PointerMove { pos, mods },
            _ => InputEvent::PointerUp { pos, button, mods },
        }
    }

    /// The study tool and Android, as the test wants them.
    #[derive(Default)]
    struct FakePlatform {
        sessions: SessionQueue,
        pdf: PdfRequests,
        pdf_opens: usize,
        pdf_refused: bool,
        /// Each write to an address: its name and the bytes.
        writes: Vec<(String, Vec<u8>)>,
        results: VecDeque<AddressResult>,
        /// Why writes fail after they were taken.
        failure: Option<String>,
        /// Writes are not taken at all.
        refuses_writes: bool,
        ids: u64,
    }

    impl Platform for FakePlatform {
        fn poll(&mut self, _out: &mut Vec<RawEvent>) {}

        fn window(&mut self) -> WindowMetrics {
            WindowMetrics {
                width: VIEW.x,
                height: VIEW.y,
                scale: 1.0,
            }
        }

        fn clipboard_text(&mut self) -> Option<String> {
            None
        }

        fn set_clipboard_text(&mut self, _text: &str) {}

        fn set_clipboard_png(&mut self, _png: &[u8]) {}

        fn schedule_update(&mut self) {}

        fn next_frame(&mut self) -> impl Future<Output = ()> {
            std::future::ready(())
        }

        fn open_pdf_file(&mut self, _file: &IncomingFile) -> Result<PdfId, PdfError> {
            self.pdf_opens += 1;
            if self.pdf_refused {
                return Err(PdfError::Busy);
            }
            self.pdf.begin_open()
        }

        fn request_pdf_page(&mut self, request: PdfPageRequest) -> Result<(), PdfError> {
            self.pdf.request_page(request)
        }

        fn poll_pdf(&mut self) -> Option<PdfEvent> {
            self.pdf.poll()
        }

        fn close_pdf(&mut self, doc: PdfId) {
            self.pdf.close(doc);
        }

        fn poll_session(&mut self) -> Option<Result<SessionMessage, SessionError>> {
            self.sessions.pop()
        }

        fn write_address(
            &mut self,
            write: AddressWrite,
        ) -> Result<AddressWriteId, FileRequestError> {
            if self.refuses_writes {
                return Err(FileRequestError::Unsupported);
            }
            let Address::Content(to) = &write.to else {
                panic!("a file needs no help of Android: {write:?}");
            };
            let name = must(to.strip_prefix(TREE), "address of the test").to_owned();
            // The whole file is there before Android is asked to copy it.
            let bytes = fs::read(&write.from).unwrap_or_else(|err| panic!("{write:?}: {err}"));
            self.writes.push((name, bytes));
            self.ids += 1;
            self.results.push_back(AddressResult {
                id: AddressWriteId(self.ids),
                result: self.failure.clone().map_or(Ok(()), Err),
            });
            Ok(AddressWriteId(self.ids))
        }

        fn poll_address(&mut self) -> Option<AddressResult> {
            self.results.pop_front()
        }
    }

    /// The loop of the app over a real folder, with `A` (one stroke) open.
    struct Rig {
        root: PathBuf,
        platform: FakePlatform,
        ctx: RenderCtx<RecordingGpu>,
        desk: SessionDesk,
        pdf: PdfDesk,
        shell: TabletShell,
        store: DrawingStore,
        editor: Editor,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    impl Rig {
        fn new(test: &str) -> Self {
            let name = format!("draw-session-desk-{}-{test}", std::process::id());
            let root = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&root);
            for dir in ["files", "state", "out"] {
                let dir = root.join(dir);
                fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
            }
            let (files, state) = (root.join("files"), root.join("state"));
            let mut editor = Editor::new();
            editor.handle(InputEvent::Resize { size: VIEW });
            let store = DrawingStore::new(Some(files.clone()), Some(state.clone()), None, &editor);
            let mut rig = Self {
                platform: FakePlatform::default(),
                ctx: RenderCtx::new(RecordingGpu::new()),
                desk: SessionDesk::new(Some(&state)),
                pdf: PdfDesk::new(Some(&files)),
                shell: TabletShell::new(true),
                store,
                editor,
                root,
            };
            rig.draw();
            write_file(&rig.a(), rig.editor.file().to_text().as_bytes());
            rig.editor.apply_file(Editor::new().file());
            rig.open_a();
            rig
        }

        fn a(&self) -> PathBuf {
            self.root.join("files").join("A.draw")
        }

        fn open_a(&mut self) {
            let a = self.a();
            assert_eq!(self.store.switch(&mut self.editor, Some(&a)), Ok(()));
        }

        /// draw was closed and is open again, with no drawing.
        fn restart(&mut self) {
            self.store.flush(&self.editor);
            self.step();
            let (files, state) = (self.root.join("files"), self.root.join("state"));
            self.editor = Editor::new();
            self.editor.handle(InputEvent::Resize { size: VIEW });
            self.store = DrawingStore::new(Some(files), Some(state.clone()), None, &self.editor);
            self.desk = SessionDesk::new(Some(&state));
            self.shell = TabletShell::new(true);
        }

        fn clock(&self) -> Option<u64> {
            self.desk.clock(Some(&self.store), NOW_MS)
        }

        /// One turn, with the desks in the order of the app.
        fn step(&mut self) -> bool {
            let (files, now) = (self.root.join("files"), Instant::now());
            self.pdf.step(
                &mut self.platform,
                &mut self.shell,
                Some(&mut self.store),
                &mut self.editor,
                Some(&files),
                now,
            );
            self.desk.step(
                &mut self.platform,
                &mut self.ctx,
                &mut self.pdf,
                &mut self.shell,
                Some(&mut self.store),
                &mut self.editor,
                Some(&files),
                4,
                now,
            )
        }

        /// Steps until `done`: files are made on another thread.
        fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
            for _ in 0..5_000 {
                self.step();
                if done(self) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            panic!("never: {what}");
        }

        /// Steps until everything that waits is written. The pen is up.
        fn drain(&mut self) {
            self.until("all is written", |rig| !rig.desk.is_working());
        }

        /// Steps for long enough that a write would have finished.
        fn wait(&mut self) {
            for _ in 0..40 {
                self.step();
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// The message arrives, and one turn runs.
        fn send(&mut self, message: SessionMessage) -> bool {
            self.platform.sessions.push(Ok(message));
            self.step()
        }

        fn press(&mut self) {
            self.editor.set_wall_clock(self.clock());
            self.editor.apply(Command::SetTool(Tool::Pen));
            self.editor.handle(event("down", 320.0, 320.0));
            self.editor.handle(event("move", 400.0, 380.0));
            assert!(self.editor.active_gesture().is_some());
        }

        fn release(&mut self) {
            self.editor.set_wall_clock(self.clock());
            self.editor.handle(event("move", 500.0, 360.0));
            self.editor.handle(event("up", 500.0, 360.0));
            assert!(self.editor.active_gesture().is_none());
        }

        /// Draws a stroke; the answer is whether it has times.
        fn draw(&mut self) -> bool {
            let len = self.editor.document().len();
            self.press();
            self.release();
            let doc = self.editor.document();
            assert_eq!(doc.len(), len + 1);
            let (id, _) = must(doc.shapes().last(), "stroke");
            doc.stroke_times(id).is_some()
        }

        fn path(&self) -> PathBuf {
            must(self.store.path(), "file of the drawing").to_path_buf()
        }

        /// The page shown, how many there are, and the page of `about`.
        fn pages(&self, about: &str) -> (usize, usize, Option<usize>) {
            let ed = &self.editor;
            (ed.page(), ed.page_count(), ed.page_with_heading(about))
        }

        fn failed(&self) -> bool {
            let message = self.shell.messages.message();
            message.is_some_and(|message| message.kind == MessageKind::Failed)
        }

        /// What was written to the addresses since the last call, by name.
        fn written(&mut self) -> BTreeMap<String, Vec<u8>> {
            self.platform.writes.drain(..).collect()
        }

        fn written_names(&mut self) -> Vec<String> {
            self.written().into_keys().collect()
        }

        fn read_backs(&self) -> usize {
            let calls = self.ctx.gpu().calls().iter();
            calls
                .filter(|call| matches!(call, GpuCall::ReadTexture { .. }))
                .count()
        }

        /// The drawing in `bytes`, opened as any drawing.
        fn opened(&self, bytes: &[u8]) -> Editor {
            let path = self.root.join("check.draw");
            write_file(&path, bytes);
            let Opened::Loaded(loaded) = file::open(&path) else {
                panic!("the document does not open");
            };
            let mut editor = Editor::new();
            editor.apply_file(*loaded);
            editor
        }

        /// Checks that `png` is the picture of page `page`.
        fn assert_picture(&self, png: &[u8], page: usize) {
            let plan = page_image::content_box(&self.editor, Content::Page(page))
                .and_then(page_image::plan);
            let (width, height) = picture_size(&must(plan, "plan"));
            let image = BackgroundImage::from_png(png.to_vec(), Vec2::new(0.0, 0.0), 1.0)
                .unwrap_or_else(|err| panic!("{err}"));
            let bounds = image.bounds();
            assert_eq!(
                (bounds.max.x, bounds.max.y),
                (width as f32, height as f32),
                "page {page}"
            );
        }

        /// The copy of a PDF that another app lent.
        fn lent_pdf(&self) -> IncomingFile {
            let path = self.root.join("lent");
            write_file(&path, b"%PDF-1.7\n");
            IncomingFile {
                kind: IncomingKind::Pdf,
                name: "List.pdf".to_owned(),
                path,
            }
        }

        /// The document of the lent PDF, which is being opened.
        fn lending(&self) -> PdfId {
            match self.shell.pdf {
                PdfFlow::Lending(doc, _) => doc,
                ref flow => panic!("not lending: {flow:?}"),
            }
        }

        fn open_pdf(&mut self, open: PdfOpen) {
            let doc = self.lending();
            assert!(self.platform.pdf.deliver_open(doc.get(), open));
            self.step();
        }

        /// Ends the one request for a page, and returns it.
        fn page_of_pdf(&mut self, works: bool) -> PdfPageRequest {
            let request = must(self.platform.pdf.next_page(), "request").request;
            let path = self.root.join("page.png");
            let png = encode_png(60, 85, &vec![200; 60 * 85 * 4]).unwrap_or_else(|e| panic!("{e}"));
            write_file(&path, &png);
            let page = if works {
                Ok(path)
            } else {
                Err(PdfFailure::Damaged)
            };
            assert!(self.platform.pdf.deliver_page(request.doc.get(), page));
            request
        }
    }

    // ---- AC-1 ----------------------------------------------------------------

    /// T232 AC-1.
    #[test]
    fn session_turns_stroke_times_on_and_off() {
        // Arrange: without a session nothing has times.
        let mut rig = Rig::new("times");
        rig.step();
        assert_eq!(rig.clock(), None);
        assert!(!rig.draw());

        // Act, Assert: on from the start.
        assert!(rig.send(start("a")));
        assert_eq!(rig.clock(), Some(NOW_MS));
        assert_eq!(rig.desk.clock(None, NOW_MS), None, "no drawing has a file");
        assert!(rig.editor.document().is_empty(), "a drawing of its own");
        assert!(rig.draw());

        // Act, Assert: the end of another session says and does nothing.
        rig.send(end("b"));
        assert_eq!(rig.clock(), Some(NOW_MS));
        assert!(!rig.failed());

        // Act, Assert: off at the end, and the drawing stays open.
        rig.send(end("a"));
        assert_eq!(rig.clock(), None);
        assert!(!rig.draw());
        assert_eq!(rig.editor.document().len(), 2);
        rig.drain();
        assert!(!rig.failed());
    }

    /// T232 AC-1: the same id is the same drawing.
    #[test]
    fn session_goes_on_in_its_drawing() {
        // Arrange
        let mut rig = Rig::new("goes-on");
        rig.send(start("a"));
        rig.draw();
        rig.store.flush(&rig.editor);
        rig.step();
        let first = rig.path();
        assert_ne!(first, rig.a());
        assert_eq!(first.parent(), rig.a().parent(), "an ordinary drawing");

        // Act, Assert: started again while it is open.
        rig.send(start("a"));
        assert_eq!((rig.path(), rig.editor.document().len()), (first, 1));

        // Act, Assert: a new name, and draw closed in between.
        assert_eq!(rig.store.rename_open(&rig.editor, "Mine"), Ok(()));
        let renamed = rig.path();
        rig.step();
        assert_eq!(rig.clock(), Some(NOW_MS), "still the one of the session");
        rig.restart();
        assert_eq!(rig.clock(), None);
        rig.send(start("a"));
        assert_eq!(rig.path(), renamed);
        assert_eq!(rig.editor.document().len(), 1);
        assert_eq!(rig.clock(), Some(NOW_MS));
        let state = fs::read_to_string(rig.root.join("state").join("last-session"));
        let state = state.unwrap_or_else(|err| panic!("{err}"));
        let lines: Vec<&str> = state.lines().collect();
        assert_eq!(lines, ["a", &*renamed.to_string_lossy()]);

        // Act, Assert: a drawing that is gone is not a reason to refuse.
        rig.restart();
        fs::remove_file(&renamed).unwrap_or_else(|err| panic!("{err}"));
        rig.send(question("a", "1"));
        assert_eq!(rig.pages("1"), (0, 1, Some(0)));
        assert_eq!(rig.clock(), Some(NOW_MS));

        // Act, Assert: another id is another drawing.
        rig.store.flush(&rig.editor);
        rig.step();
        let of_a = rig.path();
        rig.send(start("b"));
        assert!(rig.editor.document().is_empty());
        rig.draw();
        rig.store.flush(&rig.editor);
        assert_ne!(rig.path(), of_a);
    }

    /// T232 AC-1: the times and the writes are for the drawing of the session.
    #[test]
    fn session_rests_while_another_drawing_is_open() {
        // Arrange
        let mut rig = Rig::new("rests");
        rig.send(question("a", "1"));
        rig.draw();
        rig.store.flush(&rig.editor);
        rig.drain();
        let of_session = rig.path();
        rig.written();

        // Act: the user opens A, turns its pages and leaves draw.
        rig.open_a();
        assert_eq!(rig.clock(), None, "before any turn");
        rig.step();
        assert!(!rig.draw());
        rig.editor.apply(Command::GoToPage(1));
        rig.wait();
        rig.desk.pause();
        rig.wait();

        // Assert
        assert_eq!(rig.clock(), None);
        assert!(rig.written().is_empty());

        // Act, Assert: the next question brings the drawing back.
        rig.send(question("a", "1"));
        assert_eq!(rig.path(), of_session);
        assert_eq!(rig.pages("1"), (0, 1, Some(0)));
        assert_eq!(rig.clock(), Some(NOW_MS));
        assert_eq!(rig.editor.document().len(), 2);
    }

    // ---- AC-2 ----------------------------------------------------------------

    /// T232 AC-2: the page never turns under the pen.
    #[test]
    fn question_waits_for_the_pen() {
        // Arrange
        let mut rig = Rig::new("waits");
        rig.send(question("a", "1"));

        // Act, Assert
        rig.press();
        rig.send(question("a", "2"));
        rig.wait();
        assert_eq!(rig.pages("2"), (0, 1, None));
        rig.release();
        assert_eq!(rig.editor.document().len(), 2, "the stroke is on its page");
        assert!(rig.step());
        assert_eq!(rig.pages("2"), (1, 2, Some(1)));

        // Act, Assert: a PDF import holds it too.
        let doc = rig.platform.pdf.begin_open();
        rig.shell.pdf = PdfFlow::Importing(PdfImport {
            doc: doc.unwrap_or_else(|err| panic!("{err}")),
            name: "List.pdf".to_owned(),
            pages: vec![0],
            done: 0,
            failed: Vec::new(),
            next_at: 2,
        });
        rig.send(question("a", "3"));
        rig.wait();
        assert_eq!(rig.pages("3"), (1, 2, None));
        rig.shell.pdf_closing = rig.shell.pdf.stop();
        rig.step();
        assert_eq!(rig.pages("3"), (2, 3, Some(2)));
    }

    /// T232 AC-2: the questions passed over get no page.
    #[test]
    fn last_waiting_question_wins() {
        // Arrange
        let mut rig = Rig::new("last-wins");
        rig.send(question("a", "1"));
        rig.press();

        // Act: some arrive one by one, some together.
        rig.send(question("a", "2"));
        rig.send(question("a", "3"));
        rig.platform.sessions.push(Ok(question("a", "4")));
        rig.send(question("a", "5"));
        rig.release();
        rig.step();

        // Assert
        assert_eq!(rig.pages("5"), (1, 2, Some(1)));
        for passed in ["2", "3", "4"] {
            assert_eq!(rig.editor.page_with_heading(passed), None, "{passed}");
        }

        // Act, Assert: an end between two questions keeps its place.
        rig.press();
        rig.send(question("a", "6"));
        rig.send(end("a"));
        rig.release();
        rig.until("the end", |rig| rig.clock().is_none());
        assert_eq!(rig.pages("6"), (2, 3, Some(2)));
    }

    /// T232 AC-2: the system may have ended draw since the start.
    #[test]
    fn question_starts_its_session() {
        // Arrange
        let mut rig = Rig::new("starts");

        // Act, Assert: with no session at all.
        assert!(rig.send(question("a", "1")));
        assert_eq!(rig.pages("1"), (0, 1, Some(0)));
        assert_eq!(rig.clock(), Some(NOW_MS));
        assert!(rig.draw());

        // Act, Assert: after draw was closed, through the flags of the desktop.
        rig.restart();
        rig.desk.push(question("a", "2"));
        rig.step();
        assert_eq!(rig.pages("2"), (1, 2, Some(1)));
        assert_eq!(rig.editor.page_with_heading("1"), Some(0));
        assert_eq!(rig.clock(), Some(NOW_MS));
    }

    // ---- AC-3 ----------------------------------------------------------------

    /// T232 AC-3.
    #[test]
    fn question_has_one_page() {
        // Arrange
        let mut rig = Rig::new("one-page");
        rig.send(question("a", "1"));
        rig.send(question("a", "2"));
        assert_eq!(rig.pages("2"), (1, 2, Some(1)));

        // Act, Assert: back, also after the pages changed places.
        rig.send(question("a", "1"));
        assert_eq!(rig.pages("1"), (0, 2, Some(0)));
        let earlier = Command::Page(PageAction::MoveEarlier, Some(1));
        assert!(rig.editor.apply(earlier));
        rig.send(question("a", "2"));
        assert_eq!(rig.pages("2"), (0, 2, Some(0)));
        rig.send(question("a", "1"));
        assert_eq!(rig.pages("1"), (1, 2, Some(1)));

        // Act, Assert: a question that has its page does not need the PDF.
        let pdf = rig.lent_pdf();
        rig.send(question_on("2", Ok(pdf.clone()), 0));
        assert_eq!(rig.pages("2"), (0, 2, Some(0)));
        assert_eq!(rig.platform.pdf_opens, 0);
        assert!(!pdf.path.exists(), "the copy stays behind");
        assert!(!rig.failed());

        // Act, Assert: no room for another one.
        rig.editor.apply(Command::GoToPage(PAGE_LIMIT - 1));
        rig.editor.apply(Command::GoToPage(1));
        rig.drain();
        assert!(!rig.failed());
        rig.send(question("a", "3"));
        assert_eq!(rig.pages("3"), (1, PAGE_LIMIT, None));
        assert!(rig.failed());
    }

    /// T232 AC-3: only the page that was named, without the chooser.
    #[test]
    fn question_opens_the_page_of_the_pdf() {
        // Arrange
        let mut rig = Rig::new("pdf");
        rig.send(question("a", "1"));
        let pdf = rig.lent_pdf();

        // Act
        rig.send(question_on("2", Ok(pdf.clone()), 2));
        rig.open_pdf(PdfOpen::Done(info(5)));
        assert!(matches!(rig.shell.pdf, PdfFlow::Lending(_, 2)));
        let request = rig.page_of_pdf(true);
        rig.until("the page", |rig| {
            rig.editor.page_with_heading("2").is_some()
        });

        // Assert
        assert_eq!((request.page, request.scale), (2, PdfScale::Page));
        assert!(rig.platform.pdf.next_page().is_none(), "no previews");
        assert_eq!(rig.pages("2"), (1, 2, Some(1)));
        let image = must(rig.editor.background(), "page of the PDF");
        assert_eq!(image.source().map(|source| source.page), Some(3));
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        assert!(rig.platform.pdf.begin_open().is_ok(), "the PDF is closed");
        assert!(!pdf.path.exists(), "the copy stays behind");
        assert!(!rig.failed());
    }

    /// T232 AC-3: the question matters more than its PDF.
    #[test]
    fn question_without_its_pdf_gets_a_blank_page() {
        for trouble in ["copy", "refused", "damaged", "no such page", "page"] {
            // Arrange
            let mut rig = Rig::new(&format!("no-pdf-{}", trouble.replace(' ', "-")));
            rig.send(question("a", "1"));
            rig.platform.pdf_refused = trouble == "refused";
            let pdf = rig.lent_pdf();
            let file = if trouble == "copy" {
                Err(IncomingFailure::NoSpace)
            } else {
                Ok(pdf.clone())
            };

            // Act
            rig.send(question_on("2", file, 2));
            match trouble {
                "damaged" => rig.open_pdf(PdfOpen::Failed(PdfFailure::Damaged)),
                "no such page" => rig.open_pdf(PdfOpen::Done(info(2))),
                "page" => {
                    rig.open_pdf(PdfOpen::Done(info(5)));
                    rig.page_of_pdf(false);
                }
                _ => {}
            }
            rig.until(trouble, |rig| rig.editor.page_with_heading("2").is_some());

            // Assert
            assert_eq!(rig.pages("2"), (1, 2, Some(1)), "{trouble}");
            assert!(rig.editor.background().is_none(), "{trouble}");
            assert!(rig.failed(), "{trouble}");
            assert_eq!(rig.shell.pdf, PdfFlow::Idle, "{trouble}");
            if trouble != "copy" {
                assert!(!pdf.path.exists(), "{trouble}");
            }
        }
    }

    // ---- AC-4 ----------------------------------------------------------------

    /// T232 AC-4: whoever turns the page, the one that was left is written.
    #[test]
    fn page_change_writes_document_and_picture() {
        // Arrange
        let mut rig = Rig::new("page-change");
        rig.send(question("a", "1"));
        rig.draw();
        rig.wait();
        assert!(rig.written().is_empty(), "no page of the session was left");

        // Act: the second question brings a new address for the document.
        let mut second = question("a", "2");
        if let SessionStep::Question(question) = &mut second.step {
            question.document = content("newer");
        }
        rig.send(second);
        rig.drain();

        // Assert
        let written = rig.written();
        let names: Vec<&String> = written.keys().collect();
        assert_eq!(names, ["newer", "picture-1"]);
        rig.assert_picture(&written["picture-1"], 0);
        let mut copy = rig.opened(&written["newer"]);
        assert_eq!(copy.page_with_heading("1"), Some(0));
        copy.apply(Command::GoToPage(0));
        let doc = copy.document();
        assert_eq!(doc.len(), 2);
        assert!(doc.shapes().any(|(id, _)| doc.stroke_times(id).is_some()));

        // Act, Assert: the user turns the pages.
        rig.editor.apply(Command::GoToPage(0));
        rig.drain();
        assert_eq!(rig.written_names(), ["newer", "picture-2"]);
        rig.editor.apply(Command::GoToPage(2));
        rig.drain();
        assert_eq!(rig.written_names(), ["newer", "picture-1"]);

        // Act, Assert: a page of the user has no picture to give.
        rig.draw();
        rig.editor.apply(Command::GoToPage(0));
        rig.drain();
        assert_eq!(rig.written_names(), ["newer"]);

        // Act, Assert: nor has a page that is gone when its turn comes.
        rig.send(question("a", "2"));
        assert!(rig.editor.apply(Command::Page(PageAction::Delete, Some(0))));
        rig.drain();
        let written = rig.written();
        let copy = rig.opened(must(written.get("document"), "document").as_slice());
        assert!(copy.page_with_heading("2").is_some());
    }

    /// T232 AC-4, AC-7: with files in place of addresses. A pause does not wait
    /// for the pen: Android may end draw right after it.
    #[test]
    fn pause_and_end_write_the_open_page() {
        // Arrange
        let mut rig = Rig::new("pause-end");
        let out = rig.root.join("out");
        let files = [out.join("document"), out.join("picture-1")];
        let both = |_: &Rig| files.iter().all(|file| file.exists());
        let remove = || {
            for file in &files {
                fs::remove_file(file).unwrap_or_else(|err| panic!("{err}"));
            }
        };
        let read = |at: usize| fs::read(&files[at]).unwrap_or_else(|err| panic!("{err}"));
        rig.send(question_at("a", "1", |name| Address::File(out.join(name))));
        rig.draw();
        rig.press();
        rig.wait();
        assert!(!files[0].exists() && !files[1].exists());
        assert_eq!(rig.read_backs(), 0);

        // Act
        rig.desk.pause();
        rig.step();

        // Assert
        assert_eq!(rig.read_backs(), 1, "taken at once");
        rig.until("the files of the pause", both);
        rig.release();
        rig.drain();
        assert_eq!(rig.opened(&read(0)).page_with_heading("1"), Some(0));
        assert!(read(1).starts_with(b"\x89PNG"));

        // Act, Assert: once for each pause.
        remove();
        rig.wait();
        assert!(!files[0].exists() && !files[1].exists());

        // Act, Assert: the end writes too, and then it is over.
        rig.send(end("a"));
        assert_eq!(rig.clock(), None);
        rig.drain();
        assert_eq!(rig.opened(&read(0)).document().len(), 3);
        rig.assert_picture(&read(1), 0);
        remove();
        rig.desk.pause();
        rig.wait();
        assert!(!files[0].exists() && !files[1].exists());
        assert!(rig.platform.writes.is_empty() && !rig.failed());
    }

    /// T232 AC-4: a failure loses nothing.
    #[test]
    fn failed_write_is_tried_again() {
        for way in ["fails", "refused", "no folder"] {
            // Arrange
            let mut rig = Rig::new(&format!("retry-{}", way.replace(' ', "-")));
            let folder = rig.root.join("out").join("later");
            let address = |name: &str| match way {
                "no folder" => Address::File(folder.join(name)),
                _ => content(name),
            };
            rig.platform.failure = (way == "fails").then(|| "no space".to_owned());
            rig.platform.refuses_writes = way == "refused";
            rig.send(question_at("a", "1", address));
            rig.draw();

            // Act
            rig.send(question_at("a", "2", address));
            rig.drain();

            // Assert: said once, and not tried again before the next write.
            assert!(rig.failed(), "{way}");
            assert_eq!(rig.pages("1"), (1, 2, Some(0)), "{way}");
            assert_eq!(rig.editor.page_document(0).map(Document::len), Some(2));
            rig.written();
            rig.wait();
            assert!(rig.written().is_empty(), "{way}");

            // Act: it works again, and draw is paused on the second page.
            rig.platform.failure = None;
            rig.platform.refuses_writes = false;
            fs::create_dir_all(&folder).unwrap_or_else(|err| panic!("{err}"));
            rig.desk.pause();
            rig.drain();

            // Assert: the picture that failed goes with the others.
            let mut names = rig.written_names();
            if way == "no folder" {
                assert_eq!(names, Vec::<String>::new());
                names = ["document", "picture-1", "picture-2"]
                    .into_iter()
                    .filter(|name| folder.join(name).exists())
                    .map(str::to_owned)
                    .collect();
            }
            assert_eq!(names, ["document", "picture-1", "picture-2"], "{way}");
        }
    }

    // ---- AC-5 ----------------------------------------------------------------

    /// T232 AC-5: the new page comes first, and the pen before the picture.
    #[test]
    fn page_turn_does_not_wait_for_the_picture() {
        // Arrange
        let mut rig = Rig::new("no-wait");
        rig.send(question("a", "1"));
        rig.draw();
        rig.drain();
        rig.ctx.gpu_mut().take_calls();

        // Act, Assert: the turn that changes the page draws nothing itself.
        assert!(rig.send(question("a", "2")));
        assert_eq!(rig.pages("2"), (1, 2, Some(1)));
        assert_eq!(rig.ctx.gpu().calls().len(), 0);
        assert!(rig.desk.is_working(), "the loop has to come back");

        // Act, Assert: the user writes on the new page at once.
        rig.press();
        rig.wait();
        assert_eq!(rig.ctx.gpu().calls().len(), 0);
        rig.release();
        rig.step();
        assert_eq!(rig.read_backs(), 1);
        for call in rig.ctx.gpu().calls() {
            if let GpuCall::CreateTarget { desc, .. } = call {
                let pixels = u64::from(desc.width) * u64::from(desc.height);
                assert!(pixels <= MAX_PICTURE_PIXELS);
            }
        }
        rig.drain();
        assert_eq!(rig.read_backs(), 1, "one page was left");
        assert_eq!(rig.written_names(), ["document", "picture-1"]);
    }

    /// T232 AC-5: what the desk adds to the turn that leaves a full page, and
    /// to the later one that takes its picture. The GPU only records here, so
    /// its own time is not in the second number. A debug build is slower, so
    /// its times are an upper bound.
    #[test]
    #[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
    fn perf_page_turn_from_1000_strokes_is_under_16ms() {
        const RUNS: usize = 21;

        // Arrange
        let mut rig = Rig::new("perf-turn");
        rig.send(question("a", "1"));
        rig.editor.apply(Command::SetTool(Tool::Pen));
        for stroke in 0..1_000_u16 {
            let (x, y) = (f32::from(stroke % 25) * 48.0, f32::from(stroke / 25) * 18.0);
            rig.editor.handle(event("down", x, y));
            for step in 1..60_u8 {
                let along = f32::from(step);
                rig.editor.handle(event(
                    "move",
                    x + along * 0.7,
                    y + (along * 0.4).sin() * 7.0,
                ));
            }
            rig.editor.handle(event("up", x + 42.0, y));
        }
        assert_eq!(rig.editor.document().len(), 1_001);
        rig.drain();

        // Act
        let (mut turns, mut pictures) = (Vec::new(), Vec::new());
        for _ in 0..RUNS {
            rig.ctx.gpu_mut().take_calls();
            let started = Instant::now();
            rig.send(question("a", "2"));
            turns.push(started.elapsed());
            assert_eq!(rig.read_backs(), 0);
            let started = Instant::now();
            rig.step();
            pictures.push(started.elapsed());
            assert_eq!(rig.read_backs(), 1);
            rig.drain();
            rig.send(question("a", "1"));
            rig.drain();
        }

        // Assert
        turns.sort_unstable();
        pictures.sort_unstable();
        let (turn, picture) = (turns[RUNS / 2], pictures[RUNS / 2]);
        eprintln!(
            "perf: page turn: median {turn:?}, max {:?}",
            turns[RUNS - 1]
        );
        eprintln!(
            "perf: picture turn, no GPU: median {picture:?}, max {:?}",
            pictures[RUNS - 1]
        );
        assert!(turn < Duration::from_millis(16), "{turn:?}");
    }

    /// T232 AC-5.
    #[test]
    fn picture_size_is_bounded() {
        assert_eq!(MAX_PICTURE_PIXELS, 4_000_000);
        for (width, height) in [
            (100.0, 50.0),
            (900.0, 900.0),
            (3_000.0, 4_000.0),
            (90_000.0, 60_000.0),
            (1_000_000.0, 1.0),
            (1.0, 1_000_000.0),
        ] {
            let bounds = Aabb {
                min: Vec2::new(0.0, 0.0),
                max: Vec2::new(width, height),
            };
            let plan = must(page_image::plan(bounds), "plan");
            let (w, h) = picture_size(&plan);
            let what = format!("{width} x {height}: {w} x {h} of {:?}", plan.size);

            assert!(w >= 1 && h >= 1, "{what}");
            assert!(u64::from(w) * u64::from(h) <= MAX_PICTURE_PIXELS, "{what}");
            assert!(w <= plan.size.0 && h <= plan.size.1, "{what}");
            if u64::from(plan.size.0) * u64::from(plan.size.1) <= MAX_PICTURE_PIXELS {
                assert_eq!((w, h), plan.size, "{what}");
            } else {
                // The same shape, and not smaller than it has to be.
                let ratio = |(w, h): (u32, u32)| f64::from(w) / f64::from(h);
                assert!((ratio((w, h)) / ratio(plan.size) - 1.0).abs() < 0.01);
                let pixels = u64::from(w) * u64::from(h);
                assert!(pixels > MAX_PICTURE_PIXELS * 9 / 10, "{what}");
            }
        }
    }

    // ---- AC-6 ----------------------------------------------------------------

    /// T232 AC-6: a message of another app never costs a drawing.
    #[test]
    fn session_saves_the_open_drawing_first() {
        // Arrange: a stroke of A that is not on disk.
        let mut rig = Rig::new("saves-first");
        rig.draw();
        let on_disk = |rig: &Rig| {
            let bytes = fs::read(rig.a()).unwrap_or_else(|err| panic!("{err}"));
            rig.opened(&bytes).document().len()
        };
        assert_eq!(on_disk(&rig), 1);

        // Act, Assert: a refused message says why and changes nothing.
        rig.platform.sessions.push(Err(SessionError::Kind));
        assert!(rig.step());
        assert!(rig.failed());
        let text = rig.shell.messages.message().map(|said| said.text.clone());
        let text = must(text, "message");
        assert!(text.starts_with("Could not start the session: "), "{text}");
        assert_eq!((rig.path(), rig.clock()), (rig.a(), None));
        assert_eq!((on_disk(&rig), rig.editor.document().len()), (1, 2));

        // Act, Assert: a session saves it.
        rig.send(start("a"));
        assert_eq!(on_disk(&rig), 2);
        assert_eq!(rig.clock(), Some(NOW_MS));

        // Act, Assert: when it cannot be saved, it stays.
        let mut rig = Rig::new("saves-first-fails");
        rig.draw();
        let files = rig.root.join("files");
        fs::remove_dir_all(&files).unwrap_or_else(|err| panic!("{err}"));
        write_file(&files, b"");
        for message in [start("a"), question("a", "1")] {
            rig.send(message);
            assert!(rig.failed());
            assert_eq!((rig.path(), rig.clock()), (rig.a(), None));
            assert_eq!(rig.editor.document().len(), 2);
            assert_eq!(rig.pages("1"), (0, 1, None));
        }
    }

    // ---- Wiring --------------------------------------------------------------

    /// T232 AC-1, AC-4, AC-7: the loop of the app runs the desk.
    #[test]
    fn app_runs_the_session() {
        let app = include_str!("app.rs");
        let code = app.split("\nmod tests {").next().unwrap_or(app);

        for call in [
            "session: SessionDesk",
            "SessionDesk::new(",
            ".session.push(",
            ".session.clock(",
            ".set_wall_clock(",
            ".session.pause()",
            ".session.is_working()",
        ] {
            assert!(code.contains(call), "app.rs does not have {call}");
        }
        let at = |call: &str| must(code.find(call), call);
        assert!(at("desks.incoming.step(") < at("desks.session.step("));
    }
}
