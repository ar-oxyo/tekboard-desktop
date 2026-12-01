// TekBoard Connect: people around you on the same network, by choice only. Turning it on,
// a pseudonym and a status, pairing with a code you both check, contacts you trust or
// block, an invitation code when discovery does not work, and what the network allows.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Ban, Check, Link2, Network, Radar, ShieldCheck, Trash2, UserPlus, Wifi, WifiOff, X } from "lucide-react";
import { SentInviteDialog } from "../cloud/InviteCard";
import { useCloudBus } from "../cloud/bus";
import { useEffect } from "react";
import { useMutation } from "@tanstack/react-query";
import { useFeature } from "../../lib/channel";
import { badgeText, connectPill, looksLikeInvite, totalUnread } from "../../lib/cloud";
import { Conversation } from "./Conversation";
import { Friends, useFriendActions } from "./Friends";
import { ProfileDialog } from "./Profile";
import { CLOUD_KEYS, useCloudLive, useCloudProfile } from "./social";
import { Badge } from "../../components/ui";
import { api as cloudApi, type CloudInviteCard } from "../../lib/api";
import { api, asAppError, type ConnectConfig, type ConnectDiagnosis, type ConnectState, type ConnectStatus, type PairRequest, type PeerView } from "../../lib/api";
import { CHOOSABLE, CONNECT_KEY, groupPeople, looksLikeTarget, STATUS } from "../../lib/connect";
import { StatusLabel } from "./StatusLabel";
import { CopyButton } from "../../components/CopyButton";
import { useUi } from "../../lib/store";
import { Menu, MenuItem } from "../../components/Menu";
import { Select } from "../../components/Select";
import { Button, Card, CardTitle, cn, Dot, EmptyState, ErrorNote, Field, Input, Spinner } from "../../components/ui";
import { timeAgo } from "../../lib/format";
import { Avatar } from "./Avatar";
import { AvatarPicker } from "../space/avatars";
import { Transfers } from "./Transfers";
import { t } from "../../lib/i18n";

export function useConnect() {
  return useQuery({ queryKey: CONNECT_KEY, queryFn: api.connectState, staleTime: Infinity });
}

function Nearby() {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const state = useConnect();
  const [busy, setBusy] = useState(false);
  const s = state.data;
  if (state.error) return <ErrorNote title={t("TekBoard Connect indisponible")}>{asAppError(state.error).message}</ErrorNote>;
  if (!s) return <Spinner />;
  const configure = async (patch: Partial<ConnectConfig>) => {
    setBusy(true);
    try {
      const next: ConnectConfig = { enabled: s.enabled, profile: s.profile, port: s.port ?? 0, interface: s.interface, space: s.space, ...patch };
      qc.setQueryData(CONNECT_KEY, await api.connectConfigure(next));
    } catch (e) {
      toast({ kind: "error", title: t("Connect"), detail: asAppError(e).message });
    } finally {
      setBusy(false);
    }
  };
  if (!s.enabled) return <Intro state={s} busy={busy} onEnable={(profile) => void configure({ enabled: true, profile })} />;
  return (
    <div className="grid grid-cols-1 gap-4 @4xl:grid-cols-[minmax(0,1fr)_340px]">
      <div className="space-y-4">
        {s.requests.filter((r) => r.state !== "silent").map((r) => (
          <RequestCard key={r.id} r={r} />
        ))}
        {s.problems.length > 0 && (
          <div className="space-y-1">
            {s.problems.map((p, i) => (
              <p key={i} className="rounded-md border border-warn/30 bg-warn/10 px-3 py-2 text-sm text-warn">
                {p}
              </p>
            ))}
          </div>
        )}
        <People state={s} />
        <Transfers />
      </div>
      <div className="space-y-4">
        <ProfileCard state={s} busy={busy} onSave={(profile) => void configure({ profile })} onDisable={() => void configure({ enabled: false })} />
        <InviteCard state={s} />
        <DiagnosisCard state={s} onInterface={(iface) => void configure({ interface: iface })} />
      </div>
    </div>
  );
}

function Intro({ state, busy, onEnable }: { state: ConnectState; busy: boolean; onEnable: (p: ConnectState["profile"]) => void }) {
  const [nick, setNick] = useState(state.profile.nick);
  return (
    <Card hero className="mx-auto max-w-2xl p-6">
      <div className="flex items-start gap-4">
        <Network className="mt-1 size-8 text-accent" />
        <div className="space-y-3">
          <h2 className="display text-xl text-fg">TekBoard Connect</h2>
          <p className="text-sm text-muted">{t("Retrouve les autres utilisateurs de TekBoard sur le même réseau, ou à distance avec un compte TekConnect, pour partager du code, des tests ou des rapports, coder ensemble dans VS Code ou travailler côte à côte dans TekSpace. Tout est facultatif.")}</p>
          <ul className="space-y-1.5 text-sm text-muted">
            <li className="flex gap-2">
              <ShieldCheck className="mt-0.5 size-4 shrink-0 text-ok" /> {t("Sur le réseau local, rien ne passe par Internet ni par un serveur : les ordinateurs se parlent directement, en chiffré (TLS 1.3, identité par certificat). Avec un compte TekConnect, les messages et les envois passent par le serveur de TekBoard, chiffrés de bout en bout.")}
            </li>
            <li className="flex gap-2">
              <ShieldCheck className="mt-0.5 size-4 shrink-0 text-ok" /> {t("La première connexion se fait à deux : chacun vérifie le même code à 6 chiffres. Tu peux bloquer quelqu'un à tout moment.")}
            </li>
            <li className="flex gap-2">
              <ShieldCheck className="mt-0.5 size-4 shrink-0 text-ok" /> {t("Seuls ton pseudonyme, ton avatar et ton statut sont annoncés. Aucun fichier ne part sans que tu le choisisses, et rien de reçu ne s'exécute tout seul.")}
            </li>
            <li className="flex gap-2">
              <ShieldCheck className="mt-0.5 size-4 shrink-0 text-ok" /> {t("TekBoard ne scanne jamais le réseau et ne contourne pas ses règles : si l'école isole les appareils, il te le dit.")}
            </li>
          </ul>
          <div className="flex items-end gap-2 pt-2">
            <Field label={t("Pseudonyme")}>
              <Input className="w-56" value={nick} maxLength={24} onChange={(e) => setNick(e.target.value)} />
            </Field>
            <Button variant="primary" icon={<Wifi className="size-3.5" />} busy={busy} onClick={() => onEnable({ ...state.profile, nick: nick.trim() || state.profile.nick })}>
              {t("Activer Connect")}
            </Button>
          </div>
        </div>
      </div>
    </Card>
  );
}

function RequestCard({ r }: { r: PairRequest }) {
  const toast = useUi((s) => s.toast);
  const answer = (accept: boolean) => void api.connectAnswer(r.id, accept).catch((e) => toast({ kind: "error", title: t("Connect"), detail: asAppError(e).message }));
  const text = r.state === "incoming" ? t("{n} veut se connecter à toi.", { n: r.profile.nick }) : r.state === "waiting" ? t("Demande envoyée à {n}, en attente de sa réponse.", { n: r.profile.nick }) : t("{n} a accepté. Confirme que vous voyez le même code.", { n: r.profile.nick });
  return (
    <Card hero className="flex items-center gap-4 p-4">
      <Avatar profile={r.profile} fp={r.fp} size={40} />
      <div className="min-w-0 flex-1">
        <p className="text-sm text-fg">{text}</p>
        <p className="text-xs text-faint" title={`${r.addr} · ${t("empreinte")} ${r.short}`}>
          {t("Vérifie l'empreinte avant d'accepter")}
        </p>
      </div>
      <div className="text-center">
        <p className="text-2xs text-faint">{t("Code à comparer")}</p>
        <p className="display font-mono text-xl tracking-widest text-accent-strong tabular">{r.code}</p>
      </div>
      {r.state === "waiting" ? (
        <Button size="sm" variant="ghost" onClick={() => answer(false)}>
          {t("Annuler")}
        </Button>
      ) : (
        <div className="flex gap-2">
          <Button size="sm" variant="primary" icon={<Check className="size-3.5" />} onClick={() => answer(true)}>
            {t("Le code est identique")}
          </Button>
          <Button size="sm" variant="ghost" icon={<X className="size-3.5" />} onClick={() => answer(false)}>
            {t("Refuser")}
          </Button>
        </div>
      )}
    </Card>
  );
}

function People({ state }: { state: ConnectState }) {
  const g = groupPeople(state.peers);
  const empty = g.online.length + g.nearby.length + g.offline.length === 0;
  return (
    <Card>
      <CardTitle right={<span className="text-xs text-faint">{state.mdns ? t("Recherche sur le réseau…") : t("Découverte automatique indisponible")}</span>}>
        <Radar className="size-4 text-faint" /> {t("Personnes")}
      </CardTitle>
      {empty ? (
        <EmptyState seed="connect" icon={<Radar className="size-6" />} title={t("Personne pour l'instant")}>
          {t("Les TekBoard qui ont activé Connect sur ce réseau apparaissent ici. Sinon, échangez vos codes d'invitation (à droite).")}
        </EmptyState>
      ) : (
        <div className="divide-y divide-ink/5">
          <Group title={t("En ligne")} people={g.online} />
          <Group title={t("À proximité")} people={g.nearby} />
          <Group title={t("Contacts absents")} people={g.offline} />
          {g.blocked.length > 0 && <Group title={t("Bloqués")} people={g.blocked} />}
        </div>
      )}
    </Card>
  );
}

function Group({ title, people }: { title: string; people: PeerView[] }) {
  if (people.length === 0) return null;
  return (
    <section className="px-2 py-2">
      <h3 className="px-2 pb-1 text-xs text-faint">
        {title} · {people.length}
      </h3>
      <ul>
        {people.map((p) => (
          <PersonRow key={p.fp} p={p} />
        ))}
      </ul>
    </section>
  );
}

function PersonRow({ p }: { p: PeerView }) {
  const toast = useUi((s) => s.toast);
  const err = (e: unknown) => toast({ kind: "error", title: t("Connect"), detail: asAppError(e).message });
  const status = p.trusted && !p.online ? STATUS.offline : STATUS[p.profile.status] ?? STATUS.available;
  return (
    <li className="row-hover flex items-center gap-3 rounded-md px-2 py-2">
      <Avatar profile={p.profile} fp={p.fp} size={32} online={p.online} />
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm text-fg">
          {p.profile.nick} {!p.trusted && !p.blocked && <span className="text-xs text-faint">· {t("non vérifié")}</span>}
        </p>
        <p className="truncate text-xs text-faint">
          {p.trusted && !p.online ? <Dot tone={status.tone}>{status.label}</Dot> : <StatusLabel status={p.profile.status} />}
          <span className="ml-2 font-mono">{p.short}</span>
          {!p.online && p.lastSeen ? <span className="ml-2">{t("vu {w}", { w: timeAgo(p.lastSeen) })}</span> : null}
        </p>
      </div>
      {!p.trusted && !p.blocked && (
        <Button size="sm" icon={<UserPlus className="size-3.5" />} onClick={() => void api.connectPair(p.fp).catch(err)}>
          {t("Se connecter")}
        </Button>
      )}
      <Menu>
        {p.blocked ? (
          <MenuItem icon={<Ban className="size-3.5" />} onSelect={() => void api.connectBlock(p.fp, false).catch(err)}>
            {t("Débloquer")}
          </MenuItem>
        ) : (
          <MenuItem icon={<Ban className="size-3.5" />} danger onSelect={() => void api.connectBlock(p.fp, true).catch(err)}>
            {t("Bloquer")}
          </MenuItem>
        )}
        {p.trusted && (
          <MenuItem icon={<Trash2 className="size-3.5" />} onSelect={() => void api.connectForget(p.fp).catch(err)}>
            {t("Oublier ce contact")}
          </MenuItem>
        )}
      </Menu>
    </li>
  );
}

function ProfileCard({ state, busy, onSave, onDisable }: { state: ConnectState; busy: boolean; onSave: (p: ConnectState["profile"]) => void; onDisable: () => void }) {
  const [nick, setNick] = useState(state.profile.nick);
  const changed = nick.trim() !== state.profile.nick;
  return (
    <Card>
      <CardTitle right={<Dot tone={state.running ? "ok" : "warn"}>{state.running ? t("Actif") : t("Démarrage…")}</Dot>}>{t("Toi")}</CardTitle>
      <div className="space-y-3 p-4">
        <div className="flex items-center gap-3">
          <Avatar profile={state.profile} fp={state.fp} size={44} online={state.running} />
          <div className="min-w-0 flex-1 space-y-1.5">
            <div className="flex gap-2">
              <Input value={nick} maxLength={24} onChange={(e) => setNick(e.target.value)} aria-label={t("Pseudonyme")} />
              {changed && (
                <Button size="sm" variant="primary" busy={busy} onClick={() => onSave({ ...state.profile, nick: nick.trim() })}>
                  OK
                </Button>
              )}
            </div>
            <Select<ConnectStatus> size="sm" label={t("Statut")} value={state.profile.status} onChange={(status) => onSave({ ...state.profile, status })} options={CHOOSABLE.map((s) => ({ value: s, label: STATUS[s].label, hint: s === "invisible" ? t("personne ne te voit") : undefined }))} />
          </div>
        </div>
        <details>
          <summary className="cursor-pointer text-xs text-muted hover:text-fg">{t("Changer d'avatar")}</summary>
          <div className="mt-2">
            <AvatarPicker value={state.profile.avatar} seed={state.fp} onPick={(avatar) => onSave({ ...state.profile, avatar })} />
          </div>
        </details>
        <p className="font-mono text-2xs text-faint" title={state.fp}>
          {t("Empreinte de cet appareil")} : {state.short}
        </p>
        <Button size="sm" variant="ghost" icon={<WifiOff className="size-3.5" />} busy={busy} onClick={onDisable}>
          {t("Désactiver Connect")}
        </Button>
      </div>
    </Card>
  );
}

function InviteCard({ state }: { state: ConnectState }) {
  const toast = useUi((s) => s.toast);
  const [target, setTarget] = useState("");
  const [busy, setBusy] = useState(false);
  const dial = async () => {
    setBusy(true);
    try {
      await api.connectDial(target.trim());
      toast({ kind: "info", title: t("Demande envoyée"), detail: t("Comparez le code affiché des deux côtés.") });
      setTarget("");
    } catch (e) {
      toast({ kind: "error", title: t("Connexion impossible"), detail: asAppError(e).message });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card>
      <CardTitle>
        <Link2 className="size-4 text-faint" /> {t("Invitation")}
      </CardTitle>
      <div className="space-y-3 p-4">
        <p className="text-xs text-muted">{t("Quand la découverte ne marche pas, donne ce code à ton ami (Teams, oral…) ou colle le sien.")}</p>
        {state.invite ? (
          <div className="flex items-center gap-3 rounded-(--radius-card) border border-line bg-well p-3">
            <Avatar profile={state.profile} fp={state.fp} size={36} online />
            <div className="min-w-0 flex-1">
              <p className="text-sm text-fg">{t("Rejoindre {n} sur TekBoard Connect", { n: state.profile.nick || t("cet ordinateur") })}</p>
              <code className="selectable block truncate font-mono text-2xs text-muted" title={state.invite}>
                {state.invite}
              </code>
            </div>
            <CopyButton text={state.invite} label={t("Copier le code")} />
          </div>
        ) : (
          <p className="text-xs text-faint">{t("Pas encore à l'écoute.")}</p>
        )}
        <div className="flex gap-2">
          <Input placeholder="tb1:… / 10.0.0.5:41234" className="font-mono text-xs" value={target} onChange={(e) => setTarget(e.target.value)} />
          <Button size="sm" busy={busy} disabled={!looksLikeTarget(target)} disabledReason={t("Code d'invitation (tb1:…) ou IP:PORT")} onClick={() => void dial()}>
            {t("Se connecter")}
          </Button>
        </div>
      </div>
    </Card>
  );
}

function DiagnosisCard({ state, onInterface }: { state: ConnectState; onInterface: (iface: string) => void }) {
  const [target, setTarget] = useState("");
  const [diag, setDiag] = useState<ConnectDiagnosis | null>(null);
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    try {
      setDiag(await api.connectDiagnose(target.trim() || null));
    } catch (e) {
      setDiag({ interfaces: [], listening: null, mdns: false, seen: 0, probe: null, probeText: asAppError(e).message, advice: [] });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card>
      <CardTitle right={<span className="text-xs text-faint" title={state.ip ? `${state.ip}:${state.port}` : undefined}>{state.ip ? t("Adresse") : ""}</span>}>
        <Network className="size-4 text-faint" /> {t("Réseau")}
      </CardTitle>
      <div className="space-y-3 p-4">
        <div className="flex gap-2">
          <Input placeholder={t("Adresse d'un ami à tester (facultatif)")} className="font-mono text-xs" value={target} onChange={(e) => setTarget(e.target.value)} />
          <Button size="sm" busy={busy} onClick={() => void run()}>
            {t("Diagnostiquer")}
          </Button>
        </div>
        {diag && (
          <div className="space-y-2 text-xs">
            {diag.advice.map((a, i) => (
              <p key={i} className="text-warn">
                {a}
              </p>
            ))}
            {diag.probeText && <p className={cn(diag.probe?.result === "open" ? "text-ok" : "text-muted")}>{diag.probeText}</p>}
            <p className="text-muted">
              {t("mDNS : {s} · {n} appareil(s) vu(s)", { s: diag.mdns ? t("actif") : t("indisponible"), n: diag.seen })}
            </p>
            <Select<string>
              size="sm"
              label={t("Interface")}
              value={state.interface || ""}
              onChange={onInterface}
              options={[{ value: "", label: t("Automatique") }, ...diag.interfaces.map((i) => ({ value: i.name, label: `${i.name} · ${i.ip}`, hint: i.kind === "virtual" ? t("virtuelle") : i.default ? t("par défaut") : i.kind }))]}
            />
          </div>
        )}
      </div>
    </Card>
  );
}

/** Where Connect opens: Friends (remote) and Nearby (LAN) where TekConnect is compiled in, Nearby alone elsewhere. */
export function ConnectPage() {
  const cloud = useFeature("cloud");
  return cloud ? <WithFriends /> : <Nearby />;
}

type Tab = "friends" | "nearby";

/** The line at the top: TekConnect's state, and the one action that fits it. */
function StatePill({ onEnable, enabling }: { onEnable: () => void; enabling: boolean }) {
  const live = useCloudLive();
  const servers = useQuery({ queryKey: CLOUD_KEYS.servers, queryFn: cloudApi.cloudServers, retry: false, staleTime: 60_000 });
  const [since, setSince] = useState(() => Date.now());
  const [, tick] = useState(0);
  const retry = live.data?.retryIn ?? null;
  const offline = live.data?.state === "offline";
  useEffect(() => setSince(Date.now()), [retry, live.data?.state]);
  useEffect(() => {
    if (!offline || !retry) return;
    const i = window.setInterval(() => tick((n) => n + 1), 1000);
    return () => window.clearInterval(i);
  }, [offline, retry]);
  const left = retry ? Math.max(1, retry - Math.floor((Date.now() - since) / 1000)) : null;
  const pill = connectPill(live.data ? { state: live.data.state, retryIn: left } : undefined, servers.data?.find((s) => s.active));
  return (
    <div className="flex items-center gap-2">
      <span role="status" className="inline-flex h-7 items-center rounded-full border border-line px-2.5">
        <Dot tone={pill.tone === "neutral" ? "neutral" : pill.tone}>{pill.text}</Dot>
      </span>
      {live.data?.state === "disabled" && (
        <Button size="sm" variant="primary" busy={enabling} onClick={onEnable}>
          {t("Activer")}
        </Button>
      )}
    </div>
  );
}

function PasteInvite() {
  const open = useCloudBus((s) => s.openInvite);
  const [on, setOn] = useState(false);
  const [text, setText] = useState("");
  if (!on)
    return (
      <Button size="sm" variant="ghost" onClick={() => setOn(true)}>
        {t("J'ai un lien d'invitation")}
      </Button>
    );
  return (
    <form
      className="flex items-center gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        if (looksLikeInvite(text)) {
          open(text.trim());
          setText("");
          setOn(false);
        }
      }}
    >
      <Input autoFocus className="w-64 text-xs" value={text} onChange={(e) => setText(e.target.value)} placeholder={t("Coller une invitation reçue…")} aria-label={t("Invitation reçue")} />
      <Button size="sm" type="submit" disabled={!looksLikeInvite(text)} disabledReason={t("Ce n'est pas un lien d'invitation TekConnect.")}>
        {t("Ouvrir")}
      </Button>
    </form>
  );
}

function WithFriends() {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const [tab, setTab] = useState<Tab>("friends");
  const [selected, setSelected] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [card, setCard] = useState<CloudInviteCard | null>(null);
  const status = useQuery({ queryKey: ["cloud", "status"], queryFn: cloudApi.cloudStatus, retry: false, staleTime: 10_000 });
  const live = useCloudLive();
  const disabled = live.data?.state === "disabled";
  const account = status.data?.signedIn === true;
  const usable = account && !disabled;
  const friends = useQuery({ queryKey: CLOUD_KEYS.friends, queryFn: cloudApi.cloudFriends, enabled: usable, retry: false, staleTime: 15_000 });
  const requests = useQuery({ queryKey: CLOUD_KEYS.requests, queryFn: cloudApi.cloudRequests, enabled: usable, retry: false, staleTime: 15_000 });
  const profile = useCloudProfile();
  const actions = useFriendActions();
  const enable = useMutation({
    mutationFn: () => cloudApi.cloudSetEnabled(true),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["cloud"] }),
    onError: (e) => toast({ kind: "error", title: t("TekConnect"), detail: asAppError(e).message }),
  });
  const invite = useMutation({
    mutationFn: () => cloudApi.cloudInviteCreate({ kind: "friend", showName: true, ttlDays: 7, maxUses: 1 }),
    onSuccess: setCard,
    onError: (e) => toast({ kind: "error", title: t("Invitation"), detail: asAppError(e).message }),
  });
  const list = friends.data ?? [];
  const friend = list.find((f) => f.accountId === selected) ?? null;
  const unread = totalUnread(list);
  const goSettings = () => {
    useUi.setState({ settingsTab: "privacy" });
    useUi.getState().setPage("settings");
  };
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <div role="tablist" aria-label={t("Connect")} className="flex gap-4 border-b border-transparent">
          {([["friends", t("Amis")], ["nearby", t("À proximité")]] as const).map(([id, label]) => (
            <button key={id} type="button" role="tab" aria-selected={tab === id} onClick={() => setTab(id)} className={cn("flex h-9 items-center gap-1.5 border-b-2 text-sm transition-colors duration-150", tab === id ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg")}>
              {label}
              {id === "friends" && unread > 0 && <Badge tone="accent">{badgeText(unread)}</Badge>}
            </button>
          ))}
        </div>
        <div className="ml-auto flex flex-wrap items-center gap-2">
          <StatePill onEnable={() => enable.mutate()} enabling={enable.isPending} />
          {tab === "friends" && usable && (
            <>
              <PasteInvite />
              <Button variant="primary" icon={<UserPlus className="size-3.5" />} busy={invite.isPending} onClick={() => invite.mutate()}>
                {t("Ajouter un ami")}
              </Button>
            </>
          )}
        </div>
      </div>

      {tab === "nearby" ? (
        <Nearby />
      ) : status.isPending ? (
        <Spinner />
      ) : !account ? (
        <Card>
          <EmptyState seed="connect-account" icon={<Network className="size-6" />} title={t("Pas de compte TekConnect")} action={<Button variant="primary" onClick={goSettings}>{t("Créer mon compte")}</Button>}>
            {t("Un compte sans mot de passe, pour retrouver tes amis hors du même Wi-Fi. Seul ton nom affiché est demandé.")}
          </EmptyState>
        </Card>
      ) : disabled ? (
        <Card>
          <EmptyState seed="connect-off" icon={<WifiOff className="size-6" />} title={t("TekConnect est désactivé")}>
            {t("Rien ne part vers le serveur. Tes amis et tes messages sont gardés sur cet ordinateur.")}
          </EmptyState>
        </Card>
      ) : (
        <div className="grid grid-cols-1 gap-4 @3xl:grid-cols-[20rem_minmax(0,1fr)] @5xl:grid-cols-[24rem_minmax(0,1fr)]">
          <div className={cn("min-w-0", friend && "hidden @3xl:block")}>
            {friends.error ? (
              <ErrorNote>{asAppError(friends.error).message}</ErrorNote>
            ) : friends.isPending ? (
              <Spinner />
            ) : (
              <Friends friends={list} requests={requests.data} me={profile.data} selected={selected} onSelect={(f) => setSelected(f.accountId)} onEditMe={() => setEditing(true)} menu={actions.menu} />
            )}
          </div>
          <div className={cn("min-w-0", !friend && "hidden @3xl:block")}>
            {friend ? (
              <Conversation key={friend.accountId} friend={friend} live={live.data} menu={actions.menu(friend)} onVerify={() => actions.verify(friend)} onBack={() => setSelected(null)} />
            ) : (
              list.length > 0 && (
                <Card>
                  <EmptyState icon={<Link2 className="size-6" />} title={t("Choisis un ami")}>
                    {t("Ses messages et vos échanges de fichiers apparaissent ici.")}
                  </EmptyState>
                </Card>
              )
            )}
          </div>
        </div>
      )}
      {editing && profile.data && <ProfileDialog profile={profile.data} onClose={() => setEditing(false)} />}
      {actions.dialogs}
      <SentInviteDialog card={card} onClose={() => setCard(null)} />
    </div>
  );
}
