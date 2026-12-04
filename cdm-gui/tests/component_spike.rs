//! Step 0 API-contract tests for the GPUI Kit components the migration needs.
//!
//! These tests render real components in a headless window and drive them
//! through native pointer/keyboard events. They prove the 0.12 API surface and
//! the test-harness contract; the throwaway spike example was removed, but
//! these assertions stay as regression coverage for the component seams the UI
//! migration depends on.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, StyledExt as _, WindowExt as _,
    button::Button,
    dialog::DialogFooter,
    input::{Input, InputState},
    label::Label,
    menu::{DropdownMenu, PopupMenuItem},
    v_virtual_list,
};
use gpui_kit::test::{TestAppContextExt as _, TestEventExt as _, TestInput, TestWindowExt as _};
use gpui_kit::{
    AnyElement, AnyWindowHandle, AppContext as _, Bounds, Context, ElementInputHandler, Entity,
    IntoElement, MouseButton, ParentElement as _, Pixels, Render, SharedString, Styled as _,
    TestAppContext, TestSupportExt as _, Window, WindowBounds, WindowOptions, div, prelude::*, px,
    size,
};

const ROW_HEIGHT: Pixels = px(42.);

#[derive(Clone)]
struct RowData {
    id: u32,
    name: SharedString,
}

struct RowsView {
    items: Vec<RowData>,
    selected: Rc<Cell<Option<u32>>>,
}

impl RowsView {
    fn new(items: Vec<RowData>, selected: Rc<Cell<Option<u32>>>) -> Self {
        Self { items, selected }
    }
}

impl Render for RowsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let item_sizes = Rc::new(vec![size(px(0.), ROW_HEIGHT); self.items.len()]);
        v_virtual_list(
            cx.entity(),
            "spike-rows",
            item_sizes,
            |this, range, _, cx| {
                range
                    .filter_map(|ix| this.items.get(ix).cloned())
                    .map(|row| {
                        let selected = this.selected.get() == Some(row.id);
                        let id = row.id;
                        let selection = this.selected.clone();
                        div()
                            .id(format!("download-{id}"))
                            .test_support()
                            .h(ROW_HEIGHT)
                            .w_full()
                            .px_2()
                            .flex()
                            .items_center()
                            .when(selected, |this| this.bg(cx.theme().accent))
                            .child(Label::new(row.name))
                            .on_click(move |_, _, _| {
                                selection.set(Some(id));
                            })
                            .into_any_element()
                    })
                    .collect::<Vec<AnyElement>>()
            },
        )
        .flex_1()
        .min_h_0()
    }
}

struct Harness {
    input: Entity<InputState>,
    rows: Entity<RowsView>,
    menu_choice: Option<&'static str>,
    submitted: usize,
}

impl Harness {
    fn new(input: Entity<InputState>, rows: Entity<RowsView>) -> Self {
        Self {
            input,
            rows,
            menu_choice: None,
            submitted: 0,
        }
    }
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .v_flex()
            .gap_2()
            .p_2()
            .child(
                Input::new(&self.input)
                    .id("spike-input")
                    .small()
                    .w_64()
                    .cleanable(true),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("spike-submit")
                            .label("Submit")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submitted += 1;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("spike-open-dialog")
                            .label("Open dialog")
                            .on_click(cx.listener(|_, _, window, cx| {
                                window.open_dialog(cx, |dialog, _, _| {
                                    dialog
                                        .title("Add download")
                                        .child(Label::new("Dialog body"))
                                        .footer(DialogFooter::new().child(
                                            Button::new("spike-dialog-cancel").label("Cancel"),
                                        ))
                                });
                            })),
                    )
                    .child(
                        Button::new("spike-menu")
                            .label("Row actions")
                            .dropdown_menu({
                                let harness = cx.entity().downgrade();
                                move |menu, _, _| {
                                    let harness = harness.clone();
                                    menu.item(PopupMenuItem::new("Pause").on_click(
                                        move |_, _, cx| {
                                            harness
                                                .update(cx, |this, cx| {
                                                    this.menu_choice = Some("Pause");
                                                    cx.notify();
                                                })
                                                .ok();
                                        },
                                    ))
                                }
                            }),
                    ),
            )
            .child(div().flex_1().min_h_0().child(self.rows.clone()))
    }
}

fn open_harness(
    cx: &mut TestAppContext,
    selected: Rc<Cell<Option<u32>>>,
) -> (AnyWindowHandle, Entity<Harness>) {
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(760.), px(560.)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| {
                let rows = (1..=10_000)
                    .map(|id| RowData {
                        id,
                        name: SharedString::from(format!("archive-{id:03}.zip")),
                    })
                    .collect();
                let rows_view = cx.new(|_| RowsView::new(rows, selected));
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("Search")
                        .clean_on_escape()
                });
                cx.new(|_| Harness::new(input, rows_view))
            },
        )
        .expect("open test window")
    })
}

#[gpui_kit::test]
fn input_accepts_text_ime_focus_and_escape(cx: &mut TestAppContext) {
    let (handle, harness) = open_harness(cx, Rc::new(Cell::new(Some(1))));
    let input = cx.update(|cx| harness.read(cx).input.clone());

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("spike-input", cx);
        window.input("Ada 中文", cx);
        assert_eq!(window.find("spike-input").value(), Some("Ada 中文"));
        assert_eq!(window.find("spike-input").focused(), Some(true));
        assert!(window.find("spike-input").bounds().size.width > px(0.));

        // Tab reaches the next control; focus stays visible and testable.
        window.press("tab", cx);
        assert_eq!(window.find("spike-submit").focused(), Some(true));
        window.press("enter", cx);
        assert_eq!(harness.read(cx).submitted, 1);
        window.press("shift-tab", cx);
        assert_eq!(window.find("spike-input").focused(), Some(true));

        // Compose through the real EntityInputHandler, then commit.
        let bounds = window.find("spike-input").bounds();
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, input.clone()), window);
        ime.compose_text(None, "中", Some(0..1), cx);
        assert_eq!(input.read(cx).value(), "Ada 中文中");
        ime.commit_text("中", cx);
        assert_eq!(input.read(cx).value(), "Ada 中文中");
        assert_eq!(ime.marked_text_range(cx), None);
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        window.click("spike-input", cx);
        window.press("escape", cx);
        assert_eq!(window.find("spike-input").value(), Some(""));
        assert_eq!(input.read(cx).value(), "");
    })
    .unwrap();
}

#[gpui_kit::test]
async fn dialog_closes_on_escape_and_restores_focus(cx: &mut TestAppContext) {
    let (handle, _harness) = open_harness(cx, Rc::new(Cell::new(Some(1))));

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for _ in 0..6 {
            if window.find("spike-open-dialog").focused() == Some(true) {
                break;
            }
            window.press("tab", cx);
        }
        assert_eq!(window.find("spike-open-dialog").focused(), Some(true));
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("dialog").is_none()
    })
    .await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("spike-open-dialog").focused(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn popup_menu_opens_and_dispatches_item(cx: &mut TestAppContext) {
    let (handle, harness) = open_harness(cx, Rc::new(Cell::new(Some(1))));

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("spike-menu", cx);
        assert!(window.find("popup-menu").visible());
        let item = window.within("popup-menu").find_by_label("Pause");
        let at = item.bounds().center();
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
        assert_eq!(harness.read(cx).menu_choice, Some("Pause"));
    })
    .unwrap();

    cx.wait_for(handle, Duration::from_secs(2), |window, _| {
        window.try_find("popup-menu").is_none()
    })
    .await;
}

#[gpui_kit::test]
fn virtual_list_renders_visible_rows_and_click_selects(cx: &mut TestAppContext) {
    let selected = Rc::new(Cell::new(Some(1)));
    let (handle, _harness) = open_harness(cx, selected.clone());

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("download-1").is_some());
        assert!(window.try_find("download-400").is_none());

        assert!(window.try_find("download-9").is_some());
        assert!(window.try_find("download-50").is_none());
        assert!(window.try_find("download-5000").is_none());

        window.click("download-2", cx);
        assert_eq!(selected.get(), Some(2));
    })
    .unwrap();
}
