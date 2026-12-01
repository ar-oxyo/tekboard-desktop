// TekShare on the screen side: words for kinds, statuses and destinations, who can receive,
// and the TekBoard items the share sheet offers (so most shares never need the system file
// chooser). Pure: the sheet and the "Reçu" card only lay these out.
import type { BoardMeta, Capture, Draft, HubItem, HubProject, Library, PeerView, PromptDef, ShareResource, TemplateSummary, Transfer } from "./api";
import { shareOf } from "./brain";
import { t } from "./i18n";

export const KIND_LABEL: Record<string, string> = {
  file: t("Fichier"),
  folder: t("Dossier"),
  snippet: t("Extrait de code"),
  cfunction: t("Fonction C"),
  library: t("Bibliothèque"),
  template: t("Modèle"),
  prompt: t("Prompt Artix"),
  tests: t("Jeu de tests"),
  arena: t("Rapport de benchmark"),
  log: t("Journal"),
  error: t("Message d'erreur"),
  patch: t("Patch Git"),
  note: t("Note"),
  draft: t("Brouillon du Playground"),
  config: t("Réglages TekBoard"),
  board: t("Tableau blanc"),
};

export const STATUS_LABEL: Record<Transfer["status"], string> = {
  offered: t("En attente de réponse"),
  sending: t("Envoi…"),
  sent: t("Envoyé"),
  receiving: t("Réception…"),
  received: t("Reçu, à ranger"),
  imported: t("Rangé"),
  declined: t("Refusé"),
  failed: t("Échec"),
  cancelled: t("Annulé"),
  expired: t("Expiré"),
};

export const DEST_LABEL: Record<string, string> = {
  playground: t("Ouvrir dans le Playground"),
  library: t("Ajouter aux bibliothèques"),
  template: t("Ajouter aux modèles"),
  prompt: t("Ajouter aux prompts"),
  project: t("Copier dans un projet"),
  patch: t("Appliquer à un projet"),
  arena: t("Ouvrir dans l'Arena"),
  artix: t("Faire analyser par Artix"),
  downloads: t("Enregistrer dans Téléchargements"),
  config: t("Appliquer à mes réglages"),
  board: t("Ajouter à mes tableaux"),
  inbox: t("Ajouter à mon Inbox"),
};

/** One line under each destination of the "Reçu" card: what choosing it does. */
export const DEST_HINT: Record<string, string> = {
  playground: t("Un nouveau brouillon, rien n'est compilé tant que tu ne le lances pas."),
  library: t("Copiée dans tes bibliothèques, sous le nom choisi."),
  template: t("Ajouté à tes modèles, sous le nom choisi."),
  prompt: t("Une nouvelle version du prompt, pas activée."),
  project: t("Fichiers copiés dans le projet choisi, sans rien remplacer."),
  patch: t("Testé d'abord avec git apply --check, appliqué seulement ensuite."),
  arena: t("Le rapport s'ouvre en lecture dans l'Arena."),
  artix: t("Artix lit le texte et t'explique ce qu'il faut en retenir."),
  downloads: t("Copié dans ton dossier Téléchargements, sans rien remplacer."),
  config: t("Thème et apparence seulement, jamais de clé ni de chemin."),
  board: t("Une copie du tableau dans tes tableaux."),
  inbox: t("Une capture dans ton Inbox, à trier comme les autres."),
};

/** Paired people connected right now, who can receive (not the invisible or busy ones last). */
export function recipients(peers: PeerView[]): PeerView[] {
  const rank = (p: PeerView) => (p.profile.status === "dnd" ? 1 : 0);
  return peers.filter((p) => p.trusted && p.online && !p.blocked).sort((a, b) => rank(a) - rank(b) || a.profile.nick.localeCompare(b.profile.nick));
}

export interface Audience {
  /** Can receive now. */
  online: PeerView[];
  /** Seen on the network but not paired: pair first. */
  nearby: PeerView[];
  /** Paired, not connected. */
  offline: PeerView[];
}

/** Everyone the share sheet shows, in three groups; only `online` can be chosen. Blocked people are left out. */
export function audience(peers: PeerView[]): Audience {
  const online = recipients(peers);
  const sendable = new Set(online.map((p) => p.fp));
  const byName = (a: PeerView, b: PeerView) => a.profile.nick.localeCompare(b.profile.nick);
  return {
    online,
    nearby: peers.filter((p) => !p.blocked && !p.trusted && p.discovered).sort(byName),
    offline: peers.filter((p) => !p.blocked && p.trusted && !sendable.has(p.fp)).sort(byName),
  };
}

export function percent(tr: Transfer): number {
  return tr.size > 0 ? Math.min(100, Math.round((tr.progress / tr.size) * 100)) : 0;
}

export const ACTIVE: Transfer["status"][] = ["offered", "sending", "receiving"];

const TYPES: Array<[RegExp, string]> = [
  [/\.c$/i, "C"],
  [/\.h$/i, t("En-tête C")],
  [/\.(cpp|cc|hpp)$/i, "C++"],
  [/\.py$/i, "Python"],
  [/\.(js|mjs|ts|tsx|jsx)$/i, "JavaScript / TypeScript"],
  [/\.rs$/i, "Rust"],
  [/\.(sh|bash|zsh)$/i, "Shell"],
  [/\.md$/i, "Markdown"],
  [/\.(txt|log)$/i, t("Texte")],
  [/\.json$/i, "JSON"],
  [/\.(ya?ml|toml)$/i, t("Configuration")],
  [/\.pdf$/i, "PDF"],
  [/\.(png|jpe?g|gif|webp|svg)$/i, t("Image")],
  [/\.(pptx?|odp|key)$/i, t("Présentation")],
  [/\.(docx?|odt)$/i, t("Document")],
  [/\.(tekboard-board|excalidraw)$/i, t("Tableau blanc")],
  [/(^|\/)Makefile$/, "Makefile"],
  [/\.patch$|\.diff$/i, "Patch"],
];

/** A word for a file's type, from its name only (nothing is opened). */
export function fileType(name: string): string {
  for (const [re, label] of TYPES) if (re.test(name)) return label;
  const ext = /\.([a-z0-9]{1,8})$/i.exec(name)?.[1];
  return ext ? ext.toUpperCase() : t("Fichier");
}

/** The distinct types in a list of files, the most frequent first, at most `max`. */
export function typesOf(files: string[], max = 3): string[] {
  const n = new Map<string, number>();
  for (const f of files) n.set(fileType(f), (n.get(fileType(f)) ?? 0) + 1);
  return [...n.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, max).map(([k]) => k);
}

// ───────────────────────── what can be shared ─────────────────────────

export type ShareSource = "notes" | "boards" | "templates" | "prompts" | "libraries" | "drafts" | "hub";

export const SOURCES: Array<{ id: ShareSource; label: string }> = [
  { id: "notes", label: t("Notes et captures") },
  { id: "boards", label: t("Tableaux") },
  { id: "templates", label: t("Modèles") },
  { id: "prompts", label: t("Prompts") },
  { id: "libraries", label: t("Bibliothèques") },
  { id: "drafts", label: t("Brouillons") },
  { id: "hub", label: t("Fichiers HUB") },
];

/** A TekBoard item the sheet can send, with what it becomes for TekShare. */
export interface ShareChoice {
  key: string;
  source: ShareSource;
  title: string;
  /** A short second line: kind, size, project… */
  meta: string;
  resource: ShareResource;
}

const firstLine = (s: string) => s.trim().split("\n")[0].trim();

export function captureChoice(c: Capture): ShareChoice {
  const resource = shareOf(c);
  const meta = [KIND_LABEL[resource.kind] ?? resource.kind, c.project, ...c.tags.map((x) => `#${x}`)].filter(Boolean).join(" · ");
  return { key: `capture-${c.id}`, source: "notes", title: c.title || firstLine(c.text) || t("Sans titre"), meta, resource };
}

export function boardChoice(b: BoardMeta): ShareChoice {
  return { key: `board-${b.id}`, source: "boards", title: b.name, meta: KIND_LABEL.board, resource: { kind: "board", id: b.id } };
}

export function templateChoice(x: TemplateSummary): ShareChoice {
  return { key: `template-${x.id}`, source: "templates", title: x.name, meta: [x.kind, x.fileCount > 0 ? t("{n} fichier(s)", { n: x.fileCount }) : null].filter(Boolean).join(" · "), resource: { kind: "template", id: x.id } };
}

/** The version in use (or the default one) is the one that leaves. */
export const PROMPT_DEFAULT = "\u0001default";
export function promptChoice(p: PromptDef): ShareChoice {
  return { key: `prompt-${p.id}`, source: "prompts", title: p.title, meta: p.active ? t("version « {v} »", { v: p.active }) : t("version par défaut"), resource: { kind: "prompt", id: p.id, preset: p.active ?? PROMPT_DEFAULT } };
}

export function libraryChoice(l: Library): ShareChoice {
  return { key: `library-${l.id}`, source: "libraries", title: l.name, meta: KIND_LABEL.library, resource: { kind: "library", id: l.id } };
}

export function draftChoice(d: Draft): ShareChoice {
  return { key: `draft-${d.id}`, source: "drafts", title: d.title, meta: d.files.map((f) => f.name).slice(0, 3).join(", "), resource: { kind: "draft", id: d.id } };
}

/** The files kept with a HUB project (milestones, links… are not files and stay out). */
export function hubFileChoices(project: HubProject, items: HubItem[]): ShareChoice[] {
  return items
    .filter((i) => i.kind === "file" && i.path)
    .map((i) => ({ key: `hub-${i.id}`, source: "hub" as const, title: i.title, meta: `${project.name} · ${fileType(i.path!)}`, resource: { kind: "hubFile" as const, item: i.id } }));
}

export function filterChoices(list: ShareChoice[], query: string): ShareChoice[] {
  const q = query.trim().toLowerCase();
  return q ? list.filter((c) => `${c.title} ${c.meta}`.toLowerCase().includes(q)) : list;
}

/** A note written in the sheet: its title is the first line, cut at 60 characters. Nothing for blank text. */
export function noteResource(text: string, title = ""): ShareResource | null {
  if (!text.trim()) return null;
  return { kind: "note", title: (title.trim() || firstLine(text)).slice(0, 60), text };
}

/** What the toast says once offers have gone out, some perhaps refused. */
export function offerOutcome(sent: string[], failed: Array<[string, string]>): { kind: "ok" | "error" | "info"; title: string; detail: string } {
  if (failed.length === 0)
    return { kind: "ok", title: sent.length === 1 ? t("Proposé à {n}", { n: sent[0] }) : t("Proposé à {n} personnes", { n: sent.length }), detail: t("Chacun voit ton offre et décide de l'accepter.") };
  const why = failed.map(([who, msg]) => `${who} : ${msg}`).join("\n");
  if (sent.length === 0) return { kind: "error", title: t("Partage impossible"), detail: why };
  return { kind: "info", title: t("Proposé à {ok}, pas à {ko}", { ok: sent.join(", "), ko: failed.map(([w]) => w).join(", ") }), detail: why };
}
