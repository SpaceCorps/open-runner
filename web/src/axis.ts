/** The scale of the cost graph, and which of its lines are shown. */
import { grouping } from "./pricing.ts";

/** Round values from 0 to at least `highest`: steps of 1, 2, 2.5 or 5 times a power of ten, about four of them. */
export function ticks(highest: number, steps = 4): number[] {
  if (!(highest > 0)) return [0];
  const rough = highest / steps;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 2.5, 5, 10].find((s) => s * power >= rough * (1 - 1e-9))! * power;
  const count = Math.ceil(highest / step - 1e-9);
  // Rounded, as 3 * 0.1 is not quite 0.3.
  return Array.from({ length: count + 1 }, (_, i) => Number((i * step).toPrecision(12)));
}

/** The values in dollars, all with as many decimals as the step between them needs: none, or at least two. */
export function dollars(values: number[]): string[] {
  const step = values[1] ?? 0;
  let decimals = 0;
  // A tiny step is close to a whole number too, to zero, which is not the one meant.
  const short = (scaled: number) =>
    Math.abs(scaled - Math.round(scaled)) > 1e-6 || (step > 0 && Math.round(scaled) === 0);
  while (decimals < 15 && short(step * 10 ** decimals)) decimals++;
  if (decimals === 1) decimals = 2;
  return values.map((v) => (v === 0 ? "$0" : `$${grouping(v.toFixed(decimals))}`));
}

/**
 * The line that is shown alone, null for all of them. One that is not there any more, as in a period without it, counts
 * as none.
 */
export const alone = (lines: { id: string }[], picked: string | null): string | null =>
  lines.some((l) => l.id === picked) ? picked : null;
