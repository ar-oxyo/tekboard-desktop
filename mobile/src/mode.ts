// The appearance: the phone's own, or forced light/dark (Ce téléphone).
export function applyMode(m: string): void {
  if (m === "light" || m === "dark") document.documentElement.dataset.mode = m;
  else delete document.documentElement.dataset.mode;
  // The theme-color of the browser bar follows the forced mode, else the system's (index.html).
  for (const meta of document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]')) {
    const own = (meta.dataset.own ??= meta.content);
    meta.content = m === "light" ? "#f3efe6" : m === "dark" ? "#181715" : own;
    if (m === "light" || m === "dark") meta.removeAttribute("media");
    else meta.setAttribute("media", own === "#f3efe6" ? "(prefers-color-scheme: light)" : "(prefers-color-scheme: dark)");
  }
}
