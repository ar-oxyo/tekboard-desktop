// Mon plan: which days are worked, the weekly goal and the exceptions of the personal logtime
// plan. It is a personal tracking only: nothing here is sent to, or changes, MY Epitech.
import { useQueryClient } from "@tanstack/react-query";
import { CalendarOff, CalendarRange, Plane, Plus, RotateCcw, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { DateField } from "../../components/DateField";
import { Modal } from "../../components/Modal";
import { Button, cn, IconButton, Input, SectionLabel } from "../../components/ui";
import { api, asAppError, type LogtimePlan } from "../../lib/api";
import { keys } from "../../lib/hooks";
import { locale, t } from "../../lib/i18n";
import { DEFAULT_LOGTIME_PLAN } from "../../lib/logtimePlan";
import { useUi } from "../../lib/store";

const DAYS = [0, 1, 2, 3, 4, 5, 6];
const dayName = (i: number, style: "short" | "narrow" = "short") => new Date(2024, 0, 1 + i).toLocaleDateString(locale(), { weekday: style });
const short = (iso: string) => new Date(`${iso}T12:00`).toLocaleDateString(locale(), { day: "numeric", month: "short" });
const range = (a: string, b: string) => (a === b ? short(a) : `${short(a)} – ${short(b)}`);
const num = (v: string): number | null => {
  const n = Number(v.replace(",", "."));
  return v.trim() !== "" && Number.isFinite(n) && n > 0 ? n : null;
};

/** Seven round day buttons, Monday first. */
function DayPills({ value, onChange, label }: { value: number[]; onChange: (v: number[]) => void; label: string }) {
  return (
    <div className="flex gap-1.5" role="group" aria-label={label}>
      {DAYS.map((d) => {
        const on = value.includes(d);
        return (
          <button
            key={d}
            type="button"
            aria-pressed={on}
            title={dayName(d, "short")}
            onClick={() => onChange(on ? value.filter((x) => x !== d) : [...value, d].sort())}
            className={cn("size-8 rounded-full border text-xs font-medium capitalize transition-colors duration-150", on ? "border-transparent bg-accent-soft text-accent-strong" : "border-ink/8 text-faint hover:text-fg")}
          >
            {dayName(d, "narrow")}
          </button>
        );
      })}
    </div>
  );
}

function Row({ icon, children, onRemove }: { icon: ReactNode; children: ReactNode; onRemove: () => void }) {
  return (
    <li className="flex h-9 items-center gap-2.5 text-sm">
      <span className="text-faint">{icon}</span>
      <span className="min-w-0 flex-1 truncate">{children}</span>
      <IconButton label={t("Retirer")} onClick={onRemove}>
        <Trash2 className="size-3.5" />
      </IconButton>
    </li>
  );
}

export function LogtimePlanEditor({ open, onClose, plan }: { open: boolean; onClose: () => void; plan: LogtimePlan }) {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const [draft, setDraft] = useState<LogtimePlan>(plan);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (open) setDraft(plan);
  }, [open, plan]);
  const set = (patch: Partial<LogtimePlan>) => setDraft((d) => ({ ...d, ...patch }));
  const goalText = String(draft.weekGoalHours);

  // Add forms.
  const [exDate, setExDate] = useState("");
  const [exRest, setExRest] = useState(true);
  const [exHours, setExHours] = useState("");
  const [vaFrom, setVaFrom] = useState("");
  const [vaTo, setVaTo] = useState("");
  const [vaLabel, setVaLabel] = useState("");
  const [peFrom, setPeFrom] = useState("");
  const [peTo, setPeTo] = useState("");
  const [peGoal, setPeGoal] = useState("");
  const [peDays, setPeDays] = useState<number[]>(draft.days);
  useEffect(() => {
    if (open) setPeDays(plan.days);
  }, [open, plan.days]);

  const canEx = exDate !== "" && (exRest || num(exHours) !== null);
  const canVa = vaFrom !== "" && vaTo !== "" && vaFrom <= vaTo;
  const canPe = peFrom !== "" && peTo !== "" && peFrom <= peTo && (num(peGoal) !== null || peDays.join() !== draft.days.join());

  const save = async () => {
    setBusy(true);
    try {
      const saved = await api.logtimePlanSet(draft);
      qc.setQueryData(["my-logtime"], saved);
      // The planner reads the same plan from the preferences: refresh that copy too.
      qc.setQueryData(keys.prefs, (old: Record<string, unknown> | undefined) => ({ ...(old ?? {}), "logtime.plan": saved.plan }));
      void qc.invalidateQueries({ queryKey: ["plan"] });
      toast({ kind: "ok", title: t("Plan enregistré.") });
      onClose();
    } catch (e) {
      toast({ kind: "error", title: t("Le plan n'a pas été enregistré"), detail: asAppError(e).message });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("Mon plan de logtime")}
      description={t("Un suivi personnel : il ne change jamais les chiffres de MY Epitech.")}
      width="w-[600px]"
      place="top"
      footer={
        <>
          <Button variant="ghost" icon={<RotateCcw className="size-3.5" />} onClick={() => setDraft(DEFAULT_LOGTIME_PLAN)} title={t("Lundi au vendredi, 30 h, sans exception")}>
            {t("Par défaut")}
          </Button>
          <span className="flex-1" />
          <Button onClick={onClose}>{t("Annuler")}</Button>
          <Button variant="primary" busy={busy} onClick={() => void save()}>
            {t("Enregistrer")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-6">
        <section className="flex flex-col gap-3">
          <SectionLabel>{t("Jours de présence")}</SectionLabel>
          <DayPills value={draft.days} onChange={(days) => set({ days })} label={t("Jours de présence")} />
          <p className="text-xs text-faint">{t("Les autres jours sont des jours de repos : jamais en retard, et les heures faites comptent quand même.")}</p>
        </section>

        <section className="flex flex-col gap-3">
          <SectionLabel>{t("Objectif")}</SectionLabel>
          <div className="flex flex-wrap items-center gap-x-6 gap-y-3">
            <label className="flex items-center gap-2 text-sm">
              <Input className="w-20 tabular-nums" inputMode="decimal" aria-label={t("Objectif hebdomadaire en heures")} value={goalText} onChange={(e) => set({ weekGoalHours: Number(e.target.value.replace(",", ".")) || 0 })} />
              <span className="text-muted">{t("h par semaine")}</span>
            </label>
            {draft.weekGoalHours !== 30 && <span className="text-xs text-faint">{t("Epitech demande 30 h.")}</span>}
          </div>
          <div>
            <p className="mb-1.5 text-xs text-muted">{t("Par jour, facultatif : pondère la répartition")}</p>
            <div className="flex gap-1.5">
              {DAYS.map((d) => {
                const active = draft.days.includes(d);
                return (
                  <label key={d} className={cn("flex flex-col items-center gap-1 text-2xs capitalize", active ? "text-muted" : "text-faint/50")}>
                    {dayName(d)}
                    <Input
                      className="w-11 px-1 text-center tabular-nums"
                      inputMode="decimal"
                      disabled={!active}
                      placeholder="–"
                      aria-label={t("Objectif du {d} en heures", { d: dayName(d) })}
                      value={draft.dayGoalHours[d] ?? ""}
                      onChange={(e) => set({ dayGoalHours: draft.dayGoalHours.map((g, i) => (i === d ? (e.target.value.trim() === "" ? null : num(e.target.value)) : g)) })}
                    />
                  </label>
                );
              })}
            </div>
          </div>
        </section>

        <section className="flex flex-col gap-2">
          <SectionLabel>{t("Vacances et absences")}</SectionLabel>
          {draft.vacations.length > 0 && (
            <ul>
              {draft.vacations.map((v, i) => (
                <Row key={`${v.from}${i}`} icon={<Plane className="size-4" />} onRemove={() => set({ vacations: draft.vacations.filter((_, j) => j !== i) })}>
                  {range(v.from, v.to)}
                  {v.label && <span className="ml-2 text-muted">{v.label}</span>}
                </Row>
              ))}
            </ul>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <DateField className="w-32" aria-label={t("Début de l'absence")} value={vaFrom} onChange={(d) => { setVaFrom(d); if (!vaTo || vaTo < d) setVaTo(d); }} />
            <span className="text-faint">→</span>
            <DateField className="w-32" aria-label={t("Fin de l'absence")} value={vaTo} onChange={setVaTo} />
            <Input className="min-w-0 flex-1" placeholder={t("Nom (facultatif)")} maxLength={40} value={vaLabel} onChange={(e) => setVaLabel(e.target.value)} />
            <Button
              icon={<Plus className="size-3.5" />}
              disabled={!canVa}
              disabledReason={t("Choisis un début et une fin.")}
              onClick={() => {
                set({ vacations: [...draft.vacations, { from: vaFrom, to: vaTo, label: vaLabel.trim() || null }] });
                setVaFrom("");
                setVaTo("");
                setVaLabel("");
              }}
            >
              {t("Ajouter")}
            </Button>
          </div>
        </section>

        <section className="flex flex-col gap-2">
          <SectionLabel>{t("Exceptions")}</SectionLabel>
          {draft.exceptions.length > 0 && (
            <ul>
              {draft.exceptions.map((e, i) => (
                <Row key={`${e.date}${i}`} icon={<CalendarOff className="size-4" />} onRemove={() => set({ exceptions: draft.exceptions.filter((_, j) => j !== i) })}>
                  {short(e.date)}
                  <span className="ml-2 text-muted">{e.rest ? t("repos") : t("{h} h", { h: e.goalHours ?? 0 })}</span>
                </Row>
              ))}
            </ul>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <DateField className="w-32" aria-label={t("Date de l'exception")} value={exDate} onChange={setExDate} />
            <div className="flex rounded-md border border-ink/8 p-0.5 text-xs" role="group" aria-label={t("Type d'exception")}>
              {[true, false].map((rest) => (
                <button key={String(rest)} type="button" aria-pressed={exRest === rest} onClick={() => setExRest(rest)} className={cn("h-6 rounded px-2.5 transition-colors duration-150", exRest === rest ? "bg-accent-soft text-accent-strong" : "text-muted hover:text-fg")}>
                  {rest ? t("Repos") : t("Objectif")}
                </button>
              ))}
            </div>
            {!exRest && <Input className="w-16 tabular-nums" inputMode="decimal" placeholder="h" aria-label={t("Objectif du jour en heures")} value={exHours} onChange={(e) => setExHours(e.target.value)} />}
            <Button
              icon={<Plus className="size-3.5" />}
              disabled={!canEx}
              disabledReason={t("Choisis une date.")}
              onClick={() => {
                set({ exceptions: [...draft.exceptions.filter((x) => x.date !== exDate), { date: exDate, rest: exRest, goalHours: exRest ? null : num(exHours) }] });
                setExDate("");
                setExHours("");
              }}
            >
              {t("Ajouter")}
            </Button>
          </div>
        </section>

        <section className="flex flex-col gap-2">
          <SectionLabel>{t("Périodes")}</SectionLabel>
          {draft.periods.length > 0 && (
            <ul>
              {draft.periods.map((p, i) => (
                <Row key={`${p.from}${i}`} icon={<CalendarRange className="size-4" />} onRemove={() => set({ periods: draft.periods.filter((_, j) => j !== i) })}>
                  {range(p.from, p.to)}
                  <span className="ml-2 text-muted">
                    {p.weekGoalHours !== null ? t("{h} h par semaine", { h: p.weekGoalHours }) : ""}
                    {p.days ? ` · ${p.days.map((d) => dayName(d)).join(" ")}` : ""}
                  </span>
                </Row>
              ))}
            </ul>
          )}
          <div className="flex flex-col gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <DateField className="w-32" aria-label={t("Début de la période")} value={peFrom} onChange={(d) => { setPeFrom(d); if (!peTo || peTo < d) setPeTo(d); }} />
              <span className="text-faint">→</span>
              <DateField className="w-32" aria-label={t("Fin de la période")} value={peTo} onChange={setPeTo} />
              <Input className="w-16 tabular-nums" inputMode="decimal" placeholder="h" aria-label={t("Objectif hebdomadaire de la période")} value={peGoal} onChange={(e) => setPeGoal(e.target.value)} />
              <span className="text-xs text-muted">{t("h par semaine")}</span>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <DayPills value={peDays} onChange={setPeDays} label={t("Jours de la période")} />
              <Button
                icon={<Plus className="size-3.5" />}
                disabled={!canPe}
                disabledReason={t("Choisis des dates, puis un autre objectif ou d'autres jours.")}
                onClick={() => {
                  set({ periods: [...draft.periods, { from: peFrom, to: peTo, days: peDays.join() === draft.days.join() ? null : peDays, weekGoalHours: num(peGoal), label: null }] });
                  setPeFrom("");
                  setPeTo("");
                  setPeGoal("");
                }}
              >
                {t("Ajouter")}
              </Button>
            </div>
          </div>
        </section>
      </div>
    </Modal>
  );
}
