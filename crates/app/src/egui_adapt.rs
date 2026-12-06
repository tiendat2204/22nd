//! egui glue for `twenty2nd_core`: geometry, key and modifier conversions, input events, a
//! [`Waker`] over an `egui::Context`, and a text [`Measure`] over an `egui::Painter`.
//! Extension traits, not `From` impls: both sides are foreign types here (orphan rule).

use eframe::egui;
use twenty2nd_core::geom;
use twenty2nd_core::input::{self, ImeEvent, InputEvent, WheelUnit};
use twenty2nd_core::models::measure::{Measure, TextStyle};
use twenty2nd_core::waker::Waker;
use twenty2nd_ui::fonts;

/// Core → egui.
pub trait ToEgui {
    type Out;
    fn to_egui(self) -> Self::Out;
}

/// egui → core.
pub trait ToCore {
    type Out;
    fn to_core(self) -> Self::Out;
}

impl ToEgui for geom::Pos2 {
    type Out = egui::Pos2;
    fn to_egui(self) -> egui::Pos2 {
        egui::pos2(self.x, self.y)
    }
}

impl ToEgui for geom::Vec2 {
    type Out = egui::Vec2;
    fn to_egui(self) -> egui::Vec2 {
        egui::vec2(self.x, self.y)
    }
}

impl ToEgui for geom::Rect {
    type Out = egui::Rect;
    fn to_egui(self) -> egui::Rect {
        egui::Rect::from_min_max(self.min.to_egui(), self.max.to_egui())
    }
}

impl ToCore for egui::Pos2 {
    type Out = geom::Pos2;
    fn to_core(self) -> geom::Pos2 {
        geom::pos2(self.x, self.y)
    }
}

impl ToCore for egui::Vec2 {
    type Out = geom::Vec2;
    fn to_core(self) -> geom::Vec2 {
        geom::vec2(self.x, self.y)
    }
}

impl ToCore for egui::Rect {
    type Out = geom::Rect;
    fn to_core(self) -> geom::Rect {
        geom::Rect::from_min_max(self.min.to_core(), self.max.to_core())
    }
}

impl ToCore for egui::Key {
    type Out = input::Key;
    fn to_core(self) -> input::Key {
        use egui::Key as E;
        use input::Key as C;
        match self {
            E::ArrowDown => C::ArrowDown,
            E::ArrowLeft => C::ArrowLeft,
            E::ArrowRight => C::ArrowRight,
            E::ArrowUp => C::ArrowUp,
            E::Escape => C::Escape,
            E::Tab => C::Tab,
            E::Backspace => C::Backspace,
            E::Enter => C::Enter,
            E::Space => C::Space,
            E::Insert => C::Insert,
            E::Delete => C::Delete,
            E::Home => C::Home,
            E::End => C::End,
            E::PageUp => C::PageUp,
            E::PageDown => C::PageDown,
            E::Copy => C::Copy,
            E::Cut => C::Cut,
            E::Paste => C::Paste,
            E::Colon => C::Colon,
            E::Comma => C::Comma,
            E::Backslash => C::Backslash,
            E::Slash => C::Slash,
            E::Pipe => C::Pipe,
            E::Questionmark => C::Questionmark,
            E::Exclamationmark => C::Exclamationmark,
            E::OpenBracket => C::OpenBracket,
            E::CloseBracket => C::CloseBracket,
            E::OpenCurlyBracket => C::OpenCurlyBracket,
            E::CloseCurlyBracket => C::CloseCurlyBracket,
            E::Backtick => C::Backtick,
            E::Minus => C::Minus,
            E::Period => C::Period,
            E::Plus => C::Plus,
            E::Equals => C::Equals,
            E::Semicolon => C::Semicolon,
            E::Quote => C::Quote,
            E::Num0 => C::Num0,
            E::Num1 => C::Num1,
            E::Num2 => C::Num2,
            E::Num3 => C::Num3,
            E::Num4 => C::Num4,
            E::Num5 => C::Num5,
            E::Num6 => C::Num6,
            E::Num7 => C::Num7,
            E::Num8 => C::Num8,
            E::Num9 => C::Num9,
            E::A => C::A,
            E::B => C::B,
            E::C => C::C,
            E::D => C::D,
            E::E => C::E,
            E::F => C::F,
            E::G => C::G,
            E::H => C::H,
            E::I => C::I,
            E::J => C::J,
            E::K => C::K,
            E::L => C::L,
            E::M => C::M,
            E::N => C::N,
            E::O => C::O,
            E::P => C::P,
            E::Q => C::Q,
            E::R => C::R,
            E::S => C::S,
            E::T => C::T,
            E::U => C::U,
            E::V => C::V,
            E::W => C::W,
            E::X => C::X,
            E::Y => C::Y,
            E::Z => C::Z,
            E::F1 => C::F1,
            E::F2 => C::F2,
            E::F3 => C::F3,
            E::F4 => C::F4,
            E::F5 => C::F5,
            E::F6 => C::F6,
            E::F7 => C::F7,
            E::F8 => C::F8,
            E::F9 => C::F9,
            E::F10 => C::F10,
            E::F11 => C::F11,
            E::F12 => C::F12,
            E::F13 => C::F13,
            E::F14 => C::F14,
            E::F15 => C::F15,
            E::F16 => C::F16,
            E::F17 => C::F17,
            E::F18 => C::F18,
            E::F19 => C::F19,
            E::F20 => C::F20,
            E::F21 => C::F21,
            E::F22 => C::F22,
            E::F23 => C::F23,
            E::F24 => C::F24,
            E::F25 => C::F25,
            E::F26 => C::F26,
            E::F27 => C::F27,
            E::F28 => C::F28,
            E::F29 => C::F29,
            E::F30 => C::F30,
            E::F31 => C::F31,
            E::F32 => C::F32,
            E::F33 => C::F33,
            E::F34 => C::F34,
            E::F35 => C::F35,
            E::BrowserBack => C::BrowserBack,
            E::BrowserForward => C::BrowserForward,
            E::BrowserRefresh => C::BrowserRefresh,
            E::BrowserSearch => C::BrowserSearch,
            E::BrowserHome => C::BrowserHome,
            E::BrowserFavorites => C::BrowserFavorites,
            E::BrowserStop => C::BrowserStop,
            E::MediaPlayPause => C::MediaPlayPause,
            E::MediaTrackNext => C::MediaTrackNext,
            E::MediaTrackPrevious => C::MediaTrackPrevious,
            E::MediaStop => C::MediaStop,
            E::AudioVolumeMute => C::AudioVolumeMute,
            E::AudioVolumeDown => C::AudioVolumeDown,
            E::AudioVolumeUp => C::AudioVolumeUp,
            E::LaunchMail => C::LaunchMail,
            E::LaunchApp1 => C::LaunchApp1,
            E::LaunchApp2 => C::LaunchApp2,
            E::ShiftLeft => C::ShiftLeft,
            E::ShiftRight => C::ShiftRight,
            E::ControlLeft => C::ControlLeft,
            E::ControlRight => C::ControlRight,
            E::AltLeft => C::AltLeft,
            E::AltRight => C::AltRight,
            E::SuperLeft => C::SuperLeft,
            E::SuperRight => C::SuperRight,
            E::IntlBackslash => C::IntlBackslash,
            E::CapsLock => C::CapsLock,
            E::NumLock => C::NumLock,
            E::ScrollLock => C::ScrollLock,
            E::PrintScreen => C::PrintScreen,
            E::Pause => C::Pause,
            E::Menu => C::Menu,
            E::Fn => C::Fn,
            E::Eject => C::Eject,
            E::Help => C::Help,
            E::Power => C::Power,
            E::Sleep => C::Sleep,
            E::Clear => C::Clear,
        }
    }
}

impl ToEgui for input::Key {
    type Out = egui::Key;
    fn to_egui(self) -> egui::Key {
        use egui::Key as E;
        use input::Key as C;
        match self {
            C::ArrowDown => E::ArrowDown,
            C::ArrowLeft => E::ArrowLeft,
            C::ArrowRight => E::ArrowRight,
            C::ArrowUp => E::ArrowUp,
            C::Escape => E::Escape,
            C::Tab => E::Tab,
            C::Backspace => E::Backspace,
            C::Enter => E::Enter,
            C::Space => E::Space,
            C::Insert => E::Insert,
            C::Delete => E::Delete,
            C::Home => E::Home,
            C::End => E::End,
            C::PageUp => E::PageUp,
            C::PageDown => E::PageDown,
            C::Copy => E::Copy,
            C::Cut => E::Cut,
            C::Paste => E::Paste,
            C::Colon => E::Colon,
            C::Comma => E::Comma,
            C::Backslash => E::Backslash,
            C::Slash => E::Slash,
            C::Pipe => E::Pipe,
            C::Questionmark => E::Questionmark,
            C::Exclamationmark => E::Exclamationmark,
            C::OpenBracket => E::OpenBracket,
            C::CloseBracket => E::CloseBracket,
            C::OpenCurlyBracket => E::OpenCurlyBracket,
            C::CloseCurlyBracket => E::CloseCurlyBracket,
            C::Backtick => E::Backtick,
            C::Minus => E::Minus,
            C::Period => E::Period,
            C::Plus => E::Plus,
            C::Equals => E::Equals,
            C::Semicolon => E::Semicolon,
            C::Quote => E::Quote,
            C::Num0 => E::Num0,
            C::Num1 => E::Num1,
            C::Num2 => E::Num2,
            C::Num3 => E::Num3,
            C::Num4 => E::Num4,
            C::Num5 => E::Num5,
            C::Num6 => E::Num6,
            C::Num7 => E::Num7,
            C::Num8 => E::Num8,
            C::Num9 => E::Num9,
            C::A => E::A,
            C::B => E::B,
            C::C => E::C,
            C::D => E::D,
            C::E => E::E,
            C::F => E::F,
            C::G => E::G,
            C::H => E::H,
            C::I => E::I,
            C::J => E::J,
            C::K => E::K,
            C::L => E::L,
            C::M => E::M,
            C::N => E::N,
            C::O => E::O,
            C::P => E::P,
            C::Q => E::Q,
            C::R => E::R,
            C::S => E::S,
            C::T => E::T,
            C::U => E::U,
            C::V => E::V,
            C::W => E::W,
            C::X => E::X,
            C::Y => E::Y,
            C::Z => E::Z,
            C::F1 => E::F1,
            C::F2 => E::F2,
            C::F3 => E::F3,
            C::F4 => E::F4,
            C::F5 => E::F5,
            C::F6 => E::F6,
            C::F7 => E::F7,
            C::F8 => E::F8,
            C::F9 => E::F9,
            C::F10 => E::F10,
            C::F11 => E::F11,
            C::F12 => E::F12,
            C::F13 => E::F13,
            C::F14 => E::F14,
            C::F15 => E::F15,
            C::F16 => E::F16,
            C::F17 => E::F17,
            C::F18 => E::F18,
            C::F19 => E::F19,
            C::F20 => E::F20,
            C::F21 => E::F21,
            C::F22 => E::F22,
            C::F23 => E::F23,
            C::F24 => E::F24,
            C::F25 => E::F25,
            C::F26 => E::F26,
            C::F27 => E::F27,
            C::F28 => E::F28,
            C::F29 => E::F29,
            C::F30 => E::F30,
            C::F31 => E::F31,
            C::F32 => E::F32,
            C::F33 => E::F33,
            C::F34 => E::F34,
            C::F35 => E::F35,
            C::BrowserBack => E::BrowserBack,
            C::BrowserForward => E::BrowserForward,
            C::BrowserRefresh => E::BrowserRefresh,
            C::BrowserSearch => E::BrowserSearch,
            C::BrowserHome => E::BrowserHome,
            C::BrowserFavorites => E::BrowserFavorites,
            C::BrowserStop => E::BrowserStop,
            C::MediaPlayPause => E::MediaPlayPause,
            C::MediaTrackNext => E::MediaTrackNext,
            C::MediaTrackPrevious => E::MediaTrackPrevious,
            C::MediaStop => E::MediaStop,
            C::AudioVolumeMute => E::AudioVolumeMute,
            C::AudioVolumeDown => E::AudioVolumeDown,
            C::AudioVolumeUp => E::AudioVolumeUp,
            C::LaunchMail => E::LaunchMail,
            C::LaunchApp1 => E::LaunchApp1,
            C::LaunchApp2 => E::LaunchApp2,
            C::ShiftLeft => E::ShiftLeft,
            C::ShiftRight => E::ShiftRight,
            C::ControlLeft => E::ControlLeft,
            C::ControlRight => E::ControlRight,
            C::AltLeft => E::AltLeft,
            C::AltRight => E::AltRight,
            C::SuperLeft => E::SuperLeft,
            C::SuperRight => E::SuperRight,
            C::IntlBackslash => E::IntlBackslash,
            C::CapsLock => E::CapsLock,
            C::NumLock => E::NumLock,
            C::ScrollLock => E::ScrollLock,
            C::PrintScreen => E::PrintScreen,
            C::Pause => E::Pause,
            C::Menu => E::Menu,
            C::Fn => E::Fn,
            C::Eject => E::Eject,
            C::Help => E::Help,
            C::Power => E::Power,
            C::Sleep => E::Sleep,
            C::Clear => E::Clear,
        }
    }
}

impl ToCore for egui::Modifiers {
    type Out = input::Modifiers;
    fn to_core(self) -> input::Modifiers {
        let egui::Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd,
            command,
        } = self;
        input::Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd,
            command,
        }
    }
}

impl ToEgui for input::Modifiers {
    type Out = egui::Modifiers;
    fn to_egui(self) -> egui::Modifiers {
        let input::Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd,
            command,
        } = self;
        egui::Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd,
            command,
        }
    }
}

/// One frame of egui events as core input events: one output per input, so indices (and IME
/// duplicate adjacency) match. Events the terminal ignores become `InputEvent::Other`, never
/// dropped; IME events other than preedit and commit become `Ime(ImeEvent::Other)`. The wheel
/// keeps only its vertical delta.
pub fn events_to_core(events: &[egui::Event]) -> Vec<InputEvent> {
    events.iter().map(event_to_core).collect()
}

fn event_to_core(event: &egui::Event) -> InputEvent {
    use egui::Event as E;
    match event {
        E::Text(text) => InputEvent::Text(text.clone()),
        E::Key {
            key,
            pressed,
            modifiers,
            ..
        } => InputEvent::Key {
            key: key.to_core(),
            pressed: *pressed,
            modifiers: modifiers.to_core(),
        },
        E::ModifiersChanged(m) => InputEvent::ModifiersChanged(m.to_core()),
        E::Copy => InputEvent::Copy,
        E::Cut => InputEvent::Cut,
        E::Paste(text) => InputEvent::Paste(text.clone()),
        E::Ime(ime) => InputEvent::Ime(match ime {
            egui::ImeEvent::Preedit { text, .. } => ImeEvent::Preedit(text.clone()),
            egui::ImeEvent::Commit(text) => ImeEvent::Commit(text.clone()),
            _ => ImeEvent::Other,
        }),
        E::MouseWheel { unit, delta, .. } => InputEvent::MouseWheel {
            unit: match unit {
                egui::MouseWheelUnit::Point => WheelUnit::Point,
                egui::MouseWheelUnit::Line => WheelUnit::Line,
                egui::MouseWheelUnit::Page => WheelUnit::Page,
            },
            delta_y: delta.y,
        },
        _ => InputEvent::Other,
    }
}

/// A waker that requests a repaint of `ctx` (what `Jobs` did with its context before).
pub fn waker(ctx: &egui::Context) -> Waker {
    let ctx = ctx.clone();
    Waker::new(move || ctx.request_repaint())
}

/// Text widths for core's view-models, measured by `painter` in the chrome's fonts.
pub struct PainterMeasure<'a>(pub &'a egui::Painter);

impl Measure for PainterMeasure<'_> {
    fn width(&self, text: &str, style: TextStyle) -> f32 {
        let font = match style {
            TextStyle::Body => fonts::body(),
            TextStyle::Side => fonts::side(),
            TextStyle::SideHead => fonts::side_title(),
            TextStyle::Status => fonts::status(),
            TextStyle::Cap => fonts::cap(),
            TextStyle::Strong(size) => fonts::strong(size),
            TextStyle::Mono(size) => crate::draw::mono(size),
        };
        crate::draw::width(self.0, text, font)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::geom::{self, pos2, vec2};

    fn rects() -> [geom::Rect; 5] {
        [
            geom::Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 5.0)),
            geom::Rect::from_min_size(pos2(-3.5, 2.25), vec2(7.0, 0.5)),
            geom::Rect::from_min_max(pos2(4.0, 4.0), pos2(4.0, 4.0)),
            geom::Rect::from_min_max(pos2(100.0, -20.0), pos2(1280.5, 800.25)),
            // Inside-out (negative size).
            geom::Rect::from_min_max(pos2(6.0, 3.0), pos2(2.0, -1.0)),
        ]
    }

    fn points() -> [geom::Pos2; 5] {
        [
            pos2(0.0, 0.0),
            pos2(10.0, 5.0),
            pos2(10.01, 5.0),
            pos2(4.0, 4.0),
            pos2(-1.0, 2.5),
        ]
    }

    #[test]
    fn geom_round_trips_through_egui() {
        for r in rects() {
            assert_eq!(r.to_egui().to_core(), r);
        }
        assert_eq!(geom::Rect::NOTHING.to_egui().to_core(), geom::Rect::NOTHING);
        for p in points() {
            assert_eq!(p.to_egui().to_core(), p);
        }
        let v = vec2(-1.5, 3.25);
        assert_eq!(v.to_egui().to_core(), v);
        assert_eq!(geom::Vec2::ZERO.to_egui(), egui::Vec2::ZERO);
    }

    #[test]
    fn geom_semantics_match_egui() {
        let rs = rects();
        let ps = points();
        for (i, r) in rs.iter().enumerate() {
            let e = r.to_egui();
            assert_eq!(r.center().to_egui(), e.center(), "center {r:?}");
            assert_eq!(r.shrink(1.0).to_egui(), e.shrink(1.0), "shrink {r:?}");
            assert_eq!(r.expand(2.5).to_egui(), e.expand(2.5), "expand {r:?}");
            assert_eq!(r.size().to_egui(), e.size(), "size {r:?}");
            let other = rs[(i + 1) % rs.len()];
            assert_eq!(
                r.union(other).to_egui(),
                e.union(other.to_egui()),
                "union {r:?}"
            );
            assert_eq!(
                geom::Rect::NOTHING.union(*r).to_egui(),
                egui::Rect::NOTHING.union(e),
                "union with NOTHING {r:?}"
            );
            for p in ps {
                assert_eq!(r.contains(p), e.contains(p.to_egui()), "{r:?} {p:?}");
            }
        }
    }

    #[test]
    fn key_round_trips_for_every_variant() {
        for &k in egui::Key::ALL {
            let c = k.to_core();
            assert_eq!(c.to_egui(), k, "{k:?}");
            assert_eq!(c.name(), k.name(), "{k:?}");
        }
        assert_eq!(input::Key::ALL.len(), egui::Key::ALL.len());
        for (&c, &e) in input::Key::ALL.iter().zip(egui::Key::ALL) {
            assert_eq!(c.to_egui(), e, "ALL order");
        }
    }

    #[test]
    fn modifiers_round_trip() {
        for bits in 0..32u8 {
            let m = egui::Modifiers {
                alt: bits & 1 != 0,
                ctrl: bits & 2 != 0,
                shift: bits & 4 != 0,
                mac_cmd: bits & 8 != 0,
                command: bits & 16 != 0,
            };
            let c = m.to_core();
            assert_eq!(
                (c.alt, c.ctrl, c.shift, c.mac_cmd, c.command),
                (m.alt, m.ctrl, m.shift, m.mac_cmd, m.command)
            );
            assert_eq!(c.to_egui(), m);
        }
        let pairs = [
            (egui::Modifiers::NONE, input::Modifiers::NONE),
            (egui::Modifiers::ALT, input::Modifiers::ALT),
            (egui::Modifiers::CTRL, input::Modifiers::CTRL),
            (egui::Modifiers::SHIFT, input::Modifiers::SHIFT),
            (egui::Modifiers::MAC_CMD, input::Modifiers::MAC_CMD),
            (egui::Modifiers::COMMAND, input::Modifiers::COMMAND),
        ];
        for (e, c) in pairs {
            assert_eq!(e.to_core(), c);
        }
        assert_eq!(
            (egui::Modifiers::COMMAND | egui::Modifiers::CTRL).to_core(),
            input::Modifiers::COMMAND | input::Modifiers::CTRL
        );
    }

    /// Review Focus 4: an ignored event between an IME commit and its matching text keeps them
    /// apart, so the text is a separate keystroke and is typed.
    #[test]
    fn adapter_keeps_ignored_events_as_other() {
        use twenty2nd_core::commands::Platform;
        use twenty2nd_core::terminal::input::translate;
        let events = [
            egui::Event::Ime(egui::ImeEvent::Commit("a".into())),
            egui::Event::PointerMoved(egui::pos2(1.0, 2.0)),
            egui::Event::Text("a".into()),
        ];
        let core = events_to_core(&events);
        assert_eq!(
            core,
            [
                InputEvent::Ime(ImeEvent::Commit("a".into())),
                InputEvent::Other,
                InputEvent::Text("a".into()),
            ]
        );
        let screen = crate::fake_backend::blank_screen(twenty2nd_term::Size { cols: 80, rows: 24 });
        let input = translate(
            Platform::Mac,
            &core,
            input::Modifiers::NONE,
            &screen,
            false,
            true,
            16.0,
        );
        assert_eq!(input.bytes, b"aa");
    }

    #[test]
    fn adapter_maps_each_terminal_event() {
        let mods = egui::Modifiers {
            alt: true,
            shift: true,
            ..egui::Modifiers::NONE
        };
        #[allow(deprecated)]
        let events = [
            egui::Event::Key {
                key: egui::Key::ArrowLeft,
                physical_key: Some(egui::Key::A),
                pressed: false,
                repeat: true,
                modifiers: mods,
            },
            egui::Event::ModifiersChanged(mods),
            egui::Event::Copy,
            egui::Event::Cut,
            egui::Event::Paste("p".into()),
            egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "vi".into(),
                active_range_chars: Some(0..2),
            }),
            egui::Event::Ime(egui::ImeEvent::Enabled),
            egui::Event::Ime(egui::ImeEvent::Disabled),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Page,
                delta: egui::vec2(5.0, -2.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::WindowFocused(true),
        ];
        let core_mods = mods.to_core();
        assert_eq!(
            events_to_core(&events),
            [
                InputEvent::Key {
                    key: input::Key::ArrowLeft,
                    pressed: false,
                    modifiers: core_mods,
                },
                InputEvent::ModifiersChanged(core_mods),
                InputEvent::Copy,
                InputEvent::Cut,
                InputEvent::Paste("p".into()),
                InputEvent::Ime(ImeEvent::Preedit("vi".into())),
                InputEvent::Ime(ImeEvent::Other),
                InputEvent::Ime(ImeEvent::Other),
                InputEvent::MouseWheel {
                    unit: WheelUnit::Page,
                    delta_y: -2.0,
                },
                InputEvent::Other,
            ]
        );
    }

    #[test]
    fn egui_waker_requests_repaint() {
        let ctx = egui::Context::default();
        // Settle the start-up frames, so the wake below is the only request outstanding.
        for _ in 0..5 {
            if !ctx.has_requested_repaint() {
                break;
            }
            ctx.run_ui(egui::RawInput::default(), |_| {})
                .textures_delta
                .clear();
        }
        assert!(!ctx.has_requested_repaint());
        waker(&ctx).wake();
        assert!(ctx.has_requested_repaint());
    }
}
