#![allow(non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::ptr;

pub type jboolean = u8;
pub type jbyte = i8;
pub type jchar = u16;
pub type jint = i32;
pub type jsize = jint;
pub type jobject = *mut c_void;
pub type jclass = jobject;
pub type jstring = jobject;
pub type jarray = jobject;
pub type jbyteArray = jobject;

pub const JNI_FALSE: jboolean = 0;
pub const JNI_ABORT: jint = 2;

/// Opaque JNIEnv handle (`*const *const c_void` pointing to `JNINativeInterface` vtable).
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct JNIEnv(*const *const c_void);

// Verified directly against Android NDK 28.2 jni.h `struct JNINativeInterface`.
const SLOT_NEW_STRING: usize = 163;
const SLOT_GET_STRING_LENGTH: usize = 164;
const SLOT_GET_STRING_CHARS: usize = 165;
const SLOT_RELEASE_STRING_CHARS: usize = 166;
const SLOT_GET_ARRAY_LENGTH: usize = 171;
const SLOT_GET_BYTE_ARRAY_ELEMENTS: usize = 184;
const SLOT_RELEASE_BYTE_ARRAY_ELEMENTS: usize = 192;

type FnNewString = unsafe extern "C" fn(JNIEnv, *const jchar, jsize) -> jstring;
type FnGetStringLength = unsafe extern "C" fn(JNIEnv, jstring) -> jsize;
type FnGetStringChars = unsafe extern "C" fn(JNIEnv, jstring, *mut jboolean) -> *const jchar;
type FnReleaseStringChars = unsafe extern "C" fn(JNIEnv, jstring, *const jchar);
type FnGetArrayLength = unsafe extern "C" fn(JNIEnv, jarray) -> jsize;
type FnGetByteArrayElements = unsafe extern "C" fn(JNIEnv, jbyteArray, *mut jboolean) -> *mut jbyte;
type FnReleaseByteArrayElements = unsafe extern "C" fn(JNIEnv, jbyteArray, *mut jbyte, jint);

impl JNIEnv {
    #[inline]
    unsafe fn vtable_fn<T: Copy>(self, slot: usize) -> T {
        debug_assert!(!self.0.is_null());
        unsafe {
            let table = *self.0 as *const *const c_void;
            let fn_ptr = *table.add(slot);
            std::mem::transmute_copy::<*const c_void, T>(&fn_ptr)
        }
    }

    /// Converts a Rust UTF-8 string into an ART/JVM `jstring` using UTF-16 (`NewString`),
    /// avoiding Modified-UTF-8 crashes on emojis, Devanagari, CJK, or embedded NULs.
    pub unsafe fn new_jstring(self, s: &str) -> jstring {
        if self.0.is_null() {
            return ptr::null_mut();
        }
        let u16s: Vec<u16> = s.encode_utf16().collect();
        let len = i32::try_from(u16s.len()).unwrap_or(0);
        let f: FnNewString = unsafe { self.vtable_fn(SLOT_NEW_STRING) };
        let raw_ptr = if len == 0 {
            [].as_ptr()
        } else {
            u16s.as_ptr()
        };
        unsafe { f(self, raw_ptr, len) }
    }

    /// Reads a Java `String` into an owned Rust `String` via UTF-16 (`GetStringChars`).
    pub unsafe fn read_jstring(self, js: jstring) -> String {
        if self.0.is_null() || js.is_null() {
            return String::new();
        }
        let get_len: FnGetStringLength = unsafe { self.vtable_fn(SLOT_GET_STRING_LENGTH) };
        let get_chars: FnGetStringChars = unsafe { self.vtable_fn(SLOT_GET_STRING_CHARS) };
        let rel_chars: FnReleaseStringChars = unsafe { self.vtable_fn(SLOT_RELEASE_STRING_CHARS) };
        let len = unsafe { get_len(self, js) }.max(0) as usize;
        if len == 0 {
            return String::new();
        }
        let mut is_copy = JNI_FALSE;
        let ptr = unsafe { get_chars(self, js, &mut is_copy) };
        if ptr.is_null() {
            return String::new();
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        let out = String::from_utf16_lossy(slice);
        unsafe { rel_chars(self, js, ptr) };
        out
    }

    /// Copies a Java `byte[]` into an owned Rust `Vec<u8>`.
    pub unsafe fn read_jbyte_array(self, arr: jbyteArray) -> Vec<u8> {
        if self.0.is_null() || arr.is_null() {
            return Vec::new();
        }
        let get_len: FnGetArrayLength = unsafe { self.vtable_fn(SLOT_GET_ARRAY_LENGTH) };
        let get_el: FnGetByteArrayElements = unsafe { self.vtable_fn(SLOT_GET_BYTE_ARRAY_ELEMENTS) };
        let rel_el: FnReleaseByteArrayElements =
            unsafe { self.vtable_fn(SLOT_RELEASE_BYTE_ARRAY_ELEMENTS) };
        let len = unsafe { get_len(self, arr) }.max(0) as usize;
        if len == 0 {
            return Vec::new();
        }
        let mut is_copy = JNI_FALSE;
        let ptr = unsafe { get_el(self, arr, &mut is_copy) };
        if ptr.is_null() {
            return Vec::new();
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, len) };
        let out = slice.to_vec();
        unsafe { rel_el(self, arr, ptr, JNI_ABORT) };
        out
    }
}
