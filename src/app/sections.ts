// Ten sections, one per subject; Ctrl+1 to Ctrl+9 open the first nine in this order and
// Ctrl+, opens Settings. The sidebar has one entry per section; a section with several screens
// shows them as tabs in the page bar (`tabs`). Settings keeps its own tabs (one level only):
// Prompts and Cozy Fox are tabs of Settings, listed here so the palette and the sidebar find them.
import type { Page } from "../lib/store";
import { t } from "../lib/i18n";
import type { Feature } from "../lib/channel";

export interface Section {
  id: "today" | "projects" | "hub" | "planning" | "school" | "stats" | "lab" | "connect" | "phone" | "resources" | "settings";
  label: string;
  /** `dev`: shown only in developer mode (Settings → About). */
  pages: Array<{ page: Page; label: string; dev?: boolean }>;
  /** Its screens are tabs in the page bar instead of sidebar entries. */
  tabs?: boolean;
  /** Exists only in a build with this optional part compiled in (TekBoard Dev). */
  feature?: Feature;
}

export const SECTIONS: Section[] = [
  { id: "today", label: t("Aujourd'hui"), pages: [{ page: "overview", label: t("Aujourd'hui") }] },
  { id: "projects", label: t("Projets"), pages: [{ page: "projects", label: t("Liste") }, { page: "git", label: "Git" }, { page: "testing", label: "Tests" }, { page: "library", label: t("Bibliothèques") }], tabs: true },
  // HUB: where ideas become projects. Its projects tab keeps the page id `hub` (saved pages,
  // `--page hub` and notifications land there).
  { id: "hub", label: "HUB", pages: [{ page: "ideas", label: t("Idées") }, { page: "constellation", label: t("Constellation") }, { page: "hub", label: t("Projets") }], tabs: true },
  { id: "planning", label: t("Planning"), pages: [{ page: "agenda", label: t("Planning") }] },
  { id: "school", label: t("École"), pages: [{ page: "logtime", label: "Logtime" }, { page: "credits", label: t("Crédits") }, { page: "skilltree", label: "Skill Tree" }, { page: "subjects", label: t("Sujets") }, { page: "myepitech", label: "MY Epitech" }], tabs: true },
  { id: "stats", label: "Stats", pages: [{ page: "analytics", label: "Stats" }] },
  { id: "lab", label: t("Labo"), pages: [{ page: "playground", label: "Playground" }, { page: "arena", label: "Arena" }, { page: "boards", label: t("Tableaux") }], tabs: true },
  { id: "connect", label: "Connect", pages: [{ page: "connect", label: t("Personnes") }, { page: "live", label: "TekLive" }, { page: "space", label: "TekSpace" }], tabs: true },
  // Phone: the mobile companion. Only where the `cloud` feature is compiled (TekBoard since 1.6.0, and Dev).
  { id: "phone", label: "Phone", pages: [{ page: "phone", label: "Phone" }], feature: "cloud" },
  { id: "resources", label: t("Modèles"), pages: [{ page: "templates", label: t("Modèles") }] },
  { id: "settings", label: t("Réglages"), pages: [{ page: "settings", label: t("Réglages") }, { page: "prompts", label: "Prompts" }, { page: "cozy", label: "Cozy Fox", dev: true }] },
];

/** The screens of a section that are shown: developer screens only in developer mode. */
export const visiblePages = (s: Section, dev: boolean) => s.pages.filter((p) => dev || !p.dev);

/** A screen that only exists in developer mode. */
export const isDevPage = (page: Page) => SECTIONS.some((s) => s.pages.some((p) => p.page === page && p.dev));

export const sectionOf = (page: Page): Section => SECTIONS.find((s) => s.pages.some((p) => p.page === page)) ?? SECTIONS[0];

const last = new Map<Section["id"], Page>();
/** Remembers the tab used last in each section, so coming back lands where you were. */
export function remember(page: Page) {
  last.set(sectionOf(page).id, page);
}
export const entryOf = (s: Section): Page => last.get(s.id) ?? s.pages[0].page;

/** Whether a section exists in this build: those tied to a feature need it compiled in. */
export const sectionAvailable = (s: Section, features: readonly Feature[]): boolean => !s.feature || features.includes(s.feature);

/** The key that opens a section with Ctrl: 1 to 9 for the first nine, the comma for Settings,
 *  0 for the one tied to a feature (Phone). Numbers skip those, so a release build and TekBoard
 *  Dev keep the same keys for the same sections. */
export function sectionKey(s: Section): string | null {
  if (s.id === "settings") return ",";
  if (s.feature) return SECTIONS.filter((x) => x.feature).indexOf(s) === 0 ? "0" : null;
  const i = SECTIONS.filter((x) => x.id !== "settings" && !x.feature).indexOf(s);
  return i >= 0 && i < 9 ? String(i + 1) : null;
}

/** The section Ctrl+<key> opens. */
export const sectionForKey = (key: string): Section | undefined => SECTIONS.find((s) => sectionKey(s) === key);

/** The name of a screen, as the sidebar and the palette show it. */
export const pageLabel = (page: Page): string => {
  const s = sectionOf(page);
  return s.pages.find((p) => p.page === page)?.label ?? s.label;
};
