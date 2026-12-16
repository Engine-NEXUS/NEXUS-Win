/**
 * Which camera Hand Mode uses. Taking the system's first camera failed on a laptop with Samsung "Camera Share" (a
 * phone-as-webcam device that cannot be read with no phone connected, live 2026-12-11), so real cameras are tried
 * first and every other one after them.
 */
export type CameraDevice = { deviceId: string; label: string; kind: string };

const VIRTUAL = /camera share|virtual|obs\b|droidcam|iriun|manycam|snap camera|phone|nvidia broadcast/i;

/** Video inputs, real cameras before virtual ones, otherwise in the system's order. */
export function orderCameras(devices: CameraDevice[]): CameraDevice[] {
  const video = devices.filter((d) => d.kind === "videoinput" && d.deviceId);
  return [...video.filter((d) => !VIRTUAL.test(d.label)), ...video.filter((d) => VIRTUAL.test(d.label))];
}

/** Open the first camera that works. `open(undefined)` is the system default; the first error is the one thrown. */
export async function openFirstWorking<T>(
  devices: CameraDevice[],
  open: (deviceId: string | undefined) => Promise<T>,
): Promise<{ value: T; label: string }> {
  const candidates = orderCameras(devices);
  let first: unknown;
  for (const d of candidates) {
    try {
      return { value: await open(d.deviceId), label: d.label || "camera" };
    } catch (e) {
      first ??= e;
    }
  }
  try {
    return { value: await open(undefined), label: "default camera" };
  } catch (e) {
    throw first ?? e;
  }
}
