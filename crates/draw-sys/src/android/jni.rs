//! Minimal JNI calls by function-table slot for the soft keyboard
//! (ADR-T236-1) and for files on their way out of the app (ADR-T242-1).
//! Compiled only on `target_os = "android"`.

#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut;

use super::ffi::{JNIEnv, JavaVM};
use super::ime::{
    JNI_CALL_OBJECT_METHOD_A, JNI_CALL_VOID_METHOD_A, JNI_DELETE_LOCAL_REF, JNI_EXCEPTION_CHECK,
    JNI_EXCEPTION_CLEAR, JNI_GET_METHOD_ID, JNI_GET_OBJECT_CLASS, JNI_GET_STRING_LENGTH,
    JNI_GET_STRING_REGION, JNI_NEW_STRING, JNI_REGISTER_NATIVES, JNI_VM_ATTACH_CURRENT_THREAD,
    JNI_VM_DETACH_CURRENT_THREAD,
};
use super::pdf::PdfJob;
use super::storage::FileTarget;

/// `JNI_OK`.
const JNI_OK: i32 = 0;

/// JNI `jobject`, and the `jclass` and `jstring` that extend it.
pub type JObject = *mut c_void;

/// One row for `RegisterNatives` (`JNINativeMethod`).
#[repr(C)]
#[derive(Debug)]
pub struct NativeMethod {
    /// Java method name.
    pub name: *const c_char,
    /// JNI type signature.
    pub signature: *const c_char,
    /// Function with the matching C signature.
    pub function: *const c_void,
}

/// JNI `jvalue`: eight bytes, of which a shorter type uses the first.
#[repr(C)]
union JValue {
    boolean: u8,
    int: i32,
    long: i64,
    object: JObject,
}

/// Reads entry `slot` of the function table `handle` points to.
///
/// # Safety
/// `handle` must be a live `JNIEnv` or `JavaVM` pointer, `slot` an index of
/// its table, and `F` the function pointer type of that entry.
// TEST: jni_slots_match_the_jni_specification
unsafe fn entry<F: Copy, H>(handle: *mut H, slot: usize) -> F {
    // TEST: jni_slots_match_the_jni_specification
    // SAFETY: a JNI handle points to a pointer to its function table; the
    // caller guarantees the slot and its type.
    unsafe {
        let table = *handle.cast::<*const *const c_void>();
        table.add(slot).cast::<F>().read()
    }
}

/// Clears a pending Java exception. Returns whether there was one.
///
/// # Safety
/// `env` must be the live `JNIEnv` of the current thread.
// TEST: jni_slots_match_the_jni_specification
unsafe fn clear_exception(env: *mut JNIEnv) -> bool {
    // TEST: jni_slots_match_the_jni_specification
    type Check = unsafe extern "C" fn(*mut JNIEnv) -> u8;
    // TEST: jni_slots_match_the_jni_specification
    type Clear = unsafe extern "C" fn(*mut JNIEnv);
    // TEST: jni_slots_match_the_jni_specification
    // SAFETY: caller guarantees `env`; both types match the JNI specification.
    unsafe {
        let pending = entry::<Check, _>(env, JNI_EXCEPTION_CHECK)(env) != 0;
        if pending {
            entry::<Clear, _>(env, JNI_EXCEPTION_CLEAR)(env);
        }
        pending
    }
}

/// Runs `f` with the class of `object`, and releases the class afterwards.
///
/// # Safety
/// `env` must be the live `JNIEnv` of the current thread and `object` a valid
/// reference.
// TEST: jni_slots_match_the_jni_specification
unsafe fn with_class<R>(
    env: *mut JNIEnv,
    object: JObject,
    f: impl FnOnce(JObject) -> R,
) -> Option<R> {
    // TEST: jni_slots_match_the_jni_specification
    type GetObjectClass = unsafe extern "C" fn(*mut JNIEnv, JObject) -> JObject;
    // TEST: jni_slots_match_the_jni_specification
    // SAFETY: caller guarantees `env` and `object`.
    let class = unsafe { entry::<GetObjectClass, _>(env, JNI_GET_OBJECT_CLASS)(env, object) };
    if class.is_null() {
        return None;
    }
    let result = f(class);
    // TEST: jni_slots_match_the_jni_specification
    // SAFETY: `class` is a local reference created above and released once.
    unsafe { delete_local(env, class) };
    Some(result)
}

/// Releases the local reference `object`. An attached native thread never
/// returns to Java, which would release it otherwise.
///
/// # Safety
/// `env` must be the live `JNIEnv` of the current thread and `object` a local
/// reference of it, or null, that is not used again.
// TEST: jni_slots_match_the_jni_specification
unsafe fn delete_local(env: *mut JNIEnv, object: JObject) {
    // TEST: jni_slots_match_the_jni_specification
    type DeleteLocalRef = unsafe extern "C" fn(*mut JNIEnv, JObject);
    if object.is_null() {
        return;
    }
    // TEST: jni_slots_match_the_jni_specification
    // SAFETY: caller guarantees `env` and `object`.
    unsafe { entry::<DeleteLocalRef, _>(env, JNI_DELETE_LOCAL_REF)(env, object) };
}

/// Makes a Java string, a local reference; null when Java has no memory.
///
/// # Safety
/// `env` must be the live `JNIEnv` of the current thread, with no exception
/// pending.
// TEST: jni_slots_match_the_jni_specification
unsafe fn new_string(env: *mut JNIEnv, text: &str) -> JObject {
    // TEST: jni_slots_match_the_jni_specification
    type NewString = unsafe extern "C" fn(*mut JNIEnv, *const u16, i32) -> JObject;
    let units: Vec<u16> = text.encode_utf16().collect();
    let Ok(len) = i32::try_from(units.len()) else {
        return null_mut();
    };
    // TEST: jni_slots_match_the_jni_specification
    // SAFETY: caller guarantees `env`; `units` holds `len` UTF-16 units.
    unsafe {
        let string = entry::<NewString, _>(env, JNI_NEW_STRING)(env, units.as_ptr(), len);
        if clear_exception(env) {
            null_mut()
        } else {
            string
        }
    }
}

/// Registers `methods` on the class of `object`. Returns whether it worked.
///
/// # Safety
/// `env` must be the live `JNIEnv` of the current thread, `object` a valid
/// reference, and every row must hold NUL-terminated strings and a function
/// that matches its signature.
// TEST: draw_activity_uses_only_stock_sdk_and_declares_natives
pub unsafe fn register_natives(
    env: *mut JNIEnv,
    object: JObject,
    methods: &[NativeMethod],
) -> bool {
    // TEST: jni_slots_match_the_jni_specification
    type RegisterNatives =
        unsafe extern "C" fn(*mut JNIEnv, JObject, *const NativeMethod, i32) -> i32; // TEST: jni_slots_match_the_jni_specification
    if env.is_null() || object.is_null() {
        return false;
    }
    let Ok(count) = i32::try_from(methods.len()) else {
        return false;
    };
    // TEST: draw_activity_uses_only_stock_sdk_and_declares_natives
    // SAFETY: caller guarantees the handles and rows; `count` is their number.
    unsafe {
        let status = with_class(env, object, |class| {
            entry::<RegisterNatives, _>(env, JNI_REGISTER_NATIVES)(
                env,
                class,
                methods.as_ptr(),
                count,
            )
        });
        !clear_exception(env) && status == Some(JNI_OK)
    }
}

/// Copies a Java string; unpaired surrogates become U+FFFD.
///
/// # Safety
/// `env` must be the live `JNIEnv` of the current thread and `text` a valid
/// `jstring` or null.
// TEST: ime_commit_portuguese_accents_emits_chars_without_keys
pub unsafe fn read_string(env: *mut JNIEnv, text: JObject) -> String {
    // TEST: jni_slots_match_the_jni_specification
    type GetStringLength = unsafe extern "C" fn(*mut JNIEnv, JObject) -> i32;
    // TEST: jni_slots_match_the_jni_specification
    type GetStringRegion = unsafe extern "C" fn(*mut JNIEnv, JObject, i32, i32, *mut u16);
    if env.is_null() || text.is_null() {
        return String::new();
    }
    // TEST: jni_slots_match_the_jni_specification
    // SAFETY: caller guarantees `env` and `text`.
    let len = unsafe { entry::<GetStringLength, _>(env, JNI_GET_STRING_LENGTH)(env, text) };
    let mut units = vec![0_u16; usize::try_from(len).unwrap_or(0)];
    // TEST: jni_slots_match_the_jni_specification
    // SAFETY: `units` has room for the `len` UTF-16 units of `text`.
    let failed = unsafe {
        entry::<GetStringRegion, _>(env, JNI_GET_STRING_REGION)(
            env,
            text,
            0,
            len,
            units.as_mut_ptr(),
        );
        clear_exception(env)
    };
    if failed {
        return String::new();
    }
    String::from_utf16_lossy(&units)
}

/// Calls from the app thread into `DrawActivity`. The thread stays attached to
/// the Java VM for the life of this value, which must not leave it.
#[derive(Debug)]
pub struct JavaActivity {
    vm: *mut JavaVM,
    env: *mut JNIEnv,
    activity: JObject,
    set_ime_visible: *mut c_void,
    restart_ime: *mut c_void,
    send_file: *mut c_void,
    leave: *mut c_void,
    open_pdf: *mut c_void,
    render_pdf_page: *mut c_void,
    close_pdf: *mut c_void,
    pick_image: *mut c_void,
    open_pdf_file: *mut c_void,
    convert_image: *mut c_void,
    write_address: *mut c_void,
    clip_info: *mut c_void,
    clip_text: *mut c_void,
    set_clip_text: *mut c_void,
}

impl JavaActivity {
    /// Attaches the current thread and looks up the methods of `activity`.
    /// `None` when the VM refuses or the activity has no such methods.
    ///
    /// # Safety
    /// `vm` must be the live Java VM and `activity` a global reference that
    /// outlives the returned value.
    // TEST: draw_activity_uses_only_stock_sdk_and_declares_natives
    pub unsafe fn attach(vm: *mut JavaVM, activity: JObject) -> Option<Self> {
        // TEST: jni_slots_match_the_jni_specification
        type Attach = unsafe extern "C" fn(*mut JavaVM, *mut *mut JNIEnv, *mut c_void) -> i32;
        if vm.is_null() || activity.is_null() {
            return None;
        }
        let mut env = null_mut();
        // TEST: jni_slots_match_the_jni_specification
        // SAFETY: caller guarantees `vm`; `env` is a valid out pointer.
        let status = unsafe {
            entry::<Attach, _>(vm, JNI_VM_ATTACH_CURRENT_THREAD)(vm, &raw mut env, null_mut())
        };
        if status != JNI_OK || env.is_null() {
            return None;
        }
        // From here on, dropping `java` detaches the thread again.
        let mut java = Self {
            vm,
            env,
            activity,
            set_ime_visible: null_mut(),
            restart_ime: null_mut(),
            send_file: null_mut(),
            leave: null_mut(),
            open_pdf: null_mut(),
            render_pdf_page: null_mut(),
            close_pdf: null_mut(),
            pick_image: null_mut(),
            open_pdf_file: null_mut(),
            convert_image: null_mut(),
            write_address: null_mut(),
            clip_info: null_mut(),
            clip_text: null_mut(),
            set_clip_text: null_mut(),
        };
        java.set_ime_visible = java.method(c"setImeVisible", c"(Z)V")?;
        java.restart_ime = java.method(c"restartIme", c"()V")?;
        java.send_file = java.method(
            c"sendFile",
            c"(JILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
        )?;
        java.leave = java.method(c"leave", c"()V")?;
        java.open_pdf = java.method(c"openPdf", c"(JLjava/lang/String;)V")?;
        java.render_pdf_page = java.method(c"renderPdfPage", c"(JIIILjava/lang/String;)V")?;
        java.close_pdf = java.method(c"closePdf", c"(J)V")?;
        java.pick_image = java.method(c"pickImage", c"(JILjava/lang/String;)V")?;
        let file_and_name = c"(JLjava/lang/String;Ljava/lang/String;)V";
        java.open_pdf_file = java.method(c"openPdfFile", file_and_name)?;
        java.convert_image = java.method(c"convertImage", file_and_name)?;
        java.write_address = java.method(c"writeAddress", file_and_name)?;
        java.clip_info = java.method(c"clipInfo", c"()Ljava/lang/String;")?;
        java.clip_text = java.method(c"clipText", c"()Ljava/lang/String;")?;
        java.set_clip_text = java.method(c"setClipText", c"(Ljava/lang/String;)V")?;
        Some(java)
    }

    fn method(&self, name: &CStr, signature: &CStr) -> Option<*mut c_void> {
        // TEST: jni_slots_match_the_jni_specification
        type GetMethodId =
            unsafe extern "C" fn(*mut JNIEnv, JObject, *const c_char, *const c_char) -> *mut c_void;
        // TEST: draw_activity_uses_only_stock_sdk_and_declares_natives
        // SAFETY: `env` belongs to this attached thread, `activity` is live and
        // both names are NUL-terminated.
        let id = unsafe {
            let id = with_class(self.env, self.activity, |class| {
                entry::<GetMethodId, _>(self.env, JNI_GET_METHOD_ID)(
                    self.env,
                    class,
                    name.as_ptr(),
                    signature.as_ptr(),
                )
            });
            if clear_exception(self.env) { None } else { id }
        };
        id.filter(|id| !id.is_null())
    }

    /// Calls `method`, which takes exactly `args`. Returns whether it threw no
    /// exception.
    fn call(&self, method: *mut c_void, args: &[JValue]) -> bool {
        // TEST: jni_slots_match_the_jni_specification
        type CallVoid = unsafe extern "C" fn(*mut JNIEnv, JObject, *mut c_void, *const JValue);
        // TEST: draw_activity_uses_only_stock_sdk_and_declares_natives
        // SAFETY: `method` was looked up on this activity's class, and each
        // caller below passes the arguments of its signature.
        unsafe {
            entry::<CallVoid, _>(self.env, JNI_CALL_VOID_METHOD_A)(
                self.env,
                self.activity,
                method,
                args.as_ptr(),
            );
            !clear_exception(self.env)
        }
    }

    /// Calls `method`, which takes nothing and gives a string. `None` for a
    /// null string or an exception.
    fn call_for_string(&self, method: *mut c_void) -> Option<String> {
        // TEST: jni_slots_match_the_jni_specification
        type CallObject =
            unsafe extern "C" fn(*mut JNIEnv, JObject, *mut c_void, *const JValue) -> JObject;
        let no_args: [JValue; 0] = [];
        // TEST: android_clipboard_labels_its_clips_and_uses_only_stock_sdk
        // SAFETY: `method` was looked up on this activity's class with a
        // signature that takes nothing and returns a string; the reference is
        // used only on this thread and deleted once.
        unsafe {
            let text = entry::<CallObject, _>(self.env, JNI_CALL_OBJECT_METHOD_A)(
                self.env,
                self.activity,
                method,
                no_args.as_ptr(),
            );
            if clear_exception(self.env) || text.is_null() {
                return None;
            }
            let copy = read_string(self.env, text);
            delete_local(self.env, text);
            Some(copy)
        }
    }

    /// The line that describes the clip, for `ClipInfo::parse`.
    #[must_use]
    pub fn clip_info(&self) -> Option<String> {
        self.call_for_string(self.clip_info)
    }

    /// The text of the clip. Android tells the person that draw read it.
    #[must_use]
    pub fn clip_text(&self) -> Option<String> {
        self.call_for_string(self.clip_text)
    }

    /// Puts `text` in the clipboard. Returns whether it threw no exception.
    #[must_use]
    pub fn set_clip_text(&self, text: &str) -> bool {
        self.call_with_path(self.set_clip_text, Vec::new(), text)
    }

    /// Asks the activity to show or hide the soft keyboard.
    pub fn set_ime_visible(&self, visible: bool) {
        let mut arg = JValue { long: 0 };
        arg.boolean = u8::from(visible);
        self.call(self.set_ime_visible, &[arg]);
    }

    /// Asks the activity to restart the keyboard's input connection.
    pub fn restart_ime(&self) {
        self.call(self.restart_ime, &[]);
    }

    /// Asks the activity to move its task to the background.
    pub fn leave(&self) {
        self.call(self.leave, &[]);
    }

    /// Asks the activity to take the file at `path` to `target`. Returns
    /// whether it accepted; the result comes later through
    /// `nativeFileResult`.
    #[must_use]
    pub fn send_file(
        &self,
        id: u64,
        target: FileTarget,
        path: &str,
        name: &str,
        mime: &str,
    ) -> bool {
        let Ok(id) = i64::try_from(id) else {
            return false;
        };
        // TEST: android_file_bridge_reports_exceptions_as_failures
        // SAFETY: `env` belongs to this attached thread, and every call here
        // clears its exceptions.
        let strings = [path, name, mime].map(|text| unsafe { new_string(self.env, text) });
        let [path, name, mime] = strings;
        let sent = strings.iter().all(|string| !string.is_null())
            && self.call(
                self.send_file,
                &[
                    JValue { long: id },
                    JValue { int: target as i32 },
                    JValue { object: path },
                    JValue { object: name },
                    JValue { object: mime },
                ],
            );
        for string in strings {
            // TEST: jni_slots_match_the_jni_specification
            // SAFETY: made above on this thread and not used after this.
            unsafe { delete_local(self.env, string) };
        }
        sent
    }

    /// Calls `method`, which takes `args` and then the string `path`. Returns
    /// whether it threw no exception.
    fn call_with_path(&self, method: *mut c_void, mut args: Vec<JValue>, path: &str) -> bool {
        // TEST: android_pdf_reports_failures_by_kind
        // SAFETY: `env` belongs to this attached thread, and every call here
        // clears its exceptions.
        let path = unsafe { new_string(self.env, path) };
        if path.is_null() {
            return false;
        }
        args.push(JValue { object: path });
        let called = self.call(method, &args);
        // TEST: jni_slots_match_the_jni_specification
        // SAFETY: made above on this thread and not used after this.
        unsafe { delete_local(self.env, path) };
        called
    }

    /// Asks the activity for a PDF, to be copied into `folder` and opened as
    /// `doc`. Returns whether it accepted; the result comes later through
    /// `nativePdfResult`.
    #[must_use]
    pub fn open_pdf(&self, doc: u64, folder: &str) -> bool {
        i64::try_from(doc)
            .is_ok_and(|doc| self.call_with_path(self.open_pdf, vec![JValue { long: doc }], folder))
    }

    /// Calls `method` with `id` and two strings. Returns whether it accepted.
    fn call_with_file(&self, method: *mut c_void, id: u64, folder: &str, name: &str) -> bool {
        let Ok(id) = i64::try_from(id) else {
            return false;
        };
        // TEST: android_incoming_bridge_limits_the_copy
        // SAFETY: `env` belongs to this attached thread, and every call here
        // clears its exceptions.
        let folder_text = unsafe { new_string(self.env, folder) };
        if folder_text.is_null() {
            return false;
        }
        let args = vec![
            JValue { long: id },
            JValue {
                object: folder_text,
            },
        ];
        let called = self.call_with_path(method, args, name);
        // TEST: jni_slots_match_the_jni_specification
        // SAFETY: made above on this thread and not used after this.
        unsafe { delete_local(self.env, folder_text) };
        called
    }

    /// Asks the activity to open `document.pdf` of `folder` as `doc`, called
    /// `name`. Returns whether it accepted; the result comes later through
    /// `nativePdfResult`.
    #[must_use]
    pub fn open_pdf_file(&self, doc: u64, folder: &str, name: &str) -> bool {
        self.call_with_file(self.open_pdf_file, doc, folder, name)
    }

    /// Asks the activity to convert `original` of `folder`, called `name`.
    /// Returns whether it accepted; the result comes later through
    /// `nativeImageResult`.
    #[must_use]
    pub fn convert_image(&self, id: u64, folder: &str, name: &str) -> bool {
        self.call_with_file(self.convert_image, id, folder, name)
    }

    /// Asks the activity to copy the file `from` to the address `to` of
    /// another app. Returns whether it accepted; the result comes later
    /// through `nativeSessionWritten`.
    #[must_use]
    pub fn write_address(&self, id: u64, from: &str, to: &str) -> bool {
        self.call_with_file(self.write_address, id, from, to)
    }

    /// Asks the activity for an image of the source `source`, to be written in
    /// `folder`. Returns whether it accepted; the result comes later through
    /// `nativeImageResult`.
    #[must_use]
    pub fn pick_image(&self, id: u64, source: i32, folder: &str) -> bool {
        i64::try_from(id).is_ok_and(|id| {
            let args = vec![JValue { long: id }, JValue { int: source }];
            self.call_with_path(self.pick_image, args, folder)
        })
    }

    /// Asks the activity to draw one page of an open PDF to the PNG file
    /// `path`. Returns whether it accepted; the result comes later through
    /// `nativePdfResult`.
    #[must_use]
    pub fn render_pdf_page(&self, job: PdfJob, path: &str) -> bool {
        let Ok(doc) = i64::try_from(job.request.doc.get()) else {
            return false;
        };
        let (Ok(page), Ok(width), Ok(height)) = (
            i32::try_from(job.request.page),
            i32::try_from(job.width),
            i32::try_from(job.height),
        ) else {
            return false;
        };
        let args = vec![
            JValue { long: doc },
            JValue { int: page },
            JValue { int: width },
            JValue { int: height },
        ];
        self.call_with_path(self.render_pdf_page, args, path)
    }

    /// Asks the activity to close the PDF `doc`, which gives no result.
    pub fn close_pdf(&self, doc: u64) -> bool {
        i64::try_from(doc).is_ok_and(|doc| self.call(self.close_pdf, &[JValue { long: doc }]))
    }
}

impl Drop for JavaActivity {
    fn drop(&mut self) {
        // TEST: jni_slots_match_the_jni_specification
        type Detach = unsafe extern "C" fn(*mut JavaVM) -> i32;
        // TEST: jni_slots_match_the_jni_specification
        // SAFETY: `vm` is live, and this thread was attached by `attach`.
        unsafe { entry::<Detach, _>(self.vm, JNI_VM_DETACH_CURRENT_THREAD)(self.vm) };
    }
}
