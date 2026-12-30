//! Minimal, verified JNI C-ABI helpers (zero external `jni` crate required).
//!
//! All `JNINativeInterface_` vtable slot indices were verified directly against
//! OpenJDK `include/jni.h` (`total: 236` slots):
//! - `167`: `NewStringUTF`
//! - `169`: `GetStringUTFChars`
//! - `170`: `ReleaseStringUTFChars`
//! - `171`: `GetArrayLength`
//! - `200`: `GetByteArrayRegion`
//! - `212`: `SetLongArrayRegion`
//! - `230`: `GetDirectBufferAddress`
//! - `231`: `GetDirectBufferCapacity`

use std::ffi::{CStr, CString, c_char, c_void};

pub type JBoolean = u8;
pub type JByte = i8;
pub type JInt = i32;
pub type JLong = i64;
pub type JSize = i32;
pub type JObject = *mut c_void;
pub type JClass = JObject;
pub type JString = JObject;
pub type JArray = JObject;
pub type JByteArray = JObject;
pub type JLongArray = JObject;
pub type JniEnv = *mut *const *const c_void;

pub const JNI_TRUE: JBoolean = 1;
pub const JNI_FALSE: JBoolean = 0;

const SLOT_NEW_STRING_UTF: usize = 167;
const SLOT_GET_STRING_UTF_CHARS: usize = 169;
const SLOT_RELEASE_STRING_UTF_CHARS: usize = 170;
const SLOT_GET_ARRAY_LENGTH: usize = 171;
const SLOT_GET_BYTE_ARRAY_REGION: usize = 200;
const SLOT_SET_LONG_ARRAY_REGION: usize = 212;
const SLOT_GET_DIRECT_BUFFER_ADDRESS: usize = 230;
const SLOT_GET_DIRECT_BUFFER_CAPACITY: usize = 231;

#[inline]
unsafe fn vtable_fn(env: JniEnv, slot: usize) -> *const c_void {
    unsafe { *(*env).add(slot) }
}

/// Allocate a Java UTF-8 string (returns null on allocation failure or NUL byte).
pub unsafe fn new_string_utf(env: JniEnv, text: &str) -> JString {
    if env.is_null() {
        return std::ptr::null_mut();
    }
    let Ok(cstr) = CString::new(text.replace('\0', "")) else {
        return std::ptr::null_mut();
    };
    let f: unsafe extern "C" fn(JniEnv, *const c_char) -> JString =
        unsafe { std::mem::transmute(vtable_fn(env, SLOT_NEW_STRING_UTF)) };
    unsafe { f(env, cstr.as_ptr()) }
}

/// Copy a nullable Java `String` into an owned Rust `String`.
pub unsafe fn get_string_opt(env: JniEnv, jstr: JString) -> Option<String> {
    if env.is_null() || jstr.is_null() {
        return None;
    }
    let get: unsafe extern "C" fn(JniEnv, JString, *mut JBoolean) -> *const c_char =
        unsafe { std::mem::transmute(vtable_fn(env, SLOT_GET_STRING_UTF_CHARS)) };
    let rel: unsafe extern "C" fn(JniEnv, JString, *const c_char) =
        unsafe { std::mem::transmute(vtable_fn(env, SLOT_RELEASE_STRING_UTF_CHARS)) };
    let ptr = unsafe { get(env, jstr, std::ptr::null_mut()) };
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    unsafe { rel(env, jstr, ptr) };
    Some(s)
}

/// Copy a nullable Java `byte[]` into an owned `Vec<u8>`.
pub unsafe fn get_byte_array_opt(env: JniEnv, arr: JByteArray) -> Option<Vec<u8>> {
    if env.is_null() || arr.is_null() {
        return None;
    }
    let get_len: unsafe extern "C" fn(JniEnv, JArray) -> JSize =
        unsafe { std::mem::transmute(vtable_fn(env, SLOT_GET_ARRAY_LENGTH)) };
    let len = unsafe { get_len(env, arr) };
    if len <= 0 {
        return Some(Vec::new());
    }
    let mut out = vec![0u8; len as usize];
    let get_region: unsafe extern "C" fn(JniEnv, JByteArray, JSize, JSize, *mut JByte) =
        unsafe { std::mem::transmute(vtable_fn(env, SLOT_GET_BYTE_ARRAY_REGION)) };
    unsafe { get_region(env, arr, 0, len, out.as_mut_ptr() as *mut JByte) };
    Some(out)
}

/// Write a slice of `i64` stats into a Java `long[]` starting at index 0.
pub unsafe fn set_long_array(env: JniEnv, arr: JLongArray, values: &[i64]) {
    if env.is_null() || arr.is_null() || values.is_empty() {
        return;
    }
    let get_len: unsafe extern "C" fn(JniEnv, JArray) -> JSize =
        unsafe { std::mem::transmute(vtable_fn(env, SLOT_GET_ARRAY_LENGTH)) };
    let cap = unsafe { get_len(env, arr) };
    let count = values.len().min(cap.max(0) as usize);
    if count == 0 {
        return;
    }
    let set_region: unsafe extern "C" fn(JniEnv, JLongArray, JSize, JSize, *const JLong) =
        unsafe { std::mem::transmute(vtable_fn(env, SLOT_SET_LONG_ARRAY_REGION)) };
    unsafe { set_region(env, arr, 0, count as JSize, values.as_ptr()) };
}

/// Access a direct `java.nio.ByteBuffer` as a mutable byte slice.
pub unsafe fn direct_buffer_mut<'a>(env: JniEnv, buf: JObject) -> Option<&'a mut [u8]> {
    if env.is_null() || buf.is_null() {
        return None;
    }
    let get_addr: unsafe extern "C" fn(JniEnv, JObject) -> *mut c_void =
        unsafe { std::mem::transmute(vtable_fn(env, SLOT_GET_DIRECT_BUFFER_ADDRESS)) };
    let get_cap: unsafe extern "C" fn(JniEnv, JObject) -> JLong =
        unsafe { std::mem::transmute(vtable_fn(env, SLOT_GET_DIRECT_BUFFER_CAPACITY)) };
    let ptr = unsafe { get_addr(env, buf) } as *mut u8;
    let cap = unsafe { get_cap(env, buf) };
    if ptr.is_null() || cap <= 0 {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts_mut(ptr, cap as usize) })
}
