// "Ce téléphone": what this phone holds, the appearance, and forgetting it.
import { useState } from "preact/hooks";
import { applyMode } from "./mode";
import { t } from "./i18n";
import type { Device } from "./store";

export function PhoneSheet({ dev, demo, onClose, onForget }: { dev?: Device; demo: boolean; onClose: () => void; onForget: () => void }) {
  const [sure, setSure] = useState(false);
  const [mode, setMode] = useState(() => {
    try {
      return localStorage.getItem("mode") ?? "auto";
    } catch {
      return "auto";
    }
  });
  const pick = (m: string) => {
    setMode(m);
    applyMode(m);
    try {
      localStorage.setItem("mode", m);
    } catch {
      /* private browsing: the choice lasts this visit */
    }
  };
  const paired = dev ? new Date(dev.pairedAt * 1000).toLocaleDateString() : "—";
  return (
    <>
      <div class="scrim" onClick={onClose} />
      <div class="sheet" role="dialog" aria-modal="true" aria-label={t("Ce téléphone")}>
        <div class="grab" />
        <h2>{t("Ce téléphone")}</h2>
        <div class="kv">
          <span>{t("Associé le")}</span>
          <span>{demo ? "28/11/2026" : paired}</span>
        </div>
        <div class="kv">
          <span>{t("Accès")}</span>
          <span>{t("lecture seule")}</span>
        </div>
        <div class="kv">
          <span>{t("Génération de la clé")}</span>
          <span class="mono">{demo ? 2 : (dev?.epoch ?? "—")}</span>
        </div>
        <div class="kv">
          <span>{t("Page")}</span>
          <span class="mono">{__SHELL_VERSION__}</span>
        </div>
        <div class="kv">
          <span>{t("Apparence")}</span>
          <span class="seg" role="group">
            {(["auto", "light", "dark"] as const).map((m) => (
              <button aria-pressed={mode === m} onClick={() => pick(m)} key={m}>
                {m === "auto" ? t("Auto") : m === "light" ? t("Clair") : t("Sombre")}
              </button>
            ))}
          </span>
        </div>
        <p class="faint small">{t("Pour ne plus recevoir tes copies ici, révoque ce téléphone depuis ton ordinateur, ou oublie-le ici.")}</p>
        {sure ? (
          <div class="note danger">
            <p>{t("Ce téléphone oublie sa clé et ses copies. Pour le retrouver, il faudra l'associer de nouveau.")}</p>
            <div class="row-btns">
              <button class="btn danger" onClick={onForget}>
                {t("Oublier")}
              </button>
              <button class="btn" onClick={() => setSure(false)}>
                {t("Garder")}
              </button>
            </div>
          </div>
        ) : (
          <button class="btn block" onClick={() => setSure(true)}>
            {t("Oublier ce téléphone…")}
          </button>
        )}
      </div>
    </>
  );
}
