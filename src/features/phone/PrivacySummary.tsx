// "Confidentialité, en résumé": what stays here, what is shared (switches), how many devices,
// which server, TekConnect. Details open on demand.
import { ChevronRight, Cookie, Link2, Server, ShieldCheck, Smartphone } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Card, CardTitle, cn, Dot } from "../../components/ui";
import { type CloudStatus } from "../../lib/api";
import { CATEGORY_ORDER, STAYS_LOCAL } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { privacySummary } from "../../lib/phone";
import { CategoryList } from "../cloud/MobileParts";

function Fact({ icon, label, children }: { icon: ReactNode; label: string; children: ReactNode }) {
  return (
    <li className="flex items-center gap-3 py-2.5 text-sm">
      <span className="text-faint [&>svg]:size-4">{icon}</span>
      <span className="min-w-0 flex-1 text-fg">{label}</span>
      {children}
    </li>
  );
}

/** `hideCategories`: while the pairing asks the same questions next to it. */
export function PrivacySummary({ status, hideCategories }: { status: CloudStatus; hideCategories?: boolean }) {
  const [more, setMore] = useState(false);
  const s = privacySummary(status);
  return (
    <Card>
      <CardTitle right={<Dot tone="ok">{t("Ton cookie MY ne part jamais")}</Dot>}>
        <ShieldCheck className="size-4 text-faint" />
        {t("Confidentialité, en résumé")}
      </CardTitle>
      <div className="flex flex-col px-4 pb-1">
        <ul className="divide-y divide-line">
          <Fact icon={<Cookie />} label={t("Cookie MY Epitech")}>
            <Dot tone="ok">{t("Reste sur cet ordinateur")}</Dot>
          </Fact>
        </ul>
        {!hideCategories && <CategoryList status={status} ids={CATEGORY_ORDER} details={more} brief />}
        <ul className="divide-y divide-line border-t border-line">
          <Fact icon={<Smartphone />} label={t("Appareils associés")}>
            <span className="text-muted tabular-nums">{s.phones === 0 ? t("Aucun téléphone") : s.phones === 1 ? t("1 téléphone") : t("{n} téléphones", { n: s.phones })}</span>
          </Fact>
          <Fact icon={<Server />} label={t("Serveur")}>
            <span className="text-muted">
              {s.hosting === "official" ? t("Officiel") : t("Personnel")} <span className="selectable font-mono text-xs text-faint">{status.server?.replace(/^https?:\/\//, "")}</span>
            </span>
          </Fact>
          <Fact icon={<Link2 />} label="TekConnect">
            {s.connected ? <Dot tone="ok">{t("Connecté")}</Dot> : <Dot>{t("Désactivé")}</Dot>}
          </Fact>
        </ul>
      </div>
      <button type="button" aria-expanded={more} onClick={() => setMore(!more)} className="flex w-full items-center gap-1 border-t border-line px-4 py-2.5 text-left text-xs text-muted hover:text-fg">
        <ChevronRight className={cn("size-3.5 transition-transform duration-(--dur-fast)", more && "rotate-90")} />
        {more ? t("Masquer le détail") : t("Voir le détail")}
      </button>
      {more && (
        <div className="anim-fade border-t border-line px-4 py-3">
          <p className="mb-2 text-sm font-medium text-fg">{t("Ce qui ne quitte jamais cet ordinateur")}</p>
          <ul className="flex flex-col gap-1.5">
            {STAYS_LOCAL.map((r) => (
              <li key={r.what} className="text-sm text-muted">
                <span className="text-fg">{r.what}</span> · {r.how}
              </li>
            ))}
          </ul>
          <p className="mt-3 text-xs text-faint">{t("Chaque envoi vers le cloud passe par un garde de sortie : s'il contient le jeton MY, le lien de ton agenda, un cookie, un jeton de connexion ou un chemin de ton ordinateur, il est bloqué et rien ne part.")}</p>
        </div>
      )}
    </Card>
  );
}
