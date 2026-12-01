// The phone's page: pairing when there is a QR fragment, a welcome when nothing is paired,
// otherwise the copies in four tabs (Amis only when presence is on for this phone).
import { useEffect, useState } from "preact/hooks";
import { AgendaView, type Jump } from "./agenda";
import { ConnectView } from "./connect";
import { CryptoError, parsePairFragment } from "./crypto";
import { ago, freshness, newest, type Copies } from "./data";
import { OrganisationView } from "./organisation";
import { t } from "./i18n";
import { Calendar, Checks, CloudOff, Clock, Sun, Users } from "./icons";
import { EndScreen, endKind, PairCode, Pairing, Welcome, type EndKind } from "./states";
import { store, type Device } from "./store";
import { ApiError, claimPairing, forget, loadCopies, presence, startPairing, type FriendLive, type Pairing as PairingState } from "./sync";
import { Today } from "./today";
import { Skeleton, type Chrome } from "./ui";
import { PhoneSheet } from "./sheet";
import { installHintSeen, isIosBrowser, markInstallHintSeen } from "./scan";

export type Tab = "today" | "agenda" | "tasks" | "connect";

export interface Demo {
  copies: Copies;
  friends: FriendLive[] | null;
  now: Date;
  tab?: Tab;
  /** Agenda opens on this day (YYYY-MM-DD). */
  day?: string;
  /** Organisation opens on the projects segment. */
  seg?: "tasks" | "projects";
  screen?: "welcome" | "pair" | "offline" | "sheet" | "expired" | "revoked" | "slow" | "loading";
}

type Screen = { kind: "boot" } | { kind: "welcome"; error?: string } | { kind: "pair"; fragment: string } | { kind: "main"; dev: Device } | { kind: "ended"; why: EndKind };

export function App({ demo }: { demo?: Demo }) {
  const [screen, setScreen] = useState<Screen>({ kind: "boot" });

  useEffect(() => {
    if (demo) return;
    // The QR's fragment is read once, then removed from the address bar and the history.
    const fragment = location.hash;
    if (fragment.length > 1) {
      history.replaceState(null, "", location.pathname.replace(/\/pair$/, "/"));
      setScreen({ kind: "pair", fragment });
      return;
    }
    store
      .device()
      .then((dev) => setScreen(dev ? { kind: "main", dev } : { kind: "welcome" }))
      .catch(() => setScreen({ kind: "welcome", error: t("Ce navigateur ne garde pas de données pour cette page (navigation privée ?).") }));
  }, []);

  if (demo) {
    if (demo.screen === "welcome") return <Welcome />;
    if (demo.screen === "pair") return <PairCode code="482913" />;
    if (demo.screen === "expired" || demo.screen === "revoked") return <EndScreen kind={demo.screen} onRestart={() => undefined} />;
    return <Main demo={demo} onSignedOut={() => undefined} />;
  }
  switch (screen.kind) {
    case "boot":
      return null;
    case "welcome":
      return <Welcome error={screen.error} onFragment={(fragment) => setScreen({ kind: "pair", fragment })} />;
    case "ended":
      return <EndScreen kind={screen.why} onRestart={() => setScreen({ kind: "welcome" })} />;
    case "pair":
      return <Pair fragment={screen.fragment} onDone={(dev) => setScreen({ kind: "main", dev })} onCancel={(error) => setScreen({ kind: "welcome", error })} />;
    case "main":
      return <Main dev={screen.dev} onSignedOut={(why) => setScreen(why ? { kind: "ended", why } : { kind: "welcome" })} />;
  }
}

function Pair({ fragment, onDone, onCancel }: { fragment: string; onDone: (d: Device) => void; onCancel: (error: string) => void }) {
  const [pairing, setPairing] = useState<PairingState | null>(null);
  useEffect(() => {
    const link = parsePairFragment(fragment);
    if (!link) return onCancel(t("Ce lien n'est pas un lien d'association TekBoard. Scanne de nouveau le code QR."));
    let stop = false;
    (async () => {
      try {
        const p = await startPairing(link);
        if (stop) return;
        setPairing(p);
        const until = Date.now() + 5 * 60_000;
        while (!stop && Date.now() < until) {
          const dev = await claimPairing(p);
          if (dev) return onDone(dev);
          await new Promise((r) => setTimeout(r, 2000));
        }
        if (!stop) onCancel(t("Le délai de 5 minutes est passé : recommence depuis ton ordinateur."));
      } catch (e) {
        if (!stop) onCancel(e instanceof ApiError || e instanceof CryptoError ? e.message : t("L'association a échoué : recommence depuis ton ordinateur."));
      }
    })();
    return () => {
      stop = true;
    };
  }, [fragment]);
  return pairing ? <PairCode code={pairing.code} /> : <Pairing />;
}

// ───────────── main ─────────────

function Main({ dev: initial, demo, onSignedOut }: { dev?: Device; demo?: Demo; onSignedOut: (why?: EndKind) => void }) {
  const [dev, setDev] = useState<Device | undefined>(initial);
  const [copies, setCopies] = useState<Copies>(demo?.copies ?? {});
  const [friends, setFriends] = useState<FriendLive[] | null>(demo?.friends ?? null);
  const [offline, setOffline] = useState(demo?.screen === "offline");
  const [problems, setProblems] = useState<string[]>([]);
  const [busy, setBusy] = useState(demo?.screen === "slow" || demo?.screen === "loading");
  const [slow, setSlow] = useState(demo?.screen === "slow");
  const [loaded, setLoaded] = useState(!!demo && demo.screen !== "slow" && demo.screen !== "loading");
  const [tab, setTab] = useState<Tab>(demo?.tab ?? "today");
  const [jump, setJump] = useState<Jump | undefined>(demo?.day ? { day: demo.day, n: 0 } : undefined);
  const [sheet, setSheet] = useState(demo?.screen === "sheet");
  const now = demo?.now ?? new Date();
  const [hint, setHint] = useState(() => !demo && isIosBrowser(navigator, (q) => matchMedia(q)) && !installHintSeen());

  const refresh = async () => {
    if (!dev || busy) return;
    setBusy(true);
    try {
      const r = await loadCopies(dev);
      setDev(r.dev);
      setCopies(r.copies);
      setOffline(r.offline);
      setProblems(r.problems);
      setFriends(r.copies.presence && !r.offline ? await presence(r.dev) : null);
    } catch (e) {
      const why = e instanceof ApiError ? endKind(e.status, e.code) : null;
      if (why) {
        await forget(null);
        return onSignedOut(why);
      }
      setProblems([e instanceof Error ? e.message : String(e)]);
    } finally {
      setBusy(false);
      setLoaded(true);
    }
  };

  useEffect(() => {
    if (demo) return;
    refresh();
    const onShow = () => document.visibilityState === "visible" && refresh();
    document.addEventListener("visibilitychange", onShow);
    return () => document.removeEventListener("visibilitychange", onShow);
  }, []);

  // A request that drags on is said out loud, once, instead of a screen that looks stuck.
  useEffect(() => {
    if (demo || !busy) return;
    const id = setTimeout(() => setSlow(true), 6000);
    return () => (clearTimeout(id), setSlow(false));
  }, [busy]);

  const showConnect = !!copies.presence && friends !== null;
  const tabs: Array<{ id: Tab; label: string; Icon: () => preact.JSX.Element }> = [
    { id: "today", label: t("Aujourd'hui"), Icon: Sun },
    { id: "agenda", label: t("Agenda"), Icon: Calendar },
    { id: "tasks", label: t("Organisation"), Icon: Checks },
    ...(showConnect ? [{ id: "connect" as Tab, label: t("Amis"), Icon: Users }] : []),
  ];
  const current = tab === "connect" && !showConnect ? "today" : tab;
  const nowSec = Math.floor(now.getTime() / 1000);
  const fresh = freshness(newest(copies), nowSec);
  const chrome: Chrome = { busy, refresh, openPhone: () => setSheet(true) };
  const go = (id: Tab) => {
    setTab(id);
    scrollTo(0, 0);
  };
  const goAgenda = (day: string) => {
    setJump({ day, n: (jump?.n ?? 0) + 1 });
    go("agenda");
  };
  const age = newest(copies);

  return (
    <>
      <main class={`tab-${current}`}>
        {hint && (
          <div class="strip-note" role="note">
            <span>{t("Installée sur l'écran d'accueil, l'app devra être associée une fois de plus, depuis l'app.")}</span>
            <button class="strip-close" aria-label={t("Fermer")} onClick={() => (markInstallHintSeen(), setHint(false))}>
              {t("OK")}
            </button>
          </div>
        )}
        {offline && (
          <div class="strip-note warn" role="status">
            <CloudOff />
            <span>{age ? t("Hors ligne. Dernière copie : {ago}", { ago: ago(Math.max(0, nowSec - age)) }) : t("Hors ligne")}</span>
          </div>
        )}
        {slow && (
          <div class="strip-note" role="status">
            <Clock />
            <span>{t("Connexion lente : on patiente.")}</span>
          </div>
        )}
        {!offline && !slow && fresh.stale && loaded && age && (
          <div class="strip-note warn" role="status">
            <Clock />
            <span>{t("Copie ancienne : ouvre TekBoard sur ton ordinateur pour la mettre à jour.")}</span>
          </div>
        )}
        {problems.map((p) => (
          <div class="strip-note danger" role="alert" key={p}>
            <span>{p}</span>
          </div>
        ))}
        <div class="screen" key={current}>
          {!loaded ? (
            <Skeleton />
          ) : current === "today" ? (
            <Today c={copies} now={now} chrome={chrome} goAgenda={goAgenda} />
          ) : current === "agenda" ? (
            <AgendaView c={copies} now={now} chrome={chrome} jump={jump} />
          ) : current === "tasks" ? (
            <OrganisationView c={copies} now={now} chrome={chrome} initial={demo?.seg} />
          ) : (
            <ConnectView c={copies} friends={friends} chrome={chrome} />
          )}
        </div>
      </main>
      <nav class="tabs" aria-label={t("Sections")}>
        {tabs.map(({ id, label, Icon }) => (
          <button class="tab" aria-current={current === id ? "page" : undefined} onClick={() => go(id)} key={id}>
            <span class="tab-icon">
              <Icon />
            </span>
            <span class="tab-label">{label}</span>
          </button>
        ))}
      </nav>
      {sheet && <PhoneSheet dev={dev} demo={!!demo} onClose={() => setSheet(false)} onForget={async () => (await forget(dev ?? null), onSignedOut())} />}
    </>
  );
}
