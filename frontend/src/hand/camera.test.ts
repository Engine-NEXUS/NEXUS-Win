import { describe, expect, it } from "vitest";
import { openFirstWorking, orderCameras } from "./camera";

const share = { deviceId: "s", label: "Camera Share", kind: "videoinput" };
const intel = { deviceId: "i", label: "Intel(R) PTL AVStream Camera", kind: "videoinput" };
const mic = { deviceId: "m", label: "Microphone", kind: "audioinput" };

describe("hand mode camera choice", () => {
  it("tries the real camera before the virtual one, and never a microphone", () => {
    expect(orderCameras([share, mic, intel]).map((d) => d.deviceId)).toEqual(["i", "s"]);
  });

  it("moves on when a camera cannot be read", async () => {
    const tried: (string | undefined)[] = [];
    const r = await openFirstWorking([intel, share], async (id) => {
      tried.push(id);
      if (id === "i") throw new Error("NotReadableError");
      return `stream:${id}`;
    });
    expect(r).toEqual({ value: "stream:s", label: "Camera Share" });
    expect(tried).toEqual(["i", "s"]);
  });

  it("falls back to the default camera when none are listed", async () => {
    const r = await openFirstWorking([], async (id) => `stream:${id}`);
    expect(r.value).toBe("stream:undefined");
  });

  it("reports the first failure when nothing opens", async () => {
    await expect(
      openFirstWorking([intel, share], async (id) => {
        throw new Error(`fail-${id}`);
      }),
    ).rejects.toThrow("fail-i");
  });
});
