// The screens of a phone that is not (or no longer) paired: first launch, pairing code,
// session ended, device revoked. Short, calm, one way out.
import { t } from "./i18n";
import { CloudOff, Lock, Mark, Slash } from "./icons";

export type EndKind = "expired" | "revoked";

export function Welcome({ error }: { error?: string }) {
  return (
    <div class="plain">
      <div class="plain-card paper">
        <Mark class="logo" />
        <h1>{t("TekBoard sur ton téléphone")}</h1>
        <p>{t("Ton agenda, tes rendus et tes tâches, en lecture seule. Ton ordinateur les chiffre avant de les envoyer : le serveur ne peut pas les lire.")}</p>
      </div>
      {error && <div class="note danger">{error}</div>}
      <ol class="steps">
        <li>{t("Sur ton ordinateur, ouvre TekBoard : Réglages › Confidentialité › Associer un téléphone.")}</li>
        <li>{t("Scanne le code QR avec l'appareil photo de ce téléphone.")}</li>
        <li>{t("Compare le code à 6 chiffres sur les deux écrans, puis confirme sur l'ordinateur.")}</li>
      </ol>
      <p class="plain-foot">
        <Lock />
        {t("Le lien du QR ne sert qu'une fois, pendant 5 minutes. Il ne contient ni mot de passe ni donnée.")}
      </p>
    </div>
  );
}

export function PairCode({ code }: { code: string }) {
  return (
    <div class="plain">
      <div class="plain-card">
        <Mark class="logo" />
        <h1>{t("Compare ce code")}</h1>
        <p>{t("Le même code doit s'afficher sur ton ordinateur. S'il est différent, annule là-bas : quelqu'un d'autre a répondu.")}</p>
        <div class="code" aria-label={t("Code d'association")}>
          {code.slice(0, 3)} {code.slice(3)}
        </div>
        <div class="code-wait">
          <span class="pulse" />
          {t("En attente de la confirmation sur ton ordinateur…")}
        </div>
      </div>
    </div>
  );
}

export function Pairing() {
  return (
    <div class="plain">
      <div class="plain-card">
        <Mark class="logo" />
        <h1>{t("Association…")}</h1>
        <p>{t("Ce téléphone crée sa clé. Elle ne quitte jamais cette page.")}</p>
      </div>
    </div>
  );
}

/** The server answers 401 the same way for a finished session and a revoked device; `revoked`
 *  is shown when the answer says so, else the session is the likelier cause. */
export function endKind(code: string): EndKind {
  return /revok/i.test(code) ? "revoked" : "expired";
}

export function EndScreen({ kind, onRestart }: { kind: EndKind; onRestart: () => void }) {
  const revoked = kind === "revoked";
  return (
    <div class="plain end">
      <div class={`plain-card ${revoked ? "danger" : "warn"}`}>
        <span class="badge">{revoked ? <Slash /> : <CloudOff />}</span>
        <h1>{revoked ? t("Appareil révoqué") : t("Session terminée")}</h1>
        <p>
          {revoked
            ? t("Ton ordinateur ne reconnaît plus ce téléphone. Il a oublié ses copies et sa clé.")
            : t("Ce téléphone n'est plus connecté. Si tu ne l'as pas révoqué, associe-le de nouveau.")}
        </p>
        <button class="btn primary block" onClick={onRestart}>
          {t("Associer de nouveau")}
        </button>
      </div>
      <p class="plain-foot">
        <Lock />
        {t("Rien n'est resté lisible sur ce téléphone.")}
      </p>
    </div>
  );
}
