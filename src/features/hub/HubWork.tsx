// A HUB project's organisation: milestones (reached ones are dated for the timeline), the
// project's planning tasks (`hub:<id>`) with sub-tasks, priorities and dependencies, and the
// time worked and planned. Tasks are ordinary planning tasks: placed, ticked and followed in
// the planning like any other; a dependency that would close a loop is refused by Rust.
import { useQueryClient } from "@tanstack/react-query";
import { CalendarCheck, ChevronRight, CornerDownRight, Link2, Lock, Plus, Trash2, X } from "lucide-react";
import { useState } from "react";
import { DateField } from "../../components/DateField";
import { Hint } from "../../components/lite";
import { Menu, MenuChoice, MenuItem, MenuLabel, MenuSeparator } from "../../components/Menu";
import { Select } from "../../components/Select";
import { Button, cn, DoneCheck, IconButton, Input, Section } from "../../components/ui";
import { api, asAppError, type HubFacts, type HubItem, type HubProject, type PlanState, type PlanTask } from "../../lib/api";
import { dependencyChoices, taskTree, type TaskNode } from "../../lib/hubWork";
import { locale, plural, t } from "../../lib/i18n";
import { fmtDur } from "../../lib/plan";
import { useUi } from "../../lib/store";
import { BulkPlanDialog } from "../planning/BulkPlan";
import { planKey, usePlanActions, usePlanData } from "../planning/usePlan";
import { celebrate, useItemActions } from "./parts";

const PRIORITY: Array<{ value: number; label: string }> = [
  { value: 3, label: t("Haute") },
  { value: 2, label: t("Moyenne") },
  { value: 1, label: t("Basse") },
  { value: 0, label: t("Aucune") },
];

export function HubWork({ project: p, items, facts, onChanged }: { project: HubProject; items: HubItem[]; facts: HubFacts; onChanged: () => void }) {
  return (
    <div className="grid max-w-5xl grid-cols-1 gap-10 @4xl:grid-cols-[minmax(0,5fr)_minmax(0,7fr)]">
      <Milestones project={p} items={items} facts={facts} onChanged={onChanged} />
      <Tasks project={p} />
      <Section title={t("Temps")} className="@4xl:col-span-2">
        <div className="flex flex-wrap items-center gap-x-8 gap-y-2 pt-3 text-sm">
          <span>{t("Travaillé")} <strong className="font-medium tabular-nums">{fmtDur(facts.minutesWorked)}</strong></span>
          <span>{t("Prévu")} <strong className="font-medium tabular-nums">{fmtDur(facts.minutesPlanned)}</strong></span>
          {p.estimateMin && <span className="text-muted">{t("sur une estimation de {d}", { d: fmtDur(p.estimateMin) })}</span>}
          <span className="flex-1" />
          <Button size="sm" variant="ghost" icon={<CalendarCheck className="size-3.5" />} onClick={() => useUi.getState().setPage("agenda")}>
            {t("Ouvrir le planning")}
          </Button>
        </div>
        <Hint className="mt-2">{t("Le temps travaillé vient de tes sessions de focus et des sessions du planning marquées faites, sur ce projet. Les jalons et les sessions se placent dans le planning.")}</Hint>
      </Section>
    </div>
  );
}

function Milestones({ project: p, items, facts, onChanged }: { project: HubProject; items: HubItem[]; facts: HubFacts; onChanged: () => void }) {
  const act = useItemActions(p, onChanged);
  const milestones = items.filter((i) => i.kind === "milestone");
  const members = items.filter((i) => i.kind === "member").map((m) => m.title);
  const [title, setTitle] = useState("");
  const [due, setDue] = useState("");
  const [who, setWho] = useState("");
  const toggle = (m: HubItem) => {
    if (act.readOnly) return;
    act.update.mutate({ ...m, done: !m.done }, { onSuccess: (r) => r && r.done && celebrate(t("Jalon atteint"), r.title) });
  };
  return (
    <Section title={t("Jalons")} meta={milestones.length ? t("{a}/{b} atteints", { a: facts.milestonesDone, b: facts.milestones }) : undefined}>
      <ul className="pt-1">
        {milestones.map((m) => (
          <li key={m.id} className="group flex min-h-10 items-center gap-2.5 border-b border-line py-1.5">
            <DoneCheck label={t("Atteint")} checked={m.done} onChange={() => toggle(m)} />
            <span className={cn("min-w-0 flex-1 truncate text-sm", m.done && "text-muted line-through decoration-ink/30")} title={m.title}>{m.title}</span>
            {m.assignee && <span className="shrink-0 text-xs text-faint">{m.assignee}</span>}
            {m.dueDay && <span className="shrink-0 text-xs text-muted tabular-nums">{new Date(`${m.dueDay}T12:00`).toLocaleDateString(locale(), { day: "numeric", month: "short" })}</span>}
            {act.owner && (
              <IconButton label={t("Retirer le jalon")} className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={() => act.remove.mutate(m)}>
                <Trash2 className="size-3.5" />
              </IconButton>
            )}
          </li>
        ))}
      </ul>
      {milestones.length === 0 && <Hint className="py-2">{t("Trois à six étapes concrètes : maquette, prototype, version testée, démo…")}</Hint>}
      {!act.readOnly && (
        <form
          className="mt-2 flex flex-wrap items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (!title.trim()) return;
            act.add.mutate({ kind: "milestone", title: title.trim(), dueDay: due || null, assignee: who || null }, { onSuccess: () => (setTitle(""), setDue(""), setWho("")) });
          }}
        >
          <Input className="h-8 min-w-36 flex-1" placeholder={t("Nouveau jalon")} value={title} onChange={(e) => setTitle(e.target.value)} aria-label={t("Nouveau jalon")} />
          <DateField optional className="h-8 w-32" value={due} onChange={setDue} aria-label={t("Date du jalon")} />
          {members.length > 0 && <Select size="sm" label={t("Responsable")} value={who} onChange={setWho} options={[{ value: "", label: t("Personne") }, ...members.map((m) => ({ value: m, label: m }))]} />}
          <Button size="sm" type="submit" icon={<Plus className="size-3.5" />} disabled={!title.trim()} disabledReason={t("Écris le jalon")}>
            {t("Ajouter")}
          </Button>
        </form>
      )}
    </Section>
  );
}

/** The project's tasks are planning tasks (key `hub:<id>`): added, ticked and planned like any other. */
function Tasks({ project: p }: { project: HubProject }) {
  const key = `hub:${p.id}`;
  const data = usePlanData();
  const act = usePlanActions();
  const [title, setTitle] = useState("");
  const [planning, setPlanning] = useState(false);
  const deps = data.state.deps ?? [];
  const tree = taskTree(data.state.tasks, deps, key);
  const all = tree.flatMap((n) => [n.task, ...n.subtasks]);
  const open = tree.filter((n) => n.task.doneAt === null);
  const toPlan = open.map((n) => n.task).filter((x) => !data.state.events.some((e) => e.taskId === x.id && e.end * 1000 > Date.now()));
  const canEdit = p.role !== "viewer";
  return (
    <Section
      title={t("Tâches")}
      meta={tree.length ? t("{a}/{b} faites", { a: tree.length - open.length, b: tree.length }) : undefined}
      action={
        toPlan.length > 0 && (
          <Button size="sm" variant="ghost" icon={<CalendarCheck className="size-3.5" />} onClick={() => setPlanning(true)}>
            {plural(toPlan.length, "Planifier {n} tâche", "Planifier {n} tâches")}
          </Button>
        )
      }
    >
      <ul className="pt-1">
        {tree.map((n) => (
          <TaskRow key={n.task.id} node={n} all={all} deps={deps} projectKey={key} canEdit={canEdit} onToggle={act.toggleTask} onSave={(x) => act.saveTask.mutate(x)} onRemove={(id) => act.removeTask.mutate(id)} />
        ))}
      </ul>
      {tree.length === 0 && <Hint className="py-2">{t("Les tâches vont dans ton planning : tu les places, les coches et les suis comme les autres. Une tâche peut avoir des sous-tâches et en attendre d'autres.")}</Hint>}
      {canEdit && (
        <form
          className="mt-2 flex items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (!title.trim()) return;
            act.saveTask.mutate({ title: title.trim(), project: key }, { onSuccess: () => setTitle("") });
          }}
        >
          <Input className="h-8 flex-1" placeholder={t("Nouvelle tâche")} value={title} onChange={(e) => setTitle(e.target.value)} aria-label={t("Nouvelle tâche")} />
          <Button size="sm" type="submit" icon={<Plus className="size-3.5" />} disabled={!title.trim()} disabledReason={t("Écris la tâche")}>
            {t("Ajouter")}
          </Button>
        </form>
      )}
      {planning && <BulkPlanDialog tasks={toPlan} projects={data.projects} onClose={() => setPlanning(false)} onApplied={() => undefined} />}
    </Section>
  );
}

function TaskRow({ node: n, all, deps, projectKey, canEdit, onToggle, onSave, onRemove }: { node: TaskNode; all: PlanTask[]; deps: NonNullable<PlanState["deps"]>; projectKey: string; canEdit: boolean; onToggle: (x: PlanTask) => void; onSave: (x: Partial<PlanTask> & { title: string }) => void; onRemove: (id: number) => void }) {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const [open, setOpen] = useState(false);
  const [sub, setSub] = useState("");
  const x = n.task;
  const done = x.doneAt !== null;
  const choices = dependencyChoices(x, all.filter((c) => c.parentId === null || c.parentId !== x.id), deps);
  const setDeps = (next: NonNullable<PlanState["deps"]>) => qc.setQueryData<PlanState>(planKey, (s) => (s ? { ...s, deps: next } : s));
  const depend = (on: PlanTask) =>
    void api.planTaskDepAdd(x.id, on.id).then(setDeps, (e) => toast({ kind: "error", title: t("Dépendance refusée"), detail: asAppError(e).message }));
  const undepend = (on: PlanTask) => void api.planTaskDepRemove(x.id, on.id).then(setDeps, (e) => toast({ kind: "error", title: t("Non modifié"), detail: asAppError(e).message }));
  const prio = PRIORITY.find((q) => q.value === x.priority) ?? PRIORITY[3];
  const subsDone = n.subtasks.filter((s) => s.doneAt !== null).length;
  return (
    <li className="border-b border-line">
      <div className="group flex min-h-10 items-center gap-2 py-1.5">
        <DoneCheck label={t("Fait")} checked={done} onChange={() => onToggle(x)} />
        {n.subtasks.length > 0 || canEdit ? (
          <IconButton label={open ? t("Replier les sous-tâches") : t("Sous-tâches")} onClick={() => setOpen(!open)} className="-mx-1">
            <ChevronRight className={cn("size-3.5 transition-transform duration-(--dur-fast)", open && "rotate-90")} />
          </IconButton>
        ) : null}
        <button type="button" className={cn("min-w-0 flex-1 truncate text-left text-sm", done && "text-muted line-through decoration-ink/30")} title={x.title} onClick={() => useUi.getState().editTask(x)}>
          {x.title}
        </button>
        {n.blockedBy.length > 0 && !done && (
          <span className="flex shrink-0 items-center gap-1 text-xs text-muted" title={t("En attente de : {list}", { list: n.blockedBy.map((b) => b.title).join(", ") })}>
            <Lock className="size-3" />
            {plural(n.blockedBy.length, "attend {n} tâche", "attend {n} tâches")}
          </span>
        )}
        {n.subtasks.length > 0 && <span className="shrink-0 text-xs text-faint tabular-nums">{subsDone}/{n.subtasks.length}</span>}
        {x.estimateMin !== null && <span className="shrink-0 text-xs text-faint">{fmtDur(x.estimateMin)}</span>}
        {canEdit ? (
          <Menu
            label={t("Priorité et dépendances de {x}", { x: x.title })}
            trigger={
              <button type="button" className={cn("h-6 shrink-0 rounded-sm px-1.5 text-2xs", x.priority === 3 ? "text-warn" : x.priority > 0 ? "text-muted" : "text-faint opacity-0 group-hover:opacity-100 focus-visible:opacity-100")} aria-label={t("Priorité : {p}", { p: prio.label })}>
                {x.priority > 0 ? prio.label : t("Priorité")}
              </button>
            }
          >
            <MenuLabel>{t("Priorité")}</MenuLabel>
            {PRIORITY.map((q) => (
              <MenuChoice key={q.value} checked={x.priority === q.value} onSelect={() => onSave({ ...x, priority: q.value })}>
                {q.label}
              </MenuChoice>
            ))}
            <MenuSeparator />
            <MenuLabel>{t("Attend")}</MenuLabel>
            {n.waitsFor.map((w) => (
              <MenuChoice key={w.id} checked onSelect={() => undepend(w)}>
                {w.title}
              </MenuChoice>
            ))}
            {choices.length === 0 && n.waitsFor.length === 0 && <MenuItem disabled>{t("Aucune autre tâche")}</MenuItem>}
            {choices.slice(0, 12).map((c) => (
              <MenuItem key={c.id} icon={<Link2 className="size-3.5" />} onSelect={() => depend(c)}>
                {c.title}
              </MenuItem>
            ))}
            <MenuSeparator />
            <MenuItem danger icon={<Trash2 className="size-3.5" />} onSelect={() => onRemove(x.id)}>
              {t("Supprimer la tâche")}
            </MenuItem>
          </Menu>
        ) : (
          x.priority > 0 && <span className="shrink-0 text-2xs text-muted">{prio.label}</span>
        )}
      </div>
      {open && (
        <div className="anim-fade pb-2 pl-8">
          <ul>
            {n.subtasks.map((s) => (
              <li key={s.id} className="group flex min-h-8 items-center gap-2">
                <CornerDownRight className="size-3 shrink-0 text-faint" />
                <DoneCheck label={t("Fait")} checked={s.doneAt !== null} onChange={() => onToggle(s)} />
                <span className={cn("min-w-0 flex-1 truncate text-sm", s.doneAt !== null && "text-muted line-through decoration-ink/30")} title={s.title}>{s.title}</span>
                {canEdit && (
                  <IconButton label={t("Retirer la sous-tâche")} className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={() => onRemove(s.id)}>
                    <X className="size-3.5" />
                  </IconButton>
                )}
              </li>
            ))}
          </ul>
          {canEdit && (
            <form
              className="mt-1 flex items-center gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                if (!sub.trim()) return;
                onSave({ title: sub.trim(), project: projectKey, parentId: x.id });
                setSub("");
              }}
            >
              <Input className="h-7 flex-1 text-sm" placeholder={t("Nouvelle sous-tâche")} value={sub} onChange={(e) => setSub(e.target.value)} aria-label={t("Nouvelle sous-tâche de {x}", { x: x.title })} />
              <IconButton label={t("Ajouter la sous-tâche")} type="submit" disabled={!sub.trim()}>
                <Plus className="size-3.5" />
              </IconButton>
            </form>
          )}
        </div>
      )}
    </li>
  );
}
