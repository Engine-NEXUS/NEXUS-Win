# Reverse engineering robotics-lab-app.vercel.app (2026-12-11)

Purpose: understand how the reference site works so NEXUS's Circuit Lab (plan `docs/features/241-circuit-lab-3d-panel-plan.md`)
can be built better, without copying it. Method: opened the public page and read the JavaScript, CSS and data files
the page itself loads (module imports and the `performance` resource list). No hidden paths, private files or
other services were probed. Source is the site author's; we record **ideas and structure**, not code, models or text.

## 1. What it is
A single static page, no framework, no build step, no backend. ES modules served as files, Three.js vendored
(`/vendor/three`, with an import map). About 866 KB of HTML (the page is mostly pre-rendered text), ~19 KB app JS
transferred plus ~14 board/part files. Anonymous visit tracking (`track.js`: random visitor id in localStorage,
referrer, language, viewport, time on tab) and a "Follow on X" card (`follow.js`). Lo-fi music is synthesised with
Web Audio (`lofi.js`, no audio files).

## 2. File map
| File | Lines | Role |
|---|---|---|
| `js/app.js` | 1107 | Page UI: board rail, lesson render, quiz, compare table, part markers/tooltips, URL hash routing (`#uno`), loads the viewer, assembly and lab |
| `js/boards/index.js` + `uno.js, nano.js, mega.js, esp32.js, nodemcu.js, pico.js, bluepill.js, rpi4.js` | 12 + ~330 each | One **data + build function** per board |
| `js/core/viewer.js` | 315 | Studio scene, lighting, camera, hover/click picking (one board at a time); exports `studioEnv`, `Viewer` |
| `js/core/board.js` | 223 | `Board`: PCB with **procedurally painted** copper / solder-mask / silkscreen canvas textures, part placement, pickable part tags, hoverable pins. Coordinates in mm, origin bottom-left |
| `js/core/builder.js` | 211 | Geometry builder + shared materials (`M`, `ledMat`, `textTex`, `glowSprite`) |
| `js/core/parts-ic.js` | 812 | Part library: QFP/SOIC/QFN/DIP/SOT/BGA chips, resistors, caps, diodes, LEDs, crystals, buttons, headers |
| `js/core/parts-conn.js` | 815 | Connectors: USB-A/B/C/mini/micro, RJ45, HDMI, jacks, SD, RF modules |
| `js/core/assembly.js` | 1194 | "Take it apart" kit tray, drag-place, hold-to-solder with an iron |
| `js/core/labscene.js` | 939 | The workbench-room backdrop (wood, mat, still life), all procedural |
| `js/lab/lab.js` | 823 | **The workbench** (see section 4) |
| `js/lab/modules/*.js` | ~8 KB each | 14 modules: led, rgb, button, pot, buzzer, servo, motor, motor-driver, battery, ultrasonic, oled, dht11, ldr, level-shifter |
| `js/lab/missions.js` | ~50 KB | Guided missions, easy to hard |

## 3. How a board is described (the key idea)
One object per board holds **everything**: id, name, maker, year, accent colour, summary, `specs` pairs, `compare`
row, `highlights`, `cautions`, `uses`, `parts` (id -> name + explanation), `partOrder`, `pinNotes`, `code` (first
sketch), `quiz` (question, part id, hint), `facts`, and a `build()` function that draws the board.

* Pins are declared once, with position, silkscreen label, pin name, function text and a **kind**
  (`dig, ana, pwr, gnd, com, ctl, nc`). The same table drives the 3D hover labels, the pin legend and the wiring.
* `build()` places real parts at millimetre coordinates (`b.tag(part, 'id')` makes a part clickable) and routes the
  copper traces by polylines on top/bottom layers. That is why zooming in looks like a real PCB.
* The lesson, quiz, compare table and the 3D model all read the same object, so adding a board is one file.

## 4. How the workbench "tests" a circuit
`lab.js` class `Lab`:
1. **Palette** of boards + 14 modules, with thumbnails rendered from the real 3D models (`_makeThumbs`).
2. **Wires** are 3D tubes between two pins; each pin has a `kind`, name and the board's logic level (`BOARD_LAB`:
   Uno 5 V, ESP32 3.3 V, plug type socket/breadboard/post).
3. **Nets** (`_nets`): union-find over pins; all GND pins and same-named power pins of one item are pre-joined; each
   wire unions its two ends.
4. **Electrical rule check** (`_erc`), run after every change. It reports: 5 V pin wired to GND (short); two
   different supply voltages joined; a 5 V source reaching a 3.3 V logic pin (error) or a 5 V output into a 3.3 V
   input (warning, "use a level shifter"); two TX pins tied; two RX with no TX; two boards sharing a signal but not a
   ground. It does **not** check LED resistors, per-pin current or missing pull-ups.
5. **Mission check** (`_wireDone`): each mission lists wanted wires (`uno.D13 -> led.SIG`); a wire is done when both
   pins are in one net through a real wire. "Wire it for me" adds the missing ones, one step highlighted by a target
   ring and label.
6. **Run** is **not a real simulator**. Each mission carries a hand-written `run(sim)` that "mirrors what the code
   would do" (`sim.every(500, flip)`, `sim.set('led', {on})`, `sim.log(...)`); the shown Arduino sketch is just text
   and is never executed. Free build uses a simple level propagation (`_freeTick`): boards drive a pin high/low/
   blink/duty from a UI control, modules react (LED lights if SIG > 1.2 V and GND = 0, servo angle from voltage,
   motor-driver outputs, OLED "bus OK" when SDA and SCL reach a board).
7. Sound (square-wave buzzer via Web Audio), serial monitor tab, fullscreen, query-string deep links
   (`?mission=blink&add=led&wire=a-b&run=1`).

## 5. Visual and performance techniques worth knowing
* Everything is generated in code: board textures from canvas, connectors from lathe/extrude geometry, the room
  from canvas textures. No model files, so the page is small and every board is editable text.
* 4096 shadow map, PCF soft shadows, neutral tone mapping, a studio environment map; renders only when `dirty`
  (the loop skips redraws otherwise); canvases flagged `willReadFrequently` to stay off GPU memory.
* Wheel zoom only with Ctrl/pinch unless the viewer is focused (stops the page scroll being hijacked).

## 6. Weaknesses we can improve on (the reason to do our own)
1. **No real execution.** Sketches are display text; behaviour is scripted per mission, so a changed sketch or a
   new circuit cannot be verified. NEXUS can run a real (small) simulator: parse a restricted sketch subset
   (`pinMode/digitalWrite/digitalRead/analogWrite/delay/Serial.print`) or accept a typed behaviour spec, and run it
   against the netlist.
2. **Rule check is thin.** Add: LED without series resistor, per-pin current (20 mA), servo/motor powered from a
   board pin, floating inputs, I2C pull-ups and address clashes, pin-function conflicts (D0/D1 vs USB), total
   current budget of the 5 V / 3.3 V rails, reversed polarity.
3. **No planner.** Missions are fixed lists. NEXUS can generate a plan from a request ("build a line follower"),
   choose the board and modules from data, route wires, then run the checker and fix its own errors before showing
   the result.
4. **Data is mixed with drawing code** (`build()` embeds 150 lines of trace coordinates). Keep **machine-readable
   pin/part data** separate from the 3D drawing, so the checker, planner and simulator never need the mesh.
5. **Content is English only, written in the file.** NEXUS can keep text separate (and answer by voice).
6. **Tracking.** NEXUS must not add tracking; everything stays on the device (privacy page).

## 7. What to take into the Circuit Lab plan
* Keep the **one-object-per-board** idea, split in two: `board.data` (pins, parts, specs, quiz) and
  `board.model` (how to draw).
* Reuse the **net model** (union-find) and the **kinds of rules** as a starting list; extend as in section 6.
* Build the planner and simulator as pure, testable functions; the 3D window only shows the result.
* Generate geometry from our own code. Pin positions must come from the open Arduino/board design files or
  datasheets (the Uno design files are open), **not** from this site's coordinates or text.
* Licence note: the site states no licence for its code or models; do not copy them.

## 8. Not verified / not done
Did not open every file (the other seven boards, `assembly.js`, most modules, the last 40 KB of `missions.js` were not
read in full); no timing or memory measurements; no check of the site's terms; mobile layout not looked at.
Reading beyond the page's own modules was refused by the tool guard and not attempted again.
