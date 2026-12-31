/** What a job costs, and the sums per day, week and month. All of the arithmetic of "Costs" is here. */

/** A job that has ended, as in src/history.rs. Times are seconds since 1970. */
export interface CostJob {
  id: string;
  kind: string;
  /** The owner of the repository, "" when the job was on no known repository. */
  owner: string;
  repository: string;
  state: string;
  started: number;
  ended: number;
  cpus: number | null;
  /** Measured, or null: such a job has no cost, as none is ever guessed. */
  cpu_seconds: number | null;
  peak_bytes: number | null;
  runner: string;
  title: string;
}

/** As in src/prices.rs: what a minute of a runner costs, in US dollars, and how many CPUs it has. */
export interface Prices {
  per_minute: number;
  vcpus: number;
}

export const PRICE_SOURCE = "https://docs.github.com/en/billing/reference/actions-runner-pricing";

export const perCpuSecond = (prices: Prices) => prices.per_minute / prices.vcpus / 60;

const lasted = (job: CostJob) => Math.max(0, job.ended - job.started);

/** What a runner of this price would bill for the job: its time, rounded up to whole minutes. */
export const hosted = (job: CostJob, prices: Prices) =>
  Math.ceil(lasted(job) / 60) * prices.per_minute;

/**
 * The CPU time at its price, and at least the price of the job's minutes. So a job that mostly waits, and holds its place
 * on the machine, is never cheaper here than on a runner of the same minutes. Null without a measurement.
 */
export const cost = (job: CostJob, prices: Prices): number | null => {
  const cpu = job.cpu_seconds;
  if (cpu === null || !Number.isFinite(cpu) || cpu < 0) return null;
  const estimate = Math.max(cpu * perCpuSecond(prices), hosted(job, prices));
  return Number.isFinite(estimate) ? estimate : null;
};

export interface Total {
  jobs: number;
  /** How many of them have no measurement, and so are in none of the sums. */
  unmeasured: number;
  cpuSeconds: number;
  cost: number;
  hosted: number;
}

export function total(jobs: CostJob[], prices: Prices, github: Prices): Total {
  const sum: Total = { jobs: jobs.length, unmeasured: 0, cpuSeconds: 0, cost: 0, hosted: 0 };
  for (const job of jobs) {
    const its = cost(job, prices);
    if (its === null) {
      sum.unmeasured += 1;
      continue;
    }
    sum.cpuSeconds += job.cpu_seconds ?? 0;
    sum.cost += its;
    sum.hosted += hosted(job, github);
  }
  return sum;
}

/** The totals of each organization, the most expensive first. */
export function byOwner(
  jobs: CostJob[],
  prices: Prices,
  github: Prices,
): (Total & { owner: string })[] {
  const owners = new Map<string, CostJob[]>();
  for (const job of jobs) {
    const mine = owners.get(job.owner);
    if (mine) mine.push(job);
    else owners.set(job.owner, [job]);
  }
  return [...owners]
    .map(([owner, theirs]) => ({ owner, ...total(theirs, prices, github) }))
    .sort((a, b) => b.cost - a.cost || a.owner.localeCompare(b.owner));
}

export type Unit = "day" | "week" | "month";

/** Midnight at the start of the day, week (from Monday) or month, in the browser's time zone. */
export function startOf(unit: Unit, date: Date): Date {
  const y = date.getFullYear();
  const m = date.getMonth();
  if (unit === "month") return new Date(y, m, 1);
  const back = unit === "week" ? (date.getDay() + 6) % 7 : 0;
  return new Date(y, m, date.getDate() - back);
}

/** The start of the period that is `by` periods after the one of `date`. */
export function shift(unit: Unit, date: Date, by: number): Date {
  const d = startOf(unit, date);
  if (unit === "month") return new Date(d.getFullYear(), d.getMonth() + by, 1);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + by * (unit === "week" ? 7 : 1));
}

/** A job counts in the period in which it started. */
export function within(jobs: CostJob[], unit: Unit, date: Date): CostJob[] {
  const from = startOf(unit, date).getTime() / 1000;
  const to = shift(unit, date, 1).getTime() / 1000;
  return jobs.filter((job) => job.started >= from && job.started < to);
}

export interface Bar {
  from: Date;
  cost: number;
}

/**
 * The cost of the period hour by hour for a day or week, and day by day for a month. A job's cost is spread evenly over
 * the time it ran. What it ran past the end of the period counts in the last bar, so the bars add up to the total.
 */
export function series(jobs: CostJob[], unit: Unit, date: Date, prices: Prices): Bar[] {
  const end = shift(unit, date, 1);
  const bars: Bar[] = [];
  for (let from = startOf(unit, date); from < end;) {
    bars.push({ from, cost: 0 });
    // Hours are counted in real time, so a day on which the clocks change has 23 or 25 of them.
    from = unit === "month" ? shift("day", from, 1) : new Date(from.getTime() + 3_600_000);
  }
  for (const job of within(jobs, unit, date)) {
    const its = cost(job, prices);
    if (its === null) continue;
    bars.forEach((bar, i) => {
      const a = bar.from.getTime() / 1000;
      const b = bars[i + 1] ? bars[i + 1]!.from.getTime() / 1000 : Infinity;
      const ran = lasted(job);
      const share = ran
        ? Math.max(0, Math.min(b, job.started + ran) - Math.max(a, job.started)) / ran
        : Number(job.started >= a && job.started < b);
      bar.cost += its * share;
    });
  }
  return bars;
}

/** The weeks of a calendar page of the month of `date`, each Monday to Sunday. */
export function calendar(date: Date): { monday: Date; days: Date[] }[] {
  const next = shift("month", date, 1);
  const weeks: { monday: Date; days: Date[] }[] = [];
  for (let day = startOf("week", startOf("month", date)); day < next;) {
    const monday = day;
    weeks.push({ monday, days: Array.from({ length: 7 }, (_, i) => shift("day", monday, i)) });
    day = shift("week", day, 1);
  }
  return weeks;
}

/** "$0", "$0.0042", "$1.23" */
export function usd(dollars: number): string {
  if (dollars === 0) return "$0";
  if (dollars < 0.0001) return "<$0.0001";
  return `$${dollars.toFixed(dollars < 0.1 ? 4 : 2)}`;
}
