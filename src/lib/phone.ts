// Phone: the screen of the mobile companion. Pure logic (hosting choice, steps, what the page
// shows, how a connection test is explained), tested in phone.test.ts.
import type { CloudServerCheck, CloudStatus } from "./api";
import { t } from "./i18n";
import { serverProblem } from "./cloud";

/** The official TekBoard server (its phone page is `https://tekboard.eu/m/`). Keep it equal to
 *  `OFFICIAL` in `src-tauri/src/cloud/servers.rs`. Emptied, the option says "Bientôt disponible". */
export const OFFICIAL_SERVER = "https://tekboard.eu";

export const officialAvailable = (official: string = OFFICIAL_SERVER): boolean => serverProblem(official) === null && official.trim().startsWith("https://");

export type Hosting = "official" | "own" | "local";

/** Which hosting an account uses, from its server address. */
export function hostingOf(server: string | null | undefined, official: string = OFFICIAL_SERVER): "official" | "own" | null {
  if (!server) return null;
  const norm = (s: string) => s.trim().replace(/\/+$/, "").toLowerCase();
  return official && norm(server) === norm(official) ? "official" : "own";
}

/** What the Phone screen shows. */
export type PhoneView =
  /** The build has no `cloud` feature: a clean empty state. */
  | "unavailable"
  /** The status is not known yet. */
  | "loading"
  /** First launch: official server, my own server, or stay local. */
  | "hosting"
  /** The user stays local, on purpose: say so, and how to come back. */
  | "local"
  /** "Mon serveur": the guided install, address and test. */
  | "guide"
  /** A server is chosen, the account is not created yet. */
  | "account"
  /** Account present: devices, pairing, privacy. */
  | "ready";

export function phoneView(i: {
  feature: boolean;
  status: CloudStatus | undefined;
  missing: boolean;
  choice: Hosting | null;
  /** the address of "Mon serveur", once tested */
  server: string;
  stayLocal: boolean;
  /** "Changer de serveur" was clicked on the ready screen: the choice is shown again */
  switching?: boolean;
  /** TekConnect is turned off (an account that chose to stay local) */
  disabled?: boolean;
}): PhoneView {
  if (!i.feature || i.missing) return "unavailable";
  if (!i.status) return "loading";
  if (i.status.signedIn) {
    if (i.stayLocal && i.disabled) return "local";
    if (!i.switching) return "ready";
  }
  if (i.choice === "official") return "account";
  if (i.choice === "own") return i.server ? "account" : "guide";
  if (i.stayLocal) return "local";
  return "hosting";
}

/** The pairing steps, in the order the user goes through them. */
export const PAIR_STEPS = ["server", "categories", "qr", "code"] as const;
export type PairStep = (typeof PAIR_STEPS)[number];

export const PAIR_LABEL: Record<PairStep, () => string> = {
  server: () => t("Serveur"),
  categories: () => t("Ce que tu partages"),
  qr: () => t("Téléphone"),
  code: () => t("Code"),
};

/** The QR code stays up until the phone has opened the link and a code is offered: then it is the code's turn. */
export function pairStepNow(i: { stage: "categories" | "pairing"; code: string | null }): PairStep {
  if (i.stage === "categories") return "categories";
  return i.code ? "code" : "qr";
}

export type StepState = "done" | "now" | "next";
/** Each step as done, current or next. The first (server) is always done: it was chosen before. */
export function stepStates(now: PairStep): Array<{ step: PairStep; state: StepState }> {
  const at = PAIR_STEPS.indexOf(now);
  return PAIR_STEPS.map((step, i) => ({ step, state: i < at ? "done" : i === at ? "now" : "next" }));
}

/** Seconds left before a pairing code expires (never negative). */
export const secondsLeft = (expiresAt: number, now: number = Date.now() / 1000): number => Math.max(0, Math.ceil(expiresAt - now));

/** 4:07, for the countdown. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** The command that installs the server (see server/INSTALL.md). */
export const INSTALL_COMMAND = "sudo ./server/install.sh";
export const INSTALL_DOC = "server/INSTALL.md";

export const PREREQUISITES = (): Array<{ title: string; hint: string }> => [
  { title: t("Un serveur (VPS)"), hint: t("Une petite machine Linux suffit, avec un accès par SSH.") },
  { title: "Docker", hint: t("Le script l'utilise pour lancer le serveur et son certificat.") },
  { title: t("Un nom de domaine"), hint: t("Il doit pointer vers ton serveur : le téléphone exige https.") },
];

/** How a connection test is explained: a tone, a short sentence, and the way out. */
export function diagnose(c: CloudServerCheck): { tone: "ok" | "warn" | "danger"; title: string; fix: string | null } {
  switch (c.kind) {
    case "ok":
      return c.mobilePage
        ? { tone: "ok", title: t("Serveur joignable"), fix: null }
        : { tone: "warn", title: t("Serveur joignable, sans page pour le téléphone"), fix: t("Le compte et TekConnect marcheront, mais pas l'association d'un téléphone. Relance l'installation pour publier la page.") };
    case "dns":
      return { tone: "danger", title: t("Adresse introuvable"), fix: t("Le domaine ne pointe vers aucun serveur. Vérifie l'orthographe et l'enregistrement DNS (il peut mettre un moment à se propager).") };
    case "refused":
      return { tone: "danger", title: t("Connexion refusée"), fix: t("Le serveur ne répond pas sur ce port. Vérifie que le conteneur tourne et que les ports 80 et 443 sont ouverts.") };
    case "timeout":
      return { tone: "danger", title: t("Pas de réponse"), fix: t("Le serveur ne répond pas à temps. Vérifie ta connexion, le pare-feu et que la machine est allumée.") };
    case "tls":
      return { tone: "danger", title: t("Certificat refusé"), fix: t("Le certificat https n'est pas valable pour ce domaine. Attends la fin de sa génération, ou vérifie que le domaine pointe bien ici.") };
    case "not_tekconnect":
      return { tone: "danger", title: t("Ce n'est pas un serveur TekConnect"), fix: t("L'adresse répond, mais pas comme TekConnect. Vérifie le domaine, et le chemin du proxy s'il y en a un.") };
    default:
      return { tone: "danger", title: t("Réponse inattendue ({code})", { code: c.httpStatus ?? "?" }), fix: t("Le serveur a répondu avec une erreur. Regarde ses journaux : docker compose logs.") };
  }
}

/** Whether a test result lets the user go on (a server without a phone page can still host the account). */
export const checkAllowsContinue = (c: CloudServerCheck | undefined): boolean => !!c && c.kind === "ok";

/** The counts and states the privacy card summarises. */
export function privacySummary(s: CloudStatus, official: string = OFFICIAL_SERVER) {
  const on = (id: string) => !!s.categories.find((c) => c.id === id)?.enabled;
  return {
    hosting: hostingOf(s.server, official),
    agenda: on("agenda"),
    projects: on("projects"),
    tasks: on("tasks"),
    stats: on("stats"),
    presence: on("presence"),
    phones: s.devices.filter((d) => d.kind === "mobile").length,
    connected: s.signedIn,
  };
}

/** A device's state: `ignored` if no computer of the account signed it, `active` otherwise. */
export function deviceState(name: string, untrusted: string[], lastSeenAt: number | null, now: number = Date.now() / 1000): "ignored" | "active" | "idle" {
  if (untrusted.includes(name)) return "ignored";
  return lastSeenAt && now - lastSeenAt < 24 * 3600 ? "active" : "idle";
}

/** Where the server's documentation can be opened from the app (a web address). Emptied, the
 *  screen shows the file's path to copy. */
export const SERVER_DOCS_URL = "https://github.com/ar-oxyo/tekboard-desktop/blob/main/server/INSTALL.md";
