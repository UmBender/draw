//! Photos and image files, asked for one at a time (ADR-T258-1).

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
