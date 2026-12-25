// Copied unchanged into the baseline by scripts/ui-performance.py --connection-list.
// Uses only what the manager had before its list became a column, so both sides
// draw the same saved connections with the same input.
#[test]
#[ignore = "release-mode saved-connection list CPU comparison"]
fn connection_list_frame_benchmark() {
    for count in [20_usize, 200, 2000] {
        for phase in ["idle", "scroll", "search"] {
            let ctx = egui::Context::default();
            let mut app =
                Rustable::with_optional_connection(&ctx, Preferences::default(), None, None);
            app.connections = true;
            let groups: Vec<_> = (0..10)
                .map(|index| {
                    app.prefs
                        .saved_connections
                        .add_group(format!("Group {index:02}"))
                        .unwrap()
                })
                .collect();
            for index in 0..count {
                let mut profile = Profile::draft(
                    format!("List fixture {index:04}"),
                    ConnectionKind::SQLite {
                        path: PathBuf::from(":memory:"),
                    },
                );
                // Every eleventh connection has no group.
                profile.group = groups.get(index % 11).copied();
                app.prefs.saved_connections.add_profile(profile).unwrap();
            }
            // Over the list in the centred layout and in the column layout alike.
            let pointer = egui::pos2(230.0, 400.0);
            let searches = ["", "f", "fixture 01", "group 03", "no such connection"];
            let mut samples = Vec::new();
            for frame in 0..180 {
                let mut events = Vec::new();
                match phase {
                    "scroll" => {
                        events.push(egui::Event::PointerMoved(pointer));
                        events.push(egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0.0, if frame % 40 < 20 { -40.0 } else { 40.0 }),
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                    // A new search text every sixth frame, as typing would give.
                    "search" => {
                        app.connection_manager.search = searches[(frame / 6) % searches.len()].into()
                    }
                    _ => {}
                }
                let input = egui::RawInput {
                    events,
                    time: Some(frame as f64 / 120.0 + if frame >= 100 { 30.0 } else { 0.0 }),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 820.0),
                    )),
                    ..Default::default()
                };
                let start = std::time::Instant::now();
                let output = ctx.run(input, |ctx| app.connections_window(ctx));
                std::hint::black_box(
                    ctx.tessellate(output.shapes.clone(), output.pixels_per_point),
                );
                if frame >= 20 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.0);
                }
                if phase == "idle" {
                    // The first connection with no group leads the list in both layouts.
                    assert!(
                        painted_text(&output, "List fixture 0010").is_some(),
                        "the list is on screen"
                    );
                }
            }
            samples.sort_by(f64::total_cmp);
            crate::ui_benchmark::report(&format!("connections/list/{count}/{phase}"), &samples);
        }
    }
}
