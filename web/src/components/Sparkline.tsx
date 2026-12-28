interface SparklineProps {
  data: number[];
  color?: string;
  height?: number;
  width?: number | string;
  fillOpacity?: number;
  className?: string;
  secondary?: number[];
  secondaryColor?: string;
}

export function Sparkline({
  data,
  color = "#4ea1d3",
  height = 38,
  width = "100%",
  fillOpacity = 0.22,
  className = "",
  secondary,
  secondaryColor = "#e95420",
}: SparklineProps) {
  const safe = data.length >= 2 ? data : [0, ...data, 0];
  const allVals = secondary ? [...safe, ...secondary] : safe;
  const max = Math.max(...allVals, 1);
  const w = 160;
  const h = 44;

  const toPoints = (arr: number[]) =>
    arr.map((v, i) => {
      const x = (i / Math.max(arr.length - 1, 1)) * w;
      const y = h - 3 - (Math.max(0, v) / max) * (h - 7);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    });

  const pts = toPoints(safe);
  const area = `M0,${h} L${pts.join(" L")} L${w},${h} Z`;
  const line = `M${pts.join(" L")}`;

  const secPts = secondary && secondary.length >= 2 ? toPoints(secondary) : null;
  const gradId = `sg-${color.replace(/[^a-zA-Z0-9]/g, "")}`;

  return (
    <svg
      viewBox={`0 0 ${w} ${h}`}
      preserveAspectRatio="none"
      width={width}
      height={height}
      className={className}
    >
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity={fillOpacity} />
          <stop offset="100%" stopColor={color} stopOpacity={0} />
        </linearGradient>
      </defs>
      <path d={area} fill={`url(#${gradId})`} />
      <path d={line} fill="none" stroke={color} strokeWidth="1.8" strokeLinejoin="round" />
      {secPts && (
        <path
          d={`M${secPts.join(" L")}`}
          fill="none"
          stroke={secondaryColor}
          strokeWidth="1.5"
          strokeLinejoin="round"
        />
      )}
    </svg>
  );
}

interface DonutProps {
  running: number;
  stopped: number;
  size?: number;
}

export function DonutChart({ running, stopped, size = 56 }: DonutProps) {
  const total = Math.max(running + stopped, 1);
  const r = 21;
  const circ = 2 * Math.PI * r;
  const runDash = (running / total) * circ;
  const stopDash = (stopped / total) * circ;

  return (
    <svg width={size} height={size} viewBox="0 0 56 56" className="shrink-0">
      <circle cx="28" cy="28" r={r} fill="none" stroke="#3c3535" strokeWidth="7" />
      {stopped > 0 && (
        <circle
          cx="28"
          cy="28"
          r={r}
          fill="none"
          stroke="#d9483b"
          strokeWidth="7"
          strokeDasharray={`${stopDash} ${circ}`}
          strokeDashoffset={-runDash}
          transform="rotate(-90 28 28)"
        />
      )}
      {running > 0 && (
        <circle
          cx="28"
          cy="28"
          r={r}
          fill="none"
          stroke="#3fb950"
          strokeWidth="7"
          strokeDasharray={`${runDash} ${circ}`}
          transform="rotate(-90 28 28)"
        />
      )}
    </svg>
  );
}
