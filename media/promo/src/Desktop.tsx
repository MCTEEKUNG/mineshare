import { linuxClick, visible, windowsClick } from "./motion";

const blue = "#4da3ff";
const note = "Blue hour";

// Layered folds with fine contour lines. The wallpaper is independent of
// the hardware scale so the closeups retain the same sharp edges.
const Wallpaper = ({ ubuntu }: { ubuntu: boolean }) => {
  const id = ubuntu ? "dusk" : "ice";
  const colors = ubuntu
    ? ["#200f50", "#883490", "#f6665e", "#ffb658", "#e33e73", "#672393", "#250d4e"]
    : ["#050f39", "#2d5dd9", "#159bff", "#a0eeff", "#3487ff", "#1b3ac4", "#07124e"];
  const fold = (i: number) =>
    `M-100 ${411 - i * 158} C136 ${537 - i * 650} ${310 - i * 141} ${-72 + i * 300} 489 ${24 + i * 285} S734 ${93 + i * 42} 832 -80`;
  return (
    <g transform={ubuntu ? "translate(-46 12) scale(.76 .74)" : "translate(10 10)"}>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="1" y2=".85">
          {colors.map((c, i) => (
            <stop key={c} offset={i / 6} stopColor={c} />
          ))}
        </linearGradient>
        <linearGradient id={id + "sky"} x2=".4" y2="1">
          <stop stopColor={colors[0]} />
          <stop offset=".65" stopColor={colors[1]} />
          <stop offset="1" stopColor={colors[2]} />
        </linearGradient>
        <linearGradient id={id + "shade"} x2=".14" y2="1">
          <stop stopColor={colors[3]} />
          <stop offset=".31" stopColor={colors[4]} />
          <stop offset=".57" stopColor={colors[5]} />
          <stop offset="1" stopColor={colors[6]} />
        </linearGradient>
      </defs>
      <rect width="684" height="400" fill={`url(#${id}sky)`} />
      <path d="M-10 65C250-174 328 540 725-47V437H-10Z" fill={`url(#${id})`} />
      <path d="M0 157C145 52 325 362 487 0H695V405H0Z" fill={`url(#${id}sky)`} />
      <path d={fold(0) + "V450H-100Z"} fill={`url(#${id}shade)`} />
      {Array.from({ length: 58 }, (_, i) => (
        <path
          key={i}
          d={fold(i / 57)}
          fill="none"
          stroke={colors[3]}
          strokeWidth={i === 0 ? 3 : 1}
          opacity={i === 0 ? 0.85 : 0.24}
        />
      ))}
      <path d="M0 431C45 113 429 325 700 42V431Z" fill={`url(#${id})`} />
      <path d="M-40 448C245 47 347 497 730 166V438Z" fill={`url(#${id}shade)`} />
      <path d="M127 450C355 210 553 438 700 96V450Z" fill={`url(#${id}sky)`} />
    </g>
  );
};

const AppIcon = ({ index }: { index: number }) => (
  <svg x="-12" y="-12" width="24" height="24" viewBox="0 0 24 24">
    {index === 0 && <path fill="#4da3ff" d="M2 2H11V11H2ZM13 2H22V11H13ZM2 13H11V22H2ZM13 13H22V22H13Z" />}
    {index === 1 && (
      <>
        <rect x="1" y="4" width="22" height="17" rx="4" fill="#141623" stroke="#9486ad" />
        <path d="M6 9L10 12L6 15M12 16H18" fill="none" stroke="white" strokeWidth="1.7" />
      </>
    )}
    {index === 2 && (
      <>
        <path d="M1 4H10L13 7H23V20H1Z" fill="#ffb334" />
        <rect x="1" y="9" width="22" height="12" rx="2" fill="#ffdb7a" />
      </>
    )}
    {index === 3 && (
      <>
        <rect x="3" y="2" width="17" height="20" rx="3" fill="#e6f6ff" />
        <path d="M6 7H17M6 11H17M6 15H13" stroke="#4089cf" strokeWidth="1.6" />
        <path d="M11 21L21 8" stroke="#f1a832" strokeWidth="3.5" />
      </>
    )}
    {index === 4 && (
      <>
        <circle cx="12" cy="12" r="11" fill="#39c6cb" />
        <path d="M3 14Q9 2 20 11Q17 5 14 4Q7 2 3 14M1 12Q12 20 22 15Q15 29 3 18Z" fill="#1650bd" />
      </>
    )}
  </svg>
);

const Indicators = ({ x, y }: { x: number; y: number }) => (
  <g transform={`translate(${x} ${y})`} fill="white">
    <path d="M0 1Q6-4 12 1L6 8Z M17 4H20L24 1V10L20 7H17Z" />
    <rect x="31" y="1" width="13" height="7" rx="1.5" />
  </g>
);

const LinuxDesktop = () => (
  <>
    <Wallpaper ubuntu />
    <rect x="10" y="12" width="460" height="16" fill="#14121b" />
    <rect x="18" y="18" width="14" height="4" rx="2" fill="white" />
    <circle cx="38" cy="20" r="2" fill="#aaa2ae" />
    <text x="240" y="23.5" fontSize="9" textAnchor="middle" fontWeight="600">
      10:24
    </text>
    <Indicators x={415} y={16} />
    <rect x="10" y="28" width="36" height="272" fill="#160820" opacity=".74" />
    {[4, 2, 1, 3].map((index, i) => (
      <g key={index} transform={`translate(28 ${61 + i * 37})`}>
        <AppIcon index={index} />
      </g>
    ))}
    {Array.from({ length: 9 }, (_, i) => (
      <circle key={i} cx={22 + (i % 3) * 6} cy={275 + Math.floor(i / 3) * 6} r="1.6" fill="white" />
    ))}
  </>
);

const WindowsDesktop = () => (
  <>
    <Wallpaper ubuntu={false} />
    <rect x="10" y="371" width="684" height="24" fill="#0a1227" opacity=".89" />
    {[0, 4, 2, 3].map((index, i) => (
      <g key={index} transform={`translate(${305 + 31 * i} 383) scale(.76)`}>
        <AppIcon index={index} />
      </g>
    ))}
    <Indicators x={592} y={379} />
    <text x="647" y="387" fontSize="10">
      10:24
    </text>
  </>
);

const nav = [
  ["Home", "M2 10L12 2L22 10V21H15V14H9V21H2Z"],
  ["Audio & Devices", "M2 9H6L12 3V21L6 15H2Z M16 8Q20 12 16 16M19 5Q26 12 19 19"],
  ["Files", "M5 2H14L20 8V22H5ZM14 2V8H20"],
  ["Settings", "M2 7H8M12 7H22M2 17H14M18 17H22M8 4V10M17 14V20"],
];

// A condensed version of Home. The peer tiles, sidebar and connection
// controls use the dark palette and copy from the desktop app.
const Home = ({ galaxy }: { galaxy: boolean }) => (
  <g transform="translate(48 37)" fontSize="12" fontWeight="600">
    <defs>
      <pattern id="dots" width="13" height="13" patternUnits="userSpaceOnUse">
        <circle cx="6" cy="6" r=".85" fill="#353535" />
      </pattern>
    </defs>
    <rect x="-2" y="4" width="612" height="311" rx="16" fill="#040b24" opacity=".52" />
    <rect width="608" height="307" rx="14" fill="black" stroke="#515d70" />
    <rect width="608" height="307" rx="14" fill="url(#dots)" />
    <rect x="6" y="6" width="143" height="295" rx="20" fill="#1b1b1b" />
    <path
      d="M21 36V22L31 32L41 22V36"
      stroke={blue}
      fill="none"
      strokeWidth="4.5"
      strokeLinecap="round"
      strokeLinejoin="round"
    />
    <text x="50" y="35" fontSize="16">
      MineShare
    </text>
    <rect x="14" y="56" width="127" height="31" rx="15" fill="#383838" />
    {nav.map(([name, path], i) => (
      <g key={name} transform={`translate(24 ${76 + i * 35})`}>
        <path
          transform="translate(0 -12) scale(.64)"
          fill="none"
          stroke={i ? "#b3b3b3" : blue}
          strokeWidth="2.4"
          strokeLinecap="round"
          strokeLinejoin="round"
          d={path}
        />
        <text x="23" fill={i ? "#cbcbcb" : "white"}>
          {name}
        </text>
      </g>
    ))}
    <circle cx="25" cy="275" r="4" fill="#8fe0b0" />
    <text x="37" y="279" fill="#ccc" fontSize="11">
      Connected
    </text>
    <path d="M543 14H551M563 10H570V17H563ZM584 10L591 17M584 17L591 10" stroke="#b3b3b3" fill="none" />
    <text x="166" y="54" fontSize="26" letterSpacing="-.96" fontWeight="700">
      Every screen. One workspace.
    </text>
    <text x="167" y="76" fontWeight="400" fill="#b3b3b3">
      Your mouse, keyboard and clipboard move with you.
    </text>
    <rect x="165" y="95" width="286" height="194" rx="19" fill="#2b2b2b" />
    <text x="180" y="121" fontSize="14">
      Your workspace
    </text>
    <rect x="177" y="135" width="262" height="141" rx="16" fill="#1b1b1b" />
    {[
      { x: 223, w: 72, h: 49, label: "Ubuntu", active: !galaxy },
      { x: 308, w: 78, h: 49, label: "This PC", active: false },
      { x: 393, w: 55, h: 90, label: "Galaxy", active: galaxy },
    ].map(({ x, w, h, label, active }, i) => (
      <g key={label} transform={`translate(${x} 205)`}>
        <rect
          x={-w / 2}
          y={-h / 2}
          width={w}
          height={h}
          rx="7"
          strokeWidth="1.6"
          stroke={i === 1 ? "#6b6b6b" : "#4074a8"}
          fill={active ? blue : i === 1 ? "#383838" : "#203044"}
        />
        <text y="4" textAnchor="middle" fontSize="12" fill={active ? "#05111f" : "#f5f5f5"}>
          {label}
        </text>
      </g>
    ))}
    <rect x="464" y="95" width="128" height="194" rx="19" fill="#2b2b2b" />
    <text x="480" y="121" fontSize="14">
      Latency
    </text>
    <text x="479" y="170" fontSize="43" fontWeight="700" fill={blue}>
      1.2
    </text>
    <text x="547" y="170" fontSize="16" fill="#b3b3b3">
      ms
    </text>
    <rect x="475" y="192" width="106" height="34" rx="17" fill="#080808" stroke={blue} />
    <text x="528" y="213" textAnchor="middle" fontSize="10.5">
      Disconnect &amp; pause
    </text>
    <rect x="475" y="238" width="106" height="34" rx="17" fill="#080808" stroke={blue} />
    <text x="528" y="260" textAnchor="middle">
      Add a device
    </text>
  </g>
);

const Editor = ({ ubuntu, t }: { ubuntu: boolean; t: number }) => {
  const open = visible(t, ubuntu ? linuxClick : windowsClick, ubuntu ? 9.9 : 9.55, 0.38);
  if (!open) return null;
  const typing = note.slice(
    0,
    [3.68, 3.82, 3.92, 4.02, 4.23, 4.34, 4.45, 4.56, 4.67].filter((s) => s <= t).length,
  );
  const value = ubuntu ? typing : t >= 8.1 ? note : "";
  const selected = ubuntu && t >= 5.05;
  const caret = !selected;
  const x = ubuntu ? 254 : 352;
  const y = ubuntu ? 165 : 194;
  return (
    <>
      {!ubuntu && <rect width="704" height="410" fill="#020613" opacity={open * 0.65} />}
      <g
        transform={`translate(${x} ${y + (1 - open) * 59}) scale(${(ubuntu ? 1 : 1.34) * (0.78 + 0.22 * open)})`}
        opacity={open}
      >
        <rect x="-174" y="-87" width="348" height="189" rx="14" fill="#030412" opacity=".35" />
        <rect
          x="-170"
          y="-92"
          width="340"
          height="184"
          rx="12"
          fill={ubuntu ? "#242327" : "#191d26"}
          stroke="#788091"
        />
        <path d="M-170 -58H170" stroke="#484854" />
        <text x="0" y="-70" fontSize="13.5" textAnchor="middle" fontWeight="600" fill="#d0d6e2">
          Notes
        </text>
        <path
          d="M-153 -78H-141M-153 -73H-141M144 -79L152 -71M152 -79L144 -71"
          stroke="#e1e3ec"
          strokeWidth="1.6"
          strokeLinecap="round"
        />
        {selected && <rect x="-139" y="-25" width="202" height="60" rx="4" fill="#135ea9" />}
        {!ubuntu && (
          <rect
            x="-139"
            y="-25"
            width="202"
            height="60"
            rx="4"
            fill={blue}
            opacity={visible(t, 8.06, 8.78, 0.23) * 0.36}
          />
        )}
        <text x="-135" y="20" fontWeight="600" fontSize="46" letterSpacing="-1.5">
          {value}
          {caret && (
            <tspan fontWeight="300" fill="#7dbbff">
              |
            </tspan>
          )}
        </text>
      </g>
    </>
  );
};

export const Desktop = ({ t, ubuntu, galaxy }: { t: number; ubuntu: boolean; galaxy: boolean }) => (
  <>
    {ubuntu ? (
      <LinuxDesktop />
    ) : (
      <>
        <WindowsDesktop />
        <Home galaxy={galaxy} />
      </>
    )}
    <Editor t={t} ubuntu={ubuntu} />
  </>
);
