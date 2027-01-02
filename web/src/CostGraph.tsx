import { useState, type ReactNode } from "react";
import { Card, cn, typeScale } from "@spacecorps/components/ui";

import { alone, dollars, ticks } from "./axis.ts";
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
 * `keys`, one for all others, and the total. The legend also names each of the `rest`, which are in the line of the
 * others. Clicking a name shows that line alone, also where it is empty, until it is clicked again.
 */
export function CostGraph({
  jobs,
  unit,
  day,
  prices,
  keys,
  rest,
  keyOf,
  label,
  scope,
  controls,
}: {
  jobs: CostJob[];
  unit: Unit;
  day: Date;
  prices: Prices;
  keys: string[];
  rest: string[];
  keyOf: (job: CostJob) => string;
  label: (key: string) => string;
  /** What the keys are, as an organization and a project may have the same name. */
  scope: string;
  controls?: ReactNode;
}) {
  const [over, setOver] = useState<number | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const bars = series(jobs, unit, day, prices);
  // `id` tells the lines apart: a project may have the name of another line.
  const line = (id: string, name: string, color: string, its: CostJob[]) => ({
    id,
    name,
    color,
    bars: series(its, unit, day, prices),
    /** Drawn with all the others, not only alone. */
    drawn: true,
    within: false,
    dashed: false,
  });
  const of = (key: string) => jobs.filter((j) => keyOf(j) === key);
  const other = () => ({
    ...line(
      `${scope}:other`,
      "Other",
      OTHER,
      jobs.filter((j) => !keys.includes(keyOf(j))),
    ),
    dashed: true,
  });
  // The total first, so that a line that runs along it stays in sight.
  const lines = [
    line("total", "Total", TOTAL, jobs),
    ...keys.map((key, i) => line(`${scope}:k:${key}`, label(key), COLORS[i]!, of(key))),
    ...rest.map((key) => ({
      ...line(`${scope}:k:${key}`, label(key), TOTAL, of(key)),
      drawn: false,
      within: true,
    })),
    ...(rest.length ? [other()] : []),
  ];
  const only = alone(lines, picked);
  // A line that is gone, as of a deleted project, is forgotten.
  if (only !== picked) setPicked(only);
  const shown = lines.filter((l) =>
    only ? l.id === only : l.drawn && (l.id === "total" || l.bars.some((b) => b.cost > 0)),
  );
  const chosen = only ? shown[0]!.name : "";
  /** What the point says: the total always, the other lines where they cost something. */
  const marked = (i: number) =>
    shown.filter((l) => l.id === "total" || l.id === only || l.bars[i]!.cost > 0);
  const values = (i: number) =>
    marked(i).map((l) => ({ id: l.id, name: l.name, color: l.color, cost: usd(l.bars[i]!.cost) }));
  const highest = Math.max(...shown.flatMap((l) => l.bars.map((b) => b.cost)));
  const scale = ticks(highest);
  const labels = dollars(scale);
  const top = scale.at(-1)!;
  // The column of the labels is as wide as the longest of them.
  const gutter = { width: `${Math.max(...labels.map((l) => l.length))}ch` };
  const at = over === null ? undefined : bars[over];
  /** What the lines that are shown cost at a point. */
  const costAt = (i: number) => Math.max(...shown.map((l) => l.bars[i]!.cost));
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
            ? `${name(at.from)}: ${usd(costAt(over!))}`
            : highest > 0
              ? `Highest ${usd(highest)}`
              : `No measured cost${chosen ? ` of ${chosen}` : ""}`}
        </span>
        {controls}
      </div>
      {/* The line, with a column over each point's time to point at. Time that has not come has no line. */}
      <div className="mt-2 flex gap-2">
        <div
          className={cn(typeScale.caption, "relative shrink-0 tabular-nums text-muted-foreground")}
          style={gutter}
          aria-hidden="true"
        >
          {scale.map((v, i) => (
            <span
              key={v}
              className="absolute right-0 translate-y-1/2 leading-none"
              style={{ bottom: `${height(v)}%` }}
            >
              {labels[i]}
            </span>
          ))}
        </div>
        <div
          className="relative h-40 min-w-0 flex-1 border-b border-l"
          onMouseLeave={() => setOver(null)}
        >
          {scale.slice(1).map((v) => (
            <div
              key={v}
              className="pointer-events-none absolute inset-x-0 border-t border-border/60"
              style={{ bottom: `${height(v)}%` }}
              aria-hidden="true"
            />
          ))}
          <svg
            className="absolute inset-0 h-full w-full overflow-visible"
            viewBox="0 0 100 100"
            preserveAspectRatio="none"
            aria-hidden="true"
          >
            {shown.map((l) => (
              <polyline
                key={l.id}
                points={l.bars
                  .slice(0, past)
                  .map((b, i) => `${x(i)},${100 - height(b.cost)}`)
                  .join(" ")}
                fill="none"
                stroke={l.color}
                strokeWidth="2"
                strokeDasharray={l.dashed ? "4 3" : undefined}
                strokeLinejoin="round"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
              />
            ))}
          </svg>
          {at && over !== null && over < past
            ? marked(over).map((l) => (
                <span
                  key={l.id}
                  className="pointer-events-none absolute size-2 -translate-x-1/2 translate-y-1/2 rounded-full ring-2 ring-card"
                  style={{
                    left: `${x(over)}%`,
                    bottom: `${height(l.bars[over]!.cost)}%`,
                    background: l.color,
                  }}
                />
              ))
            : null}
          <div className="absolute inset-0 flex">
            {bars.map((b, i) => (
              <div
                key={b.from.getTime()}
                tabIndex={costAt(i) > 0 ? 0 : -1}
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
          {at && over !== null && costAt(over) > 0 ? (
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
      </div>
      <div className="flex gap-2" aria-hidden="true">
        <span className={cn(typeScale.caption, "shrink-0")} style={gutter} />
        <div className="flex min-w-0 flex-1">
          {bars.map((b) => (
            <span
              key={b.from.getTime()}
              className={cn(
                typeScale.caption,
                "w-0 flex-1 whitespace-nowrap text-muted-foreground",
              )}
            >
              {tick(unit, b.from)}
            </span>
          ))}
        </div>
      </div>
      <ul className={cn(typeScale.caption, "flex flex-wrap gap-x-2 gap-y-1")} aria-label="Legend">
        {lines.map((l) => (
          <li key={l.id}>
            <button
              type="button"
              aria-pressed={only === l.id}
              title={
                only === l.id
                  ? "Show all lines"
                  : `Show only ${l.name}${l.within ? ", which is part of Other" : ""}`
              }
              onClick={() => setPicked(only === l.id ? null : l.id)}
              className={cn(
                "flex cursor-pointer items-center gap-1.5 rounded-md border border-transparent px-2 py-1 hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring",
                only === l.id && "border-primary bg-muted",
                only && only !== l.id && "text-muted-foreground",
              )}
            >
              {l.within ? (
                <span className="mx-1 size-2 shrink-0 rounded-full border border-current" />
              ) : (
                <span className="h-0.5 w-4 shrink-0" style={{ background: l.color }} />
              )}
              {l.name}
            </button>
          </li>
        ))}
        {only ? (
          <li>
            <button
              type="button"
              onClick={() => setPicked(null)}
              className="cursor-pointer rounded-md border border-transparent px-2 py-1 underline hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
            >
              Show all
            </button>
          </li>
        ) : null}
      </ul>
    </Card>
  );
}
