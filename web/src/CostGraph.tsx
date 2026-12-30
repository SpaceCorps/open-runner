import { useState } from "react";
import { Card, cn, typeScale } from "@spacecorps/components/ui";

import { series, usd, type CostJob, type Prices, type Unit } from "./pricing.ts";

const hour = (d: Date) => d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
const date = (d: Date) =>
  d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });

/** The tick under a point: every third hour of a day, each day of a week, every fifth day of a month. */
function tick(unit: Unit, at: Date): string {
  if (unit === "day") return at.getHours() % 3 === 0 ? String(at.getHours()).padStart(2, "0") : "";
  if (unit === "week")
    return at.getHours() === 0 ? at.toLocaleDateString(undefined, { weekday: "short" }) : "";
  return at.getDate() % 5 === 1 ? String(at.getDate()) : "";
}

/** A line through the hours of a day or week, or the days of a month, with what the jobs cost in it. */
export function CostGraph({
  jobs,
  unit,
  day,
  prices,
}: {
  jobs: CostJob[];
  unit: Unit;
  day: Date;
  prices: Prices;
}) {
  const [over, setOver] = useState<number | null>(null);
  const bars = series(jobs, unit, day, prices);
  const top = Math.max(...bars.map((b) => b.cost));
  const at = over === null ? undefined : bars[over];
  const past = bars.filter((b) => b.from.getTime() <= Date.now()).length;
  const x = (i: number) => ((i + 0.5) / bars.length) * 100;
  const height = (value: number) => (top > 0 ? (value / top) * 100 : 0);
  const name = (from: Date) =>
    unit === "month"
      ? date(from)
      : `${unit === "week" ? `${date(from)}, ` : ""}${hour(from)} – ${hour(new Date(from.getTime() + 3_600_000))}`;

  return (
    <Card className="flex flex-col gap-2 p-4">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className={typeScale.section}>Cost per {unit === "month" ? "day" : "hour"}</h2>
        <span className={cn(typeScale.caption, "tabular-nums text-muted-foreground")} role="status">
          {at
            ? `${name(at.from)}: ${usd(at.cost)}`
            : top > 0
              ? `Highest ${usd(top)}`
              : "No measured cost"}
        </span>
      </div>
      {/* The line, with a column over each point's time to point at. Time that has not come has no line. */}
      <div className="relative h-40 border-b" onMouseLeave={() => setOver(null)}>
        <svg
          className="absolute inset-0 h-full w-full overflow-visible text-primary"
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          <polyline
            points={bars
              .slice(0, past)
              .map((b, i) => `${x(i)},${100 - height(b.cost)}`)
              .join(" ")}
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinejoin="round"
            strokeLinecap="round"
            vectorEffect="non-scaling-stroke"
          />
        </svg>
        {at && over !== null && over < past ? (
          <span
            className="pointer-events-none absolute size-2 -translate-x-1/2 translate-y-1/2 rounded-full bg-primary ring-2 ring-card"
            style={{ left: `${x(over)}%`, bottom: `${height(at.cost)}%` }}
          />
        ) : null}
        <div className="absolute inset-0 flex">
          {bars.map((b, i) => (
            <div
              key={b.from.getTime()}
              tabIndex={b.cost > 0 ? 0 : -1}
              aria-label={`${name(b.from)}: ${usd(b.cost)}`}
              onMouseEnter={() => setOver(i)}
              onFocus={() => setOver(i)}
              onBlur={() => setOver(null)}
              className={cn(
                "min-w-0 flex-1",
                over === i && "bg-muted/50",
                // Where one day of a week ends and the next begins.
                unit === "week" && i > 0 && b.from.getHours() === 0 && "border-l",
              )}
            />
          ))}
        </div>
      </div>
      <div className="flex" aria-hidden="true">
        {bars.map((b) => (
          <span
            key={b.from.getTime()}
            className={cn(typeScale.caption, "w-0 flex-1 whitespace-nowrap text-muted-foreground")}
          >
            {tick(unit, b.from)}
          </span>
        ))}
      </div>
    </Card>
  );
}
