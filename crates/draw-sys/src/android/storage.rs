//! Android app-private storage paths and Storage Access Framework (SAF)
//! request/result hooks (T229, ADR-T229-1).

use std::collections::VecDeque;
use std::fmt;
use std::path::{Path, PathBuf};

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
}
