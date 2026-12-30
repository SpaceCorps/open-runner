import { useState } from "react";
import { Card, cn, typeScale } from "@spacecorps/components/ui";

import { series, usd, type CostJob, type Prices, type Unit } from "./pricing.ts";

const hour = (d: Date) => d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
const date = (d: Date) =>
  d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });

/** The tick under a bar: every third hour of a day, each day of a week, every fifth day of a month. */
function tick(unit: Unit, at: Date): string {
  if (unit === "day") return at.getHours() % 3 === 0 ? String(at.getHours()).padStart(2, "0") : "";
  if (unit === "week")
    return at.getHours() === 0 ? at.toLocaleDateString(undefined, { weekday: "short" }) : "";
  return at.getDate() % 5 === 1 ? String(at.getDate()) : "";
}

/** A bar per hour of a day or week, or per day of a month, with what the jobs cost in it. */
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
  const name = (from: Date) =>
    unit === "month"
      ? date(from)
      : `${unit === "week" ? `${date(from)}, ` : ""}${hour(from)} – ${hour(new Date(from.getTime() + 3_600_000))}`;
  const gap = unit === "week" ? "gap-px" : "gap-0.5";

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
      <div
        className={cn("flex h-40 items-stretch border-b", gap)}
        onMouseLeave={() => setOver(null)}
      >
        {bars.map((b, i) => (
          <div
            key={b.from.getTime()}
            tabIndex={b.cost > 0 ? 0 : -1}
            aria-label={`${name(b.from)}: ${usd(b.cost)}`}
            onMouseEnter={() => setOver(i)}
            onFocus={() => setOver(i)}
            onBlur={() => setOver(null)}
            className={cn(
              "flex min-w-0 flex-1 flex-col justify-end",
              over === i && "bg-muted",
              // Where one day of a week ends and the next begins.
              unit === "week" && i > 0 && b.from.getHours() === 0 && "border-l",
            )}
          >
            {b.cost > 0 ? (
              <div
                className="w-full rounded-t-sm bg-primary"
                style={{ height: `${Math.max(2, (b.cost / top) * 100)}%` }}
              />
            ) : null}
          </div>
        ))}
      </div>
      <div className={cn("flex", gap)} aria-hidden="true">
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
