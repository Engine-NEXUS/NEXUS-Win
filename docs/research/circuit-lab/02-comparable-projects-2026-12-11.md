# Comparable projects: what to study, reuse or avoid (2026-12-11)

Research for plan 241 (Circuit Lab). Sources are web search results and one architecture document read in full;
licences are as reported by those pages and **must be re-checked in each repository's LICENSE file before any
dependency is added** (NEXUS has no licence file yet; `THIRD_PARTY_NOTICES.md` is where each would be recorded).

Rule used: open-source projects are studied from their published code and docs. Closed products are judged only
from their public documentation and behaviour; their code is not decompiled, bypassed or copied.

## 1. Open source worth studying

| Project | What it is | Licence (as reported) | Use for NEXUS |
|---|---|---|---|
| **avr8js** (Wokwi) | TypeScript AVR CPU core, runs compiled Arduino firmware cycle-accurately at 16 MHz in a browser | MIT | The real simulator for Uno/Nano/Mega: run the actual compiled hex instead of a scripted imitation |
| **wokwi-elements** | Web Components (SVG) drawing boards and parts; visual only, no behaviour | MIT | 2D part art reference; our own 3D is separate |
| **rp2040js** | RP2040 (Pico) emulator | reported MIT; verify | Pico support later |
| **Velxio** (davidmonterocrespo24) | Full browser/desktop simulator: 5 CPU backends, ngspice-WASM analog engine, 150+ parts, MCP server, Tauri shell | **AGPLv3 + commercial dual licence, contributors assign copyright** | Best architecture reference. **Read, do not copy**: AGPL would bind NEXUS's code |
| **ngspice** (+ WASM builds such as eecircuit-engine, WebSpice) | Real SPICE engine in the browser | ngspice BSD-3-Clause; wrappers reported MIT but unconfirmed | Analog truth: resistor values, LED current, divider voltages, rail loading |
| **tscircuit** | "React for circuits": circuits written as code, compiled to **Circuit JSON**, viewers for schematic / PCB / 3D, glTF export, aimed at AI agents | MIT (reported) | Strongest match for "NEXUS plans and builds the circuit": a typed JSON circuit format an LLM can produce and code can validate; also a 3D viewer to compare |
| **CircuitJS1 / Falstad** | Classic interactive analog simulator | GPLv2 | Study behaviour only; GPL, do not reuse code |
| **SimulIDE** | Desktop simulator, AVR/PIC via simavr/gpsim | GPL | Behaviour reference only |
| **Fritzing / KiCad** | Breadboard / schematic / PCB tools; KiCad has a 3D viewer and electrical rules check | GPL family | KiCad ERC rule list is a good checklist for our checker |
| **SPICEPilot, AnalogCoder, PCBSchemaGen (papers)** | LLM writes SPICE / SKiDL, then simulates to verify | mixed; SPICEPilot reported MIT | Method: model proposes, simulator checks, loop |

## 2. Closed products (public information only)
* **Wokwi** web app: terms say free for personal/open-source use, paid for commercial (Pro tier); its documented
  method is compile to firmware and execute it instruction by instruction. Its CPU cores are the open avr8js etc.
  Do not scrape or reuse its app, parts or project files.
* **Tinkercad Circuits** (Autodesk): browser simulator with blocks and C++ editor; internals not documented. Judge by
  behaviour only (what students can do), nothing more.
* Others (Flux, EasyEDA, Cirkit): not examined; no basis to say anything about their code.

## 3. Findings that change the plan
1. **A real CPU emulator exists for free (avr8js, MIT).** The reference site faked execution; Wokwi/Velxio run real
   firmware. NEXUS can do the same, but it needs a compiler: Velxio uses `arduino-cli` on a backend. For NEXUS this
   is a local, optional download (arduino-cli) started on demand, like the Python helpers; without it, fall back
   to our restricted-sketch interpreter (phase C4a) so the feature still works offline.
2. **Two-layer simulation is the proven pattern** (Velxio): digital/CPU layer drives pins; an optional analog layer
   (ngspice) builds a netlist by union-find over wires and solves node voltages, feeding ADC reads. It is about 39 MB
   of WASM, loaded lazily. NEXUS should treat analog as phase C5+, optional, lazy.
3. **Parts as plugins:** a registry maps part type -> `onPinStateChange` / `attachEvents`, so adding a part never
   touches the canvas. Adopt this shape.
4. **One typed circuit format** (tscircuit's Circuit JSON, Velxio's `.vlx` snapshot of boards, components, wires,
   code): the model outputs this, code validates, the viewer renders, a file saves/loads it. Define ours as
   `nexus-circuit` v1, versioned, free of 3D.
5. **MCP server for the simulator** (Velxio exposes one): NEXUS already has MCP code; the Circuit Lab commands can be
   exposed the same way later so other agents can drive it.
6. **LLM verification gap** (papers): models skip or fake requirements (one swapped an AC source for DC to pass).
   The checker must test the **stated requirement**, not just "no errors"; keep requirement tests separate from the
   model's output.
7. **Licensing is the real risk:** Velxio is AGPL; CircuitJS/SimulIDE/KiCad are GPL. Only MIT/BSD pieces
   (avr8js, wokwi-elements, ngspice, tscircuit) can be linked. Each needs a notice entry.
8. **Supply chain:** one search result carried a banner about a wide npm attack (not about a specific package here).
   Pin exact versions, review lockfile changes, install nothing without owner approval.

## 4. Proposed decisions for plan 241 (not approved)
* Circuit format: ours, JSON, versioned; borrow ideas from Circuit JSON, do not depend on it at first.
* Digital engine: avr8js behind a `CpuBackend` interface; restricted-sketch interpreter as the offline fallback.
* Compiler: optional local `arduino-cli`, never bundled silently; owner approves the download.
* Analog engine: later, lazy ngspice-WASM, behind the same interface.
* 3D: our own Three.js models; part art may study wokwi-elements but is redrawn.
* AI loop: request -> circuit JSON -> schema check -> rule check -> simulate -> requirement tests -> fix or report.

## 5. Not done
No repository was cloned or built; licences and version numbers are from search results; Velxio's source beyond its
architecture document was not read; rp2040js, tscircuit and ngspice wrappers were not run; no performance numbers.
