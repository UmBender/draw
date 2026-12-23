//! The pages of a PDF, asked for one at a time (ADR-T253-1).
//!
//! Everything here is plain state, compiled on every system: which document
//! is open, which pages wait and what the shell has not read yet. The Java
//! side, `PdfBridge.java`, only draws the page it is told to.

use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// Width in pixels of a [`PdfScale::Preview`].
pub const PREVIEW_WIDTH: u32 = 240;

/// Dots per inch of a [`PdfScale::Page`].
pub const PAGE_DPI: f32 = 200.0;

/// Longest side in pixels of a page at any scale.
pub const MAX_PAGE_SIDE: u32 = 4096;

/// Identifies one opening of a PDF and the document it gives, unique in the
/// process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PdfId(u64);

impl PdfId {
    /// The number sent over JNI, always `>= 1`.
    #[must_use]
    pub fn get(self) -> u64 {
        self.0
    }
}

/// How large a page is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PdfScale {
    /// [`PREVIEW_WIDTH`] pixels wide, to choose pages from.
    Preview,
    /// [`PAGE_DPI`] dots per inch, to write on.
    Page,
}

/// One page of an open document, at one scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PdfPageRequest {
    /// The document.
    pub doc: PdfId,
    /// The page, counted from 0.
    pub page: usize,
    /// How large the page is drawn.
    pub scale: PdfScale,
}

impl PdfPageRequest {
    /// Name of the file of the page in the folder of its document:
    /// `<page>-preview.png` or `<page>-page.png`.
    #[must_use]
    pub fn file_name(self) -> String {
        let scale = match self.scale {
            PdfScale::Preview => "preview",
            PdfScale::Page => "page",
        };
        format!("{}-{scale}.png", self.page)
    }
}

/// Size of a page in points, 72 to the inch. A page that cannot be read is
/// 0 × 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfPageSize {
    /// Width in points.
    pub width: f32,
    /// Height in points.
    pub height: f32,
}

impl PdfPageSize {
    /// The size of a page that cannot be read.
    const UNKNOWN: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    /// Whether both sides are finite and above 0.
    fn is_known(self) -> bool {
        [self.width, self.height]
            .iter()
            .all(|side| side.is_finite() && *side > 0.0)
    }

    /// Reads `<width> <height>`; anything else is a page of 0 × 0.
    fn parse(line: &str) -> Self {
        let mut sides = line.split_whitespace().map(str::parse::<f32>);
        match (sides.next(), sides.next(), sides.next()) {
            (Some(Ok(width)), Some(Ok(height)), None) => Some(Self { width, height }),
            _ => None,
        }
        .filter(|size| size.is_known())
        .unwrap_or(Self::UNKNOWN)
    }

    /// Width and height in pixels at `scale`, each from 1 to
    /// [`MAX_PAGE_SIDE`]. A page over the limit shrinks on both sides alike.
    /// `None` for a page with no size.
    #[must_use]
    pub fn pixels(self, scale: PdfScale) -> Option<(u32, u32)> {
        if !self.is_known() {
            return None;
        }
        let limit = MAX_PAGE_SIDE as f32;
        let wanted = match scale {
            PdfScale::Preview => PREVIEW_WIDTH as f32 / self.width,
            PdfScale::Page => PAGE_DPI / 72.0,
        };
        let factor = wanted.min(limit / self.width.max(self.height));
        let side = |points: f32| (points * factor).round().clamp(1.0, limit) as u32;
        Some((side(self.width), side(self.height)))
    }
}

/// What an opening tells about its document.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfInfo {
    /// File name of the document, never empty.
    pub name: String,
    /// The size of each page, in order.
    pub pages: Vec<PdfPageSize>,
}

impl PdfInfo {
    /// Reads the text of `PdfBridge.java`: the name, then a line
    /// `<width> <height>` for each page. An empty name becomes `document.pdf`
    /// and a line that is no size a page of 0 × 0. `None` without pages.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let name = match lines.next()? {
            blank if blank.trim().is_empty() => "document.pdf",
            name => name,
        };
        let pages: Vec<PdfPageSize> = lines.map(PdfPageSize::parse).collect();
        (!pages.is_empty()).then(|| Self {
            name: name.to_owned(),
            pages,
        })
    }
}

/// Why a document did not open or a page was not drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfFailure {
    /// The document asks for a password.
    Password,
    /// The document, or the page, cannot be read.
    Damaged,
    /// Anything else, with the reason Android gave.
    Other(String),
}

impl PdfFailure {
    /// Reads the failure `code` and its `text` as `PdfBridge.java` reports
    /// them: 3 password, 4 damaged, anything else other.
    #[must_use]
    pub fn from_code(code: i32, text: &str) -> Self {
        match code {
            3 => Self::Password,
            4 => Self::Damaged,
            _ => Self::Other(text.to_owned()),
        }
    }
}

impl fmt::Display for PdfFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Password => f.write_str("the PDF is protected with a password"),
            Self::Damaged => f.write_str("the PDF is damaged"),
            Self::Other(reason) if reason.trim().is_empty() => {
                f.write_str("Android gave no reason")
            }
            Self::Other(reason) => f.write_str(reason),
        }
    }
}

/// How the opening of a document ended.
#[derive(Debug, Clone, PartialEq)]
pub enum PdfOpen {
    /// The document is open.
    Done(PdfInfo),
    /// The person closed the picker.
    Cancelled,
    /// The document did not open.
    Failed(PdfFailure),
}

impl PdfOpen {
    /// Reads the outcome `code` and its `text` as `PdfBridge.java` reports
    /// them: 0 done, 1 cancelled, anything else a [`PdfFailure`]. A document
    /// with no pages is damaged.
    #[must_use]
    pub fn from_code(code: i32, text: &str) -> Self {
        match code {
            0 => PdfInfo::parse(text).map_or(Self::Failed(PdfFailure::Damaged), Self::Done),
            1 => Self::Cancelled,
            _ => Self::Failed(PdfFailure::from_code(code, text)),
        }
    }
}

/// What happened to a document, for the shell to handle.
#[derive(Debug, Clone, PartialEq)]
pub enum PdfEvent {
    /// The document is open and its pages can be asked for.
    Opened {
        /// The document.
        doc: PdfId,
        /// Its name and pages.
        info: PdfInfo,
    },
    /// The person closed the picker; no document is open.
    OpenCancelled {
        /// The opening that ended.
        doc: PdfId,
    },
    /// The document did not open.
    OpenFailed {
        /// The opening that ended.
        doc: PdfId,
        /// Why.
        failure: PdfFailure,
    },
    /// A page is drawn.
    PageReady {
        /// The page.
        request: PdfPageRequest,
        /// Its PNG file, which goes away when the document is closed.
        path: PathBuf,
    },
    /// A page was not drawn; the others still can be.
    PageFailed {
        /// The page.
        request: PdfPageRequest,
        /// Why.
        failure: PdfFailure,
    },
}

impl PdfEvent {
    /// The document the event is about.
    fn doc(&self) -> PdfId {
        match self {
            Self::Opened { doc, .. }
            | Self::OpenCancelled { doc }
            | Self::OpenFailed { doc, .. } => *doc,
            Self::PageReady { request, .. } | Self::PageFailed { request, .. } => request.doc,
        }
    }
}

/// Why a PDF request did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfError {
    /// The platform cannot read PDF files.
    Unsupported,
    /// Another document is open or opening.
    Busy,
    /// The document is not open.
    Closed,
    /// The document has no such page.
    NoSuchPage,
    /// The folder of the document could not be made, and why.
    Write(String),
    /// Android did not accept the request.
    Launch,
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("PDF files cannot be opened on this system"),
            Self::Busy => f.write_str("another PDF is still open"),
            Self::Closed => f.write_str("the PDF is closed"),
            Self::NoSuchPage => f.write_str("the PDF has no such page"),
            Self::Write(reason) => write!(f, "could not make room for the PDF: {reason}"),
            Self::Launch => f.write_str("Android did not open the PDF"),
        }
    }
}

impl std::error::Error for PdfError {}

/// A page to draw now, with its size in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfJob {
    /// The page.
    pub request: PdfPageRequest,
    /// Width of the image in pixels.
    pub width: u32,
    /// Height of the image in pixels.
    pub height: u32,
}

/// The next [`PdfId`]. One counter for the process, so a late result of an
/// earlier activity never matches a newer document.
static NEXT_PDF: AtomicU64 = AtomicU64::new(1);

/// The one document of a [`PdfRequests`].
#[derive(Debug)]
struct Document {
    id: PdfId,
    /// The size of each page; `None` while the document is opening.
    pages: Option<Vec<PdfPageSize>>,
}

/// The document that is open or opening, the pages it still has to draw and
/// the events not yet read (ADR-T253-1).
#[derive(Debug, Default)]
pub struct PdfRequests {
    document: Option<Document>,
    /// Pages that wait, in the order they were asked for.
    queue: VecDeque<PdfPageRequest>,
    in_progress: Option<PdfPageRequest>,
    events: VecDeque<PdfEvent>,
}

impl PdfRequests {
    /// Creates a value with no document and no events.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts to open a document and returns its id.
    ///
    /// # Errors
    /// [`PdfError::Busy`] while another document is open or opening.
    pub fn begin_open(&mut self) -> Result<PdfId, PdfError> {
        if self.document.is_some() {
            return Err(PdfError::Busy);
        }
        let id = PdfId(NEXT_PDF.fetch_add(1, Ordering::Relaxed));
        self.document = Some(Document { id, pages: None });
        Ok(id)
    }

    /// Whether `doc` is the current document, open or opening.
    pub(super) fn is_current(&self, doc: u64) -> bool {
        self.document
            .as_ref()
            .is_some_and(|document| document.id.get() == doc)
    }

    /// Forgets the opening `doc`, which gives no event.
    pub fn abort(&mut self, doc: PdfId) {
        if self.is_opening(doc.get()) {
            self.document = None;
        }
    }

    /// Whether `doc` is the document that is opening.
    #[must_use]
    pub fn is_opening(&self, doc: u64) -> bool {
        self.document
            .as_ref()
            .is_some_and(|document| document.id.get() == doc && document.pages.is_none())
    }

    /// Ends the opening `doc`. Returns `false`, and changes nothing, when that
    /// document is not opening. A document with no pages is damaged.
    pub fn deliver_open(&mut self, doc: u64, open: PdfOpen) -> bool {
        let Some(document) = self
            .document
            .take_if(|document| document.id.get() == doc && document.pages.is_none())
        else {
            return false;
        };
        let doc = document.id;
        self.events.push_back(match open {
            PdfOpen::Done(info) if info.pages.is_empty() => PdfEvent::OpenFailed {
                doc,
                failure: PdfFailure::Damaged,
            },
            PdfOpen::Done(info) => {
                self.document = Some(Document {
                    id: doc,
                    pages: Some(info.pages.clone()),
                });
                PdfEvent::Opened { doc, info }
            }
            PdfOpen::Cancelled => PdfEvent::OpenCancelled { doc },
            PdfOpen::Failed(failure) => PdfEvent::OpenFailed { doc, failure },
        });
        true
    }

    /// Asks for a page. A page that already waits or is in progress is not
    /// asked for again.
    ///
    /// # Errors
    /// [`PdfError::Closed`] when the document is not open and
    /// [`PdfError::NoSuchPage`] after its last page.
    pub fn request_page(&mut self, request: PdfPageRequest) -> Result<(), PdfError> {
        let pages = self
            .document
            .as_ref()
            .filter(|document| document.id == request.doc)
            .and_then(|document| document.pages.as_ref())
            .ok_or(PdfError::Closed)?;
        if request.page >= pages.len() {
            return Err(PdfError::NoSuchPage);
        }
        if self.in_progress != Some(request) && !self.queue.contains(&request) {
            self.queue.push_back(request);
        }
        Ok(())
    }

    /// Takes the next page to draw and marks it as in progress: the oldest
    /// [`PdfScale::Page`], else the oldest preview. `None` while a page is in
    /// progress. A page with no size fails here, without a job.
    pub fn next_page(&mut self) -> Option<PdfJob> {
        if self.in_progress.is_some() {
            return None;
        }
        let pages = self.document.as_ref()?.pages.as_ref()?;
        loop {
            let large = self
                .queue
                .iter()
                .position(|request| request.scale == PdfScale::Page);
            let request = self.queue.remove(large.unwrap_or(0))?;
            let pixels = pages
                .get(request.page)
                .and_then(|size| size.pixels(request.scale));
            if let Some((width, height)) = pixels {
                self.in_progress = Some(request);
                return Some(PdfJob {
                    request,
                    width,
                    height,
                });
            }
            self.events.push_back(PdfEvent::PageFailed {
                request,
                failure: PdfFailure::Damaged,
            });
        }
    }

    /// The page being drawn, if any.
    #[must_use]
    pub fn in_progress(&self) -> Option<PdfPageRequest> {
        self.in_progress
    }

    /// Whether there is something to wait for: an opening, a page or an event
    /// not yet read.
    #[must_use]
    pub fn is_working(&self) -> bool {
        let opening = self
            .document
            .as_ref()
            .is_some_and(|document| document.pages.is_none());
        opening || self.in_progress.is_some() || !self.queue.is_empty() || !self.events.is_empty()
    }

    /// Ends the page in progress with its file or a failure. Returns `false`,
    /// and changes nothing, when `doc` has no page in progress.
    pub fn deliver_page(&mut self, doc: u64, page: Result<PathBuf, PdfFailure>) -> bool {
        let Some(request) = self.in_progress.take_if(|request| request.doc.get() == doc) else {
            return false;
        };
        self.events.push_back(match page {
            Ok(path) => PdfEvent::PageReady { request, path },
            Err(failure) => PdfEvent::PageFailed { request, failure },
        });
        true
    }

    /// Closes `doc`, open or opening, and drops its pages and events. Returns
    /// `false`, and changes nothing, when it is not the current document.
    pub fn close(&mut self, doc: PdfId) -> bool {
        if !self.is_current(doc.get()) {
            return false;
        }
        self.document = None;
        self.queue.clear();
        self.in_progress = None;
        // The end of an earlier opening may still wait to be read.
        self.events.retain(|event| event.doc() != doc);
        true
    }

    /// Pops the oldest event.
    pub fn poll(&mut self) -> Option<PdfEvent> {
        self.events.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::PathBuf;

    use super::*;

    const A4: PdfPageSize = PdfPageSize {
        width: 595.0,
        height: 842.0,
    };
    const NO_SIZE: PdfPageSize = PdfPageSize {
        width: 0.0,
        height: 0.0,
    };

    fn info(pages: &[PdfPageSize]) -> PdfInfo {
        PdfInfo {
            name: "Lista.pdf".to_owned(),
            pages: pages.to_vec(),
        }
    }

    fn begin(requests: &mut PdfRequests) -> PdfId {
        requests
            .begin_open()
            .unwrap_or_else(|err| panic!("the opening was refused: {err}"))
    }

    /// A document that is open, with its `Opened` event already read.
    fn opened(pages: &[PdfPageSize]) -> (PdfRequests, PdfId) {
        let mut requests = PdfRequests::new();
        let doc = open_in(&mut requests, pages);
        (requests, doc)
    }

    fn open_in(requests: &mut PdfRequests, pages: &[PdfPageSize]) -> PdfId {
        let doc = begin(requests);
        assert!(requests.deliver_open(doc.get(), PdfOpen::Done(info(pages))));
        assert_eq!(
            requests.poll(),
            Some(PdfEvent::Opened {
                doc,
                info: info(pages),
            })
        );
        doc
    }

    fn large(doc: PdfId, page: usize) -> PdfPageRequest {
        PdfPageRequest {
            doc,
            page,
            scale: PdfScale::Page,
        }
    }

    fn preview(doc: PdfId, page: usize) -> PdfPageRequest {
        PdfPageRequest {
            doc,
            page,
            scale: PdfScale::Preview,
        }
    }

    fn file_of(request: PdfPageRequest) -> PathBuf {
        PathBuf::from(request.file_name())
    }

    /// Ends the page in progress well and reads its event.
    fn finish_page(requests: &mut PdfRequests, request: PdfPageRequest) {
        assert_eq!(requests.in_progress(), Some(request));
        assert!(requests.deliver_page(request.doc.get(), Ok(file_of(request))));
        assert_eq!(requests.in_progress(), None);
        assert_eq!(
            requests.poll(),
            Some(PdfEvent::PageReady {
                request,
                path: file_of(request),
            })
        );
    }

    /// T253 AC-1: an opening ends with the name and the size of each page.
    #[test]
    fn open_result_has_name_and_pages() {
        // Act and Assert: the text of the opening.
        assert_eq!(
            PdfInfo::parse("Lista 3.pdf\n595 842\n842 595"),
            Some(PdfInfo {
                name: "Lista 3.pdf".to_owned(),
                pages: vec![
                    A4,
                    PdfPageSize {
                        width: 842.0,
                        height: 595.0,
                    },
                ],
            })
        );
        for (first_line, name) in [
            (
                "Lista de exercícios nº 3.pdf",
                "Lista de exercícios nº 3.pdf",
            ),
            ("", "document.pdf"),
        ] {
            assert_eq!(
                PdfInfo::parse(&format!("{first_line}\n595 842")),
                Some(PdfInfo {
                    name: name.to_owned(),
                    pages: vec![A4],
                }),
                "{first_line:?}"
            );
        }
        for bad in [
            "0 0", "-595 842", "595 -842", "0 842", "595", "wide 842", "NaN 842", "595 inf",
        ] {
            assert_eq!(
                PdfInfo::parse(&format!("Lista.pdf\n{bad}\n595 842")),
                Some(info(&[NO_SIZE, A4])),
                "{bad:?}"
            );
        }
        for no_pages in ["", "Lista.pdf", "Lista.pdf\n"] {
            assert_eq!(PdfInfo::parse(no_pages), None, "{no_pages:?}");
        }

        // Act: an opening that ends.
        let mut requests = PdfRequests::new();
        assert_eq!(requests.poll(), None);
        assert!(!requests.is_working());
        let doc = begin(&mut requests);
        assert!(requests.is_opening(doc.get()));
        assert!(requests.is_working());
        assert_eq!(requests.poll(), None);
        assert!(requests.deliver_open(doc.get(), PdfOpen::from_code(0, "Lista.pdf\n595 842")));

        // Assert: one event, with the same id.
        assert!(!requests.is_opening(doc.get()));
        assert!(requests.is_working());
        assert_eq!(
            requests.poll(),
            Some(PdfEvent::Opened {
                doc,
                info: info(&[A4]),
            })
        );
        assert_eq!(requests.poll(), None);
        assert!(!requests.is_working());
    }

    /// T253 AC-1: only one document is open, and ids never repeat.
    #[test]
    fn one_document_at_a_time() {
        // Arrange
        let mut requests = PdfRequests::new();
        let mut ids = HashSet::new();

        // Act and Assert: busy while opening and while open.
        let first = begin(&mut requests);
        assert!(first.get() >= 1);
        assert!(ids.insert(first));
        assert_eq!(requests.begin_open(), Err(PdfError::Busy));
        assert!(requests.is_opening(first.get()));

        // An id nobody waits for delivers nothing.
        let unknown = first.get() + 1_000_000;
        assert!(!requests.is_opening(unknown));
        assert!(!requests.deliver_open(unknown, PdfOpen::Cancelled));
        assert_eq!(requests.poll(), None);
        assert!(requests.is_opening(first.get()));

        assert!(requests.deliver_open(first.get(), PdfOpen::Done(info(&[A4]))));
        assert_eq!(requests.begin_open(), Err(PdfError::Busy));
        assert!(requests.poll().is_some());
        assert_eq!(requests.begin_open(), Err(PdfError::Busy));

        // A document that is open does not open again.
        assert!(!requests.deliver_open(first.get(), PdfOpen::Cancelled));
        assert_eq!(requests.poll(), None);

        // Closed: the next one starts.
        assert!(requests.close(first));
        let second = begin(&mut requests);
        assert!(ids.insert(second));

        // Aborted: no event, and the next one starts.
        requests.abort(second);
        assert!(!requests.is_opening(second.get()));
        assert_eq!(requests.poll(), None);

        // Cancelled and failed: the event stays, the next one starts.
        let third = begin(&mut requests);
        assert!(ids.insert(third));
        assert!(requests.deliver_open(third.get(), PdfOpen::Cancelled));
        let fourth = begin(&mut requests);
        assert!(ids.insert(fourth));
        assert!(requests.deliver_open(fourth.get(), PdfOpen::Failed(PdfFailure::Damaged)));
        let fifth = begin(&mut requests);
        assert!(ids.insert(fifth));
        assert_eq!(
            requests.poll(),
            Some(PdfEvent::OpenCancelled { doc: third })
        );
        assert_eq!(
            requests.poll(),
            Some(PdfEvent::OpenFailed {
                doc: fourth,
                failure: PdfFailure::Damaged,
            })
        );
        assert_eq!(requests.poll(), None);

        // Another value has ids of its own.
        assert!(ids.insert(begin(&mut PdfRequests::new())));
    }

    /// T253 AC-2: one page is drawn at a time, the large ones first.
    #[test]
    fn pages_are_drawn_one_at_a_time() {
        // Arrange: nothing can be asked before the opening ends.
        let mut requests = PdfRequests::new();
        let doc = begin(&mut requests);
        assert_eq!(
            requests.request_page(preview(doc, 0)),
            Err(PdfError::Closed)
        );
        assert!(requests.deliver_open(doc.get(), PdfOpen::Done(info(&[A4; 3]))));
        assert!(requests.poll().is_some());
        assert_eq!(requests.next_page(), None);

        // Act: the previews are asked first, and some requests repeat.
        for request in [
            preview(doc, 0),
            preview(doc, 1),
            preview(doc, 0),
            large(doc, 2),
            large(doc, 0),
            large(doc, 2),
        ] {
            assert_eq!(requests.request_page(request), Ok(()), "{request:?}");
        }
        assert_eq!(
            requests.request_page(large(doc, 3)),
            Err(PdfError::NoSuchPage)
        );
        assert!(requests.is_working());

        // Assert: the job has the pixels of its scale.
        assert_eq!(
            requests.next_page(),
            Some(PdfJob {
                request: large(doc, 2),
                width: 1653,
                height: 2339,
            })
        );
        assert_eq!(requests.next_page(), None);

        // The page in progress is not asked again.
        assert_eq!(requests.request_page(large(doc, 2)), Ok(()));
        assert_eq!(requests.next_page(), None);
        assert!(!requests.deliver_page(doc.get() + 1_000_000, Ok(PathBuf::new())));
        finish_page(&mut requests, large(doc, 2));

        // The others follow, each once.
        for request in [large(doc, 0), preview(doc, 0), preview(doc, 1)] {
            assert_eq!(requests.next_page().map(|job| job.request), Some(request));
            assert_eq!(requests.next_page(), None);
            finish_page(&mut requests, request);
        }
        assert_eq!(requests.next_page(), None);
        assert!(!requests.is_working());

        // With no page in progress a result is ignored.
        assert!(!requests.deliver_page(doc.get(), Ok(PathBuf::new())));
        assert_eq!(requests.poll(), None);

        // A page that is done can be asked for again.
        assert_eq!(requests.request_page(preview(doc, 0)), Ok(()));
        assert_eq!(
            requests.next_page(),
            Some(PdfJob {
                request: preview(doc, 0),
                width: 240,
                height: 340,
            })
        );
    }

    /// T253 AC-3: 200 dpi or 240 px wide, and never over the limit.
    #[test]
    fn page_size_respects_the_limit() {
        let size = |width, height| PdfPageSize { width, height };

        // Act and Assert
        assert_eq!(PREVIEW_WIDTH, 240);
        assert_eq!(MAX_PAGE_SIDE, 4096);
        for (points, pixels) in [
            (A4, (1653, 2339)),
            (size(612.0, 792.0), (1700, 2200)),
            (size(3000.0, 1500.0), (4096, 2048)),
            (size(1500.0, 3000.0), (2048, 4096)),
        ] {
            assert_eq!(points.pixels(PdfScale::Page), Some(pixels), "{points:?}");
        }
        assert_eq!(A4.pixels(PdfScale::Preview), Some((240, 340)));

        for strip in [size(1.0, 100_000.0), size(100_000.0, 1.0)] {
            for scale in [PdfScale::Preview, PdfScale::Page] {
                let Some((width, height)) = strip.pixels(scale) else {
                    panic!("{strip:?} has no pixels as {scale:?}");
                };
                for side in [width, height] {
                    assert!(
                        (1..=MAX_PAGE_SIDE).contains(&side),
                        "{strip:?} as {scale:?}: {width} × {height}"
                    );
                }
            }
        }
        for scale in [PdfScale::Preview, PdfScale::Page] {
            assert_eq!(NO_SIZE.pixels(scale), None, "{scale:?}");
        }
    }

    /// T253 AC-4: closing drops the queue, the events and the late page.
    #[test]
    fn close_drops_pending_pages() {
        // Arrange: an event not read, a page in progress and one that waits.
        let (mut requests, doc) = opened(&[A4; 3]);
        for page in 0..3 {
            assert_eq!(requests.request_page(large(doc, page)), Ok(()));
        }
        assert!(requests.next_page().is_some());
        assert!(requests.deliver_page(doc.get(), Ok(file_of(large(doc, 0)))));
        assert!(requests.next_page().is_some());

        // Act
        assert!(requests.close(doc));

        // Assert
        assert_eq!(requests.next_page(), None);
        assert_eq!(requests.in_progress(), None);
        assert_eq!(requests.poll(), None);
        assert!(!requests.is_working());
        assert_eq!(requests.request_page(large(doc, 0)), Err(PdfError::Closed));
        assert!(!requests.close(doc));

        // The page that was in progress arrives while a newer document waits
        // for a page of its own.
        let newer = open_in(&mut requests, &[A4]);
        assert_eq!(requests.request_page(large(newer, 0)), Ok(()));
        assert!(requests.next_page().is_some());
        assert!(!requests.deliver_page(doc.get(), Ok(file_of(large(doc, 1)))));
        assert!(!requests.close(doc));
        assert_eq!(requests.poll(), None);
        finish_page(&mut requests, large(newer, 0));

        // Closing during the opening: its answer is ignored.
        assert!(requests.close(newer));
        let opening = begin(&mut requests);
        assert!(requests.close(opening));
        assert!(!requests.deliver_open(opening.get(), PdfOpen::Done(info(&[A4]))));
        assert_eq!(requests.poll(), None);
    }

    /// T253 AC-5: every failure and every refusal can be shown.
    #[test]
    fn failures_have_a_reason() {
        // Act and Assert: the codes of `PdfBridge.java`.
        assert_eq!(
            PdfFailure::from_code(2, "disk full"),
            PdfFailure::Other("disk full".to_owned())
        );
        assert_eq!(PdfFailure::from_code(3, ""), PdfFailure::Password);
        assert_eq!(PdfFailure::from_code(4, "xref"), PdfFailure::Damaged);
        for unknown in [-1, 99] {
            assert_eq!(
                PdfFailure::from_code(unknown, "odd"),
                PdfFailure::Other("odd".to_owned()),
                "{unknown}"
            );
        }

        let texts: HashSet<String> = [
            PdfFailure::Password,
            PdfFailure::Damaged,
            PdfFailure::from_code(2, "disk full"),
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(texts.len(), 3, "{texts:?}");
        for silent in [
            PdfFailure::from_code(2, ""),
            PdfFailure::from_code(2, " \n"),
            PdfFailure::Other(String::new()),
        ] {
            assert!(!silent.to_string().trim().is_empty(), "{silent:?}");
        }
        for error in [
            PdfError::Unsupported,
            PdfError::Busy,
            PdfError::Closed,
            PdfError::NoSuchPage,
            PdfError::Write("disk full".to_owned()),
            PdfError::Launch,
        ] {
            assert!(!error.to_string().trim().is_empty(), "{error:?}");
        }

        // Act and Assert: the end of an opening.
        assert_eq!(
            PdfOpen::from_code(0, "Lista.pdf\n595 842"),
            PdfOpen::Done(info(&[A4]))
        );
        assert_eq!(PdfOpen::from_code(1, ""), PdfOpen::Cancelled);
        assert_eq!(
            PdfOpen::from_code(3, ""),
            PdfOpen::Failed(PdfFailure::Password)
        );
        assert_eq!(
            PdfOpen::from_code(0, "Lista.pdf"),
            PdfOpen::Failed(PdfFailure::Damaged)
        );
        let mut requests = PdfRequests::new();
        let doc = begin(&mut requests);
        assert!(requests.deliver_open(
            doc.get(),
            PdfOpen::Done(PdfInfo {
                name: "Lista.pdf".to_owned(),
                pages: Vec::new(),
            })
        ));
        assert_eq!(
            requests.poll(),
            Some(PdfEvent::OpenFailed {
                doc,
                failure: PdfFailure::Damaged,
            })
        );
        assert!(requests.begin_open().is_ok());
    }

    /// T253 AC-5: a page that cannot be drawn fails alone.
    #[test]
    fn a_failed_page_leaves_the_others() {
        // Arrange: the second page has no size.
        let (mut requests, doc) = opened(&[A4, NO_SIZE, A4]);
        for page in [0, 2] {
            assert_eq!(requests.request_page(large(doc, page)), Ok(()));
        }

        // Act
        assert!(requests.next_page().is_some());
        assert!(requests.deliver_page(doc.get(), Err(PdfFailure::Damaged)));

        // Assert
        assert_eq!(
            requests.poll(),
            Some(PdfEvent::PageFailed {
                request: large(doc, 0),
                failure: PdfFailure::Damaged,
            })
        );
        assert_eq!(
            requests.next_page().map(|job| job.request),
            Some(large(doc, 2))
        );
        finish_page(&mut requests, large(doc, 2));

        // A page with no size gives no job.
        assert_eq!(requests.request_page(large(doc, 1)), Ok(()));
        assert!(requests.is_working());
        assert_eq!(requests.next_page(), None);
        assert_eq!(
            requests.poll(),
            Some(PdfEvent::PageFailed {
                request: large(doc, 1),
                failure: PdfFailure::Damaged,
            })
        );
        assert_eq!(requests.poll(), None);
        assert!(!requests.is_working());
    }
}
