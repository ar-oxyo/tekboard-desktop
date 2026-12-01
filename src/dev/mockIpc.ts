// Development only: lets the UI run in a plain browser (Vite dev server, no Tauri) with
// realistic data, so screens can be looked at and captured without the Rust backend.
// Loaded by main.tsx only when `import.meta.env.DEV` and outside the Tauri webview; never
// part of a production bundle.
//
// URL parameters: `?hubopen=1` opens that HUB project; `?page=projects&theme=aurora&mode=light&sheet=<path>&empty=1&fail=cmd1,cmd2&lite=1&dev=1`
//   empty  every list comes back empty (empty states)
//   fail   these commands reject (error states)
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import apiSource from "../lib/api.ts?raw";
import { fixtures } from "./fixtures";
import { useUi } from "../lib/store";

type Kind = "array" | "void" | "nullable" | "boolean" | "number" | "string" | "record" | "object";

/** Return kind of every command, read from the `invoke<T>("cmd")` calls of api.ts. */
function returnKinds(): Map<string, Kind> {
  const kinds = new Map<string, Kind>();
  for (const m of apiSource.matchAll(/invoke<(.+?)>\("([a-z0-9_:|]+)"/g)) {
    const type = m[1].trim();
    const kind: Kind = /\[\]$|^Array</.test(type)
      ? "array"
      : /^(void|null|unknown)$/.test(type)
        ? "void"
        : /\| null$/.test(type)
          ? "nullable"
          : /^(boolean|number|string)$/.test(type)
            ? (type as Kind)
            : /^Record</.test(type)
              ? "record"
              : "object";
    kinds.set(m[2], kind);
  }
  return kinds;
}

const FALLBACK: Record<Exclude<Kind, "object">, unknown> = { array: [], void: null, nullable: null, boolean: false, number: 0, string: "", record: {} };

export function installMock() {
  const params = new URLSearchParams(window.location.search);
  const empty = params.has("empty");
  const fail = new Set((params.get("fail") ?? "").split(",").filter(Boolean));
  const kinds = returnKinds();
  const mode = params.get("mode");
  if (mode) localStorage.setItem("tekboard.colorMode", mode);
  const seeded = fixtures.ui_prefs_get;
  // ?lite=1 starts in light mode, ?dev=1 with the developer mode on.
  const prefs: Record<string, unknown> = { ...((typeof seeded === "function" ? seeded({}, params) : seeded) as object), ...(mode ? { colorMode: mode } : {}), ...(params.get("hubopen") ? { "hub.open": Number(params.get("hubopen")) } : {}), ...(params.has("lite") ? { lite: params.get("lite") !== "0" } : {}), ...(params.has("dev") ? { devMode: true } : {}) };
  if (params.has("lite")) localStorage.setItem("tekboard.lite", params.get("lite") !== "0" ? "on" : "off");

  // ?open=artix|inbox|palette|shortcuts|capture|share|share-note|received|invite|pair opens an overlay once the app has started.
  const open = params.get("open");
  const stab = params.get("stab");
  // ?space=demo: seated at a lively TekSpace table (panel, chat, music, focus).
  if (params.get("space") === "demo") window.setTimeout(() => void import("./spaceFixture").then((m) => m.seedSpace()), 400);
  if (stab) window.setTimeout(() => useUi.setState({ settingsTab: stab as never }), 500);
  // ?plan=activities|prereg|journal: Planning opens on that view (MY Epitech activities).
  const plan = params.get("plan");
  if (plan) useUi.setState({ planView: plan as never });
  if (open)
    window.setTimeout(() => {
      const ui = useUi.getState();
      if (open === "artix") ui.openAssistant();
      else if (open === "inbox") ui.openInbox();
      else if (open === "palette") ui.setPaletteOpen(true);
      else if (open === "shortcuts") useUi.setState({ shortcutsOpen: true });
      else if (open === "capture") ui.setCaptureOpen(true);
      // TekShare: the share sheet (picker or note editor), or the "Reçu" card of a received item.
      else if (open === "share") ui.openSharePicker();
      else if (open === "share-note") ui.openSharePicker("note", ["f00dbabe00112233"]);
      else if (open === "received") ui.openReceived("t1");
      // TekConnect Cloud: a received invitation ticket, or the pairing dialog (code step).
      else if (open === "invite") void Promise.all([import("../features/cloud/bus"), import("./cloudFixture")]).then(([b, f]) => b.useCloudBus.getState().openInvite(f.demoInviteLink(params)));
      else if (open === "pair") void import("../features/cloud/bus").then((b) => b.useCloudBus.getState().openPair("mobile"));
    }, 600);

  mockWindows(params.get("window") === "capture" ? "capture" : "main");
  mockIPC(
    async (cmd, args) => {
      // A short, realistic delay so loading states exist for a frame or two.
      await new Promise((r) => setTimeout(r, 40));
      if (cmd === "ui_prefs_get") return prefs;
      if (cmd === "ui_prefs_set") return Object.assign(prefs, (args as { prefs?: object })?.prefs ?? {}), null;
      // The webview's zoom, imitated with CSS zoom in a plain browser.
      if (cmd === "app_set_zoom") {
        const zoom = Number((args as { zoom?: number })?.zoom ?? 1);
        document.documentElement.style.zoom = String(zoom);
        return zoom;
      }
      if (fail.has(cmd)) throw { code: "mock_failure", message: `Échec simulé de ${cmd}` };
      const kind = kinds.get(cmd);
      if (empty && kind === "array") return [];
      const f = fixtures[cmd];
      if (f !== undefined) return typeof f === "function" ? f((args ?? {}) as Record<string, unknown>, params) : f;
      if (cmd.startsWith("plugin:")) return null;
      if (kind && kind !== "object") return FALLBACK[kind];
      // An object nobody wrote a fixture for: say so, like a real backend error would.
      throw { code: "mock_missing", message: `Pas de donnée de démonstration pour ${cmd}` };
    },
    { shouldMockEvents: true },
  );
}
