//! Space plays and stops after a click. The runtime keeps the keyboard on whatever was clicked last (a clip, a track
//! button, a project item), and Space there activates that control, so Play/Stop would stay silent after almost any
//! click. A control reached with Tab keeps its Space; one that only a click reached leaves it to the shortcuts.
//!
//! A time never has a space in it, so in a time field Space ends the typing (a time that was typed is taken, anything
//! else is dropped) and then plays.

use craft::ui::runtime::focus;
use egui::{Context, Event, Id, Key, Plugin, RawInput, ViewportId};

/// How many input hooks after a press or release a change of focus still counts as the pointer's: the runtime moves the
/// focus while it draws the pass the event reached, or the one after.
const POINTER_HOOKS: u8 = 3;

/// Whether Space may leave the clicked control in the frame that starts: the editor shows, with no dialog over it.
#[derive(Clone, Copy, Default)]
struct Allowed(bool);

fn allowed_id() -> Id {
    Id::unique("photomesa-pointer-space")
}

/// From the app's input hook, before each frame.
pub(super) fn allow(ctx: &Context, allowed: bool) {
    ctx.data_mut(|data| data.insert_temp(allowed_id(), Allowed(allowed)));
}

/// The focused part of a time field that has the keyboard.
#[derive(Clone, Copy)]
struct TimeField(Id);

/// From each time field, once it is drawn: Space in it plays.
pub(crate) fn time_field(ctx: &Context, field: &egui::Response) {
    if let Some(id) = ctx.memory(|memory| memory.focused())
        && (id == field.id || ctx.read_response(id).is_some_and(|part| field.rect.expand(2.0).contains_rect(part.rect)))
    {
        ctx.data_mut(|data| data.insert_temp(Id::unique("photomesa-time-field"), TimeField(id)));
    }
}

/// Leaving a time field: Enter first, then Escape if the field did not take the time, then Space.
#[derive(Clone, Copy, Default)]
enum Leaving {
    /// Enter was sent, and this many frames are left for the field to take the time.
    Entered(Id, u8),
    #[default]
    Left,
}

fn tap(input: &mut RawInput, key: Key) {
    for pressed in [true, false] {
        input.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() });
    }
}

/// From the app's input hook: Space in a time field leaves it, then reaches the shortcuts. Here and not in the
/// watcher, for the runtime has read the frame's keys for the shortcuts by then.
pub(super) fn leave_time_field(ctx: &Context, input: &mut RawInput) {
    if input.viewport_id != ViewportId::ROOT {
        return;
    }
    let state = Id::unique("photomesa-time-field-leaving");
    let focused = ctx.memory(|memory| memory.focused());
    let next = match ctx.data_mut(|data| data.remove_temp::<Leaving>(state)) {
        Some(Leaving::Entered(id, wait @ 1..)) if focused == Some(id) => Leaving::Entered(id, wait - 1),
        Some(Leaving::Entered(id, _)) if focused == Some(id) => {
            tap(input, Key::Escape);
            Leaving::Left
        }
        Some(_) => return tap(input, Key::Space),
        None => {
            let field = ctx.data(|data| data.get_temp::<TimeField>(Id::unique("photomesa-time-field"))).map(|field| field.0);
            let space = |event: &Event| matches!(event, Event::Key { key: Key::Space, pressed: true, modifiers, .. } if modifiers.is_none());
            let Some(id) = field.filter(|id| focused == Some(*id) && input.events.iter().any(space)) else { return };
            input.events.retain(|event| !matches!(event, Event::Key { key: Key::Space, .. }) && !matches!(event, Event::Text(text) if text == " "));
            tap(input, Key::Enter);
            Leaving::Entered(id, 2)
        }
    };
    ctx.data_mut(|data| data.insert_temp(state, next));
    ctx.request_repaint();
}

/// Registers the watcher; a context that has it keeps it. After the runtime, so it sees injected input too.
pub(crate) fn install(ctx: &Context) {
    ctx.add_plugin(PointerSpace::default());
}

#[derive(Default)]
struct PointerSpace {
    /// Hooks left in which a change of focus is the pointer's.
    pointer: u8,
    /// The focus the last hook saw.
    seen: Option<Id>,
    /// The focused control, when a click gave it the focus.
    clicked: Option<Id>,
    /// The control that lent its Space, to have the focus back once the key is up.
    lent: Option<Id>,
}

impl Plugin for PointerSpace {
    fn debug_name(&self) -> &'static str {
        "photomesa.pointer_space"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        if input.viewport_id != ViewportId::ROOT {
            return;
        }
        let focused = ctx.memory(|memory| memory.focused());
        if self.lent.is_none() && focused != self.seen {
            self.clicked = focused.filter(|_| self.pointer > 0);
            self.seen = focused;
        }
        self.pointer = self.pointer.saturating_sub(1);
        for event in &input.events {
            match event {
                Event::PointerButton { .. } => self.pointer = POINTER_HOOKS,
                Event::Key { key: Key::Space, pressed: true, repeat: false, modifiers, .. } if modifiers.is_none() => {
                    let allowed = ctx.data(|data| data.get_temp::<Allowed>(allowed_id())).unwrap_or_default().0;
                    if let Some(id) = self.clicked.filter(|id| allowed && focused == Some(*id) && !types(ctx)) {
                        ctx.memory_mut(|memory| memory.surrender_focus(id));
                        self.lent = Some(id);
                    }
                }
                Event::Key { key: Key::Space, pressed: false, .. } => {
                    // Nothing else took the focus meanwhile: arrows and Delete go on from the clicked control.
                    if let Some(id) = self.lent.take()
                        && ctx.memory(|memory| memory.focused().is_none())
                    {
                        ctx.memory_mut(|memory| memory.request_focus(id));
                    }
                }
                _ => {}
            }
        }
    }
}

/// Whether the focused control reads text, or a menu holds the keyboard.
fn types(ctx: &Context) -> bool {
    ctx.text_edit_focused() || focus::keyboard_in_menu(ctx) || focus::focused_rec(ctx).is_some_and(|rec| rec.stop.text || focus::takes_letters(&rec.stop.keys))
}
