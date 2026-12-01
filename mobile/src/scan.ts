// Pure parts of the in-app pairing: which text is a pair link for this page, and whether
// the page runs in a browser that should be told to install it first (iOS Safari).
import { parsePairFragment } from "./crypto";

/** The `#fragment` of a pair link, only when the text is a TekBoard pair link for THIS origin
 *  (`<origin>/m/pair#<id>.<key>.<secret>`) with a well-formed payload; `null` otherwise. */
export function pairFragmentFromLink(text: string, origin: string): string | null {
  let url: URL;
  try {
    url = new URL(text.trim());
  } catch {
    return null;
  }
  if (url.origin !== origin || url.pathname !== "/m/pair") return null;
  return parsePairFragment(url.hash) ? url.hash : null;
}

interface NavLike {
  userAgent?: string;
  platform?: string;
  maxTouchPoints?: number;
  standalone?: boolean;
}

export function isIos(nav: NavLike): boolean {
  if (/iPad|iPhone|iPod/.test(nav.userAgent ?? "")) return true;
  // iPadOS reports a Mac; only a touch screen gives it away.
  return nav.platform === "MacIntel" && (nav.maxTouchPoints ?? 0) > 1;
}

/** iOS in a Safari tab (not the home-screen app): its storage is not the app's. */
export function isIosBrowser(nav: NavLike, matchMedia?: (q: string) => { matches: boolean }): boolean {
  if (!isIos(nav)) return false;
  if (nav.standalone === true) return false;
  if (nav.standalone === undefined && matchMedia?.("(display-mode: standalone)").matches) return false;
  return true;
}

export function installHintSeen(): boolean {
  try {
    return localStorage.getItem("hint.install") === "1";
  } catch {
    return false;
  }
}

export function markInstallHintSeen(): void {
  try {
    localStorage.setItem("hint.install", "1");
  } catch {
    // private mode: the hint simply comes back next time.
  }
}
