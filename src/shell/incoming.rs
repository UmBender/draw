//! Files that other apps give to draw: a PDF goes to the page chooser, a photo
//! to a new drawing, and a drawing is copied and opened (T264, ADR-T264-1).

use std::fmt;
use std::path::Path;
use std::time::Instant;

use draw_sys::android::images::{ImageRequestError, ImageSource};
use draw_sys::android::incoming::{IncomingFile, IncomingKind};
use draw_sys::platform::Platform;

use crate::core::editor::Editor;
use crate::core::input::{InputEvent, Key, Modifiers};
use crate::shell::app::TabletShell;
use crate::shell::drawing_store::DrawingStore;
use crate::shell::drawings;
use crate::shell::image_edit::CropEdit;
use crate::shell::insert_menu::{self, ImageDesk};
use crate::shell::message::Message;
use crate::shell::pdf_chooser::{PdfDesk, PdfFlow};
use crate::shell::tablet_ui::{ActivePopover, SelectionSubPopover};

/// Serves the received files, one at a time.
#[derive(Debug, Default)]
pub struct IncomingDesk {
    /// The file whose turn it is: it waits for a gesture, a PDF import or an
    /// image request to end.
    front: Option<IncomingFile>,
}

impl IncomingDesk {
    /// A desk with no file.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the next file of `platform` when nothing holds it, saves the open
    /// drawing and hands the file over. Runs after the other two desks, and
    /// gives the image that `image` has read its new drawing. Returns whether
    /// to draw again.
    #[allow(clippy::too_many_arguments)]
    pub fn step<P: Platform>(
        &mut self,
        platform: &mut P,
        pdf: &mut PdfDesk,
        image: &mut ImageDesk,
        shell: &mut TabletShell,
        store: Option<&mut DrawingStore>,
        editor: &mut Editor,
        files_dir: Option<&Path>,
        now: Instant,
    ) -> bool {
        // The page that a session waits for is not given up for a file (T232).
        if is_held(shell, editor) || matches!(shell.pdf, PdfFlow::Lending(..)) {
            return false;
        }
        // An image that was read goes before the next file.
        if let Some(photo) = image.take_received() {
            close_layers(platform, pdf, shell, editor);
            let started = store
                .ok_or_else(no_folder)
                .and_then(|store| store.switch(editor, None).map_err(|e| e.to_string()));
            match started {
                Ok(()) => {
                    insert_menu::place(ImageSource::Received, &photo, None, shell, editor, now);
                }
                Err(reason) => fail(shell, &reason, now),
            }
            return true;
        }
        let file = match self
            .front
            .take()
            .map(Ok)
            .or_else(|| platform.poll_incoming())
        {
            None => return false,
            Some(Err(failure)) => {
                fail(shell, &failure, now);
                return true;
            }
            Some(Ok(file)) => file,
        };
        // Another file may wait behind this one.
        platform.schedule_update();
        close_layers(platform, pdf, shell, editor);
        let (Some(store), Some(files_dir)) = (store, files_dir) else {
            fail(shell, no_folder(), now);
            discard(&file);
            return true;
        };
        if let Err(error) = store.save_open(editor) {
            fail(shell, &error, now);
            discard(&file);
            return true;
        }
        match file.kind {
            IncomingKind::Pdf => {
                pdf.open_file(platform, shell, &file, now);
                // Still there only when it did not start.
                discard(&file);
            }
            IncomingKind::Image => match image.open_file(platform, &file) {
                Ok(()) => {}
                Err(ImageRequestError::Busy) => self.front = Some(file),
                Err(error) => {
                    let text = format!("Could not open the image: {error}");
                    shell.say(Message::failed(text), now);
                    discard(&file);
                }
            },
            IncomingKind::Drawing => {
                let opened = drawings::import(&file.path, &file.name, files_dir)
                    .and_then(|path| store.switch(editor, Some(&path)));
                if let Err(error) = opened {
                    fail(shell, &error, now);
                }
                discard(&file);
            }
        }
        true
    }
}

/// Whether a file has to wait: a gesture or a PDF import is not finished.
pub(super) fn is_held(shell: &TabletShell, editor: &Editor) -> bool {
    editor.active_gesture().is_some()
        || shell.ui.dragging_grip
        || shell.crop.as_ref().is_some_and(CropEdit::is_dragging)
        || matches!(shell.pdf, PdfFlow::Importing(_))
}

/// Closes what is open over the canvas. The text that is being edited stays:
/// [`DrawingStore::save_open`] finishes it.
pub(super) fn close_layers<P: Platform>(
    platform: &mut P,
    pdf: &mut PdfDesk,
    shell: &mut TabletShell,
    editor: &mut Editor,
) {
    pdf.stop(platform, shell);
    shell.drawings = None;
    shell.drawings_asked = false;
    shell.renaming = None;
    shell.settings_open = false;
    shell.gesture_guide = None;
    shell.canvas_menu = None;
    shell.crop = None;
    shell.pages = None;
    shell.ui.popover = ActivePopover::None;
    shell.ui.selection_popover = SelectionSubPopover::None;
    if editor.palette().is_some() || editor.sheet().is_some() {
        editor.handle(InputEvent::KeyDown {
            key: Key::Escape,
            mods: Modifiers::NONE,
        });
    }
}

fn no_folder() -> String {
    "there is no folder for drawings".to_owned()
}

/// Says why a file was not opened.
fn fail(shell: &mut TabletShell, reason: impl fmt::Display, now: Instant) {
    let text = format!("Could not open the file: {reason}");
    shell.say(Message::failed(text), now);
}

/// Removes the copy of `file`. One that cannot be removed is in the cache,
/// which the system empties.
fn discard(file: &IncomingFile) {
    let _ = std::fs::remove_file(&file.path);
}
