import { expect, test } from "vite-plus/test";

import { actionTimes, ago, bytes, forTerminal, gb, lines, span } from "./format.ts";

test("waiting and running times of GitHub jobs", () => {
  const job = { done: false, created: 100, started: null, ended: null };
  expect(actionTimes(job, 130)).toEqual({ waited: "30s", ran: "" });
  expect(actionTimes({ ...job, started: 110 }, 130)).toEqual({ waited: "10s", ran: "20s" });
  expect(actionTimes({ ...job, done: true }, 130)).toEqual({ waited: "", ran: "" });
});

test("sizes", () => {
  expect([gb(512), gb(12288), gb(1_000_000)]).toEqual(["512 MB", "12 GB", "977 GB"]);
  expect([bytes(6), bytes(1500), bytes(2.5e6)]).toEqual(["6 bytes", "1.5 kB", "2.5 MB"]);
});

test("times", () => {
  expect([span(-1), span(59), span(200), span(7500)]).toEqual(["0s", "59s", "3m 20s", "2h 5m"]);
  expect([ago(100, 120), ago(0, 120), ago(0, 7200)]).toEqual(["just now", "2 min ago", "2 h ago"]);
});

test("lines of a field", () => {
  expect(lines(" dist \n\n target")).toEqual(["dist", "target"]);
});

test("a log keeps its bytes and gets carriage returns", () => {
  const text = new TextDecoder().decode(forTerminal(new TextEncoder().encode("é\nb\n")));
  expect(text).toBe("é\r\nb\r\n");
});
