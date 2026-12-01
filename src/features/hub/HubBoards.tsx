// A HUB project's whiteboards: all the boards tied to `hub:<id>`, in the student's order,
// created blank or from a template (Brainstorming, Architecture, Design, User journey,
// Roadmap, Pitch), renamed and moved in place. They open in the usual editor.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, Check, PenTool, Pencil, Plus, X } from "lucide-react";
import { Fragment, useState } from "react";
import { Hint } from "../../components/lite";
import { Menu, MenuItem, MenuSeparator } from "../../components/Menu";
import { Button, EmptyState, ErrorNote, IconButton, Input, Spinner } from "../../components/ui";
import { api, asAppError, type BoardMeta, type HubProject } from "../../lib/api";
import { moveBoard, orderBoards, setPendingShapes, templateShapes, TEMPLATES, type TemplateId } from "../../lib/hubBoards";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { BoardGrid } from "../whiteboard/BoardsPage";

export function HubBoards({ project: p }: { project: HubProject }) {
  const key = `hub:${p.id}`;
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const boards = useQuery({ queryKey: ["boards", "hub", p.id], queryFn: () => api.boardList(key, null) });
  const [renaming, setRenaming] = useState<BoardMeta | null>(null);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const canEdit = p.role !== "viewer";
  const fail = (title: string) => (e: unknown) => toast({ kind: "error", title, detail: asAppError(e).message });
  const reload = () => void qc.invalidateQueries({ queryKey: ["boards"] });
  const create = async (tpl: TemplateId) => {
    setBusy(true);
    try {
      const label = TEMPLATES.find((x) => x.id === tpl)!.label;
      const b = await api.boardCreate(tpl === "blank" ? p.name : `${label} · ${p.name}`, key);
      setPendingShapes(b.id, templateShapes(tpl, p.name));
      useUi.getState().openBoard(b.id);
    } catch (e) {
      fail(t("Tableau non créé"))(e);
    } finally {
      setBusy(false);
    }
  };
  const move = async (b: BoardMeta, dir: -1 | 1) => {
    try {
      for (const m of moveBoard(boards.data ?? [], b.id, dir)) await api.boardSetPosition(m.id, m.position);
      reload();
    } catch (e) {
      fail(t("Non déplacé"))(e);
    }
  };
  const rename = async () => {
    if (!renaming || !name.trim()) return;
    try {
      await api.boardRename(renaming.id, name.trim());
      setRenaming(null);
      reload();
    } catch (e) {
      fail(t("Non renommé"))(e);
    }
  };
  const list = orderBoards(boards.data ?? []);
  const newMenu = (
    <Menu
      label={t("Nouveau tableau")}
      align="end"
      trigger={
        <Button size="sm" icon={<Plus className="size-3.5" />} busy={busy}>
          {t("Nouveau tableau")}
        </Button>
      }
    >
      {TEMPLATES.map((tpl, i) => (
        <Fragment key={tpl.id}>
          {i === 1 && <MenuSeparator />}
          <MenuItem icon={tpl.id === "blank" ? <PenTool className="size-3.5" /> : undefined} hint={tpl.hint} onSelect={() => void create(tpl.id)}>
            {tpl.label}
          </MenuItem>
        </Fragment>
      ))}
    </Menu>
  );
  return (
    <div className="flex max-w-6xl flex-col gap-4">
      <div className="flex flex-wrap items-center gap-3">
        <p className="min-w-0 flex-1 text-sm text-muted">{t("Les tableaux blancs du projet : schémas, maquettes, parcours. Un gabarit pose une première structure, tu la modifies librement.")}</p>
        {canEdit && newMenu}
      </div>
      {renaming && (
        <form
          className="anim-fade flex flex-wrap items-center gap-2 border-y border-line py-3"
          onSubmit={(e) => {
            e.preventDefault();
            void rename();
          }}
        >
          <span className="text-xs text-muted">{t("Renommer")}</span>
          <Input autoFocus className="h-8 max-w-sm flex-1" value={name} onChange={(e) => setName(e.target.value)} aria-label={t("Nouveau nom du tableau")} />
          <Button size="sm" type="submit" icon={<Check className="size-3.5" />} disabled={!name.trim()} disabledReason={t("Donne-lui un nom")}>
            {t("Renommer")}
          </Button>
          <IconButton label={t("Annuler")} onClick={() => setRenaming(null)}>
            <X className="size-4" />
          </IconButton>
        </form>
      )}
      {boards.error ? (
        <ErrorNote title={t("Tableaux illisibles")}>{asAppError(boards.error).message}</ErrorNote>
      ) : !boards.data ? (
        <div className="min-h-40">
          <Spinner />
        </div>
      ) : list.length === 0 ? (
        <EmptyState icon={<PenTool className="size-6" />} title={t("Aucun tableau pour ce projet")} action={canEdit ? newMenu : undefined}>
          {t("Commence par un brainstorming ou une architecture : le gabarit se place sur le tableau, tu le modifies ensuite.")}
        </EmptyState>
      ) : (
        <BoardGrid
          ordered
          boards={list}
          onOpen={(id) => useUi.getState().openBoard(id)}
          menu={
            canEdit
              ? (b) => {
                  const i = list.findIndex((x) => x.id === b.id);
                  return (
                    <>
                      <MenuItem icon={<Pencil className="size-3.5" />} onSelect={() => (setRenaming(b), setName(b.name))}>
                        {t("Renommer…")}
                      </MenuItem>
                      <MenuItem icon={<ArrowUp className="size-3.5" />} disabled={i === 0} onSelect={() => void move(b, -1)}>
                        {t("Avancer")}
                      </MenuItem>
                      <MenuItem icon={<ArrowDown className="size-3.5" />} disabled={i === list.length - 1} onSelect={() => void move(b, 1)}>
                        {t("Reculer")}
                      </MenuItem>
                    </>
                  );
                }
              : undefined
          }
        />
      )}
      {list.length > 1 && <Hint>{t("L'ordre est le tien : « Avancer » et « Reculer » dans le menu d'un tableau.")}</Hint>}
    </div>
  );
}
