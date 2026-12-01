// Phone: the mobile companion, as a section of its own (only where the `cloud` feature is
// compiled in: TekBoard Dev). First launch asks where the copies live; then it pairs phones,
// lists them, and sums up what is shared.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { ArrowLeft, Smartphone } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Button, cn, Dot, EmptyState, ErrorNote, PageHeader, Spinner } from "../../components/ui";
import { Detail } from "../../components/lite";
import { api, asAppError, type CloudLive, type CloudStatus } from "../../lib/api";
import { useFeature } from "../../lib/channel";
import { isMissingCommand, liveLabel } from "../../lib/cloud";
import { useCloudLive } from "../connect/social";
import { usePref } from "../../lib/hooks";
import { t } from "../../lib/i18n";
import { hostingOf, OFFICIAL_SERVER, phoneView, type Hosting } from "../../lib/phone";
import { useUi } from "../../lib/store";
import { RecoveryKitDialog } from "../cloud/AccountDialogs";
import { AccountStep } from "./AccountStep";
import { Advanced } from "./Advanced";
import { Devices } from "./Devices";
import { HostingChoice } from "./HostingChoice";
import { PairFlow } from "./PairFlow";
import { PhoneArt, type LinkState } from "./PhoneArt";
import { PrivacySummary } from "./PrivacySummary";
import { SelfHostGuide } from "./SelfHostGuide";

export default function PhonePage() {
  const feature = useFeature("cloud");
  const qc = useQueryClient();
  const status = useQuery({ queryKey: ["cloud", "status"], queryFn: api.cloudStatus, retry: false, staleTime: 10_000, enabled: feature });
  const missing = !!status.error && isMissingCommand(status.error);
  const [stayLocal, setStayLocal] = usePref<boolean>("phone.local", false);
  const [choice, setChoice] = useState<Hosting | null>(null);
  // "Changer de serveur" on the ready screen: the hosting choice again, with a way back.
  const [switching, setSwitching] = useState(false);
  const live = useCloudLive();
  const disabled = live.data?.state === "disabled";
  const toast = useUi((s) => s.toast);
  const [server, setServer] = useState("");
  const [kit, setKit] = useState<string | null>(null);
  const [pairing, setPairing] = useState(false);
  const [link, setLink] = useState<LinkState>("idle");
  const onLink = useCallback((s: LinkState) => setLink(s), []);
  const view = phoneView({ feature, status: status.data, missing, choice, server, stayLocal, switching, disabled });
  const signedIn = !!status.data?.signedIn;
  const refresh = () => void qc.invalidateQueries({ queryKey: ["cloud"] });
  const failed = (e: unknown) => toast({ kind: "error", title: t("Serveur"), detail: asAppError(e).message });

  const choose = (h: Hosting) => {
    if (h === "local") {
      setStayLocal(true);
      setSwitching(false);
      // An account stays on this computer, but nothing leaves any more.
      if (signedIn) api.cloudSetEnabled(false).then(refresh, failed);
      return;
    }
    if (switching && h === "official") {
      if (hostingOf(status.data?.server) === "official") return setSwitching(false);
      // Each server keeps its own account: going back to the official one finds it again.
      api.cloudServerUse(OFFICIAL_SERVER).then((st) => {
        if (st.signedIn) setSwitching(false);
        else (setChoice("official"), setServer(OFFICIAL_SERVER));
        refresh();
      }, failed);
      return;
    }
    setChoice(h);
    setServer(h === "official" ? OFFICIAL_SERVER : "");
  };
  const chooseAgain = () => {
    setStayLocal(false);
    if (signedIn && disabled) api.cloudSetEnabled(true).then(refresh, failed);
  };
  const currentHost = status.data?.server?.replace(/^https?:\/\//, "") ?? "";
  const back = () => {
    setChoice(null);
    setServer("");
  };

  if (view === "unavailable") return <Unavailable />;
  return (
    <>
      <PageHeader title="Phone" subtitle={t("Ton agenda et tes projets, dans ta poche")} />
      {status.error && !missing && <ErrorNote>{asAppError(status.error).message}</ErrorNote>}
      {view === "loading" ? (
        <div className="flex items-center gap-2 py-10 text-sm text-muted">
          <Spinner /> {t("Chargement…")}
        </div>
      ) : (
        <div className="flex flex-col gap-8">
          {view === "ready" && status.data ? (
            <Ready status={status.data} pairing={pairing} setPairing={setPairing} link={link} onLink={onLink} onSwitch={() => (setChoice(null), setServer(""), setSwitching(true))} />
          ) : (
            <>
              <Hero
                compact={view !== "hosting" && view !== "local"}
                art={link}
                title={view === "hosting" && switching ? t("Changer de serveur") : view === "hosting" ? t("Relie ton téléphone à TekBoard") : view === "local" ? t("Tu restes en local") : view === "guide" ? t("Héberge ton serveur") : t("Crée ton compte")}
                text={view === "hosting" && switching ? t("Ton compte sur {host} reste sur cet ordinateur : tu peux y revenir quand tu veux.", { host: currentHost }) : view === "hosting" ? t("Où vivent les copies que ton téléphone lit ? Rien n'est obligatoire.") : view === "local" ? t("Tout reste sur cet ordinateur. Tu peux choisir un hébergement quand tu veux.") : view === "guide" ? t("Quatre étapes, avec un test pour savoir si tout répond.") : t("Un nom, et c'est tout : pas de mot de passe.")}
              >
                {view === "hosting" && switching && (
                  <Button variant="ghost" icon={<ArrowLeft className="size-3.5" />} onClick={() => setSwitching(false)}>
                    {t("Garder {host}", { host: currentHost })}
                  </Button>
                )}
                {view === "local" && (
                  <Button variant="primary" onClick={chooseAgain}>
                    {t("Choisir un hébergement")}
                  </Button>
                )}
              </Hero>
              {view === "hosting" && <HostingChoice onChoose={choose} />}
              {view === "guide" && <SelfHostGuide initial={server} onBack={back} onContinue={setServer} />}
              {view === "account" && (
                <AccountStep
                  server={choice === "official" ? OFFICIAL_SERVER : server}
                  onBack={() => (choice === "own" ? setServer("") : back())}
                  onCreated={(code) => {
                    setKit(code);
                    setSwitching(false);
                    setChoice(null);
                    void qc.invalidateQueries({ queryKey: ["cloud"] });
                  }}
                />
              )}
            </>
          )}
        </div>
      )}
      {kit && <RecoveryKitDialog code={kit} onClose={() => setKit(null)} />}
    </>
  );
}

function Hero({ art, title, text, children, aside, compact }: { art: LinkState; title: string; text: string; children?: React.ReactNode; aside?: React.ReactNode; compact?: boolean }) {
  return (
    <div className={cn("grid grid-cols-1 items-center gap-6 @3xl:gap-12", compact ? "@3xl:grid-cols-[1fr_minmax(10rem,14rem)]" : "@3xl:grid-cols-[1fr_minmax(16rem,24rem)]")}>
      <div className="flex flex-col items-start gap-4">
        <h2 className={cn("display max-w-[18ch] font-(--title-weight) tracking-[-0.01em] text-balance", compact ? "text-2xl" : "text-3xl")}>{title}</h2>
        <p className="max-w-[48ch] text-md text-muted">{text}</p>
        {aside}
        {children}
      </div>
      <PhoneArt state={art} className="order-first max-h-60 @3xl:order-none @3xl:max-h-none" />
    </div>
  );
}

/** The ready screen: the pairing, the devices, the summary. */
function Ready({ status, pairing, setPairing, link, onLink, onSwitch }: { status: CloudStatus; pairing: boolean; setPairing: (v: boolean) => void; link: LinkState; onLink: (s: LinkState) => void; onSwitch: () => void }) {
  const phones = status.devices.filter((d) => d.kind === "mobile").length;
  const host = hostingOf(status.server);
  return (
    <>
      <Hero
        compact={pairing}
        art={link}
        title={phones ? t("Ton téléphone est relié") : t("Ton téléphone, relié en un scan")}
        text={phones ? t("Il lit ton agenda, tes projets et ton organisation, sans rien pouvoir modifier.") : t("Associe-le pour lire ton agenda, tes projets et ton organisation. Un QR code, un code à confirmer, c'est fini.")}
        aside={<Connection server={status.server} hosting={host} onSwitch={onSwitch} />}
      >
        {!pairing && (
          <Button variant="primary" icon={<Smartphone className="size-3.5" />} onClick={() => setPairing(true)}>
            {phones ? t("Associer un autre téléphone") : t("Associer un téléphone")}
          </Button>
        )}
      </Hero>
      {pairing && <PairFlow status={status} onClose={() => setPairing(false)} onLink={onLink} />}
      <div className="grid grid-cols-1 items-start gap-x-12 gap-y-8 @4xl:grid-cols-[1fr_minmax(22rem,30rem)]">
        <Devices status={status} />
        <PrivacySummary status={status} hideCategories={pairing} />
      </div>
      <Advanced status={status} />
    </>
  );
}

/** Whether the server answers: connected, connecting, or unreachable with the next try. */
function Connection({ server, hosting, onSwitch }: { server: string | null; hosting: "official" | "own" | null; onSwitch: () => void }) {
  const first = useQuery({ queryKey: ["cloud", "presence"], queryFn: api.cloudPresence, retry: false, refetchInterval: 20_000 });
  const [live, setLive] = useState<CloudLive | null>(null);
  useEffect(() => {
    const off = listen<CloudLive>("cloud-presence", (e) => setLive(e.payload));
    return () => void off.then((f) => f());
  }, []);
  const l = live ?? first.data;
  const label = l ? liveLabel(l) : null;
  const down = l?.state === "offline";
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
      {label && <Dot tone={down ? "warn" : label.tone}>{down ? t("Serveur injoignable") : l?.state === "online" ? t("Connecté") : label.text}</Dot>}
      <Detail>
        <span className="text-xs text-faint">
          {hosting === "official" ? t("Serveur officiel") : t("Ton serveur")} · <span className="selectable font-mono">{server?.replace(/^https?:\/\//, "")}</span>
        </span>
      </Detail>
      <button type="button" onClick={onSwitch} className="text-xs text-muted underline decoration-line-strong underline-offset-2 hover:text-fg">
        {t("Changer de serveur")}
      </button>
      {down && <span className="text-xs text-faint">{l?.retryIn ? t("Nouvel essai dans {s} s. Tes copies partiront dès son retour.", { s: l.retryIn }) : t("Tes copies partiront dès son retour.")}</span>}
    </div>
  );
}

/** A build without the `cloud` feature: the entry is not in the sidebar, and the URL lands here. */
function Unavailable() {
  return (
    <>
      <PageHeader title="Phone" />
      <EmptyState icon={<Smartphone className="size-6" />} title={t("Phone n'est pas inclus")} action={<Button onClick={() => useUi.getState().setPage("overview")}>{t("Retour à Aujourd'hui")}</Button>}>
        {t("Le compagnon mobile n'existe que dans TekBoard Dev, pour l'instant.")}
      </EmptyState>
    </>
  );
}
