// Development only: the agenda subscription feeds (calfeed) for the browser mock. No real link:
// only an obviously fake host and masked end, as the backend would show them.
//   ?ics=1     the student feed is set up and read a few minutes ago (with ?aer=1, the AER one too)
//   ?ics=fail  the feed is set up but its last read failed (the previous sessions stay)
import type { CalFeedStatus } from "../lib/api";

const now = () => Math.floor(Date.now() / 1000);

type State = Record<"student" | "aer", { configured: boolean; okAt: number | null; error: string | null }>;
let state: State | null = null;

function seed(p: URLSearchParams): State {
  const ics = p.get("ics");
  const on = ics !== null && ics !== "0";
  const error = ics === "fail" ? "Agenda indisponible (HTTP 503). Les dernières séances lues restent affichées." : null;
  return {
    student: { configured: on, okAt: on ? now() - 4 * 60 - (error ? 3 * 3600 : 0) : null, error },
    aer: { configured: on && p.has("aer"), okAt: on && p.has("aer") ? now() - 12 * 60 : null, error: null },
  };
}

function feed(account: "student" | "aer", p: URLSearchParams): CalFeedStatus {
  state ??= seed(p);
  const s = state[account];
  return {
    account,
    configured: s.configured,
    host: s.configured ? "agenda.example.org" : null,
    tail: s.configured ? "••••a1b2" : null,
    fetchedAt: s.configured ? now() - 4 * 60 : null,
    okAt: s.okAt,
    error: s.error,
    failures: s.error ? 2 : 0,
    events: s.configured ? (account === "aer" ? 6 : 23) : 0,
    canFetch: account === "student" || p.has("aer"),
    available: account === "student" || p.has("aer"),
  };
}

const feeds = (p: URLSearchParams) => [feed("student", p), feed("aer", p)];
const account = (a: Record<string, unknown>) => (a.account === "aer" ? "aer" : "student");
const configure = (a: Record<string, unknown>, p: URLSearchParams) => {
  state ??= seed(p);
  state[account(a)] = { configured: true, okAt: now(), error: null };
  return feed(account(a), p);
};

/** The feeds' state: shared by every screen of the mock session. */
export const isFeedOn = (p: URLSearchParams) => {
  state ??= seed(p);
  return state.student.configured;
};

export const calFixtures = {
  cal_status: (_a: Record<string, unknown>, p: URLSearchParams) => ({ minutes: 30, feeds: feeds(p) }),
  cal_set_link: configure,
  cal_fetch_link: configure,
  cal_remove: (a: Record<string, unknown>, p: URLSearchParams) => {
    state ??= seed(p);
    state[account(a)] = { configured: false, okAt: null, error: null };
    return null;
  },
  cal_refresh: (_a: Record<string, unknown>, p: URLSearchParams) => {
    state ??= seed(p);
    for (const s of Object.values(state)) if (s.configured) Object.assign(s, { okAt: now(), error: null });
    return { changes: 2, failed: 0, feeds: feeds(p) };
  },
};
