// "Mon serveur": a guided path in four steps (what you need, the install command, the address,
// a test with a diagnosis that says what to fix), then on to the account.
import { useMutation } from "@tanstack/react-query";
import { ArrowLeft, BookOpen, Check, CircleAlert, Container, Globe, Server, TriangleAlert } from "lucide-react";
import { useState, type ReactNode } from "react";
import { CopyButton } from "../../components/CopyButton";
import { Button, cn, Code, Field, Input, Notice } from "../../components/ui";
import { api, asAppError } from "../../lib/api";
import { isMissingCommand, serverProblem } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { checkAllowsContinue, diagnose, INSTALL_COMMAND, INSTALL_DOC, PREREQUISITES, SERVER_DOCS_URL } from "../../lib/phone";

const PREREQ_ICON = [<Server key="s" className="size-4" />, <Container key="d" className="size-4" />, <Globe key="g" className="size-4" />];

function Step({ n, title, children }: { n: number; title: string; children: ReactNode }) {
  return (
    <li className="grid grid-cols-[2rem_1fr] gap-x-3 border-t border-line py-4 first:border-t-0">
      <span className="display text-xl leading-6 font-bold text-faint tabular-nums">{n}</span>
      <div className="flex min-w-0 flex-col gap-2">
        <h3 className="text-sm font-semibold text-fg">{title}</h3>
        {children}
      </div>
    </li>
  );
}

export function SelfHostGuide({ initial, onBack, onContinue }: { initial: string; onBack: () => void; onContinue: (server: string) => void }) {
  const [address, setAddress] = useState(initial || "https://");
  const problem = serverProblem(address);
  const check = useMutation({ mutationFn: () => api.cloudServerCheck(address.trim().replace(/\/+$/, "")) });
  const unsupported = !!check.error && isMissingCommand(check.error);
  const result = check.data;
  const verdict = result ? diagnose(result) : null;
  const canGo = checkAllowsContinue(result) || unsupported;
  const edit = (v: string) => {
    setAddress(v);
    check.reset();
  };
  return (
    <div className="flex max-w-3xl flex-col gap-3">
      <div>
        <Button variant="ghost" size="sm" icon={<ArrowLeft className="size-3.5" />} onClick={onBack}>
          {t("Changer d'hébergement")}
        </Button>
      </div>
      <ol className="flex flex-col">
        <Step n={1} title={t("Ce qu'il te faut")}>
          <ul className="grid grid-cols-1 gap-2 @2xl:grid-cols-3">
            {PREREQUISITES().map((p, i) => (
              <li key={p.title} className="flex flex-col gap-0.5 rounded-(--btn-radius) bg-well px-3 py-2">
                <span className="flex items-center gap-2 text-sm font-medium text-fg [&>svg]:text-faint">
                  {PREREQ_ICON[i]}
                  {p.title}
                </span>
                <span className="text-xs text-muted">{p.hint}</span>
              </li>
            ))}
          </ul>
        </Step>

        <Step n={2} title={t("Installe le serveur")}>
          <p className="text-sm text-muted">{t("Sur ton serveur, depuis le dossier du dépôt TekBoard :")}</p>
          <div className="flex flex-wrap items-center gap-2">
            <Code>{INSTALL_COMMAND}</Code>
            <CopyButton text={INSTALL_COMMAND} label={t("Copier la commande")} />
          </div>
          <p className="flex flex-wrap items-center gap-2 text-xs text-faint">
            <BookOpen className="size-3.5" />
            {t("Le détail est dans")} <span className="selectable font-mono">{INSTALL_DOC}</span>
            {SERVER_DOCS_URL ? (
              <Button size="sm" variant="ghost" onClick={() => void api.openHelpUrl(SERVER_DOCS_URL)}>
                {t("Ouvrir la documentation")}
              </Button>
            ) : (
              <CopyButton text={INSTALL_DOC} label={t("Copier le chemin")} variant="ghost" />
            )}
          </p>
        </Step>

        <Step n={3} title={t("Donne son adresse")}>
          <form
            className="flex flex-wrap items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (!problem) check.mutate();
            }}
          >
            <div className="min-w-64 flex-1">
              <Field label={t("Adresse du serveur")}>
                <Input className="font-mono text-xs" autoComplete="off" spellCheck={false} value={address} onChange={(e) => edit(e.target.value)} />
              </Field>
            </div>
            <Button type="submit" variant={canGo ? "secondary" : "primary"} busy={check.isPending} disabled={!!problem} disabledReason={problem}>
              {t("Tester la connexion")}
            </Button>
          </form>
          {address.length > 8 && problem && <p className="text-xs text-warn">{problem}</p>}
        </Step>

        <Step n={4} title={t("Vérifie le résultat")}>
          {!result && !unsupported && !check.error && <p className="text-sm text-faint">{t("Le test dira si le serveur répond, et ce qu'il faut corriger sinon.")}</p>}
          {verdict && (
            <Notice tone={verdict.tone} icon={verdict.tone === "ok" ? <Check /> : verdict.tone === "warn" ? <TriangleAlert /> : <CircleAlert />}>
              <strong className="block">{verdict.title}</strong>
              {verdict.fix && verdict.fix}
              {result && verdict.tone === "ok" && <span className={cn("block text-xs text-faint")}>{result.version ? t("Version {v}, {ms} ms", { v: result.version, ms: result.latencyMs ?? "?" }) : null}</span>}
            </Notice>
          )}
          {unsupported && <Notice tone="info">{t("Cette version ne sait pas encore tester un serveur. Continue : l'erreur éventuelle s'affichera à la création du compte.")}</Notice>}
          {check.error && !unsupported && <Notice tone="danger">{asAppError(check.error).message}</Notice>}
          <div className="pt-1">
            <Button variant={canGo ? "primary" : "secondary"} disabled={!canGo} disabledReason={t("Teste d'abord la connexion.")} onClick={() => onContinue(address.trim().replace(/\/+$/, ""))}>
              {t("Continuer")}
            </Button>
          </div>
        </Step>
      </ol>
    </div>
  );
}
