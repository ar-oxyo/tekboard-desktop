// Development only: HUB ideas, groups, links and places, kept in memory while the page is
// open so the Ideas page and the constellation can be tried (`?page=ideas`, `?page=constellation`,
// `?empty=1` for the first-run screens). Artix's suggestions answer at once (job 78).
const now = Math.floor(Date.now() / 1000);
const H = 3600;
const D = 24 * H;

type Rec = Record<string, unknown>;
const idea = (id: number, title: string, extra: Rec = {}) => ({ id, kind: "idea", title, body: "", category: "idea", maturity: "raw", x: null, y: null, groupId: null, projectId: null, source: null, createdAt: now - id * 5 * H, updatedAt: now - id * 3 * H, ...extra });

const state = {
  ideas: [
    idea(1, "Covoiturage entre étudiants du campus", { category: "problem", maturity: "solid", groupId: 1, projectId: 1, body: "Les étudiants qui habitent loin arrivent seuls en voiture.\n\nUne appli propose les trajets du jour à partir de l'emploi du temps." }),
    idea(2, "Trajets retour du soir", { category: "improvement", maturity: "explored", groupId: 1, body: "Après 20 h il n'y a plus de bus : regrouper les départs." }),
    idea(3, "Tableau des salles libres", { category: "idea", maturity: "explored", groupId: 2, body: "Lire le planning des salles et montrer celles qui sont libres maintenant." }),
    idea(4, "Rust", { kind: "technology", category: "technology", groupId: 2 }),
    idea(5, "Pourquoi personne ne relit les sujets en entier ?", { category: "reflection" }),
    idea(6, "« Un bon outil se fait oublier »", { category: "phrase" }),
    idea(7, "Bot Discord qui rappelle les rendus", { category: "idea", body: "Un message la veille, avec le barème." }),
    idea(8, "Vu sur un stand : une carte des clubs", { category: "inspiration" }),
    idea(9, "Réussir le HUB du semestre", { kind: "objective", category: "concept", maturity: "explored" }),
    idea(10, "Notifications sans application à installer", { category: "concept" }),
  ] as Rec[],
  groups: [
    { id: 1, name: "Campus mobile", color: "aqua" },
    { id: 2, name: "Salles et planning", color: "sun" },
  ] as Rec[],
  links: [
    { id: 1, a: { kind: "idea", id: "1" }, b: { kind: "project", id: "1" }, origin: "user", reason: "Devenue ce projet", createdAt: now - 5 * D },
    { id: 2, a: { kind: "idea", id: "1" }, b: { kind: "idea", id: "2" }, origin: "user", reason: "Même public", createdAt: now - 4 * D },
    { id: 3, a: { kind: "idea", id: "3" }, b: { kind: "idea", id: "4" }, origin: "user", reason: "", createdAt: now - 3 * D },
    { id: 4, a: { kind: "idea", id: "7" }, b: { kind: "idea", id: "10" }, origin: "suggested", reason: "Les rappels passent par une notification", createdAt: now - 2 * D },
    { id: 5, a: { kind: "idea", id: "3" }, b: { kind: "note", id: "11" }, origin: "user", reason: "", createdAt: now - D },
    { id: 6, a: { kind: "idea", id: "9" }, b: { kind: "project", id: "3" }, origin: "user", reason: "", createdAt: now - D },
    { id: 7, a: { kind: "idea", id: "4" }, b: { kind: "skill", id: "s:B-CPE-110:0" }, origin: "user", reason: "", createdAt: now - D },
  ] as Array<Rec & { a: Rec; b: Rec }>,
  places: [] as Rec[],
  next: 100,
};

const projects = [
  { id: 1, name: "Covoit'Tek", stage: "dev", pitch: "Le covoiturage entre étudiants du campus, sans compte à créer.", cover: "rings:aqua-pink" },
  { id: 2, name: "Bot d'entraide C", stage: "idea", pitch: null, cover: null },
  { id: 3, name: "Robot suiveur de ligne", stage: "testing", pitch: "Un robot Arduino qui suit une ligne et évite les obstacles.", cover: "blocks:teal-sun" },
];
const notes = [{ id: 11, title: "Cache LRU pour mytop", ctype: "idea" }];

const key = (n: Rec) => `${n.kind}:${n.id}`;
const ideaOf = (id: unknown) => state.ideas.find((i) => i.id === Number(id));

export const hubIdeasFixtures: Record<string, (a: Rec, p: URLSearchParams) => unknown> = {
  hub_graph: (_a, p) =>
    p.has("empty") ? { ideas: [], groups: [], links: [], places: [], projects: [], notes: [] } : { ideas: state.ideas, groups: state.groups, links: state.links, places: state.places, projects, notes },
  hub_idea_save: (a) => {
    const i = a.idea as Rec;
    if (!String(i.title ?? "").trim()) throw { code: "invalid_idea", message: "Écris ton idée" };
    const old = i.id ? ideaOf(i.id) : undefined;
    if (old) return Object.assign(old, { ...i, x: old.x, y: old.y, updatedAt: Math.floor(Date.now() / 1000) });
    const fresh = idea(state.next++, String(i.title), { ...i, id: undefined, createdAt: Math.floor(Date.now() / 1000), updatedAt: Math.floor(Date.now() / 1000) });
    fresh.id = state.next - 1;
    state.ideas.unshift(fresh);
    return fresh;
  },
  hub_idea_delete: (a) => {
    const i = ideaOf(a.id);
    const k = `idea:${a.id}`;
    const links = state.links.filter((l) => key(l.a) === k || key(l.b) === k);
    state.ideas = state.ideas.filter((x) => x !== i);
    state.links = state.links.filter((l) => !links.includes(l));
    return { idea: i, links };
  },
  hub_idea_restore: (a) => {
    const r = a.removed as { idea: Rec; links: Array<Rec & { a: Rec; b: Rec }> };
    state.ideas.unshift(r.idea);
    state.links.push(...r.links);
    return r.idea;
  },
  hub_idea_from_capture: (a) => {
    const i = idea(state.next++, "Cache LRU pour mytop", { category: a.category, source: `capture:${a.capture}`, createdAt: Math.floor(Date.now() / 1000) });
    state.ideas.unshift(i);
    return i;
  },
  hub_idea_promote: (a) => {
    const i = ideaOf(a.id);
    if (i) i.projectId = 2;
    return { id: 2, name: String(a.name ?? i?.title ?? "Projet") };
  },
  hub_ideas_merge: (a) => {
    for (const id of a.ids as number[]) {
      const i = ideaOf(id);
      if (i) i.projectId = 2;
    }
    return { id: 2, name: String(a.name) };
  },
  hub_ideas_group: (a) => {
    for (const id of a.ids as number[]) {
      const i = ideaOf(id);
      if (i) i.groupId = a.group;
    }
    return null;
  },
  hub_group_save: (a) => {
    const g = { ...(a.group as Rec), id: state.next++ };
    state.groups.push(g);
    return g;
  },
  hub_group_delete: (a) => {
    state.groups = state.groups.filter((g) => g.id !== a.id);
    for (const i of state.ideas) if (i.groupId === a.id) i.groupId = null;
    return null;
  },
  hub_link: (a) => {
    const l = { id: state.next++, a: a.a as Rec, b: a.b as Rec, origin: a.origin ?? "user", reason: a.reason ?? "", createdAt: Math.floor(Date.now() / 1000) };
    state.links.push(l);
    return l;
  },
  hub_unlink: (a) => {
    const l = state.links.find((x) => x.id === a.id);
    state.links = state.links.filter((x) => x !== l);
    return l;
  },
  hub_place: (a) => {
    const places = a.places as Rec[];
    for (const p of places) {
      if (p.kind === "idea") {
        const i = ideaOf(p.id);
        if (i) Object.assign(i, { x: p.x, y: p.y });
      } else {
        state.places = [...state.places.filter((q) => key(q) !== key(p)), p];
      }
    }
    return places.length;
  },
  hub_links_suggest: () => 78,
};

/** Artix's answer to `hub_links_suggest`. */
export const hubLinksJob = {
  id: 78,
  kind: "hub-links",
  repo: null,
  title: "Artix cherche des liens entre tes idées",
  status: "success",
  steps: [{ id: "read", label: "Artix lit tes idées", status: "success", detail: "Suggestions prêtes" }],
  log: "",
  startedAt: now - 20,
  durationMs: 9000,
  summary: {
    suggestion: {
      links: [
        { a: { kind: "idea", id: "3" }, b: { kind: "idea", id: "5" }, reason: "Les deux partent du même constat : l'information est là, personne ne la lit." },
        { a: { kind: "idea", id: "2" }, b: { kind: "idea", id: "10" }, reason: "Prévenir des départs du soir sans installer d'application." },
        { a: { kind: "idea", id: "7" }, b: { kind: "project", id: "2" }, reason: "Le bot d'entraide pourrait aussi rappeler les rendus." },
      ],
    },
  },
  runId: null,
  events: [],
  logTotal: 0,
};
