//! Android `Platform` implementation and host-testable platform primitives
//! (T229, ADR-T229-1).

#![cfg_attr(target_os = "android", allow(unsafe_code))]

use std::collections::VecDeque;
use std::fs;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::platform::{CloseState, Platform, RawEvent, WindowMetrics};

pub mod clipboard;
pub mod egl;
#[cfg(target_os = "android")]
pub mod ffi;
pub mod images;
pub mod ime;
pub mod incoming;
pub mod input;
#[cfg(target_os = "android")]
pub mod jni;
pub mod keymap;
pub mod lifecycle;
pub mod pdf;
pub mod session;
pub mod storage;

use self::clipboard::ClipInfo;
use self::egl::{SurfaceResizeState, SurfaceState, SurfaceSyncAction};
use self::images::{
    ImageOutcome, ImageRequestError, ImageRequestId, ImageRequests, ImageResult, ImageSource,
};
use self::ime::{ImeEvent, ImeState};
use self::incoming::{Incoming, IncomingFailure, IncomingFile, IncomingFiles, IncomingKind};
use self::input::{MotionBatch, MotionDisposition, MotionSample};
use self::lifecycle::{AppCmd, LifecycleEffects, LifecycleState, SafeInsets, SurfaceAction};
use self::pdf::{
    PdfError, PdfEvent, PdfFailure, PdfId, PdfJob, PdfOpen, PdfPageRequest, PdfRequests,
};
use self::session::{
    Address, AddressResult, AddressWrite, AddressWriteId, LentPage, Question, SessionError,
    SessionMessage, SessionQueue, SessionStep,
};
use self::storage::{
    AndroidPaths, FileOutcome, FileRequest, FileRequestError, FileRequestId, FileRequests,
    FileResult, SafQueue,
};

/// Policy for applying the Android 15 edge-to-edge safe-area inset floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum InsetPolicy {
    /// Report only exact insets computed from `ContentRect`.
    #[default]
    Exact,
    /// Apply [`SafeInsets::with_android_edge_to_edge_floor`] on top of `ContentRect`.
    EdgeToEdgeFloor,
}

/// The `onPause` the activity still waits on. It is let go one loop turn
/// after the shell was asked to flush, when the file is on disk
/// (ADR-T240-1).
#[derive(Debug, Default)]
pub struct PauseAck {
    seq: Option<u64>,
}

impl PauseAck {
    /// Holds the pause number `seq` until [`PauseAck::release`]; of two, the
    /// higher one, which answers both.
    pub fn park(&mut self, seq: u64) {
        self.seq = self.seq.max(Some(seq));
    }

    /// The number to acknowledge now: `None` while `flush_waits`, that is,
    /// before the shell has taken the flush request, else the held number,
    /// once.
    pub fn release(&mut self, flush_waits: bool) -> Option<u64> {
        if flush_waits { None } else { self.seq.take() }
    }
}

/// Android implementation of [`crate::platform::Platform`] with a pure,
/// host-testable command/event harness.
#[derive(Debug, Default)]
pub struct AndroidPlatform {
    lifecycle: LifecycleState,
    surface: SurfaceState,
    resize: SurfaceResizeState,
    events: VecDeque<RawEvent>,
    motion_batches: VecDeque<MotionBatch>,
    flush_autosave: bool,
    redraw_needed: bool,
    inset_policy: InsetPolicy,
    debug_logs: VecDeque<String>,
    /// Stands in for the clipboard of Android on the host.
    #[cfg(not(target_os = "android"))]
    clip: Option<(i64, String)>,
    update_scheduled: bool,
    /// The limit of the next idle wait, used once.
    wake: Option<std::time::Duration>,
    /// The pause the activity waits on.
    #[cfg(target_os = "android")]
    pause_ack: PauseAck,
    ime: ImeState,
    back: keymap::BackKey,
    paths: Option<AndroidPaths>,
    saf_queue: SafQueue,
    file_requests: FileRequests,
    pdf_requests: PdfRequests,
    image_requests: ImageRequests,
    /// Files of other apps that wait for the shell.
    incoming: IncomingFiles,
    /// Messages of a study session that wait for the shell.
    sessions: SessionQueue,
    /// The number of the newest message that was taken.
    last_session: u64,
    /// Ends of the writes to addresses that wait for the shell.
    address_results: VecDeque<AddressResult>,
    #[cfg(target_os = "android")]
    runtime: Option<Box<native_entry::NativeRuntime>>,
}

impl AndroidPlatform {
    /// Creates an inactive Android platform waiting for `Create` and
    /// `InitWindow` lifecycle commands.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies one lifecycle [`AppCmd`], updates surface-loss state, queues
    /// any resulting [`RawEvent`]s, and returns the [`LifecycleEffects`].
    pub fn push_cmd(&mut self, cmd: AppCmd) -> LifecycleEffects {
        let effects = self.lifecycle.apply(cmd);
        match effects.surface {
            SurfaceAction::Create => {
                let _ = self.surface.on_init_window();
                self.resize.mark_redraw_needed();
            }
            SurfaceAction::Destroy => {
                self.surface.on_term_window();
                self.resize.on_surface_detached();
            }
            SurfaceAction::None => {}
        }
        if let Some(metrics) = effects.resize {
            self.events.push_back(RawEvent::Resize(metrics));
        }
        if let Some(focused) = effects.focus {
            self.events.push_back(RawEvent::Focus(focused));
        }
        if effects.flush_autosave {
            self.flush_autosave = true;
        }
        if effects.redraw_needed {
            self.redraw_needed = true;
            self.resize.mark_redraw_needed();
            self.schedule_update();
        }
        if effects.insets_changed {
            self.redraw_needed = true;
            self.schedule_update();
        }
        effects
    }

    /// Returns the shared EGL context handle when running inside an Android
    /// `NativeActivity`.
    #[cfg(target_os = "android")]
    #[must_use]
    pub fn shared_gl(&self) -> Option<egl::SharedGl> {
        self.runtime.as_ref().and_then(|rt| rt.shared_gl.clone())
    }

    /// Decodes a baseline mouse [`MotionSample`] into queued [`RawEvent`]s.
    pub fn push_motion(&mut self, sample: MotionSample) -> MotionDisposition {
        let mut decoded = Vec::new();
        let disposition = input::decode_motion_sample(sample, &mut decoded);
        self.events.extend(decoded);
        disposition
    }

    /// Decodes an Android key event into queued [`RawEvent`]s.
    pub fn push_key(&mut self, action: i32, keycode: i32, meta_state: i32, repeat_count: i32) {
        if self.back.apply(action, keycode, 0) {
            return;
        }
        let mut decoded = Vec::new();
        keymap::decode_key_event(action, keycode, meta_state, repeat_count, &mut decoded);
        self.events.extend(decoded);
    }

    /// Decodes one soft-keyboard event into queued [`RawEvent`]s
    /// (ADR-T236-1).
    pub fn push_ime(&mut self, event: ImeEvent) {
        let mut decoded = Vec::new();
        self.ime.apply(event, &mut decoded);
        self.events.extend(decoded);
    }

    /// Enables or disables the Android 15 edge-to-edge safe-area inset floor
    /// (ADR-T234-1).
    pub fn set_edge_to_edge_insets(&mut self, enabled: bool) {
        self.inset_policy = if enabled {
            InsetPolicy::EdgeToEdgeFloor
        } else {
            InsetPolicy::Exact
        };
    }

    /// Reconciles live `ANativeWindow` dimensions against the queried
    /// `EGLSurface` backbuffer size, updating metrics, redraw scheduling, and
    /// diagnostic logs (ADR-T234-1).
    pub fn reconcile_surface(
        &mut self,
        window_size: Option<(u32, u32)>,
        egl_size: Option<(u32, u32)>,
    ) -> SurfaceSyncAction {
        let action = self.resize.reconcile(window_size, egl_size);
        match action {
            SurfaceSyncAction::Steady => {}
            SurfaceSyncAction::Present {
                size: (width_px, height_px),
                size_changed,
                schedule_redraw,
            } => {
                let effects = self.push_cmd(AppCmd::WindowResized {
                    width_px,
                    height_px,
                });
                if size_changed || schedule_redraw || effects.resize.is_some() {
                    self.redraw_needed = true;
                    self.schedule_update();
                }
                if size_changed || schedule_redraw {
                    self.push_surface_debug_log(window_size, egl_size, action);
                }
            }
            SurfaceSyncAction::RecreateSurface { .. } => {
                self.redraw_needed = true;
                self.schedule_update();
                self.push_surface_debug_log(window_size, egl_size, action);
            }
        }
        action
    }

    fn fmt_opt_size(size: Option<(u32, u32)>) -> String {
        match size {
            Some((w, h)) => format!("{w}x{h}"),
            None => "none".to_owned(),
        }
    }

    fn push_surface_debug_log(
        &mut self,
        window_size: Option<(u32, u32)>,
        egl_size: Option<(u32, u32)>,
        action: SurfaceSyncAction,
    ) {
        let metrics = self.lifecycle.window_metrics();
        let insets = self.safe_insets();
        let size_class = if metrics.width >= 840.0 {
            "Expanded"
        } else if metrics.width >= 600.0 {
            "Medium"
        } else {
            "Compact"
        };
        if self.debug_logs.len() >= 64 {
            let _ = self.debug_logs.pop_front();
        }
        self.debug_logs.push_back(format!(
            "android surface sync: win={} egl={} logical={:.0}x{:.0} dpi={:.2} insets=({:.0},{:.0},{:.0},{:.0}) class={} action={:?}",
            Self::fmt_opt_size(window_size),
            Self::fmt_opt_size(egl_size),
            metrics.width,
            metrics.height,
            metrics.scale,
            insets.top,
            insets.bottom,
            insets.left,
            insets.right,
            size_class,
            action,
        ));
    }

    /// Current safe-area insets in logical dp (ready for T231).
    #[must_use]
    pub fn safe_insets(&self) -> SafeInsets {
        let insets = self.lifecycle.safe_insets();
        match self.inset_policy {
            InsetPolicy::EdgeToEdgeFloor => insets.with_android_edge_to_edge_floor(),
            InsetPolicy::Exact => insets,
        }
    }

    /// Takes and clears the sticky EGL surface/device-loss flag (ADR-T189-2).
    pub fn take_device_lost(&mut self) -> bool {
        self.surface.take_device_lost()
    }

    /// Resolved app-private storage directories, if initialized.
    #[must_use]
    pub fn paths(&self) -> Option<&AndroidPaths> {
        self.paths.as_ref()
    }

    /// Sets the resolved app-private storage directories.
    pub fn set_paths(&mut self, paths: AndroidPaths) {
        self.paths = Some(paths);
    }

    /// Shared reference to the Storage Access Framework request/result queue.
    #[must_use]
    pub fn saf_queue(&self) -> &SafQueue {
        &self.saf_queue
    }

    /// Mutable reference to the Storage Access Framework request/result queue.
    pub fn saf_queue_mut(&mut self) -> &mut SafQueue {
        &mut self.saf_queue
    }

    /// Ends the file request `id` with `outcome`: removes its outbox file and
    /// wakes the shell. A result for any other id is ignored (ADR-T242-1).
    pub fn deliver_file_result(&mut self, id: u64, outcome: FileOutcome) {
        if !self.file_requests.deliver(id, outcome) {
            return;
        }
        if let Some(paths) = self.paths.as_ref() {
            // A file that stays behind goes with the next request.
            let _ = fs::remove_file(paths.outbox_dir().join(id.to_string()));
        }
        self.schedule_update();
    }

    /// Takes a result of `PdfBridge.java`: it ends the opening of `doc` or
    /// its page in progress and wakes the shell, whose [`Platform::poll_pdf`]
    /// sends the next page: the pump that calls this holds the runtime, so
    /// Java cannot be reached from here. A document that is no longer open
    /// only has its folder removed (ADR-T253-1).
    pub fn deliver_pdf_result(&mut self, doc: u64, code: i32, text: &str) {
        if !self.pdf_requests.is_current(doc) {
            self.remove_pdf_folder(doc);
            return;
        }
        let delivered = if self.pdf_requests.is_opening(doc) {
            let open = PdfOpen::from_code(code, text);
            if !matches!(open, PdfOpen::Done(_)) {
                self.remove_pdf_folder(doc);
            }
            self.pdf_requests.deliver_open(doc, open)
        } else {
            let path = self
                .pdf_requests
                .in_progress()
                .and_then(|request| self.pdf_page_path(request));
            let page = match path {
                Some(path) if code == 0 => Ok(path),
                _ => Err(PdfFailure::from_code(code, text)),
            };
            self.pdf_requests.deliver_page(doc, page)
        };
        if delivered {
            self.schedule_update();
        }
    }

    /// Takes a result of `ImageBridge.java`: it ends the running image request
    /// `id` and wakes the shell. Another id only has its folder removed, unless
    /// it is the newest request, whose PNG may still be read (ADR-T258-1).
    pub fn deliver_image_result(&mut self, id: u64, code: i32, text: &str) {
        if self.image_requests.pending().map(ImageRequestId::get) != Some(id) {
            if self.image_requests.newest().map(ImageRequestId::get) != Some(id) {
                self.remove_image_folder(id);
            }
            return;
        }
        // No request starts without the paths.
        let Some(folder) = self.image_folder(id) else {
            return;
        };
        let outcome = ImageOutcome::from_code(code, text, folder.join("image.png"));
        if matches!(outcome, ImageOutcome::Done(_)) {
            // A file that stays behind goes with the next request.
            let _ = fs::remove_file(folder.join("original"));
        } else {
            self.remove_image_folder(id);
        }
        if self.image_requests.deliver(id, outcome) {
            self.schedule_update();
        }
    }

    /// Takes a result of `IncomingBridge.java` for the copy
    /// `cache/incoming/<id>` and wakes the shell. The `text` of a finished copy
    /// is the type, a line break and the name; else it is the reason. The copy
    /// of a result that is not taken is removed (ADR-T264-1).
    pub fn deliver_incoming(&mut self, id: u64, code: i32, text: &str) {
        let Some(paths) = self.paths.as_ref() else {
            return;
        };
        let path = paths.incoming_dir().join(id.to_string());
        let incoming = received_copy(&path, code, text);
        let failed = incoming.is_err();
        let taken = self.incoming.deliver(id, incoming);
        if failed || !taken {
            // Java has removed the copy of a failure already.
            let _ = fs::remove_file(&path);
        }
        if taken {
            self.schedule_update();
        }
    }

    /// Takes a message of `SessionBridge.java` and wakes the shell. Its PDF is
    /// the copy `cache/incoming/<id>`, with `pdf_outcome` and `pdf_text` as in
    /// [`AndroidPlatform::deliver_incoming`], or -1 when none was lent. The
    /// copy stays only when the message needs it, and a message that is not
    /// newer than the last one is dropped (ADR-T232-1).
    pub fn deliver_session(
        &mut self,
        id: u64,
        version: i32,
        pdf_outcome: i32,
        pdf_text: &str,
        fields: &str,
    ) {
        /// The outcome of a message that lends no PDF.
        const NO_PDF: i32 = -1;

        let Some(paths) = self.paths.as_ref() else {
            return;
        };
        let path = paths.incoming_dir().join(id.to_string());
        let pdf = (pdf_outcome != NO_PDF).then(|| received_copy(&path, pdf_outcome, pdf_text));
        let message = session::parse(version, fields, pdf);
        let newer = id > self.last_session;
        let keeps_copy = newer
            && matches!(
                &message,
                Ok(SessionMessage {
                    step: SessionStep::Question(Question {
                        sheet: Some(LentPage { file: Ok(_), .. }),
                        ..
                    }),
                    ..
                })
            );
        if !keeps_copy {
            // Most messages have no copy.
            let _ = fs::remove_file(&path);
        }
        if newer {
            self.last_session = id;
            self.sessions.push(message);
            self.schedule_update();
        }
    }

    /// Takes the end of the write `id` to an address, with an empty `error`
    /// when the file was written, and wakes the shell (ADR-T232-1).
    pub fn deliver_address_result(&mut self, id: u64, error: &str) {
        let result = if error.is_empty() {
            Ok(())
        } else {
            Err(error.to_owned())
        };
        let id = AddressWriteId(id);
        self.address_results.push_back(AddressResult { id, result });
        self.schedule_update();
    }

    /// The folder of the image request `id`; `None` with no storage paths.
    fn image_folder(&self, id: u64) -> Option<PathBuf> {
        self.paths
            .as_ref()
            .map(|paths| paths.images_dir().join(id.to_string()))
    }

    fn remove_image_folder(&self, id: u64) {
        if let Some(folder) = self.image_folder(id) {
            // A folder that stays behind goes with the next request.
            let _ = fs::remove_dir_all(folder);
        }
    }

    /// Makes the folder of the request `id`, the only one in the folder of the
    /// images, and on Android hands it to `DrawActivity`. The copy `file` of
    /// another app is moved there.
    fn start_image_request(
        &self,
        id: ImageRequestId,
        source: ImageSource,
        file: Option<&IncomingFile>,
    ) -> Result<(), ImageRequestError> {
        let Some(paths) = self.paths.as_ref() else {
            return Err(ImageRequestError::Write("no storage folder".to_owned()));
        };
        let images_dir = paths.images_dir();
        let folder = images_dir.join(id.get().to_string());
        // Usually there is nothing to remove; a real problem shows up below.
        let _ = fs::remove_dir_all(&images_dir);
        fs::create_dir_all(&folder)
            .and_then(|()| file.map_or(Ok(()), |f| fs::rename(&f.path, folder.join("original"))))
            .map_err(|err| ImageRequestError::Write(err.to_string()))?;
        #[cfg(target_os = "android")]
        {
            let java = self.runtime.as_ref().and_then(|rt| rt.java.as_ref());
            let sent = java
                .zip(folder.to_str())
                .is_some_and(|(java, folder)| match file {
                    Some(file) => java.convert_image(id.get(), folder, &file.name),
                    None => java.pick_image(id.get(), source.code(), folder),
                });
            if !sent {
                return Err(ImageRequestError::Launch);
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = source;
        Ok(())
    }

    /// Makes the folder of `doc`, the only one in the folder of the PDF files,
    /// and on Android opens the picker, or `file` of another app, moved there.
    fn start_pdf(&self, doc: PdfId, file: Option<&IncomingFile>) -> Result<(), PdfError> {
        let Some(paths) = self.paths.as_ref() else {
            return Err(PdfError::Write("no storage folder".to_owned()));
        };
        let pdf_dir = paths.pdf_dir();
        let folder = pdf_dir.join(doc.get().to_string());
        // Usually there is nothing to remove; a real problem shows up below.
        let _ = fs::remove_dir_all(&pdf_dir);
        fs::create_dir_all(&folder)
            .and_then(|()| {
                file.map_or(Ok(()), |f| fs::rename(&f.path, folder.join("document.pdf")))
            })
            .map_err(|err| PdfError::Write(err.to_string()))?;
        #[cfg(target_os = "android")]
        {
            let java = self.runtime.as_ref().and_then(|rt| rt.java.as_ref());
            let sent = java
                .zip(folder.to_str())
                .is_some_and(|(java, folder)| match file {
                    Some(file) => java.open_pdf_file(doc.get(), folder, &file.name),
                    None => java.open_pdf(doc.get(), folder),
                });
            if !sent {
                return Err(PdfError::Launch);
            }
        }
        Ok(())
    }

    /// Sends the next page that waits, unless one is in progress. A page that
    /// Java does not take fails, and the one after it goes.
    fn send_pdf_page(&mut self) {
        while let Some(job) = self.pdf_requests.next_page() {
            if self.start_pdf_page(job) {
                return;
            }
            let failure = PdfFailure::Other("Android did not draw the page".to_owned());
            self.pdf_requests
                .deliver_page(job.request.doc.get(), Err(failure));
        }
    }

    /// Hands `job` to `DrawActivity`; without Java it stays in progress.
    /// Returns whether it started.
    fn start_pdf_page(&self, job: PdfJob) -> bool {
        let Some(path) = self.pdf_page_path(job.request) else {
            return false;
        };
        #[cfg(target_os = "android")]
        let started = self
            .runtime
            .as_ref()
            .and_then(|rt| rt.java.as_ref())
            .zip(path.to_str())
            .is_some_and(|(java, path)| java.render_pdf_page(job, path));
        #[cfg(not(target_os = "android"))]
        let started = path.file_name().is_some();
        started
    }

    /// The file of a page; `None` without storage folders.
    fn pdf_page_path(&self, request: PdfPageRequest) -> Option<PathBuf> {
        let folder = self
            .paths
            .as_ref()?
            .pdf_dir()
            .join(request.doc.get().to_string());
        Some(folder.join(request.file_name()))
    }

    /// Removes the files of the document `doc`, if there are any.
    fn remove_pdf_folder(&self, doc: u64) {
        if let Some(paths) = self.paths.as_ref() {
            // A folder that stays behind goes with the next opening.
            let _ = fs::remove_dir_all(paths.pdf_dir().join(doc.to_string()));
        }
    }

    /// Writes the bytes of the request `id` to an empty outbox and, on
    /// Android, hands the file to `DrawActivity`.
    fn start_file_request(
        &self,
        id: FileRequestId,
        request: &FileRequest,
    ) -> Result<(), FileRequestError> {
        let Some(paths) = self.paths.as_ref() else {
            return Err(FileRequestError::Write("no storage folder".to_owned()));
        };
        let outbox = paths.outbox_dir();
        let file = outbox.join(id.get().to_string());
        // Usually there is nothing to remove; a real problem shows up below.
        let _ = fs::remove_dir_all(&outbox);
        fs::create_dir_all(&outbox)
            .and_then(|()| fs::write(&file, &request.bytes))
            .map_err(|err| FileRequestError::Write(err.to_string()))?;
        #[cfg(target_os = "android")]
        {
            let java = self.runtime.as_ref().and_then(|rt| rt.java.as_ref());
            let sent = java.zip(file.to_str()).is_some_and(|(java, path)| {
                java.send_file(
                    id.get(),
                    request.target,
                    path,
                    &storage::clean_file_name(&request.name),
                    request.mime_type.as_str(),
                )
            });
            if !sent {
                return Err(FileRequestError::Launch);
            }
        }
        Ok(())
    }
}

impl Platform for AndroidPlatform {
    fn poll(&mut self, out: &mut Vec<RawEvent>) {
        #[cfg(target_os = "android")]
        {
            self.pump_native(0);
            self.sync_live_window_size();
        }
        out.extend(self.events.drain(..));
    }

    fn window(&mut self) -> WindowMetrics {
        self.lifecycle.window_metrics()
    }

    fn clip_info(&mut self) -> Option<ClipInfo> {
        #[cfg(target_os = "android")]
        let info = self
            .runtime
            .as_ref()
            .and_then(|rt| rt.java.as_ref()?.clip_info())
            .and_then(|line| ClipInfo::parse(&line));
        #[cfg(not(target_os = "android"))]
        let info = self.clip.as_ref().map(|&(stamp, _)| ClipInfo {
            kind: clipboard::ClipKind::Text,
            own: true,
            stamp,
        });
        Some(info.unwrap_or(ClipInfo::EMPTY))
    }

    fn clipboard_text(&mut self) -> Option<String> {
        #[cfg(target_os = "android")]
        return self.runtime.as_ref()?.java.as_ref()?.clip_text();
        #[cfg(not(target_os = "android"))]
        return self.clip.as_ref().map(|(_, text)| text.clone());
    }

    fn set_clipboard_text(&mut self, text: &str) {
        #[cfg(target_os = "android")]
        {
            let java = self.runtime.as_ref().and_then(|rt| rt.java.as_ref());
            if !java.is_some_and(|java| java.set_clip_text(text)) {
                self.debug_logs
                    .push_back("the clipboard refused the text".to_owned());
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let stamp = self.clip.as_ref().map_or(0, |&(stamp, _)| stamp);
            self.clip = Some((stamp.saturating_add(1), text.to_owned()));
        }
    }

    /// Does nothing: *Copy image* is a request with `FileTarget::Clipboard`,
    /// since Android takes the address of a file (T261).
    fn set_clipboard_png(&mut self, _png: &[u8]) {}

    fn schedule_update(&mut self) {
        self.update_scheduled = true;
    }

    fn skips_idle_swap(&self) -> bool {
        true
    }

    fn paused(&self) -> bool {
        self.lifecycle.paused()
    }

    fn close_state(&self) -> CloseState {
        self.lifecycle.close_state()
    }

    fn next_frame(&mut self) -> impl Future<Output = ()> {
        self.update_scheduled = false;
        #[cfg(target_os = "android")]
        self.pump_native(0);
        std::future::ready(())
    }

    fn next_idle(&mut self) -> impl Future<Output = ()> {
        let wait = self.wake.take();
        #[cfg(target_os = "android")]
        {
            let timeout_ms = crate::platform::idle_timeout_ms(self.update_scheduled, wait);
            self.pump_native(timeout_ms);
        }
        #[cfg(not(target_os = "android"))]
        let _ = wait;
        self.update_scheduled = false;
        std::future::ready(())
    }

    fn wake_within(&mut self, wait: Option<std::time::Duration>) {
        self.wake = wait;
    }

    fn safe_insets(&self) -> SafeInsets {
        Self::safe_insets(self)
    }

    fn has_hardware_keyboard(&self) -> bool {
        self.ime.hardware_keyboard()
    }

    fn drain_motion_batches(&mut self, out: &mut Vec<MotionBatch>) {
        out.extend(self.motion_batches.drain(..));
    }

    fn take_flush_autosave(&mut self) -> bool {
        std::mem::take(&mut self.flush_autosave)
    }

    fn take_redraw_needed(&mut self) -> bool {
        std::mem::take(&mut self.redraw_needed)
    }

    fn take_debug_log(&mut self) -> Option<String> {
        self.debug_logs.pop_front()
    }

    fn set_ime_visible(&mut self, visible: bool) {
        let _ = self.ime.set_visible(visible);
        #[cfg(target_os = "android")]
        if let Some(java) = self.runtime.as_ref().and_then(|rt| rt.java.as_ref()) {
            java.set_ime_visible(visible);
        }
    }

    fn set_ime_selecting(&mut self, selecting: bool) {
        self.ime.set_selecting(selecting);
    }

    fn restart_ime(&mut self) {
        self.ime.restart();
        #[cfg(target_os = "android")]
        if let Some(java) = self.runtime.as_ref().and_then(|rt| rt.java.as_ref()) {
            java.restart_ime();
        }
    }

    fn take_back(&mut self) -> bool {
        self.back.take()
    }

    fn leave(&mut self) {
        #[cfg(target_os = "android")]
        if let Some(java) = self.runtime.as_ref().and_then(|rt| rt.java.as_ref()) {
            java.leave();
        }
    }

    fn ime_inset_bottom_dp(&self) -> f32 {
        self.ime
            .inset_bottom_dp(self.lifecycle.window_metrics().scale)
    }

    fn request_file(&mut self, request: FileRequest) -> Result<FileRequestId, FileRequestError> {
        let id = self
            .file_requests
            .begin(request.target, request.mime_type)?;
        if let Err(err) = self.start_file_request(id, &request) {
            self.file_requests.abort(id);
            return Err(err);
        }
        Ok(id)
    }

    fn poll_file_result(&mut self) -> Option<FileResult> {
        self.file_requests.poll()
    }

    fn open_pdf(&mut self) -> Result<PdfId, PdfError> {
        let doc = self.pdf_requests.begin_open()?;
        if let Err(err) = self.start_pdf(doc, None) {
            self.pdf_requests.abort(doc);
            self.remove_pdf_folder(doc.get());
            return Err(err);
        }
        Ok(doc)
    }

    fn request_pdf_page(&mut self, request: PdfPageRequest) -> Result<(), PdfError> {
        self.pdf_requests.request_page(request)?;
        self.send_pdf_page();
        if self.pdf_requests.in_progress().is_none() {
            // The page failed at once, and no result will wake the shell.
            self.schedule_update();
        }
        Ok(())
    }

    fn poll_pdf(&mut self) -> Option<PdfEvent> {
        // Here and not where the result arrives: see `deliver_pdf_result`.
        self.send_pdf_page();
        self.pdf_requests.poll()
    }

    fn close_pdf(&mut self, doc: PdfId) {
        if !self.pdf_requests.close(doc) {
            return;
        }
        #[cfg(target_os = "android")]
        if let Some(java) = self.runtime.as_ref().and_then(|rt| rt.java.as_ref()) {
            java.close_pdf(doc.get());
        }
        // A page still being drawn has its folder removed when it arrives.
        self.remove_pdf_folder(doc.get());
    }

    fn request_image(&mut self, source: ImageSource) -> Result<ImageRequestId, ImageRequestError> {
        let id = self.image_requests.begin(source)?;
        if let Err(err) = self.start_image_request(id, source, None) {
            self.image_requests.abort(id);
            self.remove_image_folder(id.get());
            return Err(err);
        }
        Ok(id)
    }

    fn poll_image(&mut self) -> Option<ImageResult> {
        self.image_requests.poll()
    }

    fn poll_incoming(&mut self) -> Option<Incoming> {
        self.incoming.poll()
    }

    fn poll_session(&mut self) -> Option<Result<SessionMessage, SessionError>> {
        self.sessions.pop()
    }

    fn write_address(&mut self, write: AddressWrite) -> Result<AddressWriteId, FileRequestError> {
        /// Of the process, so that a late result of an activity that ended is
        /// not taken for one of the next activity.
        static LAST_ID: AtomicU64 = AtomicU64::new(0);

        let Address::Content(to) = write.to else {
            return Err(FileRequestError::Unsupported);
        };
        let id = LAST_ID.fetch_add(1, Ordering::Relaxed) + 1;
        #[cfg(target_os = "android")]
        {
            let java = self.runtime.as_ref().and_then(|rt| rt.java.as_ref());
            let sent = java
                .zip(write.from.to_str())
                .is_some_and(|(java, from)| java.write_address(id, from, &to));
            if !sent {
                return Err(FileRequestError::Launch);
            }
        }
        #[cfg(not(target_os = "android"))]
        drop(to);
        Ok(AddressWriteId(id))
    }

    fn poll_address(&mut self) -> Option<AddressResult> {
        self.address_results.pop_front()
    }

    fn open_pdf_file(&mut self, file: &IncomingFile) -> Result<PdfId, PdfError> {
        let doc = self.pdf_requests.begin_open()?;
        if let Err(err) = self.start_pdf(doc, Some(file)) {
            self.pdf_requests.abort(doc);
            self.remove_pdf_folder(doc.get());
            return Err(err);
        }
        Ok(doc)
    }

    fn request_image_file(
        &mut self,
        file: &IncomingFile,
    ) -> Result<ImageRequestId, ImageRequestError> {
        let source = ImageSource::Received;
        let id = self.image_requests.begin(source)?;
        if let Err(err) = self.start_image_request(id, source, Some(file)) {
            self.image_requests.abort(id);
            self.remove_image_folder(id.get());
            return Err(err);
        }
        Ok(id)
    }
}

/// How the copy of a file at `path` ended, from the `code` and the `text` of
/// `IncomingBridge.java`.
fn received_copy(path: &std::path::Path, code: i32, text: &str) -> Incoming {
    if code != 0 {
        return Err(IncomingFailure::from_code(code, text));
    }
    let (mime, name) = text.split_once('\n').unwrap_or((text, ""));
    read_head(path)
        .map(|head| IncomingFile {
            kind: IncomingKind::of(mime, &head),
            name: name.to_owned(),
            path: path.to_path_buf(),
        })
        .map_err(|err| IncomingFailure::Other(err.to_string()))
}

/// The first bytes of the file at `path`, enough to know its kind.
fn read_head(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;

    let mut head = Vec::new();
    fs::File::open(path)?.take(1024).read_to_end(&mut head)?;
    Ok(head)
}

#[cfg(target_os = "android")]
mod native_entry {
    use std::collections::VecDeque;
    use std::ffi::{CStr, OsStr, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::ptr::null_mut;
    use std::sync::{Arc, Condvar, Mutex, Weak};
    use std::thread;

    use super::AndroidPlatform;
    use super::egl::{AndroidEglContext, SharedGl, SurfaceSyncAction};
    use super::ffi::{
        AAssetManager, AInputQueue, ALooper, ANativeActivity, ANativeWindow, ARect, AndroidLib,
        JNIEnv, JavaVM,
    };
    use super::images::{pack_size, target_size};
    use super::ime::ImeEvent;
    use super::jni::{self, JObject, JavaActivity, NativeMethod};
    use super::lifecycle::{AppCmd, ContentRect};
    use super::storage::{AndroidPaths, FileOutcome};
    use crate::platform::{CloseState, Platform};

    const LOOPER_ID_INPUT: c_int = 1;

    /// Live NDK runtime attached to [`AndroidPlatform`] when launched from
    /// [`ANativeActivity_onCreate`].
    pub(super) struct NativeRuntime {
        bridge: Arc<NativeAppBridge>,
        android: AndroidLib,
        looper: *mut ALooper,
        /// Soft-keyboard calls into `DrawActivity`; gone after `Destroy`.
        pub(super) java: Option<JavaActivity>,
        pub(super) shared_gl: Option<SharedGl>,
        active_window: *mut ANativeWindow,
        active_input_queue: *mut AInputQueue,
    }

    impl std::fmt::Debug for NativeRuntime {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("NativeRuntime")
                .field("has_gl", &self.shared_gl.is_some())
                .finish_non_exhaustive()
        }
    }

    impl Drop for NativeRuntime {
        fn drop(&mut self) {
            if let Some(gl) = self.shared_gl.as_ref() {
                gl.detach_window();
            }
            if !self.active_input_queue.is_null() {
                // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
                // SAFETY: `active_input_queue` is detached before exit.
                unsafe { self.android.detach_input_queue(self.active_input_queue) };
                self.active_input_queue = null_mut();
            }
            self.active_window = null_mut();
            let mut state = self
                .bridge
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.looper = None;
            state.wake_fn = None;
            state.exited = true;
            self.bridge.condvar.notify_all();
        }
    }

    /// Raw NDK pointer synchronized across the Java UI and Rust app threads by
    /// [`NativeAppBridge`]'s mutex and `Condvar` handshakes.
    struct SendPtr<T>(*mut T);

    impl<T> Clone for SendPtr<T> {
        fn clone(&self) -> Self {
            *self
        }
    }

    impl<T> Copy for SendPtr<T> {}

    // TEST: android_platform_pure_harness_implements_platform_trait
    // SAFETY: NDK pointers are never dereferenced concurrently; callbacks
    // wait on the bridge `Condvar` before Android destroys any native handle.
    unsafe impl<T> Send for SendPtr<T> {}

    /// Bridge of the current activity, for the keyboard and file callbacks:
    /// they carry no `ANativeActivity`, and may arrive after it is gone.
    static IME_BRIDGE: Mutex<Option<Weak<NativeAppBridge>>> = Mutex::new(None);

    fn push_ime_event(event: ImeEvent) {
        push_to_current(NativeCmd::Ime(event));
    }

    /// Queues `cmd` for the current activity, if there is one.
    fn push_to_current(cmd: NativeCmd) {
        let bridge = IME_BRIDGE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .and_then(Weak::upgrade);
        if let Some(bridge) = bridge {
            bridge.push(cmd);
        }
    }

    // TEST: file_outcome_from_code_maps_every_code
    unsafe extern "C" fn file_result(
        env: *mut JNIEnv,
        _class: JObject,
        id: i64,
        outcome: i32,
        text: JObject,
    ) {
        // TEST: file_outcome_from_code_maps_every_code
        // SAFETY: called by the Java VM with this thread's `env` and a string.
        let text = unsafe { jni::read_string(env, text) };
        push_to_current(NativeCmd::FileResult {
            // No request has the id 0.
            id: u64::try_from(id).unwrap_or(0),
            outcome: FileOutcome::from_code(outcome, text),
        });
    }

    // TEST: failures_have_a_reason
    unsafe extern "C" fn image_result(
        env: *mut JNIEnv,
        _class: JObject,
        id: i64,
        code: i32,
        text: JObject,
    ) {
        // TEST: failures_have_a_reason
        // SAFETY: called by the Java VM with this thread's `env` and a string.
        let text = unsafe { jni::read_string(env, text) };
        push_to_current(NativeCmd::ImageResult {
            // No request has the id 0.
            id: u64::try_from(id).unwrap_or(0),
            code,
            text,
        });
    }

    // TEST: incoming_failures_have_a_reason
    unsafe extern "C" fn incoming_result(
        env: *mut JNIEnv,
        _class: JObject,
        id: i64,
        code: i32,
        text: JObject,
    ) {
        // TEST: incoming_failures_have_a_reason
        // SAFETY: called by the Java VM with this thread's `env` and a string.
        let text = unsafe { jni::read_string(env, text) };
        push_to_current(NativeCmd::Incoming {
            // A file with the id 0 is never taken.
            id: u64::try_from(id).unwrap_or(0),
            code,
            text,
        });
    }

    // TEST: android_session_bridge_checks_and_writes
    unsafe extern "C" fn session_message(
        env: *mut JNIEnv,
        _class: JObject,
        id: i64,
        version: i32,
        pdf_outcome: i32,
        pdf_text: JObject,
        fields: JObject,
    ) {
        // TEST: android_session_bridge_checks_and_writes
        // SAFETY: called by the Java VM with this thread's `env` and strings.
        let [pdf_text, fields] =
            [pdf_text, fields].map(|text| unsafe { jni::read_string(env, text) });
        push_to_current(NativeCmd::Session {
            // A message with the id 0 is never taken.
            id: u64::try_from(id).unwrap_or(0),
            version,
            pdf_outcome,
            pdf_text,
            fields,
        });
    }

    // TEST: android_session_bridge_checks_and_writes
    unsafe extern "C" fn session_written(
        env: *mut JNIEnv,
        _class: JObject,
        id: i64,
        error: JObject,
    ) {
        // TEST: android_session_bridge_checks_and_writes
        // SAFETY: called by the Java VM with this thread's `env` and a string.
        let error = unsafe { jni::read_string(env, error) };
        push_to_current(NativeCmd::SessionWritten {
            // No write has the id 0.
            id: u64::try_from(id).unwrap_or(0),
            error,
        });
    }

    /// Runs on the worker thread of `ImageBridge.java`, so it touches no state.
    // TEST: target_size_is_limited
    extern "C" fn image_target(_env: *mut JNIEnv, _class: JObject, width: i32, height: i32) -> i64 {
        pack_size(target_size(width, height))
    }

    // TEST: failures_have_a_reason
    unsafe extern "C" fn pdf_result(
        env: *mut JNIEnv,
        _class: JObject,
        doc: i64,
        code: i32,
        text: JObject,
    ) {
        // TEST: failures_have_a_reason
        // SAFETY: called by the Java VM with this thread's `env` and a string.
        let text = unsafe { jni::read_string(env, text) };
        push_to_current(NativeCmd::PdfResult {
            // No document has the id 0.
            doc: u64::try_from(doc).unwrap_or(0),
            code,
            text,
        });
    }

    // TEST: ime_commit_portuguese_accents_emits_chars_without_keys
    unsafe extern "C" fn ime_commit(env: *mut JNIEnv, _class: JObject, text: JObject) {
        // TEST: ime_commit_portuguese_accents_emits_chars_without_keys
        // SAFETY: called by the Java VM with this thread's `env` and a string.
        push_ime_event(ImeEvent::Commit(unsafe { jni::read_string(env, text) }));
    }

    // TEST: ime_compose_replaces_only_the_changed_tail
    unsafe extern "C" fn ime_compose(env: *mut JNIEnv, _class: JObject, text: JObject) {
        // TEST: ime_compose_replaces_only_the_changed_tail
        // SAFETY: called by the Java VM with this thread's `env` and a string.
        push_ime_event(ImeEvent::Compose(unsafe { jni::read_string(env, text) }));
    }

    extern "C" fn ime_finish_composing(_env: *mut JNIEnv, _class: JObject) {
        push_ime_event(ImeEvent::FinishComposing);
    }

    extern "C" fn ime_delete(_env: *mut JNIEnv, _class: JObject, before: i32, after: i32) {
        push_ime_event(ImeEvent::Delete {
            before: u32::try_from(before).unwrap_or(0),
            after: u32::try_from(after).unwrap_or(0),
        });
    }

    extern "C" fn ime_key(
        _env: *mut JNIEnv,
        _class: JObject,
        action: i32,
        keycode: i32,
        meta_state: i32,
    ) {
        push_ime_event(ImeEvent::Key {
            action,
            keycode,
            meta_state,
        });
    }

    extern "C" fn ime_inset(_env: *mut JNIEnv, _class: JObject, bottom_px: i32) {
        push_ime_event(ImeEvent::Inset { bottom_px });
    }

    extern "C" fn hardware_keyboard(_env: *mut JNIEnv, _class: JObject, attached: u8) {
        push_ime_event(ImeEvent::HardwareKeyboard {
            attached: attached != 0,
        });
    }

    /// Registers the keyboard and file callbacks of `DrawActivity` and points
    /// them at `bridge`.
    ///
    /// # Safety
    /// `activity` must be the valid activity of the running `onCreate`.
    // TEST: draw_activity_uses_only_stock_sdk_and_declares_natives
    unsafe fn register_ime(activity: *mut ANativeActivity, bridge: &Arc<NativeAppBridge>) {
        *IME_BRIDGE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::downgrade(bridge));
        let row = |name: &'static CStr, signature: &'static CStr, function| NativeMethod {
            name: name.as_ptr(),
            signature: signature.as_ptr(),
            function,
        };
        let text = c"(Ljava/lang/String;)V";
        let methods = [
            row(c"nativeImeCommit", text, ime_commit as *const c_void),
            row(c"nativeImeCompose", text, ime_compose as *const c_void),
            row(
                c"nativeImeFinishComposing",
                c"()V",
                ime_finish_composing as *const c_void,
            ),
            row(c"nativeImeDelete", c"(II)V", ime_delete as *const c_void),
            row(c"nativeImeKey", c"(III)V", ime_key as *const c_void),
            row(c"nativeImeInset", c"(I)V", ime_inset as *const c_void),
            row(
                c"nativeHardwareKeyboard",
                c"(Z)V",
                hardware_keyboard as *const c_void,
            ),
            row(
                c"nativeFileResult",
                c"(JILjava/lang/String;)V",
                file_result as *const c_void,
            ),
            row(
                c"nativePdfResult",
                c"(JILjava/lang/String;)V",
                pdf_result as *const c_void,
            ),
            row(
                c"nativeImageResult",
                c"(JILjava/lang/String;)V",
                image_result as *const c_void,
            ),
            row(
                c"nativeIncoming",
                c"(JILjava/lang/String;)V",
                incoming_result as *const c_void,
            ),
            row(
                c"nativeSession",
                c"(JIILjava/lang/String;Ljava/lang/String;)V",
                session_message as *const c_void,
            ),
            row(
                c"nativeSessionWritten",
                c"(JLjava/lang/String;)V",
                session_written as *const c_void,
            ),
            row(
                c"nativeImageTarget",
                c"(II)J",
                image_target as *const c_void,
            ),
        ];
        // TEST: draw_activity_uses_only_stock_sdk_and_declares_natives
        // SAFETY: caller guarantees `activity`, whose `env` is this thread's;
        // each function above matches its Java signature.
        let _ = unsafe { jni::register_natives((*activity).env, (*activity).clazz, &methods) };
    }

    enum NativeCmd {
        Lifecycle(AppCmd),
        /// `onPause`, which waits until the drawing is saved (ADR-T240-1).
        Pause {
            sync_seq: u64,
        },
        Ime(ImeEvent),
        /// How a file request ended (ADR-T242-1).
        FileResult {
            id: u64,
            outcome: FileOutcome,
        },
        /// A file of another app (ADR-T264-1).
        Incoming {
            id: u64,
            code: i32,
            text: String,
        },
        /// A message of a study session (ADR-T232-1).
        Session {
            id: u64,
            version: i32,
            pdf_outcome: i32,
            pdf_text: String,
            fields: String,
        },
        /// How a write to an address ended (ADR-T232-1).
        SessionWritten {
            id: u64,
            error: String,
        },
        /// How an image request ended (ADR-T258-1).
        ImageResult {
            id: u64,
            code: i32,
            text: String,
        },
        /// How the opening or a page of a PDF ended (ADR-T253-1).
        PdfResult {
            doc: u64,
            code: i32,
            text: String,
        },
        RedrawNeeded,
        InitWindow {
            window: SendPtr<ANativeWindow>,
            asset_manager: SendPtr<AAssetManager>,
        },
        TermWindow {
            sync_seq: u64,
        },
        WindowResized {
            window: SendPtr<ANativeWindow>,
        },
        ConfigChanged {
            asset_manager: SendPtr<AAssetManager>,
        },
        InputQueueCreated(SendPtr<AInputQueue>),
        InputQueueDestroyed {
            queue: SendPtr<AInputQueue>,
            sync_seq: u64,
        },
        Destroy {
            sync_seq: u64,
        },
    }

    struct BridgeState {
        commands: VecDeque<NativeCmd>,
        looper: Option<SendPtr<ALooper>>,
        // TEST: android_platform_pure_harness_implements_platform_trait
        wake_fn: Option<unsafe extern "C" fn(*mut ALooper)>,
        next_sync_seq: u64,
        acked_sync_seq: u64,
        exited: bool,
    }

    struct NativeAppBridge {
        state: Mutex<BridgeState>,
        condvar: Condvar,
    }

    impl NativeAppBridge {
        fn new() -> Self {
            Self {
                state: Mutex::new(BridgeState {
                    commands: VecDeque::new(),
                    looper: None,
                    wake_fn: None,
                    next_sync_seq: 0,
                    acked_sync_seq: 0,
                    exited: false,
                }),
                condvar: Condvar::new(),
            }
        }

        fn push(&self, cmd: NativeCmd) {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.commands.push_back(cmd);
            Self::wake_locked(&state);
            self.condvar.notify_all();
        }

        fn push_sync(&self, make_cmd: impl FnOnce(u64) -> NativeCmd) {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if state.exited {
                return;
            }
            state.next_sync_seq = state.next_sync_seq.saturating_add(1);
            let seq = state.next_sync_seq;
            state.commands.push_back(make_cmd(seq));
            Self::wake_locked(&state);
            self.condvar.notify_all();

            while !state.exited && state.acked_sync_seq < seq {
                state = self
                    .condvar
                    .wait(state)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        }

        fn ack_sync(&self, seq: u64) {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if seq > state.acked_sync_seq {
                state.acked_sync_seq = seq;
            }
            self.condvar.notify_all();
        }

        fn wake_locked(state: &BridgeState) {
            if let (Some(SendPtr(looper)), Some(wake)) = (state.looper, state.wake_fn)
                && !looper.is_null()
            {
                // TEST: android_platform_pure_harness_implements_platform_trait
                // SAFETY: `looper` and `wake` are registered by the app thread while
                // `AndroidLib` is alive and cleared under `self.state` before thread exit.
                unsafe { wake(looper) };
            }
        }
    }

    /// Reads an optional NUL-terminated C path pointer into a [`PathBuf`].
    ///
    /// # Safety
    /// If `ptr` is non-null, it must point to a valid NUL-terminated C string.
    // TEST: storage_paths_prefer_external_files_and_fallback_to_internal
    unsafe fn c_path_to_buf(ptr: *const c_char) -> Option<PathBuf> {
        if ptr.is_null() {
            return None;
        }
        // TEST: storage_paths_prefer_external_files_and_fallback_to_internal
        // SAFETY: caller guarantees `ptr` is a valid NUL-terminated string.
        let bytes = unsafe { CStr::from_ptr(ptr) }.to_bytes();
        if bytes.is_empty() {
            None
        } else {
            Some(PathBuf::from(OsStr::from_bytes(bytes)))
        }
    }

    /// Retrieves a borrowed reference to the [`Arc<NativeAppBridge>`] stored in
    /// `activity.instance`.
    ///
    /// # Safety
    /// `activity` must be a valid `ANativeActivity` pointer whose `instance`
    /// holds a pointer created by [`ANativeActivity_onCreate`] (or null).
    // TEST: android_platform_pure_harness_implements_platform_trait
    unsafe fn bridge_ref<'a>(activity: *mut ANativeActivity) -> Option<&'a Arc<NativeAppBridge>> {
        if activity.is_null() {
            return None;
        }
        // TEST: android_platform_pure_harness_implements_platform_trait
        // SAFETY: `activity` is non-null and valid for the duration of the callback.
        let instance = unsafe { (*activity).instance };
        if instance.is_null() {
            return None;
        }
        // TEST: android_platform_pure_harness_implements_platform_trait
        // SAFETY: `instance` was produced by `Box::into_raw(Box::new(Arc<NativeAppBridge>))`
        // and stays alive until `on_destroy` reclaims it.
        Some(unsafe { &*instance.cast::<Arc<NativeAppBridge>>() })
    }

    impl AndroidPlatform {
        /// Queries live `ANativeWindow` and `eglQuerySurface` pixel dimensions
        /// and reconciles them via [`Self::reconcile_surface`] (ADR-T234-1).
        ///
        /// Runs once per frame inside [`Platform::poll`] after NDK events are
        /// drained so `SharedGl::window_size()`, `WindowMetrics`, and
        /// `SafeInsets` always match the dequeued backbuffer.
        pub(super) fn sync_live_window_size(&mut self) {
            let (win_size, egl_size, has_window, has_gl) = {
                let Some(rt) = self.runtime.as_ref() else {
                    return;
                };
                let win_size = if rt.active_window.is_null() {
                    None
                } else {
                    // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
                    // SAFETY: `active_window` is live until `TermWindow`.
                    let size = unsafe { rt.android.window_size(rt.active_window) };
                    (size.0 > 0 && size.1 > 0).then_some(size)
                };
                let egl_size = rt.shared_gl.as_ref().and_then(SharedGl::query_surface_size);
                (
                    win_size,
                    egl_size,
                    !rt.active_window.is_null(),
                    rt.shared_gl.is_some(),
                )
            };

            match self.reconcile_surface(win_size, egl_size) {
                SurfaceSyncAction::Steady => {}
                SurfaceSyncAction::Present { size, .. } => {
                    if let Some(gl) = self.runtime.as_ref().and_then(|rt| rt.shared_gl.as_ref()) {
                        gl.set_window_size(size);
                    }
                }
                SurfaceSyncAction::RecreateSurface { target_size } => {
                    if !has_window || !has_gl {
                        return;
                    }
                    let queried = {
                        let Some(rt) = self.runtime.as_ref() else {
                            return;
                        };
                        let Some(gl) = rt.shared_gl.as_ref() else {
                            return;
                        };
                        // TEST: regression_t234_repeated_rotations_recreate_surface_bounded_without_seam
                        // SAFETY: `active_window` is live until `TermWindow`.
                        unsafe { gl.recreate_window_surface(rt.active_window, &rt.android) }
                            .ok()
                            .flatten()
                    };
                    self.resize.on_surface_recreated(queried);
                    let follow_up = self.reconcile_surface(Some(target_size), queried);
                    let active = match follow_up {
                        SurfaceSyncAction::Present { size, .. } => Some(size),
                        SurfaceSyncAction::Steady | SurfaceSyncAction::RecreateSurface { .. } => {
                            queried
                        }
                    };
                    if let Some(size) = active
                        && let Some(gl) = self.runtime.as_ref().and_then(|rt| rt.shared_gl.as_ref())
                    {
                        gl.set_window_size(size);
                    }
                }
            }
        }

        /// Polls the NDK `ALooper`, drains `AInputQueue`, and applies any
        /// queued `NativeActivity` lifecycle commands.
        pub(super) fn pump_native(&mut self, timeout_ms: i32) {
            let Some(mut rt) = self.runtime.take() else {
                return;
            };
            // The shell flushed right after it took the request, so the
            // drawing of a held pause is on disk by now.
            if let Some(seq) = self.pause_ack.release(self.flush_autosave) {
                rt.bridge.ack_sync(seq);
            }
            let ident = rt.android.looper_poll_once(timeout_ms);
            if ident == LOOPER_ID_INPUT && !rt.active_input_queue.is_null() {
                let mut raw_events = Vec::new();
                let mut batches = Vec::new();
                // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
                // SAFETY: `active_input_queue` is attached to this thread's looper and
                // stays live until `InputQueueDestroyed` finishes its `Condvar` handshake.
                unsafe {
                    rt.android.drain_input_queue(
                        rt.active_input_queue,
                        &mut raw_events,
                        &mut batches,
                        &mut self.back,
                    );
                }
                self.events.extend(raw_events);
                self.motion_batches.extend(batches);
            }

            let pending: Vec<NativeCmd> = {
                let mut state = rt
                    .bridge
                    .state
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                state.commands.drain(..).collect()
            };

            for cmd in pending {
                match cmd {
                    NativeCmd::Lifecycle(app_cmd) => {
                        let _ = self.push_cmd(app_cmd);
                    }
                    NativeCmd::Pause { sync_seq } => {
                        let _ = self.push_cmd(AppCmd::Pause);
                        self.pause_ack.park(sync_seq);
                    }
                    NativeCmd::Ime(event) => {
                        self.push_ime(event);
                        self.schedule_update();
                    }
                    NativeCmd::FileResult { id, outcome } => {
                        self.deliver_file_result(id, outcome);
                    }
                    NativeCmd::Incoming { id, code, text } => {
                        self.deliver_incoming(id, code, &text);
                    }
                    NativeCmd::Session {
                        id,
                        version,
                        pdf_outcome,
                        pdf_text,
                        fields,
                    } => {
                        self.deliver_session(id, version, pdf_outcome, &pdf_text, &fields);
                    }
                    NativeCmd::SessionWritten { id, error } => {
                        self.deliver_address_result(id, &error);
                    }
                    NativeCmd::ImageResult { id, code, text } => {
                        self.deliver_image_result(id, code, &text);
                    }
                    NativeCmd::PdfResult { doc, code, text } => {
                        self.deliver_pdf_result(doc, code, &text);
                    }
                    NativeCmd::RedrawNeeded => {
                        let _ = self.push_cmd(AppCmd::RedrawNeeded);
                    }
                    NativeCmd::InitWindow {
                        window: SendPtr(window),
                        asset_manager: SendPtr(asset_manager),
                    } => {
                        rt.active_window = window;
                        if !window.is_null() {
                            // TEST: lifecycle_create_start_resume_init_window_becomes_active
                            // SAFETY: `window` and `asset_manager` are live until `TermWindow` / `Destroy`.
                            let (width_px, height_px) = unsafe { rt.android.window_size(window) };
                            // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
                            // SAFETY: `asset_manager` is valid for the activity's lifetime.
                            let density_dpi = unsafe { rt.android.density_dpi(asset_manager) };
                            let mut active_size = (width_px, height_px);
                            if let Some(gl) = rt.shared_gl.as_ref() {
                                // TEST: egl_surface_term_and_reinit_marks_device_lost_once
                                // SAFETY: `window` stays valid until `detach_window` runs on `TermWindow`.
                                if unsafe { gl.attach_window(window, &rt.android) }.is_ok()
                                    && let Some(egl_sz) = gl.query_surface_size()
                                {
                                    active_size = egl_sz;
                                }
                                gl.set_window_size(active_size);
                            }
                            let _ = self.push_cmd(AppCmd::InitWindow {
                                width_px: active_size.0,
                                height_px: active_size.1,
                                density_dpi,
                            });
                        }
                    }
                    NativeCmd::TermWindow { sync_seq } => {
                        if let Some(gl) = rt.shared_gl.as_ref() {
                            gl.detach_window();
                        }
                        rt.active_window = null_mut();
                        let _ = self.push_cmd(AppCmd::TermWindow);
                        rt.bridge.ack_sync(sync_seq);
                    }
                    NativeCmd::WindowResized {
                        window: SendPtr(window),
                    } => {
                        if !window.is_null() {
                            rt.active_window = window;
                            self.schedule_update();
                        }
                    }
                    NativeCmd::ConfigChanged {
                        asset_manager: SendPtr(asset_manager),
                    } => {
                        // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
                        // SAFETY: `asset_manager` is valid for the activity's lifetime.
                        let density_dpi = unsafe { rt.android.density_dpi(asset_manager) };
                        let _ = self.push_cmd(AppCmd::ConfigChanged {
                            width_px: 0,
                            height_px: 0,
                            density_dpi,
                        });
                        self.schedule_update();
                    }
                    NativeCmd::InputQueueCreated(SendPtr(queue)) => {
                        if !queue.is_null() && !rt.looper.is_null() {
                            // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
                            // SAFETY: `queue` and `looper` are valid, live NDK handles.
                            unsafe {
                                rt.android
                                    .attach_input_queue(queue, rt.looper, LOOPER_ID_INPUT);
                            }
                            rt.active_input_queue = queue;
                        }
                    }
                    NativeCmd::InputQueueDestroyed {
                        queue: SendPtr(queue),
                        sync_seq,
                    } => {
                        if !queue.is_null() {
                            // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
                            // SAFETY: `queue` is live until this handshake completes.
                            unsafe { rt.android.detach_input_queue(queue) };
                        }
                        if rt.active_input_queue == queue {
                            rt.active_input_queue = null_mut();
                        }
                        rt.bridge.ack_sync(sync_seq);
                    }
                    NativeCmd::Destroy { sync_seq } => {
                        if let Some(gl) = rt.shared_gl.as_ref() {
                            gl.detach_window();
                        }
                        if !rt.active_input_queue.is_null() {
                            // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
                            // SAFETY: `active_input_queue` is detached before exit.
                            unsafe { rt.android.detach_input_queue(rt.active_input_queue) };
                            rt.active_input_queue = null_mut();
                        }
                        rt.active_window = null_mut();
                        // The activity reference dies with this handshake.
                        rt.java = None;
                        let _ = self.push_cmd(AppCmd::Destroy);
                        rt.bridge.ack_sync(sync_seq);
                    }
                }
            }
            self.runtime = Some(rt);
        }
    }

    #[cfg(not(test))]
    // TEST: android_platform_pure_harness_implements_platform_trait
    unsafe extern "Rust" {
        fn __draw_android_main(platform: AndroidPlatform);
    }

    fn run_app_thread(
        bridge: &Arc<NativeAppBridge>,
        initial_paths: Option<AndroidPaths>,
        vm: SendPtr<JavaVM>,
        activity: SendPtr<c_void>,
    ) {
        let Ok(android) = AndroidLib::load() else {
            let mut state = bridge
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.exited = true;
            bridge.condvar.notify_all();
            return;
        };

        let looper = android.looper_prepare();
        {
            let mut state = bridge
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.looper = Some(SendPtr(looper));
            state.wake_fn = Some(android.looper_wake_fn());
        }

        let shared_gl = AndroidEglContext::new()
            .ok()
            .map(|ctx| SharedGl::new(ctx, (0, 0)));

        let mut platform = AndroidPlatform::new();
        platform.set_edge_to_edge_insets(true);
        if let Some(paths) = initial_paths {
            platform.set_paths(paths);
        }
        platform.runtime = Some(Box::new(NativeRuntime {
            bridge: Arc::clone(bridge),
            android,
            looper,
            // TEST: draw_activity_uses_only_stock_sdk_and_declares_natives
            // SAFETY: the VM outlives the process's threads, and the activity
            // reference is valid until the `Destroy` handshake drops this.
            java: unsafe { JavaActivity::attach(vm.0, activity.0) },
            shared_gl,
            active_window: null_mut(),
            active_input_queue: null_mut(),
        }));
        let _ = platform.push_cmd(AppCmd::Create);

        // Wait for the first `ANativeWindow` surface before initializing GlGpu.
        while platform.close_state() == CloseState::Open {
            let ready = platform
                .shared_gl()
                .is_some_and(|gl| gl.has_surface() && gl.window_size().0 > 0);
            if ready && !platform.paused() {
                break;
            }
            platform.pump_native(-1);
        }

        if platform.close_state() == CloseState::Open {
            #[cfg(not(test))]
            // TEST: android_platform_pure_harness_implements_platform_trait
            // SAFETY: `__draw_android_main` is defined in the `draw` cdylib crate
            // linked into `libdraw.so` alongside `draw-sys`.
            unsafe {
                __draw_android_main(platform);
            }
        }
    }

    // TEST: android_platform_pure_harness_implements_platform_trait
    unsafe extern "C" fn on_start(activity: *mut ANativeActivity) {
        // TEST: android_platform_pure_harness_implements_platform_trait
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push(NativeCmd::Lifecycle(AppCmd::Start));
        }
    }

    // TEST: android_platform_pure_harness_implements_platform_trait
    unsafe extern "C" fn on_resume(activity: *mut ANativeActivity) {
        // TEST: android_platform_pure_harness_implements_platform_trait
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push(NativeCmd::Lifecycle(AppCmd::Resume));
        }
    }

    // TEST: lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering
    unsafe extern "C" fn on_save_instance_state(
        activity: *mut ANativeActivity,
        out_len: *mut usize,
    ) -> *mut c_void {
        if !out_len.is_null() {
            // TEST: lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering
            // SAFETY: `NativeActivity` passes a valid writable `out_len` pointer.
            unsafe { *out_len = 0 };
        }
        // TEST: lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push(NativeCmd::Lifecycle(AppCmd::SaveState));
        }
        null_mut()
    }

    // TEST: lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering
    unsafe extern "C" fn on_pause(activity: *mut ANativeActivity) {
        // TEST: lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push_sync(|sync_seq| NativeCmd::Pause { sync_seq });
        }
    }

    // TEST: lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering
    unsafe extern "C" fn on_stop(activity: *mut ANativeActivity) {
        // TEST: lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push(NativeCmd::Lifecycle(AppCmd::Stop));
        }
    }

    // TEST: lifecycle_destroy_sets_session_ending_and_flushes_autosave
    unsafe extern "C" fn on_destroy(activity: *mut ANativeActivity) {
        if activity.is_null() {
            return;
        }
        // TEST: lifecycle_destroy_sets_session_ending_and_flushes_autosave
        // SAFETY: `activity` is valid and `on_destroy` is the final callback.
        let instance = unsafe { (*activity).instance };
        if instance.is_null() {
            return;
        }
        // TEST: lifecycle_destroy_sets_session_ending_and_flushes_autosave
        // SAFETY: `instance` was allocated with `Box::into_raw` in `ANativeActivity_onCreate`
        // and is reclaimed once here.
        let bridge = unsafe { Box::from_raw(instance.cast::<Arc<NativeAppBridge>>()) };
        // TEST: lifecycle_destroy_sets_session_ending_and_flushes_autosave
        // SAFETY: clearing `instance` prevents any subsequent use after free.
        unsafe { (*activity).instance = null_mut() };
        bridge.push_sync(|sync_seq| NativeCmd::Destroy { sync_seq });
    }

    // TEST: lifecycle_focus_changes_emit_focus_events_without_destroying_surface
    unsafe extern "C" fn on_window_focus_changed(activity: *mut ANativeActivity, focused: c_int) {
        // TEST: lifecycle_focus_changes_emit_focus_events_without_destroying_surface
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            let cmd = if focused != 0 {
                AppCmd::GainedFocus
            } else {
                AppCmd::LostFocus
            };
            bridge.push(NativeCmd::Lifecycle(cmd));
        }
    }

    // TEST: lifecycle_create_start_resume_init_window_becomes_active
    unsafe extern "C" fn on_native_window_created(
        activity: *mut ANativeActivity,
        window: *mut ANativeWindow,
    ) {
        // TEST: lifecycle_create_start_resume_init_window_becomes_active
        // SAFETY: invoked by `NativeActivity` with valid `activity` and `window` pointers.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            // TEST: lifecycle_create_start_resume_init_window_becomes_active
            // SAFETY: `activity` is non-null and valid.
            let asset_manager = unsafe { (*activity).asset_manager };
            bridge.push(NativeCmd::InitWindow {
                window: SendPtr(window),
                asset_manager: SendPtr(asset_manager),
            });
        }
    }

    // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
    unsafe extern "C" fn on_native_window_resized(
        activity: *mut ANativeActivity,
        window: *mut ANativeWindow,
    ) {
        // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
        // SAFETY: invoked by `NativeActivity` with valid `activity` and `window` pointers.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push(NativeCmd::WindowResized {
                window: SendPtr(window),
            });
        }
    }

    // TEST: lifecycle_create_start_resume_init_window_becomes_active
    unsafe extern "C" fn on_native_window_redraw_needed(
        activity: *mut ANativeActivity,
        _window: *mut ANativeWindow,
    ) {
        // TEST: lifecycle_create_start_resume_init_window_becomes_active
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push(NativeCmd::RedrawNeeded);
        }
    }

    // TEST: egl_surface_term_and_reinit_marks_device_lost_once
    unsafe extern "C" fn on_native_window_destroyed(
        activity: *mut ANativeActivity,
        _window: *mut ANativeWindow,
    ) {
        // TEST: egl_surface_term_and_reinit_marks_device_lost_once
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push_sync(|sync_seq| NativeCmd::TermWindow { sync_seq });
        }
    }

    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    unsafe extern "C" fn on_input_queue_created(
        activity: *mut ANativeActivity,
        queue: *mut AInputQueue,
    ) {
        // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
        // SAFETY: invoked by `NativeActivity` with valid `activity` and `queue` pointers.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push(NativeCmd::InputQueueCreated(SendPtr(queue)));
        }
    }

    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    unsafe extern "C" fn on_input_queue_destroyed(
        activity: *mut ANativeActivity,
        queue: *mut AInputQueue,
    ) {
        // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
        // SAFETY: invoked by `NativeActivity` with valid `activity` and `queue` pointers.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push_sync(|sync_seq| NativeCmd::InputQueueDestroyed {
                queue: SendPtr(queue),
                sync_seq,
            });
        }
    }

    // TEST: lifecycle_safe_insets_from_content_rect_scales_and_clamps
    unsafe extern "C" fn on_content_rect_changed(
        activity: *mut ANativeActivity,
        rect: *const ARect,
    ) {
        if rect.is_null() {
            return;
        }
        // TEST: lifecycle_safe_insets_from_content_rect_scales_and_clamps
        // SAFETY: `rect` is non-null and valid for the duration of the callback.
        let r = unsafe { *rect };
        // TEST: lifecycle_safe_insets_from_content_rect_scales_and_clamps
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push(NativeCmd::Lifecycle(AppCmd::ContentRectChanged(
                ContentRect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                },
            )));
        }
    }

    // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
    unsafe extern "C" fn on_configuration_changed(activity: *mut ANativeActivity) {
        // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
            // SAFETY: `activity` is non-null and valid.
            let asset_manager = unsafe { (*activity).asset_manager };
            bridge.push(NativeCmd::ConfigChanged {
                asset_manager: SendPtr(asset_manager),
            });
        }
    }

    // TEST: lifecycle_low_memory_requests_cache_trim_only
    unsafe extern "C" fn on_low_memory(activity: *mut ANativeActivity) {
        // TEST: lifecycle_low_memory_requests_cache_trim_only
        // SAFETY: invoked by `NativeActivity` with a valid `activity` pointer.
        if let Some(bridge) = unsafe { bridge_ref(activity) } {
            bridge.push(NativeCmd::Lifecycle(AppCmd::LowMemory));
        }
    }

    /// Entry point invoked by `android.app.NativeActivity` when `libdraw.so` is
    /// loaded.
    ///
    /// # Safety
    /// Called by Android's `NativeActivity` C glue with a valid, non-null
    /// `activity` pointer whose `callbacks` field is writable for the lifetime
    /// of the activity.
    // TEST: android_platform_pure_harness_implements_platform_trait
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn ANativeActivity_onCreate(
        activity: *mut ANativeActivity,
        _saved_state: *mut c_void,
        _saved_state_size: usize,
    ) {
        if activity.is_null() {
            return;
        }
        // TEST: android_platform_pure_harness_implements_platform_trait
        // SAFETY: caller guarantees `activity` is a valid, non-null `ANativeActivity`.
        let callbacks = unsafe { (*activity).callbacks };
        if callbacks.is_null() {
            return;
        }

        // TEST: storage_paths_prefer_external_files_and_fallback_to_internal
        // SAFETY: `activity`'s data path pointers are either null or valid NUL-terminated strings.
        let external = unsafe { c_path_to_buf((*activity).external_data_path) };
        // TEST: storage_paths_prefer_external_files_and_fallback_to_internal
        // SAFETY: `activity`'s data path pointers are either null or valid NUL-terminated strings.
        let internal = unsafe { c_path_to_buf((*activity).internal_data_path) };
        let initial_paths =
            AndroidPaths::from_activity_dirs(external.as_deref(), internal.as_deref()).ok();

        let bridge = Arc::new(NativeAppBridge::new());
        let boxed = Box::new(Arc::clone(&bridge));
        // TEST: android_platform_pure_harness_implements_platform_trait
        // SAFETY: `activity` and `callbacks` are valid and writable during `onCreate`.
        unsafe {
            (*activity).instance = Box::into_raw(boxed).cast();
            (*callbacks).on_start = Some(on_start);
            (*callbacks).on_resume = Some(on_resume);
            (*callbacks).on_save_instance_state = Some(on_save_instance_state);
            (*callbacks).on_pause = Some(on_pause);
            (*callbacks).on_stop = Some(on_stop);
            (*callbacks).on_destroy = Some(on_destroy);
            (*callbacks).on_window_focus_changed = Some(on_window_focus_changed);
            (*callbacks).on_native_window_created = Some(on_native_window_created);
            (*callbacks).on_native_window_resized = Some(on_native_window_resized);
            (*callbacks).on_native_window_redraw_needed = Some(on_native_window_redraw_needed);
            (*callbacks).on_native_window_destroyed = Some(on_native_window_destroyed);
            (*callbacks).on_input_queue_created = Some(on_input_queue_created);
            (*callbacks).on_input_queue_destroyed = Some(on_input_queue_destroyed);
            (*callbacks).on_content_rect_changed = Some(on_content_rect_changed);
            (*callbacks).on_configuration_changed = Some(on_configuration_changed);
            (*callbacks).on_low_memory = Some(on_low_memory);
        }

        // TEST: draw_activity_uses_only_stock_sdk_and_declares_natives
        // SAFETY: `activity` is valid during `onCreate`.
        let (vm, clazz) = unsafe {
            register_ime(activity, &bridge);
            (SendPtr((*activity).vm), SendPtr((*activity).clazz))
        };

        let thread_bridge = Arc::clone(&bridge);
        if thread::Builder::new()
            .name("draw-android".to_owned())
            .spawn(move || run_app_thread(&thread_bridge, initial_paths, vm, clazz))
            .is_err()
        {
            let mut state = bridge
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.exited = true;
            bridge.condvar.notify_all();
        }
    }
}

#[cfg(target_os = "android")]
pub use native_entry::ANativeActivity_onCreate;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::images::{
        ImageFailure, ImageOutcome, ImageRequestError, ImageRequestId, ImageResult, ImageSource,
        PickedImage,
    };
    use super::lifecycle::{AppCmd, ContentRect, SafeInsets, SurfaceAction};
    use super::pdf::{PdfError, PdfEvent, PdfFailure, PdfId, PdfPageRequest, PdfScale};
    use super::storage::{
        FileOutcome, FileRequest, FileRequestError, FileResult, FileTarget, SafMimeType,
    };
    use super::*;
    use crate::platform::{CloseState, Platform, RawEvent};

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn assert_implements_platform<P: Platform>(_platform: &P) {}

    #[test]
    fn pause_ack_waits_for_the_next_turn() {
        // Arrange
        let mut ack = PauseAck::default();
        assert_eq!(ack.release(false), None);

        // Act: two pauses in one pump; the higher number covers both.
        ack.park(4);
        ack.park(3);

        // Assert: held until the shell has taken the flush request.
        assert_eq!(ack.release(true), None);
        assert_eq!(ack.release(true), None);
        assert_eq!(ack.release(false), Some(4));
        assert_eq!(ack.release(false), None);
    }

    /// The source of the function that starts with `head`, up to `end`.
    fn source_of(head: &str, end: &str) -> &'static str {
        let source = include_str!("mod.rs");
        let code = source.split("\nmod tests {").next().unwrap_or(source);
        let body = code
            .split(head)
            .nth(1)
            .unwrap_or_else(|| panic!("no {head}"));
        body.split(end).next().unwrap_or(body)
    }

    #[test]
    fn on_pause_blocks_until_the_pause_is_acknowledged() {
        // Arrange: this code only compiles for Android, so read it.
        let on_pause = source_of("fn on_pause(", "extern \"C\" fn");
        let pump = source_of("fn pump_native(", "looper_poll_once(");

        // Act, Assert: the answer goes out before the next sleep.
        assert!(on_pause.contains("push_sync("), "{on_pause}");
        assert!(pump.contains(".release("), "{pump}");
        assert!(pump.contains("ack_sync("), "{pump}");
    }

    #[test]
    fn adr_t229_1_exists_and_records_platform_contract() {
        // Arrange
        let adr_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/decisions/ADR-T229-1 Android Platform backend and lifecycle.md");

        // Act
        let text = fs::read_to_string(&adr_path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", adr_path.display()));

        // Assert
        assert!(text.contains("id: ADR-T229-1"));
        assert!(text.contains("status: accepted"));
        assert!(text.contains("NativeActivity"));
        assert!(text.contains("libandroid.so"));
        assert!(text.contains("libEGL.so"));
        assert!(text.contains("GlContext"));
        assert!(text.contains("take_device_lost"));
        assert!(text.contains("Storage Access Framework"));
        assert!(text.contains("// SAFETY:"));
        assert!(text.contains("// TEST:"));
    }

    #[test]
    fn android_platform_pure_harness_implements_platform_trait() {
        // Arrange
        let mut platform = AndroidPlatform::new();
        assert_implements_platform(&platform);
        assert!(platform.paused());
        assert_eq!(platform.close_state(), CloseState::Open);

        // Act: bring the activity up with a window, insets, and focus.
        let _ = platform.push_cmd(AppCmd::Create);
        let _ = platform.push_cmd(AppCmd::Start);
        let _ = platform.push_cmd(AppCmd::Resume);
        let init = platform.push_cmd(AppCmd::InitWindow {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });
        let _ = platform.push_cmd(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 36,
            right: 1920,
            bottom: 1128,
        }));
        let _ = platform.push_cmd(AppCmd::GainedFocus);

        let mut events = Vec::new();
        platform.poll(&mut events);

        // Assert: active, metrics computed, events queued in order, clipboard works.
        assert_eq!(init.surface, SurfaceAction::Create);
        assert!(!platform.paused());
        assert!(!platform.take_device_lost());
        let metrics = platform.window();
        assert!(approx_eq(metrics.scale, 1.5));
        assert!(approx_eq(metrics.width, 1280.0));
        assert!(approx_eq(metrics.height, 800.0));

        let insets: SafeInsets = platform.safe_insets();
        assert!(approx_eq(insets.top, 24.0));
        assert!(approx_eq(insets.bottom, 48.0));
        assert!(approx_eq(insets.left, 0.0));
        assert!(approx_eq(insets.right, 0.0));

        assert_eq!(events.len(), 2);
        assert!(matches!(events[0], RawEvent::Resize(_)));
        assert_eq!(events[1], RawEvent::Focus(true));

        platform.set_clipboard_text("x^2 + y^2");
        assert_eq!(platform.clipboard_text().as_deref(), Some("x^2 + y^2"));

        // Act: pause, destroy window, re-init window, then destroy session.
        let pause = platform.push_cmd(AppCmd::Pause);
        let term = platform.push_cmd(AppCmd::TermWindow);
        let _ = platform.push_cmd(AppCmd::Resume);
        let _ = platform.push_cmd(AppCmd::InitWindow {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });
        assert!(pause.flush_autosave);
        assert_eq!(term.surface, SurfaceAction::Destroy);
        assert!(platform.take_device_lost());
        assert!(!platform.take_device_lost());

        let destroy = platform.push_cmd(AppCmd::Destroy);
        assert!(destroy.flush_autosave);
        assert!(platform.paused());
        assert_eq!(platform.close_state(), CloseState::SessionEnding);
    }

    #[test]
    fn adr_t236_1_exists_and_records_ime_contract() {
        // Arrange
        let adr_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/decisions/ADR-T236-1 Android IME bridge and TeX accessory bar.md");

        // Act
        let text = fs::read_to_string(&adr_path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", adr_path.display()));

        // Assert
        for required in [
            "id: ADR-T236-1",
            "status: accepted",
            "DrawActivity",
            "BaseInputConnection",
            "RegisterNatives",
            "ImeState",
            "set_ime_visible",
            "restart_ime",
            "ime_inset_bottom_dp",
            "ImeSync",
        ] {
            assert!(
                text.contains(required),
                "ADR-T236-1 missing required token `{required}`"
            );
        }
    }

    /// T245 AC-1: every press of Back is handed over once, and none is input.
    #[test]
    fn android_platform_hands_back_over_once_per_press() {
        use super::keymap::{AKEY_EVENT_ACTION_DOWN, AKEY_EVENT_ACTION_UP, AKEYCODE_BACK};

        // Arrange
        let mut platform = AndroidPlatform::new();
        let mut events = Vec::new();
        platform.poll(&mut events);
        events.clear();
        assert!(!platform.take_back());

        // Act
        for action in [
            AKEY_EVENT_ACTION_DOWN,
            AKEY_EVENT_ACTION_UP,
            AKEY_EVENT_ACTION_DOWN,
            AKEY_EVENT_ACTION_UP,
        ] {
            platform.push_key(action, AKEYCODE_BACK, 0, 0);
        }
        platform.poll(&mut events);

        // Assert
        assert_eq!(events, []);
        assert!(platform.take_back());
        assert!(platform.take_back());
        assert!(!platform.take_back());
    }

    #[test]
    fn android_platform_ime_events_and_inset_reach_the_platform() {
        use super::ime::ImeEvent;

        // Arrange: 240 dpi, so 1.5 physical pixels per dp.
        let mut platform = AndroidPlatform::new();
        for cmd in [
            AppCmd::Create,
            AppCmd::Start,
            AppCmd::Resume,
            AppCmd::InitWindow {
                width_px: 1920,
                height_px: 1200,
                density_dpi: 240,
            },
        ] {
            let _ = platform.push_cmd(cmd);
        }
        let mut events = Vec::new();
        platform.poll(&mut events);
        events.clear();
        let typed = |events: &[RawEvent]| -> String {
            events
                .iter()
                .filter_map(|e| {
                    if let RawEvent::Char { ch, .. } = e {
                        Some(*ch)
                    } else {
                        None
                    }
                })
                .collect()
        };

        // Act / Assert: hidden, a late commit types nothing.
        platform.push_ime(ImeEvent::Commit("x".to_owned()));
        platform.poll(&mut events);
        assert_eq!(events, []);

        // Shown, text arrives through poll and the height in dp.
        platform.set_ime_visible(true);
        platform.push_ime(ImeEvent::Compose("çã".to_owned()));
        platform.push_ime(ImeEvent::Inset { bottom_px: 450 });
        platform.poll(&mut events);
        assert_eq!(typed(&events), "çã");
        assert!(approx_eq(platform.ime_inset_bottom_dp(), 300.0));
        assert!(approx_eq(platform.safe_insets().bottom, 0.0));

        // A restart ends the composition, so the same text is typed again.
        events.clear();
        platform.restart_ime();
        platform.push_ime(ImeEvent::Commit("çã".to_owned()));
        platform.poll(&mut events);
        assert_eq!(typed(&events), "çã");
    }

    /// An empty folder for one test, removed when the value goes away.
    struct TempRoot(std::path::PathBuf);

    impl TempRoot {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("draw-T242-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap_or_else(|err| panic!("{}: {err}", root.display()));
            Self(root)
        }

        /// Storage paths with `root` as the files folder of the app.
        fn paths(root: &Path) -> AndroidPaths {
            AndroidPaths::from_activity_dirs(Some(root), None)
                .unwrap_or_else(|err| panic!("{}: {err}", root.display()))
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn png_request(target: FileTarget, bytes: &[u8]) -> FileRequest {
        FileRequest {
            target,
            name: "graph.png".to_owned(),
            mime_type: SafMimeType::PngImage,
            bytes: bytes.to_vec(),
        }
    }

    /// The names of the files in `dir`; none when it does not exist.
    fn names_in(dir: &Path) -> Vec<String> {
        fs::read_dir(dir).map_or_else(
            |_| Vec::new(),
            |entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            },
        )
    }

    /// T242 AC-1: the bytes wait in the outbox until the result arrives.
    #[test]
    fn file_request_writes_the_outbox_file_and_removes_it() {
        // Arrange: a file left there by an earlier run.
        let root = TempRoot::new("outbox");
        let outbox = root.0.join("cache").join("outbox");
        let paths = TempRoot::paths(&root.0);
        assert_eq!(paths.outbox_dir(), outbox);
        fs::create_dir_all(&outbox).unwrap_or_else(|err| panic!("{}: {err}", outbox.display()));
        fs::write(outbox.join("leftover"), b"old")
            .unwrap_or_else(|err| panic!("{}: {err}", outbox.display()));
        let mut platform = AndroidPlatform::new();
        platform.set_paths(paths);

        for (target, outcome) in [
            (
                FileTarget::Gallery,
                FileOutcome::Done {
                    place: "Pictures/draw".to_owned(),
                },
            ),
            (FileTarget::Folder, FileOutcome::Cancelled),
            (
                FileTarget::Share,
                FileOutcome::Failed {
                    reason: "no app".to_owned(),
                },
            ),
        ] {
            // Act
            let id = platform
                .request_file(png_request(target, b"png bytes"))
                .unwrap_or_else(|err| panic!("{target:?} was refused: {err}"));

            // Assert: only this request is there, with its bytes.
            let file = outbox.join(id.get().to_string());
            assert_eq!(names_in(&outbox), [id.get().to_string()]);
            assert_eq!(fs::read(&file).ok().as_deref(), Some(&b"png bytes"[..]));
            assert_eq!(platform.poll_file_result(), None);

            // A refused request leaves the file of the running one alone.
            assert_eq!(
                platform.request_file(png_request(FileTarget::Share, b"other")),
                Err(FileRequestError::Busy)
            );
            assert_eq!(fs::read(&file).ok().as_deref(), Some(&b"png bytes"[..]));

            // So does a result nobody asked for, which wakes nobody.
            platform.update_scheduled = false;
            platform.deliver_file_result(id.get() + 1, FileOutcome::Cancelled);
            assert!(file.exists());
            assert!(!platform.update_scheduled);
            assert_eq!(platform.poll_file_result(), None);

            // The result removes the file and wakes the shell.
            platform.deliver_file_result(id.get(), outcome.clone());
            assert!(!file.exists());
            assert!(platform.update_scheduled);
            assert_eq!(
                platform.poll_file_result(),
                Some(FileResult { id, outcome })
            );
            assert_eq!(platform.poll_file_result(), None);
        }
    }

    /// T242 AC-5: a request that cannot start says so and blocks nothing.
    #[test]
    fn file_request_that_cannot_be_written_is_refused() {
        // Arrange: a root that is a file, so no folder fits in it.
        let root = TempRoot::new("refused");
        let blocked = root.0.join("not-a-folder");
        fs::write(&blocked, b"").unwrap_or_else(|err| panic!("{}: {err}", blocked.display()));
        let mut platform = AndroidPlatform::new();

        // Act
        let without_paths = platform.request_file(png_request(FileTarget::Folder, b"a"));
        platform.set_paths(TempRoot::paths(&blocked));
        let without_folder = platform.request_file(png_request(FileTarget::Folder, b"a"));

        // Assert
        assert!(
            matches!(without_paths, Err(FileRequestError::Write(_))),
            "{without_paths:?}"
        );
        assert!(
            matches!(without_folder, Err(FileRequestError::Write(_))),
            "{without_folder:?}"
        );
        assert_eq!(platform.poll_file_result(), None);

        // A wrong type writes nothing, and the next good request starts.
        platform.set_paths(TempRoot::paths(&root.0));
        let mut wrong_type = png_request(FileTarget::Gallery, b"a");
        wrong_type.mime_type = SafMimeType::SvgImage;
        assert_eq!(
            platform.request_file(wrong_type),
            Err(FileRequestError::GalleryNeedsPng)
        );
        assert_eq!(
            names_in(&root.0.join("cache").join("outbox")),
            Vec::<String>::new()
        );
        assert!(
            platform
                .request_file(png_request(FileTarget::Folder, b"a"))
                .is_ok()
        );
    }

    /// A platform whose files folder is `root`.
    fn platform_in(root: &Path) -> AndroidPlatform {
        let mut platform = AndroidPlatform::new();
        platform.set_paths(TempRoot::paths(root));
        platform
    }

    fn open_pdf(platform: &mut AndroidPlatform) -> PdfId {
        platform
            .open_pdf()
            .unwrap_or_else(|err| panic!("the opening was refused: {err}"))
    }

    fn write_file(path: &Path) {
        fs::write(path, b"png").unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    }

    /// T253 AC-2: Rust makes the folder of a document and names its pages.
    #[test]
    fn pdf_page_files_live_in_the_folder_of_the_document() {
        // Arrange: a document left there by an earlier run.
        let root = TempRoot::new("pdf-pages");
        let pdf_dir = root.0.join("cache").join("pdf");
        assert_eq!(TempRoot::paths(&root.0).pdf_dir(), pdf_dir);
        let leftover = pdf_dir.join("leftover");
        fs::create_dir_all(&leftover).unwrap_or_else(|err| panic!("{}: {err}", leftover.display()));
        write_file(&leftover.join("0-page.png"));

        // Act and Assert: without a folder nothing opens.
        let blocked = root.0.join("not-a-folder");
        write_file(&blocked);
        let mut platform = AndroidPlatform::new();
        let without_paths = platform.open_pdf();
        assert!(
            matches!(without_paths, Err(PdfError::Write(_))),
            "{without_paths:?}"
        );
        platform.set_paths(TempRoot::paths(&blocked));
        let without_folder = platform.open_pdf();
        assert!(
            matches!(without_folder, Err(PdfError::Write(_))),
            "{without_folder:?}"
        );
        assert_eq!(platform.poll_pdf(), None);

        // Act and Assert: only the new document is there.
        platform.set_paths(TempRoot::paths(&root.0));
        let doc = open_pdf(&mut platform);
        assert_eq!(names_in(&pdf_dir), [doc.get().to_string()]);

        // A second opening is refused and touches no file.
        let folder = pdf_dir.join(doc.get().to_string());
        write_file(&folder.join("document.pdf"));
        assert_eq!(platform.open_pdf(), Err(PdfError::Busy));
        assert_eq!(names_in(&folder), ["document.pdf"]);

        // The opening ends and wakes the shell.
        platform.update_scheduled = false;
        platform.deliver_pdf_result(doc.get(), 0, "Lista.pdf\n595 842\n595 842");
        assert!(platform.update_scheduled);
        let event = platform.poll_pdf();
        assert!(
            matches!(&event, Some(PdfEvent::Opened { doc: id, info })
                if *id == doc && info.pages.len() == 2),
            "{event:?}"
        );

        // Each result answers the page in progress and starts the next one.
        let asked = [
            (0, PdfScale::Preview, "0-preview.png"),
            (1, PdfScale::Page, "1-page.png"),
        ]
        .map(|(page, scale, file)| (PdfPageRequest { doc, page, scale }, folder.join(file)));
        for (request, _) in &asked {
            assert_eq!(platform.request_pdf_page(*request), Ok(()));
        }
        for (request, path) in asked {
            assert_eq!(platform.poll_pdf(), None);
            write_file(&path);
            platform.update_scheduled = false;
            platform.deliver_pdf_result(doc.get(), 0, "");
            assert!(platform.update_scheduled);
            assert!(path.exists());
            assert_eq!(
                platform.poll_pdf(),
                Some(PdfEvent::PageReady { request, path })
            );
        }

        // A page that fails says why; a result nobody waits for does nothing.
        let request = PdfPageRequest {
            doc,
            page: 0,
            scale: PdfScale::Page,
        };
        assert_eq!(platform.request_pdf_page(request), Ok(()));
        platform.deliver_pdf_result(doc.get(), 4, "");
        assert_eq!(
            platform.poll_pdf(),
            Some(PdfEvent::PageFailed {
                request,
                failure: PdfFailure::Damaged,
            })
        );
        platform.deliver_pdf_result(doc.get(), 0, "");
        assert_eq!(platform.poll_pdf(), None);
        assert!(folder.join("1-page.png").exists());
    }

    /// On the tablet only the first page of a PDF arrived. `pump_native` takes
    /// the runtime out while it delivers results, so a page sent from there
    /// finds no Java and fails, and so does every page after it.
    #[test]
    fn regression_t253_pages_after_the_first_are_sent_by_the_poll() {
        // Arrange: three pages asked for, the first in progress.
        let root = TempRoot::new("pdf-next-page");
        let mut platform = platform_in(&root.0);
        let doc = open_pdf(&mut platform);
        platform.deliver_pdf_result(doc.get(), 0, "Lista.pdf\n595 842\n595 842\n595 842");
        assert!(platform.poll_pdf().is_some());
        let requests = [0, 1, 2].map(|page| PdfPageRequest {
            doc,
            page,
            scale: PdfScale::Page,
        });
        for request in requests {
            assert_eq!(platform.request_pdf_page(request), Ok(()));
        }

        for (at, request) in requests.into_iter().enumerate() {
            assert_eq!(platform.pdf_requests.in_progress(), Some(request));

            // Act: the result arrives inside the pump.
            platform.update_scheduled = false;
            platform.deliver_pdf_result(doc.get(), 0, "");

            // Assert: nothing is sent there; the shell wakes and its poll,
            // outside the pump, sends the next page.
            assert_eq!(platform.pdf_requests.in_progress(), None);
            assert!(platform.update_scheduled);
            let event = platform.poll_pdf();
            assert!(
                matches!(&event, Some(PdfEvent::PageReady { request: ready, .. })
                    if *ready == request),
                "{event:?}"
            );
            assert_eq!(
                platform.pdf_requests.in_progress(),
                requests.get(at + 1).copied()
            );
        }
    }

    /// T253 AC-4: no file of a document outlives it.
    #[test]
    fn closing_a_pdf_removes_its_files() {
        // Arrange: a document with a page in progress.
        let root = TempRoot::new("pdf-close");
        let pdf_dir = root.0.join("cache").join("pdf");
        let mut platform = platform_in(&root.0);
        let doc = open_pdf(&mut platform);
        let folder = pdf_dir.join(doc.get().to_string());
        write_file(&folder.join("document.pdf"));
        platform.deliver_pdf_result(doc.get(), 0, "Lista.pdf\n595 842");
        assert!(platform.poll_pdf().is_some());
        assert_eq!(
            platform.request_pdf_page(PdfPageRequest {
                doc,
                page: 0,
                scale: PdfScale::Page,
            }),
            Ok(())
        );

        // Act
        platform.close_pdf(doc);

        // Assert
        assert!(!folder.exists());
        assert_eq!(platform.poll_pdf(), None);

        // The page in progress is written after the close, while a newer
        // document is open: only the folder of the old one goes.
        let newer = open_pdf(&mut platform);
        let newer_folder = pdf_dir.join(newer.get().to_string());
        write_file(&newer_folder.join("document.pdf"));
        fs::create_dir_all(&folder).unwrap_or_else(|err| panic!("{}: {err}", folder.display()));
        write_file(&folder.join("0-page.png"));
        platform.update_scheduled = false;
        platform.deliver_pdf_result(doc.get(), 0, "");
        assert!(!folder.exists());
        assert!(!platform.update_scheduled);
        assert_eq!(platform.poll_pdf(), None);

        // Closing the old one again leaves the newer one alone.
        platform.close_pdf(doc);
        assert_eq!(names_in(&newer_folder), ["document.pdf"]);
        assert_eq!(platform.open_pdf(), Err(PdfError::Busy));
        platform.close_pdf(newer);
        assert!(!newer_folder.exists());

        // An opening that does not end well leaves nothing either.
        for code in [1, 2, 3, 4] {
            let doc = open_pdf(&mut platform);
            let folder = pdf_dir.join(doc.get().to_string());
            write_file(&folder.join("document.pdf"));
            platform.deliver_pdf_result(doc.get(), code, "");
            assert!(!folder.exists(), "code {code}");
            let event = platform.poll_pdf();
            let ended = if code == 1 {
                event == Some(PdfEvent::OpenCancelled { doc })
            } else {
                matches!(&event, Some(PdfEvent::OpenFailed { doc: id, .. }) if *id == doc)
            };
            assert!(ended, "code {code}: {event:?}");
        }
    }

    fn request_image(platform: &mut AndroidPlatform, source: ImageSource) -> ImageRequestId {
        platform
            .request_image(source)
            .unwrap_or_else(|err| panic!("{source:?} was refused: {err}"))
    }

    /// Delivers a file of another app with these bytes, as Java does, and
    /// gives what the shell reads.
    fn receive(
        platform: &mut AndroidPlatform,
        root: &Path,
        (id, text, bytes): (u64, &str, &[u8]),
    ) -> incoming::IncomingFile {
        let folder = root.join("cache").join("incoming");
        fs::create_dir_all(&folder).unwrap_or_else(|err| panic!("{}: {err}", folder.display()));
        let path = folder.join(id.to_string());
        fs::write(&path, bytes).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        platform.update_scheduled = false;
        platform.deliver_incoming(id, 0, text);
        assert!(platform.update_scheduled);
        match platform.poll_incoming() {
            Some(Ok(file)) => {
                assert_eq!(file.path, path);
                file
            }
            other => panic!("no file: {other:?}"),
        }
    }

    /// T264 AC-2, AC-5, AC-6: the copy becomes the document of a normal
    /// opening, and an old result leaves no copy.
    #[test]
    fn received_pdf_moves_into_the_folder_of_the_document() {
        // Arrange
        let root = TempRoot::new("incoming-pdf");
        let incoming_dir = root.0.join("cache").join("incoming");
        assert_eq!(TempRoot::paths(&root.0).incoming_dir(), incoming_dir);
        let mut platform = platform_in(&root.0);
        assert_eq!(platform.poll_incoming(), None);

        // Act: the content decides, and the name is kept as it came.
        let text = "application/octet-stream\n../Lesson 1.pdf";
        let file = receive(&mut platform, &root.0, (7, text, b"%PDF-1.7\n"));
        assert_eq!(file.kind, incoming::IncomingKind::Pdf);
        assert_eq!(file.name, "../Lesson 1.pdf");
        let doc = platform
            .open_pdf_file(&file)
            .unwrap_or_else(|err| panic!("the opening was refused: {err}"));

        // Assert: moved, not copied.
        let folder = root.0.join("cache").join("pdf").join(doc.get().to_string());
        assert_eq!(names_in(&folder), ["document.pdf"]);
        assert_eq!(
            fs::read(folder.join("document.pdf")).ok().as_deref(),
            Some(b"%PDF-1.7\n".as_slice())
        );
        assert_eq!(names_in(&incoming_dir), [] as [String; 0]);

        // Act, Assert: one document at a time, for this way in too.
        let second = receive(&mut platform, &root.0, (8, text, b"%PDF-1.7\n"));
        assert_eq!(platform.open_pdf_file(&second), Err(PdfError::Busy));
        assert_eq!(names_in(&folder), ["document.pdf"]);

        // Act, Assert: a result that is not taken has its copy removed.
        write_file(&incoming_dir.join("3"));
        platform.deliver_incoming(3, 0, text);
        assert!(!incoming_dir.join("3").exists());
        assert_eq!(platform.poll_incoming(), None);

        // Act, Assert: a copy that failed has its reason.
        platform.deliver_incoming(9, 2, "");
        assert_eq!(
            platform.poll_incoming(),
            Some(Err(incoming::IncomingFailure::TooLarge))
        );
    }

    /// T264 AC-3: the copy becomes the original of a normal image request.
    #[test]
    fn received_image_moves_into_the_folder_of_the_request() {
        // Arrange
        let root = TempRoot::new("incoming-image");
        let mut platform = platform_in(&root.0);
        let file = receive(&mut platform, &root.0, (1, "image/png\nIMG_1.png", b"png"));
        assert_eq!(file.kind, incoming::IncomingKind::Image);
        assert_eq!(file.name, "IMG_1.png");

        // Act
        let id = platform
            .request_image_file(&file)
            .unwrap_or_else(|err| panic!("the request was refused: {err}"));

        // Assert
        let folder = root.0.join("cache").join("images");
        let folder = folder.join(id.get().to_string());
        assert_eq!(names_in(&folder), ["original"]);
        assert!(!file.path.exists());

        // Act: a second file while the first is converted stays where it is.
        let second = receive(&mut platform, &root.0, (2, "image/png\nIMG_2.png", b"png"));
        assert_eq!(
            platform.request_image_file(&second),
            Err(ImageRequestError::Busy)
        );
        assert!(second.path.exists());

        // Act, Assert: the result says where it came from.
        write_file(&folder.join("image.png"));
        platform.deliver_image_result(id.get(), 0, "IMG_1.png");
        let source = platform.poll_image().map(|result| result.source);
        assert_eq!(source, Some(ImageSource::Received));
        assert_eq!(ImageSource::Received.code(), 4);
    }

    /// T232 AC-2, AC-6: a message is judged here, and the copy of its PDF
    /// stays only when the shell gets it.
    #[test]
    fn session_message_reaches_the_shell_once() {
        // Arrange
        let root = TempRoot::new("session");
        let incoming_dir = root.0.join("cache").join("incoming");
        let mut platform = platform_in(&root.0);
        assert_eq!(platform.poll_session(), None);
        let fields = |kind: &str| {
            format!("{kind}\nlist-1\n12 b\n3\ncontent://study/document\ncontent://study/picture")
        };
        let name = "application/pdf\nList.pdf";
        let bring_pdf = |id: u64| {
            let path = incoming_dir.join(id.to_string());
            fs::create_dir_all(&incoming_dir).unwrap_or_else(|err| panic!("{err}"));
            fs::write(&path, b"%PDF-1.7\n").unwrap_or_else(|err| panic!("{err}"));
            path
        };

        // Act: a question with a PDF.
        let path = bring_pdf(5);
        platform.update_scheduled = false;
        platform.deliver_session(5, 1, 0, name, &fields("question"));

        // Assert
        assert!(platform.update_scheduled);
        let Some(Ok(message)) = platform.poll_session() else {
            panic!("no message");
        };
        let session::SessionStep::Question(question) = message.step else {
            panic!("no question");
        };
        let Some(session::LentPage { file, page }) = question.sheet else {
            panic!("no page of a PDF");
        };
        assert_eq!(page, 2);
        assert_eq!(file.map(|file| file.path), Ok(path.clone()));
        assert!(path.exists());
        assert_eq!(platform.poll_session(), None);

        // Act, Assert: a copy that failed, and no PDF at all.
        for (id, outcome, failure) in [
            (6, 2, Some(incoming::IncomingFailure::TooLarge)),
            (7, -1, None),
        ] {
            platform.deliver_session(id, 1, outcome, "", &fields("question"));
            let Some(Ok(message)) = platform.poll_session() else {
                panic!("no message {id}");
            };
            let session::SessionStep::Question(question) = message.step else {
                panic!("no question {id}");
            };
            assert_eq!(question.sheet.and_then(|sheet| sheet.file.err()), failure);
        }

        // Act, Assert: a message that came before leaves nothing.
        let old = bring_pdf(4);
        platform.deliver_session(4, 1, 0, name, &fields("question"));
        assert_eq!(platform.poll_session(), None);
        assert!(!old.exists());

        // Act, Assert: a refused one, and a kind that takes no PDF, leave no
        // copy either.
        let refused = bring_pdf(8);
        platform.deliver_session(8, 2, 0, name, &fields("question"));
        assert_eq!(
            platform.poll_session(),
            Some(Err(session::SessionError::Version(2)))
        );
        assert!(!refused.exists());
        let unused = bring_pdf(9);
        platform.deliver_session(9, 1, 0, name, &fields("end"));
        assert!(matches!(platform.poll_session(), Some(Ok(_))));
        assert!(!unused.exists());
    }

    /// T258 AC-2: Rust makes the folder of a request; the original goes when
    /// the PNG is ready, and the PNG stays until the next request.
    #[test]
    fn image_files_live_in_the_folder_of_the_request() {
        // Arrange: an image left there by an earlier run.
        let root = TempRoot::new("images");
        let images_dir = root.0.join("cache").join("images");
        assert_eq!(TempRoot::paths(&root.0).images_dir(), images_dir);
        let leftover = images_dir.join("leftover");
        fs::create_dir_all(&leftover).unwrap_or_else(|err| panic!("{}: {err}", leftover.display()));
        write_file(&leftover.join("image.png"));
        let mut platform = platform_in(&root.0);

        // Act
        let id = request_image(&mut platform, ImageSource::Photos);

        // Assert: only the new request is there, and a second one is refused
        // and touches no file.
        assert_eq!(names_in(&images_dir), [id.get().to_string()]);
        let folder = images_dir.join(id.get().to_string());
        write_file(&folder.join("original"));
        assert_eq!(
            platform.request_image(ImageSource::File),
            Err(ImageRequestError::Busy)
        );
        assert_eq!(names_in(&folder), ["original"]);
        assert_eq!(platform.poll_image(), None);

        // Act: the PNG is ready.
        let path = folder.join("image.png");
        write_file(&path);
        platform.update_scheduled = false;
        platform.deliver_image_result(id.get(), 0, "IMG_1.jpg");

        // Assert: it wakes the shell, and the result is read once.
        assert!(platform.update_scheduled);
        assert_eq!(names_in(&folder), ["image.png"]);
        assert_eq!(
            platform.poll_image(),
            Some(ImageResult {
                id,
                source: ImageSource::Photos,
                outcome: ImageOutcome::Done(PickedImage {
                    name: "IMG_1.jpg".to_owned(),
                    path: path.clone(),
                }),
            })
        );
        assert_eq!(platform.poll_image(), None);

        // A second result of the newest request leaves its PNG alone.
        platform.update_scheduled = false;
        platform.deliver_image_result(id.get(), 2, "late");
        assert!(!platform.update_scheduled);
        assert_eq!(platform.poll_image(), None);
        assert!(path.exists());

        // The next request takes its place.
        let newer = request_image(&mut platform, ImageSource::File);
        assert_ne!(newer, id);
        assert_eq!(names_in(&images_dir), [newer.get().to_string()]);

        // A late result of the old one removes only its own folder.
        let newer_folder = images_dir.join(newer.get().to_string());
        write_file(&newer_folder.join("original"));
        fs::create_dir_all(&folder).unwrap_or_else(|err| panic!("{}: {err}", folder.display()));
        write_file(&path);
        platform.update_scheduled = false;
        platform.deliver_image_result(id.get(), 0, "IMG_1.jpg");
        assert!(!folder.exists());
        assert!(!platform.update_scheduled);
        assert_eq!(platform.poll_image(), None);
        assert_eq!(names_in(&newer_folder), ["original"]);
        assert_eq!(
            platform.request_image(ImageSource::Photos),
            Err(ImageRequestError::Busy)
        );
    }

    /// T258 AC-5: nothing stays of a photo that was cancelled or that failed.
    #[test]
    fn cancelled_capture_leaves_no_file() {
        // Arrange
        let root = TempRoot::new("images-cancelled");
        let images_dir = root.0.join("cache").join("images");
        let mut platform = platform_in(&root.0);

        for (code, outcome) in [
            (1, ImageOutcome::Cancelled),
            (
                2,
                ImageOutcome::Failed(ImageFailure::Other("why".to_owned())),
            ),
            (3, ImageOutcome::Failed(ImageFailure::NoCamera)),
            (4, ImageOutcome::Failed(ImageFailure::Damaged)),
            (5, ImageOutcome::Failed(ImageFailure::NoSpace)),
        ] {
            let id = request_image(&mut platform, ImageSource::Camera);
            let folder = images_dir.join(id.get().to_string());
            write_file(&folder.join("original"));
            write_file(&folder.join("image.png"));
            platform.update_scheduled = false;

            // Act
            platform.deliver_image_result(id.get(), code, "why");

            // Assert
            assert!(names_in(&images_dir).is_empty(), "code {code}");
            assert!(platform.update_scheduled, "code {code}");
            assert_eq!(
                platform.poll_image(),
                Some(ImageResult {
                    id,
                    source: ImageSource::Camera,
                    outcome,
                })
            );
        }
    }

    /// T258 AC-6: a request with nowhere to write says so, and the next one
    /// is free to start.
    #[test]
    fn image_request_that_cannot_start_is_refused() {
        // Arrange
        let root = TempRoot::new("images-refused");
        let blocked = root.0.join("not-a-folder");
        write_file(&blocked);
        let mut platform = AndroidPlatform::new();

        // Act
        let without_paths = platform.request_image(ImageSource::Camera);
        platform.set_paths(TempRoot::paths(&blocked));
        let without_folder = platform.request_image(ImageSource::Camera);

        // Assert
        for refused in [without_paths, without_folder] {
            assert!(
                matches!(refused, Err(ImageRequestError::Write(_))),
                "{refused:?}"
            );
        }
        assert_eq!(platform.poll_image(), None);
        platform.set_paths(TempRoot::paths(&root.0));
        request_image(&mut platform, ImageSource::Camera);
    }

    #[test]
    fn adr_t234_1_exists_and_records_rotation_and_resize_contract() {
        // Arrange
        let adr_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/decisions/ADR-T234-1 Android rotation and EGL surface resize.md");

        // Act
        let text = fs::read_to_string(&adr_path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", adr_path.display()));

        // Assert
        for required in [
            "id: ADR-T234-1",
            "status: accepted",
            "SurfaceResizeState",
            "SurfaceSyncAction",
            "recreate_window_surface",
            "is_surface_lost",
            "with_android_edge_to_edge_floor",
            "clear_window",
            "take_redraw_needed",
            "take_debug_log",
            "__draw_android_main",
        ] {
            assert!(
                text.contains(required),
                "ADR-T234-1 missing required token `{required}`"
            );
        }
    }

    #[test]
    fn android_platform_reconcile_surface_updates_metrics_redraw_and_debug_log() {
        use self::egl::SurfaceSyncAction;
        use self::lifecycle::{ANDROID_MIN_BOTTOM_INSET_DP, ANDROID_MIN_TOP_INSET_DP};

        // Arrange: active landscape AndroidPlatform with edge-to-edge floor on.
        let mut platform = AndroidPlatform::new();
        platform.set_edge_to_edge_insets(true);
        let _ = platform.push_cmd(AppCmd::Create);
        let _ = platform.push_cmd(AppCmd::Start);
        let _ = platform.push_cmd(AppCmd::Resume);
        let _ = platform.push_cmd(AppCmd::InitWindow {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });
        let mut drained = Vec::new();
        platform.poll(&mut drained);
        let _ = platform.take_redraw_needed();
        while platform.take_debug_log().is_some() {}

        // Act 1: initial settle at landscape.
        let settled_land = platform.reconcile_surface(Some((1920, 1200)), Some((1920, 1200)));
        assert_eq!(
            settled_land,
            SurfaceSyncAction::Present {
                size: (1920, 1200),
                size_changed: true,
                schedule_redraw: false,
            }
        );
        let _ = platform.take_redraw_needed();
        while platform.take_debug_log().is_some() {}

        // Act 2: rotate to portrait with 1-frame EGL lag.
        let lag = platform.reconcile_surface(Some((1200, 1920)), Some((1920, 1200)));

        // Assert 2: renders at actual EGL size, flags redraw_needed, logs diagnostics.
        assert_eq!(
            lag,
            SurfaceSyncAction::Present {
                size: (1920, 1200),
                size_changed: false,
                schedule_redraw: true,
            }
        );
        assert!(platform.take_redraw_needed());
        assert!(!platform.take_redraw_needed());
        let lag_log = platform.take_debug_log();
        assert!(
            lag_log
                .as_deref()
                .is_some_and(|line| line.contains("1200x1920") && line.contains("1920x1200")),
            "expected rotation diagnostic line, got {lag_log:?}"
        );

        // Act 3: EGL dequeues the portrait backbuffer.
        drained.clear();
        let settled_port = platform.reconcile_surface(Some((1200, 1920)), Some((1200, 1920)));
        platform.poll(&mut drained);

        // Assert 3: metrics updated to portrait, Resize event queued, insets floored, log emitted.
        assert_eq!(
            settled_port,
            SurfaceSyncAction::Present {
                size: (1200, 1920),
                size_changed: true,
                schedule_redraw: false,
            }
        );
        assert!(platform.take_redraw_needed());
        let metrics = platform.window();
        assert!(approx_eq(metrics.scale, 1.5));
        assert!(approx_eq(metrics.width, 800.0));
        assert!(approx_eq(metrics.height, 1280.0));
        assert!(
            drained.iter().any(|ev| matches!(
                ev,
                RawEvent::Resize(m) if approx_eq(m.width, 800.0) && approx_eq(m.height, 1280.0)
            )),
            "expected portrait Resize event, got {drained:?}"
        );
        let insets = Platform::safe_insets(&platform);
        assert!(insets.top >= ANDROID_MIN_TOP_INSET_DP - 1e-4);
        assert!(insets.bottom >= ANDROID_MIN_BOTTOM_INSET_DP - 1e-4);
        assert!(approx_eq(insets.left, 0.0));
        assert!(approx_eq(insets.right, 0.0));
        assert!(platform.take_debug_log().is_some());

        // Act 4: RedrawNeeded lifecycle command sets take_redraw_needed once.
        let _ = platform.push_cmd(AppCmd::RedrawNeeded);
        assert!(platform.take_redraw_needed());
        assert!(!platform.take_redraw_needed());
    }
}
