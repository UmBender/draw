//! The pages of a PDF, asked for one at a time (ADR-T253-1).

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
