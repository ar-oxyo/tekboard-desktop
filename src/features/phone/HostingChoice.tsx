// First launch: where do the phone's copies live? The official server (ready to use, shown first
// and in the middle), my own server (a guided install), or nowhere (stay local). Nothing is required.
import { ArrowRight, Check, HardDrive, ServerCog, ShieldCheck } from "lucide-react";
import { Button, Card, Tag } from "../../components/ui";
import { t } from "../../lib/i18n";
import { OFFICIAL_SERVER, officialAvailable, type Hosting } from "../../lib/phone";

const OFFICIAL_POINTS = () => [t("Configuration simple"), t("Association sécurisée"), t("Données académiques privées chiffrées de bout en bout"), t("Aucun cookie MY Epitech envoyé"), t("Tu choisis ce qui est partagé")];

export function HostingChoice({ onChoose }: { onChoose: (h: Hosting) => void }) {
  const official = officialAvailable();
  const host = OFFICIAL_SERVER.replace(/^https?:\/\//, "");
  return (
    // Narrow: the official server comes first. Wide: it sits in the middle, a little wider.
    <div className="grid grid-cols-1 items-stretch gap-3 @3xl:grid-cols-[1fr_1.35fr_1fr]">
      <Card hero={official} className={official ? "flex flex-col gap-3 border-accent/40 p-5 @3xl:order-2" : "flex flex-col gap-3 p-5 @3xl:order-2"}>
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <ShieldCheck className="size-5 shrink-0 text-accent" />
          <h2 className="display text-lg font-bold">{t("Serveur officiel TekBoard")}</h2>
          {official ? <Tag>{t("Recommandé")}</Tag> : <Tag>{t("Bientôt disponible")}</Tag>}
        </div>
        {official ? (
          <>
            <p className="text-sm text-muted">
              {t("Le choix prêt à l'emploi, sécurisé, sans rien installer.")} <span className="selectable font-mono text-xs text-fg">{host}</span>
            </p>
            <ul className="flex flex-col gap-1.5">
              {OFFICIAL_POINTS().map((p) => (
                <li key={p} className="flex items-start gap-2 text-sm text-fg">
                  <Check className="mt-0.5 size-4 shrink-0 text-ok" />
                  {p}
                </li>
              ))}
            </ul>
            <p className="text-xs text-faint">{t("La présence et la liste d'amis (TekConnect) passent par le serveur, qui les voit : elles ne sont pas chiffrées de bout en bout.")}</p>
            <div className="mt-auto pt-1">
              <Button variant="primary" onClick={() => onChoose("official")}>
                {t("Utiliser le serveur officiel")}
              </Button>
            </div>
          </>
        ) : (
          <>
            <p className="text-sm text-muted">{t("Le serveur officiel n'est pas encore ouvert. Tu peux déjà héberger le tien, ou rester en local.")}</p>
            <div className="mt-auto pt-1">
              <Button variant="ghost" icon={<ArrowRight className="size-3.5" />} onClick={() => onChoose("own")}>
                {t("Voir Mon serveur")}
              </Button>
            </div>
          </>
        )}
      </Card>

      <Card className="flex flex-col gap-3 p-5 @3xl:order-1">
        <div className="flex items-center gap-2">
          <ServerCog className="size-5 shrink-0 text-faint" />
          <h2 className="display text-lg font-bold">{t("Mon serveur")}</h2>
        </div>
        <p className="text-sm text-muted">{t("Tu héberges le serveur toi-même, avec un guide pas à pas. Rien ne passe par nous.")}</p>
        <p className="text-xs text-faint">{t("Il te faut un VPS, Docker et un nom de domaine.")}</p>
        <div className="mt-auto pt-1">
          <Button variant={official ? "ghost" : "primary"} onClick={() => onChoose("own")}>
            {t("Héberger mon serveur")}
          </Button>
        </div>
      </Card>

      <Card className="flex flex-col gap-3 p-5 @3xl:order-3">
        <div className="flex items-center gap-2">
          <HardDrive className="size-5 shrink-0 text-faint" />
          <h2 className="display text-lg font-bold">{t("Rester en local")}</h2>
        </div>
        <p className="text-sm text-muted">{t("Tout reste sur cet ordinateur. Rien n'est obligatoire : tu pourras y revenir plus tard.")}</p>
        <div className="mt-auto pt-1">
          <Button variant="ghost" onClick={() => onChoose("local")}>
            {t("Rester en local")}
          </Button>
        </div>
      </Card>
    </div>
  );
}
