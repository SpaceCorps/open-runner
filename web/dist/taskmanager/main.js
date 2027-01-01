// Runs RustTaskManager's interface (WebAssembly, built by scripts/taskmanager.sh) and reads the machine for it. The app
// says what to read and when; this page fetches it while it is visible.
import { folder } from "./build.js";

const INTERVAL = 2000;
const machine = new URLSearchParams(location.search).get("machine") ?? "local";
const canvas = document.getElementById("app");
const note = document.getElementById("note");

function say(...parts) {
  note.replaceChildren(...parts);
  note.hidden = false;
}

function element(name, text) {
  const made = document.createElement(name);
  made.textContent = text;
  return made;
}

/** The text of one reading, or what stands in the way as { why } or { install }. */
async function read(ports) {
  const answer = await fetch(`/api/tasks/${encodeURIComponent(machine)}?ports=${ports ? 1 : 0}`, {
    cache: "no-store",
  });
  if (!answer.ok) {
    const { message } = await answer.json().catch(() => ({}));
    return { why: message ?? `The server answered with error ${answer.status}` };
  }
  const text = await answer.text();
  // The two answers that are not readings are short.
  if (text.length < 1000) {
    const found = JSON.parse(text);
    if (found.missing) return { install: `is not installed on ${found.host}`, force: "" };
    if (found.outdated)
      return { install: `on ${found.host} is too old for this page`, force: "--force " };
  }
  return { text };
}

/** Carries out one request of the app to end processes, and tells it what became of them. */
async function end(app, request) {
  const { id, action, processes } = JSON.parse(request);
  try {
    const answer = await fetch(`/api/tasks/${encodeURIComponent(machine)}/end`, {
      method: "POST",
      headers: { "X-Open-Runner": "1" },
      body: JSON.stringify({ action, processes }),
    });
    const text = await answer.text();
    if (answer.ok) return app.ended(id, text);
    // A proxy's error page is not JSON.
    let message;
    try {
      ({ message } = JSON.parse(text));
    } catch {}
    app.endFailed(id, message ?? `The server answered with error ${answer.status}`);
  } catch (error) {
    app.endFailed(id, error instanceof Error ? error.message : String(error));
  }
}

/** Copies over plain http, where a browser offers no clipboard. The click that asked for it is moments old. */
function copy(text) {
  const box = document.createElement("textarea");
  box.value = text;
  document.body.append(box);
  box.select();
  document.execCommand("copy");
  box.remove();
  canvas.focus();
}

async function main() {
  if (!/^[a-z0-9-]+$/.test(machine)) return say("There is no such machine.");
  const { default: init, TaskManager } = await import(`${folder}/rtm_web.js`);
  await init({ module_or_path: `${folder}/rtm_web_bg.wasm.gz` });
  const app = await TaskManager.start(canvas, INTERVAL);
  note.hidden = true;
  app.allowEnding();

  let last = -Infinity;
  let busy = false;
  let asked = false;
  const tick = async () => {
    const crashed = app.panic();
    if (crashed) return say(`The task manager stopped: ${crashed}`);
    const copied = app.copied();
    if (copied !== undefined) copy(copied);
    for (let next; (next = app.ending()) !== undefined;) void end(app, next);
    const wanted = JSON.parse(app.wanted());
    asked ||= wanted.now;
    const due = !wanted.paused && performance.now() - last >= wanted.interval;
    if (busy || document.hidden || !(asked || due)) return;
    busy = true;
    asked = false;
    last = performance.now();
    try {
      const found = await read(wanted.ports);
      if (found.text !== undefined) {
        note.hidden = true;
        app.reading(found.text);
      } else if (found.why !== undefined) {
        app.failed(found.why);
      } else {
        say(
          element(
            "p",
            `RustTaskManager’s command line tool ${found.install}. Run this there, as the user Open Runner logs in as:`,
          ),
          element(
            "code",
            `cargo install --locked ${found.force}--git https://github.com/SpaceCorps/RustTaskManager rtm-cli`,
          ),
        );
      }
    } catch (error) {
      app.failed(error instanceof Error ? error.message : String(error));
    } finally {
      busy = false;
    }
  };
  setInterval(() => void tick(), 100);
  void tick();
}

main().catch((error) => say(`The task manager can't start: ${error?.message ?? error}`));
