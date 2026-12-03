// Logtime: Epitech asks for 30 hours a week on campus. What is left this week reads at a
// glance; the days and the previous weeks are underneath. The official figures come from MY
// Epitech (`/students/logtime`, read at each sync), a missing sync is said. What it has not
// counted yet is estimated from the campus Wi-Fi: always hatched, marked « ≈ » and told apart.
import { useQuery } from "@tanstack/react-query";
import { BadgeCheck, CircleCheck, Clock, Moon, Plane, RefreshCw, SlidersHorizontal, Target, Wifi, WifiOff } from "lucide-react";
import { useState } from "react";
import { Badge, Button, Card, CardTitle, cn, EmptyState, ErrorNote, Notice, PageHeader, Spinner } from "../../components/ui";
import { api, type DayPlan, type Logtime, type LogtimeLive, type WeekPlan } from "../../lib/api";
import { timeAgo } from "../../lib/format";
import { locale, t } from "../../lib/i18n";
import { LogtimePlanEditor } from "./LogtimePlanEditor";
import { useMySync } from "./useMySync";

const HOUR = 3600;

/** `12 h 05`, `45 min`, `0 h`. */
export function hours(seconds: number): string {
  const total = Math.max(0, Math.round(seconds / 60));
  const h = Math.floor(total / 60);
  const m = total % 60;
  if (h === 0) return m === 0 ? "0 h" : `${m} min`;
  return m === 0 ? `${h} h` : `${h} h ${String(m).padStart(2, "0")}`;
}

/** The week to show: with the estimate when there is at least a minute of it, official otherwise. */
export function shownWeek(l: Logtime): { week: WeekPlan; estimated: number } {
  const estimated = l.live?.estimatedSeconds ?? 0;
  return l.live && estimated >= 60 ? { week: l.live.week, estimated } : { week: l.week, estimated: 0 };
}

const dayDate = (iso: string) => new Date(`${iso}T12:00`);
const short = (iso: string, opts: Intl.DateTimeFormatOptions) => dayDate(iso).toLocaleDateString(locale(), opts);

/** Week label: `17 – 23 nov.` */
function weekLabel(w: Logtime["weeks"][number]) {
  const sameMonth = w.start.slice(0, 7) === w.end.slice(0, 7);
  return `${short(w.start, sameMonth ? { day: "numeric" } : { day: "numeric", month: "short" })} – ${short(w.end, { day: "numeric", month: "short" })}`;
}

export function LogtimePage() {
  const data = useQuery({ queryKey: ["my-logtime"], queryFn: api.myLogtime, staleTime: 0, refetchInterval: 60_000 });
  const sync = useMySync();
  const action = (
    <Button variant="primary" icon={<RefreshCw className={cn("size-3.5", sync.busy && "anim-spin")} />} disabled={sync.busy} onClick={() => void sync.sync()}>
      {sync.label}
    </Button>
  );
  const l = data.data;
  const [editing, setEditing] = useState(false);
  return (
    <>
      <PageHeader title="Logtime" subtitle={t("Un suivi personnel : les chiffres officiels restent ceux de MY Epitech.")} actions={action} />
      {l && <LogtimePlanEditor open={editing} onClose={() => setEditing(false)} plan={l.plan} />}
      {data.isLoading ? (
        <p className="flex items-center gap-2 py-16 text-muted">
          <Spinner /> {t("Chargement…")}
        </p>
      ) : !l || l.unavailable === "never_synced" ? (
        <Card>
          <EmptyState icon={<Clock className="size-6" />} title={t("Pas encore de logtime")} action={action}>
            {t("Le logtime vient de MY Epitech. Lance une synchronisation : il s'affichera ici, semaine par semaine.")}
          </EmptyState>
        </Card>
      ) : l.unavailable ? (
        <ErrorNote title={t("Logtime indisponible")}>{l.unavailable === "no_answer" ? t("MY Epitech n'a pas répondu à la dernière synchronisation. Réessaie avec « Sync ».") : t("MY Epitech a refusé cette information ({why}). Rien n'est affiché plutôt qu'un chiffre faux.", { why: l.unavailable.replace("http_", "HTTP ") })}</ErrorNote>
      ) : (
        <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,1fr)_360px]">
          <ThisWeek l={l} onEdit={() => setEditing(true)} />
          <History l={l} />
        </div>
      )}
    </>
  );
}

/** The pace in a few words: how far ahead of, or behind, what was planned up to now. */
export function paceOf(w: WeekPlan): { tone: "ok" | "neutral" | "warn"; text: string } | null {
  if (w.pace === "none") return null;
  if (w.pace === "ahead") return { tone: "ok", text: t("En avance de {d}", { d: hours(w.doneSeconds - w.expectedThroughToday) }) };
  if (w.pace === "behind") return { tone: "warn", text: t("En retard de {d}", { d: hours(w.expectedBeforeToday - w.doneSeconds) }) };
  return { tone: "neutral", text: t("Dans les temps") };
}

const KIND_ICON = { rest: Moon, off: Moon, vacation: Plane } as const;

function DayColumn({ d, name, max, estimated }: { d: DayPlan; name: string; max: number; estimated: number }) {
  const off = d.kind !== "work";
  const Icon = off ? KIND_ICON[d.kind as "rest" | "off" | "vacation"] : null;
  const title = (off ? (d.kind === "vacation" ? t("Vacances") : t("Repos")) + (d.done > 0 ? ` · ${hours(d.done)}` : "") : d.future ? t("Attendu {h}", { h: hours(d.expected) }) : `${hours(d.done)} / ${hours(d.expected)}`) + (estimated > 0 ? ` · ${t("dont {h} estimé", { h: hours(estimated) })}` : "");
  return (
    <div className={cn("flex flex-col items-center gap-1.5", off && !d.done && "opacity-70")} title={title}>
      <div className={cn("relative flex h-24 w-full items-end justify-center rounded-md px-2", off ? "bg-ink/2" : "bg-ink/3")}>
        {d.due && d.expected > 0 && <div className="absolute inset-x-1 border-t border-dashed border-ink/30" style={{ bottom: `${Math.min(100, (d.expected / max) * 100)}%` }} />}
        {d.done > 0 && (
          <div className="flex w-full max-w-7 flex-col overflow-hidden rounded-t-[4px]" style={{ height: `${Math.max(4, Math.min(100, (d.done / max) * 100))}%` }}>
            {estimated > 0 && <div className="credit-planned shrink-0" style={{ height: `${(estimated / d.done) * 100}%` }} />}
            <div className={cn("min-h-0 flex-1", d.today ? "bg-accent" : "bg-accent/55")} />
          </div>
        )}
      </div>
      <span className={cn("flex items-center gap-1 text-2xs capitalize", d.today ? "font-medium text-fg" : off ? "text-faint/70" : "text-faint")}>
        {Icon && <Icon className="size-3" aria-hidden />}
        {name}
      </span>
      <span className={cn("text-2xs tabular-nums", d.late ? "text-warn" : "text-muted")}>{off ? (d.done > 0 ? hours(d.done) : "") : d.future ? hours(d.expected) : hours(d.done)}</span>
    </div>
  );
}

const NETWORK = {
  campus: { icon: Wifi, tone: "text-accent", text: () => t("Sur IONIS : ton temps est compté.") },
  elsewhere: { icon: WifiOff, tone: "text-faint", text: () => t("Hors IONIS : rien n'est compté.") },
  unknown: { icon: WifiOff, tone: "text-faint", text: () => t("Wi-Fi pas encore lu : rien n'est compté.") },
} as const;

function NetworkLine({ live }: { live: LogtimeLive }) {
  const n = NETWORK[live.network];
  return (
    <p role="status" className="flex items-center gap-1.5 text-xs text-muted" title={t("Estimation d'après le Wi-Fi, tant que TekBoard est ouvert. Elle repart à zéro quand MY Epitech compte la journée.")}>
      <n.icon className={cn("size-3.5", n.tone)} aria-hidden /> {n.text()}
    </p>
  );
}

function ThisWeek({ l, onEdit }: { l: Logtime; onEdit: () => void }) {
  const w = l.weeks[0];
  const { week: wk, estimated } = shownWeek(l);
  const pace = paceOf(wk);
  const today = wk.days.find((d) => d.today);
  const stale = l.lastDay !== null && l.lastDay < l.today;
  const max = Math.max(wk.goalSeconds / 4, ...wk.days.map((d) => Math.max(d.done, d.expected)), 1);
  const names = Array.from({ length: 7 }, (_, i) => new Date(2024, 0, 1 + i).toLocaleDateString(locale(), { weekday: "short" }));
  const pct = wk.goalSeconds > 0 ? Math.min(100, (wk.doneSeconds / wk.goalSeconds) * 100) : 0;
  const officialPct = wk.goalSeconds > 0 ? Math.min(100, (l.week.doneSeconds / wk.goalSeconds) * 100) : 0;
  const planned = wk.goalSeconds > 0 ? Math.min(100, (wk.expectedBeforeToday / wk.goalSeconds) * 100) : 0;
  const differs = Math.abs(wk.goalSeconds - l.goalHours * HOUR) > 60;
  // What today asks: the hours left, or why nothing is asked.
  const todayLine = wk.allOff
    ? { big: t("Repos"), sub: t("Semaine libre : rien n'est dû.") }
    : wk.reached
      ? { big: t("Atteint"), sub: t("Objectif de la semaine rempli.") }
      : today?.kind === "vacation"
        ? { big: t("Vacances"), sub: wk.daysLeft > 0 ? t("{h} à répartir sur {n} jours", { h: hours(wk.remainingSeconds), n: wk.daysLeft }) : "" }
        : today && today.kind !== "work"
          ? { big: t("Repos"), sub: wk.daysLeft > 0 ? t("{h} à répartir sur {n} jours", { h: hours(wk.remainingSeconds), n: wk.daysLeft }) : t("Plus de jour prévu cette semaine.") }
          : { big: hours(wk.todayLeftSeconds), sub: wk.daysLeft > 1 ? t("à faire aujourd'hui, {n} jours restants", { n: wk.daysLeft }) : t("à faire aujourd'hui, dernier jour") };
  return (
    <Card>
      <CardTitle
        right={
          <span className="flex items-center gap-2">
            {w && <span className="text-xs font-normal text-faint">{weekLabel(w)}</span>}
            <Button size="sm" variant="ghost" icon={<SlidersHorizontal className="size-3.5" />} onClick={onEdit}>
              {t("Mon plan")}
            </Button>
          </span>
        }
      >
        {t("Cette semaine")}
      </CardTitle>
      <div className="flex flex-col gap-5 p-5">
        <div className="grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-3">
          <div title={estimated > 0 ? t("Chiffre officiel de MY Epitech, plus le temps passé sur IONIS qu'il n'a pas encore compté") : t("Chiffre officiel, d'après MY Epitech")}>
            <p className="display text-3xl font-medium tabular-nums">
              {estimated > 0 && "≈ "}
              {hours(wk.doneSeconds)}
            </p>
            <p className="mt-1 flex items-center gap-1.5 text-xs text-muted">
              {estimated > 0 ? (
                t("{o} officiel + {e} estimé", { o: hours(l.week.doneSeconds), e: hours(estimated) })
              ) : (
                <>
                  <BadgeCheck className="size-3.5 text-accent" aria-hidden /> {t("Officiel · MY Epitech")}
                </>
              )}
            </p>
          </div>
          <div title={t("Ton objectif personnel, calculé d'après ton plan")}>
            <p className="display text-3xl font-medium tabular-nums text-muted">{wk.allOff ? "0 h" : hours(wk.goalSeconds)}</p>
            <p className="mt-1 flex items-center gap-1.5 text-xs text-muted">
              <Target className="size-3.5" aria-hidden /> {differs ? t("Ton objectif · Epitech {h}", { h: hours(l.goalHours * HOUR) }) : t("Ton objectif · celui d'Epitech")}
            </p>
          </div>
          <div>
            <p className={cn("display text-3xl font-medium tabular-nums", wk.reached && "text-ok")}>{todayLine.big}</p>
            <p className="mt-1 text-xs text-muted">{todayLine.sub}</p>
          </div>
        </div>
        <div>
          <div className="relative h-2.5 overflow-hidden rounded-full bg-ink/6" role="progressbar" aria-valuemin={0} aria-valuemax={Math.round(wk.goalSeconds / HOUR)} aria-valuenow={Math.round((wk.doneSeconds / HOUR) * 10) / 10} aria-label={t("Logtime de la semaine")}>
            {estimated > 0 && <div className="credit-planned absolute inset-y-0 left-0 rounded-full transition-[width] duration-500" style={{ width: `${pct}%` }} />}
            <div className={cn("relative h-full rounded-full transition-[width] duration-500", l.week.reached ? "bg-ok" : "bg-accent")} style={{ width: `${officialPct}%` }} />
            {planned > 0 && planned < 100 && <div className="absolute inset-y-0 w-px bg-ink/50" style={{ left: `${planned}%` }} title={t("Prévu jusqu'à hier : {h}", { h: hours(wk.expectedBeforeToday) })} />}
          </div>
          <div className="mt-1.5 flex items-center justify-between gap-3 text-2xs text-faint tabular-nums">
            <span>0 h</span>
            {pace && (
              <Badge tone={pace.tone}>{pace.text}</Badge>
            )}
            <span>{wk.allOff ? "" : hours(wk.goalSeconds)}</span>
          </div>
        </div>
        <div className="grid grid-cols-7 gap-2" aria-label={t("Logtime par jour")}>
          {wk.days.map((d, i) => (
            <DayColumn key={d.date} d={d} name={names[i]} max={max} estimated={estimated > 0 ? (l.live?.estimatedDays[i] ?? 0) : 0} />
          ))}
        </div>
        {wk.unallocated && !wk.reached && <Notice tone="info">{t("Il reste {h}, mais aucun jour actif n'est prévu avant la fin de la semaine.", { h: hours(wk.remainingSeconds) })}</Notice>}
        <div className="flex flex-col gap-1.5">
          {l.live && <NetworkLine live={l.live} />}
          <p className={cn("text-xs", stale && w && l.lastDay! < w.start ? "text-warn" : "text-faint")}>
            {stale && l.lastDay ? t("Dernier jour transmis par MY Epitech : {d}. Les jours suivants arrivent avec une prochaine synchronisation.", { d: short(l.lastDay, { weekday: "long", day: "numeric", month: "long" }) }) + " " : ""}
            {l.fetchedAt ? t("Synchronisé {when}.", { when: timeAgo(l.fetchedAt) }) : ""}
          </p>
        </div>
      </div>
    </Card>
  );
}

function History({ l }: { l: Logtime }) {
  const goal = l.goalHours * HOUR;
  const past = l.weeks.slice(1, 16);
  return (
    <Card>
      <CardTitle>{t("Semaines précédentes")}</CardTitle>
      {past.length === 0 ? (
        <p className="px-4 py-4 text-sm text-muted">{t("Pas encore d'historique : MY Epitech n'a transmis que cette semaine.")}</p>
      ) : (
        <ul className="py-1">
          {past.map((w) => {
            const ok = w.seconds >= goal;
            // After the last day MY Epitech reported, an empty week is missing data, not zero.
            const unknown = w.seconds === 0 && l.lastDay !== null && w.start > l.lastDay;
            return (
              <li key={w.start} className="flex h-10 items-center gap-3 px-4 text-sm" title={unknown ? t("Pas encore transmis par MY Epitech") : `${weekLabel(w)} : ${hours(w.seconds)}`}>
                <span className="w-24 shrink-0 text-muted">{weekLabel(w)}</span>
                <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-ink/6">
                  <span className={cn("block h-full rounded-full", ok ? "bg-ok" : "bg-accent/70")} style={{ width: `${Math.min(100, (w.seconds / goal) * 100)}%` }} />
                </span>
                <span className={cn("w-16 shrink-0 text-right tabular-nums", unknown && "text-faint")}>{unknown ? t("non transmis") : hours(w.seconds)}</span>
                <span className="flex w-5 shrink-0 justify-end">{ok && <CircleCheck className="size-3.5 text-ok" aria-label={t("Objectif atteint")} />}</span>
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}
