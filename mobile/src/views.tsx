// The five tabs. Read-only: everything comes from the encrypted copies of the computer.
import { useState } from "preact/hooks";
import {
  addDays,
  dueLabel,
  dueSoon,
  groupTasks,
  hhmm,
  isoDay,
  itemsOn,
  minutes,
  nowAndNext,
  parseDay,
  projectNames,
  week,
  weekStart,
  type AgendaItem,
  type Copies,
  type TaskGroup,
} from "./data";
import { getLang, t } from "./i18n";
import { Left, Right } from "./icons";
import type { FriendLive } from "./sync";

const locale = () => (getLang() === "en" ? "en-GB" : "fr-FR");
const longDay = (day: string) => parseDay(day).toLocaleDateString(locale(), { weekday: "long", day: "numeric", month: "long" });
const shortDay = (day: string) => parseDay(day).toLocaleDateString(locale(), { weekday: "long", day: "numeric" });

function Empty({ children }: { children: string }) {
  return <p class="empty-line">{children}</p>;
}

function Section({ title, count, children }: { title: string; count?: number; children: preact.ComponentChildren }) {
  return (
    <section class="section">
      <h2 class="section-head">
        {title}
        {count !== undefined && <span class="count">{count}</span>}
      </h2>
      {children}
    </section>
  );
}

const KIND: Record<AgendaItem["kind"], string> = {
  deadline: "Rendu",
  start: "Début",
  activity: "Activité",
  event: "Événement",
  holiday: "Congé",
  plan: "Planning",
};

function AgendaRow({ i }: { i: AgendaItem }) {
  const start = hhmm(i.start);
  const end = hhmm(i.end);
  const sub = [i.module, i.room].filter(Boolean).join(" · ");
  return (
    <li class={`row${i.cancelled ? " cancelled" : ""}${i.done ? " done" : ""}`}>
      <span class="row-time">{start ? (end ? `${start}–${end}` : start) : t("journée")}</span>
      <div class="row-main">
        <div class="row-title">
          {i.exam && <span class="mark urgent">{t("examen")}</span>}
          {i.kind === "deadline" && !i.exam && <span class="mark urgent">{t("rendu")}</span>}
          {i.mandatory && !i.exam && <span class="mark">{t("obligatoire")}</span>}
          {i.title}
        </div>
        <div class="row-sub">
          {t(KIND[i.kind])}
          {sub && ` · ${sub}`}
          {i.cancelled && ` · ${t("annulé")}`}
        </div>
      </div>
    </li>
  );
}

// ───────────── Aujourd'hui ─────────────

export function Today({ c, now }: { c: Copies; now: Date }) {
  const today = isoDay(now);
  const items = itemsOn(c.agenda, today);
  const { now: current, next } = nowAndNext(items, now);
  const hero = current ?? next;
  const due = dueSoon(c.projects, c.agenda, today).slice(0, 5);
  const groups = c.tasks ? groupTasks(c.tasks.tasks, today).filter((g) => g.group === "late" || g.group === "today") : [];
  const tasks = groups.flatMap((g) => g.tasks.map((task) => ({ task, late: g.group === "late" })));
  const s = c.stats;
  return (
    <>
      <h1 class="day-title">{longDay(today)}</h1>
      {c.agenda && (
        <div class="hero">
          <div class="hero-label">
            <span class={`dot ${current ? "urgent" : "accent"}`} />
            {current ? t("Maintenant") : next ? t("Ensuite, à {h}", { h: hhmm(next.start) ?? "" }) : t("Plus rien de prévu aujourd'hui")}
          </div>
          {hero ? (
            <>
              <div class="hero-title">{hero.title}</div>
              <div class="hero-meta">
                <span class="mono">{[hhmm(hero.start), hhmm(hero.end)].filter(Boolean).join("–")}</span>
                {hero.room && <span>{hero.room}</span>}
                {hero.module && <span>{hero.module}</span>}
              </div>
            </>
          ) : (
            <div class="hero-meta">{items.length ? t("{n} élément(s) aujourd'hui, tous passés.", { n: items.length }) : t("Ton agenda est libre.")}</div>
          )}
        </div>
      )}

      {(c.projects || c.agenda) && (
        <Section title={t("Rendus à venir")} count={due.length}>
          {due.length ? (
            <ul class="rows">
              {due.map((d) => (
                <li class="row" key={`${d.title}${d.day}`}>
                  <div class="row-main">
                    <div class="row-title">{d.title}</div>
                    {d.module && <div class="row-sub">{d.module}</div>}
                  </div>
                  <span class="row-end">{d.inDays <= 2 ? <span class="mark urgent">{dueLabel(d.inDays)}</span> : dueLabel(d.inDays)}</span>
                </li>
              ))}
            </ul>
          ) : (
            <Empty>{t("Aucun rendu dans les deux semaines.")}</Empty>
          )}
        </Section>
      )}

      {c.tasks && (
        <Section title={t("Tâches du jour")} count={tasks.length}>
          {tasks.length ? (
            <ul class="rows">
              {tasks.map(({ task, late }) => (
                <li class="row" key={task.id}>
                  <div class="row-main">
                    <div class="row-title">{task.title}</div>
                  </div>
                  <span class={`row-end${late ? " warn-text" : ""}`}>{late ? t("en retard") : t("aujourd'hui")}</span>
                </li>
              ))}
            </ul>
          ) : (
            <Empty>{t("Rien d'urgent dans tes tâches.")}</Empty>
          )}
        </Section>
      )}

      {s && (
        <Section title={t("Ta semaine")}>
          <div class="figures">
            <Figure value={minutes(s.todayMinutes)} label={t("travaillé aujourd'hui")} />
            <Figure value={minutes(s.weekMinutes)} label={t("sur 7 jours")} />
            <Figure value={String(s.tasksDoneWeek)} label={t("tâches faites en 7 jours")} />
            <Figure value={String(s.tasksOpen)} label={t("tâches ouvertes")} />
          </div>
        </Section>
      )}
      {!c.agenda && !c.projects && !c.tasks && !c.stats && <NothingShared />}
    </>
  );
}

function Figure({ value, label }: { value: string; label: string }) {
  return (
    <div class="figure">
      <div class="figure-value">{value}</div>
      <div class="figure-label">{label}</div>
    </div>
  );
}

function NothingShared() {
  return (
    <div class="notice">
      <div>
        <strong>{t("Rien n'est partagé pour l'instant.")}</strong> {t("Sur ton ordinateur : Réglages › Confidentialité › Mobile, active les catégories à recevoir ici.")}
      </div>
    </div>
  );
}

// ───────────── Agenda ─────────────

export function AgendaView({ c, now, initial }: { c: Copies; now: Date; initial?: "day" | "week" }) {
  const today = isoDay(now);
  const [mode, setMode] = useState<"day" | "week">(initial ?? "day");
  const [day, setDay] = useState(today);
  const [monday, setMonday] = useState(weekStart(today));
  if (!c.agenda) return <NotShared what={t("l'agenda")} />;
  return (
    <>
      <div class="toolbar">
        <div class="seg" role="group" aria-label={t("Vue")}>
          <button aria-pressed={mode === "day"} onClick={() => setMode("day")}>
            {t("Jour")}
          </button>
          <button aria-pressed={mode === "week"} onClick={() => setMode("week")}>
            {t("Semaine")}
          </button>
        </div>
      </div>
      {mode === "day" ? (
        <>
          <div class="toolbar">
            <button class="icon-btn" aria-label={t("Jour précédent")} onClick={() => setDay(addDays(day, -1))}>
              <Left />
            </button>
            <span class="grow">{day === today ? t("Aujourd'hui") : shortDay(day)}</span>
            <button class="icon-btn" aria-label={t("Jour suivant")} onClick={() => setDay(addDays(day, 1))}>
              <Right />
            </button>
          </div>
          {day !== today && <p class="faint small" style={{ textAlign: "center", margin: 0 }}>{longDay(day)}</p>}
          <DayList items={itemsOn(c.agenda, day)} />
        </>
      ) : (
        <>
          <div class="toolbar">
            <button class="icon-btn" aria-label={t("Semaine précédente")} onClick={() => setMonday(addDays(monday, -7))}>
              <Left />
            </button>
            <span class="grow">{t("Semaine du {d}", { d: parseDay(monday).toLocaleDateString(locale(), { day: "numeric", month: "long" }) })}</span>
            <button class="icon-btn" aria-label={t("Semaine suivante")} onClick={() => setMonday(addDays(monday, 7))}>
              <Right />
            </button>
          </div>
          {week(c.agenda, monday).map((d) => (
            <div class={`week-day${d.day === today ? " today" : ""}`} key={d.day}>
              <h3>
                <button class="day-link" onClick={() => (setDay(d.day), setMode("day"))}>
                  {shortDay(d.day)}
                </button>
                <span class="faint small">{d.items.length ? d.items.length : ""}</span>
              </h3>
              {d.items.length ? (
                <ul class="rows">
                  {d.items.map((i, n) => (
                    <AgendaRow i={i} key={n} />
                  ))}
                </ul>
              ) : (
                <Empty>{t("Rien de prévu.")}</Empty>
              )}
            </div>
          ))}
        </>
      )}
    </>
  );
}

function DayList({ items }: { items: AgendaItem[] }) {
  if (!items.length) return <Empty>{t("Rien de prévu ce jour-là.")}</Empty>;
  return (
    <ul class="rows" style={{ marginTop: "8px" }}>
      {items.map((i, n) => (
        <AgendaRow i={i} key={n} />
      ))}
    </ul>
  );
}

function NotShared({ what }: { what: string }) {
  return (
    <div class="notice">
      <div>
        <strong>{t("Ton ordinateur ne partage pas {what}.", { what })}</strong> {t("Active-le dans Réglages › Confidentialité › Mobile.")}
      </div>
    </div>
  );
}

// ───────────── Projets ─────────────

const STAGES: Record<string, string> = {
  idea: "Idée",
  concept: "Concept",
  prototype: "Prototype",
  mvp: "MVP",
  dev: "Développement",
  final: "Version finale",
  pitch: "Pitch",
  done: "Terminé",
};

export function ProjectsView({ c, now }: { c: Copies; now: Date }) {
  if (!c.projects) return <NotShared what={t("les projets")} />;
  const today = isoDay(now);
  const school = [...c.projects.school].sort((a, b) => (a.day ?? "9").localeCompare(b.day ?? "9"));
  return (
    <>
      <Section title={t("École")} count={school.length}>
        {school.length ? (
          <ul class="rows">
            {school.map((p) => {
              const n = p.day ? Math.round((parseDay(p.day).getTime() - parseDay(today).getTime()) / 86_400_000) : null;
              return (
                <li class="row" key={p.id || p.title}>
                  <span class={`dot ${p.state === "overdue" ? "danger" : n !== null && n <= 2 ? "urgent" : "accent"}`} style={{ marginTop: "8px" }} />
                  <div class="row-main">
                    <div class="row-title">{p.title}</div>
                    <div class="row-sub">{[p.module, p.day && parseDay(p.day).toLocaleDateString(locale(), { day: "numeric", month: "short" })].filter(Boolean).join(" · ")}</div>
                  </div>
                  <span class={`row-end${p.state === "overdue" ? " danger-text" : ""}`}>{n === null ? "—" : p.state === "overdue" ? t("en retard") : dueLabel(n)}</span>
                </li>
              );
            })}
          </ul>
        ) : (
          <Empty>{t("Aucun projet d'école en cours.")}</Empty>
        )}
      </Section>
      <Section title="HUB" count={c.projects.hub.length}>
        {c.projects.hub.length ? (
          <ul class="rows">
            {c.projects.hub.map((p) => (
              <li class="row" key={p.id}>
                <div class="row-main">
                  <div class="row-title">{p.title}</div>
                </div>
                <span class="row-end">{t(STAGES[p.stage] ?? p.stage)}</span>
              </li>
            ))}
          </ul>
        ) : (
          <Empty>{t("Aucun projet personnel.")}</Empty>
        )}
      </Section>
    </>
  );
}

// ───────────── Organisation ─────────────

const GROUP: Record<TaskGroup, string> = {
  late: "En retard",
  today: "Aujourd'hui",
  week: "Cette semaine",
  later: "Plus tard",
  someday: "Sans échéance",
  done: "Faites ces 7 derniers jours",
};

export function TasksView({ c, now }: { c: Copies; now: Date }) {
  if (!c.tasks) return <NotShared what={t("les tâches")} />;
  const today = isoDay(now);
  const names = projectNames(c.projects);
  const groups = groupTasks(c.tasks.tasks, today);
  if (!groups.length) return <Empty>{t("Aucune tâche.")}</Empty>;
  return (
    <>
      {groups.map((g) => (
        <Section title={t(GROUP[g.group])} count={g.tasks.length} key={g.group}>
          <ul class="rows">
            {g.tasks.map((task) => {
              const sub = [task.dueDay && g.group !== "today" ? parseDay(task.dueDay).toLocaleDateString(locale(), { weekday: "short", day: "numeric", month: "short" }) : null, task.project ? names.get(task.project) : null].filter(Boolean).join(" · ");
              return (
                <li class={`row${task.done ? " done" : ""}`} key={task.id}>
                  <span class={`mono ${task.priority >= 3 ? "warn-text" : "faint"}`} style={{ width: "22px", paddingTop: "2px" }} aria-label={t("priorité {n}", { n: task.priority })}>
                    {task.priority > 0 ? "!".repeat(task.priority) : ""}
                  </span>
                  <div class="row-main">
                    <div class="row-title">{task.title}</div>
                    {sub && <div class="row-sub">{sub}</div>}
                  </div>
                </li>
              );
            })}
          </ul>
        </Section>
      ))}
    </>
  );
}

// ───────────── TekConnect ─────────────

const STATUS: Record<string, [string, string]> = {
  online: ["ok", "en ligne"],
  away: ["", "absent"],
  busy: ["danger", "occupé"],
  offline: ["", "hors ligne"],
  invisible: ["", "hors ligne"],
};

export function ConnectView({ c, friends }: { c: Copies; friends: FriendLive[] | null }) {
  const dir = new Map((c.presence?.friends ?? []).map((f) => [f.accountId, f.name]));
  const list = (friends ?? []).map((f) => ({ ...f, name: dir.get(f.accountId) ?? t("Ami") }));
  list.sort((a, b) => Number(b.status === "online") - Number(a.status === "online") || a.name.localeCompare(b.name));
  const online = list.filter((f) => f.status === "online" || f.status === "away" || f.status === "busy").length;
  return (
    <>
      <Section title={t("Tes amis")} count={list.length}>
        {friends === null ? (
          <Empty>{t("La présence n'est pas activée pour ce téléphone.")}</Empty>
        ) : list.length ? (
          <ul class="rows">
            {list.map((f) => {
              const [tone, label] = STATUS[f.status] ?? ["", f.status];
              return (
                <li class="row" key={f.accountId}>
                  <span class={`dot ${tone}`} style={{ marginTop: "8px" }} />
                  <div class="row-main">
                    <div class="row-title">{f.name}</div>
                  </div>
                  <span class="row-end">{t(label)}</span>
                </li>
              );
            })}
          </ul>
        ) : (
          <Empty>{t("Aucun ami pour l'instant.")}</Empty>
        )}
      </Section>
      <p class="faint small">{friends && t("{n} en ligne. Mis à jour à chaque ouverture ; les noms viennent de ton ordinateur, chiffrés.", { n: online })}</p>
    </>
  );
}
