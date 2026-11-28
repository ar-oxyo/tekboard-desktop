// Development only: HUB projects, their items and tasks, kept in memory while the page is
// open, so the project space, the portfolio and Pitch Studio can be tried (`?page=hub`,
// `?empty=1` for the first run). One project well under way with its story, one idea, one
// shared with the student, one finished (the portfolio). "Structurer avec Artix" answers at
// once (job 79); exports and the Innovation link answer as if done.
import type { PlanTask, TaskDep } from "../lib/api";

const now = Math.floor(Date.now() / 1000);
const H = 3600;
const D = 24 * H;
const day = (offset: number) => {
  const d = new Date(Date.now() + offset * D * 1000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

type Rec = Record<string, unknown>;
const base = { repoPath: null, repoUrl: null, creditsMin: null, creditsMax: null, estimateMin: null, owner: null, ownerNick: null, role: "owner", remoteId: null, createdAt: now - 20 * D, updatedAt: now - 3600 };

const projects: Rec[] = [
  {
    ...base,
    id: 1,
    name: "Covoit'Tek",
    stage: "dev",
    createdAt: now - 34 * D,
    fields: {
      cover: "rings:aqua-pink",
      pitch: "Le covoiturage entre étudiants du campus, sans compte à créer.",
      pitch30:
        "Chaque matin, des dizaines d'étudiants arrivent seuls en voiture sur le campus, souvent depuis la même ville. Covoit'Tek lit ton emploi du temps et te propose les trajets du jour avec ceux qui partent et rentrent aux mêmes heures. Pas de compte à créer, pas d'argent : juste ton planning et un message. On l'a testé avec trois promos, et on cherche maintenant à l'ouvrir à tout le campus.",
      ambition: "Que plus personne ne fasse le trajet seul quand quelqu'un part à la même heure.",
      audience: "Les étudiants qui habitent à plus de 20 km du campus, surtout en première année.",
      values: "Simple, sans compte, rien de vendu.",
      problem: "Les étudiants qui habitent loin arrivent seuls en voiture, souvent à vide.",
      solution: "Une appli qui propose les trajets du jour à partir de l'emploi du temps.",
      value: "Moins de trajets à vide, des frais partagés, des rencontres entre promos.",
      technologies: ["Rust", "React", "SQLite"],
      features: ["Trajets du jour", "Retours du soir", "Messages entre passagers"],
      skills: ["API REST", "Tests d'intégration"],
      results: "Trente trajets partagés en deux semaines de test.",
      innovationUrl: "https://innovation.epitech.eu/project/4242",
    },
    repoPath: "/home/student/delivery/G-SYN-100/SYN/mytop",
    repoUrl: "https://github.com/camille/covoit-tek",
    creditsMin: 2,
    creditsMax: 4,
    estimateMin: 60 * 60,
  },
  { ...base, id: 2, name: "Bot d'entraide C", stage: "idea", fields: {}, creditsMax: 2, createdAt: now - 2 * D },
  { ...base, id: 3, name: "Robot suiveur de ligne", stage: "final", fields: { pitch: "Un robot Arduino qui suit une ligne et évite les obstacles.", cover: "blocks:teal-sun" }, owner: "a".repeat(64), ownerNick: "Lou", role: "editor", remoteId: 4, creditsMin: 3, creditsMax: 3 },
  { ...base, id: 4, name: "Lampe Pomodoro", stage: "done", fields: { pitch: "Une lampe qui change de couleur au rythme de tes sessions de travail.", cover: "waves:teal-pink", learned: "Souder, lire une datasheet, écrire un firmware sans bloquer." }, createdAt: now - 120 * D, updatedAt: now - 40 * D, creditsMin: 2, creditsMax: 2 },
];

const item = (id: number, projectId: number, kind: string, title: string, extra: Rec = {}) => ({ id, projectId, kind, title, body: "", url: null, path: null, dueDay: null, done: false, assignee: null, role: null, author: null, createdAt: now - id * 7200, doneAt: null, ...extra });
const items: Rec[] = [
  item(1, 1, "milestone", "Maquette validée", { done: true, dueDay: day(-10), doneAt: now - 11 * D, createdAt: now - 30 * D }),
  item(2, 1, "milestone", "API des trajets", { done: true, dueDay: day(-2), doneAt: now - 3 * D, createdAt: now - 30 * D }),
  item(3, 1, "milestone", "Prototype testé", { dueDay: day(6), assignee: "Lou", createdAt: now - 30 * D }),
  item(4, 1, "milestone", "Démo au jury", { dueDay: day(20), createdAt: now - 30 * D }),
  item(5, 1, "link", "Maquettes Figma", { url: "https://figma.com/file/covoit" }),
  item(6, 1, "link", "Documentation de l'API", { url: "https://github.com/camille/covoit-tek/wiki" }),
  item(7, 1, "file", "soutenance-v1.pdf", { path: "soutenance-v1.pdf", createdAt: now - 4 * D }),
  item(8, 1, "decision", "SQLite plutôt que PostgreSQL", { body: "Une seule machine, pas de serveur à maintenir pendant le HUB.", createdAt: now - 18 * D }),
  item(9, 1, "log", "Calcul des trajets à partir de l'emploi du temps", { body: "Reste : les trajets retour du soir.", createdAt: now - 2 * D }),
  item(10, 1, "log", "Premiers tests avec trois étudiants", { author: "Lou", createdAt: now - 1 * D }),
  item(11, 1, "member", "Lou", { role: "editor" }),
  item(12, 1, "stage", "concept", { createdAt: now - 31 * D }),
  item(13, 1, "stage", "prototype", { createdAt: now - 20 * D }),
  item(14, 1, "stage", "dev", { createdAt: now - 9 * D }),
  item(15, 4, "stage", "done", { createdAt: now - 40 * D }),
];
let next = 100;

function factsOf(id: number) {
  const mine = items.filter((i) => i.projectId === id);
  const ms = mine.filter((i) => i.kind === "milestone");
  const nextM = ms.filter((m) => !m.done && m.dueDay).sort((a, b) => String(a.dueDay).localeCompare(String(b.dueDay)))[0];
  const tasks = hubTasks.filter((x) => x.project === `hub:${id}` && x.parentId === null);
  return {
    milestones: ms.length,
    milestonesDone: ms.filter((m) => m.done).length,
    tasks: tasks.length,
    tasksDone: tasks.filter((x) => x.doneAt !== null).length,
    minutesWorked: id === 1 ? 14 * 60 + 30 : id === 4 ? 32 * 60 : id === 3 ? 6 * 60 : 0,
    minutesPlanned: id === 1 ? 5 * 60 : 0,
    nextMilestone: (nextM?.title as string) ?? null,
    nextDue: (nextM?.dueDay as string) ?? null,
    resources: mine.filter((i) => i.kind === "link" || i.kind === "file").length,
    journal: mine.filter((i) => i.kind === "log" || i.kind === "decision").length,
    members: mine.filter((i) => i.kind === "member").length + (id === 3 ? 2 : 0),
  };
}

const task = (id: number, title: string, extra: Partial<PlanTask> = {}): PlanTask => ({ id, title, notes: "", project: "hub:1", parentId: null, kind: "task", priority: 0, estimateMin: null, dueDay: null, doneAt: null, createdAt: now - 10 * D, ...extra });
/** The project's planning tasks, merged into the planning fixture. */
export const hubTasks: PlanTask[] = [
  task(41, "Écran des trajets du jour", { priority: 3, estimateMin: 180, doneAt: now - 4 * D }),
  task(42, "Trajets retour du soir", { priority: 3, estimateMin: 240 }),
  task(43, "Messages entre passagers", { priority: 2, estimateMin: 300 }),
  task(44, "Notifications la veille", { priority: 1, estimateMin: 120 }),
  task(45, "Regrouper les départs après 20 h", { parentId: 42, doneAt: now - D }),
  task(46, "Tester avec la promo de 1re année", { parentId: 42 }),
];
export const hubDeps: TaskDep[] = [
  { taskId: 43, dependsOn: 42 },
  { taskId: 44, dependsOn: 43 },
];

/** Artix's answer to `hub_structure`. */
export const hubStructureJob = {
  id: 79,
  kind: "hub-structure",
  repo: "hub:2",
  title: "Artix structure le projet",
  status: "success",
  steps: [{ id: "read", label: "Artix lit ce que tu as écrit", status: "success", detail: "Propositions prêtes" }],
  log: "",
  startedAt: now - 15,
  durationMs: 7000,
  summary: {
    structure: {
      fields: [
        { key: "problem", value: "Les étudiants bloqués sur un exercice de C attendent souvent le lendemain pour poser leur question.", why: "Ton idée parle d'entraide en C." },
        { key: "audience", value: "Les étudiants de la Piscine et de première année.", why: "Le nom du projet vise le C, appris en premier." },
      ],
    },
  },
  runId: null,
  events: [],
  logTotal: 0,
};

const projectOf = (id: unknown) => projects.find((x) => x.id === Number(id));

export const hubProjectFixtures: Record<string, (a: Rec, p: URLSearchParams) => unknown> = {
  hub_list: (_a, p) => (p.has("empty") ? [] : projects.map((project) => ({ project, facts: factsOf(project.id as number) }))),
  hub_get: (a) => {
    const project = projectOf(a.id) ?? projects[0];
    return { project, items: items.filter((i) => i.projectId === project.id), facts: factsOf(project.id as number) };
  },
  hub_save: (a) => {
    const input = a.project as Rec;
    if (!input.id) {
      const created = { ...base, id: ++next, name: input.name, stage: "idea", fields: {}, createdAt: now, updatedAt: now };
      projects.push(created);
      return created;
    }
    const old = projectOf(input.id)!;
    const fields = Object.fromEntries(Object.entries((input.fields as Rec) ?? {}).filter(([, v]) => v !== "" && !(Array.isArray(v) && v.length === 0)));
    if (input.stage && input.stage !== old.stage) items.push(item(++next, old.id as number, "stage", input.stage as string, { createdAt: Math.floor(Date.now() / 1000) }));
    Object.assign(old, input, { fields, updatedAt: Math.floor(Date.now() / 1000) });
    return old;
  },
  hub_item_save: (a) => {
    const it = a.item as Rec;
    const at = Math.floor(Date.now() / 1000);
    if (!it.id) {
      const created = item(++next, it.projectId as number, it.kind as string, it.title as string, { ...it, id: next, createdAt: at, doneAt: it.done ? at : null });
      items.push(created);
      return created;
    }
    const old = items.find((x) => x.id === it.id)!;
    const doneAt = !old.done && it.done ? at : it.done ? old.doneAt : null;
    Object.assign(old, it, { doneAt });
    return old;
  },
  hub_item_delete: (a) => {
    const i = items.findIndex((x) => x.id === a.id);
    return i >= 0 ? items.splice(i, 1)[0] : null;
  },
  hub_structure: () => 79,
  hub_export: (a) => a.path,
  hub_export_pdf: (a) => a.path,
  hub_open_innovation: () => null,
  hub_open_link: () => null,
  plan_task_dep_add: (a) => {
    if (!hubDeps.some((d) => d.taskId === a.task && d.dependsOn === a.on)) hubDeps.push({ taskId: a.task as number, dependsOn: a.on as number });
    return [...hubDeps];
  },
  plan_task_dep_remove: (a) => {
    const i = hubDeps.findIndex((d) => d.taskId === a.task && d.dependsOn === a.on);
    if (i >= 0) hubDeps.splice(i, 1);
    return [...hubDeps];
  },
};
