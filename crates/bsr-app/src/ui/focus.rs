//! The settings panel's keyboard focus (web/panel.js and the browser's focus rules): the panel's controls take the focus
//! in their drawing order, Tab / Shift+Tab move it (wrapping), the focused control takes its keys. While a control has
//! the focus every key is the panel's but Esc, the F keys and Ctrl combinations. A mouse click focuses its control
//! without the ring; the keyboard shows it (:focus-visible). Ranges step as Chromium's RangeInputType (Page keys: a
//! tenth of the range, at least a step).

use std::cell::RefCell;
use std::time::Instant;

use egui::{Id, Rect, Stroke, StrokeKind};

/// A key the panel's focused control may take.
#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Space,
    /// F4, Alt+↓, Alt+↑: a select's list opens.
    Open,
    /// A typed letter (a select's type-ahead).
    Char(char),
    /// Delete or Backspace.
    Delete,
    AltLeft,
    AltRight,
}

#[derive(Default)]
struct State {
    /// The panel is being drawn (controls register).
    drawing: bool,
    open: bool,
    focused: Option<Id>,
    /// The focus ring shows (the focus came from the keyboard).
    visible: bool,
    /// This frame's focus order.
    order: Vec<Id>,
    /// This frame's keys for the focused control.
    keys: Vec<Key>,
    /// Tab presses (true: Shift).
    tabs: Vec<bool>,
    tabbed: bool,
    /// Tab moved the focus: its control is scrolled into view when it is drawn next.
    scroll: bool,
    /// The open select list's keyboard highlight.
    active: Option<usize>,
    /// The type-ahead text and when the last letter came.
    typed: (String, Option<Instant>),
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// --ui-rects runs print the keys the open panel saw ("panelKeys" events).
pub static PROBE_KEYS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The frame's keys (egui's input events, before the UI pass): kept for the panel's focused control while the panel is
/// open and no text field has the focus.
pub fn take_keys(events: &[egui::Event], panel_open: bool, text_focused: bool) {
    STATE.with_borrow_mut(|s| {
        s.keys.clear();
        s.tabs.clear();
        s.open = panel_open;
        if !panel_open {
            s.focused = None;
            s.visible = false;
            s.active = None;
            return;
        }
        if PROBE_KEYS.load(std::sync::atomic::Ordering::Relaxed) {
            let pressed: Vec<String> = events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: true, modifiers, .. } = e { Some(format!("{key:?}{}", if modifiers.alt { "+alt" } else { "" })) } else { None }).collect();
            if !pressed.is_empty() {
                println!("{}", serde_json::json!({"event": "panelKeys", "keys": pressed, "textFocused": text_focused, "focused": s.focused.map(|f| format!("{f:?}"))}));
            }
        }
        if text_focused {
            return;
        }
        for e in events {
            match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    use egui::Key as K;
                    if modifiers.ctrl || modifiers.command {
                        continue;
                    }
                    let k = match key {
                        K::Tab => {
                            s.tabs.push(modifiers.shift);
                            None
                        }
                        K::ArrowUp if modifiers.alt => Some(Key::Open),
                        K::ArrowDown if modifiers.alt => Some(Key::Open),
                        K::ArrowLeft if modifiers.alt => Some(Key::AltLeft),
                        K::ArrowRight if modifiers.alt => Some(Key::AltRight),
                        K::Delete | K::Backspace => Some(Key::Delete),
                        K::ArrowUp => Some(Key::Up),
                        K::ArrowDown => Some(Key::Down),
                        K::ArrowLeft => Some(Key::Left),
                        K::ArrowRight => Some(Key::Right),
                        K::Home => Some(Key::Home),
                        K::End => Some(Key::End),
                        K::PageUp => Some(Key::PageUp),
                        K::PageDown => Some(Key::PageDown),
                        K::Enter => Some(Key::Enter),
                        K::Space => Some(Key::Space),
                        K::F4 => Some(Key::Open),
                        _ => None,
                    };
                    if let Some(k) = k {
                        s.keys.push(k);
                    }
                }
                egui::Event::Text(t) => {
                    for c in t.chars().filter(|c| !c.is_whitespace() && !c.is_control()) {
                        s.keys.push(Key::Char(c));
                    }
                }
                _ => {}
            }
        }
    });
}

/// The settings panel's controls register from here until [`end_panel`].
pub fn begin_panel() {
    STATE.with_borrow_mut(|s| {
        s.drawing = true;
        s.order.clear();
    });
}

/// The panel's pass is over: Tab / Shift+Tab move the focus along this frame's order; a focus whose control is gone
/// (another tab) is dropped.
pub fn end_panel() {
    STATE.with_borrow_mut(|s| {
        s.drawing = false;
        let order = std::mem::take(&mut s.order);
        s.tabbed = !s.tabs.is_empty();
        for shift in std::mem::take(&mut s.tabs) {
            if order.is_empty() {
                break;
            }
            let at = s.focused.and_then(|f| order.iter().position(|o| *o == f));
            let next = match (at, shift) {
                (None, false) => 0,
                (None, true) => order.len() - 1,
                (Some(i), false) => (i + 1) % order.len(),
                (Some(i), true) => (i + order.len() - 1) % order.len(),
            };
            s.focused = Some(order[next]);
            s.visible = true;
            s.active = None;
            s.scroll = true;
        }
        if s.focused.is_some_and(|f| !order.contains(&f)) {
            s.focused = None;
        }
    });
}

/// The keys a control gets this frame (empty unless it has the focus).
#[derive(Clone, Debug, Default)]
pub struct Keys(pub Vec<Key>);

impl Keys {
    /// Enter or Space: a button's click.
    pub fn activate(&self) -> bool {
        self.0.iter().any(|k| matches!(k, Key::Enter | Key::Space))
    }

    pub fn space(&self) -> bool {
        self.0.contains(&Key::Space)
    }

    /// A range's new value for its keys (None: no change). Without a range key an off-step value (a recorded JD 18.99 on
    /// a 0.2 step) is left as it is, never snapped.
    pub fn range(&self, value: f64, min: f64, max: f64, step: f64) -> Option<f64> {
        let step = if step > 0.0 {
            step
        } else {
            (max - min) / 100.0
        };
        let big = ((max - min) / 10.0).max(step);
        let mut v = value;
        let mut moved = false;
        for k in &self.0 {
            v = match k {
                Key::Left | Key::Down => v - step,
                Key::Right | Key::Up => v + step,
                Key::PageDown => v - big,
                Key::PageUp => v + big,
                Key::Home => min,
                Key::End => max,
                _ => continue,
            };
            moved = true;
            // The input's value snaps to its step from min, inside the range.
            v = (min + ((v - min) / step).round() * step).clamp(min, max);
        }
        if !moved {
            return None;
        }
        let v = super::widgets::round_to_step(v, step);
        ((v - value).abs() > 1e-12).then_some(v)
    }
}

/// A control in the open panel, registered in the focus order; `clicked`: the mouse clicked it this frame (it takes the
/// focus, no ring). Returns its keys while focused, and paints the ring while the focus came from the keyboard. Outside
/// the panel: nothing.
pub fn item(ui: &egui::Ui, id: Id, rect: Rect, radius: f32, clicked: bool) -> Keys {
    STATE.with_borrow_mut(|s| {
        if !s.drawing {
            return Keys::default();
        }
        s.order.push(id);
        if clicked {
            s.focused = Some(id);
            s.visible = false;
            s.active = None;
        }
        if s.focused != Some(id) {
            return Keys::default();
        }
        super::widgets::probe(ui, || "focus".to_owned(), rect, Some(s.visible));
        if std::mem::take(&mut s.scroll) {
            ui.scroll_to_rect(rect, None);
        }
        if s.visible {
            // :focus-visible { outline: 2px solid var(--accent); outline-offset: 1px }
            ui.painter().rect_stroke(
                rect.expand(1.0),
                radius + 1.0,
                Stroke::new(2.0, super::style::ACCENT),
                StrokeKind::Outside,
            );
        }
        Keys(s.keys.clone())
    })
}

/// Whether the control `id` has the focus and Enter / Space came this frame (a button's click).
pub fn activated(id: Id) -> bool {
    STATE.with_borrow(|s| {
        s.drawing
            && s.focused == Some(id)
            && s.keys.iter().any(|k| matches!(k, Key::Enter | Key::Space))
    })
}

/// Whether Tab moved the focus at the last panel's end (an open list closes then).
pub fn tabbed() -> bool {
    STATE.with_borrow(|s| s.tabbed)
}

/// Whether a control in the open panel has the keyboard focus (its keys are not the player's then).
pub fn owns_keys() -> bool {
    STATE.with_borrow(|s| s.open && s.focused.is_some())
}

/// The focus moved to `id` by code (the moved chips' first), its ring as it was.
pub fn focus_on(id: Id) {
    STATE.with_borrow_mut(|s| s.focused = Some(id));
}

pub fn focused() -> Option<Id> {
    STATE.with_borrow(|s| s.focused)
}

/// The open list's keyboard highlight.
pub fn active() -> Option<usize> {
    STATE.with_borrow(|s| s.active)
}

pub fn set_active(i: Option<usize>) {
    STATE.with_borrow_mut(|s| s.active = i);
}

/// The type-ahead text with a new letter `c` (letters within 700 ms add up).
pub fn type_ahead(c: char) -> String {
    STATE.with_borrow_mut(|s| {
        let now = Instant::now();
        let fresh = s
            .typed
            .1
            .is_none_or(|t| now.duration_since(t).as_millis() >= 700);
        if fresh {
            s.typed.0.clear();
        }
        s.typed.0.extend(c.to_lowercase());
        s.typed.1 = Some(now);
        s.typed.0.clone()
    })
}

/// An open list's highlight moved by a key among `n` options (PageUp / PageDown: 8).
pub fn list_move(active: usize, n: usize, k: &Key) -> usize {
    if n == 0 {
        return 0;
    }
    let last = n - 1;
    match k {
        Key::Down => (active + 1).min(last),
        Key::Up => active.saturating_sub(1),
        Key::PageDown => (active + 8).min(last),
        Key::PageUp => active.saturating_sub(8),
        Key::Home => 0,
        Key::End => last,
        _ => active,
    }
}

/// The first option from `active` (the next one for a single letter) whose text starts with `typed`, wrapping.
pub fn find_typed(texts: &[&str], active: usize, typed: &str) -> Option<usize> {
    let n = texts.len();
    let start = if typed.chars().count() > 1 {
        active
    } else {
        active + 1
    };
    (0..n)
        .map(|k| (start + k) % n)
        .find(|&i| texts[i].trim().to_lowercase().starts_with(typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_keys() {
        let k = |v: Vec<Key>| Keys(v);
        // A 0..100 step 1 range: arrows one step, Page keys 10, the ends.
        assert_eq!(k(vec![Key::Right]).range(50.0, 0.0, 100.0, 1.0), Some(51.0));
        assert_eq!(
            k(vec![Key::Down, Key::Down]).range(50.0, 0.0, 100.0, 1.0),
            Some(48.0)
        );
        assert_eq!(
            k(vec![Key::PageUp]).range(95.0, 0.0, 100.0, 1.0),
            Some(100.0)
        );
        assert_eq!(k(vec![Key::Home]).range(5.0, 0.0, 100.0, 1.0), Some(0.0));
        assert_eq!(k(vec![Key::End]).range(100.0, 0.0, 100.0, 1.0), None);
        // A step bigger than a tenth: the Page keys step by it.
        assert_eq!(k(vec![Key::PageDown]).range(1.0, 0.0, 2.0, 0.5), Some(0.5));
        // Decimals stay the step's.
        assert_eq!(k(vec![Key::Up]).range(0.1, 0.0, 1.0, 0.1), Some(0.2));
        // No range key: an off-step value stays.
        assert_eq!(k(vec![]).range(18.99, 1.0, 40.0, 0.2), None);
        assert_eq!(
            k(vec![Key::Enter, Key::Space]).range(18.99, 1.0, 40.0, 0.2),
            None
        );
        // A range key snaps it.
        assert_eq!(k(vec![Key::Right]).range(18.99, 1.0, 40.0, 0.2), Some(19.2));
    }

    #[test]
    fn list_keys() {
        assert_eq!(list_move(0, 3, &Key::Up), 0);
        assert_eq!(list_move(1, 3, &Key::Down), 2);
        assert_eq!(list_move(2, 3, &Key::Down), 2);
        assert_eq!(list_move(1, 20, &Key::PageDown), 9);
        assert_eq!(list_move(9, 20, &Key::End), 19);
        let texts = ["Off", "Color", "Gradient", "Custom"];
        assert_eq!(find_typed(&texts, 1, "c"), Some(3));
        assert_eq!(find_typed(&texts, 3, "c"), Some(1));
        assert_eq!(find_typed(&texts, 1, "co"), Some(1));
        assert_eq!(find_typed(&texts, 0, "x"), None);
    }
}
