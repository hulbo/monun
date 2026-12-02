//! Clipboard shortcuts read from plain keys, for a host whose window layer can't reach the system
//! clipboard and passes the shortcuts on as keys (the Android app: egui-winit has no clipboard
//! there, so the app turns its shortcuts off and reads Android's itself). Ctrl+C, Ctrl+X and
//! Ctrl+V, and a keyboard's Copy, Cut and Paste keys, become egui's `Copy`, `Cut` and `Paste`, as
//! egui-winit makes them on a PC.

use egui::{Event, Key, Modifiers};

/// What a key pressed with `modifiers` asks of the clipboard, if anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Cut,
    Copy,
    Paste,
}

/// The clipboard shortcut a key is, as egui-winit reads it: the keyboard's own key, or the
/// letter with Ctrl (Cmd on a Mac) and no other modifier.
pub fn shortcut(key: Key, modifiers: Modifiers) -> Option<Shortcut> {
    let command = modifiers.command_only();
    match key {
        Key::Cut => Some(Shortcut::Cut),
        Key::Copy => Some(Shortcut::Copy),
        Key::Paste => Some(Shortcut::Paste),
        Key::X if command => Some(Shortcut::Cut),
        Key::C if command => Some(Shortcut::Copy),
        Key::V if command => Some(Shortcut::Paste),
        _ => None,
    }
}

/// Turns the clipboard shortcuts pressed among `events` into `Cut`, `Copy` and `Paste` (with the
/// text `read` finds on the clipboard; nothing when there is none), in their place. The keys'
/// releases stay (egui-winit drops them; egui lets go of a key it never had down).
pub fn translate(events: &mut Vec<Event>, mut read: impl FnMut() -> Option<String>) {
    let pressed = |e: &Event| match e {
        Event::Key { key, pressed: true, modifiers, .. } => shortcut(*key, *modifiers),
        _ => None,
    };
    if !events.iter().any(|e| pressed(e).is_some()) {
        return;
    }
    let before = std::mem::take(events);
    for e in before {
        match pressed(&e) {
            None => events.push(e),
            Some(Shortcut::Cut) => events.push(Event::Cut),
            Some(Shortcut::Copy) => events.push(Event::Copy),
            Some(Shortcut::Paste) => {
                if let Some(text) = read().map(|t| t.replace("\r\n", "\n")).filter(|t| !t.is_empty()) {
                    events.push(Event::Paste(text));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers }
    }

    #[test]
    fn ctrl_c_x_and_v_are_the_clipboards_and_other_keys_stay_keys() {
        let ctrl = Modifiers::COMMAND;
        let mut events = vec![
            key(Key::C, true, ctrl),
            key(Key::C, false, ctrl),
            key(Key::X, true, ctrl),
            key(Key::V, true, ctrl),
            key(Key::A, true, ctrl),
            key(Key::V, true, Modifiers::NONE),
            Event::Text("v".into()),
        ];
        translate(&mut events, || Some("a\r\nb".into()));
        assert_eq!(
            events,
            vec![
                Event::Copy,
                key(Key::C, false, ctrl),
                Event::Cut,
                Event::Paste("a\nb".into()),
                key(Key::A, true, ctrl),
                key(Key::V, true, Modifiers::NONE),
                Event::Text("v".into()),
            ]
        );
    }

    #[test]
    fn a_paste_with_nothing_on_the_clipboard_is_dropped_and_shift_is_not_the_shortcut() {
        let mut events = vec![key(Key::V, true, Modifiers::COMMAND), key(Key::C, true, Modifiers::COMMAND | Modifiers::SHIFT)];
        let mut asked = 0;
        translate(&mut events, || {
            asked += 1;
            Some(String::new())
        });
        assert_eq!(asked, 1);
        assert_eq!(events, vec![key(Key::C, true, Modifiers::COMMAND | Modifiers::SHIFT)]);
        // The keyboard's own keys need no modifier.
        let mut events = vec![key(Key::Copy, true, Modifiers::NONE), key(Key::Paste, true, Modifiers::NONE)];
        translate(&mut events, || None);
        assert_eq!(events, vec![Event::Copy]);
    }

    #[test]
    fn without_a_shortcut_the_clipboard_is_never_read() {
        let mut events = vec![key(Key::V, false, Modifiers::COMMAND), Event::Text("x".into())];
        let mut read = false;
        translate(&mut events, || {
            read = true;
            None
        });
        assert!(!read, "read only for a paste");
        assert_eq!(events.len(), 2);
    }
}
