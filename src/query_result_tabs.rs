//! A fixed-height, virtualized strip for the current run and pinned snapshots.
use super::*;

pub(super) const STRIP_HEIGHT: f32 = 36.0;
const TAB_WIDTH: f32 = 168.0;
const TAB_HEIGHT: f32 = 28.0;
const GAP: f32 = 4.0;
/// A pinned result's label starts after the pin icon.
const PINNED_INSET: f32 = 28.0;

/// A result is named after its table when the server reported that every one of
/// its columns comes from that table, and is "Result" otherwise. `number` tells
/// results of one name apart: it is shown when the tab has neighbours of its kind,
/// and always after "Result".
fn result_name(grid: &Grid, number: u64, numbered: bool) -> String {
    match &grid.source {
        Some((_, table)) if numbered => format!("{table} {number}"),
        Some((_, table)) => table.clone(),
        None => format!("Result {number}"),
    }
}

/// A result tab: its label on one line, cut with an ellipsis when it is too long.
/// A pinned result has the pin icon before the label, as a pinned workspace tab has.
fn paint_result_tab(
    ui: &egui::Ui,
    rect: egui::Rect,
    response: &egui::Response,
    label: &str,
    selected: bool,
    pinned: bool,
) {
    if !pinned {
        paint_workspace_tab(ui, rect, response, label, selected, false, 12.0);
        return;
    }
    let insets = (PINNED_INSET, 12.0);
    paint_workspace_tab_insets(ui, rect, response, label, selected, false, insets);
    crate::icons::paint(
        ui.painter(),
        egui::pos2(rect.left() + 16.0, rect.center().y),
        "pin",
        12.0,
        ui.visuals().weak_text_color(),
    );
}

impl Rustable {
    pub(super) fn query_result_tabs(&mut self, ui: &mut egui::Ui) {
        if self.tabs[self.tab].grid.fetching {
            ui.allocate_space(egui::vec2(ui.available_width(), STRIP_HEIGHT));
            return;
        }
        let tab = &mut self.tabs[self.tab];
        let count = tab.pins.items.len() + tab.results.len();
        let selected = tab
            .selected_pin
            .unwrap_or(tab.pins.items.len() + tab.result_index);
        let active_id = ui.make_persistent_id(("visible-result", tab.id));
        let reveal = ui.ctx().data_mut(|data| {
            let previous = data.get_temp::<usize>(active_id);
            data.insert_temp(active_id, selected);
            previous != Some(selected)
        });
        let mut choose = None;
        let mut close = None;
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                egui::ScrollArea::horizontal()
                    .id_salt(("query-result-tabs", tab.id))
                    .auto_shrink([false, false])
                    .max_height(TAB_HEIGHT)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show_viewport(ui, |ui, viewport| {
                        let stride = TAB_WIDTH + GAP;
                        let width = (count as f32 * stride - GAP).max(0.0);
                        let (strip, _) = ui.allocate_exact_size(
                            egui::vec2(width, TAB_HEIGHT),
                            egui::Sense::hover(),
                        );
                        let rect_for = |index: usize| {
                            egui::Rect::from_min_size(
                                strip.min + egui::vec2(index as f32 * stride, 0.0),
                                egui::vec2(TAB_WIDTH, TAB_HEIGHT),
                            )
                        };
                        if reveal && count > 0 {
                            ui.scroll_to_rect_animation(
                                rect_for(selected.min(count - 1)),
                                None,
                                egui::style::ScrollAnimation::none(),
                            );
                        }
                        let first = (viewport.left() / stride).floor().max(0.0) as usize;
                        let end = ((viewport.right() / stride).ceil() as usize).min(count);
                        let pins = tab.pins.items.len();
                        for index in first..end {
                            let pin = tab.pins.items.get(index);
                            let (name, grid) = if let Some(pin) = pin {
                                (result_name(&pin.grid, pin.id, pins > 1), &pin.grid)
                            } else {
                                let result = index - pins;
                                let grid = &tab.results[result];
                                let numbered = tab.results.len() > 1;
                                (result_name(grid, result as u64 + 1, numbered), grid)
                            };
                            let detail = if grid.columns.is_empty() {
                                format!("{} affected", grid.affected)
                            } else {
                                format!(
                                    "{}{} rows",
                                    grid.row_count(),
                                    if grid.truncated { "+" } else { "" }
                                )
                            };
                            let label = format!("{name} · {detail}");
                            let response = ui
                                .push_id(index, |ui| {
                                    ui.put(rect_for(index), |ui: &mut egui::Ui| {
                                        let (rect, response) = ui.allocate_exact_size(
                                            egui::vec2(TAB_WIDTH, TAB_HEIGHT),
                                            egui::Sense::click(),
                                        );
                                        paint_result_tab(
                                            ui,
                                            rect,
                                            &response,
                                            &label,
                                            selected == index,
                                            pin.is_some(),
                                        );
                                        response.widget_info(|| {
                                            egui::WidgetInfo::selected(
                                                egui::WidgetType::SelectableLabel,
                                                ui.is_enabled(),
                                                selected == index,
                                                if pin.is_some() {
                                                    format!("Pinned · {label}")
                                                } else {
                                                    label.clone()
                                                },
                                            )
                                        });
                                        response
                                    })
                                })
                                .inner;
                            // The pin icon stands for the word, so the hover text says it.
                            let response = if pin.is_some() {
                                response.on_hover_ui(|ui| {
                                    ui.label(format!("Pinned · {label}"));
                                })
                            } else {
                                response.on_hover_text(&label)
                            };
                            if response.clicked() {
                                choose = Some(index);
                            }
                            if pin.is_some() {
                                response.context_menu(|ui| {
                                    if ui.button("Close pinned result").clicked() {
                                        close = Some(index);
                                        ui.close();
                                    }
                                });
                            }
                        }
                    });
            });
        if let Some(index) = close {
            tab.remove_pin(index);
        } else if let Some(index) = choose {
            if let Some(pin) = tab.pins.items.get(index) {
                if !Arc::ptr_eq(&tab.grid, &pin.grid) {
                    tab.result_search.cancel();
                }
                tab.selected_pin = Some(index);
                tab.grid = pin.grid.clone();
                tab.result_pages = Default::default();
            } else {
                tab.result_index = index - tab.pins.items.len();
                tab.selected_pin = None;
                if !Arc::ptr_eq(&tab.grid, &tab.results[tab.result_index]) {
                    tab.result_search.cancel();
                }
                tab.grid = tab.results[tab.result_index].clone();
                tab.result_pages = Default::default();
            }
        }
        if close.is_some() || choose.is_some() {
            self.row_selection.clear();
            self.selected = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A result of `rows` rows whose columns all come from `table`, when one is named.
    fn result(table: Option<&str>, rows: usize) -> Arc<Grid> {
        Arc::new(Grid {
            source: table.map(|table| ("atlas".to_owned(), table.to_owned())),
            columns: vec!["id".into()],
            rows: vec![vec![Value::Integer(1)]; rows],
            ..Default::default()
        })
    }

    fn app(ctx: &egui::Context, results: Vec<Arc<Grid>>) -> Rustable {
        let mut app = Rustable::with_optional_connection(ctx, Preferences::default(), None, None);
        app.view = View::Query;
        let tab = &mut app.tabs[0];
        tab.grid = results.first().cloned().unwrap_or_default();
        tab.results = results;
        app
    }

    struct Painted {
        /// Every text with where it was painted.
        texts: Vec<(std::sync::Arc<egui::Galley>, egui::Pos2)>,
        /// The centre of every pin icon.
        pins: Vec<egui::Pos2>,
    }
    impl Painted {
        fn labels(&self) -> Vec<&str> {
            self.texts.iter().map(|(galley, _)| galley.text()).collect()
        }
        fn rect(&self, label: &str) -> egui::Rect {
            let (galley, pos) = self
                .texts
                .iter()
                .find(|(galley, _)| galley.text() == label)
                .unwrap_or_else(|| panic!("{label:?} is not painted: {:?}", self.labels()));
            galley.rect.translate(pos.to_vec2())
        }
    }

    fn frame(
        ctx: &egui::Context,
        app: &mut Rustable,
        time: f64,
        pointer: Option<egui::Pos2>,
    ) -> Painted {
        fn collect(shape: &egui::Shape, pin: Option<egui::TextureId>, painted: &mut Painted) {
            match shape {
                egui::Shape::Text(text) => painted.texts.push((text.galley.clone(), text.pos)),
                egui::Shape::Mesh(mesh) if Some(mesh.texture_id) == pin => {
                    let points: Vec<_> = mesh.vertices.iter().map(|vertex| vertex.pos).collect();
                    painted.pins.push(egui::Rect::from_points(&points).center());
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, pin, painted);
                    }
                }
                _ => {}
            }
        }
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 200.0),
                )),
                time: Some(time),
                events: pointer.map(egui::Event::PointerMoved).into_iter().collect(),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.query_result_tabs(ui));
            },
        );
        let pin = ctx
            .try_load_texture(
                "bytes://lucide/pin.svg",
                egui::TextureOptions::LINEAR,
                egui::load::SizeHint::Width(12),
            )
            .ok()
            .and_then(|poll| match poll {
                egui::load::TexturePoll::Ready { texture } => Some(texture.id),
                _ => None,
            });
        let mut painted = Painted {
            texts: Vec::new(),
            pins: Vec::new(),
        };
        for clipped in &output.shapes {
            collect(&clipped.shape, pin, &mut painted);
        }
        painted
    }

    /// Rest the pointer on a tab until its hover text is up.
    fn hover(ctx: &egui::Context, app: &mut Rustable, pos: egui::Pos2) -> Painted {
        let mut painted = frame(ctx, app, 1.0, Some(pos));
        for step in 1..=6 {
            painted = frame(ctx, app, 1.0 + f64::from(step) * 0.5, None);
        }
        painted
    }

    #[test]
    fn a_result_is_named_after_its_one_table_and_numbered_among_its_neighbours() {
        let users = result(Some("users"), 3);
        assert_eq!(result_name(&users, 1, false), "users");
        assert_eq!(result_name(&users, 2, true), "users 2");
        // A join, an expression or a write has no one table: it stays a numbered result.
        assert_eq!(result_name(&result(None, 3), 4, false), "Result 4");
        assert_eq!(result_name(&result(None, 3), 4, true), "Result 4");
    }

    #[test]
    fn result_tabs_show_table_names_and_tell_same_table_results_apart() {
        let ctx = egui::Context::default();
        let affected = Arc::new(Grid {
            affected: 1,
            ..Default::default()
        });
        let results = vec![result(Some("users"), 1), result(Some("users"), 2), affected];
        let mut app = app(&ctx, results);
        frame(&ctx, &mut app, 0.0, None);
        let painted = frame(&ctx, &mut app, 0.1, None);
        assert_eq!(
            painted.labels(),
            [
                "users 1 · 1 rows",
                "users 2 · 2 rows",
                "Result 3 · 1 affected"
            ]
        );
        assert!(painted.pins.is_empty());

        // One result beside a pin needs no number: the pin icon tells them apart.
        let mut app = app_with_pins(&ctx, &["users"], vec![result(Some("users"), 1)]);
        frame(&ctx, &mut app, 0.0, None);
        let painted = frame(&ctx, &mut app, 0.1, None);
        assert_eq!(painted.labels(), ["users · 196 rows", "users · 1 rows"]);
    }

    fn app_with_pins(ctx: &egui::Context, pins: &[&str], results: Vec<Arc<Grid>>) -> Rustable {
        let mut app = app(ctx, results);
        for (statement, table) in pins.iter().enumerate() {
            let table = Some(*table).filter(|table| !table.is_empty());
            app.tabs[0].pins.add(result(table, 196), statement).unwrap();
        }
        app
    }

    #[test]
    fn a_pinned_result_shows_the_pin_icon_and_not_the_word() {
        let ctx = egui::Context::default();
        let mut app = app_with_pins(&ctx, &["orders"], vec![result(None, 1)]);
        frame(&ctx, &mut app, 0.0, None);
        let painted = frame(&ctx, &mut app, 0.1, None);
        assert_eq!(painted.labels(), ["orders · 196 rows", "Result 1 · 1 rows"]);
        // The icon is in the pinned tab, before its label. The other tab has none.
        let label = painted.rect("orders · 196 rows");
        assert_eq!(painted.pins.len(), 1);
        let pin = painted.pins[0];
        assert!(
            pin.x < label.left() && pin.x > label.left() - 60.0,
            "{pin:?} {label:?}"
        );
        assert!((pin.y - label.center().y).abs() < 2.0);

        // Two pins of one table, and one of no table, carry the numbers they were pinned with.
        let mut app = app_with_pins(&ctx, &["orders", "orders", ""], vec![result(None, 1)]);
        frame(&ctx, &mut app, 0.0, None);
        let painted = frame(&ctx, &mut app, 0.1, None);
        assert_eq!(
            painted.labels(),
            [
                "orders 1 · 196 rows",
                "orders 2 · 196 rows",
                "Result 3 · 196 rows",
                "Result 1 · 1 rows"
            ]
        );
        assert_eq!(painted.pins.len(), 3);

        // On hover the icon is put into words.
        let hovered = hover(&ctx, &mut app, painted.rect("orders 2 · 196 rows").center());
        assert!(
            hovered.labels().contains(&"Pinned · orders 2 · 196 rows"),
            "{:?}",
            hovered.labels()
        );
    }

    #[test]
    fn a_long_table_name_is_cut_with_an_ellipsis_and_shown_in_full_on_hover() {
        let ctx = egui::Context::default();
        let name = "borealis_customer_subscription_invoice_lines";
        let results = vec![result(Some(name), 2), result(None, 1)];
        let mut app = app(&ctx, results);
        frame(&ctx, &mut app, 0.0, None);
        let painted = frame(&ctx, &mut app, 0.1, None);
        let label = format!("{name} 1 · 2 rows");
        let (galley, _) = &painted.texts[0];
        assert_eq!(galley.text(), label);
        assert!(galley.elided && galley.rows.len() == 1);
        assert!(galley.size().x <= TAB_WIDTH - 24.0);
        // The neighbour keeps its place: a long name does not widen its tab.
        let next = painted.rect("Result 2 · 1 rows");
        assert!(next.center().x > TAB_WIDTH && next.center().x < TAB_WIDTH * 2.0 + GAP + 8.0);

        let hovered = hover(&ctx, &mut app, painted.rect(&label).center());
        assert!(
            hovered
                .texts
                .iter()
                .any(|(galley, _)| galley.text() == label && !galley.elided),
            "{:?}",
            hovered.labels()
        );
    }
}
