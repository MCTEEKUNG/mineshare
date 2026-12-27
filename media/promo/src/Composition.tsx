import { AbsoluteFill, Img, staticFile, useCurrentFrame, useVideoConfig } from "remotion";
import appIcon from "../../../ui/src/assets/mineshare-app-icon.svg";
import androidMark from "../../../docs/media/os/android.svg";
import { Desktop } from "./Desktop";
import { Galaxy } from "./Galaxy";
import { Finishes, Hardware } from "./Hardware";
import {
  type Device,
  linuxClick,
  pointer,
  pose,
  search,
  sizes,
  tween,
  visible,
  windowsClick,
} from "./motion";

const devices: Device[] = ["linux", "windows", "android"];
const platforms = {
  linux: ["Ubuntu", staticFile("ubuntu-cof.svg")],
  windows: ["Windows", staticFile("windows-mark.svg")],
  android: ["Android", androidMark],
};

const Backdrop = () => (
  <>
    <defs>
      <radialGradient id="sky" cx=".57" cy=".84" r=".76">
        <stop stopColor="#225fa6" />
        <stop offset=".35" stopColor="#102b57" />
        <stop offset=".72" stopColor="#081125" />
        <stop offset="1" stopColor="#05080e" />
      </radialGradient>
      <radialGradient id="light">
        <stop stopColor="#81caff" stopOpacity=".75" />
        <stop offset=".55" stopColor="#3785ef" stopOpacity=".23" />
        <stop offset="1" stopColor="#387eed" stopOpacity="0" />
      </radialGradient>
      <linearGradient id="floor" x2="0" y2="1">
        <stop stopColor="#0b1832" stopOpacity="0" />
        <stop offset=".27" stopColor="#0b1832" stopOpacity=".7" />
        <stop offset=".68" stopColor="#060c17" />
        <stop offset="1" stopColor="#05080e" />
      </linearGradient>
      <pattern id="stars" width="22" height="22" patternUnits="userSpaceOnUse">
        <circle cx="11" cy="11" r="1.15" fill="#bbdaff" opacity=".21" />
      </pattern>
      <linearGradient id="fade" x2="0" y2="1">
        <stop stopOpacity="0" />
        <stop offset=".42" stopColor="white" />
        <stop offset=".85" stopOpacity="0" />
      </linearGradient>
      <mask id="skyline">
        <rect width="1600" height="800" fill="url(#fade)" />
      </mask>
    </defs>
    <rect width="1600" height="900" fill="url(#sky)" />
    <rect width="1600" height="805" fill="url(#stars)" mask="url(#skyline)" />
    <ellipse cx="858" cy="670" rx="940" ry="108" fill="url(#light)" />
    <rect y="652" width="1600" height="248" fill="url(#floor)" />
    <ellipse cx="840" cy="725" rx="820" ry="52" fill="url(#light)" opacity=".65" />
    <path
      d="M0 -16L15 -10V0Q15 10 0 17Q-15 10 -15 0V-10Z M-7 -1L-2 4L7 -5"
      transform="translate(1334 65)"
      stroke="#82beff"
      strokeWidth="2.6"
      strokeLinejoin="round"
      strokeLinecap="round"
      fill="none"
    />
    <text x="1535" y="74" textAnchor="end" fontSize="25" fill="#c5d4e8" fontWeight="500">
      Encrypted LAN
    </text>
    <text x="129" y="77" fontSize="36" fontWeight="650" letterSpacing="-1.4">
      MineShare
    </text>
  </>
);

const Headline = ({ t }: { t: number }) => {
  const captions: [string, string, number, number][] = [
    ["One cursor.", "Three screens.", -1, 2],
    ["Your keyboard", "follows.", 1.84, 5.18],
    ["Copy here.", "Paste there.", 5.02, 9.59],
    ["Find apps on", "Galaxy.", 9.43, 13.65],
    ["One cursor.", "Three screens.", 13.49, 16],
  ];
  return (
    <div
      style={{
        position: "absolute",
        top: 99,
        width: "100%",
        height: 96,
        fontWeight: 650,
        letterSpacing: -3.7,
        fontSize: 82,
        lineHeight: "96px",
        textAlign: "center",
      }}
    >
      {captions.map(([main, detail, start, end]) => {
        const alpha = visible(t, start, end, 0.35);
        if (!alpha) return null;
        const offset = (1 - tween(t, start, start + 0.4) - tween(t, end - 0.36, end)) * 28;
        return (
          <div
            key={start}
            style={{
              position: "absolute",
              width: "100%",
              opacity: alpha,
              transform: `translateY(${offset}px)`,
            }}
          >
            {main}{" "}
            <span
              style={{
                background: "linear-gradient(105deg,#acdfff,#4da3ff 85%)",
                backgroundClip: "text",
                color: "transparent",
              }}
            >
              {detail}
            </span>
          </div>
        );
      })}
    </div>
  );
};

const EdgeLight = ({ t, device }: { t: number; device: Device }) => {
  const cursor = pointer(t);
  const speed = Math.abs(pointer(t + 0.05).x - pointer(t - 0.05).x);
  if (speed < 6) return null;
  const { left, top, scale } = pose(t, device);
  const [width] = sizes[device];
  const edge = (x: number) => {
    const distance = Math.abs(cursor.x - (left + x * scale));
    const light = (1 - tween(distance, 12, 190)) * tween(speed, 6, 42);
    if (!light) return null;
    const y = (cursor.y - top) / scale;
    return (
      <g opacity={light}>
        <ellipse cx={x} cy={y} rx="70" ry="118" fill="url(#light)" />
        <ellipse cx={x} cy={y} rx="13" ry="101" fill="url(#light)" />
        <ellipse cx={x} cy={y} rx="2.5" ry={55 * light} fill="#ccefff" />
      </g>
    );
  };
  return (
    <>
      {device !== "linux" && edge(1)}
      {device !== "android" && edge(width - 1)}
    </>
  );
};

const Pointer = ({ t, phone }: { t: number; phone: boolean }) => {
  const { x, y } = pointer(t);
  const click = [linuxClick, windowsClick].find((s) => t >= s - 0.1 && t < s + 0.52);
  const ring = click ? tween(t, click, click + 0.52) : 0;
  const press = click ? 1 - 0.22 * visible(t, click - 0.1, click + 0.23, 0.1) : 1;
  return (
    <>
      {Array.from({ length: 15 }, (_, i) => {
        const a = pointer(t - (i + 1) * 0.014);
        const b = pointer(t - i * 0.014);
        if (Math.hypot(b.x - a.x, b.y - a.y) < 0.15) return null;
        return (
          <line
            key={i}
            x1={a.x}
            y1={a.y}
            x2={b.x}
            y2={b.y}
            stroke="#76c9ff"
            strokeWidth={9 - 0.53 * i}
            strokeLinecap="round"
            opacity={0.7 - 0.046 * i}
          />
        );
      })}
      <g transform={`translate(${x} ${y})`}>
        {click && (
          <circle r={8 + ring * 44} opacity={1 - ring} stroke="#9dddff" strokeWidth="4" fill="#76c9ff44" />
        )}
        <g
          transform={`scale(${press})`}
          style={{ filter: "drop-shadow(0 2px 4px #02081899) drop-shadow(0 0 9px #298cff90)" }}
        >
          <path
            d={phone ? "M0 0V33L8 25L15 41L21 38L14 22H27Z" : "M0 0L7 47L17 34L26 52L35 47L26 30L43 28Z"}
            fill={phone ? "#4da3ff" : "white"}
            stroke={phone ? "#bde3ff" : "#0b1c39"}
            strokeWidth="3"
            strokeLinejoin="round"
          />
        </g>
      </g>
    </>
  );
};

const shortcuts: [Device, string, number, number][] = [
  ["linux", "C", 4.86, 6.62],
  ["windows", "V", 7.86, 9.04],
  ["android", "F", search - 0.28, 11.92],
];

const Label = ({ device, t }: { device: Device; t: number }) => {
  const { x } = pose(t, device);
  const [name, src] = platforms[device];
  const combo = shortcuts.find(([key, , start, end]) => key === device && t >= start && t < end);
  const alpha = combo ? visible(t, combo[2], combo[3], 0.14) : 0;
  return (
    <div
      style={{
        position: "absolute",
        left: x - 125,
        top: 784,
        width: 250,
        height: 66,
        display: "grid",
        placeItems: "center",
        fontWeight: 600,
        fontSize: 30,
        letterSpacing: "-.75px",
      }}
    >
      <div
        style={{ position: "absolute", display: "flex", alignItems: "center", gap: 14, opacity: 1 - alpha }}
      >
        <Img
          src={src}
          style={{ width: device === "android" ? 45 : 30, height: device === "android" ? 45 : 30 }}
        />
        {name}
      </div>
      {combo && (
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: 12,
            opacity: alpha,
            transform: `translateY(${10 - 10 * alpha}px)`,
          }}
        >
          {["Ctrl", "+", t < 5.48 ? "A" : combo[1]].map((key) =>
            key === "+" ? (
              <span key={key} style={{ color: "#86baff" }}>
                +
              </span>
            ) : (
              <span
                key={key}
                style={{
                  lineHeight: "51px",
                  padding: "0 15px",
                  borderRadius: 13,
                  background: "#192e50",
                  border: "2px solid #7bbaff",
                  boxShadow: "0 4px 0 #275694",
                }}
              >
                {key}
              </span>
            ),
          )}
        </div>
      )}
    </div>
  );
};

export const DeskStory = () => {
  const frame = useCurrentFrame();
  const { fps, width } = useVideoConfig();
  const t = frame / fps;
  const phone = pointer(t).x >= pose(t, "android").left;
  return (
    <AbsoluteFill
      style={{
        background: "#05080e",
        fontFamily: '"Segoe UI Variable","Segoe UI","Leelawadee UI",sans-serif',
        color: "#f5f7ff",
      }}
    >
      <div
        style={{
          position: "absolute",
          width: 1600,
          height: 900,
          scale: width / 1600,
          transformOrigin: "top left",
        }}
      >
        <svg width="1600" height="900" fill="#f5f5f5">
          <Finishes />
          <Backdrop />
          {devices.map((device) => {
            const { left, top, scale } = pose(t, device);
            const [w, h] = sizes[device];
            return (
              <g key={device} transform={`translate(${left} ${top}) scale(${scale})`}>
                <ellipse cx={w / 2} cy={h - 4} rx={w * 0.71} ry="37" opacity=".26" fill="url(#light)" />
                <Hardware device={device}>
                  {device === "android" ? (
                    <Galaxy t={t} active={phone} />
                  ) : (
                    <Desktop t={t} ubuntu={device === "linux"} galaxy={phone} />
                  )}
                </Hardware>
                <EdgeLight device={device} t={t} />
              </g>
            );
          })}
          <Pointer t={t} phone={phone} />
        </svg>
        <Img src={appIcon} style={{ position: "absolute", width: 61, height: 61, top: 35, left: 58 }} />
        <Headline t={t} />
        {devices.map((device) => (
          <Label key={device} device={device} t={t} />
        ))}
      </div>
    </AbsoluteFill>
  );
};
