// Shared with the base revision by scripts/ui-performance.py (--workspace-tabs).
// Uses only what a revision without the scrolling tab strip also has, so the same
// workspace with the same tabs is drawn on both sides.

/// A workspace with `count` kept table tabs, each loaded and empty: showing one
/// sends no request. The last one opened is showing.
fn workspace_tabs_benchmark_app(ctx: &egui::Context, count: usize) -> Rustable {
    let mut app = Rustable::with_optional_connection(ctx, Preferences::default(), None, None);
    app.connections = false;
    app.pending = None;
    for index in 0..count {
        let name = format!("table_{index:03}");
        app.prepare_table(name.clone());
        app.table_loaded = true;
        app.keep_table_tab(&name);
    }
    assert_eq!(app.table_tabs.len(), count);
    app
}

/// One timed frame. `find` is looked up in what the frame painted, outside the timing.
fn workspace_tabs_benchmark_frame(
    ctx: &egui::Context,
    app: &mut Rustable,
    time: f64,
    events: Vec<egui::Event>,
    find: Option<&str>,
) -> (f64, Option<egui::Pos2>) {
    let start = std::time::Instant::now();
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 760.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        },
        |ctx| app.workspace(ctx),
    );
    let layout = start.elapsed();
    let found = find.and_then(|needle| workspace_tabs_benchmark_text(&output, needle));
    let start = std::time::Instant::now();
    let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
    ((layout + start.elapsed()).as_secs_f64() * 1000.0, found)
}

/// The whole table workspace, tab strip included, with few and with hundreds of
/// tabs: at rest, and switching to another tab every fourth frame.
#[test]
#[ignore = "manual workspace tab strip CPU benchmark"]
fn workspace_tab_strip_frame_benchmark() {
    for count in [8, 300] {
        for switching in [false, true] {
            let ctx = egui::Context::default();
            let mut app = workspace_tabs_benchmark_app(&ctx, count);
            let ids: Vec<u64> = app.table_tabs.iter().map(|tab| tab.id).collect();
            let mut samples = Vec::new();
            for frame in 0..180_usize {
                // Frame 100 is the first after a 30-second idle period.
                let time = frame as f64 / 60.0 + if frame >= 100 { 30.0 } else { 0.0 };
                if switching && frame % 4 == 0 {
                    // Far enough apart that the strip has to bring the tab into view.
                    app.activate_table_tab_id(ids[frame * 37 % ids.len()]);
                    assert!(app.pending.is_none(), "a loaded tab was requested again");
                }
                let (ms, _) = workspace_tabs_benchmark_frame(&ctx, &mut app, time, vec![], None);
                if frame == 0 || frame == 100 {
                    eprintln!("Tabs {count}/{switching} frame {frame}: {ms:.6}ms");
                }
                if frame >= 20 {
                    samples.push(ms);
                }
            }
            samples.sort_by(f64::total_cmp);
            crate::ui_benchmark::report(
                &format!(
                    "tabs/strip/{count}/{}",
                    if switching { "switch" } else { "idle" }
                ),
                &samples,
            );
        }
    }
}

/// Switching among 300 tabs that each hold 200 unsaved rows, every fourth frame: the
/// tab left keeps its changes and the tab shown gets its own back. The switch is
/// timed with the frame after it. Candidate-only: a revision that asks before
/// leaving unsaved changes never switches, and this never runs there.
#[test]
#[ignore = "manual unsaved tab switch CPU benchmark"]
fn workspace_tab_unsaved_switch_frame_benchmark() {
    let (count, staged) = (300, 200);
    let ctx = egui::Context::default();
    let mut app = workspace_tabs_benchmark_app(&ctx, count);
    let ids: Vec<u64> = app.table_tabs.iter().map(|tab| tab.id).collect();
    for id in &ids {
        app.activate_table_tab_id(*id);
        let table = app.browse.table.clone();
        app.changes
            .extend((0..staged as u64).map(|row| Change::InsertRow {
                id: row + 1,
                table: table.clone(),
                fields: vec![],
            }));
        app.record_changes();
    }
    let mut samples = Vec::new();
    for frame in 0..180_usize {
        // Frame 100 is the first after a 30-second idle period.
        let time = frame as f64 / 60.0 + if frame >= 100 { 30.0 } else { 0.0 };
        let start = std::time::Instant::now();
        if frame % 4 == 0 {
            app.activate_table_tab_id(ids[frame * 37 % ids.len()]);
            assert!(app.pending.is_none(), "a loaded tab was requested again");
            assert_eq!(app.changes.len(), staged, "the tab shown has its own changes");
        }
        let switch = start.elapsed().as_secs_f64() * 1000.0;
        let (ms, _) = workspace_tabs_benchmark_frame(&ctx, &mut app, time, vec![], None);
        if frame >= 20 {
            samples.push(switch + ms);
        }
    }
    samples.sort_by(f64::total_cmp);
    crate::ui_benchmark::report(&format!("tabs/unsaved/{count}/switch"), &samples);
}

fn workspace_tabs_benchmark_text(output: &egui::FullOutput, needle: &str) -> Option<egui::Pos2> {
    fn find(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == needle => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, needle)),
            _ => None,
        }
    }
    output
        .shapes
        .iter()
        .find_map(|clipped| find(&clipped.shape, needle))
}

/// The list of every tab, opened from the count button at the end of the strip and
/// scrolled with the wheel. Candidate-only: a revision without the scrolling strip
/// has no such list, and this never runs there.
#[test]
#[ignore = "manual all-tabs list CPU benchmark"]
fn workspace_tab_list_frame_benchmark() {
    let count = 300;
    let ctx = egui::Context::default();
    let mut app = workspace_tabs_benchmark_app(&ctx, count);
    let mut time = 0.0;
    let mut frame = |app: &mut Rustable, events: Vec<egui::Event>, idle: bool, find: &str| {
        time += if idle { 30.0 } else { 1.0 / 60.0 };
        workspace_tabs_benchmark_frame(&ctx, app, time, events, Some(find))
    };
    let (count_text, heading) = (count.to_string(), format!("Open tabs ({count})"));
    for _ in 0..40 {
        frame(&mut app, vec![], false, &count_text);
    }
    let button = frame(&mut app, vec![], false, &count_text)
        .1
        .expect("the count button at the end of the strip");
    for pressed in [true, false] {
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(button),
                egui::Event::PointerButton {
                    pos: button,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            false,
            &heading,
        );
    }
    let over_list = frame(&mut app, vec![], false, &heading)
        .1
        .expect("the all-tabs list is open")
        + egui::vec2(0.0, 120.0);
    let mut samples = Vec::new();
    for index in 0..180_usize {
        // Up through the list, then back down; frame 100 follows a 30-second idle period.
        let delta = if index < 90 { 60.0 } else { -60.0 };
        let (ms, open) = frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(over_list),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, delta),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            index == 100,
            &heading,
        );
        assert!(
            open.is_some(),
            "the list closed while it was being measured"
        );
        if index >= 20 {
            samples.push(ms);
        }
    }
    samples.sort_by(f64::total_cmp);
    crate::ui_benchmark::report(&format!("tabs/list/{count}"), &samples);
}
