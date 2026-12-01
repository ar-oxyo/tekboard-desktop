// Academic analytics: what MY Epitech reported at the last sync — credits, grades, marks,
// units and their learning outcomes, skills, log time, automated test results. Shown as
// reported: nothing here is a prediction, and what could not be read is listed.
// Layout: key figures first (like Aujourd'hui), then the marks by module in columns that
// follow the width of the page, then the units and the rest.
import { useQuery } from "@tanstack/react-query";
import { ChevronDown, ChevronRight, MessageSquareText } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { Detail } from "../../components/lite";
import { Select } from "../../components/Select";
import { Badge, Button, Card, CardTitle, Input, Section } from "../../components/ui";
import { filterMarks, gradeCounts, groupMarks, latestMarks, markChoices, NO_FILTER, presenceTrend, readMark, type MarkFilter, type MarkGroup, type MarkView } from "../../lib/academic";
import { api, type Academic } from "../../lib/api";
import { timeAgo } from "../../lib/format";
import { useUi } from "../../lib/store";
import { Columns, Stat } from "./AnalyticsPage";
import { locale, plural, t } from "../../lib/i18n";

const hours = (secs: number) => (secs >= 3600 ? `${(secs / 3600).toLocaleString(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 })} h` : `${Math.round(secs / 60)} min`);
const shortDay = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(locale(), { day: "numeric", month: "short" });
const markDay = (d: string) => new Date(d).toLocaleDateString(locale(), { day: "numeric", month: "short" });
const markValue = (m: number | null) => (m === null ? "—" : m.toLocaleString(locale(), { maximumFractionDigits: 2 }));

/** A proportion with its numbers written out: the bar helps the eye, the text carries the value. */
function Meter({ value, total }: { value: number; total: number }) {
  const pct = total > 0 ? Math.min(100, (value / total) * 100) : 0;
  return (
    <span className="block h-1.5 w-full overflow-hidden rounded-full bg-ink/8" role="img" aria-label={`${value} / ${total}`}>
      <span className="block h-full rounded-full" style={{ width: `${pct}%`, background: "var(--color-accent)" }} />
    </span>
  );
}

const CAP = 8;

/**
 * A long list shows its first rows, with "Tout voir" and, past the cap, a filter. Short lists
 * show everything and no control.
 */
export function useCapped<T>(items: T[], text: (x: T) => string) {
  const [all, setAll] = useState(false);
  const [q, setQ] = useState("");
  const long = items.length > CAP;
  const needle = q.trim().toLowerCase();
  const filtered = needle ? items.filter((x) => text(x).toLowerCase().includes(needle)) : items;
  const shown = all || needle ? filtered : filtered.slice(0, CAP);
  const filter = long ? <Input className="h-7 w-36 text-xs" placeholder={t("Filtrer…")} value={q} onChange={(e) => setQ(e.target.value)} aria-label={t("Filtrer la liste")} /> : null;
  const more: ReactNode = long && !needle ? (
    <button type="button" className="w-full border-t border-ink/6 px-4 py-2 text-left text-xs text-muted hover:text-fg" onClick={() => setAll(!all)}>
      {all ? t("Réduire") : t("Tout voir ({n})", { n: items.length })}
    </button>
  ) : needle && filtered.length === 0 ? (
    <p className="px-4 py-2 text-xs text-faint">{t("Rien ne correspond.")}</p>
  ) : null;
  return { shown, filter, more };
}

export function AcademicSection() {
  const setPage = useUi((s) => s.setPage);
  const q = useQuery({ queryKey: ["my-academic"], queryFn: api.myAcademic, staleTime: 60_000 });
  const a = q.data;
  if (!a) return null;
  const empty = a.syncedAt === null;
  return (
    <Section
      id="parcours"
      className="scroll-mt-4"
      title={t("Parcours")}
      meta={empty ? t("Depuis MY Epitech : rien de synchronisé pour l'instant.") : `${t("D'après MY Epitech, synchronisé {ago}", { ago: timeAgo(a.syncedAt!) })}${a.semester !== null ? ` · ${t("semestre {s}", { s: a.semester })}` : ""}`}
      action={
        <Button size="sm" variant="ghost" onClick={() => setPage("myepitech")}>
          {empty ? t("Connecter MY Epitech") : "MY Epitech"}
        </Button>
      }
    >
      {!empty && (
        <div className="mt-3 flex flex-col gap-6">
          <Filled a={a} />
        </div>
      )}
    </Section>
  );
}

function Filled({ a }: { a: Academic }) {
  const marks = useMemo(() => (a.marks ?? []).map(readMark), [a.marks]);
  const grades = gradeCounts(a.units);
  const last = latestMarks(marks)[0];
  const trend = presenceTrend(a.logtime);
  const units = useCapped(a.units, (u) => u.title);
  const delta = trend && trend.previous !== null ? trend.current - trend.previous : null;
  return (
    <>
      {/* Key figures: what the term looks like at a glance. Absent values say so. */}
      <div className="grid grid-cols-2 gap-4 @3xl:grid-cols-4">
        <Stat label={t("Crédits acquis")} value={a.creditsAcquired !== null ? String(a.creditsAcquired) : "—"} note={a.creditsAcquired === null ? t("non disponible") : a.creditsTotal !== null && a.creditsTotal !== a.creditsAcquired ? t("{n} avec les crédits antérieurs", { n: a.creditsTotal }) : undefined} />
        <Stat
          label={t("Grades des unités")}
          value={grades.total > 0 ? `${grades.graded}/${grades.total}` : "—"}
          note={grades.graded > 0 ? grades.counts.map(([g, n]) => (n > 1 ? `${n} × ${g}` : g)).join(" · ") : grades.total > 0 ? t("aucun grade final pour l'instant") : t("non disponible")}
          title={t("Unités qui ont un grade final, sur toutes tes unités. MY Epitech ne donne pas de GPA : TekBoard n'en calcule pas.")}
        />
        <Stat
          label={t("Dernière note")}
          value={last ? markValue(last.mark) : "—"}
          note={last ? `${last.name ?? last.kind ?? last.title} · ${markDay(last.date!)}` : marks.length > 0 ? t("rien de noté pour l'instant") : t("aucune note synchronisée")}
          title={last ? last.title : undefined}
        />
        <Stat
          label={t("Présence, 7 jours")}
          value={trend ? hours(trend.current) : "—"}
          note={!trend ? t("non disponible") : delta === null ? t("pas assez d'historique pour comparer") : delta === 0 ? t("autant que les 7 jours d'avant") : t("{d} par rapport aux 7 jours d'avant", { d: `${delta > 0 ? "+" : "−"}${hours(Math.abs(delta))}` })}
          title={trend ? t("Jusqu'au {d}, d'après les outils du campus", { d: shortDay(trend.until) }) : undefined}
        />
      </div>
      <Facts a={a} />
      {marks.length > 0 && <Marks marks={marks} />}
      <div className="grid grid-cols-1 items-start gap-4 @5xl:grid-cols-[minmax(0,1.3fr)_minmax(0,1fr)]">
        <Card>
          <CardTitle right={units.filter}>{t("Unités")}</CardTitle>
          {a.units.length === 0 ? (
            <p className="px-4 py-4 text-sm text-muted">{t("Aucune unité dans les données synchronisées.")}</p>
          ) : (
            <>
              <ul className="py-1">{units.shown.map((u) => <UnitRow key={u.title} u={u} />)}</ul>
              {units.more}
            </>
          )}
        </Card>
        <div className="flex flex-col gap-4">
          {a.tests.length > 0 && (
            <Card>
              <CardTitle>{t("Tests automatiques, dernière exécution")}</CardTitle>
              <ul className="py-1.5">
                {a.tests.map((x) => (
                  <li key={x.project} className="px-4 py-1.5" title={`${plural(x.runs, "{n} exécution", "{n} exécutions")}${x.date ? ` · ${new Date(x.date).toLocaleString(locale())}` : ""} · ${t("norme : {M} majeures, {m} mineures", { M: x.styleMajor, m: x.styleMinor })}`}>
                    <div className="mb-1 flex items-baseline gap-2 text-sm">
                      <span className="min-w-0 flex-1 truncate">{x.project}</span>
                      <span className="font-mono text-2xs text-faint">{x.module}</span>
                      <span className="text-xs text-muted tabular-nums">{x.passed}/{x.total}</span>
                    </div>
                    <Meter value={x.passed} total={x.total} />
                  </li>
                ))}
              </ul>
              <Detail>
                <p className="border-t border-ink/6 px-4 py-2.5 text-xs text-faint">{t("Tests réussis à la dernière exécution automatique. Pas une note.")}</p>
              </Detail>
            </Card>
          )}
          {a.exams.length > 0 && (
            <Card>
              <CardTitle>{t("Examens")}</CardTitle>
              <ul className="py-1">
                {a.exams.map((e) => (
                  <li key={e.label} className="flex min-h-9 items-center gap-2.5 px-4 text-sm">
                    <span className="min-w-0 flex-1 truncate">{e.label}</span>
                    <span className="text-xs text-muted tabular-nums">
                      {e.best ?? "—"}
                      {e.max !== null ? ` / ${e.max}` : ""}
                      {e.required !== null ? ` · ${t("requis {n}", { n: e.required })}` : ""}
                    </span>
                    {e.best !== null && e.required !== null && <Badge tone={e.best >= e.required ? "ok" : "warn"}>{e.best >= e.required ? t("atteint") : t("en dessous")}</Badge>}
                  </li>
                ))}
              </ul>
            </Card>
          )}
          {a.competencies.length > 0 && (
            <Card>
              <CardTitle>{t("Blocs de compétences")}</CardTitle>
              <ul className="py-1">
                {a.competencies.map((c) => (
                  <li key={c.name} className="flex min-h-9 items-center gap-2.5 px-4 text-sm">
                    <span className="min-w-0 flex-1 truncate">{c.name}</span>
                    <span className="shrink-0 text-xs text-muted tabular-nums">{t("{s} sécurisés · {r} atteignables · {a} disponibles", { s: c.secure ?? "—", r: c.reachable ?? "—", a: c.available ?? "—" })}</span>
                  </li>
                ))}
              </ul>
              <Detail>
                <p className="border-t border-ink/6 px-4 py-2.5 text-xs text-faint">{t("Crédits par bloc, comme MY Epitech les compte.")}</p>
              </Detail>
            </Card>
          )}
        </div>
      </div>
      {a.logtime.length > 0 && <Presence a={a} />}
      {a.notes.length > 0 && <p className="selectable text-xs text-faint">{t("Non disponible : {list}", { list: a.notes.join(" ") })}</p>}
    </>
  );
}

/** The figures that do not need a tile, on one hairline row: outcomes, projects, alerts, level. */
function Facts({ a }: { a: Academic }) {
  const done = a.units.reduce((n, u) => n + u.validated, 0);
  const all = a.units.reduce((n, u) => n + u.total, 0);
  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-2 border-y border-line py-2.5 text-sm">
      <span>
        <span className="font-medium tabular-nums">{all > 0 ? `${done}/${all}` : "—"}</span> <span className="text-muted">{all > 0 ? plural(a.units.length, "acquis d'apprentissage validés, sur {n} unité", "acquis d'apprentissage validés, sur {n} unités") : t("acquis d'apprentissage : non disponible")}</span>
      </span>
      <span>
        <span className="font-medium tabular-nums">{a.projectsTotal > 0 ? `${a.projectsDone}/${a.projectsTotal}` : "—"}</span> <span className="text-muted">{t("projets rendus / inscrits")}</span>
      </span>
      {a.globalAlert && (
        <span className="flex items-center gap-2">
          <span className="text-muted">{t("Niveau d'alerte MY Epitech")}</span>
          <Badge tone={a.globalAlert === "green" ? "ok" : a.globalAlert === "red" ? "danger" : "warn"}>{a.globalAlert}</Badge>
        </span>
      )}
      {a.creditsAtRisk.length > 0 && <span className="text-warn">{t("En danger : {list}", { list: a.creditsAtRisk.map(([u, c]) => `${u} (${c} cr.)`).join(", ") })}</span>}
      {a.creditsLost.length > 0 && (
        <span className="selectable min-w-0 text-muted" title={a.creditsLost.map(([u, c]) => `${u} : ${c} cr.`).join("\n")}>
          {t("Comptés perdus par MY Epitech : {c} crédits dans {n} unité(s)", { c: a.creditsLost.reduce((n, [, c]) => n + c, 0), n: a.creditsLost.length })}
        </span>
      )}
      {a.level !== null && (
        <span className="text-muted @3xl:ml-auto">
          {t("Niveau {n}", { n: a.level })}
          {a.xp !== null && ` · ${a.xp.toLocaleString(locale())} XP`}
          {a.xpToNext !== null && ` · ${t("{n} avant le suivant", { n: a.xpToNext.toLocaleString(locale()) })}`}
        </span>
      )}
    </div>
  );
}

const ALL = "*";

/** Marks by module, in as many columns as the page allows, with filters above them. */
function Marks({ marks }: { marks: MarkView[] }) {
  const [f, setF] = useState<MarkFilter>(NO_FILTER);
  const choices = useMemo(() => markChoices(marks), [marks]);
  const groups = groupMarks(filterMarks(marks, f));
  const filtered = f !== NO_FILTER && (f.stage || f.module || f.kind || f.query.trim());
  const pick = (key: "stage" | "module" | "kind") => (v: string) => setF({ ...f, [key]: v === ALL ? null : v });
  const options = (all: string, values: string[]) => [{ value: ALL, label: all }, ...values.map((v) => ({ value: v, label: v }))];
  return (
    <section aria-labelledby="notes-title" className="flex flex-col gap-3">
      <header className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h3 id="notes-title" className="text-sm font-medium text-fg">
          {t("Notes")}
        </h3>
        <span className="text-xs text-faint">
          {plural(marks.length, "{n} note", "{n} notes")} · {plural(choices.modules.length, "{n} module", "{n} modules")}
        </span>
        <div className="flex flex-wrap items-center gap-2 @3xl:ml-auto">
          {choices.stages.length > 1 && <Select size="sm" className="w-32" label={t("Cursus")} value={f.stage ?? ALL} onChange={pick("stage")} options={options(t("Tous les cursus"), choices.stages)} />}
          {choices.modules.length > 1 && <Select size="sm" className="w-48" label={t("Module")} value={f.module ?? ALL} onChange={pick("module")} options={options(t("Tous les modules"), choices.modules)} />}
          {choices.kinds.length > 1 && <Select size="sm" className="w-36" label={t("Type")} value={f.kind ?? ALL} onChange={pick("kind")} options={options(t("Tous les types"), choices.kinds)} />}
          <Input className="h-7 w-40 text-xs" placeholder={t("Chercher une note…")} value={f.query} onChange={(e) => setF({ ...f, query: e.target.value })} aria-label={t("Chercher une note")} />
          {filtered && (
            <Button size="sm" variant="ghost" onClick={() => setF(NO_FILTER)}>
              {t("Tout afficher")}
            </Button>
          )}
        </div>
      </header>
      {groups.length === 0 ? (
        <p className="py-2 text-sm text-muted">{t("Aucune note ne correspond à ces filtres.")}</p>
      ) : (
        <div className="grid grid-cols-1 items-start gap-4 @2xl:grid-cols-2 @6xl:grid-cols-3">
          {groups.map((g) => (
            <MarkGroupCard key={g.module ?? ""} g={g} />
          ))}
        </div>
      )}
    </section>
  );
}

const GROUP_CAP = 4;

function MarkGroupCard({ g }: { g: MarkGroup }) {
  const [open, setOpen] = useState(true);
  const [all, setAll] = useState(false);
  const rows = all ? g.marks : g.marks.slice(0, GROUP_CAP);
  return (
    <Card>
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="row-hover flex h-10 w-full items-center gap-2 px-4 text-left">
        {open ? <ChevronDown className="size-3.5 shrink-0 text-faint" /> : <ChevronRight className="size-3.5 shrink-0 text-faint" />}
        <span className="min-w-0 flex-1 truncate text-sm font-medium text-fg">{g.module ?? t("Sans module")}</span>
        {g.stage && <span className="shrink-0 font-mono text-2xs text-faint">{g.stage}</span>}
        <span className="shrink-0 text-xs text-muted">{plural(g.marks.length, "{n} note", "{n} notes")}</span>
      </button>
      {open && (
        <>
          <ul className="border-t border-line py-1">
            {rows.map((m) => (
              <MarkRow key={m.key} m={m} />
            ))}
          </ul>
          {g.marks.length > GROUP_CAP && (
            <button type="button" className="w-full border-t border-ink/6 px-4 py-2 text-left text-xs text-muted hover:text-fg" onClick={() => setAll(!all)}>
              {all ? t("Réduire") : t("Tout voir ({n})", { n: g.marks.length })}
            </button>
          )}
        </>
      )}
    </Card>
  );
}

function MarkRow({ m }: { m: MarkView }) {
  const said = [m.evaluator && t("Par {n}", { n: m.evaluator }), m.comment].filter(Boolean).join("\n");
  return (
    <li title={[m.title, said].filter(Boolean).join("\n")} className="flex min-h-9 items-center gap-2.5 px-4 text-sm">
      <span className="min-w-0 flex-1 truncate">
        {m.kind && <span className="text-muted">{m.kind}</span>}
        {m.kind && m.name && <span className="text-faint"> · </span>}
        {m.name && <span className="text-fg">{m.name}</span>}
      </span>
      {m.comment && <MessageSquareText className="size-3.5 shrink-0 text-faint" aria-label={t("Commentaire")} />}
      {m.date && <span className="shrink-0 text-xs text-faint tabular-nums">{markDay(m.date)}</span>}
      <span className="w-12 shrink-0 text-right font-mono text-sm tabular-nums" title={m.mark === null ? t("Pas encore noté") : undefined}>
        {markValue(m.mark)}
      </span>
    </li>
  );
}

/** Presence per day, with the period chosen above the chart and its total beside the title. */
function Presence({ a }: { a: Academic }) {
  const [span, setSpan] = useState<14 | 30 | 0>(30);
  const recent = span ? a.logtime.slice(-span) : a.logtime;
  const logged = recent.reduce((n, d) => n + d.mine, 0);
  return (
    <Card>
      <CardTitle
        right={
          <span className="flex gap-1" role="group" aria-label={t("Période")}>
            {([14, 30, 0] as const).map((s) => (
              <Button key={s} size="sm" variant={span === s ? "secondary" : "ghost"} aria-pressed={span === s} onClick={() => setSpan(s)}>
                {s ? t("{n} j", { n: s }) : t("Tout")}
              </Button>
            ))}
          </span>
        }
      >
        {t("Temps de présence par jour")}
        <span className="text-xs font-normal text-muted tabular-nums">· {t("{h} sur {n} jours", { h: hours(logged), n: recent.length })}</span>
      </CardTitle>
      <div className="px-4 pt-4 pb-3">
        <Columns everyLabel={Math.max(1, Math.ceil(recent.length / 10))} data={recent.map((d) => ({ key: d.date, label: shortDay(d.date), value: Math.round((d.mine / 3600) * 10) / 10, tip: `${shortDay(d.date)} : ${hours(d.mine)}${d.promo !== null ? ` · ${t("moyenne de la promotion {h}", { h: hours(d.promo) })}` : ""}` }))} />
        <Detail>
          <p className="mt-2 text-xs text-faint">{t("Heures relevées par les outils du campus, en heures. Survole un jour pour la moyenne de la promotion.")}</p>
        </Detail>
      </div>
    </Card>
  );
}

function UnitRow({ u }: { u: Academic["units"][number] }) {
  const [open, setOpen] = useState(false);
  return (
    <li className="border-b border-ink/6 last:border-b-0">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="row-hover flex w-full items-center gap-2.5 px-4 py-2 text-left">
        {open ? <ChevronDown className="size-3.5 shrink-0 text-faint" /> : <ChevronRight className="size-3.5 shrink-0 text-faint" />}
        <span className="min-w-0 flex-1">
          <span className="mb-1 flex items-baseline gap-2 text-sm">
            <span className="min-w-0 flex-1 truncate">{u.title}</span>
            <span className="shrink-0 text-xs text-muted">{t("{v}/{n} acquis", { v: u.validated, n: u.total })}</span>
            {u.credits !== null && <span className="w-14 shrink-0 text-right text-xs text-faint">{u.credits} cr.</span>}
          </span>
          <Meter value={u.validated} total={u.total} />
        </span>
        {u.grade && <Badge tone={u.grade === "in progress" ? "neutral" : "accent"}>{u.grade === "in progress" ? t("en cours") : u.grade}</Badge>}
      </button>
      {open && (
        <ul className="pb-2 pl-[42px] text-xs">
          {u.outcomes.length === 0 && <li className="py-1 text-faint">{t("Aucun acquis listé.")}</li>}
          {u.outcomes.map((o) => (
            <li key={o.title} className="flex items-baseline gap-2 py-0.5 pr-4">
              <span className={o.validated ? "text-ok" : "text-faint"}>{o.validated ? "✓" : "○"}</span>
              <span className="min-w-0 flex-1 text-muted">
                {o.title}
                {o.mandatory && <span className="text-warn"> · {t("obligatoire")}</span>}
              </span>
              {o.points !== null && o.total !== null && <span className="shrink-0 text-faint">{o.points}/{o.total} pts</span>}
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}
