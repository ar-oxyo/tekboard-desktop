// Planning › Activités disponibles: the sessions MY Epitech lists for the student's modules over
// the next three weeks, as a list by day (not a grid), with seats, state and room. Reading works in
// every build. Registering, leaving, slots and pre-registrations come with `my-write` (the Release
// since 1.6.0): each goes through a preview and a confirmation (features/myepitech/WriteDialog).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarCheck, CalendarSearch, ChevronDown, RefreshCw, TriangleAlert } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useLite } from "../../components/lite";
import { Select } from "../../components/Select";
import { Button, cn, Dot, EmptyState, ErrorNote, IconButton, Meter, Notice, Spinner, Tag } from "../../components/ui";
import { api, asAppError, type MyActivity, type MyActivityKind, type MySlot, type MyWriteAction, type MyWriteOutcome, type MyWritePreview } from "../../lib/api";
import { dayLabel, facets, groupByDay, hours, kindLabel, NO_FILTERS, relative, rowAction, seatsText, slotMeta, stateMeta, togglePreferred, closesText, type ActivityFilters } from "../../lib/activities";
import { useChannel } from "../../lib/channel";
import { useNow, usePref } from "../../lib/hooks";
import { plural, t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { MY_WRITE_STATUS, useMyWrite } from "../myepitech/MyWritePanel";
import { PreregDialog, WriteDialog } from "../myepitech/WriteDialog";
import { JournalView, PreregView } from "./Preregs";

export const ACTIVITIES = ["my-activities"] as const;
type Tab = "list" | "prereg" | "journal";

/** Whether this build can write to MY Epitech, and whether the switch is on. */
export function useWriteAccess() {
  const compiled = useChannel().data?.features.includes("my-write") ?? false;
  const status = useMyWrite();
  const s = compiled ? status.data : undefined;
  return { compiled, enabled: !!s?.enabled, armed: !!s?.armed, status: s };
}

export function ActivitiesView() {
  const access = useWriteAccess();
  const [tab, setTab] = useState<Tab>(() => {
    const v = useUi.getState().planView;
    return v === "prereg" || v === "journal" ? v : "list";
  });
  useEffect(() => {
    if (useUi.getState().planView) useUi.setState({ planView: null });
  }, []);
  const preregs = useQuery({
    queryKey: ["my-prereg"],
    queryFn: api.myPreregList,
    enabled: access.compiled,
    refetchInterval: 30_000,
  });
  const active = preregs.data?.items.filter((p) => ["waiting", "available", "registering", "full"].includes(p.state)).length ?? 0;
  const tabs: Array<[Tab, string]> = access.compiled
    ? [
        ["list", t("Séances")],
        ["prereg", t("Préinscriptions")],
        ["journal", t("Journal")],
      ]
    : [["list", t("Séances")]];

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {tabs.length > 1 && (
        <div role="tablist" className="flex shrink-0 gap-5 border-b border-ink/6 px-6">
          {tabs.map(([id, text]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={tab === id}
              onClick={() => setTab(id)}
              className={cn("-mb-px flex h-10 items-center gap-1.5 border-b-2 text-sm transition-colors duration-150", tab === id ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg")}
            >
              {text}
              {id === "prereg" && active > 0 && <span className="text-xs text-faint tabular-nums">{active}</span>}
            </button>
          ))}
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-4xl flex-col gap-6 px-6 py-5">
          {tab === "list" && <SessionList access={access} onPrereg={() => setTab("prereg")} />}
          {tab === "prereg" && <PreregView status={preregs.data} loading={preregs.isPending} error={preregs.error} />}
          {tab === "journal" && <JournalView />}
        </div>
      </div>
    </div>
  );
}

type Access = ReturnType<typeof useWriteAccess>;

function SessionList({ access, onPrereg }: { access: Access; onPrereg: () => void }) {
  const qc = useQueryClient();
  const nowDate = useNow(30_000);
  const lite = useLite();
  const toast = useUi((s) => s.toast);
  // Read again on opening when older than two minutes (the backend decides; never a write).
  const list = useQuery({
    queryKey: [...ACTIVITIES, "refresh"],
    queryFn: () => api.myActivities(true),
    staleTime: 60_000,
  });
  const [filters, setFilters] = usePref<ActivityFilters>("plan.activityFilters", NO_FILTERS);
  const f = { ...NO_FILTERS, ...filters };
  const all = list.data?.activities ?? [];
  const { modules, kinds } = useMemo(() => facets(all), [all]);
  const groups = useMemo(() => groupByDay(all, f), [all, f]);
  const shown = groups.reduce((n, g) => n + g.items.length, 0);
  const [open, setOpen] = useState<number | null>(null);
  const [preview, setPreview] = useState<MyWritePreview | null>(null);
  const [outcome, setOutcome] = useState<MyWriteOutcome | null>(null);
  const [prereg, setPrereg] = useState<{
    activity: MyActivity;
    slots: number[];
  } | null>(null);

  const prepare = useMutation({
    mutationFn: ({ action, id, slot }: { action: MyWriteAction; id: number; slot: number | null }) => api.myWritePrepare(action, id, slot),
    onSuccess: (p) => {
      setOutcome(null);
      setPreview(p);
    },
    onError: (e) =>
      toast({
        kind: "error",
        title: t("Action non préparée"),
        detail: asAppError(e).message,
      }),
  });
  const enable = useMutation({
    mutationFn: (on: boolean) => api.myWriteSetEnabled(on),
    onSuccess: () => qc.invalidateQueries({ queryKey: MY_WRITE_STATUS }),
  });
  const arm = useMutation({
    mutationFn: (on: boolean) => api.myWriteArm(on),
    onSuccess: () => qc.invalidateQueries({ queryKey: MY_WRITE_STATUS }),
    onError: (e) =>
      toast({
        kind: "error",
        title: t("Envoi réel non armé"),
        detail: asAppError(e).message,
      }),
  });
  const close = () => {
    if (preview && !outcome) void api.myWriteCancel(preview.nonce).catch(() => undefined);
    if (outcome) void qc.invalidateQueries({ queryKey: ACTIVITIES });
    setPreview(null);
    setOutcome(null);
  };
  const refresh = () =>
    void qc.fetchQuery({
      queryKey: [...ACTIVITIES, "refresh"],
      queryFn: () => api.myActivities(true),
      staleTime: 0,
    });
  const act = (action: MyWriteAction, a: MyActivity, slot: number | null = null) => prepare.mutate({ action, id: a.id, slot });
  const writes = access.compiled && access.enabled;

  return (
    <>
      {list.data && !list.data.connected && (
        <Notice
          tone="warn"
          icon={<TriangleAlert className="size-4" />}
          action={
            <Button size="sm" onClick={() => void api.myConnect()}>
              {t("Se reconnecter")}
            </Button>
          }
        >
          {t("Pas de session MY Epitech : la liste vient de la dernière synchronisation, et rien ne peut être envoyé.")}
        </Notice>
      )}
      {access.compiled && access.status && !access.enabled && (
        <Notice
          tone="info"
          icon={<CalendarCheck className="size-4" />}
          action={
            <Button size="sm" busy={enable.isPending} onClick={() => enable.mutate(true)}>
              {t("Activer")}
            </Button>
          }
        >
          {t("S'inscrire, se désinscrire, prendre un créneau et préinscrire depuis TekBoard. Chaque action passe par un aperçu et ta confirmation ; une session MY expirée bloque tout envoi.")}
        </Notice>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Select<string>
          size="sm"
          label={t("Module")}
          value={f.module ?? "all"}
          onChange={(v) => setFilters({ ...f, module: v === "all" ? null : v })}
          options={[{ value: "all", label: t("Tous les modules") }, ...modules.map((m) => ({ value: m, label: m }))]}
          className="w-44"
          mono={!!f.module}
        />
        <Select<string>
          size="sm"
          label={t("Type")}
          value={f.kind ?? "all"}
          onChange={(v) =>
            setFilters({
              ...f,
              kind: v === "all" ? null : (v as MyActivityKind),
            })
          }
          options={[{ value: "all", label: t("Tous les types") }, ...kinds.map((k) => ({ value: k, label: kindLabel(k) }))]}
          className="w-40"
        />
        <label className="flex h-7 items-center gap-2 px-1 text-sm text-muted">
          <input type="checkbox" className="accent-(--color-accent)" checked={f.free} onChange={(e) => setFilters({ ...f, free: e.target.checked })} />
          {t("Places libres seulement")}
        </label>
        <span className="ml-auto flex items-center gap-2 text-xs text-faint">
          {writes &&
            (access.armed ? (
              <button type="button" className="hover:text-fg" title={t("Passer à blanc : les actions montrent la requête sans l'envoyer")} onClick={() => arm.mutate(false)}>
                <Dot tone="warn" ink>
                  {t("Envoi réel")}
                </Dot>
              </button>
            ) : (
              <button type="button" className="hover:text-fg" title={t("Rétablir l'envoi réel : chaque action reste confirmée une par une")} onClick={() => arm.mutate(true)}>
                <Dot>{t("À blanc")}</Dot>
              </button>
            ))}
          {list.data?.fetchedAt && (
            <span title={t("Relu au plus toutes les 2 minutes")}>
              {t("Lu {when}", {
                when: relative(list.data.fetchedAt, nowDate.getTime()),
              })}
            </span>
          )}
          <IconButton label={t("Relire MY Epitech")} onClick={refresh}>
            {list.isFetching ? <Spinner /> : <RefreshCw className="size-4" />}
          </IconButton>
        </span>
      </div>

      {list.isPending ? (
        <p className="flex items-center gap-2 py-8 text-sm text-muted">
          <Spinner /> {t("Lecture des activités…")}
        </p>
      ) : list.error ? (
        <ErrorNote title={t("Les activités n'ont pas pu être lues")}>{asAppError(list.error).message}</ErrorNote>
      ) : all.length === 0 ? (
        <EmptyState icon={<CalendarSearch className="size-5" />} title={t("Aucune séance à venir")}>
          {t("MY Epitech ne liste rien pour tes modules sur les trois prochaines semaines. Lance « Sync » si tu viens de t'inscrire à un module.")}
        </EmptyState>
      ) : shown === 0 ? (
        <EmptyState
          icon={<CalendarSearch className="size-5" />}
          title={t("Rien avec ces filtres")}
          action={
            <Button size="sm" onClick={() => setFilters(NO_FILTERS)}>
              {t("Retirer les filtres")}
            </Button>
          }
        />
      ) : (
        <div className="flex flex-col gap-6">
          {groups.map((g) => (
            <section key={g.day}>
              <h3 className="flex items-baseline gap-2 border-b border-line pb-1.5 text-sm font-medium text-fg first-letter:uppercase">
                {dayLabel(g.day, nowDate)}
                <span className="text-xs font-normal text-faint tabular-nums">{plural(g.items.length, "{n} séance", "{n} séances")}</span>
              </h3>
              <ul>
                {g.items.map((a) => (
                  <SessionRow
                    key={a.id}
                    a={a}
                    lite={lite}
                    writes={writes}
                    compiled={access.compiled}
                    busy={prepare.isPending && prepare.variables?.id === a.id}
                    open={open === a.id}
                    onToggle={() => setOpen(open === a.id ? null : a.id)}
                    onAct={(action, slot) => act(action, a, slot)}
                    onPrereg={(slots) => setPrereg({ activity: a, slots })}
                  />
                ))}
              </ul>
            </section>
          ))}
          <p className="text-xs text-faint">
            {t("Séances de tes modules sur {n} jours, d'après MY Epitech. Le site décide : places, délais et prérequis.", { n: list.data?.windowDays ?? 21 })}
            {!access.compiled && <> {t("Inscription depuis TekBoard : canal Dev seulement. Ici, lecture seule.")}</>}
          </p>
        </div>
      )}

      {preview && <WriteDialog preview={preview} outcome={outcome} onOutcome={setOutcome} onClose={close} />}
      {prereg && (
        <PreregDialog
          activity={prereg.activity}
          slotIds={prereg.slots}
          onClose={() => setPrereg(null)}
          onDone={() => {
            setPrereg(null);
            void qc.invalidateQueries({ queryKey: ["my-prereg"] });
            toast({
              kind: "ok",
              title: t("Préinscription enregistrée"),
              detail: t("TekBoard regarde la séance toutes les 2 à 5 minutes, tant qu'il est ouvert."),
              action: { label: t("Voir"), run: onPrereg },
            });
          }}
        />
      )}
    </>
  );
}

const disabledWhy = (compiled: boolean) => (compiled ? t("Active d'abord les actions MY, en haut de la liste.") : undefined);

function SessionRow({
  a,
  lite,
  writes,
  compiled,
  busy,
  open,
  onToggle,
  onAct,
  onPrereg,
}: {
  a: MyActivity;
  lite: boolean;
  writes: boolean;
  compiled: boolean;
  busy: boolean;
  open: boolean;
  onToggle: () => void;
  onAct: (action: MyWriteAction, slot: number | null) => void;
  onPrereg: (slots: number[]) => void;
}) {
  const state = stateMeta(a);
  const seats = seatsText(a);
  const action = rowAction(a);
  const meta = [kindLabel(a.kind), a.rooms.join(", ")].filter(Boolean);
  return (
    <li className="border-b border-ink/6 last:border-b-0">
      <div className="grid min-h-12 grid-cols-[96px_minmax(0,1fr)_64px_128px_132px] items-center gap-x-4 py-2 @max-3xl:grid-cols-[84px_minmax(0,1fr)_112px_120px] @max-3xl:[&>.seats]:hidden">
        <span className="text-sm text-muted tabular-nums">{hours(a.start, a.end)}</span>
        <span className="min-w-0">
          <span className="block truncate text-sm text-fg" title={a.title}>
            {a.title}
          </span>
          <span className="mt-0.5 flex min-w-0 items-center gap-2 text-xs text-muted">
            {a.module && <Tag title={a.moduleName ?? undefined}>{a.module}</Tag>}
            <span className="truncate">{meta.join(" · ")}</span>
            {!lite && a.deadlineHours && a.state !== "closed" && <span className="shrink-0 text-faint">{t("ferme {when}", { when: closesText(a.closesAt) })}</span>}
          </span>
        </span>
        <span className="seats flex flex-col gap-1" title={a.seatsLeft !== null ? plural(a.seatsLeft, "{n} place libre", "{n} places libres") : undefined}>
          {seats ? (
            <>
              <span className="text-xs text-muted tabular-nums">{seats}</span>
              <Meter value={a.registrations ?? 0} max={a.capacity ?? 1} tone="neutral" label={t("Places prises")} className="h-1" />
            </>
          ) : (
            <span className="text-xs text-faint">—</span>
          )}
        </span>
        <span className="min-w-0">
          <Dot tone={state.tone} ink title={state.title}>
            {state.label}
          </Dot>
        </span>
        <span className="flex justify-end">
          {action === "slots" ? (
            <Button size="sm" variant="ghost" onClick={onToggle} aria-expanded={open} icon={<ChevronDown className={cn("size-3.5 transition-transform duration-150", open && "rotate-180")} />}>
              {a.slotsCount ? plural(a.slotsCount, "{n} créneau", "{n} créneaux") : t("Créneaux")}
            </Button>
          ) : action && compiled ? (
            <Button size="sm" busy={busy && action !== "prereg"} disabled={!writes} disabledReason={disabledWhy(compiled)} onClick={() => (action === "prereg" ? onPrereg([]) : onAct(action, null))}>
              {action === "register" ? t("S'inscrire…") : action === "unregister" ? t("Se désinscrire…") : t("Préinscrire…")}
            </Button>
          ) : null}
        </span>
      </div>
      {open && <Slots a={a} writes={writes} compiled={compiled} onAct={onAct} onPrereg={onPrereg} />}
    </li>
  );
}

/** The slots of one session, opened under its row. Clicking "Préférer" builds the pre-registration order. */
function Slots({ a, writes, compiled, onAct, onPrereg }: { a: MyActivity; writes: boolean; compiled: boolean; onAct: (action: MyWriteAction, slot: number | null) => void; onPrereg: (slots: number[]) => void }) {
  const now = useNow(30_000).getTime();
  const q = useQuery({
    queryKey: [...ACTIVITIES, "slots", a.id],
    queryFn: () => api.myActivitySlots(a.id),
    staleTime: 60_000,
  });
  const [preferred, setPreferred] = useState<number[]>([]);
  const mine = q.data?.slots.some((s) => s.mine) ?? false;
  const canPrefer = compiled && !mine && a.state !== "closed";
  return (
    <div className="mb-3 ml-[112px] border-l border-line pl-4 @max-3xl:ml-0">
      {q.isPending ? (
        <p className="flex items-center gap-2 py-2 text-xs text-muted">
          <Spinner /> {t("Lecture des créneaux…")}
        </p>
      ) : q.error ? (
        <div className="py-2">
          <ErrorNote>{asAppError(q.error).message}</ErrorNote>
        </div>
      ) : (q.data?.slots.length ?? 0) === 0 ? (
        <p className="py-2 text-xs text-muted">{q.data?.note ? t("Créneaux illisibles ({why}).", { why: q.data.note }) : t("Aucun créneau publié pour l'instant.")}</p>
      ) : (
        <>
          <ul>
            {q.data!.slots.map((s) => (
              <SlotRow
                key={s.id}
                s={s}
                now={now}
                rank={preferred.indexOf(s.id)}
                writes={writes}
                compiled={compiled}
                canPrefer={canPrefer}
                mineElsewhere={mine && !s.mine}
                onAct={onAct}
                onPrefer={() => setPreferred(togglePreferred(preferred, s.id))}
              />
            ))}
          </ul>
          {canPrefer && (
            <div className="flex items-center gap-3 pt-2 pb-1">
              <span className="text-xs text-muted">
                {preferred.length ? plural(preferred.length, "{n} créneau voulu, dans l'ordre choisi", "{n} créneaux voulus, dans l'ordre choisi") : t("Choisis des créneaux avec « Préférer » pour une préinscription.")}
              </span>
              <Button size="sm" disabled={!preferred.length || !writes} disabledReason={!writes ? disabledWhy(compiled) : t("Choisis au moins un créneau")} onClick={() => onPrereg(preferred)}>
                {t("Préinscrire…")}
              </Button>
            </div>
          )}
        </>
      )}
    </div>
  );
}

function SlotRow({
  s,
  now,
  rank,
  writes,
  compiled,
  canPrefer,
  mineElsewhere,
  onAct,
  onPrefer,
}: {
  s: MySlot;
  now: number;
  rank: number;
  writes: boolean;
  compiled: boolean;
  canPrefer: boolean;
  mineElsewhere: boolean;
  onAct: (action: MyWriteAction, slot: number | null) => void;
  onPrefer: () => void;
}) {
  const m = slotMeta(s, now);
  const closed = now / 1000 >= s.closesAt;
  return (
    <li className="grid h-9 grid-cols-[112px_96px_minmax(0,1fr)] items-center gap-x-4 text-sm">
      <span className="text-muted tabular-nums">{hours(s.start, s.end)}</span>
      <Dot tone={m.tone} ink>
        {m.label}
      </Dot>
      <span className="flex items-center justify-end gap-1.5">
        {compiled && canPrefer && !closed && (
          <Button size="sm" variant={rank >= 0 ? "secondary" : "ghost"} onClick={onPrefer} aria-pressed={rank >= 0} title={rank >= 0 ? t("Retirer de la préinscription") : t("Ajouter à la préinscription, après les autres")}>
            {rank >= 0 ? t("Choix {n}", { n: rank + 1 }) : t("Préférer")}
          </Button>
        )}
        {compiled && s.mine && !closed && (
          <Button size="sm" disabled={!writes} disabledReason={disabledWhy(compiled)} onClick={() => onAct("unregister", s.id)}>
            {t("Libérer…")}
          </Button>
        )}
        {compiled && s.open && !mineElsewhere && (
          <Button size="sm" disabled={!writes} disabledReason={disabledWhy(compiled)} onClick={() => onAct("register", s.id)}>
            {t("Prendre…")}
          </Button>
        )}
      </span>
    </li>
  );
}
