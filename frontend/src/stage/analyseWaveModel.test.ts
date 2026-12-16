import { describe, expect, it } from "vitest";
import { DEFAULT_WAVE, SYNC_WAVE, easeOutCubic, farthestCorner, syncedFrame, totalMs, waitingProgress, waveFrame } from "./analyseWaveModel";

const SIZE = { w: 1920, h: 1080 };
const ORIGIN = { x: 960, y: 52 };
const THREE = { ...DEFAULT_WAVE, rings: 3 }; // the model supports a multi-ring burst; the shipped default is one ring

describe("analyse wave model", () => {
  it("ships the owner's reviewed settings: one ring, slow (1400 ms at 0.25x = 5600 ms), strength 80", () => {
    expect(DEFAULT_WAVE).toMatchObject({ rings: 1, durationMs: 5600, amp: 0.8 });
    expect(waveFrame(DEFAULT_WAVE.leadMs + 10, ORIGIN, SIZE).rings).toHaveLength(1);
    expect(waveFrame(DEFAULT_WAVE.leadMs + 300, ORIGIN, SIZE).rings).toHaveLength(1);
  });

  it("draws nothing before the first ring leaves (lead pause)", () => {
    const f = waveFrame(DEFAULT_WAVE.leadMs - 1, ORIGIN, SIZE);
    expect(f.rings).toHaveLength(0);
    expect(f.done).toBe(false);
  });

  it("launches the rings one after another", () => {
    const { leadMs, staggerMs } = THREE;
    expect(waveFrame(leadMs + 10, ORIGIN, SIZE, false, THREE).rings).toHaveLength(1);
    expect(waveFrame(leadMs + staggerMs + 10, ORIGIN, SIZE, false, THREE).rings).toHaveLength(2);
    expect(waveFrame(leadMs + staggerMs * 2 + 10, ORIGIN, SIZE, false, THREE).rings).toHaveLength(3);
  });

  it("the front grows, thins and fades, and later rings are fainter", () => {
    const a = waveFrame(300, ORIGIN, SIZE).rings[0];
    const b = waveFrame(900, ORIGIN, SIZE).rings[0];
    expect(b.radius).toBeGreaterThan(a.radius);
    expect(b.thick).toBeLessThan(a.thick);
    expect(b.alpha).toBeLessThan(a.alpha);
    const three = waveFrame(THREE.leadMs + THREE.staggerMs * 2 + 200, ORIGIN, SIZE, false, THREE).rings;
    expect(three[0].alpha).toBeGreaterThan(three[2].alpha);
  });

  it("reaches the farthest corner by the end of the first ring", () => {
    const rMax = farthestCorner(ORIGIN.x, ORIGIN.y, SIZE.w, SIZE.h);
    const nearEnd = waveFrame(DEFAULT_WAVE.leadMs + DEFAULT_WAVE.durationMs - 5, ORIGIN, SIZE).rings[0];
    expect(nearEnd.radius).toBeGreaterThan(rMax * 0.99);
    // the corner distance really exceeds the screen diagonal's half, so the front leaves the screen
    expect(rMax).toBeGreaterThan(Math.hypot(SIZE.w / 2, SIZE.h / 2) * 0.9);
  });

  it("is done exactly when the last ring has finished, and draws nothing after", () => {
    const end = totalMs();
    expect(waveFrame(end - 1, ORIGIN, SIZE).done).toBe(false);
    const f = waveFrame(end, ORIGIN, SIZE);
    expect(f.done).toBe(true);
    expect(f.rings).toHaveLength(0);
    expect(waveFrame(end + 5000, ORIGIN, SIZE).done).toBe(true);
  });

  it("an orb docked at the bottom still reaches the far corner", () => {
    expect(farthestCorner(960, 1028, 1920, 1080)).toBeGreaterThan(1000);
  });

  it("reduced motion never travels: no rings, one wash that rises and falls", () => {
    const mid = waveFrame(DEFAULT_WAVE.leadMs + 300, ORIGIN, SIZE, true);
    expect(mid.rings).toHaveLength(0);
    expect(mid.wash).toBeGreaterThan(0.1);
    expect(mid.wash).toBeLessThan(0.2);
    expect(waveFrame(DEFAULT_WAVE.leadMs + 1, ORIGIN, SIZE, true).wash).toBeLessThan(0.01);
    expect(waveFrame(totalMs(DEFAULT_WAVE, true), ORIGIN, SIZE, true).done).toBe(true);
  });

  it("easing is clamped and monotonic", () => {
    expect(easeOutCubic(-1)).toBe(0);
    expect(easeOutCubic(2)).toBe(1);
    expect(easeOutCubic(0.5)).toBeGreaterThan(easeOutCubic(0.25));
  });
});

describe("answer-synced wave (plan 212)", () => {
  const rMax = farthestCorner(ORIGIN.x, ORIGIN.y, SIZE.w, SIZE.h);
  const lead = DEFAULT_WAVE.leadMs;

  it("keeps the owner's look: one ring at the reviewed strength", () => {
    const f = syncedFrame(lead + 50, null, ORIGIN, SIZE);
    expect(f.rings).toHaveLength(1);
    expect(f.rings[0].alpha).toBeLessThanOrEqual(DEFAULT_WAVE.amp);
    expect(f.rings[0].alpha).toBeGreaterThan(DEFAULT_WAVE.amp * 0.9);
  });

  it("while waiting it keeps moving outward but never finishes, even after a slow answer", () => {
    let last = 0;
    for (const t of [300, 1000, 2400, 4000, 8000, 11000]) {
      const f = syncedFrame(t, null, ORIGIN, SIZE);
      expect(f.done).toBe(false);
      expect(f.rings).toHaveLength(1);
      expect(f.rings[0].radius).toBeGreaterThan(last);
      expect(f.rings[0].radius).toBeLessThan(rMax * SYNC_WAVE.holdAt);
      expect(f.rings[0].alpha).toBeGreaterThanOrEqual(DEFAULT_WAVE.amp * SYNC_WAVE.floor - 1e-9);
      last = f.rings[0].radius;
    }
    expect(waitingProgress(1e9)).toBeLessThanOrEqual(SYNC_WAVE.holdAt);
    expect(waitingProgress(SYNC_WAVE.maxWaitMs)).toBeLessThan(SYNC_WAVE.holdAt);
  });

  it("when the answer arrives it sweeps from where it is to the edge and is gone in finishMs", () => {
    const doneAt = 2300; // the measured typical first word
    const at = syncedFrame(doneAt - 1, null, ORIGIN, SIZE).rings[0];
    const just = syncedFrame(doneAt + 1, doneAt, ORIGIN, SIZE).rings[0];
    // no jump back or teleport at the hand-over
    expect(Math.abs(just.radius - at.radius)).toBeLessThan(rMax * 0.02);
    const mid = syncedFrame(doneAt + SYNC_WAVE.finishMs / 2, doneAt, ORIGIN, SIZE).rings[0];
    expect(mid.radius).toBeGreaterThan(just.radius);
    expect(mid.alpha).toBeLessThan(just.alpha);
    const near = syncedFrame(doneAt + SYNC_WAVE.finishMs - 5, doneAt, ORIGIN, SIZE).rings[0];
    expect(near.radius).toBeGreaterThan(rMax * 0.99);
    expect(syncedFrame(doneAt + SYNC_WAVE.finishMs, doneAt, ORIGIN, SIZE).done).toBe(true);
  });

  it("a very fast answer still ends with a full sweep, never a cut", () => {
    const f = syncedFrame(200 + SYNC_WAVE.finishMs / 2, 200, ORIGIN, SIZE);
    expect(f.done).toBe(false);
    expect(f.rings[0].radius).toBeGreaterThan(rMax * 0.5);
    expect(syncedFrame(200 + SYNC_WAVE.finishMs, 200, ORIGIN, SIZE).done).toBe(true);
  });

  it("an answer before the ring left (inside the lead pause) sweeps out from the orb", () => {
    const f = syncedFrame(lead / 2 + 10, lead / 2, ORIGIN, SIZE);
    expect(f.rings).toHaveLength(1);
    expect(f.rings[0].alpha).toBeGreaterThan(0);
  });

  it("with no answer at all it finishes on its own after maxWaitMs", () => {
    expect(syncedFrame(SYNC_WAVE.maxWaitMs - 1, null, ORIGIN, SIZE).done).toBe(false);
    expect(syncedFrame(SYNC_WAVE.maxWaitMs + SYNC_WAVE.finishMs / 2, null, ORIGIN, SIZE).done).toBe(false);
    expect(syncedFrame(SYNC_WAVE.maxWaitMs + SYNC_WAVE.finishMs, null, ORIGIN, SIZE).done).toBe(true);
  });

  it("reduced motion keeps the calm wash and never travels", () => {
    const f = syncedFrame(lead + 300, null, ORIGIN, SIZE, true);
    expect(f.rings).toHaveLength(0);
    expect(f.wash).toBeGreaterThan(0);
  });
});
