//! Small JNI boundary. Keep link and range behavior identical on both platforms.
#[path = "../../../src/clip.rs"]
mod clip;

use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::{jboolean, jdouble, jstring},
};

fn read(env: &mut JNIEnv<'_>, s: &JString<'_>) -> Option<String> {
    env.get_string(s).ok().map(Into::into)
}

fn send(env: &JNIEnv<'_>, s: &str) -> jstring {
    env.new_string(s)
        .map_or(std::ptr::null_mut(), |v| v.into_raw())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_midnitefox_kitclip_Core_paste(
    mut env: JNIEnv,
    _: JClass,
    value: JString,
) -> jstring {
    let url = read(&mut env, &value).and_then(|v| clip::pasted(&v));
    send(&env, url.as_deref().unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_midnitefox_kitclip_Core_time(
    env: JNIEnv,
    _: JClass,
    seconds: jdouble,
) -> jstring {
    send(&env, &clip::time(seconds))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_midnitefox_kitclip_Core_parse(
    mut env: JNIEnv,
    _: JClass,
    value: JString,
) -> jdouble {
    read(&mut env, &value)
        .and_then(|v| clip::parse_time(&v))
        .unwrap_or(-1.)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_midnitefox_kitclip_Core_marker(
    _: JNIEnv,
    _: JClass,
    first: jboolean,
    requested: jdouble,
    other: jdouble,
    duration: jdouble,
) -> jdouble {
    clip::marker(first != 0, requested, other, duration)
}

#[derive(Clone, Copy)]
struct Range {
    start: f64,
    end: f64,
}
#[path = "../../../src/h3_rules.rs"]
#[allow(dead_code)]
mod h3;

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_midnitefox_kitclip_Core_snap(
    env: JNIEnv,
    _: JClass,
    total: jdouble,
    first: jboolean,
    at: jdouble,
    other: jdouble,
    preset: i32,
) -> jni::sys::jdoubleArray {
    let result = if let Some(&lock) = preset
        .checked_sub(5)
        .and_then(|i| h3::Length::ALL.get(i as usize))
    {
        if !lock.fits(total) || !at.is_finite() {
            return std::ptr::null_mut();
        }
        Some(lock.positioned(total, if first != 0 { at } else { at - lock.seconds() }))
    } else {
        h3::snap(total, first != 0, at, other)
    };
    let Some(r) = result else {
        return std::ptr::null_mut();
    };
    let Ok(a) = env.new_double_array(2) else {
        return std::ptr::null_mut();
    };
    if env
        .set_double_array_region(&a, 0, &[r.start, r.end])
        .is_err()
    {
        return std::ptr::null_mut();
    }
    a.into_raw()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_midnitefox_kitclip_Core_fit(
    env: JNIEnv,
    _: JClass,
    w: jdouble,
    h: jdouble,
) -> jni::sys::jintArray {
    if !w.is_finite() || !h.is_finite() || w < 2. || h < 2. {
        return std::ptr::null_mut();
    }
    let Ok(a) = env.new_int_array(4) else {
        return std::ptr::null_mut();
    };
    if env
        .set_int_array_region(&a, 0, &h3::fit(w, h).map(|v| v as i32))
        .is_err()
    {
        return std::ptr::null_mut();
    }
    a.into_raw()
}

#[cfg(test)]
mod tests {
    use super::clip::*;
    #[test]
    fn shared_text_and_trim() {
        assert_eq!(
            pasted("Watch! (https://example.org/x?a=3&b=4).").as_deref(),
            Some("https://example.org/x?a=3&b=4")
        );
        assert!(pasted("file:///sample.mp4").is_none());
        assert!(pasted("https://user@example.org/").is_none());
        assert_eq!(parse_time(&time(3612.34)), Some(3612.34));
        assert!(parse_time("01:63").is_none());
        assert_eq!(marker(true, 10., 8., 12.), 7.99);
        assert_eq!(marker(false, 10., 2., 9.994), 9.994);
    }
}
