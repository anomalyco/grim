//! The view: the sidebar (`sidebar`) beside the page, whose `LineView`s (laid out by `layout`)
//! become Rune elements.
//!
//! Paint order inside the surface (which takes the mouse, see `input::surface_drag`): block
//! backgrounds (code blocks, quote bars, table rules, rules), gutter glyphs (bullets, numbers,
//! checkboxes, heading labels), one `rich()` element per text piece (IME marked text spliced in
//! at the caret), strikethrough rules, images (or their placeholders) where layout put them, the
//! selection (translucent, above the text so it shows over code backgrounds), the caret.

use editor_core::{BlockType, TokenKind};
use rune::{Align, Color, Cursor, Cx, Drag, El, LineCap, ScrollSpec, Shape, TextStyle, Tx, col, el, rich, row, text};

use crate::App;
use crate::drop;
use crate::input;
use crate::sidebar;
use crate::switcher;
use crate::layout::{self, Geo, ImgKind, SCALE, Wide, col_w};
use crate::theme::*;

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    SCALE.set(cx.env().scale);
    if let Some(e) = crate::boot::gated(app) {
        return e;
    }
    // The root fills the safe area above the software keyboard (iPad home indicator, notch, keyboard); its
    // size is right from the first frame (Rune settles layout reads).
    let [safe_top, safe_right, safe_bottom, safe_left] = cx.safe_area();
    let kb = cx.keyboard_inset();
    // On iOS the keyboard opening (or growing) leaves the app-drawn caret above the fold: the
    // frame poll (`input::caret_poll`) scrolls it back into view once the inset has landed.
    if cfg!(target_os = "ios") && kb > app.kb_inset.replace(kb) + 0.01 {
        app.kb_reveal.set(true);
    }
    let bottom_pad = safe_bottom.max(kb);
    let [vw, vh] = cx.layout_size("root").unwrap_or([820.0, 720.0]);
    crate::images::next_view();
    sidebar::set_window_w(vw);
    let side = sidebar::shown(app, vw);
    let x0 = if side { SIDEBAR_W } else { 0.0 };
    // the history drawer takes its width from the page, or covers it in a narrow window
    let drawer = app.history.open && app.history.target.is_some();
    let pushes = drawer && vw >= crate::history::OVERLAY_BELOW;
    let ew = vw - x0 - if pushes { crate::history::HISTORY_W } else { 0.0 };
    // a note open: the header (breadcrumb, save status, people, ⋯) above the page
    let head = app.header_shown();
    let top = if head { crate::header::HEADER_H } else { 0.0 };
    let demo = app.shows_demo_banner();
    layout::set_viewport(ew, vh - top - if demo { DEMO_H } else { 0.0 });
    let editor = if let Some((title, detail, fixes)) = app.problem_page() {
        problem_page(title, detail, &fixes, ew)
    } else if app.remote.as_ref().is_some_and(|r| !r.loaded) {
        if app.switcher.busy.is_some() { loading_page(app) } else { col().key("loading").w_full().h_full() }
    } else if app.root.is_some() && app.path.is_none() {
        empty_state(app, ew)
    } else {
        editor(app, ew)
    };
    // Clipped to its own area: nothing slides under the sidebar (the column squeezes down to
    // MIN_TEXT_W beside it, and wide tables or code can still be wider than that).
    let screen = col()
        .key("screen")
        .w_full()
        .h_full()
        .fill(c(PAPER))
        .pt(safe_top)
        .pr(safe_right)
        .pb(bottom_pad)
        .pl(safe_left)
        // Root paste handler: lets Rune route Cmd-V and native responder paste through the
        // iOS authorization-preserving clipboard read instead of a worker-thread read.
        .on_paste_content(|app: &mut App, content, tx| crate::uploads::paste(app, content, tx));
    let mut root = el()
        .key("root")
        .w_full()
        .grow(1.0)
        .fill(c(PAPER))
        .child(
        col()
            .key("editor")
            .absolute(x0, 0.0)
            .w(ew)
            .h_full()
            .clip_soft(0.0)
            .children(head.then(|| crate::header::view(app, ew)))
            .children(demo.then(|| demo_banner(ew, app.demo_reset_minutes)))
            .child(editor)
            .children(app.note_pending().then(|| pending_bar(ew).absolute(0.0, top))),
    );
    if side {
        root = root.child(sidebar::view(app).absolute(0.0, 0.0));
    }
    if drawer {
        let mut d = crate::history::view(app, vw, vh).absolute((vw - crate::history::HISTORY_W).max(0.0), 0.0);
        if !pushes {
            d = d.shadow(24.0, 64.0, c("#18181b").alpha(0.18));
        }
        root = root.child(d);
    }
    if side && app.switcher.open {
        for e in switcher::menu(app, vw, vh) {
            root = root.child(e);
        }
    }
    if side && app.switcher.account_open {
        for e in switcher::account_menu(app, vw, vh) {
            root = root.child(e);
        }
    }
    if let Some(v) = crate::voice::ui::bar(app, x0, ew, top) {
        root = root.child(v);
    }
    for e in crate::dialogs::overlay(app, vw, vh) {
        root = root.child(e);
    }
    for e in crate::filesearch::overlay(app, vw, vh) {
        root = root.child(e);
    }
    if let Some(f) = crate::find::bar(app, x0, ew, top + if demo { DEMO_H } else { 0.0 }) {
        root = root.child(f);
    }
    for e in crate::popup::overlay(app, vw, vh, [safe_left, safe_top]) {
        root = root.child(e);
    }
    if let Some(t) = crate::toasts::view(app, x0, ew, vh) {
        root = root.child(t);
    }
    // kept for a workspace switch: the old view stays until the new one is ready
    *app.last_view.borrow_mut() = Some(root.clone());
    screen.child(root)
}

/// The scrolling page: a centred surface the width of the column (hits are relative to it, so the
/// sidebar's offset doesn't matter).
fn editor(app: &App, pane_w: f32) -> El {
    let mut geo = app.geometry();
    let sel = app.ed.selection();
    let marked = app.marked.as_ref().filter(|_| !app.search.input.focused && !(app.find.open && app.find.input.focused)).and_then(|(m, cur)| geo.splice_marked(sel.from(), m, *cur));
    let mut kids = Kids { main: Vec::new(), wide: &geo.wide, inner: vec![Vec::new(); geo.wide.len()], over: vec![Vec::new(); geo.wide.len()] };
    blocks(&geo, &mut kids);
    gutter(&geo, &mut kids.main);
    folds(app, &geo, &mut kids.main);
    texts(&geo, &mut kids);
    images(&geo, &mut kids.main);
    links(app, &geo, &mut kids);
    remote_cursors(app, &geo, &mut kids);
    kids.main.extend(crate::authors::margin(app, &geo, pane_w));
    find_matches(app, &geo, &mut kids);
    selection_and_caret(app, &geo, marked, &mut kids);
    let Kids { main: mut kids, inner, over, .. } = kids;
    for ((w, els), labels) in geo.wide.iter().zip(inner).zip(over) {
        let offset = app.wide_scroll.borrow_mut().entry(w.first).or_insert_with(|| rune::Live::new([0.0, 0.0])).clone();
        kids.push(wide_view(w, els, &offset));
        if !labels.is_empty() {
            kids.push(wide_labels(w, labels, &offset));
        }
    }

    let surface = el()
        .key("surface")
        .w(layout::surface_w())
        .h(PAD_T + geo.height + PAD_B)
        .cursor(Cursor::Text)
        // A finger drag selects only when it starts mostly sideways; mostly up or down pans
        // the page (`input::surface_drag` holds a touch press until Rune decides).
        .touch_drag_axis(true)
        .on_drag(input::surface_drag)
        // Touch long-press / right-click: select the word and open the edit menu (Cut, Copy,
        // Paste, Select All, Undo, Redo).
        .on_secondary_press_local(crate::edit_menu::surface_secondary)
        .on_hover(|app: &mut App| {
            app.fold_hover = None;
            app.pencil_hover = None;
        })
        .on_drop_files(drop::on_drop_files)
        .accepts_files(drop::is_image)
        .on_drop_rejected(drop::on_drop_rejected)
        .on_drop_move(drop::on_drop_move)
        .on_drop_hover(drop::on_drop_hover)
        .children(kids);
    col()
        .key("scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        // On iPad a downward drag over the page pulls the keyboard away (UIKit's interactive
        // dismissal); tapping the page again brings it back to the same caret.
        .keyboard_dismiss_mode(rune::KeyboardDismissMode::Interactive)
        .scroll_margin(CARET_MARGIN)
        .child(col().key("content").w_full().center_y().child(surface))
}

/// A folder with no notes.
/// Why a remote workspace can't show, and the buttons that fix it (Reconnect, Switch account, Retry
/// now, Remove…).
/// The demo banner's height with its margins: 16 above, 20 below (the note's title starts under it, never under
/// the banner).
const DEMO_H: f32 = 16.0 + 30.0 + 20.0;

/// The web's `.demo-banner`: a pale yellow note centred above the page (13 pt, ink-2, 6/12 padding, 6 pt corners;
/// `--warn-soft` over the paper, opaque).
fn demo_banner(ew: f32, minutes: Option<f64>) -> El {
    let msg = format!("Demo workspace — anyone can edit; your copy resets {}.", reset_phrase(minutes.unwrap_or(15.0)));
    row()
        .key("demo-banner-row")
        .w(ew)
        .h(DEMO_H)
        .pt(16.0)
        .pb(20.0)
        .center()
        .child(
            row()
                .key("demo-banner")
                .label(msg.clone())
                .h(30.0)
                .px(12.0)
                .center_y()
                .radius(6.0)
                .fill(c("#faeecb"))
                .child(text(msg).key("demo-banner-text").font(TextStyle::new(13.0, 400.0).lh(18.2)).color(c(INK_2)).truncate()),
        )
}

/// The web's `demoResetPhrase`: "every 15 minutes", "every 6 hours", "on restart" (0).
fn reset_phrase(minutes: f64) -> String {
    if minutes <= 0.0 || !minutes.is_finite() {
        return "on restart".into();
    }
    let m = minutes.round() as u64;
    let unit = |n: u64, w: &str| if n == 1 { format!("every {w}") } else { format!("every {n} {w}s") };
    if m % 60 == 0 { unit(m / 60, "hour") } else { unit(m, "minute") }
}

/// The web's `.btn` (paper, a 1 pt line, 13 pt semibold) or `.btn-primary` (ink): 32 pt high, 6 pt corners.
pub fn web_btn(key: String, label: &'static str, primary: bool) -> El {
    row()
        .key(key.clone())
        .label(label)
        .h(32.0)
        .px(14.0)
        .center()
        .radius(6.0)
        .border(1.0, if primary { c(INK) } else { line() })
        .fill(c(if primary { INK } else { PAPER }))
        .hover(c(if primary { "#000000" } else { PAPER_2 }))
        .cursor(Cursor::Pointer)
        .child(text(label).key(format!("{key}-text")).font(TextStyle::new(13.0, crate::theme::wt(550.0)).lh(16.0)).color(c(if primary { PAPER } else { INK })))
}

/// Why there's no note, as the web's `.empty-state` under the header: a 24 pt heading, a muted line, the
/// buttons (the first one dark unless it's only a way out, as Go home).
fn problem_page(title: String, detail: String, fixes: &[crate::remote::Fix], ew: f32) -> El {
    let w = (ew - 64.0).clamp(200.0, 460.0 - 64.0);
    let mut buttons = row().key("problem-actions").gap(8.0);
    for (i, f) in fixes.iter().enumerate() {
        let f = *f;
        let primary = i == 0 && f.primary();
        buttons = buttons.child(web_btn(format!("problem-fix-{i}"), f.label(), primary).on_drag(move |app: &mut App, d: &mut Drag, tx: &mut Tx| {
            if d.phase == rune::Phase::Down {
                app.apply_fix(f, tx);
            }
        }));
    }
    col()
        .key("problem")
        .w_full()
        .h_full()
        .center()
        .child(
            col()
                .key("problem-box")
                .w(w)
                .gap(6.0)
                .child(text(title).key("problem-title").font(TextStyle::new(24.0, crate::theme::wt(650.0)).lh(28.8)).color(c(INK)).w(w).wrap())
                .child(text(detail).key("problem-detail").font(TextStyle::new(14.5, 400.0).lh(21.75)).color(c(MUTED)).w(w).wrap().mt(2.0).mb(12.0))
                .child(buttons),
        )
}

/// A remote workspace on its way: which one, and where.
fn loading_page(app: &App) -> El {
    let (name, loc) = app.current.as_ref().map_or_else(|| (String::new(), String::new()), |w| (w.name(), w.location()));
    let what = if app.switcher.busy.is_some() { format!("Waiting for the browser to connect to {loc}…") } else { format!("Loading from {loc}…") };
    col()
        .key("loading")
        .w_full()
        .h_full()
        .center()
        .gap(6.0)
        .child(text(name).key("loading-title").font(TextStyle::new(15.0, crate::theme::wt(600.0)).lh(20.0)).color(c(INK)))
        .child(text(what).key("loading-hint").font(TextStyle::new(13.5, 400.0).lh(18.0)).color(c(MUTED)))
}

/// A note with nothing to show yet (the web's `.note-pending`): a 2 pt bar in the active tint along the top of the
/// note area, from 300 ms; it pulses (the web's slides).
fn pending_bar(w: f32) -> El {
    el().key("note-pending").w(w).h(2.0).fill(c(TINT_ACTIVE)).looping(rune::LoopSpec { period: 1.1, delay: 0.3, kind: rune::LoopKind::Opacity { low: 0.0, high: 1.0 }, essential: false, follow_clock: false })
}

/// No note open: the web's `showEmpty` (`.empty-state`): a muted label, a 24 pt heading, a line, and New note when
/// the workspace takes notes; in a column at most 460 pt wide, centred.
fn empty_state(app: &App, ew: f32) -> El {
    let (label, title, line) = app.empty_page();
    let w = (ew - 64.0).clamp(200.0, 460.0 - 64.0);
    let mut box_ = col()
        .key("empty-box")
        .w(w)
        .gap(6.0)
        .child(text(label).key("empty-label").font(TextStyle::new(14.5, crate::theme::wt(500.0)).lh(21.75)).color(c(MUTED)))
        .child(text(title).key("empty-title").font(TextStyle::new(24.0, crate::theme::wt(650.0)).lh(28.8)).color(c(INK)).w(w).wrap())
        .child(text(line).key("empty-hint").font(TextStyle::new(14.5, 400.0).lh(21.75)).color(c(MUTED)).w(w).wrap().mt(2.0).mb(12.0));
    if app.shows_new_note() {
        box_ = box_.child(web_btn("empty-new".into(), "New note", true).self_start().on_drag(|app: &mut App, d: &mut Drag, tx: &mut Tx| {
            if d.phase == rune::Phase::Down {
                app.new_note(tx);
                app.handled(tx);
            }
        }));
    }
    col().key("empty").w_full().h_full().center().child(box_)
}

/// The page's elements: most on the surface, those of a table or code block in its box (`wide_view`), by their
/// top.
struct Kids<'a> {
    main: Vec<El>,
    wide: &'a [Wide],
    inner: Vec<Vec<El>>,
    /// Over a block, not clipped at its top (other people's caret labels): `wide_labels`.
    over: Vec<Vec<El>>,
}

impl Kids<'_> {
    fn push(&mut self, e: El) {
        self.main.push(e);
    }

    /// An element whose top is at `y` (column coordinates): in the box of the block there, if any.
    fn at(&mut self, y: f32, e: El) {
        match self.wide.iter().position(|w| y >= w.top && y < w.top + w.h) {
            Some(i) => self.inner[i].push(e),
            None => self.main.push(e),
        }
    }

    /// A caret label for a caret at `y`: over the block there (following its scroll), else on the surface.
    fn label(&mut self, y: f32, e: El) {
        match self.wide.iter().position(|w| y >= w.top && y < w.top + w.h) {
            Some(i) => self.over[i].push(e),
            None => self.main.push(e),
        }
    }
}

/// How far above a block its caret labels may reach.
const LABEL_ROOM: f32 = 16.0;

/// Other people's caret labels in a block: clipped to its width (hidden once scrolled out of its view) but
/// reaching above its top, moved with its scroll (`offset`, without rebuilding).
fn wide_labels(w: &Wide, labels: Vec<El>, offset: &rune::Live<[f32; 2]>) -> El {
    let (x, y) = (PAD_L + w.x, PAD_T + w.top - LABEL_ROOM);
    el().key(format!("wide-labels{}", w.first)).absolute(x, y).size(w.w, w.h + LABEL_ROOM).clip_soft(0.0).child(
        el().key(format!("wide-labels-at{}", w.first)).absolute(-x, -y).size(0.0, 0.0).live_offset(offset).children(labels),
    )
}

/// A table's or code block's box: a sideways scroll view at the block's place (breaking out to the left of the
/// column when it's wide), its content as wide as the block's, holding the block's elements where they are on the
/// surface. Its scroll offset goes to `App::wide_scroll` (clicks in it add it; caret labels follow it). Other
/// people's carets in it are clipped by it: hidden once scrolled out of its view.
fn wide_view(w: &Wide, els: Vec<El>, offset: &rune::Live<[f32; 2]>) -> El {
    let key = w.first;
    let offset = offset.clone();
    let mut v = el()
        .key(format!("wide{key}"))
        .absolute(PAD_L + w.x, PAD_T + w.top)
        .size(w.w, w.h)
        .scroll_x()
        .on_scroll_offset(move |p: rune::ScrollPos| {
            offset.set([-p.offset[0], 0.0]);
        })
        .child(el().key(format!("wide-in{key}")).size(w.content_w, w.h).child(el().key(format!("wide-at{key}")).absolute(-(PAD_L + w.x), -(PAD_T + w.top)).size(0.0, 0.0).children(els)));
    if w.code {
        v = v.fill(c(CODE_BG)).radius(CODE_RADIUS);
    }
    v
}

fn rect(key: String, x: f32, y: f32, w: f32, h: f32) -> El {
    el().key(key).absolute(PAD_L + x, PAD_T + y).size(w, h)
}

fn blocks(geo: &Geo, kids: &mut Kids) {
    let lines = &geo.lines;
    let mut i = 0;
    while i < lines.len() {
        let l = &lines[i];
        if l.view.hidden_by_fold {
            i += 1;
            continue;
        }
        if l.view.code.is_some() {
            let mut j = i;
            while j < lines.len() && lines[j].view.code.is_some() && !(j > i && lines[j].view.code.as_ref().unwrap().first) {
                j += 1;
            }
            // (the block's background is its box's, `wide_view`) diff/patch lines: their background across it
            let (x, w) = geo.wide_of_line(i).map_or((0.0, col_w()), |b| (b.x, b.content_w));
            for (k, line) in lines.iter().enumerate().take(j).skip(i) {
                if let Some(bg) = line.code_bg.filter(|_| line.drawn()) {
                    kids.at(line.top, rect(format!("codebg{k}"), x, line.top, w, line.h).fill(bg));
                }
            }
            i = j;
            continue;
        }
        if l.view.kind == BlockType::Quote {
            let mut j = i;
            while j < lines.len() && lines[j].view.kind == BlockType::Quote && lines[j].view.indent == l.view.indent {
                j += 1;
            }
            let bottom = lines[j - 1].top + lines[j - 1].h;
            let x = l.view.indent as f32 * GUTTER + 12.0;
            kids.push(rect(format!("quote{i}"), x, l.top + 2.4, 3.0, bottom - l.top - 4.8).fill(c(STROKE)).radius(2.0));
            i = j;
            continue;
        }
        if l.view.kind == BlockType::Hr {
            // centred as the web's 1 px line in its line box
            kids.push(rect(format!("hr{i}"), 0.0, (l.top + (l.h - 1.0) / 2.0).round(), col_w() - 2.0, 1.0).fill(c(STROKE)));
        }
        if !l.cols.is_empty() && l.drawn() {
            let x0 = l.cols[0].0;
            let w = l.cols.last().map_or(col_w(), |c| c.1 - CELL_PAD_R) - x0;
            let color = if l.view.kind == BlockType::TableHead { HEAD_RULE } else { BG2 };
            kids.at(l.top, rect(format!("trule{i}"), x0, l.top + l.h - 1.0, w, 1.0).fill(c(color)));
        }
        i += 1;
    }
}

fn gutter(geo: &Geo, kids: &mut Vec<El>) {
    for (li, l) in geo.lines.iter().enumerate() {
        if !l.drawn() {
            continue;
        }
        let (vt, vb) = l.first_vline();
        let mid = (vt + vb) / 2.0;
        let style = l.pieces.first().map_or(body(), |p| p.style);
        let color = if l.view.kind == BlockType::Quote { c(INK_LIGHT) } else { c(TEXT) };
        for t in &l.toks {
            match t.kind {
                TokenKind::Bullet => {
                    kids.push(rect(format!("bul{li}"), t.x0 + GUTTER / 2.0 - 2.5, (mid - 2.5).round(), 5.0, 5.0).fill(color));
                }
                TokenKind::Numbered => {
                    kids.push(
                        text(t.text.clone())
                            .key(format!("num{li}"))
                            .font(style)
                            .color(color)
                            .w(GUTTER - (style.size * 0.4).round())
                            .align(Align::End)
                            .absolute(PAD_L + t.x0, PAD_T + vt),
                    );
                }
                TokenKind::Todo => {
                    let line = li;
                    let mut b = rect(format!("cb{li}"), t.x0 + (GUTTER - 14.0) / 2.0, (mid - 7.0).round(), 14.0, 14.0)
                        .radius(3.0)
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut App, tx: &mut Tx| input::checkbox_press(s, tx, line));
                    b = if l.view.checked {
                        b.fill(c(TEXT)).shape(Shape::new().stroke(vec![[3.6, 7.2], [6.0, 9.6], [10.6, 4.4]], 2.0, c(PAPER)))
                    } else {
                        b.border(1.5, c(TEXT))
                    };
                    kids.push(b);
                }
                TokenKind::Heading if l.view.active => {
                    kids.push(
                        text(format!("H{}", l.view.level))
                            .key(format!("hl{li}"))
                            .font(TextStyle::new(10.0, crate::theme::wt(600.0)).lh(12.0).tracking(0.8))
                            .color(c(MARKER))
                            .absolute(PAD_L - GUTTER, PAD_T + (mid - 6.0).round()),
                    );
                }
                _ => {}
            }
        }
    }
}

/// Fold toggles of headings: a chevron left of the heading label, shown while the pointer is over
/// the heading's gutter, when the caret is on the heading, and always when it's folded (pointing
/// right); a folded heading ends in a "…" pill. Both toggle the fold.
/// Size of the fold chevron and its x in the surface (left of the heading label).
const FOLD_ICON: f32 = 10.0;
const FOLD_X: f32 = 4.0;

fn folds(app: &App, geo: &Geo, kids: &mut Vec<El>) {
    for (li, l) in geo.lines.iter().enumerate() {
        if !l.view.foldable || !l.drawn() {
            continue;
        }
        let (vt, vb) = l.first_vline();
        let mid = ((vt + vb) / 2.0).round();
        let shown = l.view.folded || l.view.active || app.fold_hover == Some(li);
        let line = li;
        // the hit area: the whole gutter beside the heading's first row
        let area = rect(format!("foldhit{li}"), -PAD_L, vt, PAD_L - 4.0, vb - vt)
            .cursor(Cursor::Pointer)
            .on_hover(move |s: &mut App| s.fold_hover = Some(line))
            .on_press(move |s: &mut App, tx: &mut Tx| input::fold_press(s, tx, line));
        if shown {
            let k = FOLD_ICON;
            let chevron = if l.view.folded {
                Shape::new().stroke(vec![[k * 0.35, k * 0.15], [k * 0.7, k * 0.5], [k * 0.35, k * 0.85]], 1.6, c(MARKER))
            } else {
                Shape::new().stroke(vec![[k * 0.15, k * 0.35], [k * 0.5, k * 0.7], [k * 0.85, k * 0.35]], 1.6, c(MARKER))
            };
            kids.push(rect(format!("fold{li}"), -PAD_L + FOLD_X, mid - k / 2.0, k, k).shape(chevron));
        }
        kids.push(area);
        if l.view.folded {
            let (x, _, _) = geo.caret(l.view.to);
            let (w, h) = (24.0, 15.0);
            kids.push(
                rect(format!("foldpill{li}"), x + 6.0, mid - h / 2.0, w, h)
                    .fill(c(BG2))
                    .radius(h / 2.0)
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut App, tx: &mut Tx| input::fold_press(s, tx, line))
                    .child(
                        text("…")
                            .key(format!("foldell{li}"))
                            .font(TextStyle::new(12.0, crate::theme::wt(600.0)).lh(h))
                            .color(c(MARKER))
                            .w(w)
                            .align(Align::Center),
                    ),
            );
        }
    }
}

fn texts(geo: &Geo, kids: &mut Kids) {
    for (li, l) in geo.lines.iter().enumerate() {
        if !l.drawn() {
            continue;
        }
        for (pi, p) in l.pieces.iter().enumerate() {
            if p.text.is_empty() {
                continue;
            }
            kids.at(
                p.y,
                rich(p.text.clone(), p.spans.clone())
                    .key(format!("t{li}-{pi}"))
                    .font(p.style)
                    .color(p.color)
                    .w(p.w)
                    // as laid out (`Shaper::layout`)
                    .wrap_anywhere()
                    .absolute(PAD_L + p.x, PAD_T + p.y),
            );
            for (k, &(da, db)) in p.strikes.iter().enumerate() {
                for (m, r) in p.display_rects(da, db).into_iter().enumerate() {
                    let y = r[1] + (r[3] * 0.53).round();
                    kids.at(r[1], rect(format!("st{li}-{pi}-{k}-{m}"), r[0], y, r[2], 1.25).fill(p.color));
                }
            }
        }
    }
}

/// Images (below their line's text, or where they are in it), at most the column wide with small round corners; a muted
/// placeholder with the alt text for one that can't load. A loading image keeps its space.
fn images(geo: &Geo, kids: &mut Vec<El>) {
    for (li, l) in geo.lines.iter().enumerate() {
        for (k, i) in l.images.iter().enumerate() {
            match &i.kind {
                ImgKind::Ready(path) => {
                    // The box already has the image's aspect: stretched to it.
                    let Some(img) = crate::images::ready(path) else { continue };
                    kids.push(
                        el().key(format!("img{li}-{k}"))
                            .role("image")
                            .pixels(img.pixels())
                            .radius(layout::IMAGE_RADIUS)
                            .absolute(PAD_L + i.x, PAD_T + i.y)
                            .size(i.w, i.h),
                    )
                }
                ImgKind::Loading | ImgKind::Reserved => {}
                ImgKind::Fetching => {
                    kids.push(rect(format!("imgph{li}-{k}"), i.x, i.y, i.w, i.h).fill(c(BG2)).radius(layout::IMAGE_RADIUS));
                    let tx = i.x + layout::PLACEHOLDER_PAD_X;
                    kids.push(
                        rich(i.label.clone(), Vec::new())
                            .key(format!("imgalt{li}-{k}"))
                            .font(layout::placeholder_style())
                            .color(c(MARKER))
                            .w((i.w - 2.0 * layout::PLACEHOLDER_PAD_X).max(1.0))
                            .absolute(PAD_L + tx, PAD_T + i.y + layout::PLACEHOLDER_PAD_Y),
                    );
                }
                ImgKind::Missing => {
                    kids.push(rect(format!("imgph{li}-{k}"), i.x, i.y, i.w, i.h).fill(c(BG2)).radius(layout::IMAGE_RADIUS));
                    let s = layout::PLACEHOLDER_ICON;
                    let (ix, iy) = (i.x + layout::PLACEHOLDER_PAD_X, i.y + layout::PLACEHOLDER_PAD_Y + ((19.0 - s) / 2.0).round());
                    // A picture frame with a hill and a sun (the web editor's broken-image icon).
                    let k_ = s / 16.0;
                    let p = |x: f32, y: f32| [x * k_, y * k_];
                    let icon = Shape::new()
                        .stroke(vec![p(3.5, 3.0), p(12.5, 3.0), p(14.0, 4.5), p(14.0, 11.5), p(12.5, 13.0), p(3.5, 13.0), p(2.0, 11.5), p(2.0, 4.5), p(3.5, 3.0)], 1.3 * k_, c(MARKER))
                        .stroke(vec![p(2.5, 11.5), p(6.0, 8.0), p(8.5, 10.5), p(10.0, 9.0), p(13.5, 12.0)], 1.3 * k_, c(MARKER))
                        .line(p(10.5, 6.5), p(10.5, 6.5), 2.0 * k_, LineCap::Round, c(MARKER));
                    kids.push(rect(format!("imgicon{li}-{k}"), ix, iy, s, s).shape(icon));
                    let tx = ix + s + 6.0;
                    kids.push(
                        rich(i.label.clone(), Vec::new())
                            .key(format!("imgalt{li}-{k}"))
                            .font(layout::placeholder_style())
                            .color(c(MARKER))
                            .w((i.x + i.w - layout::PLACEHOLDER_PAD_X - tx).max(1.0))
                            .absolute(PAD_L + tx, PAD_T + i.y + layout::PLACEHOLDER_PAD_Y),
                    );
                }
            }
        }
    }
}

/// Collapsed links: a pointing hand over their text (elements that hand their gestures to the
/// surface's), and the pencil after it (muted, darker under the pointer) that reveals the link.
fn links(app: &App, geo: &Geo, kids: &mut Kids) {
    let mut keys = Vec::new();
    for g in geo.links(app.ed.doc(), &app.ed.reveal()) {
        // the destination as a tooltip (the web's `title`)
        let to = app.ed.text().get(g.url.0..g.url.1).map(crate::links::dest).unwrap_or_default();
        for (k, r) in g.rects.iter().enumerate() {
            let key = format!("lk{}-{k}", g.from);
            let (ox, oy) = (PAD_L + r[0], PAD_T + r[1]);
            let k2 = key.clone();
            kids.at(
                r[1],
                rect(key.clone(), r[0], r[1], r[2], r[3])
                    .cursor(Cursor::Pointer)
                    .help(to.clone())
                    .on_hover(|s: &mut App| {
                        s.fold_hover = None;
                        s.pencil_hover = None;
                    })
                    .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| input::link_text_drag(s, d, tx, &k2, ox, oy)),
            );
            keys.push(key);
        }
        if let Some(r) = g.pencil {
            let hover = app.pencil_hover == Some(g.url.0);
            let (u0, end) = (g.url.0, g.text_end);
            let k = PENCIL_ICON;
            let (ix, iy) = (r[0] + ((r[2] - k) / 2.0).round(), r[1] + ((r[3] - k) / 2.0).round());
            let color = c(if hover { PENCIL_HOVER } else { PENCIL });
            kids.at(
                r[1],
                rect(format!("pencil{u0}"), ix, iy, k, k)
                    .shape(pencil_icon(k, color))
                    .cursor(Cursor::Pointer)
                    .on_hover(move |s: &mut App| s.pencil_hover = Some(u0))
                    .on_press(move |s: &mut App, tx: &mut Tx| input::pencil_press(s, tx, end)),
            );
        }
    }
    // A gesture that started on a link's text and revealed it: its element stays, over the surface.
    if let Some(key) = app.link_capture.as_ref().filter(|k| !keys.contains(k)) {
        let k2 = key.clone();
        kids.push(
            el().key(key.clone())
                .absolute(0.0, 0.0)
                .size(layout::surface_w(), PAD_T + geo.height + PAD_B)
                .cursor(Cursor::Text)
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| input::link_text_drag(s, d, tx, &k2, 0.0, 0.0)),
        );
    }
}

/// Size of the link pencil.
const PENCIL_ICON: f32 = 13.0;

/// A pencil, tip down-left (the web editor's).
fn pencil_icon(k: f32, color: Color) -> Shape {
    let s = k / 16.0;
    let p = |x: f32, y: f32| [x * s, y * s];
    let w = 1.4 * s;
    Shape::new()
        .stroke_with(vec![p(11.2, 2.3), p(13.7, 4.8), p(5.2, 13.3), p(1.8, 14.2), p(2.7, 10.8)], true, w, LineCap::Round, color)
        .line(p(9.6, 3.9), p(12.1, 6.4), w, LineCap::Round, color)
}

/// The find bar's matches (`find`): the selection's rects for each raw range, yellow, the current one
/// stronger (keyed `find-cur` for scrolling it into view). Rects with no width aren't drawn.
fn find_matches(app: &App, geo: &Geo, kids: &mut Kids) {
    if !app.find.open {
        return;
    }
    let ms = app.find_matches_in(geo);
    let cur = app.find.current(&ms);
    for (i, &(a, b)) in ms.iter().enumerate() {
        let now = cur == Some(i);
        let rects = geo.sel_rects(a, b);
        for (k, r) in rects.into_iter().filter(|r| r[2] > 0.5).enumerate() {
            let key = if now && k == 0 { "find-cur".to_string() } else { format!("find{i}-{k}") };
            let fill = if now { crate::find::current_fill() } else { crate::find::all_fill() };
            kids.at(r[1], rect(key, r[0], r[1], r[2], r[3]).fill(fill).radius(2.0));
        }
    }
}

/// The selection, or the caret (inside the marked text while composing). The caret element is
/// always there, transparent under a selection: it places the IME candidate window and is what
/// keyboard moves scroll into view.
fn selection_and_caret(app: &App, geo: &Geo, marked: Option<(f32, f32, f32)>, kids: &mut Kids) {
    let sel = app.ed.selection();
    let selecting = !sel.is_empty() && marked.is_none();
    if selecting {
        for (k, r) in geo.sel_rects(sel.from(), sel.to()).into_iter().enumerate() {
            kids.at(r[1], rect(format!("sel{k}"), r[0], r[1], r[2], r[3]).fill(crate::theme::selection()));
        }
    }
    let (x, t, b) = marked.unwrap_or_else(|| geo.caret(sel.head));
    let caret = rect("caret".into(), x - 0.5, t, 2.0, b - t);
    let caret = if app.caret_has_ime() { caret.ime_cursor() } else { caret };
    // While the search dialog or the tree has the keys, the editor's caret doesn't blink.
    kids.at(t, if selecting || app.search.open || app.tree_focus || (app.find.open && app.find.input.focused) { caret } else { caret.fill(c(INK)).live_opacity(&app.blink) });
    if let Some(p) = app.drop_at {
        let (x, t, b) = geo.caret(p);
        kids.at(t, rect("drop-caret".into(), x - 1.0, t, 2.0, b - t).fill(c(ACCENT)).radius(1.0));
    }
    // uploads under way: a bar where their images go, "Uploading…" above it (the web's .drop-pending)
    for u in &app.uploads {
        let (x, t, b) = geo.caret(u.from.min(app.ed.text().len()));
        kids.push(rect(format!("upload{}", u.id), x - 1.0, t, 2.0, b - t).fill(c(ACCENT)).radius(1.0));
        kids.push(
            text(u.label.clone())
                .key(format!("upload-label{}", u.id))
                .font(TextStyle::new(11.0, crate::theme::wt(500.0)).lh(16.0))
                .color(c(PAPER))
                .fill(c(ACCENT))
                .radius(3.0)
                .px(5.0)
                .absolute(PAD_L + x - 1.0, PAD_T + t - 16.0),
        );
    }
}

/// Other people's carets and selections in a remote note: their colour, a translucent selection, and their
/// name in a small label above the caret.
fn remote_cursors(app: &App, geo: &Geo, kids: &mut Kids) {
    for (c_, a, h) in app.remote_carets() {
        let color = rune::color::hex(&c_.color).unwrap_or_else(|| c("#888888"));
        let k = c_.client;
        if a != h {
            for (i, r) in geo.sel_rects(a.min(h), a.max(h)).into_iter().enumerate() {
                kids.at(r[1], rect(format!("rsel{k}-{i}"), r[0], r[1], r[2], r[3]).fill(color.alpha(0.18)));
            }
        }
        let (x, t, b) = geo.caret(h);
        kids.at(t, rect(format!("rcaret{k}"), x - 1.0, t, 2.0, b - t).fill(color));
        // the pointer within 5 pt of the caret shows its label (not a hit target: clicks go to the text)
        let hv = crate::cursors::HOVER;
        kids.at(t, rect(format!("rhover{k}"), x - hv, t, 2.0 * hv, b - t).on_hover_change(move |app: &mut App, inside, tx: &mut Tx| app.hover_caret(k, inside, tx)));
        let mut label = text(c_.name.clone())
            .key(format!("rname{k}"))
            .font(TextStyle::new(11.0, crate::theme::wt(600.0)).lh(15.0))
            .color(c(PAPER))
            .fill(color)
            .radius(3.0)
            .px(4.0)
            .absolute(PAD_L + x - 1.0, PAD_T + t - 15.0);
        // shown for 2 s after a move, then fading out (the web's 0.1 s in, 0.4 s out)
        if let Some(a) = app.label_alpha(k) {
            label = label.live_opacity(a.smooth(rune::Spring::smooth(0.3, 0.0)));
        }
        kids.label(t, label);
    }
}
