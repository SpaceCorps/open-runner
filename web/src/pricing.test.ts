import { describe, expect, test } from "vite-plus/test";
import priceCases from "./pricing-cases.json";

import {
  byOwner,
  calendar,
  cost,
  hosted,
  perCpuSecond,
  series,
  shift,
  startOf,
  total,
  usd,
  within,
  type CostJob,
} from "./pricing.ts";

const github = { per_minute: 0.006, vcpus: 2 };
const at = (y: number, m: number, d: number, h = 12) => new Date(y, m - 1, d, h).getTime() / 1000;
const job = (more: Partial<CostJob>): CostJob => ({
  id: "j",
  kind: "open-runner",
  owner: "org",
  repository: "org/app",
  state: "done",
  started: at(2026, 12, 29),
  ended: at(2026, 12, 29) + 90,
  cpus: 4,
  cpu_seconds: null,
  peak_bytes: null,
  runner: "PC",
  title: "test",
  ...more,
});

describe("prices", () => {
  test("shared price vectors match the Rust OBOP estimate", () => {
    for (const c of priceCases) {
      const actual = cost(job({ cpu_seconds: c.cpu, started: 0, ended: c.seconds }), {
        per_minute: c.rate,
        vcpus: c.vcpus,
      });
      if (c.expected === null) expect(actual).toBeNull();
      else expect(actual).toBeCloseTo(c.expected, 10);
    }
  });
  test("a CPU second of the hosted runner", () => {
    expect(perCpuSecond(github)).toBeCloseTo(0.00005, 10);
  });

  test("a measured job costs its CPU time, and at least its started minutes", () => {
    expect(cost(job({ cpu_seconds: 1000 }), github)).toBeCloseTo(0.05, 10);
    expect(cost(job({ cpu_seconds: 1 }), github)).toBeCloseTo(0.012, 10);
    const ours = { per_minute: 0.012, vcpus: 2 };
    expect(cost(job({ cpu_seconds: 1 }), ours)).toBeGreaterThan(hosted(job({}), github));
  });

  test("a job without a measurement has no cost", () => {
    expect(cost(job({}), github)).toBeNull();
    expect(cost(job({ cpu_seconds: 0, ended: at(2026, 12, 29) }), github)).toBe(0);
  });

  test("the hosted runner bills whole minutes", () => {
    expect(hosted(job({}), github)).toBeCloseTo(0.012, 10);
    expect(hosted(job({ ended: at(2026, 12, 29) }), github)).toBe(0);
  });

  test("totals leave out what was not measured, per organization", () => {
    const jobs = [job({ cpu_seconds: 100 }), job({ owner: "other", cpu_seconds: 900 }), job({})];
    expect(total(jobs, github, github)).toMatchObject({ jobs: 3, unmeasured: 1, cpuSeconds: 1000 });
    expect(byOwner(jobs, github, github).map((o) => [o.owner, o.jobs])).toEqual([
      ["other", 1],
      ["org", 2],
    ]);
  });

  test("money", () => {
    expect([0, 0.00001, 0.0042, 1.234].map(usd)).toEqual(["$0", "<$0.0001", "$0.0042", "$1.23"]);
  });
});

describe("periods", () => {
  test("a week starts on Monday", () => {
    expect(startOf("week", new Date(2027, 0, 3, 23))).toEqual(new Date(2026, 11, 28));
    expect(startOf("week", new Date(2026, 11, 28))).toEqual(new Date(2026, 11, 28));
    expect(shift("month", new Date(2026, 11, 31), 1)).toEqual(new Date(2027, 0, 1));
  });

  test("a job counts where it started", () => {
    const late = job({ started: at(2026, 12, 31, 23), ended: at(2027, 1, 1, 1) });
    expect(within([late], "day", new Date(2026, 11, 31))).toHaveLength(1);
    expect(within([late], "month", new Date(2027, 0, 1))).toHaveLength(0);
    expect(within([late], "week", new Date(2027, 0, 1))).toHaveLength(1);
  });

  test("a job's cost is spread over the hours it ran, and the bars add up to the total", () => {
    const long = job({
      cpu_seconds: 3600,
      started: at(2026, 12, 29, 10),
      ended: at(2026, 12, 29, 13),
    });
    const late = job({
      cpu_seconds: 3600,
      started: at(2026, 12, 29, 23),
      ended: at(2026, 12, 30, 2),
    });
    const bars = series([long, late, job({})], "day", new Date(2026, 11, 29), github);
    const each = cost(long, github)! / 3;
    expect(bars).toHaveLength(24);
    expect(
      [9, 10, 11, 12, 13].map((h) => Math.round((bars[h]!.cost / each) * 1000) / 1000),
    ).toEqual([0, 1, 1, 1, 0]);
    expect(bars[23]!.cost).toBeCloseTo(cost(late, github)!, 10);
    expect(series([long], "week", new Date(2026, 11, 29), github)).toHaveLength(168);
    expect(series([long], "month", new Date(2026, 11, 29), github)[28]!.cost).toBeCloseTo(
      each * 3,
      10,
    );
  });

  test("the calendar of a month is whole weeks", () => {
    const weeks = calendar(new Date(2027, 1, 14));
    expect(weeks).toHaveLength(4);
    expect(calendar(new Date(2026, 11, 29))).toHaveLength(5);
    expect(weeks[0]?.monday).toEqual(new Date(2027, 1, 1));
    expect(weeks[3]?.days[6]).toEqual(new Date(2027, 1, 28));
  });
});
