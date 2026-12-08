//! The transcribe.cpp C API (vendor/transcribe, contract 0.2.4), loaded at run time. The struct layouts mirror the
//! koffi declarations in electron/asr-worker.ts field for field; `*_init` functions fill sizes and defaults.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;

#[repr(C)]
pub struct Ext {
    pub size: u64,
    pub kind: u32,
}

#[repr(C)]
pub struct ParakeetStreamExt {
    pub ext: Ext,
    pub att_context_right: i32,
}

#[repr(C)]
pub struct ModelLoadParams {
    pub struct_size: u64,
    pub backend: c_int,
    pub device: *mut c_void,
}

#[repr(C)]
pub struct SessionParams {
    pub struct_size: u64,
    pub n_threads: c_int,
    pub kv_type: c_int,
    pub n_ctx: i32,
}

#[repr(C)]
pub struct RunParams {
    pub struct_size: u64,
    pub task: c_int,
    pub timestamps: c_int,
    pub pnc: c_int,
    pub itn: c_int,
    pub diarize: c_int,
    pub language: *const c_char,
    pub target_language: *const c_char,
    pub keep_special_tags: bool,
    pub family: *mut c_void,
    pub spec_k_drafts: i32,
}

#[repr(C)]
pub struct StreamParams {
    pub struct_size: u64,
    pub family: *mut c_void,
    pub commit_policy: c_int,
    pub stable_prefix_agreement_n: u32,
}

#[repr(C)]
pub struct StreamUpdate {
    pub struct_size: u64,
    pub result_changed: bool,
    pub is_final: bool,
    pub revision: i32,
    pub input_received_ms: i64,
    pub audio_committed_ms: i64,
    pub buffered_ms: i64,
    pub committed_changed: bool,
    pub tentative_changed: bool,
}

#[repr(C)]
pub struct StreamText {
    pub struct_size: u64,
    pub full_text: *const c_char,
    pub full_text_bytes: u64,
    pub committed_text: *const c_char,
    pub committed_text_bytes: u64,
    pub tentative_text: *const c_char,
    pub tentative_text_bytes: u64,
    pub raw_tentative_start_bytes: u64,
}

pub const EXT_KIND_PARAKEET_STREAM: u32 = 1414744912;

type Status = c_int;

/// The library's functions, resolved once.
pub struct Lib {
    _lib: libloading::Library,
    init_backends: unsafe extern "C" fn(*const c_char) -> Status,
    status_string: unsafe extern "C" fn(Status) -> *const c_char,
    model_params_init: unsafe extern "C" fn(*mut ModelLoadParams),
    model_load: unsafe extern "C" fn(*const c_char, *mut ModelLoadParams, *mut *mut c_void) -> Status,
    session_params_init: unsafe extern "C" fn(*mut SessionParams),
    session_init: unsafe extern "C" fn(*mut c_void, *mut SessionParams, *mut *mut c_void) -> Status,
    pub model_free: unsafe extern "C" fn(*mut c_void),
    pub session_free: unsafe extern "C" fn(*mut c_void),
    pub run_params_init: unsafe extern "C" fn(*mut RunParams),
    pub stream_params_init: unsafe extern "C" fn(*mut StreamParams),
    pub stream_begin: unsafe extern "C" fn(*mut c_void, *mut RunParams, *mut StreamParams) -> Status,
    pub stream_feed: unsafe extern "C" fn(*mut c_void, *const f32, c_int, *mut StreamUpdate) -> Status,
    pub stream_finalize: unsafe extern "C" fn(*mut c_void, *mut StreamUpdate) -> Status,
    pub stream_get_text: unsafe extern "C" fn(*mut c_void, *mut StreamText) -> Status,
    pub stream_reset: unsafe extern "C" fn(*mut c_void),
    pub stream_update_init: unsafe extern "C" fn(*mut StreamUpdate),
    pub stream_text_init: unsafe extern "C" fn(*mut StreamText),
    pub run: unsafe extern "C" fn(*mut c_void, *const f32, c_int, *mut RunParams) -> Status,
    pub full_text: unsafe extern "C" fn(*mut c_void) -> *const c_char,
}

fn lib_file(dir: &Path) -> std::path::PathBuf {
    if cfg!(windows) {
        dir.join("transcribe.dll")
    } else if cfg!(target_os = "macos") {
        dir.join("libtranscribe.dylib")
    } else {
        dir.join("libtranscribe.so")
    }
}

#[cfg(windows)]
unsafe fn open(path: &Path) -> Result<libloading::Library, libloading::Error> {
    // ggml*.dll sit next to transcribe.dll: let Windows resolve them from that folder.
    use libloading::os::windows::{Library, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR};
    Library::load_with_flags(path, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS).map(Into::into)
}

#[cfg(not(windows))]
unsafe fn open(path: &Path) -> Result<libloading::Library, libloading::Error> {
    libloading::Library::new(path)
}

macro_rules! sym {
    ($lib:expr, $name:literal) => {
        *$lib.get(concat!($name, "\0").as_bytes()).map_err(|e| format!("{}: {e}", $name))?
    };
}

impl Lib {
    /// Loads the library from `dir` and initialises its compute backends.
    pub fn load(dir: &Path) -> Result<Lib, String> {
        unsafe {
            let lib = open(&lib_file(dir)).map_err(|e| format!("loading the speech library: {e}"))?;
            let l = Lib {
                init_backends: sym!(lib, "transcribe_init_backends"),
                status_string: sym!(lib, "transcribe_status_string"),
                model_params_init: sym!(lib, "transcribe_model_load_params_init"),
                model_load: sym!(lib, "transcribe_model_load_file"),
                session_params_init: sym!(lib, "transcribe_session_params_init"),
                session_init: sym!(lib, "transcribe_session_init"),
                model_free: sym!(lib, "transcribe_model_free"),
                session_free: sym!(lib, "transcribe_session_free"),
                run_params_init: sym!(lib, "transcribe_run_params_init"),
                stream_params_init: sym!(lib, "transcribe_stream_params_init"),
                stream_begin: sym!(lib, "transcribe_stream_begin"),
                stream_feed: sym!(lib, "transcribe_stream_feed"),
                stream_finalize: sym!(lib, "transcribe_stream_finalize"),
                stream_get_text: sym!(lib, "transcribe_stream_get_text"),
                stream_reset: sym!(lib, "transcribe_stream_reset"),
                stream_update_init: sym!(lib, "transcribe_stream_update_init"),
                stream_text_init: sym!(lib, "transcribe_stream_text_init"),
                run: sym!(lib, "transcribe_run"),
                full_text: sym!(lib, "transcribe_full_text"),
                _lib: lib,
            };
            let dir_c = CString::new(dir.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
            l.check((l.init_backends)(dir_c.as_ptr()), "loading compute backends")?;
            Ok(l)
        }
    }

    pub fn check(&self, status: Status, what: &str) -> Result<(), String> {
        if status == 0 {
            return Ok(());
        }
        let msg = unsafe { CStr::from_ptr((self.status_string)(status)) }.to_string_lossy().into_owned();
        Err(format!("{what}: {msg}"))
    }

    pub fn load_model(&self, path: &Path, backend: c_int) -> Result<*mut c_void, String> {
        unsafe {
            let mut p: ModelLoadParams = std::mem::zeroed();
            (self.model_params_init)(&mut p);
            p.backend = backend; // 1 = CPU: predictable on every machine
            let path_c = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
            let mut out: *mut c_void = std::ptr::null_mut();
            self.check((self.model_load)(path_c.as_ptr(), &mut p, &mut out), "loading the speech model")?;
            Ok(out)
        }
    }

    pub fn session(&self, model: *mut c_void, threads: c_int) -> Result<*mut c_void, String> {
        unsafe {
            let mut p: SessionParams = std::mem::zeroed();
            (self.session_params_init)(&mut p);
            p.n_threads = threads;
            let mut out: *mut c_void = std::ptr::null_mut();
            self.check((self.session_init)(model, &mut p, &mut out), "opening a speech session")?;
            Ok(out)
        }
    }
}

/// Reads a C string of known length (or NUL-terminated when the length is 0).
pub unsafe fn text_of(ptr: *const c_char, bytes: u64) -> String {
    if ptr.is_null() {
        return String::new();
    }
    if bytes > 0 {
        String::from_utf8_lossy(std::slice::from_raw_parts(ptr as *const u8, bytes as usize)).into_owned()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}
