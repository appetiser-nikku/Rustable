//! Shared SQL/Redis control conventions. Preserve SQL's established geometry.
use eframe::egui::{self, Stroke};
pub(crate) const BUTTON_HEIGHT: f32 = 23.0;
pub(crate) fn base_spacing(spacing: &mut egui::Spacing) {
    spacing.item_spacing = egui::vec2(6.0, 3.0);
    spacing.button_padding = egui::vec2(8.0, 4.0);
    spacing.interact_size.y = BUTTON_HEIGHT;
}
/// Primary actions use the selection background and its matching foreground.
pub(crate) fn primary_button(ui: &egui::Ui, label: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(label.into()).color(ui.visuals().selection.stroke.color))
        .fill(ui.visuals().selection.bg_fill)
}

/// Match the custom pagination controls across every interaction state.
pub(crate) fn rounded_action_buttons(ui: &mut egui::Ui) {
    let widgets = &mut ui.visuals_mut().widgets;
    for widget in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(5);
    }
}

/// The New button of a connection list's footer: the label after the Lucide plus,
/// at the shared button height. `menu` adds the chevron of a button that opens one.
pub(crate) fn new_button(ui: &mut egui::Ui, label: &str, menu: bool) -> egui::Response {
    let padding = ui.spacing().button_padding.x;
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        egui::Color32::PLACEHOLDER,
    );
    let chevron = if menu { 6.0 + 12.0 } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(
            padding + 14.0 + 6.0 + galley.size().x + chevron + padding,
            BUTTON_HEIGHT,
        ),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let visuals = ui.style().interact(&response);
    ui.painter().rect(
        rect.expand(visuals.expansion),
        visuals.corner_radius,
        visuals.weak_bg_fill,
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let color = visuals.text_color();
    crate::icons::paint(
        ui.painter(),
        egui::pos2(rect.left() + padding + 7.0, rect.center().y),
        "plus",
        14.0,
        color,
    );
    ui.painter().galley(
        egui::pos2(
            rect.left() + padding + 20.0,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
    if menu {
        crate::icons::paint(
            ui.painter(),
            egui::pos2(rect.right() - padding - 6.0, rect.center().y),
            "chevron-down",
            12.0,
            color,
        );
    }
    response
}

/// Menu row with a reserved check column, so labels align whether or not they are chosen.
pub(crate) fn menu_check(ui: &mut egui::Ui, checked: bool, label: &str) -> egui::Response {
    let padding = ui.spacing().button_padding;
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        egui::Color32::PLACEHOLDER,
    );
    let size = egui::vec2(
        22.0 + galley.size().x + 2.0 * padding.x,
        (galley.size().y + 2.0 * padding.y).max(ui.spacing().interact_size.y),
    );
    let (rect, response) = ui.allocate_at_least(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), checked, label)
    });
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
    }
    if checked {
        crate::icons::paint(
            ui.painter(),
            egui::pos2(rect.left() + padding.x + 7.0, rect.center().y),
            "check",
            14.0,
            visuals.text_color(),
        );
    }
    ui.painter().galley(
        egui::pos2(
            rect.left() + padding.x + 22.0,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        visuals.text_color(),
    );
    response
}

/// The size of a section label: the SQL sidebar draws its Tables and Views headings
/// at it.
pub(crate) const SECTION_LABEL_SIZE: f32 = 11.0;

/// A quiet label that heads a section of a list, a menu or a card.
pub(crate) fn section_label(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.label(egui::RichText::new(text).size(SECTION_LABEL_SIZE).weak())
}

/// A search field on its own surface: the search icon, the text, and a clear button
/// whose slot is kept while the text is empty. Returns the text field and whether the
/// text changed, by typing or by the clear button.
pub(crate) fn search_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    hint: &str,
    text: &mut String,
) -> (egui::Response, bool) {
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(12.0)
        .inner_margin(egui::Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let editor_width = (ui.available_width() - 14.0 - 18.0 - 8.0).max(0.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(14.0, 20.0), egui::Sense::hover());
                crate::icons::paint(
                    ui.painter(),
                    rect.center(),
                    "search",
                    14.0,
                    ui.visuals().weak_text_color(),
                );
                let search_response = ui.add_sized(
                    [editor_width, 20.0],
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .vertical_align(egui::Align::Center)
                        .frame(false)
                        .margin(egui::Margin::ZERO)
                        .hint_text(hint)
                        .desired_width(editor_width),
                );
                let mut changed = search_response.changed();
                if search_response.has_focus() {
                    ui.ctx().memory_mut(|memory| {
                        memory.set_focus_lock_filter(
                            search_response.id,
                            egui::EventFilter {
                                vertical_arrows: true,
                                horizontal_arrows: true,
                                ..Default::default()
                            },
                        )
                    });
                }
                // Reserve this slot even while empty. Neither text-edit margins nor
                // button padding may grow a column/window during repeated layout.
                let (clear_rect, response) = ui.allocate_exact_size(
                    egui::vec2(18.0, 20.0),
                    if text.is_empty() {
                        egui::Sense::hover()
                    } else {
                        egui::Sense::click()
                    },
                );
                if !text.is_empty() {
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            "Clear search",
                        )
                    });
                    crate::icons::paint(
                        ui.painter(),
                        clear_rect.center(),
                        "x",
                        12.0,
                        ui.visuals().weak_text_color(),
                    );
                    if response.on_hover_text("Clear search").clicked() {
                        text.clear();
                        changed = true;
                    }
                }
                (search_response, changed)
            })
            .inner
        })
        .inner
}

/// Same pill geometry, active inset and separators as the SQL table view switch.
pub(crate) fn segments<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    current: &mut T,
    segments: &[(T, &str, f32)],
) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(segments.iter().map(|s| s.2).sum(), 28.0),
        egui::Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, 6.0, ui.visuals().widgets.inactive.weak_bg_fill);
    let mut x = rect.left();
    for (index, (view, title, width)) in segments.iter().enumerate() {
        let segment =
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(*width, rect.height()));
        let response = ui.interact(segment, ui.id().with((id, index)), egui::Sense::click());
        if response.clicked() {
            *current = *view;
        }
        if *current == *view {
            ui.painter()
                .rect_filled(segment.shrink(1.0), 5.0, ui.visuals().selection.bg_fill);
        }
        if index > 0 && *current != *view && *current != segments[index - 1].0 {
            ui.painter().line_segment(
                [
                    egui::pos2(x, rect.top() + 6.0),
                    egui::pos2(x, rect.bottom() - 6.0),
                ],
                Stroke::new(1.0_f32, ui.visuals().weak_text_color().gamma_multiply(0.7)),
            );
        }
        let color = if *current == *view {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().text_color()
        };
        ui.painter().text(
            segment.center(),
            egui::Align2::CENTER_CENTER,
            *title,
            egui::FontId::proportional(13.0),
            color,
        );
        x += width;
    }
}

/// Shared bounded report table: enclosed surface, distinct header, quiet striping,
/// aligned metrics and truncation with full-value tooltips. Callers own paging.
pub(crate) fn report_table(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    headers: [&str; 3],
    rows: &[[String; 3]],
    numeric: [bool; 3],
    height: f32,
) {
    report_table_inner(ui, id, title, headers, rows, numeric, (0.0, height));
}

/// Equal-height dashboard panels, with row-aligned scrolling inside each panel.
pub(crate) fn report_table_fixed(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    headers: [&str; 3],
    rows: &[[String; 3]],
    numeric: [bool; 3],
    height: f32,
) {
    report_table_inner(ui, id, title, headers, rows, numeric, (height, height));
}

fn report_table_inner(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    headers: [&str; 3],
    rows: &[[String; 3]],
    numeric: [bool; 3],
    height: (f32, f32),
) {
    use egui_extras::{Column, TableBuilder};
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(20, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong(title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(format!("{} entries", rows.len()));
                });
            });
            ui.add_space(6.0);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(20.0, 0.0);
                ui.visuals_mut().clip_rect_margin = 0.0;
                ui.visuals_mut().faint_bg_color = ui
                    .visuals()
                    .widgets
                    .inactive
                    .weak_bg_fill
                    .gamma_multiply(0.25);
                let numeric_width = (ui.available_width() * 0.19).clamp(72.0, 140.0);
                let trailing_detail = headers[2] == "Command"
                    || headers[2] == "Slots / node ID"
                    || headers[2] == "Value / rule";
                let peak = if headers[1] == "Memory" {
                    rows.iter()
                        .filter_map(|r| r[1].parse::<u64>().ok())
                        .max()
                        .unwrap_or(1)
                        .max(1)
                } else {
                    1
                };
                table_header_background(ui, 32.0);
                TableBuilder::new(ui)
                    .id_salt(id)
                    .striped(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .max_scroll_height(height.1)
                    .min_scrolled_height(height.0)
                    .auto_shrink([false, height.0 == 0.0])
                    .column(if trailing_detail {
                        Column::initial(170.0).clip(true)
                    } else {
                        Column::remainder().at_least(100.0).clip(true)
                    })
                    .column(Column::exact(numeric_width).clip(true))
                    .column(if trailing_detail {
                        Column::remainder().clip(true)
                    } else {
                        Column::exact(numeric_width.max(100.0)).clip(true)
                    })
                    .header(32.0, |mut row| {
                        for (i, header) in headers.iter().enumerate() {
                            row.col(|ui| {
                                ui.with_layout(
                                    if numeric[i] {
                                        egui::Layout::right_to_left(egui::Align::Center)
                                    } else {
                                        egui::Layout::left_to_right(egui::Align::Center)
                                    },
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(*header)
                                                .size(12.0)
                                                .strong()
                                                .color(ui.visuals().weak_text_color()),
                                        );
                                    },
                                );
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(32.0, rows.len(), |mut row| {
                            let index = row.index();
                            for (i, value) in rows[index].iter().enumerate() {
                                row.col(|ui| {
                                    ui.with_layout(
                                        if numeric[i] {
                                            egui::Layout::right_to_left(egui::Align::Center)
                                        } else {
                                            egui::Layout::left_to_right(egui::Align::Center)
                                        },
                                        |ui| {
                                            if i == 1 && headers[i] == "Memory" {
                                                let r = ui.max_rect();
                                                let fraction = value.parse::<u64>().unwrap_or(0)
                                                    as f32
                                                    / peak as f32;
                                                let bar = egui::Rect::from_min_size(
                                                    egui::pos2(r.left(), r.bottom() - 3.0),
                                                    egui::vec2(r.width() * fraction, 2.0),
                                                );
                                                ui.painter().rect_filled(
                                                    bar,
                                                    1.0,
                                                    ui.visuals()
                                                        .selection
                                                        .bg_fill
                                                        .gamma_multiply(0.6),
                                                );
                                            }
                                            let value_text = if numeric[i] && headers[i] == "Memory"
                                            {
                                                human_bytes(value)
                                            } else {
                                                value.clone()
                                            };
                                            ui.add(
                                                egui::Label::new(
                                                    if numeric[i]
                                                        || matches!(
                                                            headers[i],
                                                            "Type" | "Remaining TTL"
                                                        )
                                                    {
                                                        egui::RichText::new(value_text)
                                                    } else {
                                                        egui::RichText::new(value_text).monospace()
                                                    },
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(value);
                                        },
                                    );
                                });
                            }
                        })
                    });
            });
            if rows.is_empty() {
                ui.add_space(12.0);
                ui.weak("No entries in this snapshot.");
                ui.add_space(12.0);
            }
        });
}
fn human_bytes(value: &str) -> String {
    let Ok(bytes) = value.parse::<u64>() else {
        return value.into();
    };
    if bytes >= 1048576 {
        format!("{:.2} MiB", bytes as f64 / 1048576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// Paint once before TableBuilder: a continuous header across column gutters.
pub(crate) fn table_header_background(ui: &egui::Ui, height: f32) {
    let rect = egui::Rect::from_min_size(
        ui.next_widget_position(),
        egui::vec2(ui.available_width(), height),
    )
    .expand2(egui::vec2(ui.spacing().item_spacing.x * 0.5, 0.0));
    ui.painter()
        .rect_filled(rect, 3.0, ui.visuals().widgets.inactive.weak_bg_fill);
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}

pub(crate) fn table_header(ui: &mut egui::Ui, label: &str) {
    let rect = ui.max_rect();
    ui.painter()
        .rect_filled(rect, 0.0, ui.visuals().widgets.inactive.weak_bg_fill);
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    ui.add(egui::Label::new(egui::RichText::new(label).strong().size(12.0)).truncate());
}
pub(crate) fn table_surface<R>(
    ui: &mut egui::Ui,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(20, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(20.0, 0.0);
            ui.visuals_mut().clip_rect_margin = 0.0;
            ui.visuals_mut().faint_bg_color = ui
                .visuals()
                .widgets
                .inactive
                .weak_bg_fill
                .gamma_multiply(0.25);
            content(ui)
        })
}

#[cfg(test)]
mod new_button_tests {
    use super::*;
    #[test]
    fn new_button_has_the_shared_height_with_or_without_a_menu() {
        let ctx = egui::Context::default();
        let mut rects = Vec::new();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                base_spacing(ui.spacing_mut());
                rects.push(new_button(ui, "New", false).rect);
                rects.push(new_button(ui, "New", true).rect);
                // The manager's own button padding changes the width alone.
                ui.spacing_mut().button_padding = egui::vec2(10.0, 5.0);
                rects.push(new_button(ui, "New", true).rect);
            });
        });
        assert!(rects.iter().all(|rect| rect.height() == BUTTON_HEIGHT));
        // The chevron and its gap are all that a menu adds.
        assert!((rects[1].width() - rects[0].width() - 18.0).abs() < 0.01);
        assert!((rects[2].width() - rects[1].width() - 4.0).abs() < 0.01);
    }
}

#[cfg(test)]
mod section_label_tests {
    use super::*;
    #[test]
    fn section_label_is_quiet_text_at_the_sql_sidebar_heading_size() {
        let ctx = egui::Context::default();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                section_label(ui, "Open (3)");
            });
        });
        fn find(shape: &egui::Shape) -> Option<std::sync::Arc<egui::Galley>> {
            match shape {
                egui::Shape::Text(text) => Some(text.galley.clone()),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(find),
                _ => None,
            }
        }
        let galley = output
            .shapes
            .iter()
            .find_map(|clipped| find(&clipped.shape))
            .expect("the label");
        assert_eq!(galley.text(), "Open (3)");
        let format = &galley.job.sections[0].format;
        // Not the 9 point small text, which a heading is hard to read in.
        assert_eq!(format.font_id, egui::FontId::proportional(11.0));
        assert_eq!(format.color, ctx.style().visuals.weak_text_color());
    }
}

#[cfg(test)]
mod search_field_tests {
    use super::*;
    #[test]
    fn clear_button_empties_the_text_and_reports_the_change() {
        let ctx = egui::Context::default();
        let mut text = String::from("alt");
        let mut frame = |events: Vec<egui::Event>| {
            let mut result = None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 200.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let id = egui::Id::new("search-under-test");
                        let (field, changed) = search_field(ui, id, "Search…", &mut text);
                        result = Some((field.rect, changed, text.clone()));
                    });
                },
            );
            result.unwrap()
        };
        let (field, changed, _) = frame(vec![]);
        assert!(!changed);
        // The clear button's slot follows the text, inside the same surface.
        let clear = egui::pos2(field.right() + 13.0, field.center().y);
        frame(vec![egui::Event::PointerMoved(clear)]);
        let mut click = |pressed| {
            frame(vec![egui::Event::PointerButton {
                pos: clear,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }])
        };
        click(true);
        let (after, changed, text) = click(false);
        assert!(changed && text.is_empty());
        // The slot stays, so the field keeps its width with nothing to clear.
        assert_eq!(after, field);
        let (rest, changed, _) = frame(vec![]);
        assert!(!changed && rest == field);
    }
}

#[cfg(test)]
mod table_hover_tests {
    use super::*;
    #[test]
    fn report_header_and_rows_share_bounds_and_padding() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        let header_fill = ctx.style().visuals.widgets.inactive.weak_bg_fill;
        let stripe_fill = header_fill.gamma_multiply(0.25);
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 400.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    report_table_fixed(
                        ui,
                        "padding-regression",
                        "Top namespaces",
                        ["Namespace", "Keys", "Memory"],
                        &[["cache".into(), "600".into(), "31949".into()]],
                        [false, true, true],
                        64.0,
                    );
                });
            },
        );
        let mut header = egui::Rect::NOTHING;
        let mut stripes = egui::Rect::NOTHING;
        let mut labels = Vec::new();
        fn inspect(
            shape: &egui::Shape,
            header_fill: egui::Color32,
            stripe_fill: egui::Color32,
            header: &mut egui::Rect,
            stripes: &mut egui::Rect,
            labels: &mut Vec<(String, egui::Rect)>,
        ) {
            match shape {
                egui::Shape::Rect(r) if r.fill == header_fill => *header = header.union(r.rect),
                egui::Shape::Rect(r) if r.fill == stripe_fill => *stripes = stripes.union(r.rect),
                egui::Shape::Text(t) => labels.push((
                    t.galley.text().into(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                egui::Shape::Vec(shapes) => {
                    for s in shapes {
                        inspect(s, header_fill, stripe_fill, header, stripes, labels);
                    }
                }
                _ => {}
            }
        }
        for shape in output.shapes {
            inspect(
                &shape.shape,
                header_fill,
                stripe_fill,
                &mut header,
                &mut stripes,
                &mut labels,
            );
        }
        assert!(header.is_positive() && stripes.is_positive());
        assert!((header.left() - stripes.left()).abs() <= 1.0);
        assert!((header.right() - stripes.right()).abs() <= 1.0);
        for name in ["Namespace", "Memory", "cache", "31.2 KiB"] {
            let (_, rect) = labels
                .iter()
                .find(|(text, _)| text == name)
                .expect("table label rendered");
            assert!(
                rect.left() >= header.left() + 9.0 && rect.right() <= header.right() - 9.0,
                "{name}: {rect:?} in {header:?}"
            );
        }
    }

    #[test]
    fn row_hover_survives_pointer_over_child_text() {
        let ctx = egui::Context::default();
        let mut target = egui::Pos2::new(20.0, 20.0);
        for frame in 0..4 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 200.0),
                    )),
                    events: vec![egui::Event::PointerMoved(target)],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let state_id = ui
                            .id()
                            .with(egui::Id::new("hover-regression"))
                            .with("__table_hovered_row");
                        egui_extras::TableBuilder::new(ui)
                            .id_salt("hover-regression")
                            .sense(egui::Sense::click())
                            .column(egui_extras::Column::remainder())
                            .body(|body| {
                                body.rows(32.0, 1, |mut row| {
                                    row.col(|ui| {
                                        target = ui.label("Text inside the row").rect.center();
                                    });
                                })
                            });
                        if frame >= 2 {
                            assert_eq!(ctx.data(|data| data.get_temp::<usize>(state_id)), Some(0));
                        }
                    });
                },
            );
        }
    }
}
