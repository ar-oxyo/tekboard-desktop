// The agenda subscription feeds (src-tauri/src/calfeed.rs) as the screens word them. Pure, tested
// in calfeed.test.ts. The link never reaches the window: only its host and a masked end.
import type { AgendaItem, CalFeedStatus } from "./api";
import { timeAgo } from "./format";
import { t } from "./i18n";

export const configured = (feeds: CalFeedStatus[] | undefined) => (feeds ?? []).filter((f) => f.configured);

/** Most recent good read among the configured feeds (Unix seconds). */
export function lastRead(feeds: CalFeedStatus[] | undefined): number | null {
  const at = configured(feeds)
    .map((f) => f.okAt)
    .filter((x): x is number => x != null);
  return at.length ? Math.max(...at) : null;
}

/** The planning's discreet line: when the agenda was last read, and whether a read fails. */
export function freshness(feeds: CalFeedStatus[] | undefined, now: Date = new Date()): { text: string; warn: boolean; detail: string | null } | null {
  const mine = configured(feeds);
  if (!mine.length) return null;
  const failing = mine.find((f) => f.error);
  const ok = lastRead(mine);
  const detail = failing?.error ?? null;
  if (ok == null) return { text: failing ? t("Agenda non lu") : t("Agenda pas encore lu"), warn: !!failing, detail };
  return { text: t("Agenda actualisé {when}", { when: timeAgo(ok, now) }), warn: !!failing, detail };
}

export const changesTitle = (n: number) => (n === 1 ? t("1 changement d'agenda") : t("{n} changements d'agenda", { n }));

/** `my.epitech.eu · ••••a1b2`. */
export const linkLabel = (f: CalFeedStatus) => [f.host, f.tail].filter(Boolean).join(" · ");

const CHANGE: Record<NonNullable<AgendaItem["changed"]>, string> = { new: t("Nouvelle séance"), moved: t("Horaire changé"), room: t("Salle changée"), cancelled: t("Annulée") };

/** Lines the feed adds to a session's details: its room, a recent change, a cancellation. */
export function feedLines(a: AgendaItem | undefined): string[] {
  if (!a) return [];
  const out: string[] = [];
  if (a.room) out.push(t("Salle : {r}", { r: a.room }));
  if (a.cancelled) out.push(t("Annulée dans l'agenda"));
  else if (a.changed) out.push(CHANGE[a.changed]);
  if (a.feed) out.push(t("Lu dans l'abonnement agenda"));
  return out;
}

/** A pasted link the backend will refuse anyway, said before sending it. */
export function linkProblem(text: string): string | null {
  const v = text.trim();
  if (!v) return t("Colle le lien d'abonnement de ton agenda.");
  if (/^http:\/\//i.test(v)) return t("Lien en http:// refusé : l'agenda circulerait en clair. Utilise son adresse en https:// ou webcal://.");
  if (!/^(https|webcals?):\/\/[^\s/?#]+/i.test(v) || /\s/.test(v)) return t("Ce lien n'est pas une adresse d'agenda (attendu : https://… ou webcal://…).");
  return null;
}
