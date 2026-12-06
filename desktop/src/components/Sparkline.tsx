import React, { useId } from "react";

interface SparklineProps {
  values: number[];
  color: string;
  height?: number;
  minFloor?: number;
}

export const Sparkline: React.FC<SparklineProps> = ({
  values,
  color,
  height = 56,
  minFloor = 0,
}) => {
  const gradId = useId();
  const width = 320;

  if (values.length < 2) {
    return (
      <div
        style={{ height }}
        className="w-full flex items-center justify-center text-[11px] text-zinc-600"
      >
        Waiting for telemetry…
      </div>
    );
  }

  const min = Math.min(minFloor, ...values);
  const max = Math.max(...values, min + 1);
  const span = max - min;

  const pts = values.map((v, i) => {
    const x = (i / (values.length - 1)) * width;
    const y = height - 4 - ((v - min) / span) * (height - 10);
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });

  const linePath = `M ${pts.join(" L ")}`;
  const areaPath = `${linePath} L ${width},${height} L 0,${height} Z`;

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      className="w-full overflow-visible"
      style={{ height }}
    >
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity="0.28" />
          <stop offset="100%" stopColor={color} stopOpacity="0.0" />
        </linearGradient>
      </defs>
      <line
        x1="0"
        y1={height * 0.5}
        x2={width}
        y2={height * 0.5}
        stroke="rgba(255,255,255,0.05)"
        strokeDasharray="3 3"
      />
      <path d={areaPath} fill={`url(#${gradId})`} />
      <path
        d={linePath}
        fill="none"
        stroke={color}
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
};
