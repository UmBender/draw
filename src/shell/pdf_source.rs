//! Where the pages of a PDF come from: the platform, or a folder of PNG files
//! that stands in for it on the desktop (ADR-T253-1).

#[cfg(test)]
mod tests {
    use std::fs;
    use std::future::Future;
    use std::path::{Path, PathBuf};

    use draw_sys::android::pdf::{
        PdfError, PdfEvent, PdfFailure, PdfId, PdfInfo, PdfOpen, PdfPageRequest, PdfPageSize,
        PdfRequests, PdfScale,
    };
    use draw_sys::platform::{Platform, RawEvent, WindowMetrics};

    use super::*;
    use crate::shell::export::encode_png;

    /// An empty files folder for one test, removed when the value goes away.
    struct TempFiles(PathBuf);

    impl TempFiles {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("draw-pdf-source-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap_or_else(|err| panic!("{}: {err}", root.display()));
            Self(root)
        }

        /// The stand-in folder, made with these files.
        fn stand_in(&self, files: &[(&str, Vec<u8>)]) -> PathBuf {
            let folder = self.0.join("pdf-pages");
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

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A platform with no PDF of its own (`pdf` is `None`), or one that takes
    /// the requests and writes the calls down.
    #[derive(Default)]
    struct PdfPlatform {
        pdf: Option<PdfRequests>,
        calls: Vec<&'static str>,
    }

    impl Platform for PdfPlatform {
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

        fn open_pdf(&mut self) -> Result<PdfId, PdfError> {
            self.calls.push("open");
            self.pdf
                .as_mut()
                .map_or(Err(PdfError::Unsupported), PdfRequests::begin_open)
        }

        fn request_pdf_page(&mut self, request: PdfPageRequest) -> Result<(), PdfError> {
            self.calls.push("page");
            self.pdf
                .as_mut()
                .map_or(Err(PdfError::Unsupported), |pdf| pdf.request_page(request))
        }

        fn poll_pdf(&mut self) -> Option<PdfEvent> {
            self.calls.push("poll");
            self.pdf.as_mut().and_then(PdfRequests::poll)
        }

        fn close_pdf(&mut self, doc: PdfId) {
            self.calls.push("close");
            if let Some(pdf) = self.pdf.as_mut() {
                pdf.close(doc);
            }
        }
    }

    fn open(source: &mut PdfSource, platform: &mut PdfPlatform) -> PdfId {
        source
            .open(platform)
            .unwrap_or_else(|err| panic!("the opening was refused: {err}"))
    }

    /// T253 AC-6: a folder of PNG files behaves as a PDF.
    #[test]
    fn folder_stands_in_for_a_pdf() {
        // Arrange: 200 px are 72 points at 200 dpi.
        assert_eq!(STAND_IN_DIR, "pdf-pages");
        let files = TempFiles::new("folder");
        let folder = files.stand_in(&[
            ("02.png", png(200, 400)),
            ("notes.txt", b"not a page".to_vec()),
            ("01.png", png(400, 200)),
        ]);
        let mut platform = PdfPlatform::default();
        let mut source = PdfSource::new(Some(&files.0));
        assert!(!source.is_working());

        // Act
        let doc = open(&mut source, &mut platform);

        // Assert: the pages are in order of name.
        assert!(source.is_working());
        assert_eq!(source.open(&mut platform), Err(PdfError::Busy));
        assert_eq!(
            source.poll(&mut platform),
            Some(PdfEvent::Opened {
                doc,
                info: PdfInfo {
                    name: "pdf-pages.pdf".to_owned(),
                    pages: vec![
                        PdfPageSize {
                            width: 144.0,
                            height: 72.0,
                        },
                        PdfPageSize {
                            width: 72.0,
                            height: 144.0,
                        },
                    ],
                },
            })
        );
        assert!(!source.is_working());
        assert_eq!(source.poll(&mut platform), None);

        // Act and Assert: one page a poll, with the original for both scales.
        let asked = [
            (1, PdfScale::Page, "02.png"),
            (0, PdfScale::Preview, "01.png"),
            (1, PdfScale::Preview, "02.png"),
        ]
        .map(|(page, scale, file)| (PdfPageRequest { doc, page, scale }, folder.join(file)));
        for (request, _) in &asked {
            assert_eq!(source.request_page(&mut platform, *request), Ok(()));
        }
        for (request, path) in asked {
            assert!(source.is_working());
            assert_eq!(
                source.poll(&mut platform),
                Some(PdfEvent::PageReady { request, path })
            );
        }
        assert!(!source.is_working());
        assert_eq!(source.poll(&mut platform), None);
        let after_the_last = PdfPageRequest {
            doc,
            page: 2,
            scale: PdfScale::Page,
        };
        assert_eq!(
            source.request_page(&mut platform, after_the_last),
            Err(PdfError::NoSuchPage)
        );

        // Act: closing with a page that waits.
        let waiting = PdfPageRequest {
            doc,
            page: 0,
            scale: PdfScale::Page,
        };
        assert_eq!(source.request_page(&mut platform, waiting), Ok(()));
        source.close(&mut platform, doc);

        // Assert: the pages are not ours to delete, and it opens again.
        assert!(!source.is_working());
        assert_eq!(source.poll(&mut platform), None);
        assert_eq!(names_in(&folder), ["01.png", "02.png", "notes.txt"]);
        assert_ne!(open(&mut source, &mut platform), doc);
    }

    /// T253 AC-6: a folder with no pages says which folder it is.
    #[test]
    fn missing_or_empty_folder_fails_with_its_name() {
        // Arrange
        let missing = TempFiles::new("missing");
        let empty = TempFiles::new("empty");
        empty.stand_in(&[("notes.txt", b"not a page".to_vec())]);
        let mut platform = PdfPlatform::default();

        for files in [&missing, &empty] {
            // Act
            let folder = files.0.join("pdf-pages").display().to_string();
            let mut source = PdfSource::new(Some(&files.0));
            let doc = open(&mut source, &mut platform);
            let event = source.poll(&mut platform);

            // Assert
            let Some(PdfEvent::OpenFailed { doc: id, failure }) = event else {
                panic!("{folder}: {event:?}");
            };
            assert_eq!(id, doc);
            assert!(failure.to_string().contains(&folder), "{failure}");
            assert!(!source.is_working());
            assert!(source.open(&mut platform).is_ok());
        }

        // A file that only has the name of a PNG fails alone.
        let mixed = TempFiles::new("mixed");
        let folder =
            mixed.stand_in(&[("01.png", b"not a png".to_vec()), ("02.png", png(200, 200))]);
        let mut source = PdfSource::new(Some(&mixed.0));
        let doc = open(&mut source, &mut platform);
        let event = source.poll(&mut platform);
        assert!(
            matches!(&event, Some(PdfEvent::Opened { info, .. }) if info.pages.len() == 2),
            "{event:?}"
        );
        let [bad, good] = [0, 1].map(|page| PdfPageRequest {
            doc,
            page,
            scale: PdfScale::Page,
        });
        assert_eq!(source.request_page(&mut platform, bad), Ok(()));
        assert_eq!(
            source.poll(&mut platform),
            Some(PdfEvent::PageFailed {
                request: bad,
                failure: PdfFailure::Damaged,
            })
        );
        assert_eq!(source.request_page(&mut platform, good), Ok(()));
        assert_eq!(
            source.poll(&mut platform),
            Some(PdfEvent::PageReady {
                request: good,
                path: folder.join("02.png"),
            })
        );

        // With no files folder there is no stand-in.
        let mut nowhere = PdfSource::new(None);
        assert_eq!(nowhere.open(&mut platform), Err(PdfError::Unsupported));
        assert_eq!(nowhere.poll(&mut platform), None);
        assert!(!nowhere.is_working());
    }

    /// T253 AC-6: the folder is only for a platform that has no PDF.
    #[test]
    fn platform_goes_before_the_folder() {
        // Arrange
        let files = TempFiles::new("platform");
        files.stand_in(&[("01.png", png(200, 200))]);
        let mut platform = PdfPlatform {
            pdf: Some(PdfRequests::new()),
            calls: Vec::new(),
        };
        let mut source = PdfSource::new(Some(&files.0));
        let info = PdfInfo {
            name: "Lista.pdf".to_owned(),
            pages: vec![
                PdfPageSize {
                    width: 595.0,
                    height: 842.0,
                };
                3
            ],
        };

        // Act and Assert: the platform answers, not the folder.
        let doc = open(&mut source, &mut platform);
        assert!(!source.is_working());
        assert_eq!(source.poll(&mut platform), None);
        assert_eq!(source.open(&mut platform), Err(PdfError::Busy));
        assert!(!source.is_working());
        let delivered = platform
            .pdf
            .as_mut()
            .is_some_and(|pdf| pdf.deliver_open(doc.get(), PdfOpen::Done(info.clone())));
        assert!(delivered);
        assert_eq!(
            source.poll(&mut platform),
            Some(PdfEvent::Opened { doc, info })
        );

        // A page that only the platform has.
        let request = PdfPageRequest {
            doc,
            page: 2,
            scale: PdfScale::Page,
        };
        assert_eq!(source.request_page(&mut platform, request), Ok(()));
        assert!(!source.is_working());
        let job = platform.pdf.as_mut().and_then(PdfRequests::next_page);
        assert_eq!(job.map(|job| job.request), Some(request));

        source.close(&mut platform, doc);
        assert_eq!(
            platform.calls,
            ["open", "poll", "open", "poll", "page", "close"]
        );
        assert_eq!(platform.pdf.as_mut().map(|pdf| pdf.close(doc)), Some(false));
    }
}
