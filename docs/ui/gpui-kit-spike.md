# Step 0 — GPUI Kit component spike findings

Date: 2026-12-04. Crate: `gpui-kit 0.12.0` with `gpui-fast 0.1.20`,
`default-features = false`, features `["gpui-fast", "component", "assets", "x11"]`.
All signatures below were read from the resolved crate sources and compiled; none
are inferred from React/Shadcn examples.

The throwaway gallery lived in `cdm-gui/examples/component_spike.rs` and was
deleted. Its interaction assertions remain in `cdm-gui/tests/component_spike.rs`.
Paint evidence: `docs/ui/verification/gpui-kit-spike-x11.png` and
`gpui-kit-spike-wayland.png`.

## Verified backends

- Wayland: `DISPLAY` unset, `WAYLAND_DISPLAY=wayland-1`; `strace` shows a connect
  to `/run/user/1000/wayland-1`. The screenshot is from Hyprland.
- X11: `WAYLAND_DISPLAY` unset, `DISPLAY=:0` (XWayland); `strace` shows a connect
  to `/tmp/.X11-unix/X0`.
- The `x11` feature adds X11; the `gpui-fast-platform` dependency enables
  `wayland` unconditionally, so both backends are present in this build.
- Both surfaces rendered the same hierarchy: sidebar, search input, buttons,
  virtual rows with progress, status tags, storage progress, and status bar.

## Imports that compile

```rust
use gpui_kit::component::{
    ActiveTheme as _,        // cx.theme()
    StyledExt as _,          // v_flex, font_semibold, spacing helpers
    Sizable as _,            // .xsmall()/.small()/.large()
    Disableable as _,        // .disabled(bool)
    WindowExt as _,          // window.open_dialog / open_alert_dialog
    IconName,                // default component subset (106 icons)
    badge::Badge,
    button::{Button, ButtonVariant, ButtonVariants as _},
    dialog::{DialogFooter},
    input::{Input, InputState},
    label::Label,
    menu::{ContextMenuExt as _, DropdownMenu, PopupMenu, PopupMenuItem},
    progress::Progress,
    sidebar::{Sidebar, SidebarMenu, SidebarMenuItem},
    status_bar::StatusBar,
    tag::Tag,
    v_virtual_list,
};
use gpui_kit::{
    AnyElement, AppContext as _, Context, ElementInputHandler, Entity, IntoElement,
    ParentElement as _, Render, Styled as _, Window, WindowOptions,
    div, prelude::*, px, size,
};
use gpui_kit::test::{
    TestAppContextExt as _, TestEventExt as _, TestInput, TestWindowExt as _,
};
use gpui_kit::TestSupportExt as _;
```

`ActiveTheme` and `StyledExt` are re-exported by `gpui_kit::component`; importing
them from `gpui_kit::base` also compiles. Without them, `cx.theme()`,
`v_flex()`, and `font_semibold()` do not resolve.

## Component API notes

### Button

```rust
Button::new(("row-menu", row.id))
    .label("Pause")
    .icon(IconName::Pause)
    .accessibility_label("Pause download")
    .tooltip("Pause")
    .small()
    .on_click(cx.listener(|this, _, _, cx| { /* ... */ }));
```

- Variants are **trait** methods: `ButtonVariants::{primary, danger, ghost, link,
  text}`. `outline()` is inherent. Both traits must be in scope.
- Sizes and `disabled(bool)` come from `Sizable` / `Disableable`.
- `.dropdown_menu(|menu, window, cx| menu.item(...))` comes from
  `menu::DropdownMenu` and is implemented for `Button`.
- Stable tuple IDs work (`("row-menu", row.id)`).

### Input

```rust
let search = cx.new(|cx| {
    InputState::new(window, cx)
        .placeholder("Search downloads…")
        .clean_on_escape()
});
Input::new(&search).id("search").small().cleanable(true).w_64();
```

- `InputState` is re-exported from `gpui-base` through `gpui_kit::component::input`.
- `set_value(value, window, cx)` clears history and does **not** emit
  `InputEvent::Change`; iterate the entity for runtime text instead.
- The headless harness sees `value()`, `focused()`, `bounds()`, and can type CJK
  text and compose through the real `EntityInputHandler` (see Testing below).

### Sidebar

```rust
Sidebar::new("sidebar")
    .w_64()
    .header(...)
    .child(
        SidebarMenu::new()
            .child(
                SidebarMenuItem::new("All downloads")
                    .icon(IconName::Inbox)
                    .active(self.category == "All downloads")
                    .suffix(|_, _| Badge::new().count(500).into_any_element())
                    .on_click(cx.listener(|this, _, _, cx| this.select("All downloads", cx))),
            ),
    )
    .footer(...)
```

- `SidebarMenu` is a `SidebarItem`; `Sidebar<SidebarMenu>` infers from `.child`.
- `suffix` receives `(&mut Window, &mut App)` — no `Context<Self>`. Counts must be
  read from the model and re-rendered by the parent.
- `SidebarMenu` generates item IDs from the menu ID plus the item index; the inner
  row also uses the repeated ID `"sidebar-item"`. Tests must scope queries with
  `window.within(...)`; product code must not treat those as domain IDs.

### Virtual list

```rust
v_virtual_list(
    cx.entity(),
    "download-rows",
    Rc::new(vec![size(px(0.), ROW_HEIGHT); items.len()]),
    |this, range, _window, cx| {
        range.filter_map(|ix| this.items.get(ix).cloned())
             .map(|row| this.row(&row, cx).into_any_element())
             .collect()
    },
)
.flex_1()
.min_h_0()
```

- The renderer receives an **entity** (`Entity<V> where V: Render`), not a bare
  closure. The row list must therefore be its own view entity (or use `List`).
- It allocates a new `VirtualListScrollHandle` and requires a fresh
  `Rc<Vec<Size<Pixels>>>` per call. That is fine for a static spike, but it does
  **not** retain scroll position, selection, or keyboard navigation across
  rebuilds.
- The harness proof: 10,000 rows rendered only the first visible window
  (`download-1..9` present, `download-50` and `download-5000` absent) and a row
  click updated domain selection.
- Decision for Step 5: use `List`/`ListState` + `ListDelegate` (retains
  `VirtualListScrollHandle`, selection, search, keyboard movement) unless a thin
  wrapper stores a `VirtualListScrollHandle` and passes it via
  `VirtualList::track_scroll`. Do not ship the per-render-handle pattern.

### Dialog and AlertDialog

```rust
window.open_dialog(cx, |dialog, _, _| {
    dialog
        .title("Add download")
        .child(...)
        .footer(DialogFooter::new().child(Button::new("cancel").label("Cancel")))
});

window.open_alert_dialog(cx, |alert, _, _| {
    alert
        .icon(IconName::TriangleAlert)
        .title("Delete \"archive.zip\"?")
        .description("The file is removed from disk. This cannot be undone.")
        .ok_text("Delete")
        .ok_variant(ButtonVariant::Danger)
        .show_cancel(true)
});
```

- `open_dialog` initially focuses the dialog shell and restores the previously
  focused handle on dismissal. A pointer click alone did **not** focus the trigger
  in the headless harness (`focused() == Some(false)`); keyboard activation did,
  and Escape then restored focus to the trigger. Step 6 must explicitly retain and
  restore the invoking `FocusHandle`.
- A plain `Dialog` never renders footer buttons from `button_props`; supply
  `DialogFooter`. `AlertDialog` renders its default footer, but the
  `WindowExt` doc example's `.warning()` method does not exist in 0.12. Use
  `.icon(IconName::TriangleAlert)` plus `.ok_variant(ButtonVariant::Danger)`.
- The dialog entrance animation means tests should `run_until_parked()` or
  `wait_for` before asserting disappearance.

### PopupMenu

```rust
Button::new("row-menu")
    .label("Row actions")
    .dropdown_menu(move |menu, _, _| {
        menu.item(PopupMenuItem::new("Open").on_click(...))
            .item(PopupMenuItem::new("Copy URL").disabled(true))
            .separator()
            .item(PopupMenuItem::new("Remove").danger())
    });
```

- `PopupMenuItem::on_click` takes `Fn(&ClickEvent, &mut Window, &mut App)`;
  there is no `Context<PopupMenu>` in the item callback. Use a
  `WeakEntity<Owner>` or a shared handle to forward the command.
- Action-backed items use `menu.menu(label, Box<dyn Action>)`; disabled and
  checked variants exist. Right-click menus use `ContextMenuExt::context_menu`.
- The menu registers the ID `"popup-menu"`; items expose their label to the
  accessibility tree and can be clicked in tests through pointer coordinates.

### Progress, Badge, Tag, StatusBar, Label

```rust
Progress::new(("row-progress", row.id)).xsmall().value(0.0..=100.0);
Badge::new().count(n);                    // corner count/dot/icon overlay
Tag::success().child("Downloading");      // text status chip
StatusBar::new().left(...).right(...);    // three-region window footer
Label::new("12.4 MB of 48.0 MB").text_xs().text_color(cx.theme().muted_foreground);
```

- `Badge` is **not** a text chip: it paints a corner count, dot, or icon, defaults
  to `cx.theme().red`, and hides count `0`. The plan's “neutral count badge” must
  be a `Tag::secondary` (text) or a Badge with an explicit neutral color. A thin
  `StatusTag`/`CountTag` wrapper is worth owning in the app.
- `Tag` is the text status chip with semantic variants
  (`secondary`/`success`/`danger`/`warning`/`info`) and `.outline()`.
- `Progress` takes an `ElementId` and a value in `0..=100` (not `0..=1`).
- `StatusBar` is a single row with dense padding; it is a good fit for the
  connection/active-count/version footer.
- `Label` is the text primitive. `.text_xs()` comes from GPUI's `Styled`;
  `Label::new(...).font_semibold()` needs `StyledExt` from `gpui_kit::component`.

### Icons and assets

- `gpui_kit::component::IconName` is the **default component subset** (106 icons,
  the old source-compatible enum). It has no `Download` variant.
- `gpui_kit::assets::IconName` is the full 1,830-icon Lucide catalog and
  implements `IconNamed`, so it converts into `Icon` / `ButtonIcon`
  (`.icon(gpui_kit::assets::IconName::Download)`).
- `gpui_kit::assets::Assets` embeds only the default subset. Using a full-catalog
  icon with `Assets` draws nothing. Either use the default names
  (`ArrowDown` instead of `Download`) or register `AllAssets` / a custom
  `icon_assets!` bundle in `ui::run()`.

## Headless test harness

The retained tests use a real headless window and native input dispatch:

```rust
#[gpui_kit::test]
async fn flow(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (handle, view) = cx.update(|cx| {
        gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| View::new(window, cx)))
            .expect("open")
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("button", cx);
        window.input("中文", cx);
        assert_eq!(window.find("input").value(), Some("中文"));
        assert_eq!(window.find("input").focused(), Some(true));
    }).unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("dialog").is_none()
    }).await;
}
```

- Plain `div().id(...)` targets need `.test_support()`; components such as
  `Button`, `Input`, `Dialog`, menu rows, and Sidebar rows register themselves.
- `find` / `try_find` / `find_all` use stable IDs; labels are accessibility
  names, not rendered pixels. Scoped queries use `window.within("popup-menu")`.
- `focused()` is reliable only when the control advertises a focus action.
  Mouse clicks on `Button` do not necessarily focus it in the harness.
- IME composition is testable through the control's real handler:
  `TestInput::new(ElementInputHandler::new(bounds, input_entity), window)` then
  `compose_text(None, "中", Some(0..1), cx)` / `commit_text("中", cx)`. The
  composition appended at the caret and commit replaced the preedit, leaving
  `"Ada 中文中"` in the test.
- `run_until_parked()` is needed for dialog/menu mount and dismissal work;
  `wait_for` advances test time for the 250 ms dialog transition.
- `cargo test` with `test-support` still needs the platform build dependencies;
  it runs headless and uses no X11/Wayland connection.

## Wrappers/decisions the migration should own

1. `StatusTag` / `CountTag`: map domain status to `Tag` variants and keep counts
   neutral; do not use `Badge` for status text.
2. `DownloadListView`: entity-owned rows for `v_virtual_list`, or better a
   `ListState` delegate, so scroll, selection, and keyboard navigation survive
   rebuilds.
3. `Command` policy shared by toolbar, row menu, and keybindings; `PopupMenu`
   items forward through a weak entity because their callback has no
   `Context<PopupMenu>`.
4. Explicit focus restoration for pointer-opened dialogs; keep the invoking
   `FocusHandle` in dialog state.
5. Icon bundle decision: default 106 icons vs `AllAssets` / `icon_assets!` before
   replacing the current hand-drawn extension markers.
