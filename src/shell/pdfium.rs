//! PDF pages drawn by PDFium on Linux and Windows (T233, ADR-T233-1).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};

use draw_sys::android::pdf::{PdfFailure, PdfId, PdfJob, PdfOpen};

/// `libpdfium.so`, or `pdfium.dll` on Windows.
pub const LIBRARY_NAME: &str = if cfg!(windows) {
    "pdfium.dll"
} else {
    "libpdfium.so"
};

/// `exe_dir/LIBRARY_NAME` when there is a folder, then `LIBRARY_NAME`.
#[must_use]
pub fn library_candidates(exe_dir: Option<&Path>) -> Vec<PathBuf> {
    todo!()
}

/// What to install, naming [`LIBRARY_NAME`].
#[must_use]
pub fn missing_library_text() -> String {
    todo!()
}

/// What the worker thread answers.
#[derive(Debug)]
pub enum PdfAnswer {
    /// How the opening of `doc` ended.
    Opened {
        /// The document that was asked for.
        doc: PdfId,
        /// Its name and pages, or why it did not open.
        open: PdfOpen,
    },
    /// One page of `doc`, as a PNG file or the reason it has none.
    Page {
        /// The document of the page.
        doc: PdfId,
        /// The file of the page.
        page: Result<PathBuf, PdfFailure>,
    },
}

/// What a user of the worker thread asks it for.
#[derive(Debug)]
enum PdfCommand {
    Open { doc: PdfId, path: PathBuf },
    Draw(PdfJob),
    Close(PdfId),
}

/// One user of the worker thread of the process.
#[derive(Debug)]
pub struct PdfWorker {
    /// The places to look for the library, in order.
    candidates: Vec<PathBuf>,
    /// Where the commands go; `None` until the first opening.
    sender: Option<Sender<PdfCommand>>,
    /// Where the answers come from.
    receiver: Option<Receiver<PdfAnswer>>,
}

impl PdfWorker {
    /// A user that looks for the library in `candidates`. Starts no thread.
    #[must_use]
    pub fn new(candidates: Vec<PathBuf>) -> Self {
        todo!()
    }

    /// Asks to open the file `path` as the document `doc`.
    pub fn open(&self, doc: PdfId, path: PathBuf) {
        todo!()
    }

    /// Asks for the PNG file of one page.
    pub fn draw(&self, job: PdfJob) {
        todo!()
    }

    /// Closes `doc` and removes the folder of its pages.
    pub fn close(&self, doc: PdfId) {
        todo!()
    }

    /// The next answer, if one is there. Never waits.
    #[must_use]
    pub fn poll(&self) -> Option<PdfAnswer> {
        todo!()
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::fs::{self, File};
    use std::future::Future;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    use draw_sys::android::pdf::{
        PdfError, PdfEvent, PdfFailure, PdfId, PdfPageRequest, PdfPageSize, PdfScale,
    };
    use draw_sys::platform::{Platform, RawEvent, WindowMetrics};

    use super::*;
    use crate::shell::pdf_source::PdfSource;

    /// Set in the copy of this test program that has not loaded the library.
    const CHILD: &str = "PDFIUM_TEST_CHILD";

    /// A platform with no PDF of its own, as on Linux and Windows.
    struct Desktop;

    impl Platform for Desktop {
        fn poll(&mut self, _out: &mut Vec<RawEvent>) {}

        fn window(&mut self) -> WindowMetrics {
            WindowMetrics {
                width: 1280.0,
                height: 800.0,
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
    }

    /// An empty folder for one test, removed when the value goes away.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("draw-pdfium-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap_or_else(|err| panic!("{}: {err}", root.display()));
            Self(root)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The library of `scripts/pdfium.sh`; `None`, said aloud, without it.
    fn library() -> Option<PathBuf> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/pdfium")
            .join(LIBRARY_NAME);
        if path.is_file() {
            return Some(path);
        }
        eprintln!("skipped: no PDFium library in target/pdfium");
        None
    }

    /// A PDF with these page sizes in points. The left half of each page is
    /// red and the rest has no paint. `encrypted` asks for a password.
    fn pdf(pages: &[(u32, u32)], encrypted: bool) -> Vec<u8> {
        let kids: String = (0..pages.len())
            .map(|page| format!("{} 0 R ", 3 + 2 * page))
            .collect();
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()),
        ];
        for (page, (width, height)) in pages.iter().enumerate() {
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] \
                 /Resources << >> /Contents {} 0 R >>",
                4 + 2 * page
            ));
            let paint = format!("1 0 0 rg 0 0 {} {height} re f", width / 2);
            objects.push(format!(
                "<< /Length {} >>\nstream\n{paint}\nendstream",
                paint.len()
            ));
        }
        let mut trailer = String::from("/Root 1 0 R");
        if encrypted {
            // Keys that no password gives.
            let key = "AB".repeat(32);
            objects.push(format!(
                "<< /Filter /Standard /V 1 /R 2 /Length 40 /P -4 /O <{key}> /U <{key}> >>"
            ));
            let id = "01".repeat(16);
            let _ = write!(
                trailer,
                " /Encrypt {} 0 R /ID [<{id}> <{id}>]",
                objects.len()
            );
        }
        let mut text = String::from("%PDF-1.4\n");
        let mut table = String::from("0000000000 65535 f \n");
        for (index, object) in objects.iter().enumerate() {
            let _ = writeln!(table, "{:010} 00000 n ", text.len());
            let _ = write!(text, "{} 0 obj\n{object}\nendobj\n", index + 1);
        }
        let (start, size) = (text.len(), objects.len() + 1);
        let _ = write!(
            text,
            "xref\n0 {size}\n{table}trailer\n<< /Size {size} {trailer} >>\nstartxref\n{start}\n%%EOF\n"
        );
        text.into_bytes()
    }

    /// Polls until the worker thread answers.
    fn next(source: &mut PdfSource) -> PdfEvent {
        for _ in 0..10_000 {
            if let Some(event) = source.poll(&mut Desktop) {
                return event;
            }
            assert!(source.is_working(), "nothing to wait for");
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the worker thread did not answer");
    }

    fn open(source: &mut PdfSource, path: &Path) -> PdfId {
        source
            .open_path(path)
            .unwrap_or_else(|err| panic!("{}: {err}", path.display()))
    }

    /// Why `path` does not open.
    fn failure(source: &mut PdfSource, path: &Path) -> PdfFailure {
        let opening = open(source, path);
        match next(source) {
            PdfEvent::OpenFailed { doc, failure } if doc == opening => failure,
            event => panic!("{}: {event:?}", path.display()),
        }
    }

    /// Opens a good PDF, checks that it has `pages` pages and closes it.
    fn opens(source: &mut PdfSource, path: &Path, pages: usize) {
        let opening = open(source, path);
        match next(source) {
            PdfEvent::Opened { doc, info } if doc == opening => {
                assert_eq!(info.pages.len(), pages);
            }
            event => panic!("{}: {event:?}", path.display()),
        }
        source.close(&mut Desktop, opening);
        assert!(!source.is_working());
    }

    /// Width, height and the colour at the middle of the left and of the
    /// right half of a PNG file.
    fn picture(path: &Path) -> (u32, u32, [[u8; 3]; 2]) {
        let file = File::open(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        let mut reader = png::Decoder::new(file)
            .read_info()
            .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        let mut pixels = vec![0; reader.output_buffer_size()];
        let info = reader
            .next_frame(&mut pixels)
            .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        let samples = info.color_type.samples();
        assert!(samples >= 3, "{:?}", info.color_type);
        let (width, height) = (info.width as usize, info.height as usize);
        let colour = |x: usize| {
            let at = height / 2 * info.line_size + x * samples;
            [pixels[at], pixels[at + 1], pixels[at + 2]]
        };
        let colours = [colour(width / 4), colour(width * 3 / 4)];
        (info.width, info.height, colours)
    }

    /// AC-4: beside the executable by full path, then what the system finds.
    #[test]
    fn library_is_looked_for_beside_the_executable_first() {
        let name = if cfg!(windows) {
            "pdfium.dll"
        } else {
            "libpdfium.so"
        };
        assert_eq!(LIBRARY_NAME, name);
        let folder = Path::new("some").join("folder");
        assert_eq!(
            library_candidates(Some(&folder)),
            [folder.join(name), PathBuf::from(name)]
        );
        assert_eq!(library_candidates(None), [PathBuf::from(name)]);
    }

    /// AC-4: no library is a message, and a later opening can find it. The
    /// library stays loaded in a process, so this runs in one of its own.
    #[test]
    fn missing_library_is_a_message() {
        if std::env::var_os(CHILD).is_none() {
            let exe = std::env::current_exe().unwrap_or_else(|err| panic!("{err}"));
            let output = Command::new(exe)
                .args([
                    "--exact",
                    "shell::pdfium::tests::missing_library_is_a_message",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap_or_else(|err| panic!("{err}"));
            let text = String::from_utf8_lossy(&output.stdout);
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{text}\n{errors}");
            assert!(text.contains("1 passed"), "{text}");
            return;
        }

        // Arrange
        let dir = TempDir::new("missing");
        let path = dir.file("Lista.pdf", &pdf(&[(72, 144)], false));
        let nowhere = vec![dir.0.join("no").join(LIBRARY_NAME)];
        let mut source = PdfSource::new(None).with_library(nowhere);

        // Act, Assert
        let text = missing_library_text();
        assert!(text.contains(LIBRARY_NAME), "{text}");
        assert_eq!(failure(&mut source, &path), PdfFailure::Other(text));
        assert!(!source.is_working());

        // Act, Assert: the right place works in the same process.
        if let Some(library) = library() {
            let mut source = PdfSource::new(None).with_library(vec![library]);
            opens(&mut source, &path, 1);
        }
    }

    /// AC-3: sizes, order, colours, the folder of the pages and the PDF.
    #[test]
    fn pages_come_as_png_at_the_asked_size() {
        let Some(library) = library() else { return };

        // Arrange: 72 points are 200 px at 200 dpi.
        let dir = TempDir::new("pages");
        let bytes = pdf(&[(72, 144), (144, 72)], false);
        let path = dir.file("Lista 3.PDF", &bytes);
        let mut source = PdfSource::new(None).with_library(vec![library]);

        // Act, Assert: the opening.
        let doc = open(&mut source, &path);
        assert!(source.is_working());
        assert_eq!(source.open_path(&path), Err(PdfError::Busy));
        let PdfEvent::Opened { doc: opened, info } = next(&mut source) else {
            panic!("not opened");
        };
        assert_eq!((opened, info.name.as_str()), (doc, "Lista 3.PDF"));
        let size = |width, height| PdfPageSize { width, height };
        assert_eq!(info.pages, [size(72.0, 144.0), size(144.0, 72.0)]);
        assert!(!source.is_working());

        // Act: two previews, then a large page.
        let request = |page, scale| PdfPageRequest { doc, page, scale };
        let asked = [
            (request(0, PdfScale::Preview), (240, 480)),
            (request(1, PdfScale::Preview), (240, 120)),
            (request(1, PdfScale::Page), (400, 200)),
        ];
        for (request, _) in asked {
            assert_eq!(source.request_page(&mut Desktop, request), Ok(()));
        }
        let missing = request(2, PdfScale::Page);
        assert_eq!(
            source.request_page(&mut Desktop, missing),
            Err(PdfError::NoSuchPage)
        );

        // Assert
        let folder = std::env::temp_dir()
            .join(format!("draw-pdf-{}", std::process::id()))
            .join(doc.get().to_string());
        let mut order = Vec::new();
        for _ in asked {
            let PdfEvent::PageReady { request, path } = next(&mut source) else {
                panic!("a page failed");
            };
            assert_eq!(path, folder.join(request.file_name()));
            let (width, height, colours) = picture(&path);
            let wanted = asked.iter().find(|(asked, _)| *asked == request);
            assert_eq!(wanted.map(|(_, size)| *size), Some((width, height)));
            assert_eq!(colours, [[255, 0, 0], [255, 255, 255]], "{request:?}");
            order.push(request);
        }
        let place = |wanted| order.iter().position(|request| *request == wanted);
        assert!(place(asked[2].0) < place(asked[1].0), "{order:?}");
        assert!(!source.is_working());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let private = folder.ancestors().take(2).any(|dir| {
                fs::metadata(dir).is_ok_and(|data| data.permissions().mode() & 0o077 == 0)
            });
            assert!(private, "others can read {}", folder.display());
        }

        // Act, Assert: closing removes the pages and leaves the PDF.
        source.close(&mut Desktop, doc);
        assert!(!source.is_working());
        for _ in 0..10_000 {
            if !folder.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!folder.exists(), "{} stays", folder.display());
        assert_eq!(fs::read(&path).ok(), Some(bytes));

        // Act, Assert: an opening given up says nothing to the next one.
        let given_up = open(&mut source, &path);
        source.close(&mut Desktop, given_up);
        assert_eq!(source.poll(&mut Desktop), None);
        opens(&mut source, &path, 2);
    }

    /// AC-5: each bad file has its reason, and a good one opens after it.
    #[test]
    fn bad_pdfs_are_named() {
        let Some(library) = library() else { return };

        // Arrange
        let dir = TempDir::new("bad");
        let good = dir.file("good.pdf", &pdf(&[(72, 144)], false));
        let bad = [
            (
                dir.file("password.pdf", &pdf(&[(72, 144)], true)),
                PdfFailure::Password,
            ),
            (
                dir.file("damaged.pdf", b"%PDF-1.4\n1 0 obj\n<< /Type"),
                PdfFailure::Damaged,
            ),
            (
                dir.file("notes.pdf", b"just some notes, not a PDF\n"),
                PdfFailure::Damaged,
            ),
            (
                dir.file("no-pages.pdf", &pdf(&[], false)),
                PdfFailure::Damaged,
            ),
        ];
        let mut source = PdfSource::new(None).with_library(vec![library]);

        // Act, Assert
        for (path, reason) in &bad {
            assert_eq!(failure(&mut source, path), *reason, "{}", path.display());
            opens(&mut source, &good, 1);
        }
        let missing = dir.0.join("missing.pdf");
        let PdfFailure::Other(text) = failure(&mut source, &missing) else {
            panic!("a missing file has its own reason");
        };
        assert!(text.contains(&missing.display().to_string()), "{text}");
        opens(&mut source, &good, 1);
    }
}
