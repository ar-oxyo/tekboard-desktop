// Today: what to know now. In the morning the day ahead, in the day the next event with the
// time left and its room, in the evening tomorrow. Never a stack of statistics.
import {
  addDays,
  daysBetween,
  dueLabel,
  dueSoon,
  focusOf,
  freshness,
  hhmm,
  hourRange,
  isoDay,
  itemsOn,
  minutes,
  minutesUntil,
  newest,
  nowAndNext,
  nowMinutes,
  placeDay,
  rhythmOf,
  splitDay,
  topTasks,
  projectNames,
  type AgendaItem,
  type Copies,
  type Focus,
  type Task,
} from "./data";
import { EventRow, Where, tone } from "./events";
import { t } from "./i18n";
import { Right } from "./icons";
import { Empty, Fresh, ScreenHead, Section, longDay, type Chrome } from "./ui";

const count = (n: number) => (n === 1 ? t("1 événement") : t("{n} événements", { n }));
const dayOf = (c: Copies, day: string) => itemsOn(c.agenda, day).filter((i) => !i.cancelled);

export function Today({ c, now, chrome, goAgenda }: { c: Copies; now: Date; chrome: Chrome; goAgenda: (day: string) => void }) {
  const today = isoDay(now);
  const tomorrow = addDays(today, 1);
  const items = dayOf(c, today);
  const focus = focusOf(items, now);
  const due = dueSoon(c.projects, c.agenda, today).slice(0, 3);
  const tasks = c.tasks ? topTasks(c.tasks.tasks, today) : [];
  const names = projectNames(c.projects);
  const rhythm = rhythmOf(c.stats);
  const fresh = freshness(newest(c), Math.floor(now.getTime() / 1000));
  const nothing = !c.agenda && !c.projects && !c.tasks && !c.stats;
  return (
    <>
      <ScreenHead kicker={t("Aujourd'hui")} title={longDay(today)} chrome={chrome} />
      {c.agenda && <Hero c={c} focus={focus} now={now} today={today} tomorrow={tomorrow} go={goAgenda} />}
      {c.agenda && focus !== "tomorrow" && <TomorrowLink items={dayOf(c, tomorrow)} go={() => goAgenda(tomorrow)} />}
      {due.length > 0 && (
        <Section title={t("Rendus à venir")}>
          <ul class="list">
            {due.map((d) => (
              <li class="line" key={`${d.title}${d.day}`}>
                <span class="line-main">
                  <span class="line-title">{d.title}</span>
                  {d.module && <span class="line-sub">{d.module}</span>}
                </span>
                <span class={`when${d.inDays <= 1 ? " urgent" : ""}`}>{dueLabel(d.inDays)}</span>
              </li>
            ))}
          </ul>
        </Section>
      )}
      {tasks.length > 0 && (
        <Section title={t("À faire en priorité")}>
          <ul class="list">
            {tasks.map((task) => (
              <TaskLine task={task} today={today} project={task.project ? names.get(task.project) : undefined} key={task.id} />
            ))}
          </ul>
        </Section>
      )}
      {c.tasks && c.projects && !due.length && !tasks.length && c.agenda && <Empty>{t("Rien d'urgent : tes rendus et tes tâches sont à jour.")}</Empty>}
      {rhythm && (
        <Section title={t("Logtime")}>
          <Rhythm total={rhythm.dayMinutes.reduce((a, b) => a + b, 0)} goal={rhythm.weekGoalMinutes} days={rhythm.dayMinutes} todayIndex={(now.getDay() + 6) % 7} />
        </Section>
      )}
      {nothing && (
        <div class="state-card">
          <strong>{t("Rien n'est partagé pour l'instant.")}</strong>
          <span>{t("Sur ton ordinateur : Réglages › Confidentialité › Mobile, active les catégories à recevoir ici.")}</span>
        </div>
      )}
      {!nothing && <Fresh {...fresh} />}
    </>
  );
}

export function TaskLine({ task, today, project }: { task: Task; today: string; project?: string }) {
  const n = task.dueDay ? daysBetween(today, task.dueDay) : null;
  const late = n !== null && n < 0;
  return (
    <li class={`line prio-${Math.min(3, task.priority)}`}>
      <span class="line-main">
        <span class="line-title">{task.title}</span>
        {project && <span class="line-sub">{project}</span>}
      </span>
      {n !== null && <span class={`when${late || n === 0 ? " urgent" : ""}`}>{late ? t("en retard") : dueLabel(n)}</span>}
    </li>
  );
}

// ───────────── the hero ─────────────

function Hero({ c, focus, now, today, tomorrow, go }: { c: Copies; focus: Focus; now: Date; today: string; tomorrow: string; go: (day: string) => void }) {
  const items = dayOf(c, today);
  const { now: current, next } = nowAndNext(items, now);
  if (focus === "now") {
    const ev = (current ?? next)!;
    const left = current ? minutesUntil(ev.end!, now) : minutesUntil(ev.start!, now);
    const after = items.filter((i) => i !== ev && i.start && new Date(i.start).getTime() >= new Date(ev.end ?? ev.start!).getTime());
    const total = current ? Math.max(1, minutesUntil(ev.end!, new Date(ev.start!))) : 1;
    return (
      <>
        <div class={`hero tone-${tone(ev)}`}>
          <div class="hero-label">
            <span class={`dot ${current ? "urgent" : "accent"}`} />
            {current ? t("Maintenant") : t("Ensuite")}
          </div>
          <div class="hero-big">{current ? t("encore {d}", { d: minutes(Math.max(left, 0)) }) : left <= 0 ? t("maintenant") : t("dans {d}", { d: minutes(left) })}</div>
          <div class="hero-title">{ev.title}</div>
          <div class="hero-meta">
            <span class="mono">
              {hhmm(ev.start)}
              {ev.end ? `–${hhmm(ev.end)}` : ""}
            </span>
            <Where i={ev} />
          </div>
          {current && (
            <div class="meter" aria-hidden="true">
              <i style={{ width: `${Math.min(100, Math.max(4, ((total - left) / total) * 100))}%` }} />
            </div>
          )}
        </div>
        <DayBar items={items} day={today} now={now} />
        {after.length > 0 && (
          <Section title={t("Plus tard aujourd'hui")} count={after.length}>
            <ul class="events">
              {after.slice(0, 4).map((i) => (
                <EventRow i={i} key={i.title + i.start} onOpen={() => go(today)} />
              ))}
            </ul>
          </Section>
        )}
      </>
    );
  }
  const day = focus === "day" ? today : tomorrow;
  const list = dayOf(c, day);
  const timed = list.filter((i) => i.start);
  const first = timed[0];
  return (
    <>
      <div class="hero">
        <div class="hero-label">
          <span class="dot accent" />
          {focus === "day" ? t("Ta journée") : t("Demain")}
        </div>
        {focus === "tomorrow" && <div class="hero-sub">{longDay(tomorrow)}</div>}
        <div class="hero-big">{list.length ? count(list.length) : t("Rien de prévu")}</div>
        {first ? (
          <div class="hero-meta">
            <span>{t("Premier : {h}", { h: hhmm(first.start) ?? "" })}</span>
            <Where i={first} />
          </div>
        ) : (
          <div class="hero-meta">{list.length ? t("Rien d'horaire fixé.") : focus === "day" ? t("Ton agenda est libre.") : t("Tu peux souffler.")}</div>
        )}
      </div>
      {list.length > 0 && <DayBar items={list} day={day} now={focus === "day" ? now : undefined} />}
      {list.length > 0 && (
        <ul class="events">
          {list.slice(0, 6).map((i) => (
            <EventRow i={i} key={i.title + i.start} now={focus === "day" ? now : undefined} onOpen={() => go(day)} />
          ))}
        </ul>
      )}
      {list.length > 6 && (
        <button class="more" onClick={() => go(day)}>
          {t("Tout voir dans l'agenda")}
          <Right />
        </button>
      )}
    </>
  );
}

function TomorrowLink({ items, go }: { items: AgendaItem[]; go: () => void }) {
  const first = items.find((i) => i.start);
  return (
    <button class="tomorrow" onClick={go}>
      <span class="tomorrow-main">
        <span class="tomorrow-title">{t("Demain")}</span>
        <span class="tomorrow-sub">{items.length ? [count(items.length), first ? t("dès {h}", { h: hhmm(first.start) ?? "" }) : null].filter(Boolean).join(" · ") : t("Rien de prévu")}</span>
      </span>
      <Right />
    </button>
  );
}

/** The day at a glance: a thin band, one block per timed item, a mark for now. */
function DayBar({ items, day, now }: { items: AgendaItem[]; day: string; now?: Date }) {
  const placed = placeDay(splitDay(items, day).timed);
  if (!placed.length) return null;
  const nm = now && isoDay(now) === day ? nowMinutes(now) : undefined;
  // A hand-in at 23:42 must not stretch the band: it sits at the edge.
  const { from, to } = hourRange(placed.filter((p) => p.item.kind !== "deadline"), nm);
  const span = (to - from) * 60;
  const pct = (m: number) => `${(Math.max(0, Math.min(span, m - from * 60)) / span) * 100}%`;
  return (
    <div class="daybar" role="img" aria-label={t("Aperçu de la journée")}>
      <div class="daybar-track">
        {placed.map((p) => (
          <i class={`tone-${tone(p.item)}`} style={{ left: pct(p.start), width: `calc(${pct(Math.max(p.end, p.start + 20))} - ${pct(p.start)})` }} key={p.item.title + p.start} />
        ))}
        {nm !== undefined && <b style={{ left: pct(nm) }} />}
      </div>
      <div class="daybar-hours">
        <span>{from} h</span>
        <span>{to} h</span>
      </div>
    </div>
  );
}

function Rhythm({ total, goal, days, todayIndex }: { total: number; goal: number; days: number[]; todayIndex: number }) {
  const max = Math.max(...days, goal / 5, 1);
  return (
    <div class="rhythm">
      <div class="rhythm-line">
        <span class="rhythm-big">{minutes(total)}</span>
        <span class="faint">{t("sur {g} cette semaine", { g: minutes(goal) })}</span>
      </div>
      <div class="meter">
        <i style={{ width: `${Math.min(100, (total / goal) * 100)}%` }} />
      </div>
      <div class="bars" aria-hidden="true">
        {days.map((m, k) => (
          <i class={k === todayIndex ? "today" : ""} style={{ height: `${Math.max(4, (m / max) * 100)}%` }} key={k} />
        ))}
      </div>
    </div>
  );
}
