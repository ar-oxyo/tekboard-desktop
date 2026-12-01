// Development only: activities open to registration (read only, every build) and the private
// alpha pre-registrations and write journal (`my-write`), for the browser mock. Nothing here
// talks to a network; requests carry a masked token, never a real or fake one.
//   ?session=expired  the MY session has expired (banner, nothing runs)
//   ?plan=activities|prereg|journal  opens Planning on that view (see mockIpc)
import type { MyActivity, MyPrereg, MyPreregPreview, MyPreregStatus, MySlot, MySlotList, MyWriteJournalEntry, PreregState } from "../lib/api";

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
const ts = (iso: string) => Math.floor(new Date(iso).getTime() / 1000);

const base = {
  activityId: null,
  moduleName: null,
  end: null,
  rooms: [],
  registrations: null,
  capacity: null,
  seatsLeft: null,
  deadlineHours: null,
  slots: false,
  slotsCount: null,
  registered: false,
  mySlotStart: null,
  mySlotEnd: null,
  exam: false,
  eligible: true,
};

function act(a: Partial<MyActivity> & Pick<MyActivity, "id" | "title" | "kind" | "start" | "state">): MyActivity {
  const full = { ...base, ...a } as MyActivity;
  const seats = full.registrations !== null && full.capacity !== null ? Math.max(0, full.capacity - full.registrations) : null;
  const closes = ts(full.slots && full.end ? full.end : full.start) - (full.deadlineHours ?? 0) * 3600;
  return {
    ...full,
    seatsLeft: seats,
    closesAt: a.closesAt ?? closes,
    eligible: (full.state === "open" || full.state === "soon") && full.registered !== true,
  };
}

export const activities: MyActivity[] = [
  act({
    id: 9101,
    activityId: 501,
    title: "Review - Setting up",
    module: "G-PSU-100",
    kind: "review",
    start: at(0, 18),
    end: at(0, 19),
    rooms: ["Turing"],
    registrations: 7,
    capacity: 10,
    deadlineHours: 2,
    state: "soon",
  }),
  act({
    id: 9102,
    activityId: 502,
    title: "Bootstrap - Workshop pipes",
    module: "G-PSU-100",
    moduleName: "Unix system programming",
    kind: "workshop",
    start: at(1, 14),
    end: at(1, 16),
    rooms: ["Lovelace"],
    registrations: 22,
    capacity: 30,
    state: "open",
  }),
  act({
    id: 9103,
    activityId: 503,
    title: "Follow-up - Minishell",
    module: "G-PSU-100",
    kind: "followup",
    start: at(1, 16, 30),
    end: at(1, 17, 30),
    rooms: ["Hopper"],
    registrations: 12,
    capacity: 24,
    state: "open",
    registered: true,
  }),
  act({
    id: 9104,
    activityId: 504,
    title: "Kick-off - Bistro-matic",
    module: "G-CPE-110",
    moduleName: "Elementary programming in C",
    kind: "kickoff",
    start: at(2, 9),
    end: at(2, 10),
    rooms: ["Amphi 4"],
    registrations: 40,
    capacity: 40,
    state: "full",
  }),
  act({
    id: 9105,
    activityId: 505,
    title: "Talk - Getting into open source",
    module: "G-INN-000",
    kind: "talk",
    start: at(2, 18),
    end: at(2, 19, 30),
    rooms: ["Amphi 1"],
    registrations: 31,
    capacity: 120,
    state: "open",
  }),
  act({
    id: 9106,
    activityId: 506,
    title: "Review - Organized",
    module: "G-CPE-110",
    kind: "review",
    start: at(3, 10),
    end: at(3, 12),
    rooms: ["Turing"],
    registrations: 3,
    capacity: 12,
    deadlineHours: 96,
    state: "closed",
  }),
  act({
    id: 9107,
    activityId: 507,
    title: "Defense - my_sokoban",
    module: "G-PSU-100",
    kind: "defense",
    start: at(6, 13),
    end: at(6, 17),
    rooms: ["Hopper", "Lovelace"],
    registrations: 9,
    capacity: 16,
    slots: true,
    slotsCount: 16,
    deadlineHours: 24,
    state: "open",
  }),
  act({
    id: 9108,
    activityId: 508,
    title: "Exam - C Pool day 2",
    module: "G-CPE-100",
    kind: "exam",
    start: at(8, 9),
    end: at(8, 13),
    rooms: ["Exam room"],
    registrations: 61,
    capacity: 80,
    exam: true,
    state: "open",
  }),
  act({
    id: 9109,
    activityId: 509,
    title: "Follow-up - Bistro-matic",
    module: "G-CPE-110",
    kind: "followup",
    start: at(9, 14),
    end: at(9, 15),
    rooms: [],
    registrations: 18,
    capacity: 18,
    state: "full",
  }),
  act({
    id: 9110,
    activityId: 510,
    title: "Defense - Minishell",
    module: "G-PSU-100",
    kind: "defense",
    start: at(13, 9),
    end: at(13, 12),
    rooms: ["Turing"],
    registrations: 4,
    capacity: 12,
    slots: true,
    slotsCount: 12,
    deadlineHours: 24,
    state: "open",
    registered: true,
    mySlotStart: at(13, 10),
    mySlotEnd: at(13, 10, 30),
  }),
  act({
    id: 9111,
    activityId: 511,
    title: "Workshop - Unit tests with Criterion",
    module: "G-CPE-100",
    kind: "workshop",
    start: at(16, 10),
    end: at(16, 12),
    rooms: ["Lovelace"],
    registrations: 0,
    capacity: 25,
    state: "open",
  }),
];

function slotsOf(a: MyActivity): MySlot[] {
  if (!a.slots || !a.end) return [];
  const start = ts(a.start);
  const n = Math.min(8, Math.round((ts(a.end) - start) / 1800));
  const deadline = (a.deadlineHours ?? 0) * 3600;
  return Array.from({ length: n }, (_, i) => {
    const s = start + i * 1800;
    const iso = new Date(s * 1000).toISOString();
    const mine = a.mySlotStart !== null && ts(a.mySlotStart) === s;
    const taken = mine ? true : [0, 1, 3, 4].includes(i) ? true : i === 6 ? null : false;
    return {
      id: a.id * 10 + i,
      start: iso,
      end: new Date((s + 1800) * 1000).toISOString(),
      taken,
      mine,
      closesAt: s - deadline,
      open: !mine && taken !== true && nowS() < s - deadline,
    };
  });
}

function preregRow(id: number, a: MyActivity, state: PreregState, extra: Partial<MyPrereg> = {}): MyPrereg {
  const now = nowS();
  return {
    id,
    eventId: a.id,
    activityId: a.activityId,
    title: a.title,
    module: a.module,
    start: a.start,
    end: a.end,
    closesAt: a.closesAt,
    slotIds: [],
    priority: id,
    auto: false,
    consentAt: null,
    state,
    attempts: 3,
    sends: 0,
    errors: 0,
    lastTryAt: now - 140,
    nextTryAt: now + 170,
    result: null,
    slotId: null,
    createdAt: now - 86_400,
    updatedAt: now - 140,
    ...extra,
  };
}

const byId = (id: number) => activities.find((a) => a.id === id)!;
const preregs: MyPrereg[] = [
  preregRow(1, byId(9104), "available", { result: "seat_free" }),
  preregRow(2, byId(9109), "full", {
    auto: true,
    consentAt: nowS() - 86_400,
    result: "full",
  }),
  preregRow(3, byId(9107), "waiting", {
    auto: true,
    consentAt: nowS() - 3600,
    slotIds: [91074, 91072, 91075],
    attempts: 0,
    lastTryAt: null,
    nextTryAt: nowS() + 40,
  }),
  preregRow(4, byId(9105), "registering", {
    auto: true,
    consentAt: nowS() - 7200,
    sends: 1,
    result: "unknown",
  }),
  preregRow(5, byId(9103), "registered", {
    auto: true,
    consentAt: nowS() - 3 * 86_400,
    sends: 1,
    result: "registered",
    nextTryAt: null,
    updatedAt: nowS() - 5400,
  }),
  preregRow(6, byId(9106), "expired", {
    result: "deadline",
    nextTryAt: null,
    updatedAt: nowS() - 2 * 86_400,
  }),
  preregRow(7, byId(9108), "failed", {
    auto: true,
    consentAt: nowS() - 4 * 86_400,
    sends: 1,
    result: "other_session",
    nextTryAt: null,
    updatedAt: nowS() - 3 * 86_400,
  }),
  preregRow(8, byId(9111), "cancelled", {
    result: "cancelled",
    nextTryAt: null,
    updatedAt: nowS() - 5 * 86_400,
  }),
];

const journal: MyWriteJournalEntry[] = [
  {
    id: 4,
    at: nowS() - 5400,
    origin: "auto",
    action: "register",
    method: "POST",
    route: "/events/9103/registrations",
    eventId: 9103,
    slotId: null,
    title: "Follow-up - Minishell",
    dryRun: false,
    sent: true,
    status: 201,
    outcome: "confirmed",
    detail: null,
  },
  {
    id: 3,
    at: nowS() - 7200,
    origin: "auto",
    action: "register",
    method: "POST",
    route: "/events/9105/registrations",
    eventId: 9105,
    slotId: null,
    title: "Talk - Getting into open source",
    dryRun: false,
    sent: true,
    status: null,
    outcome: "network",
    detail: null,
  },
  {
    id: 2,
    at: nowS() - 3 * 86_400,
    origin: "auto",
    action: "register",
    method: "POST",
    route: "/events/9108/registrations",
    eventId: 9108,
    slotId: null,
    title: "Exam - C Pool day 2",
    dryRun: false,
    sent: true,
    status: 400,
    outcome: "other_session",
    detail: "already registered to another session of this exam",
  },
  {
    id: 1,
    at: nowS() - 4 * 86_400,
    origin: "manual",
    action: "register",
    method: "POST",
    route: "/events/9102/registrations",
    eventId: 9102,
    slotId: null,
    title: "Bootstrap - Workshop pipes",
    dryRun: true,
    sent: false,
    status: null,
    outcome: "dry_run",
    detail: null,
  },
];

const drafts = new Map<string, MyPreregPreview>();
const refused = (code: string, message: string) => ({ code, message });
const expired = (p: URLSearchParams) => p.get("session") === "expired";

export const activitiesFixtures = {
  my_activities: (_a: Record<string, unknown>, p: URLSearchParams) => ({
    activities: p.has("empty") ? [] : activities,
    fetchedAt: nowS() - 70,
    windowDays: 21,
    connected: !expired(p),
    notes: [],
  }),
  my_activity_slots: (a: Record<string, unknown>): MySlotList => {
    const e = byId(Number(a.eventId));
    return { eventId: e.id, slots: slotsOf(e), fetchedAt: nowS(), note: null };
  },
  my_prereg_list: (_a: Record<string, unknown>, p: URLSearchParams): MyPreregStatus => ({
    items: p.has("empty") ? [] : preregs,
    maxActive: 10,
    enabled: true,
    armed: p.get("mywrite") === "armed",
    connected: !expired(p),
    nextAt: nowS() + 40,
    wait: expired(p) ? "session" : null,
  }),
  my_prereg_prepare: (a: Record<string, unknown>, p: URLSearchParams): MyPreregPreview => {
    const e = byId(Number(a.eventId));
    if (!e) throw refused("my_prereg_unknown_event", "Cette séance n'est pas dans tes activités disponibles.");
    const ids = (a.slotIds as number[]) ?? [];
    const slots = slotsOf(e)
      .filter((s) => ids.includes(s.id))
      .sort((x, y) => ids.indexOf(x.id) - ids.indexOf(y.id));
    const auto = a.auto === true;
    const route = ids.length ? `/events/${e.id}/slots/${ids[0]}/registrations` : `/events/${e.id}/registrations`;
    const headers: Array<[string, string]> = [["Authorization", MASKED], ["Accept", "application/json"], ...(ids.length ? [] : [["Content-Type", "application/json"] as [string, string]]), ["User-Agent", AGENT]];
    const nonce = Math.random().toString(16).slice(2).padEnd(32, "0");
    const preview: MyPreregPreview = {
      nonce,
      expiresAt: nowS() + 60,
      auto,
      activity: e,
      slots,
      request: {
        method: "POST",
        url: `${API}${route}`,
        headers,
        body: ids.length ? null : "{}",
      },
      destination: "my.epitech.eu",
      account: "camille.martin@epitech.eu",
      sentData: ["token", "event_id", ...(ids.length ? ["slot_id", "no_body"] : ["empty_body"]), "user_agent"],
      notes: [auto ? "prereg_auto" : "prereg_confirm", "prereg_reads", "prereg_one", ...(ids.length > 1 ? ["prereg_slots_order"] : []), "prereg_open_only", "prereg_closed_app", "attendance", "prereg_revocable"],
      armed: p.get("mywrite") === "armed",
    };
    drafts.set(nonce, preview);
    return preview;
  },
  my_prereg_commit: (a: Record<string, unknown>) => {
    const d = drafts.get(String(a.nonce));
    drafts.delete(String(a.nonce));
    if (!d) throw refused("my_write_nonce_unknown", "Cet aperçu a déjà servi ou n'existe pas : recommence.");
    const row = preregRow(Math.max(...preregs.map((x) => x.id)) + 1, d.activity, "waiting", {
      auto: d.auto,
      consentAt: d.auto ? nowS() : null,
      slotIds: d.slots.map((s) => s.id),
      attempts: 0,
      lastTryAt: null,
      nextTryAt: nowS() + 20,
      priority: 0,
    });
    preregs.unshift(row);
    return row;
  },
  my_prereg_cancel: (a: Record<string, unknown>) => {
    const r = preregs.find((x) => x.id === a.id);
    if (r)
      Object.assign(r, {
        state: "cancelled",
        result: "cancelled",
        nextTryAt: null,
        updatedAt: nowS(),
      });
    return null;
  },
  my_prereg_revoke: (a: Record<string, unknown>) => {
    const r = preregs.find((x) => x.id === a.id);
    if (r) Object.assign(r, { auto: false, consentAt: null });
    return null;
  },
  my_prereg_move: (a: Record<string, unknown>) => {
    const i = preregs.findIndex((x) => x.id === a.id);
    const j = a.up ? i - 1 : i + 1;
    if (i >= 0 && j >= 0 && j < preregs.length) [preregs[i], preregs[j]] = [preregs[j], preregs[i]];
    return null;
  },
  my_write_journal: () => journal,
  my_write_journal_clear: () => {
    journal.length = 0;
    return null;
  },
};

/** Slots of a session of the fixture, for my_write_prepare on a slot. */
export function fixtureSlot(eventId: number, slotId: number): MySlot | null {
  const e = activities.find((a) => a.id === eventId);
  return e ? (slotsOf(e).find((s) => s.id === slotId) ?? null) : null;
}
