// Demonstration copies for `vite` dev and the captures (`?demo=1&tab=…&view=week&mode=dark
// &screen=welcome|pair|offline|sheet&empty=1`). Never part of the built page (main.tsx
// imports it behind `import.meta.env.DEV`). Made-up content, like the desktop's src/dev.
import type { Demo, Tab } from "../app";
import { addDays, isoDay, type AgendaItem, type Copies } from "../data";

export function demo(p: URLSearchParams): Demo {
  const [hh, mm] = (p.get("time") ?? "10:20").split(":").map(Number);
  const now = new Date(2026, 10, 30, hh, mm);
  const today = isoDay(now);
  const at = (day: string, h: number, m = 0) => {
    const [y, mo, d] = day.split("-").map(Number);
    return new Date(y, mo - 1, d, h, m).toISOString();
  };
  const gen = Math.floor(now.getTime() / 1000) - 3 * 3600;
  const empty = p.has("empty");
  const item = (o: Partial<AgendaItem>): AgendaItem => ({
    kind: "activity",
    title: "",
    day: today,
    start: null,
    end: null,
    until: null,
    module: null,
    room: null,
    mine: true,
    mandatory: false,
    exam: false,
    cancelled: false,
    done: false,
    ...o,
  });
  const copies: Copies = empty
    ? {}
    : {
        agenda: {
          schema: 1,
          generatedAt: gen,
          items: [
            item({ title: "Kick-off Corewar", module: "B-CPE-200", room: "Amphi 2", start: at(today, 9), end: at(today, 10, 30), mandatory: true }),
            item({ title: "Follow-up Minishell", module: "B-PSU-200", room: "Salle 14", start: at(today, 10), end: at(today, 11) }),
            item({ title: "Point mentor", room: "Salle 3", start: at(today, 10, 15), end: at(today, 10, 45), mine: true }),
            item({ kind: "plan", title: "Travail sur le parser", start: at(today, 14), end: at(today, 16, 30) }),
            item({ title: "Revue de code en binôme", module: "B-CPE-200", room: "Open space", start: at(today, 17), end: at(today, 18) }),
            item({ kind: "deadline", title: "Rendu Minishell 1", module: "B-PSU-200", day: addDays(today, 1), start: at(addDays(today, 1), 23, 42) }),
            item({ title: "Amphi Sécurité", module: "B-SEC-100", room: "Amphi 3", day: addDays(today, 1), start: at(addDays(today, 1), 9, 30), end: at(addDays(today, 1), 11), mandatory: true }),
            item({ title: "TP Minishell", module: "B-PSU-200", room: "Salle 14", day: addDays(today, 1), start: at(addDays(today, 1), 14), end: at(addDays(today, 1), 16) }),
            item({ title: "Kick-off Wolf3D", module: "B-MUL-200", room: "Amphi 1", day: addDays(today, 2), start: at(addDays(today, 2), 9, 30), end: at(addDays(today, 2), 11) }),
            item({ title: "Examen de C", module: "B-CPE-210", room: "Salle machines", day: addDays(today, 3), start: at(addDays(today, 3), 13), end: at(addDays(today, 3), 17), exam: true }),
            item({ kind: "plan", title: "Réviser les pointeurs", day: addDays(today, 2), start: at(addDays(today, 2), 18), end: at(addDays(today, 2), 19, 30) }),
            item({ title: "Bootstrap Corewar", module: "B-CPE-200", room: "Salle 12", day: addDays(today, 4), start: at(addDays(today, 4), 10), end: at(addDays(today, 4), 12), cancelled: true }),
            item({ kind: "event", title: "Hackathon de l'école", day: addDays(today, 5), until: addDays(today, 6) }),
          ],
        },
        projects: {
          schema: 1,
          generatedAt: gen,
          school: [
            { id: "p1", title: "Minishell 1", module: "B-PSU-200", day: addDays(today, 1), at: null, state: "upcoming", starts: null },
            { id: "p2", title: "Corewar", module: "B-CPE-200", day: addDays(today, 12), at: null, state: "upcoming", starts: null },
            { id: "p3", title: "My Radar", module: "B-MUL-100", day: addDays(today, -2), at: null, state: "overdue", starts: null },
            { id: "p4", title: "Wolf3D", module: "B-MUL-200", day: addDays(today, 26), at: null, state: "upcoming", starts: null },
          ],
          hub: [
            { id: "h1", title: "Carnet de recettes partagé", stage: "prototype" },
            { id: "h2", title: "Bot de révision", stage: "concept" },
          ],
        },
        tasks: {
          schema: 1,
          generatedAt: gen,
          tasks: [
            { id: 1, title: "Gérer les redirections dans Minishell", priority: 3, dueDay: today, done: false, project: "p1", parent: null },
            { id: 2, title: "Écrire les tests du parser", priority: 2, dueDay: addDays(today, -1), done: false, project: "p2", parent: null },
            { id: 3, title: "Relire le sujet de Wolf3D", priority: 1, dueDay: addDays(today, 3), done: false, project: "p4", parent: null },
            { id: 4, title: "Préparer le pitch du carnet", priority: 0, dueDay: addDays(today, 9), done: false, project: "h1", parent: null },
            { id: 5, title: "Lire la doc de ncurses", priority: 0, dueDay: null, done: false, project: null, parent: null },
            { id: 6, title: "Corriger la fuite mémoire", priority: 2, dueDay: addDays(today, -2), done: true, project: "p1", parent: null },
          ],
        },
        stats: { schema: 1, generatedAt: gen, todayMinutes: 95, weekMinutes: 1430, tasksDoneWeek: 9, tasksOpen: 12, rhythm: { weekGoalMinutes: 2100, dayMinutes: [95, 0, 0, 0, 0, 0, 0] } },
        presence: { schema: 1, generatedAt: gen, friends: [{ accountId: "a1", name: "Inès" }, { accountId: "a2", name: "Malo" }, { accountId: "a3", name: "Sacha" }] },
      };
  const tab = (p.get("tab") ?? "today") as Tab;
  return {
    copies,
    friends: empty
      ? null
      : [
          { accountId: "a1", status: "online" },
          { accountId: "a2", status: "away" },
          { accountId: "a3", status: "offline" },
        ],
    now,
    tab,
    day: p.has("day") ? addDays(today, Number(p.get("day"))) : undefined,
    seg: p.get("seg") === "projects" ? "projects" : "tasks",
    screen: (p.get("screen") ?? undefined) as Demo["screen"],
  };
}
