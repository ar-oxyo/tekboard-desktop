// HUB → Projects: the student's HUB projects as a portfolio of generated covers, from the
// first idea to the presentation, the finished ones on their own shelf. A project is created
// with a name; the rest is added when it exists (HubDetail). Progress is shown as facts,
// credits as the student's own estimate, never an official figure. Light mode keeps rows.
import { useMutation, useQuery } from "@tanstack/react-query";
import { Check, Plus, Rocket, Users, X } from "lucide-react";
import { useState, type CSSProperties } from "react";
import { Detail, Hint, useLite } from "../../components/lite";
import { Button, cn, EmptyState, ErrorNote, IconButton, Input, Meter, PageHeader, Skeleton } from "../../components/ui";
import { api, asAppError, type HubFacts, type HubProject } from "../../lib/api";
import { usePref } from "../../lib/hooks";
import { creditTotals, stageIndex, stageLabel, text, WORK_STAGES } from "../../lib/hub";
import { locale, plural, t } from "../../lib/i18n";
import { fmtDur } from "../../lib/plan";
import { useUi } from "../../lib/store";
import { accept, useHubInvites } from "./collab";
import { HubDetail } from "./HubDetail";
import { Cover } from "../../components/print";

export const HUB_KEY = ["hub"] as const;

export default function HubPage() {
  const [open, setOpen] = usePref<number | null>("hub.open", null);
  const rows = useQuery({ queryKey: [...HUB_KEY, "list"], queryFn: api.hubList });
  const exists = open !== null && (rows.data?.some((r) => r.project.id === open) ?? true);
  if (open !== null && exists) return <HubDetail id={open} onBack={() => setOpen(null)} />;
  return <HubList rows={rows.data} loading={rows.isLoading} error={rows.error} onOpen={setOpen} />;
}

function HubList({ rows, loading, error, onOpen }: { rows?: Array<{ project: HubProject; facts: HubFacts }>; loading: boolean; error: unknown; onOpen: (id: number) => void }) {
  const toast = useUi((s) => s.toast);
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [showArchived, setShowArchived] = useState(false);
  const create = useMutation({
    mutationFn: () => api.hubSave({ name: name.trim() }),
    onSuccess: (p) => {
      setName("");
      setCreating(false);
      onOpen(p.id);
    },
    onError: (e) => toast({ kind: "error", title: t("Projet non créé"), detail: asAppError(e).message }),
  });
  const lite = useLite();
  const all = rows ?? [];
  const active = all.filter((r) => r.project.stage !== "archived");
  const archived = all.filter((r) => r.project.stage === "archived");
  // Furthest along first; then the most recently touched.
  const working = active.filter((r) => r.project.stage !== "done").sort((a, b) => stageIndex(b.project.stage) - stageIndex(a.project.stage) || b.project.updatedAt - a.project.updatedAt);
  const finished = active.filter((r) => r.project.stage === "done").sort((a, b) => b.project.updatedAt - a.project.updatedAt);
  return (
    <>
      <PageHeader
        title={t("Projet HUB")}
        subtitle={all.length ? plural(working.length, "{n} projet en cours", "{n} projets en cours") : undefined}
        actions={
          <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setCreating(true)}>
            {t("Nouveau projet")}
          </Button>
        }
      />
      <Invitations />
      {creating && (
        <form
          className="anim-fade mb-5 flex items-center gap-2 border-b border-line pb-4"
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) create.mutate();
          }}
        >
          <Input autoFocus className="max-w-md" placeholder={t("Nom du projet, même provisoire")} value={name} onChange={(e) => setName(e.target.value)} aria-label={t("Nom du projet")} />
          <Button type="submit" icon={<Check className="size-3.5" />} busy={create.isPending} disabled={!name.trim()} disabledReason={t("Donne-lui un nom")}>
            {t("Créer")}
          </Button>
          <IconButton label={t("Annuler")} onClick={() => setCreating(false)}>
            <X className="size-4" />
          </IconButton>
          <Hint className="ml-2">{t("Le reste (pitch, dépôt, équipe, crédits) s'ajoute quand tu l'as.")}</Hint>
        </form>
      )}
      {error ? (
        <ErrorNote title={t("Projets HUB illisibles")}>{asAppError(error).message}</ErrorNote>
      ) : loading ? (
        <Skeleton shape="covers" />
      ) : all.length === 0 && !creating ? (
        <EmptyState icon={<Rocket className="size-6" />} title={t("Aucun projet HUB")} action={<Button onClick={() => setCreating(true)}>{t("Créer un projet")}</Button>}>
          {t("Une idée suffit pour commencer : TekBoard t'accompagne jusqu'à la présentation.")}
        </EmptyState>
      ) : (
        <div className="flex flex-col gap-10">
          <Credits projects={all.map((r) => r.project)} />
          {working.length > 0 && <Shelf rows={working} lite={lite} onOpen={onOpen} />}
          {finished.length > 0 && (
            <section className="flex flex-col gap-3">
              <h2 className="text-sm font-medium">
                {t("Portfolio")} <span className="font-normal text-muted">· {plural(finished.length, "{n} projet terminé", "{n} projets terminés")}</span>
              </h2>
              <Shelf rows={finished} lite={lite} onOpen={onOpen} />
            </section>
          )}
          {archived.length > 0 && (
            <div>
              <button type="button" onClick={() => setShowArchived(!showArchived)} aria-expanded={showArchived} className="text-xs text-faint hover:text-muted">
                {plural(archived.length, "{n} projet archivé", "{n} projets archivés")}
              </button>
              {showArchived && (
                <div className="mt-3">
                  <Shelf rows={archived} lite onOpen={onOpen} />
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </>
  );
}

type Row = { project: HubProject; facts: HubFacts };

/** Projects as cover cards (rows in light mode). */
function Shelf({ rows, lite, onOpen }: { rows: Row[]; lite: boolean; onOpen: (id: number) => void }) {
  if (lite)
    return (
      <ul>
        {rows.map((r) => (
          <HubRow key={r.project.id} project={r.project} facts={r.facts} onOpen={() => onOpen(r.project.id)} />
        ))}
      </ul>
    );
  return (
    <ul className="grid grid-cols-1 gap-x-5 gap-y-7 @2xl:grid-cols-2 @5xl:grid-cols-3">
      {rows.map((r, n) => (
        <CoverCard key={r.project.id} rank={n} project={r.project} facts={r.facts} onOpen={() => onOpen(r.project.id)} />
      ))}
    </ul>
  );
}

const factsOf = (f: HubFacts, lite: boolean) =>
  [f.milestones > 0 ? t("{a}/{b} jalons", { a: f.milestonesDone, b: f.milestones }) : null, f.tasks > 0 && !lite ? t("{a}/{b} tâches", { a: f.tasksDone, b: f.tasks }) : null, f.minutesWorked > 0 ? t("{d} travaillées", { d: fmtDur(f.minutesWorked) }) : null].filter(Boolean) as string[];

/** One project in the portfolio: its print, its name, where it stands. */
function CoverCard({ project: p, facts: f, rank, onOpen }: { project: HubProject; facts: HubFacts; rank: number; onOpen: () => void }) {
  const step = stageIndex(p.stage);
  const facts = factsOf(f, false);
  const pitch = text(p, "pitch");
  return (
    <li className="item-in" style={{ "--i": rank } as CSSProperties}>
      <button type="button" onClick={onOpen} className="group lift flex w-full flex-col gap-2.5 text-left">
        <span className="relative block aspect-[16/10] w-full overflow-hidden rounded-sm border border-line group-hover:border-line-strong">
          <Cover bare seed={`project:${p.id}`} value={text(p, "cover")} className="size-full" />
          {p.owner && (
            <span className="absolute top-2 left-2 flex items-center gap-1 rounded-sm bg-surface px-1.5 py-0.5 text-2xs text-muted" title={p.role === "viewer" ? t("Partagé avec toi, en lecture seule") : t("Partagé avec toi")}>
              <Users className="size-3" />
              {p.ownerNick}
            </span>
          )}
        </span>
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="flex items-baseline gap-2">
            <span className="min-w-0 flex-1 truncate text-base font-medium" title={p.name}>{p.name}</span>
            {f.nextDue && p.stage !== "done" && (
              <span className="shrink-0 text-xs text-muted tabular-nums" title={f.nextMilestone ?? undefined}>
                {new Date(`${f.nextDue}T12:00`).toLocaleDateString(locale(), { day: "numeric", month: "short" })}
              </span>
            )}
          </span>
          <span className="line-clamp-2 min-h-[2lh] text-sm text-muted">{pitch || facts.join(" · ") || t("Rien d'autre pour l'instant")}</span>
          <span className="mt-1 flex items-center gap-3">
            <span className="text-xs text-muted">{stageLabel(p.stage)}</span>
            {/* Where the project stands among the stages: a position, not a percentage of work. */}
            <span className="flex gap-0.5" aria-hidden>
              {WORK_STAGES.map((s, i) => (
                <span key={s.id} className={cn("h-1 w-3 rounded-full", i <= step ? "bg-accent" : "bg-ink/10")} />
              ))}
            </span>
            {pitch && facts.length > 0 && <span className="ml-auto truncate text-xs text-faint">{facts.join(" · ")}</span>}
          </span>
        </span>
      </button>
    </li>
  );
}

/** One project as a row (light mode, archives): its stage on a small track, and the facts that matter now. */
function HubRow({ project: p, facts: f, onOpen }: { project: HubProject; facts: HubFacts; onOpen: () => void }) {
  const lite = useLite();
  const step = stageIndex(p.stage);
  const facts = factsOf(f, lite);
  const pitch = text(p, "pitch");
  return (
    <li>
      <button type="button" onClick={onOpen} className="group ink-row flex min-h-14 w-full items-center gap-4 border-b border-line px-2 py-2 text-left">
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-2">
            <span className="truncate text-sm font-medium">{p.name}</span>
            {p.owner && (
              <span className="flex shrink-0 items-center gap-1 text-2xs text-faint" title={p.role === "viewer" ? t("Partagé avec toi, en lecture seule") : t("Partagé avec toi")}>
                <Users className="size-3" />
                {p.ownerNick}
              </span>
            )}
          </span>
          <span className="block truncate text-xs text-muted">{pitch || facts.join(" · ") || t("Rien d'autre pour l'instant")}</span>
        </span>
        {!lite && facts.length > 0 && pitch && <span className="hidden shrink-0 text-xs text-faint @3xl:block">{facts.join(" · ")}</span>}
        {f.nextDue && (
          <span className="shrink-0 text-xs text-muted" title={f.nextMilestone ?? undefined}>
            {new Date(`${f.nextDue}T12:00`).toLocaleDateString(locale(), { day: "numeric", month: "short" })}
          </span>
        )}
        <span className="flex w-36 shrink-0 flex-col items-end gap-1">
          <span className="text-xs text-muted">{stageLabel(p.stage)}</span>
          <span className="flex gap-0.5" aria-hidden>
            {WORK_STAGES.map((s, i) => (
              <span key={s.id} className={cn("h-1 w-3 rounded-full", i <= step ? "bg-accent" : "bg-ink/10")} />
            ))}
          </span>
        </span>
      </button>
    </li>
  );
}

/** The HUB credits goal and the student's estimates added up, plainly labelled as such. */
function Credits({ projects }: { projects: HubProject[] }) {
  const [goal, setGoal] = usePref<number | null>("hub.creditsGoal", null);
  const [draft, setDraft] = useState("");
  const [editing, setEditing] = useState(false);
  const totals = creditTotals(projects);
  if (goal === null && totals.estimated === 0 && !editing) {
    return (
      <Detail>
        <button type="button" onClick={() => setEditing(true)} className="w-fit text-xs text-faint hover:text-muted">
          {t("Fixer un objectif de crédits HUB")}
        </button>
      </Detail>
    );
  }
  const save = () => {
    const n = Number(draft.replace(",", "."));
    setGoal(draft.trim() === "" ? null : Number.isFinite(n) && n >= 0 && n <= 60 ? n : goal);
    setEditing(false);
  };
  return (
    <section className="max-w-3xl">
      <div className="flex flex-wrap items-baseline gap-x-6 gap-y-2">
        <span className="text-sm">
          {t("Objectif HUB")}{" "}
          {editing ? (
            <Input autoFocus className="inline-block h-7 w-20" inputMode="decimal" value={draft} onChange={(e) => setDraft(e.target.value)} onBlur={save} onKeyDown={(e) => e.key === "Enter" && save()} aria-label={t("Objectif de crédits HUB")} />
          ) : (
            <button type="button" className="font-medium tabular-nums hover:text-accent-strong" onClick={() => (setDraft(goal?.toString() ?? ""), setEditing(true))} title={t("Changer l'objectif")}>
              {goal !== null ? plural(goal, "{n} crédit", "{n} crédits") : t("à fixer")}
            </button>
          )}
        </span>
        <span className="text-sm text-muted tabular-nums" title={`${t("Somme des fourchettes que tu as estimées : basse, au milieu, haute.")} ${t("Estimations personnelles : jamais une validation officielle. Les crédits obtenus restent ceux de MY Epitech.")}${totals.unestimated > 0 ? ` ${plural(totals.unestimated, "{n} projet sans estimation.", "{n} projets sans estimation.")}` : ""}`}>
          {t("Estimé : {lo} à {hi}", { lo: totals.low, hi: totals.high })}{totals.unestimated > 0 && <span className="text-faint"> · {t("{n} sans estimation", { n: totals.unestimated })}</span>}
          {totals.finished > 0 && <span className="text-faint"> · {t("{n} sur des projets terminés", { n: totals.finished })}</span>}
        </span>
      </div>
      {goal !== null && goal > 0 && <Meter className="mt-2" value={totals.likely} max={goal} label={t("Estimation probable par rapport à l'objectif")} />}
    </section>
  );
}

/** Invitations received from paired devices while TekBoard is open. */
function Invitations() {
  const invites = useHubInvites((s) => s.invites);
  const drop = useHubInvites((s) => s.drop);
  const toast = useUi((s) => s.toast);
  if (!invites.length) return null;
  return (
    <ul className="mb-6 flex flex-col gap-2">
      {invites.map((i) => (
        <li key={`${i.from}-${i.id}`} className="anim-rise flex flex-wrap items-center gap-3 rounded-(--radius-card) border border-line bg-surface px-4 py-3">
          <Users className="size-4 text-accent" />
          <span className="min-w-0 flex-1 text-sm">
            {t("{who} t'invite dans « {name} »", { who: i.owner, name: i.name })}
            <span className="ml-2 text-xs text-faint">{i.role === "editor" ? t("pour contribuer") : t("en lecture seule")}</span>
          </span>
          <Button size="sm" onClick={() => void accept(i).catch((e) => toast({ kind: "error", title: t("Invitation non acceptée"), detail: asAppError(e).message }))}>
            {t("Rejoindre")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => drop(i)}>
            {t("Ignorer")}
          </Button>
        </li>
      ))}
    </ul>
  );
}
