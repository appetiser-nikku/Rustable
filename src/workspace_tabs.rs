//! The workspace tab strip: its order, pinned tabs, the tab menu, the scroll arrows and
//! the all-tabs list, and carrying a tab along the strip to another place.
//! "Pinned" here is about tabs. Pinned query results are `result_pins`, a different feature.
//!
//! Tables and SQL editors share one order: each tab has a place (`strip_place`), a tab
//! opened gets the next one, and the strip is the pinned tabs and then the rest, each
//! by place. Everything that goes by the order of the tabs reads it from `strip_tabs`.
//!
//! The strip is drawn every frame and can hold hundreds of tabs, so a frame does only
//! what the tabs in view need: one pass over the tab lists into a buffer kept between
//! frames, then widgets, titles and text layout for the visible tabs alone.
use super::*;

/// One tab of the strip, by id: closing a tab moves the positions of the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum StripTab {
    Table(u64),
    Query(u64),
}

#[derive(Clone, Copy)]
enum StripAction {
    Activate,
    Keep,
    TogglePin,
    Close,
    CloseOthers,
    CloseRight,
    CloseAll,
}

/// A strip tab and where it lives: its position in `table_tabs` or in `tabs`.
#[derive(Clone, Copy)]
struct StripSlot {
    tab: StripTab,
    index: usize,
}

/// A pinned tab is as wide as its title; measured when the title changes, not every frame.
struct PinnedWidth {
    tab: StripTab,
    title: String,
    /// The dot for unsaved changes takes room before the title.
    unsaved: bool,
    width: f32,
}

/// Where the table tabs drawn lately are among the objects. A tab's icon says whether
/// it is a table or a view, and that is looked up when the tab comes into view or the
/// objects are listed anew, not on every frame.
#[derive(Default)]
struct TabObjects {
    /// The list they were found in: where it is kept and how long it is.
    list: (usize, usize),
    /// A table tab's id, and its object's place in the list when it is in the list.
    found: Vec<(u64, Option<usize>)>,
}

/// More table tabs than a strip shows at once: past this the tabs in view are looked up
/// again, so the tabs scrolled through do not add up.
const TAB_OBJECTS_KEPT: usize = 64;

/// The strip's order for one frame, in buffers kept between frames so that listing
/// the tabs allocates nothing once the buffers have grown.
#[derive(Default)]
pub(super) struct StripOrder {
    slots: Vec<StripSlot>,
    /// How many of `slots`, from the start, are pinned.
    pinned: usize,
    pinned_widths: Vec<PinnedWidth>,
    /// What the pinned widths were measured with: display scale and font.
    measured_with: Option<(f32, egui::FontFamily)>,
    /// Scratch for the title being drawn.
    title: String,
    /// The place of the preview that the table being opened replaces: its tab takes
    /// that place and not the strip's right end.
    pub(super) preview_place: Option<u64>,
    tab_objects: TabObjects,
    /// Where the tab showing is in `slots`: looked up again only once it is not there.
    showing_at: Option<usize>,
    /// How far the tab showing reached out of view on the last frame; nothing when it was
    /// in full view. `None` once the strip has been scrolled away from it by hand.
    showing_out: Option<f32>,
    /// The tab that took the strip's last click, unless a close control took it.
    clicked: Option<StripTab>,
    /// Where a click on a scroll arrow is taking the strip.
    scroll_to: Option<ArrowGlide>,
    /// The tab the pointer is carrying along the strip.
    drag: Option<TabDrag>,
}

/// What decides where the tab showing stands in the strip. While none of it changes,
/// the strip is left where it was scrolled to.
#[derive(Clone, Copy, PartialEq)]
struct StripLayout {
    showing: (bool, u64),
    showing_pinned: bool,
    tabs: usize,
    pinned: usize,
    fixed: usize,
    scrolling_width: f32,
    unpinned_from: f32,
    tab_width: f32,
}

/// What a tab's menu needs to know about the strip; no pass over the tabs.
#[derive(Clone, Copy)]
struct StripMenu {
    pinned: bool,
    idle: bool,
    others: bool,
    right: bool,
    any: bool,
}

/// A tab carried along the strip by the pointer, to stand somewhere else among the
/// tabs of its kind: the pinned ones, or the others.
struct TabDrag {
    tab: StripTab,
    /// From the tab's left edge to the pointer where it was pressed.
    grab: f32,
    /// Where its left edge is among the tabs of its kind; none before the first frame
    /// on which it is carried.
    at: Option<f32>,
    /// How many of the other tabs of its kind stand before the gap it would land in.
    gap: usize,
    /// The window had lost the pointer on the last frame: let go then, the tab goes
    /// back where it stood.
    lost: bool,
}

/// How near an end of the strip's scrolling part a carried tab's pointer takes the
/// strip along, and how fast, in points a second.
const WORKSPACE_TAB_DRAG_EDGE: f32 = 24.0;
const WORKSPACE_TAB_DRAG_SCROLL: f32 = 600.0;

/// Where a carried tab would land among the other tabs of its kind: how many of them
/// stand before it. `at` is its left edge and `middles` the middles of the others as
/// they stand closed up without it. A tab moves aside once the carried tab covers
/// more than half of it, and stays aside until that is undone by more than the gap
/// between two tabs, so a tab at the brink does not jump back and forth.
fn workspace_tab_gap(
    before: usize,
    at: f32,
    spacing: f32,
    middles: impl Iterator<Item = f32>,
) -> usize {
    let (mut least, mut most) = (0, 0);
    for middle in middles {
        least += usize::from(at > middle + spacing);
        most += usize::from(at >= middle);
    }
    before.clamp(least, most.max(least))
}

/// `workspace_tab_gap` among `others` tabs of one width, with no pass over them.
fn workspace_tab_gap_among_equals(
    before: usize,
    at: f32,
    width: f32,
    spacing: f32,
    others: usize,
) -> usize {
    let step = width + spacing;
    let count = |tabs: f32| tabs.clamp(0.0, others as f32) as usize;
    let least = count(((at - width / 2.0 - spacing) / step).ceil());
    let most = count(((at - width / 2.0) / step).floor() + 1.0);
    before.clamp(least, most.max(least))
}

/// A click on a scroll arrow glides the strip's scrolling part from one offset to
/// another. The strip moves it itself: a click more while it glides is a tab more.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ArrowGlide {
    from: f32,
    to: f32,
    /// When the click came, in the time of the input.
    since: f64,
}

/// How long the strip takes to move a tab along after a click on a scroll arrow.
const WORKSPACE_TAB_ARROW_GLIDE: f64 = 0.15;

const WORKSPACE_TAB_HEIGHT: f32 = 28.0;
/// The two scroll arrows are as large as the new-tab control after them.
const WORKSPACE_TAB_ARROW_SIZE: f32 = 24.0;

fn workspace_tab_count_width(count: usize) -> f32 {
    // Eight points for each digit of the count.
    36.0 + 8.0 * (count.max(1).ilog10() + 1) as f32
}

/// Pinned tabs stay at the left end of the strip while the tabs after them scroll, as
/// far as the strip has room to spare: the scrolling part keeps half the strip, and never
/// less than two tabs of the narrowest width. Given the pinned tabs' widths in strip
/// order, returns how many of them stay there, counted from the first, and the width
/// they take with the spacing after each. One that does not fit scrolls, and so does
/// every tab after it.
fn workspace_tab_fixed_pins(
    widths: impl Iterator<Item = f32>,
    strip_width: f32,
    spacing: f32,
) -> (usize, f32) {
    let room = workspace_tab_pin_room(strip_width, spacing);
    let (mut fixed, mut taken) = (0, 0.0);
    for width in widths {
        if taken + width + spacing > room {
            break;
        }
        fixed += 1;
        taken += width + spacing;
    }
    (fixed, taken)
}

/// The room the pinned tabs that stay at the left end have in a strip of this width.
fn workspace_tab_pin_room(strip_width: f32, spacing: f32) -> f32 {
    let scrolling = (strip_width / 2.0).max(2.0 * WORKSPACE_TAB_MIN_WIDTH + spacing);
    // The divider after the pinned tabs comes out of the same room.
    strip_width - scrolling - (1.0 + spacing)
}

/// Thin line between the pinned tabs and the rest, down the middle of `line`. It is the
/// rule `controls::segments` draws between its segments: quiet, and seen on the strip's
/// own fill in every theme, where the frame stroke of the themes is all but that fill.
fn workspace_tab_divider(ui: &egui::Ui, line: egui::Rect) {
    ui.painter().vline(
        line.center().x,
        line.shrink2(egui::vec2(0.0, 6.0)).y_range(),
        Stroke::new(1.0_f32, ui.visuals().weak_text_color().gamma_multiply(0.7)),
    );
}

/// Thin line between two neighbouring tabs that have no fill, in the gap between them:
/// the divider's rule, and shorter than the divider.
fn workspace_tab_hairline(ui: &egui::Ui, gap: egui::Rangef, tab: egui::Rect) {
    ui.painter().vline(
        gap.center() - 0.5,
        tab.shrink2(egui::vec2(0.0, 8.0)).y_range(),
        Stroke::new(1.0_f32, ui.visuals().weak_text_color().gamma_multiply(0.7)),
    );
}

/// Opens the list of every tab; the strip itself only shows the ones that fit.
/// Drawn only while the strip scrolls: tabs that are all in view need no list.
/// It recedes as a tab that is not on screen does.
fn workspace_tab_count_button(ui: &mut egui::Ui, count: usize) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(workspace_tab_count_width(count), WORKSPACE_TAB_HEIGHT),
        egui::Sense::click(),
    );
    paint_workspace_strip_tab_fill(ui, rect, false, response.hovered());
    paint_workspace_tab_title(
        ui,
        rect,
        &count.to_string(),
        false,
        false,
        (10.0, 24.0),
        Some(rect.center().x - 7.0),
    );
    crate::icons::paint(
        ui.painter(),
        egui::pos2(rect.right() - 15.0, rect.center().y),
        "chevron-down",
        12.0,
        ui.visuals().weak_text_color(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            format!("All tabs ({count})"),
        )
    });
    response.on_hover_text("All tabs")
}

/// One row of the all-tabs list: the strip's pin, unsaved and preview marks on one
/// line, with the full title on hover when it is cut short. `pin_column` is `None`
/// while nothing is pinned, so the list keeps no empty column.
fn workspace_tab_list_row(
    ui: &mut egui::Ui,
    height: f32,
    title: &str,
    selected: bool,
    pin_column: Option<bool>,
    preview: bool,
    unsaved: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            if unsaved {
                format!("{title}, not saved")
            } else {
                title.to_owned()
            },
        )
    });
    let visuals = ui.style().interact_selectable(&response, selected);
    if selected || response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
    }
    let mut left = rect.left() + 8.0;
    if let Some(pinned) = pin_column {
        if pinned {
            crate::icons::paint(
                ui.painter(),
                egui::pos2(left + 6.0, rect.center().y),
                "pin",
                12.0,
                visuals.text_color(),
            );
        }
        left += 18.0;
    }
    if unsaved {
        left += WORKSPACE_TAB_UNSAVED_DOT_RADIUS;
        paint_workspace_tab_unsaved(ui, egui::pos2(left, rect.center().y));
        left += WORKSPACE_TAB_UNSAVED_SPACE;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        title.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        visuals.text_color(),
    );
    for section in &mut job.sections {
        section.format.italics = preview;
    }
    job.wrap.max_width = (rect.right() - 8.0 - left).max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let elided = galley.elided;
    ui.painter().galley(
        egui::pos2(left, rect.center().y - galley.size().y / 2.0),
        galley,
        visuals.text_color(),
    );
    if elided {
        response.on_hover_text(title)
    } else {
        response
    }
}

/// The tab's right-click menu. An item that cannot act says why on hover.
fn workspace_tab_menu(ui: &mut egui::Ui, menu: StripMenu) -> Option<StripAction> {
    // Nothing closes while a request is running; the close buttons are hidden then too.
    let reason = |otherwise: &'static str| {
        if menu.idle {
            otherwise
        } else {
            "Wait for the running request to finish"
        }
    };
    let mut action = None;
    // A fixed width: the Close row's shortcut is pushed to the right edge of whatever
    // width is on offer, and a menu offers most of the window.
    ui.set_width(200.0);
    if ui
        .button(if menu.pinned { "Unpin tab" } else { "Pin tab" })
        .clicked()
    {
        action = Some(StripAction::TogglePin);
    }
    if ui
        .add_enabled(
            menu.idle,
            crate::icons::shortcut_menu_item("Close", false, "W"),
        )
        .on_disabled_hover_text(reason(""))
        .clicked()
    {
        action = Some(StripAction::Close);
    }
    if ui
        .add_enabled(menu.idle && menu.others, egui::Button::new("Close others"))
        .on_disabled_hover_text(reason("No other tab can be closed; pinned tabs stay open"))
        .clicked()
    {
        action = Some(StripAction::CloseOthers);
    }
    if ui
        .add_enabled(
            menu.idle && menu.right,
            egui::Button::new("Close tabs to the right"),
        )
        .on_disabled_hover_text(reason("No tab to the right can be closed"))
        .clicked()
    {
        action = Some(StripAction::CloseRight);
    }
    ui.separator();
    if ui
        .add_enabled(menu.idle && menu.any, egui::Button::new("Close all"))
        .on_disabled_hover_text(reason("Only pinned tabs are open; unpin a tab to close it"))
        .clicked()
    {
        action = Some(StripAction::CloseAll);
    }
    if action.is_some() {
        ui.close();
    }
    action
}

/// A key for one workspace's strip, unlike any other workspace's in this run.
pub(super) fn next_strip_key() -> u64 {
    static NEXT_KEY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT_KEY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A tab's place in the strip. Tables and SQL editors share one order: pinned tabs
/// first, and in each group the tab with the lower place stands further left. A tab
/// opened gets the next place, so it stands at the right end. The count is one for the
/// whole run: no place is given twice.
pub(super) fn next_strip_place() -> u64 {
    static NEXT_PLACE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT_PLACE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A tab keeps one widget id wherever it is drawn. Only the tabs in view are drawn, so
/// an id taken from the drawing order would pass from tab to tab as the strip scrolls.
fn workspace_tab_id(ctx: &egui::Context, key: u64, tab: StripTab) -> egui::Id {
    egui::Id::new((ctx.viewport_id(), key, "workspace-tab", tab))
}

impl Rustable {
    /// Strip order: pinned tabs first; in each group tables and SQL editors by their
    /// place in the strip. The tables are kept in that order and so are the editors, so
    /// this is one pass that takes the next of either list. Returns how many are pinned.
    fn fill_strip_slots(&self, slots: &mut Vec<StripSlot>) -> usize {
        slots.clear();
        let mut pinned_count = 0;
        for pinned in [true, false] {
            let mut tables = self
                .table_tabs
                .iter()
                .enumerate()
                .filter(|(_, table)| table.tab_pinned == pinned)
                .peekable();
            let mut editors = self
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, tab)| tab.open && tab.tab_pinned == pinned)
                .peekable();
            let (start, mut last, mut in_order) = (slots.len(), 0, true);
            loop {
                let table_next = match (tables.peek(), editors.peek()) {
                    (Some((_, table)), Some((_, editor))) => table.strip_place < editor.strip_place,
                    (Some(_), None) => true,
                    (None, Some(_)) => false,
                    (None, None) => break,
                };
                let (slot, place) = if table_next {
                    let (index, table) = tables.next().unwrap();
                    let tab = StripTab::Table(table.id);
                    (StripSlot { tab, index }, table.strip_place)
                } else {
                    let (index, editor) = editors.next().unwrap();
                    let tab = StripTab::Query(editor.id);
                    (StripSlot { tab, index }, editor.strip_place)
                };
                in_order &= place >= last;
                last = place;
                slots.push(slot);
            }
            // Editors keep the order they were opened in, which numbers the untitled
            // ones. Once one has been carried past another in the strip they are no
            // longer in the strip's order, and the places decide.
            if !in_order {
                slots[start..].sort_unstable_by_key(|slot| self.strip_slot_place(*slot));
            }
            if pinned {
                pinned_count = slots.len();
            }
        }
        pinned_count
    }

    fn strip_slot_place(&self, slot: StripSlot) -> u64 {
        match slot.tab {
            StripTab::Table(_) => self.table_tabs[slot.index].strip_place,
            StripTab::Query(_) => self.tabs[slot.index].strip_place,
        }
    }

    /// Carry the tab at `from` in the strip to `to`, among tabs of its kind. It trades
    /// places with each tab it passes, so the tabs outside that stretch, pinned ones
    /// among them, stand where they stood.
    fn move_strip_tab(&mut self, slots: &[StripSlot], from: usize, to: usize) {
        let mut at = from;
        while at != to {
            let next = if to > at { at + 1 } else { at - 1 };
            let (carried, passed) = (
                self.strip_slot_place(slots[from]),
                self.strip_slot_place(slots[next]),
            );
            for (slot, place) in [(slots[from], passed), (slots[next], carried)] {
                match slot.tab {
                    StripTab::Table(_) => self.table_tabs[slot.index].strip_place = place,
                    StripTab::Query(_) => self.tabs[slot.index].strip_place = place,
                }
            }
            at = next;
        }
        // The tables are kept in the strip's order. `slots` no longer says where they
        // are from here on.
        self.table_tabs.sort_by_key(|table| table.strip_place);
    }

    /// The place of the table tab being made: the place of the preview it replaces,
    /// and the strip's right end for any other.
    pub(super) fn new_table_strip_place(&mut self) -> u64 {
        self.tab_strip_order
            .preview_place
            .take()
            .unwrap_or_else(next_strip_place)
    }

    /// The tab's title, written over `title`. Returns whether the tab is drawn with
    /// the dot for what is not saved: a table's changes, a SQL editor's text.
    fn write_strip_title(&self, slot: StripSlot, title: &mut String) -> bool {
        use std::fmt::Write as _;
        title.clear();
        match slot.tab {
            StripTab::Table(_) => {
                let tab = &self.table_tabs[slot.index];
                title.push_str(&tab.title);
                self.table_tab_unsaved(tab)
            }
            StripTab::Query(_) => {
                let tab = &self.tabs[slot.index];
                match &tab.source_name {
                    Some(name) => title.push_str(name),
                    None => {
                        let _ = write!(title, "SQL Query {}", slot.index + 1);
                    }
                }
                tab.dirty
            }
        }
    }

    /// The icon for what the tab is: the sidebar's for a table and for a view, and
    /// the one saved queries have for a SQL editor.
    fn strip_tab_icon(&self, slot: StripSlot, objects: &mut TabObjects) -> &'static str {
        let StripTab::Table(id) = slot.tab else {
            return "file-code";
        };
        let table = &self.table_tabs[slot.index].browse.table;
        let list = (self.objects.as_ptr() as usize, self.objects.len());
        if objects.list != list {
            objects.list = list;
            objects.found.clear();
        }
        let named = |at: usize| {
            self.objects
                .get(at)
                .is_some_and(|object| object.name == *table)
        };
        let known = objects.found.iter().position(|(tab, _)| *tab == id);
        let object = match known.map(|known| objects.found[known].1) {
            Some(object) if object.is_none_or(named) => object,
            _ => {
                let object = self.objects.iter().position(|object| object.name == *table);
                match known {
                    Some(known) => objects.found[known].1 = object,
                    None => {
                        if objects.found.len() >= TAB_OBJECTS_KEPT {
                            objects.found.clear();
                        }
                        objects.found.push((id, object));
                    }
                }
                object
            }
        };
        if object.is_some_and(|at| self.objects[at].kind.contains("view")) {
            "eye"
        } else {
            "sheet"
        }
    }

    /// A table that the next table opened would replace.
    fn strip_slot_preview(&self, slot: StripSlot) -> bool {
        matches!(slot.tab, StripTab::Table(_)) && !self.table_tabs[slot.index].kept
    }

    /// Bring the pinned widths in line with this frame's pinned tabs. A title is
    /// measured again only when it, the font or the display scale changed.
    fn measure_pinned_tabs(&self, ui: &egui::Ui, order: &mut StripOrder) {
        let measured_with = (
            ui.ctx().pixels_per_point(),
            egui::TextStyle::Button.resolve(ui.style()).family,
        );
        if order.measured_with.as_ref() != Some(&measured_with) {
            order.pinned_widths.clear();
            order.measured_with = Some(measured_with);
        }
        order.pinned_widths.truncate(order.pinned);
        for position in 0..order.pinned {
            let slot = order.slots[position];
            let unsaved = self.write_strip_title(slot, &mut order.title);
            match order.pinned_widths.get_mut(position) {
                Some(measured)
                    if measured.tab == slot.tab
                        && measured.unsaved == unsaved
                        && measured.title == order.title => {}
                Some(measured) => {
                    measured.tab = slot.tab;
                    measured.title.clone_from(&order.title);
                    measured.unsaved = unsaved;
                    measured.width = workspace_tab_pinned_width(ui, &order.title, unsaved);
                }
                None => order.pinned_widths.push(PinnedWidth {
                    tab: slot.tab,
                    title: order.title.clone(),
                    unsaved,
                    width: workspace_tab_pinned_width(ui, &order.title, unsaved),
                }),
            }
        }
    }

    pub(super) fn strip_tabs(&self) -> Vec<StripTab> {
        let mut slots = Vec::with_capacity(self.table_tabs.len() + self.tabs.len());
        self.fill_strip_slots(&mut slots);
        slots.into_iter().map(|slot| slot.tab).collect()
    }

    /// The tab whose contents fill the workspace.
    pub(super) fn showing_strip_tab(&self) -> Option<StripTab> {
        if self.view == View::Query {
            self.tabs
                .get(self.tab)
                .filter(|tab| tab.open)
                .map(|tab| StripTab::Query(tab.id))
        } else {
            self.active_table_tab.map(StripTab::Table)
        }
    }

    pub(super) fn activate_strip_tab(&mut self, tab: StripTab) {
        match tab {
            StripTab::Table(id) => self.activate_table_tab_id(id),
            StripTab::Query(id) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    self.activate_query(index);
                }
            }
        }
    }

    fn strip_tab_pinned(&self, tab: StripTab) -> bool {
        match tab {
            StripTab::Table(id) => self
                .table_tabs
                .iter()
                .any(|table| table.id == id && table.tab_pinned),
            StripTab::Query(id) => self.tabs.iter().any(|tab| tab.id == id && tab.tab_pinned),
        }
    }

    fn set_strip_tab_pinned(&mut self, tab: StripTab, pinned: bool) {
        match tab {
            StripTab::Table(id) => {
                if let Some(table) = self.table_tabs.iter_mut().find(|table| table.id == id) {
                    table.tab_pinned = pinned;
                    // A pinned preview must not be replaced by the next table opened.
                    table.kept |= pinned;
                }
            }
            StripTab::Query(id) => {
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                    tab.tab_pinned = pinned;
                }
            }
        }
    }

    fn strip_tab_open(&self, tab: StripTab) -> bool {
        match tab {
            StripTab::Table(id) => self.table_tabs.iter().any(|table| table.id == id),
            StripTab::Query(id) => self.tabs.iter().any(|tab| tab.id == id && tab.open),
        }
    }

    /// Close one tab. When it is the tab on screen, its neighbour in the strip takes
    /// the screen: the tab after it, or the tab before it when it is the last.
    pub(super) fn close_strip_tab(&mut self, tab: StripTab) {
        let neighbour = (self.showing_strip_tab() == Some(tab))
            .then(|| {
                let strip = self.strip_tabs();
                let at = strip.iter().position(|other| *other == tab)?;
                strip
                    .get(at + 1)
                    .or_else(|| strip.get(at.checked_sub(1)?))
                    .copied()
            })
            .flatten();
        match tab {
            StripTab::Table(id) => {
                let next = match neighbour {
                    Some(StripTab::Table(next)) => Some(next),
                    _ => None,
                };
                self.close_table_tab_preferring(id, next);
            }
            StripTab::Query(id) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    self.close_tab(index);
                }
            }
        }
        let Some(neighbour) = neighbour else {
            return;
        };
        // It stays open when it asks about its changes first or a request is running.
        // Closing has put a tab on screen by its own rules: the neighbour takes over
        // from that one the way a click on its tab would.
        if self.strip_tab_open(tab) || self.showing_strip_tab() == Some(neighbour) {
            return;
        }
        // Changes staged in a SQL editor do not follow to a table tab, and closing a
        // tab does not ask about them: the editor that took the screen keeps it.
        if matches!(neighbour, StripTab::Table(_))
            && self.view == View::Query
            && self.navigation_needs_discard(None)
        {
            return;
        }
        self.activate_strip_tab(neighbour);
    }

    /// One of several tabs closed together: what takes the screen is decided once,
    /// after the last of them.
    fn close_strip_tab_among_others(&mut self, tab: StripTab) {
        match tab {
            StripTab::Table(id) => self.close_table_tab_id(id),
            StripTab::Query(id) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    self.close_tab(index);
                }
            }
        }
    }

    /// Close several tabs, each under the rules for closing one: a table with unsaved
    /// changes asks first and stays open meanwhile, and nothing closes while a request
    /// is running. `keep` is the tab the menu was opened on; it is shown if the tab on
    /// screen was among those closed.
    fn close_strip_tabs(&mut self, close: &[StripTab], keep: Option<StripTab>) {
        if self.pending.is_some() {
            return;
        }
        let showing = self.showing_strip_tab();
        let loaded = self.active_table_tab.map(StripTab::Table);
        // Closing the loaded table can request the rows of the table that takes its place,
        // and a request in flight blocks every later close. So it goes last.
        for tab in close.iter().copied().filter(|tab| Some(*tab) != loaded) {
            self.close_strip_tab_among_others(tab);
        }
        if let Some(StripTab::Table(id)) = loaded.filter(|tab| close.contains(tab)) {
            let successor = match keep {
                Some(StripTab::Table(id)) => Some(id),
                _ => None,
            };
            self.close_table_tab_preferring(id, successor);
        }
        if let Some(keep) = keep
            && showing.is_some_and(|tab| !self.strip_tabs().contains(&tab))
            && self.showing_strip_tab() != Some(keep)
        {
            self.activate_strip_tab(keep);
        }
    }

    fn apply_strip_action(&mut self, tab: StripTab, action: StripAction) {
        match action {
            StripAction::Activate => self.activate_strip_tab(tab),
            StripAction::Keep => {
                if let StripTab::Table(id) = tab
                    && let Some(table) = self.table_tabs.iter_mut().find(|table| table.id == id)
                {
                    table.kept = true;
                }
            }
            StripAction::TogglePin => self.set_strip_tab_pinned(tab, !self.strip_tab_pinned(tab)),
            StripAction::Close => self.close_strip_tab(tab),
            StripAction::CloseOthers | StripAction::CloseRight | StripAction::CloseAll => {
                let strip = self.strip_tabs();
                let (from, keep) = match action {
                    StripAction::CloseAll => (0, None),
                    StripAction::CloseOthers => (0, Some(tab)),
                    _ => (
                        strip
                            .iter()
                            .position(|other| *other == tab)
                            .map_or(strip.len(), |index| index + 1),
                        Some(tab),
                    ),
                };
                let close: Vec<_> = strip[from..]
                    .iter()
                    .copied()
                    .filter(|other| Some(*other) != keep && !self.strip_tab_pinned(*other))
                    .collect();
                self.close_strip_tabs(&close, keep);
            }
        }
    }

    pub(super) fn workspace_tab_strip(&mut self, ui: &mut egui::Ui) {
        let active = (
            self.view == View::Query,
            if self.view == View::Query {
                self.tabs[self.tab].id
            } else {
                self.active_table_tab.unwrap_or(0)
            },
        );
        // Connections share the window, so the viewport alone does not tell their
        // strips apart: each keeps its own scroll offset and showing-tab marker.
        let key = self.tab_strip_key;
        let visible_tab_id = egui::Id::new((ui.ctx().viewport_id(), key, "visible-workspace-tab"));
        let tab_fill = if crate::solarized::is_active(ui.visuals()) {
            ui.visuals().faint_bg_color
        } else if ui.visuals().dark_mode {
            Color32::from_rgb(48, 48, 48)
        } else {
            Color32::from_rgb(226, 228, 231)
        };
        // Taken out for the frame, so the tabs can be read while it is filled and used.
        let mut order = std::mem::take(&mut self.tab_strip_order);
        order.pinned = self.fill_strip_slots(&mut order.slots);
        // A carried tab that the pointer no longer holds has been let go, or Escape
        // took it out of its hand. Let go over the window it lands in the gap, and
        // the strip is drawn with it there. Escape, or the button let go after the
        // window lost the pointer, leaves the strip as it was.
        if let Some(carry) = &order.drag
            && ui.ctx().dragged_id() != Some(workspace_tab_id(ui.ctx(), key, carry.tab))
        {
            let let_go = ui.input(|input| {
                input.pointer.primary_released() && input.pointer.latest_pos().is_some()
            });
            let from = order.slots.iter().position(|slot| slot.tab == carry.tab);
            if let (true, false, Some(from)) = (let_go, carry.lost, from) {
                let kind = if from < order.pinned {
                    0..order.pinned
                } else {
                    order.pinned..order.slots.len()
                };
                let to = (kind.start + carry.gap).min(kind.end - 1);
                self.move_strip_tab(&order.slots, from, to);
                order.pinned = self.fill_strip_slots(&mut order.slots);
            } else {
                // The key that ended the drag ends nothing else.
                ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            }
            order.drag = None;
        }
        let mut action = None;
        let mut new_tab = false;
        egui::Frame::new()
            .fill(tab_fill)
            .inner_margin(egui::Margin::symmetric(4, 4))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.measure_pinned_tabs(ui, &mut order);
                let StripOrder {
                    slots,
                    pinned,
                    pinned_widths,
                    title,
                    tab_objects,
                    showing_at,
                    showing_out,
                    clicked,
                    scroll_to,
                    drag,
                    ..
                } = &mut order;
                let (count, pinned) = (slots.len(), *pinned);
                let unpinned = count - pinned;
                let showing = self.showing_strip_tab();
                // An ordinary frame finds the tab showing where it was in the strip; the
                // pass over the tabs is for the frame on which it is not.
                if showing_at.and_then(|at| slots.get(at)).map(|slot| slot.tab) != showing {
                    *showing_at = showing
                        .and_then(|showing| slots.iter().position(|slot| slot.tab == showing));
                }
                let showing_at = *showing_at;
                let closable = self.pending.is_none();
                let spacing = ui.spacing().item_spacing.x;
                // The tab being carried, where it is in the strip: a pass over the
                // tabs on the frames of a drag, and nothing on any other.
                let carried = drag
                    .as_ref()
                    .and_then(|drag| slots.iter().position(|slot| slot.tab == drag.tab));
                ui.horizontal(|ui| {
                    // The new-tab control follows the last tab. While the tabs scroll
                    // it is at the strip's right end, after the all-tabs control, which
                    // is there only while they do.
                    let room = ui.available_width() - (24.0 + spacing);
                    let mut strip_width = room.max(WORKSPACE_TAB_MIN_WIDTH);
                    let divider = pinned > 0 && unpinned > 0;
                    // The pinned tabs that stay at the left end, and those that scroll
                    // with the rest because the strip has no room to keep them there.
                    let (mut fixed, mut fixed_total) = workspace_tab_fixed_pins(
                        pinned_widths.iter().map(|measured| measured.width),
                        strip_width,
                        spacing,
                    );
                    let mut scrolled_total = pinned_widths[fixed..]
                        .iter()
                        .map(|measured| measured.width + spacing)
                        .sum::<f32>();
                    let divider_width = 1.0 + spacing;
                    let measure = |width: f32, pins: (usize, f32, f32)| {
                        let (fixed, fixed_total, scrolled_total) = pins;
                        // A divider ends the pinned tabs that stay put, when tabs scroll
                        // after them. One follows the last pinned tab, wherever that one
                        // is: the same line when every pinned tab stays put.
                        let boundary = fixed > 0 && fixed < count;
                        let fixed_taken = fixed_total + if boundary { divider_width } else { 0.0 };
                        let taken = scrolled_total
                            + if divider && fixed < pinned {
                                divider_width
                            } else {
                                0.0
                            };
                        // `taken` is where the unpinned tabs start in the scrolling part.
                        let tab_width =
                            workspace_tab_width(width - fixed_taken - taken, unpinned, spacing);
                        let content_width = if count == fixed {
                            0.0
                        } else {
                            taken + unpinned as f32 * (tab_width + spacing) - spacing
                        };
                        (boundary, fixed_taken, taken, tab_width, content_width)
                    };
                    let mut measured = measure(strip_width, (fixed, fixed_total, scrolled_total));
                    // The scroll arrows and the all-tabs control are drawn only while the
                    // tabs do not all fit. That is decided in the width the strip has
                    // without them, so drawing them is never what makes the tabs
                    // overflow, and leaving them out never what makes them fit.
                    let (_, fixed_taken, _, _, content_width) = measured;
                    let all_tabs = content_width > strip_width - fixed_taken;
                    if all_tabs {
                        let controls = 2.0 * (WORKSPACE_TAB_ARROW_SIZE + spacing)
                            + workspace_tab_count_width(count)
                            + spacing;
                        strip_width = (room - controls).max(WORKSPACE_TAB_MIN_WIDTH);
                        // The narrower strip may keep fewer pinned tabs at its left end:
                        // the last of them scroll, a step or two and not a pass anew.
                        let pin_room = workspace_tab_pin_room(strip_width, spacing);
                        while fixed > 0 && fixed_total > pin_room {
                            fixed -= 1;
                            let width = pinned_widths[fixed].width + spacing;
                            fixed_total -= width;
                            scrolled_total += width;
                        }
                        measured = measure(strip_width, (fixed, fixed_total, scrolled_total));
                    }
                    let (boundary, fixed_taken, taken, tab_width, content_width) = measured;
                    let (fixed_widths, scrolled_widths) = pinned_widths.split_at(fixed);
                    let step = tab_width + spacing;
                    // The tab showing is brought into view when another tab shows and
                    // when it is itself pinned or unpinned. When the strip is laid out
                    // anew around it (another tab closed, pinned or unpinned, a pinned
                    // title changed, another width) it is kept in view if it was in view.
                    let layout = StripLayout {
                        showing: active,
                        showing_pinned: showing_at.is_some_and(|at| at < pinned),
                        tabs: count,
                        pinned,
                        fixed,
                        scrolling_width: strip_width - fixed_taken,
                        unpinned_from: taken,
                        tab_width,
                    };
                    let (reveal_showing, laid_out_anew) = ui.ctx().data_mut(|data| {
                        let previous = data.get_temp::<StripLayout>(visible_tab_id);
                        data.insert_temp(visible_tab_id, layout);
                        (
                            previous.is_none_or(|previous| {
                                (previous.showing, previous.showing_pinned)
                                    != (layout.showing, layout.showing_pinned)
                            }),
                            previous != Some(layout),
                        )
                    });
                    let menu = |position: usize| StripMenu {
                        pinned: position < pinned,
                        idle: closable,
                        others: unpinned > usize::from(position >= pinned),
                        // Every unpinned tab is to the right of every pinned one.
                        right: if position < pinned {
                            unpinned > 0
                        } else {
                            position + 1 < count
                        },
                        any: unpinned > 0,
                    };
                    // A tab is carried among the pinned tabs that stay at the left end,
                    // or among the tabs that are not pinned. A pinned tab that scrolls
                    // with the rest, in a strip too crowded to keep it in place, is not.
                    let carried = carried.filter(|at| *at < fixed || *at >= pinned);
                    if carried.is_none() {
                        *drag = None;
                    }
                    let carrying = carried.map(|at| slots[at].tab);
                    let pointer =
                        carried.and_then(|_| ui.input(|input| input.pointer.latest_pos()));
                    if carried.is_some() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        // An arrow's glide gives way to the tab being carried.
                        *scroll_to = None;
                    }
                    if let Some(drag) = drag.as_mut() {
                        // Let go out there, the tab goes back where it stood.
                        let window = ui.ctx().content_rect();
                        drag.lost = pointer.is_none_or(|pointer| !window.contains(pointer));
                    }
                    // The tab that begins to be carried on this frame.
                    let mut lifting = None;
                    // The tab drawn before this one: its seat in the strip, where it
                    // ends, and whether it has no fill.
                    let mut before: Option<(usize, f32, bool)> = None;
                    // `seat` is where the tab is drawn, counted along the strip: its
                    // position, but for the tabs that make room for a carried tab.
                    let mut draw = |ui: &mut egui::Ui,
                                    position: usize,
                                    seat: usize,
                                    rect: egui::Rect| {
                        let slot = slots[position];
                        let unsaved = self.write_strip_title(slot, title);
                        let tab_pinned = position < pinned;
                        let selected = showing == Some(slot.tab);
                        let lifted = carrying == Some(slot.tab);
                        let hovered = carrying.is_none() && ui.rect_contains_pointer(rect);
                        // Two neighbours with no fill are told apart by a hairline.
                        // The divider does that where the pinned tabs end.
                        let plain = !selected && !hovered && !lifted;
                        if let Some((seat_before, ends, true)) = before
                            && plain
                            && seat_before + 1 == seat
                            && rect.left() - ends <= spacing + 0.5
                        {
                            workspace_tab_hairline(ui, egui::Rangef::new(ends, rect.left()), rect);
                        }
                        before = Some((seat, rect.right(), plain));
                        // A pinned tab shows its pin where the others show what they are.
                        let icon = (!tab_pinned).then(|| self.strip_tab_icon(slot, tab_objects));
                        let response = ui.interact(
                            rect,
                            workspace_tab_id(ui.ctx(), key, slot.tab),
                            egui::Sense::click_and_drag(),
                        );
                        let (response, closed) = workspace_tab(
                            ui,
                            response,
                            title,
                            icon,
                            WorkspaceTabMarks {
                                selected,
                                hovered,
                                lifted,
                                closable,
                                preview: self.strip_slot_preview(slot),
                                unsaved,
                            },
                        );
                        if carrying.is_none()
                            && (position < fixed || position >= pinned)
                            && response.dragged_by(egui::PointerButton::Primary)
                            && let Some(press) = ui.input(|input| input.pointer.press_origin())
                            // A press on the close control closes or does nothing.
                            && (tab_pinned || !closable || press.x < rect.right() - 29.0)
                        {
                            // The pointer has moved with the button down, further than
                            // a click allows: the tab is carried from the next frame on.
                            lifting = Some(TabDrag {
                                tab: slot.tab,
                                grab: (press.x - rect.left()).clamp(0.0, rect.width()),
                                at: None,
                                gap: position - if tab_pinned { 0 } else { pinned },
                                lost: false,
                            });
                        } else if position >= fixed
                            && response.dragged_by(egui::PointerButton::Middle)
                        {
                            // The middle button pans what scrolls, from a tab as from
                            // the strip between the tabs.
                            let along = ui.input(|input| input.pointer.delta().x);
                            ui.scroll_with_delta_animation(
                                egui::vec2(along, 0.0),
                                egui::style::ScrollAnimation::none(),
                            );
                        }
                        response.context_menu(|ui| {
                            if let Some(chosen) = workspace_tab_menu(ui, menu(position)) {
                                action = Some((slot.tab, chosen));
                            }
                        });
                        // A click that shows a tab has the strip bring it into view, and
                        // that can put its close control under the pointer before the
                        // second click of a double-click. That click is on the tab as well.
                        let on_tab = closed
                            && *clicked == Some(slot.tab)
                            && ui.input(|input| {
                                input
                                    .pointer
                                    .button_double_clicked(egui::PointerButton::Primary)
                            });
                        if response.clicked() {
                            *clicked = Some(slot.tab);
                        } else if closed {
                            *clicked = None;
                        }
                        // A pinned tab closes only from its menu or the shortcut.
                        if (closed && !on_tab)
                            || (!tab_pinned && response.clicked_by(egui::PointerButton::Middle))
                        {
                            action = Some((slot.tab, StripAction::Close));
                        } else if let StripTab::Table(id) = slot.tab
                            && (on_tab
                                || same_target_double_click(
                                    &response,
                                    egui::Id::new(("table-tab", id)),
                                ))
                        {
                            action = Some((slot.tab, StripAction::Keep));
                        } else if response.clicked() {
                            action = Some((slot.tab, StripAction::Activate));
                        }
                    };
                    if fixed > 0 {
                        let (zone, _) = ui.allocate_exact_size(
                            egui::vec2(fixed_taken - spacing, WORKSPACE_TAB_HEIGHT),
                            egui::Sense::hover(),
                        );
                        let place = |x: f32, width: f32| {
                            egui::Rect::from_min_size(
                                zone.min + egui::vec2(x, 0.0),
                                egui::vec2(width, WORKSPACE_TAB_HEIGHT),
                            )
                        };
                        let mut x = 0.0;
                        match carried.filter(|at| *at < fixed).zip(drag.as_mut()) {
                            Some((from, drag)) => {
                                // The carried tab follows the pointer between the ends
                                // of the pinned tabs, and the others close up around
                                // the gap it would land in.
                                let width = fixed_widths[from].width;
                                let at = pointer
                                    .map(|pointer| pointer.x - zone.min.x - drag.grab)
                                    .or(drag.at)
                                    .unwrap_or_else(|| {
                                        fixed_widths[..from]
                                            .iter()
                                            .map(|measured| measured.width + spacing)
                                            .sum()
                                    })
                                    .min(fixed_total - spacing - width)
                                    .max(0.0);
                                drag.at = Some(at);
                                let others = || {
                                    fixed_widths
                                        .iter()
                                        .enumerate()
                                        .filter(move |(position, _)| *position != from)
                                };
                                let mut closed_up = 0.0;
                                drag.gap = workspace_tab_gap(
                                    drag.gap,
                                    at,
                                    spacing,
                                    others().map(|(_, measured)| {
                                        let middle = closed_up + measured.width / 2.0;
                                        closed_up += measured.width + spacing;
                                        middle
                                    }),
                                );
                                for (seat, (position, measured)) in others().enumerate() {
                                    if seat == drag.gap {
                                        x += width + spacing;
                                    }
                                    let seat = seat + usize::from(seat >= drag.gap);
                                    draw(ui, position, seat, place(x, measured.width));
                                    x += measured.width + spacing;
                                }
                                x = fixed_total;
                                // Last, and so above the tabs it is carried over.
                                draw(ui, from, usize::MAX, place(at, width));
                            }
                            None => {
                                for (position, measured) in fixed_widths.iter().enumerate() {
                                    draw(ui, position, position, place(x, measured.width));
                                    x += measured.width + spacing;
                                }
                            }
                        }
                        if boundary {
                            workspace_tab_divider(ui, place(x, 1.0));
                        }
                        if fixed == count {
                            // Nothing scrolls: no second gap before the controls.
                            ui.add_space(-spacing);
                        }
                    }
                    // A click on an arrow glides the strip a tab along. The wheel
                    // takes over at once.
                    let mut glide_at = None;
                    if let Some(glide) = *scroll_to {
                        let (now, wheel) = ui.input(|input| {
                            (input.time, input.smooth_scroll_delta != egui::Vec2::ZERO)
                        });
                        let gone = ((now - glide.since) / WORKSPACE_TAB_ARROW_GLIDE) as f32;
                        if !all_tabs || wheel {
                            *scroll_to = None;
                        } else if gone < 1.0 {
                            glide_at = Some(egui::lerp(
                                glide.from..=glide.to,
                                egui::emath::ease_in_ease_out(gone),
                            ));
                            ui.ctx().request_repaint();
                        } else {
                            glide_at = Some(glide.to);
                            *scroll_to = None;
                        }
                    }
                    let mut scroll_area = egui::ScrollArea::horizontal();
                    if let Some(offset) = glide_at {
                        scroll_area = scroll_area.horizontal_scroll_offset(offset);
                    }
                    let scrolled = scroll_area
                        .id_salt(("workspace-tabs", key))
                        .max_width(strip_width - fixed_taken)
                        // Never animate a scrollbar into the strip: its height moves
                        // the entire workspace below it when tabs barely overflow.
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show_viewport(ui, |ui, viewport| {
                            // Every tab has its place in the strip, whether or not it is
                            // drawn; `viewport` is the part of the strip that is in view.
                            let (strip, _) = ui.allocate_exact_size(
                                egui::vec2(content_width, WORKSPACE_TAB_HEIGHT),
                                egui::Sense::hover(),
                            );
                            let place = |x: f32, width: f32| {
                                egui::Rect::from_min_size(
                                    strip.min + egui::vec2(x, 0.0),
                                    egui::vec2(width, WORKSPACE_TAB_HEIGHT),
                                )
                            };
                            let in_view = |x: f32, width: f32| {
                                x + width > viewport.min.x && x < viewport.max.x
                            };
                            let (mut x, mut showing_x) = (0.0, 0.0);
                            for (index, measured) in scrolled_widths.iter().enumerate() {
                                if showing_at == Some(fixed + index) {
                                    showing_x = x;
                                }
                                if in_view(x, measured.width) {
                                    let position = fixed + index;
                                    draw(ui, position, position, place(x, measured.width));
                                }
                                x += measured.width + spacing;
                            }
                            if divider && fixed < pinned && in_view(scrolled_total, 1.0) {
                                workspace_tab_divider(ui, place(scrolled_total, 1.0));
                            }
                            let first = ((viewport.min.x - taken) / step).floor().max(0.0) as usize;
                            let end = ((viewport.max.x - taken) / step).ceil().max(0.0) as usize;
                            let seats = first.min(unpinned)..end.min(unpinned);
                            match carried.filter(|at| *at >= pinned).zip(drag.as_mut()) {
                                Some((position, drag)) => {
                                    // The carried tab follows the pointer between the
                                    // first and the last place of the tabs that are not
                                    // pinned, whole in view, and the others close up
                                    // around the gap it would land in.
                                    let from = position - pinned;
                                    let last = taken + (unpinned - 1) as f32 * step;
                                    let at = pointer
                                        .map(|pointer| pointer.x - strip.min.x - drag.grab)
                                        .or(drag.at)
                                        .unwrap_or(taken + from as f32 * step)
                                        .min(last.min(viewport.max.x - tab_width))
                                        .max(taken.max(viewport.min.x));
                                    drag.at = Some(at);
                                    drag.gap = workspace_tab_gap_among_equals(
                                        drag.gap,
                                        at - taken,
                                        tab_width,
                                        spacing,
                                        unpinned - 1,
                                    );
                                    for seat in seats {
                                        if seat == drag.gap {
                                            continue;
                                        }
                                        let other = seat - usize::from(seat > drag.gap);
                                        draw(
                                            ui,
                                            pinned + other + usize::from(other >= from),
                                            pinned + seat,
                                            place(taken + seat as f32 * step, tab_width),
                                        );
                                    }
                                    // Last, and so above the tabs it is carried over.
                                    draw(ui, position, usize::MAX, place(at, tab_width));
                                    // Carried to an end of what is in view, it takes
                                    // the strip along while there is more that way.
                                    if let Some(pointer) = pointer {
                                        let clip = ui.clip_rect();
                                        let by = WORKSPACE_TAB_DRAG_SCROLL
                                            * ui.input(|input| input.stable_dt).min(0.05);
                                        let along = if pointer.x
                                            < clip.left() + WORKSPACE_TAB_DRAG_EDGE
                                            && viewport.min.x > 0.0
                                        {
                                            by
                                        } else if pointer.x > clip.right() - WORKSPACE_TAB_DRAG_EDGE
                                            && viewport.max.x < content_width
                                        {
                                            -by
                                        } else {
                                            0.0
                                        };
                                        if along != 0.0 {
                                            ui.scroll_with_delta_animation(
                                                egui::vec2(along, 0.0),
                                                egui::style::ScrollAnimation::none(),
                                            );
                                        }
                                    }
                                }
                                None => {
                                    for index in seats {
                                        draw(
                                            ui,
                                            pinned + index,
                                            pinned + index,
                                            place(taken + index as f32 * step, tab_width),
                                        );
                                    }
                                }
                            }
                            // The tab showing may be out of view and so not drawn: its
                            // place in the scrolling part is known all the same. A pinned
                            // tab at the left end is not in this part, and is in view.
                            let showing_place = showing_at.filter(|at| *at >= fixed).map(|at| {
                                if at < pinned {
                                    (showing_x, scrolled_widths[at - fixed].width)
                                } else {
                                    (taken + (at - pinned) as f32 * step, tab_width)
                                }
                            });
                            // How far it reaches out of view. The scroll area counts its
                            // clip margin as in view, and places tabs on whole pixels.
                            let margin = ui.visuals().clip_rect_margin + 0.5;
                            let out = showing_place.map_or(0.0, |(x, width)| {
                                ((viewport.min.x - x).max(x + width - viewport.max.x) - margin)
                                    .max(0.0)
                            });
                            let reveal = reveal_showing || (laid_out_anew && showing_out.is_some());
                            if reveal {
                                // The tab that comes on screen is brought into view,
                                // wherever an arrow was taking the strip.
                                *scroll_to = None;
                            }
                            if reveal && let Some((x, width)) = showing_place {
                                ui.scroll_to_rect(place(x, width), None);
                            }
                            // The strip is still with the tab showing while that tab is in
                            // view or on its way there. Scrolled away by hand it is neither.
                            *showing_out = (reveal
                                || out == 0.0
                                || showing_out.is_some_and(|before| out < before))
                            .then_some(out);
                        });
                    if carried.is_none() && lifting.is_some() {
                        *drag = lifting;
                        ui.ctx().request_repaint();
                    }
                    if all_tabs {
                        // Where the strip is, or is going: a tab further on with each
                        // click, as far as there are tabs on that side.
                        let end = (scrolled.content_size.x - scrolled.inner_rect.width()).max(0.0);
                        let offset = scrolled.state.offset.x;
                        let at = scroll_to.map_or(offset, |glide| glide.to).min(end);
                        for (forward, icon, hint) in [
                            (false, "chevron-left", "Scroll the tabs left"),
                            (true, "chevron-right", "Scroll the tabs right"),
                        ] {
                            let more = if forward { at < end - 0.5 } else { at > 0.5 };
                            let arrow = ui
                                .add_enabled(more, |ui: &mut egui::Ui| {
                                    crate::icons::button(
                                        ui,
                                        icon,
                                        egui::Vec2::splat(WORKSPACE_TAB_ARROW_SIZE),
                                        false,
                                    )
                                })
                                .on_hover_text(hint);
                            arrow.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::WidgetType::Button, more, hint)
                            });
                            if arrow.clicked() {
                                let by = if forward { step } else { -step };
                                *scroll_to = Some(ArrowGlide {
                                    from: offset,
                                    to: (at + by).clamp(0.0, end),
                                    since: ui.input(|input| input.time),
                                });
                                ui.ctx().request_repaint();
                            }
                        }
                        let all_tabs = workspace_tab_count_button(ui, count);
                        egui::Popup::menu(&all_tabs)
                            // A click on the list's scroll bar must not dismiss it.
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                ui.set_min_width(220.0);
                                ui.set_max_width(320.0);
                                crate::controls::section_label(ui, format!("Open tabs ({count})"));
                                // Rows scroll out of view under this line, clear of the
                                // heading: the list draws a little past its top edge.
                                ui.separator();
                                let row_height = ui.spacing().interact_size.y;
                                let row_step = row_height + ui.spacing().item_spacing.y;
                                let mut list = egui::ScrollArea::vertical().max_height(320.0);
                                // A long list opens with the tab that is showing in the middle.
                                if all_tabs.clicked()
                                    && let Some(position) = showing.and_then(|showing| {
                                        slots.iter().position(|slot| slot.tab == showing)
                                    })
                                {
                                    list = list.vertical_scroll_offset(
                                        ((position as f32 + 0.5) * row_step - 160.0).max(0.0),
                                    );
                                }
                                // Rows out of view are skipped, not laid out.
                                list.show_rows(ui, row_height, count, |ui, rows| {
                                    for position in rows {
                                        let slot = slots[position];
                                        let unsaved = self.write_strip_title(slot, title);
                                        let row = workspace_tab_list_row(
                                            ui,
                                            row_height,
                                            title,
                                            showing == Some(slot.tab),
                                            (pinned > 0).then_some(position < pinned),
                                            self.strip_slot_preview(slot),
                                            unsaved,
                                        );
                                        if divider && position == pinned {
                                            // The strip's divider, in the gap above the row.
                                            ui.painter().hline(
                                                row.rect.x_range(),
                                                row.rect.top() - ui.spacing().item_spacing.y / 2.0,
                                                ui.visuals().widgets.noninteractive.bg_stroke,
                                            );
                                        }
                                        if row.clicked() {
                                            action = Some((slot.tab, StripAction::Activate));
                                            ui.close();
                                        }
                                    }
                                });
                            });
                    }
                    let add = ui
                        .add(crate::icons::widget("plus"))
                        .on_hover_text("New query tab");
                    add.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            "New query tab",
                        )
                    });
                    new_tab = add.clicked();
                });
            });
        self.tab_strip_order = order;
        if new_tab {
            self.new_tab();
        }
        if let Some((tab, action)) = action {
            self.apply_strip_action(tab, action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::Storage;

    #[derive(Default)]
    struct MemoryStorage(std::collections::HashMap<String, String>);
    impl eframe::Storage for MemoryStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn flush(&mut self) {}
    }

    /// The strip alone, in a 1000-point-wide window, with a clock so clicks stay single.
    struct Strip {
        ctx: egui::Context,
        app: Rustable,
        time: f64,
        width: f32,
    }

    fn strip() -> Strip {
        let ctx = egui::Context::default();
        let mut app = Rustable::with_optional_connection(&ctx, Preferences::default(), None, None);
        app.pending = None;
        Strip {
            ctx,
            app,
            time: 0.0,
            width: 1000.0,
        }
    }

    fn flatten<'a>(shape: &'a egui::Shape, found: &mut Vec<&'a egui::Shape>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| flatten(shape, found)),
            shape => found.push(shape),
        }
    }

    fn painted(output: &egui::FullOutput) -> Vec<&egui::Shape> {
        let mut found = Vec::new();
        for clipped in &output.shapes {
            flatten(&clipped.shape, &mut found);
        }
        found
    }

    /// Tab-shaped backgrounds in the strip with the title painted on each, left to right.
    /// The all-tabs button is one of them, titled with its count. Tabs scrolled out of
    /// the strip paint nothing and are absent. A tab paints its background and then its
    /// title; where a tab is does not say which title is its own, as tabs scroll under
    /// the pinned tabs and the controls.
    fn painted_tabs(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
        let shapes = painted(output);
        let mut tabs: Vec<_> = shapes
            .windows(2)
            .filter_map(|pair| match pair {
                [egui::Shape::Rect(tab), egui::Shape::Text(text)]
                    if (tab.rect.height() - 28.0).abs() < 0.5 && tab.rect.bottom() < 50.0 =>
                {
                    Some((text.galley.text().to_owned(), tab.rect))
                }
                _ => None,
            })
            .collect();
        tabs.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        tabs
    }

    fn titles(output: &egui::FullOutput) -> Vec<String> {
        painted_tabs(output)
            .into_iter()
            .map(|(title, _)| title)
            .filter(|title| title.parse::<usize>().is_err())
            .collect()
    }

    fn tab_rect(output: &egui::FullOutput, title: &str) -> Option<egui::Rect> {
        painted_tabs(output)
            .into_iter()
            .find(|(painted, _)| painted == title)
            .map(|(_, rect)| rect)
    }

    /// Where the strip's upright lines of this height are painted, left to right.
    fn upright_lines(output: &egui::FullOutput, height: f32) -> Vec<f32> {
        let mut lines: Vec<_> = painted(output)
            .into_iter()
            .filter_map(|shape| match shape {
                egui::Shape::LineSegment { points, .. }
                    if points[0].x == points[1].x
                        && points[0].y < 50.0
                        && ((points[1].y - points[0].y).abs() - height).abs() < 0.01 =>
                {
                    Some(points[0].x)
                }
                _ => None,
            })
            .collect();
        lines.sort_by(f32::total_cmp);
        lines
    }

    /// The height of the divider that ends the pinned tabs, and of the shorter
    /// hairline between two tabs that have no fill.
    const DIVIDER: f32 = 16.0;
    const HAIRLINE: f32 = 12.0;

    /// Where the strip's dividers are painted, left to right.
    fn dividers(output: &egui::FullOutput) -> Vec<f32> {
        upright_lines(output, DIVIDER)
    }

    /// Where the hairlines between tabs with no fill are painted, left to right.
    fn hairlines(output: &egui::FullOutput) -> Vec<f32> {
        upright_lines(output, HAIRLINE)
    }

    /// How each of the strip's dividers stands out from what is painted behind it, as a
    /// contrast of relative luminances, left to right, with the colour behind it: the
    /// last fill painted under the line before it, and the line's own colour laid over
    /// that with its opacity.
    fn divider_contrasts(output: &egui::FullOutput) -> Vec<(f32, Color32)> {
        let over = |above: Color32, below: Color32| {
            let through = (255 - above.a()) as f32 / 255.0;
            let channel =
                |above: u8, below: u8| (above as f32 + below as f32 * through).round() as u8;
            Color32::from_rgb(
                channel(above.r(), below.r()),
                channel(above.g(), below.g()),
                channel(above.b(), below.b()),
            )
        };
        let luminance = |color: Color32| {
            let linear = |channel: u8| {
                let channel = channel as f32 / 255.0;
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
        };
        let mut found = Vec::new();
        for (index, clipped) in output.shapes.iter().enumerate() {
            let egui::Shape::LineSegment { points, stroke } = &clipped.shape else {
                continue;
            };
            if points[0].x != points[1].x
                || points[0].y > 50.0
                || (points[1].y - points[0].y).abs() != DIVIDER
            {
                continue;
            }
            let middle = points[0] + (points[1] - points[0]) / 2.0;
            let mut behind = Color32::BLACK;
            for under in &output.shapes[..index] {
                if let egui::Shape::Rect(rect) = &under.shape
                    && rect.rect.contains(middle)
                    && under.clip_rect.contains(middle)
                {
                    behind = over(rect.fill, behind);
                }
            }
            let (line, behind_it) = (luminance(over(stroke.color, behind)), luminance(behind));
            let contrast = (line.max(behind_it) + 0.05) / (line.min(behind_it) + 0.05);
            found.push((points[0].x, contrast, behind));
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
            .into_iter()
            .map(|(_, contrast, behind)| (contrast, behind))
            .collect()
    }

    #[test]
    fn the_dividers_are_seen_against_the_strip_in_every_theme() {
        for (appearance, strip_fill) in [
            (Appearance::Dark, Some(Color32::from_rgb(48, 48, 48))),
            (Appearance::Light, Some(Color32::from_rgb(226, 228, 231))),
            (Appearance::SolarizedDark, None),
            (Appearance::SolarizedLight, None),
        ] {
            let mut strip = strip();
            apply_theme(&strip.ctx, appearance);
            let tabs: Vec<_> = (0..30)
                .map(|index| strip.table(&format!("table_{index:02}")))
                .collect();
            for tab in &tabs[..12] {
                strip.app.set_strip_tab_pinned(*tab, true);
            }
            // The first tab that is not pinned shows: the divider that ends the pinned
            // tabs that stay put is in view, and so is the one after the last pinned tab.
            strip.app.activate_strip_tab(tabs[12]);
            let output = strip.settled();
            let dividers = divider_contrasts(&output);
            assert_eq!(dividers.len(), 2, "{appearance:?}");
            for (contrast, behind) in dividers {
                // Behind each is the strip's own fill, not the panel's.
                assert_eq!(
                    behind,
                    strip_fill.unwrap_or(strip.ctx.style().visuals.faint_bg_color),
                    "{appearance:?}"
                );
                assert_ne!(behind, strip.ctx.style().visuals.panel_fill);
                // Clearly there, and still quiet.
                assert!(
                    (1.5..=3.0).contains(&contrast),
                    "{appearance:?}: {contrast} on {behind:?}"
                );
            }
        }
    }

    fn ui_spacing(strip: &Strip) -> f32 {
        strip.ctx.style().spacing.item_spacing.x
    }

    /// The tab and the part of the window it was painted in: a tab that reaches out of
    /// that part is cut off there. The tabs that scroll are painted in the scrolling
    /// part of the strip.
    fn tab_and_clip(output: &egui::FullOutput, title: &str) -> Option<(egui::Rect, egui::Rect)> {
        let tab = tab_rect(output, title)?;
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(shape) if shape.rect == tab => Some((tab, clipped.clip_rect)),
                _ => None,
            })
    }

    /// A point inside the text, below the strip when `below_strip`: menus and the
    /// all-tabs list open there, and a title is painted in both places.
    fn text_point(
        output: &egui::FullOutput,
        needle: &str,
        below_strip: bool,
    ) -> Option<egui::Pos2> {
        painted(output).into_iter().find_map(|shape| match shape {
            egui::Shape::Text(text)
                if text.galley.text() == needle && (!below_strip || text.pos.y > 36.0) =>
            {
                Some(text.pos + egui::vec2(4.0, 4.0))
            }
            _ => None,
        })
    }

    impl Strip {
        /// A kept table tab that is already loaded, so showing it requests nothing.
        fn table(&mut self, name: &str) -> StripTab {
            self.app.prepare_table(name.into());
            self.app.table_loaded = true;
            self.app.keep_table_tab(name);
            StripTab::Table(self.app.active_table_tab.unwrap())
        }

        fn query(&mut self) -> StripTab {
            self.app.new_tab();
            StripTab::Query(self.app.tabs[self.app.tab].id)
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            self.time += 0.05;
            let app = &mut self.app;
            self.ctx.run(
                egui::RawInput {
                    time: Some(self.time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(self.width, 500.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        // As `workspace` does before drawing the strip.
                        app.remember_table_tab();
                        app.workspace_tab_strip(ui);
                    });
                },
            )
        }

        /// Frames until scrolling has settled.
        fn settled(&mut self) -> egui::FullOutput {
            for _ in 0..40 {
                self.frame(vec![]);
            }
            self.frame(vec![])
        }

        fn click(&mut self, pos: egui::Pos2, button: egui::PointerButton) -> egui::FullOutput {
            // Far enough from the last click that the two never make a double-click.
            self.time += 2.0;
            for pressed in [true, false] {
                self.frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            self.frame(vec![])
        }

        /// Right-click the tab and choose `item` from its menu.
        fn menu(&mut self, title: &str, item: &str) {
            let output = self.frame(vec![]);
            let tab = tab_rect(&output, title).unwrap_or_else(|| panic!("no tab {title}"));
            let output = self.click(tab.center(), egui::PointerButton::Secondary);
            let item =
                text_point(&output, item, false).unwrap_or_else(|| panic!("no menu item {item}"));
            self.click(item, egui::PointerButton::Primary);
        }

        fn titles(&mut self) -> Vec<String> {
            titles(&self.frame(vec![]))
        }

        fn stage_insert(&mut self, table: &str) {
            self.app.changes.push(Change::InsertRow {
                id: 100,
                table: table.into(),
                fields: vec![],
            });
            self.app.record_changes();
        }
    }

    #[test]
    fn tabs_keep_their_width_until_the_strip_is_full_then_share_it_down_to_readable() {
        assert_eq!(workspace_tab_width(1000.0, 1, 8.0), WORKSPACE_TAB_WIDTH);
        assert_eq!(workspace_tab_width(1000.0, 4, 8.0), WORKSPACE_TAB_WIDTH);
        // One more than fits at that width: each gives up the same.
        assert_eq!(workspace_tab_width(1000.0, 5, 8.0), 192.0);
        assert!((workspace_tab_width(1000.0, 7, 8.0) - (1000.0 / 7.0 - 8.0)).abs() < 0.001);
        assert_eq!(workspace_tab_width(1000.0, 8, 8.0), WORKSPACE_TAB_MIN_WIDTH);
        assert_eq!(
            workspace_tab_width(1000.0, 200, 8.0),
            WORKSPACE_TAB_MIN_WIDTH
        );
        assert_eq!(workspace_tab_width(0.0, 0, 8.0), WORKSPACE_TAB_MIN_WIDTH);
    }

    /// The title as painted on its strip tab: the tab, where the text starts and ends,
    /// and the characters shown, which end in an ellipsis when the title was cut short.
    fn painted_title(output: &egui::FullOutput, title: &str) -> (egui::Rect, f32, f32, String) {
        let tab = tab_rect(output, title).unwrap_or_else(|| panic!("no tab {title}"));
        painted(output)
            .into_iter()
            .find_map(|shape| match shape {
                egui::Shape::Text(text)
                    if text.galley.text() == title && tab.contains(text.pos) =>
                {
                    let shown = text.galley.rows[0].glyphs.iter().map(|glyph| glyph.chr);
                    Some((
                        tab,
                        text.pos.x,
                        text.pos.x + text.galley.size().x,
                        shown.collect(),
                    ))
                }
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn a_title_runs_from_the_tabs_icon_to_its_close_control() {
        let mut strip = strip();
        for index in 0..12 {
            strip.table(&format!("table_{index:02}"));
        }
        let names = [
            "password_resets",
            "shipment_items",
            "invoice_lines",
            "feature_flags",
            "audit_entries",
            "orders",
        ];
        let tabs = names.map(|name| strip.table(name));
        // In the weight of the tab showing and of the others.
        for showing in [tabs[5], tabs[0]] {
            strip.app.activate_strip_tab(showing);
            let output = strip.settled();
            let (mut whole, mut cut) = (0, 0);
            for name in names {
                let (tab, left, right, shown) = painted_title(&output, name);
                assert!((tab.width() - WORKSPACE_TAB_MIN_WIDTH).abs() < 0.5);
                // It starts after the icon, cut short or not, and is never under the
                // close control.
                let (start, end) = (tab.left() + 28.0, tab.right() - 30.0);
                assert!((left - start).abs() < 0.01, "{name} {left} in {tab:?}");
                assert!(right <= end + 0.01, "{name} {right} in {tab:?}");
                if shown.ends_with('…') {
                    assert!(name.starts_with(shown.trim_end_matches('…')), "{shown}");
                    cut += 1;
                } else {
                    assert_eq!(shown, name);
                    whole += 1;
                }
            }
            assert!(whole > 0 && cut > 0);
            // At the narrowest width a long name still shows most of itself, beside
            // the icon: nine of its fifteen letters.
            let (.., shown) = painted_title(&output, "password_resets");
            assert!(
                shown.ends_with('…') && shown.chars().count() >= 10,
                "{shown}"
            );
            assert_eq!(painted_title(&output, "orders").3, "orders");
        }

        // A tab at its full width has the title at the same place, and whole.
        let mut strip = self::strip();
        strip.table("password_resets");
        let (tab, left, right, shown) = painted_title(&strip.settled(), "password_resets");
        assert_eq!(shown, "password_resets");
        assert_eq!(tab.width(), WORKSPACE_TAB_WIDTH);
        assert!((left - (tab.left() + 28.0)).abs() < 0.01);
        assert!(right < tab.right() - 30.0);

        // A pinned tab at its widest: the name starts after the pin and is cut short.
        let name = "a_table_with_a_really_long_name_for_a_tab";
        let pinned = strip.table(name);
        strip.app.set_strip_tab_pinned(pinned, true);
        let (tab, left, right, shown) = painted_title(&strip.settled(), name);
        assert_eq!(tab.width(), WORKSPACE_TAB_PINNED_MAX_WIDTH);
        assert!((left - (tab.left() + WORKSPACE_TAB_PINNED_INSETS.0)).abs() < 0.01);
        assert!(right <= tab.right() - WORKSPACE_TAB_PINNED_INSETS.1);
        assert!(
            shown.ends_with('…') && shown.chars().count() > 15,
            "{shown}"
        );
    }

    #[test]
    fn many_tabs_keep_their_width_and_the_strip_scrolls_to_the_one_showing() {
        let mut strip = strip();
        let names: Vec<_> = (0..30).map(|index| format!("table_{index:02}")).collect();
        let tabs: Vec<_> = names.iter().map(|name| strip.table(name)).collect();
        let output = strip.settled();
        let painted = painted_tabs(&output);
        let (count, all_tabs) = painted.last().unwrap();
        assert_eq!(count, "30");
        assert!(all_tabs.right() < 1000.0);
        let tabs_painted: Vec<_> = painted[..painted.len() - 1].to_vec();
        assert!(tabs_painted.len() >= 6, "{tabs_painted:?}");
        for (title, rect) in &tabs_painted {
            assert!(names.contains(title), "{title}");
            assert!(
                (rect.width() - WORKSPACE_TAB_MIN_WIDTH).abs() < 0.5,
                "{title}"
            );
        }
        // The last table opened is showing: it is fully inside the strip, left of the
        // all-tabs button, and the first tabs are scrolled out.
        let showing = tab_rect(&output, "table_29").unwrap();
        assert!(showing.left() >= 0.0 && showing.right() <= all_tabs.left());
        assert!(tab_rect(&output, "table_00").is_none());

        strip.app.activate_strip_tab(tabs[0]);
        assert!(strip.app.pending.is_none());
        let output = strip.settled();
        let showing = tab_rect(&output, "table_00").unwrap();
        assert!(showing.left() >= 0.0 && showing.right() <= all_tabs.left());
        assert!(tab_rect(&output, "table_29").is_none());
        // The controls at the right end did not move with the tabs.
        assert_eq!(painted_tabs(&output).last().unwrap().1, *all_tabs);
    }

    /// The tab is painted whole in the strip, clear of the controls at its end.
    fn assert_in_full_view(output: &egui::FullOutput, title: &str) {
        let (tab, clip) =
            tab_and_clip(output, title).unwrap_or_else(|| panic!("{title} is not drawn"));
        let all_tabs = painted_tabs(output).last().unwrap().1;
        assert!(
            clip.contains_rect(tab),
            "{title} at {tab:?} is cut off at {clip:?}"
        );
        assert!(tab.right() < all_tabs.left(), "{title} at {tab:?}");
    }

    /// Shows `from`, then the first tab that this leaves cut off at an edge of the
    /// scrolling part, which brings that tab to the edge. Returns its position.
    fn show_a_tab_at_the_edge(
        strip: &mut Strip,
        from: StripTab,
        tabs: &[StripTab],
        names: &[String],
    ) -> usize {
        strip.app.activate_strip_tab(from);
        let output = strip.settled();
        let index = names
            .iter()
            .position(|name| {
                tab_and_clip(&output, name).is_some_and(|(tab, clip)| !clip.contains_rect(tab))
            })
            .expect("a tab cut off at the edge");
        strip.app.activate_strip_tab(tabs[index]);
        assert_in_full_view(&strip.settled(), &names[index]);
        index
    }

    #[test]
    fn the_tab_showing_stays_in_full_view_however_the_strip_changes() {
        let mut strip = strip();
        let names: Vec<_> = (0..30).map(|index| format!("table_{index:02}")).collect();
        let tabs: Vec<_> = names.iter().map(|name| strip.table(name)).collect();
        strip.settled();

        // Pinning a tab takes room from the scrolling part, at its left end.
        let showing = show_a_tab_at_the_edge(&mut strip, tabs[0], &tabs, &names);
        strip
            .app
            .apply_strip_action(tabs[20], StripAction::TogglePin);
        assert_in_full_view(&strip.settled(), &names[showing]);

        // Unpinning one puts it back among the tabs that scroll, here before the tab
        // showing.
        strip
            .app
            .apply_strip_action(tabs[1], StripAction::TogglePin);
        let showing = show_a_tab_at_the_edge(&mut strip, tabs[0], &tabs, &names);
        strip
            .app
            .apply_strip_action(tabs[1], StripAction::TogglePin);
        assert!(!strip.app.strip_tab_pinned(tabs[1]) && strip.app.strip_tab_pinned(tabs[20]));
        assert_in_full_view(&strip.settled(), &names[showing]);

        // Closing a tab before it moves it towards the start.
        let showing = show_a_tab_at_the_edge(&mut strip, tabs[29], &tabs, &names);
        strip.app.apply_strip_action(tabs[5], StripAction::Close);
        assert_eq!(strip.app.strip_tabs().len(), 29);
        assert_in_full_view(&strip.settled(), &names[showing]);

        // A narrower window, then a wider one.
        let showing = show_a_tab_at_the_edge(&mut strip, tabs[0], &tabs, &names);
        for width in [760.0, 1200.0, 640.0] {
            strip.width = width;
            assert_in_full_view(&strip.settled(), &names[showing]);
        }

        // A tab opened shows, at the end of the strip.
        strip.table("opened_last");
        assert_in_full_view(&strip.settled(), "opened_last");

        // On a frame that changes none of this, the strip stays where it is.
        let output = strip.frame(vec![]);
        let place = tab_rect(&output, "opened_last");
        assert_eq!(tab_rect(&strip.frame(vec![]), "opened_last"), place);
    }

    #[test]
    fn a_strip_scrolled_away_from_the_tab_showing_stays_there_until_that_tab_changes() {
        let mut strip = strip();
        let names: Vec<_> = (0..30).map(|index| format!("table_{index:02}")).collect();
        let tabs: Vec<_> = names.iter().map(|name| strip.table(name)).collect();
        strip.app.activate_strip_tab(tabs[0]);
        let output = strip.settled();
        // Scrolled along by hand, to close a run of tabs further on.
        let over = egui::pos2(200.0, tab_rect(&output, "table_00").unwrap().center().y);
        let scroll_away = |strip: &mut Strip| {
            strip.frame(vec![
                egui::Event::PointerMoved(over),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(-1500.0, 0.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            strip.settled()
        };
        let output = scroll_away(&mut strip);
        assert!(tab_rect(&output, "table_00").is_none());
        let shown = titles(&output);
        let (stays, closes) = (&shown[1], &shown[3]);
        let place = tab_rect(&output, stays);
        // Closing a tab there leaves the strip there: the tabs before the one closed
        // are where they were, and the tab showing is still out of view.
        let close = tab_rect(&output, closes).unwrap();
        strip.click(
            egui::pos2(close.right() - 19.0, close.center().y),
            egui::PointerButton::Primary,
        );
        assert_eq!(strip.app.strip_tabs().len(), 29);
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[0]));
        let output = strip.settled();
        assert!(tab_rect(&output, closes).is_none());
        assert_eq!(tab_rect(&output, stays), place);
        assert!(tab_rect(&output, "table_00").is_none());
        // So does another width, and pinning another tab.
        strip.width = 900.0;
        let output = strip.settled();
        assert_eq!(tab_rect(&output, stays), place);
        assert!(tab_rect(&output, "table_00").is_none());
        strip
            .app
            .apply_strip_action(tabs[29], StripAction::TogglePin);
        let output = strip.settled();
        assert!(tab_rect(&output, stays).is_some());
        assert!(tab_rect(&output, "table_00").is_none());

        // Scrolled back to it by hand, the tab showing is kept in view again.
        strip.frame(vec![
            egui::Event::PointerMoved(over),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(3000.0, 0.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert_in_full_view(&strip.settled(), "table_00");
        strip.width = 1000.0;
        assert_in_full_view(&strip.settled(), "table_00");

        // Out of view, it comes back when it is itself pinned or unpinned: in a strip
        // this narrow a pinned tab scrolls with the rest.
        strip.width = 400.0;
        strip.settled();
        scroll_away(&mut strip);
        strip
            .app
            .apply_strip_action(tabs[0], StripAction::TogglePin);
        assert_in_full_view(&strip.settled(), "table_00");
        scroll_away(&mut strip);
        strip
            .app
            .apply_strip_action(tabs[0], StripAction::TogglePin);
        assert_in_full_view(&strip.settled(), "table_00");
        // And when another tab shows.
        let output = scroll_away(&mut strip);
        assert!(tab_rect(&output, "table_00").is_none());
        strip.app.activate_strip_tab(tabs[2]);
        assert_in_full_view(&strip.settled(), "table_02");
    }

    #[test]
    fn each_workspace_in_a_window_keeps_its_own_strip_scroll() {
        let mut first = strip();
        for index in 0..30 {
            first.table(&format!("table_{index:02}"));
        }
        let output = first.settled();
        let showing = tab_rect(&output, "table_29").unwrap();
        // A second connection drawn in the same window, showing its first tab.
        let mut second = strip();
        second.ctx = first.ctx.clone();
        second.time = first.time;
        let tabs: Vec<_> = (0..30)
            .map(|index| second.table(&format!("other_{index:02}")))
            .collect();
        second.app.activate_strip_tab(tabs[0]);
        let output = second.settled();
        assert!(tab_rect(&output, "other_00").is_some());
        assert!(tab_rect(&output, "other_29").is_none());
        // Back on the first, its strip is where it was left on the very next frame:
        // nothing is scrolled again.
        first.time = second.time;
        let output = first.frame(vec![]);
        assert_eq!(tab_rect(&output, "table_29"), Some(showing));
        assert!(tab_rect(&output, "table_00").is_none());
        assert_eq!(tab_rect(&first.settled(), "table_29"), Some(showing));
        // And the second kept its own place meanwhile.
        second.time = first.time;
        let output = second.frame(vec![]);
        assert!(tab_rect(&output, "other_00").is_some());
        assert!(tab_rect(&output, "other_29").is_none());
    }

    #[test]
    fn the_all_tabs_button_lists_every_tab_and_switches_to_the_one_chosen() {
        let mut strip = strip();
        let names: Vec<_> = (0..12).map(|index| format!("table_{index:02}")).collect();
        let tabs: Vec<_> = names.iter().map(|name| strip.table(name)).collect();
        let output = strip.settled();
        assert!(tab_rect(&output, "table_00").is_none());
        let all_tabs = tab_rect(&output, "12").unwrap();
        let output = strip.click(all_tabs.center(), egui::PointerButton::Primary);
        for name in &names {
            assert!(text_point(&output, name, true).is_some(), "{name}");
        }
        let row = text_point(&output, "table_00", true).unwrap();
        strip.click(row, egui::PointerButton::Primary);
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[0]));
        let output = strip.settled();
        assert!(tab_rect(&output, "table_00").is_some());
        // The list closed with the choice.
        assert!(text_point(&output, "table_11", true).is_none());
    }

    #[test]
    fn a_long_all_tabs_list_opens_at_the_tab_showing() {
        let mut strip = strip();
        for index in 0..40 {
            strip.table(&format!("table_{index:02}"));
        }
        let output = strip.settled();
        let all_tabs = tab_rect(&output, "40").unwrap();
        strip.click(all_tabs.center(), egui::PointerButton::Primary);
        let output = strip.settled();
        assert!(text_point(&output, "table_39", true).is_some());
        assert!(text_point(&output, "table_00", true).is_none());
        // It is a list of bounded height, not forty rows down the window.
        assert!(text_point(&output, "table_20", true).is_none());
    }

    #[test]
    fn the_all_tabs_list_is_cut_off_clear_of_its_heading() {
        let mut strip = strip();
        for index in 0..40 {
            strip.table(&format!("table_{index:02}"));
        }
        let output = strip.settled();
        let all_tabs = tab_rect(&output, "40").unwrap();
        strip.click(all_tabs.center(), egui::PointerButton::Primary);
        let output = strip.settled();
        // Where the heading's text ends, and where rows scrolled up out of the list
        // stop being drawn.
        let (mut heading, mut rows) = (None, None);
        for clipped in &output.shapes {
            let mut shapes = Vec::new();
            flatten(&clipped.shape, &mut shapes);
            for shape in shapes {
                let egui::Shape::Text(text) = shape else {
                    continue;
                };
                match text.galley.text() {
                    "Open tabs (40)" => {
                        // The heading is a section label, at the size shared with the lists.
                        assert_eq!(
                            text.galley.job.sections[0].format.font_id.size,
                            crate::controls::SECTION_LABEL_SIZE
                        );
                        heading = Some(text.pos.y + text.galley.size().y);
                    }
                    "table_39" if text.pos.y > 36.0 => rows = Some(clipped.clip_rect.top()),
                    _ => {}
                }
            }
        }
        let (heading, rows) = (heading.unwrap(), rows.unwrap());
        // A row half out of view must not run into the heading above the list.
        assert!(rows - heading >= 6.0, "{} between them", rows - heading);
    }

    #[test]
    fn a_few_tabs_keep_their_width_at_the_left_with_the_new_tab_control_after_them() {
        let mut strip = strip();
        strip.width = 1280.0;
        let spacing = ui_spacing(&strip);
        let names = ["alpha", "beta", "gamma"];
        let mut start = None;
        for count in 1..=names.len() {
            let showing = strip.table(names[count - 1]);
            let output = strip.settled();
            let painted = painted_tabs(&output);
            // No count: every tab is in view.
            assert_eq!(
                painted
                    .iter()
                    .map(|(title, _)| title.as_str())
                    .collect::<Vec<_>>(),
                names[..count]
            );
            // The first is at the strip's left end, where it was when it was alone,
            // and each follows the one before it, one gap on.
            let start = *start.get_or_insert(painted[0].1.left());
            assert!(start < 20.0, "{painted:?}");
            for (index, (title, tab)) in painted.iter().enumerate() {
                assert_eq!(tab.width(), WORKSPACE_TAB_WIDTH, "{title}");
                let left = start + index as f32 * (WORKSPACE_TAB_WIDTH + spacing);
                assert!((tab.left() - left).abs() < 0.01, "{title} at {tab:?}");
            }
            // The new-tab control follows the last tab, one gap on.
            let last = painted[count - 1].1;
            let add = new_tab_control(&output);
            assert!(
                (add.left() - last.right() - spacing).abs() < 0.5,
                "{add:?} {painted:?}"
            );
            assert_eq!(add.center().y, last.center().y);
            // The rest of the strip is empty, most of the window here, and does
            // nothing: no tab, no menu.
            assert!(add.right() < 1280.0 - 500.0, "{add:?}");
            let empty = egui::pos2((add.right() + 1280.0) / 2.0, last.center().y);
            for button in [egui::PointerButton::Primary, egui::PointerButton::Secondary] {
                let output = strip.click(empty, button);
                assert_eq!(painted_tabs(&output), painted, "{button:?}");
                assert!(text_point(&output, "Close all", false).is_none());
            }
            double_click(&mut strip, empty);
            assert_eq!(strip.app.strip_tabs().len(), count);
            assert_eq!(strip.app.showing_strip_tab(), Some(showing));
            assert!(strip.app.tabs.iter().all(|tab| !tab.open));
        }
        // No tabs: only the new-tab control, at the strip's left end.
        let mut strip = self::strip();
        strip.width = 1280.0;
        let output = strip.settled();
        assert!(painted_tabs(&output).is_empty());
        assert!(new_tab_control(&output).left() < start.unwrap() + spacing + 0.5);
    }

    #[test]
    fn tabs_narrow_together_once_the_strip_is_full_and_scroll_at_their_narrowest() {
        let mut strip = strip();
        strip.width = 1280.0;
        let spacing = ui_spacing(&strip);
        let mut names = vec!["table_00".to_owned()];
        strip.table(&names[0]);
        // The strip has the same margin at both ends, and its room for tabs ends a
        // gap before the new-tab control's place at the right end.
        let start = tab_rect(&strip.settled(), &names[0]).unwrap().left();
        let end = 1280.0 - start;
        let room = end - start - (24.0 + spacing);
        // How many tabs fit at their full width, and how many at their narrowest.
        let full = (room / (WORKSPACE_TAB_WIDTH + spacing)).floor() as usize;
        let fit = ((room + spacing) / (WORKSPACE_TAB_MIN_WIDTH + spacing)).floor() as usize;
        assert_eq!((full, fit), (5, 9), "in {room} points");
        loop {
            let count = names.len();
            let output = strip.settled();
            let tabs: Vec<_> = names
                .iter()
                .filter_map(|name| tab_rect(&output, name))
                .collect();
            let add = new_tab_control(&output);
            if count > fit {
                // Narrower than readable they do not get: the strip scrolls, with the
                // count after it and the new-tab control at the strip's right end.
                assert!(tabs.len() < count, "{count}");
                for tab in &tabs {
                    assert!((tab.width() - WORKSPACE_TAB_MIN_WIDTH).abs() < 0.01);
                }
                let all_tabs = tab_rect(&output, &count.to_string()).unwrap();
                assert!((add.right() - end).abs() < 0.5, "{add:?}");
                assert!((add.left() - all_tabs.right() - spacing).abs() < 0.5);
                assert_in_full_view(&output, names.last().unwrap());
                break;
            }
            // Every tab is in view, whole, and there is no count.
            assert_eq!(tabs.len(), count);
            assert_eq!(all_tabs_count(&output), None, "{count}");
            for name in &names {
                let (tab, clip) = tab_and_clip(&output, name).unwrap();
                assert!(clip.contains_rect(tab), "{name} at {tab:?} in {clip:?}");
            }
            // They are all as wide as each other: the full width while that fits,
            // and after that an even share of the strip.
            let width = if count <= full {
                WORKSPACE_TAB_WIDTH
            } else {
                room / count as f32 - spacing
            };
            assert!(width >= WORKSPACE_TAB_MIN_WIDTH - 0.01, "{count}: {width}");
            assert_eq!(width < WORKSPACE_TAB_WIDTH, count > full, "{count}");
            for (index, tab) in tabs.iter().enumerate() {
                assert!((tab.width() - width).abs() < 0.01, "{count}: {tab:?}");
                let left = start + index as f32 * (width + spacing);
                assert!((tab.left() - left).abs() < 0.5, "{count}: {tab:?}");
            }
            // The new-tab control follows the last of them, one gap on: at the
            // strip's right end once they share the strip.
            let last = tabs[count - 1];
            assert!((add.left() - last.right() - spacing).abs() < 0.5, "{count}");
            assert_eq!(add.right() > end - spacing - 0.5, count > full, "{count}");
            names.push(format!("table_{count:02}"));
            strip.table(names.last().unwrap());
        }
        assert_eq!(names.len(), fit + 1);

        // Closed back to what fits at the full width, they are that wide again.
        while strip.app.strip_tabs().len() > full {
            let first = strip.app.strip_tabs()[0];
            strip.app.apply_strip_action(first, StripAction::Close);
        }
        let output = strip.settled();
        assert_eq!(all_tabs_count(&output), None);
        let tabs = painted_tabs(&output);
        assert_eq!(tabs.len(), full);
        assert!((tabs[0].1.left() - start).abs() < 0.5, "{tabs:?}");
        for (_, tab) in &tabs {
            assert_eq!(tab.width(), WORKSPACE_TAB_WIDTH);
        }
    }

    /// Where the strip paints this icon at this size, left to right, with its colour.
    fn painted_icons(
        strip: &Strip,
        output: &egui::FullOutput,
        name: &str,
        size: f32,
    ) -> Vec<(egui::Rect, Color32)> {
        let Ok(egui::load::TexturePoll::Ready { texture }) = strip.ctx.try_load_texture(
            &format!("bytes://lucide/{name}.svg"),
            egui::TextureOptions::LINEAR,
            egui::load::SizeHint::Width((size * strip.ctx.pixels_per_point()).ceil() as u32),
        ) else {
            return Vec::new();
        };
        let mut icons: Vec<_> = painted(output)
            .into_iter()
            .filter_map(|shape| match shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture.id => {
                    Some((mesh.calc_bounds(), mesh.vertices[0].color))
                }
                _ => None,
            })
            .filter(|(icon, _)| icon.bottom() < 50.0)
            .collect();
        icons.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
        icons
    }

    /// The icons a tab can show for what it is, and the pin of a pinned tab.
    const TAB_ICONS: [(&str, f32); 4] = [
        ("sheet", 14.0),
        ("eye", 14.0),
        ("file-code", 14.0),
        ("pin", 12.0),
    ];

    /// The one icon painted on the tab: its name, place and colour.
    fn tab_icon(
        strip: &Strip,
        output: &egui::FullOutput,
        title: &str,
    ) -> (&'static str, egui::Rect, Color32) {
        let tab = tab_rect(output, title).unwrap_or_else(|| panic!("no tab {title}"));
        let mut found = Vec::new();
        for (name, size) in TAB_ICONS {
            for (icon, colour) in painted_icons(strip, output, name, size) {
                if tab.contains(icon.center()) {
                    found.push((name, icon, colour));
                }
            }
        }
        assert_eq!(found.len(), 1, "{title}: {found:?}");
        found[0]
    }

    fn object(name: &str, kind: &str) -> Object {
        Object {
            name: name.into(),
            kind: kind.into(),
            schema: None,
            display_name: None,
            foreign_keys: vec![],
            metadata_error: None,
            columns: Vec::new(),
            ddl: String::new(),
        }
    }

    #[test]
    fn a_tab_shows_what_it_is_before_its_title_in_every_theme() {
        for appearance in [
            Appearance::Dark,
            Appearance::Light,
            Appearance::SolarizedDark,
            Appearance::SolarizedLight,
        ] {
            let mut strip = strip();
            strip.width = 1280.0;
            apply_theme(&strip.ctx, appearance);
            strip.app.objects = vec![
                object("orders", "table"),
                object("open_orders", "view"),
                object("order_totals", "materialized view"),
            ];
            let orders = strip.table("orders");
            let open_orders = strip.table("open_orders");
            strip.table("order_totals");
            // A table the sidebar does not list is still a table's tab.
            strip.table("not_listed");
            let pinned = strip.table("pinned");
            strip.app.set_strip_tab_pinned(pinned, true);
            let query = strip.query();
            let visuals = strip.ctx.style().visuals.clone();
            // The tab on screen has the ink of its title: the theme's text colour, or
            // the emphasised tone of a Solarized palette.
            let (quiet, plain) = (visuals.weak_text_color(), workspace_tab_ink(&visuals, true));
            assert_ne!(quiet, plain, "{appearance:?}");
            let kinds = [
                ("orders", "sheet", orders),
                ("open_orders", "eye", open_orders),
                ("SQL Query 1", "file-code", query),
            ];
            for (_, _, showing) in kinds {
                strip.app.activate_strip_tab(showing);
                let output = strip.settled();
                for (title, kind, tab) in [
                    ("orders", "sheet", Some(orders)),
                    ("open_orders", "eye", Some(open_orders)),
                    ("order_totals", "eye", None),
                    ("not_listed", "sheet", None),
                    ("SQL Query 1", "file-code", Some(query)),
                ] {
                    let (name, icon, colour) = tab_icon(&strip, &output, title);
                    assert_eq!(name, kind, "{appearance:?}: {title}");
                    // In the plain text colour on the tab showing, quiet on the rest.
                    assert_eq!(
                        colour,
                        if tab == Some(showing) { plain } else { quiet },
                        "{appearance:?}: {title}"
                    );
                    // At the tab's left end, with the title starting after it.
                    let (tab, left, _, shown) = painted_title(&output, title);
                    assert_eq!(tab.width(), WORKSPACE_TAB_WIDTH);
                    assert_eq!(icon.size(), egui::vec2(14.0, 14.0));
                    assert!((icon.center().x - (tab.left() + 16.0)).abs() < 0.01);
                    assert!((icon.center().y - tab.center().y).abs() < 0.01);
                    assert!((left - (tab.left() + 28.0)).abs() < 0.01, "{title}");
                    assert!(icon.right() < left);
                    assert_eq!(shown, title);
                }
                // A pinned tab keeps its pin there, and shows no other icon.
                let (name, icon, colour) = tab_icon(&strip, &output, "pinned");
                let tab = tab_rect(&output, "pinned").unwrap();
                assert_eq!((name, colour), ("pin", quiet), "{appearance:?}");
                assert!((icon.center().x - (tab.left() + 16.0)).abs() < 0.01);
            }
        }
    }

    #[test]
    fn a_tabs_icon_follows_the_objects_as_they_are_listed() {
        let mut strip = strip();
        strip.table("open_orders");
        strip.table("orders");
        // Tabs restored before the objects are listed: tables, as far as is known.
        let output = strip.settled();
        assert_eq!(tab_icon(&strip, &output, "open_orders").0, "sheet");
        assert_eq!(tab_icon(&strip, &output, "orders").0, "sheet");
        strip.app.objects = vec![object("orders", "table"), object("open_orders", "view")];
        let output = strip.frame(vec![]);
        assert_eq!(tab_icon(&strip, &output, "open_orders").0, "eye");
        assert_eq!(tab_icon(&strip, &output, "orders").0, "sheet");
        // Listed anew, in another order and with the view replaced by a table.
        strip.app.objects = vec![
            object("customers", "table"),
            object("open_orders", "table"),
            object("orders", "view"),
        ];
        let output = strip.frame(vec![]);
        assert_eq!(tab_icon(&strip, &output, "open_orders").0, "sheet");
        assert_eq!(tab_icon(&strip, &output, "orders").0, "eye");
        // Each tab was looked up once for this list, and is not looked up again.
        let found = strip.app.tab_strip_order.tab_objects.found.clone();
        assert_eq!(found.len(), 2);
        assert!(found.contains(&(strip.app.table_tabs[0].id, Some(1))));
        assert!(found.contains(&(strip.app.table_tabs[1].id, Some(2))));
        strip.settled();
        assert_eq!(strip.app.tab_strip_order.tab_objects.found, found);
    }

    #[test]
    fn the_close_control_ends_a_tab_at_its_full_width_and_at_its_narrowest() {
        for (count, width) in [(3, WORKSPACE_TAB_WIDTH), (12, WORKSPACE_TAB_MIN_WIDTH)] {
            let mut strip = strip();
            strip.width = 1280.0;
            let tabs: Vec<_> = (0..count)
                .map(|index| strip.table(&format!("table_{index:02}")))
                .collect();
            strip.app.activate_strip_tab(tabs[0]);
            let output = strip.settled();
            let tab = tab_rect(&output, "table_01").unwrap();
            assert!((tab.width() - width).abs() < 0.01, "{tab:?}");
            // Its cross is at the tab's right end, clear of the title.
            let crosses = painted_icons(&strip, &output, "x", 12.0);
            let (cross, _) = crosses
                .iter()
                .find(|(cross, _)| tab.contains(cross.center()))
                .expect("the close control");
            assert!((cross.center().x - (tab.right() - 19.0)).abs() < 0.01);
            assert!((cross.center().y - tab.center().y).abs() < 0.01);
            let (_, _, title_ends, _) = painted_title(&output, "table_01");
            assert!(title_ends < cross.left(), "{title_ends} {cross:?}");
            strip.click(cross.center(), egui::PointerButton::Primary);
            assert_eq!(strip.app.strip_tabs().len(), count - 1);
            assert!(!strip.app.strip_tabs().contains(&tabs[1]));
            // A middle click anywhere on a tab closes it as well.
            let output = strip.settled();
            let tab = tab_rect(&output, "table_02").unwrap();
            strip.click(tab.center(), egui::PointerButton::Middle);
            assert_eq!(strip.app.strip_tabs().len(), count - 2);
            assert!(!strip.app.strip_tabs().contains(&tabs[2]));
        }
    }

    /// Whether the title on the strip tab is painted in italics.
    fn italic(output: &egui::FullOutput, title: &str) -> bool {
        painted(output)
            .into_iter()
            .find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.text() == title && text.pos.y < 36.0 => {
                    Some(text.galley.job.sections[0].format.italics)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no tab {title}"))
    }

    #[test]
    fn a_preview_and_a_tab_with_unsaved_changes_keep_their_marks_after_the_icon() {
        let mut strip = strip();
        strip.table("kept");
        strip.app.prepare_table("preview".into());
        strip.app.table_loaded = true;
        let output = strip.settled();
        // A preview's title is in italics, a kept tab's is not.
        assert!(italic(&output, "preview") && !italic(&output, "kept"));
        for title in ["preview", "kept"] {
            let (tab, left, ..) = painted_title(&output, title);
            assert!((left - (tab.left() + 28.0)).abs() < 0.01, "{title}");
            assert_eq!(tab_icon(&strip, &output, title).0, "sheet");
        }
        // Unsaved changes put the dot where the title started, after the icon, and
        // the title after the dot. The tab is kept with them.
        strip.stage_insert("preview");
        let output = strip.settled();
        assert_eq!(unsaved(&output), ["preview"]);
        let (tab, left, _, shown) = painted_title(&output, "preview");
        assert_eq!(shown, "preview");
        let dot = unsaved_dots(&output)[0].0;
        assert!((dot.x - (tab.left() + 28.0)).abs() < 0.01, "{dot:?}");
        assert!((left - (tab.left() + 34.5)).abs() < 0.01);
        assert_eq!(tab_icon(&strip, &output, "preview").0, "sheet");
        assert!(!italic(&output, "preview"));

        // A double-click on a preview keeps it: its title is upright from then on.
        let mut strip = self::strip();
        strip.app.prepare_table("preview".into());
        strip.app.table_loaded = true;
        let output = strip.settled();
        assert!(italic(&output, "preview"));
        double_click(&mut strip, tab_rect(&output, "preview").unwrap().center());
        assert!(!italic(&strip.settled(), "preview"));
    }

    /// The dots for unsaved changes painted in the strip, left to right, with their
    /// colour.
    fn unsaved_dots(output: &egui::FullOutput) -> Vec<(egui::Pos2, Color32)> {
        let mut dots: Vec<_> = painted(output)
            .into_iter()
            .filter_map(|shape| match shape {
                egui::Shape::Circle(dot) if dot.center.y < 36.0 => {
                    assert_eq!(dot.radius, WORKSPACE_TAB_UNSAVED_DOT_RADIUS);
                    Some((dot.center, dot.fill))
                }
                _ => None,
            })
            .collect();
        dots.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        dots
    }

    /// The titles of the strip tabs drawn with the dot for unsaved changes.
    fn unsaved(output: &egui::FullOutput) -> Vec<String> {
        let dots = unsaved_dots(output);
        painted_tabs(output)
            .into_iter()
            .filter(|(_, tab)| dots.iter().any(|(dot, _)| tab.contains(*dot)))
            .map(|(title, _)| title)
            .collect()
    }

    /// The fill and outline of the tab-shaped background at `rect`.
    fn tab_shape(output: &egui::FullOutput, rect: egui::Rect) -> (Color32, Stroke) {
        painted(output)
            .into_iter()
            .find_map(|shape| match shape {
                egui::Shape::Rect(shape) if shape.rect == rect => Some((shape.fill, shape.stroke)),
                _ => None,
            })
            .unwrap()
    }

    /// `above` as it is seen over `below`: laid over it with its own opacity.
    fn over(above: Color32, below: Color32) -> Color32 {
        let through = (255 - above.a()) as f32 / 255.0;
        let channel = |above: u8, below: u8| (above as f32 + below as f32 * through).round() as u8;
        Color32::from_rgb(
            channel(above.r(), below.r()),
            channel(above.g(), below.g()),
            channel(above.b(), below.b()),
        )
    }

    /// The contrast of two opaque colours, as a ratio of relative luminances.
    fn contrast(one: Color32, other: Color32) -> f32 {
        let luminance = |color: Color32| {
            let linear = |channel: u8| {
                let channel = channel as f32 / 255.0;
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
        };
        let (one, other) = (luminance(one), luminance(other));
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    #[test]
    fn a_tab_that_is_not_on_screen_has_no_fill_and_quieter_ink_in_every_theme() {
        for (appearance, strip_fill) in [
            (Appearance::Dark, Some(Color32::from_rgb(48, 48, 48))),
            (Appearance::Light, Some(Color32::from_rgb(226, 228, 231))),
            (Appearance::SolarizedDark, None),
            (Appearance::SolarizedLight, None),
        ] {
            let mut strip = strip();
            strip.width = 1280.0;
            apply_theme(&strip.ctx, appearance);
            let visuals = strip.ctx.style().visuals.clone();
            let strip_fill = strip_fill.unwrap_or(visuals.faint_bg_color);
            let solarized = appearance.solarized();
            let pinned = strip.table("pinned");
            strip.app.set_strip_tab_pinned(pinned, true);
            strip.table("orders");
            strip.query();
            let showing = strip.table("customers");
            let output = strip.settled();

            // The tab on screen has a fill of its own and an outline, and stands
            // out from the strip by both.
            let on_screen = tab_rect(&output, "customers").unwrap();
            let (fill, outline) = tab_shape(&output, on_screen);
            assert_eq!(fill.a(), 255, "{appearance:?}");
            assert_ne!(fill, strip_fill, "{appearance:?}");
            assert_eq!(outline.width, 1.0);
            assert!(
                contrast(outline.color, strip_fill) >= 1.4,
                "{appearance:?}: {}",
                contrast(outline.color, strip_fill)
            );
            // Its title has the full strength of the theme's text.
            let ink = text_colour(&output, "customers").unwrap();
            assert_eq!(
                ink,
                if solarized {
                    visuals.strong_text_color()
                } else {
                    visuals.text_color()
                },
                "{appearance:?}"
            );
            assert_eq!(ink.a(), 255);
            let strongest = contrast(ink, fill);
            assert!(strongest >= 4.5, "{appearance:?}: {strongest}");
            assert_eq!(tab_icon(&strip, &output, "customers").2, ink);

            // The others have none, pinned or not: the strip shows through.
            for title in ["pinned", "orders", "SQL Query 1"] {
                let tab = tab_rect(&output, title).unwrap();
                assert_eq!(
                    tab_shape(&output, tab),
                    (Color32::TRANSPARENT, Stroke::NONE),
                    "{appearance:?}: {title}"
                );
                // Their titles are quieter than the one on screen, and still read
                // on the bare strip: 4.5 to 1, or all the palette's body text has.
                let quiet = over(text_colour(&output, title).unwrap(), strip_fill);
                let reads = contrast(quiet, strip_fill);
                assert!(
                    reads < contrast(ink, strip_fill),
                    "{appearance:?}: {title} {reads}"
                );
                if solarized {
                    assert_eq!(quiet, visuals.text_color(), "{appearance:?}: {title}");
                } else {
                    assert!(reads >= 4.5, "{appearance:?}: {title} {reads}");
                    assert_ne!(quiet, visuals.text_color());
                }
                // Their icons are quieter still, as they were.
                assert_eq!(
                    tab_icon(&strip, &output, title).2,
                    visuals.weak_text_color(),
                    "{appearance:?}: {title}"
                );
            }

            // Under the pointer a tab gets a light fill: not the strip's, and not
            // the fill of the tab on screen. Its title still reads on it.
            let orders = tab_rect(&output, "orders").unwrap();
            strip.frame(vec![egui::Event::PointerMoved(orders.center())]);
            let output = strip.frame(vec![]);
            let (light, outline) = tab_shape(&output, orders);
            assert_eq!(light.a(), 255, "{appearance:?}");
            assert!(light != strip_fill && light != fill, "{appearance:?}");
            assert_eq!(outline, Stroke::NONE);
            let reads = contrast(over(text_colour(&output, "orders").unwrap(), light), light);
            assert!(
                reads >= if solarized { 3.5 } else { 4.5 },
                "{appearance:?}: {reads}"
            );
            // Over its close control it is still under the pointer.
            let close = egui::pos2(orders.right() - 19.0, orders.center().y);
            strip.frame(vec![egui::Event::PointerMoved(close)]);
            assert_eq!(tab_shape(&strip.frame(vec![]), orders).0, light);
            // The pointer gone, the fill goes; the tab on screen keeps its own.
            strip.frame(vec![egui::Event::PointerGone]);
            let output = strip.frame(vec![]);
            assert_eq!(tab_shape(&output, orders).0, Color32::TRANSPARENT);
            assert_eq!(tab_shape(&output, on_screen).0, fill);
            assert_eq!(strip.app.showing_strip_tab(), Some(showing));
        }
    }

    #[test]
    fn neighbours_with_no_fill_are_told_apart_by_a_hairline() {
        let mut strip = strip();
        strip.width = 1280.0;
        let spacing = ui_spacing(&strip);
        let names = ["alpha", "beta", "gamma", "delta", "epsilon"];
        let tabs = names.map(|name| strip.table(name));
        strip.app.set_strip_tab_pinned(tabs[0], true);
        strip.app.set_strip_tab_pinned(tabs[1], true);
        // Pinned alpha and beta, the divider, then gamma, delta and epsilon.
        let gaps = |output: &egui::FullOutput| -> Vec<(&str, &str)> {
            let lines = hairlines(output);
            let found: Vec<_> = names
                .windows(2)
                .filter(|pair| {
                    let (before, after) = (
                        tab_rect(output, pair[0]).unwrap(),
                        tab_rect(output, pair[1]).unwrap(),
                    );
                    lines
                        .iter()
                        .any(|x| *x > before.right() && *x < after.left())
                })
                .map(|pair| (pair[0], pair[1]))
                .collect();
            // Each hairline is in the middle of a gap between two tabs.
            assert_eq!(found.len(), lines.len(), "{lines:?}");
            found
        };
        // The last tab is on screen: no hairline beside it, none where the divider
        // is, and none before the first tab or after the last.
        let output = strip.settled();
        assert_eq!(gaps(&output), [("alpha", "beta"), ("gamma", "delta")]);
        assert_eq!(dividers(&output).len(), 1);
        let (alpha, beta) = (
            tab_rect(&output, "alpha").unwrap(),
            tab_rect(&output, "beta").unwrap(),
        );
        let line = hairlines(&output)[0];
        assert_eq!(line, alpha.right() + spacing / 2.0 - 0.5);
        assert!(line < beta.left());
        // A pinned tab on screen: none beside that one either.
        strip.app.activate_strip_tab(tabs[1]);
        let output = strip.settled();
        assert_eq!(gaps(&output), [("gamma", "delta"), ("delta", "epsilon")]);
        strip.app.activate_strip_tab(tabs[0]);
        let output = strip.settled();
        assert_eq!(gaps(&output), [("gamma", "delta"), ("delta", "epsilon")]);
        // Nor beside the tab under the pointer.
        let delta = tab_rect(&output, "delta").unwrap();
        strip.frame(vec![egui::Event::PointerMoved(delta.center())]);
        let output = strip.frame(vec![]);
        assert!(gaps(&output).is_empty(), "{:?}", gaps(&output));
        let epsilon = tab_rect(&output, "epsilon").unwrap();
        strip.frame(vec![egui::Event::PointerMoved(epsilon.center())]);
        assert_eq!(gaps(&strip.frame(vec![])), [("gamma", "delta")]);

        // While the strip scrolls, between the tabs in view; the count has no fill
        // of its own either, until the pointer is on it.
        let mut strip = self::strip();
        let tabs: Vec<_> = (0..30)
            .map(|index| strip.table(&format!("table_{index:02}")))
            .collect();
        strip.app.activate_strip_tab(tabs[0]);
        let output = strip.settled();
        let in_view = titles(&output).len();
        // Every gap between two of them but the one after the tab on screen.
        assert_eq!(hairlines(&output).len(), in_view - 2, "{in_view} in view");
        let count = tab_rect(&output, "30").unwrap();
        assert_eq!(tab_shape(&output, count).0, Color32::TRANSPARENT);
        strip.frame(vec![egui::Event::PointerMoved(count.center())]);
        assert_ne!(
            tab_shape(&strip.frame(vec![]), count).0,
            Color32::TRANSPARENT
        );
    }

    /// The two scroll arrows, left then right, when they are drawn: where each is and
    /// the colour of its chevron.
    fn scroll_arrows(
        strip: &Strip,
        output: &egui::FullOutput,
    ) -> Option<[(egui::Rect, Color32); 2]> {
        let left = painted_icons(strip, output, "chevron-left", 18.0);
        let right = painted_icons(strip, output, "chevron-right", 18.0);
        assert_eq!(left.len(), right.len());
        assert!(left.len() <= 1, "{left:?}");
        let control = |(icon, colour): (egui::Rect, Color32)| {
            (
                egui::Rect::from_center_size(icon.center(), egui::Vec2::splat(24.0)),
                colour,
            )
        };
        Some([control(*left.first()?), control(right[0])])
    }

    /// Where the tab stands in the scrolling part of the strip, in points from the
    /// left end of what is in view.
    fn scrolled_to(output: &egui::FullOutput, title: &str) -> Option<f32> {
        tab_and_clip(output, title).map(|(tab, clip)| tab.left() - clip.left())
    }

    #[test]
    fn scroll_arrows_stand_before_the_count_while_the_tabs_do_not_all_fit() {
        let mut strip = strip();
        let spacing = ui_spacing(&strip);
        let mut names = Vec::new();
        // None while every tab is in view.
        let output = loop {
            names.push(format!("table_{:02}", names.len()));
            strip.table(names.last().unwrap());
            let output = strip.settled();
            if all_tabs_count(&output).is_some() {
                break output;
            }
            assert!(scroll_arrows(&strip, &output).is_none(), "{}", names.len());
        };
        // With the count come the two arrows: after the tabs, before the count and
        // the new-tab control, a gap between each.
        let [(back, _), (forward, _)] = scroll_arrows(&strip, &output).expect("the arrows");
        let count = tab_rect(&output, &names.len().to_string()).unwrap();
        let add = new_tab_control(&output);
        let (_, scrolling) = tab_and_clip(&output, names.last().unwrap()).unwrap();
        assert!(scrolling.right() <= back.left(), "{scrolling:?} {back:?}");
        assert!((forward.left() - back.right() - spacing).abs() < 0.5);
        assert!((count.left() - forward.right() - spacing).abs() < 0.5);
        assert!((add.left() - count.right() - spacing).abs() < 0.5);
        assert_eq!(back.center().y, add.center().y);
        // The tab on screen is whole in what is left of the strip.
        assert_in_full_view(&output, names.last().unwrap());
        // They go with the count when the tabs fit again.
        let first = strip.app.strip_tabs()[0];
        strip.app.apply_strip_action(first, StripAction::Close);
        let output = strip.settled();
        assert_eq!(all_tabs_count(&output), None);
        assert!(scroll_arrows(&strip, &output).is_none());
    }

    #[test]
    fn a_scroll_arrow_moves_the_strip_one_tab_and_is_dimmed_at_its_end() {
        let mut strip = strip();
        let spacing = ui_spacing(&strip);
        let step = WORKSPACE_TAB_MIN_WIDTH + spacing;
        let tabs: Vec<_> = (0..12)
            .map(|index| strip.table(&format!("table_{index:02}")))
            .collect();
        strip.app.activate_strip_tab(tabs[0]);
        let output = strip.settled();
        let [(back, dimmed), (forward, plain)] = scroll_arrows(&strip, &output).unwrap();
        // At the start there is nothing to the left: that arrow is dimmed, and a
        // click on it does nothing.
        let live = |ink: Color32| ink.a() == 255;
        assert!(!live(dimmed) && live(plain), "{dimmed:?} {plain:?}");
        let start = scrolled_to(&output, "table_00").unwrap();
        strip.click(back.center(), egui::PointerButton::Primary);
        assert_eq!(scrolled_to(&strip.settled(), "table_00"), Some(start));

        // A click on the other moves the strip one tab along; the tab on screen is
        // not brought back, as after a turn of the wheel.
        strip.click(forward.center(), egui::PointerButton::Primary);
        let output = strip.settled();
        let moved = scrolled_to(&output, "table_01").unwrap();
        assert!((moved - start).abs() < 0.5, "{moved} {start}");
        assert!(tab_rect(&output, "table_00").is_none());
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[0]));
        // Both arrows are live in the middle of the strip.
        let [(_, back_ink), (_, forward_ink)] = scroll_arrows(&strip, &output).unwrap();
        assert!(live(back_ink) && live(forward_ink));
        // Two clicks before the strip has come to rest are two tabs.
        for _ in 0..2 {
            strip.frame(Strip::button(forward.center(), true));
            strip.frame(Strip::button(forward.center(), false));
            assert!(strip.app.tab_strip_order.scroll_to.is_some());
        }
        let output = strip.settled();
        let moved = scrolled_to(&output, "table_03").unwrap();
        assert!((moved - start).abs() < 0.5, "{moved} {start}");
        // The strip stays where the arrows left it when it is laid out anew.
        strip
            .app
            .apply_strip_action(tabs[11], StripAction::TogglePin);
        strip
            .app
            .apply_strip_action(tabs[11], StripAction::TogglePin);
        let output = strip.settled();
        assert!(tab_rect(&output, "table_00").is_none());
        assert!(scrolled_to(&output, "table_03").is_some());

        // Back by one.
        strip.click(back.center(), egui::PointerButton::Primary);
        let output = strip.settled();
        let moved = scrolled_to(&output, "table_02").unwrap();
        assert!((moved - start).abs() < 0.5, "{moved} {start}");
        // To the end: the last tab is whole in view and the arrow to the right is
        // dimmed there. A click more changes nothing.
        let mut clicks = 0;
        loop {
            let output = strip.settled();
            let [_, (_, ink)] = scroll_arrows(&strip, &output).unwrap();
            if !live(ink) {
                break;
            }
            strip.click(forward.center(), egui::PointerButton::Primary);
            clicks += 1;
            assert!(clicks < 12, "the strip never reached its end");
        }
        let output = strip.settled();
        assert_in_full_view(&output, "table_11");
        let end = scrolled_to(&output, "table_11").unwrap();
        strip.click(forward.center(), egui::PointerButton::Primary);
        let output = strip.settled();
        assert_eq!(scrolled_to(&output, "table_11"), Some(end));
        let [(_, back_ink), (_, forward_ink)] = scroll_arrows(&strip, &output).unwrap();
        assert!(live(back_ink) && !live(forward_ink));
        // One tab is `step` wide with its gap, and the strip moved by whole tabs.
        assert!(step > 100.0);

        // The tab that comes on screen is still brought into view, arrows or not.
        strip.app.activate_strip_tab(tabs[1]);
        assert_in_full_view(&strip.settled(), "table_01");
        // And the frames after it rest: the arrows leave nothing running.
        let output = strip.settled();
        assert_eq!(strip.app.tab_strip_order.scroll_to, None);
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                > std::time::Duration::from_secs(1)
        );
    }

    impl Strip {
        /// The primary button goes down at `pos`, well after any earlier click.
        fn press(&mut self, pos: egui::Pos2) -> egui::FullOutput {
            self.time += 2.0;
            self.frame(Strip::button(pos, true))
        }

        /// The pointer moves to `pos` with whatever is held.
        fn carry(&mut self, pos: egui::Pos2) -> egui::FullOutput {
            self.frame(vec![egui::Event::PointerMoved(pos)])
        }

        fn release(&mut self, pos: egui::Pos2) -> egui::FullOutput {
            self.frame(Strip::button(pos, false))
        }

        /// The tab being carried along the strip.
        fn carried(&self) -> Option<StripTab> {
            self.app.tab_strip_order.drag.as_ref().map(|drag| drag.tab)
        }
    }

    /// Where in what the frame painted the tab's shape is: a tab painted later is
    /// above the ones painted before it.
    fn painted_at(output: &egui::FullOutput, title: &str) -> usize {
        let tab = tab_rect(output, title).unwrap_or_else(|| panic!("no tab {title}"));
        painted(output)
            .into_iter()
            .position(|shape| matches!(shape, egui::Shape::Rect(shape) if shape.rect == tab))
            .unwrap()
    }

    #[test]
    fn a_carried_tabs_gap_is_the_same_by_rule_and_by_arithmetic() {
        let (width, spacing) = (128.0, 8.0);
        let step = width + spacing;
        for others in 0..6 {
            let middles = || (0..others).map(|other| other as f32 * step + width / 2.0);
            for before in 0..=others {
                for tenth in -400..9000 {
                    let at = tenth as f32 / 10.0;
                    assert_eq!(
                        workspace_tab_gap_among_equals(before, at, width, spacing, others),
                        workspace_tab_gap(before, at, spacing, middles()),
                        "{others} others, from {before}, at {at}"
                    );
                }
            }
        }
        // A tab standing in its own place stays there, wherever that is.
        for place in 0..5 {
            let at = place as f32 * step;
            assert_eq!(
                workspace_tab_gap_among_equals(place, at, width, spacing, 4),
                place
            );
            // It takes the next place once it covers more than half of the tab there,
            // and gives it back only when it is clear of that half by the gap.
            if place < 4 {
                let brink = at + step - width / 2.0;
                let gap = |from, at| workspace_tab_gap_among_equals(from, at, width, spacing, 4);
                assert_eq!(gap(place, brink), place);
                assert_eq!(gap(place, brink + 0.1), place + 1);
                assert_eq!(gap(place + 1, brink - spacing + 0.1), place + 1);
                assert_eq!(gap(place + 1, brink - spacing - 0.1), place);
            }
        }
    }

    #[test]
    fn a_tab_is_carried_along_the_strip_and_the_others_make_room_for_it() {
        let mut strip = strip();
        strip.width = 1280.0;
        let spacing = ui_spacing(&strip);
        let step = WORKSPACE_TAB_WIDTH + spacing;
        let names = ["alpha", "beta", "gamma", "delta", "epsilon"];
        let tabs = names.map(|name| strip.table(name));
        let output = strip.settled();
        let start = tab_rect(&output, "alpha").unwrap().left();
        let home = tab_rect(&output, "beta").unwrap();
        let on_screen = tab_shape(&output, tab_rect(&output, "epsilon").unwrap());
        // The seat each tab but the carried one is drawn in, and the seat left empty.
        let seats = |output: &egui::FullOutput| -> (Vec<(&str, usize)>, usize) {
            let seated: Vec<_> = names
                .iter()
                .filter(|name| **name != "beta")
                .map(|name| {
                    let tab = tab_rect(output, name).unwrap();
                    assert_eq!(tab.width(), WORKSPACE_TAB_WIDTH);
                    let seat = (tab.left() - start) / step;
                    assert!((seat - seat.round()).abs() < 0.01, "{name} at {tab:?}");
                    (*name, seat.round() as usize)
                })
                .collect();
            let gap = (0..5)
                .find(|seat| seated.iter().all(|(_, taken)| taken != seat))
                .unwrap();
            (seated, gap)
        };

        // Pressed, and moved less than a click allows: nothing is carried.
        let grab = egui::vec2(60.0, 0.0);
        let press = home.left_center() + grab;
        strip.press(press);
        let output = strip.carry(press + egui::vec2(4.0, 0.0));
        assert_eq!(strip.carried(), None);
        assert_eq!(tab_rect(&output, "beta"), Some(home));
        // It has the light fill of a tab under the pointer, no more.
        assert_ne!(tab_shape(&output, home), on_screen);
        assert_eq!(tab_shape(&output, home).1, Stroke::NONE);

        // Moved further, the tab follows the pointer from where it was taken hold
        // of, with the fill of the tab on screen, painted above the others.
        let mut gaps = Vec::new();
        for moved in (10..=440).step_by(10) {
            let pointer = press + egui::vec2(moved as f32, 0.0);
            strip.carry(pointer);
            let output = strip.carry(pointer);
            assert_eq!(strip.carried(), Some(tabs[1]), "moved {moved}");
            let carried = tab_rect(&output, "beta").unwrap();
            assert!(
                (carried.left() - (pointer.x - grab.x)).abs() < 0.01,
                "moved {moved}: {carried:?}"
            );
            assert_eq!(carried.top(), home.top());
            assert_eq!(tab_shape(&output, carried), on_screen, "moved {moved}");
            for name in names.iter().filter(|name| **name != "beta") {
                assert!(painted_at(&output, "beta") > painted_at(&output, name));
            }
            // The others stand in the seats around one gap, in their order, and the
            // gap is where the carried tab is: it lands under itself.
            let (seated, gap) = seats(&output);
            assert!(
                seated.windows(2).all(|pair| pair[0].1 < pair[1].1),
                "{seated:?}"
            );
            let landing = start + gap as f32 * step;
            assert!(
                (carried.left() - landing).abs() <= step - WORKSPACE_TAB_WIDTH / 2.0,
                "moved {moved}: gap {gap}, carried at {carried:?}"
            );
            gaps.push(gap);
            // Carrying a tab shows none: the tab on screen is the one it was.
            assert_eq!(strip.app.showing_strip_tab(), Some(tabs[4]));
            assert_eq!(strip.app.strip_tabs(), tabs);
        }
        // The gap went from the tab's own seat to the third after it, a seat at a
        // time, each once the carried tab covered more than half of the tab there.
        assert_eq!(gaps.first(), Some(&1));
        assert_eq!(gaps.last(), Some(&3));
        assert!(
            gaps.windows(2)
                .all(|pair| pair[1] == pair[0] || pair[1] == pair[0] + 1)
        );
        let moved_when = |gap: usize| 10 + 10 * gaps.iter().position(|at| *at == gap).unwrap();
        assert_eq!(moved_when(2), 110);
        assert_eq!(moved_when(3), 320);

        // Let go, it lands in the gap. Nothing else moved, and nothing was shown.
        let output = strip.release(press + egui::vec2(440.0, 0.0));
        assert_eq!(strip.carried(), None);
        assert_eq!(
            strip.app.strip_tabs(),
            [tabs[0], tabs[2], tabs[3], tabs[1], tabs[4]]
        );
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[4]));
        let order = ["alpha", "gamma", "delta", "beta", "epsilon"];
        // On the frame it is let go, the strip is drawn with it there.
        assert_eq!(titles(&output), order);
        strip.frame(vec![egui::Event::PointerGone]);
        let output = strip.settled();
        assert_eq!(titles(&output), order);
        for (seat, name) in order.iter().enumerate() {
            let tab = tab_rect(&output, name).unwrap();
            assert!((tab.left() - (start + seat as f32 * step)).abs() < 0.01);
        }
        assert_eq!(
            tab_shape(&output, tab_rect(&output, "beta").unwrap()).0,
            Color32::TRANSPARENT
        );

        // Carried back to the left, past two tabs, to the first place.
        let home = tab_rect(&output, "beta").unwrap();
        let press = home.center();
        strip.press(press);
        let mut gaps = Vec::new();
        for moved in (20..=700).step_by(20) {
            let pointer = press - egui::vec2(moved as f32, 0.0);
            let output = [strip.carry(pointer), strip.carry(pointer)]
                .into_iter()
                .last()
                .unwrap();
            // It does not leave the tabs: at the strip's left end it stops.
            let carried = tab_rect(&output, "beta").unwrap();
            assert!(carried.left() >= start - 0.01, "moved {moved}: {carried:?}");
            let others: Vec<_> = order
                .iter()
                .filter(|name| **name != "beta")
                .map(|name| ((tab_rect(&output, name).unwrap().left() - start) / step).round())
                .collect();
            gaps.push(
                (0..5)
                    .find(|seat| !others.contains(&(*seat as f32)))
                    .unwrap(),
            );
        }
        assert_eq!((gaps.first(), gaps.last()), (Some(&3), Some(&0)));
        assert!(
            gaps.windows(2)
                .all(|pair| pair[1] == pair[0] || pair[1] + 1 == pair[0])
        );
        strip.release(press - egui::vec2(700.0, 0.0));
        assert_eq!(
            strip.app.strip_tabs(),
            [tabs[1], tabs[0], tabs[2], tabs[3], tabs[4]]
        );
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[4]));
        // The order the strip has is the order of everything that follows it.
        strip.app.navigate_workspace_tab(true);
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[1]));
        strip.app.navigate_workspace_tab(true);
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[0]));
        let order = ["beta", "alpha", "gamma", "delta", "epsilon"];
        strip.width = 420.0;
        assert_eq!(strip.all_tabs_list(&order), order);
        strip.menu("alpha", "Close tabs to the right");
        assert_eq!(strip.titles(), ["beta", "alpha"]);
    }

    #[test]
    fn a_tab_is_carried_among_the_tabs_of_its_kind_and_not_past_the_divider() {
        let mut strip = strip();
        strip.width = 1280.0;
        let names = ["one", "two_longer", "three", "alpha", "beta", "gamma"];
        let tabs = names.map(|name| strip.table(name));
        for tab in &tabs[..3] {
            strip.app.set_strip_tab_pinned(*tab, true);
        }
        strip.app.activate_strip_tab(tabs[5]);
        let output = strip.settled();
        let rects = names.map(|name| tab_rect(&output, name).unwrap());
        let divider = dividers(&output)[0];

        // A pinned tab carried to the right end of the window stops at the end of
        // the pinned tabs: the others close up before it, each as wide as it was.
        let press = rects[0].center();
        strip.press(press);
        let mut output = strip.carry(press + egui::vec2(20.0, 0.0));
        for x in (40..=1100).step_by(40) {
            output = strip.carry(press + egui::vec2(x as f32, 0.0));
            let carried = tab_rect(&output, "one").unwrap();
            assert!(carried.right() <= rects[2].right() + 0.01, "{carried:?}");
            assert_eq!(carried.width(), rects[0].width());
            assert_eq!(dividers(&output), [divider]);
        }
        assert_eq!(strip.carried(), Some(tabs[0]));
        let carried = tab_rect(&output, "one").unwrap();
        assert!((carried.right() - rects[2].right()).abs() < 0.01);
        let (second, third) = (
            tab_rect(&output, "two_longer").unwrap(),
            tab_rect(&output, "three").unwrap(),
        );
        assert_eq!(second.left(), rects[0].left());
        assert_eq!(second.width(), rects[1].width());
        assert_eq!(third.left(), second.right() + ui_spacing(&strip));
        assert_eq!(third.width(), rects[2].width());
        // The tabs past the divider did not move.
        for (name, rect) in names.iter().zip(&rects).skip(3) {
            assert_eq!(tab_rect(&output, name), Some(*rect));
        }
        strip.release(press + egui::vec2(1100.0, 0.0));
        assert_eq!(
            strip.app.strip_tabs(),
            [tabs[1], tabs[2], tabs[0], tabs[3], tabs[4], tabs[5]]
        );
        assert!(tabs[..3].iter().all(|tab| strip.app.strip_tab_pinned(*tab)));
        assert!(
            tabs[3..]
                .iter()
                .all(|tab| !strip.app.strip_tab_pinned(*tab))
        );
        // Back one place among the pinned tabs: past the tab before it.
        let output = strip.settled();
        let home = tab_rect(&output, "one").unwrap();
        let before = tab_rect(&output, "three").unwrap();
        strip.press(home.center());
        let to = egui::pos2(before.center().x - 10.0, home.center().y);
        strip.carry(to);
        strip.carry(to);
        strip.release(to);
        assert_eq!(
            strip.app.strip_tabs(),
            [tabs[1], tabs[0], tabs[2], tabs[3], tabs[4], tabs[5]]
        );

        // A tab that is not pinned carried to the left end of the window stops at
        // the first place after the divider.
        let output = strip.settled();
        let pinned: Vec<_> = names[..3]
            .iter()
            .map(|name| tab_rect(&output, name).unwrap())
            .collect();
        let press = rects[5].center();
        let end = egui::pos2(5.0, press.y);
        strip.press(press);
        let mut output = strip.carry(press - egui::vec2(20.0, 0.0));
        for step in 1..=30 {
            output = strip.carry(press.lerp(end, step as f32 / 30.0));
            let carried = tab_rect(&output, "gamma").unwrap();
            assert!(carried.left() >= rects[3].left() - 0.01, "{carried:?}");
        }
        assert_eq!(tab_rect(&output, "gamma"), Some(rects[3]));
        assert_eq!(tab_rect(&output, "alpha"), Some(rects[4]));
        assert_eq!(tab_rect(&output, "beta"), Some(rects[5]));
        for (name, rect) in names[..3].iter().zip(&pinned) {
            assert_eq!(tab_rect(&output, name), Some(*rect));
        }
        strip.release(end);
        assert_eq!(
            strip.app.strip_tabs(),
            [tabs[1], tabs[0], tabs[2], tabs[5], tabs[3], tabs[4]]
        );
        assert!(!strip.app.strip_tab_pinned(tabs[5]));
        // The tab on screen was carried, and is still the tab on screen.
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[5]));
    }

    #[test]
    fn a_click_a_double_click_and_the_close_control_carry_nothing() {
        let mut strip = strip();
        strip.width = 1280.0;
        let alpha = strip.table("alpha");
        let preview = strip.preview("orders");
        let beta = strip.query();
        let order = [alpha, preview, beta];
        let output = strip.settled();
        let tab = tab_rect(&output, "alpha").unwrap();
        // A click shows the tab, a few points of movement between press and release
        // included.
        strip.press(tab.center());
        assert_eq!(strip.carried(), None);
        strip.carry(tab.center() + egui::vec2(3.0, 0.0));
        strip.release(tab.center() + egui::vec2(3.0, 0.0));
        assert_eq!(strip.carried(), None);
        assert_eq!(strip.app.showing_strip_tab(), Some(alpha));
        assert_eq!(strip.app.strip_tabs(), order);
        // A double-click keeps a preview.
        assert_eq!(strip.kept("orders"), Some(false));
        let orders = tab_rect(&strip.settled(), "orders").unwrap();
        double_click(&mut strip, orders.center());
        assert_eq!(strip.kept("orders"), Some(true));
        assert_eq!(strip.carried(), None);
        assert_eq!(strip.app.strip_tabs(), order);
        // A press on the close control that turns into a drag neither carries the
        // tab nor closes it; let go on the control without moving, it closes it.
        let output = strip.settled();
        let tab = tab_rect(&output, "orders").unwrap();
        let close = egui::pos2(tab.right() - 19.0, tab.center().y);
        strip.press(close);
        for moved in [10.0, 40.0, 120.0] {
            let output = strip.carry(close + egui::vec2(moved, 0.0));
            assert_eq!(strip.carried(), None);
            assert_eq!(tab_rect(&output, "orders"), Some(tab));
        }
        strip.release(close + egui::vec2(120.0, 0.0));
        assert_eq!(strip.app.strip_tabs(), order);
        strip.click(close, egui::PointerButton::Primary);
        assert_eq!(strip.app.strip_tabs(), [alpha, beta]);
        // The right button carries nothing either: it opens the menu.
        let output = strip.settled();
        let tab = tab_rect(&output, "alpha").unwrap();
        strip.time += 2.0;
        let button = |pressed| egui::Event::PointerButton {
            pos: tab.center(),
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        strip.frame(vec![egui::Event::PointerMoved(tab.center()), button(true)]);
        strip.carry(tab.center() + egui::vec2(60.0, 0.0));
        assert_eq!(strip.carried(), None);
        // And a frame on which nothing is carried keeps nothing for a drag.
        assert!(strip.app.tab_strip_order.drag.is_none());
    }

    #[test]
    fn escape_or_a_pointer_the_window_lost_puts_a_carried_tab_back() {
        let mut strip = strip();
        strip.width = 1280.0;
        let names = ["alpha", "beta", "gamma", "delta"];
        let tabs = names.map(|name| strip.table(name));
        let output = strip.settled();
        let rects = names.map(|name| tab_rect(&output, name).unwrap());
        let press = rects[0].center();
        let far = press + egui::vec2(450.0, 0.0);
        let lift = |strip: &mut Strip| {
            strip.press(press);
            strip.carry(press + egui::vec2(30.0, 0.0));
            strip.carry(far);
            let output = strip.carry(far);
            assert_eq!(strip.carried(), Some(tabs[0]));
            assert_ne!(tab_rect(&output, "beta"), Some(rects[1]));
        };
        let back = |strip: &mut Strip, output: &egui::FullOutput| {
            assert_eq!(strip.carried(), None);
            assert_eq!(strip.app.strip_tabs(), tabs);
            for (name, rect) in names.iter().zip(&rects) {
                assert_eq!(tab_rect(output, name), Some(*rect), "{name}");
            }
            assert_eq!(tab_shape(output, rects[0]).0, Color32::TRANSPARENT);
        };

        // Escape: every tab is back where it stood, and stays there while the
        // button is still down and when it is let go.
        lift(&mut strip);
        let output = strip.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        back(&mut strip, &output);
        let output = strip.carry(far + egui::vec2(100.0, 0.0));
        back(&mut strip, &output);
        let output = strip.release(far + egui::vec2(100.0, 0.0));
        back(&mut strip, &output);
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[3]));

        // The pointer leaves the window with the tab, and the button is let go
        // out there.
        lift(&mut strip);
        strip.frame(vec![egui::Event::PointerGone]);
        assert_eq!(strip.carried(), Some(tabs[0]));
        let output = strip.release(far);
        let output = [output, strip.frame(vec![])].into_iter().last().unwrap();
        back(&mut strip, &output);

        // Let go past the window's edge, with a pointer that still reports where.
        lift(&mut strip);
        let outside = egui::pos2(1400.0, press.y);
        strip.carry(outside);
        let output = strip.release(outside);
        let output = [output, strip.frame(vec![])].into_iter().last().unwrap();
        back(&mut strip, &output);

        // Back in the window before it is let go, it lands.
        lift(&mut strip);
        strip.frame(vec![egui::Event::PointerGone]);
        strip.carry(far);
        strip.release(far);
        assert_eq!(strip.carried(), None);
        assert_eq!(strip.app.strip_tabs(), [tabs[1], tabs[2], tabs[0], tabs[3]]);
    }

    #[test]
    fn a_tab_carried_to_an_end_of_a_strip_that_overflows_takes_the_strip_along() {
        let mut strip = strip();
        let names: Vec<_> = (0..30).map(|index| format!("table_{index:02}")).collect();
        let tabs: Vec<_> = names.iter().map(|name| strip.table(name)).collect();
        strip.app.activate_strip_tab(tabs[0]);
        let output = strip.settled();
        let (home, scrolling) = tab_and_clip(&output, "table_02").unwrap();
        strip.press(home.center());
        strip.carry(home.center() + egui::vec2(30.0, 0.0));
        // Held at the right end of what is in view: the strip moves under it, and the
        // carried tab stays whole in view.
        let end = egui::pos2(scrolling.right() - 10.0, home.center().y);
        let mut first_in_view = Vec::new();
        for _ in 0..40 {
            let output = strip.carry(end);
            let (carried, clip) = tab_and_clip(&output, "table_02").unwrap();
            assert!(clip.contains_rect(carried), "{carried:?} in {clip:?}");
            first_in_view.push(
                titles(&output)
                    .into_iter()
                    .find(|title| title != "table_02")
                    .unwrap(),
            );
            // Only the tabs in view are drawn, while a tab is carried as otherwise:
            // those painted, and at most one of which only the gap after it shows.
            let in_view = titles(&output).len();
            assert!((in_view..=in_view + 1).contains(&drawn(&strip, &tabs)));
            assert!(in_view <= 8, "{in_view} in view");
        }
        assert!(first_in_view.windows(2).all(|pair| pair[0] <= pair[1]));
        assert_eq!(first_in_view[0], "table_00");
        assert!(
            first_in_view[39].as_str() >= "table_06",
            "{first_in_view:?}"
        );
        assert_eq!(strip.carried(), Some(tabs[2]));
        strip.release(end);
        // It landed that much further along, and the strip stays where it is: the
        // tab on screen is not brought back into view.
        let landed = strip
            .app
            .strip_tabs()
            .iter()
            .position(|tab| *tab == tabs[2])
            .unwrap();
        assert!(landed >= 10, "at {landed}");
        let output = strip.settled();
        assert!(tab_rect(&output, "table_02").is_some());
        assert!(tab_rect(&output, "table_00").is_none());
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[0]));
        // Held at the left end, back the other way, to the very start.
        let home = tab_rect(&output, "table_02").unwrap();
        strip.press(home.center());
        strip.carry(home.center() - egui::vec2(30.0, 0.0));
        let start = egui::pos2(scrolling.left() + 10.0, home.center().y);
        for _ in 0..200 {
            strip.carry(start);
        }
        // At the start there is no more that way, and no frame asks for the next:
        // what is left is the wait of a pointer that rests on a widget.
        strip.frame(vec![]);
        let output = strip.frame(vec![]);
        assert_eq!(strip.carried(), Some(tabs[2]));
        assert!(tab_rect(&output, "table_00").is_some());
        let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(delay > std::time::Duration::from_millis(100), "{delay:?}");
        strip.release(start);
        assert_eq!(strip.app.strip_tabs()[0], tabs[2]);
        assert_eq!(strip.app.strip_tabs().len(), 30);
    }

    #[test]
    fn the_middle_button_still_pans_a_strip_that_overflows_from_a_tab() {
        let mut strip = strip();
        let tabs: Vec<_> = (0..30)
            .map(|index| strip.table(&format!("table_{index:02}")))
            .collect();
        strip.app.activate_strip_tab(tabs[0]);
        let output = strip.settled();
        let tab = tab_rect(&output, "table_04").unwrap();
        let button = |pos: egui::Pos2, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Middle,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        strip.time += 2.0;
        strip.frame(button(tab.center(), true));
        for moved in (20..=300).step_by(20) {
            strip.carry(tab.center() - egui::vec2(moved as f32, 0.0));
        }
        let end = tab.center() - egui::vec2(300.0, 0.0);
        strip.frame(button(end, false));
        let output = strip.settled();
        // The strip went with the pointer, about as far; no tab was carried, closed
        // or shown.
        let moved = tab.left() - tab_rect(&output, "table_04").unwrap().left();
        assert!((250.0..=300.0).contains(&moved), "{moved}");
        assert!(tab_rect(&output, "table_00").is_none());
        assert_eq!(strip.carried(), None);
        assert_eq!(strip.app.strip_tabs(), tabs);
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[0]));
        // A middle click that does not move still closes the tab.
        let tab = tab_rect(&output, "table_04").unwrap();
        strip.click(tab.center(), egui::PointerButton::Middle);
        assert_eq!(strip.app.strip_tabs().len(), 29);
        assert!(!strip.app.strip_tabs().contains(&tabs[4]));
    }

    #[test]
    fn editors_carried_past_each_other_keep_their_names_and_the_order_holds() {
        let mut strip = strip();
        strip.width = 1280.0;
        let first = strip.query();
        let second = strip.query();
        let alpha = strip.table("alpha");
        let output = strip.settled();
        assert_eq!(titles(&output), ["SQL Query 1", "SQL Query 2", "alpha"]);
        // The first editor is carried past the second.
        let home = tab_rect(&output, "SQL Query 1").unwrap();
        let to = tab_rect(&output, "SQL Query 2").unwrap().center();
        strip.press(home.center());
        strip.carry(home.center() + egui::vec2(20.0, 0.0));
        strip.carry(to);
        strip.carry(to);
        strip.release(to);
        assert_eq!(strip.app.strip_tabs(), [second, first, alpha]);
        // Each is still the editor it was, under the name it had.
        assert_eq!(strip.titles(), ["SQL Query 2", "SQL Query 1", "alpha"]);
        assert_eq!(strip.app.showing_strip_tab(), Some(alpha));
        // The order holds over frames and what is opened later, at the right end.
        let third = strip.query();
        let beta = strip.table("beta");
        strip.settled();
        assert_eq!(strip.app.strip_tabs(), [second, first, alpha, third, beta]);
        // A table carried past an editor and a table.
        let output = strip.settled();
        let home = tab_rect(&output, "beta").unwrap();
        let to = tab_rect(&output, "alpha").unwrap().center();
        strip.press(home.center());
        strip.carry(home.center() - egui::vec2(20.0, 0.0));
        strip.carry(to);
        strip.carry(to);
        strip.release(to);
        assert_eq!(strip.app.strip_tabs(), [second, first, beta, alpha, third]);
        // The tables are still kept in the strip's order: a preview's place holds.
        strip.preview("orders");
        strip.query();
        strip.preview("customers");
        assert_eq!(
            strip.titles(),
            [
                "SQL Query 2",
                "SQL Query 1",
                "beta",
                "alpha",
                "SQL Query 3",
                "customers",
                "SQL Query 4"
            ]
        );
        // Pinned and unpinned again, a tab is back where it was carried to.
        strip.app.set_strip_tab_pinned(first, true);
        assert_eq!(strip.app.strip_tabs()[0], first);
        strip.app.set_strip_tab_pinned(first, false);
        assert_eq!(strip.app.strip_tabs()[..3], [second, first, beta]);
    }

    /// The new-tab control's place: its plus is the last image painted in the strip.
    fn new_tab_control(output: &egui::FullOutput) -> egui::Rect {
        let plus = painted(output)
            .into_iter()
            .filter_map(|shape| match shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                    Some(mesh.calc_bounds())
                }
                _ => None,
            })
            .filter(|image| image.bottom() < 50.0)
            .max_by(|a, b| a.right().total_cmp(&b.right()))
            .expect("the new-tab control");
        egui::Rect::from_center_size(plus.center(), egui::vec2(24.0, 24.0))
    }

    /// The count on the all-tabs control, when the control is drawn.
    fn all_tabs_count(output: &egui::FullOutput) -> Option<String> {
        painted_tabs(output)
            .into_iter()
            .map(|(title, _)| title)
            .find(|title| title.parse::<usize>().is_ok())
    }

    #[test]
    fn the_all_tabs_control_is_drawn_only_while_the_tabs_do_not_all_fit() {
        let mut strip = strip();
        let (mut names, mut tabs) = (Vec::new(), Vec::new());
        // Tab by tab until the strip is full: each is whole and in view, none is
        // narrower than readable, and there is no count.
        let full = loop {
            names.push(format!("table_{:02}", names.len()));
            tabs.push(strip.table(names.last().unwrap()));
            let output = strip.settled();
            if all_tabs_count(&output).is_some() {
                break output;
            }
            assert!(names.len() < 20, "the strip never filled");
            assert_eq!(titles(&output), names);
            for name in &names {
                let (tab, clip) = tab_and_clip(&output, name).unwrap();
                assert!(clip.contains_rect(tab), "{name} at {tab:?} in {clip:?}");
                assert!(tab.width() >= WORKSPACE_TAB_MIN_WIDTH - 0.5, "{name}");
            }
            // The new-tab control follows the last tab.
            let last = tab_rect(&output, names.last().unwrap()).unwrap();
            let add = new_tab_control(&output);
            assert!((add.left() - last.right() - ui_spacing(&strip)).abs() < 0.5);
        };
        // One tab more than fits: the strip scrolls, and the count is there for
        // the tabs out of view, between the tabs and the new-tab control.
        assert!(names.len() > 4, "{names:?}");
        assert_eq!(all_tabs_count(&full), Some(names.len().to_string()));
        let count = tab_rect(&full, &names.len().to_string()).unwrap();
        let add = new_tab_control(&full);
        assert!(count.right() <= add.left() && add.right() > 1000.0 - 24.0);
        assert!(titles(&full).len() < names.len(), "{:?}", titles(&full));
        assert_in_full_view(&full, names.last().unwrap());
        // The list it opens is the one it always opened.
        let output = strip.click(count.center(), egui::PointerButton::Primary);
        let heading = format!("Open tabs ({})", names.len());
        assert!(text_point(&output, &heading, true).is_some());
        for name in &names {
            assert!(text_point(&output, name, true).is_some(), "{name}");
        }
        strip.click(egui::pos2(500.0, 400.0), egui::PointerButton::Primary);

        // Closed back to what fits, the count goes and the tabs take its room.
        let fitted = names.len() - 1;
        strip.app.apply_strip_action(tabs[0], StripAction::Close);
        let output = strip.settled();
        assert_eq!(all_tabs_count(&output), None);
        assert_eq!(titles(&output), names[1..]);
        let last = tab_rect(&output, &names[fitted]).unwrap();
        assert!(last.right() > count.left(), "{last:?} {count:?}");
        // Pinned tabs count as the others do.
        let showing = strip.app.showing_strip_tab().unwrap();
        strip.app.set_strip_tab_pinned(showing, true);
        assert_eq!(all_tabs_count(&strip.settled()), None);
        strip.table("one_more");
        strip.table("and_another");
        assert_eq!(
            all_tabs_count(&strip.settled()),
            Some((fitted + 2).to_string())
        );
    }

    #[test]
    fn the_all_tabs_control_does_not_come_and_go_where_the_tabs_just_fit() {
        let mut strip = strip();
        let names: Vec<_> = (0..6).map(|index| format!("table_{index:02}")).collect();
        for name in &names {
            strip.table(name);
        }
        // Six tabs of the narrowest width, with the gaps between them.
        let spacing = ui_spacing(&strip);
        let needed = 6.0 * (WORKSPACE_TAB_MIN_WIDTH + spacing) - spacing;
        let output = strip.settled();
        // The strip's width for its tabs: the new-tab control starts where it ends.
        let strip_width =
            new_tab_control(&output).left() - tab_rect(&output, "table_00").unwrap().left();
        let window = |room: f32| 1000.0 - (strip_width - (needed + room));
        // Every width around the one at which the tabs just fit, a point at a time.
        // The count would take more room than any of these widths has to spare.
        for step in (-70..=70).filter(|step| *step != 0) {
            let room = step as f32;
            strip.width = window(room);
            strip.settled();
            let shown: Vec<_> = (0..6)
                .map(|_| {
                    let output = strip.frame(vec![]);
                    // The scroll arrows are there exactly when the count is.
                    assert_eq!(
                        scroll_arrows(&strip, &output).is_some(),
                        all_tabs_count(&output).is_some(),
                        "room {step}"
                    );
                    (all_tabs_count(&output), painted_tabs(&output))
                })
                .collect();
            // The same on every frame: it is never drawn on one and gone on the next.
            assert!(shown.iter().all(|frame| *frame == shown[0]), "room {room}");
            let (count, tabs) = &shown[0];
            if room >= 0.0 {
                // They fit in the strip without the count, so it is not drawn,
                // although with it they would not fit.
                assert_eq!(*count, None, "room {room}");
                assert_eq!(tabs.len(), 6, "room {room}");
                let output = strip.frame(vec![]);
                for name in &names {
                    let (tab, clip) = tab_and_clip(&output, name).unwrap();
                    assert!(clip.contains_rect(tab), "room {room}: {name}");
                    // Fitting is decided at the narrowest width: the tabs share the
                    // room there is beyond it, far short of their full width.
                    let width = WORKSPACE_TAB_MIN_WIDTH + (room - spacing).max(0.0) / 6.0;
                    assert!((tab.width() - width).abs() < 0.01, "room {room}: {tab:?}");
                }
            } else {
                assert_eq!(count.as_deref(), Some("6"), "room {room}");
                for (title, tab) in tabs.iter().filter(|(title, _)| title != "6") {
                    assert_eq!(tab.width(), WORKSPACE_TAB_MIN_WIDTH, "room {room}: {title}");
                }
            }
        }
    }

    #[test]
    fn pinned_tabs_come_first_fit_their_title_and_have_no_close_control() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        let beta = strip.table("beta");
        let gamma = strip.table("gamma");
        let query = strip.query();
        assert_eq!(strip.titles(), ["alpha", "beta", "gamma", "SQL Query 1"]);
        strip.menu("gamma", "Pin tab");
        strip.menu("SQL Query 1", "Pin tab");
        assert_eq!(strip.titles(), ["gamma", "SQL Query 1", "alpha", "beta"]);
        assert_eq!(strip.app.strip_tabs(), [gamma, query, alpha, beta]);
        assert!(strip.app.strip_tab_pinned(gamma) && strip.app.strip_tab_pinned(query));
        assert!(!strip.app.strip_tab_pinned(alpha));
        let output = strip.settled();
        let pinned = tab_rect(&output, "gamma").unwrap();
        let ordinary = tab_rect(&output, "beta").unwrap();
        assert!(pinned.width() < WORKSPACE_TAB_MIN_WIDTH, "{pinned:?}");
        assert!(pinned.width() > WORKSPACE_TAB_PINNED_INSETS.0 + 20.0);
        assert!(ordinary.width() >= WORKSPACE_TAB_MIN_WIDTH);

        // Where an ordinary tab has its close control, a pinned tab only switches.
        let close_control = |rect: egui::Rect| egui::pos2(rect.right() - 19.0, rect.center().y);
        strip.click(close_control(pinned), egui::PointerButton::Primary);
        assert_eq!(strip.app.showing_strip_tab(), Some(gamma));
        strip.click(pinned.center(), egui::PointerButton::Middle);
        assert_eq!(strip.titles(), ["gamma", "SQL Query 1", "alpha", "beta"]);
        strip.click(close_control(ordinary), egui::PointerButton::Primary);
        assert_eq!(strip.titles(), ["gamma", "SQL Query 1", "alpha"]);

        // Tab shortcuts walk the strip in the order shown.
        strip.app.navigate_workspace_tab(true);
        assert_eq!(strip.app.showing_strip_tab(), Some(query));
        strip.app.navigate_workspace_tab(true);
        assert_eq!(strip.app.showing_strip_tab(), Some(alpha));
        strip.app.navigate_workspace_tab(true);
        assert_eq!(strip.app.showing_strip_tab(), Some(gamma));

        strip.menu("gamma", "Unpin tab");
        assert_eq!(strip.titles(), ["SQL Query 1", "alpha", "gamma"]);
        assert!(!strip.app.strip_tab_pinned(gamma));
    }

    #[test]
    fn pinned_tabs_keep_their_place_before_tabs_of_the_full_width() {
        let mut strip = strip();
        strip.width = 1280.0;
        let spacing = ui_spacing(&strip);
        let tabs: Vec<_> = ["alpha", "beta", "gamma", "delta"]
            .into_iter()
            .map(|name| strip.table(name))
            .collect();
        let before = painted_tabs(&strip.settled());
        strip.app.set_strip_tab_pinned(tabs[2], true);
        let output = strip.settled();
        assert_eq!(titles(&output), ["gamma", "alpha", "beta", "delta"]);
        // The pinned tab is at the strip's left end, as wide as its title needs.
        let pinned = tab_rect(&output, "gamma").unwrap();
        assert_eq!(pinned.left(), before[0].1.left());
        assert!(pinned.width() < WORKSPACE_TAB_MIN_WIDTH, "{pinned:?}");
        // After its divider come the others at their full width, then the new-tab
        // control, and the rest of the strip is empty.
        let lines = dividers(&output);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0] - pinned.right(), spacing + 0.5);
        let mut left = pinned.right() + 2.0 * spacing + 1.0;
        for name in ["alpha", "beta", "delta"] {
            let tab = tab_rect(&output, name).unwrap();
            assert_eq!(tab.width(), WORKSPACE_TAB_WIDTH, "{name}");
            assert!((tab.left() - left).abs() < 0.5, "{name} at {tab:?}");
            left = tab.right() + spacing;
        }
        let add = new_tab_control(&output);
        assert!((add.left() - left).abs() < 0.5, "{add:?}");
        assert!(add.right() < 1280.0 - 400.0, "{add:?}");

        // Only pinned tabs: the new-tab control follows the last of them.
        for tab in &tabs {
            strip.app.set_strip_tab_pinned(*tab, true);
        }
        let output = strip.settled();
        assert!(dividers(&output).is_empty());
        let last = painted_tabs(&output).last().unwrap().1;
        assert!(last.width() < WORKSPACE_TAB_MIN_WIDTH, "{last:?}");
        let add = new_tab_control(&output);
        assert!((add.left() - last.right() - spacing).abs() < 0.5, "{add:?}");
    }

    #[test]
    fn pinned_tabs_stay_put_only_in_the_room_the_scrolling_tabs_can_spare() {
        let fixed =
            |widths: &[f32], strip| workspace_tab_fixed_pins(widths.iter().copied(), strip, 8.0);
        // The scrolling tabs keep half of a wide strip, and the divider has its place.
        assert_eq!(fixed(&[100.0; 3], 1000.0), (3, 324.0));
        assert_eq!(fixed(&[100.0; 10], 1000.0), (4, 432.0));
        // One that does not fit scrolls, with every tab after it however narrow.
        assert_eq!(fixed(&[100.0, 400.0, 50.0], 1000.0), (1, 108.0));
        // In a narrow strip they keep two tabs of the narrowest width.
        assert_eq!(fixed(&[100.0, 100.0], 400.0), (1, 108.0));
        assert_eq!(fixed(&[100.0], 300.0), (0, 0.0));
        assert_eq!(fixed(&[], 1000.0), (0, 0.0));
    }

    #[test]
    fn pinned_tabs_stay_at_the_left_end_while_the_rest_scroll() {
        let mut strip = strip();
        let tabs: Vec<_> = (0..30)
            .map(|index| strip.table(&format!("table_{index:02}")))
            .collect();
        strip.app.set_strip_tab_pinned(tabs[3], true);
        strip.app.set_strip_tab_pinned(tabs[20], true);
        // The last tab is showing, so the strip is scrolled to its end.
        let output = strip.settled();
        let first = tab_rect(&output, "table_03").unwrap();
        let second = tab_rect(&output, "table_20").unwrap();
        let all_tabs = tab_rect(&output, "30").unwrap();
        assert!(first.left() < 20.0 && first.right() < second.left());
        assert!(
            first.width() < WORKSPACE_TAB_MIN_WIDTH && second.width() < WORKSPACE_TAB_MIN_WIDTH
        );
        // The other tabs scroll in what is left, between the pinned tabs and the controls.
        let (showing, scrolling) = tab_and_clip(&output, "table_29").unwrap();
        assert!(scrolling.left() > second.right() && scrolling.right() < all_tabs.left());
        assert!(
            scrolling.contains_rect(showing),
            "{showing:?} in {scrolling:?}"
        );
        assert_eq!(
            (showing.top(), showing.bottom()),
            (first.top(), first.bottom())
        );
        assert!(tab_rect(&output, "table_00").is_none());
        // One divider stands between the two groups.
        let lines = dividers(&output);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0] > second.right() && lines[0] < scrolling.left());
        assert_eq!(lines[0] - second.right(), ui_spacing(&strip) + 0.5);

        // Scrolled to the other end, the pinned tabs have not moved.
        strip.app.activate_strip_tab(tabs[0]);
        let output = strip.settled();
        assert_eq!(tab_rect(&output, "table_03"), Some(first));
        assert_eq!(tab_rect(&output, "table_20"), Some(second));
        let (showing, clip) = tab_and_clip(&output, "table_00").unwrap();
        assert_eq!(clip, scrolling);
        assert!(
            scrolling.contains_rect(showing),
            "{showing:?} in {scrolling:?}"
        );
        assert!(tab_rect(&output, "table_29").is_none());
        // Only the tabs in view were drawn, the pinned ones among them.
        assert_eq!(drawn(&strip, &tabs), titles(&output).len());
        assert!(strip.drew(tabs[3]) && strip.drew(tabs[20]) && !strip.drew(tabs[29]));

        // A pinned tab is in view as it is: showing it scrolls nothing, and it takes
        // clicks where it stands.
        strip.app.activate_strip_tab(tabs[20]);
        let output = strip.settled();
        assert_eq!(tab_rect(&output, "table_20"), Some(second));
        assert_eq!(tab_rect(&output, "table_00"), Some(showing));
        strip.click(first.center(), egui::PointerButton::Primary);
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[3]));
    }

    #[test]
    fn pinned_tabs_that_would_crowd_the_strip_scroll_with_the_rest() {
        let mut strip = strip();
        let names: Vec<_> = (0..30).map(|index| format!("table_{index:02}")).collect();
        let tabs: Vec<_> = names.iter().map(|name| strip.table(name)).collect();
        for tab in &tabs[..12] {
            strip.app.set_strip_tab_pinned(*tab, true);
        }
        let output = strip.settled();
        let all_tabs = tab_rect(&output, "30").unwrap();
        let (showing, scrolling) = tab_and_clip(&output, "table_29").unwrap();
        assert!(
            scrolling.contains_rect(showing),
            "{showing:?} in {scrolling:?}"
        );
        // The first pinned tabs stay at the left end. The scrolling tabs keep half the
        // strip, so the pinned tabs after those scroll, and are out of view here.
        let fixed: Vec<_> = names[..12]
            .iter()
            .map_while(|name| tab_rect(&output, name))
            .collect();
        assert!((2..12).contains(&fixed.len()), "{fixed:?}");
        let strip_width = all_tabs.left() - fixed[0].left();
        assert!(scrolling.width() >= strip_width / 2.0);
        assert!(fixed.last().unwrap().right() < scrolling.left());
        for name in &names[fixed.len()..12] {
            assert!(tab_rect(&output, name).is_none(), "{name}");
        }
        // A divider ends the ones that stay, as far from the last of them as the divider
        // after the last pinned tab is from that tab. That one has scrolled out of view.
        let lines = dividers(&output);
        assert_eq!(lines.len(), 1, "{lines:?}");
        let boundary = lines[0];
        assert_eq!(
            boundary - fixed.last().unwrap().right(),
            ui_spacing(&strip) + 0.5
        );
        assert!(boundary < scrolling.left());

        // Showing a pinned tab that scrolls brings it into view, clear of the ones that
        // stay, which do not move.
        strip.app.activate_strip_tab(tabs[11]);
        let output = strip.settled();
        let (showing, clip) = tab_and_clip(&output, "table_11").unwrap();
        assert_eq!(clip, scrolling);
        assert!(
            scrolling.contains_rect(showing),
            "{showing:?} in {scrolling:?}"
        );
        assert!(showing.width() < WORKSPACE_TAB_MIN_WIDTH);
        for (name, rect) in names.iter().zip(&fixed) {
            assert_eq!(tab_rect(&output, name), Some(*rect));
        }
        assert_eq!(drawn(&strip, &tabs), titles(&output).len());

        // With the first tab that is not pinned showing, the last pinned tab is beside
        // it and the divider between those two is in view as well: two lines, no more.
        strip.app.activate_strip_tab(tabs[12]);
        let output = strip.settled();
        let last_pinned = tab_rect(&output, "table_11").unwrap();
        let first_other = tab_rect(&output, "table_12").unwrap();
        let lines = dividers(&output);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0], boundary);
        assert_eq!(lines[1] - last_pinned.right(), ui_spacing(&strip) + 0.5);
        assert!(lines[1] < first_other.left());

        // A strip too narrow to spare room keeps no pinned tab in place: they all
        // scroll, and the tab showing has two tabs' width to be seen in.
        strip.width = 464.0;
        strip.app.activate_strip_tab(tabs[29]);
        let output = strip.settled();
        assert!(dividers(&output).is_empty());
        let (showing, scrolling) = tab_and_clip(&output, "table_29").unwrap();
        assert!(
            scrolling.contains_rect(showing),
            "{showing:?} in {scrolling:?}"
        );
        assert!(scrolling.width() >= 2.0 * WORKSPACE_TAB_MIN_WIDTH);
        assert!(scrolling.right() < tab_rect(&output, "30").unwrap().left());
        assert!(tab_rect(&output, "table_00").is_none());
    }

    #[test]
    fn pinning_a_preview_keeps_it_when_another_table_is_opened() {
        let mut strip = strip();
        strip.app.prepare_table("preview".into());
        strip.app.table_loaded = true;
        strip.frame(vec![]);
        assert!(!strip.app.table_tabs[0].kept);
        strip.menu("preview", "Pin tab");
        strip.app.prepare_table("other".into());
        strip.app.table_loaded = true;
        assert_eq!(strip.titles(), ["preview", "other"]);
        assert!(strip.app.table_tabs[0].kept && strip.app.table_tabs[0].tab_pinned);
        // Still pinned after the frames that re-record the showing table.
        strip
            .app
            .activate_strip_tab(StripTab::Table(strip.app.table_tabs[0].id));
        strip.settled();
        assert!(strip.app.table_tabs[0].tab_pinned);
    }

    #[test]
    fn the_tab_menu_is_as_wide_as_its_items_not_the_window() {
        let mut strip = strip();
        strip.table("alpha");
        strip.table("beta");
        let output = strip.frame(vec![]);
        let tab = tab_rect(&output, "alpha").unwrap();
        strip.click(tab.center(), egui::PointerButton::Secondary);
        let output = strip.settled();
        // The shortcut ends the Close row at the menu's right edge.
        let (left, right) = painted(&output)
            .into_iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => Some(text),
                _ => None,
            })
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(left, right), text| {
                let label = text.galley.text();
                if label == "Close" {
                    (text.pos.x, right)
                } else if label == "W" || label.ends_with("+W") {
                    (left, text.pos.x + text.galley.size().x)
                } else {
                    (left, right)
                }
            });
        assert!(left.is_finite() && right.is_finite(), "{left} {right}");
        assert!(right - left <= 200.0, "Close row spans {}", right - left);
    }

    #[test]
    fn close_from_the_menu_closes_that_tab_even_when_pinned() {
        let mut strip = strip();
        strip.table("alpha");
        strip.table("beta");
        let gamma = strip.table("gamma");
        strip.menu("alpha", "Close");
        assert_eq!(strip.titles(), ["beta", "gamma"]);
        assert_eq!(strip.app.showing_strip_tab(), Some(gamma));
        strip.menu("beta", "Pin tab");
        strip.menu("beta", "Close");
        assert_eq!(strip.titles(), ["gamma"]);
    }

    #[test]
    fn close_others_keeps_the_tab_and_the_pinned_ones_and_shows_the_tab() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        let beta = strip.table("beta");
        strip.table("gamma");
        strip.query();
        strip.query();
        strip.menu("alpha", "Pin tab");
        assert_eq!(
            strip.titles(),
            ["alpha", "beta", "gamma", "SQL Query 1", "SQL Query 2"]
        );
        // The second editor is showing and is one of the others.
        strip.menu("beta", "Close others");
        assert_eq!(strip.titles(), ["alpha", "beta"]);
        assert_eq!(strip.app.showing_strip_tab(), Some(beta));
        assert!(strip.app.pending.is_none());
        assert_eq!(strip.app.strip_tabs(), [alpha, beta]);
        assert_eq!(strip.app.browse.table, "beta");
    }

    #[test]
    fn close_others_from_an_editor_shows_that_editor() {
        let mut strip = strip();
        strip.table("alpha");
        let first = strip.query();
        strip.query();
        strip
            .app
            .activate_strip_tab(StripTab::Table(strip.app.table_tabs[0].id));
        strip.menu("SQL Query 1", "Close others");
        assert_eq!(strip.titles(), ["SQL Query 1"]);
        assert_eq!(strip.app.showing_strip_tab(), Some(first));
        assert!(strip.app.table_tabs.is_empty());
    }

    #[test]
    fn close_tabs_to_the_right_spares_the_tab_those_before_it_and_pinned_tabs() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        strip.table("beta");
        strip.table("gamma");
        strip.table("delta");
        strip.query();
        strip.menu("delta", "Pin tab");
        strip.app.activate_strip_tab(alpha);
        assert_eq!(
            strip.titles(),
            ["delta", "alpha", "beta", "gamma", "SQL Query 1"]
        );
        strip.menu("beta", "Close tabs to the right");
        assert_eq!(strip.titles(), ["delta", "alpha", "beta"]);
        // The tab showing was left of the menu's tab, so it still shows.
        assert_eq!(strip.app.showing_strip_tab(), Some(alpha));
        // From a pinned tab, every unpinned tab is to the right.
        strip.menu("delta", "Close tabs to the right");
        assert_eq!(strip.titles(), ["delta"]);
    }

    #[test]
    fn close_all_leaves_only_the_pinned_tabs() {
        let mut strip = strip();
        strip.table("alpha");
        let beta = strip.table("beta");
        strip.table("gamma");
        strip.query();
        let pinned_query = strip.query();
        strip.menu("beta", "Pin tab");
        strip.menu("SQL Query 2", "Pin tab");
        strip.menu("gamma", "Close all");
        assert_eq!(strip.titles(), ["beta", "SQL Query 1"]);
        assert_eq!(strip.app.strip_tabs(), [beta, pinned_query]);
        assert!(strip.app.pending.is_none());
        // With nothing pinned the strip empties.
        strip.menu("beta", "Unpin tab");
        strip.menu("SQL Query 1", "Unpin tab");
        strip.menu("beta", "Close all");
        assert!(strip.titles().is_empty());
        assert!(strip.app.strip_tabs().is_empty());
    }

    #[test]
    fn a_table_with_unsaved_changes_stays_open_and_asks_while_the_rest_close() {
        let mut strip = strip();
        strip.table("alpha");
        let beta = strip.table("beta");
        strip.table("gamma");
        strip.query();
        strip.app.activate_strip_tab(beta);
        strip.stage_insert("beta");
        strip.menu("beta", "Close all");
        assert_eq!(strip.titles(), ["beta"]);
        assert_eq!(unsaved(&strip.frame(vec![])), ["beta"]);
        let StripTab::Table(id) = beta else {
            unreachable!()
        };
        assert_eq!(strip.app.close_table_confirmation, Some(id));
        assert_eq!(strip.app.changes.len(), 1);
        assert_eq!(strip.app.showing_strip_tab(), Some(beta));

        // The same for the single Close and for a tab the menu action spares.
        strip.app.close_table_confirmation = None;
        strip.table("delta");
        strip.app.activate_strip_tab(beta);
        strip.menu("beta", "Close");
        assert_eq!(strip.titles(), ["beta", "delta"]);
        assert_eq!(strip.app.close_table_confirmation, Some(id));
        strip.app.close_table_confirmation = None;
        strip.menu("delta", "Close others");
        assert_eq!(strip.titles(), ["beta", "delta"]);
        assert_eq!(unsaved(&strip.frame(vec![])), ["beta"]);
        assert_eq!(strip.app.close_table_confirmation, Some(id));
        assert_eq!(strip.app.changes.len(), 1);
    }

    #[test]
    fn a_tab_with_unsaved_changes_is_marked_on_screen_and_in_the_background() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        strip.table("beta");
        strip.app.activate_strip_tab(alpha);
        assert_eq!(strip.titles(), ["alpha", "beta"]);
        assert!(unsaved(&strip.frame(vec![])).is_empty());
        strip.stage_insert("alpha");
        // The mark is a dot on the tab: its title is the table's name as it was.
        assert_eq!(strip.titles(), ["alpha", "beta"]);
        assert_eq!(unsaved(&strip.frame(vec![])), ["alpha"]);
        // Another table is shown: the mark stays with the tab that has the changes.
        strip.app.open_table("beta".into());
        assert_eq!(strip.app.browse.table, "beta");
        assert!(strip.app.changes.is_empty());
        assert_eq!(unsaved(&strip.frame(vec![])), ["alpha"]);
        // Under a SQL editor too.
        strip.query();
        assert_eq!(strip.titles(), ["alpha", "beta", "SQL Query 1"]);
        assert_eq!(unsaved(&strip.frame(vec![])), ["alpha"]);
        strip.app.activate_strip_tab(alpha);
        assert_eq!(unsaved(&strip.frame(vec![])), ["alpha"]);
        strip.app.discard_changes();
        assert_eq!(strip.titles(), ["alpha", "beta", "SQL Query 1"]);
        assert!(unsaved(&strip.frame(vec![])).is_empty());
    }

    /// The colour of the text as it is painted: the one its layout names.
    fn text_colour(output: &egui::FullOutput, needle: &str) -> Option<Color32> {
        painted(output).into_iter().find_map(|shape| match shape {
            egui::Shape::Text(text) if text.galley.text() == needle => {
                Some(text.galley.job.sections[0].format.color)
            }
            _ => None,
        })
    }

    #[test]
    fn what_is_not_saved_is_an_amber_dot_before_the_title_in_every_theme() {
        for (appearance, amber) in [
            (Appearance::Dark, None),
            (Appearance::Light, Some(Color32::from_rgb(180, 83, 9))),
            (Appearance::SolarizedDark, Some(crate::solarized::YELLOW)),
            (Appearance::SolarizedLight, Some(crate::solarized::YELLOW)),
        ] {
            let mut strip = strip();
            apply_theme(&strip.ctx, appearance);
            let visuals = strip.ctx.style().visuals.clone();
            // Amber: the theme's warning colour, never the red of an error.
            let amber = amber.unwrap_or(visuals.warn_fg_color);
            assert_eq!(workspace_tab_unsaved_color(&visuals), amber);
            assert_ne!(amber, visuals.error_fg_color);

            strip.table("saved");
            let pinned = strip.table("pinned");
            let edited = strip.table("edited");
            strip.query();
            let draft = strip.query();
            strip.app.set_strip_tab_pinned(pinned, true);
            // Changes parked with a pinned tab, changes on screen, and an editor
            // whose text differs from its file.
            strip.app.activate_strip_tab(pinned);
            strip.stage_insert("pinned");
            strip.app.activate_strip_tab(edited);
            strip.stage_insert("edited");
            let StripTab::Query(id) = draft else {
                unreachable!()
            };
            let editor = strip.app.tabs.iter_mut().find(|tab| tab.id == id).unwrap();
            editor.source_name = Some("totals.sql".into());
            editor.dirty = true;

            let output = strip.settled();
            assert_eq!(
                titles(&output),
                ["pinned", "saved", "edited", "SQL Query 1", "totals.sql"]
            );
            assert_eq!(unsaved(&output), ["pinned", "edited", "totals.sql"]);
            // No bullet is written into any title.
            for shape in painted(&output) {
                if let egui::Shape::Text(text) = shape {
                    assert!(!text.galley.text().contains('•'), "{}", text.galley.text());
                }
            }
            let dots = unsaved_dots(&output);
            assert_eq!(dots.len(), 3);
            for (title, (dot, colour)) in ["pinned", "edited", "totals.sql"].iter().zip(&dots) {
                assert_eq!(*colour, amber, "{appearance:?}: {title} {dots:?}");
                // After the icon or the pin, with the title after it, whole.
                let (name, icon, _) = tab_icon(&strip, &output, title);
                assert_eq!(name == "pin", *title == "pinned");
                let (tab, left, right, shown) = painted_title(&output, title);
                assert_eq!(shown, *title);
                assert!(
                    (dot.x - (tab.left() + 28.0)).abs() < 0.01,
                    "{title}: {dot:?}"
                );
                assert!((dot.y - tab.center().y).abs() < 0.01, "{title}: {dot:?}");
                assert!(icon.right() < dot.x - 3.0 && dot.x + 3.0 < left, "{title}");
                assert!((left - (tab.left() + 34.5)).abs() < 0.01, "{title}: {left}");
                assert!(right <= tab.right() - 12.0 + 0.01, "{title}: {right}");
            }
            // A pinned tab is as wide as its title and its dot need.
            let width = |title: &str| tab_rect(&output, title).unwrap().width();
            let (.., shown) = painted_title(&output, "pinned");
            assert_eq!(shown, "pinned");
            strip.app.activate_strip_tab(pinned);
            strip.app.discard_changes();
            let output_saved = strip.settled();
            assert_eq!(unsaved(&output_saved), ["edited", "totals.sql"]);
            assert_eq!(
                width("pinned") - tab_rect(&output_saved, "pinned").unwrap().width(),
                WORKSPACE_TAB_UNSAVED_SPACE
            );

            // In the all-tabs list as in the strip: a dot before the title of each.
            strip.width = 420.0;
            let output = strip.settled();
            let all_tabs = tab_rect(&output, "5").expect("the all-tabs control");
            strip.click(all_tabs.center(), egui::PointerButton::Primary);
            // Once the list has faded in.
            let output = strip.settled();
            let listed: Vec<_> = painted(&output)
                .into_iter()
                .filter_map(|shape| match shape {
                    egui::Shape::Circle(dot) if dot.center.y > 36.0 => Some(dot),
                    _ => None,
                })
                .collect();
            assert_eq!(listed.len(), 2, "{appearance:?}");
            for (title, dot) in ["edited", "totals.sql"].iter().zip(&listed) {
                let row = text_point(&output, title, true).unwrap();
                assert_eq!(dot.fill, amber);
                assert!(
                    (dot.center.y - row.y).abs() < 8.0,
                    "{title}: {dot:?} {row:?}"
                );
                assert!(dot.center.x + dot.radius < row.x - 4.0, "{title}");
                assert!(row.x - 4.0 - dot.center.x <= WORKSPACE_TAB_UNSAVED_SPACE);
            }
            for title in ["saved", "pinned", "SQL Query 1"] {
                let row = text_point(&output, title, true).unwrap();
                assert!(
                    listed.iter().all(|dot| (dot.center.y - row.y).abs() > 8.0),
                    "{title}"
                );
            }
        }
    }

    #[test]
    fn the_unsaved_dot_takes_no_more_of_the_title_than_the_bullet_did() {
        let strip = strip();
        let mut bullet = 0.0;
        let _ = strip.ctx.run(Default::default(), |ctx| {
            bullet = ctx.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(
                        "• ".to_owned(),
                        egui::FontId::proportional(12.0),
                        Color32::PLACEHOLDER,
                    )
                    .size()
                    .x
            });
        });
        assert!(
            WORKSPACE_TAB_UNSAVED_SPACE <= bullet,
            "{bullet} for the bullet"
        );
        const { assert!(2.0 * WORKSPACE_TAB_UNSAVED_DOT_RADIUS < WORKSPACE_TAB_UNSAVED_SPACE) };
    }

    #[test]
    fn the_unsaved_dot_has_the_colour_of_the_footers_count_of_changes() {
        for appearance in [
            Appearance::Dark,
            Appearance::Light,
            Appearance::SolarizedDark,
            Appearance::SolarizedLight,
        ] {
            let mut strip = window(&["orders"]);
            strip.width = 1280.0;
            apply_theme(&strip.ctx, appearance);
            strip.table("orders");
            strip.stage_insert("orders");
            strip.window(vec![]);
            let output = strip.window(vec![]);
            let label = text_colour(&output, "1 change not saved")
                .expect("the footer's count of unsaved changes");
            let dots = unsaved_dots(&output);
            assert_eq!(dots.len(), 1, "{appearance:?}");
            assert_eq!(dots[0].1, label, "{appearance:?}");
        }
    }

    #[test]
    fn nothing_closes_while_a_request_is_running() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        strip.table("beta");
        strip.query();
        strip.app.pending = Some(Pending::Table);
        for item in [
            "Close",
            "Close others",
            "Close tabs to the right",
            "Close all",
        ] {
            strip.menu("alpha", item);
            assert_eq!(strip.titles(), ["alpha", "beta", "SQL Query 1"], "{item}");
        }
        for action in [
            StripAction::Close,
            StripAction::CloseOthers,
            StripAction::CloseRight,
            StripAction::CloseAll,
        ] {
            strip.app.apply_strip_action(alpha, action);
            assert_eq!(strip.app.strip_tabs().len(), 3);
        }
        // Pinning closes nothing and stays available.
        strip.menu("beta", "Pin tab");
        assert_eq!(strip.titles(), ["beta", "alpha", "SQL Query 1"]);
    }

    #[test]
    fn closing_the_loaded_table_last_lets_the_others_close_when_its_successor_must_load() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        strip.table("beta");
        let gamma = strip.table("gamma");
        strip.app.activate_strip_tab(alpha);
        // gamma has no rows cached, as after a schema change: showing it sends a request,
        // and beta could not close behind that request.
        strip
            .app
            .invalidate_context_table_snapshots(&["gamma".into()]);
        strip
            .app
            .apply_strip_action(gamma, StripAction::CloseOthers);
        assert_eq!(strip.app.strip_tabs(), [gamma]);
        assert_eq!(strip.app.showing_strip_tab(), Some(gamma));
        assert_eq!(strip.app.browse.table, "gamma");
    }

    impl Strip {
        /// A loaded table tab that the next table opened replaces.
        fn preview(&mut self, name: &str) -> StripTab {
            self.app.prepare_table(name.into());
            self.app.table_loaded = true;
            self.app.remember_table_tab();
            StripTab::Table(self.app.active_table_tab.unwrap())
        }

        /// The rows of the all-tabs list, top to bottom.
        fn all_tabs_list(&mut self, names: &[&str]) -> Vec<String> {
            let output = self.settled();
            let count = self.app.strip_tabs().len().to_string();
            let all_tabs = tab_rect(&output, &count).expect("the all-tabs control");
            let output = self.click(all_tabs.center(), egui::PointerButton::Primary);
            let mut rows: Vec<_> = names
                .iter()
                .map(|name| (text_point(&output, name, true).unwrap().y, *name))
                .collect();
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Closed again, by a click outside it.
            self.click(
                egui::pos2(self.width - 60.0, 400.0),
                egui::PointerButton::Primary,
            );
            rows.into_iter().map(|(_, name)| name.to_owned()).collect()
        }
    }

    #[test]
    fn tables_and_editors_share_one_order_and_a_new_tab_goes_to_the_right_end() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        let first = strip.query();
        let beta = strip.table("beta");
        let second = strip.query();
        let order = ["alpha", "SQL Query 1", "beta", "SQL Query 2"];
        assert_eq!(strip.titles(), order);
        assert_eq!(strip.app.strip_tabs(), [alpha, first, beta, second]);
        // Showing a tab moves none of them, and neither do the frames in between.
        for tab in [alpha, second, beta, first] {
            strip.app.activate_strip_tab(tab);
            strip.settled();
            assert_eq!(strip.app.showing_strip_tab(), Some(tab));
            assert_eq!(strip.titles(), order);
        }
        // The next-tab and previous-tab shortcuts walk the strip as it is drawn.
        for tab in [beta, second, alpha, first] {
            strip.app.navigate_workspace_tab(true);
            assert_eq!(strip.app.showing_strip_tab(), Some(tab));
        }
        for tab in [alpha, second, beta] {
            strip.app.navigate_workspace_tab(false);
            assert_eq!(strip.app.showing_strip_tab(), Some(tab));
        }
        // The all-tabs list has them in the strip's order too.
        strip.width = 420.0;
        assert_eq!(strip.all_tabs_list(&order), order);
        strip.width = 1000.0;

        // An editor closed and opened again is a new tab: at the right end, as a
        // table opened is.
        strip.app.apply_strip_action(first, StripAction::Close);
        assert_eq!(strip.titles(), ["alpha", "beta", "SQL Query 1"]);
        strip.app.reopen_tab();
        let reopened = strip.app.showing_strip_tab().unwrap();
        assert_eq!(strip.app.strip_tabs(), [alpha, beta, second, reopened]);
        let gamma = strip.table("gamma");
        assert_eq!(
            strip.app.strip_tabs(),
            [alpha, beta, second, reopened, gamma]
        );
        assert_eq!(
            strip.titles(),
            ["alpha", "beta", "SQL Query 1", "SQL Query 2", "gamma"]
        );
        // An editor opened from an empty strip's last closed one as well.
        for tab in strip.app.strip_tabs() {
            strip.app.apply_strip_action(tab, StripAction::Close);
        }
        assert!(strip.app.strip_tabs().is_empty());
        let delta = strip.table("delta");
        strip.app.show_query();
        let shown = strip.app.showing_strip_tab().unwrap();
        assert_eq!(strip.app.strip_tabs(), [delta, shown]);
    }

    #[test]
    fn a_table_opened_in_the_previews_place_stands_where_the_preview_stood() {
        let mut strip = strip();
        strip.table("alpha");
        strip.preview("orders");
        strip.query();
        strip.query();
        let order =
            |preview: &str| ["alpha", preview, "SQL Query 1", "SQL Query 2"].map(str::to_owned);
        assert_eq!(strip.titles(), order("orders"));
        let output = strip.settled();
        assert!(italic(&output, "orders") && !italic(&output, "alpha"));
        // Another table takes the preview's tab, from an editor: in its place, and
        // a preview too.
        let customers = strip.preview("customers");
        assert_eq!(strip.titles(), order("customers"));
        assert_eq!(strip.app.showing_strip_tab(), Some(customers));
        assert!(italic(&strip.settled(), "customers"));
        // And again, from the preview itself and from another table's tab.
        strip.preview("payments");
        assert_eq!(strip.titles(), order("payments"));
        strip.app.prepare_table("alpha".into());
        assert_eq!(strip.titles(), order("payments"));
        strip.preview("refunds");
        assert_eq!(strip.titles(), order("refunds"));
        // Kept, it stays where it is and is no longer replaced: the next preview is
        // a new tab at the right end.
        strip.app.keep_table_tab("refunds");
        strip.preview("invoices");
        let mut kept: Vec<_> = order("refunds").into();
        kept.push("invoices".into());
        assert_eq!(strip.titles(), kept);
        let output = strip.settled();
        assert!(italic(&output, "invoices") && !italic(&output, "refunds"));
        // A table that already has a tab is shown in that tab, where it is.
        strip.app.prepare_table("alpha".into());
        assert_eq!(strip.titles(), kept);
    }

    #[test]
    fn pinned_tabs_stay_at_the_left_in_the_order_they_have_among_the_rest() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        let first = strip.query();
        let beta = strip.table("beta");
        let second = strip.query();
        strip.app.set_strip_tab_pinned(second, true);
        strip.app.set_strip_tab_pinned(beta, true);
        assert_eq!(strip.app.strip_tabs(), [beta, second, alpha, first]);
        assert_eq!(
            strip.titles(),
            ["beta", "SQL Query 2", "alpha", "SQL Query 1"]
        );
        // A tab opened now goes to the right end, after the unpinned ones.
        let gamma = strip.table("gamma");
        assert_eq!(strip.app.strip_tabs(), [beta, second, alpha, first, gamma]);
        // Unpinned, a tab is back where it stood.
        strip.app.set_strip_tab_pinned(beta, false);
        assert_eq!(strip.app.strip_tabs(), [second, alpha, first, beta, gamma]);
        strip.app.set_strip_tab_pinned(second, false);
        assert_eq!(strip.app.strip_tabs(), [alpha, first, beta, second, gamma]);
    }

    #[test]
    fn closing_several_tabs_follows_the_order_in_the_strip() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        let first = strip.query();
        let beta = strip.table("beta");
        strip.query();
        strip.table("gamma");
        assert_eq!(
            strip.titles(),
            ["alpha", "SQL Query 1", "beta", "SQL Query 2", "gamma"]
        );
        // To the right of a tab are the tables and editors drawn after it.
        strip.menu("beta", "Close tabs to the right");
        assert_eq!(strip.titles(), ["alpha", "SQL Query 1", "beta"]);
        assert_eq!(strip.app.showing_strip_tab(), Some(beta));
        strip.menu("alpha", "Close tabs to the right");
        assert_eq!(strip.titles(), ["alpha"]);
        assert_eq!(strip.app.showing_strip_tab(), Some(alpha));
        assert!(!strip.app.strip_tab_open(first));

        let second = strip.query();
        strip.table("delta");
        let third = strip.query();
        assert_eq!(
            strip.titles(),
            ["alpha", "SQL Query 1", "delta", "SQL Query 2"]
        );
        strip.menu("SQL Query 1", "Close others");
        assert_eq!(strip.titles(), ["SQL Query 1"]);
        assert_eq!(strip.app.showing_strip_tab(), Some(second));
        assert!(!strip.app.strip_tab_open(third));
    }

    #[test]
    fn the_neighbour_in_the_strip_takes_the_screen_when_the_tab_on_screen_closes() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        let first = strip.query();
        let beta = strip.table("beta");
        let second = strip.query();
        let gamma = strip.table("gamma");
        assert_eq!(strip.app.strip_tabs(), [alpha, first, beta, second, gamma]);

        // An editor closes from its close control: the table after it shows, not the
        // editor further on.
        strip.app.activate_strip_tab(first);
        let output = strip.settled();
        let tab = tab_rect(&output, "SQL Query 1").unwrap();
        strip.click(
            egui::pos2(tab.right() - 19.0, tab.center().y),
            egui::PointerButton::Primary,
        );
        assert_eq!(strip.app.strip_tabs(), [alpha, beta, second, gamma]);
        assert_eq!(strip.app.showing_strip_tab(), Some(beta));
        assert_eq!(strip.app.browse.table, "beta");
        assert!(strip.app.view != View::Query);

        // A table closes with the shortcut: the editor after it shows, not the
        // last table.
        strip.app.close_table_tab();
        assert_eq!(strip.app.strip_tabs(), [alpha, second, gamma]);
        assert_eq!(strip.app.showing_strip_tab(), Some(second));
        assert!(strip.app.view == View::Query);
        assert!(strip.app.pending.is_none());

        // A table closes from its menu: the tab after it, here an editor again.
        strip.app.activate_strip_tab(alpha);
        strip.menu("alpha", "Close");
        assert_eq!(strip.app.strip_tabs(), [second, gamma]);
        assert_eq!(strip.app.showing_strip_tab(), Some(second));

        // The last tab of the strip closes: the one before it.
        let delta = strip.table("delta");
        strip.app.activate_strip_tab(delta);
        strip.app.close_table_tab();
        assert_eq!(strip.app.strip_tabs(), [second, gamma]);
        assert_eq!(strip.app.showing_strip_tab(), Some(gamma));
        strip.app.close_table_tab();
        assert_eq!(strip.app.showing_strip_tab(), Some(second));
        // The last editor, with the shortcut, and the strip is empty.
        let ctx = strip.ctx.clone();
        strip.app.close_active_tab_or_window(&ctx);
        assert!(strip.app.strip_tabs().is_empty());
        assert_eq!(strip.app.showing_strip_tab(), None);

        // A tab that is not on screen closes and the tab on screen stays.
        let alpha = strip.table("alpha");
        let editor = strip.query();
        let beta = strip.table("beta");
        strip.app.activate_strip_tab(alpha);
        strip.app.apply_strip_action(editor, StripAction::Close);
        assert_eq!(strip.app.showing_strip_tab(), Some(alpha));
        strip.app.apply_strip_action(beta, StripAction::Close);
        assert_eq!(strip.app.showing_strip_tab(), Some(alpha));
        assert_eq!(strip.app.strip_tabs(), [alpha]);
    }

    #[test]
    fn closing_an_editor_asks_nothing_about_changes_staged_in_an_editor() {
        let mut strip = strip();
        let first = strip.query();
        strip.table("alpha");
        let second = strip.query();
        strip.app.activate_strip_tab(first);
        // A change staged from a result under the editor belongs to no table tab.
        strip.stage_insert("alpha");
        assert!(strip.app.view == View::Query);
        strip.app.apply_strip_action(first, StripAction::Close);
        // The table is the neighbour, and the changes may not follow to it: the
        // other editor has the screen, with the changes as they were and no prompt.
        assert!(!strip.app.strip_tab_open(first));
        assert_eq!(strip.app.showing_strip_tab(), Some(second));
        assert_eq!(strip.app.changes.len(), 1);
        assert!(strip.app.navigation_confirmation.is_none());
        assert_eq!(strip.app.close_table_confirmation, None);
    }

    #[test]
    fn the_order_outlives_what_rebuilds_the_tab_lists() {
        let mut strip = strip();
        let alpha = strip.table("alpha");
        let first = strip.query();
        let beta = strip.table("beta");
        let second = strip.query();
        let gamma = strip.table("gamma");
        let order = [alpha, first, beta, second, gamma];
        assert_eq!(strip.app.strip_tabs(), order);
        // Frames, which record the table on screen in its tab again each time.
        for tab in order {
            strip.app.activate_strip_tab(tab);
            strip.settled();
            assert_eq!(strip.app.strip_tabs(), order);
        }
        // Unsaved changes parked with a tab and taken back by it.
        strip.app.activate_strip_tab(beta);
        strip.stage_insert("beta");
        strip.app.activate_strip_tab(alpha);
        assert!(strip.app.changes.is_empty());
        assert_eq!(strip.app.strip_tabs(), order);
        strip.app.activate_strip_tab(beta);
        assert_eq!(strip.app.changes.len(), 1);
        assert_eq!(strip.app.strip_tabs(), order);
        strip.app.discard_changes();
        // A schema refresh in which a table is gone takes its tab and no place.
        strip.app.activate_strip_tab(first);
        strip
            .app
            .invalidate_schema_snapshots(&["beta".to_owned()].into_iter().collect());
        assert_eq!(strip.app.strip_tabs(), [alpha, first, second, gamma]);
        strip.app.activate_strip_tab(gamma);
        strip.settled();
        assert_eq!(strip.app.strip_tabs(), [alpha, first, second, gamma]);
        assert_eq!(
            strip.titles(),
            ["alpha", "SQL Query 1", "SQL Query 2", "gamma"]
        );
        // Tables opened after a reconnect dropped the table tabs stand after the
        // editors that stayed.
        strip.app.activate_strip_tab(first);
        strip.app.table_tabs.clear();
        strip.app.active_table_tab = None;
        strip.app.browse = Browse::default();
        let delta = strip.table("delta");
        assert_eq!(strip.app.strip_tabs(), [first, second, delta]);
    }

    /// How many of the tabs were made into widgets by the last frame.
    fn drawn(strip: &Strip, tabs: &[StripTab]) -> usize {
        tabs.iter().filter(|tab| strip.drew(**tab)).count()
    }

    impl Strip {
        fn drew(&self, tab: StripTab) -> bool {
            self.ctx
                .read_response(workspace_tab_id(&self.ctx, self.app.tab_strip_key, tab))
                .is_some()
        }

        /// Texts painted below the strip, where the all-tabs list opens.
        fn listed(&mut self) -> Vec<String> {
            let output = self.frame(vec![]);
            painted(&output)
                .into_iter()
                .filter_map(|shape| match shape {
                    egui::Shape::Text(text) if text.pos.y > 36.0 => {
                        Some(text.galley.text().to_owned())
                    }
                    _ => None,
                })
                .collect()
        }
    }

    #[test]
    fn hundreds_of_tabs_cost_a_frame_only_the_tabs_in_view() {
        let mut strip = strip();
        let tabs: Vec<_> = (0..300)
            .map(|index| strip.table(&format!("table_{index:03}")))
            .collect();
        let output = strip.settled();
        // The strip is 1000 points wide and a tab at least 128: a handful are in view,
        // and only those were laid out, given hover text, a close control and a menu.
        let in_view = titles(&output).len();
        assert!((6..=9).contains(&in_view), "{in_view}");
        assert_eq!(drawn(&strip, &tabs), in_view);
        assert!(strip.drew(tabs[299]) && !strip.drew(tabs[0]) && !strip.drew(tabs[150]));

        // The order is rebuilt in the same buffer: no allocation that grows with the tabs.
        let order = &strip.app.tab_strip_order;
        let (buffer, capacity) = (order.slots.as_ptr(), order.slots.capacity());
        assert_eq!(order.slots.len(), 300);
        // What the icons need is kept for the tabs drawn lately, not for every tab,
        // and a frame that draws the same tabs looks nothing up.
        let looked_up = order.tab_objects.found.clone();
        assert!((in_view..=TAB_OBJECTS_KEPT).contains(&looked_up.len()));
        strip.frame(vec![]);
        let order = &strip.app.tab_strip_order;
        assert_eq!(
            (order.slots.as_ptr(), order.slots.capacity()),
            (buffer, capacity)
        );
        assert_eq!(order.tab_objects.found, looked_up);

        // A tab that was out of view takes clicks and its menu once it is in view.
        strip.app.activate_strip_tab(tabs[150]);
        let output = strip.settled();
        assert!(strip.drew(tabs[150]) && !strip.drew(tabs[299]));
        assert_eq!(drawn(&strip, &tabs), titles(&output).len());
        let neighbour = tab_rect(&output, "table_151").unwrap();
        strip.click(neighbour.center(), egui::PointerButton::Primary);
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[151]));
        strip.menu("table_152", "Close");
        assert_eq!(strip.app.strip_tabs().len(), 299);
        assert!(!strip.app.strip_tabs().contains(&tabs[152]));
        // Its neighbours closed up around it.
        let output = strip.settled();
        let (before, after) = (
            tab_rect(&output, "table_151").unwrap(),
            tab_rect(&output, "table_153").unwrap(),
        );
        assert!(before.right() < after.left() && after.left() - before.right() < 12.0);
    }

    #[test]
    fn the_all_tabs_list_lays_out_only_the_rows_in_view() {
        let mut strip = strip();
        let tabs: Vec<_> = (0..300)
            .map(|index| strip.table(&format!("table_{index:03}")))
            .collect();
        strip.app.set_strip_tab_pinned(tabs[7], true);
        strip.app.activate_strip_tab(tabs[150]);
        let output = strip.settled();
        let all_tabs = tab_rect(&output, "300").unwrap();
        strip.click(all_tabs.center(), egui::PointerButton::Primary);
        strip.settled();
        let listed = strip.listed();
        // A heading with the count, then the rows around the tab that is showing.
        assert!(listed.contains(&"Open tabs (300)".to_owned()), "{listed:?}");
        let rows: Vec<_> = listed
            .iter()
            .filter(|text| text.starts_with("table_"))
            .collect();
        assert!((8..=16).contains(&rows.len()), "{rows:?}");
        assert!(rows.contains(&&"table_150".to_owned()), "{rows:?}");
        assert!(
            !rows.contains(&&"table_007".to_owned()) && !rows.contains(&&"table_299".to_owned())
        );

        // Choosing a row switches to its tab and closes the list.
        let output = strip.frame(vec![]);
        let row = text_point(&output, "table_152", true).unwrap();
        strip.click(row, egui::PointerButton::Primary);
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[152]));
        assert!(!strip.listed().contains(&"Open tabs (300)".to_owned()));
    }

    #[test]
    fn the_all_tabs_list_starts_with_the_pinned_tabs() {
        let mut strip = strip();
        let tabs: Vec<_> = (0..6)
            .map(|index| strip.table(&format!("table_{index:03}")))
            .collect();
        strip.app.set_strip_tab_pinned(tabs[4], true);
        // Narrow enough that six tabs scroll: the list is offered only then.
        strip.width = 600.0;
        let output = strip.settled();
        let all_tabs = tab_rect(&output, "6").unwrap();
        let output = strip.click(all_tabs.center(), egui::PointerButton::Primary);
        let row = |name: &str| text_point(&output, name, true).unwrap();
        assert!(row("table_004").y < row("table_000").y);
        assert!(row("table_000").y < row("table_005").y);
        // Titles share one edge, after the column that holds the pin.
        assert_eq!(row("table_004").x, row("table_000").x);
    }

    #[test]
    fn a_pinned_tab_is_measured_again_when_its_title_changes() {
        let mut strip = strip();
        let query = strip.query();
        strip.table("alpha");
        strip.app.set_strip_tab_pinned(query, true);
        let output = strip.settled();
        let short = tab_rect(&output, "SQL Query 1").unwrap();
        let alpha = tab_rect(&output, "alpha").unwrap();
        let index = strip.app.tabs.iter().position(|tab| tab.open).unwrap();
        strip.app.tabs[index].source_name = Some("quarterly totals.sql".into());
        let output = strip.settled();
        let long = tab_rect(&output, "quarterly totals.sql").unwrap();
        assert!(long.width() > short.width() + 20.0, "{short:?} {long:?}");
        // The tabs after it start where it now ends.
        assert!(tab_rect(&output, "alpha").unwrap().left() > alpha.left() + 20.0);
        // Unpinned, it is an ordinary tab again and nothing stays measured.
        strip.app.set_strip_tab_pinned(query, false);
        strip.settled();
        assert!(strip.app.tab_strip_order.pinned_widths.is_empty());
    }

    impl Strip {
        /// The sidebar and the workspace together, as the window draws them.
        fn window(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            self.time += 0.05;
            let app = &mut self.app;
            self.ctx.run(
                egui::RawInput {
                    time: Some(self.time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(self.width, 500.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.sidebar(ctx);
                    app.workspace(ctx);
                },
            )
        }

        /// The primary button goes down or comes up at `pos`: one pointer event each,
        /// through egui's own click and double-click classification.
        fn button(pos: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        }

        /// Where the table's row is in the sidebar.
        fn sidebar_row(&mut self, name: &str) -> egui::Pos2 {
            let output = self.window(vec![]);
            painted(&output)
                .into_iter()
                .find_map(|shape| match shape {
                    egui::Shape::Text(text)
                        if text.galley.text() == name
                            && text.pos.x < 200.0
                            && text.pos.y > 60.0 =>
                    {
                        Some(text.pos + egui::vec2(4.0, 4.0))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no sidebar row {name}"))
        }

        /// Whether the table's tab is kept; `None` when it has no tab.
        fn kept(&self, name: &str) -> Option<bool> {
            self.app
                .table_tabs
                .iter()
                .find(|tab| tab.browse.table == name)
                .map(|tab| tab.kept)
        }
    }

    /// A window on a database with these tables and none of them open.
    fn window(tables: &[&str]) -> Strip {
        let mut strip = strip();
        strip.app.connections = false;
        strip.app.objects = tables
            .iter()
            .map(|name| Object {
                name: (*name).into(),
                kind: "table".into(),
                schema: None,
                display_name: None,
                foreign_keys: vec![],
                metadata_error: None,
                columns: Vec::new(),
                ddl: String::new(),
            })
            .collect();
        strip
    }

    /// Clicks the table's sidebar row `clicks` times, 100 ms from press to press. The
    /// first press opens the table and asks for its rows, which arrive after
    /// `rows_after` of the button events; the list takes no clicks until then.
    fn click_sidebar_table(strip: &mut Strip, name: &str, clicks: usize, rows_after: usize) {
        let row = strip.sidebar_row(name);
        let opens = strip.app.browse.table != name;
        for event in 0..2 * clicks {
            strip.window(Strip::button(row, event % 2 == 0));
            if event == 0 && opens {
                assert_eq!(strip.app.browse.table, name, "the press opens the table");
                strip.app.pending = Some(Pending::Table);
                strip.app.table_loaded = false;
            }
            if event + 1 == rows_after {
                strip.app.pending = None;
                strip.app.table_loaded = true;
            }
        }
        strip.app.pending = None;
        strip.app.table_loaded = true;
        // Past the time in which another click would count with these.
        strip.time += 1.0;
        strip.window(vec![]);
    }

    #[test]
    fn a_click_on_a_sidebar_table_opens_a_preview_and_a_double_click_a_kept_tab() {
        let mut strip = window(&["customers", "orders", "payments"]);
        click_sidebar_table(&mut strip, "orders", 1, 1);
        assert_eq!(strip.kept("orders"), Some(false));
        assert_eq!(strip.app.strip_tabs().len(), 1);
        // The double-click's own table takes the preview's place, and is kept.
        click_sidebar_table(&mut strip, "customers", 2, 1);
        assert_eq!(strip.kept("customers"), Some(true));
        assert_eq!(strip.kept("orders"), None);
        // A click on a third opens it beside the kept one, as a preview again.
        click_sidebar_table(&mut strip, "payments", 1, 1);
        assert_eq!(strip.kept("payments"), Some(false));
        assert_eq!(strip.kept("customers"), Some(true));
        assert_eq!(strip.app.strip_tabs().len(), 2);
        // A double-click on the row of a preview that is already open keeps it.
        click_sidebar_table(&mut strip, "payments", 2, 0);
        assert_eq!(strip.kept("payments"), Some(true));
    }

    #[test]
    fn a_double_click_on_a_sidebar_table_keeps_it_while_its_rows_are_on_their_way() {
        // The rows arrive after the first release, between the clicks, after the second
        // press, and after the double-click is over.
        for rows_after in 2..=5 {
            let mut strip = window(&["customers", "orders"]);
            // An earlier click, on another row.
            click_sidebar_table(&mut strip, "orders", 1, 1);
            click_sidebar_table(&mut strip, "customers", 2, rows_after);
            assert_eq!(
                strip.kept("customers"),
                Some(true),
                "rows after {rows_after} button events"
            );
            assert_eq!(strip.app.strip_tabs().len(), 1);
        }

        // Both clicks delivered on one frame, as an automated pointer can.
        let mut strip = window(&["customers", "orders"]);
        click_sidebar_table(&mut strip, "orders", 1, 1);
        let row = strip.sidebar_row("customers");
        let events = [true, false, true, false]
            .into_iter()
            .flat_map(|pressed| Strip::button(row, pressed))
            .collect();
        strip.window(events);
        assert_eq!(strip.kept("customers"), Some(true));
    }

    /// Double-clicks at `pos` in the strip, 200 ms from click to click on frames 10 ms
    /// apart: time enough for the strip to have scrolled a tab into view in between.
    fn double_click(strip: &mut Strip, pos: egui::Pos2) {
        strip.time += 2.0;
        let frame = |strip: &mut Strip, events| {
            strip.time -= 0.04;
            strip.frame(events);
        };
        for click in 0..2 {
            frame(strip, Strip::button(pos, true));
            frame(strip, Strip::button(pos, false));
            for _ in 0..18 * (1 - click) {
                frame(strip, vec![]);
            }
        }
        strip.settled();
    }

    /// A point on the title of a tab that is cut off at the end of the strip, chosen so
    /// that once the strip has brought the tab into view its close control is there.
    fn title_that_the_close_control_replaces(
        strip: &Strip,
        output: &egui::FullOutput,
        title: &str,
    ) -> egui::Pos2 {
        let (tab, clip) = tab_and_clip(output, title).unwrap();
        let scrolls = tab.right() - clip.right() + ui_spacing(strip);
        assert!(scrolls > 30.0, "{tab:?} in {clip:?}");
        let pos = egui::pos2(tab.right() - 19.0 - scrolls, tab.center().y);
        assert!(pos.x > tab.left() + 12.0 && pos.x < clip.right());
        pos
    }

    #[test]
    fn a_double_click_on_a_tab_keeps_it_even_when_the_strip_scrolls_it_into_view() {
        // The preview that is showing: both clicks land on its title.
        let mut strip = strip();
        strip.app.prepare_table("preview".into());
        strip.app.table_loaded = true;
        let output = strip.settled();
        assert_eq!(strip.kept("preview"), Some(false));
        double_click(&mut strip, tab_rect(&output, "preview").unwrap().center());
        assert_eq!(strip.kept("preview"), Some(true));

        // A preview cut off at the end of the strip while another tab shows. The first
        // click shows it, the strip brings it into view, and that puts its close control
        // where its title was: the second click is still a click on this tab.
        let mut strip = self::strip();
        // Wide enough that the seventh tab is half in view.
        strip.width = 1064.0;
        let tabs: Vec<_> = (0..12)
            .map(|index| strip.table(&format!("table_{index:02}")))
            .collect();
        strip.app.table_tabs[6].kept = false;
        strip.app.activate_strip_tab(tabs[0]);
        let output = strip.settled();
        let title = title_that_the_close_control_replaces(&strip, &output, "table_06");
        double_click(&mut strip, title);
        let output = strip.frame(vec![]);
        let moved = tab_rect(&output, "table_06").expect("the tab is still open");
        // The close control did come under the pointer.
        assert!((moved.right() - 19.0 - title.x).abs() < 1.0, "{moved:?}");
        assert_eq!(strip.kept("table_06"), Some(true));
        assert_eq!(strip.app.showing_strip_tab(), Some(tabs[6]));
        assert_eq!(strip.app.strip_tabs().len(), 12);

        // An editor's tab has nothing to keep, and is not closed that way either.
        let mut strip = self::strip();
        strip.width = 1064.0;
        for index in 0..6 {
            strip.table(&format!("table_{index:02}"));
        }
        let editor = strip.query();
        strip.query();
        strip.query();
        let first = strip.app.strip_tabs()[0];
        strip.app.activate_strip_tab(first);
        let output = strip.settled();
        // Table tabs come first in the strip: the first editor is the last tab in view.
        let name = titles(&output).pop().unwrap();
        assert!(name.starts_with("SQL Query"), "{name}");
        let title = title_that_the_close_control_replaces(&strip, &output, &name);
        double_click(&mut strip, title);
        let output = strip.frame(vec![]);
        let moved = tab_rect(&output, &name).expect("the tab is still open");
        assert!((moved.right() - 19.0 - title.x).abs() < 1.0, "{moved:?}");
        assert_eq!(strip.app.showing_strip_tab(), Some(editor));
        assert_eq!(strip.app.strip_tabs().len(), 9);

        // Clicks on a close control in quick succession still close a run of tabs: each
        // tab's neighbour comes under the pointer in its place.
        let mut strip = self::strip();
        let tabs: Vec<_> = (0..12)
            .map(|index| strip.table(&format!("table_{index:02}")))
            .collect();
        strip.app.activate_strip_tab(tabs[0]);
        let output = strip.settled();
        let tab = tab_rect(&output, "table_02").unwrap();
        double_click(&mut strip, egui::pos2(tab.right() - 19.0, tab.center().y));
        assert_eq!(strip.app.strip_tabs().len(), 10);
        assert_eq!(strip.kept("table_02"), None);
        assert_eq!(strip.kept("table_03"), None);
    }

    #[test]
    fn a_pinned_editor_is_restored_pinned_and_older_files_load_unpinned() {
        let mut strip = strip();
        let query = strip.query();
        strip.app.set_strip_tab_pinned(query, true);
        let mut storage = MemoryStorage::default();
        eframe::App::save(&mut strip.app, &mut storage);
        let prefs: Preferences = eframe::get_value(&storage, "workspace").unwrap();
        assert!(prefs.documents[0].tab_pinned);
        let mut restored = Rustable::with_optional_connection(&strip.ctx, prefs, None, None);
        assert!(restored.tabs[0].open && restored.tabs[0].tab_pinned);
        assert_eq!(
            restored
                .strip_tabs()
                .into_iter()
                .filter(|tab| restored.strip_tab_pinned(*tab))
                .count(),
            1
        );

        // Closing unpins, and an unpinned editor writes the file as before.
        restored.pending = None;
        restored.close_tab(0);
        assert!(!restored.tabs[0].tab_pinned);
        eframe::App::save(&mut restored, &mut storage);
        assert!(
            !storage
                .get_string("workspace")
                .unwrap()
                .contains("tab_pinned")
        );

        storage.set_string("workspace", "(documents:[(sql:\"SELECT 7;\")])".into());
        let prefs: Preferences = eframe::get_value(&storage, "workspace").unwrap();
        assert!(!prefs.documents[0].tab_pinned);
        let legacy = Rustable::with_optional_connection(&strip.ctx, prefs, None, None);
        assert_eq!(legacy.tabs[0].sql, "SELECT 7;");
        assert!(!legacy.tabs[0].tab_pinned);
    }
}
