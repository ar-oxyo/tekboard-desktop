// Agenda: one day at a time, a week strip to choose it, a swipe to change it, a timeline
// where simultaneous items sit side by side. No weekly grid: it does not fit a phone.
import { useEffect, useRef, useState } from "preact/hooks";
import { addDays, freshness, hhmm, hourRange, isoDay, itemsOn, newest, nowMinutes, parseDay, placeDay, splitDay, weekStart, MIN_SLOT, type AgendaItem, type Copies, type Placed } from "./data";
import { Flags, kindLabel, tone } from "./events";
import { t } from "./i18n";
import { Left, Pin, Right } from "./icons";
import { Empty, Fresh, NotShared, ScreenHead, locale, longDay, shortDate, type Chrome } from "./ui";

const HOUR = 64;
const GUTTER = 48;

export interface Jump {
  day: string;
  n: number;
}

function useSwipe(step: (d: -1 | 1) => void) {
  const from = useRef<{ x: number; y: number } | null>(null);
  return {
    onPointerDown: (e: PointerEvent) => {
      from.current = { x: e.clientX, y: e.clientY };
    },
    onPointerUp: (e: PointerEvent) => {
      const s = from.current;
      from.current = null;
      if (!s) return;
      const dx = e.clientX - s.x;
      const dy = e.clientY - s.y;
      if (Math.abs(dx) > 56 && Math.abs(dx) > Math.abs(dy) * 1.6) step(dx < 0 ? 1 : -1);
    },
    onPointerCancel: () => {
      from.current = null;
    },
  };
}

export function AgendaView({ c, now, chrome, jump }: { c: Copies; now: Date; chrome: Chrome; jump?: Jump }) {
  const today = isoDay(now);
  const [day, setDay] = useState(jump?.day ?? today);
  const [dir, setDir] = useState<"next" | "prev" | "">("");
  const go = (d: string) => {
    setDir(d > day ? "next" : d < day ? "prev" : "");
    setDay(d);
  };
  useEffect(() => {
    if (jump) go(jump.day);
  }, [jump?.n]);
  const body = useSwipe((s) => go(addDays(day, s)));
  const strip = useSwipe((s) => go(addDays(day, s * 7)));
  if (!c.agenda) return (
    <>
      <ScreenHead title={t("Agenda")} chrome={chrome} />
      <NotShared what={t("l'agenda")} />
    </>
  );
  const monday = weekStart(day);
  const days = Array.from({ length: 7 }, (_, k) => addDays(monday, k));
  const month = parseDay(day).toLocaleDateString(locale(), { month: "long", year: "numeric" });
  const items = itemsOn(c.agenda, day);
  const fresh = freshness(newest(c), Math.floor(now.getTime() / 1000));
  return (
    <>
      <ScreenHead kicker={month} title={day === today ? t("Aujourd'hui") : parseDay(day).toLocaleDateString(locale(), { weekday: "long", day: "numeric" })} chrome={chrome}>
        <div class="strip-bar">
          <button class="icon-btn" aria-label={t("Semaine précédente")} onClick={() => go(addDays(day, -7))}>
            <Left />
          </button>
          <div class="strip" {...strip}>
            {days.map((d) => {
              const list = itemsOn(c.agenda, d);
              const date = parseDay(d);
              return (
                <button class={`chip${d === day ? " on" : ""}${d === today ? " today" : ""}`} aria-pressed={d === day} aria-label={longDay(d)} onClick={() => go(d)} key={d}>
                  <span class="chip-wd">{date.toLocaleDateString(locale(), { weekday: "narrow" })}</span>
                  <span class="chip-n">{date.getDate()}</span>
                  <span class="chip-dots">{list.length > 0 && <i class={list.some((i) => i.exam || i.kind === "deadline") ? "urgent" : ""} />}</span>
                </button>
              );
            })}
          </div>
          <button class="icon-btn" aria-label={t("Semaine suivante")} onClick={() => go(addDays(day, 7))}>
            <Right />
          </button>
        </div>
        {day !== today && (
          <button class="link-btn" onClick={() => go(today)}>
            {t("Revenir à aujourd'hui")}
          </button>
        )}
      </ScreenHead>
      <div class={`day-body ${dir}`} key={day} {...body}>
        <DayView items={items} day={day} now={now} all={c.agenda.items} go={go} />
      </div>
      <Fresh {...fresh} />
    </>
  );
}

function DayView({ items, day, now, all, go }: { items: AgendaItem[]; day: string; now: Date; all: AgendaItem[]; go: (d: string) => void }) {
  const { allDay, timed } = splitDay(items, day);
  const placed = placeDay(timed);
  const isToday = isoDay(now) === day;
  const nm = isToday ? nowMinutes(now) : undefined;
  const line = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (isToday) line.current?.scrollIntoView({ block: "center" });
  }, [isToday]);
  if (!items.length) {
    const next = all.filter((i) => i.day > day && !i.cancelled).sort((a, b) => a.day.localeCompare(b.day))[0];
    return (
      <div class="free">
        <Empty>{t("Rien de prévu ce jour-là.")}</Empty>
        {next && (
          <button class="link-btn" onClick={() => go(next.day)}>
            {t("Prochain jour chargé : {d}", { d: shortDate(next.day) })}
          </button>
        )}
      </div>
    );
  }
  const { from, to } = hourRange(placed, nm);
  const y = (m: number) => ((m - from * 60) * HOUR) / 60;
  return (
    <>
      {allDay.length > 0 && (
        <ul class="allday">
          {allDay.map((i, n) => (
            <li class={`tone-${tone(i)}`} key={n}>
              <Flags i={i} />
              <span>{i.title}</span>
              <small>{kindLabel(i)}</small>
            </li>
          ))}
        </ul>
      )}
      {placed.length > 0 && (
        <div class="timeline" style={{ height: `${(to - from) * HOUR}px` }}>
          {Array.from({ length: to - from + 1 }, (_, k) => (
            <div class="hour" style={{ top: `${k * HOUR}px` }} key={k}>
              <span>{String(from + k).padStart(2, "0")}:00</span>
            </div>
          ))}
          {placed.map((p, n) => (
            <Block p={p} top={y(p.start)} key={n} />
          ))}
          {nm !== undefined && (
            <div class="nowline" ref={line} style={{ top: `${y(nm)}px` }}>
              <span>{hhmm(now.toISOString())}</span>
            </div>
          )}
        </div>
      )}
    </>
  );
}

function Block({ p, top }: { p: Placed; top: number }) {
  const i = p.item;
  const h = (Math.max(p.end - p.start, MIN_SLOT) * HOUR) / 60 - 3;
  // What fits: a line of time, the title on as many lines as are left, then the room.
  const avail = h - 12;
  const showTime = avail >= 32;
  const lines = Math.max(1, Math.min(3, Math.floor((avail - (showTime ? 16 : 0)) / 17)));
  const showRoom = !!i.room && avail - (showTime ? 16 : 0) - lines * 17 >= 16;
  return (
    <div
      class={`slot tone-${tone(i)}${i.mandatory || i.exam ? " strong" : ""}`}
      style={{ top: `${top + 1}px`, height: `${h}px`, left: `calc(${GUTTER}px + (100% - ${GUTTER}px) * ${p.col} / ${p.cols})`, width: `calc((100% - ${GUTTER}px) / ${p.cols} - 3px)` }}
    >
      {showTime && <span class="slot-time">{p.cols > 2 ? hhmm(i.start) : i.end ? `${hhmm(i.start)}–${hhmm(i.end)}` : hhmm(i.start)}</span>}
      <span class="slot-title" style={{ WebkitLineClamp: String(lines) }}>
        {p.cols === 1 && <Flags i={i} />}
        {i.title}
      </span>
      {showRoom && (
        <span class="slot-room">
          <Pin />
          {i.room}
        </span>
      )}
    </div>
  );
}
