// The phone's page: pairing when there is a QR fragment, a welcome when nothing is paired,
// otherwise the copies in five tabs (TekConnect only when presence is on for this phone).
import { useEffect, useState } from "preact/hooks";
import { CryptoError, parsePairFragment } from "./crypto";
import { freshness, newest, type Copies } from "./data";
import { t } from "./i18n";
import { Calendar, Checks, Folder, Gear, Lock, Mark, Refresh, Sun, Users } from "./icons";
import { store, type Device } from "./store";
import { ApiError, claimPairing, forget, loadCopies, presence, startPairing, type FriendLive, type Pairing } from "./sync";
import { AgendaView, ConnectView, ProjectsView, TasksView, Today } from "./views";

export type Tab = "today" | "agenda" | "projects" | "tasks" | "connect";

export interface Demo {
  copies: Copies;
  friends: FriendLive[] | null;
  now: Date;
  tab?: Tab;
  view?: "day" | "week";
  screen?: "welcome" | "pair" | "offline" | "sheet";
}

type Screen = { kind: "boot" } | { kind: "welcome"; error?: string } | { kind: "pair"; fragment: string } | { kind: "main"; dev: Device };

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
    if (demo.screen === "pair") return <PairCode code="482913" waiting />;
    return <Main demo={demo} onSignedOut={() => undefined} />;
  }
  switch (screen.kind) {
    case "boot":
      return null;
    case "welcome":
      return <Welcome error={screen.error} />;
    case "pair":
      return <Pair fragment={screen.fragment} onDone={(dev) => setScreen({ kind: "main", dev })} onCancel={(error) => setScreen({ kind: "welcome", error })} />;
    case "main":
      return <Main dev={screen.dev} onSignedOut={(error) => setScreen({ kind: "welcome", error })} />;
  }
}

// ───────────── welcome and pairing ─────────────

function Welcome({ error }: { error?: string }) {
  return (
    <div class="welcome">
      <Mark class="logo" />
      <h1>{t("TekBoard sur ton téléphone")}</h1>
      <p>{t("Ton agenda, tes rendus et tes tâches, en lecture seule. Ton ordinateur les chiffre avant de les envoyer : le serveur ne peut pas les lire.")}</p>
      {error && (
        <div class="notice danger">
          <div>{error}</div>
        </div>
      )}
      <ol class="steps">
        <li>{t("Sur ton ordinateur, ouvre TekBoard : Réglages › Confidentialité › Associer un téléphone.")}</li>
        <li>{t("Scanne le code QR avec l'appareil photo de ce téléphone.")}</li>
        <li>{t("Compare le code à 6 chiffres sur les deux écrans, puis confirme sur l'ordinateur.")}</li>
      </ol>
      <div class="notice">
        <Lock />
        <div>{t("Le lien du QR ne sert qu'une fois, pendant 5 minutes. Il ne contient ni mot de passe ni donnée.")}</div>
      </div>
    </div>
  );
}

function PairCode({ code, waiting }: { code: string; waiting: boolean }) {
  return (
    <div class="welcome">
      <Mark class="logo" />
      <h1>{t("Compare ce code")}</h1>
      <p>{t("Le même code doit s'afficher sur ton ordinateur. S'il est différent, annule là-bas : quelqu'un d'autre a répondu.")}</p>
      <div class="code" aria-label={t("Code d'association")}>
        {code.slice(0, 3)} {code.slice(3)}
      </div>
      {waiting && (
        <div class="code-wait">
          <span class="pulse" />
          {t("En attente de la confirmation sur ton ordinateur…")}
        </div>
      )}
    </div>
  );
}

function Pair({ fragment, onDone, onCancel }: { fragment: string; onDone: (d: Device) => void; onCancel: (error: string) => void }) {
  const [pairing, setPairing] = useState<Pairing | null>(null);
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
  if (!pairing)
    return (
      <div class="welcome">
        <Mark class="logo" />
        <h1>{t("Association…")}</h1>
        <p>{t("Ce téléphone crée sa clé. Elle ne quitte jamais cette page.")}</p>
      </div>
    );
  return <PairCode code={pairing.code} waiting />;
}

// ───────────── main ─────────────

function Main({ dev: initial, demo, onSignedOut }: { dev?: Device; demo?: Demo; onSignedOut: (error?: string) => void }) {
  const [dev, setDev] = useState<Device | undefined>(initial);
  const [copies, setCopies] = useState<Copies>(demo?.copies ?? {});
  const [friends, setFriends] = useState<FriendLive[] | null>(demo?.friends ?? null);
  const [offline, setOffline] = useState(demo?.screen === "offline");
  const [problems, setProblems] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [loaded, setLoaded] = useState(!!demo);
  const [tab, setTab] = useState<Tab>(demo?.tab ?? "today");
  const [sheet, setSheet] = useState(demo?.screen === "sheet");
  const now = demo?.now ?? new Date();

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
      if (e instanceof ApiError && e.status === 401) {
        await forget(null);
        return onSignedOut(e.message);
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

  const showConnect = !!copies.presence && friends !== null;
  const tabs: Array<{ id: Tab; label: string; Icon: () => preact.JSX.Element }> = [
    { id: "today", label: t("Aujourd'hui"), Icon: Sun },
    { id: "agenda", label: t("Agenda"), Icon: Calendar },
    { id: "projects", label: t("Projets"), Icon: Folder },
    { id: "tasks", label: t("Organisation"), Icon: Checks },
    ...(showConnect ? [{ id: "connect" as Tab, label: "TekConnect", Icon: Users }] : []),
  ];
  const current = tab === "connect" && !showConnect ? "today" : tab;
  const fresh = freshness(newest(copies), Math.floor(now.getTime() / 1000));

  return (
    <>
      <header class="top">
        <div class="top-row">
          <span class="brand">
            <Mark />
            TekBoard
          </span>
          <span class="top-actions">
            <button class={`icon-btn${busy ? " spin" : ""}`} aria-label={t("Actualiser")} onClick={refresh}>
              <Refresh />
            </button>
            <button class="icon-btn" aria-label={t("Ce téléphone")} onClick={() => setSheet(true)}>
              <Gear />
            </button>
          </span>
        </div>
        {loaded && (
          <div class="fresh" role="status">
            <span class={`dot ${offline || fresh.stale ? "warn" : "ok"}`} />
            {offline ? t("Hors ligne · {f}", { f: fresh.text }) : fresh.text}
          </div>
        )}
      </header>
      <main>
        {offline && (
          <div class="notice warn">
            <div>{t("Pas de réseau : tu vois la dernière copie gardée sur ce téléphone, toujours chiffrée.")}</div>
          </div>
        )}
        {problems.map((p) => (
          <div class="notice danger" key={p}>
            <div>{p}</div>
          </div>
        ))}
        {loaded &&
          (current === "today" ? (
            <Today c={copies} now={now} />
          ) : current === "agenda" ? (
            <AgendaView c={copies} now={now} initial={demo?.view} />
          ) : current === "projects" ? (
            <ProjectsView c={copies} now={now} />
          ) : current === "tasks" ? (
            <TasksView c={copies} now={now} />
          ) : (
            <ConnectView c={copies} friends={friends} />
          ))}
      </main>
      <nav class="tabs" aria-label={t("Sections")}>
        {tabs.map(({ id, label, Icon }) => (
          <button class="tab" aria-current={current === id ? "page" : undefined} onClick={() => (setTab(id), scrollTo(0, 0))} key={id}>
            <Icon />
            {label}
          </button>
        ))}
      </nav>
      {sheet && <PhoneSheet dev={dev} demo={!!demo} onClose={() => setSheet(false)} onForget={async () => (await forget(dev ?? null), onSignedOut())} />}
    </>
  );
}

function PhoneSheet({ dev, demo, onClose, onForget }: { dev?: Device; demo: boolean; onClose: () => void; onForget: () => void }) {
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
        <div class="kv" style={{ alignItems: "center" }}>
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
          <div class="notice danger">
            <div>
              {t("Ce téléphone oublie sa clé et ses copies. Pour le retrouver, il faudra l'associer de nouveau.")}
              <div class="toolbar">
                <button class="btn danger" onClick={onForget}>
                  {t("Oublier")}
                </button>
                <button class="btn" onClick={() => setSure(false)}>
                  {t("Garder")}
                </button>
              </div>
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

export function applyMode(m: string): void {
  if (m === "light" || m === "dark") document.documentElement.dataset.mode = m;
  else delete document.documentElement.dataset.mode;
}
