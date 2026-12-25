# UI responsiveness regression checks

Network round trips and local UI responsiveness are independent requirements.
The initial automated gate measures CPU layout/tessellation using existing
production rendering paths. It does **not** measure input-to-screen latency,
GPU execution, the native event loop, display refresh rate or compositor behavior.

## Run a comparison

```sh
python3 scripts/ui-performance-test.py
python3 scripts/ui-performance.py --base <base-commit> --output target/ui-performance-report
```

Redis work can add `--redis` (shared browser fixtures), `--redis-connections`
(connection form), and `--redis-tools` (diagnostics and topology). The latter two
require those benchmark functions to exist in the baseline revision. With all
three flags, the runner requires all 26 cases; it never silently skips a missing
workload. New module-specific workloads are measured separately when the baseline
has no equivalent interaction, and are not reported as comparative passes.

Use an idle machine, the same mise-selected toolchain and release builds. Do not run
other builds or benchmarks concurrently. The runner creates a temporary detached
worktree for the base, builds both versions in separate target directories to
avoid reusing stale vendored dependencies across revisions, then executes five
paired runs in alternating base/candidate order, on the same machine. All test
processes run serially. It does not access saved connections or user databases.
The candidate is the current working tree; its commit and dirty status are recorded.
Each invocation needs a new/empty output directory to preserve prior evidence.

Query editor layout changes can add `--query-editor`. The runner copies the same
`query_layout_qa.rs` fixture into the baseline and measures the production workspace
with 0/4 results at 1280×760, 128 results at 760×760, and 4 results at 500×760 logical
points. Each case uses 20 warmup and 160 measured frames, cycles the selected result,
and includes a synthetic 30-second idle time jump. These are CPU layout/tessellation
measurements at the default headless scale, not native input-to-present latency.
The QA build can also capture the native view with
`RUSTABLE_QUERY_CAPTURE=/absolute/path/capture.ppm`; optional `RUSTABLE_QUERY_LIGHT=1`
and `RUSTABLE_QUERY_WIDTH=760` select the theme and logical window width. This preview
uses disposable in-memory results and never opens a database connection.

### Query footer/result-tab verification (2026-11-12)

Compared against `268c4e674466e55a57c9bbdfb74a1c3a8c8420ef` on Apple M4 Max,
macOS 27.2.1 arm64, Rust 1.99.1, release profile. Five alternating paired runs,
using the query fixtures described above at default headless scale (1×).
All 23 metrics passed. Median per-run CPU milliseconds are below; each cell
is base → candidate. Maximum is the median of per-run maxima, not a pooled maximum.

| Results / width | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| 0 / 1280 | 0.02250 → 0.02237 | 0.02504 → 0.02325 | 0.02792 → 0.02750 | 0.02879 → 0.02912 |
| 4 / 1280 | 0.05233 → 0.05412 | 0.05546 → 0.05658 | 0.06088 → 0.06017 | 0.06187 → 0.06279 |
| 128 / 760 | 0.09450 → 0.05600 | 0.10008 → 0.06008 | 0.10754 → 0.06263 | 0.10788 → 0.06892 |
| 4 / 500 | 0.05212 → 0.05454 | 0.05392 → 0.05733 | 0.06083 → 0.06246 | 0.06183 → 0.06413 |

Raw samples, build logs and environment are retained locally in
`target/query-tabs-style-performance/` (final shared workspace-tab styling). Native dark 1280×760 and light 760×760
captures at 2× scale were visually inspected in `target/query-layout-review/`.
Layout tests cover both themes, 500/760/1280 widths, a four-digit gutter,
128 results, selection, revealing offscreen selections and stable pane height.
Native frame intervals, input-to-present timing, missed frames, 60/120 Hz,
multiple windows and mixed-DPI/monitor reconnect/snapping were not measured.

Performance comparisons run locally to avoid consuming GitHub Actions minutes
on repeated release builds. Keep the raw report and summarize the relevant
before/after measurements in the PR. There is no automated GitHub performance
check or branch-protection requirement for this suite.

## Initial workloads

| Scenario | Fixture | Warmup / measured frames per run |
| --- | --- | --- |
| Grid scrolling | 500 rows × 120 columns, both axes, precise and wheel input, 1200×800 logical points | 20 / 160 |
| Workspace selection | 500 rows, 12/120 columns, inspector hidden/visible, 1440×900 | 20 / 100 |
| Sidebar | 20/200/2,000 objects, 1440×900 | 20 / 100 |

These headless egui fixtures use their default scale and a synthetic 120 Hz
input timeline where applicable. That does not simulate GPU/display presentation.
Scrolling reports layout, wheel-event layout and tessellation **separately**;
do not add their percentiles to claim a total-frame percentile. Workspace and
sidebar measure combined layout+tessellation. Wheel-event-only samples are fewer
than total frames for discrete mouse input. Small-sample p99/max values are
informational, not reliable estimates of rare real-world stalls.

The scenarios and sample counts are intentionally unchanged for comparison with
existing releases. Further coverage is needed for typing/completion, tab switches,
first use and interactions after idle. Add relevant workloads when changing those
paths. This suite alone cannot establish whole-application responsiveness.

## Results and policy

The report directory contains build logs, per-run output, `environment.json`,
`results.json` and `summary.md`. JSON includes raw sorted frame samples and
p50/p95/p99/max when the revision supports structured output. Older baselines have
rounded p50/p95 only; unavailable metrics are not fabricated. Percentiles preserve
the existing fixture convention: sorted sample at floor(N × percentile), capped
at the final sample. The comparison uses each run's p95, not a pooled percentile.

For each of 19 metrics:

- **Regression (exit 1):** candidate median p95 exceeds base by 10%, at least 80%
  of paired runs exceed 10%, and measurements are not noisy.
- **Inconclusive (exit 2):** median p95 exceeds 10% without sufficient repeatability,
  or the relative median absolute deviation of either side or the paired ratios
  exceeds 10%. Investigate/repeat under quieter conditions; do not count as pass.
- **Pass (exit 0):** neither condition applies.

Missing scenarios, invalid values, fewer than five pairs, failed builds or tests
fail the runner. Preserve the local report directory even on failure. The initial 10% threshold
is an investigation policy, not a scientifically calibrated universal limit.
Tiny rounded legacy measurements and shared-runner scheduling can cause noisy
results; inspect raw data and rerun rather than relaxing thresholds reflexively.
Do not change benchmark workload/coverage or sample counts in just one side and
present that as a performance comparison. New scenarios need a baseline measured
on the same workload; changes to the expected set are reviewed with the feature.

## Native follow-up

Keep a separate manual acceptance record for scrolling, selection, typing,
resizing, multiple windows, and moving/snapping across mixed-DPI monitors, including
reconnect and wake. At 60 Hz a frame interval is 16.67 ms; at 120 Hz it is 8.33 ms.
Those are total presentation intervals, not an allowance to spend all that time
on CPU layout. Prefer keeping existing timings over merely staying under a budget.

Native input-to-present timestamps, frame-interval distributions, missed-frame
counts and idle redraw counts are still instrumentation work to implement. The
current gate cannot detect every OpenGL/macOS window-manager problem. Do not use
it to declare the outstanding external-monitor issue fixed.

Redis command editor comparisons: `--redis-editor` adds four shared workloads
(20/200 command lines, unchanged/edited text) to `scripts/ui-performance.py`.
The exact `redis_browser_benchmark.rs` fixture is injected into both revisions.
Viewport is 1000×440 logical points, with 20 warmup and 160 measured frames.
Edited cases change one trailing character before each frame; these measure CPU
layout/tessellation after text changes, not native key-event or display latency.

### Redis full-page tools

Use `--redis-pages` with `--redis --redis-editor` to include Search (200 index
names), Analyze (50 report rows), and inactive Pub/Sub at 1200×760 logical points.
The exact shared fixture is copied to both builds. It opens the same existing
tools via their open flags; the baseline displays windows while the candidate
displays full pages. These are intentionally the before/after layouts, not
identical geometry. There are 20 warmup and 160 measured frames per run, including
a synthetic 30-second time jump after frame 100. That time jump does not measure
native wake latency or input-to-display latency. Charts add geometry in Analyze.
The command editor workload covers idle and changed drafts separately.

### Redis layout comparison — 2026-11-07

Command: `python3 scripts/ui-performance.py --base 39b4ad902c9c5f6e0ffb883ec161a3c0604034cc --redis --redis-editor --redis-pages --output target/redis-insight-layout-performance`. The unreferenced baseline snapshot preserves the other Redis roadmap work but predates the command editor and full-page layout. HEAD/index were not changed.

Apple M4 Max, macOS 27.2 arm64, rustc 1.99.1, release profile. Five alternating paired runs, serial builds and measurements, default egui scale. Editor: 1000×440; inspectors/tool pages: 1200×760. Each Redis case uses 20 warmup/160 measured frames. Raw samples, environment, shared fixture and logs are retained in `target/redis-insight-layout-performance/`. The earlier `target/redis-layout-ui-performance-final/` run predates the full-page redesign; it is not the final result.

The gate returned exit 1: five regressions and one inconclusive editor case. SQL grid/workspace, sidebar, Redis grid/chrome and string inspector passed. Analyze and Pub/Sub improved. These are CPU layout/tessellation measurements, not a claim about display latency or sustained FPS.

| Redis scenario | Base p50 / p95 / p99 ms | Candidate p50 / p95 / p99 ms | Base / candidate median maximum ms | Result |
| --- | --- | --- | --- | --- |
| redis/browser-chrome | 0.0481 / 0.0587 / 0.0617 | 0.0532 / 0.0593 / 0.0662 | 0.0653 / 0.0689 | pass |
| redis/command-editor/20/false | 0.0103 / 0.0115 / 0.0126 | 0.0238 / 0.0265 / 0.0275 | 0.0147 / 0.0282 | inconclusive |
| redis/command-editor/20/true | 0.0167 / 0.0173 / 0.0203 | 0.0331 / 0.0362 / 0.0388 | 0.0211 / 0.0408 | regression |
| redis/command-editor/200/false | 0.0122 / 0.0130 / 0.0144 | 0.0473 / 0.0520 / 0.0575 | 0.0151 / 0.0576 | regression |
| redis/command-editor/200/true | 0.0650 / 0.0728 / 0.0755 | 0.1316 / 0.1433 / 0.1985 | 0.0770 / 0.2456 | regression |
| redis/grid | 0.1184 / 0.1297 / 0.1400 | 0.1182 / 0.1313 / 0.1464 | 0.1538 / 0.1727 | pass |
| redis/hash-inspector | 0.0345 / 0.0403 / 0.0435 | 0.0522 / 0.0581 / 0.0755 | 0.0440 / 0.0836 | regression |
| redis/page/analysis | 0.0642 / 0.0701 / 0.0761 | 0.0512 / 0.0562 / 0.0657 | 0.0785 / 0.0658 | pass |
| redis/page/pubsub | 0.0437 / 0.0512 / 0.0553 | 0.0324 / 0.0356 / 0.0405 | 0.0590 / 0.0411 | pass |
| redis/page/search | 0.0469 / 0.0510 / 0.0586 | 0.0568 / 0.0622 / 0.0767 | 0.0611 / 0.0928 | regression |
| redis/string-inspector | 0.0449 / 0.0501 / 0.0549 | 0.0452 / 0.0513 / 0.0573 | 0.0557 / 0.0610 | pass |

The retained costs are deliberate layout/feature tradeoffs, not threshold exemptions:

- Command editor: changed 200-command drafts add 0.0705 ms p95 (0.0728 → 0.1433); idle 200-command drafts add 0.0390 ms. The user requested syntax colors, line numbers, focused execution shortcuts and shared SQL controls. Plain text avoids the additional colored text sections but removes the requested highlighting. The LayoutJob cache, 64 KiB highlighting fallback and 4,096-section cap remain; a custom persistent Galley cache was rejected because font-atlas/DPI changes can invalidate it. Both baseline and candidate use the same text fixture. The largest draft case has higher tails as well, shown above; no native input-latency claim is made.
- Hash inspector: 0.0403 → 0.0581 ms p95 (+0.0178 ms). The compact header and taller 22-point-row table expose more values in the same viewport. The previous fixed 300-point table and 28-point rows draw less content. Keeping that small table would underuse the wider detail workspace the user requested. Row virtualization remains; the cost is tied to visible rows, not all 200 fixture entries.
- Search: 0.0510 → 0.0622 ms p95 (+0.0112 ms). The former index selector starts collapsed; the new catalog renders a virtualized index table with per-row Query actions. A collapsed selector would avoid this work but lose the requested catalog layout. The same 200 index names are supplied to both implementations.

No thresholds or fixtures were weakened. The inconclusive 20-command idle case is not marked passed. Individual-run maxima and all sorted samples are in results.json. Native screenshots were reviewed at 1200×760 logical points / 2× capture scale. Mixed-DPI, monitor reconnection, 60/120 Hz input-to-present timing, missed frames, multiple-window motion and OS snapping were not instrumented or validated by this check.

No driver/protocol sequencing changed in this layout pass. Search first entry uses the existing index-list request; loaded catalogs (including empty ones) are reused on tab revisits, with an explicit Refresh action. Discovery pauses outside Browse. Chart data comes from existing bounded reports; no telemetry polling, preflight ping or additional metadata request was introduced. The 59 ignored Redis integration/performance tests were not claimed as passing; 131 selected Redis unit/protocol tests passed. Native Clippy passed with warnings denied; the wasm check passed with 61 existing warnings.

## Redis inspector/tool refinement comparison — 2026-11-07

Compared against the exact pre-refinement working tree snapshot
`0a41d949cd4561956c1c286d089e2011689e102d`, using
`--redis --redis-editor --redis-pages`. Raw results, environment, build logs and
all five alternating pairs are in `target/redis-refinement-performance/`.
Apple M4 Max, macOS 27.2 arm64, Rust 1.99.1, release profile; no concurrent builds
or benchmark workloads. Page fixtures use 1200×760 logical points, headless
scale 1, 20 warmups and 160 measured frames per run, including a synthetic idle
interval. The identical extended fixture is copied to both revisions. New cases
cover 100 retained Workbench commands and a 30-entry JSON draft (old modal versus
new inline editor). Command editor scenarios separately cover idle/editing.

Median per-run CPU layout+tessellation milliseconds (base → candidate):

| Case | p50 | p95 | p99 | Maximum per run |
| --- | --- | --- | --- | --- |
| Workbench with history | .0316 → .0453 | .0352 → .0503 | .0408 → .0582 | .0428 → .0870 |
| JSON draft | .0682 → .0594 | .0783 → .0646 | .0889 → .0735 | .0994 → .0922 |
| Pub/Sub empty page | .0328 → .0308 | .0364 → .0347 | .0442 → .0372 | .0656 → .0390 |
| Search index catalog | .0563 → .0565 | .0617 → .0606 | .0705 → .0729 | .0745 → .0755 |
| Analysis page | .0507 → .0493 | .0575 → .0564 | .0625 → .0616 | .0726 → .0898 |

Workbench history is a repeatable **43% p95 regression**, accepted for the
explicitly requested visible history sidebar: approximately .0151 ms additional
CPU work. The baseline retains the same 100 commands but only exposes a closed
menu. Hiding the sidebar would avoid the cost but remove the requested immediate
access; rendering all history rows would increase it. The implementation renders
only visible fixed-height rows and bounds each preview to 100 characters. It
performs no I/O, network calls or full-history filtering per frame. This is not a
performance pass merely because the absolute duration is small.

All other Redis scenarios passed except 200-command editing, which was
inconclusive (+1.8% median p95 with noisy runs). Four unrelated SQL/sidebar metrics
were also inconclusive; thresholds and fixtures were not weakened. See summary.md
for all 32 cases. Post-comparison changes only disable draft-overwriting actions
inside the closed Actions menu; benchmark rendering is unchanged.

Scope limits: the catalog case does not measure typing in the redesigned Search
editor, and the JSON case measures an idle draft, not typing latency. Pub/Sub's
empty-page comparison does not establish saturated subscription performance.
Native captures at 1200×760 logical / 2× scale verify layout, not FPS or
input-to-present latency. Mixed-DPI, multiple displays, monitor reconnection,
60/120 Hz presentation and native first-input-after-idle timing were not measured.
No database execution/protocol sequencing changed: before/after request counts
are identical; namespace aggregation uses existing MEMORY USAGE responses.

## Redis table polish and IntelliSense — 2026-11-07

Compared against `5311d86376eee8d77f1b2d65c88ac9a5f5b14456` on Apple M4 Max,
macOS 27.2 arm64, rustc 1.99.1 / LLVM 23.1.1, release profile. The shared Redis
fixture was compiled into both revisions. Five alternating pairs ran serially;
Redis cases use 20 warmups and 160 samples per run, 1200×760 logical viewport,
default egui scale (1×). The provider-only typing workload uses 50 warmups and
500 samples. Fixture source, source hashes, environment, all sorted samples and
pair-level results are retained in `target/redis-polish-performance-verified/`.

Reproduction: `python3 scripts/ui-performance.py --base 5311d86 --redis
--redis-pages --redis-editor --redis-completion --output <new-directory>` (one line).
Two exploratory runs were superseded. The final run rebuilt the frozen candidate
and reused the exact baseline release executable from the preceding runner build;
all timings were freshly measured. Its binary SHA and provenance are in
`environment.json`. No thresholds or fixtures were weakened. There were no
competing builds/benchmarks during measurement.

31 of 35 comparisons passed the unchanged 10% p95 gate. Four repeatable increases
are retained and explicitly justified below; this is not a blanket performance pass.
Values below are milliseconds; p50/p95/p99 are medians across five runs and maximum
is the largest observed sample.

| Scenario | Base p50/p95/p99/max | Candidate p50/p95/p99/max |
| --- | --- | --- |
| redis/page/analysis | 0.04850/0.05133/0.05679/0.06088 | 0.06521/0.06887/0.08650/0.09654 |
| redis/completion/commands | 0.00450/0.00567/0.00675/0.02571 | 0.01292/0.01462/0.01771/0.04767 |
| redis/completion/arguments | 0.00479/0.00504/0.00513/0.00713 | 0.01196/0.01225/0.01425/0.01575 |
| redis/completion/after-idle | 0.00475/0.00504/0.00600/0.00667 | 0.01342/0.01396/0.01717/0.01767 |

Analyze adds 0.0176 ms p95 (+34.2%) for structured table surfaces, headers,
aligned metrics and memory bars. Removing these would restore the unstyled report
that this change corrects. Rows remain virtualized and bounded; using a raw grid
or pre-rendered image would respectively lose the requested hierarchy or text
selection/hover/theme behavior. No database work was added to rendering.

Completion adds approximately 0.007–0.009 ms p95 (+143–177%) for the visible
suggestion menu, syntax/help and keyboard selection that the baseline lacks.
The same input workload runs on both; the visible output necessarily differs.
An external completion service would add latency/deployment cost, while a static
keyword list would lose argument context. The chosen local grammar is generated
once at build time, cached between edits and capped at 50 virtualized suggestions.
Ordinary 20/200-line editor workloads stayed within 3.6%; no idle polling or
per-keystroke database exchange was introduced (before/after: zero exchanges).
These are accepted costs for concrete added behavior, not threshold exemptions.

Candidate-only provider typing p50/p95/p99/max (ms): commands
0.00550/0.00621/0.00688/0.00788; options 0.00742/0.00763/0.00938/0.00971;
1,000 loaded keys 0.01108/0.01146/0.01412/0.01592. These are new-workload
measurements, not baseline passes. Binary-prefix lookup supports the full loaded
10,000-key cache without a full per-keystroke scan; correctness tests cover names
past the first 1,000 and escaped binary prefixes.

Native captures were reviewed in dark/light themes at 1200×760 logical pixels
(2× capture scale). The attempted 800-wide native capture retained the wider
window size, so it does **not** verify narrow native layout. The Mac was locked:
manual keyboard/mouse, mixed-DPI, resize/tiling, 60/120 Hz presentation and
input-to-display latency remain unverified. Automated egui input tests cover
completion acceptance/dismissal, execution shortcut ownership and copy feedback.
CPU measurements and screenshots do not close those native validation gaps.


## Final Redis UI follow-up: d9876f1 versus e3372d3

The initial standard five-pair comparison is retained in
`target/redis-value-final-performance` (command: `python3 scripts/ui-performance.py
--base e3372d361f20e6243d55bcf55585812de2f037e7 --redis --redis-pages --redis-editor
--redis-completion --output target/redis-value-final-performance`). It detected
four completion regressions and five inconclusive cases. Do not describe it as a pass.

Seven additional alternating serial pairs reused those exact compiled executables
and unchanged workloads through the script's `measure`/`compare` functions, with
no competing builds or benchmarks. Raw samples, executable paths/SHA-256/mtime,
original environment and repeat scope are in `target/redis-value-final-repeat`;
runner `/tmp/redis-repeat-measurements.py`. The removed baseline worktree meant both
executables ran from the root checkout for this repeat; these workloads use embedded
or in-memory fixtures, not files relative to cwd. Thresholds and fixtures were not
changed. All 36 non-completion-regression scenarios pass in the repeat; four
completion cases remain measured regressions, explicitly accepted below.

Machine: Apple M4 Max, macOS 27.2 arm64, Rust 1.99.1, release/thin LTO. Redis
fixtures use 1200×760 logical pixels at default egui scale, 20 warmups plus 160
samples per run; standard SQL grid/workspace/sidebar fixtures retain their original
sizes and sample settings. Completion alternates GE/GET for changed text, navigates
suggestions, and includes an after-idle time jump. Pub/Sub renders/scrolls 1,000
retained messages. These are CPU layout/tessellation measurements, not native
input-to-display latency, sustained FPS or a 120 Hz display test.

All values below are milliseconds; pairs are baseline→candidate. Maximum is the
median per-run maximum, followed by the worst single sample across the seven runs.

| Scenario | p50 | p95 | p99 | Median max | Worst max |
| --- | --- | --- | --- | --- | --- |
| redis/completion/commands | 0.012958→0.018125 | 0.014125→0.020125 | 0.022417→0.025208 | 0.032458→0.026292 | 0.034416→0.044833 |
| redis/completion/after-idle | 0.013416→0.018750 | 0.014375→0.020708 | 0.016208→0.022542 | 0.016917→0.024542 | 0.018583→0.049417 |
| redis/completion/capability | 0.012000→0.015833 | 0.012459→0.022459 | 0.014958→0.024750 | 0.019000→0.026583 | 0.023333→0.027541 |
| redis/completion/typing | 0.033666→0.044583 | 0.035167→0.048000 | 0.039041→0.052292 | 0.040250→0.054292 | 0.044667→0.071875 |
| redis/page/search | 0.116666→0.126417 | 0.124500→0.134584 | 0.127125→0.137875 | 0.130750→0.139459 | 0.147750→0.151667 |
| redis/pubsub-messages | 0.051833→0.055750 | 0.055125→0.060083 | 0.059250→0.063666 | 0.060500→0.065750 | 0.088125→0.091541 |
| redis/page/analysis-scroll | 0.107042→0.091666 | 0.115417→0.097250 | 0.117542→0.101625 | 0.119834→0.105208 | 0.146667→0.141334 |

Accepted completion cost: p95 increases 0.006–0.013 ms, with the tail measurements
shown above. The old prefix-only list excluded exact GET and did not offer inner/fuzzy
name matches. The requested shared ranking evaluates the bounded static catalog;
matching command/subcommand names are normalized once, suggestions remain capped at
50 and results recompute only when editor context changes. The initial uncached
implementation cost about 0.10 ms extra while typing; preparing names removed most
of that cost. Keeping the old exclusion/prefix-only scan would preserve speed but
fail the requested matching behavior. The popup now shows six complete rows instead
of clipping the last row, and fuzzy matching fills previously sparse lists; this
accounts for the small idle/navigation rendering increase. Avoiding those rows would
reduce visible suggestions. No extra database exchange, permanent repaint, unbounded
cache or whole-result cloning was added. This is an explicit feature/correctness
tradeoff, not a claim that the regressions passed the threshold.

Candidate-only new JSON-string editing workload (`redis_json_string_edit_frame_benchmark`)
uses a 100-item document, 700×760 viewport, idle and alternating edits, including an
after-idle clock jump. `/tmp/redis-json-string-performance.log`: idle p50/p95/p99/max
0.052916/0.059833/0.062208/0.062291 ms; editing
0.118125/0.135000/0.136875/0.137125 ms. First cold UI frame including font/layout setup
was 2.483750 ms; first editing frame 0.133708 ms. These absolute costs do not assert
parity against a nonexistent old pretty editor. Existing string-inspector comparison
passes (+1.6% p95). `/tmp/redis-completion-first-use.log` records first cold command
suggestion 0.333583 ms (including static-name preparation), warm matching p95 0.028333
ms; full completion UI costs are in the paired table above. Both manual workloads ran
serially using the exact candidate release test executable.

Native screenshots and local WASM editing/save/validation/copy checks passed as
recorded in the release checklist. High-refresh input-to-present, mixed-DPI,
multiple-monitor and native Windows/Linux/Intel Mac interactive checks remain
unverified; no claim about those is inferred from CPU timing or browser screenshots.

## macOS title-bar resize — 2026-11-12

Native diagnosis: intermediate `Resized` events arrive during title-bar fill/zoom,
and the layer-backed NSView already has `DuringViewResize` redraw policy. Its
default `ScaleAxesIndependently` placement stretches cached contents between
frames. Synchronous resize painting alone was tested in a fresh dev build and
did **not** fix the report. Adding `TopLeft` contents placement fixed the stretch
in the user's native preview test. The final patch uses the equivalent named
AppKit API once per OpenGL surface and retains synchronous resize painting.
It does not change database operations, table layout, DPI, or ordinary input
repaint scheduling. Temporary diagnostic logging was removed.

The disposable SQLite preview used the production table at 2× capture scale;
native settled screenshots were reviewed before and after resizing. The user
confirmed the animation no longer stretches. This is functional validation,
not measured input-to-present latency. `cargo build --locked --features qa` and
`cargo run --locked --example macos_gl_context_recovery` pass; the latter verifies
four painted frames after clearing the GL thread context.

Mixed-DPI movement, monitor reconnection, secondary-window animations, light
theme, 60/120 Hz presentation, missed-frame counts and idle-redraw counts remain
unverified. The CPU suite below cannot establish those properties.

Final comparison: `python3 scripts/ui-performance.py --base
44ad36b441684b87ec8e389d82c065e278f504c1 --output
target/macos-resize-final-performance` (one command). Apple M4 Max, macOS 27.2.1
arm64, Rust 1.99.1 / LLVM 23.1.1, release/thin LTO. Five alternating paired runs,
serial builds and measurements; unchanged default-scale fixtures: grid 1200×800,
20 warmups/160 samples; workspace/sidebar 1440×900, 20 warmups/100 samples.
Raw samples, p50/p95/p99/max, environment, build logs and all 19 comparisons are
retained in `target/macos-resize-final-performance/`.

18 metrics passed; precise vertical-scroll tessellation remains **inconclusive**
(exit 2). Its median p95 rose 3.35%, but paired ratios varied from 0.866 to 1.300,
with relative median absolute deviation above 10%. Only two of five pairs exceeded
10%; there is no repeatable above-threshold regression and no blanket pass.
No thresholds or fixtures were changed. The first run, retained separately in
`target/macos-resize-performance/`, predates the placement fix and had three
inconclusive metrics; it is superseded by this final-code run.

Representative timings below are median per-run values, in milliseconds; the
maximum column is the median of each run's maximum, not a pooled worst case.
Individual maxima and all sorted samples remain in `results.json`.

| Scenario | Base p50/p95/p99/max | Final p50/p95/p99/max |
| --- | --- | --- |
| Vertical precise layout | 0.234416/0.253708/0.293250/0.341542 | 0.239917/0.259042/0.329292/0.347083 |
| Vertical precise tessellation (inconclusive) | 0.042417/0.046042/0.052375/0.052542 | 0.042125/0.047583/0.051875/0.056667 |
| 120-column workspace with inspector | 0.405792/0.430875/0.450000/0.450000 | 0.408083/0.425500/0.440375/0.440375 |

These fixtures do not execute native resize callbacks. They protect existing CPU
layout/tessellation workloads; the user-confirmed native reproduction is the
functional evidence for the resize fix, with the native limitations listed above.

## SQL highlighting memory and CPU — 2026-11-12

The `--sql-highlight` runner option copies the identical fixture into the base
revision and measures uncached highlighting plus production editor layout and
headless tessellation. Fixtures are a 200-statement report (22,000 UTF-8 bytes)
and a statement containing 32,768 spaces. Layout uses 1200×800 logical pixels,
1× default scale, 20 warmup and 160 measured frames. Both unchanged text and
alternating text variants are covered, with a synthetic 30-second idle jump.
Alternating variants exercise changed-text cache lookup, not native key events;
uncached highlighting is measured separately. First-use font initialization is
in warmup, not included in the reported percentiles.

`HIGHLIGHT_MEMORY` records text capacity plus section-vector capacity times the
section size, for one retained highlighting job. This excludes allocator overhead,
font galleys, glyph atlases, other caches and whole-process RSS. The fixture and
all raw measurements are retained in the report directory. No SQL execution or
driver/protocol sequencing changes are involved.

Compared against `06088d111e10b95d96696e69b4dc403dc0ee4009` on Apple M4 Max,
macOS 27.2.1 arm64, Rust 1.99.1, release profile, five alternating serial pairs:

```sh
python3 scripts/ui-performance.py --base 06088d111e10b95d96696e69b4dc403dc0ee4009 --query-editor --sql-highlight --output target/sql-highlight-performance
```

All 29 comparisons passed the unchanged regression gate. Median per-run CPU
milliseconds are below; maximum is the worst single sample across all five runs.

| Workload | Base p50/p95/p99/max | Candidate p50/p95/p99/max |
| --- | --- | --- |
| sql/highlight/query | 0.137417/0.145875/0.149584/0.156833 | 0.087125/0.092166/0.096959/0.108208 |
| sql/layout/query/false | 0.178250/0.200708/0.209417/0.225125 | 0.085250/0.097000/0.105459/0.114625 |
| sql/layout/query/true | 0.608833/0.634208/0.643666/0.899250 | 0.356667/0.375292/0.381500/0.415458 |
| sql/highlight/whitespace | 0.519208/0.561833/0.587917/0.620375 | 0.116083/0.122708/0.125875/0.144667 |
| sql/layout/whitespace/false | 0.919750/0.954708/0.971500/1.151167 | 0.006625/0.007333/0.008500/0.028584 |
| sql/layout/whitespace/true | 4.594208/4.768417/4.855875/5.117083 | 0.889375/0.932583/0.948791/1.117750 |

Retained single-job storage: normal SQL 888,832 → 462,848 bytes (47.9% less;
5,800 → 2,400 sections), whitespace fixture 6,881,280 → 65,952 bytes (99.0%
less; 32,781 → 4 sections). Adjacent identically formatted spans are coalesced;
keyword recognition no longer allocates an uppercase identifier. No cache lifetime,
visual styling, repaint scheduling or database behavior changed. Exact glyph-mesh
and wrapping equality tests cover both themes and Unicode. Existing highlighting,
selection, incomplete-input and preview tests pass.

Raw results, fixture source and environment are in
`target/sql-highlight-performance/`. Native input-to-present, whole-process RSS,
idle wakeups and display/multi-monitor checks were not measured. These results
establish CPU and single-job allocation improvements, not whole-app memory savings.

The full-snapshot undo hotspot identified during this pass was addressed in the
following change. Its effects are not included in the highlighting-only numbers.

## Staged-edit undo history memory and CPU — 2026-11-12

History now keeps one current state and reversible replacement spans. Recording
an action compares the common prefix/suffix, clones only the changed span, and
moves replaced values into history. Undo/redo exchange owned spans, then return
an owned current-state copy as before. A no-op preserves redo; a new edit after
undo drops the abandoned future. Successful commit/discard releases history
storage. No history-depth limit or loss of undo steps is introduced. Arbitrary
large replacement spans can still require large storage; this is not a total
memory cap. Database execution, safety guards and protocol exchanges are unchanged.

The `--change-history` runner copies identical action and memory fixtures into
both revisions. CPU measurement stages 180 distinct cell changes containing
16 KiB text each, then undoes and redoes all 180. Each phase excludes its first
20 operations and measures 160; both versions return and verify the same owned
states. These are completed-action CPU times, not frame layout or physical input
timing. The fixture exercises accumulated changes to different rows, not every
possible bulk/reordering workload. Common-value comparisons still scan the
unchanged prefix/suffix; restoring an owned state still copies its values.

The separate memory workload stages 128 such changes and verifies one undo/redo
in a fresh process. `/usr/bin/time -l` measures whole-test-process peak RSS,
including the fixture, runtime and temporary returned states; it is not live-app
RSS or solely retained history. Both implementations retain all 128 undo steps.

Comparison: base `06088d111e10b95d96696e69b4dc403dc0ee4009`, Apple M4 Max,
macOS 27.2.1 arm64, Rust 1.99.1, release profile; five alternating serial pairs.
The candidate includes the preceding SQL highlighting change. All 32 comparisons
passed the unchanged regression gate, including the existing grid/workspace/sidebar,
query-editor and highlighting fixtures. The history-only timings below isolate
this second optimization from the highlighting work.

```sh
python3 scripts/ui-performance.py --base 06088d111e10b95d96696e69b4dc403dc0ee4009 --query-editor --sql-highlight --change-history --output target/change-history-performance
/usr/bin/time -l <release-test-executable> app::change_history::performance::change_history_memory_benchmark --exact --ignored --nocapture
```

CPU milliseconds: median per-run percentiles; maximum is the worst single sample
across all five runs. The changing state size is intentional and identical on both
versions; these are distributions across the same action sequence.

| Action | Base p50/p95/p99/max | Candidate p50/p95/p99/max |
| --- | --- | --- |
| history/record | 0.095625/0.164292/0.178000/0.193208 | 0.032750/0.057583/0.060167/0.066875 |
| history/undo | 0.027875/0.084000/0.096000/0.114208 | 0.018916/0.036458/0.039500/0.042583 |
| history/redo | 0.024416/0.041875/0.060458/0.085250 | 0.023791/0.041125/0.042167/0.044333 |

Peak RSS in the 128-edit test: median **144.45 → 15.41 MiB (89.3% lower)**
across five fresh processes per version, alternating order. Base range
144.45–144.47 MiB; candidate 15.36–15.45 MiB. Identical retained-value accounting
for this append workload is 8,256 large values in snapshots versus 128 in current
state plus reversible spans; no undo step is evicted. Current application edits
and temporary returned states are additional allocations on both versions.

Raw CPU samples, logs, environment and fixture are in
`target/change-history-performance/`. `memory-results.json` records every peak,
exact release executable paths and SHA-256 hashes; `*-memory-*.log` retain the
complete timing output. The memory runs used the same Cargo executables from the
comparison after the runner removed its temporary copies. No competing builds or
benchmarks ran during either measurement.

Correctness covers 2,000 deterministic mixed operations checked against snapshot
history, stable allocation ownership for unchanged values, releasing history on
clear, and the existing actual cell/bulk/insert/schema, failed-save, intermediate
save and keyboard-ownership tests. Native display/input timing and live-app memory
were not measured; there are no layout, event-loop or repaint changes.

## Search cancellation, shared SQL layout and native profiling (2026-11-12)

Result searches now cancel obsolete requests before starting their replacements.
Closing search, replacing/closing result tabs, reconnecting and dropping a search
signal cancellation; closing also releases match coordinates. Browser cancellation
terminates its worker. Empty searches do not spawn a worker. Native scans check
before compilation, each row, groups of 32 cells, large text cells and completion.
A single regex call is not preempted (the 16 MiB cell fixture takes about 1.5 ms).
Tests cover cancellation and source release, stale identities, match limits,
unicode/navigation and empty searches.

SQL syntax and wrapping now use frame-evicted immutable jobs. A narrow vendored
epaint API shares those jobs with its existing font/atlas/DPI-aware galley cache.
Resizing does not re-tokenize unchanged SQL. Tests cover shared ownership,
fractional width normalization, font/scale/theme/style changes and mesh equivalence.
See `vendor/README.md` for the fork's scope and provenance.

### Final release CPU comparison

Same-machine comparison against `06088d111e10b95d96696e69b4dc403dc0ee4009`,
Apple M4 Max, macOS 27.2.1, Rust 1.99.1, release profile, five alternating pairs.
All builds and benchmarks ran serially. Original 38 workloads and the 10% p95
threshold are unchanged. Final raw samples, exact binary hashes, fixture/build
provenance and reproducible rerun script: `target/performance-goal-chunked`.
The base binary was retained from `target/performance-goal-final`; the candidate
was rebuilt with the final chunked scanner. Unused experimental test code in the
base does not change the executed workloads. The standard rebuild command is:

```sh
python3 scripts/ui-performance.py --base 06088d111e10b95d96696e69b4dc403dc0ee4009 --query-editor --sql-highlight --change-history --result-search --output target/ui-performance
```

**37 comparisons passed; one is inconclusive, not a pass.** History undo's baseline
p95 was 0.11525/0.07617/0.06346/0.03613/0.07950 ms; candidate was
0.05763/0.03663/0.03742/0.03667/0.03621 ms. No pair exceeded +10%, but baseline
variance prevents a reliable quantified undo speedup in this run. Earlier retained
runs passed it. There are no repeatable regressions in the final comparison.

Selected medians across the five runs (milliseconds; p50 / p95 / p99 / maximum):

| Workload | Base | Candidate |
| --- | ---: | ---: |
| SQL cached layout | 0.1782 / 0.1983 / 0.2080 / 0.2130 | 0.0772 / 0.0887 / 0.0968 / 0.0981 |
| SQL editing | 0.6037 / 0.6401 / 0.7074 / 0.7127 | 0.3522 / 0.3718 / 0.3803 / 0.3964 |
| SQL resizing | 0.4741 / 0.5016 / 0.5224 / 0.5428 | 0.2632 / 0.2890 / 0.2950 / 0.2999 |
| Numeric result scan | 1.3029 / 1.3468 / 1.3551 / 1.4558 | 1.3183 / 1.3381 / 1.3589 / 1.4281 |
| Text result scan | 0.9103 / 0.9348 / 0.9473 / 0.9845 | 0.9224 / 0.9430 / 0.9530 / 0.9665 |
| Record staged change | 0.0910 / 0.1610 / 0.1677 / 0.1737 | 0.0357 / 0.0600 / 0.0651 / 0.0663 |
| Undo (inconclusive) | 0.0204 / 0.0762 / 0.0859 / 0.0913 | 0.0199 / 0.0367 / 0.0389 / 0.0424 |

Worst individual samples across all pairs: cached SQL 0.217→0.108 ms, editing
0.795→0.409 ms, resizing 0.773→0.317 ms, wide workspace 0.394→0.393 ms
without inspector and 0.455→0.448 ms with inspector. Numeric scan maximum was
1.648→1.797 ms despite unchanged p95; all raw tails are retained.

SQL/search fixtures use 20 warmups and 160 measured frames/scans per run;
SQL viewport is 1200×800 points at 1x, 200 repeated query lines and a separate
32 KiB whitespace fixture. Workspace selection uses 20 warmups, 100 measured
frames, 1440×900 points, 500 rows and 12/120 columns. All fixture definitions and
raw tails remain in the artifacts. The first query-layout frame was 1.015→0.756 ms;
first editing frame 0.677→0.424 ms; first resize frame 0.712→0.414 ms. After the
synthetic 30-second idle jump those were 0.178→0.077, 0.607→0.342 and
0.461→0.251 ms. These are CPU frames, not native wake-to-display latency.

The first combined run (`target/performance-goal-comparison`) exposed numeric-scan
overhead. Checking by groups instead of doing checkpoint bookkeeping per cell
resolved it: final numeric p95 is 1.347→1.338 ms; text scan 0.935→0.943 ms.
An experimental test-only close/render fixture caused repeatable +12–16% wide
workspace timings in `target/performance-goal-final`. Removing that fixture with
the rejected allocator experiment restored timings using the same baseline binary
(`target/workspace-performance-{investigation,without-close}`). This isolates a
compiler-output effect from unused test code; the exact compiler mechanism was
not established. Final wide-workspace p95 changes are −0.1%/+0.3%.
The intermediate rerun `target/performance-goal-verified` exposed remaining numeric
scan overhead; it is retained too. No thresholds were weakened or failing evidence
removed. Whole-process native results below do not imply those CPU-only timings
measure presentation latency.

### Native profiling method

The QA-only `RUSTABLE_NATIVE_PROFILE` fixture uses production SessionWindows,
tab closing and window archive paths with synthetic in-memory results. It reads
no saved connections/recovered documents and isolates preferences in a fresh output
directory. Large fixture construction and logging run off-thread. Background
telemetry requests do not repaint. Weak references track actual Grid release.

The macOS sampler uses libproc RUSAGE_INFO_V4 CPU ticks, interrupt/package-idle
wakeups, RSS and physical footprint. CPU uses `mach_timebase_info` (125/3 ns here),
validated against the OS process CPU clock. Early debug smoke results used an
uncalibrated conversion and unsuccessful optional child-window capture; those are
not performance evidence. Capture hooks were removed before release profiling.

```sh
python3 scripts/native-performance-compare.py --base 06088d111e10b95d96696e69b4dc403dc0ee4009 --output target/native-performance-comparison --runs 3 --seconds 8
```

This copies identical QA fixture adapters to the base, completes both release
builds before sampling, and records binary hashes, OS/hardware/toolchain, fixture
source and raw counters. Results are from three alternating pairs of fresh
processes. Startup means launch-to-first-update notification, not presentation.

### Native results and allocator investigation (2026-11-12)

Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release QA builds, 2x scale.
Root viewport 960×860 points; session windows 1280×820 points. The three-pair
medians below use two seconds settling and eight seconds sampling per phase.
All 48 phase samples reported zero wrapper UI updates during the settled interval;
all expected live-result counts passed (0, 1, 20, 1, 11, 1, 0, 0).
Interrupt wakeups remained approximately 0.37–1.12/s. CPU is percent of one core.
This fixture does not include connected database keepalives or user extensions.

| Phase | CPU % base → head | RSS MiB base → head | Footprint MiB base → head | Interrupt wakeups/s base → head |
| --- | ---: | ---: | ---: | ---: |
| launcher-idle | 0.034 → 0.033 | 138.766 → 139.047 | 141.907 → 141.845 | 1.117 → 1.117 |
| one-tab | 0.014 → 0.014 | 161.625 → 160.922 | 251.126 → 250.486 | 0.869 → 0.868 |
| tabs20 | 0.002 → 0.002 | 373.359 → 372.484 | 450.111 → 444.111 | 0.373 → 0.372 |
| close-tabs | 0.002 → 0.003 | 373.688 → 372.734 | 319.439 → 317.861 | 0.497 → 0.496 |
| three-windows | 0.008 → 0.007 | 377.703 → 375.406 | 454.720 → 456.642 | 0.869 → 0.745 |
| close-windows | 0.004 → 0.005 | 378.016 → 375.672 | 322.392 → 327.408 | 0.622 → 0.621 |
| close-last | 0.001 → 0.006 | 388.156 → 385.844 | 332.486 → 330.579 | 0.373 → 0.497 |
| close-all-windows | 0.008 → 0.005 | 388.125 → 385.797 | 187.611 → 195.251 | 0.620 → 0.620 |

Launch-to-first-update times were 424/135/134 ms for base and 410/130/132 ms
for candidate, in process order. These include first-run loader/cache effects;
OS caches were not flushed and these are not first-presentation measurements.
Whole-process memory changes are small and mixed: no broad RSS reduction is
claimed. Closing all results released every tracked Grid, while allocator and
native graphics allocations kept RSS above startup. Separate untimed vmmap
snapshots in `target/native-memory-diagnostics` identified approximately 213 MiB
resident in empty malloc small regions and about 63 MiB of IOSurface memory.

An experimental debounced background call to macOS's public
`malloc_zone_pressure_relief(NULL, 0)` returned zero bytes on all four closure
requests (1–12 microseconds per call) and did not reduce retained memory. It was
removed rather than adding an ineffective background worker. Raw debug efficacy
results are in `target/memory-reclaim-debug-profile`; their timings are not release
comparison evidence. No allocator replacement or unsafe buffer pooling is shipped.
The experimental close-results benchmark was removed with that implementation;
its raw results and identical fixture source remain in `target/performance-goal-final`.
Native profiling still covers production tab/window closure and result release.

Dark 1280-point and light 760-point native SQL previews were captured and visually
inspected (`target/performance-goal-visual/{dark,light}.png`): editor syntax, result
tabs, table rows and controls render correctly. Native frame intervals,
input-to-present timing, missed frames, 60/120 Hz, mixed-DPI/monitor reconnect and
macOS tiling were not measured; CPU results make no claims about those behaviors.
No database execution/protocol path changed, so network exchange budgets remain
unchanged and database latency fixtures were not rerun for this pass.


### Final checks

806 library tests passed; 211 opt-in tests were ignored. Strict
`cargo clippy --all-targets --features qa -- -D warnings` passed. Locked
browser/WASM compilation passed with the existing target-specific warnings.
Eight UI-runner tests and the native CPU-counter calibration test passed.
Logs: `target/performance-goal-final-{tests,clippy,wasm}.log`.
The native profile precedes the final scan-loop change; its fixture does not
perform result searches. Final scan and rendering measurements use the final code.


## Reused result-search formatting buffer — 2026-11-12

Search now formats scalar values into one reusable String per scan. Text remains
borrowed and NULL uses a static string; blobs format only their byte count.
This removes a temporary allocation/free for every numeric/blob cell and avoids
allocating NULL strings. Cancellation checks, match limits, Unicode matching and
displayed-value semantics are unchanged. Scratch storage depends on scalar
formatting length, never text/blob payload size. There is no persistent cache.

Same-machine incremental comparison uses the exact candidate binary from the
preceding pass as its baseline, preserved before editing. Apple M4 Max, macOS
27.2.1 arm64, Rust 1.99.1, release profile, five alternating serial pairs, unchanged
fixtures: 20 warmups and 160 measured scans each. Numeric fixture: 500 rows ×
120 integers, verifying all 60,000 coordinates. All four search comparisons pass.

| Numeric scan metric | Before (ms) | After (ms) |
| --- | ---: | ---: |
| Median p50 | 1.2929 | 0.8621 |
| Median p95 | 1.3249 | 0.9015 |
| Median p99 | 1.4090 | 0.9079 |
| Median per-run maximum | 1.4642 | 0.9226 |
| Worst individual sample | 1.5178 | 0.9515 |

Numeric p95 improves 32.0%; text/16 MiB-cell scans and navigation remain within
the existing regression gate. These are completed background scan CPU times,
not input-to-display latency or whole-app RSS. Raw samples, binary hashes and
reproducible script: `target/search-buffer-performance`.

The full 38-workload comparison against PR base `06088d111e10b95d96696e69b4dc403dc0ee4009`
also passes, including undo and wide-workspace scenarios that had been noisy or
sensitive to compiler output earlier. Raw samples and provenance:
`target/search-buffer-full-suite`. It reuses the previously built baseline and
runs the unchanged workloads on both implementations. Earlier inconclusive/failing
reports remain retained; their status is not retrospectively changed.

Correctness coverage compares reused formatting with `db::display` for signed
integer extremes, zero, negative zero, subnormal/extreme/nonfinite floats, empty
and large blobs, NULL and Unicode text. It checks buffer reuse, small retained
capacity after large values, and actual match coordinates. No DB protocol, UI
layout, repaint or event-loop path changed; network/native display tests were not
rerun for this search-only change.

Validation: 807 library tests passed (211 opt-in ignored), strict all-target QA
Clippy passed, and locked WASM compilation passed with existing warnings.
Logs are in `target/search-buffer-performance/{all-tests,clippy,wasm}.log`.


## macOS animated zoom and repeated click pairs — 2026-11-12

The final native preview was confirmed by the user: the center grid grows smoothly
through title-bar zoom/restore, and repeated double-click cell editing works without
a cooldown. The renderer flushes the implicit Core Animation transaction only after
a successful swap at a changed framebuffer size. No additional repaint requests,
permanent polling, database operations or ordinary-frame flushes were introduced.
The click helper consumes same-target pairs using the configured double-click delay,
avoiding egui's rolling triple-click classification. Regression tests cover repeated
pairs on the same/different cells, adjacent unpaired clicks, and timeout behavior.

Command: `python3 scripts/ui-performance.py --base 06088d1 --output
target/zoom-click-final-performance`, run in the isolated `rustable-titlebar-zoom`
worktree. Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release profile, five
alternating serial pairs without competing builds. Unchanged default-scale fixtures:
grid 1200×800, 20 warmup/160 measured frames; workspace/sidebar 1440×900,
20 warmup/100 measured frames. All 19 comparisons pass. Raw samples, build logs,
environment and full comparisons remain in that worktree's report directory.

Representative median per-run timings below are milliseconds, ordered
p50/p95/p99/max (maximum is the median of run maxima).

| Scenario | Base | Candidate |
| --- | --- | --- |
| grid/vertical precise/layout | 0.235584/0.251459/0.297500/0.348708 | 0.243084/0.274834/0.310541/0.367292 |
| grid/vertical precise/tessellation | 0.041667/0.047583/0.052167/0.052708 | 0.042250/0.048875/0.052125/0.062667 |
| workspace/120/true | 0.407042/0.433375/0.448500/0.448500 | 0.407875/0.432750/0.458541/0.458541 |

These CPU workloads do not measure native presentation or the timing of click
activation. The native reproduction and click-sequence tests supply functional
evidence. Native frame intervals, missed frames, input-to-present latency, idle
redraw counts, 60/120 Hz comparisons, secondary windows, mixed-DPI movement,
monitor reconnect and snapping remain unmeasured. Full isolated library tests:
797 passed, 207 ignored; strict all-target QA Clippy and WASM browser check passed.


## v0.4.25 combined release validation — 2026-11-12

The combined performance, resize-presentation and click-pair source passed 808
library tests, strict all-target QA Clippy and the separate locked browser/WASM
check. Release-profile comparisons used the unchanged 38 workloads and thresholds
against `06088d1`, on the same M4 Max/macOS 27.2.1/Rust 1.99.1 machine.
The first five-pair run had 25 passes/13 inconclusive metrics; a second five-pair
run of the exact same binaries had 24 passes/14 inconclusive metrics. Neither
reported a repeatable regression. These are inconclusive comparisons, not blanket
passes. A process snapshot after the second run showed substantial WindowServer,
video-decoder and streaming-app activity; `pmset` reported no thermal warning.
Background contention is a plausible contributor, not a proven explanation for
every noisy metric. No user apps were stopped and no thresholds were changed.

Raw samples, hashes, environment and rerun script are retained under
`target/release-v0.4.25/{performance,performance-repeat}`. Earlier 38-case search/
performance and isolated 19-case resize/click comparisons passed as documented
above; they do not turn the combined noisy runs into passes. The user-confirmed
native resize behavior and unavailable native presentation/display checks remain
as stated in the preceding section. No database sequencing changed.

### PostgreSQL TLS connection form

Use `python3 scripts/ui-performance.py --base <commit> --postgres-connections`
for the PostgreSQL connection editor. This focused mode measures the same default
profile, host changes, wheel input and a 30-second idle gap at 1100×760 and 780×600
logical points on both revisions. It records 160 samples after 20 warmups per
case, in five alternating base/candidate pairs. The candidate adds the TLS mode
explanation and five-option selector; the baseline uses its original two-option
selector. The workload measures layout and tessellation, not native presentation.
The companion `postgres_tls_menu_frame_benchmark` opens the actual picker and
measures its expanded rows at both sizes, including an idle gap. Opening/selection
is also covered by an input-driven UI test and native screenshots; the benchmark
does not claim to measure all five selection paths.

2026-11-13 issue #8 validation against `ee5d224579d77456fdd942df00970216471f7327`:
Apple M4 Max, macOS 27.2.1 arm64, rustc 1.99.1, release profile, 1× headless
scale. Five serial alternating pairs, 20 warmups + 160 samples per size per run.
Median run statistics in milliseconds (base → candidate):

| Viewport | p50 | p95 | p99 | Maximum | p95 change |
| --- | --- | --- | --- | --- | --- |
| 1100×760 | .042667 → .043417 | .045417 → .046292 | .049958 → .050250 | .051750 → .050833 | +1.9% |
| 780×600 | .042666 → .043167 | .045667 → .046084 | .051000 → .048834 | .051959 → .051958 | +0.9% |

Both cases passed. Raw runs, environment and fixture are retained in
`target/issue-8-ui-performance/results.json`. Native dark/light screenshots were
inspected at wide/narrow sizes, and the picker click test selects Require and
checks its explanatory text. CPU numbers do not establish input-to-present
latency. Native 60/120 Hz timing, mixed DPI, monitor reconnect and multi-window
motion were not measured; event-loop/render scheduling was not changed.

Database execution exchanges are unchanged: one per ordinary editor statement,
one pipelined exchange for cached/sidebar initial load, refresh and revisit,
including the existing cold custom-type text path. Metadata fallbacks, transaction
status, bounded draining and cancellation-worker teardown are unchanged. The
existing connector is reused for cancellation. MySQL/MariaDB driver TLS and
execution paths are unchanged. On connection setup, enabled PostgreSQL modes
use the existing one SSLRequest exchange plus TLS/authentication; Disable skips
SSLRequest. Correctly importing TablePlus Prefer (0) now negotiates TLS instead
of incorrectly disabling it. That first-connection negotiation is necessary to
honor the source encryption policy and cannot be replaced by cached server
capabilities; it adds no established-session query exchanges.

At 30 ms simulated RTT on the disposable PostgreSQL 17 fixture, serial release
editor comparisons passed on both revisions: indexed-query p50/p95 43.5/46.4 →
39.2/46.0 ms; 6,000-row disk-backed results 49.5/55.7 → 47.2/53.8 ms. Browse debug
regression passed: refresh p50/p95 43.8/49.8 ms, revisit 44.1/49.5 ms, initial load
48.0/49.6 ms; idle cases also passed. An initial debug editor run failed the
large-result threshold marginally (spooled median 70.2 ms versus reference
45.2 ms plus the 25 ms allowance). Its serial debug rerun passed (71.4 versus
48.4 ms). This marginal result is retained as timing variability, not erased or
claimed to prove a pre-existing baseline failure. Thresholds were unchanged.
Logs are retained under `target/issue-8-*`.

#### Muted descriptions in the expanded TLS picker

The follow-up keeps each option and explanation in one selectable row, uses the
small font and semantic muted color, bounds text layout to the popup width, and
retains a contrasting selected state. Dark 1280×760 and light 780×760 native
captures were inspected; the picker input test and Clippy passed.

The same machine/toolchain/release workload above was rerun with the actual open
menu (20 warmups, 160 samples, five alternating pairs, 1× CPU scale). The base
has two one-line options; the candidate has five options with explanations.
Initial results are in `target/issue-8-ui-descriptions`; a serial repeat of the
same binaries without rebuilding is in `target/issue-8-ui-descriptions-repeat`.
The initial run classified the narrow menu as a regression and the other cases
as inconclusive. The repeat passed both closed-form cases; both menu cases were
inconclusive. No threshold was changed. Median run statistics (milliseconds):

| Scenario | p50 base → candidate | p95 | p99 | Maximum | Repeat status |
| --- | --- | --- | --- | --- | --- |
| postgres/connection-profile/1100x760 | 0.047000 → 0.050208 | 0.049542 → 0.050875 | 0.051959 → 0.055167 | 0.053834 → 0.057959 | pass |
| postgres/connection-profile/780x600 | 0.049583 → 0.051792 | 0.052417 → 0.052958 | 0.056875 → 0.056042 | 0.057958 → 0.056792 | pass |
| postgres/tls-menu/1100x760 | 0.052584 → 0.056208 | 0.053250 → 0.059500 | 0.057417 → 0.065625 | 0.058834 → 0.065958 | inconclusive |
| postgres/tls-menu/780x600 | 0.052833 → 0.058209 | 0.055750 → 0.061584 | 0.059708 → 0.067750 | 0.062958 → 0.077958 | inconclusive |

The expanded-menu p95 cost is consistently about 0.006 ms (roughly 10–12%)
in the repeat. This is an accepted, explicitly recorded cost of presenting the
five security policies and their differences before selection, not a performance
pass. The layout is bounded to five entries and egui caches shaped text. Keeping
only the selected-mode explanation or putting descriptions in hover tooltips
would reduce drawn text but would not provide the requested at-a-glance comparison.
The cost is limited to the open popup; the repeated closed-form comparison passed.
Native input-to-present latency and other display checks remain unmeasured.

### Empty rows-view double-click insertion — 2026-11-15

Double-clicking unused table-body space stages a row through the existing Add Row
path. Cell/header interactions, safe mode, loading and query-result guards remain
intact. Hit testing uses existing viewport/row geometry in constant time; there
are no added database operations or repaint timers. PostgreSQL, MySQL/MariaDB and
other driver sequencing is unchanged, so database latency tests were not rerun.

Comparison: `python3 scripts/ui-performance.py --base cad59dcd6ce9b8016795cc92a2d927d8e9851734 --output target/empty-row-ui-performance`.
Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release profile, five serial
alternating pairs; all 19 comparisons passed. Unchanged fixtures and default 1×
scale: grid 1200×800 (20 warmup/160 samples); workspace/sidebar 1440×900
(20 warmup/100 samples). Median per-run CPU milliseconds, p50/p95/p99/max:

| Workload | Base | Candidate |
| --- | --- | --- |
| Vertical precise grid layout | .23625/.25246/.29996/.33821 | .24350/.26942/.32579/.35642 |
| 120-column workspace with inspector | .40433/.42417/.45338/.45338 | .40683/.43921/.47267/.47267 |

The new `empty_rows_double_click_frame_benchmark` also passed five serial release
runs: 600×400, default 1× scale, 20 warmup/160 measured click pairs, repeated
insertion and a synthetic 30-second idle gap. Median p50/p95/p99/max was
.01054/.01250/.01350/.01367 ms for activation and .01558/.01813/.02075/.02188 ms
for the first editable-row frame. These are candidate-only layout+tessellation
costs; the base has no matching insertion gesture. Raw measurements are retained
in `target/empty-row-review/interaction-{0..4}.log`.

All eight insertion tests passed, including input-driven checks of empty/populated
tables, blank space to the right, cells, headers, safe mode, loading and query
results. Native dark 1280×760 and light 760×760 screenshots at 2× were inspected,
including the focused staged row. The disposable preview adapter, build log and
captures are retained under `target/empty-row-review/`; no preview changes remain
in production source. Native input-to-present timing, frame intervals, 60/120 Hz,
multiple windows and mixed-DPI behavior were not measured. Event-loop and renderer
scheduling are unchanged; CPU results do not establish presentation latency.

### Cell Undo and discard-on-close confirmation — 2026-11-15

Cell editors now keep typing undo/redo locally, then hand exhausted Undo to the
existing staged-change history. An untouched new row can be undone immediately.
Each editing session initializes its own typing history; refocusing after a
validation failure retains it. Undo availability is checked only for the shortcut,
using a vendored accessor that locks the undoer without cloning its history.
SQL and unrelated text fields retain their independent Undo behavior.

Window close, database-workspace close, quit and dirty table-tab close offer
Cancel / Discard. Table discard affects only that table. Session close rechecks
running work and transactions across the affected workspaces before discarding;
it does not commit, roll back, cancel or replay database operations. SQL drafts
remain recoverable. No driver/protocol sequencing changes or additional network
exchanges were introduced; database latency fixtures were not rerun.

`python3 scripts/ui-performance.py --base cad59dcd6ce9b8016795cc92a2d927d8e9851734 --change-history --output target/undo-close-ui-performance`
passed all 22 comparisons, including the preceding empty-space insertion change.
Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release profile, five alternating
serial pairs. The unchanged grid/workspace/sidebar fixtures and 1× scale are
listed above; history uses 20 warmups/160 samples with 16 KiB cell values.
Median per-run CPU milliseconds (p50/p95/p99/max):

| Workload | Base | Candidate |
| --- | --- | --- |
| Staged Undo | .02021/.03767/.03996/.04100 | .02025/.03842/.04058/.04333 |
| 120-column workspace with inspector | .39850/.40163/.41450/.41450 | .39854/.40254/.41292/.41292 |

New candidate-only interaction workloads also passed five serial release runs.
The Undo handoff measures a production inline editor and shortcut handler through
180 insert/type/undo sequences (20 warmups/160 measured handoffs), 600×400 at 1×,
including a synthetic idle gap. Modal rendering uses 760×600 at 1× with
20 warmups/160 frames and an idle gap, for enabled and blocked Discard states.
These include layout+tessellation; they are not comparisons with the former error
or measurements of native input-to-present latency.

| New workload | p50 / p95 / p99 / max ms |
| --- | --- |
| Typing-to-staged Undo handoff | .00221/.00238/.00275/.00279 |
| Discard confirmation | .00721/.00775/.00883/.00954 |
| Running-work confirmation | .00700/.00725/.00833/.00883 |

838 library tests passed (221 opt-in tests ignored). Coverage includes typing
undo/redo, history handoff, immediate new-row Undo, explicit Cancel/Discard button
input, Escape cancellation, no implicit Enter confirmation, scoped table discard,
and rechecking busy parked workspaces. Native dark 1280×760 and light 760×760
captures at 2× were inspected, including the disabled Discard state. Fixtures,
raw interaction samples, tests and captures are in `target/undo-close-review/`;
comparison logs and raw tails are in `target/undo-close-ui-performance/`.
Native multi-window close/quit interactions, frame intervals, input-to-present
latency, 60/120 Hz and mixed-DPI checks were not measured. The existing rendering
and repaint scheduling remain unchanged; these results make no display-latency
claim. The screenshot adapter was restored after building the disposable preview.

Strict all-target QA Clippy passed. The locked browser/WASM check also passed
(with target-specific warnings); logs are retained in the same review directory.

### Neutral background while editing a selected cell — 2026-11-16

The grid restores the active editor's complete cell rectangle to its ordinary
alternating-row color, including gutters and the calendar-button area. Other
selected cells stay blue. Pending insert fields use the same treatment while
editing; their pending fill returns afterward. This adds a rectangle for an
edited cell, with no extra layout, repaint timer, row scan or database operation.

`python3 scripts/ui-performance.py --base cad59dcd6ce9b8016795cc92a2d927d8e9851734 --cell-editor --output target/cell-contrast-ui-performance`
passed all 21 comparisons. The new flag injects the identical focused-editor
fixture into both revisions. Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1,
release profile, five alternating serial pairs, default 1× scale. The added
fixture uses two identical rows, two columns and a selected row with inline
editing at 800×500, 20 warmup/160 measured frames and a synthetic 30-second idle
gap. Existing grid/workspace/sidebar fixtures are unchanged. Median per-run
layout+tessellation milliseconds (p50/p95/p99/max):

| Editor theme | Base | Candidate |
| --- | --- | --- |
| Light | .01325/.01363/.01383/.01496 | .01308/.01358/.01375/.01379 |
| Dark | .01338/.01379/.01633/.01683 | .01350/.01379/.01575/.01671 |

839 library tests passed (222 ignored), as did strict all-target QA Clippy and
all eight performance-runner tests. The geometry test covers both row colors
and both themes, verifies paint order and full-cell height, and checks that
neighboring selection remains visible. Native 2× captures of selected text in
a real grid editor were inspected in dark 900×500 and light 760×500 layouts.
Screenshots, temporary preview adapter and check logs are retained under
`target/cell-contrast-review/`; raw timing samples and environment are under
`target/cell-contrast-ui-performance/`. The preview source was restored after
capture. CPU timings do not measure input-to-display latency; native frame
intervals, 60/120 Hz, multiple windows and mixed-DPI behavior were not measured.
Database/protocol paths and renderer/event-loop scheduling are unchanged.

### Cell Undo continuation and staged-cell reediting — 2026-11-16

Cell typing history now starts with a caret at character zero. The handoff checks
text changes independently of cursor-only undo points, then reopens the affected
visible cell as staged Undo/Redo traverses earlier changes. Fresh typing retains
ownership of Redo. Each reopened editor resets its cursor/scroll/IME state, and
staging requests one redraw even when another input took focus, retiring the old
editor's hit-test region. History inspection/navigation runs only on explicit
shortcuts; no network operations, periodic repaint timers or full-result rendering
were added.

`python3 scripts/ui-performance.py --base a427eef --cell-editor --change-history --output target/cell-undo-reedit-performance`
passed all 24 comparisons. Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1,
release profile, five alternating serial pairs, default 1× scale. Existing
workloads and fixtures are unchanged. Selected-editor workloads use 800×500,
20 warmup/160 measured frames, both themes and a synthetic idle gap. Median
per-run CPU milliseconds (p50/p95/p99/max):

| Workload | Base | Candidate |
| --- | --- | --- |
| Selected editor, light | .01342/.01383/.01579/.01675 | .01329/.01358/.01525/.01567 |
| Selected editor, dark | .01342/.01388/.01617/.01708 | .01354/.01488/.01642/.01704 |
| Staged Undo | .01908/.03612/.03804/.03812 | .01942/.03617/.03783/.03963 |

A new candidate-only populated-cell navigation workload passed five serial runs.
Each iteration stages edits in two populated rows, opens a cell, types and undoes
that typing, then measures two Undo/navigation frames including tessellation.
It asserts that staged changes are cleared and the earlier row's editor is open.
Viewport 800×500 at 1×, 20 warmups/160 samples, including a synthetic 30-second
idle gap. Median per-run p50/p95/p99/max: .03117/.03233/.03558/.03621 ms. This is
an absolute interaction measurement, not a comparison with the former behavior.

841 library tests passed (223 opt-in tests ignored), along with strict all-target
QA Clippy and locked browser compilation (target-specific warnings remain).
Regression tests use real grid pointer/key events to reopen and modify a staged
cell, traverse populated cells with Undo/Redo, check caret zero, preserve fresh
typing on Redo, and retain unrelated text input history. Native 2× screenshots
were inspected in dark 900×500 and light 760×500 layouts. Temporary capture source
was restored. Checks, interaction samples and captures are retained under
`target/cell-undo-reedit-review/`; comparison samples/environment are retained
under `target/cell-undo-reedit-performance/`.

These CPU results do not measure input-to-present latency. Native 60/120 Hz,
multiple windows, mixed DPI and monitor transitions were not measured. Database
execution and renderer/event-loop scheduling are unchanged.

### Untouched editors and navigation discard prompts — 2026-11-16

Refresh, table/query navigation and table-view changes distinguish an open editor
from a changed value. Untouched text/numeric/NULL drafts and unchanged inline
renames do not block navigation or close checks. Actual changes use the shared
Cancel/Discard modal; invalid drafts need not parse before they can be discarded.
Cancel retains edits, and Discard resumes the stored action. Table-scoped actions
preserve other tables' staged changes. Connection replacement still checks open
transactions, and confirmation rechecks running work before discarding.

The dirty check avoids formatting/cloning text, and scoped history scans run on
navigation requests. No new timer, background polling, database operation or
protocol sequencing was added: accepted actions dispatch their existing operation
once. Database latency fixtures were not rerun for these UI-only guards.

`python3 scripts/ui-performance.py --base a427eef --cell-editor --change-history --output target/navigation-discard-performance`
passed all 24 comparisons. This includes the preceding local cell Undo/reediting
fixes. Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release profile, five
alternating serial pairs, default 1× scale and unchanged shared fixtures. Cell
editors use 800×500 with 20 warmup/160 measured frames and a synthetic idle gap.
Median per-run CPU milliseconds (p50/p95/p99/max):

| Workload | Base | Candidate |
| --- | --- | --- |
| Selected editor, light | .01342/.01371/.01504/.01625 | .01350/.01379/.01492/.01633 |
| Selected editor, dark | .01350/.01508/.01658/.01679 | .01346/.01538/.01642/.01717 |
| 120-column workspace, inspector open | .40563/.40971/.42183/.42183 | .40212/.40554/.43767/.43767 |

The new navigation-discard modal workload passed five serial release runs at
760×600, 20 warmup/160 measured frames, with a synthetic 30-second idle gap.
Candidate-only layout+tessellation p50/p95/p99/max: .00817/.00867/.00979/.01063 ms.
It confirms that rendering leaves the draft and pending action intact and does
not dispatch database work. This is an absolute measurement, not a comparison
against the old error banner.

847 library tests passed (224 opt-in tests ignored). Strict all-target QA Clippy
and locked browser compilation passed (existing target-specific warnings remain).
Tests cover grid/inspector untouched editors, Cancel/Discard, invalid values,
staged changes, numeric equivalence, empty text versus NULL, connection switching,
busy-work rechecks and preservation of unrelated table edits. Native dark 900×500
and light 760×500 dialog screenshots at 2× were inspected. The temporary capture
adapter was restored. Logs/captures/interaction samples are retained under
`target/navigation-discard-review/`; comparison raw samples and environment are
under `target/navigation-discard-performance/`.

CPU timings do not establish input-to-present latency. Native 60/120 Hz,
multi-window, mixed-DPI and monitor-transition acceptance remain unmeasured.

Compact-dialog follow-up: reduced the content width from 360 to 244 logical
points, used rounded framing/buttons and shortened the warning/save hint. Removed
the redundant SQL-draft paragraph. Dark/light native captures were inspected in
`target/compact-discard-review/`; existing Cancel/Discard and Escape/Enter tests
passed. This static dialog styling does not change ordinary rendering/input paths;
the timings above precede this copy/layout adjustment and were not rerun.

### Blank-area deselection and table Select All — 2026-11-16

Blank table-body regions now have two bounded hit targets inside the scroll
container. The former outer background response could lose these clicks after
scrolling. A primary blank click finishes a valid edit, clears row/cell and retained
result selection, and gives keyboard focus to the grid. Invalid edits retain their
validation path. Double-click-to-insert remains available. The main table also
accepts Cmd/Ctrl+A when no widget owns focus; focused text fields, editors and
modal controls retain their shortcuts. Selection remains limited to loaded table
rows; disk-backed query results retain their existing logical Select All behavior.
No database or protocol operations changed, and no polling timer was added.

`python3 scripts/ui-performance.py --base deeed9b1498377412b169ccaae521fdc6dd976b8 --grid-selection --output target/grid-selection-performance`
compared five alternating serial pairs on Apple M4 Max, macOS 27.2.1 arm64,
Rust 1.99.1, release profile, default headless scale 1×. The identical new fixture
is copied into both revisions: 500 rows × 3 columns at 1200×800 logical points,
20 warmups/160 measured iterations, a cell click, Select All and a blank click,
including a synthetic 30-second idle jump. Existing scrolling/workspace/sidebar
fixtures are unchanged. All builds finished before serial measurement.

Twenty of 21 comparisons passed. Blank-click p95 increased **16.2%**, from
0.100875 to 0.117167 ms (+0.016292 ms), a retained correctness cost, not a blanket
performance pass. The baseline leaves all 500 rows selected; the candidate clears
them and paints the deselected state in that frame. Keeping the old background
response fails the scrolled-click regression test. Deferring clearing until after
painting would retain stale highlighting for a frame and move the work rather
than remove it. Hit testing adds at most two widgets, clearing runs only on a click,
and row/column virtualization is preserved. No thresholds were weakened.

Median per-run CPU milliseconds (p50/p95/p99), followed by the worst individual
sample across all runs:

| Workload | Base p50 / p95 / p99 / max | Candidate p50 / p95 / p99 / max |
| --- | --- | --- |
| Blank click | .097250 / .100875 / .105250 / .125833 | .113125 / .117167 / .123542 / .286666 |
| Select All | .088250 / .091875 / .098625 / .118375 | .087625 / .090959 / .093833 / .588625 |
| Vertical precise scrolling, layout | .230792 / .241708 / .290667 / .357958 | .233125 / .243167 / .292209 / .395208 |
| 120-column workspace, inspector open | .400125 / .411666 / .415833 / .442375 | .396875 / .401583 / .406541 / .425667 |

The largest selection samples occurred in one candidate run; the other four
Select All maxima were .090–.100 ms. The p95 pass does not establish rare-stall
behavior. All raw samples, environment and fixture source remain in the report.

848 library tests passed (225 opt-in tests ignored), strict all-target QA Clippy
passed, and all eight performance-runner tests passed. Locked WASM library
compilation passed with 83 target-build warnings. Regression coverage includes
blank space below/right of cells, main-table and query-grid focus, a focused text
field's Select All, offscreen disk-backed selection and logical Select All clearing,
and the existing double-click insertion guards. Native screenshots at 2× scale,
dark 900×500 and light 760×500, were inspected after synthetic input for both
selected and cleared states. The temporary capture adapter was restored; captures
and validation logs are in `target/grid-selection-review/`.

These CPU timings and synthetic native captures do not measure physical-key input
to presentation, sustained FPS, GPU/compositor work, 60/120 Hz, mixed-DPI or
multi-window/monitor transitions. Database latency fixtures were not rerun because
execution and protocol sequencing are unchanged.

### Pending-row colors, selection and reediting — 2026-11-16

Pending inserts use green in the grid and inspector; existing-value edits retain
orange. Active inline editors retain neutral backgrounds. Pending-cell selection
uses the shared outline, including clicks on cell padding. Draft IDs remain separate
from loaded-row bulk mutation identities. Double-click activation combines the cell
and label responses and uses the shared same-target/system-interval helper. Blur
requests one redraw to retire the old TextEdit hit target. Generated/binary/oversize
fields retain their editing guards. The footer identifies a pending new row instead
of counting it as a loaded row. No polling timer or database operation was added.

Baseline `5dcee13a51cfa676cda8d9d3861d9c8645eaafc0` is an unreferenced snapshot of
the exact working tree before this change, including the preceding blank-selection
fixes; HEAD and the index were not changed. Command:
`python3 scripts/ui-performance.py --base 5dcee13a51cfa676cda8d9d3861d9c8645eaafc0 --pending-rows --grid-selection --output target/insert-row-performance-final`.
Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release profile, default headless
scale 1×. Five alternating serial pairs, with no overlapping builds or benchmarks.
The identical pending-row fixture is copied to both revisions: 50 draft rows ×
3 columns, 1000×600 logical points, idle and active editing, 20 warmups/160 samples
and a synthetic 30-second idle jump. Existing SQL scrolling/workspace/sidebar and
shared grid-selection workloads are unchanged.

The first attempt (`target/insert-row-performance/`) stopped because the old
version could not complete the double-click reopening assertion. That action is
now measured separately on the candidate, retaining its correctness assertion;
it is not presented as a before/after speedup. Both revisions received the same
revised rendering fixture in the final comparison. Five candidate-only reopening
runs measured p50/p95/p99 .097541/.108541/.127084 ms, maximum .404125 ms.

**Overall performance remains inconclusive.** The first completed comparison had
14 passes and 9 inconclusive metrics. A fresh five-pair repeat of the exact built
binaries had 3 passes and 20 inconclusive metrics. Neither run established a
repeatable regression under the gate, but this is not a performance pass.
Substantial unrelated application, indexing and storage-analysis CPU load was
observed. The repeat retains process snapshots and binary paths, hashes and mtimes
in `target/insert-row-performance-repeat/`; its orchestrator is retained in
`target/insert-row-review/repeat-performance.py`. No thresholds were changed.
A quiet-machine comparison is still needed before asserting performance parity.

Repeat-run CPU milliseconds below are median per-run p50/p95/p99 and the worst
individual sample across all runs; these noisy measurements are descriptive only:

| Workload | Base p50 / p95 / p99 / max | Candidate p50 / p95 / p99 / max |
| --- | --- | --- |
| Pending rows, idle | .092083 / .103292 / .134083 / .187750 | .094375 / .114167 / .168583 / .247625 |
| Pending rows, editing | .093959 / .105291 / .118500 / .210667 | .094666 / .117959 / .129458 / .393459 |
| Vertical precise scrolling, layout | .244291 / .264584 / .341959 / .532042 | .245208 / .336667 / .384500 / .490166 |

850 library tests passed (227 opt-in tests ignored), strict all-target QA Clippy
passed, all eight performance-runner tests passed, and locked WASM library
compilation passed with 83 target-build warnings. Tests cover green versus orange,
selection outline geometry, label/padding activation, typing followed by blur and
reopening the same draft, and generated-field protection. Native 2× screenshots
were inspected in dark 1100×600 and light 900×600 layouts, with selected and active
pending cells and the inspector visible. Capture adapters were restored afterward;
logs, fixtures and images are in `target/insert-row-review/`.

Native physical-input-to-present latency, frame intervals, 60/120 Hz, multiple
windows and mixed-DPI/monitor transitions were not measured. No database driver,
transaction, network or protocol sequencing changed; latency fixtures were not rerun.

### Pending-row keyboard navigation and row-tail selection — 2026-11-16

Pending drafts now participate in the grid cursor and its vertical/horizontal
scroll targets, including crossing the loaded/pending boundary. Enter opens the
selected writable draft field; committing or cancelling returns keyboard ownership
to the grid. Consumed arrows cancel egui's queued spatial focus traversal, which
otherwise steals focus when a key arrives immediately after an editor closes.
Draft IDs remain outside loaded-row bulk mutation identities. The right-hand space
beside a row selects that row; only space below all rows clears selection.
Disk-backed results retain their asynchronous row-loading path for tail clicks.
No timers, database operations or protocol changes were introduced.

Baseline `889f26c02dbbc82667b3a2077f8a26986e607be8` captures the working tree
immediately before these changes, including the preceding green/double-click fixes.
HEAD and the index remain unchanged. Comparison command:
`python3 scripts/ui-performance.py --base 889f26c02dbbc82667b3a2077f8a26986e607be8 --pending-rows --grid-selection --output target/insert-navigation-performance`.
The shared right-side click metric is now named `grid/selection/row-tail-click`;
the exact same fixture is installed on both builds (500 rows, 3 columns,
1200×800, 20 warmups, 160 samples). Its intended outcome changes from clearing
selection to selecting the clicked row. Pending idle/editing comparisons retain
50 drafts, 3 columns, 1000×600, 20 warmups and 160 samples. Existing scrolling,
workspace and sidebar workloads remain unchanged. The candidate-only navigation
workload uses 50 drafts at 800×500, alternates Up/Down, verifies Enter opens the
correct draft and Escape closes it, and includes navigation after a synthetic
30-second idle jump. Its 160 measured samples follow 20 warmups; it is not a
before/after speedup because the baseline cannot complete this interaction.

853 library tests passed, with 228 opt-in tests ignored. Strict all-target QA
Clippy, eight performance-runner tests and locked WASM library compilation passed
(the latter with 83 existing warnings). An initial WASM command without `--lib`
attempted to compile the native-only executable and failed at `run_native`; the
correct library target passed. Correctness coverage includes empty/loaded tables,
multiple drafts, generated fields, Enter/typing/commit/Escape, immediately arriving
arrows after editor focus, offscreen rows/columns, row tails and below-row clearing.
Logs and temporary native capture adapters are retained under
`target/insert-navigation-review/`.

The five alternating release pairs on Apple M4 Max / macOS 27.2.1 arm64 /
Rust 1.99.1, headless scale 1×, produced **20 passes and 3 inconclusive metrics**.
All directly affected workloads passed; no regression was reported. Overall this
is not an unconditional performance pass: vertical mouse wheel layout and both
inspector-open workspace scenarios were noisy. Background storage analysis,
browser and streaming-application CPU activity was observed and retained in
`target/insert-navigation-review/process-load.txt`. No thresholds were changed,
and no builds or benchmark workloads overlapped measurement. Raw samples, complete
environment/fixtures and results remain in `target/insert-navigation-performance/`.

Median per-run CPU milliseconds (p50 / p95 / p99), then worst individual sample:

| Workload | Base p50 / p95 / p99 / max | Candidate p50 / p95 / p99 / max |
| --- | --- | --- |
| Pending rows, idle | .094166 / .106250 / .111125 / .152250 | .092417 / .097542 / .102000 / .157584 |
| Pending rows, editing | .096959 / .108708 / .112750 / .161750 | .096167 / .099583 / .108584 / .135666 |
| Row-tail click | .112750 / .126583 / .130584 / .156292 | .088917 / .091917 / .098084 / .212833 |
| Vertical precise scrolling, layout | .238958 / .258916 / .293458 / .430417 | .238750 / .251291 / .294542 / .408792 |

Five candidate-only keyboard runs measured .078458 / .081250 / .086208 ms,
maximum .097875 ms. These measure CPU layout/tessellation for the navigation
frame; Enter/Escape correctness is checked in the same workload but those frames
are not included in that timing. These results do not establish physical-input
latency, native idle process CPU, sustained FPS or GPU/compositor performance.
Native 60/120 Hz, mixed-DPI, monitor and multi-window transitions were not measured.
Database latency fixtures were not rerun because driver/protocol paths are unchanged.

Native 2× screenshots were inspected in dark 1100×600 and light 900×600 layouts:
loaded-row tail selection, pending-row tail selection, the arrow-moved pending-cell
outline and Enter-opened inline editing. The final capture adapter asserts a draft
is selected (and a draft editor is active in the editing case) after synthetic input.
The initial capture targeted the last loaded row; it established loaded-tail behavior
before the input coordinate was corrected for pending-row captures. The temporary
source adapter was restored; native screenshots are not physical-input latency tests.

### Pending labels and history selection — 2026-11-16

Pending-cell display labels explicitly disable text selection, including inspector
labels; inline editors retain normal text selection. Staged undo/redo sets the
exact loaded-cell range and both scroll targets. Draft-field history compares the
changed insert's before/after fields, then selects that field by stable draft ID.
Row deletion history selects the affected loaded row. No database path or repaint
timer changed.

To avoid another redundant baseline build, this iteration reuses the exact prior
candidate release executable, copied and SHA-256 recorded before any source edits.
Its corresponding snapshot is `96986397c35428aaaa536a08bd1b14faa4e0d527`.
`target/history-selection-review/compare.py` uses the build/measure/compare functions
from `scripts/ui-performance.py`, preserves five alternating pairs and the 10% gate,
and rebuilds only the candidate. Existing pending idle/editing, populated-cell
history navigation, typing-to-staged-undo, scrolling, workspace and sidebar fixtures
run unchanged on both binaries. Builds finish before serial measurements.
Baseline provenance, capture adapter and validation logs are retained in
`target/history-selection-review/`; raw CPU samples are in
`target/history-selection-performance/`. Hardware/toolchain/profile are unchanged
from the preceding comparison. Native dark/light captures verify the selector on
the draft name field after undo and redo; the temporary adapter was restored.

855 library tests pass (228 ignored), including text-drag/Copy without entering
edit mode, loaded-cell selection ranges and undo/redo targeting another draft's
changed field. Strict all-target QA Clippy passes. The initial new undo/redo test
omitted key release and therefore generated a held-key repeat; after correcting
the event sequence, the targeted test and complete suite passed. No WASM-specific
code changed; that target was not rebuilt in this iteration. Native idle process
CPU, input-to-present latency, refresh-rate and multi-monitor checks were not run.

The release comparison was **inconclusive for all 23 metrics** under the unchanged
noise gate. Substantial browser/storage-analysis CPU load was present. No parity
or improvement is claimed, and no repeat build was run just to obtain a pass.
Median per-run p50 / p95 / p99 and worst sample, in CPU milliseconds:

| Workload | Base | Candidate |
| --- | --- | --- |
| Pending idle | .113500 / .132125 / .171250 / .629833 | .124042 / .145917 / .226958 / .289084 |
| Pending editing | .114917 / .133458 / .168500 / .779667 | .125917 / .154958 / .187000 / .296917 |
| Typing-to-staged-undo | .002167 / .002375 / .002750 / .020667 | .002292 / .002917 / .003791 / .016917 |
| Populated-cell history navigation | .036083 / .042916 / .067500 / .277042 | .039791 / .048916 / .065709 / .159416 |

The descriptive p95 increases above 10% are not accepted regressions or passes:
run-to-run noise prevents attributing them to this change. A quiet-machine repeat
using the retained binaries is needed to establish performance parity. This run
saved the baseline rebuild; the single candidate release build took 3m07s.

### Editor indentation and text undo — 2026-11-17

Tab/Shift+Tab preserve selected logical lines and selection direction. Text undo
ignores cursor-only changes, preserves redo across navigation, and groups adjacent
typing/deletion with explicit boundaries for paste, cut, indentation, newline and
replacement. Navigation, focus loss and pauses break typing groups. IME composition
remains one step through commit. History retains its existing 100-checkpoint bound.
No database, event-loop, repaint scheduling or renderer path changed.

Compared the working tree against `1b4c0c419da87454f86760fb53004420f57720a0`
using `python3 scripts/ui-performance.py --base <commit> --query-editor
--output target/editor-undo-performance`. Apple M4 Max, macOS 27.2.1 arm64,
Rust 1.99.1, release profile, five alternating serial pairs, default headless 1×
scale. All **24 metrics passed** the unchanged noise and 10% regression gates.
Background macOS storage activity was observed and recorded; the paired samples
nonetheless met the gate. Raw samples, environment and build logs are retained in
`target/editor-undo-performance/`.

The identical query fixture was copied into the baseline. Existing query layout
cases retain 20 warmups/160 samples, 760 logical point height and the existing
result counts and widths. Added history workload: 200 SQL lines at 1200×800,
20 warmups/160 samples per run, type/undo/redo after a synthetic 30-second idle
interval; both revisions assert identical final text. Timings include CPU layout
and tessellation, with fixture reset excluded. Median per-run p50/p95/p99 and the
worst individual sample, milliseconds:

| Workload | Base p50 / p95 / p99 / max | Candidate p50 / p95 / p99 / max |
| --- | --- | --- |
| Typing/undo/redo | .211667 / .217875 / .221875 / .233667 | .213584 / .223958 / .228500 / .277292 |
| Query 0 results / 1280 | .020583 / .022125 / .024583 / .027125 | .020833 / .023750 / .026792 / .034833 |
| Query 4 results / 1280 | .052625 / .055083 / .057750 / .063083 | .052542 / .056375 / .059500 / .065708 |
| Query 128 results / 760 | .055167 / .061125 / .064417 / .069041 | .054584 / .060167 / .063417 / .071084 |
| Query 4 results / 500 | .052459 / .056833 / .060875 / .064791 | .052208 / .056416 / .060042 / .064833 |

The candidate-only block workload performs Tab then Shift+Tab over 40 Unicode SQL
lines and asserts exact restoration on every pair, including after synthetic idle.
20 warmups/160 measured pairs: CPU layout p50 .048208, p95 .054375, p99 .057791,
max .058083 ms. This is not a speedup comparison: the baseline deletes the block.
It uses the test context's default viewport and excludes tessellation.

863 release library tests passed, 229 opt-in tests skipped; the block workload also
passed separately. Strict all-target QA Clippy passed. Focused event tests cover
both selection directions, character limits, partial indentation, Unicode, immediate
undo/redo, ordinary key-plus-text events, navigation, replacement, deletion, pauses,
redo invalidation and IME composition. The performance runner's own tests passed.
Native screenshots at 2× were inspected for dark 1280×760 after Tab/Undo/Redo and
light 760×760 after Tab/Undo; the temporary adapter asserted exact text and was
restored. Captures and adapter sources remain in `target/editor-undo-review/`.
These checks do not establish exact AppKit grouping parity, physical-input latency,
60/120 Hz presentation, idle process CPU, mixed-DPI or multi-window behavior.
Database latency fixtures were not run because database/protocol code is unchanged.

### Sidebar export and table actions (2026-11-17)

Added Command/Shift selection, single and batch CSV/JSON export, definition/name
commands, and reviewed truncate/drop actions. The context menu has no Select all
command. Destructive actions always require review, respect safe mode and pending
edits, and invalidate affected cached table results. No CASCADE or foreign-key
bypass is added. SQLite truncate uses DELETE and retains sequence state. MySQL
review explicitly describes implicit commits, including an open transaction.

Baseline `313137447908abd65250e2de583b5fc6cd95132e` is an isolated snapshot of
HEAD plus the preceding editor fixes, so this comparison isolates sidebar work.
The prescribed runner output is in `target/table-export-performance/` (18 pass,
one noisy/inconclusive). A second five-pair comparison passed all 19 metrics in
`target/table-export-performance-final/`. After the final Query-view selection
guard, all three sidebar metrics passed again in
`target/table-export-sidebar-final/`, using the identical preserved baseline
binary and a rebuilt candidate. Thresholds and fixtures were unchanged.

Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release, headless 1×;
serial runs, five alternating pairs, 100 measured samples per sidebar case.
Viewport, warmups, raw samples and environment are retained in the artifacts and
benchmark source. Background system load was recorded in the review directory.
Median per-run p50/p95/p99 and worst individual sample, milliseconds:

| Catalog | Base p50 / p95 / p99 / max | Candidate p50 / p95 / p99 / max |
| --- | --- | --- |
| 20 | .022500 / .025209 / .026958 / .065750 | .024791 / .026041 / .027875 / .032791 |
| 200 | .033417 / .036042 / .038875 / .043375 | .035250 / .038583 / .043125 / .046083 |
| 2000 | .046959 / .050291 / .054417 / .077667 | .048833 / .052584 / .054958 / .058875 |

New candidate-only interaction workloads use 20 warmups and 160 measured frames,
including layout/tessellation and a synthetic 30-second idle interval. These are
coverage of new behavior, not baseline speedup claims:

| Workload | p50 / p95 / p99 / max (ms) |
| --- | --- |
| Export review, 20 tables | .099416 / .110042 / .116834 / .120167 |
| Export checkbox, 20 | .101209 / .111083 / .119583 / .123208 |
| Export review, 2000 | .097333 / .107334 / .110708 / .116833 |
| Export checkbox, 2000 | .348375 / .381625 / .400709 / .438917 |
| Destructive review, 20 | .018959 / .021667 / .026666 / .027542 |
| Destructive review, 2000 | .019042 / .021250 / .021334 / .021416 |
| Command-click, 20 | .024375 / .027958 / .032042 / .032709 |
| Command-click, 2000 | .045417 / .053000 / .059500 / .063125 |

Command-click first/after-idle CPU samples were .047333/.024750 ms (20) and
.049541/.042125 ms (2000). Tests assert actual selection changes without loading
a table, right-click preservation, review contents, and no hidden prior selection
from a SQL tab. Review lists are virtualized; filename planning happens only on
selection/format changes. Native dark 1120×720 and light 820×720 screenshots at
2× were inspected, with synthetic catalog data and actual pointer events;
`target/table-export-review/` contains single/bulk menus, export and destructive
review. Captures perform no database writes. No physical input-to-present,
60/120 Hz, mixed-DPI, multiple-window, or idle process CPU claim is made.

873 release tests passed, 234 opt-in tests skipped; all three new interaction
benchmarks passed separately. Strict all-target QA Clippy passed. WASM check
passed with 83 existing warnings. Disposable SQLite tests cover batch cleanup,
cancellation, exact output, confirmation and cache invalidation after truncate
and drop. Disposable MySQL/MariaDB batch and existing full-export tests passed;
PostgreSQL CSV/JSON and all five release latency tests passed.

The new worker repeats existing bounded export routines, with zero additional
per-table network exchanges. PostgreSQL healthy built-in-result export remains
8+B exchanges (begin 1, relation metadata 2, columns 2, prepare 1, bind 1,
B portal fetches including final empty fetch, commit 1), plus the existing
conditional Sync when queued cleanup leaves transaction status unknown. Cold and
warm exports prepare per table; custom values are exported as built-in text.
Queued Close/Sync cleanup and cancellation-worker teardown are unchanged.
MySQL/MariaDB remains 3 cold / 2 cached exchanges (combined metadata 1,
SELECT prepare+execute 2 cold / execute 1 cached), with existing permission/error
fallbacks unchanged. SQLite has no network. N-table batch repeats these paths N
times; no preflight or preview queries were introduced. Truncate/drop uses the
existing query/DDL refresh path, with PostgreSQL targets combined in one statement
and MySQL truncate using the same statements as equivalent manual SQL. Ordinary
editor and browse budgets are unchanged.

With 30 ms simulated RTT, PostgreSQL equivalent individual exports had a median
921.455 ms versus batch 908.280 ms, checking exact numeric/Unicode output and an
empty table. The first debug latency suite had one pre-existing large-result
spooling threshold failure (72.7 versus 45.5 ms reference). Investigation retained
the thresholds: the same release test passed on baseline (49.2 versus 42.2 ms)
and candidate (47.4 versus 43.7 ms); all five candidate release tests passed.
Raw debug and release logs, baseline executable provenance and comparison scripts
are retained under `target/table-export-review/`. Tests used disposable fixtures,
never a user database.

### Context-menu and confirmation styling follow-up (2026-11-17)

The sidebar was restoring the global widget style after egui had applied its
menu style. It now reapplies the same `menu_style` used by grid context menus,
retaining normal hover colors while removing boxed row backgrounds and excess
button padding. Destructive confirmation uses a responsive width, connection
subtitle, specific action title/button, aligned affected-table rows and the
shared cached SQL highlighter. Long previews explicitly disclose truncation;
execution, confirmation gates and driver paths are unchanged.

Native captures were inspected in `target/table-menu-style-review/`: single and
bulk menus, dark confirmation at 1120×720 and light confirmation at 820×720,
2× scale. Shared SQL highlighting is cached and operates on the existing bounded
statement previews, not the complete catalog or generated bulk SQL. No extra
repaint loop, network request or database protocol change is introduced.

The focused release comparison uses the preserved pre-styling release executable
(`target/table-export-review/style-base-tests`) and the same runner build/measure/
compare functions, unchanged workloads and thresholds, five alternating pairs.
Raw samples and source hashes are retained in `target/table-menu-style-performance/`
and `target/table-menu-style-review/`. Hardware, toolchain and measurement scope
are unchanged from the preceding sidebar comparison. This measures CPU layout
and tessellation, not physical input-to-present latency.

Median per-run p50/p95/p99 and worst sample, milliseconds:

| Workload | Before p50 / p95 / p99 / max | After p50 / p95 / p99 / max |
| --- | --- | --- |
| sidebar/20 | 0.023417 / 0.026250 / 0.030125 / 0.046000 | 0.024750 / 0.025750 / 0.027958 / 0.045750 |
| sidebar/200 | 0.034583 / 0.038458 / 0.041958 / 0.044166 | 0.035458 / 0.038333 / 0.040958 / 0.088459 |
| sidebar/2000 | 0.048209 / 0.052083 / 0.056375 / 0.062458 | 0.047917 / 0.052458 / 0.061500 / 0.071583 |
| sidebar/action-review/20 | 0.021042 / 0.023833 / 0.025042 / 0.026791 | 0.023916 / 0.026375 / 0.028333 / 0.031916 |
| sidebar/action-review/2000 | 0.021292 / 0.023750 / 0.024417 / 0.053542 | 0.024375 / 0.027250 / 0.027750 / 0.031083 |

All three sidebar p95 comparisons passed. The 20-table confirmation was
inconclusive (+10.7% median); the 2000-table confirmation showed a repeatable
+14.7% regression, from .023750 to .027250 ms (+.003500 ms). This is an accepted
cost of clearer connection/action context, a separated action footer and shared
syntax-highlighted SQL. Plain text would avoid some work but would not meet the
requested SQL preview design. The shared highlighter already caches syntax and
layout; the preview is bounded and table rows remain virtualized. No threshold
was relaxed. The cost is limited to an open confirmation dialog, not typing,
scrolling results or database execution. Worst samples are retained above;
there is no claim of improved native presentation latency.

Final release suite: 873 passed, 234 opt-in tests ignored. Strict all-target QA
Clippy and `git diff --check` passed. Database latency tests were not repeated
for this presentation-only follow-up; no execution/driver path changed.


### Selected-table schema export follow-up

The export dialog now offers Data, Schema, and Schema + data. Schema-only writes
SQL definitions; combined export writes separate SQL and CSV/JSON files. Bulk
exports use a new owned directory, removed on failure/cancellation. SQLite
includes attached indexes/triggers; PostgreSQL uses existing catalog definition
SQL; MySQL/MariaDB use SHOW CREATE. This is selected-object DDL, not a complete
backup: external dependencies, privileges and engine-specific omissions are
explicit in the dialog/SQL. Combined exports do not promise one snapshot spanning
DDL and all row files. Existing data-only export is unchanged.

Opening or editing the dialog makes zero database requests. PostgreSQL schema
export uses bounded parameterized text results and drains through ReadyForQuery:
one exchange per definition with no describe, custom-type lookup, or statement
close wait, on cold and warm healthy connections. The 16 MiB per-definition
retention limit fails explicitly, never silently truncates SQL. An unknown
transaction status retains the existing synchronization fallback before export;
active transactions are rejected. MySQL/MariaDB retain their single SHOW CREATE
exchange and existing cancellation handling; SQLite reads local sqlite_schema.
Schema + data adds this opt-in definition exchange per object to the unchanged
row-export path, necessary to obtain current DDL that is not present in row
results. No additional metadata preview or routine health probe was added.
Normal editor and browse paths are unchanged.

Native dark 1120×720 and light 820×720 captures at 2× were inspected in
`target/schema-export-review/`. The CPU workload is 1000×720 at headless 1×,
20 warmups/160 measured frames, catalogs of 20/2000, idle and checkbox editing,
including a synthetic 30-second idle. Both baseline and candidate receive eight
additional settling frames before locating the checkbox: the larger modal
otherwise moves after the original two-frame setup. No measured workload or
threshold is weakened. Baseline is `0eadbb8`, rebuilt with that same settling
change. Five alternating serial release pairs use the checked-in performance
runner's build/measure/compare functions. Hardware: Apple M4 Max, macOS 27.2.1
arm64, Rust 1.99.1. Raw samples, logs and executables are retained in
`target/schema-export-review/`. These CPU measurements do not measure native
input-to-display latency; 60/120 Hz, mixed-DPI, multiple-monitor/window and
monitor-disconnect checks were not performed for this modal-only change.

Median per-run p50/p95/p99 and worst observed sample, milliseconds:

| Workload | Before p50 / p95 / p99 / max | After p50 / p95 / p99 / max |
| --- | --- | --- |
| sidebar/export-review/20/false | 0.071292 / 0.075084 / 0.079208 / 0.082000 | 0.074166 / 0.078792 / 0.083000 / 0.090250 |
| sidebar/export-review/20/true | 0.085750 / 0.091375 / 0.093375 / 0.105334 | 0.089500 / 0.094417 / 0.098666 / 0.108167 |
| sidebar/export-review/2000/false | 0.093750 / 0.096458 / 0.100833 / 0.110708 | 0.097209 / 0.100166 / 0.103542 / 0.136917 |
| sidebar/export-review/2000/true | 0.360125 / 0.366625 / 0.381417 / 0.404583 | 0.359500 / 0.369791 / 0.383458 / 0.423000 |

All four p95 comparisons passed (0.9–4.9% median increases). Thresholds were unchanged.

The new schema-plus-data workload (candidate only, same fixture) measured:

| Workload | p50 / p95 / p99 / max (ms) |
| --- | --- |
| sidebar/schema-review/20/false | 0.080375 / 0.080875 / 0.081500 / 0.083292 |
| sidebar/schema-review/20/true | 0.106792 / 0.108917 / 0.109291 / 0.109292 |
| sidebar/schema-review/2000/false | 0.100458 / 0.104625 / 0.106625 / 0.107041 |
| sidebar/schema-review/2000/true | 0.746042 / 0.751333 / 0.759958 / 0.774042 |

Validation: 874 release tests passed, 235 opt-in tests ignored; strict all-target
QA Clippy and the separate locked browser WASM check passed (existing WASM
warnings remain). SQLite restoration validates constraints, a unique index and
trigger execution, empty restored data, CSV/JSON pairing, cancellation, active
transactions and failure cleanup. Disposable MySQL and MariaDB tests passed.
Four unchanged PostgreSQL WAN tests passed in release mode. The bulk/schema WAN
test passed after correcting its baseline to perform the same atomic disk writes
(debug build, same machine): at 30 ms simulated RTT, direct schema saves median
89.866 ms versus orchestrated export 89.534 ms for two objects. The initial
in-memory baseline incorrectly counted filesystem sync cost as a network wait;
its failed results are retained, not treated as a pass. No threshold was relaxed.
The initial preview-query implementation also exposed a real extra status/cleanup
wait; the final bounded single-exchange export path removes that dependency.
The final benchmark-only baseline correction does not alter production code or
the UI timings above. PostgreSQL restoration of exported table constraints was
also exercised. Native multi-monitor/input-to-present checks remain untested.


### SQL INSERT export follow-up

Sidebar export now offers SQL inserts for Data and Schema + data. Choosing
Schema + data defaults to SQL: one .sql file per selected table containing DDL,
streamed INSERT statements, then deferred SQLite/PostgreSQL triggers. CSV/JSON
remain available as separate data files. Single-table combined SQL uses Save File;
bulk export uses the existing owned directory and cleanup behavior. The combined
file is atomically published only after its streamed temporary row file completes;
cancellation/error preserves existing destinations. Empty tables retain their DDL.
Views are rejected for INSERT export; schema-only view export remains available.
This remains selected-table export, not a dependency-complete database backup.
Foreign-key/type/function dependencies and PostgreSQL sequence settings have the
same disclosed scope as schema-only export; restore referenced tables first.

The shared row sink emits one INSERT per saved row, omits generated columns,
and quotes identifiers with the owning driver. PostgreSQL uses server text
representations (including custom types, bytea, exact numeric, arrays, JSON,
NaN/infinity), explicit identity override, and restore-time identity sequence
advancement. SQLite handles binary/NUL text with hex literals. MySQL/MariaDB
encode backslash/NUL text independently of quoting mode, preserve zero auto IDs,
and capture/restore the source DDL SQL mode. Restored triggers run only after
saved rows are inserted. These paths retain bounded rows/buffers and run on the
existing database worker, never the UI thread. Combining DDL and rows does not
promise a transaction snapshot spanning schema extraction and data reads.

Protocol review: row exports retain the previously documented PostgreSQL 8+B
exchanges (plus existing conditional synchronization) and MySQL/MariaDB 3 cold /
2 prepared-cache exchanges. Extra generated/identity flags are read in the same
metadata response; PostgreSQL SQL results remain built-in text, with no custom
type lookup exchanges. PostgreSQL schema pre/post sections share one bounded
text query; MySQL SHOW CREATE and @@SESSION.sql_mode are two result sets in one
COM_QUERY, one exchange. No routine ping or preview query was introduced.
Healthy cold/warm schema + SQL adds one definition exchange per table to the
unchanged data path. Sequence advancement is emitted SQL for restoration, not
an additional source request. Prepare, portal paging, transaction completion,
queued statement cleanup and cancellation-worker teardown are unchanged.

At simulated 30 ms RTT, equivalent individual SQL exports of 130 rows plus an
empty table had median 911.895 ms versus bulk 913.825 ms. JSON comparison was
902.678 versus 953.737 ms; schema file comparison was 88.087 versus 88.282 ms.
All three existing thresholds passed without adjustment. The debug editor
large-result test failed (spooled p95 76.8 ms versus reference 43.9 ms); the
unchanged editor path is checked separately in release mode below. Original raw
results are retained, not relabeled as a passing suite.

UI measurements compare the immediately preceding schema-export executable
(`target/sql-export-review/base-tests`, preserved from the previous review)
against the candidate using the checked-in runner build/measure/compare functions.
Five alternating serial release pairs use identical 20/2000-table dialog
workloads, settled click targets, 20 warmups/160 samples, 1000×720 headless 1×,
and a synthetic 30-second idle. Hardware/OS/toolchain: Apple M4 Max, macOS 27.2.1
arm64, Rust 1.99.1. The additional SQL mode workload covers the new combined-file
interaction. These measure layout/tessellation CPU, not physical presentation
latency; native multi-monitor, mixed-DPI and 60/120 Hz checks were not performed.
Artifacts are retained under `target/sql-export-review/`.

Median per-run p50/p95/p99 and worst observed sample, milliseconds:

| Workload | Before p50 / p95 / p99 / max | After p50 / p95 / p99 / max |
| --- | --- | --- |
| sidebar/export-review/20/false | 0.075041 / 0.080500 / 0.085292 / 0.089875 | 0.076958 / 0.082250 / 0.085375 / 0.129250 |
| sidebar/export-review/20/true | 0.090541 / 0.095500 / 0.100750 / 0.123917 | 0.091167 / 0.096292 / 0.098750 / 0.118750 |
| sidebar/export-review/2000/false | 0.097291 / 0.102625 / 0.107875 / 0.114625 | 0.098000 / 0.101458 / 0.106500 / 0.134959 |
| sidebar/export-review/2000/true | 0.354584 / 0.363375 / 0.371959 / 0.400500 | 0.364833 / 0.376083 / 0.386084 / 0.397750 |

All four p95 comparisons passed (−1.1% to +3.5% median change), with unchanged thresholds.

Candidate-only combined SQL interaction workload:

| Workload | p50 / p95 / p99 / max (ms) |
| --- | --- |
| sidebar/schema-review/20/false | 0.076209 / 0.080209 / 0.088000 / 0.090458 |
| sidebar/schema-review/20/true | 0.092833 / 0.099792 / 0.104541 / 0.109250 |
| sidebar/schema-review/2000/false | 0.099208 / 0.103417 / 0.109625 / 0.111500 |
| sidebar/schema-review/2000/true | 0.509667 / 0.520291 / 0.532958 / 0.556333 |

Final release suite: 875 passed, 238 opt-in tests ignored. Strict all-target QA
Clippy and the separate locked browser WASM check passed (WASM warnings remain).
The PostgreSQL export suite and both MySQL/MariaDB export suites, including SQL
round-trip restoration and existing CSV/JSON/cancellation tests, passed. Both
MySQL/MariaDB bulk tests passed. SQLite coverage restores quoted identifiers,
Unicode/quotes/NUL text, binary, NULL, exact real values, generated columns and
post-data triggers, checks empty and 1200-row bulk exports, and verifies failure
cleanup/cancellation preserves existing files. PostgreSQL checks custom enum,
array, JSON, exact numeric, bytea, non-finite float, identity advancement and
trigger ordering. MySQL/MariaDB checks both quoting modes, unsigned BIGINT,
DECIMAL, generated columns, binary, NUL text and zero auto-increment IDs.

Native dark 1120×720 and light 820×720 screenshots at 2× were inspected in the
artifact directory. Buttons, filenames, mode selection and the complete footer
remain visible in both layouts. No permanent repaint loop was introduced.

All five final release PostgreSQL latency tests passed. The earlier debug-only
large-result failure did not reproduce: release spooled p95 was 49.0 ms versus
46.1 ms for the equivalent single-exchange reference. This does not recast the
debug result as a pass; both logs are retained. No performance thresholds were
changed and no editor execution code was altered for this follow-up.


### Export dialog split-layout follow-up

The supplied TablePlus reference now guides the export dialog: bounded Items
selection on the left, CSV/JSON/SQL tabs and format-specific controls on the
right, followed by a filename preview and Cancel/Export actions. SQL exposes
Data only, Schema only, and Schema + data; CSV/JSON can include a separate SQL
schema. CSV formatting is now configurable as described below; JSON encoding details
remain displayed alongside its schema checkbox. Destination naming still uses the native save
panel. Detailed schema scope is available on hover rather than occupying the
main dialog. Empty/disabled states and bulk selection remain intact.

The list keeps row virtualization. Its taller viewport intentionally exposes
more items, and the single-column list replaces the previous filename column.
The first output filename is cached when selection/format changes, avoiding a
catalog scan during each render. No database, export encoding, network exchange,
file publication or cancellation paths changed in this presentation follow-up;
the preceding database validation remains applicable. No perpetual repaint was
added. Native dark SQL at 1120×720 and light CSV at 820×720 (2×) were captured
and inspected in `target/export-layout-review/`.

The comparison uses the preserved SQL-export release executable from the preceding
review as baseline and the same runner build/measure/compare functions, with five
alternating serial pairs. Workloads and thresholds are unchanged: 20/2000 tables,
idle and checkbox editing, 20 warmups/160 measured frames, 1000×720 headless 1×,
including a synthetic 30-second idle. The SQL interaction workload is also run
on the candidate. Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release profile.
Raw samples and executables are retained in the artifact directory. These are CPU
layout/tessellation measurements, not input-to-present measurements. Multi-window,
mixed-DPI, monitor reconnect and 60/120 Hz presentation checks were not performed.


### Combined SQL file and configurable CSV follow-up

SQL exports now use a single chosen .sql destination for the entire selection,
with data-only, schema-only and combined modes. All pre-data DDL precedes all
INSERTs; PostgreSQL foreign keys and PostgreSQL/SQLite triggers follow the data.
SQLite uses deferred foreign-key checks inside the generated transaction;
PostgreSQL validates deferred constraint creation after all selected rows exist.
MySQL/MariaDB generated scripts temporarily disable foreign-key checks to allow
child-before-parent DDL, then restore the importing session's prior check flag
and SQL mode. These statements are emitted into the file, not executed against
the source database. External dependencies and permissions remain out of scope.
CSV/JSON plus schema now writes one shared schema.sql beside the individual data
files. Every bundle is staged and published atomically; failures/cancellation
remove owned temporary data and preserve existing destinations.

CSV controls match the reference categories: NULL to empty (off emits unquoted
NULL), CR/LF/CRLF field-break normalization to spaces, header inclusion,
comma/semicolon/tab/pipe delimiter, quote-if-needed/always quoting, LF/CRLF/CR
record endings and point/comma decimal separator. Empty strings are quoted;
literal text NULL is quoted when using the NULL marker. Decimal conversion is
restricted to numeric values, including exact PostgreSQL NUMERIC and MySQL
DECIMAL text; it never rewrites dates or arbitrary strings. Quoting accounts for
the selected delimiter and decimal separator. Field encoding uses fixed buffers,
checks cancellation in both the quoting scan and write pass, and keeps all row
and protocol bounds from existing exports. Legacy CSV menu exports retain their
previous encoder/defaults. Sidebar settings are passed explicitly to the worker.

No source exchanges were added. Generated/identity/base-type metadata already
arrives in existing responses. PostgreSQL column formatting uses built-in text
for configurable CSV numeric values, without custom-type lookups. DDL/FK/post-
trigger sections share the existing single schema query. MySQL SHOW CREATE and
SQL mode remain one COM_QUERY exchange. Source definitions and row reads retain
the previous per-table order while file sections are spooled locally, avoiding
an extra synchronization wait between exports. Healthy cold/warm counts remain
one schema exchange plus the prior PostgreSQL 8+B row exchanges (and conditional
cleanup synchronization) or MySQL 3 cold/2 cached row exchanges. Cancellation,
transaction state, preparation, portal completion and cleanup paths are retained.

At simulated 30 ms RTT, debug comparisons passed unchanged thresholds: separate
SQL files 981.977 ms versus one file 979.311 ms; individual configurable CSV
916.983 ms versus bulk 902.260 ms; schema reference 95.919 ms versus file
95.248 ms. The unchanged large-result editor debug benchmark again failed
(79.7 ms spooled p95 versus 51.1 ms reference); final release checks are recorded
below. Raw failures are retained rather than counted as passes.

The final UI comparison uses the pre-layout SQL-export release executable and
identical existing workloads. It covers both the requested layout and new CSV
controls. The candidate also runs an actual CSV-header checkbox interaction
workload with 20 and 2000 selected tables, plus the SQL-mode workload. Measurement
settings remain those listed above; CSV settings changes do not regenerate all
filenames. Raw results, screenshots and logs are in target/export-config-review/.
Native dark CSV and narrow light SQL captures were inspected; every control and
the single SQL filename remain visible. Strict QA Clippy, browser compilation
and the format-tab/checkbox/filename interaction check passed. Debug full suite:
879 passed, 239 opt-in tests ignored. Restoration covers reverse dependency order,
cyclic PostgreSQL foreign keys, empty tables, SQL-only/schema-only modes,
cancellation and existing-destination preservation. Driver CSV checks preserve
high-precision decimals with a comma separator on PostgreSQL, MySQL and MariaDB.

Future spreadsheet formats were investigated but not implemented: a streaming
XLSX writer is a practical first step. rust_xlsxwriter's constant-memory mode
flushes rows to temporary files, fitting the existing worker/streaming design
(https://docs.rs/rust_xlsxwriter/latest/rust_xlsxwriter/performance/index.html).
Numbers imports XLSX and delimited text, so XLSX provides a supported Numbers
workflow without a separate native .numbers serializer
(https://support.apple.com/en-mk/guide/numbers/tan9f3c54bdc/mac).
Direct Google Sheets export is a separate authenticated, batched network workflow
with quota, retry, cancellation and explicit destination handling, not simply
another file extension (https://developers.google.com/workspace/sheets/api/guides/batch
and https://developers.google.com/workspace/sheets/api/limits). Future XLSX work
must preserve long IDs/precise decimals as text where necessary, encode strings
as values rather than formulas, and define sheet/row/column overflow behavior.

Final five-pair UI comparison, median per-run p50/p95/p99 and worst sample (ms):

| Workload | Before p50 / p95 / p99 / max | After p50 / p95 / p99 / max |
| --- | --- | --- |
| sidebar/export-review/20/false | 0.069041 / 0.077792 / 0.080792 / 0.101375 | 0.078084 / 0.085459 / 0.087875 / 0.093000 |
| sidebar/export-review/20/true | 0.087250 / 0.092917 / 0.095833 / 0.106292 | 0.088292 / 0.093500 / 0.097334 / 0.103500 |
| sidebar/export-review/2000/false | 0.095875 / 0.100083 / 0.103833 / 0.118542 | 0.102416 / 0.108125 / 0.110667 / 0.120542 |
| sidebar/export-review/2000/true | 0.342333 / 0.358667 / 0.372791 / 0.404750 | 0.344208 / 0.360209 / 0.361833 / 0.380292 |

The first five pairs had three passes and one inconclusive small-catalog idle
comparison (+11.8%, including a noisy first pair). A fresh serial comparison
without builds or database workloads passed all four cases: +9.9%, +0.6%, +8.0%
and +0.4% median p95, respectively. Small-catalog idle is close to the 10%
threshold; this is not a claim of zero CPU cost. Additional CSV controls and the
taller list add visible work, while selection editing remains near baseline.
No threshold or measured fixture was weakened; both sets of raw results remain.

CSV-header checkbox workload (candidate only):

| Case | p50 / p95 / p99 / max (ms) |
| --- | --- |
| sidebar/csv-options-review/20/false | 0.082542 / 0.094500 / 0.101458 / 0.102042 |
| sidebar/csv-options-review/20/true | 0.085542 / 0.091708 / 0.098833 / 0.104083 |
| sidebar/csv-options-review/2000/false | 0.104917 / 0.105666 / 0.108500 / 0.108625 |
| sidebar/csv-options-review/2000/true | 0.107875 / 0.108500 / 0.111041 / 0.114375 |

SQL-mode workload (candidate only):

| Case | p50 / p95 / p99 / max (ms) |
| --- | --- |
| sidebar/schema-review/20/false | 0.076500 / 0.081083 / 0.089500 / 0.091625 |
| sidebar/schema-review/20/true | 0.084375 / 0.087500 / 0.087792 / 0.090250 |
| sidebar/schema-review/2000/false | 0.098958 / 0.102250 / 0.106375 / 0.106708 |
| sidebar/schema-review/2000/true | 0.506875 / 0.516916 / 0.522166 / 0.522625 |

Final release verification: 879 tests passed, 239 opt-in tests ignored. PostgreSQL
and MySQL/MariaDB export suites and both MySQL/MariaDB bulk suites passed. All
five release PostgreSQL latency tests passed, including configurable CSV and
single-file SQL. Release single-file SQL median was 956.355 ms versus 971.899 ms
for separate files at simulated 30 ms RTT. The unchanged editor large-result
release check passed (53.1 ms spooled p95 versus 47.1 ms reference), while its
debug failure remains recorded above. Native QA Clippy, browser compilation,
format selection and effective CSV option forwarding checks passed. Disposable
fixtures were removed. Spreadsheet formats remain researched, not implemented.

### Query/result sharing (2026-11-17)

Compared the current working tree with `0eadbb8e531e979aa3dc6e574861b53acc6ba4f0` using
`python3 scripts/ui-performance.py --base 0eadbb8e531e979aa3dc6e574861b53acc6ba4f0 --query-editor --output target/share-results-performance`.
Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release profile; five alternating
pairs, identical fixtures and default headless scale (1×). All 23 comparisons
passed the existing 10% p95 gate. Builds and timings ran serially.

The affected query-result fixtures retain 20 warmup / 160 measured frames per run.
Values below are median per-run CPU milliseconds (base → candidate), not
input-to-present timing. Full grid/sidebar/workspace results and raw samples are
retained in `target/share-results-performance/`.

| Fixture | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| query/editor-results/0/1280 | 0.02079 → 0.02121 | 0.02325 → 0.02263 | 0.02479 → 0.02554 | 0.02488 → 0.02592 |
| query/editor-results/4/1280 | 0.05262 → 0.05371 | 0.05600 → 0.05679 | 0.05913 → 0.05950 | 0.05996 → 0.06042 |
| query/editor-results/128/760 | 0.05513 → 0.05621 | 0.05987 → 0.06025 | 0.06246 → 0.06350 | 0.06338 → 0.06608 |
| query/editor-results/4/500 | 0.05321 → 0.05412 | 0.05667 → 0.05779 | 0.05850 → 0.06137 | 0.06063 → 0.06379 |

The new share dialog has a separate production-rendering workload
(`share_dialog_frame_benchmark`): 20 warmups and 200 measured frames at
500×720 and 1120×720, with a simulated 30-second idle gap. These absolute costs
have no baseline equivalent and are not counted as comparative passes.

| Dialog width | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| share/dialog/500 | 0.02267 | 0.02300 | 0.02333 | 0.02529 |
| share/dialog/1120 | 0.02221 | 0.02254 | 0.02521 | 0.02592 |

Native dark/wide and light/narrow screenshots are inspected under
`target/share-design-review/`; the context menu is also inspected natively but
is not part of the comparative closed-menu timings. Tests separately cover shortcut ownership, early
copy while preparation is pending, stale-preview rejection, persistence, complete
stored values, bounded output, bindings and result/statement provenance.
The new dialog benchmark measures cached rendering, not background formatting,
clipboard service latency or opening a very large selection. Native 60/120 Hz
input-to-present timing, missed frames, multiwindow mixed-DPI, monitor reconnect
and macOS snapping were not measured.

### SQL Enter indentation and parenthesis pairing (2026-11-17)

Compared with `0eadbb8e531e979aa3dc6e574861b53acc6ba4f0` using
`python3 scripts/ui-performance.py --base 0eadbb8e531e979aa3dc6e574861b53acc6ba4f0 --query-editor --output target/editor-assist-performance`.
Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release builds, five alternating
pairs with identical fixtures at default headless scale (1×). All 23 comparisons
passed the unchanged 10% p95 gate. Builds and benchmark workloads ran serially.

Query result fixtures use 20 warmups / 160 measured frames. Below are median
per-run CPU milliseconds (base → candidate).

| Fixture | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| query/editor-results/0/1280 | 0.02087 → 0.02096 | 0.02150 → 0.02171 | 0.02367 → 0.02538 | 0.02475 → 0.02592 |
| query/editor-results/4/1280 | 0.05262 → 0.05342 | 0.05558 → 0.05608 | 0.05583 → 0.05900 | 0.05829 → 0.06100 |
| query/editor-results/128/760 | 0.05492 → 0.05550 | 0.05983 → 0.05925 | 0.06300 → 0.06288 | 0.06383 → 0.06400 |
| query/editor-results/4/500 | 0.05225 → 0.05338 | 0.05508 → 0.05613 | 0.05871 → 0.05883 | 0.06171 → 0.06171 |
| query/editor-history | 0.21633 → 0.21633 | 0.22217 → 0.22092 | 0.22679 → 0.22725 | 0.22921 → 0.22996 |

The new `editor_assist_input_benchmark` exercises the production TextEdit event
handler: type `(`, Enter, undo the newline, undo the pair, and assert exact text
restoration. It measures four input/layout passes and tessellation of the two
insertion passes, with 20 warmup / 100 measured cycles. Fixtures repeat a two-line
SQL block 10 or 1,000 times (220 / 22,000 ASCII characters). These are absolute
costs for new behavior, not a comparison against the baseline that lacks it.

| Two-line blocks | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| 10 | 0.04975 | 0.05829 | 0.06100 | 0.06100 |
| 1000 | 1.15246 | 1.35054 | 1.43229 | 1.43229 |

Raw comparisons are in `target/editor-assist-performance/`; input samples, test
logs and native captures are in `target/editor-assist-review/`. Focused event tests
cover tabs/spaces, first Enter after a simulated 30-second idle gap, Unicode
selection wrapping, closing-character overtyping, empty-pair deletion, literal
typing groups, undo/redo, paste, IME, limits and dialect-specific lexical guards.
Native captures inject `(`, Enter and `SELECT 1` into the actual query editor and
assert the resulting text, including the literal tabs and aligned closer; dark
1280-wide and light 760-wide views were inspected.

This measures CPU layout/input handling, not end-to-end key-to-present latency,
native 60/120 Hz frame intervals, mixed-DPI, monitor changes or snapping. The new
input benchmark uses a plain code TextEdit; complete production workspace typing
latency and worst-case multi-megabyte scripts were not measured. No database
execution/protocol paths changed, so network latency suites were not rerun.

### Query toolbar divider spacing (2026-11-17)

Added a 4-point bottom inset to the query editor panel. Native captures at 1280 and 500 logical pixels (2× scale), dark/light, confirm spacing above the results divider; multi-result strips were also inspected. Artifacts: `target/query-toolbar-spacing/`.

Ran `python3 scripts/ui-performance.py --base 0eadbb8e531e979aa3dc6e574861b53acc6ba4f0 --query-editor --output target/query-toolbar-spacing/performance` on Apple M4 Max, macOS 27.2.1, rustc 1.99.1, release profile, five alternating serial baseline/candidate runs. Query layout fixtures use 20 warmups and 160 measured frames per run; unchanged fixtures and viewport/scale metadata are retained in the report. This compares the complete pending changes against the release base.

Median run statistics in ms (base → candidate):

| Query workload | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| query/editor-history | 0.2256 → 0.2246 | 0.2420 → 0.2352 | 0.2809 → 0.2424 | 0.3001 → 0.2474 |
| query/editor-results/0/1280 | 0.0213 → 0.0215 | 0.0240 → 0.0238 | 0.0249 → 0.0263 | 0.0249 → 0.0290 |
| query/editor-results/128/760 | 0.0569 → 0.0572 | 0.0633 → 0.0646 | 0.0693 → 0.0747 | 0.0711 → 0.0899 |
| query/editor-results/4/1280 | 0.0543 → 0.0549 | 0.0638 → 0.0590 | 0.0661 → 0.0632 | 0.0675 → 0.0636 |
| query/editor-results/4/500 | 0.0540 → 0.0549 | 0.0621 → 0.0610 | 0.0736 → 0.0628 | 0.0962 → 0.0634 |

The overall comparison is **inconclusive**, not a pass: seven noisy scenarios, including the 500-pixel query layout, failed the consistency criterion. Query layout median p95 changes ranged from −7.5% to +2.2%; the narrow layout was −1.7%. Grid precise tessellation (+13.2%) and the 20-item sidebar (+10.9%) were also inconclusive; no repeatable regression was established. Raw paired runs, p50/p95/p99/max and samples are retained in `performance/results.json`. No thresholds were relaxed. These are CPU measurements, not native input-to-present or FPS measurements; mixed-DPI and multi-monitor checks were not performed.

## Aurora connection activity (#12)

The ordinary busy connection pill now uses cyan, blue and violet shaded ribbons
instead of scrolling square blocks. AI work retains the separate green Matrix
rain and takeover controls. This is an indeterminate activity animation, never a
query completion estimate. Connection identity and elapsed time keep their prior
layout and hover details; the normal connection color returns when work finishes.
The busy surface uses theme-specific contrast. No input locking or cancellation
behavior changes accompany this visual update.

The mesh is bounded to three ribbons, 96 segments each (873 vertices maximum),
with no textures, file I/O, network calls or catalog/result scans. Geometry stays
inside the pill, including its rounded ends. Animation uses the existing pending
operation redraw cadence; no new timers or idle polling were added. Database
protocol/round-trip paths are unchanged, so DB latency tests were not rerun.

Native screenshots at 760×760 and 1280×760, dark and light, were inspected from
`target/aurora-review/`. QA uses a synthetic pending query with no DB execution.
60/120 Hz input-to-present timing, mixed-DPI displays, moving/snapping and monitor
reconnection were not measured. These screenshots validate layout, not FPS.

The repeatable performance command is:

```sh
python3 scripts/ui-performance.py --base 1c1688f --connection-activity --runs 7 --output target/aurora-performance
```

The runner copies the same new toolbar workload into the base revision. It
measures the actual production toolbar, idle and busy, both themes and viewport
widths, with 20 warmups and 160 measured frames, including first-use and a
simulated 30-second idle gap. Raw CPU layout/tessellation p50/p95/p99/max and frame
samples are retained with environment metadata in the output directory.

Measured on Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release profile,
default headless scale (native captures at 2×). Builds and benchmarks ran
serially. After an edge-case geometry adjustment, the candidate was rebuilt;
measurement resumed using the runner's unchanged helpers and the retained
baseline binary. The first seven-pair batch passed every busy case but had two
inconclusive idle light-theme cases. A second seven-pair batch with the same
binaries passed all eight cases, with the unchanged 10% threshold. Both batches
are retained; the following table reports the second batch's medians of per-run
CPU timings, in milliseconds (p50 / p95 / p99 / maximum).

| Width / theme / state | Base | Aurora | p95 change |
| --- | --- | --- | ---: |
| 1280 / light / idle | 0.015500 / 0.015958 / 0.018417 / 0.019750 | 0.015459 / 0.015916 / 0.018208 / 0.019542 | -0.3% |
| 1280 / light / busy | 0.023916 / 0.027416 / 0.030209 / 0.030875 | 0.020417 / 0.022958 / 0.025208 / 0.025792 | -16.3% |
| 1280 / dark / idle | 0.015333 / 0.016042 / 0.019083 / 0.019750 | 0.015375 / 0.016333 / 0.018291 / 0.019542 | +1.8% |
| 1280 / dark / busy | 0.023958 / 0.027875 / 0.031250 / 0.034833 | 0.020292 / 0.022583 / 0.025708 / 0.026042 | -19.0% |
| 760 / light / idle | 0.015292 / 0.015833 / 0.018166 / 0.019334 | 0.015333 / 0.016625 / 0.018791 / 0.019666 | +5.0% |
| 760 / light / busy | 0.019000 / 0.021125 / 0.022042 / 0.023125 | 0.017333 / 0.019667 / 0.022375 / 0.023292 | -6.9% |
| 760 / dark / idle | 0.013917 / 0.015708 / 0.017500 / 0.017917 | 0.014917 / 0.015542 / 0.017708 / 0.019000 | -1.1% |
| 760 / dark / busy | 0.019000 / 0.021541 / 0.023750 / 0.024084 | 0.017250 / 0.020000 / 0.022209 / 0.022916 | -7.2% |

Validation: 921 library tests passed in both debug and release (248 ignored),
and strict all-target QA Clippy passed. Coverage includes bounded geometry,
rounded-cap containment, motion, and restoration of the idle bar without ongoing
redraws. First-use and after-idle measurements are in the raw logs. These CPU
measurements are not a claim about native presentation latency or sustained FPS.

### Saved connection deletion confirmation (2026-11-18)

The connection context menu now opens a modal before removing a saved profile or
queuing credential deletion. Cancel/Escape preserve the saved profile and draft;
the dialog uses the profile ID captured when removal was requested. No database
execution, driver or network sequencing changed. The closed-dialog path checks
one optional ID; there are no new timers or redraw loops.

Native dark/wide and light/compact screenshots were inspected under
`target/delete-connection-review/`. The preview uses the existing Sentinel form;
its background debug widget-ID warnings remain outside this change. Native
input-to-present latency, multi-monitor and mixed-DPI checks were not measured.

Attempted the required comparison with
`python3 scripts/ui-performance.py --base b70bf2c49456aff17591ed522e42cb4c5878c835 --postgres-connections --output target/delete-connection-review/performance`.
The baseline library-test build failed before timings, so this is **unverified**,
not a performance pass. The runner retained environment/build logs but discarded
Cargo's JSON diagnostics; the two underlying compile errors were not diagnosed.
No thresholds were changed. Environment: Apple M4 Max, macOS 27.2.1 arm64,
Rust 1.99.1, release profile.

The new `connection_delete_dialog_frame_benchmark` measures the production modal
with a long connection name at 500×760 and 1100×760, default headless scale, 20
warmups and 160 measured frames including a simulated 30-second idle gap. This
is an absolute CPU layout/tessellation workload for new behavior, not a baseline
comparison or input-to-display measurement.

The release connection suite passed 43 tests (7 manual benchmarks ignored).
The new dialog benchmark also passed, run directly from the same release test
executable after builds stopped. At 500 px, p50/p95/p99/max were
0.007208/0.007334/0.007458/0.007458 ms; at 1100 px they were
0.008000/0.008125/0.008208/0.008250 ms. Raw samples are retained in
`target/delete-connection-review/dialog-benchmark.log`.

### Transaction status in the connection capsule (2026-11-18)

The existing connection-details capsule now turns amber for an open transaction
and red for a failed transaction. Its two lines prioritize transaction status,
then connection identity or recovery guidance. Timing remains on wide capsules;
narrow capsules use abbreviated labels and full hover guidance. The toolbar stays
44 points high; no extra banner or row is added. Compact navigation includes a
small status capsule in the same row. AI takeover retains its Stop control and
uses transaction status as its heading with an amber/red outline.

This replaces the initially reviewed separate transaction band. Its screenshots
and measurements under `target/transaction-review/` are historical and do not
represent the final design. Current captures are under
`target/transaction-capsule-review/`.

State comes from the existing worker atomic, published after command completion.
PostgreSQL derives it from ReadyForQuery, MySQL/MariaDB from server status,
and SQLite from autocommit. No driver, status-check, SQL or network sequencing
changed; there are zero added exchanges on cold and warm paths. Database latency
suites were not rerun. During a transaction, the steady amber/red capsule takes
priority over the ordinary query ribbons; running-query elapsed time and existing
cancellation controls remain available. No new timers or redraw loops were added.

Tests exercise real disposable SQLite transactions across queries, errors, tab
changes, COMMIT/ROLLBACK and SAVEPOINT/RELEASE, plus failed state, busy work, AI
takeover, connection loss, idle settling and unchanged toolbar height. Native
screenshots cover dark/open at 1280, light/failed at 760 and light/open at 500
logical pixels, 2× scale. These QA captures inject a presentation state; they do
not claim to reproduce a PostgreSQL failure. Native input-to-present, 60/120 Hz,
mixed-DPI and monitor reconnect checks were not measured.

The standard `scripts/ui-performance.py` comparison is rerun via
`target/transaction-capsule-review/run-performance.py --base b70bf2c49456aff17591ed522e42cb4c5878c835 --connection-activity --output target/transaction-capsule-review/performance`.
The wrapper reuses the previously built baseline after checking its commit and
identical fixture, records its SHA-256/provenance, and rebuilds the candidate with
the standard runner. Five alternating pairs run serially, without competing
builds/benchmarks. Fixtures retain 20 warmups and 160 samples, with first-use and
after-idle samples recorded separately. Both versions open the same disposable
SQLite transaction before timing. Workloads cover 500/760/1280 widths, light/dark
and idle/busy states at default headless scale. This measures CPU layout and
tessellation, not FPS or native presentation latency.

Measured on Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release. The four
transaction presentation tests, existing AI overlay/Stop/Escape test and existing
connection-activity idle-settling test all passed in the final release binary.

The first five-pair batch had one threshold regression (compact/light/idle,
+0.0015 ms) and seven inconclusive cases. A second five-pair run with the same
binaries passed all eight ordinary toolbar cases; seven transaction comparisons
remained noisy/inconclusive. This is **not an overall performance pass**. Both
batches and raw first-use/after-idle samples are retained; thresholds were unchanged.

Repeat medians of per-run CPU milliseconds (p50 / p95 / p99 / max):

| Transaction width / dark / busy | Base | Candidate | p95 result |
| --- | --- | --- | --- |
| 1280/false/false | 0.015417 / 0.015708 / 0.018375 / 0.019625 | 0.016625 / 0.017666 / 0.018250 / 0.020750 | +12.5% · inconclusive |
| 1280/false/true | 0.020417 / 0.022750 / 0.025500 / 0.027375 | 0.017167 / 0.020459 / 0.022375 / 0.023958 | -10.1% · pass |
| 1280/true/false | 0.015458 / 0.016584 / 0.018542 / 0.019459 | 0.016709 / 0.017500 / 0.017750 / 0.021208 | +5.5% · inconclusive |
| 1280/true/true | 0.020334 / 0.022584 / 0.025584 / 0.027500 | 0.017625 / 0.020292 / 0.021917 / 0.023167 | -10.1% · pass |
| 500/false/false | 0.005209 / 0.005959 / 0.006625 / 0.006791 | 0.007083 / 0.008125 / 0.008709 / 0.008709 | +36.3% · inconclusive |
| 500/false/true | 0.007167 / 0.007667 / 0.009084 / 0.009416 | 0.008834 / 0.009833 / 0.010792 / 0.011167 | +28.3% · inconclusive |
| 500/true/false | 0.004750 / 0.006000 / 0.006625 / 0.006833 | 0.006250 / 0.007917 / 0.008083 / 0.008500 | +32.0% · inconclusive |
| 500/true/true | 0.006542 / 0.008167 / 0.009000 / 0.009250 | 0.008750 / 0.009542 / 0.009917 / 0.010375 | +16.8% · inconclusive |
| 760/false/false | 0.015458 / 0.017792 / 0.019584 / 0.019666 | 0.016167 / 0.018375 / 0.018834 / 0.020041 | +3.3% · pass |
| 760/false/true | 0.017625 / 0.020834 / 0.023084 / 0.024833 | 0.016833 / 0.017958 / 0.018500 / 0.021250 | -13.8% · pass |
| 760/true/false | 0.015583 / 0.017542 / 0.018833 / 0.019709 | 0.016292 / 0.018625 / 0.019791 / 0.020375 | +6.2% · pass |
| 760/true/true | 0.017500 / 0.020958 / 0.022917 / 0.024083 | 0.016625 / 0.019125 / 0.020667 / 0.020875 | -8.7% · pass |

The compact transaction capsule adds roughly 0.0014–0.0022 ms at p95 in the repeat;
this extra bounded drawing is retained because compact navigation previously had
no visible transaction status. Wide idle transaction costs range from +0.0006 to
+0.0020 ms; several comparisons remain inconclusive, so no precise regression-free
claim is made. Keeping the old small suffix would preserve its clipping/visibility
problem. A separate band would consume another row and was explicitly rejected.
The chosen design prioritizes transaction state within the existing capsule.
Busy transaction cases perform less geometry because the static transaction state
replaces the query ribbons; that is an intentional visual priority, not a claim of
an equivalent-animation optimization. Cancellation and elapsed-time updates remain.

Current raw comparisons are in `target/transaction-capsule-review/performance/`
and `performance-repeat/`, with wrapper/repeat scripts retained alongside them.
The compact busy capture confirms the status and top-toolbar Cancel remain visible;
the pre-existing lower SQL-editor action row still clips at 500 points while busy,
outside the changed connection-status control.

## Progressive SQL and table results (2026-11-18)

Compared with `b0d16ae54c9e57c808539b9aafca7936826f79aa` using
`python3 scripts/ui-performance.py --base b0d16ae54c9e57c808539b9aafca7936826f79aa --query-editor --output target/progressive-results-qa/ui-comparison`.
Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, isolated release binaries, five
alternating paired runs without competing benchmarks/builds. All **24 p95 gates
passed**, median changes −2.5% to +4.5%. Existing identical grid/sidebar/workspace
fixtures and query-editor fixtures were retained, including synthetic idle jumps.
Headless scale was 1×. Raw samples and full environment remain in that directory.

Representative median per-run CPU times (ms; base → candidate):

| Fixture | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| Query, 4 results, 1280×760 | .05867 → .05829 | .06629 → .06775 | .06837 → .07858 | .07154 → .08954 |
| Workspace, 120 columns, inspector, 1440×900 | .45025 → .45521 | .47775 → .48450 | .50138 → .51025 | .50138 → .51025 |
| Vertical precise grid layout, 1200×800 | .25942 → .25779 | .28817 → .28942 | .32729 → .34304 | .40475 → .37733 |

The new `progressive_results_frame_benchmark` measures snapshot consumption plus
production layout/tessellation as 12-column query/table results grow from 1 to
538 rows. It publishes every measured frame (more frequently than production's
50 ms coalescing), uses 20 warmups/160 samples, 500×760 and 1280×760 viewports, and
includes an idle time jump. Worker-side snapshot construction is outside its CPU
measurement. This is new-workload absolute evidence, not a before/after pass:

| New fixture | p50 ms | p95 ms | p99 ms | Maximum ms |
| --- | --- | --- | --- | --- |
| Query / 500 | .1077 | .1271 | .1274 | .1275 |
| Query / 1280 | .1730 | .1806 | .1859 | .1921 |
| Table / 500 | .1301 | .1360 | .1408 | .1455 |
| Table / 1280 | .2494 | .2712 | .2917 | .2921 |

The separate continuous disk-result workload also passed: 3-column p95 .091–.098 ms;
120-column p95 .296 ms, p99 .727 ms, maximum .736 ms. Raw candidate-only results are
in `target/progressive-results-qa/progressive-ui.log` and `stored-ui.log`.

Native 2× query captures were inspected in dark 1280×760 and light 500×760;
table captures in dark 1280×760 and light 760×760. They verify populated partial
results, fetching status and disabled completion-dependent controls. No event-loop
or renderer changes were made; publication requests redraw only when new snapshots
are produced. Actual input-to-present timing, frame intervals/missed frames,
60/120 Hz, multiple windows, mixed DPI, monitor reconnect and macOS snapping/tiling
were **not measured**. CPU results and screenshots do not establish those claims.
See `COMPLETE-QUERY-RESULTS.md` for network budgets, database checks and remaining
buffered fallback paths.

## External schema refresh (2026-11-18)

The Items sidebar has an explicit Refresh schema control beside search;
Cmd/Ctrl+Shift+R invokes it from the workspace. Cmd/Ctrl+R retains table-only
refresh in table views and catalog refresh in the editor. Successful explicit
schema refresh invalidates table snapshots, reloads the current table, removes
known dropped tabs, invalidates completion/navigation metadata, and disables
editing of query results whose source definition changed. It never replays editor
SQL. Unchanged query targets remain editable; pending edits use the existing
navigation confirmation.

No driver/protocol implementation changed for this fix. Ordinary PostgreSQL
browse/refresh remains one pipelined exchange on the established known-relation
path, including cold custom result types. Explicit catalog refresh still uses the
existing two exchanges (schema list, then selected-schema objects); when a table
is selected, it now follows those with the existing browse operation so the view
is refreshed too. That reload is limited to the explicit schema action, with the
existing schema-change/transaction fallback preserved. MySQL/MariaDB reuse their
existing prepared catalog enumeration and browse paths; SQLite checks its schema
version before using cached metadata. No health check or polling was added.

A two-connection disposable SQLite fixture covers external CREATE, ALTER, index
creation, DROP, cached-tab revisit, unchanged query editing, stale-result editing
invalidation, and preserving editor SQL/results. Navigation tests cover cancel
and discard with both inline and inspector drafts, preserving other-table edits.
The full unit suite passed (937 passed, 253 ignored), strict all-target Clippy with
QA passed, and the WASM library check passed with 87 warnings.

Native screenshots were inspected at 1280×760 dark and 760×760 light, 2× scale,
including the full sidebar and query workspace. Artifacts are in
`target/schema-refresh-qa/{dark,light}.png`. The new control stays aligned with
search at both widths. No event-loop/renderer changes were made. Input-to-present,
60/120 Hz, mixed-DPI/multiple-window, monitor-reconnect and snapping checks were
not repeated; screenshots do not establish those performance claims.

Release CPU comparison against `b0d16ae54c9e57c808539b9aafca7936826f79aa`
(including the uncommitted progressive-results changes) passed all 19 p95 gates:
−5.1% to +1.6%. Five alternating paired runs, Apple M4 Max, macOS 27.2.1 arm64,
Rust 1.99.1, no competing builds/benchmarks. Identical sidebar/grid/workspace
fixtures; sidebar viewport 1440×900 at 1×, 20 warmups and 100 samples per run.
The sidebar fixture renders the new control on every measured frame. Raw samples,
environment, p50/p95/p99/max and the summary are retained in
`target/schema-refresh-qa/ui-comparison`.

Median per-run sidebar CPU times (ms, base → candidate):

| Objects | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| 20 | .02417 → .02492 | .02921 → .02771 | .03087 → .03008 | .03087 → .03008 |
| 200 | .03488 → .03537 | .03871 → .03883 | .04063 → .04479 | .04063 → .04479 |
| 2,000 | .04825 → .04846 | .05146 → .05229 | .05379 → .05513 | .05379 → .05513 |

These measure rendering cost, not network duration or input-to-present latency.

The extended disposable PostgreSQL browse WAN test passed with 30 ms simulated
RTT (debug test build, two warmups/seven samples, serial with no competing
benchmarks). Catalog-only refresh measured p50/p95 **117.3/127.0 ms**;
catalog plus current-table reload **163.7/178.8 ms**, a median addition of
**46.4 ms** for fresh visible rows/columns. It checks newly created tables and
added columns and clears the browse cache to cover the first-load path. Cached
metadata cannot discover external new tables, and refreshing the catalog alone
leaves the displayed rows/headers stale. The added browse wait uses the existing
validated pipeline; it is confined to explicit schema refresh, never paging or
normal data refresh. Schema discovery remains the existing metadata-first path;
no speculative query construction or replay was added.

Ordinary browse/refresh measured p50/p95 **45.3/49.8 ms**, initial sidebar load
**44.7/50.6 ms**, revisit **47.3/48.8 ms**, against a genuine single-exchange
reference median **40.8 ms**. All existing ratio gates, including after-idle checks,
passed. These timings are this run’s debug fixture results, not a release UI
comparison. Raw output: `target/schema-refresh-qa/postgres-browse.log`. The fixture
was removed after testing. MySQL/MariaDB protocol paths were inspected but their
live fixtures were not rerun for this UI-only schema-refresh fix.

## Streaming inspector follow-up (2026-11-19)

`Pages::grid` accepts cached rows from the same stream before the workspace's
snapshot synchronization. This fixes the inspector alternating between its row
and “No row selected” on each publication. It adds no allocations or I/O to the
lookup. The regression reproduced the failure before the fix. Native 2× dark
1280×760 and light 760×760 captures were inspected with repeated publications;
artifacts are in `target/streaming-inspector-qa`.

Fresh release comparison against `b0d16ae54c9e57c808539b9aafca7936826f79aa`:
all 24 p95 gates passed, −5.9% to +6.7%. Apple M4 Max, macOS 27.2.1 arm64,
Rust 1.99.1, five alternating paired runs, identical grid/sidebar/workspace and
query-editor fixtures at 1×; no competing builds/benchmarks. Raw samples,
environment and all tails remain in `target/streaming-inspector-qa/ui-comparison`.

Median per-run CPU milliseconds, base → candidate:

| Fixture | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| workspace/120/true | 0.42321 → 0.42967 | 0.44988 → 0.45800 | 0.46525 → 0.48171 | 0.46525 → 0.48171 |
| query/editor-results/4/1280 | 0.05621 → 0.05513 | 0.06492 → 0.06492 | 0.06729 → 0.06688 | 0.06771 → 0.06771 |
| sidebar/20 | 0.02433 → 0.02596 | 0.02908 → 0.03104 | 0.03108 → 0.03250 | 0.03108 → 0.03250 |

The new inspector workload measures publication plus production
inspector-before-workspace rendering/tessellation, with a selected disk-backed
row and a fresh snapshot every frame. It uses 20 warmups/160 samples and an idle
time jump. Absolute new-workload evidence (not a before/after comparison):

| Viewport | p50 ms | p95 ms | p99 ms | Maximum ms |
| --- | --- | --- | --- | --- |
| progressive/inspector/760 | 0.09575 | 0.12567 | 0.13225 | 0.13283 |
| progressive/inspector/1280 | 0.10662 | 0.11346 | 0.11721 | 0.11838 |

Raw new-workload output is `target/streaming-inspector-qa/inspector-benchmark.log`.
These CPU measurements and screenshots do not measure input-to-present, frame
intervals, 60/120 Hz, mixed DPI/multiple windows, monitor reconnect or macOS
snapping/tiling. No event-loop/renderer changes or periodic repaint were added.

### Solarized themes (2026-11-22)

Compared with `75b9067e107430b9b41258b306009079561105a0` on Apple M4 Max,
macOS 27.2.1 arm64, mise-selected Rust 1.99.1, release profile. Ran
`mise exec -- python scripts/ui-performance.py --base 75b9067e107430b9b41258b306009079561105a0 --sql-highlight --output target/solarized-performance`.
All 27 metrics passed across five alternating paired runs; the largest median
p95 increase was 4.0%. Fixtures, warmups, samples, viewport and headless scale
were unchanged: the SQL fixture uses 20 warmups and 160 measured frames at
1200×800, including editing, resizing and a synthetic 30-second idle jump.

The same release binaries also ran `query_editor_results_frame_benchmark`
serially in five alternating pairs. Its 4-result/1280-width case was initially
inconclusive (+13.9% median p95, only three pairs exceeding 10%). An unchanged
five-pair repeat passed all five query metrics; the largest median p95 change
was +1.95%. Both runs are retained, with no threshold or fixture changes.

Median per-run milliseconds (base → candidate); maximum is the median of
per-run maxima:

| Scenario | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| SQL tokenization | 0.08575 → 0.08467 | 0.08704 → 0.08825 | 0.09154 → 0.09167 | 0.09279 → 0.09292 |
| SQL editing/layout | 0.35558 → 0.35658 | 0.36817 → 0.36638 | 0.38387 → 0.37338 | 0.39333 → 0.38804 |
| SQL resize/layout | 0.28021 → 0.27854 | 0.28546 → 0.28558 | 0.28896 → 0.29588 | 0.29562 → 0.29929 |
| Query 4 results / 1280 (repeat) | 0.05271 → 0.05129 | 0.05346 → 0.05450 | 0.05783 → 0.05579 | 0.06100 → 0.06358 |
| Query 128 results / 760 (repeat) | 0.05442 → 0.05346 | 0.05708 → 0.05721 | 0.06192 → 0.06158 | 0.06300 → 0.06354 |

Raw logs, environment, samples and comparisons are in
`target/solarized-performance/`, including `query-results.json` and
`query-repeat-results.json`. These compare existing standard-theme workloads to
protect shared rendering paths; they are not native Solarized input-to-present
measurements. Native Solarized captures at 1280×760 and 600×760 logical points,
2× scale, are in `target/solarized-review/`: editor, populated/empty results,
sidebar and appearance menus. Native frame intervals, missed frames, 60/120 Hz,
multi-window and mixed-DPI/monitor reconnection checks were not measured.

Final v0.4.35 connection-button follow-up: the comparison with
`--postgres-connections --sql-highlight --query-editor` passed all 17 metrics
(five alternating pairs, same machine/toolchain/profile as above). Raw results
are in `target/solarized-release-performance-final/`. The initial attempt in
`target/solarized-release-performance/` failed before measurement because the
runner duplicated an already included PostgreSQL fixture; the runner now checks
for that include, preserving the fixture and thresholds. Its eight offline tests
pass. Final palette-only selected foreground/background adjustments are protected
by contrast tests and native screenshots; the comparison workloads use standard
themes. No production render-loop algorithm changed after the measured build.

| Final scenario | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| postgres/connection-profile/1100x760 | 0.04292 → 0.04312 | 0.04358 → 0.04404 | 0.04858 → 0.04417 | 0.05088 → 0.04587 |
| query/editor-results/4/1280 | 0.05358 → 0.05350 | 0.05437 → 0.05404 | 0.05725 → 0.05658 | 0.06162 → 0.06146 |
| sql/layout/query/true | 0.35671 → 0.36029 | 0.36254 → 0.36654 | 0.36888 → 0.36942 | 0.37546 → 0.38038 |

Selected table rows, Data tabs and Connect buttons were visually verified in both
Solarized modes in `target/solarized-review/*-table-selection.png` and
`*-connection-buttons.png`. Native presentation limitations above still apply.


## Query cancellation action (2026-11-23)

The query footer replaces the Run split button with one red Cancel query action
while a database operation is pending. It reads the existing cancellation flag
for Cancelling… feedback; completion restores Run. The connection toolbar only
retains its cancellation control when the query footer is not visible. Keyboard
cancellation and the PostgreSQL query monitor flow are unchanged. No driver
request sequence or database round-trip count changes.

Validation: 942 library tests passed (254 opt-in tests ignored), strict native
Clippy passed, and the browser target check passed with 87 warnings. Native
screenshots in `target/cancel-action-qa/` cover dark, light at 500 logical points,
Solarized Dark/Light, and cancellation-requested feedback at 2× scale. These
were visually inspected. Native input-to-present timings, mixed-DPI, multiple
windows, and 60/120 Hz checks were not measured; event-loop and renderer code
are unchanged.

The release comparison against `5445cac` uses `--query-editor` with the same
revised fixture copied to both revisions. It includes pending work, a cancellation
request, return to idle, and a simulated idle gap, in addition to the existing
result-tab and editor-history workloads. Raw samples and environment metadata
are retained in `target/cancel-action-performance/`.

All 24 comparison gates passed on Apple M4 Max, macOS 27.2.1, Rust 1.99.1,
release profile, five alternating pairs. Query fixtures use 20 warmup frames and
160 measured frames per run at 1280×760, 760×760 and 500×760 logical points
(headless egui scale 1). Median per-run CPU timings in milliseconds:

| Query workload | p50 base → head | p95 base → head | p99 base → head | max base → head |
| --- | ---: | ---: | ---: | ---: |
| query/editor-results/0/1280 | 0.03592 → 0.03258 | 0.03896 → 0.03608 | 0.04754 → 0.06308 | 0.16171 → 0.15933 |
| query/editor-results/4/1280 | 0.04213 → 0.03875 | 0.05392 → 0.05433 | 0.06150 → 0.06338 | 0.06233 → 0.09717 |
| query/editor-results/128/760 | 0.04458 → 0.04108 | 0.05671 → 0.05683 | 0.06271 → 0.06429 | 0.06383 → 0.09346 |
| query/editor-results/4/500 | 0.04250 → 0.03892 | 0.05517 → 0.05604 | 0.06008 → 0.06187 | 0.06288 → 0.09079 |
| query/editor-history | 0.21954 → 0.21971 | 0.23100 → 0.23321 | 0.23542 → 0.24825 | 0.24042 → 0.25517 |

### Redis TLS modes and local forwards (#17, 2026-11-23)

`mise exec -- python scripts/ui-performance.py --base 558c96cc2cd3a9b90238e4d1b9a19d11f1c0b3e1 --redis-tls --output target/tls-ui-performance`
compares the seven existing standalone/Cluster/Sentinel/security form workloads.
The option also records candidate-only unverified-TLS forms with 1 and 16 local
port mappings; these new controls have no equivalent baseline and are not given
comparative passes. Their scrolling workload includes a synthetic 30-second idle
gap. Each case has 20 warmup and 160 measured frames per run, default headless
scale (1×); standard forms use 1400×900, expanded security forms use the sizes below,
and new forwarding forms use 1000×760.

Measured on Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release profile, five
alternating pairs, without competing builds or benchmark workloads. Initial raw
results remain in `target/tls-ui-performance/`. Six cases passed; standalone was
inconclusive (+12.7% median p95, variable pairs). A second five-pair measurement
used the **same already-built binaries**, fixtures and thresholds, retained in
`target/tls-ui-performance-repeat/`. It did not reproduce the slowdown (standalone
-2.2% median p95). Five repeat cases passed; standalone and the zero-alternate
Cluster case remained inconclusive due to timing noise. This is not an all-pass
performance claim; no repeatable >10% regression was established, and thresholds
were not relaxed.

Repeat medians of per-run CPU milliseconds, base → candidate (maxima are medians
of maxima, not a pooled worst-case stall):

| Form | p50 | p95 | p99 | Maximum | Result |
| --- | --- | --- | --- | --- | --- |
| Standalone | 0.05446 → 0.05483 | 0.06567 → 0.06421 | 0.07487 → 0.07242 | 0.08554 → 0.08388 | Inconclusive |
| Cluster, 0 alternates | 0.05654 → 0.05679 | 0.06387 → 0.06192 | 0.07025 → 0.06742 | 0.07446 → 0.07487 | Inconclusive |
| Cluster, 7 alternates | 0.09900 → 0.09933 | 0.11158 → 0.10817 | 0.13429 → 0.12258 | 0.13521 → 0.12283 | Pass |
| Sentinel, 1 seed | 0.07146 → 0.07171 | 0.08687 → 0.08108 | 0.10100 → 0.08908 | 0.10279 → 0.09167 | Pass |
| Sentinel, 8 seeds | 0.11033 → 0.11229 | 0.13050 → 0.12742 | 0.14479 → 0.14021 | 0.15154 → 0.15592 | Pass |
| Security, 1000×760 | 0.07083 → 0.07096 | 0.08450 → 0.07400 | 0.09458 → 0.08121 | 0.09642 → 0.08796 | Pass |
| Security, 1400×1080 | 0.07621 → 0.07646 | 0.08842 → 0.07888 | 0.10104 → 0.08629 | 0.10150 → 0.09654 | Pass |

Candidate-only forwarding p50/p95/p99/max: 1 mapping
0.06508/0.06817/0.07229/0.07408 ms; 16 mappings
0.16792/0.17796/0.18275/0.18283 ms. Five runs and raw samples are retained in
`target/tls-ui-performance-repeat/new-forwarding.json`. These measurements were
run separately with the identical candidate binary; the runner now includes them
in `--redis-tls` for future comparisons.

Native screenshots in `target/tls-review/` cover the mode picker, unverified
warning, Sentinel scopes and local-forward forms at 1000/1280×760 in light/dark,
at 2× display scale. Screenshot review found and fixed a Sentinel/primary widget-ID
collision. Native input-to-present, 60/120 Hz, multiple windows, mixed-DPI and
monitor movement/disconnection were not measured. Renderer, event loop and repaint
scheduling are unchanged; these results measure CPU layout/tessellation only.

### Send confirmation contrast (issue #19, 2026-11-24)

Compared with `9983cb1` on Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1,
release profile. Run `mise exec -- python scripts/ui-performance.py --base 9983cb1
--query-protection --query-editor --output <new-directory>`. The new option selects
existing protection fixtures without changing their workload: 760×760, default
headless scale, 20 warmup / 160 measured frames, changing password lengths, ordinary
and 2,000-repeat SQL previews, and a synthetic 30-second idle gap. Query fixtures
use the sizes and sample counts documented above. Five alternating pairs run serially.

The changed password-dialog and shared query-editor workloads passed all p95 gates
in the initial run and a repeat using the same release executables. The unchanged
protection menu was inconclusive due to noise in both runs; settings passed initially
but was inconclusive in the repeat. The overall comparison is therefore inconclusive,
not an all-scenarios pass. No thresholds or fixtures were weakened. Repeat median
per-run milliseconds follow (maximum is the median of per-run maxima):

| Scenario | p50 base → fix | p95 base → fix | p99 base → fix | Maximum base → fix |
| --- | ---: | ---: | ---: | ---: |
| protection/menu | 0.00692 → 0.00696 | 0.00842 → 0.00717 | 0.00937 → 0.00725 | 0.00958 → 0.00737 |
| protection/password | 0.01512 → 0.01512 | 0.01788 → 0.01746 | 0.02042 → 0.02383 | 0.02883 → 0.02783 |
| protection/password_large | 0.23446 → 0.23442 | 0.26138 → 0.25637 | 0.27675 → 0.26854 | 0.27900 → 0.27550 |
| protection/settings | 0.01892 → 0.01917 | 0.02163 → 0.02658 | 0.02679 → 0.02779 | 0.02696 → 0.03942 |
| query/editor-history | 0.19625 → 0.19617 | 0.21588 → 0.21500 | 0.22196 → 0.22337 | 0.22396 → 0.22667 |
| query/editor-results/0/1280 | 0.02929 → 0.02921 | 0.03579 → 0.03579 | 0.05292 → 0.05108 | 0.15021 → 0.14496 |
| query/editor-results/128/760 | 0.04008 → 0.03967 | 0.05625 → 0.05658 | 0.06342 → 0.06758 | 0.09187 → 0.09046 |
| query/editor-results/4/1280 | 0.03758 → 0.03796 | 0.05400 → 0.05367 | 0.06033 → 0.05629 | 0.09558 → 0.09392 |
| query/editor-results/4/500 | 0.03696 → 0.03754 | 0.05446 → 0.05375 | 0.06167 → 0.06121 | 0.09146 → 0.08296 |

Raw environment, samples and logs: `target/issue19-performance/` and
`target/issue19-performance-repeat-final/`. Native screenshots were inspected in
`target/issue19-review/`: enabled Send in Light/Dark at 1280 points and both
Solarized themes at 760 points; empty-password disabled Send in Light at 500 points
and Dark at 760 points. Label and shortcut artwork use matching theme foregrounds.

No database execution or protocol sequencing changes: PostgreSQL, MySQL/MariaDB
and SQLite retain their cold/warm exchange counts; database latency fixtures were
not rerun. No event-loop, repaint scheduling, geometry or virtualization changes.
Native input-to-present, frame intervals, 60/120 Hz, multiple windows and mixed-DPI
checks were not measured.

### Certificate file pickers (issue #20, 2026-11-24)

Compared with `9983cb1` using `mise exec -- python scripts/ui-performance.py
--base 9983cb1 --redis-tls --output target/issue20-performance`. Apple M4 Max,
macOS 27.2.1 arm64, Rust 1.99.1, release profile, five alternating paired runs,
serial execution without competing builds. The working tree also includes the
Send-button contrast fix documented above. All seven p95 gates passed (+1.2% to
+6.1%). Identical existing form fixtures on both revisions: 20 warmup / 160 measured
frames per run, default headless scale; standalone/Cluster/Sentinel 1400×900,
expanded security 1000×760 and 1400×1080. Scrolling and expanded-security
after-idle workloads retain their original input. Median per-run CPU milliseconds:

| Scenario | p50 base → fix | p95 base → fix | p99 base → fix | Maximum base → fix |
| --- | ---: | ---: | ---: | ---: |
| redis/cluster-profile/0-alternates-scroll | 0.05983 → 0.06063 | 0.06237 → 0.06354 | 0.06654 → 0.06767 | 0.06758 → 0.06896 |
| redis/cluster-profile/7-alternates-scroll | 0.10213 → 0.10375 | 0.11012 → 0.11146 | 0.11313 → 0.11363 | 0.11500 → 0.11525 |
| redis/connection-profile | 0.05754 → 0.05808 | 0.06004 → 0.06083 | 0.06387 → 0.06450 | 0.06608 → 0.06567 |
| redis/security-profile/1000x760 | 0.07346 → 0.07896 | 0.07838 → 0.08313 | 0.08071 → 0.08858 | 0.08358 → 0.08996 |
| redis/security-profile/1400x1080 | 0.08079 → 0.08592 | 0.08500 → 0.08912 | 0.08758 → 0.09371 | 0.09067 → 0.10183 |
| redis/sentinel-profile/1-seeds-scroll | 0.07429 → 0.07712 | 0.07850 → 0.08229 | 0.08225 → 0.08521 | 0.08287 → 0.08725 |
| redis/sentinel-profile/8-seeds-scroll | 0.11563 → 0.11575 | 0.12263 → 0.12446 | 0.12387 → 0.12700 | 0.12725 → 0.13046 |

The new `certificate_path_interaction_frame_benchmark` was run five times using
the same candidate release executable. It exercises Browse press/release,
alternating cancelled/selected-file handling, and the first click after a synthetic
30-second idle gap; 360×120 and 620×120, 20 warmup / 160 measured frames. It measures
CPU layout/tessellation and request generation, excluding the native file dialog.
No equivalent baseline interaction existed, so these are absolute measurements:

| Width | p50 | p95 | p99 | Maximum |
| --- | ---: | ---: | ---: | ---: |
| 360 | 0.00829 | 0.01162 | 0.01479 | 0.01867 |
| 620 | 0.00846 | 0.01129 | 0.01404 | 0.01733 |

Raw samples, environment and logs are in `target/issue20-performance/`.
Native screenshots inspected in `target/issue20-review/` cover Cluster, standalone
client credentials, Sentinel, MySQL and MariaDB in light/dark appearances at
1000/1280-point widths, empty/populated paths and scrolled expanded forms.
Automated tests cover field routing, stale drafts, removed Sentinel settings,
Unicode paths, long-path layout, and Browse clicks retaining the existing path.

Native dialog click-through was unavailable because computer control reported the
Mac locked. OS picker timing, native input-to-present, 60/120 Hz, multiple windows
and mixed-DPI checks were not measured. No separate MySQL/MariaDB timing comparison
was run; those forms use the same path-row helper. File selection reuses the
existing background dialog and completion channel, with no new UI polling.
No database execution/TLS protocol changes or added cold/warm exchanges; database
latency fixtures were not rerun.

### Joined certificate input and Browse action (2026-11-24)

The final path control uses one 28-point outline with Browse as its flush right
segment, a divider, and a shared focus border. Repeated the same seven workloads
against `9983cb1` with the same hardware, toolchain, fixture sizes, sample counts
and five alternating pairs described above. All p95 gates passed (−0.9% to +7.5%).
Raw results: `target/issue20-joined-performance/`. Median per-run CPU milliseconds:

| Scenario | p50 base → fix | p95 base → fix | p99 base → fix | Maximum base → fix |
| --- | ---: | ---: | ---: | ---: |
| redis/cluster-profile/0-alternates-scroll | 0.05917 → 0.06088 | 0.06154 → 0.06375 | 0.06837 → 0.06896 | 0.07246 → 0.07088 |
| redis/cluster-profile/7-alternates-scroll | 0.10262 → 0.10321 | 0.11021 → 0.11296 | 0.11396 → 0.11629 | 0.11600 → 0.11950 |
| redis/connection-profile | 0.05617 → 0.05721 | 0.05896 → 0.06117 | 0.06654 → 0.07804 | 0.06658 → 0.08983 |
| redis/security-profile/1000x760 | 0.07308 → 0.07754 | 0.07775 → 0.08283 | 0.08050 → 0.08696 | 0.08171 → 0.08771 |
| redis/security-profile/1400x1080 | 0.08042 → 0.08521 | 0.08342 → 0.08967 | 0.08812 → 0.09771 | 0.08892 → 0.09821 |
| redis/sentinel-profile/1-seeds-scroll | 0.07404 → 0.07683 | 0.08117 → 0.08208 | 0.08504 → 0.08542 | 0.08683 → 0.08654 |
| redis/sentinel-profile/8-seeds-scroll | 0.11338 → 0.11488 | 0.12317 → 0.12200 | 0.12721 → 0.12683 | 0.12933 → 0.13000 |

The candidate-only Browse interaction workload was rerun (`picker.log`), including
first interaction after idle. Native light/dark empty and populated path captures
are retained in `target/issue20-joined-final/`. Native dialog and presentation-timing
limitations from the previous entry still apply.

## Native click and cell-entry verification (2026-11-25)

The shared input change forwards macOS event click counts and Windows native
mouse double-click messages, classifies text selection on press, and removes the
workspace's independent click timer. Entering a cell selects its existing value,
including when replacement typing is queued in the same frame. No database
execution/protocol paths or round-trip budgets change.

Reproduce the release comparison against `9983cb12421a146f818d53f4342044b125663a8e`:

```sh
mise exec -- python scripts/ui-performance.py --base 9983cb1 --native-clicks --query-editor --cell-editor --output target/native-click-performance-complete
mise exec -- python scripts/ui-click-drag-performance.py --output target/native-click-drag-performance
```

The second command links the identical `tools/click-drag-benchmark.rs` against the
first command's baseline/candidate release egui artifacts. It alternates five
paired runs and retains samples, p50/p95/p99/max, and comparison results. It does
not rebuild or modify the baseline. Use an empty output directory for each run.
The workload contains 200 Unicode SQL lines in a 1000×500 viewport at scale 1,
20 warmup frames and 270 measured drag frames per case/run, with a synthetic
30-second idle transition. Both revisions receive identical double/triple-click
and drag events; the intended selection output changes from character dragging
to word/paragraph dragging. The initial implementation reversed the entire SQL
buffer on each word-drag frame and regressed p95 from 0.0157 ms to 11.7409 ms.
That implementation was rejected; selection now walks word boundaries without
allocating a reversed buffer, and forward word traversal counts characters once.
Initial diagnostic samples are retained in `target/click-investigation/drag-before*`.

The main suite uses the same transplanted fixtures for both revisions: click/editor
and click/connections (1400×900, 20 profiles, 20 warmups/160 samples), cell entry
and selected-cell edit (800×500, 20 warmups/160 samples), plus the existing query
editor/results and history workloads. Cell-entry input is identical; replacing
instead of prefixing the selected value is the intended behavior difference.
Runs are serial, on an Apple M4 Max, macOS 27.2.1 arm64, Rust 1.99.1, release
profile. Full environment/fixture metadata and raw samples are retained under
`target/native-click-performance-complete` and `target/native-click-drag-performance`.

Native macOS inspection used disposable QA windows, without executing SQL or
opening a database connection. Verified SQL word selection on double-click,
paragraph selection including newline on triple-click (compared with TextEdit),
selected cell entry/replacement typing/Undo, and exactly one queued connection
open per double-click on the clicked profile. Single-click only selected a
connection. The preview windows were closed after inspection. Tests additionally
cover adjacent targets, button changes, idle/focus/drag resets, delayed delivery
of native events, first received native double/triple counts, batched events,
Unicode selection, and preservation of dirty connection drafts.

Windows winit cross-compilation passed; Windows runtime behavior and Linux
desktop settings were not verified. Linux/other backends retain the corrected
shared fallback and do not yet have exact desktop preference parity. These CPU
measurements do not establish input-to-display latency, GPU presentation timing,
60/120 Hz behavior, mixed-DPI/multiple-monitor behavior or disconnect/reconnect
behavior; those native checks remain unmeasured.

Final CPU results (median of five run summaries; milliseconds, base → candidate):

| Scenario | p50 | p95 | p99 | Maximum | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| click/connections | 0.06000 → 0.06071 | 0.06775 → 0.06875 | 0.07050 → 0.07033 | 0.07358 → 0.07279 | pass |
| click/editor | 0.01442 → 0.01508 | 0.16675 → 0.01858 | 0.18075 → 0.02300 | 0.18279 → 0.02954 | pass |
| grid/cell-entry | 0.00287 → 0.00287 | 0.00483 → 0.00554 | 0.00642 → 0.00704 | 0.00675 → 0.00729 | inconclusive |
| grid/selected-cell-edit/false | 0.01379 → 0.01442 | 0.01538 → 0.01571 | 0.01625 → 0.01821 | 0.01675 → 0.01912 | pass |
| grid/selected-cell-edit/true | 0.01392 → 0.01438 | 0.01567 → 0.01712 | 0.01688 → 0.01825 | 0.01758 → 0.01904 | pass |
| query/editor-history | 0.22496 → 0.22792 | 0.24033 → 0.24996 | 0.26533 → 0.27621 | 0.29871 → 0.30088 | pass |
| query/editor-results/0/1280 | 0.03296 → 0.03300 | 0.03887 → 0.04217 | 0.05917 → 0.08171 | 0.16583 → 0.17554 | pass |
| query/editor-results/128/760 | 0.04221 → 0.04421 | 0.05958 → 0.06304 | 0.06787 → 0.07604 | 0.12050 → 0.12887 | pass |
| query/editor-results/4/1280 | 0.03963 → 0.04158 | 0.05758 → 0.05987 | 0.06417 → 0.08150 | 0.11546 → 0.13596 | pass |
| query/editor-results/4/500 | 0.03963 → 0.04146 | 0.05846 → 0.06042 | 0.06463 → 0.06667 | 0.10983 → 0.12525 | pass |
| click/drag/2 | 0.01350 → 0.01604 | 0.01554 → 0.01892 | 0.01675 → 0.02129 | 0.01871 → 0.02300 | regression |
| click/drag/3 | 0.01342 → 0.01429 | 0.01600 → 0.01758 | 0.01758 → 0.02263 | 0.01958 → 0.03337 | pass |

The first final broad run had noisy cases; a second five-pair measurement of the
same binaries is retained in `target/native-click-performance-repeat`. Cell entry
remains **inconclusive**, not a pass: its median p95 changed by +0.00071 ms,
but only two of five paired ratios exceeded 10%. No thresholds or fixtures were
weakened. The other nine broad cases passed on the repeat.

Word dragging has a repeatable **+21.7% p95 regression** (+0.00338 ms). This cost
is accepted for the requested native word-granularity selection: baseline dragging
only moves a character cursor, while the candidate resolves Unicode word boundaries
and extends the anchored word selection. Reusing character dragging would lose the
requested behavior. Whole-buffer reversal was rejected and removed; caching all
word boundaries would add memory and text-edit invalidation complexity for this
remaining cost. Paragraph dragging passed (+9.9%). This is a documented functional
tradeoff, not an assertion that fitting within a display frame excuses regressions.

Final validation: `cargo test --lib` passed (954 tests, 272 ignored), vendored
`egui` library tests passed (27), and `cargo clippy --all-targets -- -D warnings`
passed, all through mise. The performance runner's eight Python tests passed.
The QA-feature build and wasm library check also completed; wasm emitted existing
platform-unused warnings. Windows validation was a winit library cross-check for
`aarch64-pc-windows-msvc`, not a full Windows app build/runtime test.

## Connector design release checkpoint (2026-11-29)

Compared the complete candidate against `8aa131a7e7de2702ad48641bf4189a536cb726df` on Apple M4 Max, macOS 27.2.1 arm64, mise-selected Rust 1.99.1, release profile. Five alternating base/candidate runs passed all **28 shared metrics**, including SQL editor and Redis. The largest median per-run p95 increase was **7.3%**, below the unchanged 10% investigation threshold. Raw results and environment are retained in `target/connection-expansion-design-ui-performance/`.

Nine additional candidate-only workload functions ran five times serially, producing 22 cases. These cover document selection, compact tree scrolling, tree folding, Dynamo key builder/advanced modes, Influx Table/Chart/Both, Cassandra and the connector picker. The tree workload includes fold-cache updates within the measured interval. No baseline equivalence is claimed for these new interactions. Representative median per-run CPU measurements (milliseconds):

| Scenario | p50 | p95 | p99 | Maximum |
| --- | ---: | ---: | ---: | ---: |
| documents/tree-fold/600x560 | 0.0411 | 0.0587 | 0.0613 | 0.0620 |
| documents/compact-tree-scroll/760x640 | 0.0755 | 0.0812 | 0.0882 | 0.1434 |
| dynamodb/query-builder/1280 | 0.0710 | 0.0819 | 0.0975 | 0.1348 |
| influx/result-modes/1280 | 0.0963 | 0.1358 | 0.1541 | 0.1550 |
| cassandra/workspace/1280 | 0.0730 | 0.0789 | 0.0825 | 0.0844 |
| connectors/picker/760 | 0.0138 | 0.0483 | 0.0643 | 0.0762 |

Maximum above is the median of per-run maxima, not a pooled worst stall. Raw sorted samples, first-use/after-idle logs, binary SHA-256 and inherited machine/toolchain metadata live in `specialized/` beneath that report directory. Fixtures use headless egui default scale (1×); sizes, warmups and sample counts are preserved in the workload sources and logs. Native screenshots use the real app at 2× scale and are separate visual evidence. These CPU checks do not measure GPU presentation, input-to-display latency, display refresh rate, mixed-DPI behavior or monitor reconnection.

The baseline fixture adapter removes only explicit SQLite/PostgreSQL capability assignments from old code that inferred identical capabilities from the engine. Engine, data, action and viewport fixtures are unchanged. `design-source-manifest.json` records the measured design sources and the pre-candidate-build copy/test instrumentation adjustments.

### Connection artwork follow-up (in progress)

The first isolated, five-pair release comparison against the retained pre-artwork
candidate measured +11.19% p95 for the 500px picker (0.05250 → 0.05838 ms), +8.74%
for the 760px picker, and +10.49% for saved-connection clicks (0.07546 → 0.08338 ms).
The editor control was unchanged; the two PostgreSQL form cases were +7.87% and
+0.23%. These measurements are **not a pass** under the 10% investigation rule.
Raw samples, p50/p95/p99/max and binary hashes remain in
`target/connection-logo-review/performance-initial/`.

Review found that the shared logo painter decoded/looked up textures even when
the containing connection tile was clipped. It now returns before image-loader
and texture work for invisible bounds. This retains the requested actual logos
and the existing shared cache while deferring work to visible items. The corrected
release executable is rebuilding for the same serial comparison. No threshold or
fixture was changed; no repeat results are claimed yet. As before, these are CPU
layout/tessellation measurements, not native input-to-display latency.

The clipping experiment improved saved-connection p95 to +4.20%, but worsened
picker p95 to +76.55% (500px) and +28.52% (760px), with maxima below 0.3 ms.
Those results are retained in `performance-clipped/` and are not accepted. The
vendor SVG cache evicts unused sizes when an asset has multiple rendered sizes;
skipping cache access can therefore cause later navigation to decode again.
The clipping shortcut was removed. Loader installation now occurs once per
containing connection view/picker/contact sheet, instead of once per logo, while
normal texture access keeps sizes available for scrolling. This is rebuilding
for the unchanged workload; it is not yet a performance pass.

Final logo-specific comparison (five alternating release pairs): the 500px picker
p95 is 0.04525 → 0.04900 ms (+8.29%); the 760px picker is 0.047125 → 0.052375 ms
(+11.14%, +0.00525 ms). Saved-connection clicks are +9.87%; PostgreSQL form cases
are +3.11% and −0.69%. The 760px picker is an **explicitly accepted regression**,
not a threshold pass: the user requires recognizable images for all 24 products
instead of 19 letter placeholders. Those additional cached textured images have
real CPU cost. We removed per-logo loader installation; clipping was measured and
rejected because cache eviction worsened navigation. Removing requested logos or
retaining every SVG size indefinitely would trade away the requested usability or
bounded cache behavior. Thresholds and fixtures remain unchanged.

For the accepted 760px case, median per-run p99 is 0.061958 → 0.068167 ms and median
maximum is 0.077875 → 0.081542 ms. The worst measured candidate maximum across all
five runs is 0.083375 ms. First-use/after-idle samples are retained separately and
are not covered by these steady-state percentile claims. No GPU, native display,
mixed-DPI or input-to-present timing claim follows from these CPU measurements.

The original PR-base comparison reuses identical click/form fixture sources and
retained release executables. Its first run set showed +13.77% on the editor
control, but this did not repeat (+8.47% on the second five-pair set); p50/p99 did
not show a corresponding increase. Connection clicks/form cases remain below 10%
in both sets. Both sets are retained as `performance-pr-base-initial/` and
`performance-pr-base/`; the control's variability is not hidden. The full shared
28-case comparison is also rerunning because enabling PNG decoding adds a loader
to shared image initialization. This uses already-built binaries, without another
build or changes to the fixtures.

The final shared comparison completed: **all 28 cases passed** the unchanged 10%
threshold, largest median p95 increase 6.46% (`sidebar/200`). Raw five alternating
pairs and binary hashes are retained in `performance-shared/` beneath
`target/connection-logo-review/`. This confirms the PNG loader feature did not
introduce an above-threshold regression in the measured shared grid, sidebar,
query editor or Redis paths. It does not erase the explicitly accepted wider
picker cost or the separately recorded native-display limitations.

### Query result relationships (2026-12-21)

Compared with `7a9fdcb` on an Apple M4 Max, macOS 27.3 arm64, Rust 1.100.1,
release profile. All 26 CPU comparisons passed across five alternating pairs.
Query fixtures used 760-point height, headless 1× scale, 20 warmups, 160 samples
and a synthetic 30-second idle interval. Median per-run milliseconds follow.

| Results / width | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| 0 / 1280 | 0.03308 → 0.03250 | 0.03679 → 0.03933 | 0.06396 → 0.06196 | 0.17117 → 0.16554 |
| 4 / 1280 | 0.03954 → 0.03933 | 0.05642 → 0.05696 | 0.06338 → 0.05967 | 0.10317 → 0.09717 |
| 128 / 760 | 0.04179 → 0.04229 | 0.05842 → 0.05913 | 0.06292 → 0.06733 | 0.09983 → 0.09675 |
| 4 / 500 | 0.03921 → 0.03979 | 0.05625 → 0.05592 | 0.05875 → 0.05917 | 0.09429 → 0.09454 |

The separate candidate-only `result_relationship_hover_benchmark` renders a
two-row SQLite composite key at 1200×800 with the same warmup, sample count
and idle interval. Hover p50/p95/p99/max were 0.02488/0.02621/0.02838/0.02863 ms.
Raw data is local in `target/fk-sizing-ui/` and `target/fk-sizing-hover.log`.
Native dark 1280×760 and light 760×760 screenshots were inspected at 2×.
Input-to-present latency, refresh rates, GPU, multi-window and multi-monitor
behavior were not measured.

### Relationship links in joins (2026-12-21)

Compared with v0.5.10 (`f9deb31`) on Apple M4 Max, macOS 27.3 arm64,
Rust 1.100.1, release profile. All 26 CPU comparisons passed in five alternating
pairs. The query fixture used 760-point height, 1× scale, 20 warmups, 160 samples
and a synthetic 30-second idle interval. Median per-run milliseconds follow.

| Results / width | p50 | p95 | p99 | Maximum |
| --- | --- | --- | --- | --- |
| 0 / 1280 | 0.03242 → 0.03250 | 0.03458 → 0.03408 | 0.05838 → 0.05829 | 0.16267 → 0.15704 |
| 4 / 1280 | 0.03913 → 0.03896 | 0.05475 → 0.05433 | 0.05846 → 0.06037 | 0.09413 → 0.09321 |
| 128 / 760 | 0.04150 → 0.04133 | 0.05800 → 0.05679 | 0.06117 → 0.05879 | 0.09500 → 0.09283 |
| 4 / 500 | 0.03933 → 0.03921 | 0.05558 → 0.05517 | 0.05875 → 0.05858 | 0.09212 → 0.09104 |

With `RUSTABLE_JOIN_BENCH=1`, the candidate-only relationship hover benchmark
uses a two-row SQLite left join with duplicate headings at 1200×800, the same
warmup, sample count and idle interval. CPU p50/p95/p99/max were
0.03383/0.03421/0.03446/0.03463 ms. Raw samples are local in `target/join-ui/`
and `target/join-hover.log`. Native 2× captures with duplicate ID headings
were inspected at 1280×760 dark and 760×760 light. Input-to-present latency,
refresh rates, GPU, multi-window and multi-monitor behavior were not measured.

### One-window shell workloads (2026-12-24)

`--connection-shell` records candidate-only workloads for the strip of open
connections, the connection switcher and whole frames of the one window. The
base has no such window, so these are absolute CPU layout/tessellation costs
written to `connection-shell-new-workload.json`, never comparative passes.
`connection_shell_frame_benchmark` uses 20 warmups and 160 measured frames per
case, 1× scale, and a synthetic 30-second idle before frame 100.

| Case | Fixture |
| --- | --- |
| `shell/strip/<open>-open/<saved>-saved` | Tiles built and drawn at 1280×820 with 2 open / 30 saved and 12 open / 210 saved (20 groups); pointer over a different tile and a wheel scroll each frame |
| `shell/switcher/<open>-open/<saved>-saved` | The same lists with the switcher open; one arrow key per frame keeps the selected row in view |
| `shell/window/<n>-connections/idle` | Whole window at 1400×900 with 1 and 8 in-memory SQLite connections: one drawn, the rest polled off screen |
| `shell/window/8-connections/switch` | The same eight, a different one on screen each frame |

Fixtures are disposable in-memory databases and synthetic saved profiles; no
saved connection or user database is read. The measured absolute timings are in
"Measured results" under "One-window layout: the three workloads in one run"
below. Native presentation, refresh rates, GPU and multi-monitor behavior are
outside this workload.

### Workspace tab strip and all-tabs list (2026-12-24)

`--workspace-tabs` compares only the table workspace with many open tabs. The shared
`workspace_tabs_benchmark.rs` fixture is injected into the baseline and uses only what
a revision without the scrolling strip also has. Cases: 8 and 300 kept, loaded, empty
table tabs at 1280×760 logical points, at rest and switching to another tab every
fourth frame (`tabs/strip/{8,300}/{idle,switch}`), with 20 warmup and 160 measured
frames and a synthetic 30-second idle jump at frame 100. A baseline that predates the
scrolling strip draws all 300 tabs at their shrunken width, and the candidate draws
only the tabs in view: the same workspace and input on both sides, not the same pixels.

The all-tabs list has no baseline equivalent. `workspace_tab_list_frame_benchmark`
(`tabs/list/300`: the list opened from the count button, wheel-scrolled up and back,
including the first frame after idle) runs on the candidate only and is written to
`tab-list-new-workload.json` as absolute timings, not as a comparison.

Unsaved changes stay with their tab (2026-12-25), so a switch now moves them. A base
that asks before leaving them never switches, so this has no baseline equivalent
either. `workspace_tab_unsaved_switch_frame_benchmark` (`tabs/unsaved/300/switch`:
300 tabs that each hold 200 unsaved rows, another tab shown every fourth frame, the
switch timed together with the frame after it) runs on the candidate only and is
written to `tab-unsaved-new-workload.json` as absolute timings. It has not been run
yet: it is owed with the next `--workspace-tabs` run.

The measured results are in "Measured results" under "One-window layout: the three
workloads in one run" below: the strip with 300 tabs is clearly faster, and the
8-tab cases are inconclusive. The machine was in use during the runs, so a run on an
idle machine is still owed. The toolbar (connection bar and Settings button) is
already covered by `--connection-activity`. These are CPU layout and tessellation
measurements, not input-to-present latency.

### Saved-connection list as a column (2026-12-24)

The connection manager's saved-connection list became a full-height column with
the form centred beside it. No driver, protocol or network path changed. On the
per-frame path the list's display order and its search matches are now kept in
`ListView` and worked out again only when the saved connections, the list options
or the search text change; before, both were rebuilt on every frame. A row
scrolled out of view keeps its place and its logo's texture access (see the
clipping experiment above) and skips the address string and its text layout.
The list is still not virtualized: every saved connection is given its row and
its logo on each frame, on screen or not. An imported
connections file is parsed on the worker that reads it; adding its entries on
the UI thread is linear in the saved and imported connections.

The new `--connection-list` workload measures it. The results are in "Measured
results" under "One-window layout: the three workloads in one run" below: the
list is clearly faster with 200 and 2,000 saved connections, and the three
20-connection cases are inconclusive.

```sh
python3 scripts/ui-performance.py --base <base-commit> --connection-list --output target/connection-list-performance
```

`connection_list_frame_benchmark` (`src/connection_list_benchmark.rs`, copied
unchanged into the baseline) draws the manager at 1280×820 logical points with
20, 200 and 2,000 saved SQLite connections in ten groups, every eleventh one
ungrouped, in three phases: idle, wheel scrolling over the list (40 points a
frame, reversing every 20 frames), and a new search text every sixth frame.
Nine cases, `connections/list/{count}/{phase}`, each 20 warmup and 160 measured
frames with a simulated 30-second idle gap, default headless scale. The fixture
uses only what the manager had before this change, so the same input reaches the
centred layout and the column layout; the pointer sits where both draw the list.
These are CPU layout and tessellation figures. Sorting by name or by recent use
and the list options menu did not exist in the baseline and are not covered.
`--native-clicks` (`click/connections`) and `--postgres-connections` exercise
the same view and should be run with it.

Headless tests cover the column at 2560, 1920, 1400, 1360, 960, 760, 500 and 440
points wide, with and without the strip of open connections, in both themes with
long names, and that the import and export notice requests no repaint once shown. Native
screenshots, input-to-present latency, refresh rates, multiple monitors and
mixed-DPI behaviour were not checked.

### One-window layout: the three workloads in one run (2026-12-24)

`--connection-shell`, `--workspace-tabs` and `--connection-list` can be given
together, so each revision is built once:

```sh
python3 scripts/ui-performance.py --base <base-commit> --connection-shell --workspace-tabs --connection-list --output target/one-window-performance
```

`--workspace-tabs` and `--connection-list` each replace the default suite; given
together the run compares both, `tabs/strip/*` and `connections/list/*`, 13 cases.
`--connection-shell` and the all-tabs list stay candidate-only and keep their own
result files. The run stops with an error if a case of any of the three is missing.
A "compare only" flag handled after them (`--query-protection`, `--redis-tls`,
`--matrix-connector`, `--connection-activity`, `--postgres-connections`,
`--structure`) still replaces them, as it replaces every earlier one, so those
need a run of their own.

#### Measured results (2026-12-24)

Candidate `ecacf7ddc500305c705d1917995e49939de91bce` against base
`74926d933b5b423f2852dfc50a7b641505bbda94`, measured between 2026-12-24 23:05 and
2026-12-25 02:00 (+08:00) with a clean working tree. Machine: AMD Ryzen 5 3400G
(4 cores / 8 threads, 3.7 GHz max, boost on, `schedutil` governor), 30 GiB of
memory with about 13 GiB of swap in use throughout, Ubuntu 26.04.1 LTS, Linux
7.0.0-48-generic x86_64, glibc 2.43, GNOME on Wayland. Toolchain: rustc 1.100.1
(20ddd0171 2026-11-25), LLVM 23.1.5, cargo 1.100.1, Python 3.14.4. Profile:
`release` test build (`cargo test --locked --release --lib --no-run`; thin LTO,
one codegen unit), default headless scale, 1.0 pixels per point. `mise` was not
installed; a shim on `PATH` ran each command with the rustup toolchain at the
version `mise.toml` pins, and the script was not edited.

Every script run was five alternating pairs, serial. Because five pairs could not
see through the noise below, the two test binaries each script run built were
measured again with more pairs (15, 40, 100 or 200) through the script's own
`measure`, `parse_output` and `compare`: the same benchmarks, expected cases and
threshold, with the base binary run from the candidate checkout. Warm-up and
measured frames per case: 20 / 160 for the tab strip (1280×760), the
saved-connection list (1280×820), the shell strip and switcher (1280×820), the
whole window (1400×900), the toolbar (500, 760 and 1280 wide, 760 high), the
connection form (1100×760 and 780×600), clicks (1400×900) and the query editor
(1280, 760 and 500 wide, 760 high); 20 / 160 for grid scrolling (500 rows × 120
columns at 1200×800, 26 wheel-event samples for mouse input); 20 / 100 for
workspace selection (500 rows, 12 and 120 columns) and the sidebar (20, 200 and
2,000 objects), both at 1440×900. All but the three default workloads jump 30
seconds of synthetic idle before frame 100.

**The machine was not idle, so most of this is inconclusive, not a pass.** A
desktop session was in use for the whole period: one browser process held 110–120%
of a core and about a quarter of the CPU was busy in all. No other cargo, rustc or
benchmark process ran during a measurement. The same binary's per-run p50 moved by
2× or more between runs (25 to 76 microseconds for `click/editor`), so the script's
noise rule trips on almost every microsecond-scale case. No threshold or fixture
was changed.

Comparable cases, 40 pairs with the binaries of the five-pair script run (median of
per-run CPU milliseconds, p50 / p95 / p99 / max). The last column is the p95 change
in that five-pair run and in a 15-pair batch:

| Case | Base | Candidate | p95 result | 5 · 15 pairs |
| --- | --- | --- | --- | --- |
| `connections/list/20/idle` | 0.1753 / 0.2765 / 0.3634 / 0.4091 | 0.1615 / 0.2382 / 0.3035 / 0.3247 | -13.9% · inconclusive | -8.6% · +5.5% |
| `connections/list/20/scroll` | 0.1861 / 0.2574 / 0.3235 / 0.3922 | 0.1761 / 0.2465 / 0.3166 / 0.3578 | -4.2% · inconclusive | -5.0% · +3.2% |
| `connections/list/20/search` | 0.0636 / 0.2359 / 0.3277 / 0.3919 | 0.0608 / 0.2043 / 0.2473 / 0.3024 | -13.4% · inconclusive | -13.5% · -8.1% |
| `connections/list/200/idle` | 0.7888 / 1.2562 / 1.4068 / 1.4619 | 0.4982 / 0.7651 / 0.8839 / 0.9724 | -39.1% · inconclusive | -26.6% · -32.1% |
| `connections/list/200/scroll` | 0.7773 / 1.2399 / 1.4634 / 1.5293 | 0.5311 / 0.8165 / 1.0253 / 1.0941 | -34.2% · inconclusive | -24.9% · -31.0% |
| `connections/list/200/search` | 0.4272 / 1.1480 / 1.5737 / 1.6772 | 0.2908 / 0.6621 / 0.8364 / 0.9102 | -42.3% · inconclusive | -39.3% · -42.6% |
| `connections/list/2000/idle` | 9.4073 / 12.1475 / 14.4046 / 15.3838 | 4.9605 / 6.6463 / 8.2671 / 9.0967 | -45.3% · pass | -41.8% · -44.4% |
| `connections/list/2000/scroll` | 9.4434 / 11.9262 / 14.4195 / 15.7973 | 4.8358 / 6.5787 / 8.1618 / 9.3761 | -44.8% · pass | -46.3% · -42.9% |
| `connections/list/2000/search` | 1.3625 / 11.4562 / 14.5394 / 15.8635 | 0.6402 / 5.5606 / 6.6413 / 7.1091 | -51.5% · pass | -48.1% · -49.3% |
| `tabs/strip/300/idle` | 0.7531 / 1.2361 / 1.4578 / 1.6029 | 0.0730 / 0.1002 / 0.1182 / 0.1260 | -91.9% · inconclusive | -93.1% · -91.9% |
| `tabs/strip/300/switch` | 0.7288 / 1.2199 / 1.4244 / 1.5280 | 0.0957 / 0.1344 / 0.1561 / 0.1612 | -89.0% · inconclusive | -90.7% · -89.7% |
| `tabs/strip/8/idle` | 0.0654 / 0.0931 / 0.1114 / 0.1402 | 0.0668 / 0.0990 / 0.1257 / 0.1410 | +6.3% · inconclusive | -39.1% · -2.0% |
| `tabs/strip/8/switch` | 0.0662 / 0.0912 / 0.1049 / 0.1128 | 0.0679 / 0.0940 / 0.1116 / 0.1214 | +3.1% · inconclusive | +6.7% · -1.7% |

The list with 200 and 2,000 saved connections and the strip with 300 tabs are
clearly faster in every batch, whatever the noise; the script still marks the
200-connection and 300-tab cases inconclusive because its noise rule trips. The
20-connection and 8-tab cases are inconclusive: their p95 changed sign between
batches. The 2,000-connection list still costs 6.6463 ms at p95 at rest and
6.5787 ms scrolling on the candidate; the list is still not virtualized. In the 40-pair batch the first frame of
the 300-tab strip fell from 2.7721 to 1.1662 ms at rest and from 2.1663 to
1.0101 ms switching, and the first frame after idle from 0.6945 to 0.0728 ms and
from 0.6819 to 0.1025 ms. With 8 tabs the first frame rose from 2.1668 to
2.8161 ms at rest (+30%; the first frame of the first case in a process also
carries one-time start-up work) and from 1.1150 to 1.1637 ms switching (+4%); the
first frame after idle rose 2% in both.

Candidate-only cases from the same 40 runs, 160 samples each. These are absolute
costs with no baseline, not comparative passes:

| Case | p50 / p95 / p99 / max, median of runs | Worst run maximum |
| --- | --- | ---: |
| `shell/strip/2-open/30-saved` | 0.0177 / 0.0316 / 0.0445 / 0.0573 | 0.2220 |
| `shell/strip/12-open/210-saved` | 0.0459 / 0.0591 / 0.0727 / 0.0800 | 0.3270 |
| `shell/switcher/2-open/30-saved` | 0.1359 / 0.2108 / 0.3031 / 1.1309 | 4.0890 |
| `shell/switcher/12-open/210-saved` | 0.2309 / 0.3538 / 0.4717 / 0.5392 | 2.8285 |
| `shell/window/1-connections/idle` | 0.8504 / 1.3340 / 1.5828 / 1.7147 | 2.3364 |
| `shell/window/8-connections/idle` | 0.8937 / 1.4441 / 1.6615 / 1.7866 | 3.2704 |
| `shell/window/8-connections/switch` | 1.0485 / 1.5623 / 1.7349 / 1.8619 | 3.3940 |
| `tabs/list/300` | 0.1137 / 0.1568 / 0.1835 / 0.2054 | 0.4430 |

The other suites were run separately against the same base, each as a five-pair
script run and then repeated with the same binaries:

- **Default suite with `--grid-selection --cell-editor --query-editor`**, 29 cases
  at 100 pairs: 6 passed and 23 were inconclusive, with p95 changes from -4.9% to
  +9.5%. One five-pair script run classed `grid/vertical mouse/wheel_layout` as a
  regression (+21.9%, 1.0884 to 1.3265 ms, 4 of 5 pairs slower). It did not
  reproduce with the same two binaries at 40 pairs (+0.4%) or 100 pairs (+6.0%,
  1.1983 to 1.2699 ms, inconclusive); the other five batches of this case read
  +15.1%, +1.8%, +5.2%, +16.8% and +0.7%. The case times `data_grid` in a central
  panel. `src/app.rs` changes on this branch, but the fixture function and the span
  from `fn data_grid` to the end of `data_grid_body` are the same text on both
  commits. Following direct calls out of it reaches 205 functions in 27 files; 202
  are the same text, and the three that differ (`dispatch_authorized`,
  `remember_table_tab` and one new match arm in `icons::paint`) are not run by a
  scrolling frame of this fixture. Calls through trait objects and methods of field
  types were not followed. The compiled code is not the same: several structs have
  new fields, and with one codegen unit under thin LTO unchanged functions can be
  inlined and laid out differently, so a few percent either way cannot be ruled
  out. The twelve grid scrolling metrics read -0.9% to +6.6% at 100 pairs, and the
  verdict stays inconclusive. `sidebar/20` read +9.5% at 100 pairs
  (0.1133 to 0.1241 ms) and between -13.0% and +114.3% in the other batches. Its
  p50 rose in every batch of 15 pairs or more, by 0.0030 to 0.0067 ms (0.0756 to
  0.0823 ms at 100 pairs): a small, consistent cost. The branch adds a hide control
  to the sidebar header, which is the likely source; that was not isolated.
- **Toolbar, `--connection-activity`**, 20 cases at 200 pairs: all inconclusive.
  Eighteen read lower at p95 (to -27.1%) and two higher:
  `connection/transaction/760/true/true` at +1.7% and
  `connection/transaction/500/false/true` at +15.6% (0.0378 to 0.0437 ms), which
  read -15.0%, -12.4%, +7.1% and -13.0% in the four smaller batches, so it is not
  repeatable. The median first frame after idle rose from 0.0532 to 0.0791 ms for
  `connection/transaction/760/false/true` and from 0.0554 to 0.0815 ms for
  `760/true/true` (medians over 200 runs); these single frames are not classed by
  the script. This is a difference in what is drawn, not wasted work.
  `src/transaction_indicator.rs` is identical on both commits and shows the
  elapsed time only in a capsule at least 300 points wide. With the buttons that
  moved to the Settings menu gone from the toolbar, the capsule at 760 has about
  411 points on the candidate against about 196 on the base (worked out from the
  code, not measured), so the candidate draws the full title, the connection label
  and the time where the base draws short labels and no time. While busy the time
  text changes and is laid out again, and frame 100 is such a frame on the
  candidate at 760 and not on the base: its ratio to the same run's p50 is 1.53
  and 1.51 on the candidate and 1.00 on the base, as it is 1.37 on the base and
  1.51 and 1.50 on the candidate at 1280 busy, where both draw the time. The +49%
  and +47% overstate the size, because the candidate's 760 cases sat in slow runs
  more often: in the 20 quietest runs of each side the frame is 43.6 to 47.8
  microseconds in light (+10%) and 43.6 to 47.0 in dark (+8%). Steady frames at
  760 busy stay cheaper on the candidate in the quietest runs (p50 30.0, p95 43.1
  microseconds against the base's 43.7 and 58.8). Unproven: why frame 100 costs
  about 18 microseconds more than a median frame when an ordinary change of the
  time costs 1 to 5. The likely cause, from reading the vendored `epaint` and not
  confirmed by a run, is that the fixture's time grows from four characters to
  five on that frame and needs glyph bitmaps that are not cached yet.
- **Connection form, `--postgres-connections`**, 4 cases at 200 pairs: +0.7% to
  +4.9%, all inconclusive; the smaller batches ranged from -23.8% to +15.5%.
- **Clicks, `--native-clicks`**, 200 pairs: `click/connections` -7.4% (0.3003 to
  0.2779 ms) and `click/editor` -6.9% (0.0511 to 0.0476 ms), both inconclusive.
  `click/editor` read +9.4%, +13.2% and +23.4% in batches of 5, 40 and 40 pairs.
- **`--pending-rows` cannot complete on either revision.** The candidate-only
  `pending_row_reopen_frame_benchmark` panics at `src/insert_row_benchmark.rs:55`
  (the double-click does not reopen the row), and it panics the same way on the
  base binary: an existing fixture failure, not a change in this branch. The
  script stopped without a result file. Measured directly from that run's
  binaries at 40 pairs, `grid/pending/idle` read -7.6% and `grid/pending/editing`
  -2.6%, both inconclusive, and the candidate-only `grid/pending/navigation` was
  0.2120 / 0.3321 / 0.4008 / 0.4534 ms.

No comparable case shows a repeatable p95 increase above 10%. That is the limit
of the claim: most microsecond-scale cases are **inconclusive, not passes**, and
this is not an overall performance pass. Raw samples, logs and per-batch tables
are kept with the run outside the repository.

Not measured: native input-to-present timing, frame intervals and missed frames;
60 and 120 Hz; GPU and compositor; multiple monitors, mixed DPI, monitor
disconnect and reconnect; window moving, snapping and tiling; macOS and Windows.
These are CPU layout and tessellation figures from a headless egui context on one
Linux machine. The app was not run.

#### Measured again at the new tip (2026-12-25)

Candidate `2a5ef44baa6c16f46d6534e6674f056880fe4d8d` against the same base
`74926d933b5b423f2852dfc50a7b641505bbda94`, measured on 2026-12-25 between 07:53 and
10:11 (+08:00) with a clean working tree. The branch had moved 33 commits since the
block above and code drawn on every frame had changed (the tab strip, the sidebar
rows, the connection strip, the saved-connection rows, the connection form and the
toolbar's Settings menu), so every suite was run again. Machine, toolchain, profile,
scale, fixtures, sample counts and the `mise` shim are as above, and the script was
not edited.

Six script runs of five pairs each: the default suite; `--connection-shell
--workspace-tabs --connection-list`; `--connection-activity`;
`--postgres-connections`; `--native-clicks`; and `--grid-selection --cell-editor
--query-editor`. Each run's two binaries were then measured again as before, through
the script's own `measure`, `parse_output` and `compare`: 40 pairs of every suite, a
second 40 for the tab strip and the list, 100 for the default suite with the grid
and query-editor cases, and 200 for the toolbar, the connection form and clicks. The
script run with `--pending-rows` was not repeated:
`pending_row_reopen_frame_benchmark` still panics at
`src/insert_row_benchmark.rs:55` on both binaries. The pending-row comparison was
measured directly instead, 40 pairs. No workload covers the rebuilt welcome and
"Select a connection" screens; they were not measured.

Machine state. Nothing else compiled during a measurement and the browser of the
first run was idle; the desktop session held about a fifth of one core. Two
exceptions: another program's test suite kept four processes at about 95% of a core
each during the five pairs of the `--native-clicks` script run, and a handful of
short-lived processes ran at about 10% of a core each during the second 40-pair
batch of the tab strip and the list.

**An idle machine made the microsecond-scale cases noisy in a different way, so most
standard batches are again inconclusive, not passes.** The governor is `schedutil`.
With nothing else running the cores sit at the low clock, and a benchmark process
that lasts a few milliseconds, or sleeps while its fixture sets up a worker, runs
part or all of a case there. The same binary then gives a per-run p50 in two or
three clear steps, the slowest about three times the fastest, on both revisions. A
check with the transaction-toolbar benchmark, 30 runs per binary: with one
idle-priority busy loop on every logical CPU the range of per-run p50 fell from more
than 3× to at most 1.2× on both binaries, and the middle half of the runs to within
3%. Each suite was therefore also measured for 40 pairs with the clock held up that
way, both revisions under the same load. Those batches are a supplement taken under
an artificial load, and their absolute times are about one and a half times the
standard ones because every core's second thread is busy; they compare the two
revisions with each other and nothing else. The tables give the standard batch first
and the held-clock result in the last column.

Tab strip and saved-connection list, 40 pairs (median of per-run CPU milliseconds,
p50 / p95 / p99 / max):

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `connections/list/20/idle` | 0.1509 / 0.2948 / 0.4389 / 0.4756 | 0.1412 / 0.2442 / 0.4349 / 0.4676 | -17.1% · inconclusive | -9.7% · pass |
| `connections/list/20/scroll` | 0.1591 / 0.1937 / 0.2111 / 0.2212 | 0.1522 / 0.1866 / 0.2233 / 0.2389 | -3.7% · pass | -8.9% · pass |
| `connections/list/20/search` | 0.0557 / 0.1854 / 0.2607 / 0.2687 | 0.0558 / 0.1739 / 0.2218 / 0.2441 | -6.2% · pass | -8.3% · pass |
| `connections/list/200/idle` | 0.6174 / 0.7900 / 1.0840 / 1.2643 | 0.4289 / 0.5226 / 0.6788 / 0.8584 | -33.8% · inconclusive | -32.4% · pass |
| `connections/list/200/scroll` | 0.6365 / 0.8137 / 1.1025 / 1.2477 | 0.4464 / 0.5583 / 0.7142 / 0.9746 | -31.4% · inconclusive | -29.2% · pass |
| `connections/list/200/search` | 0.3728 / 0.7858 / 1.2214 / 1.3272 | 0.2592 / 0.4971 / 0.5694 / 0.6436 | -36.7% · inconclusive | -36.6% · pass |
| `connections/list/2000/idle` | 7.5022 / 9.2974 / 10.2102 / 10.9061 | 4.2337 / 5.2938 / 6.0320 / 6.4070 | -43.1% · pass | -44.5% · pass |
| `connections/list/2000/scroll` | 7.6255 / 9.3962 / 10.4476 / 10.8558 | 4.0913 / 5.1000 / 5.7396 / 6.2233 | -45.7% · pass | -44.1% · pass |
| `connections/list/2000/search` | 1.0299 / 8.7499 / 12.0113 / 12.7002 | 0.4302 / 4.3873 / 5.1700 / 5.3331 | -49.9% · pass | -48.5% · pass |
| `tabs/strip/300/idle` | 0.6264 / 0.8027 / 1.0661 / 1.2367 | 0.0731 / 0.0821 / 0.0955 / 0.1115 | -89.8% · inconclusive | -91.0% · pass |
| `tabs/strip/300/switch` | 0.6265 / 0.7870 / 1.0185 / 1.2530 | 0.0843 / 0.1041 / 0.1229 / 0.1398 | -86.8% · inconclusive | -89.0% · pass |
| `tabs/strip/8/idle` | 0.1016 / 0.1981 / 0.2366 / 0.2516 | 0.0695 / 0.2011 / 0.2348 / 0.2568 | +1.5% · inconclusive | +3.5% · pass |
| `tabs/strip/8/switch` | 0.0560 / 0.0728 / 0.0843 / 0.0975 | 0.0612 / 0.0769 / 0.0903 / 0.1059 | +5.6% · inconclusive | +4.7% · pass |

A second standard 40-pair batch read -19.1%, -2.1% and -6.0% for the 20-row list,
-30.1%, -29.5% and -36.3% for 200 rows, -46.2%, -46.2% and -52.4% for 2,000 rows,
-90.7% and -88.1% for 300 tabs, and -8.3% and -0.6% for 8 tabs. The gains of the
first measurement are kept. The 2,000-row list still costs 5.2938 ms at p95 at rest
on the candidate; it is still not virtualized.

Candidate-only cases from the same 40 standard runs, 160 samples each; absolute
costs with no baseline:

| Case | p50 / p95 / p99 / max, median of runs | Worst run maximum |
| --- | --- | ---: |
| `shell/strip/12-open/210-saved` | 0.0447 / 0.0525 / 0.0583 / 0.0643 | 0.3325 |
| `shell/strip/2-open/30-saved` | 0.0351 / 0.0474 / 0.0645 / 0.0753 | 0.3093 |
| `shell/switcher/12-open/210-saved` | 0.1999 / 0.2520 / 0.2874 / 0.3084 | 0.9407 |
| `shell/switcher/2-open/30-saved` | 0.1199 / 0.1660 / 0.3579 / 1.0258 | 3.5460 |
| `shell/window/1-connections/idle` | 0.6619 / 0.8731 / 1.1805 / 1.3485 | 2.1294 |
| `shell/window/8-connections/idle` | 0.7043 / 0.9926 / 1.2555 / 1.4419 | 2.0783 |
| `shell/window/8-connections/switch` | 0.8036 / 1.0774 / 1.3958 / 1.5633 | 2.1396 |
| `tabs/list/300` | 0.1051 / 0.1285 / 0.1946 / 0.2115 | 0.8559 |

Default suite with `--grid-selection --cell-editor --query-editor`, 100 pairs. Where
the last column has two results, the first is from the default suite's own binaries
and the second from this run's:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `grid/cell-entry` | 0.0122 / 0.0188 / 0.0310 / 0.0389 | 0.0122 / 0.0207 / 0.0328 / 0.0426 | +10.0% · inconclusive | -3.0% · pass |
| `grid/horizontal mouse/layout` | 0.6519 / 0.9469 / 1.1346 / 1.2868 | 0.6600 / 0.9560 / 1.1791 / 1.3135 | +1.0% · inconclusive | +0.4% · pass; +2.0% · pass |
| `grid/horizontal mouse/tessellation` | 0.1470 / 0.2934 / 0.3909 / 0.4779 | 0.1451 / 0.2834 / 0.3893 / 0.4884 | -3.4% · inconclusive | -0.9% · pass; +0.5% · pass |
| `grid/horizontal mouse/wheel_layout` | 0.6620 / 0.9318 / 1.0398 / 1.0398 | 0.6590 / 0.9483 / 1.0836 / 1.0836 | +1.8% · inconclusive | +0.8% · pass; +2.1% · pass |
| `grid/horizontal precise/layout` | 0.6462 / 0.9295 / 1.1448 / 1.2897 | 0.6612 / 0.9277 / 1.1405 / 1.2391 | -0.2% · inconclusive | -0.1% · pass; +4.9% · pass |
| `grid/horizontal precise/tessellation` | 0.1458 / 0.2892 / 0.3949 / 0.5090 | 0.1425 / 0.2800 / 0.3822 / 0.4930 | -3.2% · inconclusive | -2.3% · pass; -0.1% · pass |
| `grid/horizontal precise/wheel_layout` | 0.6462 / 0.9295 / 1.1448 / 1.2897 | 0.6612 / 0.9277 / 1.1405 / 1.2391 | -0.2% · inconclusive | -0.1% · pass; +4.9% · pass |
| `grid/selected-cell-edit/false` | 0.0829 / 0.1430 / 0.1710 / 0.1895 | 0.0687 / 0.1324 / 0.1602 / 0.1813 | -7.4% · inconclusive | +0.5% · pass |
| `grid/selected-cell-edit/true` | 0.0463 / 0.0618 / 0.0725 / 0.0904 | 0.0475 / 0.0580 / 0.0690 / 0.0829 | -6.2% · inconclusive | +0.6% · pass |
| `grid/selection/row-tail-click` | 0.2236 / 0.2846 / 0.3716 / 0.4742 | 0.2280 / 0.2849 / 0.3808 / 0.4512 | +0.1% · pass | +1.4% · pass |
| `grid/selection/select-all` | 0.2222 / 0.2839 / 0.3560 / 0.4222 | 0.2261 / 0.2853 / 0.3673 / 0.4462 | +0.5% · pass | +1.6% · pass |
| `grid/vertical mouse/layout` | 0.6626 / 0.9005 / 1.2163 / 1.3352 | 0.6792 / 0.9314 / 1.1984 / 1.3023 | +3.4% · pass | +0.6% · pass; +1.1% · pass |
| `grid/vertical mouse/tessellation` | 0.1404 / 0.2732 / 0.3910 / 0.4913 | 0.1387 / 0.2838 / 0.3954 / 0.5019 | +3.9% · inconclusive | +1.6% · pass; +1.0% · pass |
| `grid/vertical mouse/wheel_layout` | 0.6784 / 0.9870 / 1.2372 / 1.2372 | 0.6885 / 0.9876 / 1.2453 / 1.2453 | +0.1% · inconclusive | +3.3% · pass; +3.0% · pass |
| `grid/vertical precise/layout` | 0.6591 / 0.9067 / 1.1216 / 1.2331 | 0.6725 / 0.9068 / 1.1067 / 1.2413 | +0.0% · inconclusive | +1.2% · pass; +1.3% · pass |
| `grid/vertical precise/tessellation` | 0.1389 / 0.2749 / 0.3662 / 0.4834 | 0.1398 / 0.2746 / 0.3748 / 0.4949 | -0.1% · inconclusive | -1.9% · inconclusive; +3.2% · pass |
| `grid/vertical precise/wheel_layout` | 0.6591 / 0.9067 / 1.1216 / 1.2331 | 0.6725 / 0.9068 / 1.1067 / 1.2413 | +0.0% · inconclusive | +1.2% · pass; +1.3% · pass |
| `query/editor-history` | 0.9222 / 1.1305 / 1.4511 / 1.5439 | 0.9198 / 1.1558 / 1.4558 / 1.5714 | +2.2% · inconclusive | +4.3% · inconclusive |
| `query/editor-results/0/1280` | 0.1039 / 0.1949 / 0.3246 / 0.7388 | 0.1079 / 0.1944 / 0.3179 / 0.7073 | -0.3% · inconclusive | +4.0% · pass |
| `query/editor-results/128/760` | 0.1406 / 0.1972 / 0.2308 / 0.3286 | 0.1443 / 0.2002 / 0.2414 / 0.3303 | +1.5% · inconclusive | +3.3% · pass |
| `query/editor-results/4/1280` | 0.1293 / 0.1898 / 0.2417 / 0.3312 | 0.1336 / 0.1915 / 0.2420 / 0.3321 | +0.9% · inconclusive | +3.3% · pass |
| `query/editor-results/4/500` | 0.1306 / 0.1878 / 0.2295 / 0.3294 | 0.1349 / 0.1925 / 0.2192 / 0.3258 | +2.5% · inconclusive | +3.3% · pass |
| `sidebar/20` | 0.1161 / 0.2067 / 0.2451 / 0.2451 | 0.0946 / 0.1844 / 0.2350 / 0.2350 | -10.8% · inconclusive | +3.1% · pass; +2.5% · pass |
| `sidebar/200` | 0.0987 / 0.1327 / 0.1705 / 0.1705 | 0.1129 / 0.1326 / 0.1687 / 0.1687 | -0.1% · inconclusive | +4.4% · pass; +3.5% · pass |
| `sidebar/2000` | 0.1399 / 0.1609 / 0.2147 / 0.2147 | 0.1452 / 0.1640 / 0.1997 / 0.1997 | +2.0% · inconclusive | +1.7% · inconclusive; +3.0% · pass |
| `workspace/12/false` | 0.7444 / 1.0685 / 1.4781 / 1.4781 | 0.7629 / 1.1218 / 1.4966 / 1.4966 | +5.0% · inconclusive | +3.7% · pass; -2.0% · pass |
| `workspace/12/true` | 0.8711 / 1.2248 / 1.6514 / 1.6514 | 0.8957 / 1.2653 / 1.7454 / 1.7454 | +3.3% · inconclusive | +2.5% · pass; -1.7% · pass |
| `workspace/120/false` | 1.0036 / 1.4091 / 1.8962 / 1.8962 | 1.0178 / 1.4574 / 1.8953 / 1.8953 | +3.4% · inconclusive | +0.8% · pass; +1.9% · pass |
| `workspace/120/true` | 1.3237 / 1.8363 / 2.2704 / 2.2704 | 1.3228 / 1.8446 / 2.2683 / 2.2683 | +0.5% · inconclusive | -1.7% · pass; -1.6% · pass |

Toolbar, `--connection-activity`, 200 pairs:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `connection/activity/1280/false/false` | 0.0418 / 0.0516 / 0.0616 / 0.0678 | 0.0325 / 0.0408 / 0.0493 / 0.0549 | -20.9% · inconclusive | -21.9% · pass |
| `connection/activity/1280/false/true` | 0.0549 / 0.0741 / 0.0829 / 0.0905 | 0.0477 / 0.0678 / 0.0775 / 0.0862 | -8.4% · inconclusive | -11.6% · pass |
| `connection/activity/1280/true/false` | 0.0420 / 0.0543 / 0.0627 / 0.0696 | 0.0326 / 0.0418 / 0.0503 / 0.0553 | -23.1% · inconclusive | -20.8% · pass |
| `connection/activity/1280/true/true` | 0.0552 / 0.0748 / 0.0835 / 0.0917 | 0.0480 / 0.0683 / 0.0790 / 0.0867 | -8.7% · inconclusive | -12.9% · pass |
| `connection/activity/760/false/false` | 0.0416 / 0.0545 / 0.0623 / 0.0699 | 0.0326 / 0.0428 / 0.0507 / 0.0564 | -21.4% · inconclusive | -19.2% · pass |
| `connection/activity/760/false/true` | 0.0479 / 0.0646 / 0.0726 / 0.0815 | 0.0414 / 0.0576 / 0.0670 / 0.0759 | -10.7% · inconclusive | -8.0% · pass |
| `connection/activity/760/true/false` | 0.0758 / 0.1408 / 0.1650 / 0.1854 | 0.0686 / 0.1048 / 0.1296 / 0.1436 | -25.6% · inconclusive | -19.1% · pass |
| `connection/activity/760/true/true` | 0.0489 / 0.0675 / 0.0777 / 0.0930 | 0.0483 / 0.0617 / 0.0752 / 0.0858 | -8.6% · inconclusive | -10.8% · pass |
| `connection/transaction/1280/false/false` | 0.0680 / 0.0891 / 0.1100 / 0.1303 | 0.0824 / 0.1060 / 0.1264 / 0.1383 | +18.9% · inconclusive | -29.2% · pass |
| `connection/transaction/1280/false/true` | 0.0593 / 0.0931 / 0.1147 / 0.1380 | 0.0849 / 0.1140 / 0.1360 / 0.1492 | +22.5% · inconclusive | -28.7% · pass |
| `connection/transaction/1280/true/false` | 0.0761 / 0.0904 / 0.1118 / 0.1319 | 0.0837 / 0.1080 / 0.1282 / 0.1409 | +19.6% · inconclusive | -30.8% · pass |
| `connection/transaction/1280/true/true` | 0.0798 / 0.1065 / 0.1343 / 0.1587 | 0.0864 / 0.1184 / 0.1403 / 0.1532 | +11.2% · inconclusive | -28.6% · pass |
| `connection/transaction/500/false/false` | 0.0449 / 0.0617 / 0.0758 / 0.0872 | 0.0403 / 0.0553 / 0.0681 / 0.0812 | -10.4% · inconclusive | -9.5% · pass |
| `connection/transaction/500/false/true` | 0.0451 / 0.0620 / 0.0780 / 0.0878 | 0.0400 / 0.0549 / 0.0670 / 0.0794 | -11.4% · inconclusive | -9.5% · pass |
| `connection/transaction/500/true/false` | 0.0447 / 0.0621 / 0.0763 / 0.0898 | 0.0399 / 0.0558 / 0.0680 / 0.0784 | -10.2% · inconclusive | -11.1% · pass |
| `connection/transaction/500/true/true` | 0.0449 / 0.0619 / 0.0779 / 0.0896 | 0.0403 / 0.0559 / 0.0675 / 0.0816 | -9.7% · inconclusive | -17.4% · pass |
| `connection/transaction/760/false/false` | 0.0539 / 0.0784 / 0.0940 / 0.1202 | 0.0840 / 0.1098 / 0.1344 / 0.1469 | +40.0% · inconclusive | -30.4% · pass |
| `connection/transaction/760/false/true` | 0.0544 / 0.0798 / 0.1002 / 0.1183 | 0.0871 / 0.1213 / 0.1461 / 0.1678 | +52.1% · inconclusive | -23.8% · pass |
| `connection/transaction/760/true/false` | 0.1312 / 0.1659 / 0.2029 / 0.2205 | 0.0849 / 0.1137 / 0.1383 / 0.1561 | -31.5% · inconclusive | -29.1% · pass |
| `connection/transaction/760/true/true` | 0.1253 / 0.1616 / 0.1853 / 0.2008 | 0.0868 / 0.1211 / 0.1452 / 0.1636 | -25.0% · inconclusive | -23.4% · pass |

Connection form, `--postgres-connections`, 200 pairs:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `postgres/connection-profile/1100x760` | 0.1488 / 0.4167 / 0.4646 / 0.4993 | 0.1493 / 0.4291 / 0.4878 / 0.5288 | +3.0% · inconclusive | -0.5% · pass |
| `postgres/connection-profile/780x600` | 0.1305 / 0.1713 / 0.2152 / 0.2479 | 0.1259 / 0.1658 / 0.2165 / 0.2364 | -3.2% · inconclusive | -0.6% · pass |
| `postgres/tls-menu/1100x760` | 0.1482 / 0.4649 / 0.5139 / 0.5578 | 0.1510 / 0.4739 / 0.5127 / 0.5574 | +2.0% · inconclusive | +2.3% · pass |
| `postgres/tls-menu/780x600` | 0.1434 / 0.1828 / 0.2300 / 0.2901 | 0.1446 / 0.1823 / 0.2182 / 0.2431 | -0.3% · inconclusive | +1.6% · pass |

Clicks, `--native-clicks`, 200 pairs:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `click/connections` | 0.1757 / 0.2188 / 0.2754 / 0.3415 | 0.1671 / 0.2113 / 0.2778 / 0.3077 | -3.4% · inconclusive | -4.9% · pass |
| `click/editor` | 0.0697 / 0.0957 / 0.1143 / 0.1267 | 0.0706 / 0.0974 / 0.1168 / 0.1291 | +1.8% · inconclusive | -1.3% · pass |

Pending rows, 40 pairs, measured directly:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `grid/pending/editing` | 0.2448 / 0.2973 / 0.3768 / 0.4457 | 0.2427 / 0.2921 / 0.3315 / 0.3573 | -1.8% · inconclusive | +0.5% · pass |
| `grid/pending/idle` | 0.2366 / 0.3139 / 0.4750 / 0.6389 | 0.2370 / 0.3138 / 0.4561 / 0.6063 | -0.0% · inconclusive | +0.4% · pass |

The candidate-only `grid/pending/navigation` was 0.2034 / 0.2529 / 0.3163 / 0.3561
ms (worst run maximum 0.7238).

Cases above the line, and what was found:

- **Four transaction-toolbar cases read above +10% at p95 in both the 40-pair and
  the 200-pair standard batch, and two more at 200 pairs**:
  `connection/transaction/760/false/false` (+30.8%, +40.0%), `760/false/true`
  (+27.8%, +52.1%), `1280/true/false` (+16.5%, +19.6%) and `1280/true/true` (+16.6%,
  +11.2%); then `1280/false/false` (+1.2%, +18.9%) and `1280/false/true` (+4.7%,
  +22.5%). The script classes all of them inconclusive. The cause is the clock, not
  the code. Split by the speed each run got, the candidate's p50 is lower than the
  base's in all eight 760 and 1280 cases, by 18% to 37% in the 20 fastest runs of
  each side and by 26% to 33% in the 20 slowest. What differs is how often each side
  is slow: in those six cases the base is at the slow clock in 77 to 112 of 200 runs
  and the candidate in 134 to 158. With the clock held, all twenty toolbar cases
  pass, at -8.0% to -30.8%. Why the candidate is at the slow clock more often was
  not proven; the likely reason is that its frames need less CPU, so the governor
  raises the clock later.
- **One five-pair script run classed `query/editor-results/4/500` as a regression**
  (+23.7%, 0.1582 to 0.1958 ms, 4 of 5 pairs slower). The same two binaries read
  +3.0% at 40 pairs, +2.5% at 100 pairs and +3.3% (pass) with the clock held. The
  other query-editor cases read up to +44.7% in that five-pair run and +17.5% at 40
  pairs, -0.3% to +1.5% at 100 pairs, and +3.3% to +4.0% (pass) with the clock held.
  Not repeatable above the line; a small steady rise remains.
- `sidebar/20` read +44.0% and +23.8% in the two five-pair runs, -0.8% and +24.1% at
  40 pairs, -10.8% at 100 pairs, and +3.1% and +2.5% (pass) with the clock held. It
  is the first case of its process, where the clock is still rising.
- Read above the line in a single batch only: `grid/cell-entry` (+13.7% at 5 pairs,
  -29.5% at 40, +10.0% at 100, -3.0% held), `sidebar/2000`, `workspace/120/false`,
  `grid/selected-cell-edit/true`, `grid/horizontal precise/tessellation`,
  `connection/transaction/500/false/false` and `500/false/true`, `click/connections`
  (+12.4% in the five-pair run that shared the machine with the test suite), and
  `postgres/connection-profile/1100x760` and `postgres/tls-menu/1100x760` (+191.9%
  and +101.5% at 5 pairs; +0.2% and +0.9% at 40; +3.0% and +2.0% at 200).

With the clock held, the 70 comparable cases gave 89 verdicts (the 19 default cases
were measured with two sets of binaries): 86 pass, 3 inconclusive (`grid/vertical
precise/tessellation` and `sidebar/2000` in one of their two batches,
`query/editor-history`), no regression, and no p95 rise above 4.9%. The steady rises
in those batches are small: the sidebar +1.7% to +4.4%, the query editor +3.3% to
+4.3%, the 8-tab strip +3.5% and +4.7%.

First frames and frames after idle, medians over the runs of a batch; the script
does not class these. The first frame of the 300-tab strip fell from 2.5048 to
1.0493 ms at rest and from 1.8322 to 0.9202 ms switching, and its first frame after
idle from 0.6260 to 0.0724 ms and from 0.6241 to 0.0962 ms (40 standard pairs). With
8 tabs the first frame read +3% and +24% at rest in the two standard batches and -4%
with the clock held (1.9940 to 1.9189 ms), and +5%, +1% and +2% switching; the first
frame after idle read +1% and +2% with the clock held (0.0840 to 0.0850 and 0.0846
to 0.0860 ms). The busy toolbar's first frame after idle, clock held, rose from
0.1066 to 0.1101 and 0.1085 ms at 1280 (+3%, +2%) and from 0.0927 to 0.1002 and from
0.0922 to 0.0975 ms at 760 (+8%, +6%); the busy transaction toolbar's at 760 rose
from 0.0679 to 0.0699 and from 0.0675 to 0.0700 ms (+3%, +4%), the layout difference
described above. In the standard 200-pair batch that frame read 0.0548 to 0.1274 ms
and 0.1257 to 0.1262 ms, which is the clock again.

The claim, and its limit: no comparable case shows a p95 rise that survives a fair
comparison, and the large gains of the first measurement are kept. Taken the
standard way most cases are **inconclusive, not passes**, six toolbar cases read
above the line at 200 pairs for a reason that is in the measurement, and the
held-clock batches that clear them were taken under an artificial load. This is not
an overall performance pass. Raw samples, logs and per-batch tables are kept with
the run outside the repository.

Not measured: native input-to-present timing, frame intervals and missed frames; 60
and 120 Hz; GPU and compositor; multiple monitors, mixed DPI, monitor disconnect and
reconnect; window moving, snapping and tiling; macOS and Windows; the welcome and
"Select a connection" screens. These are CPU layout and tessellation figures from a
headless egui context on one Linux machine. The app was not run.

#### Measured a third time (2026-12-26)

Candidate `1e9af4c76ce1b0b6ce62e7c8e1830055c9d6c593` against the same base
`74926d933b5b423f2852dfc50a7b641505bbda94`, measured between 2026-12-25 23:07 and
2026-12-26 01:28 (+08:00) with a clean working tree. Since the block above the tab
strip (fixed-width tabs with icons, one order, dragging, an unsaved dot), the
toolbar, the connection strip and switcher, the grid footer, where unsaved changes
are kept and the safe-mode button had all changed, so every suite was run again.
Machine, toolchain, profile, scale, fixtures, sample counts and the `mise` shim are
as above, and the script was not edited.

Seven script runs of five pairs each: the default suite; `--connection-shell
--workspace-tabs --connection-list`; `--connection-activity`;
`--postgres-connections`; `--native-clicks`; `--grid-selection --cell-editor
--query-editor`; and `--query-protection`, added because the safe-mode button
changed. All seven ended inconclusive; none returned a regression verdict. Each
run's two binaries were then measured again through the script's own `measure`,
`parse_output` and `compare`: 40 pairs of every suite, a second 40 for the tab strip
and the list, 100 for the default suite with the grid and query-editor cases, 200
for the toolbar, the connection form, clicks and query protection, and 40 pairs of
every suite with the clock held up as described above. The script run with
`--pending-rows` was again left out: `pending_row_reopen_frame_benchmark` still
panics at `src/insert_row_benchmark.rs:55` on both binaries. The pending-row
comparison was measured directly, 40 pairs. Still not covered by any workload: the
welcome and "Select a connection" screens and tab dragging.

Machine state: quiet. Nothing else compiled during a measurement, the desktop
session held about a sixth of one core, and no other heavy process ran through a
batch. **The idle machine's clock noise is as described above, so most standard
batches are again inconclusive, not passes.** The tables give the largest standard
batch first and the held-clock result in the last column; the held-clock batches are
a supplement under an artificial load and compare the two revisions with each other
only.

Tab strip and saved-connection list, 40 pairs (median of per-run CPU milliseconds,
p50 / p95 / p99 / max). The 8-tab cases draw no all-tabs button on the candidate,
where the base draws one:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `connections/list/20/idle` | 0.1499 / 0.2453 / 0.3962 / 0.4726 | 0.1385 / 0.2551 / 0.3745 / 0.4268 | +4.0% · inconclusive | -7.0% · pass |
| `connections/list/20/scroll` | 0.1581 / 0.1899 / 0.2370 / 0.2689 | 0.1521 / 0.1824 / 0.1986 / 0.2409 | -4.0% · inconclusive | -4.1% · pass |
| `connections/list/20/search` | 0.0540 / 0.1626 / 0.2212 / 0.2364 | 0.0511 / 0.1557 / 0.1886 / 0.2005 | -4.2% · pass | -7.7% · pass |
| `connections/list/200/idle` | 0.6125 / 0.7337 / 0.8582 / 1.0935 | 0.4252 / 0.5108 / 0.5617 / 0.8010 | -30.4% · pass | -33.2% · pass |
| `connections/list/200/scroll` | 0.6288 / 0.7557 / 0.9179 / 1.1075 | 0.4434 / 0.5291 / 0.6184 / 0.8157 | -30.0% · pass | -30.1% · pass |
| `connections/list/200/search` | 0.3732 / 0.7528 / 1.1206 / 1.2707 | 0.2573 / 0.4848 / 0.5545 / 0.6315 | -35.6% · inconclusive | -31.4% · pass |
| `connections/list/2000/idle` | 7.7120 / 9.2463 / 10.2005 / 10.8117 | 4.0024 / 4.6802 / 5.1469 / 5.3683 | -49.4% · pass | -42.8% · pass |
| `connections/list/2000/scroll` | 7.5492 / 8.9407 / 9.7528 / 10.2980 | 3.8595 / 4.5494 / 5.1616 / 5.5717 | -49.1% · pass | -42.6% · pass |
| `connections/list/2000/search` | 0.9992 / 8.4795 / 11.6850 / 12.1956 | 0.4207 / 4.0329 / 4.4798 / 4.6284 | -52.4% · pass | -48.2% · pass |
| `tabs/strip/300/idle` | 0.6180 / 0.7377 / 0.8985 / 1.0864 | 0.0651 / 0.0816 / 0.0932 / 0.1025 | -88.9% · pass | -89.5% · pass |
| `tabs/strip/300/switch` | 0.6220 / 0.7432 / 0.9647 / 1.0818 | 0.0783 / 0.0967 / 0.1097 / 0.1199 | -87.0% · pass | -87.3% · pass |
| `tabs/strip/8/idle` | 0.0645 / 0.1985 / 0.2253 / 0.2433 | 0.0700 / 0.1902 / 0.2126 / 0.2261 | -4.2% · inconclusive | -0.2% · pass |
| `tabs/strip/8/switch` | 0.0559 / 0.0697 / 0.0800 / 0.0868 | 0.0587 / 0.0740 / 0.0850 / 0.0925 | +6.1% · pass | +0.8% · pass |

A second standard 40-pair batch read -21.9%, -8.0% and -13.1% for the 20-row list,
-29.8%, -29.4% and -35.1% for 200 rows, -47.7%, -47.3% and -51.0% for 2,000 rows,
-89.7% and -88.2% for 300 tabs, and -2.6% and +7.0% for 8 tabs. The gains of the two
earlier measurements hold with the new tab look and the opened-order strip. The
2,000-row list still costs 4.6802 ms at p95 at rest on the candidate; it is still
not virtualized.

Candidate-only cases from the same 40 standard runs, 160 samples each; absolute
costs with no baseline. The `shell/window` cases are not comparable with the blocks
above: a connection now opens on an empty SQL editor instead of loading its first
table, so the fixture's window draws no grid.

| Case | p50 / p95 / p99 / max, median of runs | Worst run maximum |
| --- | --- | ---: |
| `shell/strip/2-open/30-saved` | 0.0258 / 0.0338 / 0.0473 / 0.0554 | 0.2237 |
| `shell/switcher/2-open/30-saved` | 0.1179 / 0.1465 / 0.2154 / 1.0209 | 4.7353 |
| `shell/strip/12-open/210-saved` | 0.0395 / 0.0500 / 0.0584 / 0.0640 | 0.2870 |
| `shell/switcher/12-open/210-saved` | 0.2015 / 0.2502 / 0.2721 / 0.3188 | 0.6751 |
| `shell/window/1-connections/idle` | 0.1515 / 0.1843 / 0.2088 / 0.2308 | 0.6998 |
| `shell/window/8-connections/idle` | 0.1717 / 0.2017 / 0.2206 / 0.2530 | 0.7315 |
| `shell/window/8-connections/switch` | 0.1669 / 0.2019 / 0.2277 / 0.2648 | 0.7366 |
| `tabs/list/300` | 0.1066 / 0.1296 / 0.1411 / 0.1530 | 0.4938 |
| `tabs/unsaved/300/switch` | 0.0829 / 0.1029 / 0.1232 / 0.1271 | 0.5486 |

Three manual, ignored benchmarks, run by name on the candidate's binary, 40 runs
each, 160 samples per case; no baseline exists. All three ran and printed results.
`title_bar_toolbar_frame_benchmark` draws the toolbar as the window's title bar at
960, 1280 and 2560 points wide, idle and busy;
`connection_strip_drag_frame_benchmark` carries a tile along the strip with 2 and 12
connections open; `table_footer_staged_changes_frame_benchmark` draws the table
workspace with no staged changes, with 12 in the footer at 1280 points, and with 12
in their own row at 640 points. The first title-bar case is the first case of its
process, where the clock is still rising; with the clock held the six title-bar
cases read 0.0458 to 0.0460 ms at p50 idle and 0.0592 to 0.0624 ms busy.

| Case | p50 / p95 / p99 / max, median of runs | Worst run maximum |
| --- | --- | ---: |
| `titlebar/toolbar/960/false` | 0.0737 / 0.1066 / 0.1404 / 0.1531 | 0.3662 |
| `titlebar/toolbar/960/true` | 0.0461 / 0.0613 / 0.0774 / 0.0954 | 0.5647 |
| `titlebar/toolbar/1280/false` | 0.0311 / 0.0364 / 0.0455 / 0.0496 | 0.3500 |
| `titlebar/toolbar/1280/true` | 0.0407 / 0.0511 / 0.0635 / 0.0731 | 0.1934 |
| `titlebar/toolbar/2560/false` | 0.0310 / 0.0397 / 0.0465 / 0.0526 | 0.3215 |
| `titlebar/toolbar/2560/true` | 0.0418 / 0.0581 / 0.0713 / 0.0777 | 0.3274 |
| `shell/strip-drag/2-open` | 0.0257 / 0.0320 / 0.0458 / 0.0662 | 0.1538 |
| `shell/strip-drag/12-open` | 0.0408 / 0.0557 / 0.0857 / 0.1326 | 0.8782 |
| `footer/staged/none` | 0.0385 / 0.0543 / 0.0719 / 0.0868 | 0.2961 |
| `footer/staged/footer` | 0.0374 / 0.0493 / 0.0650 / 0.0712 | 0.4457 |
| `footer/staged/row` | 0.0466 / 0.0584 / 0.0739 / 0.0789 | 0.3079 |

Default suite with `--grid-selection --cell-editor --query-editor`, 100 pairs. Where
the last column has two results, the first is from the default suite's own binaries
and the second from this run's:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `grid/cell-entry` | 0.0125 / 0.0199 / 0.0323 / 0.0415 | 0.0125 / 0.0197 / 0.0279 / 0.0412 | -1.2% · inconclusive | -0.8% · pass |
| `grid/horizontal mouse/layout` | 0.6264 / 0.8168 / 0.9727 / 1.0923 | 0.6450 / 0.8422 / 1.0270 / 1.1344 | +3.1% · pass | +3.9% · pass; +2.9% · pass |
| `grid/horizontal mouse/tessellation` | 0.1325 / 0.2315 / 0.3110 / 0.3877 | 0.1304 / 0.2382 / 0.3219 / 0.4021 | +2.9% · pass | +0.7% · pass; -0.0% · pass |
| `grid/horizontal mouse/wheel_layout` | 0.6165 / 0.8070 / 0.9311 / 0.9311 | 0.6374 / 0.8575 / 0.9574 / 0.9574 | +6.3% · pass | +3.8% · pass; +4.0% · pass |
| `grid/horizontal precise/layout` | 0.6249 / 0.8243 / 0.9959 / 1.1107 | 0.6482 / 0.8538 / 1.0350 / 1.1256 | +3.6% · pass | +3.7% · pass; +3.1% · pass |
| `grid/horizontal precise/tessellation` | 0.1330 / 0.2395 / 0.3223 / 0.4034 | 0.1324 / 0.2373 / 0.3167 / 0.3888 | -0.9% · inconclusive | +0.4% · pass; -3.2% · pass |
| `grid/horizontal precise/wheel_layout` | 0.6249 / 0.8243 / 0.9959 / 1.1107 | 0.6482 / 0.8538 / 1.0350 / 1.1256 | +3.6% · pass | +3.7% · pass; +3.1% · pass |
| `grid/selected-cell-edit/false` | 0.1018 / 0.1440 / 0.1697 / 0.1885 | 0.1039 / 0.1468 / 0.1681 / 0.1870 | +2.0% · inconclusive | -0.4% · pass |
| `grid/selected-cell-edit/true` | 0.0408 / 0.0539 / 0.0628 / 0.0710 | 0.0419 / 0.0560 / 0.0655 / 0.0803 | +3.8% · inconclusive | +0.2% · pass |
| `grid/selection/row-tail-click` | 0.2223 / 0.2700 / 0.3385 / 0.4000 | 0.2229 / 0.2685 / 0.3114 / 0.3694 | -0.5% · pass | +0.6% · pass |
| `grid/selection/select-all` | 0.2202 / 0.2692 / 0.3365 / 0.4026 | 0.2222 / 0.2662 / 0.3161 / 0.3937 | -1.1% · pass | +0.7% · pass |
| `grid/vertical mouse/layout` | 0.6473 / 0.8102 / 1.0287 / 1.2309 | 0.6707 / 0.8283 / 1.0202 / 1.1756 | +2.2% · pass | +1.9% · pass; +4.5% · pass |
| `grid/vertical mouse/tessellation` | 0.1297 / 0.2275 / 0.3013 / 0.3737 | 0.1294 / 0.2351 / 0.3176 / 0.4208 | +3.3% · inconclusive | -0.2% · pass; +5.8% · pass |
| `grid/vertical mouse/wheel_layout` | 0.6531 / 0.8319 / 1.0903 / 1.0903 | 0.6795 / 0.8505 / 0.9782 / 0.9782 | +2.2% · inconclusive | +2.5% · pass; +3.1% · pass |
| `grid/vertical precise/layout` | 0.6424 / 0.7999 / 0.9463 / 1.0875 | 0.6662 / 0.8208 / 0.9765 / 1.1120 | +2.6% · pass | +2.7% · pass; +3.7% · pass |
| `grid/vertical precise/tessellation` | 0.1287 / 0.2235 / 0.2995 / 0.4097 | 0.1267 / 0.2254 / 0.3071 / 0.3884 | +0.8% · inconclusive | +3.7% · pass; +2.2% · pass |
| `grid/vertical precise/wheel_layout` | 0.6424 / 0.7999 / 0.9463 / 1.0875 | 0.6662 / 0.8208 / 0.9765 / 1.1120 | +2.6% · pass | +2.7% · pass; +3.7% · pass |
| `query/editor-history` | 0.8969 / 1.0592 / 1.3182 / 1.3949 | 0.9039 / 1.0469 / 1.2713 / 1.4094 | -1.2% · pass | -3.3% · inconclusive |
| `query/editor-results/0/1280` | 0.1032 / 0.2775 / 0.3382 / 1.0399 | 0.1051 / 0.2325 / 0.3244 / 0.7928 | -16.2% · inconclusive | -0.2% · pass |
| `query/editor-results/128/760` | 0.1230 / 0.1883 / 0.2161 / 0.3115 | 0.1253 / 0.1784 / 0.2111 / 0.3182 | -5.3% · inconclusive | +1.0% · pass |
| `query/editor-results/4/1280` | 0.1112 / 0.1645 / 0.2003 / 0.3170 | 0.1137 / 0.1788 / 0.2258 / 0.3223 | +8.7% · inconclusive | +1.4% · pass |
| `query/editor-results/4/500` | 0.1136 / 0.1660 / 0.2033 / 0.3048 | 0.1152 / 0.1667 / 0.2022 / 0.3095 | +0.4% · inconclusive | +1.9% · pass |
| `sidebar/20` | 0.1213 / 0.2152 / 0.2493 / 0.2493 | 0.1186 / 0.2236 / 0.2656 / 0.2656 | +3.9% · inconclusive | +4.4% · pass; +4.9% · pass |
| `sidebar/200` | 0.0934 / 0.1160 / 0.1529 / 0.1529 | 0.0977 / 0.1233 / 0.1532 / 0.1532 | +6.3% · inconclusive | +4.0% · pass; +3.6% · pass |
| `sidebar/2000` | 0.1225 / 0.1532 / 0.1938 / 0.1938 | 0.1270 / 0.1556 / 0.1888 / 0.1888 | +1.6% · inconclusive | +3.6% · pass; +3.9% · pass |
| `workspace/12/false` | 0.7029 / 0.9169 / 1.2385 / 1.2385 | 0.7063 / 0.9331 / 1.2915 / 1.2915 | +1.8% · inconclusive | -0.8% · pass; +1.2% · pass |
| `workspace/12/true` | 0.8221 / 1.0923 / 1.4659 / 1.4659 | 0.8239 / 1.0884 / 1.4537 / 1.4537 | -0.4% · pass | +2.0% · pass; +0.6% · pass |
| `workspace/120/false` | 0.9577 / 1.2596 / 1.6529 / 1.6529 | 0.9749 / 1.2757 / 1.6591 / 1.6591 | +1.3% · pass | +0.7% · pass; -0.6% · pass |
| `workspace/120/true` | 1.2445 / 1.5983 / 2.0071 / 2.0071 | 1.2586 / 1.6005 / 2.0051 / 2.0051 | +0.1% · pass | +1.9% · pass; +2.6% · pass |

Toolbar, `--connection-activity`, 200 pairs. The fixtures call the toolbar with no
window host, so they measure the toolbar row, not the title bar:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `connection/activity/1280/false/false` | 0.0417 / 0.0509 / 0.0620 / 0.0678 | 0.0276 / 0.0310 / 0.0405 / 0.0472 | -39.0% · inconclusive | -32.3% · pass |
| `connection/activity/1280/false/true` | 0.0544 / 0.0700 / 0.0816 / 0.0893 | 0.0434 / 0.0563 / 0.0688 / 0.0794 | -19.6% · inconclusive | -16.0% · pass |
| `connection/activity/1280/true/false` | 0.0418 / 0.0501 / 0.0601 / 0.0676 | 0.0275 / 0.0313 / 0.0397 / 0.0447 | -37.5% · inconclusive | -31.4% · pass |
| `connection/activity/1280/true/true` | 0.0544 / 0.0682 / 0.0815 / 0.0881 | 0.0433 / 0.0535 / 0.0678 / 0.0782 | -21.5% · inconclusive | -17.1% · pass |
| `connection/activity/760/false/false` | 0.0414 / 0.0496 / 0.0585 / 0.0645 | 0.0275 / 0.0316 / 0.0406 / 0.0459 | -36.3% · inconclusive | -32.0% · pass |
| `connection/activity/760/false/true` | 0.0472 / 0.0587 / 0.0696 / 0.0768 | 0.0373 / 0.0470 / 0.0597 / 0.0647 | -20.0% · pass | -16.5% · pass |
| `connection/activity/760/true/false` | 0.0710 / 0.1362 / 0.1539 / 0.1672 | 0.0752 / 0.0983 / 0.1136 / 0.1261 | -27.8% · inconclusive | -33.2% · pass |
| `connection/activity/760/true/true` | 0.0476 / 0.0642 / 0.0743 / 0.0827 | 0.0380 / 0.0553 / 0.0691 / 0.0770 | -13.9% · inconclusive | -16.0% · pass |
| `connection/transaction/1280/false/false` | 0.0766 / 0.0912 / 0.1076 / 0.1192 | 0.0736 / 0.0943 / 0.1111 / 0.1259 | +3.4% · inconclusive | -38.9% · pass |
| `connection/transaction/1280/false/true` | 0.0718 / 0.0930 / 0.1208 / 0.1327 | 0.0764 / 0.1062 / 0.1271 / 0.1453 | +14.2% · inconclusive | -36.1% · pass |
| `connection/transaction/1280/true/false` | 0.0767 / 0.0906 / 0.1113 / 0.1282 | 0.0725 / 0.0936 / 0.1127 / 0.1267 | +3.3% · inconclusive | -38.8% · pass |
| `connection/transaction/1280/true/true` | 0.0815 / 0.1060 / 0.1272 / 0.1587 | 0.0759 / 0.1053 / 0.1237 / 0.1350 | -0.6% · inconclusive | -36.5% · pass |
| `connection/transaction/500/false/false` | 0.0451 / 0.0600 / 0.0723 / 0.0852 | 0.0407 / 0.0546 / 0.0660 / 0.0731 | -9.2% · inconclusive | -8.0% · pass |
| `connection/transaction/500/false/true` | 0.0450 / 0.0589 / 0.0702 / 0.0825 | 0.0406 / 0.0553 / 0.0660 / 0.0774 | -6.2% · inconclusive | -8.2% · pass |
| `connection/transaction/500/true/false` | 0.0447 / 0.0602 / 0.0751 / 0.0845 | 0.0405 / 0.0529 / 0.0629 / 0.0713 | -12.0% · inconclusive | -7.8% · pass |
| `connection/transaction/500/true/true` | 0.0448 / 0.0588 / 0.0707 / 0.0778 | 0.0404 / 0.0532 / 0.0637 / 0.0718 | -9.5% · inconclusive | -6.4% · pass |
| `connection/transaction/760/false/false` | 0.0601 / 0.0907 / 0.1105 / 0.1368 | 0.0723 / 0.0924 / 0.1053 / 0.1208 | +2.0% · inconclusive | -38.3% · pass |
| `connection/transaction/760/false/true` | 0.0553 / 0.0778 / 0.0989 / 0.1167 | 0.0770 / 0.1075 / 0.1280 / 0.1427 | +38.2% · inconclusive | -32.7% · pass |
| `connection/transaction/760/true/false` | 0.1387 / 0.1624 / 0.1972 / 0.2202 | 0.0723 / 0.0929 / 0.1106 / 0.1266 | -42.8% · inconclusive | -37.4% · pass |
| `connection/transaction/760/true/true` | 0.1271 / 0.1614 / 0.1919 / 0.2086 | 0.0770 / 0.1069 / 0.1274 / 0.1443 | -33.7% · inconclusive | -32.5% · pass |

Connection form, `--postgres-connections`, 200 pairs:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `postgres/connection-profile/1100x760` | 0.1325 / 0.4150 / 0.4547 / 0.5025 | 0.1333 / 0.4246 / 0.4596 / 0.5064 | +2.3% · inconclusive | +0.2% · pass |
| `postgres/connection-profile/780x600` | 0.1244 / 0.1639 / 0.1972 / 0.2173 | 0.1258 / 0.1559 / 0.1810 / 0.2031 | -4.9% · inconclusive | +0.6% · pass |
| `postgres/tls-menu/1100x760` | 0.1470 / 0.4653 / 0.5018 / 0.5478 | 0.1467 / 0.4708 / 0.4967 / 0.5413 | +1.2% · inconclusive | +2.6% · pass |
| `postgres/tls-menu/780x600` | 0.1420 / 0.1786 / 0.2060 / 0.2333 | 0.1447 / 0.1714 / 0.1903 / 0.2129 | -4.0% · inconclusive | +2.3% · pass |

Clicks, `--native-clicks`, 200 pairs:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `click/connections` | 0.1740 / 0.2143 / 0.2565 / 0.3227 | 0.1649 / 0.2034 / 0.2404 / 0.2684 | -5.1% · inconclusive | -4.3% · pass |
| `click/editor` | 0.0721 / 0.0973 / 0.1157 / 0.1295 | 0.0685 / 0.0917 / 0.1109 / 0.1228 | -5.8% · inconclusive | +0.3% · pass |

Query protection, `--query-protection`, 200 pairs:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `protection/menu` | 0.0156 / 0.0162 / 0.0235 / 0.0261 | 0.0155 / 0.0161 / 0.0232 / 0.0253 | -0.8% · inconclusive | -0.2% · pass |
| `protection/password` | 0.0402 / 0.0485 / 0.0622 / 0.0790 | 0.0400 / 0.0486 / 0.0613 / 0.0784 | +0.3% · inconclusive | +0.7% · pass |
| `protection/password_large` | 0.3360 / 0.3690 / 0.4240 / 0.5390 | 0.3347 / 0.3725 / 0.4314 / 0.5574 | +0.9% · pass | -0.7% · pass |
| `protection/settings` | 0.0738 / 0.2082 / 0.2316 / 0.2655 | 0.0754 / 0.2152 / 0.2441 / 0.2629 | +3.4% · inconclusive | -0.8% · pass |

Pending rows, 40 pairs, measured directly:

| Case | Base | Candidate | p95 result | Clock held |
| --- | --- | --- | --- | --- |
| `grid/pending/editing` | 0.2415 / 0.2838 / 0.3191 / 0.4094 | 0.2415 / 0.2831 / 0.3249 / 0.3936 | -0.3% · inconclusive | -0.7% · pass |
| `grid/pending/idle` | 0.2332 / 0.2902 / 0.3850 / 0.4982 | 0.2310 / 0.2938 / 0.4006 / 0.4658 | +1.2% · inconclusive | +0.4% · pass |

The candidate-only `grid/pending/navigation` was 0.2026 / 0.2403 / 0.2905 / 0.3535
ms (worst run maximum 0.7529).

Cases above the line, and what was found:

- **`connection/transaction/760/false/true` read above +10% at p95 in all three
  standard batches** (+40.5% at 5 pairs, +12.3% at 40, +38.2% at 200), and three
  more transaction-toolbar cases in one or two: `760/false/false` (+50.9%, +14.2%,
  +2.0%), `1280/true/false` (+33.8%, +14.2%, +3.3%) and `1280/false/true` (-15.7%,
  -3.8%, +14.2%). The script classes all of them inconclusive. The cause is the
  measurement, as before: split by the speed each run got, the candidate's p50 is
  lower than the base's in all eight 760 and 1280 cases, by 25% to 41% in the 20
  fastest runs of each side and by 37% to 43% in the 20 slowest, and the candidate
  is at the slow clock more often (in `760/false/true`, 168 of 200 runs against the
  base's 82). With the clock held all twenty toolbar cases pass, at -6.4% to -38.9%.
- `sidebar/20` read +36.4% and +21.0% at 5 and 40 pairs with one set of binaries and
  +2.7% and -8.4% with the other, +3.9% at 100 pairs, and +4.4% and +4.9% (pass)
  with the clock held. It is the first case of its process.
- Read above the line in a single batch only: `tabs/strip/8/idle` (+194.1% at 5
  pairs; -4.2% and -2.6% at 40; -0.2% held), `tabs/strip/8/switch` (+10.2% at 5
  pairs; +6.1% and +7.0% at 40; +0.8% held), `grid/vertical mouse/layout` (+10.2%
  and +10.5% in the two five-pair runs; +2.1% to +3.0% in the larger ones),
  `grid/vertical mouse/wheel_layout`, `grid/cell-entry` (+14.0% at 40 pairs, -44.4%
  at 5, -1.2% at 100, -0.8% held), `query/editor-results/0/1280` (+11.0% at 40
  pairs, -53.1% at 5, -16.2% at 100, -0.2% held), `workspace/12/true`,
  `workspace/120/true` and `connection/activity/760/true/true` (+113.6% at 5 pairs,
  -13.9% at 200).

With the clock held, the 74 comparable cases gave 93 verdicts (the 19 default cases
were measured with two sets of binaries): 92 pass, 1 inconclusive
(`query/editor-history`, -3.3%), no regression, and no p95 rise above 5.8%. The
steady rises in those batches are small: the sidebar +3.6% to +4.9%, and grid
scrolling layout +1.9% to +4.5% (p50 +2.7% to +3.5%, against +0.9% to +2.9% in the
block above; the grid body gained one temporary-memory lookup per frame for the
corner toggle). The 8-tab strip read -0.2% and +0.8%.

First frames and frames after idle, medians over the runs of a batch; the script
does not class these. The first frame of the 300-tab strip fell from 2.4074 to
0.9508 ms at rest and from 1.7982 to 1.0056 ms switching, and its first frame after
idle from 0.6203 to 0.0650 ms and from 0.6200 to 0.0799 ms (40 standard pairs). With
8 tabs the first frame read +4% and +3% at rest and +1% and +4% switching in the two
standard batches, and +4% (2.0182 to 2.1014 ms) and +0% with the clock held. The
8-tab strip's first frame after idle read +2% and -0% at rest and +9% and +10%
switching (0.0562 to 0.0611 and 0.0615 ms), and -0% and +6% with the clock held
(0.0835 to 0.0882 ms). That frame is also a tab switch, and on the candidate it
costs 1.07 times the same run's median frame in every batch where the base's costs
1.00: the cost is the switch, not the idle. The busy toolbar's first frame after
idle, clock held, read 0.1057 to 0.1018 and 0.1039 to 0.1010 ms at 1280 (-4%, -3%)
and 0.0899 to 0.0903 and 0.0896 to 0.0919 ms at 760 (+0%, +3%); the busy transaction
toolbar's at 760 read 0.0683 to 0.0621 and 0.0676 to 0.0616 ms (-9%, -9%), where the
block above had +3% and +4%. In the standard 200-pair batch that frame read 0.0540
to 0.1144 ms in the light theme and 0.1379 to 0.1128 ms in the dark one, which is
the clock again.

The claim, and its limit: no comparable case shows a p95 rise that survives a fair
comparison, no script run returned a regression verdict, and the gains of the first
measurement hold. Taken the standard way most cases are **inconclusive, not
passes**, one toolbar case reads above the line in every standard batch for a reason
that is in the measurement, and the held-clock batches that clear it were taken
under an artificial load. This is not an overall performance pass. Raw samples, logs
and per-batch tables are kept with the run outside the repository.

Not measured: native input-to-present timing, frame intervals and missed frames; 60
and 120 Hz; GPU and compositor; multiple monitors, mixed DPI, monitor disconnect and
reconnect; window moving, snapping and tiling; macOS and Windows; the title bar in a
real window (only its headless manual benchmark); the welcome and "Select a
connection" screens; tab dragging. These are CPU layout and tessellation figures
from a headless egui context on one Linux machine. The app was not run.
