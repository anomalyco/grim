//! In-window pop-up menus for platforms without native ones (iPadOS): Rune hands every
//! `Tx::popup_menu` (the header's ⋯, a row's ⋯) to `on_popup_menu`, which keeps the request
//! here; `overlay` draws it over the workspace (`App::menu`) and answering it with
//! `Tx::resolve_popup_menu` runs the menu's callback.

use rune::{Drag, El, Phase, PopupEntry, PopupItem, PopupMenuRequest, TextStyle, Tx, col, el, row, text};

use crate::App;
use crate::theme::*;

/// The menu's width (the anchor's width is the floor, `PopupMenuRequest::min_width`).
const MENU_W: f32 = 224.0;
/// One item's height, and a separator's.
const ROW_H: f32 = 32.0;
const SEP_H: f32 = 9.0;
/// A little room around the menu inside the workspace.
const EDGE: f32 = 8.0;

/// `App::on_popup_menu`: Rune's in-window fallback hands the request here when the platform
/// opens pop-up menus in the app (iPadOS has no native NSMenu).
pub fn on_popup_menu(app: &mut App, req: PopupMenuRequest, _tx: &mut Tx) {
    app.menu = Some(req);
}

/// The menu's height: its items and separators plus 5 pt of padding above and below.
fn entries_height(entries: &[PopupEntry]) -> f32 {
    let rows = entries.iter().map(|e| match e {
        PopupEntry::Item(_) | PopupEntry::Submenu { .. } => ROW_H,
        PopupEntry::Separator => SEP_H,
        _ => 0.0,
    });
    rows.sum::<f32>() + 10.0
}

/// The open pop-up menu and a backdrop over the workspace that dismisses it, in root points.
/// `safe` is the workspace's origin in view points (the safe area), which Rune's anchor
/// points are measured from.
pub fn overlay(app: &App, vw: f32, vh: f32, safe: [f32; 2]) -> Vec<El> {
    let Some(req) = &app.menu else { return Vec::new() };
    if !req.is_open() {
        return Vec::new();
    }
    let entries = req.menu().entries();
    if entries.is_empty() {
        return Vec::new();
    }
    let w = MENU_W.max(req.min_width()).min(vw - 2.0 * EDGE);
    let h = entries_height(entries).min(vh - 2.0 * EDGE);
    // Rune puts the anchor point at the element's bottom-left (or the press point): the menu
    // drops below it, clamped inside the workspace.
    let point = req.point();
    let mut x = point.x - safe[0];
    let mut y = point.y - safe[1] + 2.0;
    if x + w > vw - EDGE {
        x = (vw - w - EDGE).max(EDGE);
    }
    if x < EDGE {
        x = EDGE;
    }
    if y + h > vh - EDGE {
        // no room below: open above the anchor when there is room, else as high as fits
        let above = point.y - safe[1] - h - 2.0;
        y = if above >= EDGE { above } else { (vh - h - EDGE).max(EDGE) };
    }
    if y < EDGE {
        y = EDGE;
    }
    let inner_w = w - 12.0;
    let mut kids: Vec<El> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        match e {
            PopupEntry::Separator => {
                kids.push(el().key(format!("menu-sep{i}")).w(w - 24.0).h(1.0).ml(6.0).mt(4.0).mb(4.0).fill(c("#18181b").alpha(0.07)));
            }
            PopupEntry::Item(item) => kids.push(item_row(format!("menu-item{i}"), item, inner_w)),
            PopupEntry::Submenu { title, enabled, .. } => {
                // (the app's menus have no submenus; show the parent disabled rather than nothing)
                let it = PopupItem::new(format!("submenu{i}"), title.clone()).enabled(*enabled);
                kids.push(item_row(format!("menu-item{i}"), &it, inner_w));
            }
            _ => {}
        }
    }
    let menu = col()
        .key("popup-menu")
        .w(w)
        .fill(c(PAPER))
        .radius(10.0)
        .border(1.0, line())
        .shadow(10.0, 30.0, c("#000000").alpha(0.18))
        .padding(5.0)
        .clip_soft(0.0)
        .absolute(x, y)
        .children(kids);
    let backdrop = el().key("popup-backdrop").absolute(0.0, 0.0).size(vw, vh).on_drag(|app: &mut App, d: &mut Drag, tx: &mut Tx| {
        if d.phase == Phase::Down {
            app.menu = None;
            tx.resolve_popup_menu(None);
            app.handled(tx);
        }
    });
    vec![backdrop, menu]
}

/// One row of the menu: a tap picks its id (running the callback the menu was opened with).
fn item_row(key: String, item: &PopupItem, w: f32) -> El {
    let enabled = item.is_enabled();
    let destructive = item.is_destructive();
    let id = item.id().to_string();
    let label = match item.badge_text() {
        Some(b) => format!("{} ({b})", item.title()),
        None => item.title().to_string(),
    };
    let ink = if !enabled {
        c(GREY)
    } else if destructive {
        c(RED)
    } else {
        c(INK)
    };
    let weight = crate::theme::wt(if destructive { 600.0 } else { 400.0 });
    let mut r = row()
        .key(key)
        .w(w)
        .h(ROW_H)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(6.0);
    if item.is_checked() {
        r = r.child(text("✓").key(format!("{}-check", item.id())).font(TextStyle::new(13.0, 600.0).lh(18.0)).color(c(INK)));
    }
    r = r.child(text(label).key(format!("{}-text", item.id())).font(TextStyle::new(14.0, weight).lh(19.0)).color(ink));
    if enabled {
        r = r.hover(c(PAPER_2)).on_drag(move |app: &mut App, d: &mut Drag, tx: &mut Tx| {
            if d.phase == Phase::Down {
                app.menu = None;
                tx.resolve_popup_menu(Some(&id));
                app.handled(tx);
            }
        });
    }
    r
}
