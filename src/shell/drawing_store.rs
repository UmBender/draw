//! Keeps the open drawing in a file without a Save press: when to write,
//! the write itself and the pointer to the last drawing (T240, ADR-T240-1).

use std::path::{Path, PathBuf};
use std::thread::{Builder, JoinHandle, ThreadId};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::core::editor::Editor;
use crate::core::file::DocFile;
use crate::core::input::{InputEvent, Key, Modifiers};
use crate::shell::autosave::Launch;
use crate::shell::diag::{self, Level};
use crate::shell::drawings::{self, DrawingError};
use crate::shell::file::{self, Opened};
use crate::shell::paths::NO_FILES_DIR;

/// How long after the last change the drawing is written.
pub const SETTLE: Duration = Duration::from_secs(2);

/// How soon the loop looks again while a write runs.
pub const WRITING_WAKE: Duration = Duration::from_millis(100);

/// The longest the loop waits for a save that somebody asked to see
/// (ADR-T274-1).
pub const LOOP_WAIT: Duration = Duration::from_millis(100);

/// The file of the state folder that names the last drawing.
pub const LAST_FILE: &str = "last-drawing";

/// The longest wait of a change after a slow write (ADR-T274-1).
const LONGEST_SETTLE: Duration = Duration::from_secs(30);

/// How long a change waits when the last write took `took`.
fn settle_after(took: Duration) -> Duration {
    took.saturating_mul(4).clamp(SETTLE, LONGEST_SETTLE)
}

/// A write that went well.
#[derive(Debug)]
struct Saved {
    path: PathBuf,
    /// What was written; it shares the images of the editor.
    file: DocFile,
    /// How long the text and the write took.
    took: Duration,
}

/// How a write went.
type Written = Result<Saved, String>;

/// The open drawing's file: when it is written, and how that went.
#[derive(Debug)]
pub struct DrawingStore {
    files_dir: Option<PathBuf>,
    state_dir: Option<PathBuf>,
    path: Option<PathBuf>,
    /// The document revision of the last call; `None` makes the next tick
    /// take the document as changed.
    seen_revision: Option<u64>,
    /// When the change that waits is due.
    due: Option<Instant>,
    /// What is on disk; `None` when it is not known, as while the writer
    /// runs. It shares the images of the editor.
    on_disk: Option<DocFile>,
    /// How long a change waits before it is written.
    settle: Duration,
    /// The running write.
    writer: Option<JoinHandle<Written>>,
    failure: Option<String>,
    /// How many writes failed since the start.
    failed_writes: u32,
    /// How many drawings were opened since the start.
    opened: u64,
}

impl DrawingStore {
    /// A store for `editor`, which holds what `path` holds, so nothing
    /// waits. `None` folders are places the system does not give.
    #[must_use]
    pub fn new(
        files_dir: Option<PathBuf>,
        state_dir: Option<PathBuf>,
        path: Option<PathBuf>,
        editor: &Editor,
    ) -> Self {
        // Made once, at the start: the time to drop old deleted drawings.
        if let Some(files_dir) = &files_dir {
            let _removed = drawings::empty_trash(files_dir, unix_now());
        }
        Self {
            files_dir,
            state_dir,
            path,
            seen_revision: Some(editor.document_revision()),
            due: None,
            on_disk: Some(editor.file()),
            settle: SETTLE,
            writer: None,
            failure: None,
            failed_writes: 0,
            opened: 0,
        }
    }

    /// One loop turn at `now`: collects a finished write and starts a due
    /// one. The answer is how soon it must run again, `None` when nothing
    /// waits.
    pub fn tick(&mut self, editor: &Editor, now: Instant) -> Option<Duration> {
        if self.writer.as_ref().is_some_and(JoinHandle::is_finished) {
            self.wait();
        }
        let revision = editor.document_revision();
        if self.seen_revision != Some(revision) {
            self.seen_revision = Some(revision);
            self.due = Some(now + self.settle);
        }
        if self.writer.is_some() {
            return Some(WRITING_WAKE);
        }
        let due = self.due?;
        if self.stays_unwritten(editor)
            || editor.active_gesture().is_some()
            || editor.text_edit().is_some()
        {
            return None;
        }
        let left = due.saturating_duration_since(now);
        if !left.is_zero() {
            return Some(left);
        }
        self.start(editor);
        self.writer.is_some().then_some(WRITING_WAKE)
    }

    /// Starts writing without waiting for the change to settle.
    pub fn save_now(&mut self, editor: &Editor) {
        self.wait();
        if !self.stays_unwritten(editor) {
            self.start(editor);
        }
    }

    /// Writes on this thread what is not on disk yet, the view included.
    pub fn flush(&mut self, editor: &Editor) {
        self.wait();
        if self.stays_unwritten(editor) {
            return;
        }
        let drawing = editor.file();
        if self.on_disk.as_ref() == Some(&drawing) {
            return;
        }
        let result = write_drawing(
            self.path.clone(),
            self.files_dir.as_deref(),
            self.state_dir.as_deref(),
            drawing,
        );
        self.taken(editor);
        self.finish(result);
    }

    /// Writes what is not on disk yet, the view included, and waits for it
    /// up to `limit`: whether it is all on disk. What is not goes on without
    /// the caller, which must keep calling [`DrawingStore::tick`]
    /// (ADR-T274-1).
    pub fn save_within(&mut self, editor: &Editor, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        if !self.wait_until(end) {
            // The next tick after that write sees the change as due.
            self.seen_revision = Some(editor.document_revision());
            self.due = Some(Instant::now());
            return false;
        }
        if self.stays_unwritten(editor) || self.on_disk.as_ref() == Some(&editor.file()) {
            return true;
        }
        self.start(editor);
        self.wait_until(end)
    }

    /// Waits for the running write, if any, until `end`: whether none runs.
    fn wait_until(&mut self, end: Instant) -> bool {
        while let Some(writer) = &self.writer {
            if writer.is_finished() {
                self.wait();
            } else if Instant::now() >= end {
                return false;
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        true
    }

    /// Whether a write runs.
    #[must_use]
    pub fn is_writing(&self) -> bool {
        self.writer.is_some()
    }

    /// Waits for the running write, if any.
    pub fn wait(&mut self) {
        let Some(writer) = self.writer.take() else {
            return;
        };
        let result = writer
            .join()
            .unwrap_or_else(|_| Err("the writer stopped".to_owned()));
        self.finish(result);
    }

    /// Makes the whole document wait to be written.
    pub fn mark_unsaved(&mut self) {
        self.seen_revision = None;
        self.on_disk = None;
    }

    /// The drawing's file: the one given to [`DrawingStore::new`], or the
    /// one its first successful write made.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Goes up each time another drawing is opened, and not when the open one
    /// gets a file or another name (T232).
    #[must_use]
    pub fn opened(&self) -> u64 {
        self.opened
    }

    /// Why the last write failed, until one succeeds.
    #[must_use]
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// How many writes failed since the start.
    #[must_use]
    pub fn failed_writes(&self) -> u32 {
        self.failed_writes
    }

    /// The thread of the running write, if any.
    #[must_use]
    pub fn writer_thread(&self) -> Option<ThreadId> {
        self.writer.as_ref().map(|writer| writer.thread().id())
    }

    /// Renames the open drawing and keeps saving to the new file.
    ///
    /// # Errors
    ///
    /// A [`DrawingError`]; the store then keeps the file it had.
    pub fn rename_open(&mut self, editor: &Editor, typed: &str) -> Result<(), DrawingError> {
        self.wait();
        let Some(path) = self.path.as_deref() else {
            return self.name_blank(editor, typed);
        };
        let renamed = drawings::rename(path, typed)?;
        point_to(self.state_dir.as_deref(), &renamed);
        self.path = Some(renamed);
        Ok(())
    }

    /// Writes the drawing that has no file under the name `typed`.
    fn name_blank(&mut self, editor: &Editor, typed: &str) -> Result<(), DrawingError> {
        let name = drawings::safe_name(typed).ok_or(DrawingError::EmptyName)?;
        let not_saved = DrawingError::NotSaved;
        let files_dir = self
            .files_dir
            .as_deref()
            .ok_or_else(|| not_saved(NO_FILES_DIR.to_owned()))?;
        std::fs::create_dir_all(files_dir)
            .map_err(|err| not_saved(format!("{}: {err}", files_dir.display())))?;
        let path = files_dir.join(format!("{name}.draw"));
        if drawings::taken(&path) {
            return Err(DrawingError::Taken(name));
        }
        let drawing = editor.file();
        let result = write_drawing(Some(path), None, self.state_dir.as_deref(), drawing);
        self.taken(editor);
        self.finish(result);
        match &self.failure {
            Some(failure) => Err(not_saved(failure.clone())),
            None => Ok(()),
        }
    }

    /// Finishes an open text and saves the open drawing before another one
    /// takes its place. A blank drawing with no file has nothing to save.
    ///
    /// # Errors
    ///
    /// [`DrawingError::NotSaved`]; the drawing stays open and unsaved.
    pub fn save_open(&mut self, editor: &mut Editor) -> Result<(), DrawingError> {
        if editor.text_edit().is_some() {
            editor.handle(InputEvent::KeyDown {
                key: Key::Escape,
                mods: Modifiers::NONE,
            });
        }
        self.flush(editor);
        if !self.stays_unwritten(editor)
            && let Some(failure) = &self.failure
        {
            return Err(DrawingError::NotSaved(failure.clone()));
        }
        Ok(())
    }

    /// Saves the open drawing, then opens `to`, or a new blank drawing.
    ///
    /// # Errors
    ///
    /// [`DrawingError::NotSaved`] or [`DrawingError::NotOpened`]; the
    /// editor and the store then keep what they had.
    pub fn switch(&mut self, editor: &mut Editor, to: Option<&Path>) -> Result<(), DrawingError> {
        self.save_open(editor)?;
        if to.is_some() && to == self.path.as_deref() {
            return Ok(());
        }
        let file = match to.map(|to| (to, file::open(to))) {
            Some((_, Opened::Loaded(loaded))) => *loaded,
            None | Some((_, Opened::Empty)) => Editor::new().file(),
            Some((to, Opened::Missing)) => {
                return Err(DrawingError::NotOpened(format!(
                    "{} not opened: no such file",
                    to.display()
                )));
            }
            Some((_, Opened::Refused(message))) => {
                return Err(DrawingError::NotOpened(message));
            }
        };
        editor.apply_file(file);
        self.opened += 1;
        self.path = to.map(Path::to_path_buf);
        self.seen_revision = Some(editor.document_revision());
        self.due = None;
        self.on_disk = Some(editor.file());
        self.failure = None;
        if let Some(to) = to {
            point_to(self.state_dir.as_deref(), to);
        }
        Ok(())
    }

    /// A blank drawing that has no file is never written.
    fn stays_unwritten(&self, editor: &Editor) -> bool {
        self.path.is_none()
            && editor.background().is_none()
            && !(0..editor.page_count()).any(|page| editor.page_has_shapes(page))
    }

    /// Notes that the whole of `editor` is on its way to disk.
    fn taken(&mut self, editor: &Editor) {
        self.seen_revision = Some(editor.document_revision());
        self.due = None;
        self.on_disk = None;
    }

    /// Writes the drawing on a thread of its own, which builds the text too:
    /// with many images that takes longer than a frame (ADR-T252-1).
    fn start(&mut self, editor: &Editor) {
        let drawing = editor.file();
        self.taken(editor);
        let path = self.path.clone();
        let files_dir = self.files_dir.clone();
        let state_dir = self.state_dir.clone();
        let spawned = Builder::new().name("draw-store".to_owned()).spawn(move || {
            write_drawing(path, files_dir.as_deref(), state_dir.as_deref(), drawing)
        });
        match spawned {
            Ok(writer) => self.writer = Some(writer),
            Err(err) => self.finish(Err(format!("no thread: {err}"))),
        }
    }

    /// Takes in how a write went.
    fn finish(&mut self, result: Written) {
        match result {
            Ok(saved) => {
                self.path = Some(saved.path);
                self.on_disk = Some(saved.file);
                self.settle = settle_after(saved.took);
                self.failure = None;
            }
            Err(failure) => {
                let (level, line) = file::save_log_line(&Err(failure.clone()));
                diag::log(level, &line);
                self.on_disk = None;
                self.failure = Some(failure);
                self.failed_writes = self.failed_writes.saturating_add(1);
            }
        }
    }
}

/// Writes `drawing` to `path`, or to a new file of `files_dir`, then the
/// pointer to it in `state_dir`.
fn write_drawing(
    path: Option<PathBuf>,
    files_dir: Option<&Path>,
    state_dir: Option<&Path>,
    drawing: DocFile,
) -> Written {
    let start = Instant::now();
    let path = match path {
        Some(path) => path,
        None => new_path(files_dir.ok_or_else(|| NO_FILES_DIR.to_owned())?)?,
    };
    file::write_atomic(&path, &drawing.to_text())
        .map_err(|err| format!("{}: {err}", path.display()))?;
    point_to(state_dir, &path);
    Ok(Saved {
        path,
        file: drawing,
        took: start.elapsed(),
    })
}

/// Makes the pointer of `state_dir` name `path`.
fn point_to(state_dir: Option<&Path>, path: &Path) {
    let Some(state_dir) = state_dir else {
        return;
    };
    // The drawing is safe; only the next start would miss it.
    let pointed = std::fs::create_dir_all(state_dir)
        .and_then(|()| file::write_atomic(&state_dir.join(LAST_FILE), &path.display().to_string()));
    if let Err(err) = pointed {
        diag::log(Level::Warn, &format!("last drawing not remembered: {err}"));
    }
}

/// The first free default name in `files_dir`, which is created.
fn new_path(files_dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(files_dir).map_err(|err| format!("{}: {err}", files_dir.display()))?;
    let name = drawings::default_name(unix_now());
    Ok(drawings::free_path(files_dir, &name))
}

/// Seconds since the epoch.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Loads the last open drawing into `editor` and answers its file. `None`,
/// with `editor` untouched, when there is none or it cannot be read; a
/// refused file is reported.
pub fn open_last(
    editor: &mut Editor,
    state_dir: Option<&Path>,
    report: &mut impl FnMut(Level, &str),
) -> Option<PathBuf> {
    let pointer = std::fs::read_to_string(state_dir?.join(LAST_FILE)).ok()?;
    let pointer = pointer.trim_end_matches(['\r', '\n']);
    if pointer.is_empty() {
        return None;
    }
    let path = PathBuf::from(pointer);
    match file::open(&path) {
        Opened::Loaded(loaded) => {
            editor.apply_file(*loaded);
            report(Level::Info, &format!("opened {}", path.display()));
            Some(path)
        }
        Opened::Empty => Some(path),
        Opened::Missing => None,
        Opened::Refused(message) => {
            report(Level::Error, &message);
            None
        }
    }
}

/// Whether the start opens the last drawing: a normal launch with no
/// snapshot, file or background to open instead.
#[must_use]
pub fn starts_from_last(
    launch: &Launch,
    snapshot: Option<&Path>,
    file: Option<&Path>,
    background: Option<&Path>,
) -> bool {
    *launch == Launch::Normal && snapshot.is_none() && file.is_none() && background.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::command::{Command, Tool};
    use crate::core::geom::Vec2;
    use crate::core::input::{InputEvent, Modifiers, PointerButton};
    use crate::shell::autosave::Which;
    use crate::shell::drawings::{self, DrawingError};
    use std::fs;
    use std::io;
    use std::time::Duration;

    const SECOND: Duration = Duration::from_secs(1);

    /// The folders of one test. Neither exists at the start.
    struct Dirs {
        files: PathBuf,
        state: PathBuf,
    }

    impl Dirs {
        fn new(name: &str) -> io::Result<Self> {
            let root =
                std::env::temp_dir().join(format!("draw-store-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root)?;
            Ok(Self {
                files: root.join("files"),
                state: root.join("state"),
            })
        }

        /// A store of a new drawing, `editor`, that has no file.
        fn store(&self, editor: &Editor) -> DrawingStore {
            self.store_of(None, editor)
        }

        fn store_of(&self, path: Option<PathBuf>, editor: &Editor) -> DrawingStore {
            DrawingStore::new(
                Some(self.files.clone()),
                Some(self.state.clone()),
                path,
                editor,
            )
        }

        /// The files of the files folder, none when it does not exist.
        fn drawings(&self) -> Vec<PathBuf> {
            let Ok(entries) = fs::read_dir(&self.files) else {
                return Vec::new();
            };
            entries.filter_map(Result::ok).map(|e| e.path()).collect()
        }

        /// The path in the pointer file, if there is one.
        fn pointer(&self) -> Option<PathBuf> {
            let text = fs::read_to_string(self.state.join(LAST_FILE)).ok()?;
            Some(PathBuf::from(text.trim_end()))
        }

        fn point_to(&self, path: &Path) -> io::Result<()> {
            fs::create_dir_all(&self.state)?;
            fs::write(self.state.join(LAST_FILE), path.display().to_string())
        }

        /// Puts a file where the files folder should be, so writes fail.
        fn block_files(&self) -> io::Result<()> {
            fs::write(&self.files, "not a folder")
        }

        fn unblock_files(&self) -> io::Result<()> {
            fs::remove_file(&self.files)
        }
    }

    fn pointer_down(ed: &mut Editor, pos: Vec2) {
        ed.handle(InputEvent::PointerMove {
            pos,
            mods: Modifiers::NONE,
        });
        ed.handle(InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        });
    }

    fn pointer_up(ed: &mut Editor, pos: Vec2) {
        ed.handle(InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: Modifiers::NONE,
        });
    }

    /// Draws one more line, which changes the document.
    fn draw_line(ed: &mut Editor) {
        let before = ed.document().len();
        ed.apply(Command::SetTool(Tool::Line));
        let y = before as f32 * 10.0 + 10.0;
        pointer_down(ed, Vec2::new(10.0, y));
        let end = Vec2::new(200.0, y + 5.0);
        ed.handle(InputEvent::PointerMove {
            pos: end,
            mods: Modifiers::NONE,
        });
        pointer_up(ed, end);
        assert_eq!(ed.document().len(), before + 1);
    }

    /// Zooms, which changes the view and not the document.
    fn zoom(ed: &mut Editor) {
        let (zoom, revision) = (ed.camera().zoom(), ed.document_revision());
        ed.handle(InputEvent::Scroll {
            pos: Vec2::new(50.0, 50.0),
            delta: 1.0,
        });
        assert!((ed.camera().zoom() - zoom).abs() > f32::EPSILON);
        assert_eq!(ed.document_revision(), revision);
    }

    fn text(ed: &Editor) -> String {
        ed.file().to_text()
    }

    /// The drawing's file, which must be the only one, and its contents.
    fn only_file(dirs: &Dirs) -> io::Result<(PathBuf, String)> {
        let drawings = dirs.drawings();
        let [path] = drawings.as_slice() else {
            return Err(io::Error::other(format!("not one file: {drawings:?}")));
        };
        Ok((path.clone(), fs::read_to_string(path)?))
    }

    // ---- AC-2 always in a file ----------------------------------------------

    #[test]
    fn first_change_gives_the_drawing_a_file() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("first")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        assert_eq!(store.path(), None);

        // Act: a change, and no Save press.
        draw_line(&mut ed);
        store.tick(&ed, start);
        store.tick(&ed, start + SETTLE);
        store.wait();

        // Assert: a `.draw` file in the files folder, and the pointer to it.
        let (path, saved) = only_file(&dirs)?;
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("draw"));
        assert_eq!(saved, text(&ed));
        assert_eq!(store.path(), Some(path.as_path()));
        assert_eq!(dirs.pointer(), Some(path.clone()));
        assert_eq!(store.failure(), None);

        // Act: the next change goes to the same file.
        draw_line(&mut ed);
        store.tick(&ed, start + SETTLE + SECOND);
        store.tick(&ed, start + SETTLE + SECOND + SETTLE);
        store.wait();

        // Assert
        assert_eq!(only_file(&dirs)?, (path, text(&ed)));
        Ok(())
    }

    /// T249: a drawing with something only past the sixth page is not blank.
    #[test]
    fn drawing_on_a_far_page_gets_a_file() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("far")?;
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);

        // Act
        ed.apply(Command::GoToPage(7));
        draw_line(&mut ed);
        ed.apply(Command::GoToPage(0));
        store.save_now(&ed);
        store.wait();

        // Assert
        assert_eq!(only_file(&dirs)?.1, text(&ed));
        Ok(())
    }

    #[test]
    fn blank_drawing_leaves_no_file() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("blank")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);

        // Act: a line drawn and undone before it settles, and a zoom.
        draw_line(&mut ed);
        store.tick(&ed, start);
        ed.apply(Command::Undo);
        assert!(ed.document().is_empty());
        zoom(&mut ed);
        let undone = store.tick(&ed, start + SECOND);
        let settled = store.tick(&ed, start + SECOND + SETTLE);
        store.save_now(&ed);
        store.wait();
        store.flush(&ed);

        // Assert
        assert_eq!((undone, settled), (None, None));
        assert_eq!(dirs.drawings(), Vec::<PathBuf>::new());
        assert_eq!(dirs.pointer(), None);
        assert_eq!(store.path(), None);
        assert_eq!(store.failure(), None);
        Ok(())
    }

    #[test]
    fn emptied_drawing_keeps_its_file() -> io::Result<()> {
        // Arrange: a saved drawing.
        let dirs = Dirs::new("emptied")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);
        store.flush(&ed);
        let (path, full) = only_file(&dirs)?;

        // Act
        ed.apply(Command::Undo);
        assert!(ed.document().is_empty());
        store.tick(&ed, start);
        store.tick(&ed, start + SETTLE);
        store.wait();

        // Assert
        assert_ne!(text(&ed), full);
        assert_eq!(only_file(&dirs)?, (path.clone(), text(&ed)));
        assert_eq!(dirs.pointer(), Some(path));
        Ok(())
    }

    #[test]
    fn mark_unsaved_makes_the_whole_drawing_wait() -> io::Result<()> {
        // Arrange: a drawing that did not come from a file.
        let dirs = Dirs::new("unsaved")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        draw_line(&mut ed);
        let mut store = dirs.store(&ed);

        // Act
        let before = store.tick(&ed, start);
        store.mark_unsaved();
        let after = store.tick(&ed, start);
        store.tick(&ed, start + SETTLE);
        store.wait();

        // Assert
        assert_eq!((before, after), (None, Some(SETTLE)));
        assert_eq!(only_file(&dirs)?.1, text(&ed));
        Ok(())
    }

    // ---- AC-3 saved when it settles -----------------------------------------

    #[test]
    fn save_is_due_after_the_change_settles() -> io::Result<()> {
        // Arrange
        assert_eq!(SETTLE, Duration::from_secs(2));
        let dirs = Dirs::new("settle")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);

        // Act: the second change starts the two seconds again.
        draw_line(&mut ed);
        store.tick(&ed, start);
        draw_line(&mut ed);
        store.tick(&ed, start + SECOND);
        store.tick(&ed, start + SETTLE);
        store.wait();
        let early = dirs.drawings();
        store.tick(&ed, start + SECOND + SETTLE);
        store.wait();

        // Assert
        assert_eq!(early, Vec::<PathBuf>::new());
        let (path, saved) = only_file(&dirs)?;
        assert_eq!(saved, text(&ed));

        // Act: no change, so no write brings the file back.
        fs::remove_file(path)?;
        let idle = store.tick(&ed, start + SECOND * 60);
        store.wait();

        // Assert
        assert_eq!(idle, None);
        assert_eq!(dirs.drawings(), Vec::<PathBuf>::new());
        Ok(())
    }

    #[test]
    fn tick_asks_to_wake_when_the_save_is_due() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("wake")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);

        // Act
        let unchanged = store.tick(&ed, start);
        draw_line(&mut ed);
        let changed = store.tick(&ed, start + SECOND);
        let waiting = store.tick(&ed, start + SECOND + Duration::from_millis(1500));
        let due = store.tick(&ed, start + SECOND + SETTLE);
        store.wait();
        let saved = store.tick(&ed, start + SECOND + SETTLE);

        // Assert
        assert_eq!(unchanged, None);
        assert_eq!(changed, Some(SETTLE));
        assert_eq!(waiting, Some(Duration::from_millis(500)));
        assert_eq!(due, Some(WRITING_WAKE));
        assert_eq!(saved, None);
        Ok(())
    }

    #[test]
    fn open_gesture_holds_the_save() -> io::Result<()> {
        // Arrange: a change, then a press that stays down.
        let dirs = Dirs::new("gesture")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);
        store.tick(&ed, start);
        let at = Vec2::new(300.0, 300.0);
        pointer_down(&mut ed, at);
        assert!(ed.active_gesture().is_some());

        // Act
        let held = store.tick(&ed, start + SETTLE);
        store.wait();
        let during = dirs.drawings();
        pointer_up(&mut ed, at);
        assert!(ed.active_gesture().is_none());
        // Two turns: the release may count as a change of its own.
        store.tick(&ed, start + SETTLE + SECOND);
        store.wait();
        store.tick(&ed, start + SETTLE + SECOND + SETTLE);
        store.wait();

        // Assert
        assert_eq!(held, None);
        assert_eq!(during, Vec::<PathBuf>::new());
        assert_eq!(only_file(&dirs)?.1, text(&ed));
        Ok(())
    }

    #[test]
    fn open_text_edit_holds_the_save() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("text")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);
        store.tick(&ed, start);
        ed.apply(Command::SetTool(Tool::Text));
        let at = Vec2::new(300.0, 300.0);
        pointer_down(&mut ed, at);
        pointer_up(&mut ed, at);
        assert!(ed.text_edit().is_some());

        // Act
        let first = store.tick(&ed, start + SETTLE);
        let second = store.tick(&ed, start + SETTLE + SETTLE);
        store.wait();

        // Assert
        assert_eq!((first, second), (None, None));
        assert_eq!(dirs.drawings(), Vec::<PathBuf>::new());
        Ok(())
    }

    #[test]
    fn save_runs_on_another_thread() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("thread")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);
        store.tick(&ed, start);
        assert_eq!(store.writer_thread(), None);

        // Act
        store.tick(&ed, start + SETTLE);
        let writer = store.writer_thread();
        store.wait();

        // Assert
        assert!(writer.is_some_and(|id| id != std::thread::current().id()));
        assert_eq!(store.writer_thread(), None);
        Ok(())
    }

    #[test]
    fn save_now_does_not_wait_for_the_change_to_settle() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("now")?;
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);

        // Act
        store.save_now(&ed);
        store.wait();

        // Assert
        assert_eq!(only_file(&dirs)?.1, text(&ed));
        assert_eq!(store.tick(&ed, Instant::now()), None);
        Ok(())
    }

    /// T252 AC-3.
    #[test]
    fn the_writer_builds_the_text() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("writer-text")?;
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        assert_eq!(store.on_disk, Some(ed.file()));
        set_test_background(&mut ed)?;

        // Act, Assert: what is on disk is not known while the writer runs.
        store.save_now(&ed);
        assert!(store.writer_thread().is_some());
        assert_eq!(store.on_disk, None);
        store.wait();
        let (path, saved) = only_file(&dirs)?;
        assert_eq!(saved, text(&ed));
        assert_eq!(store.on_disk, Some(ed.file()));

        // Act, Assert: a flush with no change writes nothing.
        fs::write(&path, "kept")?;
        store.flush(&ed);
        assert_eq!(fs::read_to_string(&path)?, "kept");

        // Act, Assert: one with a change does.
        draw_line(&mut ed);
        store.flush(&ed);
        assert_eq!(fs::read_to_string(&path)?, text(&ed));
        assert_eq!(store.on_disk, Some(ed.file()));
        Ok(())
    }

    // ---- AC-4 saved on pause ------------------------------------------------

    #[test]
    fn pause_writes_the_pending_change() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("pause")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);
        store.tick(&ed, start);

        // Act, Assert: on disk when `flush` returns, with no wait.
        store.flush(&ed);
        let (path, saved) = only_file(&dirs)?;
        assert_eq!(saved, text(&ed));
        assert_eq!(dirs.pointer(), Some(path.clone()));
        assert_eq!(store.writer_thread(), None);

        // A change made while a writer runs is not lost.
        draw_line(&mut ed);
        store.save_now(&ed);
        draw_line(&mut ed);
        store.flush(&ed);
        assert_eq!(only_file(&dirs)?, (path.clone(), text(&ed)));

        // Nor one behind an open gesture.
        draw_line(&mut ed);
        pointer_down(&mut ed, Vec2::new(300.0, 300.0));
        assert!(ed.active_gesture().is_some());
        store.flush(&ed);
        assert_eq!(only_file(&dirs)?, (path, text(&ed)));
        Ok(())
    }

    #[test]
    fn pause_saves_a_view_change() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("view")?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);
        store.flush(&ed);
        let before = only_file(&dirs)?;

        // Act
        zoom(&mut ed);
        let ticks = [
            store.tick(&ed, start + SECOND),
            store.tick(&ed, start + SECOND * 60),
        ];
        store.wait();
        let looked = only_file(&dirs)?;
        store.flush(&ed);

        // Assert
        assert_eq!(ticks, [None, None]);
        assert_eq!(looked, before);
        assert_ne!(text(&ed), before.1);
        assert_eq!(only_file(&dirs)?, (before.0, text(&ed)));
        Ok(())
    }

    // ---- AC-5 the last drawing opens ----------------------------------------

    /// Opens the last drawing into a new editor: the editor, the answer and
    /// the error lines.
    fn reopen(dirs: &Dirs) -> (Editor, Option<PathBuf>, Vec<String>) {
        let mut ed = Editor::new();
        let mut errors = Vec::new();
        let path = open_last(&mut ed, Some(&dirs.state), &mut |level, line: &str| {
            if level == Level::Error {
                errors.push(line.to_owned());
            }
        });
        (ed, path, errors)
    }

    #[test]
    fn start_opens_the_last_drawing() -> io::Result<()> {
        // Arrange: two pages, the second one open and zoomed.
        let dirs = Dirs::new("start")?;
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);
        ed.apply(Command::GoToPage(1));
        draw_line(&mut ed);
        zoom(&mut ed);
        store.flush(&ed);
        let (path, saved) = only_file(&dirs)?;

        // Act
        let (mut opened, answer, errors) = reopen(&dirs);

        // Assert: the same pages, page and view.
        assert_eq!(answer, Some(path.clone()));
        assert_eq!(errors, Vec::<String>::new());
        assert_eq!(opened.page(), 1);
        assert!((opened.camera().zoom() - ed.camera().zoom()).abs() < 1e-6);
        assert_eq!(text(&opened), saved);

        // Act: later changes go to the same file.
        let mut store = dirs.store_of(answer, &opened);
        assert_eq!(store.path(), Some(path.as_path()));
        assert_eq!(store.tick(&opened, Instant::now()), None);
        draw_line(&mut opened);
        store.flush(&opened);

        // Assert
        assert_eq!(only_file(&dirs)?, (path, text(&opened)));
        Ok(())
    }

    #[test]
    fn damaged_last_drawing_is_left_untouched() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("damaged")?;
        let damaged = dirs.files.join("draw-20260101-000000.draw");
        fs::create_dir_all(&dirs.files)?;
        fs::write(&damaged, "draw-file 1\n[pages]\ncurr")?;
        dirs.point_to(&damaged)?;

        // Act
        let (mut ed, answer, errors) = reopen(&dirs);

        // Assert: a blank canvas and one line that names the file.
        assert_eq!(answer, None);
        assert_eq!(text(&ed), text(&Editor::new()));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].contains("draw-20260101-000000.draw"),
            "{errors:?}"
        );

        // Act: the next drawing gets a file of its own.
        let mut store = dirs.store_of(answer, &ed);
        draw_line(&mut ed);
        store.flush(&ed);

        // Assert
        let new = store.path().map(Path::to_path_buf);
        assert!(new.is_some());
        assert_ne!(new.as_deref(), Some(damaged.as_path()));
        assert_eq!(dirs.pointer(), new);
        assert_eq!(dirs.drawings().len(), 2);
        assert_eq!(fs::read_to_string(&damaged)?, "draw-file 1\n[pages]\ncurr");
        Ok(())
    }

    #[test]
    fn missing_last_drawing_opens_blank() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("missing")?;
        let blank = text(&Editor::new());

        // Act: no pointer, a pointer to a file that is gone, no state folder.
        let no_pointer = reopen(&dirs);
        dirs.point_to(&dirs.files.join("gone.draw"))?;
        let gone = reopen(&dirs);
        let mut ed = Editor::new();
        let no_folder = open_last(&mut ed, None, &mut |_, _: &str| {});

        // Assert
        for (ed, answer, errors) in [no_pointer, gone] {
            assert_eq!(answer, None);
            assert_eq!(errors, Vec::<String>::new());
            assert_eq!(text(&ed), blank);
        }
        assert_eq!(no_folder, None);
        assert_eq!(dirs.drawings(), Vec::<PathBuf>::new());
        Ok(())
    }

    #[test]
    fn empty_last_drawing_keeps_its_file() -> io::Result<()> {
        // Arrange: a file with no bytes is a blank drawing (ADR-T216-1).
        let dirs = Dirs::new("empty")?;
        let path = dirs.files.join("empty.draw");
        fs::create_dir_all(&dirs.files)?;
        fs::write(&path, "")?;
        dirs.point_to(&path)?;

        // Act
        let (ed, answer, errors) = reopen(&dirs);

        // Assert
        assert_eq!(answer, Some(path));
        assert_eq!(errors, Vec::<String>::new());
        assert_eq!(text(&ed), text(&Editor::new()));
        Ok(())
    }

    #[test]
    fn other_startup_inputs_win_over_the_last_drawing() {
        // Arrange
        let some = Some(Path::new("other"));
        let normal = Launch::Normal;

        // Act, Assert
        assert!(starts_from_last(&normal, None, None, None));
        assert!(!starts_from_last(&normal, some, None, None));
        assert!(!starts_from_last(&normal, None, some, None));
        assert!(!starts_from_last(&normal, None, None, some));
        for launch in [
            Launch::Recover(Which::Latest),
            Launch::Recover(Which::Previous),
            Launch::Invalid("--recover x".to_owned()),
        ] {
            assert!(!starts_from_last(&launch, None, None, None), "{launch:?}");
        }
    }

    // ---- AC-6 failures are kept ---------------------------------------------

    #[test]
    fn failed_write_is_retried_and_reported() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("failed")?;
        dirs.block_files()?;
        let start = Instant::now();
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);

        // Act
        draw_line(&mut ed);
        store.tick(&ed, start);
        store.tick(&ed, start + SETTLE);
        store.wait();

        // Assert: reported, and the drawing has no file yet.
        assert!(store.failure().is_some_and(|line| !line.is_empty()));
        assert_eq!(store.path(), None);
        assert_eq!(dirs.pointer(), None);

        // Act: time alone does not try again.
        dirs.unblock_files()?;
        let idle = store.tick(&ed, start + SECOND * 60);
        store.wait();

        // Assert
        assert_eq!(idle, None);
        assert_eq!(dirs.drawings(), Vec::<PathBuf>::new());
        assert!(store.failure().is_some());

        // Act: the next change does.
        draw_line(&mut ed);
        let changed = store.tick(&ed, start + SECOND * 61);
        store.tick(&ed, start + SECOND * 61 + SETTLE);
        store.wait();

        // Assert
        assert_eq!(changed, Some(SETTLE));
        assert_eq!(store.failure(), None);
        assert_eq!(only_file(&dirs)?.1, text(&ed));
        Ok(())
    }

    #[test]
    fn failed_write_is_retried_on_pause() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("failed-pause")?;
        dirs.block_files()?;
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);
        store.flush(&ed);
        assert!(store.failure().is_some());

        // Act: no new change.
        dirs.unblock_files()?;
        store.flush(&ed);

        // Assert
        assert_eq!(store.failure(), None);
        assert_eq!(only_file(&dirs)?.1, text(&ed));
        Ok(())
    }

    #[test]
    fn failed_writes_are_counted() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("failed-count")?;
        dirs.block_files()?;
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        assert_eq!(store.failed_writes(), 0);
        draw_line(&mut ed);

        // Act, Assert: two failures with the same reason are two.
        store.flush(&ed);
        assert_eq!(store.failed_writes(), 1);
        store.flush(&ed);
        assert_eq!(store.failed_writes(), 2);

        // Act: a write that works does not count, nor take any back.
        dirs.unblock_files()?;
        store.flush(&ed);

        // Assert
        assert_eq!(store.failure(), None);
        assert_eq!(store.failed_writes(), 2);
        Ok(())
    }

    #[test]
    fn no_files_folder_is_a_failure() {
        // Arrange
        let mut ed = Editor::new();
        let mut store = DrawingStore::new(None, None, None, &ed);
        draw_line(&mut ed);

        // Act
        store.flush(&ed);

        // Assert
        assert_eq!(store.failure(), Some(crate::shell::paths::NO_FILES_DIR));
        assert_eq!(store.path(), None);
    }

    #[test]
    fn failed_pointer_is_not_a_failed_save() -> io::Result<()> {
        // Arrange: a file where the state folder should be.
        let dirs = Dirs::new("failed-pointer")?;
        fs::write(&dirs.state, "not a folder")?;
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);

        // Act
        store.flush(&ed);

        // Assert
        assert_eq!(store.failure(), None);
        assert_eq!(only_file(&dirs)?.1, text(&ed));
        Ok(())
    }

    // ---- T246 ---------------------------------------------------------------

    fn unix_now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }

    /// Writes a drawing of `lines` lines at `path`: its text.
    fn drawing_at(path: &Path, lines: usize) -> io::Result<String> {
        let mut ed = Editor::new();
        for _ in 0..lines {
            draw_line(&mut ed);
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(path, text(&ed))?;
        Ok(text(&ed))
    }

    /// Opens a drawing of one line, saved as `A.draw`: the editor, its
    /// store and the path. The editor can undo the line.
    fn open_a(dirs: &Dirs) -> io::Result<(Editor, DrawingStore, PathBuf)> {
        let path = dirs.files.join("A.draw");
        fs::create_dir_all(&dirs.files)?;
        let mut ed = Editor::new();
        let mut store = dirs.store_of(Some(path.clone()), &ed);
        draw_line(&mut ed);
        store.flush(&ed);
        assert_eq!(fs::read_to_string(&path)?, text(&ed));
        assert_eq!(dirs.pointer(), Some(path.clone()));
        assert!(ed.can_undo());
        Ok((ed, store, path))
    }

    fn set_test_background(ed: &mut Editor) -> io::Result<()> {
        let png = crate::shell::export::encode_png(2, 2, &[200; 16])
            .map_err(|err| io::Error::other(err.to_string()))?;
        let image = crate::core::background::BackgroundImage::from_png(png, Vec2::ZERO, 1.0)
            .map_err(|err| io::Error::other(err.to_string()))?;
        ed.set_background(Some(image));
        assert!(ed.background().is_some());
        Ok(())
    }

    // ---- T246 AC-2 names ----------------------------------------------------

    #[test]
    fn new_drawing_is_named_by_the_day() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("by-day")?;
        let day = drawings::default_name(unix_now());

        // Act: two new drawings.
        let mut paths = Vec::new();
        for _ in 0..2 {
            let mut ed = Editor::new();
            let mut store = dirs.store(&ed);
            draw_line(&mut ed);
            store.flush(&ed);
            assert_eq!(store.failure(), None);
            paths.extend(store.path().map(Path::to_path_buf));
        }

        // Assert, unless midnight passed meanwhile.
        if drawings::default_name(unix_now()) == day {
            assert_eq!(
                paths,
                [
                    dirs.files.join(format!("{day}.draw")),
                    dirs.files.join(format!("{day} (2).draw")),
                ]
            );
        }
        assert_eq!(dirs.drawings().len(), 2);
        Ok(())
    }

    // ---- T246 AC-3 rename the open drawing ----------------------------------

    #[test]
    fn renamed_open_drawing_keeps_saving_to_the_new_file() -> io::Result<()> {
        // Arrange: one write that runs, and a change that waits.
        let dirs = Dirs::new("rename-open")?;
        let start = Instant::now();
        let (mut ed, mut store, _) = open_a(&dirs)?;
        draw_line(&mut ed);
        store.save_now(&ed);
        let written = text(&ed);
        draw_line(&mut ed);
        store.tick(&ed, start);

        // Act
        let renamed = store.rename_open(&ed, "Graph v1.2");

        // Assert: only the name changed.
        let graph = dirs.files.join("Graph v1.2.draw");
        assert_eq!(renamed, Ok(()));
        assert_eq!(store.path(), Some(graph.as_path()));
        assert_eq!(dirs.pointer(), Some(graph.clone()));
        assert_eq!(only_file(&dirs)?, (graph.clone(), written));

        // Act: the change that waited is due.
        store.tick(&ed, start + SETTLE);
        store.wait();

        // Assert: in the new file, and the old one did not come back.
        assert_eq!(only_file(&dirs)?, (graph.clone(), text(&ed)));

        // Act: a later change.
        draw_line(&mut ed);
        store.flush(&ed);

        // Assert
        assert_eq!(only_file(&dirs)?, (graph, text(&ed)));
        assert_eq!(store.failure(), None);
        Ok(())
    }

    #[test]
    fn rename_open_that_fails_keeps_the_file() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("rename-open-fails")?;
        let (mut ed, mut store, a) = open_a(&dirs)?;
        let b = dirs.files.join("B.draw");
        let b_text = drawing_at(&b, 3)?;

        // Act, Assert
        assert_eq!(
            store.rename_open(&ed, "B"),
            Err(DrawingError::Taken("B".to_owned()))
        );
        assert_eq!(store.rename_open(&ed, " . "), Err(DrawingError::EmptyName));
        assert_eq!(store.path(), Some(a.as_path()));
        assert_eq!(dirs.pointer(), Some(a.clone()));

        // Act, Assert: later changes still go to the first file.
        draw_line(&mut ed);
        store.flush(&ed);
        assert_eq!(fs::read_to_string(&a)?, text(&ed));
        assert_eq!(fs::read_to_string(&b)?, b_text);
        Ok(())
    }

    #[test]
    fn rename_open_gives_a_blank_drawing_a_file() -> io::Result<()> {
        // Arrange: nothing drawn, no file and no files folder.
        let dirs = Dirs::new("rename-blank")?;
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);

        // Act, Assert: a write that fails leaves the drawing with no file.
        dirs.block_files()?;
        let refused = store.rename_open(&ed, "Ideas");
        assert!(
            matches!(&refused, Err(DrawingError::NotSaved(why)) if !why.is_empty()),
            "{refused:?}"
        );
        assert_eq!(store.path(), None);
        assert_eq!(dirs.pointer(), None);
        dirs.unblock_files()?;

        // Act, Assert
        assert_eq!(store.rename_open(&ed, "  "), Err(DrawingError::EmptyName));
        assert_eq!(dirs.drawings(), Vec::<PathBuf>::new());
        assert_eq!(store.rename_open(&ed, "Ideas"), Ok(()));
        let ideas = dirs.files.join("Ideas.draw");
        assert_eq!(only_file(&dirs)?, (ideas.clone(), text(&ed)));
        assert_eq!(store.path(), Some(ideas.as_path()));
        assert_eq!(dirs.pointer(), Some(ideas.clone()));
        assert_eq!(store.failure(), None);

        // Act, Assert: it saves there from now on.
        draw_line(&mut ed);
        store.flush(&ed);
        assert_eq!(only_file(&dirs)?, (ideas.clone(), text(&ed)));

        // Act, Assert: another new drawing cannot take the name.
        let other = Editor::new();
        let mut store = dirs.store(&other);
        assert_eq!(
            store.rename_open(&other, "Ideas"),
            Err(DrawingError::Taken("Ideas".to_owned()))
        );
        assert_eq!(store.path(), None);
        assert_eq!(only_file(&dirs)?, (ideas, text(&ed)));

        // Act, Assert: no files folder at all.
        let mut store = DrawingStore::new(None, None, None, &other);
        assert_eq!(
            store.rename_open(&other, "Ideas"),
            Err(DrawingError::NotSaved(NO_FILES_DIR.to_owned()))
        );
        assert_eq!(store.path(), None);
        Ok(())
    }

    // ---- T246 AC-4 the trash ------------------------------------------------

    #[test]
    fn start_empties_the_trash() -> io::Result<()> {
        // Arrange: one drawing deleted 31 days ago and one deleted now.
        let dirs = Dirs::new("trash")?;
        let now = unix_now();
        let mut trashed = Vec::new();
        for (name, deleted) in [("Old", now - 31 * 86_400), ("Recent", now)] {
            let path = dirs.files.join(format!("{name}.draw"));
            drawing_at(&path, 1)?;
            let entry = drawings::delete(&path, deleted).map_err(io::Error::other)?;
            trashed.push(entry.trashed);
        }

        // Act
        let store = dirs.store(&Editor::new());

        // Assert
        assert!(!trashed[0].exists());
        assert!(trashed[1].exists());
        assert_eq!(store.failure(), None);
        Ok(())
    }

    // ---- T246 AC-5 switch ---------------------------------------------------

    #[test]
    fn switch_saves_first() -> io::Result<()> {
        // Arrange: a change that is not on disk yet.
        let dirs = Dirs::new("switch")?;
        let (mut ed, mut store, a) = open_a(&dirs)?;
        let b = dirs.files.join("B.draw");
        let b_text = drawing_at(&b, 3)?;
        draw_line(&mut ed);
        let a_text = text(&ed);
        assert_ne!(fs::read_to_string(&a)?, a_text);

        // Act
        let switched = store.switch(&mut ed, Some(&b));

        // Assert: the first drawing is saved and the second is open.
        assert_eq!(switched, Ok(()));
        assert_eq!(fs::read_to_string(&a)?, a_text);
        assert_eq!(text(&ed), b_text);
        assert!(!ed.can_undo());
        assert_eq!(store.path(), Some(b.as_path()));
        assert_eq!(dirs.pointer(), Some(b.clone()));
        assert_eq!(store.failure(), None);
        assert_eq!(store.tick(&ed, Instant::now()), None);

        // Act: a change goes to the second file only.
        draw_line(&mut ed);
        store.flush(&ed);

        // Assert
        assert_eq!(fs::read_to_string(&b)?, text(&ed));
        assert_eq!(fs::read_to_string(&a)?, a_text);
        Ok(())
    }

    #[test]
    fn switch_is_refused_when_the_save_fails() -> io::Result<()> {
        // Arrange: the files folder is gone, the other drawing is elsewhere.
        let dirs = Dirs::new("switch-refused")?;
        let (mut ed, mut store, a) = open_a(&dirs)?;
        let other = dirs.files.with_file_name("Other.draw");
        let other_text = drawing_at(&other, 3)?;
        draw_line(&mut ed);
        let a_text = text(&ed);
        fs::remove_dir_all(&dirs.files)?;
        dirs.block_files()?;

        // Act, Assert: neither another drawing nor a new one opens.
        for to in [Some(other.as_path()), None] {
            let refused = store.switch(&mut ed, to);
            let why = store.failure().unwrap_or_default().to_owned();
            assert_ne!(why, "");
            assert_eq!(refused, Err(DrawingError::NotSaved(why)));
            assert_eq!(text(&ed), a_text);
            assert!(ed.can_undo());
            assert_eq!(store.path(), Some(a.as_path()));
            assert_eq!(dirs.pointer(), Some(a.clone()));
        }

        // Act: the folder is back.
        dirs.unblock_files()?;
        fs::create_dir_all(&dirs.files)?;
        let switched = store.switch(&mut ed, Some(&other));

        // Assert
        assert_eq!(switched, Ok(()));
        assert_eq!(fs::read_to_string(&a)?, a_text);
        assert_eq!(text(&ed), other_text);
        assert_eq!(store.failure(), None);
        Ok(())
    }

    #[test]
    fn switch_to_a_damaged_or_missing_drawing_is_refused() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("switch-damaged")?;
        let (mut ed, mut store, a) = open_a(&dirs)?;
        set_test_background(&mut ed)?;
        let damaged = dirs.files.join("Damaged.draw");
        fs::write(&damaged, "draw-file 1\n[pages]\ncurr")?;
        let a_text = text(&ed);

        // Act, Assert
        for (to, name) in [
            (damaged.clone(), "Damaged.draw"),
            (dirs.files.join("Gone.draw"), "Gone.draw"),
        ] {
            let refused = store.switch(&mut ed, Some(&to));
            assert!(
                matches!(&refused, Err(DrawingError::NotOpened(why)) if why.contains(name)),
                "{refused:?}"
            );
            assert_eq!(text(&ed), a_text);
            assert!(ed.can_undo());
            assert!(ed.background().is_some());
            assert_eq!(store.path(), Some(a.as_path()));
            assert_eq!(dirs.pointer(), Some(a.clone()));
        }

        // Act, Assert: later changes still go to the open drawing.
        draw_line(&mut ed);
        store.flush(&ed);
        assert_eq!(fs::read_to_string(&a)?, text(&ed));
        assert_eq!(fs::read_to_string(&damaged)?, "draw-file 1\n[pages]\ncurr");
        assert_eq!(dirs.drawings().len(), 2);
        Ok(())
    }

    #[test]
    fn switch_to_a_new_drawing_starts_blank() -> io::Result<()> {
        // Arrange: on another page, zoomed, with a background.
        let dirs = Dirs::new("switch-new")?;
        let (mut ed, mut store, a) = open_a(&dirs)?;
        ed.apply(Command::GoToPage(1));
        draw_line(&mut ed);
        zoom(&mut ed);
        set_test_background(&mut ed)?;
        let a_text = text(&ed);

        // Act
        let switched = store.switch(&mut ed, None);

        // Assert: blank, with no file, and nothing waits.
        assert_eq!(switched, Ok(()));
        assert_eq!(text(&ed), text(&Editor::new()));
        assert!(ed.background().is_none());
        assert!(!ed.can_undo());
        assert_eq!(store.path(), None);
        assert_eq!(store.tick(&ed, Instant::now()), None);
        store.flush(&ed);
        assert_eq!(only_file(&dirs)?, (a.clone(), a_text.clone()));
        assert_eq!(dirs.pointer(), Some(a.clone()));

        // Act: the first change gives it a file.
        draw_line(&mut ed);
        store.flush(&ed);

        // Assert
        let new = store.path().map(Path::to_path_buf);
        assert!(new.as_ref().is_some_and(|new| *new != a));
        assert_eq!(dirs.pointer(), new);
        assert_eq!(dirs.drawings().len(), 2);
        assert_eq!(fs::read_to_string(&a)?, a_text);

        // Act, Assert: a file gives back its own background.
        assert_eq!(store.switch(&mut ed, Some(&a)), Ok(()));
        assert!(ed.background().is_some());
        assert_eq!(text(&ed), a_text);
        assert!(!ed.can_undo());
        assert_eq!(store.tick(&ed, Instant::now()), None);

        // Act, Assert: it does not follow into a file that has none.
        let mut plain = Editor::new();
        draw_line(&mut plain);
        let plain_path = dirs.files.join("Plain.draw");
        fs::write(&plain_path, text(&plain))?;
        assert_eq!(store.switch(&mut ed, Some(&plain_path)), Ok(()));
        assert!(ed.background().is_none());
        assert_eq!(text(&ed), text(&plain));
        assert_eq!(fs::read_to_string(&a)?, a_text);
        Ok(())
    }

    #[test]
    fn switch_to_an_empty_file_keeps_its_file() -> io::Result<()> {
        // Arrange: a file with no bytes is a blank drawing (ADR-T216-1).
        let dirs = Dirs::new("switch-empty")?;
        let (mut ed, mut store, _) = open_a(&dirs)?;
        let empty = dirs.files.join("Empty.draw");
        fs::write(&empty, "")?;

        // Act
        let switched = store.switch(&mut ed, Some(&empty));

        // Assert
        assert_eq!(switched, Ok(()));
        assert_eq!(text(&ed), text(&Editor::new()));
        assert_eq!(store.path(), Some(empty.as_path()));
        assert_eq!(dirs.pointer(), Some(empty.clone()));

        // Act, Assert
        draw_line(&mut ed);
        store.flush(&ed);
        assert_eq!(fs::read_to_string(&empty)?, text(&ed));
        Ok(())
    }

    /// T232 AC-1: tells another drawing from another name of the same one.
    #[test]
    fn opened_counts_each_drawing_and_no_rename() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("opened")?;
        let (mut ed, mut store, a) = open_a(&dirs)?;
        let first = store.opened();

        // Act, Assert: the same drawing, whatever its name.
        assert_eq!(store.switch(&mut ed, Some(&a)), Ok(()));
        assert_eq!(store.rename_open(&ed, "Other"), Ok(()));
        draw_line(&mut ed);
        store.flush(&ed);
        assert_eq!(store.opened(), first);

        // Act, Assert: a drawing that does not open leaves this one open.
        assert!(store.switch(&mut ed, Some(&a)).is_err());
        assert_eq!(store.opened(), first);

        // Act, Assert
        assert_eq!(store.switch(&mut ed, None), Ok(()));
        assert!(store.opened() > first);
        Ok(())
    }

    #[test]
    fn switch_to_the_open_drawing_keeps_the_undo() -> io::Result<()> {
        // Arrange
        let dirs = Dirs::new("switch-same")?;
        let (mut ed, mut store, a) = open_a(&dirs)?;
        draw_line(&mut ed);
        set_test_background(&mut ed)?;
        let a_text = text(&ed);

        // Act
        let switched = store.switch(&mut ed, Some(&a));

        // Assert: saved, and still the same drawing.
        assert_eq!(switched, Ok(()));
        assert_eq!(only_file(&dirs)?, (a.clone(), a_text.clone()));
        assert_eq!(text(&ed), a_text);
        assert!(ed.can_undo());
        assert!(ed.background().is_some());
        assert_eq!(store.path(), Some(a.as_path()));
        assert_eq!(dirs.pointer(), Some(a));
        Ok(())
    }

    #[test]
    fn switch_keeps_an_open_text() -> io::Result<()> {
        // Arrange: a text that is still being typed.
        let dirs = Dirs::new("switch-text")?;
        let (mut ed, mut store, a) = open_a(&dirs)?;
        let b = dirs.files.join("B.draw");
        let b_text = drawing_at(&b, 3)?;
        ed.apply(Command::SetTool(Tool::Text));
        let at = Vec2::new(300.0, 300.0);
        pointer_down(&mut ed, at);
        pointer_up(&mut ed, at);
        for ch in "hello".chars() {
            ed.handle(InputEvent::Char {
                ch,
                mods: Modifiers::NONE,
            });
        }
        assert!(ed.text_edit().is_some());

        // Act
        let switched = store.switch(&mut ed, Some(&b));

        // Assert
        assert_eq!(switched, Ok(()));
        assert!(fs::read_to_string(&a)?.contains("hello"));
        assert!(ed.text_edit().is_none());
        assert_eq!(text(&ed), b_text);
        Ok(())
    }

    #[test]
    fn switch_from_a_blank_drawing_forgets_an_old_failure() -> io::Result<()> {
        // Arrange: a save that failed, then the only line undone.
        let dirs = Dirs::new("switch-blank")?;
        let other = dirs.files.with_file_name("Other.draw");
        let other_text = drawing_at(&other, 3)?;
        dirs.block_files()?;
        let mut ed = Editor::new();
        let mut store = dirs.store(&ed);
        draw_line(&mut ed);
        store.flush(&ed);
        ed.apply(Command::Undo);
        assert!(ed.document().is_empty());
        assert!(store.failure().is_some());
        assert_eq!(store.failed_writes(), 1);

        // Act: there is nothing to save, so nothing to lose.
        let switched = store.switch(&mut ed, Some(&other));

        // Assert: the count stays, since the messages compare it.
        assert_eq!(switched, Ok(()));
        assert_eq!(text(&ed), other_text);
        assert_eq!(store.path(), Some(other.as_path()));
        assert_eq!(store.failure(), None);
        assert_eq!(store.failed_writes(), 1);
        Ok(())
    }

    // ---- wiring -------------------------------------------------------------

    #[test]
    fn app_runs_the_store() {
        // Arrange
        let app = include_str!("app.rs");

        // Act, Assert
        for call in [
            "set_android_dirs(",
            "starts_from_last(",
            "open_last(",
            "DrawingStore::new(",
            ".wake_within(",
            ".save_now(",
        ] {
            assert!(app.contains(call), "app.rs does not call {call}");
        }
    }

    // ---- T274 long saves -----------------------------------------------------

    /// A save of a large drawing took longer than Android waits for a touch.
    #[test]
    fn regression_t274_a_long_save_does_not_hold_the_drawings_screen() -> io::Result<()> {
        // Arrange: a save that ends when the test says so, and a new change.
        let dirs = Dirs::new("long-save")?;
        let (mut ed, mut store, a) = open_a(&dirs)?;
        let (end, gate) = std::sync::mpsc::channel::<()>();
        let written: Written = Ok(Saved {
            path: a.clone(),
            file: ed.file(),
            took: Duration::ZERO,
        });
        store.writer = Some(std::thread::spawn(move || {
            let _ = gate.recv();
            written
        }));
        draw_line(&mut ed);

        // Act
        let start = Instant::now();
        let done = store.save_within(&ed, Duration::from_millis(20));

        // Assert: it did not wait for the save.
        assert!(!done);
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(store.is_writing());

        // Act, Assert: the change is written as soon as that save ends.
        assert!(end.send(()).is_ok());
        while !store.writer.as_ref().is_some_and(JoinHandle::is_finished) {
            std::thread::yield_now();
        }
        store.tick(&ed, Instant::now());
        store.wait();
        assert_eq!(fs::read_to_string(&a)?, text(&ed));

        // Act, Assert: a short save ends within the time, and with no change
        // nothing is written.
        draw_line(&mut ed);
        assert!(store.save_within(&ed, Duration::from_secs(60)));
        assert_eq!(fs::read_to_string(&a)?, text(&ed));
        fs::write(&a, "kept")?;
        assert!(store.save_within(&ed, Duration::from_secs(60)));
        assert_eq!(fs::read_to_string(&a)?, "kept");
        Ok(())
    }

    #[test]
    fn slow_save_waits_longer_for_the_next() -> io::Result<()> {
        for (took, wanted) in [(0, 2_000), (400, 2_000), (1_000, 4_000), (60_000, 30_000)] {
            let settle = settle_after(Duration::from_millis(took));
            assert_eq!(settle, Duration::from_millis(wanted), "{took}");
        }

        // The store uses it for the next change.
        let dirs = Dirs::new("slow-save")?;
        let (mut ed, mut store, _) = open_a(&dirs)?;
        store.settle = settle_after(SECOND);
        draw_line(&mut ed);
        let start = Instant::now();
        assert_eq!(store.tick(&ed, start), Some(SECOND * 4));
        Ok(())
    }
}
