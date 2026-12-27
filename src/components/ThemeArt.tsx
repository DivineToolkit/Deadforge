/* Original decorations drawn for each theme (no game or company artwork). */

const G = "var(--accent)";
const L = "var(--lilac)";

function League() {
  // A hextech-style crystal in a gold frame, with filigree arcs and rune ticks.
  return (
    <svg viewBox="0 0 320 220" className="art-league">
      <defs>
        <linearGradient id="lg-gold" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#f0e6d2" />
          <stop offset=".45" stopColor="#c8aa6e" />
          <stop offset="1" stopColor="#785a28" />
        </linearGradient>
        <radialGradient id="lg-core" cx=".5" cy=".45" r=".6">
          <stop offset="0" stopColor="#cdfafa" />
          <stop offset=".35" stopColor="#0ac8b9" />
          <stop offset="1" stopColor="#005a82" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="lg-gem" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#cdfafa" />
          <stop offset=".5" stopColor="#0ac8b9" />
          <stop offset="1" stopColor="#0a323c" />
        </linearGradient>
      </defs>
      <circle cx="210" cy="110" r="96" fill="url(#lg-core)" opacity=".35" className="art-pulse" />
      <g fill="none" stroke="url(#lg-gold)" strokeWidth="1.5" opacity=".9">
        <circle cx="210" cy="110" r="78" />
        <circle cx="210" cy="110" r="70" strokeDasharray="2 6" />
        <path d="M132 110a78 78 0 0 1 22-54M288 110a78 78 0 0 1-22 54" strokeWidth="3" />
        <path d="M210 18v14M210 188v14M118 110h14M288 110h14" />
      </g>
      <g className="art-spin" style={{ transformOrigin: "210px 110px" }}>
        {Array.from({ length: 12 }, (_, i) => (
          <rect key={i} x="208.5" y="36" width="3" height="8" fill="#c8aa6e" opacity=".7" transform={`rotate(${i * 30} 210 110)`} />
        ))}
      </g>
      {/* the crystal */}
      <path d="M210 52l30 30-30 82-30-82z" fill="url(#lg-gem)" stroke="url(#lg-gold)" strokeWidth="2.5" />
      <path d="M210 52l-12 30h24zM198 82l12 82 12-82" fill="none" stroke="#cdfafa" strokeWidth="1" opacity=".7" />
      <path d="M180 82h60" stroke="url(#lg-gold)" strokeWidth="2" />
      {/* gold side wings */}
      <g fill="url(#lg-gold)">
        <path d="M168 92l-30-14 6 14-22 4 24 8-6 12z" opacity=".9" />
        <path d="M252 92l30-14-6 14 22 4-24 8 6 12z" opacity=".9" />
      </g>
      <g fill="#0ac8b9" className="art-motes">
        <circle cx="150" cy="170" r="2" />
        <circle cx="270" cy="50" r="1.6" />
        <circle cx="290" cy="160" r="2.2" />
        <circle cx="140" cy="60" r="1.4" />
      </g>
    </svg>
  );
}

function Deadlock() {
  // Art deco sunburst with a brass keyhole.
  return (
    <svg viewBox="0 0 320 220">
      <g stroke={L} strokeWidth="1" opacity=".35">
        {Array.from({ length: 19 }, (_, i) => {
          const a = Math.PI + (i * Math.PI) / 18;
          return <line key={i} x1="210" y1="180" x2={210 + Math.cos(a) * 160} y2={180 + Math.sin(a) * 160} />;
        })}
      </g>
      <g fill="none" stroke={L} strokeWidth="1.5" opacity=".7">
        <path d="M130 180a80 80 0 0 1 160 0" />
        <path d="M150 180a60 60 0 0 1 120 0" />
      </g>
      <circle cx="210" cy="122" r="34" fill="var(--panel)" stroke={G} strokeWidth="3" />
      <circle cx="210" cy="114" r="9" fill={L} />
      <path d="M204 118h12l4 24h-20z" fill={L} />
      <path d="M100 196h220" stroke={L} strokeWidth="1" opacity=".5" />
    </svg>
  );
}

function Christmas() {
  const ball = (x: number, y: number, r: number, c: string, _n: number) => (
    <g key={x}>
      <line x1={x} y1="0" x2={x} y2={y - r} stroke="#f3c969" strokeWidth="1" opacity=".6" />
      <circle cx={x} cy={y} r={r} fill={c} />
      <circle cx={x - r / 3} cy={y - r / 3} r={r / 4} fill="#fff" opacity=".45" />
      <rect x={x - 4} y={y - r - 5} width="8" height="6" rx="1" fill="#f3c969" />
    </g>
  );
  return (
    <svg viewBox="0 0 320 220">
      <path d="M100 18c40 10 80 14 120 8s70-10 100-2" fill="none" stroke="#2f6b46" strokeWidth="10" strokeLinecap="round" />
      <path d="M100 18c40 10 80 14 120 8s70-10 100-2" fill="none" stroke="#5fcf80" strokeWidth="2" strokeDasharray="3 5" opacity=".6" />
      {ball(150, 90, 18, "#c8303c", 1)}
      {ball(205, 130, 24, "#f3c969", 2)}
      {ball(262, 80, 16, "#5fcf80", 3)}
      {ball(300, 120, 12, "#de4450", 4)}
      <g fill="#fff" opacity=".8" className="art-twinkle">
        <path d="M120 160l2 6 6 2-6 2-2 6-2-6-6-2 6-2z" />
        <path d="M280 180l1.5 4 4 1.5-4 1.5-1.5 4-1.5-4-4-1.5 4-1.5z" />
      </g>
    </svg>
  );
}

function Moon() {
  return (
    <svg viewBox="0 0 320 220">
      <circle cx="220" cy="100" r="54" fill={L} opacity=".9" />
      <circle cx="244" cy="86" r="50" fill="var(--panel-2)" />
      <g fill="#fff" className="art-twinkle">
        {[
          [130, 40, 1.6], [160, 150, 1.2], [290, 40, 1.8], [300, 170, 1.3], [110, 110, 1], [270, 190, 1.1], [190, 30, 1.2],
        ].map(([x, y, r]) => <circle key={`${x}-${y}`} cx={x} cy={y} r={r} />)}
      </g>
    </svg>
  );
}

function Waves() {
  return (
    <svg viewBox="0 0 320 220">
      {[0, 1, 2, 3].map((i) => (
        <path
          key={i}
          className="art-wave"
          style={{ animationDelay: `${i * -1.2}s` }}
          d={`M60 ${110 + i * 26}c30-18 60-18 90 0s60 18 90 0 60-18 90 0 60 18 90 0`}
          fill="none"
          stroke={i % 2 ? G : L}
          strokeWidth={3 - i * 0.5}
          opacity={0.75 - i * 0.15}
        />
      ))}
      <circle cx="250" cy="60" r="22" fill={L} opacity=".25" />
    </svg>
  );
}

function Blossom() {
  const flower = (x: number, y: number, s: number) => (
    <g key={`${x}`} transform={`translate(${x} ${y}) scale(${s})`}>
      {[0, 72, 144, 216, 288].map((a) => (
        <ellipse key={a} cx="0" cy="-9" rx="6" ry="10" fill={L} opacity=".85" transform={`rotate(${a})`} />
      ))}
      <circle r="3.5" fill={G} />
    </g>
  );
  return (
    <svg viewBox="0 0 320 220">
      <path d="M320 30c-60 10-90 40-120 70s-60 60-90 70M220 82c10-20 30-30 50-30M170 128c-14-10-20-26-16-44" fill="none" stroke="#5a3a44" strokeWidth="4" strokeLinecap="round" />
      {flower(270, 52, 1.1)}
      {flower(200, 100, 1.3)}
      {flower(155, 84, 0.9)}
      {flower(120, 165, 1)}
      {flower(300, 30, 0.8)}
    </svg>
  );
}

function Sun() {
  return (
    <svg viewBox="0 0 320 220">
      <circle cx="215" cy="140" r="70" fill={L} opacity=".85" />
      <circle cx="215" cy="140" r="96" fill={G} opacity=".15" />
      {[0, 1, 2, 3, 4].map((i) => (
        <rect key={i} x="130" y={150 + i * 12} width="170" height={6 - i} fill="var(--panel-2)" />
      ))}
      <path d="M90 214h230" stroke={G} strokeWidth="2" opacity=".6" />
    </svg>
  );
}

function Toxic() {
  return (
    <svg viewBox="0 0 320 220">
      <g transform="translate(215 110)">
        <circle r="70" fill="none" stroke={L} strokeWidth="2" opacity=".35" />
        {[0, 120, 240].map((a) => (
          <path key={a} d="M0-14A14 14 0 0 1 12-7L44-26A50 50 0 0 0 0-50z" fill={G} transform={`rotate(${a})`} />
        ))}
        <circle r="9" fill={L} />
      </g>
      <g fill={L} opacity=".6" className="art-bubbles">
        <circle cx="120" cy="180" r="6" />
        <circle cx="140" cy="150" r="3" />
        <circle cx="300" cy="170" r="5" />
      </g>
    </svg>
  );
}

function Crown() {
  return (
    <svg viewBox="0 0 320 220">
      <path d="M150 150l-10-70 40 36 30-56 30 56 40-36-10 70z" fill={L} stroke={G} strokeWidth="3" strokeLinejoin="round" />
      <rect x="150" y="150" width="130" height="18" rx="3" fill={L} stroke={G} strokeWidth="3" />
      {[175, 215, 255].map((x) => <circle key={x} cx={x} cy="159" r="5" fill={G} />)}
      {[140, 210, 290].map((x, i) => <circle key={x} cx={x} cy={[80, 60, 80][i]} r="6" fill={G} />)}
    </svg>
  );
}

function Frost() {
  const flake = (x: number, y: number, s: number) => (
    <g key={x} transform={`translate(${x} ${y}) scale(${s})`} stroke={L} strokeWidth="2.5" strokeLinecap="round" fill="none">
      {[0, 60, 120].map((a) => (
        <g key={a} transform={`rotate(${a})`}>
          <path d="M0-30V30M-8-22l8 8 8-8M-8 22l8-8 8 8" />
        </g>
      ))}
    </g>
  );
  return (
    <svg viewBox="0 0 320 220">
      <path d="M90 220l60-80 30 34 40-70 50 74 30-30 40 72z" fill={G} opacity=".35" />
      <path d="M220 104l-12 20 12-4 12 4z" fill="#fff" opacity=".6" />
      {flake(250, 60, 1)}
      {flake(150, 70, 0.6)}
      {flake(300, 150, 0.5)}
    </svg>
  );
}

function Gem() {
  return (
    <svg viewBox="0 0 320 220">
      <path d="M170 70h90l30 34-75 86-75-86z" fill={G} opacity=".9" />
      <path d="M170 70l15 34h60l15-34M140 104h150M185 104l30 86 30-86" fill="none" stroke={L} strokeWidth="1.5" opacity=".8" />
      <circle cx="215" cy="130" r="100" fill={L} opacity=".06" />
    </svg>
  );
}

function Blade() {
  return (
    <svg viewBox="0 0 320 220">
      <path d="M290 20L170 150l14 14L304 34z" fill={L} opacity=".9" />
      <path d="M160 140l30 30M150 182l22-22" stroke={G} strokeWidth="8" strokeLinecap="round" />
      <path d="M120 200c40-20 90-20 140 0" stroke={G} strokeWidth="2" fill="none" opacity=".5" />
    </svg>
  );
}

function Rings() {
  return (
    <svg viewBox="0 0 320 220">
      {[30, 50, 70, 90].map((r, i) => (
        <circle key={r} cx="215" cy="110" r={r} fill="none" stroke={L} strokeWidth="1" opacity={0.5 - i * 0.1} />
      ))}
      <circle cx="215" cy="110" r="10" fill={L} opacity=".6" />
    </svg>
  );
}

function Orbs() {
  return (
    <svg viewBox="0 0 320 220">
      <circle cx="230" cy="90" r="70" fill={G} opacity=".35" className="art-pulse" />
      <circle cx="160" cy="140" r="36" fill={L} opacity=".3" />
      <circle cx="290" cy="160" r="22" fill={L} opacity=".4" />
    </svg>
  );
}

const ART: Record<string, () => JSX.Element> = {
  league: League,
  deadlock: Deadlock,
  christmas: Christmas,
  midnight: Moon,
  ocean: Waves,
  sakura: Blossom,
  sunset: Sun,
  toxic: Toxic,
  royal: Crown,
  arctic: Frost,
  emerald: Gem,
  crimson: Blade,
  mono: Rings,
  celestial: Orbs,
};

/** The current theme's picture, for the Home banner. */
export function HeroArt({ theme }: { theme: string }) {
  const A = ART[theme] ?? Orbs;
  return (
    <div className="theme-art" aria-hidden>
      <A />
    </div>
  );
}
