import { useEffect, useState } from "react";
import { Button } from "@spacecorps/components/ui";
import { Check, Copy as CopyIcon } from "lucide-react";

/** Puts a text on the clipboard, also on a page over plain HTTP, where a browser has no `navigator.clipboard`. */
async function copy(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.cssText = "position: fixed; opacity: 0;";
    document.body.appendChild(area);
    area.select();
    try {
      return document.execCommand("copy");
    } finally {
      area.remove();
    }
  }
}

export function CopyText({ text, label }: { text: string; label: string }) {
  const [done, setDone] = useState<boolean>();
  useEffect(() => {
    if (done === undefined) return;
    const timer = setTimeout(() => setDone(undefined), 2000);
    return () => clearTimeout(timer);
  }, [done]);
  return (
    <Button size="sm" variant="outline" onClick={() => void copy(text).then(setDone)}>
      {done ? <Check /> : <CopyIcon />}
      <span aria-live="polite">{done === undefined ? label : done ? "Copied" : "Not copied"}</span>
    </Button>
  );
}
