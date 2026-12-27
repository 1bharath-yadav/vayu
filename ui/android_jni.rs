//! Isolated Android JNI bridge (`#![allow(unsafe_code)]`).
//!
//! Uses standard ART-discovered `Java_dev_vayu_bubble_VayuAndroidBridge_*` symbols so it NEVER
//! collides with `rune::android_main!`'s `JNI_OnLoad`. Stores only sandbox paths, a `JavaVM*`,
//! and a global ref to the `VayuAndroidBridge` class — never any raw `Activity` reference.

#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone)]
pub struct AndroidEvent {
    pub kind: String,
    pub payload_json: String,
}

static FILES_DIR: OnceLock<PathBuf> = OnceLock::new();
static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();
static DEVICE_ABI: OnceLock<String> = OnceLock::new();
static EVENTS: OnceLock<Mutex<VecDeque<AndroidEvent>>> = OnceLock::new();
static ACTIVITY_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn event_queue() -> &'static Mutex<VecDeque<AndroidEvent>> {
    EVENTS.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub fn files_dir() -> Option<PathBuf> {
    FILES_DIR.get().cloned()
}

pub fn cache_dir() -> Option<PathBuf> {
    CACHE_DIR.get().cloned()
}

pub fn device_abi() -> &'static str {
    DEVICE_ABI.get().map(String::as_str).unwrap_or("unknown")
}

pub fn is_activity_active() -> bool {
    ACTIVITY_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn push_event(kind: String, payload_json: String) {
    if let Ok(mut q) = event_queue().lock() {
        if q.len() >= 128 {
            q.pop_front();
        }
        q.push_back(AndroidEvent { kind, payload_json });
    }
}

pub fn drain_events() -> Vec<AndroidEvent> {
    let Ok(mut q) = event_queue().lock() else {
        return Vec::new();
    };
    q.drain(..).collect()
}

#[cfg(target_os = "android")]
mod jni_impl {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

    type JObject = *mut c_void;
    type JClass = *mut c_void;
    type JString = *mut c_void;
    type JMethodId = *mut c_void;
    type JBool = u8;

    // All JNI slots verified directly against NDK 29.0.14206865 include/jni.h.
    type JniEnv = *mut *const *const c_void;
    type JavaVm = *mut *const *const c_void;

    const JNI_VERSION_1_6: i32 = 0x0001_0006;
    const JNI_OK: i32 = 0;

    static JAVA_VM: AtomicPtr<*const *const c_void> = AtomicPtr::new(std::ptr::null_mut());
    static BRIDGE_CLASS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static HANDLE_CMD_ID: AtomicUsize = AtomicUsize::new(0);

    unsafe fn env_get_java_vm(env: JniEnv) -> JavaVm {
        let table = unsafe { *env };
        let fn_ptr: unsafe extern "system" fn(JniEnv, *mut JavaVm) -> i32 =
            unsafe { std::mem::transmute(*table.add(219)) };
        let mut vm: JavaVm = std::ptr::null_mut();
        unsafe { let _ = fn_ptr(env, &mut vm); }
        vm
    }

    unsafe fn jstring_to_string(env: JniEnv, js: JString) -> String {
        if js.is_null() { return String::new(); }
        let table = unsafe { *env };
        let get: unsafe extern "system" fn(JniEnv, JString, *mut JBool) -> *const c_char =
            unsafe { std::mem::transmute(*table.add(169)) };
        let rel: unsafe extern "system" fn(JniEnv, JString, *const c_char) =
            unsafe { std::mem::transmute(*table.add(170)) };
        let ptr = unsafe { get(env, js, std::ptr::null_mut()) };
        if ptr.is_null() { return String::new(); }
        let out = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
        unsafe { rel(env, js, ptr) };
        out
    }

    pub fn dispatch_cmd(cmd: &str, payload_json: &str) -> bool {
        let vm = JAVA_VM.load(Ordering::Acquire);
        let cls = BRIDGE_CLASS.load(Ordering::Acquire);
        let mid = HANDLE_CMD_ID.load(Ordering::Acquire) as JMethodId;
        if vm.is_null() || cls.is_null() || mid.is_null() {
            return false;
        }
        let vm_table = unsafe { *vm };
        // JNIInvokeInterface: AttachCurrentThread = slot 4, GetEnv = slot 6.
        let get_env: unsafe extern "system" fn(JavaVm, *mut JniEnv, i32) -> i32 =
            unsafe { std::mem::transmute(*vm_table.add(6)) };
        let attach_thread: unsafe extern "system" fn(JavaVm, *mut JniEnv, *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vm_table.add(4)) };
        let mut env: JniEnv = std::ptr::null_mut();
        let rc = unsafe { get_env(vm, &mut env, JNI_VERSION_1_6) };
        if rc != JNI_OK || env.is_null() {
            let attach_rc = unsafe { attach_thread(vm, &mut env, std::ptr::null_mut()) };
            if attach_rc != JNI_OK || env.is_null() {
                return false;
            }
        }
        let Ok(c_cmd) = CString::new(cmd) else { return false; };
        let Ok(c_pay) = CString::new(payload_json) else { return false; };
        let table = unsafe { *env };
        let new_utf: unsafe extern "system" fn(JniEnv, *const c_char) -> JString =
            unsafe { std::mem::transmute(*table.add(167)) };
        let call_bool_a: unsafe extern "system" fn(JniEnv, JClass, JMethodId, *const u64) -> JBool =
            unsafe { std::mem::transmute(*table.add(119)) };
        let del_local: unsafe extern "system" fn(JniEnv, JObject) =
            unsafe { std::mem::transmute(*table.add(23)) };
        let exc_check: unsafe extern "system" fn(JniEnv) -> JBool =
            unsafe { std::mem::transmute(*table.add(228)) };
        let exc_clear: unsafe extern "system" fn(JniEnv) =
            unsafe { std::mem::transmute(*table.add(17)) };

        let j_cmd = unsafe { new_utf(env, c_cmd.as_ptr()) };
        let j_pay = unsafe { new_utf(env, c_pay.as_ptr()) };
        if j_cmd.is_null() || j_pay.is_null() {
            return false;
        }
        let args: [u64; 2] = [j_cmd as usize as u64, j_pay as usize as u64];
        let ok = unsafe { call_bool_a(env, cls, mid, args.as_ptr()) } != 0;
        if unsafe { exc_check(env) } != 0 {
            unsafe { exc_clear(env) };
        }
        unsafe {
            del_local(env, j_cmd);
            del_local(env, j_pay);
        }
        ok
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn Java_dev_vayu_bubble_VayuAndroidBridge_nativeInit(
        env: JniEnv,
        cls: JClass,
        files_dir_js: JString,
        cache_dir_js: JString,
        abi_js: JString,
    ) {
        let f = unsafe { jstring_to_string(env, files_dir_js) };
        let c = unsafe { jstring_to_string(env, cache_dir_js) };
        let a = unsafe { jstring_to_string(env, abi_js) };
        if !f.is_empty() { let _ = FILES_DIR.set(PathBuf::from(f)); }
        if !c.is_empty() { let _ = CACHE_DIR.set(PathBuf::from(c)); }
        if !a.is_empty() { let _ = DEVICE_ABI.set(a); }

        let vm = unsafe { env_get_java_vm(env) };
        if !vm.is_null() {
            JAVA_VM.store(vm, Ordering::Release);
        }
        let table = unsafe { (*env) as *const *const c_void };
        // NewGlobalRef = slot 21, GetStaticMethodID = slot 113.
        let new_global: unsafe extern "system" fn(JniEnv, JObject) -> JObject =
            unsafe { std::mem::transmute(*table.add(21)) };
        let get_static_mid: unsafe extern "system" fn(JniEnv, JClass, *const c_char, *const c_char) -> JMethodId =
            unsafe { std::mem::transmute(*table.add(113)) };
        let global_cls = unsafe { new_global(env, cls) };
        if !global_cls.is_null() {
            BRIDGE_CLASS.store(global_cls, Ordering::Release);
            let name = c"handleCommand";
            let sig = c"(Ljava/lang/String;Ljava/lang/String;)Z";
            let mid = unsafe { get_static_mid(env, global_cls, name.as_ptr(), sig.as_ptr()) };
            if !mid.is_null() {
                HANDLE_CMD_ID.store(mid as usize, Ordering::Release);
            }
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn Java_dev_vayu_bubble_VayuAndroidBridge_nativeOnSystemEvent(
        env: JniEnv,
        _cls: JClass,
        kind_js: JString,
        payload_js: JString,
    ) {
        let kind = unsafe { jstring_to_string(env, kind_js) };
        let payload = unsafe { jstring_to_string(env, payload_js) };
        if !kind.is_empty() {
            push_event(kind, payload);
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn Java_dev_vayu_bubble_VayuAndroidBridge_nativeSetActivityActive(
        _env: JniEnv,
        _cls: JClass,
        active: JBool,
    ) {
        ACTIVITY_ACTIVE.store(active != 0, Ordering::Relaxed);
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn Java_dev_vayu_bubble_VayuAndroidBridge_nativeDecodeQr(
        env: JniEnv,
        _cls: JClass,
        width: i32,
        height: i32,
        luma_arr: JObject,
    ) -> JString {
        if env.is_null() || luma_arr.is_null() || width <= 0 || height <= 0 {
            return std::ptr::null_mut();
        }
        let table = unsafe { *env };
        // Verified NDK 29.0.14206865 slots: NewStringUTF=167, GetArrayLength=171, GetByteArrayRegion=200.
        let get_len: unsafe extern "system" fn(JniEnv, JObject) -> i32 =
            unsafe { std::mem::transmute(*table.add(171)) };
        let get_region: unsafe extern "system" fn(JniEnv, JObject, i32, i32, *mut u8) =
            unsafe { std::mem::transmute(*table.add(200)) };
        let new_utf: unsafe extern "system" fn(JniEnv, *const c_char) -> JString =
            unsafe { std::mem::transmute(*table.add(167)) };

        let len = unsafe { get_len(env, luma_arr) };
        let need = (width as usize).saturating_mul(height as usize);
        if len <= 0 || (len as usize) < need || need > 4_000_000 {
            return std::ptr::null_mut();
        }
        let mut buf = vec![0u8; need];
        unsafe { get_region(env, luma_arr, 0, need as i32, buf.as_mut_ptr()) };
        let Some(decoded) = crate::qr_decode::decode_qr_luma(width as usize, height as usize, &buf) else {
            return std::ptr::null_mut();
        };
        let Ok(cs) = CString::new(decoded) else {
            return std::ptr::null_mut();
        };
        unsafe { new_utf(env, cs.as_ptr()) }
    }
}

#[cfg(target_os = "android")]
pub fn dispatch_android_cmd(cmd: &str, payload_json: &str) -> bool {
    jni_impl::dispatch_cmd(cmd, payload_json)
}

#[cfg(not(target_os = "android"))]
pub fn dispatch_android_cmd(_cmd: &str, _payload_json: &str) -> bool {
    false
}
