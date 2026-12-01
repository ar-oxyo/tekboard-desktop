import { render } from "preact";
import { App, type Demo } from "./app";
import { setLang } from "./i18n";
import { applyMode } from "./mode";
import "./styles.css";

setLang(navigator.language);
try {
  applyMode(localStorage.getItem("mode") ?? "auto");
} catch {
  /* storage blocked: the phone's own mode */
}

async function boot() {
  let demo: Demo | undefined;
  // Demonstration data for captures, in `vite` dev only: absent from the built page.
  if (import.meta.env.DEV) {
    const p = new URLSearchParams(location.search);
    if (p.has("demo")) {
      demo = (await import("./dev/demo")).demo(p);
      if (p.get("mode")) applyMode(p.get("mode")!);
    }
  }
  render(<App demo={demo} />, document.getElementById("app")!);
}
boot();

// The service worker keeps the shell (never the API, never a copy) for offline starts.
if (import.meta.env.PROD && "serviceWorker" in navigator) {
  navigator.serviceWorker.register("/m/sw.js", { scope: "/m/" }).catch(() => undefined);
}
