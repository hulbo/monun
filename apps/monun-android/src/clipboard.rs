//! Android's clipboard (`ClipboardManager`), reached through JNI: egui-winit has none on Android,
//! so a copy would stay in the app and a paste would see nothing another app copied.
//!
//! The application, the `Context` the clipboard is asked of, comes from
//! `ActivityThread.currentApplication()` (a framework method apps may call, though not in the
//! SDK), so no raw pointer needs wrapping: every call is the `jni` crate's checked kind, and a Java
//! exception comes back as an error (`attach_current_thread` catches it). An error is logged and
//! reads as an empty clipboard.

use jni::errors::Error;
use jni::objects::{JObject, JString, JValue};
use jni::{Env, JavaVM, jni_sig, jni_str};

/// The label a copy carries (some clipboard lists show it).
const LABEL: &str = "Monun";

/// The clipboard's text: its first item as text (`coerceToText`: a link's address, a file's
/// text, an HTML copy's plain text). `None` with nothing there or no reading it (Android lets only
/// the app with the focus read).
pub fn text() -> Option<String> {
    read("text", |env| {
        let Some((app, item)) = first_item(env)? else { return Ok(None) };
        let text = env
            .call_method(&item, jni_str!("coerceToText"), jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"), &[JValue::from(&app)])?
            .l()?;
        string_of(env, text)
    })
}

/// The clipboard's HTML, when its first item has some (a spreadsheet's cells).
pub fn html() -> Option<String> {
    read("HTML", |env| {
        let Some((_, item)) = first_item(env)? else { return Ok(None) };
        let html = env.call_method(&item, jni_str!("getHtmlText"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        string_of(env, html)
    })
}

/// Puts `text` on the clipboard.
pub fn set_text(text: &str) -> Result<(), String> {
    write(|env| {
        let (label, text) = (env.new_string(LABEL)?, env.new_string(text)?);
        env.call_static_method(
            jni_str!("android/content/ClipData"),
            jni_str!("newPlainText"),
            jni_sig!("(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"),
            &[JValue::from(&label), JValue::from(&text)],
        )?
        .l()
    })
}

/// Puts `html` on the clipboard with `text` for the apps that take text alone.
pub fn set_html(html: &str, text: &str) -> Result<(), String> {
    write(|env| {
        let (label, text, html) = (env.new_string(LABEL)?, env.new_string(text)?, env.new_string(html)?);
        env.call_static_method(
            jni_str!("android/content/ClipData"),
            jni_str!("newHtmlText"),
            jni_sig!("(Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/String;)Landroid/content/ClipData;"),
            &[JValue::from(&label), JValue::from(&text), JValue::from(&html)],
        )?
        .l()
    })
}

/// Runs `f` on this thread attached to the VM; an error is logged and is `None`.
fn read(what: &str, f: impl FnOnce(&mut Env) -> Result<Option<String>, Error>) -> Option<String> {
    match JavaVM::singleton().and_then(|vm| vm.attach_current_thread(f)) {
        Ok(found) => found,
        Err(e) => {
            log::warn!("clipboard: reading its {what}: {e}");
            None
        }
    }
}

/// Makes a `ClipData` with `clip` and puts it on the clipboard.
fn write(clip: impl for<'local> FnOnce(&mut Env<'local>) -> Result<JObject<'local>, Error>) -> Result<(), String> {
    let written = JavaVM::singleton().and_then(|vm| {
        vm.attach_current_thread(|env| -> Result<(), Error> {
            let (_, manager) = clipboard(env)?;
            let clip = clip(env)?;
            env.call_method(&manager, jni_str!("setPrimaryClip"), jni_sig!("(Landroid/content/ClipData;)V"), &[JValue::from(&clip)])?;
            Ok(())
        })
    });
    written.map_err(|e| {
        log::warn!("clipboard: writing: {e}");
        e.to_string()
    })
}

/// The application and its `ClipboardManager`.
fn clipboard<'local>(env: &mut Env<'local>) -> Result<(JObject<'local>, JObject<'local>), Error> {
    let app = env
        .call_static_method(jni_str!("android/app/ActivityThread"), jni_str!("currentApplication"), jni_sig!("()Landroid/app/Application;"), &[])?
        .l()?;
    if app.is_null() {
        return Err(Error::NullPtr("ActivityThread.currentApplication"));
    }
    let name = env.new_string("clipboard")?;
    let manager =
        env.call_method(&app, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[JValue::from(&name)])?.l()?;
    if manager.is_null() {
        return Err(Error::NullPtr("Context.getSystemService(clipboard)"));
    }
    Ok((app, manager))
}

/// The application and the clipboard's first item, if it holds one.
fn first_item<'local>(env: &mut Env<'local>) -> Result<Option<(JObject<'local>, JObject<'local>)>, Error> {
    let (app, manager) = clipboard(env)?;
    let clip = env.call_method(&manager, jni_str!("getPrimaryClip"), jni_sig!("()Landroid/content/ClipData;"), &[])?.l()?;
    if clip.is_null() {
        return Ok(None);
    }
    if env.call_method(&clip, jni_str!("getItemCount"), jni_sig!("()I"), &[])?.i()? < 1 {
        return Ok(None);
    }
    let item = env.call_method(&clip, jni_str!("getItemAt"), jni_sig!("(I)Landroid/content/ClipData$Item;"), &[JValue::Int(0)])?.l()?;
    Ok((!item.is_null()).then_some((app, item)))
}

/// A `CharSequence` (or `String`) as Rust's, `None` for a null.
fn string_of<'local>(env: &mut Env<'local>, chars: JObject<'local>) -> Result<Option<String>, Error> {
    if chars.is_null() {
        return Ok(None);
    }
    let string = env.call_method(&chars, jni_str!("toString"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
    let string = env.cast_local::<JString>(string)?;
    if string.is_null() {
        return Ok(None);
    }
    string.try_to_string(env).map(Some)
}
