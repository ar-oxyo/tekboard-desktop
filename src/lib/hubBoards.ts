// A HUB project's whiteboards: the starting points a new board can take (Brainstorming,
// Architecture, Design, User journey, Roadmap, Pitch) as small board documents drawn by
// `boardSpec` (the same layout as Artix's diagrams), and the order the student gives the
// boards. The shapes are handed to the editor once, when the empty board first opens.
// Pure, tested in hubBoards.test.ts.
import type { BoardMeta } from "./api";
import type { Skeleton } from "./boards";
import { specShapes, type BoardSpec, type SpecEdge, type SpecNode } from "./boardSpec";
import { t } from "./i18n";

export type TemplateId = "blank" | "brainstorm" | "architecture" | "design" | "journey" | "roadmap" | "pitch";

export const TEMPLATES: Array<{ id: TemplateId; label: string; hint: string }> = [
  { id: "blank", label: t("Vide"), hint: t("Une page blanche.") },
  { id: "brainstorm", label: t("Brainstorming"), hint: t("Le projet au centre, des idées autour.") },
  { id: "architecture", label: t("Architecture"), hint: t("Client, API, données, services.") },
  { id: "design", label: t("Design"), hint: t("Les écrans et leurs liens, la charte à côté.") },
  { id: "journey", label: t("Parcours utilisateur"), hint: t("De la découverte au retour, étape par étape.") },
  { id: "roadmap", label: t("Roadmap"), hint: t("Du concept au pitch, ce qui vient ensuite.") },
  { id: "pitch", label: t("Pitch"), hint: t("Le fil de la présentation, du problème aux perspectives.") },
];

const node = (id: string, label: string, shape: SpecNode["shape"] = "box", tone: SpecNode["tone"] = "plain", group?: string): SpecNode => ({ id, label, shape, tone, ...(group ? { group } : {}) });
const edge = (from: string, to: string, style: SpecEdge["style"] = "solid", label?: string): SpecEdge => ({ from, to, style, arrow: "end", ...(label ? { label } : {}) });

/** The document a template draws, with the project's name where it belongs. `null` for a blank board. */
export function templateSpec(id: TemplateId, project: string): BoardSpec | null {
  const name = project.trim().slice(0, 60) || t("Mon projet");
  switch (id) {
    case "blank":
      return null;
    case "brainstorm": {
      const ideas = [t("Problème"), t("Public"), t("Fonctionnalités"), t("Technologies"), t("Risques"), t("Inspirations")];
      return { type: "graph", direction: "TB", nodes: [node("c", name, "ellipse", "accent"), ...ideas.map((l, i) => node(`i${i}`, l, "note"))], edges: ideas.map((_, i) => ({ ...edge("c", `i${i}`), arrow: "none" as const })), groups: [] };
    }
    case "architecture":
      return {
        type: "graph",
        direction: "LR",
        nodes: [node("client", t("Client (web, mobile)"), "round", "plain", "front"), node("api", "API", "box", "accent", "back"), node("db", t("Base de données"), "ellipse", "plain", "back"), node("ext", t("Service externe"), "box", "muted")],
        edges: [edge("client", "api", "solid", "HTTPS"), edge("api", "db"), edge("api", "ext", "dashed")],
        groups: [{ id: "front", label: t("Front") }, { id: "back", label: t("Back") }],
      };
    case "design":
      return {
        type: "graph",
        direction: "LR",
        nodes: [node("home", t("Accueil"), "box", "accent"), node("list", t("Liste"), "box"), node("detail", t("Détail"), "box"), node("colors", t("Couleurs"), "note"), node("type", t("Typographie"), "note"), node("parts", t("Composants"), "note")],
        edges: [edge("home", "list"), edge("list", "detail"), edge("detail", "home", "dashed")],
        groups: [],
      };
    case "journey":
      return {
        type: "graph",
        direction: "LR",
        nodes: [node("find", t("Découvre"), "round"), node("try", t("Essaie"), "round"), node("use", t("Utilise"), "round", "accent"), node("back", t("Revient"), "round"), node("feel", t("Ce qu'il ressent, ce qui le bloque"), "note")],
        edges: [edge("find", "try"), edge("try", "use"), edge("use", "back"), { ...edge("use", "feel", "dashed"), arrow: "none" }],
        groups: [],
      };
    case "roadmap": {
      const steps = [t("Concept"), t("Prototype"), t("MVP"), t("Version finale"), t("Pitch")];
      return { type: "graph", direction: "LR", nodes: steps.map((l, i) => node(`s${i}`, l, "box", i === 0 ? "accent" : "plain")), edges: steps.slice(1).map((_, i) => edge(`s${i}`, `s${i + 1}`)), groups: [] };
    }
    case "pitch": {
      const parts = [t("Problème"), t("Solution"), t("Valeur"), t("Démo"), t("Résultats"), t("Perspectives")];
      return { type: "graph", direction: "TB", nodes: parts.map((l, i) => node(`p${i}`, l, i === 0 ? "round" : "box", i === 3 ? "accent" : "plain")), edges: parts.slice(1).map((_, i) => edge(`p${i}`, `p${i + 1}`)), groups: [] };
    }
  }
}

export const templateShapes = (id: TemplateId, project: string): Skeleton[] => {
  const spec = templateSpec(id, project);
  return spec ? specShapes(spec, `tpl${id}`) : [];
};

/** Shapes waiting for a board just created from a template, drawn when it first opens empty. */
const pending = new Map<string, Skeleton[]>();
export const setPendingShapes = (board: string, shapes: Skeleton[]) => (shapes.length ? pending.set(board, shapes) : pending.delete(board));
export function takePendingShapes(board: string): Skeleton[] | null {
  const s = pending.get(board) ?? null;
  pending.delete(board);
  return s;
}

/** The project's boards in the student's order (higher position first, then the most recent). */
export const orderBoards = (boards: BoardMeta[]) => [...boards].sort((a, b) => b.position - a.position || b.updatedAt - a.updatedAt);

/** Positions that move one board up or down; the others keep their relative order. */
export function moveBoard(boards: BoardMeta[], id: string, dir: -1 | 1): Array<{ id: string; position: number }> {
  const list = orderBoards(boards);
  const i = list.findIndex((b) => b.id === id);
  const j = i + dir;
  if (i < 0 || j < 0 || j >= list.length) return [];
  [list[i], list[j]] = [list[j], list[i]];
  return list.map((b, k) => ({ id: b.id, position: list.length - k })).filter((p) => boards.find((b) => b.id === p.id)?.position !== p.position);
}
