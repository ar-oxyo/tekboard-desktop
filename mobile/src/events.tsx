// How an agenda item looks, shared by Today and Agenda: its ink says what it is.
import { hhmm, type AgendaItem } from "./data";
import { t } from "./i18n";
import { Pin } from "./icons";

/** school work = blue rule, personal time = dashed, hand-in and exam = orange, the rest = ink. */
export function tone(i: AgendaItem): string {
  if (i.cancelled) return "cancelled";
  if (i.exam || i.kind === "deadline") return "urgent";
  if (i.kind === "plan") return "personal";
  if (i.kind === "event" || i.kind === "holiday") return "plain";
  return i.mine ? "school" : "other";
}

const KIND: Record<AgendaItem["kind"], string> = {
  deadline: "Rendu",
  start: "Début",
  activity: "Activité",
  event: "Événement",
  holiday: "Congé",
  plan: "Temps perso",
};

export const kindLabel = (i: AgendaItem) => t(KIND[i.kind]);

export function Flags({ i }: { i: AgendaItem }) {
  return (
    <>
      {i.exam && <span class="flag urgent">{t("examen")}</span>}
      {i.kind === "deadline" && !i.exam && <span class="flag urgent">{t("rendu")}</span>}
      {i.mandatory && !i.exam && <span class="flag">{t("obligatoire")}</span>}
      {i.cancelled && <span class="flag">{t("annulé")}</span>}
    </>
  );
}

export function timeRange(i: AgendaItem): string {
  const s = hhmm(i.start);
  const e = hhmm(i.end);
  return s ? (e ? `${s}–${e}` : s) : t("journée");
}

export function Where({ i }: { i: AgendaItem }) {
  if (!i.room && !i.module) return null;
  return (
    <span class="where">
      {i.room && (
        <span class="room">
          <Pin />
          {i.room}
        </span>
      )}
      {i.module && <span class="module">{i.module}</span>}
    </span>
  );
}

/** One line of a list: start and end on the left, the title and where on the right. */
export function EventRow({ i, onOpen, now }: { i: AgendaItem; onOpen?: () => void; now?: Date }) {
  const t0 = now?.getTime();
  const past = t0 !== undefined && !!i.end && new Date(i.end).getTime() <= t0;
  const current = t0 !== undefined && !!i.start && !!i.end && new Date(i.start).getTime() <= t0 && new Date(i.end).getTime() > t0;
  const s = hhmm(i.start);
  const e = hhmm(i.end);
  const body = (
    <>
      <span class="ev-time">
        <span class="t1">{s ?? t("journée")}</span>
        {e && <span class="t2">{e}</span>}
      </span>
      <span class="ev-body">
        <span class="ev-title">
          <Flags i={i} />
          {i.title}
        </span>
        <Where i={i} />
      </span>
    </>
  );
  const cls = `ev tone-${tone(i)}${current ? " now" : ""}${past ? " past" : ""}`;
  return onOpen ? (
    <li>
      <button class={cls} onClick={onOpen}>
        {body}
      </button>
    </li>
  ) : (
    <li class={cls}>{body}</li>
  );
}
