# 241: Circuit Lab: a 3D board panel NEXUS can build, wire and test (plan, 2026-12-11)

Status: **plan only, nothing built.** Started from the owner's request: "build my own version" of a robotics-lab site
(8 boards in interactive 3D, workbench with wiring, lesson, quiz), shown in a window beside the sidebar, with NEXUS
able to take control, plan, test and show the circuit when asked.

## What the reference site does (observed 2026-12-11, public page only)
Static ES-module site, vendored Three.js, boards drawn in code (no model files), one file per board, shared
`viewer / board / builder / assembly / labscene` modules, a workbench with missions and pin-to-pin wiring checks.
We copy the **ideas** (code-built boards, data-driven board files, wiring checker), not its code, models, text or
branding. Everything here is written fresh.

Full findings: `docs/research/circuit-lab/01-robotics-lab-reverse-engineering-2026-12-11.md`. Key facts that shape this
plan: one object per board drives lesson, quiz, compare table and 3D; wiring is a union-find net model with a small
rule check; the site's "run" is hand-scripted per mission, **sketches are never executed**; board data and drawing
code are mixed in one file.

Comparable projects: `docs/research/circuit-lab/02-comparable-projects-2026-12-11.md`. Changes to this plan from it:
real firmware emulation with avr8js (MIT) behind a `CpuBackend` interface instead of only a custom interpreter (the
interpreter stays as the offline fallback, C4a; optional local `arduino-cli` for C4b, owner approves the download);
analog layer (ngspice-WASM, lazy) later; parts as a plugin registry; one versioned `nexus-circuit` JSON format that
the model outputs and code validates; requirement tests kept apart from the model's output. Velxio is AGPL and GPL
tools are study-only: no code from them.

## Where it fits in NEXUS (checked in source)
* The Architecture map is the template: its own window `architect-map` (`dyn_windows::WindowConfig::architect_map`,
  960x950, loads `sidebar.html?pin=architect`) placed beside the response sidebar (520 px) by `panel_layout.rs`
  (`Panel` enum, `widths() = (preferred, min, max)`, user can resize with Shift+Left/Right).
* Owner asked for a window "twice the sidebar": preferred **1040**, min 520, max 1400 (Architect today is 960).
* Opening pattern to copy: `architect::open_architect_map_window` (pending slot stored before the window exists,
  `panel_layout::note_opened/apply`, delayed emit for the early-listener race, `close_*` on Escape).
* Frontend is Vite multi-page + React 18; **no `three` dependency yet** (`frontend/package.json`), so one new
  dependency (`three`, exact version, lockfile) plus its licence line in `THIRD_PARTY_NOTICES.md`.
* Voice routing: a new `ParsedIntent` (like `OpenArchitect`) -> `center.rs` `CenterId` (new `Circuit` centre or reuse
  `Architect`), covered by the contract tests in `center.rs` and the IPC/event gates (`scripts/baselines`).

## Design
**Window `circuit-lab`** (`Panel::Circuit`, label `circuit-lab`, `sidebar.html?pin=circuit`), 1040 wide, full height.
Three areas: 3D stage (Three.js), side list (boards, parts, missions), a plan strip (steps NEXUS proposes).

**Data first, split in two** (improvement over the reference, where they are mixed):
`board.data` = id, name, specs, pins (name, function, kind `dig/ana/pwr/gnd/com/ctl/nc`, voltage, max mA), parts with
text, quiz, first sketch; `board.model` = how to draw it (positions in mm, origin bottom-left, shared builders for PCB,
chips, headers, USB, LEDs). The checker, planner and simulator read only `board.data`, so they never need the mesh and
run as plain tested functions. Pin positions come from the open Arduino design files and datasheets, not from the
reference site. Adding a board = adding data plus a model file. Start with Arduino Uno R3, then Nano, ESP32, Pico, rest later.

**Circuit model (the part NEXUS drives).** A plain, serialisable netlist: components (board, LED, resistor, button,
sensor, servo, motor driver...), pins, wires. Pure Rust or TS functions check it: floating pins, shorts (5V-GND),
3.3 V logic fed 5 V, LED without resistor, current per pin over 20 mA, servo/motor powered from the board pin.
Start from the reference's rules (5 V to GND short, two supplies joined, 5 V into 3.3 V pin, TX to TX, no shared
ground between boards) and add: LED without series resistor, 20 mA per pin, servo/motor on a board pin, floating
inputs, I2C pull-ups and address clashes, D0/D1 vs USB, rail current budget, reversed polarity. Rules come from the
datasheet-style facts on each board's data. The checker is the "testing": a plan is only
shown as done when the checker passes and the simulated sketch behaves (LED blink timing, pin states) in a small
deterministic simulator. Unlike the reference (scripted per mission), the simulator **executes** a restricted sketch
subset (`pinMode/digitalWrite/digitalRead/analogWrite/analogRead/delay/Serial.print`, `if/for/while`) or a behaviour
spec against the netlist, so a changed sketch or a new circuit is really tested. No full AVR emulation.

**NEXUS in control.** Voice/text: "open circuit lab", "show the ESP32", "build a circuit that blinks an LED on pin 9
with a button". Flow: parse request -> model writes a JSON **circuit spec** (never free code run directly) -> code
validates it against the board data and the checker -> window animates the build step by step -> user approves the
plan in the sidebar (same approval pattern as the Document Studio plan) -> sketch text and wiring list are shown.
NEXUS may only edit the circuit inside the Circuit Lab (no files, no other apps) so it needs no extra OS rights.
Cloud model sees only the user's request and the board data, never screen content unless asked (privacy page line).

## Performance budget (owner requirement: low latency, low RAM, smooth on any laptop)
Reference numbers: NEXUS idle tree is about 269 MB commit / 236 MB working set (AGENTS.md, Kokoro +368 MB when loaded),
so the panel must stay small and give its memory back. Targets are **gates measured in C1/C6**, not promises:
* **RAM:** panel open with one board <= +120 MB working set; closing the window returns to within +10 MB of before
  (window destroyed, as `close_architect_map` does; all geometries, materials, textures and the WebGL context disposed).
* **Frame time:** 60 fps on integrated graphics (Intel UHD class) for one board; 30 fps floor with a full circuit.
  First pixel of the board <= 500 ms after the window shows.
* **Idle cost ~0:** render **on demand only** (when the camera, a part or an animation changes, as the reference does
  with a dirty flag); stop the loop when the window is hidden, minimised or unfocused for > 2 s; no timers while idle.
* **Light rendering by default** (the reference uses a 4096 shadow map and a full room scene; we do not): no shadow map
  or one 1024 map, no environment room, pixel ratio capped at 1.5, no antialias on low tier, textures <= 1024 px and
  generated once, geometry merged / instanced (pins, headers, passives), levels of detail when zoomed out.
* **Adaptive quality:** a frame-time governor drops one tier (shadows off, pixel ratio 1, fewer part details) when
  the average exceeds 24 ms and never raises it again in the same session; on battery (`battery_guard` already reads it)
  start on the low tier; respect the existing `focus_throttle`/Hand Mode load control (Hand Mode on -> low tier).
* **Work off the UI thread:** circuit checker, planner and simulator run in a Web Worker (or Rust command); the
  render thread only draws results. Simulator ticks are batched (not one message per pin change).
* **Lazy, optional, freed:** Three.js is a separate chunk loaded only when the window opens; ngspice-WASM (~39 MB per
  Velxio) and `arduino-cli` load only on demand and are unloaded after N idle minutes; nothing loads at NEXUS start-up.
* **Only one WebGL context for the lab** (the orb has its own); a context-lost handler rebuilds instead of crashing.
* **Measurement:** a dev page `dev-circuit.html` plus an ignored test/script that logs working set, JS heap, frame
  times (p50/p95) and first-pixel for 3 tiers; results recorded under `docs/testing/runs/`; the feature is rated live
  only after these numbers are seen on the owner's laptop and one weaker machine.

## Part 2: "design a circuit for me" by voice (who does what)
Owner: says the requirement aloud ("a robot that follows a line, two motors, runs on batteries"); NEXUS designs the circuit
and builds it in the window, neatly. **NEXUS does this, in four roles. The model proposes, code decides.**
| Step | Who | What |
|---|---|---|
| 1 Hear | existing voice pipeline (Groq STT, parser) | New intent `DesignCircuit` (+ "change it", "explain it", "why"); reuses the orchestrator and centre contract |
| 2 Requirements | model + **follow-up questions** (flows already ask a missing detail, 90 s, "never mind" cancels) | Fills a typed **requirement sheet**: goal, board (or "you choose"), inputs/outputs, power source and voltage, size/cost limits, skill level. Asks only what is missing, one short question at a time |
| 3 Design | cloud LLM cascade (`router.rs`: Cerebras -> Groq -> Gemini -> Worker), BYOK keys | Writes the **`nexus-circuit` JSON** (board, parts from our catalogue only, wires, sketch, bill of materials) plus the reason for each choice. Never free-form code, never parts that are not in the catalogue |
| 4 Verify | **our code, no model** | Schema check -> rule checker (Part 1 rules) -> simulator run -> **requirement tests written from the sheet** (e.g. "left motor turns when the left sensor sees the line") -> if anything fails, the errors go back to the model for at most 3 repair rounds, then NEXUS says honestly what it could not satisfy |
| 5 Build and show | Circuit Lab window | Animates the build step by step (place board, parts, wires one at a time, labelled), shows the sketch, the parts list and the checker result; sidebar shows the plan for approval |
| 6 Refine | voice | "use a Nano instead", "make it battery powered", "why this resistor?", "undo"; every change re-runs step 4 |

Rules for this part:
* **Layout is neat by construction:** parts snapped to a grid, wires routed by code (orthogonal, colour by signal kind:
  red power, black ground, others by signal), no model-chosen coordinates.
* **Safe by default:** only low-voltage hobby circuits (<= 12 V from USB or batteries). Mains voltage, high-current
  batteries (LiPo charging), medical or safety-critical requests are refused with a one-line reason.
* **Honest limits:** it simulates and checks rules; it does not prove a real build works. It says so, lists what was
  not checked (e.g. motor noise, heat), and never claims "tested on hardware".
* **Privacy:** the cloud model sees the spoken requirement and the part catalogue, not the screen or memory unless asked;
  the cloud-send log (Memory page) lists each design call.
* **Cost/latency:** requirement questions are local templates when possible; one design call (streamed), repair rounds
  only on failure; a finished design is saved locally (`.nexuscircuit.json`) and reused, not regenerated.
* **Not a replacement for an engineer:** wording in the UI says "design draft".

Phases: **D0** requirement sheet + follow-up questions (no model needed for the form); **D1** design call + schema
validation on 3 fixed example requirements; **D2** checker + simulator + requirement tests + repair loop; **D3** animated
build and voice refinement; **D4** live voice run on the owner's laptop. D1-D4 need C1-C4 first.

## Phases (each ends with tests; none is a readiness promotion until run live)
* **C0 Window shell:** `Panel::Circuit`, window config, open/close commands, layout test (sits left of the sidebar,
  no overlap, 1040 preferred), empty page with Escape to close. `panel_layout` and `dyn_windows` tests.
* **C1 Viewer + Uno (meets the performance gates above before more is added):** Three.js viewer (orbit, top/bottom/front, labels), Uno built from data, part click flies the
  camera. Frontend unit tests for the data builders; screenshot check in the dev page `dev-circuit.html`.
* **C2 Circuit model + checker (net model as union-find, rule list above):** netlist types, wiring by clicking pins, rule checker with a failing case per rule
  (mutation-tested), mission list (blink, button, potentiometer).
* **C3 NEXUS control:** intent + centre + orchestrator event, spec schema, validation, animated build, approval in the
  sidebar, "explain this circuit" and "what is wrong with my wiring".
* **C4 Simulator + sketch:** executes the restricted sketch subset on the netlist (pin levels, timing, serial
  output), generated sketch shown beside the circuit; tests compare simulator output with the expected behaviour.
* **C5 Lesson, quiz, assemble, compare** (the learning half), more boards.
* **C6 Live check:** run in the isolated contributor build, voice end to end, record in `docs/changes/`.

## Risks / open questions
* WebView2 WebGL cost with the transparent glass window and the orb running: measure RAM/CPU (resource footprint is a
  rated feature); stop rendering when hidden.
* "Planning and testing everything" means the checker and simulator, not a real board; uploading to hardware is out of
  scope for now.
* Window count: Architect, Maps and Circuit share `panel_layout`; three panels at once need the shrink rules checked.
* Reference site shows no licence: write all code, models and text fresh. No tracking or analytics in NEXUS.
* Owner decisions: first board set, the size of the sketch subset the simulator must run, and whether the Circuit centre needs
  its own confirmation policy.
