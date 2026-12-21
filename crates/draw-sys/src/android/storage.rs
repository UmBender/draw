//! Android app-private storage paths and Storage Access Framework (SAF)
//! request/result hooks (T229, ADR-T229-1).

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
