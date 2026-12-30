use satuk::bindings::{Chord, Key, Modifiers};
use satuk::event::Anchor;
use smithay::input::keyboard::{Keysym, ModifiersState, keysyms};
use wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge;

pub fn is_modifier(keysym: Keysym) -> bool {
    matches!(
        keysym.raw(),
        keysyms::KEY_Shift_L
            | keysyms::KEY_Shift_R
            | keysyms::KEY_Control_L
            | keysyms::KEY_Control_R
            | keysyms::KEY_Meta_L
            | keysyms::KEY_Meta_R
            | keysyms::KEY_Alt_L
            | keysyms::KEY_Alt_R
            | keysyms::KEY_Super_L
            | keysyms::KEY_Super_R
            | keysyms::KEY_Hyper_L
            | keysyms::KEY_Hyper_R
            | keysyms::KEY_Caps_Lock
            | keysyms::KEY_Num_Lock
            | keysyms::KEY_Scroll_Lock
            | keysyms::KEY_ISO_Level3_Shift
            | keysyms::KEY_ISO_Level5_Shift
            | keysyms::KEY_Mode_switch
    )
}

fn named_key(keysym: Keysym) -> Option<Key> {
    let raw = keysym.raw();
    let found = match raw {
        keysyms::KEY_Return => Key::Return,
        keysyms::KEY_KP_Enter => Key::Return,
        keysyms::KEY_Escape => Key::Escape,
        keysyms::KEY_Tab => Key::Tab,
        keysyms::KEY_KP_Tab => Key::Tab,
        keysyms::KEY_space => Key::Space,
        keysyms::KEY_BackSpace => Key::BackSpace,
        keysyms::KEY_Delete => Key::Delete,
        keysyms::KEY_Insert => Key::Insert,
        keysyms::KEY_Pause => Key::Pause,
        keysyms::KEY_Print => Key::Print,
        keysyms::KEY_Menu => Key::Menu,
        keysyms::KEY_Left => Key::Left,
        keysyms::KEY_Right => Key::Right,
        keysyms::KEY_Up => Key::Up,
        keysyms::KEY_Down => Key::Down,
        keysyms::KEY_Home => Key::Home,
        keysyms::KEY_End => Key::End,
        keysyms::KEY_Page_Up => Key::PageUp,
        keysyms::KEY_Page_Down => Key::PageDown,
        keysyms::KEY_Caps_Lock => Key::CapsLock,
        keysyms::KEY_Num_Lock => Key::NumLock,
        keysyms::KEY_Scroll_Lock => Key::ScrollLock,
        keysyms::KEY_minus => Key::Char('-'),
        keysyms::KEY_equal => Key::Char('='),
        keysyms::KEY_grave => Key::Char('`'),
        keysyms::KEY_comma => Key::Char(','),
        keysyms::KEY_period => Key::Char('.'),
        keysyms::KEY_slash => Key::Char('/'),
        keysyms::KEY_backslash => Key::Char('\\'),
        keysyms::KEY_semicolon => Key::Char(';'),
        keysyms::KEY_apostrophe => Key::Char('\''),
        keysyms::KEY_bracketleft => Key::Char('['),
        keysyms::KEY_bracketright => Key::Char(']'),
        _ => {
            let base = keysyms::KEY_F1;
            let top = keysyms::KEY_F12;
            if raw >= base && raw <= top {
                Key::F((raw - base + 1) as u8)
            } else {
                return None;
            }
        }
    };
    Some(found)
}

pub fn satuk_key(keysym: Keysym) -> Option<Key> {
    if let Some(found) = named_key(keysym) {
        return Some(found);
    }
    if let Some(character) = keysym.key_char()
        && character.is_ascii_graphic()
    {
        return Some(Key::Char(character.to_ascii_uppercase()));
    }
    None
}

pub fn chord(mods: &ModifiersState, keysym: Keysym) -> Option<Chord> {
    if is_modifier(keysym) {
        return None;
    }
    let key = satuk_key(keysym)?;
    let mut combined = Modifiers::NONE;
    if mods.logo {
        combined |= Modifiers::SUPER;
    }
    if mods.ctrl {
        combined |= Modifiers::CTRL;
    }
    if mods.alt {
        combined |= Modifiers::ALT;
    }
    if mods.shift {
        combined |= Modifiers::SHIFT;
    }
    Some(Chord::new(combined, key))
}

pub fn anchor_from_edge(edge: ResizeEdge) -> Anchor {
    let top =
        edge == ResizeEdge::Top || edge == ResizeEdge::TopLeft || edge == ResizeEdge::TopRight;
    let bottom = edge == ResizeEdge::Bottom
        || edge == ResizeEdge::BottomLeft
        || edge == ResizeEdge::BottomRight;
    let left =
        edge == ResizeEdge::Left || edge == ResizeEdge::TopLeft || edge == ResizeEdge::BottomLeft;
    let right = edge == ResizeEdge::Right
        || edge == ResizeEdge::TopRight
        || edge == ResizeEdge::BottomRight;
    if left && top {
        Anchor::TopLeft
    } else if right && top {
        Anchor::TopRight
    } else if left && bottom {
        Anchor::BottomLeft
    } else if right && bottom {
        Anchor::BottomRight
    } else if top {
        Anchor::Top
    } else if bottom {
        Anchor::Bottom
    } else if left {
        Anchor::Left
    } else {
        Anchor::Right
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keysym_named(raw: u32) -> Keysym {
        Keysym::new(raw)
    }

    #[test]
    fn maps_plain_and_modified_chords() {
        let mut mods = ModifiersState::default();
        assert_eq!(
            chord(&mods, keysym_named(keysyms::KEY_space)),
            Some(Chord::new(Modifiers::NONE, Key::Space))
        );
        mods.logo = true;
        mods.shift = true;
        assert_eq!(
            chord(&mods, keysym_named(keysyms::KEY_space)),
            Some(Chord::new(Modifiers::SUPER | Modifiers::SHIFT, Key::Space))
        );
    }

    #[test]
    fn modifier_keysyms_produce_no_chord() {
        let mods = ModifiersState::default();
        assert_eq!(chord(&mods, keysym_named(keysyms::KEY_Super_L)), None);
        assert_eq!(chord(&mods, keysym_named(keysyms::KEY_Shift_R)), None);
    }

    #[test]
    fn letters_normalize_to_uppercase() {
        let mods = ModifiersState::default();
        let question = Keysym::from_char('q');
        assert_eq!(
            chord(&mods, question),
            Some(Chord::new(Modifiers::NONE, Key::Char('Q')))
        );
    }

    #[test]
    fn named_navigation_keys_map() {
        let mods = ModifiersState::default();
        assert_eq!(
            chord(&mods, keysym_named(keysyms::KEY_Left)),
            Some(Chord::new(Modifiers::NONE, Key::Left))
        );
        assert_eq!(
            chord(&mods, keysym_named(keysyms::KEY_Return)),
            Some(Chord::new(Modifiers::NONE, Key::Return))
        );
        assert_eq!(
            chord(&mods, keysym_named(keysyms::KEY_F5)),
            Some(Chord::new(Modifiers::NONE, Key::F(5)))
        );
    }

    #[test]
    fn resize_edges_pick_anchors() {
        assert_eq!(anchor_from_edge(ResizeEdge::TopLeft), Anchor::TopLeft);
        assert_eq!(anchor_from_edge(ResizeEdge::Bottom), Anchor::Bottom);
        assert_eq!(anchor_from_edge(ResizeEdge::Right), Anchor::Right);
    }
}
