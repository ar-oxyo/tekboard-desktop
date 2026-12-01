// Projet HUB, the logic without screens: stages, what a field holds, the next steps worth
// suggesting (from recorded facts only), the credit estimates added up, and the summary a
// student exports. Pure, tested in hub.test.ts. Nothing here invents an achievement, a skill
// or an official figure: every line comes from what the student recorded.
import type { HubFacts, HubItem, HubProject, HubStage } from "./api";
import { fmtDur } from "./plan";
import { t } from "./i18n";

/** Maturity, in order. The student moves freely between them: nothing is imposed. */
export const STAGES: Array<{ id: HubStage; label: string; hint: string }> = [
  { id: "idea", label: t("Idée"), hint: t("Une intuition, encore à creuser.") },
  { id: "concept", label: t("Concept"), hint: t("Le problème et la réponse sont posés.") },
  { id: "prototype", label: t("Prototype"), hint: t("Une première version qui montre l'idée.") },
  { id: "mvp", label: t("MVP"), hint: t("Le minimum utile, testable par quelqu'un.") },
  { id: "dev", label: t("Développement"), hint: t("Le projet grandit, fonctionnalité par fonctionnalité.") },
  { id: "final", label: t("Version finale"), hint: t("On termine, on teste, on corrige.") },
  { id: "pitch", label: t("Pitch"), hint: t("On prépare la présentation.") },
  { id: "done", label: t("Terminé"), hint: t("Présenté, rangé dans ton portfolio.") },
  { id: "archived", label: t("Archivé"), hint: t("Mis de côté, rien n'est perdu.") },
];
/** The working stages (Archived is apart, in the project's menu). */
export const WORK_STAGES = STAGES.filter((s) => s.id !== "archived");
/** 1.2's names, read as their new places (a copy from an older TekBoard may still send them). */
export const stageOf = (s: string): HubStage => (s === "prep" ? "concept" : s === "testing" ? "final" : STAGES.some((x) => x.id === s) ? (s as HubStage) : "idea");
export const stageLabel = (s: HubStage) => STAGES.find((x) => x.id === stageOf(s))?.label ?? s;
export const stageIndex = (s: HubStage) => STAGES.findIndex((x) => x.id === stageOf(s));

/** The optional texts of a project, in the order they are offered. */
export const TEXT_FIELDS: Array<{ key: string; label: string; hint: string; list?: boolean }> = [
  { key: "description", label: t("Description"), hint: t("Ce que fait le projet, en quelques phrases.") },
  { key: "problem", label: t("Problématique"), hint: t("Le problème que tu résous, pour qui.") },
  { key: "solution", label: t("Solution proposée"), hint: t("Comment ton projet y répond.") },
  { key: "objectives", label: t("Objectifs"), hint: t("Ce qui doit marcher à la fin.") },
  { key: "features", label: t("Fonctionnalités"), hint: t("Ce que l'utilisateur pourra faire."), list: true },
  { key: "technologies", label: t("Technologies"), hint: t("Langages, frameworks, services."), list: true },
  { key: "dependencies", label: t("Dépendances"), hint: t("Bibliothèques, API, matériel."), list: true },
  { key: "skills", label: t("Compétences développées"), hint: t("Ce que tu travailles vraiment sur ce projet."), list: true },
  { key: "personalGoals", label: t("Objectifs personnels"), hint: t("Ce que tu veux en retirer, pour toi.") },
  { key: "notes", label: t("Notes"), hint: t("Tout le reste.") },
];

/** The Project DNA: what drives it, for whom, what it holds to. Short statements. */
export const DNA_FIELDS: Array<{ key: string; label: string; hint: string }> = [
  { key: "ambition", label: t("Ambition"), hint: t("Ce que le projet veut changer, en une phrase.") },
  { key: "audience", label: t("Public"), hint: t("Pour qui, précisément.") },
  { key: "values", label: t("Valeurs"), hint: t("Ce à quoi tu tiens : simple, ouvert, accessible…") },
];

/** The detailed pitch, in the order it is told. Problem, solution, technologies and difficulties are the project's own fields. */
export const PITCH_SECTIONS: Array<{ key: string; label: string; hint: string; list?: boolean }> = [
  { key: "problem", label: t("Problème"), hint: t("Le problème que tu résous, pour qui.") },
  { key: "solution", label: t("Solution"), hint: t("Comment ton projet y répond.") },
  { key: "value", label: t("Valeur"), hint: t("Ce que ça change pour l'utilisateur, concrètement.") },
  { key: "demos", label: t("Démo"), hint: t("Ce que tu montres en direct, dans l'ordre.") },
  { key: "technologies", label: t("Technologies"), hint: t("Langages, frameworks, services."), list: true },
  { key: "difficulties", label: t("Difficultés"), hint: t("Et comment tu les as surmontées.") },
  { key: "results", label: t("Résultats"), hint: t("Ce qui marche aujourd'hui, ce que les tests ont montré.") },
  { key: "nextSteps", label: t("Perspectives"), hint: t("Ce que tu ferais avec plus de temps.") },
];

/** Spoken French runs at about 150 words a minute. */
export const WORDS_PER_SECOND = 2.5;
export interface PitchStats {
  words: number;
  seconds: number;
  /** Against 30 seconds: under 20 s, 20 to 35 s, over 35 s. */
  fit: "empty" | "short" | "ok" | "long";
}
export function pitchStats(text: string): PitchStats {
  const words = text.split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;
  const seconds = Math.round(words / WORDS_PER_SECOND);
  return { words, seconds, fit: words === 0 ? "empty" : seconds < 20 ? "short" : seconds <= 35 ? "ok" : "long" };
}

/** What the presentation is prepared with. */
export const PITCH_FIELDS: Array<{ key: string; label: string; hint: string }> = [
  { key: "pitch", label: t("Pitch court"), hint: t("Le projet en une ou deux phrases.") },
  { key: "keyPoints", label: t("Points à présenter"), hint: t("Les trois ou quatre idées que le jury doit retenir.") },
  { key: "demos", label: t("Démonstrations"), hint: t("Ce que tu montres en direct, dans l'ordre.") },
  { key: "difficulties", label: t("Difficultés rencontrées"), hint: t("Et comment tu les as surmontées.") },
  { key: "learned", label: t("Compétences acquises"), hint: t("Ce que tu sais faire maintenant.") },
  { key: "nextSteps", label: t("Prochaines améliorations"), hint: t("Ce que tu ferais avec plus de temps.") },
];

/** Before presenting: what to have ready. Some are seen in the data, the others are ticked. */
export const CHECKLIST: Array<{ id: string; label: string }> = [
  { id: "pitch", label: t("Pitch écrit et dit à voix haute") },
  { id: "demo", label: t("Démo répétée de bout en bout") },
  { id: "slides", label: t("Support de présentation prêt") },
  { id: "screens", label: t("Captures d'écran à jour") },
  { id: "repo", label: t("Dépôt propre, README à jour") },
  { id: "timing", label: t("Présentation chronométrée") },
  { id: "backup", label: t("Plan B si la démo ne marche pas") },
];

export const text = (p: HubProject, key: string): string => {
  const v = p.fields[key];
  return Array.isArray(v) ? v.join(", ") : (v ?? "");
};
export const list = (p: HubProject, key: string): string[] => {
  const v = p.fields[key];
  return Array.isArray(v) ? v : v ? v.split(",").map((x) => x.trim()).filter(Boolean) : [];
};

/** Checklist items done: ticked by the student, or plainly visible in the data. */
export function checklistDone(p: HubProject, items: HubItem[]): Set<string> {
  const done = new Set(list(p, "checklist"));
  if (text(p, "pitch")) done.add("pitch");
  const files = items.filter((i) => i.kind === "file");
  if (files.some((f) => /\.(pdf|pptx|odp|key)$/i.test(f.title))) done.add("slides");
  if (files.some((f) => /\.(png|jpe?g|webp|gif)$/i.test(f.title))) done.add("screens");
  return done;
}

/** The parts of a project's space. */
export type HubTab = "overview" | "work" | "boards" | "resources" | "journal" | "pitch" | "team";

export interface NextStep {
  id: string;
  text: string;
  /** Where it is done: a tab of the project. */
  tab: HubTab;
}

const DAY = 86_400_000;

/** At most three next steps, from what is recorded and what is missing. Never a guess about the work itself. */
export function nextSteps(p: HubProject, items: HubItem[], f: HubFacts, now = Date.now()): NextStep[] {
  const out: NextStep[] = [];
  const stage = stageIndex(p.stage);
  if (p.stage === "archived" || p.role === "viewer") return out;
  if (!text(p, "pitch")) out.push({ id: "pitch", text: t("Écris ton pitch en une phrase : tout le reste en découle."), tab: "pitch" });
  if (stage >= 1 && f.milestones === 0) out.push({ id: "milestones", text: t("Découpe le projet en quelques jalons."), tab: "work" });
  if (stage >= 2 && !p.repoPath && !p.repoUrl) out.push({ id: "repo", text: t("Relie le dépôt du code au projet."), tab: "resources" });
  if (f.milestones > f.milestonesDone && f.tasks === f.tasksDone) out.push({ id: "tasks", text: t("Décompose le prochain jalon en tâches."), tab: "work" });
  if (f.nextDue && f.minutesPlanned === 0) {
    const days = Math.round((Date.parse(`${f.nextDue}T23:59`) - now) / DAY);
    if (days >= 0 && days <= 7) out.push({ id: "plan", text: t("« {m} » arrive dans {n} j : réserve du temps dans ton planning.", { m: f.nextMilestone ?? "", n: days }), tab: "work" });
  }
  if (p.stage === "pitch" && checklistDone(p, items).size < CHECKLIST.length) out.push({ id: "checklist", text: t("Termine la checklist avant de présenter."), tab: "pitch" });
  if (p.stage === "done" && !text(p, "learned")) out.push({ id: "learned", text: t("Note ce que tu as appris : c'est ce qui reste dans ton portfolio."), tab: "pitch" });
  return out.slice(0, 3);
}

export interface CreditTotals {
  /** Sum of the low ends, of the high ends, and of the middles: the student's own estimates. */
  low: number;
  high: number;
  likely: number;
  /** Of finished projects only (high end of each). */
  finished: number;
  estimated: number;
  /** Active projects without an estimate. */
  unestimated: number;
}

/** The student's estimates added up. Archived projects do not count. */
export function creditTotals(projects: HubProject[]): CreditTotals {
  const out: CreditTotals = { low: 0, high: 0, likely: 0, finished: 0, estimated: 0, unestimated: 0 };
  for (const p of projects) {
    if (p.stage === "archived") continue;
    const lo = p.creditsMin ?? p.creditsMax;
    const hi = p.creditsMax ?? p.creditsMin;
    if (lo === null || hi === null) {
      out.unestimated += 1;
      continue;
    }
    out.estimated += 1;
    out.low += lo;
    out.high += hi;
    out.likely += (lo + hi) / 2;
    if (p.stage === "done") out.finished += hi;
  }
  return out;
}

const bullet = (s: string) => s.split("\n").map((l) => l.trim()).filter(Boolean).map((l) => (l.startsWith("-") ? l : `- ${l}`)).join("\n");

/** The project summary, as Markdown, from what is recorded only. Empty sections are left out. */
export function summaryMarkdown(p: HubProject, items: HubItem[], f: HubFacts): string {
  const parts: string[] = [`# ${p.name}`, ""];
  const pitch = text(p, "pitch");
  if (pitch) parts.push(`> ${pitch}`, "");
  parts.push(`**${t("Étape")}** : ${stageLabel(p.stage)}`);
  if (p.creditsMin !== null || p.creditsMax !== null) parts.push(`**${t("Crédits estimés (estimation personnelle)")}** : ${p.creditsMin ?? p.creditsMax}${p.creditsMax !== null && p.creditsMax !== p.creditsMin ? `–${p.creditsMax}` : ""}`);
  if (p.repoUrl) parts.push(`**${t("Dépôt")}** : ${p.repoUrl}`);
  parts.push("");
  const pitch30 = text(p, "pitch30");
  if (pitch30) parts.push(`## ${t("Pitch de 30 secondes")}`, "", pitch30, "");
  for (const fld of DNA_FIELDS) {
    const v = text(p, fld.key);
    if (v) parts.push(`## ${fld.label}`, "", v, "");
  }
  const seen = new Set<string>();
  const order = [...TEXT_FIELDS.filter((x) => x.key !== "notes" && x.key !== "personalGoals"), ...PITCH_SECTIONS, ...PITCH_FIELDS.filter((x) => x.key !== "pitch")];
  for (const fld of order) {
    if (seen.has(fld.key)) continue;
    seen.add(fld.key);
    const v = text(p, fld.key);
    if (!v) continue;
    const isList = [...TEXT_FIELDS, ...PITCH_SECTIONS].find((x) => x.key === fld.key)?.list;
    parts.push(`## ${fld.label}`, "", isList ? list(p, fld.key).map((x) => `- ${x}`).join("\n") : fld.key === "keyPoints" || fld.key === "demos" ? bullet(v) : v, "");
  }
  const milestones = items.filter((i) => i.kind === "milestone");
  if (milestones.length) {
    parts.push(`## ${t("Jalons")}`, "", ...milestones.map((m) => `- [${m.done ? "x" : " "}] ${m.title}${m.dueDay ? ` (${m.dueDay})` : ""}${m.assignee ? ` — ${m.assignee}` : ""}`), "");
  }
  const decisions = items.filter((i) => i.kind === "decision");
  if (decisions.length) parts.push(`## ${t("Décisions techniques")}`, "", ...decisions.map((d) => `- **${d.title}**${d.body ? ` : ${d.body.replace(/\n+/g, " ")}` : ""}`), "");
  const links = items.filter((i) => i.kind === "link" && i.url);
  if (links.length) parts.push(`## ${t("Liens")}`, "", ...links.map((l) => `- [${l.title}](${l.url})`), "");
  const members = items.filter((i) => i.kind === "member");
  if (members.length) parts.push(`## ${t("Équipe")}`, "", ...members.map((m) => `- ${m.title}`), "");
  parts.push(`## ${t("En chiffres")}`, "", `- ${t("Jalons atteints")} : ${f.milestonesDone}/${f.milestones}`, `- ${t("Tâches faites")} : ${f.tasksDone}/${f.tasks}`, `- ${t("Temps travaillé")} : ${fmtDur(f.minutesWorked)}`, "");
  parts.push(`_${t("Synthèse générée par TekBoard à partir des informations enregistrées. Les crédits indiqués sont une estimation personnelle, pas une validation officielle.")}_`, "");
  return parts.join("\n");
}

// ───────────────────────────── progressive creation ─────────────────────────────

/** One "à préciser" card: a text asked in place, or a part of the project to open. */
export interface Intake {
  id: string;
  label: string;
  question: string;
  /** A text field filled in the card, or the tab where it is done. */
  field?: { key: string; list?: boolean };
  tab?: HubTab;
}

/** What a project can be given, one card at a time, in the order it usually comes. All optional. */
export const INTAKE: Intake[] = [
  { id: "problem", label: t("Problème"), question: t("Quel problème ce projet résout-il, et pour qui ?"), field: { key: "problem" } },
  { id: "solution", label: t("Solution"), question: t("Comment y réponds-tu, en deux phrases ?"), field: { key: "solution" } },
  { id: "audience", label: t("Public"), question: t("Qui va s'en servir, précisément ?"), field: { key: "audience" } },
  { id: "pitch", label: t("Pitch"), question: t("Le projet en une phrase, pour quelqu'un qui ne le connaît pas."), field: { key: "pitch" } },
  { id: "objectives", label: t("Objectifs"), question: t("Qu'est-ce qui doit marcher à la fin ?"), field: { key: "objectives" } },
  { id: "technologies", label: t("Technologies"), question: t("Avec quoi vas-tu le construire ? (séparées par des virgules)"), field: { key: "technologies", list: true } },
  { id: "features", label: t("Fonctionnalités"), question: t("Les trois ou quatre choses que l'utilisateur pourra faire."), field: { key: "features", list: true } },
  { id: "skills", label: t("Compétences"), question: t("Ce que tu veux travailler sur ce projet."), field: { key: "skills", list: true } },
  { id: "time", label: t("Temps"), question: t("Combien d'heures penses-tu y passer ?"), tab: "overview" },
  { id: "members", label: t("Membres"), question: t("Tu le fais seul ou à plusieurs ?"), tab: "team" },
  { id: "deadlines", label: t("Échéances"), question: t("Quelles sont les dates qui comptent ? Ajoute-les comme jalons."), tab: "work" },
  { id: "credits", label: t("Crédits"), question: t("Combien de crédits espères-tu (ta propre estimation) ?"), tab: "overview" },
  { id: "repo", label: t("Dépôt"), question: t("Le code a-t-il un dépôt ?"), tab: "resources" },
  { id: "resources", label: t("Ressources"), question: t("Des liens, maquettes ou documents à garder sous la main ?"), tab: "resources" },
  { id: "dependencies", label: t("Dépendances"), question: t("De quoi dépend le projet : bibliothèques, API, matériel ?"), field: { key: "dependencies", list: true } },
];

/** Whether the project already holds what an intake card asks for. */
export function intakeKnown(c: Intake, p: HubProject, items: HubItem[]): boolean {
  if (c.field) return text(p, c.field.key).trim() !== "";
  switch (c.id) {
    case "time":
      return p.estimateMin !== null;
    case "members":
      return items.some((i) => i.kind === "member");
    case "deadlines":
      return items.some((i) => i.kind === "milestone" && i.dueDay);
    case "credits":
      return p.creditsMin !== null || p.creditsMax !== null;
    case "repo":
      return !!(p.repoPath || p.repoUrl);
    case "resources":
      return items.some((i) => i.kind === "link" || i.kind === "file");
    default:
      return false;
  }
}

/** The next card to show, skipping what is known and what the student put aside. */
export function nextIntake(p: HubProject, items: HubItem[], skipped: ReadonlySet<string>): { card: Intake; left: number } | null {
  const open = INTAKE.filter((c) => !intakeKnown(c, p, items));
  const card = open.find((c) => !skipped.has(c.id));
  return card ? { card, left: open.length } : null;
}

// ───────────────────────────── timeline ─────────────────────────────

export interface TimelineEntry {
  /** Unix seconds; for a milestone still ahead, noon of its date. */
  at: number;
  kind: "created" | "stage" | "milestone" | "due" | "decision" | "file";
  title: string;
  /** Still to come (a milestone not reached yet). */
  ahead: boolean;
  /** For a stage: the stage id. */
  stage?: HubStage;
}

const noon = (day: string) => Math.floor(Date.parse(`${day}T12:00`) / 1000);

/** The project's story, from what was recorded: creation, changes of maturity, milestones reached (and those ahead), decisions, kept files. */
export function timeline(p: HubProject, items: HubItem[], now = Date.now()): TimelineEntry[] {
  const out: TimelineEntry[] = [{ at: p.createdAt, kind: "created", title: t("Projet créé"), ahead: false }];
  for (const i of items) {
    if (i.kind === "stage") out.push({ at: i.createdAt, kind: "stage", title: stageLabel(i.title as HubStage), ahead: false, stage: stageOf(i.title) });
    else if (i.kind === "decision") out.push({ at: i.createdAt, kind: "decision", title: i.title, ahead: false });
    else if (i.kind === "file") out.push({ at: i.createdAt, kind: "file", title: i.title, ahead: false });
    else if (i.kind === "milestone" && i.done) out.push({ at: i.doneAt ?? (i.dueDay ? noon(i.dueDay) : i.createdAt), kind: "milestone", title: i.title, ahead: false });
    else if (i.kind === "milestone" && i.dueDay && noon(i.dueDay) * 1000 >= now - 86_400_000) out.push({ at: noon(i.dueDay), kind: "due", title: i.title, ahead: true });
  }
  return out.sort((a, b) => a.at - b.at || Number(a.ahead) - Number(b.ahead));
}

// ───────────────────────────── Epitech Innovation intranet ─────────────────────────────

/** The intranet's own address. TekBoard only opens it; nothing is read from it nor sent to it. */
export const INNOVATION_HOST = "https://innovation.epitech.eu/";
export const innovationLinkProblem = (url: string): string | null => {
  const u = url.trim();
  if (!u) return null;
  if (!u.startsWith(INNOVATION_HOST) || /[\s"<>\\]/.test(u) || u.includes("..")) return t("Colle l'adresse d'une page de innovation.epitech.eu (https://innovation.epitech.eu/project/…)");
  return null;
};

export interface InnovationCheck {
  id: string;
  label: string;
  hint: string;
  /** Seen in the project's data, or `null` when only the student can tell (then ticked by hand). */
  seen: boolean | null;
}

/**
 * What creating a project on the Innovation intranet asks for, as the intranet presents it
 * (November 2026): a name in Latin letters, a short description, members with a group leader,
 * a logo and a banner, the GitHub repository, then the documents of each phase. It may change:
 * the intranet stays the reference.
 */
export function innovationChecklist(p: HubProject, items: HubItem[]): InnovationCheck[] {
  const description = (text(p, "description") || text(p, "pitch")).trim();
  const images = items.filter((i) => i.kind === "file" && /\.(png|jpe?g|webp|svg)$/i.test(i.title)).length;
  return [
    { id: "name", label: t("Nom en caractères latins"), hint: t("L'intranet refuse les autres alphabets."), seen: /^[\p{Script=Latin}\p{N}\p{P}\p{Zs}\p{S}]+$/u.test(p.name.trim()) },
    { id: "description", label: t("Description de 20 à 1000 caractères"), hint: t("{n} caractères dans ta description (ou ton pitch).", { n: description.length }), seen: description.length >= 20 && description.length <= 1000 },
    { id: "members", label: t("Membres et chef de groupe"), hint: t("La taille du groupe est fixée par la phase ; un projet incomplet peut être arrêté à la fin de l'idéation."), seen: items.some((i) => i.kind === "member") ? true : null },
    { id: "visuals", label: t("Logo et bannière"), hint: t("Deux images ajoutées comme fichiers du projet."), seen: images >= 2 },
    { id: "repo", label: t("Dépôt GitHub"), hint: t("L'intranet affiche un lien vers le dépôt."), seen: /^https:\/\/github\.com\//.test(p.repoUrl ?? "") },
    { id: "type", label: t("Type de projet envisagé"), hint: t("Demandé pour certains projets (EIP) : à choisir sur l'intranet."), seen: null },
    { id: "documents", label: t("Documents de la phase"), hint: t("Chaque phase peut demander ses documents : regarde ton tableau de bord Innovation."), seen: null },
  ];
}

/** Done for the Innovation checklist: seen in the data, or ticked by the student. */
export function innovationDone(p: HubProject, items: HubItem[]): Set<string> {
  const ticked = new Set(list(p, "innovationChecklist"));
  for (const c of innovationChecklist(p, items)) if (c.seen) ticked.add(c.id);
  return ticked;
}

// ───────────────────────────── Artix ─────────────────────────────

/** Artix's critique of the pitch, on the recorded data only. */
export function critiquePrompt(p: HubProject, items: HubItem[]): string {
  const known = [["Pitch", text(p, "pitch")], [t("Pitch de 30 secondes"), text(p, "pitch30")], ...DNA_FIELDS.map((f) => [f.label, text(p, f.key)]), ...PITCH_SECTIONS.map((f) => [f.label, text(p, f.key)])].filter(([, v]) => v);
  const stats = pitchStats(text(p, "pitch30"));
  const milestones = items.filter((i) => i.kind === "milestone").map((m) => `${m.done ? "✓" : "·"} ${m.title}`);
  return [
    t("Fais une critique franche et utile de la présentation de mon projet HUB « {n} », comme un jury bienveillant. Appuie-toi uniquement sur ce qui suit : n'invente ni réalisation, ni chiffre. Dis ce qui est clair, ce qui manque, ce qui est trop long, et propose trois améliorations concrètes.", { n: p.name }),
    "",
    ...known.map(([k, v]) => `${k} : ${v}`),
    stats.words ? t("Pitch de 30 s : {w} mots, environ {s} s à l'oral.", { w: stats.words, s: stats.seconds }) : "",
    milestones.length ? `${t("Jalons")} : ${milestones.join(" ; ")}` : "",
  ]
    .filter((l) => l !== "")
    .join("\n");
}
