// Development only: the private alpha "MY Epitech actions" (Rust feature `my-write`) for the
// browser mock. Nothing here talks to a network; the request shown carries a masked token, never
// a real or fake one. `?mywrite=on` starts with the switch on, `?mywrite=armed` armed as well;
// `?fail=my_write_status` shows the screen of a normal build (feature absent).
import type { MyWriteAction, MyWriteEvent, MyWriteOutcome, MyWritePreview, MyWriteStatus } from "../lib/api";
import { activities, fixtureSlot } from "./activitiesFixture";

const API = "https://my.epitech.eu/api";
const MASKED = "Bearer <jeton masqué>";
const AGENT = "TekBoard (personal desktop client, experimental write)";
const nowS = () => Math.floor(Date.now() / 1000);
const at = (days: number, hour: number, minutes = 0) => {
  const d = new Date();
  d.setDate(d.getDate() + days);
  d.setHours(hour, minutes, 0, 0);
  return d.toISOString();
};

const base = { module: null, end: null, registrations: null, capacity: null, seatsLeft: null, full: false, deadlineHours: null, exam: false, slots: false, registered: false, checkedAt: null };
const events: MyWriteEvent[] = [
  { ...base, id: 81231, title: "Bootstrap - Workshop pipes", module: "G-PSU-100", start: at(1, 14), end: at(1, 16), registrations: 22, capacity: 30, seatsLeft: 8 },
  { ...base, id: 81240, title: "Follow-up - Minishell", module: "G-PSU-100", start: at(2, 10), end: at(2, 12), registrations: 12, capacity: 24, seatsLeft: 12, registered: true },
  { ...base, id: 81302, title: "Kick-off - Bistro-matic", module: "G-CPE-110", start: at(3, 9), end: at(3, 10), registrations: 40, capacity: 40, seatsLeft: 0, full: true },
  { ...base, id: 81355, title: "Defense - my_sokoban", module: "G-PSU-100", start: at(6, 13), end: at(6, 17), slots: true, deadlineHours: 24 },
  { ...base, id: 81390, title: "Exam - C Pool day 2", module: "G-CPE-100", start: at(8, 9), end: at(8, 13), registrations: 61, capacity: 80, seatsLeft: 19, exam: true },
];

const state = { enabled: false, armed: false, lastWrite: null as number | null, ready: false };
const pending = new Map<string, MyWritePreview>();

function init(p: URLSearchParams) {
  if (state.ready) return;
  state.ready = true;
  const mode = p.get("mywrite");
  state.enabled = mode === "on" || mode === "armed";
  state.armed = mode === "armed";
}

function status(p: URLSearchParams): MyWriteStatus {
  init(p);
  return { available: true, enabled: state.enabled, armed: state.armed, connected: true, lastWrite: state.lastWrite, minIntervalSecs: 5, nonceTtlSecs: 60 };
}

const refused = (code: string, message: string) => ({ code, message });

function request(action: MyWriteAction, id: number, slot: number | null = null) {
  const body = action === "register" && slot === null ? "{}" : null;
  const headers: Array<[string, string]> = [["Authorization", MASKED], ["Accept", "application/json"]];
  if (body) headers.push(["Content-Type", "application/json"]);
  headers.push(["User-Agent", AGENT]);
  const route = slot === null ? `/events/${id}/registrations` : `/events/${id}/slots/${slot}/registrations`;
  return { method: action === "register" ? "POST" : "DELETE", url: `${API}${route}`, headers, body };
}

/** A session of the Planning's activities, as the write commands see it. */
function fromActivity(id: number): MyWriteEvent | undefined {
  const a = activities.find((x) => x.id === id);
  if (!a) return undefined;
  return { id: a.id, title: a.title, module: a.module, start: a.start, end: a.end, registrations: a.registrations, capacity: a.capacity, seatsLeft: a.seatsLeft, full: a.state === "full", deadlineHours: a.deadlineHours, exam: a.exam, slots: a.slots, registered: a.registered, checkedAt: null };
}

export const myWriteFixtures = {
  my_write_status: (_a: Record<string, unknown>, p: URLSearchParams) => status(p),
  my_write_set_enabled: (a: Record<string, unknown>, p: URLSearchParams) => {
    init(p);
    state.enabled = a.enabled === true;
    if (!state.enabled) {
      state.armed = false;
      pending.clear();
    }
    return status(p);
  },
  my_write_arm: (a: Record<string, unknown>, p: URLSearchParams) => {
    init(p);
    if (a.armed === true && !state.enabled) throw refused("my_write_disabled", "Les actions MY Epitech expérimentales sont désactivées.");
    state.armed = a.armed === true;
    return status(p);
  },
  my_write_events: (_a: Record<string, unknown>, p: URLSearchParams) => {
    init(p);
    if (!state.enabled) throw refused("my_write_disabled", "Les actions MY Epitech expérimentales sont désactivées.");
    return { events: p.has("empty") ? [] : events, syncedAt: nowS() - 40 * 60, notes: [] };
  },
  my_write_prepare: (a: Record<string, unknown>, p: URLSearchParams): MyWritePreview => {
    init(p);
    const action = a.action as MyWriteAction;
    const event = events.find((e) => e.id === a.eventId) ?? fromActivity(Number(a.eventId));
    const slotId = typeof a.slotId === "number" ? a.slotId : null;
    if (!state.enabled) throw refused("my_write_disabled", "Les actions MY Epitech expérimentales sont désactivées.");
    if (!event) throw refused("my_write_unknown_event", "Cette séance n'est pas dans tes données synchronisées à venir.");
    if (event.slots && slotId === null) throw refused("my_write_slots", "Séance à créneaux : choisis un créneau dans la liste de la séance.");
    const slot = slotId === null ? null : fixtureSlot(event.id, slotId);
    const activity = activities.find((x) => x.id === event.id);
    if (action === "register" && (slot ? slot.taken === true : event.full)) throw refused("my_write_full", "Séance complète : TekBoard n'envoie rien. Une préinscription peut attendre qu'une place se libère.");
    if (action === "register" && activity?.state === "closed") throw refused("my_write_closed", "Les inscriptions à cette séance sont fermées (date limite passée) : TekBoard n'envoie rien.");
    const notes = action === "register" ? [...(event.deadlineHours ? ["deadline"] : []), "attendance", "unregister_limits"] : ["unregister_final"];
    if (event.exam) notes.push("exam");
    notes.push("notified");
    const nonce = Math.random().toString(16).slice(2).padEnd(32, "0");
    const sentData = ["token", "event_id", ...(slotId === null ? [] : ["slot_id"]), action === "register" && slotId === null ? "empty_body" : "no_body", "user_agent"];
    const preview: MyWritePreview = { nonce, expiresAt: nowS() + 60, action, dryRun: !state.armed, event, slot, request: request(action, event.id, slotId), destination: "my.epitech.eu", account: "camille.martin@epitech.eu", sentData, registered: slot ? slot.mine : event.registered, stateSource: state.armed ? "site" : "sync", notes, overlaps: action === "register" && event.id === 81231 ? ["Review - Unix system"] : [] };
    pending.set(nonce, preview);
    return preview;
  },
  my_write_commit: (a: Record<string, unknown>): MyWriteOutcome => {
    const now = nowS();
    if (state.lastWrite !== null && now - state.lastWrite < 5) throw refused("my_write_rate_limited", `Une action toutes les 5 s au plus : réessaie dans ${5 - (now - state.lastWrite)} s.`);
    const p = pending.get(String(a.nonce));
    pending.delete(String(a.nonce));
    if (!p) throw refused("my_write_nonce_unknown", "Cet aperçu a déjà servi ou n'existe pas : prépare l'action à nouveau.");
    if (now > p.expiresAt) throw refused("my_write_nonce_expired", "Aperçu expiré (plus de 60 s) : prépare l'action à nouveau.");
    state.lastWrite = now;
    const out: MyWriteOutcome = { action: p.action, eventId: p.event.id, slotId: p.slot?.id ?? null, dryRun: p.dryRun, sent: false, request: p.request, httpStatus: null, error: null, registered: null, checkedAt: null, confirmed: false };
    if (p.dryRun) return out;
    // Armed, in the browser mock: a full event answers like MY Epitech would; anything else passes.
    const e = events.find((x) => x.id === p.event.id);
    if (p.action === "register" && e?.full) return { ...out, sent: true, httpStatus: 400, error: { kind: "full", status: 400, serverMessage: null }, registered: false, checkedAt: now };
    if (e) Object.assign(e, { registered: p.action === "register", checkedAt: now });
    const act = activities.find((x) => x.id === p.event.id);
    if (act) Object.assign(act, { registered: p.action === "register", eligible: p.action !== "register" });
    return { ...out, sent: true, httpStatus: p.action === "register" ? 201 : 200, registered: p.action === "register", checkedAt: now, confirmed: true };
  },
  my_write_cancel: (a: Record<string, unknown>) => {
    pending.delete(String(a.nonce));
    return null;
  },
};
