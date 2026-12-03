// Development only: demonstration data for the browser mock (see mockIPC.ts). Plausible
// values for a second-year student mid-semester; nothing here ever reaches a real build.
import type { BoardItem, EnvStatus, LogtimePlan, PlanState, RepoInfo, Settings } from "../lib/api";
import { DEFAULT_LOGTIME_PLAN } from "../lib/logtimePlan";
import { demoWeek } from "./logtimePlanDemo";
import { skillTree } from "./skilltreeFixture";
import { mouliReport, mouliSuite } from "./mouliFixture";
import { compareJob, drafts } from "./playgroundFixture";
import { boards } from "./boardsFixture";
import { calFixtures, isFeedOn } from "./calFixture";
import { extraPeers, shareFixtures } from "./shareFixture";
import { cloudFixtures } from "./cloudFixture";
import { hubIdeasFixtures, hubLinksJob } from "./hubIdeasFixture";
import { hubDeps, hubProjectFixtures, hubStructureJob, hubTasks } from "./hubProjectFixture";
import { myWriteFixtures } from "./myWriteFixture";
import { activitiesFixtures } from "./activitiesFixture";

type Fixture = unknown | ((args: Record<string, unknown>, params: URLSearchParams) => unknown);

const now = Math.floor(Date.now() / 1000);
const H = 3600;
const D = 24 * H;
const day = (offset: number) => {
  const d = new Date(Date.now() + offset * D * 1000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};
const at = (offset: number, hour: number, min = 0) => {
  const d = new Date(Date.now() + offset * D * 1000);
  d.setHours(hour, min, 0, 0);
  return d;
};
const iso = (offset: number, hour: number, min = 0) => at(offset, hour, min).toISOString();
const unix = (offset: number, hour: number, min = 0) => Math.floor(at(offset, hour, min).getTime() / 1000);

const settings: Settings = {
  roots: ["/home/student/delivery"],
  cloneDir: "/home/student/delivery",
  ideCmd: "code",
  terminalCmd: "gnome-terminal",
  defaultTemplate: "c-minimal",
  glassEffects: false,
  theme: "aurora",
  foxSignals: true,
  onboarded: true,
  epitechDirs: ["/home/student/delivery"],
  claudePath: null,
  terminalRunCmd: "",
  mySyncMinutes: 30,
  calSyncMinutes: 30,
  myAutoReconnect: true,
  logtimeLive: true,
  language: "fr",
  epitechOnly: false,
  onboardingStep: "done",
  updateCheck: true,
  captureShortcut: "",
  trayIcon: false,
};

const env: EnvStatus = {
  tools: [
    { name: "git", purpose: "Dépôts", path: "/usr/bin/git", version: "2.43.0", required: true },
    { name: "gh", purpose: "GitHub", path: "/usr/bin/gh", version: "2.45.0", required: false },
    { name: "gcc", purpose: "Compilation", path: "/usr/bin/gcc", version: "13.2.0", required: true },
    { name: "make", purpose: "Compilation", path: "/usr/bin/make", version: "4.3", required: true },
    { name: "valgrind", purpose: "Mémoire", path: "/usr/bin/valgrind", version: "3.22.0", required: false },
    { name: "bwrap", purpose: "Bac à sable", path: "/usr/bin/bwrap", version: "0.9.0", required: false },
  ],
  github: { state: "ready", login: "student-dev" },
  identity: { name: "Camille Martin", email: "camille.martin@example.org" },
  sshAgent: true,
};

function repo(name: string, code: string, opts: Partial<RepoInfo> & { deadlineIn?: number; dirty?: number; ahead?: number; tests?: [number, number]; progress?: RepoInfo["progress"]; fav?: boolean }): RepoInfo {
  const [module, unit] = code.split("/");
  const dl = opts.deadlineIn;
  return {
    path: `/home/student/delivery/${unit}/${name}`,
    name,
    group: unit,
    remoteUrl: `git@github.com:EpitechPromo2028/${module}-LYN-2-1-${name}-camille.martin.git`,
    remote: { host: "github.com", owner: "EpitechPromo2028", name: `${module}-LYN-2-1-${name}` },
    epitech: { module, unit, city: "LYN", project: name },
    status: { branch: "main", upstream: "origin/main", ahead: opts.ahead ?? 0, behind: 0, staged: 0, unstaged: opts.dirty ?? 0, untracked: 0, conflicted: 0, unborn: false },
    lastCommit: { hash: "a1b2c3d", subject: "fix: handle empty PATH", author: "Camille Martin", date: new Date((now - 3 * H) * 1000).toISOString() },
    error: null,
    meta: {
      favorite: opts.fav ?? false,
      archived: false,
      lastOpenedAt: now - 2 * H,
      deadline: dl === undefined ? null : day(dl),
      deadlineAt: dl === undefined ? null : iso(dl, 23, 42),
      deadlineSource: dl === undefined ? null : "my",
      status: null,
      kindOverride: null,
      myProjectId: null,
      runBin: null,
      runArgs: null,
      visibility: null,
      progressPct: null,
    },
    addedAt: now - 20 * D,
    progress: opts.progress ?? "in_progress",
    progressInferred: true,
    kind: "epitech",
    kindReason: "nom Epitech",
    deadlineState: dl === undefined ? "unknown" : dl === 0 ? "today" : dl < 0 ? "overdue" : "upcoming",
    my:
      dl === undefined
        ? null
        : {
            id: 1000 + name.length,
            name,
            unitCode: module,
            unitName: null,
            start: day(dl - 21),
            end: day(dl),
            deadline: day(dl),
            deadlineAt: iso(dl, 23, 42),
            ongoing: true,
            url: null,
            group: ["camille.martin@epitech.eu"],
            matchedBy: "nom",
            testsPassed: opts.tests?.[0] ?? null,
            testsTotal: opts.tests?.[1] ?? null,
            quota: null,
            delivery: null,
            tooManyAbsences: false,
            nonCompliant: false,
          },
    duplicateOf: null,
    ...opts,
  };
}

const repos: RepoInfo[] = [
  repo("secured", "G-CPE-110/CPE", { deadlineIn: 2, dirty: 3, tests: [38, 42], fav: true }),
  repo("mysudo", "G-PSU-100/PSU", { deadlineIn: 3, ahead: 2, tests: [12, 20], fav: true }),
  repo("mytop", "G-SYN-100/SYN", { deadlineIn: 5, tests: [20, 20], progress: "review", progressInferred: false }),
  repo("cuddle", "G-AIA-200/AIA", { deadlineIn: 12, progress: "todo" }),
  repo("myhunter", "G-MUL-100/MUL", { deadlineIn: -4, progress: "done", tests: [9, 10] }),
  repo("organized", "G-CPE-110/CPE", { progress: "done", progressInferred: false }),
  repo("bsq", "G-CPE-110/CPE", { progress: "paused", progressInferred: false }),
];
// Statuses chosen by the student, and one progress typed by hand (the others come from tasks or nothing).
// myhunter stays "done" only by inference (its MY date has passed): the pill says "Clos".
for (const r of repos) if (!r.progressInferred) r.meta.status = r.progress;
repos[1].meta.progressPct = 60;
repos[1].progressInferred = false;
repos[1].meta.status = "in_progress";

/** Plan entries are keyed by repository path, like the real backend. */
const pathOf = (name: string) => repos.find((r) => r.name === name)!.path;

const plan: PlanState = {
  tasks: [
    { id: 1, title: "Corriger les tests de hash", notes: "", project: pathOf("secured"), parentId: null, kind: "task", priority: 3, estimateMin: 90, dueDay: day(1), doneAt: null, createdAt: now - 2 * D },
    { id: 2, title: "Gestion des groupes (-g)", notes: "", project: pathOf("mysudo"), parentId: null, kind: "task", priority: 2, estimateMin: 120, dueDay: day(2), doneAt: null, createdAt: now - 3 * D },
    { id: 3, title: "Lire le sujet de cuddle", notes: "", project: pathOf("cuddle"), parentId: null, kind: "task", priority: 1, estimateMin: 30, dueDay: null, doneAt: null, createdAt: now - D },
    { id: 5, title: "Fonction de hachage", notes: "", project: pathOf("secured"), parentId: null, kind: "task", priority: 2, estimateMin: 60, dueDay: null, doneAt: now - 2 * D, createdAt: now - 5 * D },
    { id: 4, title: "Écrire le Makefile", notes: "", project: pathOf("mytop"), parentId: null, kind: "task", priority: 1, estimateMin: 20, dueDay: null, doneAt: now - D, createdAt: now - 4 * D },
  ],
  events: [
    { id: 1, kind: "session", title: "secured · tests de hash", start: unix(0, 14), end: unix(0, 15, 30), allDay: false, project: pathOf("secured"), taskId: 1, color: null, notes: "", origin: "auto", done: false, category: null },
    { id: 2, kind: "session", title: "mysudo · groupes", start: unix(0, 16, 30), end: unix(0, 18), allDay: false, project: pathOf("mysudo"), taskId: 2, color: null, notes: "", origin: "me", done: false, category: null },
    { id: 3, kind: "event", title: "Kick-off cuddle", start: unix(1, 10), end: unix(1, 11), allDay: false, project: pathOf("cuddle"), taskId: null, color: null, notes: "", origin: "me", done: false, category: null },
    { id: 4, kind: "session", title: "mytop · affichage", start: unix(-1, 9), end: unix(-1, 11), allDay: false, project: pathOf("mytop"), taskId: null, color: null, notes: "", origin: "me", done: true, category: null },
  ],
  projects: [
    { key: pathOf("secured"), priority: 3, estimateMin: 300, color: null, calendarHidden: false },
    { key: pathOf("mysudo"), priority: 2, estimateMin: 480, color: null, calendarHidden: false },
  ],
  log: [{ id: 1, project: pathOf("mytop"), taskId: null, title: "affichage", startedAt: unix(-1, 9), seconds: 6400 }],
};

const captures = [
  { id: 11, title: "Cache LRU pour mytop", text: "Cache LRU pour mytop", project: pathOf("mytop"), kind: "idea", ctype: "idea", tags: ["perf"], pinned: false, archivedAt: null, doneAt: null, createdAt: now - 3 * H, updatedAt: null },
  { id: 12, title: "Segfault si PATH vide", text: "Segfault si PATH vide dans mysudo", project: pathOf("mysudo"), kind: "idea", ctype: "bug", tags: [], pinned: true, archivedAt: null, doneAt: null, createdAt: now - D, updatedAt: null },
  { id: 13, title: "valgrind --leak-check=full ./secured", text: "valgrind --leak-check=full ./secured", project: null, kind: "snippet", ctype: "command", tags: [], pinned: false, archivedAt: null, doneAt: null, createdAt: now - 2 * D, updatedAt: null },
];

const board: BoardItem[] = repos
  .filter((r) => r.meta.deadline && r.progress !== "done")
  .map((r): BoardItem => ({ title: r.name, module: r.epitech?.module ?? null, repoPath: r.path, myId: r.my?.id ?? null, day: r.meta.deadline, at: r.meta.deadlineAt, source: "my" as const, state: r.deadlineState, status: r.progress, cloned: true, repoExpected: true, starts: null, myDay: null }))
  .concat([{ title: "Bootstrap 42sh", module: "G-PSU-200", repoPath: null, myId: 2001, day: day(9), at: iso(9, 23, 42), source: "my" as const, state: "upcoming" as const, status: "todo" as const, cloned: false, repoExpected: true, starts: day(1), myDay: null }]);

const agenda = {
  items: [
    // HUB milestones (mydata::hub_milestones), as in src/dev/hubProjectFixture.ts.
    { kind: "milestone", title: "Covoit'Tek · Prototype testé", day: day(6), start: null, end: null, module: null, detail: "Lou", mine: true, mandatory: false, exam: false, repoPath: null, until: null, status: null, eventId: null, projectKey: "hub:1", account: "student", room: null, cancelled: false, changed: null, feed: false },
    { kind: "milestone", title: "Covoit'Tek · Démo au jury", day: day(20), start: null, end: null, module: null, detail: null, mine: true, mandatory: false, exam: false, repoPath: null, until: null, status: null, eventId: null, projectKey: "hub:1", account: "student", room: null, cancelled: false, changed: null, feed: false },
    { kind: "activity", title: "Follow-up CPE", day: day(1), start: iso(1, 14), end: iso(1, 15), module: "G-CPE-110", detail: "Salle 2", mine: true, mandatory: true, exam: false, repoPath: null, until: null, status: "registered", eventId: 501, projectKey: null, account: "student", room: null, cancelled: false, changed: null, feed: false },
    { kind: "activity", title: "Keynote PSU", day: day(0), start: iso(0, 10), end: iso(0, 11), module: "G-PSU-100", detail: "Amphi", mine: true, mandatory: true, exam: false, repoPath: null, until: null, status: "registered", eventId: 502, projectKey: null, account: "both", room: null, cancelled: false, changed: null, feed: false },
  ],
  syncedAt: now - 40 * 60,
  modules: ["G-CPE-110", "G-PSU-100", "G-SYN-100", "G-AIA-200", "G-MUL-100"],
  notes: [],
  peerTodo: [],
};

const weekStart = (back: number) => {
  const d = new Date();
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7) - back * 7);
  return d;
};
const ymd = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
// The plan being edited in the demo (the fake backend keeps it for the session).
let demoPlan: LogtimePlan | null = null;
const logtimeOf = (params: URLSearchParams, saved?: LogtimePlan) => {
  // ?wd=0..6 pretends today is that weekday of this week (default Friday: a late Wednesday, a worked Saturday is ?wd=6).
  const wd = Math.min(6, Math.max(0, Number(params.get("wd") ?? 4) || 0));
  const monday = weekStart(0);
  const todayIso = ymd(new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + wd));
  const at = (n: number) => ymd(new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + n));
  if (saved) demoPlan = saved;
  const plan: LogtimePlan = demoPlan ?? {
    ...DEFAULT_LOGTIME_PLAN,
    // ?vac=1: Tuesday and Wednesday of this week are an absence.
    vacations: [...(params.has("vac") ? [{ from: at(1), to: at(2), label: "Famille" }] : []), { from: at(23), to: at(30), label: "Ski" }],
    exceptions: [{ date: at(12), rest: true, goalHours: null }],
  };
  const doneHours = [7, 6.5, 3, 6, 1, 3, 1].map((h, i) => (i <= wd ? h : 0));
  const weeks = [0, 1, 2, 3, 4, 5].map((w) => {
    const s = weekStart(w);
    const e = new Date(s);
    e.setDate(s.getDate() + 6);
    const days = w === 0 ? doneHours.map((h) => h * 3600) : [25200, 28800, 21600, 25200, 14400, 3600, 0].map((x) => x - w * 900);
    return { start: ymd(s), end: ymd(e), seconds: days.reduce((a, b) => a + b, 0), days, promoSeconds: 26 * 3600 };
  });
  // ?live=1: on IONIS, and MY Epitech has not counted today yet. ?live=away|unknown: the other states.
  const live = params.get("live");
  const estimatedDays = [0, 1, 2, 3, 4, 5, 6].map((i) => (live && i === wd ? 3 * 3600 + 20 * 60 : 0));
  if (live) {
    weeks[0].seconds -= weeks[0].days[wd];
    weeks[0].days[wd] = 0;
    doneHours[wd] = 0;
  }
  const liveWeek = { estimatedDays, estimatedSeconds: estimatedDays.reduce((a, b) => a + b, 0), week: demoWeek(plan, doneHours.map((h, i) => h + estimatedDays[i] / 3600), ymd(monday), wd), network: live === "away" ? ("elsewhere" as const) : live === "unknown" ? ("unknown" as const) : ("campus" as const) };
  return { live: live ? liveWeek : null, goalHours: 30, weeks, lastDay: todayIso, fetchedAt: now - 40 * 60, unavailable: null, today: todayIso, weekday: wd, plan, planSaved: !!saved || !!demoPlan, week: demoWeek(plan, doneHours, ymd(monday), wd) };
};
const days = Array.from({ length: 120 }, (_, i) => ({ date: day(-119 + i), count: (i * 7919) % 11 > 6 ? ((i * 31) % 9) : 0 }));
const analytics = {
  myEmails: ["camille.martin@example.org"],
  totalCommits: 412,
  myCommits: 351,
  days,
  activeDays: days.filter((d) => d.count > 0).length,
  currentStreak: 4,
  longestStreak: 11,
  lastCommit: new Date((now - 3 * H) * 1000).toISOString(),
  byHour: [0, 0, 0, 0, 0, 0, 0, 1, 3, 9, 14, 18, 8, 6, 19, 24, 21, 17, 12, 9, 15, 22, 13, 4],
  byWeekday: [62, 71, 58, 66, 49, 23, 22],
  // Six calendar months ending with this one (30-day steps could land twice in one month).
  monthly: [0, 1, 2, 3, 4, 5].map((m) => {
    const d = new Date();
    d.setDate(1);
    d.setMonth(d.getMonth() - (5 - m));
    return { date: `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-01`, count: [31, 48, 66, 72, 81, 53][m] };
  }),
  repos: repos.slice(0, 5).map((r, i) => ({ path: r.path, name: r.name, mine: [96, 71, 64, 12, 108][i], others: [14, 0, 22, 0, 31][i], contributors: [{ name: "Camille Martin", commits: [96, 71, 64, 12, 108][i], me: true }], first: day(-90 + i * 9), last: day(-i) })),
  languages: [{ name: "C", files: 214, lines: 18420 }, { name: "Makefile", files: 12, lines: 610 }, { name: "Python", files: 9, lines: 980 }, { name: "Shell", files: 5, lines: 140 }],
  soloRepos: 3,
  sharedRepos: 2,
};
const unitTitles = ["B-CPE-110 Programmation élémentaire en C", "B-PSU-100 Programmation système Unix", "B-MUL-100 Programmation graphique", "B-CPE-200 Algorithmique", "B-PSU-200 Mini-shell", "B-MAT-100 Mathématiques", "B-ENG-100 Anglais", "B-PRO-100 Professional Development", "B-INN-100 Innovation", "B-DOP-200 DevOps", "B-SEC-200 Sécurité", "B-WEB-200 Web", "B-AIA-200 Intelligence artificielle", "B-HUB-100 Hub"];
const academic = {
  syncedAt: now - 3 * 3600,
  creditsAcquired: 38,
  creditsTotal: 41,
  semester: 2,
  units: unitTitles.map((title, i) => ({ title, grade: i < 6 ? ["A", "B", "C", "B", "Acquis", "A"][i] : i < 10 ? "in progress" : null, credits: [8, 6, 5, 6, 4, 3, 2, 2, 3, 4, 3, 4, 4, 3][i], validated: [5, 4, 3, 4, 3, 2, 1, 1, 0, 2, 1, 0, 0, 1][i], total: [5, 5, 4, 5, 3, 3, 2, 2, 2, 4, 3, 3, 3, 2][i], countsInGpa: true, alert: null, outcomes: [{ title: "Écrire un Makefile propre", validated: true, mandatory: true, points: 4, total: 4 }, { title: "Gérer la mémoire sans fuite", validated: i % 2 === 0, mandatory: false, points: i % 2 === 0 ? 3 : 1, total: 3 }] })),
  competencies: ["Développement", "Système", "Algorithmique", "Communication"].map((name, i) => ({ name, available: [24, 12, 10, 8][i], secure: [14, 6, 4, 4][i], reachable: [6, 3, 4, 2][i], alert: null })),
  exams: [{ label: "Examen C · semaine 6", best: 12, required: 10, max: 20 }, { label: "Examen Shell", best: 7, required: 10, max: 20 }],
  // Titles written the way MY Epitech writes them: "<code> - <module> - <event>".
  marks: (
    [
      ["B2 - Unix Programming", "Defense - mysudo", 12, "Bonne gestion des signaux, tests à étoffer."],
      ["B2 - Unix Programming", "Follow-up - mysudo", 15, null],
      ["B2 - Unix Programming", "Defense - my_ls", 14, null],
      ["B2 - Unix Programming", "Follow-up - Bootstrap my_ls", 17, null],
      ["B2 - Elementary Programming in C", "Defense - secured", 20, null],
      ["B2 - Elementary Programming in C", "Follow-up - Bootstrap secured", 16, null],
      ["B2 - Elementary Programming in C", "Exam - Attempt 1/2", 9, null],
      ["B2 - Elementary Programming in C", "Exam - Attempt 2/2", 13, null],
      ["B2 - Mathematics", "Follow-up - 102architect", null, null],
      ["B2 - Mathematics", "Follow-up - 101pong", 11, null],
      ["B2 - Mathematics", "Review - 103cipher", 16, null],
      ["B2 - Graphical Programming", "Defense - my_hunter", 13, "Jeu fluide."],
      ["B2 - Graphical Programming", "Follow-up - my_radar", 10, null],
      ["B2 - Professional Communication", "MCQ", 18, null],
      ["B2 - English", "TEPitech", 735, null],
    ] as const
  ).map(([prefix, event, mark, comment], i) => ({ date: day(-2 - i * 4), title: `${prefix} - ${event}`, event, mark, evaluator: i % 3 === 0 ? "Léa Martin" : null, comment })),
  logtime: Array.from({ length: 30 }, (_, i) => ({ date: day(i - 29), mine: [0, 6, 7, 5, 8, 2, 0][i % 7] * 3600, promo: 5 * 3600 })),
  tests: [{ project: "secured", module: "B-CPE-200", date: new Date((now - 7200) * 1000).toISOString(), passed: 42, total: 50, runs: 3, styleMajor: 0, styleMinor: 2 }, { project: "mysudo", module: "B-PSU-200", date: null, passed: 18, total: 24, runs: 1, styleMajor: 1, styleMinor: 4 }],
  graph: [],
  globalAlert: "green",
  creditsAlert: null,
  creditsLost: [],
  creditsAtRisk: [["B-SEC-200 Sécurité", 3]],
  level: 4,
  xp: 1240,
  xpToNext: 260,
  projectsTotal: 22,
  projectsDone: 17,
  notes: [],
};
const connect = {
  enabled: true,
  running: true,
  fp: "a1b2c3d4e5f60718",
  short: "a1b2-c3d4",
  profile: { nick: "Camille", avatar: "fox", status: "available" },
  ip: "192.168.1.24",
  port: 47310,
  interface: "wlp2s0",
  invite: null,
  mdns: true,
  peers: [
    { fp: "f00dbabe00112233", short: "f00d-babe", profile: { nick: "Léo", avatar: "owl", status: "available" }, online: true, discovered: true, trusted: true, blocked: false, addr: "192.168.1.31:47310", app: "0.9.0", since: now - 20 * D, lastSeen: now - 60 },
    { fp: "c0ffee0044556677", short: "c0ff-ee00", profile: { nick: "Inès", avatar: "cat", status: "coding" }, online: false, discovered: false, trusted: true, blocked: false, addr: null, app: "0.8.0", since: now - 40 * D, lastSeen: now - 2 * D },
    ...extraPeers,
  ],
  requests: [],
  problems: [],
  space: true,
};

const spaceWaiting = new Set<string>(["c0ffee0044556677"]);

const local = (offset: number, hour: number, min = 0) => {
  const d = at(offset, hour, min);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}T${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};
const session = (offset: number, h: number, len: number, title: string) => ({ type: "create_session" as const, project: repos[0]?.path ?? null, title, start: local(offset, h), end: local(offset, h + Math.floor(len / 60), len % 60) });
const weekProposal = {
  id: 1,
  threadId: null,
  kind: "schedule",
  title: "Planning · semaine",
  rationale: "Priorité aux rendus les plus proches.",
  payload: {
    actions: [session(1, 9, 120, "Secured : table de hachage"), session(1, 14, 90, "Secured : tests"), session(2, 10, 150, "my_sudo : parsing"), session(3, 9, 120, "Secured : collisions"), session(3, 16, 60, "Maths : 104neutrinos"), session(4, 13, 180, "my_sudo : droits"), { type: "create_task" as const, project: null, title: "Relire le sujet de my_sudo" }],
    warnings: ["Sans créneau : Wolf3D (4 h)"],
  },
  status: "pending",
  outcome: null,
  at: now - 60,
};

// ?ics=1: the agenda subscription feed is read. It sets the rooms, moved one session and
// cancelled another (struck out), and adds one MY Epitech did not list yet.
function withFeed(a: typeof agenda, p: URLSearchParams): typeof agenda {
  if (!isFeedOn(p)) return a;
  const items = a.items.map((it) =>
    it.eventId === 501 ? { ...it, start: iso(1, 15), end: iso(1, 16), room: "Salle 204", changed: "moved", feed: true } : it.eventId === 502 ? { ...it, room: "Amphi Turing", feed: true } : it,
  );
  return {
    ...a,
    items: [
      ...items,
      { kind: "activity", title: "Stand-up Synthèse", day: day(3), start: iso(3, 9), end: iso(3, 10), module: "G-SYN-100", detail: null, mine: true, mandatory: false, exam: false, repoPath: null, until: null, status: null, eventId: null, projectKey: null, account: "student", room: "Salle 12", cancelled: true, changed: "cancelled", feed: true },
      { kind: "activity", title: "Atelier Git", day: day(2), start: iso(2, 14), end: iso(2, 16), module: null, detail: null, mine: true, mandatory: false, exam: false, repoPath: null, until: null, status: null, eventId: null, projectKey: null, account: "student", room: "Lab 3", cancelled: false, changed: "new", feed: true },
    ] as typeof a.items,
  };
}

export const fixtures: Record<string, Fixture> = {
  ...calFixtures,
  ...(cloudFixtures as Record<string, Fixture>),
  ...(shareFixtures as Record<string, Fixture>),
  ...hubIdeasFixtures,
  ...hubProjectFixtures,
  ...myWriteFixtures,
  ...activitiesFixtures,
  my_overview: { syncedAt: now - 40 * 60, account: "camille.martin@epitech.eu", projects: [], creditsAcquired: 12, creditsTotal: 60, blocks: [], exams: [] },
  my_logtime: (_a: Record<string, unknown>, p: URLSearchParams) => logtimeOf(p),
  logtime_plan_set: (a: Record<string, unknown>, p: URLSearchParams) => logtimeOf(p, a.plan as LogtimePlan),
  my_skill_tree: skillTree,
  board_list: (a: Record<string, unknown>, p: URLSearchParams) => (a.project === "hub:1" ? boards.slice(0, 2).map((b, i) => ({ ...b, project: "hub:1", position: 2 - i })) : p.has("boards") ? boards : []),
  // ?drafts=1: two Playground drafts; comparing them gives a finished job.
  playground_list: (_a: Record<string, unknown>, p: URLSearchParams) => (p.has("drafts") ? drafts : []),
  playground_tools: { compilers: [{ name: "gcc", path: "/usr/bin/gcc", version: "14.2" }, { name: "clang", path: "/usr/bin/clang", version: "19.1" }], valgrind: "3.24", sandbox: null, cgroupLimits: true },
  playground_save: (a: Record<string, unknown>) => ({ ...drafts[0], id: a.id, title: a.title, files: a.files, settings: a.settings }),
  playground_compare: 77,
  sandbox_check: null,
  job_get: (a: Record<string, unknown>) => (a.id === 77 ? compareJob : a.id === 78 ? hubLinksJob : a.id === 79 ? hubStructureJob : null),
  // ?mouli=1: a plan and a report of the TekBoard moulinette.
  mouli_state: (_a: Record<string, unknown>, p: URLSearchParams) => (p.has("mouli") ? { suite: mouliSuite, report: mouliReport } : { suite: null, report: null }),
  testing_info: { detection: { suites: [], frameworks: ["Criterion"], testFiles: 2, notes: [] }, config: { testCmd: null, runCmd: null, image: null }, defaultBuild: "make", claude: { path: null, target: null, version: null, state: "not_found", source: null, detail: null }, banana: { repoChecker: null, version: null, epiclang: null, plugin: false }, docker: false, valgrind: true, terminal: true, defaultImage: "epitechcontent/epitest-docker", subject: "secured.pdf", hasRemote: true },
  credit_scenario_save: (a: Record<string, unknown>) => ({ id: typeof a.id === "number" ? a.id : 1, name: a.name, data: a.data, updatedAt: now }),
  // ?proposal=1 shows a week plan waiting in Artix's panel (with ?open=artix).
  ai_proposals: (_a: Record<string, unknown>, p: URLSearchParams) => (p.has("proposal") ? [weekProposal] : []),
  analytics,
  connect_state: connect,
  my_academic: academic,
  connect_configure: (a: Record<string, unknown>) => Object.assign(connect, { profile: (a.config as { profile: unknown }).profile }),
  // TekSpace: messages go nowhere in the demo; an invitation to Inès (away) is kept for her return.
  session_send: null,
  session_broadcast: 0,
  space_invite: (a: Record<string, unknown>) => (((a.invite as { to?: string })?.to ?? "") === "f00dbabe00112233" ? "sent" : (spaceWaiting.add(String((a.invite as { to?: string })?.to)), "queued")),
  space_invites_pending: () => [...spaceWaiting],
  space_invite_cancel: (a: Record<string, unknown>) => void spaceWaiting.delete(String(a.to)),
  space_invites_clear: () => void spaceWaiting.clear(),
  music_now: { title: "Midnight City", artist: "M83", art: null, playing: true, source: "mpris", player: "spotify" },
  spotify_status: { clientId: null, connected: false, redirectUri: "http://127.0.0.1:43821/callback" },
  git_detail: (a: Record<string, unknown>) => {
    const r = repos.find((x) => x.path === a.path) ?? repos[0];
    const c = (hash: string, subject: string, h: number) => ({ hash, subject, author: "Camille Martin", date: new Date((now - h * H) * 1000).toISOString() });
    return {
      status: r.status,
      changes: [
        { path: "src/hash.c", staged: null, unstaged: "M", untracked: false, conflicted: false },
        { path: "include/secured.h", staged: "M", unstaged: null, untracked: false, conflicted: false },
        { path: "tests/test_hash.c", staged: null, unstaged: null, untracked: true, conflicted: false },
      ],
      branches: [{ name: "main", current: true, upstream: "origin/main" }, { name: "feature/resize", current: false, upstream: null }],
      log: [c("a1b2c3d", "fix: handle empty PATH", 3), c("b2c3d4e", "feat: resize table when full", 26), c("c3d4e5f", "test: collisions on small tables", 50), c("d4e5f6a", "chore: Makefile rules", 75)],
      outgoing: r.status?.ahead ? [c("e5f6a7b", "wip: groups", 1)] : [],
      incoming: [],
    };
  },
  project_get: (a: Record<string, unknown>) => {
    const r = repos.find((x) => x.path === a.path) ?? repos[0];
    return { deadline: r.meta.deadline, deadlineAt: r.meta.deadlineAt, deadlineSource: r.meta.deadlineSource, buildCmd: "make re", notes: "Tests de hash à corriger avant jeudi.\n- vérifier les collisions\n- valgrind propre", runBin: null, runArgs: null };
  },
  project_run_info: { configured: null, detected: "secured", detectedFrom: "Makefile", effective: "secured", exists: true, args: null, terminal: false },
  deadline_board: board,
  // ?aer=1: an AER account is connected and its sessions sit beside the student's.
  my_agenda: (_a: Record<string, unknown>, p: URLSearchParams) => withFeed(
    p.has("aer")
      ? { ...agenda, items: [...agenda.items, { kind: "activity", title: "Suivi de piscine (AER)", day: day(2), start: iso(2, 10), end: iso(2, 12), module: "B-PDG-100", detail: "AER · Piscine", mine: true, mandatory: false, exam: false, repoPath: null, until: null, status: "registered", eventId: 9001, projectKey: null, account: "aer", room: null, cancelled: false, changed: null, feed: false }] }
      : agenda,
    p,
  ),
  my_aer_status: (_a: Record<string, unknown>, p: URLSearchParams) => (p.has("aer") ? { connected: true, account: "camille.martin.aer@epitech.eu", expiresAt: now + 3 * 3600, lastSync: now - 25 * 60, sessionStored: true, windowOpen: false } : { connected: false, account: null, expiresAt: null, lastSync: null, sessionStored: false, windowOpen: false }),
  startup: (_a: Record<string, unknown>, p: URLSearchParams) => ({ page: p.get("page"), sheet: p.get("sheet"), theme: p.get("theme"), repo: p.get("repo"), pick: null, tool: null, run: null, report: null, anchor: null }),
  get_settings: (_a: Record<string, unknown>, p: URLSearchParams) => ({ ...settings, onboarded: !p.has("onboarding"), theme: p.get("theme") ?? settings.theme }),
  save_settings: (a: Record<string, unknown>) => a.settings ?? settings,
  env_status: env,
  // `?channel=dev` shows TekBoard Dev (DEV mark, experiments compiled in).
  app_channel: (_a: Record<string, unknown>, p: URLSearchParams) => {
    const dev = p.get("channel") === "dev";
    const id = dev ? "dev.tekboard.dev" : "dev.tekboard.app";
    return { channel: dev ? "dev" : "release", features: dev ? ["cloud", "my-write"] : [], identifier: id, version: "1.3.0", dataDir: `/home/camille/.local/share/${id}`, cacheDir: `/home/camille/.cache/${id}`, runtimeDir: dev ? "/run/user/1000/tekboard-dev" : "/run/user/1000/tekboard", lanService: dev ? "_tekboard-dev._tcp.local." : "_tekboard._tcp.local.", linkScheme: dev ? "tekboard-dev" : "tekboard", updates: !dev };
  },
  update_info: { version: "1.2.0", install: "deb", canInstall: true, needsPassword: true, releasesUrl: "https://github.com/ar-oxyo/tekboard-desktop/releases" },
  data_locations: [
    { kind: "data", path: "~/.local/share/fr.tekboard.app", bytes: 48_300_000 },
    { kind: "session", path: "~/.local/share/fr.tekboard.app/my-session", bytes: 2_100_000 },
    { kind: "cache", path: "~/.cache/fr.tekboard.app", bytes: 131_000_000 },
  ],
  ai_provider_status: { provider: "claude", configured: true, model: "claude-sonnet-5-5", caps: { text: true, chat: true, readFiles: true, agents: true }, detail: null },
  scan_repos: repos,
  project_set_status: (a: Record<string, unknown>) => {
    const r = repos.find((x) => x.path === a.path);
    if (r) Object.assign(r, { progress: a.status, progressInferred: false, meta: { ...r.meta, status: a.status, archived: a.status === "done" } });
    return null;
  },
  project_set_progress: (a: Record<string, unknown>) => {
    const r = repos.find((x) => x.path === a.path);
    if (r) r.meta = { ...r.meta, progressPct: (a.pct as number | null) ?? null };
    return null;
  },
  // ?night=1: working hours 09:00 → 02:00 the next day.
  ui_prefs_get: (_a: Record<string, unknown>, p: URLSearchParams) => (p.has("night") ? { "plan.prefs": { dayStart: 540, dayEnd: 1560, workDays: [1, 2, 3, 4, 5], maxMinutesPerDay: 300, sessionMinutes: 75, breakMinutes: 15, mode: "custom", protected: [[750, 810]] } } : {}),
  brain_count: captures.length,
  brain_list: captures,
  plan_state: () => ({ ...plan, tasks: [...plan.tasks, ...hubTasks], deps: [...hubDeps] }),
  hub_repo: (a: Record<string, unknown>) => (Number(a.id) === 1 ? { path: "/home/student/delivery/G-SYN-100/SYN/mytop", branch: "main", dirty: true, ahead: 1, behind: 0, week: 7, remote: "git@github.com:camille/covoit-tek.git", commits: [{ hash: "a1b2c3d4", subject: "Trajets retour : premier jet", author: "Camille", date: new Date((now - 5400) * 1000).toISOString() }, { hash: "e5f6a7b8", subject: "Tests de l'API des trajets", author: "Lou", date: new Date((now - 86400) * 1000).toISOString() }] } : null),
  hub_file_preview: null,
  // Bulk planning: each chosen task gets a block on the next working days, 10:00 then 14:00.
  plan_suggest_tasks: (a: Record<string, unknown>) => {
    const ids = (a.ids as number[]) ?? [];
    const pad = (n: number) => String(n).padStart(2, "0");
    const iso = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
    const actions = ids.flatMap((id, i) => {
      const task = plan.tasks.find((x) => x.id === id);
      if (!task) return [];
      const start = new Date();
      start.setDate(start.getDate() + 1 + Math.floor(i / 2));
      start.setHours(i % 2 ? 14 : 10, 0, 0, 0);
      const end = new Date(start.getTime() + (task.estimateMin ?? 75) * 60_000);
      return [{ type: "create_session", project: task.project, title: task.title, start: iso(start), end: iso(end), taskId: id, kind: "task" }];
    });
    return { actions, unplaced: [], notes: ["Une marge de 1 jour(s) est gardée avant chaque rendu, et 1 h de temps libre par jour."] };
  },
  plan_apply: (a: Record<string, unknown>) => ({ created: ((a.actions as unknown[]) ?? []).length, moved: 0, deleted: 0, tasks: 0, projects: 0, undo: [] }),
  recent_activity: [
    { id: 1, ts: now - 3 * H, kind: "commit", repoPath: repos[0].path, detail: "fix: handle empty PATH" },
    { id: 2, ts: now - 5 * H, kind: "test", repoPath: repos[1].path, detail: "12/20" },
  ],
  focus_get: null,
  // ?live=1: a TekLive session running (the usual port was taken).
  live_state: (_a: Record<string, unknown>, p: URLSearchParams) =>
    p.has("live") ? { project: repos[0]?.path ?? "/p", name: "secured", state: "live", server: "ws://192.168.1.42:41873", link: "p2p-live-share://ws.k3f9.192.168.1.42:41873/", room: "k3f9", peers: ["host", "g1"], guests: ["192.168.1.57"], refused: 0, startedAt: now - 754, contactsOnly: true, showProject: true, invited: [], interface: "wlp2s0", note: "Le port 8765 est déjà utilisé sur cette machine : TekLive écoute sur le port 41873." } : null,
  live_setup: { code: "/usr/bin/code", codeVersion: "1.106.2", extension: "0.1.4", bridge: "1.0.0", missing: [] },
  live_interfaces: [{ name: "wlp2s0", ip: "192.168.1.42", kind: "wifi", default: true }, { name: "enp3s0", ip: "10.0.0.12", kind: "ethernet", default: false }],
  my_status: { windowOpen: false, connected: true, expiresAt: now + 5 * D, account: "camille.martin@epitech.eu", sessionStored: true, windowHidden: true, syncMinutes: 30, lastSync: now - 40 * 60, routes: 9 },
};
