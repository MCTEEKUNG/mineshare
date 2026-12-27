import { search, visible } from "./motion";

const Dashboard = ({ active }: { active: boolean }) => (
  <g fontSize="10.5">
    <text x="19" y="65" fontSize="24" fontWeight="650" letterSpacing="-.9">
      MineShare
    </text>
    <text x="20" y="84" fill="#b3b3b3" fontSize="12">
      Galaxy
    </text>
    <rect x="18" y="97" width="108" height="24" rx="12" fill="#222" />
    <circle cx="29" cy="109" r="3" fill="#8fe0b0" />
    <text x="38" y="113">
      เชื่อมต่อ 1 เครื่อง
    </text>
    <text x="19" y="151" fontSize="16" fontWeight="600">
      อุปกรณ์ของคุณ
    </text>
    <rect
      x="16"
      y="165"
      width="170"
      height="176"
      rx="19"
      fill="#2b2b2b"
      stroke={active ? "#4da3ff" : "#393939"}
      strokeWidth="1.5"
    />
    <rect x="29" y="182" width="23" height="15" rx="2" stroke="#4da3ff" strokeWidth="2" fill="none" />
    <path d="M40 197V202M34 202H46" stroke="#4da3ff" strokeWidth="2" />
    <text x="62" y="190" fontWeight="600" fontSize="14">
      Studio PC
    </text>
    <text x="62" y="205" fill="#cbcbcb" fontSize="9">
      Windows · เชื่อมต่อแล้ว
    </text>
    {active && (
      <text x="29" y="226" fill="#7dbbff">
        กำลังควบคุมมือถือ
      </text>
    )}
    {["เสียงคอมพิวเตอร์ → มือถือ", "เสียงมือถือ → คอมพิวเตอร์"].map((text, i) => (
      <g key={text} transform={`translate(28 ${249 + i * 47})`}>
        <text>{text}</text>
        <text y="15" fill="#b3b3b3" fontSize="9">
          {i ? "ส่งเสียงสื่อและเกมไปเครื่องนี้" : "ฟังเสียงเครื่องนี้บนมือถือ"}
        </text>
        <rect x="119" y="-5" width="28" height="17" rx="9" fill={i ? "#444" : "#4da3ff"} />
        <circle cx={i ? 127 : 138} cy="3.5" r="6" fill={i ? "#ccc" : "#09162b"} />
      </g>
    ))}
    <rect x="11" y="359" width="180" height="49" rx="16" fill="#1b1b1b" />
    <rect x="22" y="364" width="43" height="21" rx="11" fill="#254367" />
    <path
      d="M36 370H50V378H36ZM40 381H46M94 371H108M94 378H108M99 368V374M104 375V381M159 374V379M159 370V372"
      stroke="white"
      strokeWidth="1.6"
      fill="none"
    />
    <circle cx="159" cy="375" r="7.5" fill="none" stroke="white" strokeWidth="1.5" />
    {["อุปกรณ์", "ปรับแต่ง", "วิธีใช้"].map((text, i) => (
      <text key={text} x={43 + i * 58} y="399" textAnchor="middle">
        {text}
      </text>
    ))}
  </g>
);

export const Galaxy = ({ t, active }: { t: number; active: boolean }) => {
  const open = visible(t, search, 13.18, 0.33);
  const query = "Camera".slice(0, Math.max(0, Math.floor((t - 11.17) * 7.5)));
  return (
    <>
      <rect width="202" height="430" fill="#000" />
      <Dashboard active={active} />
      {open > 0 && (
        <g opacity={open}>
          <defs>
            <linearGradient id="finder" x1="0" x2=".7" y2="1">
              <stop stopColor="#101423" />
              <stop offset=".48" stopColor="#153560" />
              <stop offset="1" stopColor="#070d1a" />
            </linearGradient>
          </defs>
          <rect width="202" height="430" fill="url(#finder)" />
          <g transform={`translate(0 ${25 * (1 - open)})`}>
            <text x="23" y="83" fontSize="24" fontWeight="600">
              Finder
            </text>
            <rect x="17" y="102" width="168" height="45" rx="23" fill="#f4f9ff" />
            <circle cx="38" cy="122" r="7" stroke="#233250" strokeWidth="2.5" fill="none" />
            <path d="M43 127L49 133" stroke="#233250" strokeWidth="2.5" />
            <text x="56" y="132" fontSize="20" fontWeight="600" fill="#061127">
              {query}
              <tspan fill="#2886eb" fontWeight="400">
                |
              </tspan>
            </text>
            {query && (
              <g opacity={visible(t, 11.43, 13.45, 0.23)}>
                <rect x="17" y="164" width="168" height="75" rx="20" fill="#fff" opacity=".15" />
                <rect x="30" y="182" width="38" height="38" rx="12" fill="#ff5b6e" />
                <path d="M36 194H43L46 191H52L55 194H62V210H36Z" fill="white" />
                <circle cx="49" cy="202" r="5" fill="#b22040" />
                <text x="77" y="207" fontSize="18" fontWeight="600">
                  Camera
                </text>
              </g>
            )}
          </g>
        </g>
      )}
      <text x="23" y="21" fontSize="9" fontWeight="600">
        10:24
      </text>
      <path d="M148 15Q153 11 158 15L153 21ZM158 21L165 13V21Z" fill="#eee" />
      <rect x="169" y="14" width="12" height="6" rx="2" fill="#eee" />
      <rect x="72" y="414" width="58" height="3" rx="2" fill="#aaa" />
    </>
  );
};
