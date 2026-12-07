//! Text from Android's input methods: Korean composed on a phone's keyboard or on a DeX
//! keyboard's (Ctrl+Space). The NativeActivity's own view gives an input method nothing to compose
//! into, so with Korean chosen the letters still came as English keys; winit has no input method
//! on Android.
//!
//! `java/kr/hulbo/monun/TextInput.java` (built into a dex by `build.rs`, embedded here and loaded
//! with an `InMemoryDexClassLoader`) puts a view that takes the input method's text into the
//! activity. While egui has a text field focused ([`ImeOut`]) the view is a text editor; what the
//! input method composes and commits comes back as egui's IME events ([`take`]), which every
//! `TextEdit` handles as on a PC, and what it deletes or moves as keys. A thread waits in Java for
//! them and asks egui to repaint. The field's text around the caret goes the other way, so the
//! input method's idea of the text is the field's (a keyboard undoing its correction on Backspace
//! edits what is there).
//!
//! Every call is the `jni` crate's checked kind, as in `clipboard.rs`. If the dex doesn't load,
//! that is logged and the app goes on as before (keys only).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use jni::errors::Error;
use jni::objects::{Global, JClass, JString, JValue};
use jni::{JavaVM, jni_sig, jni_str};

/// `TextInput` and the classes it needs, built by `build.rs`.
static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/classes.dex"));

/// `kr.hulbo.monun.TextInput`, once loaded.
static CLASS: OnceLock<Global<JClass<'static>>> = OnceLock::new();

/// Whether this pass took events of the input method's: the field's text then goes back to it
/// even if unchanged (one sent while more were on their way was ignored).
static TOOK: AtomicBool = AtomicBool::new(false);

/// What the input method is composing, as the app shows it.
static COMPOSING: Mutex<String> = Mutex::new(String::new());

/// Loads `TextInput`, puts its view into the activity, and starts the thread that wakes egui as
/// text comes.
pub fn start(ctx: &egui::Context) {
    let loaded = JavaVM::singleton().and_then(|vm| {
        vm.attach_current_thread(|env| -> Result<Global<JClass<'static>>, Error> {
            let app = env
                .call_static_method(
                    jni_str!("android/app/ActivityThread"),
                    jni_str!("currentApplication"),
                    jni_sig!("()Landroid/app/Application;"),
                    &[],
                )?
                .l()?;
            if app.is_null() {
                return Err(Error::NullPtr("ActivityThread.currentApplication"));
            }
            let parent = env.call_method(&app, jni_str!("getClassLoader"), jni_sig!("()Ljava/lang/ClassLoader;"), &[])?.l()?;
            let bytes = env.byte_array_from_slice(DEX)?;
            let buffer = env
                .call_static_method(
                    jni_str!("java/nio/ByteBuffer"),
                    jni_str!("wrap"),
                    jni_sig!("([B)Ljava/nio/ByteBuffer;"),
                    &[JValue::from(&bytes)],
                )?
                .l()?;
            let loader = env.new_object(
                jni_str!("dalvik/system/InMemoryDexClassLoader"),
                jni_sig!("(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V"),
                &[JValue::from(&buffer), JValue::from(&parent)],
            )?;
            let name = env.new_string("kr.hulbo.monun.TextInput")?;
            let class =
                env.call_method(&loader, jni_str!("loadClass"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"), &[JValue::from(&name)])?.l()?;
            let class = env.cast_local::<JClass>(class)?;
            if class.is_null() {
                return Err(Error::NullPtr("ClassLoader.loadClass"));
            }
            let class = env.new_global_ref(&class)?;
            env.call_static_method(&class, jni_str!("start"), jni_sig!("(Landroid/app/Application;)V"), &[JValue::from(&app)])?;
            Ok(class)
        })
    });
    match loaded {
        Ok(class) => {
            if CLASS.set(class).is_ok() {
                wake_on_text(ctx.clone());
            }
        }
        Err(e) => log::warn!("text input: loading: {e}"),
    }
}

/// A thread that waits in Java for the input method's events and has egui run a pass for them.
fn wake_on_text(ctx: egui::Context) {
    let spawned = std::thread::Builder::new().name("monun-text-input".into()).spawn(move || {
        let Some(class) = CLASS.get() else { return };
        let waited = JavaVM::singleton().and_then(|vm| {
            vm.attach_current_thread(|env| -> Result<(), Error> {
                loop {
                    env.call_static_method(class, jni_str!("waitForText"), jni_sig!("()V"), &[])?;
                    ctx.request_repaint();
                }
            })
        });
        if let Err(e) = waited {
            log::warn!("text input: waiting: {e}");
        }
    });
    if let Err(e) = spawned {
        log::warn!("text input: thread: {e}");
    }
}

/// Puts the input method's events since the last pass before this pass's other events: an input
/// method commits what it composed before it lets the key that ended it (Enter, an arrow) through.
pub fn take(events: &mut Vec<egui::Event>) {
    let Some(class) = CLASS.get() else { return };
    let taken = JavaVM::singleton().and_then(|vm| {
        vm.attach_current_thread(|env| -> Result<Option<String>, Error> {
            let text = env.call_static_method(class, jni_str!("take"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
            let text = env.cast_local::<JString>(text)?;
            if text.is_null() { Ok(None) } else { text.try_to_string(env).map(Some) }
        })
    });
    let ime: Vec<egui::Event> = match taken {
        Ok(Some(text)) => {
            TOOK.store(true, Ordering::Relaxed);
            text.split('\0').flat_map(parse).collect()
        }
        Ok(None) => Vec::new(),
        Err(e) => {
            log::warn!("text input: taking: {e}");
            Vec::new()
        }
    };
    let ours = ime.len();
    events.splice(0..0, ime);
    let Ok(mut composing) = COMPOSING.lock() else { return };
    for event in events.iter().take(ours) {
        match event {
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => text.clone_into(&mut composing),
            egui::Event::Ime(egui::ImeEvent::Commit(_)) => composing.clear(),
            _ => {}
        }
    }
    // A key the input method let through, or a click, while it composes: what it composed is
    // taken as it is first, as a PC's input method does (Android's leaves it composing for the
    // editor to end, and a caret moved under it would scatter it).
    if !composing.is_empty()
        && let Some(at) = events.iter().skip(ours).position(interrupts)
    {
        events.insert(ours + at, egui::Event::Ime(egui::ImeEvent::Commit(std::mem::take(&mut *composing))));
        TOOK.store(true, Ordering::Relaxed);
        call("finish", |env, class| {
            env.call_static_method(class, jni_str!("finish"), jni_sig!("()V"), &[])?;
            Ok(())
        });
    }
}

/// Whether `event` ends a composition: a key pressed, a click, a clipboard action.
fn interrupts(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::Key { pressed: true, .. }
            | egui::Event::PointerButton { pressed: true, .. }
            | egui::Event::Copy
            | egui::Event::Cut
            | egui::Event::Paste(_)
    )
}

/// One queued event as egui's: `p` a pre-edit, `c` a commit (a new line or a tab in it is the Enter
/// or Tab key: a `TextEdit` doesn't take a new line as text, and a cell moves on with either), `d`
/// "before,after" characters to delete around the
/// caret and `m` characters to move it by, as keys: a document tab takes those, not
/// `ImeEvent::DeleteSurrounding`.
fn parse(event: &str) -> Vec<egui::Event> {
    let mut chars = event.chars();
    let kind = chars.next();
    let text = chars.as_str();
    let count = |n: &str| n.trim().parse::<i64>().unwrap_or(0);
    match kind {
        Some('p') => vec![egui::Event::Ime(egui::ImeEvent::Preedit { text: text.to_owned(), active_range_chars: None })],
        Some('c') => {
            // An empty commit ends a composition with nothing.
            if text.is_empty() {
                return vec![egui::Event::Ime(egui::ImeEvent::Commit(String::new()))];
            }
            let mut out = Vec::new();
            let mut run = String::new();
            for c in text.chars() {
                let key = match c {
                    '\n' => egui::Key::Enter,
                    '\t' => egui::Key::Tab,
                    '\r' => continue,
                    c => {
                        run.push(c);
                        continue;
                    }
                };
                if !run.is_empty() {
                    out.push(egui::Event::Ime(egui::ImeEvent::Commit(std::mem::take(&mut run))));
                }
                out.extend(press(key, 1));
            }
            if !run.is_empty() {
                out.push(egui::Event::Ime(egui::ImeEvent::Commit(run)));
            }
            out
        }
        Some('d') => {
            let mut counts = text.split(',').map(count);
            let (before, after) = (counts.next().unwrap_or(0), counts.next().unwrap_or(0));
            let mut out = press(egui::Key::Backspace, before);
            out.extend(press(egui::Key::Delete, after));
            out
        }
        Some('m') => {
            let steps = count(text);
            press(if steps < 0 { egui::Key::ArrowLeft } else { egui::Key::ArrowRight }, steps.abs())
        }
        _ => Vec::new(),
    }
}

/// `key` pressed and released `times` times (none for zero or fewer; at most a thousand).
fn press(key: egui::Key, times: i64) -> Vec<egui::Event> {
    let times = usize::try_from(times.clamp(0, 1000)).unwrap_or(0);
    let stroke =
        [true, false].map(|pressed| egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: egui::Modifiers::NONE });
    stroke.iter().cycle().take(2 * times).cloned().collect()
}

/// Makes the input method's view a text editor while egui has a text field focused, starts the
/// input method afresh as the focus moves to another field or egui interrupts a composition, and
/// gives it the field's text around the caret. An output hook sees the pass's settled
/// `PlatformOutput::ime`.
#[derive(Default)]
pub struct ImeOut {
    /// The field last given the input method, and whether it is a password's.
    field: Option<(egui::Id, u64, bool)>,
    /// The field's text and selection (UTF-16 offsets) last sent.
    sent: Option<(String, i32, i32)>,
}

impl egui::Plugin for ImeOut {
    fn debug_name(&self) -> &'static str {
        "monun.android_text_input"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        let took = TOOK.swap(false, Ordering::Relaxed);
        let ime = output.platform_output.ime.as_ref();
        let field = ime.map(|ime| (ime.owner, ime.context_generation, matches!(ime.purpose, egui::IMEPurpose::Password)));
        let interrupt = ime.is_some_and(|ime| ime.should_interrupt_composition);
        if field != self.field || interrupt {
            self.field = field;
            self.sent = None;
            if let Ok(mut composing) = COMPOSING.lock() {
                composing.clear();
            }
            edit(field.is_some(), field.is_some_and(|(_, _, secret)| secret));
        }
        let Some(egui::output::IMESurroundingText::Available(around)) = ime.map(|ime| &ime.surrounding_text) else { return };
        let Some(now) = selection(around) else { return };
        if took || self.sent.as_ref() != Some(&now) {
            sync(&now);
            self.sent = Some(now);
        }
    }
}

/// The text around the caret and its selection as Java counts (UTF-16 units), from egui's UTF-8
/// offsets.
fn selection(around: &egui::output::IMESurroundingTextPayload) -> Option<(String, i32, i32)> {
    let at = |byte: usize| around.text.get(..byte).and_then(|before| i32::try_from(before.encode_utf16().count()).ok());
    let (cursor, anchor) = (at(around.cursor)?, at(around.anchor)?);
    Some((around.text.clone(), cursor.min(anchor), cursor.max(anchor)))
}

/// Tells the view whether it is a text editor now (`TextInput.edit`).
fn edit(on: bool, secret: bool) {
    call("edit", |env, class| {
        env.call_static_method(class, jni_str!("edit"), jni_sig!("(ZZ)V"), &[JValue::from(on), JValue::from(secret)])?;
        Ok(())
    });
}

/// Gives the view the field's text around the caret (`TextInput.sync`).
fn sync((text, start, end): &(String, i32, i32)) {
    call("sync", |env, class| {
        let text = env.new_string(text.as_str())?;
        env.call_static_method(
            class,
            jni_str!("sync"),
            jni_sig!("(Ljava/lang/String;II)V"),
            &[JValue::from(&text), JValue::Int(*start), JValue::Int(*end)],
        )?;
        Ok(())
    });
}

/// Runs `f` with `TextInput` on this thread attached to the VM; an error is logged.
fn call(what: &str, f: impl FnOnce(&mut jni::Env, &Global<JClass<'static>>) -> Result<(), Error>) {
    let Some(class) = CLASS.get() else { return };
    let done = JavaVM::singleton().and_then(|vm| vm.attach_current_thread(|env| f(env, class)));
    if let Err(e) = done {
        log::warn!("text input: {what}: {e}");
    }
}
