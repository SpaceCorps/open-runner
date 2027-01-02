import { describe, expect, test } from "vite-plus/test";

import { alone, dollars, ticks } from "./axis.ts";

describe("the y axis", () => {
  test("round values that reach the highest", () => {
    expect(ticks(9.3)).toEqual([0, 2.5, 5, 7.5, 10]);
    expect(ticks(4)).toEqual([0, 1, 2, 3, 4]);
    expect(ticks(0.27)).toEqual([0, 0.1, 0.2, 0.3]);
    expect(ticks(1234)).toEqual([0, 500, 1000, 1500]);
    expect(ticks(0.000031)).toEqual([0, 0.00001, 0.00002, 0.00003, 0.00004]);
    for (const highest of [0.0007, 0.5, 1.01, 17, 99.99, 5000]) {
      const values = ticks(highest);
      expect(values.at(-1)).toBeGreaterThanOrEqual(highest);
      expect(values.length).toBeGreaterThan(2);
      expect(values.length).toBeLessThan(7);
    }
  });

  test("only zero without a cost", () => {
    expect(ticks(0)).toEqual([0]);
    expect(dollars(ticks(0))).toEqual(["$0"]);
  });

  test("labels in dollars with the decimals of the step", () => {
    expect(dollars([0, 2.5, 5])).toEqual(["$0", "$2.50", "$5.00"]);
    expect(dollars([0, 500, 1000])).toEqual(["$0", "$500", "$1,000"]);
    expect(dollars([0, 50000, 150000])).toEqual(["$0", "$50,000", "$150,000"]);
    expect(dollars(ticks(3e-6))).toEqual(["$0", "$0.000001", "$0.000002", "$0.000003"]);
    expect(dollars([0, 0.025, 0.05])).toEqual(["$0", "$0.025", "$0.050"]);
    expect(dollars(ticks(0.000031))[1]).toBe("$0.00001");
  });
});

describe("a line shown alone", () => {
  const lines = [{ id: "total" }, { id: "k:acme" }];

  test("is the one picked while it is there", () => {
    expect(alone(lines, "k:acme")).toBe("k:acme");
    expect(alone(lines, null)).toBeNull();
  });

  test("is none in a period without it", () => {
    expect(alone(lines, "k:globex")).toBeNull();
  });
});
