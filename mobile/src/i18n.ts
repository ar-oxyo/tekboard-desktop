// French first, like the desktop; English when the phone is set to English (main.tsx).
import { en } from "./en";

let lang: "fr" | "en" = "fr";

export function setLang(l: string | undefined): void {
  lang = l && !l.toLowerCase().startsWith("fr") && l.toLowerCase().startsWith("en") ? "en" : "fr";
  if (typeof document !== "undefined") document.documentElement.lang = lang;
}

export function getLang(): "fr" | "en" {
  return lang;
}

export function t(fr: string, vars?: Record<string, string | number>): string {
  let s = lang === "en" ? (en[fr] ?? fr) : fr;
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.split(`{${k}}`).join(String(v));
  return s;
}
