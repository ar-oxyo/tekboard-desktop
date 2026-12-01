// Activities open to registration (MY Epitech, read only) and pre-registrations (private alpha,
// Rust feature `my-write`): the words and the small decisions of the Planning screen. Pure and
// tested in activities.test.ts; the backend decides what may be sent.
import type { MyActivity, MyActivityKind, MyPrereg, MySlot, MyWriteRequest, PreregState } from "./api";
import { locale, plural, t } from "./i18n";
import { errorText } from "./mywrite";

export type Tone = "neutral" | "accent" | "ok" | "warn" | "danger" | "info";

export interface ActivityFilters {
  module: string | null;
  kind: MyActivityKind | null;
  free: boolean;
}

export const NO_FILTERS: ActivityFilters = {
  module: null,
  kind: null,
  free: false,
};

/** Local day key `YYYY-MM-DD` of an instant. */
export function dayKey(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** "Aujourd'hui", "Demain", or "jeudi 3 décembre". */
export function dayLabel(key: string, now: Date): string {
  const [y, m, d] = key.split("-").map(Number);
  const day = new Date(y, m - 1, d);
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const diff = Math.round((day.getTime() - today.getTime()) / 86_400_000);
  if (diff === 0) return t("Aujourd'hui");
  if (diff === 1) return t("Demain");
  return day.toLocaleDateString(locale(), {
    weekday: "long",
    day: "numeric",
    month: "long",
  });
}

export function matches(a: MyActivity, f: ActivityFilters): boolean {
  if (f.module && a.module !== f.module) return false;
  if (f.kind && a.kind !== f.kind) return false;
  if (f.free && !(a.state === "open" || a.state === "soon")) return false;
  if (f.free && a.seatsLeft === 0) return false;
  return true;
}

/** The sessions kept by the filters, grouped by local day, in order. */
export function groupByDay(list: MyActivity[], f: ActivityFilters): Array<{ day: string; items: MyActivity[] }> {
  const out: Array<{ day: string; items: MyActivity[] }> = [];
  for (const a of list) {
    if (!matches(a, f)) continue;
    const day = dayKey(a.start);
    const last = out[out.length - 1];
    if (last && last.day === day) last.items.push(a);
    else out.push({ day, items: [a] });
  }
  return out;
}

/** Modules and types present, for the filters. */
export function facets(list: MyActivity[]): {
  modules: string[];
  kinds: MyActivityKind[];
} {
  const modules = [...new Set(list.map((a) => a.module).filter((m): m is string => !!m))].sort();
  const order: MyActivityKind[] = ["kickoff", "followup", "review", "workshop", "defense", "exam", "talk", "session"];
  const kinds = order.filter((k) => list.some((a) => a.kind === k));
  return { modules, kinds };
}

export function kindLabel(k: MyActivityKind): string {
  switch (k) {
    case "exam":
      return t("Examen");
    case "defense":
      return t("Soutenance");
    case "review":
      return t("Revue");
    case "kickoff":
      return t("Kick-off");
    case "followup":
      return t("Suivi");
    case "workshop":
      return t("Atelier");
    case "talk":
      return t("Conférence");
    default:
      return t("Séance");
  }
}

/** "14:00 – 16:00" in the interface language. */
export function hours(start: string, end: string | null): string {
  const h = (iso: string) =>
    new Date(iso).toLocaleTimeString(locale(), {
      hour: "2-digit",
      minute: "2-digit",
    });
  if (Number.isNaN(new Date(start).getTime())) return start;
  return end && !Number.isNaN(new Date(end).getTime()) ? `${h(start)} – ${h(end)}` : h(start);
}

/** "12/30" when both are known. */
export function seatsText(a: Pick<MyActivity, "registrations" | "capacity">): string | null {
  return a.registrations !== null && a.capacity !== null ? `${a.registrations}/${a.capacity}` : null;
}

/** State of a session for the list: short word and tone (orange only for what is pressing). */
export function stateMeta(a: MyActivity): {
  label: string;
  tone: Tone;
  title?: string;
} {
  if (a.registered === true)
    return {
      label: a.mySlotStart ? t("Inscrit, {h}", { h: hours(a.mySlotStart, a.mySlotEnd) }) : t("Inscrit"),
      tone: "accent",
    };
  switch (a.state) {
    case "closed":
      return {
        label: t("Fermé"),
        tone: "neutral",
        title: t("La date limite d'inscription est passée."),
      };
    case "full":
      return { label: t("Complet"), tone: "neutral" };
    case "soon":
      return {
        label: t("Ferme bientôt"),
        tone: "warn",
        title: t("Inscriptions fermées {when}", {
          when: closesText(a.closesAt),
        }),
      };
    default:
      return { label: t("Ouvert"), tone: "ok" };
  }
}

export function closesText(at: number): string {
  return new Date(at * 1000).toLocaleString(locale(), {
    weekday: "short",
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/** What a session row can offer, given what is compiled in and switched on. */
export type RowAction = "register" | "unregister" | "prereg" | "slots" | null;

export function rowAction(a: MyActivity): RowAction {
  if (a.slots) return a.state === "closed" && !a.registered ? null : "slots";
  if (a.registered === true) return a.state === "closed" ? null : "unregister";
  if (a.state === "closed") return null;
  if (a.state === "full") return "prereg";
  return "register";
}

/** State of a slot, in a word. */
export function slotMeta(s: MySlot, now: number): { label: string; tone: Tone } {
  if (s.mine) return { label: t("Ton créneau"), tone: "accent" };
  if (now / 1000 >= s.closesAt) return { label: t("Fermé"), tone: "neutral" };
  if (s.taken === true) return { label: t("Pris"), tone: "neutral" };
  if (s.taken === false) return { label: t("Libre"), tone: "ok" };
  return { label: t("Ouvert"), tone: "ok" };
}

/** Order of preference: clicking a slot adds it last, clicking it again removes it. */
export function togglePreferred(list: number[], id: number, max = 5): number[] {
  if (list.includes(id)) return list.filter((x) => x !== id);
  return list.length >= max ? list : [...list, id];
}

// ── pre-registrations

export const PREREG_ACTIVE: PreregState[] = ["waiting", "available", "registering", "full"];

export function preregMeta(state: PreregState): { label: string; tone: Tone } {
  switch (state) {
    case "waiting":
      return { label: t("En attente"), tone: "neutral" };
    case "available":
      return { label: t("Disponible"), tone: "accent" };
    case "registering":
      return { label: t("Inscription en cours"), tone: "info" };
    case "registered":
      return { label: t("Inscrit"), tone: "ok" };
    case "full":
      return { label: t("Complet"), tone: "neutral" };
    case "expired":
      return { label: t("Expiré"), tone: "neutral" };
    case "failed":
      return { label: t("Échec"), tone: "danger" };
    default:
      return { label: t("Annulé"), tone: "neutral" };
  }
}

/** The last result of a request, in plain words. */
export function preregResult(p: Pick<MyPrereg, "result" | "state" | "auto">): string | null {
  switch (p.result) {
    case null:
    case undefined:
      return p.state === "waiting" ? t("Pas encore regardé.") : null;
    case "seat_free":
      return p.auto ? t("Place libre, mais l'envoi réel n'est pas armé : confirme toi-même.") : t("Place libre : confirme pour t'inscrire.");
    case "full":
      return t("Toujours complet au dernier passage.");
    case "registered":
      return t("Inscrit par TekBoard, et relu sur MY Epitech.");
    case "registered_by_hand":
      return t("Inscrit à la main.");
    case "already":
      return t("Déjà inscrit d'après MY Epitech.");
    case "deadline":
    case "closed":
    case "past":
      return t("Inscriptions fermées.");
    case "cancelled":
      return t("Annulée.");
    case "other_session":
      return t("Déjà inscrit à une autre séance de cette activité.");
    case "unknown":
    case "unknown_state":
      return t("État non relu : TekBoard relit avant toute autre action.");
    case "busy":
      return t("Une autre écriture venait de partir : nouvel essai dans quelques secondes.");
    case "too_many_sends":
      return t("Deux envois sans confirmation : TekBoard s'arrête. Regarde sur le site.");
    case "network":
    case "server":
    case "rate_limited":
      return t("MY Epitech n'a pas répondu : nouvel essai plus tard.");
    case "unauthorized":
      return t("Session refusée : reconnecte-toi.");
    default:
      return t("Refusé par MY Epitech ({code}).", { code: p.result });
  }
}

/** "dans 3 min", "il y a 2 min". */
export function relative(at: number, nowMs: number): string {
  const s = Math.round(at - nowMs / 1000);
  const m = Math.max(1, Math.round(Math.abs(s) / 60));
  if (Math.abs(s) < 45) return s >= 0 ? t("dans un instant") : t("à l'instant");
  if (m < 60) return s >= 0 ? plural(m, "dans {n} min", "dans {n} min") : plural(m, "il y a {n} min", "il y a {n} min");
  const h = Math.round(m / 60);
  if (h < 24) return s >= 0 ? plural(h, "dans {n} h", "dans {n} h") : plural(h, "il y a {n} h", "il y a {n} h");
  const d = Math.round(h / 24);
  return s >= 0 ? plural(d, "dans {n} jour", "dans {n} jours") : plural(d, "il y a {n} jour", "il y a {n} jours");
}

// ── transparency

/** What leaves TekBoard, in words. */
export function sentDataText(code: string): string {
  switch (code) {
    case "token":
      return t("Ta session MY Epitech (en-tête Authorization), masquée ici");
    case "event_id":
      return t("Le numéro de la séance, dans l'adresse");
    case "slot_id":
      return t("Le numéro du créneau, dans l'adresse");
    case "empty_body":
      return t("Un corps vide : {}");
    case "no_body":
      return t("Aucun corps");
    case "user_agent":
      return t("Le nom du client : TekBoard");
    default:
      return code;
  }
}

const MASK = "••••••••••••";

/** The request as it leaves, the session shown as bullets (it never reaches the window anyway). */
export function requestLines(r: MyWriteRequest): Array<[string, string]> {
  return r.headers.map(([k, v]) => [k, k.toLowerCase() === "authorization" ? `Bearer ${MASK}` : v]);
}

export function requestText(r: MyWriteRequest): string {
  const head = [`${r.method} ${r.url}`, ...requestLines(r).map(([k, v]) => `${k}: ${v}`)];
  return r.body ? `${head.join("\n")}\n\n${r.body}` : head.join("\n");
}

/** A journal outcome, in a word or two. */
export function journalOutcome(outcome: string): { label: string; tone: Tone; title?: string } {
  switch (outcome) {
    case "dry_run":
      return { label: t("À blanc"), tone: "neutral" };
    case "confirmed":
      return { label: t("Confirmé"), tone: "ok" };
    case "unknown":
      return { label: t("Non relu"), tone: "warn" };
    case "mismatch":
      return { label: t("Pas l'état demandé"), tone: "warn" };
    case "network":
      return { label: t("Pas de réponse"), tone: "warn", title: errorText(outcome) };
    case "server":
    case "rate_limited":
      return { label: t("Erreur du site"), tone: "warn", title: errorText(outcome) };
    default:
      return { label: t("Refusé"), tone: "danger", title: errorText(outcome) };
  }
}

/** Consequences of a pre-registration, in the order the backend gives them. */
export function preregNoteText(code: string): string {
  switch (code) {
    case "prereg_auto":
      return t("Quand une place se libère, TekBoard t'inscrit lui-même, relit l'état sur MY Epitech, puis te notifie.");
    case "prereg_confirm":
      return t("Quand une place se libère, TekBoard te notifie : tu confirmes l'inscription en un clic, après son aperçu.");
    case "prereg_reads":
      return t("TekBoard relit la séance toutes les 2 à 5 minutes, et moins souvent si MY Epitech ne répond pas.");
    case "prereg_one":
      return t("Une seule inscription au plus : dès qu'elle passe, la demande s'arrête.");
    case "prereg_slots_order":
      return t("Les créneaux sont essayés dans ton ordre : dès qu'un créneau passe, les autres sont abandonnés.");
    case "prereg_open_only":
      return t("Rien n'est tenté sur une séance fermée, passée sa date limite ou complète : aucune file d'attente n'est contournée.");
    case "prereg_closed_app":
      return t("Rien ne s'exécute quand TekBoard est fermé ou que ta session MY Epitech a expiré.");
    case "attendance":
      return t("Une fois inscrit, ta présence est suivie : une absence peut compter, et sur certains modules invalider un projet.");
    case "prereg_revocable":
      return t("Tu peux annuler la demande ou retirer l'automatique à tout moment, dans Préinscriptions.");
    default:
      return code;
  }
}

/** A notice of the scheduler, as a toast. */
export function noticeText(n: { state: string; title: string; reason: string | null }): { title: string; detail: string } {
  switch (n.state) {
    case "registered":
      return {
        title: t("Inscrit : {title}", { title: n.title }),
        detail: t("TekBoard t'a inscrit, et l'a relu sur MY Epitech."),
      };
    case "available":
      return {
        title: t("Place disponible : {title}", { title: n.title }),
        detail: n.reason === "disarmed" ? t("L'envoi réel n'est pas armé : confirme toi-même.") : t("Confirme ton inscription en un clic."),
      };
    case "expired":
      return {
        title: t("Préinscription expirée : {title}", { title: n.title }),
        detail: t("Les inscriptions sont fermées."),
      };
    default:
      return {
        title: t("Préinscription en échec : {title}", { title: n.title }),
        detail: preregResult({ result: n.reason, state: "failed", auto: true }) ?? "",
      };
  }
}
