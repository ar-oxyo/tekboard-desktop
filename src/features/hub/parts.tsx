// Pieces shared by the parts of a HUB project's space: a text filled in place, the item
// actions (with the editor's proposals sent to the owner), the dossier export (Markdown or
// PDF, from the recorded data only) and the small Riso stamp printed when a milestone or a
// stage is reached.
import { useMutation } from "@tanstack/react-query";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { create } from "zustand";
import { Input } from "../../components/ui";
import { api, asAppError, type HubFacts, type HubItem, type HubProject } from "../../lib/api";
import { summaryMarkdown } from "../../lib/hub";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { propose, type HubOp } from "./collab";

/** A text the student fills in place; saved when leaving the field. */
export function FieldEditor({ label, hint, value, list: isList, disabled, onSave, autoFocus, rows = 2, after }: { label: string; hint: string; value: string; list?: boolean; disabled: boolean; onSave: (v: string) => void; autoFocus?: boolean; rows?: number; after?: React.ReactNode }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const commit = () => v !== value && onSave(v);
  return (
    <label className="flex flex-col gap-1">
      <span className="flex items-baseline gap-2 text-xs text-muted">
        <span title={hint}>{label}</span>
        {after}
      </span>
      {isList ? (
        <Input autoFocus={autoFocus} disabled={disabled} value={v} placeholder={hint} onChange={(e) => setV(e.target.value)} onBlur={commit} />
      ) : (
        <textarea autoFocus={autoFocus} disabled={disabled} rows={rows} className="field w-full resize-y rounded-(--btn-radius) border border-line bg-transparent p-2 text-sm text-fg disabled:opacity-70" value={v} placeholder={hint} onChange={(e) => setV(e.target.value)} onBlur={commit} />
      )}
    </label>
  );
}

export const fieldValue = (isList: boolean | undefined, v: string): string | string[] => (isList ? v.split(",").map((x) => x.trim()).filter(Boolean) : v);

export function useItemActions(project: HubProject, onChanged: () => void) {
  const toast = useUi((s) => s.toast);
  const fail = (title: string) => (e: unknown) => toast({ kind: "error", title, detail: asAppError(e).message });
  const add = useMutation({
    mutationFn: async (item: Partial<HubItem> & { kind: HubItem["kind"]; title: string }) => {
      if (project.role === "editor") return propose(project, { add: { kind: item.kind as "milestone", title: item.title, body: item.body, url: item.url, dueDay: item.dueDay } } as HubOp).then(() => null);
      return api.hubItemSave({ projectId: project.id, ...item });
    },
    onSuccess: (r) => (r ? onChanged() : toast({ kind: "info", title: t("Envoyé au propriétaire"), detail: t("Il s'applique dès que son TekBoard le reçoit.") })),
    onError: fail(t("Non ajouté")),
  });
  const update = useMutation({
    mutationFn: async (item: HubItem) => {
      if (project.role === "editor" && item.kind === "milestone") return propose(project, { toggle: { title: item.title, done: item.done } }).then(() => null);
      return api.hubItemSave(item);
    },
    onSuccess: (r) => r && onChanged(),
    onError: fail(t("Non modifié")),
  });
  const remove = useMutation({
    mutationFn: (item: HubItem) => api.hubItemDelete(item.id),
    onSuccess: (gone) => {
      onChanged();
      if (gone.kind !== "file") toast({ kind: "ok", title: t("Retiré : {x}", { x: gone.title }), action: { label: t("Annuler"), run: () => void api.hubItemSave({ ...gone, id: 0 }).then(onChanged) } });
    },
    onError: fail(t("Non retiré")),
  });
  return { add, update, remove, readOnly: project.role === "viewer", owner: project.role === "owner" };
}

const slugOf = (name: string) => name.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "projet-hub";

/** Writes the dossier (Markdown, or the same as a PDF) to a file the student picks. */
export async function exportDossier(p: HubProject, items: HubItem[], facts: HubFacts, as: "md" | "pdf"): Promise<string | null> {
  const path = await saveDialog({ title: t("Exporter le dossier"), defaultPath: `${slugOf(p.name)}.${as}`, filters: [as === "md" ? { name: "Markdown", extensions: ["md"] } : { name: "PDF", extensions: ["pdf"] }] });
  if (!path) return null;
  const md = summaryMarkdown(p, items, facts);
  return as === "md" ? api.hubExport(path, md) : api.hubExportPdf(path, md);
}

export function useExport(p: HubProject, items: HubItem[], facts: HubFacts) {
  const toast = useUi((s) => s.toast);
  return (as: "md" | "pdf") =>
    void exportDossier(p, items, facts, as).then(
      (path) => path && toast({ kind: "ok", title: t("Dossier exporté"), detail: path }),
      (e) => toast({ kind: "error", title: t("Export impossible"), detail: asAppError(e).message }),
    );
}

// ───────────────────────────── the stamp ─────────────────────────────

const motionOff = () => document.documentElement.dataset.motion === "off" || window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export const useStamp = create<{ stamp: { title: string; detail: string; at: number } | null; clear: () => void }>((set) => ({ stamp: null, clear: () => set({ stamp: null }) }));

/** A milestone or a stage was reached: a small Riso stamp, once. Nothing when animations are off. */
export function celebrate(title: string, detail: string) {
  if (motionOff()) return;
  useStamp.setState({ stamp: { title, detail, at: Date.now() } });
}

/** Where the stamp is printed (the project's header). */
export function StampLayer() {
  const stamp = useStamp((s) => s.stamp);
  const clear = useStamp((s) => s.clear);
  useEffect(() => {
    if (!stamp) return;
    const id = window.setTimeout(clear, 1900);
    return () => window.clearTimeout(id);
  }, [stamp, clear]);
  if (!stamp) return null;
  return (
    <div key={stamp.at} className="hub-stamp pointer-events-none absolute top-0 right-0 z-10" role="status" aria-live="polite">
      <span className="hub-stamp-pass" aria-hidden />
      <span className="hub-stamp-ink">
        <span className="text-xs font-medium">{stamp.title}</span>
        <span className="max-w-40 truncate text-2xs">{stamp.detail}</span>
      </span>
    </div>
  );
}
