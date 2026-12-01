// Private alpha (Rust feature `my-write`): words and small decisions of the experimental
// MY Epitech actions screen. Pure and tested in mywrite.test.ts; the backend decides everything
// that matters (nonce, dry run, rate limit, the request itself).
import type { MyWriteAction, MyWriteEvent, MyWriteOutcome, MyWritePreview, MyWriteRequest } from "./api";
import { locale, plural, t } from "./i18n";

/** What can be asked for a session from this screen, or why nothing can. */
export function actionFor(e: MyWriteEvent): { action: MyWriteAction | null; reason: string | null } {
  if (e.slots) return { action: null, reason: t("Séance à créneaux : choisis ton créneau dans Planning, Activités disponibles.") };
  return { action: e.registered === true ? "unregister" : "register", reason: null };
}

export function actionLabel(a: MyWriteAction): string {
  return a === "register" ? t("S'inscrire") : t("Se désinscrire");
}

export function stateLabel(registered: boolean | null): string {
  if (registered === true) return t("Inscrit");
  if (registered === false) return t("Pas inscrit");
  return t("État inconnu");
}

export function seatsLabel(e: MyWriteEvent): string | null {
  if (e.full) return t("Complet");
  if (e.seatsLeft !== null) return plural(e.seatsLeft, "{n} place libre", "{n} places libres");
  return null;
}

/** "jeu. 27 nov., 14:00 – 16:00" in the interface language. */
export function whenLabel(start: string, end: string | null): string {
  const s = new Date(start);
  if (Number.isNaN(s.getTime())) return start;
  const day = s.toLocaleDateString(locale(), { weekday: "short", day: "numeric", month: "short" });
  const hour = (d: Date) => d.toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
  const e = end ? new Date(end) : null;
  return e && !Number.isNaN(e.getTime()) ? `${day}, ${hour(s)} – ${hour(e)}` : `${day}, ${hour(s)}`;
}

/** The request exactly as it would leave, the token masked by the backend. */
export function requestText(r: MyWriteRequest): string {
  const lines = [`${r.method} ${r.url}`, ...r.headers.map(([k, v]) => `${k}: ${v}`)];
  return r.body ? `${lines.join("\n")}\n\n${r.body}` : lines.join("\n");
}

/** Consequences and warnings of a preview, in the order the backend gives them. */
export function noteText(code: string, p: Pick<MyWritePreview, "event">): string {
  switch (code) {
    case "full":
      return t("Séance complète à la dernière synchro : MY Epitech refusera sans doute.");
    case "deadline":
      return t("MY Epitech annonce une fermeture des inscriptions {h} h avant le début.", { h: p.event.deadlineHours ?? "?" });
    case "attendance":
      return t("Une fois inscrit, ta présence est suivie : une absence peut compter, et sur certains modules invalider un projet.");
    case "unregister_limits":
      return t("Te désinscrire ensuite peut être refusé : après la séance, après une évaluation, ou quand le module l'interdit.");
    case "unregister_final":
      return t("Ta place est libérée : quelqu'un d'autre peut la prendre, et te réinscrire peut être refusé.");
    case "exam":
      return t("C'est un examen : MY Epitech peut avoir des règles propres (une seule session, étudiants désignés).");
    case "notified":
      return t("L'inscription est enregistrée à ton nom sur MY Epitech, et peut être notifiée.");
    default:
      return code;
  }
}

/** A refused or failed write, in plain words. */
export function errorText(kind: string): string {
  switch (kind) {
    case "unauthorized":
      return t("Session MY Epitech expirée : reconnecte-toi avec Sync, puis recommence.");
    case "forbidden":
      return t("MY Epitech refuse cette action pour ton compte.");
    case "not_found":
      return t("MY Epitech ne trouve pas cette séance.");
    case "already":
      return t("Tu es déjà inscrit à cette séance.");
    case "not_registered":
      return t("Tu n'es pas inscrit à cette séance.");
    case "past":
      return t("La séance est passée.");
    case "closed":
      return t("La période d'inscription ou de désinscription est fermée.");
    case "forced":
      return t("Inscription imposée par le module : impossible de la quitter.");
    case "assessed":
      return t("Tu as déjà été évalué sur cette séance : impossible de te désinscrire.");
    case "not_in_module":
      return t("Tu n'es pas inscrit au module de cette séance.");
    case "other_session":
      return t("Tu es déjà inscrit à une autre séance de cette activité.");
    case "full":
      return t("La séance est complète.");
    case "rate_limited":
      return t("MY Epitech demande d'attendre : réessaie plus tard.");
    case "server":
      return t("Erreur du serveur MY Epitech.");
    case "network":
      return t("Pas de réponse de MY Epitech : l'action a pu passer ou non, regarde l'état relu.");
    default:
      return t("Demande refusée par MY Epitech.");
  }
}

/** One line on what happened after a confirmation. */
export function outcomeText(o: MyWriteOutcome): string {
  if (o.dryRun) return t("À blanc : rien n'a été envoyé. Voici la requête qui serait partie.");
  if (o.confirmed) return o.action === "register" ? t("Inscription faite, et relue sur MY Epitech.") : t("Désinscription faite, et relue sur MY Epitech.");
  if (o.error) return errorText(o.error.kind);
  if (o.registered === null) return t("Requête envoyée, mais l'état n'a pas pu être relu : regarde sur le site.");
  return t("Requête envoyée, mais l'état relu n'est pas celui demandé.");
}

/** Seconds a preview has left, never negative. */
export function secondsLeft(expiresAt: number, nowMs: number): number {
  return Math.max(0, Math.ceil(expiresAt - nowMs / 1000));
}

/** True when nothing in `value` looks like a bearer token or a JWT (fixtures, logs, previews). */
export function holdsNoToken(value: unknown): boolean {
  const text = JSON.stringify(value) ?? "";
  return !/eyJ[\w-]+\.[\w-]+\.[\w-]+/.test(text) && !/Bearer (?!<jeton masqué>|•)\S/.test(text);
}
