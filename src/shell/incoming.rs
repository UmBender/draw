//! Files that other apps give to draw: a PDF goes to the page chooser, a photo
//! to a new drawing, and a drawing is copied and opened (T264, ADR-T264-1).

use std::path::Path;
use std::time::Instant;

use draw_sys::android::incoming::IncomingFile;
use draw_sys::platform::Platform;

use crate::core::editor::Editor;
use crate::shell::app::TabletShell;
use crate::shell::drawing_store::DrawingStore;
use crate::shell::insert_menu::ImageDesk;
use crate::shell::pdf_chooser::PdfDesk;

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
        let _ = (platform, pdf, image, shell, store, editor, now);
        todo!("T264: serve {:?} into {files_dir:?}", self.front)
    }
}
