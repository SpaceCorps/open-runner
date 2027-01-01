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

/** The colours of the lines, in the order of the keys that have one of their own. See index.css. */
const COLORS = [1, 2, 3, 4, 5].map((n) => `var(--series-${n})`);
const TOTAL = "var(--foreground)";
const OTHER = "var(--series-other)";

/**
 * Lines through the hours of a day or week, or the days of a month, with what the jobs cost in them: one for each of the
 * `keys`, one for all others, and the total.
 */
export function CostGraph({
  jobs,
  unit,
  day,
  prices,
  keys,
  keyOf,
  label,
}: {
  jobs: CostJob[];
  unit: Unit;
  day: Date;
  prices: Prices;
  keys: string[];
  keyOf: (job: CostJob) => string;
  label: (key: string) => string;
}) {
  const [over, setOver] = useState<number | null>(null);
  const bars = series(jobs, unit, day, prices);
  // `id` tells the lines apart: a project may have the name of another line.
  const line = (id: string, name: string, color: string, its: CostJob[]) => ({
    id,
    name,
    color,
    bars: series(its, unit, day, prices),
  });
  // The total first, so that a line that runs along it stays in sight.
  const lines = [
    { id: "total", name: "Total", color: TOTAL, bars },
    ...[
      ...keys.map((key, i) =>
        line(
          `k:${key}`,
          label(key),
          COLORS[i]!,
          jobs.filter((j) => keyOf(j) === key),
        ),
      ),
      line(
        "other",
        "Other",
        OTHER,
        jobs.filter((j) => !keys.includes(keyOf(j))),
      ),
    ].filter((l) => l.bars.some((b) => b.cost > 0)),
  ];
  const values = (i: number) =>
    lines
      .filter((l, n) => n === 0 || l.bars[i]!.cost > 0)
      .map((l) => ({ id: l.id, name: l.name, color: l.color, cost: usd(l.bars[i]!.cost) }));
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
          className="absolute inset-0 h-full w-full overflow-visible"
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          {lines.map((l) => (
            <polyline
              key={l.id}
              points={l.bars
                .slice(0, past)
                .map((b, i) => `${x(i)},${100 - height(b.cost)}`)
                .join(" ")}
              fill="none"
              stroke={l.color}
              strokeWidth="2"
              strokeDasharray={l.id === "other" ? "4 3" : undefined}
              strokeLinejoin="round"
              strokeLinecap="round"
              vectorEffect="non-scaling-stroke"
            />
          ))}
        </svg>
        {at && over !== null && over < past
          ? lines.map((l, n) =>
              n === 0 || l.bars[over]!.cost > 0 ? (
                <span
                  key={l.id}
                  className="pointer-events-none absolute size-2 -translate-x-1/2 translate-y-1/2 rounded-full ring-2 ring-card"
                  style={{
                    left: `${x(over)}%`,
                    bottom: `${height(l.bars[over]!.cost)}%`,
                    background: l.color,
                  }}
                />
              ) : null,
            )
          : null}
        <div className="absolute inset-0 flex">
          {bars.map((b, i) => (
            <div
              key={b.from.getTime()}
              tabIndex={b.cost > 0 ? 0 : -1}
              aria-label={`${name(b.from)}: ${values(i)
                .map((v) => `${v.name} ${v.cost}`)
                .join(", ")}`}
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
        {at && over !== null && at.cost > 0 ? (
          <div
            className={cn(
              typeScale.caption,
              "pointer-events-none absolute top-0 z-10 flex min-w-36 max-w-64 flex-col gap-1 rounded-md border bg-card p-2 shadow-md",
            )}
            // Beside the point, on the side where there is room.
            style={x(over) < 50 ? { left: `${x(over) + 2}%` } : { right: `${102 - x(over)}%` }}
          >
            {values(over).map((v) => (
              <span key={v.id} className="flex items-center gap-2">
                <span className="size-2 shrink-0 rounded-full" style={{ background: v.color }} />
                <span className="min-w-0 flex-1 truncate">{v.name}</span>
                <span className="tabular-nums">{v.cost}</span>
              </span>
            ))}
          </div>
        ) : null}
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
      <ul className={cn(typeScale.caption, "flex flex-wrap gap-x-4 gap-y-1")} aria-label="Legend">
        {lines.map((l) => (
          <li key={l.id} className="flex items-center gap-1.5">
            <span className="h-0.5 w-4 shrink-0" style={{ background: l.color }} />
            {l.name}
          </li>
        ))}
      </ul>
    </Card>
  );
}
