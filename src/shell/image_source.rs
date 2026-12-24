//! Where a picked image comes from: the platform, or a folder of PNG files
//! that stands in for it on the desktop (ADR-T258-1).

use std::path::{Path, PathBuf};

use draw_sys::android::images::{
    ImageFailure, ImageOutcome, ImageRequestError, ImageRequestId, ImageRequests, ImageResult,
    ImageSource, PickedImage,
};
use draw_sys::platform::Platform;

use super::pdf_source::{png_files, png_pixels};

/// Name of the stand-in folder in the files folder of draw.
pub const STAND_IN_DIR: &str = "image-files";

/// Gives picked images. It asks the platform first; where that has no images,
/// the PNG files of [`STAND_IN_DIR`] serve every source, in turn.
#[derive(Debug)]
pub struct ImagePicker {
    /// The stand-in folder; `None` when there is none.
    folder: Option<PathBuf>,
    /// The requests of the stand-in; empty while the platform has its own.
    requests: ImageRequests,
    /// The request of the stand-in that the next poll ends.
    waiting: Option<ImageRequestId>,
    /// How many files the stand-in has taken.
    taken: usize,
}

impl ImagePicker {
    /// Creates a picker with its stand-in folder in `files_dir`, or with no
    /// stand-in for `None`. Reads nothing yet.
    #[must_use]
    pub fn new(files_dir: Option<&Path>) -> Self {
        Self {
            folder: files_dir.map(|dir| dir.join(STAND_IN_DIR)),
            requests: ImageRequests::new(),
            waiting: None,
            taken: 0,
        }
    }

    /// Asks the platform for an image, or the stand-in folder where the
    /// platform has none. The result comes from [`ImagePicker::poll`].
    ///
    /// # Errors
    /// The reason the request did not start: [`ImageRequestError::Busy`] while
    /// one runs, [`ImageRequestError::Unsupported`] with no stand-in either.
    pub fn request<P: Platform>(
        &mut self,
        platform: &mut P,
        source: ImageSource,
    ) -> Result<ImageRequestId, ImageRequestError> {
        match platform.request_image(source) {
            Err(ImageRequestError::Unsupported) if self.folder.is_some() => {
                let id = self.requests.begin(source)?;
                self.waiting = Some(id);
                Ok(id)
            }
            answer => answer,
        }
    }

    /// Gives the next result. The stand-in reads its file here.
    pub fn poll<P: Platform>(&mut self, platform: &mut P) -> Option<ImageResult> {
        platform.poll_image().or_else(|| self.poll_stand_in())
    }

    /// Ends the request of the stand-in, if one waits.
    fn poll_stand_in(&mut self) -> Option<ImageResult> {
        if let Some(id) = self.waiting.take() {
            let outcome = self.take_file();
            self.requests.deliver(id.get(), outcome);
        }
        self.requests.poll()
    }

    /// The next PNG file of the folder in order of name, the first one after
    /// the last. A file that fails counts as taken.
    fn take_file(&mut self) -> ImageOutcome {
        let failed = |reason| ImageOutcome::Failed(ImageFailure::Other(reason));
        let Some(folder) = self.folder.as_deref() else {
            return failed("no stand-in folder".to_owned());
        };
        let mut files = match png_files(folder) {
            Ok(files) => files,
            Err(reason) => return failed(reason),
        };
        // `png_files` gives at least one file.
        let path = files.swap_remove(self.taken % files.len());
        self.taken = self.taken.wrapping_add(1);
        if png_pixels(&path).is_none() {
            return ImageOutcome::Failed(ImageFailure::Damaged);
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        ImageOutcome::Done(PickedImage {
            name: name.into_owned(),
            path,
        })
    }

    /// Whether the stand-in wants another [`ImagePicker::poll`]. A platform
    /// wakes the shell on its own.
    #[must_use]
    pub fn is_working(&self) -> bool {
        self.waiting.is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::future::Future;
    use std::path::{Path, PathBuf};

    use draw_sys::android::images::{
        ImageFailure, ImageOutcome, ImageRequestError, ImageRequestId, ImageRequests, ImageResult,
        ImageSource, PickedImage,
    };
    use draw_sys::platform::{Platform, RawEvent, WindowMetrics};

    use super::*;
    use crate::shell::export::encode_png;

    /// An empty files folder for one test, removed when the value goes away.
    struct TempFiles(PathBuf);

    impl TempFiles {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir()
                .join(format!("draw-image-source-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap_or_else(|err| panic!("{}: {err}", root.display()));
            Self(root)
        }

        /// The stand-in folder, made with these files.
        fn stand_in(&self, files: &[(&str, Vec<u8>)]) -> PathBuf {
            let folder = self.0.join("image-files");
            fs::create_dir_all(&folder).unwrap_or_else(|err| panic!("{}: {err}", folder.display()));
            for (name, bytes) in files {
                let path = folder.join(name);
                fs::write(&path, bytes).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            }
            folder
        }
    }

    impl Drop for TempFiles {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A white PNG.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let white = [255u8; 4].repeat(width as usize * height as usize);
        encode_png(width, height, &white).unwrap_or_else(|err| panic!("{width}×{height}: {err}"))
    }

    /// The outcome of a picked `file` of `folder`.
    fn picked(folder: &Path, file: &str) -> ImageOutcome {
        ImageOutcome::Done(PickedImage {
            name: file.to_owned(),
            path: folder.join(file),
        })
    }

    /// A platform with no images of its own (`images` is `None`), or one that
    /// takes the requests and writes the calls down.
    #[derive(Default)]
    struct ImagePlatform {
        images: Option<ImageRequests>,
        calls: Vec<&'static str>,
    }

    impl Platform for ImagePlatform {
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

        fn request_image(
            &mut self,
            source: ImageSource,
        ) -> Result<ImageRequestId, ImageRequestError> {
            self.calls.push("request");
            self.images
                .as_mut()
                .map_or(Err(ImageRequestError::Unsupported), |images| {
                    images.begin(source)
                })
        }

        fn poll_image(&mut self) -> Option<ImageResult> {
            self.calls.push("poll");
            self.images.as_mut().and_then(ImageRequests::poll)
        }
    }

    fn request(
        picker: &mut ImagePicker,
        platform: &mut ImagePlatform,
        source: ImageSource,
    ) -> ImageRequestId {
        picker
            .request(platform, source)
            .unwrap_or_else(|err| panic!("{source:?} was refused: {err}"))
    }

    /// Asks for an image and reads its outcome.
    fn pick(picker: &mut ImagePicker, platform: &mut ImagePlatform) -> ImageOutcome {
        let id = request(picker, platform, ImageSource::File);
        let result = picker
            .poll(platform)
            .unwrap_or_else(|| panic!("the request gave no result"));
        assert_eq!(result.id, id);
        result.outcome
    }

    /// T258 AC-6: the PNG files of a folder serve every source, in turn.
    #[test]
    fn folder_stands_in_for_the_sources() {
        // Arrange: the large one is over the limit of Android.
        assert_eq!(STAND_IN_DIR, "image-files");
        let files = TempFiles::new("folder");
        let folder = files.stand_in(&[
            ("b.PNG", png(3000, 1)),
            ("notes.txt", b"not an image".to_vec()),
            ("a.png", png(2, 3)),
        ]);
        let mut platform = ImagePlatform::default();
        let mut picker = ImagePicker::new(Some(&files.0));
        assert!(!picker.is_working());
        assert_eq!(picker.poll(&mut platform), None);

        for (source, file) in [
            (ImageSource::Photos, "a.png"),
            (ImageSource::File, "b.PNG"),
            (ImageSource::Camera, "a.png"),
        ] {
            // Act
            let id = request(&mut picker, &mut platform, source);

            // Assert: one request at a time, its result read once.
            assert!(picker.is_working());
            assert_eq!(
                picker.request(&mut platform, source),
                Err(ImageRequestError::Busy)
            );
            assert_eq!(
                picker.poll(&mut platform),
                Some(ImageResult {
                    id,
                    source,
                    outcome: picked(&folder, file),
                })
            );
            assert!(!picker.is_working());
            assert_eq!(picker.poll(&mut platform), None);
        }

        // The files are not ours to change.
        for (file, bytes) in [("a.png", png(2, 3)), ("b.PNG", png(3000, 1))] {
            assert_eq!(fs::read(folder.join(file)).ok(), Some(bytes), "{file}");
        }
    }

    /// T258 AC-6: no folder, no PNG files and a file that is no PNG fail with
    /// a reason, and the picker goes on.
    #[test]
    fn missing_empty_or_wrong_files_fail() {
        // Arrange
        let missing = TempFiles::new("missing");
        let empty = TempFiles::new("empty");
        empty.stand_in(&[("notes.txt", b"not an image".to_vec())]);
        let mut platform = ImagePlatform::default();

        for files in [&missing, &empty] {
            // Act
            let folder = files.0.join("image-files").display().to_string();
            let mut picker = ImagePicker::new(Some(&files.0));
            let outcome = pick(&mut picker, &mut platform);

            // Assert
            let ImageOutcome::Failed(failure) = outcome else {
                panic!("{folder}: {outcome:?}");
            };
            assert!(failure.to_string().contains(&folder), "{failure}");
            assert!(!picker.is_working());
            assert!(
                picker.request(&mut platform, ImageSource::Photos).is_ok(),
                "{folder}"
            );
        }

        // A file that only has the name of a PNG fails, and the next is taken.
        let mixed = TempFiles::new("mixed");
        let folder = mixed.stand_in(&[("1.png", b"not a png".to_vec()), ("2.png", png(2, 2))]);
        let mut picker = ImagePicker::new(Some(&mixed.0));
        for expected in [
            ImageOutcome::Failed(ImageFailure::Damaged),
            picked(&folder, "2.png"),
            ImageOutcome::Failed(ImageFailure::Damaged),
        ] {
            assert_eq!(pick(&mut picker, &mut platform), expected);
        }

        // With no files folder there is no stand-in.
        let mut nowhere = ImagePicker::new(None);
        assert_eq!(
            nowhere.request(&mut platform, ImageSource::Photos),
            Err(ImageRequestError::Unsupported)
        );
        assert_eq!(nowhere.poll(&mut platform), None);
        assert!(!nowhere.is_working());
    }

    /// T258 AC-6: the folder is only for a platform that has no images.
    #[test]
    fn platform_goes_before_the_folder() {
        // Arrange
        let files = TempFiles::new("platform");
        files.stand_in(&[("a.png", png(2, 2))]);
        let mut platform = ImagePlatform {
            images: Some(ImageRequests::new()),
            calls: Vec::new(),
        };
        let mut picker = ImagePicker::new(Some(&files.0));

        // Act and Assert: the platform answers, not the folder.
        let id = request(&mut picker, &mut platform, ImageSource::Camera);
        assert!(!picker.is_working());
        assert_eq!(picker.poll(&mut platform), None);
        assert_eq!(
            picker.request(&mut platform, ImageSource::File),
            Err(ImageRequestError::Busy)
        );
        assert!(!picker.is_working());
        let delivered = platform
            .images
            .as_mut()
            .is_some_and(|images| images.deliver(id.get(), ImageOutcome::Cancelled));
        assert!(delivered);
        assert_eq!(
            picker.poll(&mut platform),
            Some(ImageResult {
                id,
                source: ImageSource::Camera,
                outcome: ImageOutcome::Cancelled,
            })
        );
        assert_eq!(platform.calls, ["request", "poll", "request", "poll"]);
    }
}
