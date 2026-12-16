# 210 — Execution plan for 209: checkpoints, heartbeat, memory, MCP, channels

**Status:** step 5.0 (Telegram) and P1 approved and built 2026-12-02, with D1, D3 and D4 as recommended; [record](../changes/224-phone-gate-and-crash-safe-confirmations.md). P1's live cases are not run. P2 approved and built 2026-12-02 ([record](../changes/225-heartbeat-and-morning-digest.md)); one quiet live run passed, the asleep and meeting cases are not tried. P3 started: the speed and memory spike is done ([record](../changes/226-memory-search-embedding-spike.md)), the verdict waits for the owner's blind set; nothing in the app changed. P4 approved 2026-12-03 and built, steps 4.1 to 4.3, both protocol eras served ([record](../changes/231-tool-server-for-coding-agents.md)); not run live. P5 awaits approval.
**Spec:** [209](209-24x7-agent-checkpoints-heartbeat-mcp-plan.md), [research](../research/personal-ai-agent-24x7-aish-reganti-2026-12-01.md), [202](202-memory-core-loopholes-and-refactor-plan.md).
**Evidence:** the code facts below were read in the working tree on top of `89e7b80`. Nothing was run for this plan.

---

## 0. Where the code differs from the spec

| # | The spec says or assumes | What the code does | Effect on the plan |
|---|---|---|---|
| 1 | Mark `consumed = 1` in a SQLite transaction, so replay protection survives a crash | With a key, the database is **in memory** (`store.rs:302`) and survives only through a sealed snapshot written after changes (`flush_now`, `store.rs:371`). A failed write is only logged (`flush`, `store.rs:379`) | A transaction alone guarantees nothing. The claim must be **written to disk successfully before the step runs**, else refuse |
| 2 | (unstated) The snapshot write is crash-safe | `atomic_write` (`memory.rs:54`) does not sync to disk, and on a failed rename removes the old file, then falls back to a copy | P1 needs its own durable write that syncs and never removes the old file |
| 3 | A boolean `consumed` | A crash between claim and send leaves an unknown outcome | Use states, and tell the owner about an interrupted send; never rerun it |
| 4 | Compound plans have no checkpoint | They write `compound_<id>.json` (`command_center.rs:207`) in **plain text** with the transcript and results. The boot sweep (`:249`) is only called by tests | Existing gap; fix in P1.6 |
| 5 | Add `src-tauri/src/scheduler.rs`; one 60 s ticker takes over the watchers | `memcore/scheduler.rs` already exists (30 s timetable reminders). Mail polls every 20 s, WhatsApp every 15 s, alerts every 2 s | Do not move fast watchers onto a 60 s beat. Name clash: see decision D2 |
| 6 | Digest through a Medium or Low gate | Low only emits `proactive:card` and **no frontend listens**; a Medium alert that expires becomes the same unseen card. The queue is in memory | The digest needs its own visible card and a delivered mark |
| 7 | Scheduled "read-only flows" | Both shipped flows end in a side effect (`maps.open_route`, `whatsapp.send`) | P2 ships the digest only |
| 8 | A morning digest is new | `memcore/briefing.rs` already builds a daily briefing with calendar and mail | Reuse it; do not tell the same item twice |
| 9 | Profile eviction is age-only; allergies can be pushed out | `curator.rs` already orders by use when the profile is full; health keys are **excluded** from the profile (`profile.rs`) | P3 extends the curator; that example does not apply |
| 10 | `Store::wipe` covers new data | It lists tables by name (`store.rs:626`); `action_leases` is missing | Add every new table, with a test; fix `action_leases` too |
| 11 | Telegram only has partial policy coverage | `telegram.rs:69-76` runs local commands, **including close app**, without `center::prepare_action` | Existing gap; recommended first (D1) |
| 12 | P5 routes WhatsApp text into the pipeline; invariant 2 keeps it untrusted | There is no inbound WhatsApp command path today (`wa.rs` is read-only) | Keep it that way (D6) |

---

## 1. Rules for every phase

**Invariants and the test that must hold each one**

| Invariant | Held by |
|---|---|
| No unattended irreversible action | P2 trigger type has no sending kind; P1 never restores `confirmed` |
| Untrusted channels cannot change schedules, skills or pinned memory | Only owner-facing IPC creates schedules; trust is carried and re-checked after restore |
| A confirmation token works once, across crashes and double clicks | Single conditional update + durable write before execution; restart tests |
| Low idle RAM, no Python or LangGraph runtime | One Tokio task for P2; P3 model unloaded when idle; measured before and after |

**Working tree.** Other uncommitted work is present (`commands.rs`, `orchestrator.rs`, `hotkey.rs`, `router.rs`, `stt.rs`, `wakeword_oww.rs`, frontend files and more). P1 touches none of them. Before each phase: `git status`, and stop if a target file has changes that are not from this plan. Nothing is committed without being asked.

**Order inside a phase:** failing tests → code → full checks → break each new rule once (a test must fail) → change record → report.

**Verification (every phase, from the repository root, Windows)**

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;C:\Program Files\nodejs;C:\Program Files\LLVM\bin;$env:PATH"
```
```powershell
cargo test --manifest-path src-tauri/Cargo.toml --target-dir src-tauri/target-check --tests --features custom-protocol,admin-brain -- --test-threads=1
```
```powershell
cargo test --manifest-path src-tauri/Cargo.toml --target-dir src-tauri/target-check --lib --features custom-protocol,owner-laptop
```
```powershell
node scripts/check-ipc-contract.mjs
```
```powershell
node scripts/check-turn-ends.mjs
```
```powershell
node scripts/check-repo-hygiene.mjs
```
```powershell
node scripts/dead-code-audit.mjs
```

With frontend changes also: `npx tsc --noEmit`, `npx vitest run`, `npm run build` in `frontend`.

---

## P1 — Crash-safe flow checkpoints

**Today.** `PENDING` is an in-memory map (`flows/live.rs:39`); `take` removes the entry (`:71`); TTL 600 s on a monotonic clock. `FlowRun` (`flows/mod.rs:581`) is not serialisable. The only paused state is the confirmation. Flows run only with the setting `flowsLive` on, which is off by default.

**Scope.** Persist the waiting confirmation and the fact that it was claimed. No automatic resume of a half-finished run.

| Step | Change | File |
|---|---|---|
| 1.1 | `atomic_write_durable`: write temp, `sync_all`, rename over the target, no remove or copy fallback; `Store::flush_durable() -> bool` | `memory.rs`, `memcore/store.rs` |
| 1.2 | Table `flow_checkpoints(nonce PK, flow_id, flow_hash, state, run_json, created, updated)`; states `pending`, `claimed`, `unconfirmed`. Methods `put`, `claim`, `finish`, `discard`, `sweep`, `open_rows`. Add to `wipe` (and add `action_leases`) | `memcore/store.rs` |
| 1.3 | `claim`: one `UPDATE … SET state='claimed' WHERE nonce=? AND state='pending' AND created in (now-600, now+60]`; exactly one row changed, **then** durable flush; flush failure → `NotDurable`, nothing runs | `memcore/store.rs` |
| 1.4 | `SavedRun` (flow id, sha256 of the flow file, slots, outputs, next step). `confirmed` is never saved. Restore refuses a changed or unknown flow; unknown trust text becomes `Untrusted`; `sink_check` runs again | `flows/mod.rs` |
| 1.5 | `stash` writes memory and store; `take` treats the store row as the authority; `discard` deletes it; success or refusal deletes it; no clear answer → `unconfirmed`. Random-number failure refuses instead of using the clock | `flows/live.rs` |
| 1.6 | At start: delete expired rows; for a `pending` row show a **silent** confirmation card (no speech, no microphone; click to approve, remaining time only; the WhatsApp precheck runs again; first confirm the card works without the spoken `Confirm` event); for `claimed` or `unconfirmed` say once to check WhatsApp, then delete. Also call the compound sweep | `flows/live.rs`, `lib.rs` |

**Never persisted:** when the store is unencrypted or memory is switched off (the row holds a number and a message). Behaviour is then today's.

**Tests**
* Unit: claim once; second claim `Used`; expired; created in the future; unknown; discard; sweep; wipe removes rows; unencrypted store writes nothing; changed flow hash refused; restored run asks again; an untrusted recipient is refused after restore.
* Restart (open the store with a test key, drop it, reopen): pending → claim once → reopen → not claimable; claimed without finish → reopen → report only, no run; discard survives reopen.
* Failure injection: the snapshot path made unwritable → `claim` returns `NotDurable` and the fake sender is never called; a leftover temp file does not break opening.
* Break checks: remove `state='pending'`; skip the durable flush result; restore `confirmed`; drop the hash check; drop the wipe entry; persist when unencrypted; speak the restored card.

**Live (owner):** WhatsApp to a test contact: restart while the card waits, approve once, click again (one message). Kill NEXUS right after approving (a "check WhatsApp" line, no second message).

**Exit:** all checks green and both live cases, or P1 stays "not proven live".

---

## P2 — Heartbeat and schedules

**Today.** More than a dozen independent loops; `focus_mode::paused()` gates most; `proactive_policy::submit` decides speech.

| Step | Change | File |
|---|---|---|
| 2.1 | Pure core: `Trigger` enum (only `MorningDigest` for now), days, local minute, `enabled`, last occurrence. `due(now)` returns at most one occurrence per schedule, inside a lateness window (digest: 4 h); never the same date twice, even if the clock moves back | `scheduler.rs` (new) |
| 2.2 | Table `schedules`; `claim_occurrence` written durably **before** firing; add to `wipe` | `memcore/store.rs` |
| 2.3 | One Tokio task, 60 s, wall-clock based. While Focus Mode is on, claim nothing | `scheduler.rs`, `lib.rs` |
| 2.4 | Digest from `briefing`'s inputs (calendar, untold mail) plus failing builds from `entity_state`; silent if empty; shared "already told" keys with the boot briefing | `memcore/briefing.rs`, `scheduler.rs` |
| 2.5 | Delivery: a sidebar card, plus a Medium spoken line through the policy; marked delivered only when spoken or opened; offered once more at next presence the same day | `proactive_policy.rs`, `scheduler.rs` |
| 2.6 | `schedules_list`, `schedules_set`, `schedules_remove`, with a Command Hub row; off until the owner adds one | new IPC in `scheduler.rs`, `lib.rs`, frontend |

**Not in P2:** moving existing watchers, spoken schedule creation, scheduled flows.

**Tests**
* Clock-injected: due once; missed during sleep → one run; outside the window → skipped; weekdays; skipped and repeated local hours; clock moved back; Focus Mode does not consume; unknown trigger text disables the row.
* Restart: fire, reopen the store, same day does not fire again; a failed durable claim does not fire.
* Policy: meeting and idle rules via the pure `Engine`; digest not marked delivered when it only expired.
* Security: no function reachable from mail, WhatsApp or webhook input creates or edits a schedule (type test and source check).
* Break checks: remove the occurrence guard, lateness window, focus skip, claim-before-fire, delivered mark.

**Live:** set a digest two minutes ahead; then one with the laptop asleep past the time.

---

## P3 — Hybrid memory search (202, M6)

**Today.** FTS5 plus synonym groups. `ort` and `tokenizers` are already dependencies. The recall test is `recall_baseline` in `memcore/mod.rs`; its held-out set was written by the same author, so [the baseline note](../memory-core/07-memory-v2-baseline.md) calls 17/20 an upper bound.

| Step | Change | Gate |
|---|---|---|
| 3.0 | You write a blind set (about 30 questions, plus 10 that should retrieve nothing); measure current recall and pack time in a **release** build | Baseline recorded |
| 3.1 | Spike outside the app: one or two small int8 models (all-MiniLM-L6-v2 is about 23 MB, tagged Apache-2.0; verify the licence file). Measure recall, query time, memory loaded and unloaded | **Go/no-go:** clear gain on the blind set, no new false retrievals, added p95 ≤ 15 ms, idle memory unchanged |
| 3.2 | `fact_embeddings(record_id, model_id, vec)`; removed on edit, forget, prune and wipe; filled in the background | |
| 3.3 | Rank fusion of FTS and cosine, with a similarity floor; model loads in the background, never inside a voice turn; text search alone if missing; unload when idle | |
| 3.4 | Extend the curator's use ranking with recency; profile still rendered in a stable order | |

**Files:** `memcore/embed.rs` (new), `store.rs`, `mod.rs`, `curator.rs`, installer pins if bundled.
**Tests:** fusion maths; floor; old model id ignored; vectors gone after forget and wipe; fallback without the model; health keys still excluded from the profile; unload and reload. Break checks on each.
**Command:** add `-- recall_baseline --nocapture` to the library test command.
**Not included:** 202's off-lock flush (M7). Vectors make the snapshot larger; measure flush time and stop if it hurts voice turns.

---

## P4 — NEXUS as an MCP server; skills

**Today.** `mcp_client.rs` is client only. `webhook.rs` listens on loopback with bearer tokens and an 8 KB default body.

| Step | Change |
|---|---|
| 4.1 | `mcp_server.rs`: loopback HTTP, **off by default**, own keychain token, `Origin` checked (403 if present and not allowed), `Host` and content type checked, size and rate limits. Confirm which protocol revision your agents speak first (2026-07-28 changed streamable HTTP) |
| 4.2 | Tools, read-mostly: `get_active_context` (existing privacy trimming; blocked windows refused), `search_memory_redacted` (redacted, sensitive keys excluded, logged in the cloud-send log, since an agent forwards it to a model), `send_plain_notice` (through the policy, labelled with the caller, never parsed as a command) |
| 4.3 | **No `run_safe_uia_action` in the first version:** any local program holding the token could drive the screen. If wanted later: one confirmation card per action |
| 4.4 | Skills: recommended to defer. NEXUS has no model-driven tool loop to follow `SKILL.md` instructions. If built: a manifest that maps only to typed capabilities, approved by hash in the UI, re-disabled on any change, raw frontmatter shown, no scripts |

**Files:** `mcp_server.rs`, `lib.rs`, settings and Hub row; nothing in `mcp_client.rs` except shared types.
**Tests:** no token, wrong token, bad origin, oversized body, unknown tool, disabled setting; redaction; blocked window; a notice containing a command does nothing; for skills, changed hash and unknown capability refused. Break checks on each.

---

## P5 — One inbound gateway

| Step | Change |
|---|---|
| 5.0 | **Safety fix (D1):** Telegram goes through `center::prepare_action`; a remote turn may not close apps, run power actions or approve confirmations |
| 5.1 | `InboundTurn { channel, sender_id, trust, text, reply_sink }` and a per-channel capability table; remote owner is its own ownership level, never `Unenrolled` (today's default) |
| 5.2 | Telegram and desktop use it; replies go to the sink, with no desktop speech for remote turns; confirmations stay on the device |
| 5.3 | Store Telegram update ids so a restart does not replay a message |
| 5.4 | WhatsApp stays read-only (D6) |

**Files:** `telegram.rs`, `center.rs`, `orchestrator.rs` (only after its uncommitted changes are settled).
**Tests:** capability table for every intent family per channel (unknown means refused); non-owner chat ignored; duplicate update ignored after reopen; remote confirmation refused. Break checks on each.

---

## Decisions needed

| # | Question | Recommendation |
|---|---|---|
| D1 | Do the Telegram safety fix (5.0) before P1? | Yes: it is small and live today |
| D2 | `scheduler.rs` beside `memcore/scheduler.rs`? | Name the new one `heartbeat.rs`; otherwise keep your name |
| D3 | A restored confirmation after restart: silent card, click only? | Yes |
| D4 | Stop writing compound checkpoints in plain text? | Yes: sweep at start now, seal or drop the transcript |
| D5 | Digest time and whether it speaks | Weekdays 9:00, card plus one spoken line |
| D6 | Any inbound WhatsApp commands? | No |
| D7 | `SKILL.md` in P4? | Defer |

## Outside sources
* [SQLite memdb source](https://sqlite.org/src/raw/2bcebf99f77270e4b30ee5fad749347a6296db1662b3a196593e5410780aea85?at=memdb.c): the in-memory database's sync does nothing. [Atomic commit draft](https://sqlite.org/draft/atomiccommit.html): disk flushes can be unreliable, so power-loss safety cannot be promised absolutely.
* [MCP streamable HTTP](https://modelcontextprotocol.io/specification/latest/basic/transports/streamable-http): Origin validation against DNS rebinding.
* [all-MiniLM-L6-v2 ONNX files](https://huggingface.co/Xenova/all-MiniLM-L6-v2/tree/main/onnx): sizes and licence tag.
* [Agent Skills security study](https://arxiv.org/html/2602.06547v1) and [OWASP Agentic Skills Top 10](https://owasp.org/www-project-agentic-skills-top-10/): supply-chain risk of shared skills. Read from search summaries only.
