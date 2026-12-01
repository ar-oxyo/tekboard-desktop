// The screens of a phone that is not (or no longer) paired: first launch, pairing code,
// session ended, device revoked. Short, calm, one way out.
import { useState } from "preact/hooks";
import { t } from "./i18n";
import { CloudOff, Lock, Mark, Slash } from "./icons";
import { isIosBrowser, pairFragmentFromLink } from "./scan";
import { Scanner } from "./scanner";

export type EndKind = "expired" | "revoked";

export function Welcome({ error, onFragment }: { error?: string; onFragment?: (fragment: string) => void }) {
  const [scanning, setScanning] = useState(false);
  const [pasting, setPasting] = useState(false);
  const [text, setText] = useState("");
  const [bad, setBad] = useState(false);
  const ios = isIosBrowser(navigator, (q) => matchMedia(q));
  const paste = (e: Event) => {
    e.preventDefault();
    const fragment = pairFragmentFromLink(text, location.origin);
    if (!fragment) return setBad(true);
    onFragment?.(fragment);
  };
  return (
    <div class="plain">
      <div class="plain-card paper">
        <Mark class="logo" />
        <h1>{t("TekBoard sur ton téléphone")}</h1>
        <p>{t("Ton agenda, tes rendus et tes tâches, en lecture seule. Ton ordinateur les chiffre avant de les envoyer : le serveur ne peut pas les lire.")}</p>
      </div>
      {error && <div class="note danger">{error}</div>}
      {ios && (
        <div class="note" role="note">
          {t("Pour l'avoir comme une app : touche Partager › Sur l'écran d'accueil, ouvre TekBoard depuis l'écran d'accueil, puis associe-le là. Safari et l'app de l'écran d'accueil ne partagent pas leur mémoire.")}
        </div>
      )}
      <ol class="steps">
        <li>{t("Sur ton ordinateur, ouvre TekBoard : Phone › Associer un téléphone.")}</li>
        <li>{t("Scanne le code QR : avec « Scanner le code QR » ci-dessous si tu as installé l'app, sinon avec l'appareil photo.")}</li>
        <li>{t("Compare le code à 6 chiffres sur les deux écrans, puis confirme sur l'ordinateur.")}</li>
      </ol>
      <div class="plain-actions">
        <button class="btn primary block" onClick={() => setScanning(true)}>
          {t("Scanner le code QR")}
        </button>
        {pasting ? (
          <form class="paste" onSubmit={paste}>
            <input
              type="url"
              inputMode="url"
              autocomplete="off"
              autocapitalize="off"
              spellcheck={false}
              placeholder="https://…/m/pair#…"
              aria-label={t("Lien d'association")}
              value={text}
              onInput={(e) => (setText((e.target as HTMLInputElement).value), setBad(false))}
            />
            {bad && <p class="paste-bad" role="alert">{t("Ce n'est pas un lien d'association TekBoard pour ce serveur.")}</p>}
            <button class="btn block" type="submit" disabled={!text.trim()}>
              {t("Associer avec ce lien")}
            </button>
          </form>
        ) : (
          <button class="btn block" onClick={() => setPasting(true)}>
            {t("Coller le lien")}
          </button>
        )}
      </div>
      <p class="plain-foot">
        <Lock />
        {t("Le lien du QR ne sert qu'une fois, pendant 5 minutes. Il ne contient ni mot de passe ni donnée.")}
      </p>
      {scanning && (
        <Scanner
          onClose={() => setScanning(false)}
          onFragment={(f) => (setScanning(false), onFragment?.(f))}
        />
      )}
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

/** Which end screen an error leads to, from the server's code; `null` when the phone is
 *  still paired (network, clock, a refusal of one request). The session client already
 *  renewed on `session_expired`: one that comes back here could not be renewed.
 *  - `device_revoked` (403): revoked from the computer;
 *  - `reauth_required` (inactivity, a reused session, a lost proof key), `session_expired`
 *    or `unauthorized` (a sliding session of an older pairing that ended): pair again. */
export function endKind(status: number, code: string): EndKind | null {
  if (code === "device_revoked") return "revoked";
  if (status !== 401 || code === "clock_skew") return null;
  return "expired";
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
