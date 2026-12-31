//! Photos and image files, asked for one at a time (ADR-T258-1).

use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// The longest side of a picked image, in pixels.
pub const MAX_IMAGE_SIDE: u32 = 2560;

/// Where an image is asked from; the number goes over JNI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageSource {
    /// The photo picker.
    Photos = 0,
    /// An image file of the system file picker.
    File = 1,
    /// The camera app.
    Camera = 2,
    /// The image of the clipboard (T261).
    Clipboard = 3,
    /// A file of another app (T264); never asked of `pickImage`.
    Received = 4,
}

impl ImageSource {
    /// The number `ImageBridge.java` knows the source by.
    #[must_use]
    pub fn code(self) -> i32 {
        self as i32
    }
}

/// Identifies one accepted image request, unique in the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageRequestId(u64);

impl ImageRequestId {
    /// The number sent over JNI, always `>= 1`.
    #[must_use]
    pub fn get(self) -> u64 {
        self.0
    }
}

/// An image that was picked, ready to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedImage {
    /// The name of the source file, or "image".
    pub name: String,
    /// The PNG file.
    pub path: PathBuf,
}

/// Why a picked image did not arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageFailure {
    /// No app takes photos.
    NoCamera,
    /// The file is not an image that can be read.
    Damaged,
    /// The storage is full.
    NoSpace,
    /// Any other reason, as Android words it.
    Other(String),
}

impl ImageFailure {
    /// The failure of a code of `ImageBridge.java`: 3 is no camera, 4 damaged,
    /// 5 no space, any other keeps `text`.
    #[must_use]
    pub fn from_code(code: i32, text: &str) -> Self {
        match code {
            3 => Self::NoCamera,
            4 => Self::Damaged,
            5 => Self::NoSpace,
            _ => Self::Other(text.to_owned()),
        }
    }
}

impl fmt::Display for ImageFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoCamera => "there is no camera app",
            Self::Damaged => "the image is damaged",
            Self::NoSpace => "there is no space left",
            Self::Other(reason) if reason.trim().is_empty() => "Android gave no reason",
            Self::Other(reason) => reason,
        })
    }
}

/// How an image request ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageOutcome {
    /// The image is ready.
    Done(PickedImage),
    /// The user gave up.
    Cancelled,
    /// There is no image.
    Failed(ImageFailure),
}

impl ImageOutcome {
    /// The outcome of a code of `ImageBridge.java`: 0 is done, with `text` as
    /// the name (blank becomes "image") and `path` as the file; 1 is
    /// cancelled; any other failed.
    #[must_use]
    pub fn from_code(code: i32, text: &str, path: PathBuf) -> Self {
        match code {
            0 => {
                let name = if text.trim().is_empty() {
                    "image"
                } else {
                    text
                };
                Self::Done(PickedImage {
                    name: name.to_owned(),
                    path,
                })
            }
            1 => Self::Cancelled,
            _ => Self::Failed(ImageFailure::from_code(code, text)),
        }
    }
}

/// The end of one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageResult {
    /// The request.
    pub id: ImageRequestId,
    /// Where the image was asked from.
    pub source: ImageSource,
    /// How it ended.
    pub outcome: ImageOutcome,
}

/// Why a request did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageRequestError {
    /// The platform has no images to give.
    Unsupported,
    /// Another request runs.
    Busy,
    /// The folder of the request could not be made.
    Write(String),
    /// Android did not take the request.
    Launch,
}

impl fmt::Display for ImageRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("there are no images here"),
            Self::Busy => f.write_str("another image is on its way"),
            Self::Write(reason) => write!(f, "no folder for the image: {reason}"),
            Self::Launch => f.write_str("Android did not take the request"),
        }
    }
}

impl std::error::Error for ImageRequestError {}

/// The size a `width` × `height` image is brought to: at most
/// [`MAX_IMAGE_SIDE`] a side, each side rounded and at least 1, never larger
/// than the source. `None` for a side `<= 0`.
#[must_use]
pub fn target_size(width: i32, height: i32) -> Option<(u32, u32)> {
    let width = u32::try_from(width).ok().filter(|&side| side > 0)?;
    let height = u32::try_from(height).ok().filter(|&side| side > 0)?;
    let longest = width.max(height);
    if longest <= MAX_IMAGE_SIDE {
        return Some((width, height));
    }
    let scale = |side: u32| {
        let longest = u64::from(longest);
        let scaled = (u64::from(side) * u64::from(MAX_IMAGE_SIDE) + longest / 2) / longest;
        // At most `MAX_IMAGE_SIDE`, for no side is longer than `longest`.
        u32::try_from(scaled).unwrap_or(MAX_IMAGE_SIDE).max(1)
    };
    Some((scale(width), scale(height)))
}

/// Both sides in one number for Java, `width << 32 | height`; 0 for `None`.
#[must_use]
pub fn pack_size(size: Option<(u32, u32)>) -> i64 {
    size.map_or(0, |(width, height)| {
        (i64::from(width) << 32) | i64::from(height)
    })
}

/// The next [`ImageRequestId`]. One counter for the process, so a late result
/// of an earlier activity never matches a new request.
static NEXT_IMAGE_REQUEST: AtomicU64 = AtomicU64::new(1);

/// The one running image request and the results not yet read (ADR-T258-1).
#[derive(Debug, Default)]
pub struct ImageRequests {
    pending: Option<(ImageRequestId, ImageSource)>,
    newest: Option<ImageRequestId>,
    results: VecDeque<ImageResult>,
}

impl ImageRequests {
    /// Creates a value with no request and no results.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a request and returns its id.
    ///
    /// # Errors
    /// [`ImageRequestError::Busy`] while another request runs.
    pub fn begin(&mut self, source: ImageSource) -> Result<ImageRequestId, ImageRequestError> {
        if self.pending.is_some() {
            return Err(ImageRequestError::Busy);
        }
        let id = ImageRequestId(NEXT_IMAGE_REQUEST.fetch_add(1, Ordering::Relaxed));
        self.pending = Some((id, source));
        self.newest = Some(id);
        Ok(id)
    }

    /// The running request, if any.
    #[must_use]
    pub fn pending(&self) -> Option<ImageRequestId> {
        self.pending.map(|(id, _)| id)
    }

    /// The last request begun, running or ended.
    #[must_use]
    pub fn newest(&self) -> Option<ImageRequestId> {
        self.newest
    }

    /// Forgets the running request `id`, which gives no result.
    pub fn abort(&mut self, id: ImageRequestId) {
        if self.pending() == Some(id) {
            self.pending = None;
        }
    }

    /// Ends the running request `id` with `outcome`. Returns `false`, and
    /// changes nothing, when that request is not running.
    pub fn deliver(&mut self, id: u64, outcome: ImageOutcome) -> bool {
        let Some((id, source)) = self.pending.filter(|(running, _)| running.get() == id) else {
            return false;
        };
        self.pending = None;
        self.results.push_back(ImageResult {
            id,
            source,
            outcome,
        });
        true
    }

    /// Pops the oldest result.
    pub fn poll(&mut self) -> Option<ImageResult> {
        self.results.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const SOURCES: [ImageSource; 3] = [ImageSource::Photos, ImageSource::File, ImageSource::Camera];

    fn begin(requests: &mut ImageRequests, source: ImageSource) -> ImageRequestId {
        requests
            .begin(source)
            .unwrap_or_else(|err| panic!("{source:?} was refused: {err}"))
    }

    /// T258 AC-1: each source has its code, one request runs at a time and its
    /// result is read once.
    #[test]
    fn sources_map_to_requests() {
        // Arrange
        assert_eq!(SOURCES.map(ImageSource::code), [0, 1, 2]);
        let mut requests = ImageRequests::new();
        assert_eq!(requests.pending(), None);
        assert_eq!(requests.newest(), None);
        let mut seen = Vec::new();

        for source in SOURCES {
            // Act
            let id = begin(&mut requests, source);

            // Assert: it runs alone, and only its own result ends it.
            assert!(!seen.contains(&id), "{id:?} was used before");
            assert_eq!(requests.pending(), Some(id));
            assert_eq!(requests.newest(), Some(id));
            assert_eq!(requests.begin(source), Err(ImageRequestError::Busy));
            assert_eq!(requests.poll(), None);
            assert!(!requests.deliver(id.get() + 1, ImageOutcome::Cancelled));
            assert_eq!(requests.pending(), Some(id));

            let outcome = ImageOutcome::Done(PickedImage {
                name: "IMG_1.jpg".to_owned(),
                path: PathBuf::from("image.png"),
            });
            assert!(requests.deliver(id.get(), outcome.clone()));
            assert_eq!(requests.pending(), None);
            assert_eq!(requests.newest(), Some(id));
            assert!(!requests.deliver(id.get(), ImageOutcome::Cancelled));
            assert_eq!(
                requests.poll(),
                Some(ImageResult {
                    id,
                    source,
                    outcome,
                })
            );
            assert_eq!(requests.poll(), None);
            seen.push(id);
        }

        // A request that is given up has no result; an old id aborts nothing.
        let id = begin(&mut requests, ImageSource::Camera);
        requests.abort(seen[0]);
        assert_eq!(requests.pending(), Some(id));
        requests.abort(id);
        assert_eq!(requests.pending(), None);
        assert!(!requests.deliver(id.get(), ImageOutcome::Cancelled));
        assert_eq!(requests.poll(), None);
    }

    /// T258 AC-3: at most 2560 px a side, the proportions kept, never larger.
    #[test]
    fn target_size_is_limited() {
        assert_eq!(MAX_IMAGE_SIDE, 2560);
        for (source, target) in [
            // Small enough: as it is.
            ((1, 1), (1, 1)),
            ((640, 480), (640, 480)),
            ((2560, 2560), (2560, 2560)),
            // Scaled by the longest side, either way up.
            ((4000, 3000), (2560, 1920)),
            ((3000, 4000), (1920, 2560)),
            ((2561, 100), (2560, 100)),
            // 666.67 rounds up.
            ((3840, 1000), (2560, 667)),
            // No side goes to 0, and nothing overflows.
            ((8000, 1), (2560, 1)),
            ((i32::MAX, i32::MAX), (2560, 2560)),
            ((1, i32::MAX), (1, 2560)),
        ] {
            assert_eq!(target_size(source.0, source.1), Some(target), "{source:?}");
        }
        for (width, height) in [(0, 0), (0, 10), (10, 0), (-1, 10), (10, i32::MIN)] {
            assert_eq!(target_size(width, height), None, "{width}×{height}");
        }

        // Java takes both sides out of one number.
        assert_eq!(pack_size(None), 0);
        assert_eq!(pack_size(Some((2560, 1920))), (2560 << 32) + 1920);
        assert_eq!(pack_size(Some((1, 2560))), (1 << 32) + 2560);
    }

    /// T258 AC-6: the codes of `ImageBridge.java`, each with a reason to show.
    #[test]
    fn failures_have_a_reason() {
        // The failures.
        for (code, text, failure, reason) in [
            (3, "", ImageFailure::NoCamera, "there is no camera app"),
            (4, "", ImageFailure::Damaged, "the image is damaged"),
            (5, "", ImageFailure::NoSpace, "there is no space left"),
            (
                2,
                "no such file",
                ImageFailure::Other("no such file".to_owned()),
                "no such file",
            ),
            (
                2,
                " ",
                ImageFailure::Other(" ".to_owned()),
                "Android gave no reason",
            ),
            (-7, "odd", ImageFailure::Other("odd".to_owned()), "odd"),
        ] {
            assert_eq!(ImageFailure::from_code(code, text), failure);
            assert_eq!(failure.to_string(), reason);
            assert_eq!(
                ImageOutcome::from_code(code, text, PathBuf::from("image.png")),
                ImageOutcome::Failed(failure)
            );
        }

        // The other outcomes; the camera gives no name.
        let path = PathBuf::from("image.png");
        assert_eq!(
            ImageOutcome::from_code(1, "", path.clone()),
            ImageOutcome::Cancelled
        );
        for (text, name) in [("IMG_1.jpg", "IMG_1.jpg"), ("", "image"), (" ", "image")] {
            assert_eq!(
                ImageOutcome::from_code(0, text, path.clone()),
                ImageOutcome::Done(PickedImage {
                    name: name.to_owned(),
                    path: path.clone(),
                })
            );
        }

        // A request that does not start has a reason too.
        let errors = [
            ImageRequestError::Unsupported,
            ImageRequestError::Busy,
            ImageRequestError::Write("disk full".to_owned()),
            ImageRequestError::Launch,
        ]
        .map(|err| err.to_string());
        assert!(errors.iter().all(|text| !text.is_empty()), "{errors:?}");
        assert!(errors[2].contains("disk full"), "{errors:?}");
    }
}
