# Grim on iPad (iOS)

The same `crates/app` (Rune + `editor-core`) builds as a static library for iOS and runs inside a
small UIKit host (`ios/App`), with Rune's iOS shell (`RuneView`) hosting a Metal-backed view.
There is no separate UI.

## Building and running

```sh
# once: Rust iOS targets (Xcode's iOS SDK is also needed)
rustup target add aarch64-apple-ios aarch64-apple-ios-sim

ios/build.sh sim --run     # build the simulator slice + Grim.app, install and launch on a booted iPad Simulator
ios/build.sh device --release --install   # Release build, signed with the team; install and launch on the paired iPad
ios/build.sh device        # build the device slice + unsigned Grim.app (sign in Xcode to run on an iPad)
ios/build.sh all           # both slices in one RuneView.xcframework, both apps
ios/build.sh sim --release # Release instead of Debug (debug Rune static libs are multi-GB)
```

`--install` signs with automatic signing (`DEVELOPMENT_TEAM`, default `R956U7L6NL`, override with
`GRIM_TEAM_ID`; `-allowProvisioningUpdates` uses the Xcode account and the team's wildcard development
profile, which includes the paired iPads), then runs `xcrun devicectl device install app` and
`device process launch` on the first paired iPad (`--device-id UDID` or `GRIM_DEVICE` to pick one).
The iPad has to be unlocked to launch; if launching fails, open Grim from its Home Screen (the first
launch may ask to trust the developer certificate under Settings > General > VPN & Device Management).

`ios/build.sh` runs `cargo build -p grimoire --lib --target aarch64-apple-ios[-sim]`, copies Rune's
Swift package from the upstream Rune checkout Cargo fetched for `crates/app/Cargo.toml`'s `rune`
git dependency (found through `cargo metadata`, or set `RUNE_DIR`) to `ios/RuneView/`, wraps
`target/<triple>/<profile>/libgrimoire.a` + `ios/include` in `ios/RuneView/RuneView.xcframework`,
and builds `ios/App/Grim.xcodeproj` (generated from `ios/App/project.yml` by XcodeGen; the
project is committed). `ios/RuneView/` and `ios/build/` are generated and gitignored.

Host services Rune does not expose — the in-app browser, Quick Look previews, folder security-scoped
bookmarks and the responder paste action — are app-side Swift helpers in `ios/App/HostController.swift`
(`@_cdecl("grim_…")` entry points), called from `crates/app/src/ios_host.rs`.

The app exports one C function from Rust:

```rust
#[cfg(target_os = "ios")]
pub extern "C" fn grim_ios_create_view() -> *mut std::ffi::c_void   // src/lib.rs
```

which calls `rune::ios::view_app(build_app())` and returns a `RuneView *` (`ios/include/GrimRune.h`).
`ios/App/HostController.swift` puts that view in `RuneViewController`; `RuneViewController` handles
lifecycle pause/resume, safe areas, the software-keyboard inset and the document picker. The app is
`co.anoma.grimoire.ios`, displays as **Grim**, is iPad-first (`TARGETED_DEVICE_FAMILY` 1,2, all
orientations on iPad), and shares files in place (`UIFileSharingEnabled`).

## What is different on iOS

- **No subprocesses, no Mac-only bits.** `voice` sessions (`src/voice/`) are compiled out
  (`src/voice_ios.rs` is a stub; `str0m`/`avf` deps are `cfg(not(target_os = "ios"))`, and `rune`
  on iOS omits `native-file-dialog` because `Tx::open_folder` is the UIKit document picker).
  `gitsync` doesn't run `git`: local folders are plain note folders on iOS (no first-run Git dialog,
  no auto-commits); `history` has only the remote (server) source. `keys` skips
  `~/Library/KeyBindings`; `plutil` conversion for XML/binary key-binding plists is Mac-only.
  `remote::open_browser` and `links::launch` use `Tx::open_url` (UIKit opens `http(s)`/`mailto`) instead
  of `/usr/bin/open`. In `remote::start_connect` the main-thread `Tx::open_url` is called and waited on
  from the connect thread (UIKit must run on the main thread).
- **Pop-up menus are in-window** (`src/popup.rs`). Rune has no native pop-up menus on iOS, so the app
  registers `App::on_popup_menu` (in-window fallback): `Tx::popup_menu` (the header's ⋯, a row's ⋯)
  delivers a `PopupMenuRequest`, stored in `App::menu`; `popup::overlay` draws it in the workspace with
  a backdrop, and a pick/dismiss answers with `Tx::resolve_popup_menu`. On macOS the native menus are
  used as before. A row's menu opens by long-press (Rune's touch secondary press), the header's by
  tapping ⋯.
- **Windowed mode (iPadOS 26+), Split View and Stage Manager.** The app no longer sets
  `UIRequiresFullScreen` (deprecated in iPadOS 26, ignored by the iOS 27 SDK), so its single
  scene is freely resizable; `SceneDelegate` floors it at 375×500 pt via
  `UISceneSizeRestrictions.minimumSize`. Rune forwards every `layoutSubviews` as a live resize
  and Grim lays out from the window size each frame: the sidebar hides below 700 pt, dialogs,
  the file search, the find bar and pop-up menus already clamp to the window, and the history
  drawer (`history::view`) clamps to full width instead of hanging off the left edge.
  Multiple simultaneous windows stay off (`UIApplicationSupportsMultipleScenes` is false):
  one Grim instance owns the workspace, autosave and the remote room.
- **The software keyboard follows `El::ime_cursor`.** Rune opens the iOS keyboard while a live
  `El::ime_cursor` element exists and no `RuneTextInput` field is focused. Grim draws the editor itself,
  so the caret element (`render.rs` `selection_and_caret`) carries `.ime_cursor()` only while
  `App::caret_has_ime()` is true: `App::editing` and no field/dialog/search/tree/rename holds the keys.
  `editing` starts false on iOS (true elsewhere), is set by a tap on the page, typing
  (`on_key`/`pencil_press`/`new_note`) and cleared when leaving the page (`open_note`, sidebar row,
  search, switcher/account menu, header menu, history, dialogs) and when the input method reports
  `Ime::Disabled` (interactive keyboard dismissal / Hide Keyboard), so a later tap re-opens the keyboard
  by re-creating the caret target.
- **Caret reveal when the keyboard opens.** Rune's own `follow_caret` only targets focused fields, not
  an app-drawn `ime_cursor` caret, so `render::view` records the keyboard inset (`App::kb_inset`) and,
  when it grows (or a tap/typing asks for it, `App::kb_reveal`), `App::caret_poll` (the iOS-only
  `AppSpec::poll` hook) calls `Tx::scroll_into_view("caret")` once the inset has landed.
- **Touch editing menu** (`edit_menu.rs`): long-pressing a word on the page selects it (or keeps a
  selection the press lands inside) and opens Rune's in-window menu with Cut, Copy, Paste, Select
  All, Undo and Redo. Paste asks UIKit's responder chain to perform `paste:` (through the app-side
  host bridge) so iOS authorizes the clipboard read without the "Allow Paste" alert; the root view
  also has `El::on_paste_content` so Cmd-V on a hardware keyboard uses the same responder-paste path.
- **Touch lists act on release, not finger-down** (`sidebar.rs`, `switcher.rs`, `filesearch.rs`,
  `history.rs`, `dialogs.rs`, `popup.rs`): rows and buttons use `El::on_press`, so a pan that
  scrolls a list or a long-press that opens a row menu never opens/toggles the row underneath.
  Rows are taller on iOS (`ROW_H` 36 pt, switcher/popup rows 40–42 pt) and row ⋯ / × buttons are
  visible without hover. The account/switcher menus drop `editing` so the keyboard closes and
  never types into the note behind them.
- **Insert images from the system pickers** (header ⋯ on iOS: "Insert Photo…", "Insert Image…";
  `uploads::pick_photos_dialog` / `pick_images_dialog`): Photos uses `PHPickerViewController` via
  `Tx::pick_photos`, Files uses the document picker filtered to `image/*`; picked photos and files
  go in at the caret as local `images/` files or remote uploads.
- **Find on touch**: the header ⋯ menu has "Find in Note…" on iOS (`App::open_find`). Dialogs now
  scroll their body when the software keyboard leaves less vertical room. Local delete on iOS
  removes the note/folder directly (there is no system Trash inside the app sandbox) after the
  confirmation dialog; macOS still moves it to `~/.Trash`.
- **Folder bookmarks** (`workspaces.rs` `bookmarks`; Swift helpers in `HostController.swift` via
  `ios_host.rs`): a folder picked from Files gets a security-scoped bookmark stored in
  `workspaces.json` (hex) and resolved on launch before any path check, so an iCloud/Files folder
  stays usable after the app is killed. The default `~/Documents/Grimoire` folder needs none (it is
  inside the sandbox and visible in Files).
- **Background saves**: `App::on_visibility(false)` flushes the open note and workspace cache, so
  a quick app switch/termination does not lose the 1 s autosave window.
- **Sign-in on iPad**: `App::start_connect` presents the sign-in URL in an in-app
  `SFSafariViewController` (through the app-side host bridge), so Grim stays foregrounded and its
  loopback listener answers the browser's redirect without the user switching apps; the sheet
  dismisses itself when `connected` runs (or on Cancel). `Info.plist` has
  `NSLocalNetworkUsageDescription` for self-hosted servers on the LAN.
- **Local file links**: a link to a non-note file inside a local workspace (PDF, image, text…)
  opens in Quick Look (through the app-side host bridge) instead of failing to open a file URL;
  external `http`/`https`/`mailto` links still go to Safari via `Tx::open_url`.
- **Open in Place**: `Info.plist` declares Markdown documents (`net.daringfireball.markdown`,
  Alternate rank) alongside `LSSupportsOpeningDocumentsInPlace` and `UIFileSharingEnabled`. Files
  or other apps handing Grim a `.md` file forward its URL from `SceneDelegate`/`AppDelegate` into
  `App::on_open_url`; `App::open_incoming_url` opens the note's folder as the workspace and the
  note itself (holding the security-scoped URL active for the run). Workspace/note links arriving
  the same way open their remote workspace.
- **Battery / background**: the 2 s note-folder watcher and the caret blink skip work while
  `App::on_visibility` reports the app hidden; going to the background saves immediately
  (`on_visibility(false)` does `save_now` / `flush_disk`). iPad wording replaces "this Mac" with
  "this iPad", the local "Share with an agent" card (which copied a sandbox path) is hidden, and
  a failed folder picker shows an error instead of a typed-path prompt.
- **Touch on the page** (`render.rs` `"surface"`: `.touch_drag_axis(true)`, `input::surface_drag`):
  a finger that moves mostly up/down pans the page (Rune cancels the `on_drag` gesture at the slop);
  one that moves mostly sideways drags the surface and selects text. `surface_drag` holds a touch press
  (`App::touch_press`) until the gesture resolves, so scrolling never moves the caret or opens the
  keyboard, and a tap places the caret (or selects a word/line on double/triple tap) on lift. Mouse
  drags take the old path.
- **Keyboard dismissal**: the page scroll viewport uses `KeyboardDismissMode::Interactive`; dragging
  down over the keyboard's top edge pulls it away, and the caret flips back to non-editing via
  `Ime::Disabled`.
- **Fonts and text layout** are Rune's across platforms: `layout.rs` uses `rune::text::TextSystem`
  (`layout_rich_with`, `BrokenParagraph`, `range_boxes`); `sysfont.rs` still gets San Francisco and its
  italic from CoreText. The checks against CoreText run on macOS only (`cargo test`), where the voice
  dependency `str0m` → `apple-cryptokit-rs` currently needs its Swift `cryptokit` library built
  (`apple-cryptokit-rs` build script) for the test binary to link; the iOS library does not include voice.

## Host details (`ios/App`)

- `project.yml` (XcodeGen): `Grim` application target, bundle id `co.anoma.grimoire.ios`, deployment
  target iOS 15.0, links the local Swift package `../RuneView` (which embeds `RuneView.xcframework`),
  frameworks AVFoundation/AVFAudio/AudioToolbox/Network/CoreMedia/CoreVideo (Rune's media/network code
  references them even if unused), `UIApplicationSupportsIndirectInputEvents`,
  file sharing keys, iPad orientations including upside-down.
- `Assets.xcassets/AppIcon.appiconset` uses `native/packaging/AppIcon-1024.png`.
- The status bar and home indicator follow the Rust app's `SystemChrome` (platform defaults):
  `HostController` delegates `childForStatusBarHidden` etc. to `RuneViewController`, so content
  sits inside the safe area below the status/menu bar in every presentation.
