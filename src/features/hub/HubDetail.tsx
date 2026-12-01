// One HUB project's space: what it is (overview: cover, DNA, what is still to say, the facts
// and the project's story), how the work is organised (milestones, tasks with sub-tasks and
// dependencies), its whiteboards, what it rests on (repository, links, files), what was
// decided (journal), how it will be presented (Pitch Studio) and who works on it (team).
// A new project shows its name and one card to fill: nothing is imposed.
import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ArrowLeft, Check, Download, ExternalLink, FileText, FolderGit2, Image as ImageIcon, Lightbulb, Link2, Plus, RefreshCw, Sparkles, Trash2, Users, X } from "lucide-react";
import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import { Detail, Hint, useLite } from "../../components/lite";
import { Menu, MenuItem, MenuSeparator } from "../../components/Menu";
import { ProjectPicker } from "../../components/ProjectPicker";
import { Select } from "../../components/Select";
import { Button, cn, Dot, EmptyState, ErrorNote, IconButton, Input, Notice, Section, Skeleton, Spinner } from "../../components/ui";
import { api, asAppError, type HubFacts, type HubFieldProposal, type HubItem, type HubProject, type HubStage } from "../../lib/api";
import { CONNECT_KEY } from "../../lib/connect";
import { coverOf, coverValue, INK_PAIRS, PATTERNS, type CoverChoice } from "../../lib/cover";
import { timeAgo } from "../../lib/format";
import { DNA_FIELDS, INTAKE, list, nextIntake, nextSteps, stageIndex, stageLabel, TEXT_FIELDS, text, timeline, WORK_STAGES, type HubTab, type Intake } from "../../lib/hub";
import { locale, plural, t } from "../../lib/i18n";
import { useJob } from "../../lib/jobs";
import { fmtDur } from "../../lib/plan";
import { projectProgress } from "../../lib/progress";
import { useUi } from "../../lib/store";
import { broadcast, invite, refresh } from "./collab";
import { HubBoards } from "./HubBoards";
import { HubWork } from "./HubWork";
import { CoverArt } from "../../components/print";
import { celebrate, FieldEditor, fieldValue, StampLayer, useExport, useItemActions } from "./parts";

const PitchStudio = lazy(() => import("./PitchStudio"));

const TABS: Array<[HubTab, string]> = [
  ["overview", t("Aperçu")],
  ["work", t("Organisation")],
  ["boards", t("Tableaux")],
  ["resources", t("Ressources")],
  ["journal", t("Journal")],
  ["pitch", t("Pitch Studio")],
  ["team", t("Équipe")],
];

export function HubDetail({ id, onBack }: { id: number; onBack: () => void }) {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const lite = useLite();
  const detail = useQuery({ queryKey: ["hub", "detail", id], queryFn: () => api.hubGet(id) });
  const [tab, setTab] = useState<HubTab>("overview");
  const [picking, setPicking] = useState(false);
  const p = detail.data?.project;
  const items = useMemo(() => detail.data?.items ?? [], [detail.data]);
  const facts = detail.data?.facts;
  const owner = p?.role === "owner";
  // My changes reach the members that are online; an editor's go to the owner's device.
  const save = useMutation({
    mutationFn: (patch: Partial<HubProject>) => api.hubSave({ ...p!, ...patch }),
    onSuccess: (saved, patch) => {
      qc.setQueryData(["hub", "detail", id], (d: typeof detail.data) => (d ? { ...d, project: saved } : d));
      void qc.invalidateQueries({ queryKey: ["hub", "detail", id] });
      if (patch.stage && p && stageIndex(patch.stage) > stageIndex(p.stage) && patch.stage !== "archived") celebrate(t("Nouvelle étape"), stageLabel(patch.stage));
      if (owner && (facts?.members ?? 0) > 0) void broadcast(id);
    },
    onError: (e) => toast({ kind: "error", title: t("Non enregistré"), detail: asAppError(e).message }),
  });
  const afterItems = () => {
    if (owner && (facts?.members ?? 0) > 0) void broadcast(id);
  };
  if (detail.isLoading) return <Skeleton count={4} />;
  if (detail.error || !p || !facts) return <ErrorNote title={t("Projet introuvable")}>{detail.error ? asAppError(detail.error).message : ""}</ErrorNote>;
  const steps = nextSteps(p, items, facts);
  const seed = `project:${p.id}`;
  return (
    <div className="flex flex-col gap-6">
      <header className="relative flex flex-col gap-3">
        <StampLayer />
        <div className="flex items-start gap-3">
          <IconButton label={t("Tous les projets HUB")} onClick={onBack} className="mt-1">
            <ArrowLeft className="size-4" />
          </IconButton>
          {!lite && (
            <button type="button" disabled={!owner} onClick={() => setPicking(!picking)} aria-expanded={picking} title={owner ? t("Changer la couverture") : undefined} className={cn("hub-cover-btn h-14 w-22 shrink-0 overflow-hidden rounded-sm border border-line", owner && "hover:border-line-strong")}>
              <CoverArt seed={seed} choice={coverOf(text(p, "cover"), seed)} w={88} h={56} />
            </button>
          )}
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <div className="flex items-center gap-2">
              <NameField value={p.name} disabled={!owner} onSave={(name) => save.mutate({ name })} />
              {p.owner && (
                <span className="flex shrink-0 items-center gap-1 text-xs text-faint">
                  <Users className="size-3.5" />
                  {t("de {who}", { who: p.ownerNick ?? "?" })} · {p.role === "editor" ? t("contributeur") : t("lecture seule")}
                </span>
              )}
              <span className="flex-1" />
              <ProjectMenu project={p} items={items} facts={facts} onDeleted={onBack} onArchive={(stage) => save.mutate({ stage })} />
            </div>
            {text(p, "pitch") && <p className="truncate px-1 text-sm text-muted">{text(p, "pitch")}</p>}
          </div>
        </div>
        {picking && owner && <CoverPicker seed={seed} value={text(p, "cover")} onPick={(c) => save.mutate({ fields: { ...p.fields, cover: c ?? "" } })} onClose={() => setPicking(false)} />}
        <StageTrack stage={p.stage} disabled={!owner} onPick={(stage) => save.mutate({ stage })} />
        <FactsLine facts={facts} />
      </header>
      {steps.length > 0 && (
        <ul className="flex flex-col gap-1">
          {steps.slice(0, 1).map((s) => (
            <li key={s.id}>
              <button type="button" onClick={() => setTab(s.tab)} className="flex items-center gap-2 text-sm text-muted hover:text-fg">
                <Lightbulb className="size-3.5 shrink-0 text-accent" />
                {s.text}
              </button>
            </li>
          ))}
        </ul>
      )}
      <div role="tablist" aria-label={t("Parties du projet")} className="flex flex-wrap gap-x-4 border-b border-line">
        {TABS.map(([tid, label]) => (
          <button key={tid} type="button" role="tab" aria-selected={tab === tid} onClick={() => setTab(tid)} className={cn("-mb-px h-9 shrink-0 border-b-2 text-sm transition-colors duration-(--dur-fast)", tab === tid ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg")}>
            {label}
            {!lite && tid === "journal" && facts.journal > 0 && <span className="ml-1.5 font-mono text-2xs text-faint">{facts.journal}</span>}
            {!lite && tid === "team" && facts.members > 0 && <span className="ml-1.5 font-mono text-2xs text-faint">{facts.members}</span>}
          </button>
        ))}
      </div>
      <div key={tab} className="anim-fade">
        {tab === "overview" && <Overview project={p} items={items} facts={facts} onSave={(patch) => save.mutate(patch)} onTab={setTab} />}
        {tab === "work" && <HubWork project={p} items={items} facts={facts} onChanged={afterItems} />}
        {tab === "boards" && <HubBoards project={p} />}
        {tab === "resources" && <Resources project={p} items={items} onSave={(patch) => save.mutate(patch)} onChanged={afterItems} />}
        {tab === "journal" && <Journal project={p} items={items} onChanged={afterItems} />}
        {tab === "pitch" && (
          <Suspense fallback={<div className="min-h-96"><Spinner /></div>}>
            <PitchStudio project={p} items={items} facts={facts} onSave={(patch) => save.mutate(patch)} />
          </Suspense>
        )}
        {tab === "team" && <Team project={p} items={items} onChanged={afterItems} />}
      </div>
    </div>
  );
}

function NameField({ value, disabled, onSave }: { value: string; disabled: boolean; onSave: (v: string) => void }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  if (disabled) return <h1 className="display truncate text-xl font-medium">{value}</h1>;
  return (
    <input
      className="display min-w-0 flex-1 truncate rounded-(--btn-radius) bg-transparent px-1 text-xl font-medium outline-none hover:bg-ink/4 focus:bg-ink/5"
      value={v}
      aria-label={t("Nom du projet")}
      onChange={(e) => setV(e.target.value)}
      onBlur={() => v.trim() && v.trim() !== value && onSave(v.trim())}
      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
    />
  );
}

/** The generated cover: four patterns, five pairs of inks, or the project's own. */
function CoverPicker({ seed, value, onPick, onClose }: { seed: string; value: string; onPick: (v: string | null) => void; onClose: () => void }) {
  const current = coverOf(value, seed);
  const chosen = value !== "";
  const tile = (c: CoverChoice, label: string, on: boolean) => (
    <button key={coverValue(c) + label} type="button" aria-pressed={on} title={label} onClick={() => onPick(coverValue(c))} className={cn("flex flex-col items-center gap-1 rounded-sm p-1 text-2xs text-muted hover:text-fg", on && "bg-accent-soft text-accent-strong")}>
      <span className="block h-10 w-16 overflow-hidden rounded-sm border border-line">
        <CoverArt seed={seed} choice={c} w={64} h={40} />
      </span>
      {label}
    </button>
  );
  return (
    <div className="anim-fade flex flex-wrap items-start gap-x-8 gap-y-3 border-y border-line py-3">
      <div className="flex flex-col gap-1">
        <span className="text-xs text-muted">{t("Motif")}</span>
        <div className="flex flex-wrap gap-1">{PATTERNS.map((pt) => tile({ ...current, pattern: pt.id }, pt.label, chosen && current.pattern === pt.id))}</div>
      </div>
      <div className="flex flex-col gap-1">
        <span className="text-xs text-muted">{t("Encres")}</span>
        <div className="flex flex-wrap gap-1">{INK_PAIRS.map((ink) => tile({ ...current, inks: ink.id }, ink.label, chosen && current.inks === ink.id))}</div>
      </div>
      <span className="flex-1" />
      <div className="flex items-center gap-1 self-center">
        {chosen && (
          <Button size="sm" variant="ghost" onClick={() => onPick(null)} title={t("Le motif et les encres tirés du projet")}>
            {t("Par défaut")}
          </Button>
        )}
        <IconButton label={t("Fermer")} onClick={onClose}>
          <X className="size-4" />
        </IconButton>
      </div>
    </div>
  );
}

/** The eight working stages (Archived is in the menu): where the project is, a click moves it, in any order. */
/** Where the project stands: a printed track of segments (a click moves it), the current stage named above. */
function StageTrack({ stage, disabled, onPick }: { stage: HubStage; disabled: boolean; onPick: (s: HubStage) => void }) {
  const current = stageIndex(stage);
  const now = WORK_STAGES.find((s) => s.id === stage);
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-baseline gap-2 text-sm">
        <span className="font-medium">{stage === "archived" ? t("Archivé") : (now?.label ?? "")}</span>
        {now && <span className="truncate text-xs text-faint">{now.hint}</span>}
      </div>
      <div role="radiogroup" aria-label={t("Maturité du projet")} className="flex max-w-xl gap-1">
        {WORK_STAGES.map((s, i) => (
          <button
            key={s.id}
            type="button"
            role="radio"
            aria-checked={stage === s.id}
            aria-label={s.label}
            disabled={disabled}
            title={`${s.label} : ${s.hint}`}
            onClick={() => stage !== s.id && onPick(s.id)}
            className="group flex h-5 flex-1 items-center disabled:cursor-default"
          >
            <span className={cn("h-1.5 w-full rounded-full transition-colors duration-(--dur-base)", i <= current && stage !== "archived" ? "bg-accent" : "bg-ink/10 group-enabled:group-hover:bg-ink/20")} />
          </button>
        ))}
      </div>
    </div>
  );
}

function FactsLine({ facts: f }: { facts: HubFacts }) {
  // Progress from what is counted (tasks, else milestones); time stays in words, never a bar.
  const progress = projectProgress({ manualPct: null, tasks: f.tasks > 0 ? { done: f.tasksDone, total: f.tasks } : null, milestones: { done: f.milestonesDone, total: f.milestones } });
  const parts = [
    progress && `${progress.pct} %`,
    f.milestones > 0 && t("{a}/{b} jalons atteints", { a: f.milestonesDone, b: f.milestones }),
    f.tasks > 0 && t("{a}/{b} tâches faites", { a: f.tasksDone, b: f.tasks }),
    f.minutesWorked > 0 && t("{d} travaillées", { d: fmtDur(f.minutesWorked) }),
    f.minutesPlanned > 0 && t("{d} prévues", { d: fmtDur(f.minutesPlanned) }),
    f.nextDue && t("prochain jalon : {m}, {d}", { m: f.nextMilestone ?? "", d: new Date(`${f.nextDue}T12:00`).toLocaleDateString(locale(), { day: "numeric", month: "short" }) }),
  ].filter(Boolean);
  if (!parts.length) return null;
  return (
    <div className="flex flex-col gap-1.5">
      <p className="text-sm text-muted" title={progress ? t("Avancement : {p} %, {s}", { p: progress.pct, s: progress.label }) : undefined}>{parts.join(" · ")}</p>
    </div>
  );
}

function ProjectMenu({ project: p, items, facts, onDeleted, onArchive }: { project: HubProject; items: HubItem[]; facts: HubFacts; onDeleted: () => void; onArchive: (s: HubStage) => void }) {
  const toast = useUi((s) => s.toast);
  const exportAs = useExport(p, items, facts);
  const [confirm, setConfirm] = useState(false);
  const del = useMutation({ mutationFn: () => api.hubDelete(p.id), onSuccess: () => (toast({ kind: "ok", title: p.owner ? t("Copie retirée de cet ordinateur") : t("Projet supprimé") }), onDeleted()) });
  return (
    <>
      <Menu label={t("Actions du projet")}>
        <MenuItem icon={<Download className="size-4" />} onSelect={() => exportAs("md")}>
          {t("Exporter le dossier (.md)…")}
        </MenuItem>
        <MenuItem icon={<FileText className="size-4" />} onSelect={() => exportAs("pdf")}>
          {t("Exporter le dossier (.pdf)…")}
        </MenuItem>
        {p.owner && (
          <MenuItem icon={<RefreshCw className="size-4" />} onSelect={() => void refresh(p).then((ok) => toast(ok ? { kind: "info", title: t("Demandé au propriétaire") } : { kind: "error", title: t("Propriétaire injoignable"), detail: t("Son TekBoard doit être ouvert, Connect activé, sur le même réseau.") }))}>
            {t("Actualiser depuis le propriétaire")}
          </MenuItem>
        )}
        {p.role === "owner" && (
          <MenuItem onSelect={() => onArchive(p.stage === "archived" ? "done" : "archived")}>{p.stage === "archived" ? t("Sortir des archives") : t("Archiver")}</MenuItem>
        )}
        <MenuSeparator />
        <MenuItem danger icon={<Trash2 className="size-4" />} onSelect={() => setConfirm(true)}>
          {p.owner ? t("Retirer cette copie…") : t("Supprimer le projet…")}
        </MenuItem>
      </Menu>
      {confirm && (
        <div className="fixed inset-x-0 bottom-6 z-40 mx-auto flex w-fit items-center gap-2 rounded-(--radius-card) border border-danger/30 bg-surface px-4 py-2.5 shadow-lg">
          <span className="text-sm text-danger">{p.owner ? t("Retirer la copie partagée de cet ordinateur ?") : t("Supprimer « {n} », ses jalons, liens, fichiers et journal ? Les tâches et sessions du planning restent.", { n: p.name })}</span>
          <Button size="sm" variant="danger" busy={del.isPending} onClick={() => del.mutate()}>
            {t("Supprimer")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setConfirm(false)}>
            {t("Garder")}
          </Button>
        </div>
      )}
    </>
  );
}

// ───────────────────────────── overview ─────────────────────────────

function Overview({ project: p, items, facts, onSave, onTab }: { project: HubProject; items: HubItem[]; facts: HubFacts; onSave: (patch: Partial<HubProject>) => void; onTab: (t: HubTab) => void }) {
  const owner = p.role === "owner";
  const lite = useLite();
  const setField = (key: string, isList: boolean | undefined, v: string) => onSave({ fields: { ...p.fields, [key]: fieldValue(isList, v) } });
  const filled = TEXT_FIELDS.filter((f) => text(p, f.key));
  return (
    <div className="grid max-w-5xl grid-cols-1 gap-x-12 gap-y-10 @4xl:grid-cols-[minmax(0,1fr)_260px]">
      <div className="flex min-w-0 flex-col gap-8">
        {owner && <IntakeCard project={p} items={items} onSave={setField} onPatch={onSave} onTab={onTab} />}
        {owner && <Structure project={p} onSave={setField} />}
        <Dna project={p} owner={owner} onSave={setField} />
        <div className="flex flex-col gap-4">
          <FieldEditor label={t("Pitch")} hint={t("Le projet en une ou deux phrases.")} value={text(p, "pitch")} disabled={!owner} onSave={(v) => setField("pitch", false, v)} />
          {filled.map((f) => (
            <FieldEditor key={f.key} label={f.label} hint={f.hint} value={f.list ? list(p, f.key).join(", ") : text(p, f.key)} list={f.list} disabled={!owner} onSave={(v) => setField(f.key, f.list, v)} />
          ))}
        </div>
        {!lite && <Timeline project={p} items={items} />}
      </div>
      <aside className="flex flex-col gap-6">
        <KeyFacts project={p} items={items} facts={facts} onTab={onTab} />
        <Estimate label={t("Crédits estimés")} hint={t("Ta propre estimation (de… à…), jamais une validation officielle.")} min={p.creditsMin} max={p.creditsMax} disabled={!owner} onSave={(creditsMin, creditsMax) => onSave({ creditsMin, creditsMax })} />
        <TimeEstimate value={p.estimateMin} disabled={!owner} onSave={(estimateMin) => onSave({ estimateMin })} />
        {lite && <Timeline project={p} items={items} />}
      </aside>
    </div>
  );
}

/** "À préciser": one optional card at a time, in the order things usually come. */
function IntakeCard({ project: p, items, onSave, onPatch, onTab }: { project: HubProject; items: HubItem[]; onSave: (key: string, isList: boolean | undefined, v: string) => void; onPatch: (patch: Partial<HubProject>) => void; onTab: (t: HubTab) => void }) {
  const [skipped, setSkipped] = useState<Set<string>>(new Set());
  const [draft, setDraft] = useState("");
  const next = nextIntake(p, items, skipped);
  if (!next) return null;
  const c: Intake = next.card;
  const inline = !!c.field || c.id === "time" || c.id === "credits";
  const skip = () => (setSkipped(new Set([...skipped, c.id])), setDraft(""));
  const numbers = (draft.match(/\d+(?:[.,]\d+)?/g) ?? []).map((x) => Number(x.replace(",", ".")));
  const valid = c.field ? draft.trim() !== "" : c.id === "time" ? numbers.length === 1 && numbers[0] > 0 && numbers[0] <= 2000 : numbers.length >= 1 && numbers.length <= 2 && numbers.every((n) => n <= 60);
  const submit = () => {
    if (!valid) return;
    if (c.field) onSave(c.field.key, c.field.list, draft.trim());
    else if (c.id === "time") onPatch({ estimateMin: Math.round(numbers[0] * 60) });
    else onPatch({ creditsMin: Math.min(...numbers), creditsMax: Math.max(...numbers) });
    setDraft("");
  };
  const placeholder = c.field?.list ? t("Séparées par des virgules") : c.id === "time" ? t("En heures, par exemple 40") : c.id === "credits" ? t("Par exemple 2 à 4") : t("Quelques mots suffisent");
  return (
    <section aria-label={t("À préciser")} className="flex flex-col gap-2 border-y border-line py-4">
      <p className="flex items-baseline gap-2 text-xs text-muted">
        <span>{t("À préciser")}</span>
        <span className="text-faint">· {c.label}</span>
        <span className="flex-1" />
        <span className="text-faint tabular-nums" title={t("Ce qui reste à dire sur le projet, tout est facultatif")}>{plural(next.left, "{n} restante", "{n} restantes")}</span>
      </p>
      <p className="text-base text-fg">{c.question}</p>
      {inline ? (
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            submit();
          }}
        >
          <Input key={c.id} autoFocus={skipped.size > 0} inputMode={c.field ? undefined : "decimal"} className="h-9 min-w-48 flex-1" value={draft} onChange={(e) => setDraft(e.target.value)} aria-label={c.question} placeholder={placeholder} />
          <Button type="submit" size="sm" icon={<Check className="size-3.5" />} disabled={!valid} disabledReason={c.field ? t("Écris quelque chose, ou passe") : t("Un nombre suffit, ou passe")}>
            {t("Garder")}
          </Button>
          <Button size="sm" variant="ghost" onClick={skip}>
            {t("Plus tard")}
          </Button>
        </form>
      ) : (
        <div className="flex items-center gap-2">
          <Button size="sm" onClick={() => onTab(c.tab!)}>
            {t("Ouvrir {tab}", { tab: TABS.find(([id]) => id === c.tab)?.[1] ?? "" })}
          </Button>
          <Button size="sm" variant="ghost" onClick={skip}>
            {t("Plus tard")}
          </Button>
        </div>
      )}
      {c.id === "credits" && <Hint>{t("Ta propre estimation, jamais une validation officielle.")}</Hint>}
    </section>
  );
}

const PROPOSAL_LABEL = (key: string) => [...INTAKE.map((i) => (i.field ? { key: i.field.key, label: i.label } : null)), ...DNA_FIELDS, { key: "pitch30", label: t("Pitch de 30 secondes") }, { key: "value", label: t("Valeur") }].find((x) => x?.key === key)?.label ?? key;
const LIST_KEYS = new Set(["technologies", "features"]);

/** "Structurer avec Artix": proposals field by field, each accepted or left. */
function Structure({ project: p, onSave }: { project: HubProject; onSave: (key: string, isList: boolean | undefined, v: string) => void }) {
  const toast = useUi((s) => s.toast);
  const [job, setJob] = useState<number | null>(null);
  const [done, setDone] = useState<Set<string>>(new Set());
  const view = useJob(job);
  const proposals = ((view.data?.summary as { structure?: { fields?: HubFieldProposal[] } } | undefined)?.structure?.fields ?? []).filter((f) => !done.has(f.key));
  const running = view.data?.status === "running";
  const start = async () => {
    try {
      setDone(new Set());
      setJob(await api.hubStructure(p.id));
    } catch (e) {
      toast({ kind: "error", title: t("Artix n'est pas disponible"), detail: asAppError(e).message });
    }
  };
  const failed = view.data && view.data.status !== "running" && view.data.status !== "success";
  return (
    <section className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-3">
        <Button size="sm" icon={<Sparkles className="size-3.5" />} busy={running} onClick={() => void start()}>
          {t("Structurer avec Artix")}
        </Button>
        <Detail>
          <span className="text-xs text-faint">{t("Artix propose des textes à partir de ce que tu as écrit, champ par champ. Rien n'est gardé sans ton accord.")}</span>
        </Detail>
      </div>
      {failed && <ErrorNote title={t("Pas de proposition")}>{String((view.data?.summary as { error?: string } | undefined)?.error ?? t("Artix n'a pas pu répondre."))}</ErrorNote>}
      {job !== null && view.data?.status === "success" && proposals.length === 0 && done.size === 0 && <Hint>{t("Artix n'a rien à proposer de plus avec ce qui est écrit.")}</Hint>}
      {proposals.length > 0 && (
        <ul className="flex flex-col">
          {proposals.map((f) => (
            <li key={f.key} className="flex flex-col gap-1.5 border-b border-line py-3">
              <p className="flex items-center gap-2 text-xs text-muted">
                <Sparkles className="size-3 text-accent" />
                {PROPOSAL_LABEL(f.key)}
                {f.why && <span className="truncate text-faint" title={f.why}>· {f.why}</span>}
              </p>
              <p className="text-sm whitespace-pre-wrap text-fg">{f.value}</p>
              <div className="flex gap-2">
                <Button size="sm" icon={<Check className="size-3.5" />} onClick={() => (onSave(f.key, LIST_KEYS.has(f.key), f.value), setDone(new Set([...done, f.key])))}>
                  {text(p, f.key) ? t("Remplacer") : t("Garder")}
                </Button>
                <Button size="sm" variant="ghost" onClick={() => setDone(new Set([...done, f.key]))}>
                  {t("Laisser")}
                </Button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** The Project DNA: ambition, audience, values. Three short statements, printed large once written. */
function Dna({ project: p, owner, onSave }: { project: HubProject; owner: boolean; onSave: (key: string, isList: boolean | undefined, v: string) => void }) {
  const [editing, setEditing] = useState<string | null>(null);
  const any = DNA_FIELDS.some((f) => text(p, f.key));
  if (!any && !owner) return null;
  return (
    <section aria-label={t("ADN du projet")} className="flex flex-col gap-3">
      <h2 className="text-sm font-medium">{t("ADN du projet")}</h2>
      <dl className="grid grid-cols-1 gap-x-8 gap-y-4 @3xl:grid-cols-3">
        {DNA_FIELDS.map((f) => {
          const v = text(p, f.key);
          return (
            <div key={f.key} className="flex min-w-0 flex-col gap-1">
              <dt className="text-xs text-muted">{f.label}</dt>
              {editing === f.key ? (
                <dd>
                  <textarea autoFocus rows={3} defaultValue={v} placeholder={f.hint} aria-label={f.label} className="field w-full resize-y rounded-(--btn-radius) border border-line bg-transparent p-2 text-sm" onBlur={(e) => (e.target.value !== v && onSave(f.key, false, e.target.value), setEditing(null))} />
                </dd>
              ) : v ? (
                <dd>
                  <button type="button" disabled={!owner} onClick={() => setEditing(f.key)} className="text-left text-base leading-snug text-fg enabled:hover:text-accent-strong">
                    {v}
                  </button>
                </dd>
              ) : (
                <dd>
                  <button type="button" onClick={() => setEditing(f.key)} className="text-left text-sm text-faint hover:text-muted">
                    {f.hint}
                  </button>
                </dd>
              )}
            </div>
          );
        })}
      </dl>
    </section>
  );
}

/** Next milestones, members, time worked, key links: what matters now, on the side. */
function KeyFacts({ project: p, items, facts, onTab }: { project: HubProject; items: HubItem[]; facts: HubFacts; onTab: (t: HubTab) => void }) {
  const soon = items.filter((i) => i.kind === "milestone" && !i.done && i.dueDay).sort((a, b) => a.dueDay!.localeCompare(b.dueDay!)).slice(0, 3);
  const members = items.filter((i) => i.kind === "member");
  const links = items.filter((i) => i.kind === "link").slice(0, 3);
  const day = (d: string) => new Date(`${d}T12:00`).toLocaleDateString(locale(), { day: "numeric", month: "short" });
  return (
    <div className="flex flex-col gap-5 text-sm">
      <div className="flex flex-col gap-1">
        <span className="text-xs text-muted">{t("Échéances")}</span>
        {soon.length ? (
          soon.map((m) => (
            <span key={m.id} className="flex items-baseline gap-2">
              <span className="w-14 shrink-0 text-xs text-muted tabular-nums">{day(m.dueDay!)}</span>
              <span className="min-w-0 truncate">{m.title}</span>
            </span>
          ))
        ) : (
          <button type="button" onClick={() => onTab("work")} className="w-fit text-left text-xs text-faint hover:text-muted">
            {t("Aucune date : ajoute des jalons datés")}
          </button>
        )}
      </div>
      <div className="flex flex-col gap-1">
        <span className="text-xs text-muted">{t("Temps investi")}</span>
        <span>
          <strong className="font-medium tabular-nums">{fmtDur(facts.minutesWorked)}</strong>
          {p.estimateMin ? <span className="text-muted"> {t("sur {d} estimées", { d: fmtDur(p.estimateMin) })}</span> : null}
        </span>
      </div>
      <div className="flex flex-col gap-1">
        <span className="text-xs text-muted">{t("Membres")}</span>
        <span className={cn(!members.length && "text-faint")}>{members.length ? members.map((m) => m.title).join(", ") : p.owner ? (p.ownerNick ?? "?") : t("Toi seul pour l'instant")}</span>
      </div>
      {links.length > 0 && (
        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted">{t("Ressources clés")}</span>
          {links.map((l) => (
            <button key={l.id} type="button" className="flex min-w-0 items-center gap-1.5 text-left hover:text-accent-strong" title={l.url ?? undefined} onClick={() => void api.hubOpenLink(p.id, l.id)}>
              <Link2 className="size-3.5 shrink-0 text-faint" />
              <span className="truncate">{l.title}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** The project's story, generated from what was recorded. */
function Timeline({ project: p, items }: { project: HubProject; items: HubItem[] }) {
  const entries = timeline(p, items);
  const label: Record<string, string> = { created: t("Création"), stage: t("Étape"), milestone: t("Jalon atteint"), due: t("Jalon prévu"), decision: t("Décision"), file: t("Fichier") };
  const date = (s: number) => new Date(s * 1000).toLocaleDateString(locale(), { day: "numeric", month: "short" });
  return (
    <section aria-label={t("Frise du projet")} className="flex flex-col gap-3">
      <h2 className="text-sm font-medium">{t("Frise du projet")}</h2>
      <ol className="hub-tl flex flex-col gap-2.5">
        {entries.map((e, i) => (
          <li key={`${e.kind}-${e.at}-${i}`} className="grid grid-cols-[0.6875rem_4.5rem_minmax(0,1fr)] items-baseline gap-x-3 text-sm">
            <span aria-hidden className={cn("relative top-px size-2.75 rounded-full border-2 border-fg bg-bg", e.ahead ? "border-muted" : e.kind === "decision" || e.kind === "file" ? "" : "bg-fg")} />
            <span className="text-xs text-muted tabular-nums">{date(e.at)}</span>
            <span className={cn("min-w-0 truncate", e.ahead && "text-muted")} title={e.title}>
              <span className="mr-2 text-xs text-faint">{label[e.kind]}</span>
              {e.title}
            </span>
          </li>
        ))}
      </ol>
      {entries.length === 1 && <Hint>{t("La frise se remplit toute seule : étapes, jalons atteints, décisions et fichiers y prennent leur place.")}</Hint>}
    </section>
  );
}

const num = (s: string) => {
  const n = Number(s.replace(",", "."));
  return s.trim() === "" || !Number.isFinite(n) ? null : n;
};

function Estimate({ label, hint, min, max, disabled, onSave }: { label: string; hint: string; min: number | null; max: number | null; disabled: boolean; onSave: (min: number | null, max: number | null) => void }) {
  const [a, setA] = useState(min?.toString() ?? "");
  const [b, setB] = useState(max?.toString() ?? "");
  useEffect(() => (setA(min?.toString() ?? ""), setB(max?.toString() ?? "")), [min, max]);
  const commit = () => (num(a) !== min || num(b) !== max) && onSave(num(a), num(b));
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-muted">{label}</span>
      <div className="flex items-center gap-1.5">
        <Input className="h-8 w-16" inputMode="decimal" disabled={disabled} value={a} onChange={(e) => setA(e.target.value)} onBlur={commit} aria-label={t("Au moins")} placeholder="2" />
        <span className="text-xs text-faint">{t("à")}</span>
        <Input className="h-8 w-16" inputMode="decimal" disabled={disabled} value={b} onChange={(e) => setB(e.target.value)} onBlur={commit} aria-label={t("Au plus")} placeholder="4" />
      </div>
      <Hint>{hint}</Hint>
    </div>
  );
}

function TimeEstimate({ value, disabled, onSave }: { value: number | null; disabled: boolean; onSave: (v: number | null) => void }) {
  const [v, setV] = useState(value ? String(Math.round(value / 60)) : "");
  useEffect(() => setV(value ? String(Math.round(value / 60)) : ""), [value]);
  return (
    <label className="flex flex-col gap-1">
      <span className="text-xs text-muted">{t("Temps estimé (heures)")}</span>
      <Input className="h-8 w-24" inputMode="numeric" disabled={disabled} value={v} onChange={(e) => setV(e.target.value)} onBlur={() => onSave(num(v) !== null ? Math.round(num(v)! * 60) : null)} placeholder="40" />
    </label>
  );
}

// ───────────────────────────── resources ─────────────────────────────

function Resources({ project: p, items, onSave, onChanged }: { project: HubProject; items: HubItem[]; onSave: (patch: Partial<HubProject>) => void; onChanged: () => void }) {
  const act = useItemActions(p, onChanged);
  const toast = useUi((s) => s.toast);
  const links = items.filter((i) => i.kind === "link");
  const files = items.filter((i) => i.kind === "file");
  const [title, setTitle] = useState("");
  const [url, setUrl] = useState("");
  const [remote, setRemote] = useState(p.repoUrl ?? "");
  useEffect(() => setRemote(p.repoUrl ?? ""), [p.repoUrl]);
  const addFile = async () => {
    const path = await openDialog({ multiple: false, title: t("Ajouter un fichier au projet"), filters: [{ name: t("Images, PDF, présentations, documents"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "pdf", "pptx", "odp", "key", "md", "txt", "docx", "odt", "zip"] }] });
    if (typeof path !== "string") return;
    try {
      await api.hubFileAdd(p.id, path);
      onChanged();
    } catch (e) {
      toast({ kind: "error", title: t("Fichier non ajouté"), detail: asAppError(e).message });
    }
  };
  return (
    <div className="grid max-w-5xl grid-cols-1 gap-10 @4xl:grid-cols-2">
      <Section title={t("Dépôt")} meta={t("facultatif")} className="@4xl:col-span-2">
        <div className="grid grid-cols-1 gap-4 pt-3 @3xl:grid-cols-2">
          <div className="flex flex-col gap-1">
            <span className="text-xs text-muted">{t("Dépôt sur cet ordinateur")}</span>
            {act.owner ? <ProjectPicker value={p.repoPath} onChange={(repoPath) => onSave({ repoPath })} includeNone noneLabel={t("Aucun pour l'instant")} /> : <span className="text-sm text-faint">{t("Seul le propriétaire le relie.")}</span>}
          </div>
          <label className="flex flex-col gap-1">
            <span className="text-xs text-muted">{t("Dépôt en ligne (GitHub…)")}</span>
            <span className="flex items-center gap-1.5">
              <Input className="h-8 flex-1" disabled={!act.owner} placeholder="https://github.com/…" value={remote} onChange={(e) => setRemote(e.target.value)} onBlur={() => remote.trim() !== (p.repoUrl ?? "") && onSave({ repoUrl: remote.trim() || null })} />
              {p.repoUrl && (
                <IconButton label={t("Ouvrir dans le navigateur")} onClick={() => void api.hubOpenLink(p.id, null)}>
                  <ExternalLink className="size-3.5" />
                </IconButton>
              )}
            </span>
          </label>
        </div>
        {p.repoPath ? <RepoActivity id={p.id} path={p.repoPath} /> : <Hint className="mt-2">{t("Pas encore de dépôt : c'est normal au début. Relie-le quand le code existe.")}</Hint>}
      </Section>
      <Section title={t("Liens")}>
        <ul className="pt-1">
          {links.map((l) => (
            <li key={l.id} className="group flex min-h-9 items-center gap-2 border-b border-line py-1">
              <Link2 className="size-3.5 shrink-0 text-faint" />
              <button type="button" className="min-w-0 flex-1 truncate text-left text-sm hover:text-accent-strong" title={l.url ?? undefined} onClick={() => void api.hubOpenLink(p.id, l.id)}>
                {l.title}
              </button>
              {act.owner && (
                <IconButton label={t("Retirer le lien")} className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={() => act.remove.mutate(l)}>
                  <Trash2 className="size-3.5" />
                </IconButton>
              )}
            </li>
          ))}
        </ul>
        {links.length === 0 && <Hint className="py-2">{t("Maquettes, documentation, articles : ce que tu rouvres souvent.")}</Hint>}
        {!act.readOnly && (
          <form
            className="mt-2 flex flex-wrap items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (!url.trim()) return;
              act.add.mutate({ kind: "link", title: title.trim() || url.trim(), url: url.trim() }, { onSuccess: () => (setTitle(""), setUrl("")) });
            }}
          >
            <Input className="h-8 w-36" placeholder={t("Titre")} value={title} onChange={(e) => setTitle(e.target.value)} aria-label={t("Titre du lien")} />
            <Input className="h-8 min-w-40 flex-1" placeholder="https://…" value={url} onChange={(e) => setUrl(e.target.value)} aria-label={t("Adresse")} />
            <Button size="sm" type="submit" icon={<Plus className="size-3.5" />} disabled={!url.trim()} disabledReason={t("Colle une adresse")}>
              {t("Ajouter")}
            </Button>
          </form>
        )}
      </Section>
      <Section
        title={t("Fichiers")}
        meta={t("captures, présentations, documents")}
        action={
          act.owner && (
            <Button size="sm" variant="ghost" icon={<Plus className="size-3.5" />} onClick={() => void addFile()}>
              {t("Ajouter un fichier")}
            </Button>
          )
        }
      >
        {files.length === 0 ? (
          <Hint className="py-2">{t("Une copie est gardée avec le projet (sauvegardée avec tes données) ; l'original ne bouge pas.")}</Hint>
        ) : (
          <ul className="grid grid-cols-2 gap-3 pt-3 @3xl:grid-cols-3">
            {files.map((f) => (
              <FileTile key={f.id} item={f} canRemove={act.owner} onRemove={() => act.remove.mutate(f)} />
            ))}
          </ul>
        )}
      </Section>
    </div>
  );
}

function RepoActivity({ id, path }: { id: number; path: string }) {
  const repo = useQuery({ queryKey: ["hub", "repo", id], queryFn: () => api.hubRepo(id) });
  const lite = useLite();
  if (repo.isLoading) return <p className="mt-3"><Spinner /></p>;
  if (repo.error) return <ErrorNote>{asAppError(repo.error).message}</ErrorNote>;
  const r = repo.data;
  if (!r) return null;
  return (
    <div className="mt-4">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
        <span className="flex items-center gap-1.5">
          <FolderGit2 className="size-3.5 text-faint" />
          {r.branch ?? t("HEAD détachée")}
        </span>
        <Dot tone={r.dirty ? "warn" : "ok"}>{r.dirty ? t("modifications en cours") : t("propre")}</Dot>
        <span className="text-muted">{plural(r.week, "{n} commit cette semaine", "{n} commits cette semaine")}</span>
        {(r.ahead > 0 || r.behind > 0) && <span className="text-muted">{t("{a} à pousser, {b} à récupérer", { a: r.ahead, b: r.behind })}</span>}
        <span className="flex-1" />
        <Button size="sm" variant="ghost" onClick={() => void api.openIde(path)}>{t("Ouvrir dans l'IDE")}</Button>
        <Button size="sm" variant="ghost" onClick={() => useUi.getState().openSheet(path)}>{t("Fiche du dépôt")}</Button>
      </div>
      {!lite && r.commits.length > 0 && (
        <ul className="mt-2">
          {r.commits.slice(0, 5).map((c) => (
            <li key={c.hash} className="flex items-center gap-3 py-1 text-xs">
              <span className="font-mono text-faint">{c.hash.slice(0, 7)}</span>
              <span className="min-w-0 flex-1 truncate">{c.subject}</span>
              <span className="shrink-0 text-faint">{timeAgo(Math.floor(Date.parse(c.date) / 1000))}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function FileTile({ item, canRemove, onRemove }: { item: HubItem; canRemove: boolean; onRemove: () => void }) {
  const image = /\.(png|jpe?g|webp|gif)$/i.test(item.path ?? item.title);
  const preview = useQuery({ queryKey: ["hub", "file", item.id], queryFn: () => api.hubFilePreview(item.id), enabled: image, staleTime: Infinity });
  return (
    <li className="group relative">
      <button type="button" onClick={() => void api.hubFileOpen(item.id)} className="lift flex w-full flex-col gap-1.5 text-left" title={t("Ouvrir")}>
        <span className="flex aspect-video w-full items-center justify-center overflow-hidden rounded-md border border-line bg-well">
          {preview.data ? <img src={preview.data} alt="" className="size-full object-cover" /> : image ? <ImageIcon className="size-5 text-faint" /> : <FileText className="size-5 text-faint" />}
        </span>
        <span className="truncate text-xs">{item.title}</span>
      </button>
      {canRemove && (
        <IconButton label={t("Retirer le fichier")} className="absolute top-1 right-1 bg-surface opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={onRemove}>
          <Trash2 className="size-3.5" />
        </IconButton>
      )}
    </li>
  );
}

// ───────────────────────────── journal ─────────────────────────────

/** The devlog and the decisions, newest first, grouped by day; a filter shows the decisions alone. */
function Journal({ project: p, items, onChanged }: { project: HubProject; items: HubItem[]; onChanged: () => void }) {
  const act = useItemActions(p, onChanged);
  const all = items.filter((i) => i.kind === "log" || i.kind === "decision").sort((a, b) => b.createdAt - a.createdAt);
  const [only, setOnly] = useState<"all" | "decision">("all");
  const entries = only === "all" ? all : all.filter((e) => e.kind === "decision");
  const [kind, setKind] = useState<"log" | "decision">("log");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const days = new Map<string, HubItem[]>();
  for (const e of entries) {
    const d = new Date(e.createdAt * 1000).toLocaleDateString(locale(), { weekday: "long", day: "numeric", month: "long" });
    days.set(d, [...(days.get(d) ?? []), e]);
  }
  const decisions = all.filter((e) => e.kind === "decision").length;
  return (
    <div className="grid max-w-5xl grid-cols-1 gap-10 @4xl:grid-cols-[minmax(0,1fr)_300px]">
      <div className="min-w-0">
        {all.length > 0 && decisions > 0 && (
          <div role="radiogroup" aria-label={t("Afficher")} className="mb-4 flex gap-1">
            {([["all", t("Tout")], ["decision", plural(decisions, "{n} décision", "{n} décisions")]] as const).map(([k, label]) => (
              <button key={k} type="button" role="radio" aria-checked={only === k} onClick={() => setOnly(k)} className={cn("h-7 rounded-(--btn-radius) px-2.5 text-xs", only === k ? "bg-ink/7 font-medium text-fg" : "text-muted hover:text-fg")}>
                {label}
              </button>
            ))}
          </div>
        )}
        {entries.length === 0 ? (
          <EmptyState title={t("Journal vide")}>{t("Une ligne par séance de travail suffit : c'est ce qui permet de raconter le projet à la fin.")}</EmptyState>
        ) : (
          <div className="flex flex-col gap-6">
            {[...days].map(([d, list]) => (
              <section key={d}>
                <h3 className="mb-1 text-xs text-faint first-letter:uppercase">{d}</h3>
                <ul>
                  {list.map((e) => (
                    <li key={e.id} className="group border-b border-line py-2.5">
                      <p className="flex items-baseline gap-2 text-sm">
                        {e.kind === "decision" && <span className="shrink-0 rounded-sm bg-accent-soft px-1.5 text-2xs font-medium text-accent-strong">{t("Décision")}</span>}
                        <span className="min-w-0 flex-1">{e.title}</span>
                        <span className="shrink-0 text-xs text-faint">{e.author ? `${e.author} · ` : ""}{timeAgo(e.createdAt)}</span>
                        {act.owner && (
                          <IconButton label={t("Retirer l'entrée")} className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100" onClick={() => act.remove.mutate(e)}>
                            <Trash2 className="size-3.5" />
                          </IconButton>
                        )}
                      </p>
                      {e.body && <p className="mt-1 text-sm whitespace-pre-wrap text-muted">{e.body}</p>}
                    </li>
                  ))}
                </ul>
              </section>
            ))}
          </div>
        )}
      </div>
      {!act.readOnly && (
        <form
          className="flex flex-col gap-2 @4xl:sticky @4xl:top-4 @4xl:self-start"
          onSubmit={(e) => {
            e.preventDefault();
            if (!title.trim()) return;
            act.add.mutate({ kind, title: title.trim(), body: body.trim() }, { onSuccess: () => (setTitle(""), setBody("")) });
          }}
        >
          <div role="radiogroup" aria-label={t("Type d'entrée")} className="flex gap-1">
            {([["log", t("Devlog")], ["decision", t("Décision technique")]] as const).map(([k, label]) => (
              <button key={k} type="button" role="radio" aria-checked={kind === k} onClick={() => setKind(k)} className={cn("h-7 rounded-(--btn-radius) px-2.5 text-xs", kind === k ? "bg-ink/7 font-medium text-fg" : "text-muted hover:text-fg")}>
                {label}
              </button>
            ))}
          </div>
          <Input placeholder={kind === "log" ? t("Ce qui a avancé aujourd'hui") : t("La décision, en une ligne (ex. : SQLite plutôt que PostgreSQL)")} value={title} onChange={(e) => setTitle(e.target.value)} aria-label={t("Titre de l'entrée")} />
          <textarea className="field min-h-20 w-full rounded-(--btn-radius) border border-line bg-transparent p-2 text-sm" placeholder={kind === "log" ? t("Détails, blocages, prochaine étape (facultatif)") : t("Pourquoi, et ce qui a été écarté (facultatif)")} value={body} onChange={(e) => setBody(e.target.value)} aria-label={t("Détails")} />
          <Button size="sm" type="submit" className="w-fit" icon={<Plus className="size-3.5" />} disabled={!title.trim()} disabledReason={t("Écris l'entrée")}>
            {t("Ajouter au journal")}
          </Button>
        </form>
      )}
    </div>
  );
}

// ───────────────────────────── team ─────────────────────────────

function Team({ project: p, items, onChanged }: { project: HubProject; items: HubItem[]; onChanged: () => void }) {
  const toast = useUi((s) => s.toast);
  const act = useItemActions(p, onChanged);
  const connect = useQuery({ queryKey: CONNECT_KEY, queryFn: api.connectState, enabled: p.role === "owner" });
  const members = items.filter((i) => i.kind === "member");
  const [fp, setFp] = useState("");
  const [role, setRole] = useState<"editor" | "viewer">("editor");
  const candidates = (connect.data?.peers ?? []).filter((x) => x.trusted && !x.blocked && !members.some((m) => m.url === x.fp));
  const send = useMutation({
    mutationFn: () => {
      const peer = candidates.find((x) => x.fp === fp)!;
      return invite(p, peer.fp, peer.profile.nick || peer.short, role);
    },
    onSuccess: () => {
      setFp("");
      onChanged();
      toast({ kind: "ok", title: t("Invitation envoyée"), detail: t("La personne la voit dans Projet HUB dès que son TekBoard est ouvert.") });
    },
    onError: (e) => toast({ kind: "error", title: t("Invitation non envoyée"), detail: asAppError(e).message }),
  });
  if (p.role !== "owner") {
    return (
      <div className="max-w-2xl space-y-3 text-sm">
        <p>{t("Projet de {who}. Ton rôle : {r}.", { who: p.ownerNick ?? "?", r: p.role === "editor" ? t("contributeur (jalons, liens, journal)") : t("lecture seule") })}</p>
        <p className="text-muted">{plural(members.length, "{n} membre", "{n} membres")}{members.length ? ` : ${members.map((m) => m.title).join(", ")}` : ""}</p>
        <Hint>{t("Les changements arrivent quand le TekBoard du propriétaire est ouvert, sur le même réseau. « Actualiser » les redemande.")}</Hint>
      </div>
    );
  }
  return (
    <div className="max-w-3xl">
      <Section title={t("Membres")}>
        {members.length === 0 ? (
          <Hint className="py-3">{t("Seul toi pour l'instant.")}</Hint>
        ) : (
          <ul className="pt-1">
            {members.map((m) => (
              <li key={m.id} className="flex min-h-10 items-center gap-3 border-b border-line py-1.5">
                <span className="min-w-0 flex-1 truncate text-sm">{m.title}</span>
                <Select<string> size="sm" label={t("Rôle de {n}", { n: m.title })} value={m.role ?? "viewer"} onChange={(r) => act.update.mutate({ ...m, role: r as "editor" })} options={[{ value: "editor", label: t("Contributeur") }, { value: "viewer", label: t("Lecture seule") }]} />
                <IconButton label={t("Retirer {n} du projet", { n: m.title })} onClick={() => act.remove.mutate(m)}>
                  <Trash2 className="size-3.5" />
                </IconButton>
              </li>
            ))}
          </ul>
        )}
      </Section>
      <Section title={t("Inviter")} className="mt-8">
        {!connect.data?.enabled ? (
          <Notice tone="info" action={<Button size="sm" variant="ghost" onClick={() => useUi.getState().setPage("connect")}>{t("Ouvrir Connect")}</Button>}>
            {t("L'invitation passe par TekBoard Connect, entre ordinateurs du même réseau : active-le d'abord.")}
          </Notice>
        ) : candidates.length === 0 ? (
          <Notice tone="info" action={<Button size="sm" variant="ghost" onClick={() => useUi.getState().setPage("connect")}>{t("Ajouter une personne")}</Button>}>
            {t("Associe d'abord la personne dans Connect (code à 6 chiffres) : seules les personnes associées peuvent être invitées.")}
          </Notice>
        ) : (
          <div className="flex flex-wrap items-center gap-2 pt-3">
            <Select<string> size="sm" label={t("Personne")} value={fp} onChange={setFp} options={[{ value: "", label: t("Choisir une personne") }, ...candidates.map((c) => ({ value: c.fp, label: c.profile.nick || c.short, hint: c.online ? t("en ligne") : t("hors ligne") }))]} />
            <Select<"editor" | "viewer"> size="sm" label={t("Rôle")} value={role} onChange={setRole} options={[{ value: "editor", label: t("Contributeur") }, { value: "viewer", label: t("Lecture seule") }]} />
            <Button size="sm" busy={send.isPending} disabled={!fp} disabledReason={t("Choisis une personne")} onClick={() => send.mutate()}>
              {t("Inviter")}
            </Button>
          </div>
        )}
        <Hint className="mt-3">{t("Ton ordinateur fait référence : il vérifie le rôle de chacun avant d'appliquer un changement. Les chemins de tes fichiers et ton dépôt local ne sont jamais envoyés.")}</Hint>
      </Section>
    </div>
  );
}

