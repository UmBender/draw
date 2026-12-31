//! Android app-private storage paths and Storage Access Framework (SAF)
//! request/result hooks (T229, ADR-T229-1).

use std::collections::VecDeque;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Why Android storage path resolution or SAF URI validation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    /// Neither external nor internal app-private files directory was provided.
    NoDataDirectory,
    /// A Storage Access Framework URI was malformed or did not use `content://`.
    InvalidSafUri(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDataDirectory => f.write_str("no Android app-private data directory available"),
            Self::InvalidSafUri(uri) => write!(f, "invalid SAF content URI: {uri:?}"),
        }
    }
}

impl std::error::Error for StorageError {}

/// Resolved app-private storage directories on Android.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidPaths {
    root: PathBuf,
    uses_external: bool,
}

impl AndroidPaths {
    /// Resolves app-private storage directories, preferring `external`
    /// (`ANativeActivity::externalDataPath`) and falling back to `internal`
    /// (`ANativeActivity::internalDataPath`).
    ///
    /// # Errors
    /// Returns [`StorageError::NoDataDirectory`] if both paths are missing or
    /// empty.
    pub fn from_activity_dirs(
        external: Option<&Path>,
        internal: Option<&Path>,
    ) -> Result<Self, StorageError> {
        fn non_empty(path: Option<&Path>) -> Option<&Path> {
            path.filter(|p| !p.as_os_str().is_empty())
        }
        if let Some(ext) = non_empty(external) {
            Ok(Self {
                root: ext.to_path_buf(),
                uses_external: true,
            })
        } else if let Some(int) = non_empty(internal) {
            Ok(Self {
                root: int.to_path_buf(),
                uses_external: false,
            })
        } else {
            Err(StorageError::NoDataDirectory)
        }
    }

    /// Whether the resolved root uses app-private external storage.
    #[must_use]
    pub fn uses_external_storage(&self) -> bool {
        self.uses_external
    }

    /// Root app-private files directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Directory for saved `.draw` documents (`<root>/documents`).
    #[must_use]
    pub fn documents_dir(&self) -> PathBuf {
        self.root.join("documents")
    }

    /// Directory for autosave snapshots (`<root>/autosave`).
    #[must_use]
    pub fn autosave_dir(&self) -> PathBuf {
        self.root.join("autosave")
    }

    /// Directory for transient caches (`<root>/cache`).
    #[must_use]
    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    /// Directory for the file on its way out of the app
    /// (`<root>/cache/outbox`, ADR-T242-1).
    #[must_use]
    pub fn outbox_dir(&self) -> PathBuf {
        self.cache_dir().join("outbox")
    }

    /// Directory with one folder for each open PDF (`<root>/cache/pdf`,
    /// ADR-T253-1).
    #[must_use]
    pub fn pdf_dir(&self) -> PathBuf {
        self.cache_dir().join("pdf")
    }

    /// Directory with one folder for the running image request
    /// (`<root>/cache/images`, ADR-T258-1).
    #[must_use]
    pub fn images_dir(&self) -> PathBuf {
        self.cache_dir().join("images")
    }

    /// Directory for the copies of files that other apps give to draw
    /// (`<root>/cache/incoming`, ADR-T264-1).
    #[must_use]
    pub fn incoming_dir(&self) -> PathBuf {
        self.cache_dir().join("incoming")
    }
}

/// MIME types requested through Android's Storage Access Framework (SAF).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SafMimeType {
    /// Native `.draw` document (`application/octet-stream`).
    DrawDocument,
    /// Exported PNG image (`image/png`).
    PngImage,
    /// Exported SVG image (`image/svg+xml`).
    SvgImage,
    /// PDF document (`application/pdf`).
    PdfDocument,
}

impl SafMimeType {
    /// Standard MIME type string passed to SAF intents.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DrawDocument => "application/octet-stream",
            Self::PngImage => "image/png",
            Self::SvgImage => "image/svg+xml",
            Self::PdfDocument => "application/pdf",
        }
    }
}

/// A validated Android Storage Access Framework `content://` document URI.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SafDocumentUri(String);

impl SafDocumentUri {
    /// Validates and wraps a `content://` URI string.
    ///
    /// # Errors
    /// Returns [`StorageError::InvalidSafUri`] if the URI does not start with
    /// `content://`, has an empty authority/path, or contains whitespace or
    /// control characters.
    pub fn parse(raw: &str) -> Result<Self, StorageError> {
        let Some(rest) = raw.strip_prefix("content://") else {
            return Err(StorageError::InvalidSafUri(raw.to_owned()));
        };
        if rest.is_empty()
            || rest.starts_with('/')
            || raw.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(StorageError::InvalidSafUri(raw.to_owned()));
        }
        Ok(Self(raw.to_owned()))
    }

    /// Returns the validated URI string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// SAF picker action requested by the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SafAction {
    /// Open an existing document (`ACTION_OPEN_DOCUMENT`).
    OpenDocument {
        /// Requested MIME type filter.
        mime_type: SafMimeType,
    },
    /// Create a new document (`ACTION_CREATE_DOCUMENT`).
    CreateDocument {
        /// Suggested file name shown in the picker.
        suggested_name: String,
        /// Requested MIME type.
        mime_type: SafMimeType,
    },
}

/// One queued SAF request with its monotonic identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafRequest {
    /// Monotonic request identifier (`>= 1`).
    pub id: u64,
    /// Requested SAF action.
    pub action: SafAction,
}

/// Outcome delivered back to the shell for a [`SafRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SafResult {
    /// The user selected or created a document URI.
    Selected {
        /// Identifier of the matching [`SafRequest`].
        request_id: u64,
        /// Validated `content://` document URI.
        uri: SafDocumentUri,
    },
    /// The user dismissed the picker without selecting a document.
    Cancelled {
        /// Identifier of the matching [`SafRequest`].
        request_id: u64,
    },
    /// The platform failed to launch or complete the picker.
    Error {
        /// Identifier of the matching [`SafRequest`].
        request_id: u64,
        /// Human-readable error message.
        message: String,
    },
}

/// Non-blocking FIFO queue bridging shell SAF requests and activity results.
#[derive(Debug, Clone, Default)]
pub struct SafQueue {
    next_id: u64,
    requests: VecDeque<SafRequest>,
    results: VecDeque<SafResult>,
}

impl SafQueue {
    /// Creates an empty SAF queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id = self.next_id.saturating_add(1).max(1);
        self.next_id
    }

    /// Enqueues an `ACTION_OPEN_DOCUMENT` request and returns its request id.
    pub fn request_open(&mut self, mime_type: SafMimeType) -> u64 {
        let id = self.alloc_id();
        self.requests.push_back(SafRequest {
            id,
            action: SafAction::OpenDocument { mime_type },
        });
        id
    }

    /// Enqueues an `ACTION_CREATE_DOCUMENT` request and returns its request id.
    pub fn request_create(
        &mut self,
        suggested_name: impl Into<String>,
        mime_type: SafMimeType,
    ) -> u64 {
        let id = self.alloc_id();
        self.requests.push_back(SafRequest {
            id,
            action: SafAction::CreateDocument {
                suggested_name: suggested_name.into(),
                mime_type,
            },
        });
        id
    }

    /// Number of pending requests waiting to be dispatched to Android.
    #[must_use]
    pub fn pending_requests(&self) -> usize {
        self.requests.len()
    }

    /// Pops the oldest pending SAF request for the activity layer to dispatch.
    pub fn pop_request(&mut self) -> Option<SafRequest> {
        self.requests.pop_front()
    }

    /// Delivers a completed SAF result from the activity layer.
    pub fn deliver_result(&mut self, result: SafResult) {
        self.results.push_back(result);
    }

    /// Polls the oldest delivered SAF result for the shell to handle.
    pub fn poll_result(&mut self) -> Option<SafResult> {
        self.results.pop_front()
    }
}

/// Where a file leaves the app to (ADR-T242-1). The numbers are the ones
/// `FileBridge.java` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum FileTarget {
    /// The gallery (`Pictures/draw`) on Android 10 and later; before that,
    /// the folder picker.
    Gallery = 0,
    /// A folder the person chooses in the system picker.
    Folder = 1,
    /// The share screen.
    Share = 2,
    /// The clipboard, as the address of a PNG (T261).
    Clipboard = 3,
}

/// A file the shell wants to hand out of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRequest {
    /// Where the file goes.
    pub target: FileTarget,
    /// Suggested file name; the platform cleans it with [`clean_file_name`].
    pub name: String,
    /// Type of the file.
    pub mime_type: SafMimeType,
    /// Contents of the file.
    pub bytes: Vec<u8>,
}

/// Identifies one accepted [`FileRequest`], unique in the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileRequestId(u64);

impl FileRequestId {
    /// The number sent over JNI, always `>= 1`.
    #[must_use]
    pub fn get(self) -> u64 {
        self.0
    }
}

/// How a [`FileRequest`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOutcome {
    /// The file is where it should be, or the share screen is open.
    Done {
        /// Name of the place, empty when there is none to name.
        place: String,
    },
    /// The person closed the picker.
    Cancelled,
    /// The file did not leave the app.
    Failed {
        /// Human-readable reason, never empty.
        reason: String,
    },
}

impl FileOutcome {
    /// Reads the outcome `code` and its `text` as `FileBridge.java` reports
    /// them: 0 done, 1 cancelled, anything else failed.
    #[must_use]
    pub fn from_code(code: i32, text: String) -> Self {
        match code {
            0 => Self::Done { place: text },
            1 => Self::Cancelled,
            _ if text.trim().is_empty() => Self::Failed {
                reason: "Android gave no reason".to_owned(),
            },
            _ => Self::Failed { reason: text },
        }
    }
}

/// The outcome of the request `id`, for the shell to handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileResult {
    /// The request that ended.
    pub id: FileRequestId,
    /// How it ended.
    pub outcome: FileOutcome,
}

/// Why a [`FileRequest`] did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRequestError {
    /// The platform has no way to hand files out.
    Unsupported,
    /// Another request is still running.
    Busy,
    /// The gallery and the clipboard take only PNG images.
    GalleryNeedsPng,
    /// The file could not be written to the app cache, and why.
    Write(String),
    /// Android did not accept the request.
    Launch,
}

impl fmt::Display for FileRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("files cannot leave the app on this system"),
            Self::Busy => f.write_str("another file is still being saved or shared"),
            Self::GalleryNeedsPng => {
                f.write_str("the gallery and the clipboard take only PNG images")
            }
            Self::Write(reason) => write!(f, "could not write the file: {reason}"),
            Self::Launch => f.write_str("Android did not accept the file"),
        }
    }
}

impl std::error::Error for FileRequestError {}

/// The next [`FileRequestId`]. One counter for the process, so a late result
/// of an earlier activity never matches a new request.
static NEXT_FILE_REQUEST: AtomicU64 = AtomicU64::new(1);

/// The one running [`FileRequest`] and the results not yet read
/// (ADR-T242-1).
#[derive(Debug, Default)]
pub struct FileRequests {
    pending: Option<FileRequestId>,
    results: VecDeque<FileResult>,
}

impl FileRequests {
    /// Creates a value with no request and no results.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a request and returns its id.
    ///
    /// # Errors
    /// [`FileRequestError::GalleryNeedsPng`] for another type in the gallery
    /// or the clipboard, which is checked first, and
    /// [`FileRequestError::Busy`] while another request runs.
    pub fn begin(
        &mut self,
        target: FileTarget,
        mime_type: SafMimeType,
    ) -> Result<FileRequestId, FileRequestError> {
        let png_only = matches!(target, FileTarget::Gallery | FileTarget::Clipboard);
        if png_only && mime_type != SafMimeType::PngImage {
            return Err(FileRequestError::GalleryNeedsPng);
        }
        if self.pending.is_some() {
            return Err(FileRequestError::Busy);
        }
        let id = FileRequestId(NEXT_FILE_REQUEST.fetch_add(1, Ordering::Relaxed));
        self.pending = Some(id);
        Ok(id)
    }

    /// The running request, if any.
    #[must_use]
    pub fn pending(&self) -> Option<FileRequestId> {
        self.pending
    }

    /// Forgets the running request `id`, which gives no result.
    pub fn abort(&mut self, id: FileRequestId) {
        if self.pending == Some(id) {
            self.pending = None;
        }
    }

    /// Ends the running request `id` with `outcome`. Returns `false`, and
    /// changes nothing, when that request is not running.
    pub fn deliver(&mut self, id: u64, outcome: FileOutcome) -> bool {
        let Some(id) = self.pending.take_if(|pending| pending.get() == id) else {
            return false;
        };
        self.results.push_back(FileResult { id, outcome });
        true
    }

    /// Pops the oldest result.
    pub fn poll(&mut self) -> Option<FileResult> {
        self.results.pop_front()
    }
}

/// Turns `raw` into one plain file name: no separators or control characters,
/// no spaces or dots at the ends, never empty, and at most 120 bytes with a
/// short extension kept.
#[must_use]
pub fn clean_file_name(raw: &str) -> String {
    let plain: String = raw
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            ch if ch.is_control() => '_',
            ch => ch,
        })
        .collect();
    let name = plain.trim_matches(is_name_edge);
    if name.is_empty() {
        return "draw".to_owned();
    }
    if name.len() <= MAX_FILE_NAME {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, extension)) if extension.len() <= MAX_EXTENSION => {
            let stem = cut_name(stem, MAX_FILE_NAME - extension.len() - 1);
            format!("{stem}.{extension}")
        }
        _ => cut_name(name, MAX_FILE_NAME).to_owned(),
    }
}

/// Longest file name in bytes.
const MAX_FILE_NAME: usize = 120;
/// Longest part after the last dot, in bytes, that a cut keeps.
const MAX_EXTENSION: usize = 10;

/// Whether a file name may not start or end with `ch`.
fn is_name_edge(ch: char) -> bool {
    ch == '.' || ch.is_whitespace()
}

/// The longest start of `name` in at most `max` bytes that splits no
/// character and ends well.
fn cut_name(name: &str, max: usize) -> &str {
    let end = (0..=max.min(name.len()))
        .rev()
        .find(|&at| name.is_char_boundary(at))
        .unwrap_or(0);
    name[..end].trim_end_matches(is_name_edge)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn storage_paths_prefer_external_files_and_fallback_to_internal() {
        // Arrange
        let external = Path::new("/storage/emulated/0/Android/data/io.github.umbender.draw/files");
        let internal = Path::new("/data/user/0/io.github.umbender.draw/files");

        // Act
        let both = AndroidPaths::from_activity_dirs(Some(external), Some(internal))
            .unwrap_or_else(|err| panic!("expected external paths: {err:?}"));
        let fallback = AndroidPaths::from_activity_dirs(None, Some(internal))
            .unwrap_or_else(|err| panic!("expected internal fallback: {err:?}"));

        // Assert
        assert!(both.uses_external_storage());
        assert_eq!(both.root(), external);
        assert_eq!(both.documents_dir(), external.join("documents"));
        assert_eq!(both.autosave_dir(), external.join("autosave"));
        assert_eq!(both.cache_dir(), external.join("cache"));

        assert!(!fallback.uses_external_storage());
        assert_eq!(fallback.root(), internal);
        assert_eq!(fallback.documents_dir(), internal.join("documents"));
        assert_eq!(fallback.autosave_dir(), internal.join("autosave"));
        assert_eq!(fallback.cache_dir(), internal.join("cache"));
    }

    #[test]
    fn storage_paths_reject_empty_directories() {
        // Arrange
        let empty = Path::new("");

        // Act
        let none = AndroidPaths::from_activity_dirs(None, None);
        let empties = AndroidPaths::from_activity_dirs(Some(empty), Some(empty));

        // Assert
        assert_eq!(none, Err(StorageError::NoDataDirectory));
        assert_eq!(empties, Err(StorageError::NoDataDirectory));
    }

    #[test]
    fn storage_saf_queue_enqueues_open_and_create_and_delivers_results() {
        // Arrange
        let mut queue = SafQueue::new();
        let uri = SafDocumentUri::parse(
            "content://com.android.externalstorage.documents/document/primary%3ADraw%2Fnotes.draw",
        )
        .unwrap_or_else(|err| panic!("valid content URI failed: {err:?}"));

        // Act
        let open_id = queue.request_open(SafMimeType::DrawDocument);
        let create_id = queue.request_create("sketch.draw", SafMimeType::DrawDocument);
        assert_eq!(queue.pending_requests(), 2);

        let first = queue.pop_request();
        let second = queue.pop_request();
        let empty = queue.pop_request();

        queue.deliver_result(SafResult::Selected {
            request_id: open_id,
            uri: uri.clone(),
        });
        queue.deliver_result(SafResult::Cancelled {
            request_id: create_id,
        });

        let res1 = queue.poll_result();
        let res2 = queue.poll_result();
        let res3 = queue.poll_result();

        // Assert
        assert!(open_id > 0);
        assert!(create_id > open_id);
        assert_eq!(
            first,
            Some(SafRequest {
                id: open_id,
                action: SafAction::OpenDocument {
                    mime_type: SafMimeType::DrawDocument,
                },
            })
        );
        assert_eq!(
            second,
            Some(SafRequest {
                id: create_id,
                action: SafAction::CreateDocument {
                    suggested_name: "sketch.draw".to_owned(),
                    mime_type: SafMimeType::DrawDocument,
                },
            })
        );
        assert_eq!(empty, None);

        assert_eq!(
            res1,
            Some(SafResult::Selected {
                request_id: open_id,
                uri,
            })
        );
        assert_eq!(
            res2,
            Some(SafResult::Cancelled {
                request_id: create_id,
            })
        );
        assert_eq!(res3, None);
    }

    #[test]
    fn storage_saf_uri_validates_content_scheme() {
        // Arrange / Act
        let valid = SafDocumentUri::parse("content://com.android.providers.downloads/document/42");
        let empty_authority = SafDocumentUri::parse("content://");
        let file_scheme = SafDocumentUri::parse("file:///sdcard/sketch.draw");
        let with_space = SafDocumentUri::parse("content://provider/doc with space");

        // Assert
        let Ok(parsed) = valid else {
            panic!("expected valid content:// URI");
        };
        assert_eq!(
            parsed.as_str(),
            "content://com.android.providers.downloads/document/42"
        );
        assert!(matches!(
            empty_authority,
            Err(StorageError::InvalidSafUri(_))
        ));
        assert!(matches!(file_scheme, Err(StorageError::InvalidSafUri(_))));
        assert!(matches!(with_space, Err(StorageError::InvalidSafUri(_))));
    }

    const TARGETS: [FileTarget; 3] = [FileTarget::Gallery, FileTarget::Folder, FileTarget::Share];

    /// Starts a PNG request, which every target takes.
    fn begin_png(requests: &mut FileRequests, target: FileTarget) -> FileRequestId {
        requests
            .begin(target, SafMimeType::PngImage)
            .unwrap_or_else(|err| panic!("{target:?} was refused: {err}"))
    }

    /// T242 AC-1: every result carries the id of its request, in order.
    #[test]
    fn file_request_results_match_their_ids() {
        // Arrange
        let mut requests = FileRequests::new();
        let mut other = FileRequests::new();
        assert_eq!(requests.poll(), None);
        assert_eq!(requests.pending(), None);

        // Act: the second request starts before the first result is read.
        let first = begin_png(&mut requests, FileTarget::Gallery);
        assert_eq!(requests.pending(), Some(first));
        assert_eq!(requests.poll(), None);
        let done = FileOutcome::Done {
            place: "Pictures/draw".to_owned(),
        };
        assert!(requests.deliver(first.get(), done.clone()));
        assert_eq!(requests.pending(), None);
        let second = begin_png(&mut requests, FileTarget::Folder);
        assert!(requests.deliver(second.get(), FileOutcome::Cancelled));
        let elsewhere = begin_png(&mut other, FileTarget::Share);

        // Assert
        assert!(first.get() >= 1);
        assert_ne!(first, second);
        assert_ne!(first, elsewhere);
        assert_ne!(second, elsewhere);
        assert_eq!(
            requests.poll(),
            Some(FileResult {
                id: first,
                outcome: done,
            })
        );
        assert_eq!(
            requests.poll(),
            Some(FileResult {
                id: second,
                outcome: FileOutcome::Cancelled,
            })
        );
        assert_eq!(requests.poll(), None);
        assert_eq!(other.poll(), None);
    }

    /// T242 AC-1: the codes of `FileBridge.java`; a failure always has a reason.
    #[test]
    fn file_outcome_from_code_maps_every_code() {
        // Act, Assert
        assert_eq!(
            FileOutcome::from_code(0, "graph.png".to_owned()),
            FileOutcome::Done {
                place: "graph.png".to_owned(),
            }
        );
        assert_eq!(
            FileOutcome::from_code(0, String::new()),
            FileOutcome::Done {
                place: String::new(),
            }
        );
        assert_eq!(
            FileOutcome::from_code(1, "ignored".to_owned()),
            FileOutcome::Cancelled
        );
        assert_eq!(
            FileOutcome::from_code(2, "disk full".to_owned()),
            FileOutcome::Failed {
                reason: "disk full".to_owned(),
            }
        );
        for (code, text) in [(2, ""), (3, ""), (3, "odd"), (-1, ""), (i32::MAX, "")] {
            let outcome = FileOutcome::from_code(code, text.to_owned());
            let FileOutcome::Failed { reason } = outcome else {
                panic!("code {code} gave {outcome:?}");
            };
            assert!(!reason.trim().is_empty(), "code {code} has no reason");
        }
    }

    /// T242 AC-2: the gallery holds images only; the type is checked first.
    #[test]
    fn gallery_requests_take_only_png() {
        // Arrange
        let others = [
            SafMimeType::DrawDocument,
            SafMimeType::SvgImage,
            SafMimeType::PdfDocument,
        ];

        for mime_type in others {
            // Act, Assert: refused, with nothing left pending.
            let mut requests = FileRequests::new();
            assert_eq!(
                requests.begin(FileTarget::Gallery, mime_type),
                Err(FileRequestError::GalleryNeedsPng)
            );
            assert_eq!(requests.pending(), None);

            // The wrong type is the reason even while another request runs.
            let pending = begin_png(&mut requests, FileTarget::Gallery);
            assert_eq!(
                requests.begin(FileTarget::Gallery, mime_type),
                Err(FileRequestError::GalleryNeedsPng)
            );
            assert_eq!(requests.pending(), Some(pending));

            // The other targets take every type.
            for target in [FileTarget::Folder, FileTarget::Share] {
                assert!(
                    FileRequests::new().begin(target, mime_type).is_ok(),
                    "{target:?} refused {mime_type:?}"
                );
            }
        }
    }

    /// T261 AC-3: *Copy image* hands out a PNG and nothing else.
    #[test]
    fn clipboard_takes_only_a_png() {
        for mime_type in [
            SafMimeType::DrawDocument,
            SafMimeType::SvgImage,
            SafMimeType::PdfDocument,
        ] {
            let mut requests = FileRequests::new();
            assert!(
                requests.begin(FileTarget::Clipboard, mime_type).is_err(),
                "{mime_type:?}"
            );
            assert_eq!(requests.pending(), None);
        }

        let mut requests = FileRequests::new();
        let id = begin_png(&mut requests, FileTarget::Clipboard);
        assert_eq!(requests.pending(), Some(id));
        assert_eq!(FileTarget::Clipboard as i32, 3);
    }

    /// T242 AC-3: whatever the drawing is called, the name is one plain name.
    #[test]
    fn clean_file_name_is_always_a_plain_name() {
        // Arrange
        let cases = [
            ("graph.png".to_owned(), "graph.png".to_owned()),
            ("Ação 1.png".to_owned(), "Ação 1.png".to_owned()),
            (
                "a/b\\c:d*e?f\"g<h>i|j.png".to_owned(),
                "a_b_c_d_e_f_g_h_i_j.png".to_owned(),
            ),
            (
                "tab\there\n\u{7f}.png".to_owned(),
                "tab_here__.png".to_owned(),
            ),
            ("../../etc/passwd".to_owned(), "_.._etc_passwd".to_owned()),
            (" . notes .draw. ".to_owned(), "notes .draw".to_owned()),
            (".png".to_owned(), "png".to_owned()),
            (String::new(), "draw".to_owned()),
            ("   ".to_owned(), "draw".to_owned()),
            (". ..".to_owned(), "draw".to_owned()),
            // 120 bytes at most, with a short extension kept.
            ("x".repeat(120), "x".repeat(120)),
            ("x".repeat(200), "x".repeat(120)),
            (
                format!("{}.draw", "x".repeat(200)),
                format!("{}.draw", "x".repeat(115)),
            ),
            (
                format!("{}.png", "é".repeat(100)),
                format!("{}.png", "é".repeat(58)),
            ),
            // The cut never splits a character.
            (
                format!("a{}.png", "é".repeat(100)),
                format!("a{}.png", "é".repeat(57)),
            ),
            // Too long to be an extension.
            (
                format!("{}.{}", "x".repeat(200), "y".repeat(30)),
                "x".repeat(120),
            ),
            // The cut leaves no space at the end.
            (
                format!("{} {}", "x".repeat(119), "y".repeat(50)),
                "x".repeat(119),
            ),
        ];

        for (raw, expected) in cases {
            // Act
            let name = clean_file_name(&raw);

            // Assert
            assert_eq!(name, expected, "from {raw:?}");
            assert!(name.len() <= 120, "{name:?} is too long");
            assert_eq!(clean_file_name(&name), name, "not stable for {raw:?}");
        }
    }

    /// T242 AC-5: one request at a time, and only its own result counts.
    #[test]
    fn unknown_and_repeated_requests_are_refused() {
        for first in TARGETS {
            // Arrange
            let mut requests = FileRequests::new();
            assert!(!requests.deliver(1, FileOutcome::Cancelled));
            let id = begin_png(&mut requests, first);

            // Act, Assert: a second request is refused for every target.
            for second in TARGETS {
                assert_eq!(
                    requests.begin(second, SafMimeType::PngImage),
                    Err(FileRequestError::Busy),
                    "{second:?} during {first:?}"
                );
            }

            // An unknown id changes nothing.
            for unknown in [0, id.get() + 1, u64::MAX] {
                assert!(!requests.deliver(unknown, FileOutcome::Cancelled));
            }
            assert_eq!(requests.pending(), Some(id));
            assert_eq!(requests.poll(), None);

            // The same id counts once.
            assert!(requests.deliver(id.get(), FileOutcome::Cancelled));
            assert!(!requests.deliver(id.get(), FileOutcome::Cancelled));
            assert!(requests.poll().is_some());
            assert_eq!(requests.poll(), None);

            // An aborted request gives no result and makes room for the next.
            let aborted = begin_png(&mut requests, first);
            requests.abort(id);
            assert_eq!(requests.pending(), Some(aborted));
            requests.abort(aborted);
            assert_eq!(requests.pending(), None);
            let next = begin_png(&mut requests, first);
            assert!(!requests.deliver(aborted.get(), FileOutcome::Cancelled));
            assert_eq!(requests.pending(), Some(next));
            assert_eq!(requests.poll(), None);
        }

        for error in [
            FileRequestError::Unsupported,
            FileRequestError::Busy,
            FileRequestError::GalleryNeedsPng,
            FileRequestError::Write(String::new()),
            FileRequestError::Launch,
        ] {
            assert!(!error.to_string().trim().is_empty(), "{error:?}");
        }
        assert!(
            FileRequestError::Write("disk full".to_owned())
                .to_string()
                .contains("disk full")
        );
    }
}
