//! The window's own title bar. Where the app takes the place of the system's
//! decorations (Linux), one bar is both title bar and toolbar: it ends in the
//! window's buttons, its empty parts move the window, and thin zones along the
//! window's edges resize it. Everywhere else, and when the preference asks for
//! the system's title bar, none of this is drawn.
use eframe::egui;

/// The platforms whose window is made without system decorations.
pub(crate) const SUPPORTED: bool = cfg!(target_os = "linux");
pub(crate) const HEIGHT: f32 = 40.0;
/// A quiet icon button in the bar.
pub(crate) const ITEM: egui::Vec2 = egui::vec2(30.0, 24.0);
/// The connection bar is a pill in the title bar, a little lower than the bar.
pub(crate) const PILL_HEIGHT: f32 = 28.0;
const WINDOW_BUTTON: egui::Vec2 = egui::vec2(38.0, 28.0);
/// Three buttons and the space between the last one and the window's edge.
const WINDOW_BUTTONS_WIDTH: f32 = 3.0 * WINDOW_BUTTON.x + 5.0;
/// Between the bar's last item and the window buttons.
const WINDOW_BUTTONS_GAP: f32 = 16.0;
const RESIZE_EDGE: f32 = 5.0;
/// How far along an edge a corner reaches.
const RESIZE_CORNER: f32 = 14.0;
const CLOSE_HOVER: egui::Color32 = egui::Color32::from_rgb(212, 56, 50);

#[derive(Clone, Copy, Default)]
struct Mode {
    own: bool,
    offered: bool,
}

fn key(viewport: egui::ViewportId, name: &str) -> egui::Id {
    egui::Id::new((viewport, "title-bar", name))
}

fn mode(ctx: &egui::Context) -> Mode {
    let mode = key(ctx.viewport_id(), "mode");
    ctx.data(|data| data.get_temp(mode)).unwrap_or_default()
}

/// Whether the app draws this window's title bar itself. Every layout that
/// differs between the two asks here, and only the window's host answers: a
/// workspace drawn on its own keeps the toolbar row under a system title bar.
pub(crate) fn own(ctx: &egui::Context) -> bool {
    mode(ctx).own
}

/// Whether "Use the system title bar" has anything to switch in this window.
fn offered(ctx: &egui::Context) -> bool {
    mode(ctx).offered
}

/// Said by the window's host at the start of every frame.
pub(crate) fn set(ctx: &egui::Context, own: bool, offered: bool) {
    let viewport = ctx.viewport_id();
    ctx.data_mut(|data| {
        data.insert_temp(key(viewport, "mode"), Mode { own, offered });
        data.remove::<egui::Rect>(key(viewport, "rect"));
    });
}

/// The way back to the system's title bar, for the Settings menus. True when
/// the choice was changed.
pub(crate) fn system_item(ui: &mut egui::Ui, system: &mut bool) -> bool {
    if !offered(ui.ctx()) {
        return false;
    }
    // A menu button like the ones it stands among, in their colour and from
    // their left edge, with the tick at the row's end: a leading column for the
    // tick would set this one label in from the others.
    let label = "Use the system title bar";
    let padding = ui.spacing().button_padding;
    let text = ui
        .painter()
        .layout_no_wrap(
            label.to_owned(),
            egui::TextStyle::Button.resolve(ui.style()),
            egui::Color32::PLACEHOLDER,
        )
        .size()
        .x;
    let row = egui::vec2(text + 2.0 * padding.x + 22.0, 0.0);
    let response = ui.add(egui::Button::new(label).min_size(row));
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *system, label)
    });
    if *system {
        let color = ui
            .visuals()
            .override_text_color
            .unwrap_or_else(|| ui.style().interact(&response).text_color());
        crate::icons::paint(
            ui.painter(),
            egui::pos2(
                response.rect.right() - padding.x - 7.0,
                response.rect.center().y,
            ),
            "check",
            14.0,
            color,
        );
    }
    let clicked = response.clicked();
    if clicked {
        *system = !*system;
        ui.close();
    }
    clicked
}

/// Where this frame's bar is, window buttons included.
pub(crate) fn bar_rect(ctx: &egui::Context) -> Option<egui::Rect> {
    let rect = key(ctx.viewport_id(), "rect");
    ctx.data(|data| data.get_temp(rect))
}

/// The window buttons' areas at the end of a bar: minimize, maximize, close.
pub(crate) fn window_buttons_at(bar: egui::Rect) -> [egui::Rect; 3] {
    let left = bar.right() - WINDOW_BUTTONS_WIDTH;
    std::array::from_fn(|index| {
        egui::Rect::from_min_size(
            egui::pos2(
                left + index as f32 * WINDOW_BUTTON.x,
                bar.center().y - WINDOW_BUTTON.y / 2.0,
            ),
            WINDOW_BUTTON,
        )
    })
}

/// The bar's close button was clicked. The host answers it as it answers the
/// system's own close request, so its prompts are the same. It is not sent as a
/// viewport command: the host counts those to tell a connection asking for its
/// window to close from the user closing the app.
pub(crate) fn take_close_request(ctx: &egui::Context) -> bool {
    let close = key(ctx.viewport_id(), "close");
    ctx.data_mut(|data| data.remove_temp::<bool>(close))
        .unwrap_or(false)
}

/// The window system takes the pointer while it moves or resizes the window,
/// and the button's release never reaches the app. Without one the drag would
/// seem to go on, and nothing else would answer the pointer until the next
/// click. Call from the host's raw input hook.
pub(crate) fn release_pointer(ctx: &egui::Context, raw_input: &mut egui::RawInput) {
    let handed_over = key(raw_input.viewport_id, "handed-over");
    if let Some(pos) = ctx.data_mut(|data| data.remove_temp::<egui::Pos2>(handed_over)) {
        // Before what the frame brings: where the pointer comes back is news.
        let release = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: raw_input.modifiers,
        };
        raw_input.events.insert(0, release);
    }
}

fn hand_over(ctx: &egui::Context, pos: egui::Pos2) {
    let handed_over = key(ctx.viewport_id(), "handed-over");
    ctx.data_mut(|data| data.insert_temp(handed_over, pos));
    ctx.request_repaint();
}

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.viewport().maximized.unwrap_or(false))
}

/// What the bar's contents are laid out in, and where they stand.
pub(crate) struct Bar {
    full: egui::Rect,
    rect: egui::Rect,
    taken: [egui::Rangef; 6],
    count: usize,
}

impl Bar {
    /// The whole bar, window buttons included: what its centre is the centre of.
    pub(crate) fn full(&self) -> egui::Rect {
        self.full
    }

    /// Where items may stand: the bar without the window buttons.
    pub(crate) fn rect(&self) -> egui::Rect {
        self.rect
    }

    /// An item stands here. A press on it is its own and never moves the window.
    pub(crate) fn take(&mut self, rect: egui::Rect) {
        let range = rect.x_range();
        if let Some(slot) = self.taken.get_mut(self.count) {
            *slot = range;
            self.count += 1;
        } else if let Some(last) = self.taken.last_mut() {
            // More items than were planned for: none of them may start a drag.
            *last = egui::Rangef::new(last.min.min(range.min), last.max.max(range.max));
        }
    }

    /// Lay items out in a row in `rect`, which is then theirs.
    pub(crate) fn items<R>(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> R {
        self.take(rect);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                add(ui)
            },
        )
        .inner
    }

    /// Quiet text at the bar's centre, cut where it would not fit.
    pub(crate) fn caption(&self, ui: &egui::Ui, text: &str) {
        let color = ui.visuals().weak_text_color();
        let mut job = egui::text::LayoutJob::simple_singleline(
            text.to_owned(),
            egui::FontId::proportional(13.0),
            color,
        );
        job.wrap.max_width = (self.rect.width() - 16.0).max(1.0);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let left = (self.full.center().x - galley.size().x / 2.0)
            .min(self.rect.right() - 8.0 - galley.size().x)
            .max(self.rect.left() + 8.0);
        ui.painter().galley(
            egui::pos2(left, self.full.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
    }

    fn holds(&self, pos: egui::Pos2) -> bool {
        self.taken[..self.count]
            .iter()
            .any(|range| range.contains(pos.x))
    }
}

/// The bar's panel, and what its drag surface and window buttons are known by.
fn bar_id(ctx: &egui::Context) -> egui::Id {
    egui::Id::new((ctx.viewport_id(), "title-bar"))
}

/// A dialog that keeps the app to itself is up. Everything under it is out of
/// reach, so the bar's drag and its window buttons answer from above it, in
/// `window_frame`: the window is still the user's to move, minimize and close.
fn behind_dialog(ctx: &egui::Context) -> bool {
    ctx.memory(|memory| memory.top_modal_layer().is_some())
}

/// The bar: a top panel as high as a title bar, ending in the window buttons.
/// Draw it after the strip of open connections and before any other panel.
pub(crate) fn show(ctx: &egui::Context, contents: impl FnOnce(&mut egui::Ui, &mut Bar)) {
    let id = bar_id(ctx);
    egui::TopBottomPanel::top(id)
        .exact_height(HEIGHT)
        .frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(0))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let rect = key(ctx.viewport_id(), "rect");
            ctx.data_mut(|data| data.insert_temp(rect, full));
            let buttons = full.right() - WINDOW_BUTTONS_WIDTH;
            let mut bar = Bar {
                full,
                rect: full.with_max_x(buttons - WINDOW_BUTTONS_GAP),
                taken: [egui::Rangef::NOTHING; 6],
                count: 0,
            };
            let behind_dialog = behind_dialog(ctx);
            // Under the items, which are drawn after it and take their own presses.
            let surface = (!behind_dialog).then(|| drag_surface(ui, full.with_max_x(buttons), id));
            ui.scope_builder(egui::UiBuilder::new().max_rect(bar.rect), |ui| {
                contents(ui, &mut bar)
            });
            if let Some(surface) = surface {
                move_window(ctx, &surface, |pos| bar.holds(pos));
                window_buttons(ui, full, id);
            }
        });
}

/// A bar with a caption and the window buttons and nothing else, for a screen
/// that has no toolbar of its own to merge into it.
pub(crate) fn plain(ctx: &egui::Context, caption: &str) {
    show(ctx, |ui, bar| bar.caption(ui, caption));
}

fn drag_surface(ui: &egui::Ui, rect: egui::Rect, id: egui::Id) -> egui::Response {
    // Not focusable: the Tab key has nothing to do on an empty stretch of bar.
    ui.interact(
        rect,
        id.with("drag"),
        egui::Sense::CLICK | egui::Sense::DRAG,
    )
}

/// A drag on an empty part of the bar moves the window, and a double-click
/// maximizes or restores it. A press that began on an item is the item's, also
/// once the pointer has left it.
fn move_window(ctx: &egui::Context, surface: &egui::Response, taken: impl Fn(egui::Pos2) -> bool) {
    let pos = ctx.input(|input| {
        input
            .pointer
            .press_origin()
            .or(input.pointer.interact_pos())
    });
    let Some(pos) = pos.filter(|pos| !taken(*pos)) else {
        return;
    };
    if surface.double_clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized(ctx)));
    } else if surface.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        hand_over(ctx, pos);
    }
}

fn window_buttons(ui: &egui::Ui, bar: egui::Rect, id: egui::Id) {
    let ctx = ui.ctx();
    let maximized = maximized(ctx);
    let buttons = [
        ("minus", "Minimize"),
        if maximized {
            ("copy", "Restore")
        } else {
            ("square", "Maximize")
        },
        ("x", "Close"),
    ];
    for (index, (area, (icon, label))) in
        window_buttons_at(bar).into_iter().zip(buttons).enumerate()
    {
        // As the system's own: reached with the pointer, not with the Tab key.
        let response = ui.interact(area, id.with(("window-button", index)), egui::Sense::CLICK);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let close = index == 2;
        let hot = response.hovered();
        let visuals = ui.style().interact(&response);
        if hot {
            ui.painter().rect_filled(
                area,
                8.0,
                if close {
                    CLOSE_HOVER
                } else {
                    visuals.weak_bg_fill
                },
            );
        }
        crate::icons::paint(
            ui.painter(),
            area.center(),
            icon,
            16.0,
            if close && hot {
                egui::Color32::WHITE
            } else {
                visuals.fg_stroke.color
            },
        );
        if response.on_hover_text(label).clicked() {
            match index {
                0 => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                1 => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized)),
                _ => {
                    let close = key(ctx.viewport_id(), "close");
                    ctx.data_mut(|data| data.insert_temp(close, true));
                    ctx.request_repaint();
                }
            }
        }
    }
}

/// The resize zones of a window: each edge between its corners, and each
/// corner as the two short stretches of edge that meet in it, so that a corner
/// takes nothing from what is drawn inside it.
fn resize_zones(
    window: egui::Rect,
) -> [(
    egui::Rect,
    egui::viewport::ResizeDirection,
    egui::CursorIcon,
); 12] {
    use egui::CursorIcon as Cursor;
    use egui::viewport::ResizeDirection as To;
    let (edge, corner) = (RESIZE_EDGE, RESIZE_CORNER);
    let (min, max) = (window.min, window.max);
    let zone = |x: [f32; 2], y: [f32; 2]| {
        egui::Rect::from_min_max(egui::pos2(x[0], y[0]), egui::pos2(x[1], y[1]))
    };
    let (left, right) = ([min.x, min.x + edge], [max.x - edge, max.x]);
    let (top, bottom) = ([min.y, min.y + edge], [max.y - edge, max.y]);
    let (west, east) = ([min.x, min.x + corner], [max.x - corner, max.x]);
    let (north, south) = ([min.y, min.y + corner], [max.y - corner, max.y]);
    let across = [min.x + corner, max.x - corner];
    let down = [min.y + corner, max.y - corner];
    [
        (zone(across, top), To::North, Cursor::ResizeNorth),
        (zone(across, bottom), To::South, Cursor::ResizeSouth),
        (zone(left, down), To::West, Cursor::ResizeWest),
        (zone(right, down), To::East, Cursor::ResizeEast),
        (zone(west, top), To::NorthWest, Cursor::ResizeNorthWest),
        (zone(left, north), To::NorthWest, Cursor::ResizeNorthWest),
        (zone(east, top), To::NorthEast, Cursor::ResizeNorthEast),
        (zone(right, north), To::NorthEast, Cursor::ResizeNorthEast),
        (zone(west, bottom), To::SouthWest, Cursor::ResizeSouthWest),
        (zone(left, south), To::SouthWest, Cursor::ResizeSouthWest),
        (zone(east, bottom), To::SouthEast, Cursor::ResizeSouthEast),
        (zone(right, south), To::SouthEast, Cursor::ResizeSouthEast),
    ]
}

/// What the system's frame did for the window, drawn over everything else:
/// the resize zones and a hairline around the window, neither while it is
/// maximized or fullscreen. While a dialog keeps the app to itself the bar's
/// window buttons and its drag answer from here, above the dialog, under the
/// names they have in the bar: a press that meets the dialog opening or
/// closing is not lost. Call once a frame, after everything else is drawn.
pub(crate) fn window_frame(ctx: &egui::Context) {
    if !own(ctx) {
        return;
    }
    let framed = ctx.input(|input| {
        let viewport = input.viewport();
        !viewport.maximized.unwrap_or(false) && !viewport.fullscreen.unwrap_or(false)
    });
    let bar = bar_rect(ctx).filter(|_| behind_dialog(ctx));
    if !framed && bar.is_none() {
        return;
    }
    let id = egui::Id::new((ctx.viewport_id(), "window-frame"));
    let window = ctx.content_rect();
    let ui = egui::Ui::new(
        ctx.clone(),
        id,
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::new(egui::Order::Tooltip, id))
            .max_rect(window),
    );
    if let Some(bar) = bar {
        let buttons = bar.right() - WINDOW_BUTTONS_WIDTH;
        let surface = drag_surface(&ui, bar.with_max_x(buttons), bar_id(ctx));
        move_window(ctx, &surface, |_| false);
        window_buttons(&ui, bar, bar_id(ctx));
    }
    if !framed {
        return;
    }
    for (index, (zone, direction, cursor)) in resize_zones(window).into_iter().enumerate() {
        let response = ui
            .interact(
                zone,
                id.with(("resize", index)),
                egui::Sense::CLICK | egui::Sense::DRAG,
            )
            .on_hover_cursor(cursor);
        // Once the pointer has moved with the button held, as the bar's own
        // drag starts: by then a click on a window in the background has brought
        // it forward. A window that is not the focused one is left alone, since
        // an X11 window manager may never give the pointer back from it.
        let focused = ctx.input(|input| input.viewport().focused != Some(false));
        let started = focused && response.drag_started_by(egui::PointerButton::Primary);
        if let Some(pos) = response.interact_pointer_pos().filter(|_| started) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
            hand_over(ctx, pos);
        }
    }
    // The window has no frame or shadow of the system's to set it off from
    // another dark window behind it.
    ui.painter().rect_stroke(
        window,
        0.0,
        egui::Stroke::new(1.0_f32, ctx.style().visuals.window_stroke.color),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: egui::Vec2 = egui::vec2(1280.0, 820.0);
    /// Where the test's one item stands in the bar.
    const ITEM_LEFT: f32 = 200.0;

    struct Window {
        maximized: bool,
        fullscreen: bool,
        focused: bool,
        /// A dialog that keeps the app to itself is up.
        modal: bool,
        system: bool,
    }

    impl Default for Window {
        fn default() -> Self {
            Self {
                maximized: false,
                fullscreen: false,
                focused: true,
                modal: false,
                system: false,
            }
        }
    }

    struct Harness {
        ctx: egui::Context,
        time: f64,
        window: Window,
        item_clicks: usize,
        close_requests: usize,
    }

    struct Frame {
        commands: Vec<egui::ViewportCommand>,
        cursor: egui::CursorIcon,
        shapes: Vec<egui::epaint::ClippedShape>,
    }

    impl Harness {
        fn new() -> Self {
            let mut harness = Self {
                ctx: egui::Context::default(),
                time: 0.0,
                window: Window::default(),
                item_clicks: 0,
                close_requests: 0,
            };
            // Icons load and the modal's layer is known after the first frames.
            harness.frame(vec![]);
            harness.frame(vec![]);
            harness
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Frame {
            self.time += 0.05;
            let viewport = egui::ViewportInfo {
                focused: Some(self.window.focused),
                maximized: Some(self.window.maximized),
                fullscreen: Some(self.window.fullscreen),
                ..Default::default()
            };
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
                viewports: std::iter::once((egui::ViewportId::ROOT, viewport)).collect(),
                time: Some(self.time),
                events,
                focused: true,
                ..Default::default()
            };
            release_pointer(&self.ctx, &mut raw);
            let (window, item_clicks) = (&self.window, &mut self.item_clicks);
            let close_requests = &mut self.close_requests;
            let output = self.ctx.run(raw, |ctx| {
                set(ctx, !window.system, true);
                if own(ctx) {
                    show(ctx, |ui, bar| {
                        bar.caption(ui, "Rustable");
                        let place = egui::Rect::from_min_size(
                            egui::pos2(ITEM_LEFT, bar.rect().center().y - ITEM.y / 2.0),
                            ITEM,
                        );
                        bar.items(ui, place, |ui| {
                            if crate::icons::button(ui, "sliders-horizontal", ITEM, false).clicked()
                            {
                                *item_clicks += 1;
                            }
                        });
                    });
                }
                egui::CentralPanel::default().show(ctx, |_| {});
                if window.modal {
                    egui::Modal::new(egui::Id::new("test-dialog")).show(ctx, |ui| {
                        ui.label("Discard changes?");
                    });
                }
                window_frame(ctx);
                if take_close_request(ctx) {
                    *close_requests += 1;
                }
            });
            Frame {
                commands: output.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .clone(),
                cursor: output.platform_output.cursor_icon,
                shapes: output.shapes,
            }
        }

        fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }
        }

        /// Press and release at a point; every command the frames sent.
        fn click(&mut self, pos: egui::Pos2) -> Vec<egui::ViewportCommand> {
            let mut commands = self.frame(vec![egui::Event::PointerMoved(pos)]).commands;
            commands.extend(self.frame(vec![Self::button(pos, true)]).commands);
            commands.extend(self.frame(vec![Self::button(pos, false)]).commands);
            commands.extend(self.frame(vec![]).commands);
            commands
        }

        /// Press at a point and move the pointer away with the button held.
        fn drag(&mut self, from: egui::Pos2) -> Vec<egui::ViewportCommand> {
            let mut commands = self.frame(vec![egui::Event::PointerMoved(from)]).commands;
            commands.extend(self.frame(vec![Self::button(from, true)]).commands);
            commands.extend(self.drag_on(from));
            commands
        }

        /// Move the pointer away from where the button went down, still held.
        fn drag_on(&mut self, from: egui::Pos2) -> Vec<egui::ViewportCommand> {
            let mut commands = Vec::new();
            for step in 1..=3 {
                let pos = from + egui::vec2(12.0 * step as f32, 4.0);
                commands.extend(self.frame(vec![egui::Event::PointerMoved(pos)]).commands);
            }
            commands
        }
    }

    fn bar() -> egui::Rect {
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(SIZE.x, HEIGHT))
    }

    /// An empty part of the bar, well clear of the item and the caption.
    fn empty() -> egui::Pos2 {
        egui::pos2(420.0, HEIGHT / 2.0)
    }

    fn outlines(frame: &Frame) -> usize {
        fn count(shape: &egui::Shape) -> usize {
            match shape {
                egui::Shape::Rect(rect)
                    if rect.rect.size() == SIZE
                        && rect.stroke.width > 0.0
                        && rect.fill.a() == 0 =>
                {
                    1
                }
                egui::Shape::Vec(shapes) => shapes.iter().map(count).sum(),
                _ => 0,
            }
        }
        frame.shapes.iter().map(|shape| count(&shape.shape)).sum()
    }

    #[test]
    fn the_bar_is_as_high_as_a_title_bar_and_ends_in_the_window_buttons() {
        let mut harness = Harness::new();
        harness.frame(vec![]);
        assert_eq!(bar_rect(&harness.ctx), Some(bar()));
        let buttons = window_buttons_at(bar());
        // Minimize, maximize, close, in that order, up to the window's edge.
        assert!(buttons[0].right() <= buttons[1].left() && buttons[1].right() <= buttons[2].left());
        assert!(
            (SIZE.x - buttons[2].right() - 5.0).abs() < 0.1,
            "{buttons:?}"
        );
        for button in buttons {
            assert!(bar().contains_rect(button), "{button:?}");
        }
    }

    #[test]
    fn each_window_button_sends_its_command() {
        let mut harness = Harness::new();
        let [minimize, maximize, close] = window_buttons_at(bar());
        assert_eq!(
            harness.click(minimize.center()),
            [egui::ViewportCommand::Minimized(true)]
        );
        assert_eq!(
            harness.click(maximize.center()),
            [egui::ViewportCommand::Maximized(true)]
        );
        // Maximized, the same button restores.
        harness.window.maximized = true;
        assert_eq!(
            harness.click(maximize.center()),
            [egui::ViewportCommand::Maximized(false)]
        );
        // Close is the host's to answer: it is a request, not a command sent
        // behind the host's back.
        assert_eq!(harness.close_requests, 0);
        assert_eq!(harness.click(close.center()), []);
        assert_eq!(harness.close_requests, 1);
    }

    #[test]
    fn a_drag_on_an_empty_part_moves_the_window_and_a_press_on_an_item_does_not() {
        let mut harness = Harness::new();
        assert_eq!(
            harness.drag(empty()),
            [egui::ViewportCommand::StartDrag],
            "one drag, started once"
        );
        // The window system has the pointer now and keeps the release to itself.
        // The next frame is given one, so the bar answers the pointer again.
        harness.frame(vec![]);
        let item = egui::pos2(ITEM_LEFT + ITEM.x / 2.0, HEIGHT / 2.0);
        assert_eq!(harness.click(item), []);
        assert_eq!(harness.item_clicks, 1, "the item is clicked after the drag");
        // A press that begins on an item stays the item's when the pointer
        // leaves it with the button held.
        assert_eq!(harness.drag(item), []);
        harness.frame(vec![Harness::button(item, false)]);
        // A press alone, without a move, is not a drag.
        assert_eq!(harness.click(empty()), []);
    }

    #[test]
    fn a_double_click_on_an_empty_part_maximizes_or_restores() {
        let mut harness = Harness::new();
        let double_click = |harness: &mut Harness, pos| {
            let mut commands = harness.frame(vec![egui::Event::PointerMoved(pos)]).commands;
            for pressed in [true, false, true, false] {
                commands.extend(harness.frame(vec![Harness::button(pos, pressed)]).commands);
            }
            commands
        };
        assert_eq!(
            double_click(&mut harness, empty()),
            [egui::ViewportCommand::Maximized(true)]
        );
        harness.window.maximized = true;
        harness.time += 2.0;
        assert_eq!(
            double_click(&mut harness, empty()),
            [egui::ViewportCommand::Maximized(false)]
        );
        // On an item the clicks are the item's.
        harness.time += 2.0;
        let item = egui::pos2(ITEM_LEFT + ITEM.x / 2.0, HEIGHT / 2.0);
        assert_eq!(double_click(&mut harness, item), []);
        assert_eq!(harness.item_clicks, 2);
    }

    #[test]
    fn edges_and_corners_resize_the_window_in_their_direction() {
        use egui::CursorIcon as Cursor;
        use egui::viewport::ResizeDirection as To;
        let (w, h) = (SIZE.x, SIZE.y);
        let cases = [
            (egui::pos2(w / 2.0, 2.0), To::North, Cursor::ResizeNorth),
            (egui::pos2(w / 2.0, h - 2.0), To::South, Cursor::ResizeSouth),
            (egui::pos2(2.0, h / 2.0), To::West, Cursor::ResizeWest),
            (egui::pos2(w - 2.0, h / 2.0), To::East, Cursor::ResizeEast),
            (egui::pos2(8.0, 2.0), To::NorthWest, Cursor::ResizeNorthWest),
            (egui::pos2(2.0, 8.0), To::NorthWest, Cursor::ResizeNorthWest),
            (
                egui::pos2(w - 8.0, 2.0),
                To::NorthEast,
                Cursor::ResizeNorthEast,
            ),
            (
                egui::pos2(w - 2.0, 8.0),
                To::NorthEast,
                Cursor::ResizeNorthEast,
            ),
            (
                egui::pos2(8.0, h - 2.0),
                To::SouthWest,
                Cursor::ResizeSouthWest,
            ),
            (
                egui::pos2(2.0, h - 8.0),
                To::SouthWest,
                Cursor::ResizeSouthWest,
            ),
            (
                egui::pos2(w - 8.0, h - 2.0),
                To::SouthEast,
                Cursor::ResizeSouthEast,
            ),
            (
                egui::pos2(w - 2.0, h - 8.0),
                To::SouthEast,
                Cursor::ResizeSouthEast,
            ),
        ];
        for (pos, direction, cursor) in cases {
            let mut harness = Harness::new();
            harness.frame(vec![egui::Event::PointerMoved(pos)]);
            let hover = harness.frame(vec![]);
            assert_eq!(hover.cursor, cursor, "{pos:?}");
            // A press there is not yet a resize; a drag is, once.
            let press = harness.frame(vec![Harness::button(pos, true)]);
            assert_eq!(press.commands, [], "{pos:?}");
            assert_eq!(
                harness.drag_on(pos),
                [egui::ViewportCommand::BeginResize(direction)],
                "{pos:?}"
            );
            // The window system keeps the release; the app is given one.
            let after = harness.frame(vec![egui::Event::PointerMoved(egui::pos2(600.0, 400.0))]);
            assert_eq!(after.commands, [], "{pos:?}");
            let after = harness.frame(vec![]);
            assert_eq!(after.cursor, Cursor::Default, "{pos:?}");
            assert_eq!(harness.close_requests, 0, "{pos:?}");

            // Maximized or fullscreen there is nothing to resize.
            for fullscreen in [false, true] {
                let mut harness = Harness::new();
                harness.window.maximized = !fullscreen;
                harness.window.fullscreen = fullscreen;
                harness.frame(vec![egui::Event::PointerMoved(pos)]);
                let hover = harness.frame(vec![]);
                assert!(
                    !matches!(
                        hover.cursor,
                        Cursor::ResizeNorth
                            | Cursor::ResizeSouth
                            | Cursor::ResizeWest
                            | Cursor::ResizeEast
                            | Cursor::ResizeNorthWest
                            | Cursor::ResizeNorthEast
                            | Cursor::ResizeSouthWest
                            | Cursor::ResizeSouthEast
                    ),
                    "{pos:?}"
                );
                let sent = harness.drag(pos);
                assert!(
                    !sent
                        .iter()
                        .any(|command| matches!(command, egui::ViewportCommand::BeginResize(_))),
                    "{pos:?}: {sent:?}"
                );
            }
        }
    }

    #[test]
    fn a_corner_zone_takes_nothing_from_the_close_button() {
        let mut harness = Harness::new();
        let close = window_buttons_at(bar())[2];
        for zone in resize_zones(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)) {
            assert!(!zone.0.intersect(close).is_positive(), "{zone:?}");
        }
        // Its outermost point is still the button's.
        let corner = close.right_top() + egui::vec2(-0.5, 0.5);
        assert_eq!(harness.click(corner), []);
        assert_eq!(harness.close_requests, 1);
        // Maximized, a press in the window's very corner still resizes nothing.
        harness.window.maximized = true;
        assert_eq!(harness.click(egui::pos2(SIZE.x - 1.0, 1.0)), []);
    }

    #[test]
    fn the_window_is_outlined_unless_it_is_maximized_or_fullscreen() {
        let mut harness = Harness::new();
        assert_eq!(outlines(&harness.frame(vec![])), 1);
        harness.window.maximized = true;
        assert_eq!(outlines(&harness.frame(vec![])), 0);
        harness.window = Window {
            fullscreen: true,
            ..Default::default()
        };
        assert_eq!(outlines(&harness.frame(vec![])), 0);
    }

    #[test]
    fn a_dialog_that_holds_the_app_leaves_the_window_to_the_user() {
        let mut harness = Harness::new();
        harness.window.modal = true;
        harness.frame(vec![]);
        harness.frame(vec![]);
        // The bar's item is behind the dialog, as everything in the app is.
        let item = egui::pos2(ITEM_LEFT + ITEM.x / 2.0, HEIGHT / 2.0);
        assert_eq!(harness.click(item), []);
        assert_eq!(harness.item_clicks, 0);
        // The window can still be minimized, maximized, closed, moved and resized.
        let [minimize, maximize, close] = window_buttons_at(bar());
        assert_eq!(
            harness.click(minimize.center()),
            [egui::ViewportCommand::Minimized(true)]
        );
        assert_eq!(
            harness.click(maximize.center()),
            [egui::ViewportCommand::Maximized(true)]
        );
        assert_eq!(harness.click(close.center()), []);
        assert_eq!(harness.close_requests, 1);
        assert_eq!(harness.drag(empty()), [egui::ViewportCommand::StartDrag]);
        harness.frame(vec![]);
        let edge = egui::pos2(SIZE.x - 2.0, SIZE.y / 2.0);
        assert_eq!(
            harness.drag(edge),
            [egui::ViewportCommand::BeginResize(
                egui::viewport::ResizeDirection::East
            )]
        );
    }

    #[test]
    fn a_window_in_the_background_is_not_resized_by_the_press_that_brings_it_forward() {
        let mut harness = Harness::new();
        harness.window.focused = false;
        harness.frame(vec![]);
        let edge = egui::pos2(SIZE.x - 2.0, SIZE.y / 2.0);
        assert_eq!(harness.drag(edge), []);
        harness.frame(vec![Harness::button(edge, false)]);
        // Forward again, the same drag resizes.
        harness.window.focused = true;
        harness.frame(vec![]);
        assert_eq!(
            harness.drag(edge),
            [egui::ViewportCommand::BeginResize(
                egui::viewport::ResizeDirection::East
            )]
        );
    }

    #[test]
    fn the_maximize_button_shows_the_restore_glyph_while_the_window_is_maximized() {
        let mut harness = Harness::new();
        let maximize = window_buttons_at(bar())[1].center();
        // The icon drawn at the button, by the name of its artwork.
        let drawn = |harness: &mut Harness| {
            let frame = harness.frame(vec![]);
            ["square", "copy"].map(|name| {
                let Ok(egui::load::TexturePoll::Ready { texture }) = harness.ctx.try_load_texture(
                    &format!("bytes://lucide/{name}.svg"),
                    egui::TextureOptions::LINEAR,
                    egui::load::SizeHint::Width(16),
                ) else {
                    return false;
                };
                frame.shapes.iter().any(|clipped| {
                    matches!(&clipped.shape, egui::Shape::Mesh(mesh)
                        if mesh.texture_id == texture.id
                            && mesh.calc_bounds().center().distance(maximize) < 0.6)
                })
            })
        };
        assert_eq!(drawn(&mut harness), [true, false]);
        harness.window.maximized = true;
        assert_eq!(drawn(&mut harness), [false, true]);
        harness.window.maximized = false;
        assert_eq!(drawn(&mut harness), [true, false]);
    }

    #[test]
    fn with_the_system_title_bar_nothing_of_the_window_frame_is_drawn() {
        let mut harness = Harness::new();
        harness.window.system = true;
        harness.frame(vec![]);
        let frame = harness.frame(vec![]);
        assert_eq!(bar_rect(&harness.ctx), None);
        assert_eq!(outlines(&frame), 0);
        let edge = egui::pos2(SIZE.x - 2.0, SIZE.y / 2.0);
        harness.frame(vec![egui::Event::PointerMoved(edge)]);
        assert_eq!(harness.frame(vec![]).cursor, egui::CursorIcon::Default);
        assert_eq!(harness.click(edge), []);
        assert_eq!(harness.drag(empty()), []);
    }

    #[test]
    fn the_way_back_is_offered_only_where_the_app_can_draw_the_bar() {
        let ctx = egui::Context::default();
        let mut system = false;
        let texts = |offered: bool, system: &mut bool| {
            let output = ctx.run(Default::default(), |ctx| {
                set(ctx, offered, offered);
                egui::CentralPanel::default().show(ctx, |ui| {
                    system_item(ui, system);
                });
            });
            fn find(shape: &egui::Shape, found: &mut bool) {
                match shape {
                    egui::Shape::Text(text) => {
                        *found |= text.galley.text() == "Use the system title bar";
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| find(shape, found)),
                    _ => {}
                }
            }
            let mut found = false;
            for shape in &output.shapes {
                find(&shape.shape, &mut found);
            }
            found
        };
        assert!(texts(true, &mut system));
        assert!(!texts(false, &mut system));
    }

    #[test]
    fn the_way_back_is_drawn_as_the_menu_items_around_it_with_a_tick_at_its_end() {
        let ctx = egui::Context::default();
        // A plain menu item over it, in a column as wide as a menu.
        let column = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(236.0, 200.0));
        let draw = |system: &mut bool| {
            let input = egui::RawInput {
                screen_rect: Some(column),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                set(ctx, true, true);
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                        let _ = ui.button("Settings…");
                        system_item(ui, system);
                    });
                });
            });
            // Each text with where it starts and the colour it is drawn in, and
            // the tick's place if one is drawn.
            let mut texts = Vec::new();
            let mut tick = None;
            let check = ctx.try_load_texture(
                "bytes://lucide/check.svg",
                egui::TextureOptions::LINEAR,
                egui::load::SizeHint::Width(14),
            );
            for clipped in &output.shapes {
                match &clipped.shape {
                    egui::Shape::Text(text) => {
                        let format = &text.galley.job.sections[0].format;
                        let color = if format.color == egui::Color32::PLACEHOLDER {
                            text.fallback_color
                        } else {
                            format.color
                        };
                        let end = text.pos.x + text.galley.size().x;
                        texts.push((text.galley.text().to_owned(), text.pos, color, end));
                    }
                    egui::Shape::Mesh(mesh) => {
                        if let Ok(egui::load::TexturePoll::Ready { texture }) = &check
                            && mesh.texture_id == texture.id
                        {
                            tick = Some((mesh.calc_bounds(), mesh.vertices[0].color));
                        }
                    }
                    _ => {}
                }
            }
            let find = |label: &str| {
                let found = texts.iter().find(|(text, ..)| text == label);
                found
                    .unwrap_or_else(|| panic!("{label}: {texts:?}"))
                    .clone()
            };
            (find("Settings…"), find("Use the system title bar"), tick)
        };
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            ctx.set_theme(theme);
            // As the app does: its themes set the text colour of every menu.
            ctx.style_mut(|style| {
                style.visuals.override_text_color = Some(egui::Color32::from_rgb(47, 59, 77));
            });
            let mut system = false;
            draw(&mut system);
            let ((_, plain, plain_color, _), (_, item, item_color, end), tick) = draw(&mut system);
            assert_eq!(item.x, plain.x, "{theme:?}: the same left edge");
            assert_eq!(item_color, plain_color, "{theme:?}: the same colour");
            assert_eq!(tick, None, "{theme:?}");
            // Chosen: the same row, and the tick after the label in its colour.
            system = true;
            draw(&mut system);
            let (_, (_, ticked, ticked_color, _), tick) = draw(&mut system);
            assert_eq!((ticked, ticked_color), (item, item_color), "{theme:?}");
            let (tick, tick_color) = tick.expect("the tick");
            assert_eq!(tick_color, item_color, "{theme:?}");
            assert!((tick.width() - 14.0).abs() < 0.1, "{tick:?}");
            assert!(
                tick.left() >= end && tick.right() <= 228.0 && tick.left() > 190.0,
                "{tick:?} {end}"
            );
        }
    }
}
