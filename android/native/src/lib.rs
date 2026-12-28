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
