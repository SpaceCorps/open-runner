import type { ReactNode } from "react";
import {
  Button,
  Card,
  cn,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
  typeScale,
} from "@spacecorps/components/ui";

import { span } from "./format.ts";
import { usd, type Total } from "./pricing.ts";

export interface Row extends Total {
  key: string;
  label: string;
  open?: () => void;
  /** What can be done with it, such as giving it to a project. */
  action?: ReactNode;
}

/** A table of sums, one row for each organization, project, repository or folder. A row that opens is a button. */
export function CostGroups({
  first,
  rows,
  sum,
  hosted = false,
}: {
  first: string;
  rows: Row[];
  sum?: Total;
  /** With what the same minutes cost on GitHub's runner. */
  hosted?: boolean;
}) {
  const all: (Row | (Total & { key: undefined }))[] = sum
    ? [...rows, { ...sum, key: undefined }]
    : rows;
  return (
    <Card>
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>{first}</TableHead>
            <TableHead className="text-right">Jobs</TableHead>
            <TableHead className="whitespace-nowrap text-right max-sm:hidden">CPU time</TableHead>
            <TableHead className="text-right">Cost</TableHead>
            {hosted ? (
              <TableHead
                className="whitespace-nowrap text-right max-md:hidden"
                title="The same minutes on GitHub's 2-core runner"
              >
                On GitHub
              </TableHead>
            ) : null}
          </TableRow>
        </TableHeader>
        <TableBody>
          {all.map((r) => (
            <TableRow
              key={r.key === undefined ? "total" : `row ${r.key}`}
              className={cn(r.key === undefined && "font-medium", "open" in r && "cursor-pointer")}
              onClick={"open" in r ? r.open : undefined}
            >
              <TableCell className="w-full max-w-0">
                {r.key === undefined ? (
                  "Total"
                ) : (
                  <div className="flex min-w-32 flex-col items-start gap-1">
                    {r.open ? (
                      <Button
                        variant="link"
                        className="h-auto max-w-full justify-start p-0"
                        title={r.label}
                        onClick={(e) => {
                          e.stopPropagation();
                          r.open?.();
                        }}
                      >
                        <span className="truncate">{r.label}</span>
                      </Button>
                    ) : (
                      <span className="max-w-full truncate" title={r.label}>
                        {r.label}
                      </span>
                    )}
                    {r.action}
                  </div>
                )}
              </TableCell>
              <TableCell className="whitespace-nowrap text-right tabular-nums">
                {r.jobs}
                {r.unmeasured ? (
                  <span className={cn(typeScale.caption, "block text-muted-foreground")}>
                    {r.unmeasured} not measured
                  </span>
                ) : null}
              </TableCell>
              <TableCell className="whitespace-nowrap text-right tabular-nums max-sm:hidden">
                {span(r.cpuSeconds)}
              </TableCell>
              <TableCell className="whitespace-nowrap text-right tabular-nums">{usd(r.cost)}</TableCell>
              {hosted ? (
                <TableCell className="whitespace-nowrap text-right tabular-nums max-md:hidden">{usd(r.hosted)}</TableCell>
              ) : null}
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </Card>
  );
}
