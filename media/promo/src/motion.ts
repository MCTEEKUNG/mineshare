import { Easing, interpolate } from "remotion";

export const tween = (time: number, start: number, end: number) =>
  interpolate(time, [start, end], [0, 1], {
    easing: Easing.bezier(0.42, 0, 0.16, 1),
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

export const visible = (t: number, start: number, end: number, fade = 0.32) =>
  tween(t, start, start + fade) - tween(t, end - fade, end);

export type Device = "linux" | "windows" | "android";
export const sizes = { linux: [480, 340], windows: [704, 510], android: [202, 430] } as const;
export const deskY = 742;

// Each shot changes only the horizontal centers and magnification. The bases
// stay on the same plane, including while control passes between screens.
const shots = [
  { at: 0, linux: [320, 1], windows: [940, 1], android: [1425, 1] },
  { at: 1.55, linux: [320, 1], windows: [940, 1], android: [1425, 1] },
  { at: 2.85, linux: [427, 1.45], windows: [1081, 0.76], android: [1456, 0.81] },
  { at: 6.05, linux: [427, 1.45], windows: [1081, 0.76], android: [1456, 0.81] },
  { at: 7.35, linux: [286, 0.87], windows: [906, 1.04], android: [1412, 0.96] },
  { at: 9.1, linux: [286, 0.87], windows: [906, 1.04], android: [1412, 0.96] },
  { at: 10.35, linux: [267, 0.83], windows: [844, 0.93], android: [1366, 1.26] },
  { at: 13.05, linux: [267, 0.83], windows: [844, 0.93], android: [1366, 1.26] },
  { at: 14.45, linux: [320, 1], windows: [940, 1], android: [1425, 1] },
];

const track = (t: number, times: number[], values: number[]) =>
  interpolate(t, times, values, {
    easing: Easing.bezier(0.56, 0, 0.24, 1),
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

export function pose(t: number, device: Device) {
  const values = (axis: number) =>
    track(
      t,
      shots.map((s) => s.at),
      shots.map((s) => s[device][axis]),
    );
  const x = values(0);
  const scale = values(1);
  const [width, height] = sizes[device];
  return { x, scale, left: x - (width * scale) / 2, top: deskY - height * scale };
}

export const linuxClick = 3;
export const windowsClick = 7.4;
export const search = 10.85;

// Fix each waypoint to its device at arrival. Interpolating both endpoints
// with the moving hardware would pull the pointer back during a crossing.
function at(time: number, device: Device, x: number, y: number, arc = 0) {
  const frame = pose(time, device);
  return { time, x: frame.left + x * frame.scale, y: frame.top + y * frame.scale, arc };
}

const waypoints = [
  at(1.12, "windows", 378, 266),
  at(linuxClick - 0.1, "linux", 28, 172, -44),
  at(linuxClick + 0.1, "linux", 28, 172),
  at(3.78, "linux", 385, 222, -17),
  at(6, "linux", 385, 222),
  at(windowsClick - 0.1, "windows", 399, 383, -53),
  at(windowsClick + 0.1, "windows", 399, 383),
  at(8.1, "windows", 526, 275, -16),
  at(9, "windows", 526, 275),
  at(10.46, "android", 84, 278, -54),
  at(11.1, "android", 84, 278),
  at(12, "android", 140, 251),
  at(13, "android", 140, 251),
  at(14.45, "windows", 378, 266, 25),
];

export function pointer(t: number) {
  const i = waypoints.findIndex((p) => p.time >= t);
  if (i < 0) return waypoints[waypoints.length - 1];
  if (i === 0) return waypoints[0];
  const a = waypoints[i - 1],
    b = waypoints[i];
  const k = Easing.bezier(0.48, 0, 0.28, 1)((t - a.time) / (b.time - a.time));
  return { x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k + b.arc * 4 * k * (1 - k) };
}
