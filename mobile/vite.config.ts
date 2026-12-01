import { createHash } from "node:crypto";
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { defineConfig, type Plugin } from "vitest/config";

const version = (JSON.parse(readFileSync("package.json", "utf8")) as { version: string }).version;

/** The CSP of the page (also sent as a header by the server for `/m/`): scripts and styles
 *  from this origin only, no eval, no inline script, the API on the same origin. */
export const CSP =
  "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'";

const sha = (b: Buffer | string | Uint8Array) => createHash("sha256").update(b).digest("hex");

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    return statSync(p).isDirectory() ? files(p) : [p];
  });
}

/**
 * The shell: every file of the page, its SHA-256, and one SHA-256 over the sorted list
 * (`<sha256>  <path>` lines). The build writes it to `dist/shell.json` (served, so the
 * desktop can compare) and to `shell.lock.json` (versioned, embedded in the desktop build).
 * The service worker caches exactly these files, under a name derived from the shell hash.
 */
function shell(): Plugin {
  return {
    name: "tekboard-shell",
    apply: "build",
    enforce: "post",
    transformIndexHtml: {
      order: "post",
      handler: (html) => html.replace("<head>", `<head>\n    <meta http-equiv="Content-Security-Policy" content="${CSP}" />`),
    },
    // Hashed from the files as written: Vite still rewrites chunks after `generateBundle`
    // (preload helper of a dynamic import), so hashing `chunk.code` there gave other bytes.
    writeBundle(options, bundle) {
      const dir = options.dir ?? "dist";
      const out: Record<string, string> = {};
      for (const name of Object.keys(bundle)) out[name] = sha(readFileSync(join(dir, name)));
      for (const p of files("public")) out[relative("public", p).split("\\").join("/")] = sha(readFileSync(p));
      const listed = Object.keys(out).sort();
      const cache = sha(listed.map((f) => `${out[f]}  ${f}`).join("\n")).slice(0, 16);
      const sw = `// TekBoard phone shell ${version}: caches the page's files only (never /v1/, never a copy).
const CACHE = "tekboard-shell-${cache}";
const SHELL = ${JSON.stringify(listed.map((f) => `/m/${f}`))};
self.addEventListener("install", (e) => e.waitUntil(caches.open(CACHE).then((c) => c.addAll(SHELL)).then(() => self.skipWaiting())));
self.addEventListener("activate", (e) => e.waitUntil(caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== CACHE).map((k) => caches.delete(k)))).then(() => self.clients.claim())));
self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.origin !== self.location.origin || !url.pathname.startsWith("/m/")) return;
  if (e.request.mode === "navigate") return e.respondWith(caches.match("/m/index.html").then((r) => r || fetch(e.request)));
  if (SHELL.includes(url.pathname)) e.respondWith(caches.match(url.pathname).then((r) => r || fetch(e.request)));
});
`;
      writeFileSync(join(dir, "sw.js"), sw);
      out["sw.js"] = sha(sw);
      const all = [...listed, "sw.js"].sort();
      const manifest = { version, sha256: sha(all.map((f) => `${out[f]}  ${f}`).join("\n")), files: Object.fromEntries(all.map((f) => [f, out[f]])) };
      const text = JSON.stringify(manifest, null, 2) + "\n";
      writeFileSync(join(dir, "shell.json"), text);
      writeFileSync("shell.lock.json", text);
    },
  };
}

export default defineConfig({
  base: "/m/",
  oxc: { jsx: { runtime: "automatic", importSource: "preact" } },
  define: { __SHELL_VERSION__: JSON.stringify(version) },
  plugins: [shell()],
  build: { target: "es2022", modulePreload: { polyfill: false }, assetsInlineLimit: 0, sourcemap: false },
  server: { port: 1451, strictPort: true },
  test: { environment: "node", include: ["src/**/*.test.ts"] },
});
