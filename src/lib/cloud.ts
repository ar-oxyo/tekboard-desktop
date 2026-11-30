// TekConnect Cloud (private alpha): what the window needs to explain and show. Pure, tested
// in cloud.test.ts. The backend has the commands only in a `--features cloud` build: a
// normal build answers "command not found", and the screens say TekConnect is not included.
import { asAppError, type CloudLive } from "./api";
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
  const online = l.friends.filter((f) => f.status === "online" || f.status === "away" || f.status === "busy").length;
  switch (l.state) {
    case "online":
      return { tone: "ok", text: online ? t("Connecté, {n} ami(s) en ligne", { n: online }) : t("Connecté, aucun ami en ligne") };
    case "connecting":
      return { tone: "info", text: t("Connexion…") };
    case "offline":
      return { tone: "warn", text: l.retryIn ? t("Hors ligne, nouvel essai dans {s} s", { s: l.retryIn }) : t("Hors ligne") };
    default:
      return { tone: "neutral", text: t("Arrêtée") };
  }
}
