import type { ReactNode } from "react";
import { sizes, type Device } from "./motion";

export const Finishes = () => (
  <defs>
    <linearGradient id="alloy">
      <stop stopColor="#4a5568" />
      <stop offset=".012" stopColor="#bac9de" />
      <stop offset=".036" stopColor="#667387" />
      <stop offset=".27" stopColor="#343b4c" />
      <stop offset=".7" stopColor="#636f82" />
      <stop offset=".95" stopColor="#969fb0" />
      <stop offset=".99" stopColor="#414855" />
      <stop offset="1" stopColor="#8e9bac" />
    </linearGradient>
    <linearGradient id="bezel" x2=".15" y2="1">
      <stop stopColor="#b1c0da" />
      <stop offset=".06" stopColor="#57657d" />
      <stop offset=".52" stopColor="#232932" />
      <stop offset=".86" stopColor="#64728a" />
      <stop offset="1" stopColor="#20262f" />
    </linearGradient>
    <linearGradient id="neck" x2="0" y2="1">
      <stop stopColor="#060910" />
      <stop offset=".22" stopColor="#10151e" />
      <stop offset=".74" stopColor="#475165" />
      <stop offset=".9" stopColor="#7b879e" />
      <stop offset="1" stopColor="#2e394a" />
    </linearGradient>
    <linearGradient id="lip" x2="0" y2="1">
      <stop stopColor="#ccd4e8" />
      <stop offset=".15" stopColor="#7b8499" />
      <stop offset=".56" stopColor="#475163" />
      <stop offset="1" stopColor="#0d111b" />
    </linearGradient>
    <radialGradient id="contact">
      <stop stopColor="black" />
      <stop offset=".66" stopColor="black" stopOpacity=".87" />
      <stop offset="1" stopColor="black" stopOpacity="0" />
    </radialGradient>
    <clipPath id="linux">
      <rect x="10" y="12" width="460" height="288" rx="5" />
    </clipPath>
    <clipPath id="windows">
      <rect x="10" y="10" width="684" height="385" rx="3" />
    </clipPath>
    <clipPath id="android">
      <rect x="7" y="7" width="188" height="416" rx="25" />
    </clipPath>
  </defs>
);

const Monitor = () => (
  <>
    <path d="M296 387H408L416 495H288Z" fill="url(#neck)" stroke="#718199" strokeWidth="1.4" />
    <path d="M237 491H467L491 503H213Z" fill="url(#alloy)" />
    <rect x="212" y="502" width="280" height="8" rx="3" fill="url(#lip)" />
    <rect width="704" height="410" rx="15" fill="url(#bezel)" />
    <rect x="2" y="2" width="700" height="406" rx="13" fill="#080a10" />
    <path d="M4 397H700V399Q700 407 691 407H13Q4 407 4 399Z" fill="#1c212b" />
    <rect x="666" y="401" width="6" height="2" rx="1" fill="#e1f6ff" />
  </>
);

const Laptop = () => (
  <>
    <rect width="480" height="326" rx="18" fill="url(#bezel)" />
    <rect x="2" y="2" width="476" height="322" rx="16" fill="#080a10" />
    <circle cx="240" cy="6.7" r="2.4" fill="#2e3541" />
    <circle cx="240" cy="6.7" r="1.6" fill="#091022" />
    <circle cx="240.5" cy="6.2" r=".7" fill="#5896bd" />
    <rect x="17" y="310" width="446" height="10" rx="4" fill="#1b2029" />
    <path d="M0 317H480L516 324H-36Z" fill="#56637a" />
    <path d="M-37 324H517Q517 340 491 340H-11Q-37 340 -37 324" fill="url(#lip)" />
    <path d="M-37 324H517V329H-37Z" fill="url(#alloy)" />
    <path d="M185 323H295Q295 330 286 330H194Q185 330 185 323" fill="#263040" />
    <path d="M-36 324H185M295 324H516" stroke="#dbe7ff" strokeWidth="1.3" />
  </>
);

const Phone = () => (
  <>
    <rect x="196" y="86" width="9" height="66" rx="4" fill="url(#alloy)" />
    <rect x="196" y="174" width="9" height="33" rx="4" fill="url(#alloy)" />
    <rect width="202" height="430" rx="32" fill="url(#bezel)" stroke="url(#alloy)" strokeWidth="2" />
    <rect x="2.5" y="2.5" width="197" height="425" rx="30" fill="#06070a" />
  </>
);

export const Hardware = ({ device, children }: { device: Device; children: ReactNode }) => {
  const [w, h] = sizes[device];
  return (
    <>
      <ellipse cx={w / 2} cy={h} rx={device === "windows" ? 226 : w * 0.69} ry="13" fill="url(#contact)" />
      {device === "linux" ? <Laptop /> : device === "windows" ? <Monitor /> : <Phone />}
      <g clipPath={`url(#${device})`}>{children}</g>
      {device === "android" && <circle cx="101" cy="17" r="4.3" fill="#050610" stroke="#242932" />}
    </>
  );
};
