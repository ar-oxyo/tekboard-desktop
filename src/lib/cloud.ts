// TekConnect Cloud (private alpha): what the window needs to explain and show. Pure, tested
// in cloud.test.ts. The backend has the commands only in a `--features cloud` build: a
// normal build answers "command not found", and the screens say TekConnect is not included.
import { asAppError, type ChatMessage, type CloudActivity, type CloudFriend, type CloudLive, type CloudNotification, type CloudServer } from "./api";
import { t } from "./i18n";

export type CloudCategoryId = "agenda" | "projects" | "tasks" | "stats" | "presence";

/** What each Mobile Sync category sends, and what it never sends. */
export const CATEGORY_INFO: Record<CloudCategoryId, { label: string; sends: string; never: string }> = {
  agenda: {
    label: t("Agenda"),
    sends: t("Séances, rendus et créneaux de ton planning, d'hier à 31 jours : titre, horaire, module, salle."),
    never: t("Jamais tes notes, tes liens ni le lien de ton agenda."),
  },
  projects: {
    label: t("Projets"),
    sends: t("Nom, module, date de rendu et état de tes projets d'école et de tes projets HUB."),
    never: t("Jamais leur dossier, leur dépôt ni leurs fichiers."),
  },
  tasks: {
    label: t("Organisation"),
    sends: t("Titre, priorité, échéance et état des tâches ouvertes, et de celles faites cette semaine."),
    never: t("Jamais les notes des tâches, ni tes idées."),
  },
  stats: {
    label: t("Stats essentielles"),
    sends: t("Temps de travail du jour et de la semaine, tâches faites et ouvertes : des nombres."),
    never: t("Jamais tes notes MY Epitech, ni ton logtime détaillé."),
  },
  presence: {
    label: t("Présence de mes amis"),
    sends: t("Les noms de tes amis TekConnect, et le droit pour tes téléphones de voir qui est en ligne."),
    never: t("Sans elle, un téléphone ne peut pas lire la présence."),
  },
};

export const CATEGORY_ORDER: CloudCategoryId[] = ["agenda", "projects", "tasks", "stats", "presence"];

/** What stays on this computer, whatever is turned on. */
export const STAYS_LOCAL: Array<{ what: string; how: string }> = [
  { what: t("Session et jeton MY Epitech"), how: t("En mémoire seulement, jamais écrits ni envoyés.") },
  { what: t("Lien de ton agenda"), how: t("Dans un fichier protégé (lisible par toi seul). Bloqué à la sortie.") },
  { what: t("Clés d'API d'Artix"), how: t("Dans le même fichier protégé, jamais dans les réglages.") },
  { what: t("Dépôts, fichiers et chemins"), how: t("Lus sur place. Aucun chemin ne part, même glissé dans un titre.") },
  { what: t("Notes, idées, conversations avec Artix"), how: t("Jamais dans une copie pour le téléphone.") },
  { what: t("Clé TekConnect et clé de données"), how: t("Propres à cet ordinateur, distinctes de ton identité Connect.") },
];

/** A normal build has no cloud command: Tauri answers that the command does not exist. */
export function isMissingCommand(e: unknown): boolean {
  const { code, message } = asAppError(e);
  return /command\s+\S+\s+not\s+found/i.test(message) || code === "command_not_found";
}

/** `123456` → `123 456`, easier to compare aloud. */
export function groupCode(code: string): string {
  return /^\d{6}$/.test(code) ? `${code.slice(0, 3)} ${code.slice(3)}` : code;
}

/** The recovery code in rows of four groups, for reading and copying by hand. */
export function recoveryRows(code: string): string[] {
  const groups = code.split("-").filter(Boolean);
  const rows: string[] = [];
  for (let i = 0; i < groups.length; i += 4) rows.push(groups.slice(i, i + 4).join("-"));
  return rows;
}

/** A pasted invitation: a TekConnect `/i/` link, a `tekboard://invite/` link, or nothing. */
export function looksLikeInvite(text: string): boolean {
  const s = text.trim();
  return /^tekboard:\/\/invite\/[0-9a-f]{32}(#[a-z2-7]{26})?$/.test(s) || /^https?:\/\/[^/\s]+\/i\/[0-9a-f]{32}(#[a-z2-7]{26})?$/.test(s);
}

/** A pasted pairing link from another computer. */
export function looksLikePairLink(text: string): boolean {
  return /^https?:\/\/[^/\s]+\/m\/pair#[0-9a-f]{32}\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/.test(text.trim());
}

/** A server address the backend will accept: https, or http on this computer for tests. */
export function serverProblem(raw: string): string | null {
  const s = raw.trim();
  if (!s) return t("Indique l'adresse de ton serveur TekConnect.");
  const m = /^(https?):\/\/([^/?#@\s]+)\/?$/i.exec(s);
  if (!m) return t("Adresse attendue : https://ton-domaine (sans chemin).");
  const local = /^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?$/i.test(m[2]);
  if (m[1].toLowerCase() === "http" && !local) return t("Le serveur doit être en https (http seulement sur cet ordinateur, pour les tests).");
  return null;
}

export const INVITE_KIND: Record<string, string> = {
  friend: t("Invitation d'ami"),
  space: t("Invitation à un espace TekSpace"),
  hub: t("Invitation à un projet HUB"),
};

export const PERMISSION: Record<string, string> = {
  join: t("rejoindre"),
  chat: t("discuter"),
  view: t("voir"),
  comment: t("commenter"),
  edit: t("modifier"),
};

/** "dans 3 j", "dans 5 h", "expirée", from Unix seconds. */
export function expiresIn(at: number, now: number = Date.now() / 1000): string {
  const left = at - now;
  if (left <= 0) return t("expirée");
  if (left < 3600) return t("dans {n} min", { n: Math.max(1, Math.round(left / 60)) });
  if (left < 86_400) return t("dans {n} h", { n: Math.round(left / 3600) });
  return t("dans {n} j", { n: Math.round(left / 86_400) });
}

/** The live presence line: a tone and a sentence (no URL, no detail beyond the reason). */
export function liveLabel(l: CloudLive): { tone: "ok" | "info" | "warn" | "neutral"; text: string } {
  const online = (l.friends ?? []).filter((f) => f.status === "online" || f.status === "away" || f.status === "busy").length;
  switch (l.state) {
    case "online":
      return { tone: "ok", text: online ? t("Connecté, {n} ami(s) en ligne", { n: online }) : t("Connecté, aucun ami en ligne") };
    case "connecting":
      return { tone: "info", text: t("Connexion…") };
    case "offline":
      return { tone: "warn", text: l.retryIn ? t("Hors ligne, nouvel essai dans {s} s", { s: l.retryIn }) : t("Hors ligne") };
    case "disabled":
      return { tone: "neutral", text: t("Désactivé") };
    default:
      return { tone: "neutral", text: t("Arrêtée") };
  }
}

// ───────────────────────── TekConnect remote: friends and conversations ─────────────────────────

export const ACTIVITIES: CloudActivity[] = ["available", "coding", "session", "helping", "break", "dnd"];

export const ACTIVITY_LABEL: Record<CloudActivity, string> = {
  available: t("Disponible"),
  coding: t("En train de coder"),
  session: t("En session de travail"),
  helping: t("Disponible pour aider"),
  break: t("En pause"),
  dnd: t("Ne pas déranger"),
};

export const STATUS_TEXT_MAX = 60;
export const MESSAGE_MAX = 2000;

/** How long a status text stays, in hours (0 = until changed). The server accepts 7 days at most. */
export const STATUS_DURATIONS: Array<{ hours: number; label: string }> = [
  { hours: 0, label: t("Jusqu'à ce que je le change") },
  { hours: 1, label: t("1 heure") },
  { hours: 4, label: t("4 heures") },
  { hours: 24, label: t("Aujourd'hui") },
  { hours: 168, label: t("7 jours") },
];

const ONLINE = new Set(["online", "away", "busy"]);
export const isOnline = (f: Pick<CloudFriend, "status">): boolean => ONLINE.has(f.status);

export interface FriendGroups {
  online: CloudFriend[];
  offline: CloudFriend[];
}

/** Friends in two groups. Inside each: unread first, then online before away before busy, then by name. */
export function groupFriends(friends: CloudFriend[]): FriendGroups {
  const rank: Record<string, number> = { online: 0, away: 1, busy: 2, offline: 3 };
  const sorted = [...friends].sort((a, b) => (b.unread > 0 ? 1 : 0) - (a.unread > 0 ? 1 : 0) || rank[a.status] - rank[b.status] || a.displayName.localeCompare(b.displayName, "fr", { sensitivity: "base" }));
  return { online: sorted.filter(isOnline), offline: sorted.filter((f) => !isOnline(f)) };
}

export const totalUnread = (friends: CloudFriend[]): number => friends.reduce((n, f) => n + f.unread, 0);

/** The tone of the small dot on an avatar. */
export function presenceTone(f: Pick<CloudFriend, "status">): "ok" | "warn" | "danger" | "neutral" {
  return f.status === "online" ? "ok" : f.status === "away" ? "warn" : f.status === "busy" ? "danger" : "neutral";
}

/** What a bubble shows at its corner: a clock (waiting), one tick (sent), two (delivered), two inked (read), or a failure. */
export type Tick = "clock" | "sent" | "delivered" | "read" | "failed";
export function tickOf(m: Pick<ChatMessage, "mine" | "state">): Tick | null {
  if (!m.mine) return null;
  return m.state === "queued" ? "clock" : m.state === "sent" ? "sent" : m.state === "delivered" ? "delivered" : m.state === "read" ? "read" : "failed";
}

/** Whether the composer may send, and if not, why (shown on the disabled button). */
export function sendBlock(friend: Pick<CloudFriend, "keyChanged" | "displayName">, text: string, live?: Pick<CloudLive, "state"> | null): string | null {
  if (friend.keyChanged) return t("La clé de {n} a changé : teste le code d'abord.", { n: friend.displayName });
  if (live?.state === "disabled") return t("TekConnect est désactivé.");
  if (!text.trim()) return t("Écris un message.");
  if (text.length > MESSAGE_MAX) return t("{n} caractères au plus.", { n: MESSAGE_MAX });
  return null;
}

export type SocialToastKind = "message" | "social" | "notification";

/** One toast per event, silenced while my own activity is "do not disturb" (or a type is turned off). */
export function shouldToast(activity: CloudActivity | null | undefined, kind: SocialToastKind, off: ReadonlySet<string> = new Set()): boolean {
  return activity !== "dnd" && !off.has(kind);
}

/** The unread badge text: "9+" past nine. */
export const badgeText = (n: number): string => (n > 9 ? "9+" : String(n));

export function statusTextProblem(text: string): string | null {
  return text.length > STATUS_TEXT_MAX ? t("{n} caractères au plus.", { n: STATUS_TEXT_MAX }) : null;
}

/** `statusUntil` (Unix seconds) from a duration in hours, or null. */
export const untilFromHours = (hours: number, now: number = Date.now() / 1000): number | null => (hours > 0 ? Math.round(now + hours * 3600) : null);

/** The closest duration choice for a stored deadline, for the select. */
export function hoursFromUntil(until: number | null, now: number = Date.now() / 1000): number {
  if (!until || until <= now) return 0;
  const h = (until - now) / 3600;
  return STATUS_DURATIONS.slice(1).reduce((best, d) => (Math.abs(d.hours - h) < Math.abs(best - h) ? d.hours : best), 168);
}

/** The pill at the top of Connect. */
export function connectPill(live: Pick<CloudLive, "state" | "retryIn"> | undefined, server: Pick<CloudServer, "origin" | "kind"> | undefined): { tone: "ok" | "info" | "warn" | "neutral"; text: string } {
  const host = server ? server.origin.replace(/^https?:\/\//, "") : "";
  switch (live?.state) {
    case "online":
      return { tone: "ok", text: host ? t("En ligne · {server}", { server: host }) : t("En ligne") };
    case "connecting":
      return { tone: "info", text: t("Connexion…") };
    case "offline":
      return { tone: "warn", text: live.retryIn ? t("Hors ligne, nouvel essai dans {s} s", { s: live.retryIn }) : t("Hors ligne") };
    case "disabled":
      return { tone: "neutral", text: t("TekConnect désactivé") };
    default:
      return { tone: "neutral", text: t("Pas de compte TekConnect") };
  }
}

/** The notifications that were not read yet, one per sender (the server groups them already). */
export const unreadNotifications = (list: CloudNotification[]): CloudNotification[] => list.filter((n) => !n.read);

/** A message that arrived or changed state, folded into the list already shown (by id), in time order. */
export function mergeMessage(list: ChatMessage[], m: ChatMessage): ChatMessage[] {
  const i = list.findIndex((x) => x.id === m.id);
  const next = i >= 0 ? list.map((x, j) => (j === i ? { ...x, ...m } : x)) : [...list, m];
  return next.sort((a, b) => a.sentAt - b.sentAt);
}

/** A stable hex string from an account id, for the colour of an initials avatar. */
export function hexOf(id: string): string {
  let h = 0;
  for (const ch of id) h = (Math.imul(h, 31) + ch.charCodeAt(0)) >>> 0;
  return h.toString(16).padStart(8, "0");
}

/** The words under a received or sent share card. */
export function shareStatusText(status: string, mine: boolean): string {
  switch (status) {
    case "offered":
      return mine ? t("En attente de réponse") : t("Te propose ce fichier");
    case "sending":
    case "receiving":
      return mine ? t("Envoi…") : t("Réception…");
    case "sent":
      return t("Envoyé");
    case "received":
      return t("En quarantaine : à ranger dans Connect");
    case "imported":
      return t("Importé");
    case "declined":
      return t("Refusé");
    case "expired":
      return t("Expiré");
    case "cancelled":
      return t("Annulé");
    default:
      return t("Échec");
  }
}
