//! Space plays and stops after a click. The runtime keeps the keyboard on whatever was clicked last (a clip, a track
//! button, a project item), and Space there activates that control, so Play/Stop would stay silent after almost any
//! click. A control reached with Tab keeps its Space; one that only a click reached leaves it to the shortcuts.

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
