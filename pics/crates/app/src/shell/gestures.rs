//! Ce que fait la souris sur l'image, quelle que soit la fenêtre qui la reçoit : la fenêtre Win32 (`native::windows`)
//! et le banc d'essai (`bench`) passent par le même code.

use openpics_core::Vec2;

use super::Shared;
use crate::dto::{CanvasEvent, CursorEvent, Tool};
use crate::error::SessionError;
use crate::session::{CursorHint, Pointer, Session};

pub struct Gestures {
    shared: Shared,
    /// L'image suit la main depuis ce point.
    drag_last: Option<Vec2>,
    /// Un geste d'outil est en cours.
    tool_drag: bool,
}

impl Gestures {
    pub fn new(shared: Shared) -> Self {
        Self { shared, drag_last: None, tool_drag: false }
    }

    /// Un bouton est tenu : la fenêtre doit garder la souris même si elle sort.
    pub fn busy(&self) -> bool {
        self.tool_drag || self.drag_last.is_some()
    }

    /// Curseur à montrer ; `None` pendant un long calcul (on garde alors le précédent plutôt que d'attendre).
    pub fn cursor(&self, at: Vec2) -> Option<CursorHint> {
        if self.drag_last.is_some() {
            return Some(CursorHint::Move);
        }
        Some(self.shared.try_lock()?.cursor_hint(at))
    }

    /// Fait suivre un geste à la session ; un refus est expliqué dans l'interface.
    fn run(&self, f: impl FnOnce(&mut Session) -> Result<(), SessionError>) {
        let result = self.shared.lock().map(|mut s| f(&mut s));
        self.shared.native_changed();
        if let Ok(Err(e)) = result {
            self.shared.emit_tool_error(e);
        }
    }

    /// Pour ce qui n'a pas de sens sans document : on ne dit rien.
    fn quiet(&self, f: impl FnOnce(&mut Session) -> Result<(), SessionError>) {
        if self.shared.lock().is_ok_and(|mut s| f(&mut s).is_ok()) {
            self.shared.native_changed();
        }
    }

    pub fn down(&mut self, p: &Pointer) {
        self.shared.emit_canvas(CanvasEvent::Press);
        let Ok(session) = self.shared.lock() else { return };
        let (tool, hand) = (session.tool, session.pan_modifier);
        let writing = tool == Tool::Text && session.has_document();
        drop(session);
        let at = Vec2::new(p.x, p.y);
        if tool == Tool::Hand || hand {
            self.drag_last = Some(at);
        } else if tool == Tool::Zoom {
            // Clic = plus près, Alt + clic = plus loin, centré sur le curseur.
            self.quiet(|s| s.zoom_step(!p.alt, Some(at)));
        } else {
            self.tool_drag = true;
            self.run(|s| s.pointer_down(p));
            // Texte à peine posé, ou repris d'un clic : on enchaîne sur son écriture.
            if writing {
                self.shared.emit_canvas(CanvasEvent::EditText);
            }
        }
    }

    /// Bouton du milieu : déplacer la vue, quel que soit l'outil.
    pub fn hand_down(&mut self, at: Vec2) {
        self.drag_last = Some(at);
    }

    pub fn up(&mut self, p: &Pointer) {
        self.drag_last = None;
        if std::mem::take(&mut self.tool_drag) {
            self.run(|s| s.pointer_up(p));
        }
    }

    pub fn hand_up(&mut self) {
        self.drag_last = None;
    }

    pub fn moved(&mut self, p: &Pointer) {
        let at = Vec2::new(p.x, p.y);
        if let Some(last) = self.drag_last.replace(at) {
            self.quiet(|s| s.pan_by(at.x - last.x, at.y - last.y));
        } else {
            self.drag_last = None;
        }
        // Simple survol pendant un long calcul : on saute ce mouvement plutôt que de figer la fenêtre.
        let guard = if self.tool_drag { self.shared.lock().ok() } else { self.shared.try_lock() };
        let Some(mut session) = guard else { return };
        let moved = session.pointer_move(p).is_ok();
        let place = session.cursor_to_doc(at);
        drop(session);
        if moved {
            self.shared.redraw();
        }
        if let Some((p, inside)) = place {
            self.shared.emit_cursor(CursorEvent { x: p.x, y: p.y, inside });
        }
    }

    pub fn wheel(&self, notches: f64, ctrl: bool, shift: bool, at: Vec2) {
        self.quiet(|s| s.wheel(notches, ctrl, shift, at));
    }

    pub fn side_wheel(&self, notches: f64) {
        self.quiet(|s| s.pan_by(-notches * 80.0, 0.0));
    }

    /// Clic droit : le calque visé devient actif, puis l'interface ouvre son menu.
    pub fn menu(&self, p: &Pointer) {
        self.run(|s| {
            s.select_at(p);
            Ok(())
        });
        self.shared.emit_canvas(CanvasEvent::Menu { x: p.x as i32, y: p.y as i32 });
    }

    /// Double-clic : valide un cadre ou un lasso, écrit dans un texte ; ailleurs, c'est un clic comme un autre.
    pub fn double(&mut self, p: &Pointer) {
        let at = Vec2::new(p.x, p.y);
        let Ok(s) = self.shared.lock() else { return };
        let finish = match s.tool {
            _ if s.pan_modifier => false,
            Tool::Crop => s.cursor_hint(at) == CursorHint::Move,
            Tool::PolygonLasso | Tool::Pen => true,
            Tool::Move if s.text_at(at) => {
                drop(s);
                self.shared.emit_canvas(CanvasEvent::EditText);
                return;
            }
            // Main : le premier clic n'a rien choisi, on prend le texte visé.
            Tool::Hand if s.text_under(at).is_some() => {
                drop(s);
                self.run(|s| {
                    s.select_at(p);
                    Ok(())
                });
                self.shared.emit_canvas(CanvasEvent::EditText);
                return;
            }
            _ => false,
        };
        drop(s);
        if finish { self.run(Session::tool_finish) } else { self.down(p) }
    }

    pub fn leave(&self) {
        if let Ok(mut s) = self.shared.lock() {
            s.pointer_leave();
        }
        self.shared.redraw();
    }

    /// Souris reprise par une autre fenêtre en plein geste (Alt + Tab, notification) : on le termine là où il en est.
    pub fn lost(&mut self) {
        self.drag_last = None;
        if std::mem::take(&mut self.tool_drag) {
            self.run(Session::pointer_lost);
        }
    }
}
