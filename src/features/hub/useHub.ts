// HUB ideas on the window side: the graph query, the actions every HUB screen shares (with
// "Annuler" where a change can be undone), and the little state that crosses tabs (Artix's
// pending suggestions, the node to show when the constellation opens).
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { create } from "zustand";
import { api, asAppError, type HubGraph, type Idea, type IdeaCategory, type LinkSuggestion, type NodePlace, type NodeRef, type SkillTree } from "../../lib/api";
import { keys } from "../../lib/hooks";
import { guessCategory, nodeKey } from "../../lib/hubIdeas";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";

export const GRAPH_KEY = ["hub", "graph"] as const;

export function useHubGraph() {
  return useQuery({ queryKey: GRAPH_KEY, queryFn: api.hubGraph });
}

/** Skill names from the Skill Tree, when MY Epitech has been synced on this device. */
export function useSkills() {
  const q = useQuery({ queryKey: ["my", "skill-tree"], queryFn: api.mySkillTree, staleTime: 60_000, retry: false });
  return useMemo(() => {
    const tree = q.data as SkillTree | undefined;
    const skills = (tree?.nodes ?? []).filter((n) => n.kind === "skill");
    const names = new Map(skills.map((n) => [n.id, n.label]));
    return { skills, label: (id: string) => names.get(id) ?? null };
  }, [q.data]);
}

interface HubUi {
  /** Artix's suggestion job, and the suggestions already accepted or refused. */
  job: number | null;
  dismissed: string[];
  setJob: (job: number | null) => void;
  dismiss: (s: LinkSuggestion) => void;
  /** A node to bring into view (and select) when the constellation opens. */
  reveal: string | null;
  setReveal: (key: string | null) => void;
  /** The idea open in the Lab. */
  lab: number | null;
  setLab: (id: number | null) => void;
}

export const suggestionKey = (s: LinkSuggestion) => [nodeKey(s.a), nodeKey(s.b)].sort().join("|");

export const useHubUi = create<HubUi>((set) => ({
  job: null,
  dismissed: [],
  setJob: (job) => set({ job, dismissed: [] }),
  dismiss: (s) => set((st) => ({ dismissed: [...st.dismissed, suggestionKey(s)] })),
  reveal: null,
  setReveal: (reveal) => set({ reveal }),
  lab: null,
  setLab: (lab) => set({ lab }),
}));

/** Opens a node on the constellation. */
export function showOnMap(key: string) {
  useHubUi.getState().setReveal(key);
  useUi.getState().setPage("constellation");
}

/** Opens an idea in the Lab. */
export function openInLab(id: number) {
  useHubUi.getState().setLab(id);
  useUi.getState().setPage("ideas");
}

/** Opens a HUB project's space (HUB › Projets), the way its list does (pref `hub.open`). */
export function openProject(qc: QueryClient, id: number) {
  const all = { ...(qc.getQueryData<Record<string, unknown>>(keys.prefs) ?? {}), "hub.open": id };
  qc.setQueryData(keys.prefs, all);
  void api.uiPrefsSet(all).catch(() => undefined);
  useUi.getState().setPage("hub");
}

/** The actions shared by Ideas, the constellation and the plan. */
export function useHubActions() {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const fail = (title: string) => (e: unknown) => {
    toast({ kind: "error", title, detail: asAppError(e).message });
    throw e;
  };
  const patchGraph = (fn: (g: HubGraph) => HubGraph) => qc.setQueryData<HubGraph>(GRAPH_KEY, (g) => (g ? fn(g) : g));
  return {
    /** A new idea (category guessed by rules when not chosen). */
    create: (title: string, extra: Partial<Idea> = {}) => api.hubIdeaSave({ title, category: extra.category ?? guessCategory(title), ...extra }).catch(fail(t("Idée non notée"))),
    save: (idea: Partial<Idea> & { title: string }) => api.hubIdeaSave(idea).catch(fail(t("Non enregistré"))),
    remove: async (idea: Idea) => {
      const gone = await api.hubIdeaDelete(idea.id).catch(fail(t("Idée non supprimée")));
      toast({ kind: "info", title: t("Idée supprimée"), detail: gone.idea.title, action: { label: t("Annuler"), run: () => void api.hubIdeaRestore(gone).catch(fail(t("Impossible de la remettre"))) } });
      return gone;
    },
    promote: async (idea: Idea, name: string | null) => {
      const p = await api.hubIdeaPromote(idea.id, name).catch(fail(t("Projet non créé")));
      toast({ kind: "ok", title: t("« {name} » est devenu un projet HUB", { name: p.name }), detail: t("L'idée reste, reliée à son projet."), action: { label: t("Ouvrir le projet"), run: () => openProject(qc, p.id) } });
      return p;
    },
    merge: async (ids: number[], name: string) => {
      const p = await api.hubIdeasMerge(ids, name).catch(fail(t("Fusion impossible")));
      toast({ kind: "ok", title: t("{n} idées fusionnées dans « {name} »", { n: ids.length, name: p.name }), action: { label: t("Ouvrir le projet"), run: () => openProject(qc, p.id) } });
      return p;
    },
    link: (a: NodeRef, b: NodeRef, origin: "user" | "suggested" = "user", reason = "") => api.hubLink(a, b, origin, reason).catch(fail(t("Lien non créé"))),
    unlink: async (id: number) => {
      const l = await api.hubUnlink(id).catch(fail(t("Lien non retiré")));
      toast({ kind: "info", title: t("Lien retiré"), action: { label: t("Annuler"), run: () => void api.hubLink(l.a, l.b, l.origin, l.reason).catch(fail(t("Impossible de le remettre"))) } });
    },
    group: (ids: number[], group: number | null) => api.hubIdeasGroup(ids, group).catch(fail(t("Groupe non changé"))),
    newGroup: (name: string, color: string) => api.hubGroupSave({ name, color: color as never }).catch(fail(t("Groupe non créé"))),
    deleteGroup: (id: number) => api.hubGroupDelete(id).catch(fail(t("Groupe non supprimé"))),
    /** Saves positions and keeps the cached graph in step (no refetch: the map shows them already). */
    place: async (places: NodePlace[]) => {
      if (!places.length) return;
      await api.hubPlace(places).catch(() => undefined);
      const at = new Map(places.map((p) => [`${p.kind}:${p.id}`, p]));
      patchGraph((g) => ({
        ...g,
        ideas: g.ideas.map((i) => {
          const p = at.get(`idea:${i.id}`);
          return p ? { ...i, x: p.x, y: p.y } : i;
        }),
        places: [...g.places.filter((p) => !at.has(`${p.kind}:${p.id}`)), ...places.filter((p) => p.kind !== "idea")],
      }));
    },
    fromCapture: (capture: number, category: IdeaCategory) => api.hubIdeaFromCapture(capture, category).catch(fail(t("Capture non envoyée vers HUB"))),
  };
}
