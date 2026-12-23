//! The page's native-style edit menu on touch: long-pressing the editor selects the word under
//! the finger (or keeps the selection if the press lands inside it) and opens Rune's in-window
//! pop-up menu with Cut / Copy / Paste / Select All / Undo / Redo.
//!
//! Rune's iOS text session only knows the app-drawn caret (`El::ime_cursor`), not the editor's
//! selection, so the system edit menu never appears for this surface. This module gives touch-only
//! iPads the same actions an iPhone or iPad keyboard would offer.

use rune::{PointerEvent, PopupItem, PopupMenu, Tx};

use crate::App;
use crate::input::to_text;
use crate::theme::*;

/// Menu ids used by `surface_secondary` and its pick callback.
const CUT: &str = "cut";
const COPY: &str = "copy";
const PASTE: &str = "paste";
const SELECT_ALL: &str = "select-all";
const UNDO: &str = "undo";
const REDO: &str = "redo";

/// Whether the open note accepts edits (local notes always; remote notes only while writable).
fn writable(app: &App) -> bool {
    !app.ed.is_read_only() && (app.remote.is_none() || app.remote_writable())
}

/// The edit menu for the current note state.
fn menu(app: &App) -> PopupMenu {
    let has_sel = !app.ed.selection().is_empty();
    let has_text = !app.ed.text().is_empty();
    let can_edit = writable(app);
    PopupMenu::new()
        .item(PopupItem::new(CUT, "Cut").enabled(can_edit && has_sel))
        .item(PopupItem::new(COPY, "Copy").enabled(has_sel))
        .item(PopupItem::new(PASTE, "Paste").enabled(can_edit))
        .item(PopupItem::new(SELECT_ALL, "Select All").enabled(has_text))
        .separator()
        .item(PopupItem::new(UNDO, "Undo").enabled(can_edit && app.ed.can_undo()))
        .item(PopupItem::new(REDO, "Redo").enabled(can_edit && app.ed.can_redo()))
}

/// `El::on_secondary_press_local` on the editor surface: a long press (or right-click) selects the
/// word under the pointer unless it lands inside the existing selection, then opens the edit menu
/// at the pointer. Only touch and iOS use it; other desktop right-clicks leave the surface alone.
pub fn surface_secondary(app: &mut App, p: PointerEvent, tx: &mut Tx) {
    if !(p.touch() || cfg!(target_os = "ios")) {
        return;
    }
    if app.renaming.is_some() {
        app.submit_rename(tx);
    }
    app.close_search();
    app.tree_focus = false;
    app.find.input.focused = false;
    let geo = app.geometry();
    let x = app.unscroll(&geo, p.x, p.y);
    let (tx_x, tx_y) = to_text(x - PAD_L, p.y - PAD_T, &geo);
    let sel = app.ed.selection();
    let inside = !sel.is_empty() && app.ed.hit_test(&geo, tx_x, tx_y).is_some_and(|at| sel.from() <= at && at <= sel.to());
    if !inside {
        // A long press on a word selects it (as a double tap does); on empty space it just places
        // the caret, so Paste and Select All are reachable from anywhere on the page.
        app.ed.mouse_down(&geo, tx_x, tx_y, 2, false);
    }
    let menu = menu(app);
    tx.popup_menu(menu, p.window(), |app: &mut App, picked, tx| {
        match picked {
            Some(CUT) => {
                if let Some(t) = app.ed.cut() {
                    tx.copy(t);
                }
                crate::input::keyed(app, tx);
            }
            Some(COPY) => {
                if let Some(t) = app.ed.copy() {
                    tx.copy(t);
                }
                app.handled(tx);
            }
            Some(PASTE) => {
                // Go through UIKit's responder paste on iOS so the clipboard read is
                // system-authenticated (no "Allow Paste" alert / denied read).
                #[cfg(target_os = "ios")]
                {
                    if !crate::ios_host::request_paste_action() {
                        tx.request_paste();
                    }
                }
                #[cfg(not(target_os = "ios"))]
                tx.request_paste();
                app.handled(tx);
            }
            Some(SELECT_ALL) => {
                app.ed.select_all();
                app.handled(tx);
            }
            Some(UNDO) => {
                app.ed.undo();
                crate::input::keyed(app, tx);
            }
            Some(REDO) => {
                app.ed.redo();
                crate::input::keyed(app, tx);
            }
            _ => {}
        }
    });
    app.handled(tx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_enables_actions_by_selection_and_edit_state() {
        let mut app = App::new("# A note\n\nSome words", None, true);
        let m = menu(&app);
        assert!(m.find(COPY).is_some_and(|i| !i.is_enabled()), "nothing selected: no Copy");
        assert!(m.find(CUT).is_some_and(|i| !i.is_enabled()));
        assert!(m.find(PASTE).is_some_and(|i| i.is_enabled()));
        assert!(m.find(SELECT_ALL).is_some_and(|i| i.is_enabled()));
        app.ed.select_all();
        let m = menu(&app);
        assert!(m.find(COPY).is_some_and(|i| i.is_enabled()));
        assert!(m.find(CUT).is_some_and(|i| i.is_enabled()));
        // A read-only remote note can copy, not cut.
        app.ed.set_read_only(true);
        let m = menu(&app);
        assert!(m.find(COPY).is_some_and(|i| i.is_enabled()));
        assert!(m.find(CUT).is_some_and(|i| !i.is_enabled()));
    }
}
