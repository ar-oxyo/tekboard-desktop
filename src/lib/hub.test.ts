import { describe, expect, it } from "vitest";
import type { HubFacts, HubItem, HubProject } from "./api";
import { checklistDone, creditTotals, critiquePrompt, innovationChecklist, innovationLinkProblem, nextIntake, nextSteps, pitchStats, stageIndex, stageOf, summaryMarkdown, timeline } from "./hub";

const facts: HubFacts = { milestones: 0, milestonesDone: 0, tasks: 0, tasksDone: 0, minutesWorked: 0, minutesPlanned: 0, nextMilestone: null, nextDue: null, resources: 0, journal: 0, members: 0 };
const project = (over: Partial<HubProject> = {}): HubProject => ({ id: 1, name: "Covoit", stage: "idea", fields: {}, repoPath: null, repoUrl: null, creditsMin: null, creditsMax: null, estimateMin: null, owner: null, ownerNick: null, role: "owner", remoteId: null, createdAt: 0, updatedAt: 0, ...over });
const item = (over: Partial<HubItem>): HubItem => ({ id: 1, projectId: 1, kind: "milestone", title: "x", body: "", url: null, path: null, dueDay: null, done: false, assignee: null, role: null, author: null, createdAt: 0, ...over });

describe("Projet HUB", () => {
  it("suggests the next steps from what is missing, three at most", () => {
    expect(nextSteps(project(), [], facts).map((s) => s.id)).toEqual(["pitch"]);
    const dev = project({ stage: "dev", fields: { pitch: "Un covoiturage" } });
    expect(nextSteps(dev, [], facts).map((s) => s.id)).toEqual(["milestones", "repo"]);
    const soon = new Date(Date.now() + 3 * 86_400_000).toISOString().slice(0, 10);
    const f = { ...facts, milestones: 2, milestonesDone: 0, tasks: 1, tasksDone: 0, nextMilestone: "Prototype", nextDue: soon };
    expect(nextSteps({ ...dev, repoUrl: "https://github.com/x/y" }, [], f).map((s) => s.id)).toEqual(["plan"]);
    expect(nextSteps(project({ role: "viewer" }), [], facts)).toEqual([]);
  });

  it("sees a written pitch and kept slides in the checklist", () => {
    const done = checklistDone(project({ fields: { pitch: "x", checklist: ["demo"] } }), [item({ kind: "file", title: "soutenance.pdf" })]);
    expect([...done].sort()).toEqual(["demo", "pitch", "slides"]);
  });

  it("adds up the student's estimates, never the archived ones", () => {
    const totals = creditTotals([project({ creditsMin: 2, creditsMax: 4 }), project({ creditsMax: 3, stage: "done" }), project({ creditsMin: 10, creditsMax: 10, stage: "archived" }), project()]);
    expect(totals).toEqual({ low: 5, high: 7, likely: 6, finished: 3, estimated: 2, unestimated: 1 });
  });

  it("exports only what is recorded and says the credits are an estimate", () => {
    const md = summaryMarkdown(project({ fields: { pitch: "Un covoiturage", technologies: ["Rust", "React"] }, creditsMin: 2, creditsMax: 3 }), [item({ title: "Maquette", done: true, dueDay: "2026-11-10" })], { ...facts, milestones: 1, milestonesDone: 1, minutesWorked: 90 });
    expect(md).toContain("> Un covoiturage");
    expect(md).toContain("- Rust");
    expect(md).toContain("- [x] Maquette (2026-11-10)");
    expect(md).toContain("estimation personnelle");
    expect(md).not.toContain("Problématique");
  });

  it("asks Artix for a critique without inventing", () => {
    const prompt = critiquePrompt(project({ fields: { problem: "Trop de voitures vides", pitch30: "mot ".repeat(75) } }), []);
    expect(prompt).toContain("n'invente");
    expect(prompt).toContain("Trop de voitures vides");
    expect(prompt).toContain("75 mots, environ 30 s");
  });

  it("reads 1.2's stages at their new place", () => {
    expect(stageOf("prep")).toBe("concept");
    expect(stageOf("testing")).toBe("final");
    expect(stageOf("nonsense")).toBe("idea");
    expect(stageIndex("mvp")).toBeGreaterThan(stageIndex("prototype"));
  });

  it("times a 30-second pitch at about 150 words a minute", () => {
    expect(pitchStats("")).toEqual({ words: 0, seconds: 0, fit: "empty" });
    expect(pitchStats("Un covoiturage — entre étudiants !").words).toBe(4);
    expect(pitchStats("mot ".repeat(75)).fit).toBe("ok");
    expect(pitchStats("mot ".repeat(30)).fit).toBe("short");
    expect(pitchStats("mot ".repeat(120)).fit).toBe("long");
  });

  it("offers one card at a time, skipping what is known or put aside", () => {
    const p = project({ fields: { problem: "x" } });
    expect(nextIntake(p, [], new Set())?.card.id).toBe("solution");
    expect(nextIntake(p, [], new Set(["solution", "audience"]))?.card.id).toBe("pitch");
    const all = new Set(["solution", "audience", "pitch", "objectives", "technologies", "features", "skills", "time", "members", "deadlines", "credits", "repo", "resources", "dependencies"]);
    expect(nextIntake(p, [], all)).toBeNull();
    expect(nextIntake(project({ repoUrl: "https://github.com/a/b" }), [], new Set(["problem", "solution", "audience", "pitch", "objectives", "technologies", "features", "skills", "time", "members", "deadlines", "credits"]))?.card.id).toBe("resources");
  });

  it("tells the project's story from what was recorded, milestones ahead last", () => {
    const now = Date.parse("2026-11-28T12:00");
    const tl = timeline(project({ createdAt: 100 }), [item({ kind: "stage", title: "prep", createdAt: 300 }), item({ kind: "milestone", title: "Maquette", done: true, doneAt: 200 }), item({ kind: "milestone", title: "Démo", dueDay: "2026-12-10" }), item({ kind: "milestone", title: "Vieux", dueDay: "2026-01-01" }), item({ kind: "link", title: "Figma" })], now);
    expect(tl.map((e) => [e.kind, e.ahead])).toEqual([["created", false], ["milestone", false], ["stage", false], ["due", true]]);
    expect(tl[2].stage).toBe("concept");
  });

  it("checks for the Innovation intranet what the data shows, and only accepts its own links", () => {
    const checks = innovationChecklist(project({ name: "Covoit'Tek", fields: { description: "Le covoiturage entre étudiants du campus." }, repoUrl: "https://github.com/a/b" }), []);
    const seen = Object.fromEntries(checks.map((c) => [c.id, c.seen]));
    expect(seen).toMatchObject({ name: true, description: true, repo: true, visuals: false, members: null, type: null });
    expect(innovationChecklist(project({ name: "Проект" }), []).find((c) => c.id === "name")?.seen).toBe(false);
    expect(innovationLinkProblem("https://innovation.epitech.eu/project/42")).toBeNull();
    expect(innovationLinkProblem("https://innovation.epitech.eu.evil.io/")).not.toBeNull();
    expect(innovationLinkProblem("")).toBeNull();
  });
});
