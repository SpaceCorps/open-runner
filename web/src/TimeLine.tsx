import { useState } from "react";
import { cn, typeScale } from "@spacecorps/components/ui";

import { round, timeTicks } from "./analytics.ts";
import type { AnalyticsJob } from "./api.ts";
import { span } from "./format.ts";

const day = (t: number) =>
  new Date(t * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short" });
const moment = (t: number) =>
  new Date(t * 1000).toLocaleString(undefined, {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });

/** How long each run took, as a line through time. A failed run is a hollow red point. */
export function TimeLine({ runs }: { runs: AnalyticsJob["recent"] }) {
  const [over, setOver] = useState<number | null>(null);
  const points = [...runs].sort((a, b) => a.ended - b.ended);
  const scale = timeTicks(Math.max(0, ...points.map((p) => p.seconds)));
  const labels = scale.map(round);
  const top = scale.at(-1)!;
  const gutter = { width: `${Math.max(...labels.map((l) => l.length))}ch` };
  const first = points[0]?.ended ?? 0;
  const last = points.at(-1)?.ended ?? 0;
  // A little in from both sides, so that no point is cut.
  const x = (i: number) =>
    last > first ? 2 + ((points[i]!.ended - first) / (last - first)) * 96 : 50;
  const y = (seconds: number) => (top > 0 ? (seconds / top) * 100 : 0);
  const name = (p: (typeof points)[number]) =>
    `${moment(p.ended)}: ${span(p.seconds)}${p.failed ? ", failed" : ""}`;
  const at = over === null ? undefined : points[over];

  /** The point nearest to the mouse. */
  const point = (e: React.MouseEvent<HTMLDivElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const mouse = ((e.clientX - box.left) / box.width) * 100;
    let nearest = 0;
    points.forEach((_, i) => {
      if (Math.abs(x(i) - mouse) < Math.abs(x(nearest) - mouse)) nearest = i;
    });
    setOver(nearest);
  };

  return (
    <div className="flex flex-col gap-1">
      <div className="mt-2 flex gap-2">
        <div
          className={cn(typeScale.caption, "relative shrink-0 tabular-nums text-muted-foreground")}
          style={gutter}
          aria-hidden="true"
        >
          {scale.map((v, i) => (
            <span
              key={v}
              className="absolute right-0 translate-y-1/2 leading-none whitespace-nowrap"
              style={{ bottom: `${y(v)}%` }}
            >
              {labels[i]}
            </span>
          ))}
        </div>
        <div
          className="relative h-40 min-w-0 flex-1 border-b border-l"
          onMouseMove={point}
          onMouseLeave={() => setOver(null)}
        >
          {scale.slice(1).map((v) => (
            <div
              key={v}
              className="pointer-events-none absolute inset-x-0 border-t border-border/60"
              style={{ bottom: `${y(v)}%` }}
              aria-hidden="true"
            />
          ))}
          <svg
            className="absolute inset-0 h-full w-full overflow-visible"
            viewBox="0 0 100 100"
            preserveAspectRatio="none"
            aria-hidden="true"
          >
            <polyline
              points={points.map((p, i) => `${x(i)},${100 - y(p.seconds)}`).join(" ")}
              fill="none"
              stroke="var(--series-1)"
              strokeWidth="2"
              strokeLinejoin="round"
              strokeLinecap="round"
              vectorEffect="non-scaling-stroke"
            />
          </svg>
          {points.map((p, i) => (
            <span
              key={`${p.ended} ${i}`}
              tabIndex={0}
              aria-label={name(p)}
              onFocus={() => setOver(i)}
              onBlur={() => setOver(null)}
              className={cn(
                "absolute size-2 -translate-x-1/2 translate-y-1/2 rounded-full focus-visible:ring-2 focus-visible:ring-ring",
                p.failed ? "border-2 border-destructive bg-card" : "bg-(--series-1)",
                over === i && "size-3",
              )}
              style={{ left: `${x(i)}%`, bottom: `${y(p.seconds)}%` }}
            />
          ))}
          {at ? (
            <div
              className={cn(
                typeScale.caption,
                "pointer-events-none absolute top-0 z-10 rounded-md border bg-card p-2 whitespace-nowrap tabular-nums shadow-md",
              )}
              style={x(over!) < 50 ? { left: `${x(over!) + 2}%` } : { right: `${102 - x(over!)}%` }}
            >
              {name(at)}
            </div>
          ) : null}
        </div>
      </div>
      <div className="flex gap-2" aria-hidden="true">
        <span className={cn(typeScale.caption, "shrink-0")} style={gutter} />
        <div
          className={cn(
            typeScale.caption,
            "flex min-w-0 flex-1 text-muted-foreground",
            day(first) === day(last) ? "justify-center" : "justify-between",
          )}
        >
          <span>{day(first)}</span>
          {day(first) === day(last) ? null : <span>{day(last)}</span>}
        </div>
      </div>
    </div>
  );
}
