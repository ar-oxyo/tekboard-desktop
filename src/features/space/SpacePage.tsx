// TekSpace: a small pixel-art campus where TekBoard contacts meet to work together. One of
// you hosts a space (it runs in their TekBoard), the others join. Walk with ZQSD / WASD /
// the arrows or a click, sit at a table, share goals, a focus timer, an ambience and the
// table's resources. Nothing records what you do elsewhere; microphone and camera are never used.
import { useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Coffee, DoorOpen, Hand, LifeBuoy, Music, PenTool, Pin, Play, Send, Share2, Square, Star, Target, Timer, Trash2, UserPlus, Users, Volume2, VolumeX, X } from "lucide-react";
import { check, refusal } from "../../lib/moderation";
import { api, asAppError, type ConnectConfig, type ConnectState, type LiveSession } from "../../lib/api";
import { useUi } from "../../lib/store";
import { useFeature } from "../../lib/channel";
import { usePref } from "../../lib/hooks";
import { useConnect } from "../connect/ConnectPage";
import { CHOOSABLE, CONNECT_KEY, STATUS } from "../../lib/connect";
import { audience, recipients } from "../../lib/share";
import { LIVE_KEY } from "../connect/LivePage";
import { Menu, MenuItem, MenuLabel, MenuSeparator } from "../../components/Menu";
import { Select } from "../../components/Select";
import { Badge, Button, Card, CardTitle, cn, EmptyState, ErrorNote, IconButton, Input, Meter, PageHeader } from "../../components/ui";
import { decodeLook, type Look } from "./avatar";
import { AvatarPicker } from "./avatars";
import { SpotifyLink } from "./spotify";
import { drawAvatar } from "./sprites";
import { roomName, seatById, TABLES, type TableDef } from "./map";
import { focusAt, REACTIONS, SOUNDS, SPACE_VERSION, type Nudge, type Player, type Sound, type SpaceState, type TableState } from "./protocol";
import { TableMusic } from "./TableMusic";
import { InviteCard } from "./InviteCard";
import { ONLINE_NOTE, OnlineInviteMenu, OnlineLobbyCard } from "./OnlineRoom";
import { liveSpaces, useSpaceLobby } from "./lobby";
import { dismissNudge, hostClock, inviteTo, join, leave, moveLocal, nudgeText, send, setAudience, startHosting, useSpace, type Nudged } from "./client";
import { SpaceEngine } from "./engine";
import { NUDGE_EVERY, NUDGE_SAME } from "./host";
import { timeAgo } from "../../lib/format";
import * as audio from "./audio";
import { joinBoard, useBoardBus } from "../whiteboard/bus";
import { t } from "../../lib/i18n";

const SOUND_LABEL: Record<Sound, string> = { rain: t("Pluie"), cafe: t("Café"), fire: t("Cheminée"), forest: t("Forêt"), library: t("Bibliothèque"), brown: t("Bruit brun") };

export default function SpacePage() {
  const qc = useQueryClient();
  const connect = useConnect();
  const mode = useSpace((s) => s.mode);
  // In an online room the identity is the TekConnect account's fingerprint, not the LAN one.
  const onlineFp = useSpace((s) => (s.online ? (s.me?.fp ?? null) : null));
  const st = connect.data;
  // A TekConnect account is enough for online rooms: the local network is then only a bonus.
  const cloudFeature = useFeature("cloud");
  const account = useQuery({ queryKey: ["cloud", "status"], queryFn: api.cloudStatus, retry: false, staleTime: 10_000, enabled: cloudFeature });
  const signedIn = cloudFeature && account.data?.signedIn === true;
  // Announces of a hosted space go to the paired contacts online at that moment.
  useEffect(() => setAudience(() => recipients(qc.getQueryData<ConnectState>(CONNECT_KEY)?.peers ?? []).map((p) => p.fp)), [qc]);
  if (!st) return null;
  const configure = async (patch: Partial<ConnectConfig>) => {
    const next: ConnectConfig = { enabled: st.enabled, profile: st.profile, port: st.port ?? 0, interface: st.interface, space: st.space, ...patch };
    qc.setQueryData(CONNECT_KEY, await api.connectConfigure(next));
  };
  const lan = st.enabled && st.running;
  if (!lan && !signedIn) {
    return (
      <EmptyState seed="space" icon={<Users className="size-6" />} title="TekSpace" action={<Button variant="primary" onClick={() => useUi.getState().setPage("connect")}>{t("Ouvrir Connect")}</Button>}>
        {t("TekSpace a besoin d'un compte TekConnect (dans Phone ou Connect) pour se retrouver en ligne, ou de TekBoard Connect pour le réseau local.")}
      </EmptyState>
    );
  }
  if (lan && !st.space && mode === "idle" && !signedIn) {
    return (
      <Card hero className="mx-auto max-w-xl space-y-3 p-6">
        <h2 className="display text-xl text-fg">TekSpace</h2>
        <p className="text-sm text-muted">{t("Un petit campus en pixel art pour travailler avec tes amis : tables de travail, café, bibliothèque, salle de concentration avec minuteur partagé et ambiances sonores. C'est facultatif et ne consomme rien tant que tu ne l'ouvres pas.")}</p>
        <Button variant="primary" onClick={() => void configure({ space: true })}>
          {t("Activer TekSpace")}
        </Button>
      </Card>
    );
  }
  const me = { fp: st.fp, nick: st.profile.nick, avatar: st.profile.avatar, status: st.profile.status };
  if (mode === "hosting" || mode === "joined") return <InSpace meFp={onlineFp ?? st.fp} connect={st} />;
  return <Lobby me={me} connect={st} lan={lan} onEnableLan={() => void configure({ space: true })} onAvatar={(avatar) => void configure({ profile: { ...st.profile, avatar } })} onDisable={() => { leave(); audio.shutdown(); void configure({ space: false }); }} />;
}

// ───────────────────────────── lobby ─────────────────────────────

function Lobby({ me, connect, lan, onEnableLan, onAvatar, onDisable }: { me: { fp: string; nick: string; avatar: string; status: string }; connect: ConnectState; lan: boolean; onEnableLan: () => void; onAvatar: (a: string) => void; onDisable: () => void }) {
  const { mode, error } = useSpace();
  const spaces = useSpaceLobby((s) => s.spaces);
  const invites = useSpaceLobby((s) => s.invites);
  const dismiss = (space: string) => useSpaceLobby.setState((s) => ({ invites: s.invites.filter((i) => i.space !== space) }));
  const [now, setNow] = useState(Date.now());
  const [name, setName] = useState("");
  const [nameError, setNameError] = useState<string | null>(null);
  // The space's name is seen by every contact: it passes the same moderation as a pseudonym.
  const open = () => {
    const why = refusal(check(name));
    setNameError(why);
    if (!why) startHosting(me, name);
  };
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 5000);
    return () => window.clearInterval(id);
  }, []);
  // The local network part: only with Connect running and TekSpace turned on there.
  const nearby = lan && connect.space;
  const online = new Set(recipients(nearby ? connect.peers : []).map((p) => p.fp));
  const list = liveSpaces(spaces, now).filter((s) => online.has(s.host));
  return (
    <>
    <PageHeader title="TekSpace" subtitle={t("Un campus en pixel art pour travailler ensemble")} />
    <div className="grid grid-cols-[minmax(0,1fr)_360px] gap-4">
      <div className="space-y-4">
        {error && <ErrorNote>{error}</ErrorNote>}
        {nearby && invites.map((i) => (
          <InviteCard key={i.space} invite={i} busy={mode === "joining"} disabledReason={i.v !== SPACE_VERSION ? t("Version de TekSpace différente : mettez-vous à jour") : !online.has(i.host) ? (connect.peers.some((p) => p.fp === i.host && p.trusted) ? t("Son TekBoard n'est plus joignable") : t("Tu n'es pas appairé(e) avec l'hôte de cet espace")) : null} onJoin={() => (dismiss(i.space), join(me, i.space, i.host))} onDismiss={() => dismiss(i.space)} />
        ))}
        <OnlineLobbyCard profile={me} />
        {nearby ? (
          <>
        <Card>
          <CardTitle>
            <Users className="size-4 text-faint" /> {t("Espaces ouverts par tes contacts")}
          </CardTitle>
          {list.length === 0 ? (
            <p className="px-4 py-6 text-center text-sm text-muted">{t("Aucun pour l'instant. Ouvre le tien : tes contacts connectés le verront apparaître.")}</p>
          ) : (
            <ul className="divide-y divide-ink/5">
              {list.map((s) => (
                <li key={s.space} className="flex items-center gap-3 px-4 py-2.5">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm text-fg">{s.name}</p>
                    <p className="text-xs text-faint">{t("ouvert par {h} · {n} personne(s)", { h: s.hostNick, n: s.count })}</p>
                  </div>
                  {s.v !== SPACE_VERSION ? <Badge tone="warn">{t("autre version")}</Badge> : null}
                  <Button size="sm" variant="primary" busy={mode === "joining"} disabled={s.v !== SPACE_VERSION} disabledReason={t("Version de TekSpace différente : mettez-vous à jour")} onClick={() => join(me, s.space, s.host)}>
                    {t("Entrer")}
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </Card>
        <Card className="space-y-3 p-4">
          <h3 className="text-sm text-fg">{t("Ouvrir mon espace")}</h3>
          <p className="text-xs text-muted">{t("L'espace tourne dans ton TekBoard : tant qu'il reste ouvert, tes contacts peuvent te rejoindre. Il se ferme quand tu le quittes ou fermes TekBoard.")}</p>
          <div className="flex gap-2">
            <Input placeholder={t("Nom de l'espace (facultatif)")} value={name} maxLength={60} onChange={(e) => { setName(e.target.value); setNameError(null); }} onKeyDown={(e) => e.key === "Enter" && open()} />
            <Button variant="primary" icon={<Play className="size-3.5" />} onClick={open}>
              {t("Ouvrir")}
            </Button>
          </div>
          {nameError && <p className="text-xs text-danger">{nameError}</p>}
        </Card>
          </>
        ) : (
          <Card className="space-y-3 p-4">
            <p className="text-xs text-muted">{lan ? t("Pour retrouver aussi les personnes à proximité, active TekSpace sur le réseau local.") : t("Pour retrouver aussi les personnes à proximité, active TekBoard Connect.")}</p>
            <Button size="sm" onClick={() => (lan ? onEnableLan() : useUi.getState().setPage("connect"))}>
              {lan ? t("Activer TekSpace") : t("Ouvrir Connect")}
            </Button>
          </Card>
        )}
        {nearby && (
          <button type="button" className="text-xs text-faint hover:text-fg" onClick={onDisable}>
            {t("Désactiver TekSpace")}
          </button>
        )}
      </div>
      <AvatarEditor value={me.avatar} seed={me.fp} onSave={onAvatar} />
    </div>
    </>
  );
}

function AvatarPreview({ look, size = 96 }: { look: Look; size?: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current?.getContext("2d");
    if (!c) return;
    c.imageSmoothingEnabled = false;
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, 64, 64);
    c.setTransform(size / 20, 0, 0, size / 20, 0, 0);
    drawAvatar(c, look, 2, 3, "down");
  }, [look, size]);
  return <canvas ref={ref} width={size} height={size} style={{ width: size, height: size, imageRendering: "pixelated" }} aria-label={t("Aperçu du personnage")} />;
}

/** Your character: a ready-made avatar or your own, kept in your Connect profile (everyone sees the same). */
function AvatarEditor({ value, seed, onSave }: { value: string; seed: string; onSave: (a: string) => void }) {
  return (
    <Card>
      <CardTitle>{t("Ton personnage")}</CardTitle>
      <div className="space-y-3 p-4">
        <div className="flex justify-center rounded-md bg-ink/4 py-2">
          <AvatarPreview look={decodeLook(value, seed)} />
        </div>
        <AvatarPicker value={value} seed={seed} onPick={onSave} />
      </div>
    </Card>
  );
}

// ───────────────────────────── in a space ─────────────────────────────

function mySeatTable(space: SpaceState | null, fp: string): { def: TableDef; state: TableState } | null {
  const seat = space?.players[fp]?.seat;
  const found = seat ? seatById(seat) : null;
  return found && space ? { def: found.table, state: space.tables[found.table.id] } : null;
}

function InSpace({ meFp, connect }: { meFp: string; connect: ConnectState }) {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const { mode, version, online, link } = useSpace();
  const space = useSpace((s) => s.space);
  const canvas = useRef<HTMLCanvasElement>(null);
  const engine = useRef<SpaceEngine | null>(null);
  const [focusTable, setFocusTable] = useState<TableDef | null>(null);
  const [muted, setMuted] = usePref("space.muted", false);
  const [volume, setVolume] = usePref("space.volume", 0.5);
  const [dndInFocus, setDndInFocus] = usePref("space.dndInFocus", false);
  const [personMenu, setPersonMenu] = useState<{ fp: string; x: number; y: number } | null>(null);
  const nudges = useSpace((s) => s.nudges);
  // Waiting invitations: asked again when someone connects (theirs is handed over then).
  const onlineSig = connect.peers.filter((p) => p.online).map((p) => p.fp).sort().join(",");
  const pending = useQuery({ queryKey: ["space", "invites", space?.id, onlineSig], queryFn: () => api.spaceInvitesPending(space!.id), enabled: !!space });
  useEffect(() => {
    if (!canvas.current) return;
    const e = new SpaceEngine(canvas.current, {
      me: meFp,
      state: () => useSpace.getState().space,
      onMove: moveLocal,
      onSit: (seat) => send({ t: "space.sit", space: useSpace.getState().space!.id, seat: seat.id }),
      onStand: () => send({ t: "space.stand", space: useSpace.getState().space!.id }),
      onTable: setFocusTable,
      onAvatar: (fp, at) => setPersonMenu({ fp, ...at }),
      clock: () => hostClock.now(),
    });
    engine.current = e;
    return () => {
      e.destroy();
      engine.current = null;
    };
  }, [meFp]);
  // Network changes wake the engine up (it sleeps when nothing moves).
  useEffect(() => engine.current?.wake(), [version]);
  // Whoever just nudged you is marked on the campus for a moment.
  const lastNudge = nudges.at(-1);
  useEffect(() => {
    if (lastNudge) engine.current?.mark(lastNudge.from);
  }, [lastNudge]);
  const table = mySeatTable(space, meFp);
  const [favId] = usePref<string | null>("space.favTable", null);
  const favTable = TABLES.find((x) => x.id === favId) ?? null;
  // The table's ambience plays for the people seated at it, each at their own volume.
  useEffect(() => {
    audio.setMuted(muted);
    audio.setVolume(volume);
    audio.play(table?.state.ambience?.sound ?? null);
  }, [table?.state.ambience?.sound, muted, volume]);
  useEffect(() => () => audio.play(null), []);
  // Optional: "do not disturb" during the work phases of the table's focus timer.
  const working = table?.state.focus?.phase === "work";
  const before = useRef<string | null>(null);
  useEffect(() => {
    if (!dndInFocus) return;
    const cur = qc.getQueryData<ConnectState>(CONNECT_KEY);
    if (!cur) return;
    if (working && cur.profile.status !== "dnd") {
      before.current = cur.profile.status;
      void api.connectConfigure({ enabled: cur.enabled, profile: { ...cur.profile, status: "dnd" }, port: cur.port ?? 0, interface: cur.interface, space: cur.space }).then((s) => qc.setQueryData(CONNECT_KEY, s));
    } else if (!working && before.current) {
      const back = before.current;
      before.current = null;
      void api.connectConfigure({ enabled: cur.enabled, profile: { ...cur.profile, status: back as ConnectState["profile"]["status"] }, port: cur.port ?? 0, interface: cur.interface, space: cur.space }).then((s) => qc.setQueryData(CONNECT_KEY, s));
    }
  }, [working, dndInFocus, qc]);
  // Profile changes (pseudonym, avatar, status) follow into the space.
  useEffect(() => {
    if (space) send({ t: "space.profile", space: space.id, nick: connect.profile.nick, avatar: connect.profile.avatar, status: connect.profile.status });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [connect.profile.nick, connect.profile.avatar, connect.profile.status]);
  if (!space) return null;
  const me = space.players[meFp];
  const people = Object.values(space.players);
  const groups = audience(connect.peers);
  const inviteable = groups.online.filter((p) => !space.players[p.fp]);
  const absent = groups.offline.filter((p) => !space.players[p.fp]);
  const waiting = new Set(pending.data ?? []);
  const invite = (fp: string, nick: string) =>
    void inviteTo(fp).then(
      (r) => {
        toast(r === "sent" ? { kind: "ok", title: t("{n} est invité(e)", { n: nick }) } : { kind: "ok", title: t("Invitation gardée pour {n}", { n: nick }), detail: t("Elle lui sera remise à sa reconnexion, tant que tu restes dans l'espace.") });
        void pending.refetch();
      },
      (e) => toast({ kind: "error", title: "TekSpace", detail: asAppError(e).message }),
    );
  const cancelInvite = (fp: string) => void api.spaceInviteCancel(fp, space.id).then(() => pending.refetch(), (e) => toast({ kind: "error", title: "TekSpace", detail: asAppError(e).message }));
  return (
    <div className="flex h-[calc(100vh-7.5rem)] min-h-[520px] flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="display text-md text-fg">{space.name}</h2>
        <Badge>{t("{n} présent(s)", { n: people.length })}</Badge>
        {mode === "hosting" && <Badge tone="accent">{t("tu héberges")}</Badge>}
        {online && <Badge>{t("en ligne")}</Badge>}
        {online && link !== "online" && <Badge tone="warn">{link === "offline" ? t("reconnexion…") : t("connexion…")}</Badge>}
        <span className="text-xs text-faint">{me ? t(roomName(me.x, me.y) ?? "") : ""}</span>
        <div className="ml-auto flex items-center gap-1.5">
          <Select size="sm" className="w-44" label={t("Statut")} value={connect.profile.status} onChange={(status) => void api.connectConfigure({ enabled: connect.enabled, profile: { ...connect.profile, status }, port: connect.port ?? 0, interface: connect.interface, space: connect.space }).then((s) => qc.setQueryData(CONNECT_KEY, s))} options={CHOOSABLE.map((s) => ({ value: s, label: STATUS[s].label }))} />
          <IconButton label={muted ? t("Remettre le son") : t("Couper le son")} active={!muted} onClick={() => setMuted(!muted)}>
            {muted ? <VolumeX className="size-4" /> : <Volume2 className="size-4" />}
          </IconButton>
          <input type="range" min={0} max={1} step={0.05} value={volume} onChange={(e) => setVolume(Number(e.target.value))} aria-label={t("Volume de l'ambiance")} className="w-20 accent-(--color-accent)" />
          {online && mode === "hosting" && <OnlineInviteMenu />}
          {!online && <Menu trigger={<Button size="sm" icon={<UserPlus className="size-3.5" />}>{t("Inviter")}</Button>}>
            <MenuLabel>{t("Contacts connectés")}</MenuLabel>
            {inviteable.length === 0 && <MenuItem disabled>{t("Personne d'autre en ligne")}</MenuItem>}
            {inviteable.map((p) => (
              <MenuItem key={p.fp} onSelect={() => invite(p.fp, p.profile.nick)}>
                {p.profile.nick}
              </MenuItem>
            ))}
            {absent.length > 0 && (
              <>
                <MenuSeparator />
                <MenuLabel>{t("Absents : remise à leur retour")}</MenuLabel>
                {absent.map((p) =>
                  waiting.has(p.fp) ? (
                    <MenuItem key={p.fp} hint={t("en attente")} title={t("Annuler l'invitation de {n}", { n: p.profile.nick })} onSelect={() => cancelInvite(p.fp)}>
                      {p.profile.nick}
                    </MenuItem>
                  ) : (
                    <MenuItem key={p.fp} title={t("TekBoard la garde et la remet à {n} dès sa reconnexion, tant que tu restes dans l'espace.", { n: p.profile.nick })} onSelect={() => invite(p.fp, p.profile.nick)}>
                      {p.profile.nick}
                    </MenuItem>
                  ),
                )}
              </>
            )}
          </Menu>}
          <Button size="sm" variant="ghost" icon={<DoorOpen className="size-3.5" />} onClick={() => { audio.play(null); leave(); }}>
            {mode === "hosting" ? t("Fermer l'espace") : t("Quitter")}
          </Button>
        </div>
      </div>
      {online && <p className="-mt-1 text-xs text-faint">{t(ONLINE_NOTE)}</p>}
      <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_320px] gap-3">
        <div className="card relative min-h-0 overflow-hidden">
          <canvas ref={canvas} tabIndex={0} className="block size-full outline-none" aria-label={t("Le campus : ZQSD, WASD ou flèches pour marcher, clic pour aller quelque part ou s'asseoir à une table")} />
          <p className="pointer-events-none absolute bottom-2 left-3 rounded-(--radius-sm) bg-surface/85 px-2 py-0.5 text-2xs text-muted">{t("ZQSD / WASD / flèches · clic pour marcher · clic sur une table pour s'asseoir · clic sur quelqu'un pour lui faire signe")}</p>
          {personMenu && space.players[personMenu.fp] && (
            <Menu open align="start" onOpenChange={(o) => !o && setPersonMenu(null)} trigger={<span aria-hidden className="pointer-events-none absolute size-px" style={{ left: personMenu.x, top: personMenu.y }} />}>
              <PersonItems person={space.players[personMenu.fp]} spaceId={space.id} />
            </Menu>
          )}
        </div>
        <div className="min-h-0 space-y-3 overflow-y-auto">
          {nudges.length > 0 && <NudgeList nudges={nudges} space={space} engine={engine} />}
          {table ? (
            <TablePanel space={space} meFp={meFp} def={table.def} state={table.state} dndInFocus={dndInFocus} setDndInFocus={setDndInFocus} />
          ) : (
            <Card className="space-y-2 p-4 text-sm text-muted">
              <p>{focusTable ? t("Direction « {n} »…", { n: t(focusTable.name) }) : t("Clique sur une table pour t'y asseoir.")}</p>
              {favTable && !focusTable && (
                <Button size="sm" icon={<Star className="size-3.5" />} onClick={() => engine.current?.goSit(favTable)}>
                  {t("S'asseoir à ma table favorite ({n})", { n: t(favTable.name) })}
                </Button>
              )}
            </Card>
          )}
          <Card>
            <CardTitle>
              <Users className="size-4 text-faint" /> {t("Présents")}
            </CardTitle>
            <ul className="divide-y divide-ink/5">
              {people.map((p) => {
                const where = p.seat ? seatById(p.seat)?.table : null;
                const row = (
                  <>
                    <AvatarPreview look={decodeLook(p.avatar, p.fp)} size={28} />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-sm text-fg">
                        {p.nick} {p.fp === space.host && <span className="text-2xs text-faint">· {t("hôte")}</span>}
                      </span>
                      <span className="block truncate text-2xs text-faint">
                        {p.status === "break" && <Coffee className="mr-1 inline size-3 text-warn" aria-hidden />}
                        {(STATUS[p.status as keyof typeof STATUS] ?? STATUS.available).label}
                        {where ? ` · ${t(where.name)}` : ""}
                      </span>
                    </span>
                  </>
                );
                return (
                  <li key={p.fp}>
                    {p.fp === meFp ? (
                      <div className="flex items-center gap-2 px-3 py-1.5">{row}</div>
                    ) : (
                      <Menu align="start" trigger={<button type="button" className="flex w-full items-center gap-2 px-3 py-1.5 text-left hover:bg-hover" title={t("Faire signe à {n}", { n: p.nick })}>{row}</button>}>
                        <PersonItems person={p} spaceId={space.id} />
                      </Menu>
                    )}
                  </li>
                );
              })}
            </ul>
          </Card>
        </div>
      </div>
    </div>
  );
}

/** Nudges sent from here, to say "wait a little" before the host would refuse silently. */
const sentAt = new Map<string, number>();

/** The menu on someone's character (or their line in "Présents"): small signals to them. */
function PersonItems({ person, spaceId }: { person: Player; spaceId: string }) {
  const toast = useUi((s) => s.toast);
  const dnd = person.status === "dnd";
  const nudge = (kind: Nudge) => {
    const now = Date.now();
    const same = `${person.fp}:${kind}`;
    if (now - (sentAt.get("") ?? 0) < NUDGE_EVERY || now - (sentAt.get(same) ?? 0) < NUDGE_SAME) {
      toast({ kind: "info", title: t("Déjà envoyé"), detail: t("Laisse-lui un peu de temps avant de renvoyer ce signe.") });
      return;
    }
    sentAt.set("", now);
    sentAt.set(same, now);
    send({ t: "space.nudge", space: spaceId, to: person.fp, kind });
    if (kind !== "wave") toast({ kind: "ok", title: t("Envoyé à {n}", { n: person.nick }) });
  };
  const why = dnd ? t("{n} est en « Ne pas déranger »", { n: person.nick }) : undefined;
  return (
    <>
      <MenuLabel>
        {person.nick} · {(STATUS[person.status as keyof typeof STATUS] ?? STATUS.available).label}
      </MenuLabel>
      <MenuItem icon={<Hand className="size-4" />} disabled={dnd} title={why} onSelect={() => nudge("wave")}>
        {t("Saluer")}
      </MenuItem>
      <MenuItem icon={<Coffee className="size-4" />} disabled={dnd} title={why} onSelect={() => nudge("coffee")}>
        {t("Proposer un café")}
      </MenuItem>
      <MenuItem icon={<Users className="size-4" />} disabled={dnd} title={why} onSelect={() => nudge("cowork")}>
        {t("On bosse ensemble ?")}
      </MenuItem>
      <MenuItem icon={<LifeBuoy className="size-4" />} disabled={dnd} title={why} onSelect={() => nudge("help")}>
        {t("Besoin d'aide")}
      </MenuItem>
    </>
  );
}

/** Nudges received: who, what, and the answer in one click (walking there for a "yes"). */
function NudgeList({ nudges, space, engine }: { nudges: Nudged[]; space: SpaceState; engine: RefObject<SpaceEngine | null> }) {
  // Answers ("on my way", "later") go away by themselves after a while.
  useEffect(() => {
    const answers = nudges.filter((n) => n.kind === "ok" || n.kind === "later");
    if (!answers.length) return;
    const id = window.setTimeout(() => answers.forEach((n) => dismissNudge(n.id)), 12_000);
    return () => window.clearTimeout(id);
  }, [nudges]);
  const answer = (n: Nudged, yes: boolean) => {
    send({ t: "space.nudge", space: space.id, to: n.from, kind: yes ? "ok" : "later" });
    dismissNudge(n.id);
    if (!yes) return;
    const from = space.players[n.from];
    const theirTable = from?.seat ? seatById(from.seat)?.table : null;
    // A coffee is at the café: at their table if they sit there, else the first café table.
    if (n.kind === "coffee" && theirTable?.zone !== "cafe") {
      const cafe = TABLES.find((x) => x.zone === "cafe");
      if (cafe) engine.current?.goSit(cafe);
    } else engine.current?.goTo(n.from);
  };
  return (
    <ul className="space-y-2" aria-label={t("Signes reçus")} aria-live="polite">
      {nudges.map((n) => {
        const from = space.players[n.from];
        const asks = n.kind === "coffee" || n.kind === "cowork" || n.kind === "help";
        return (
          <li key={n.id} className="anim-rise space-y-2 rounded-(--radius-card) border border-line bg-surface p-3">
            <div className="flex items-center gap-2.5">
              {from ? <AvatarPreview look={decodeLook(from.avatar, from.fp)} size={28} /> : null}
              <p className="min-w-0 flex-1 text-sm text-fg">
                {nudgeText(n.kind, n.nick)}
                <span className="block text-2xs text-faint">{timeAgo(Math.floor(n.at / 1000))}</span>
              </p>
              <IconButton label={t("Fermer")} onClick={() => dismissNudge(n.id)}>
                <X className="size-3.5" />
              </IconButton>
            </div>
            {asks && from && (
              <div className="flex justify-end gap-1.5">
                <Button size="sm" variant="ghost" onClick={() => answer(n, false)}>
                  {t("Plus tard")}
                </Button>
                <Button size="sm" variant="secondary" onClick={() => answer(n, true)}>
                  {t("J'arrive")}
                </Button>
              </div>
            )}
            {n.kind === "wave" && from && (
              <div className="flex justify-end">
                <Button size="sm" variant="secondary" icon={<Hand className="size-3.5" />} onClick={() => { send({ t: "space.nudge", space: space.id, to: n.from, kind: "wave" }); dismissNudge(n.id); }}>
                  {t("Saluer aussi")}
                </Button>
              </div>
            )}
          </li>
        );
      })}
    </ul>
  );
}

function remaining(endsAt: number, now: number): string {
  const s = Math.max(0, Math.round((endsAt - now) / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/**
 * Shares what you listen to at your table, read every 10 s while the window is visible, from
 * the source you chose (your desktop player, or your Spotify account). Stopping or leaving the
 * table clears it. It is what you hear, never a synchronised playback.
 */
function useMusicShare(space: SpaceState, table: TableDef, source: "mpris" | "spotify" | null) {
  const toast = useUi((s) => s.toast);
  const last = useRef<string>("");
  useEffect(() => {
    if (!source) return;
    let stopped = false;
    const read = async () => {
      if (document.hidden) return;
      try {
        const np = await api.musicNow(source);
        if (stopped) return;
        const key = np ? `${np.title}|${np.artist}|${np.playing}` : "";
        if (key === last.current) return;
        const trackChanged = !np || last.current.split("|").slice(0, 2).join("|") !== `${np.title}|${np.artist}`;
        last.current = key;
        send({ t: "space.music", space: space.id, table: table.id, music: np ? { title: np.title, artist: np.artist, art: trackChanged ? np.art : null, playing: np.playing, source: np.source, at: Date.now() } : null });
      } catch (e) {
        if (!stopped) toast({ kind: "error", title: t("Musique"), detail: asAppError(e).message });
      }
    };
    void read();
    const id = window.setInterval(() => void read(), 10_000);
    return () => {
      stopped = true;
      window.clearInterval(id);
      last.current = "";
      send({ t: "space.music", space: space.id, table: table.id, music: null });
    };
  }, [source, space.id, table.id, toast]);
}

function TablePanel({ space, meFp, def, state, dndInFocus, setDndInFocus }: { space: SpaceState; meFp: string; def: TableDef; state: TableState; dndInFocus: boolean; setDndInFocus: (v: boolean) => void }) {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const owner = state.owner === meFp || space.host === meFp;
  const seated = Object.values(space.players).filter((p) => p.seat && seatById(p.seat)?.table.id === def.id);
  const others = seated.filter((p) => p.fp !== meFp);
  const [goal, setGoal] = useState(state.goals[meFp]?.text ?? "");
  const [pinText, setPinText] = useState("");
  const [work, setWork] = useState(25);
  const [rest, setRest] = useState(5);
  const [now, setNow] = useState(Date.now());
  const [say, setSay] = useState("");
  const [sayError, setSayError] = useState<string | null>(null);
  const [fav, setFav] = usePref<string | null>("space.favTable", null);
  const [source, setSource] = useState<"mpris" | "spotify" | null>(null);
  useMusicShare(space, def, source);
  useEffect(() => {
    if (!state.focus) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [state.focus]);
  // The shared timer, read on the host's clock: everyone at the table sees the same second.
  const focus = state.focus ? focusAt(state.focus, hostClock.now(now)) : null;
  const phaseKey = focus ? `${focus.cycle}:${focus.phase}` : "";
  const lastPhase = useRef(phaseKey);
  useEffect(() => {
    // A soft chime when the phase changes (not when the timer starts or stops).
    if (lastPhase.current && phaseKey && lastPhase.current !== phaseKey && focus) audio.chime(focus.phase);
    lastPhase.current = phaseKey;
  }, [phaseKey, focus]);
  const chatEnd = useRef<HTMLDivElement>(null);
  useEffect(() => {
    chatEnd.current?.scrollIntoView({ block: "nearest" });
  }, [state.chat?.length]);
  const tableMsg = (patch: Record<string, unknown>) => send({ t: "space.table", space: space.id, table: def.id, ...patch } as never);
  const live = qc.getQueryData<LiveSession | null>(LIVE_KEY);
  const sameSpace = useMemo(() => new Set(others.map((p) => p.fp)), [others]);
  // Checked before sending (the host checks again: this is only to say it sooner).
  const moderated = (text: string, then: () => void, onError: (e: string | null) => void = (e) => e && toast({ kind: "error", title: t("Message refusé"), detail: e })) => {
    const why = refusal(check(text));
    onError(why);
    if (!why) then();
  };
  const sendSay = () => moderated(say, () => { send({ t: "space.say", space: space.id, table: def.id, text: say.trim() }); setSay(""); }, setSayError);

  return (
    <Card hero>
      <div className="flex items-start gap-2 border-b border-ink/6 px-4 py-3">
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-2 text-sm font-semibold text-fg">
            {t(def.name)}
            {fav === def.id && <Star className="size-3.5 fill-current text-accent" aria-label={t("Table favorite")} />}
          </p>
          <p className="truncate text-xs text-muted">{state.topic || (state.privacy === "reserved" ? t("Réservée au groupe") : t("Ouverte à tous"))}</p>
        </div>
        <Menu label={t("Options de la table")}>
          {owner && <MenuItem onSelect={() => { const v = window.prompt(t("Sujet ou projet de la table (ex. my_ls)"), state.topic); if (v !== null) moderated(v, () => tableMsg({ topic: v.slice(0, 120) })); }}>{t("Changer le sujet…")}</MenuItem>}
          {owner && <MenuItem onSelect={() => tableMsg({ privacy: state.privacy === "open" ? "reserved" : "open" })}>{state.privacy === "open" ? t("Réserver au groupe") : t("Ouvrir à tous")}</MenuItem>}
          {owner && state.privacy === "reserved" && (
            <>
              <MenuLabel>{t("Peuvent s'asseoir")}</MenuLabel>
              {Object.values(space.players).filter((p) => p.fp !== meFp).map((p) => (
                <MenuItem key={p.fp} onSelect={() => tableMsg({ members: state.members.includes(p.fp) ? state.members.filter((m) => m !== p.fp) : [...state.members, p.fp] })} hint={state.members.includes(p.fp) ? "✓" : undefined}>{p.nick}</MenuItem>
              ))}
            </>
          )}
          <MenuItem icon={<Star className="size-4" />} onSelect={() => setFav(fav === def.id ? null : def.id)}>{fav === def.id ? t("Ne plus en faire ma table favorite") : t("En faire ma table favorite")}</MenuItem>
          <MenuItem icon={<Share2 className="size-4" />} disabled={others.length === 0} onSelect={() => useUi.getState().openSharePicker("note", others.map((p) => p.fp))}>{t("Partager une note avec la table…")}</MenuItem>
          <MenuItem icon={<Send className="size-4" />} disabled={!live?.link || others.length === 0} onSelect={() => void Promise.all(others.filter((p) => sameSpace.has(p.fp)).map((p) => api.liveInvite(p.fp))).then(() => toast({ kind: "ok", title: t("Session TekLive proposée à la table") }), (e) => toast({ kind: "error", title: "TekLive", detail: asAppError(e).message }))}>{t("Inviter la table dans ma session TekLive")}</MenuItem>
          <MenuItem onSelect={() => send({ t: "space.stand", space: space.id })}>{t("Se lever")}</MenuItem>
        </Menu>
      </div>

      <div className="space-y-4 p-4 text-sm">
        {/* Who is here */}
        <ul className="flex flex-wrap gap-2" aria-label={t("Assis à la table")}>
          {seated.map((p) => (
            <li key={p.fp} className="flex items-center gap-1.5 rounded-full bg-ink/5 py-0.5 pr-2.5 pl-0.5" title={(STATUS[p.status as keyof typeof STATUS] ?? STATUS.available).label}>
              <AvatarPreview look={decodeLook(p.avatar, p.fp)} size={22} />
              <span className="max-w-24 truncate text-xs text-fg">{p.fp === meFp ? t("toi") : p.nick}</span>
            </li>
          ))}
        </ul>

        {/* The three main actions */}
        <div className="grid grid-cols-3 gap-1.5 [&>*]:min-w-0 [&>*]:px-2">
          {state.focus ? (
            <Button size="sm" variant="secondary" icon={<Square className="size-3.5" />} onClick={() => send({ t: "space.focus", space: space.id, table: def.id, action: "stop" })}>{t("Fin du focus")}</Button>
          ) : (
            <Button size="sm" variant="primary" icon={<Timer className="size-3.5" />} onClick={() => send({ t: "space.focus", space: space.id, table: def.id, action: "start", workMin: work, breakMin: rest })} title={t("{w} min de travail, {r} min de pause, pour toute la table", { w: work, r: rest })}>{t("Focus")}</Button>
          )}
          <Menu trigger={<Button size="sm" variant="secondary" className="w-full" icon={<Music className="size-3.5" />}>{source ? t("Partagée") : t("Ma musique")}</Button>} label={t("Ma musique")}>
            <MenuLabel>{t("Partager ce que j'écoute")}</MenuLabel>
            <MenuItem hint={source === "mpris" ? "✓" : undefined} onSelect={() => setSource(source === "mpris" ? null : "mpris")}>{t("Depuis le lecteur de cet ordinateur")}</MenuItem>
            <MenuItem hint={source === "spotify" ? "✓" : undefined} onSelect={() => setSource(source === "spotify" ? null : "spotify")}>{t("Depuis mon compte Spotify")}</MenuItem>
            {source && <MenuItem onSelect={() => setSource(null)}>{t("Arrêter le partage")}</MenuItem>}
          </Menu>
          <TableBoardSection space={space} meFp={meFp} def={def} state={state} compact />
        </div>

        {state.focus && focus && (
          <div className="space-y-2 rounded-(--btn-radius) bg-ink/4 px-3 py-2.5">
            <div className="flex items-baseline gap-3">
              <span className={cn("display text-2xl tabular-nums", focus.phase === "work" ? "text-accent-strong" : "text-ok")}>{remaining(focus.endsAt, hostClock.now(now))}</span>
              <span className="text-xs text-muted">{focus.phase === "work" ? t("travail · cycle {c}", { c: focus.cycle }) : t("pause · cycle {c}", { c: focus.cycle })}</span>
              <span className="ml-auto text-2xs text-faint">{t("{w} / {r} min", { w: state.focus.workMin, r: state.focus.breakMin })}</span>
            </div>
            <Meter value={focus.total - Math.max(0, focus.endsAt - hostClock.now(now))} max={focus.total} tone={focus.phase === "work" ? "accent" : "ok"} label={t("Temps écoulé de la phase")} />
            <p className="text-2xs text-faint">{t("Lancé par {n} · le même minuteur pour toute la table", { n: state.focus.by === meFp ? t("toi") : (space.players[state.focus.by]?.nick ?? t("quelqu'un")) })}</p>
          </div>
        )}

        {/* The table's music: what is playing, and its Jam, joined in one click */}
        <TableMusic state={state} meFp={meFp} owner={owner} onJam={(jam) => tableMsg({ jam })} />
        {source === "spotify" && <SpotifyLink onGone={() => setSource(null)} />}

        {/* Chat of the session and small reactions */}
        <section className="space-y-1.5">
          <ul className="max-h-40 space-y-1 overflow-y-auto" aria-label={t("Discussion de la table")} aria-live="polite">
            {(state.chat ?? []).length === 0 && <li className="text-xs text-faint">{t("Personne n'a encore écrit. Les messages ne sont pas gardés après la session.")}</li>}
            {(state.chat ?? []).map((l, i) => (
              <li key={`${l.at}-${i}`} className="text-xs leading-relaxed">
                <span className={cn("font-medium", l.by === meFp ? "text-accent-strong" : "text-fg")}>{l.by === meFp ? t("toi") : l.nick}</span> <span className="selectable break-words text-muted">{l.text}</span>
              </li>
            ))}
            <div ref={chatEnd} />
          </ul>
          <div className="flex gap-1.5">
            <Input className="h-8 text-xs" placeholder={t("Écrire à la table…")} value={say} maxLength={300} onChange={(e) => { setSay(e.target.value); setSayError(null); }} onKeyDown={(e) => e.key === "Enter" && say.trim() && sendSay()} aria-label={t("Message à la table")} />
            <IconButton label={t("Envoyer")} disabled={!say.trim()} onClick={sendSay}><Send className="size-3.5" /></IconButton>
          </div>
          {sayError && <p className="text-2xs text-danger">{sayError}</p>}
          <div className="flex gap-1" aria-label={t("Réactions")}>
            {REACTIONS.map((r) => (
              <button key={r.id} type="button" className="flex size-7 items-center justify-center rounded-(--btn-radius) text-sm hover:bg-hover" onClick={() => send({ t: "space.react", space: space.id, react: r.id })} aria-label={t("Réagir : {r}", { r: r.emoji })}>{r.emoji}</button>
            ))}
          </div>
        </section>

        {/* Goals, short */}
        <section className="space-y-1.5">
          <h3 className="flex items-center gap-1.5 text-xs text-faint"><Target className="size-3.5" /> {t("Objectifs")}</h3>
          <ul className="space-y-1">
            {Object.entries(state.goals).map(([fp, g]) => (
              <li key={fp} className="flex items-center gap-2">
                <input type="checkbox" className="accent-(--color-accent)" checked={g.done} disabled={fp !== meFp} onChange={(e) => send({ t: "space.goal", space: space.id, table: def.id, text: g.text, done: e.target.checked })} />
                <span className={cn("min-w-0 flex-1 truncate text-xs", g.done ? "text-faint line-through" : "text-fg")}>{g.text}</span>
                <span className="text-2xs text-faint">{fp === meFp ? t("toi") : space.players[fp]?.nick}</span>
              </li>
            ))}
          </ul>
          <Input className="h-8 text-xs" placeholder={t("Mon objectif pour cette session (Entrée)")} value={goal} maxLength={140} onChange={(e) => setGoal(e.target.value)} onKeyDown={(e) => e.key === "Enter" && moderated(goal, () => send({ t: "space.goal", space: space.id, table: def.id, text: goal, done: false }))} />
        </section>

        {/* Secondary: sounds, pins, timer lengths */}
        <details className="border-t border-ink/6 pt-3">
          <summary className="cursor-pointer text-xs text-muted hover:text-fg">{t("Ambiance, ressources et réglages")}</summary>
          <div className="mt-3 space-y-4">
            <section className="space-y-1.5">
              <h3 className="text-xs text-faint">{t("Ambiance sonore")}</h3>
              <div className="flex flex-wrap gap-1">
                <button type="button" className={cn("rounded-md border px-2 py-0.5 text-2xs", !state.ambience ? "border-accent text-fg" : "border-ink/10 text-muted")} onClick={() => send({ t: "space.ambience", space: space.id, table: def.id, sound: null })}>{t("Silence")}</button>
                {SOUNDS.map((s) => (
                  <button key={s} type="button" className={cn("rounded-md border px-2 py-0.5 text-2xs", state.ambience?.sound === s ? "border-accent text-fg" : "border-ink/10 text-muted hover:text-fg")} onClick={() => send({ t: "space.ambience", space: space.id, table: def.id, sound: s })}>{SOUND_LABEL[s]}</button>
                ))}
              </div>
            </section>
            <section className="space-y-1.5">
              <h3 className="text-xs text-faint">{t("Durées du focus")}</h3>
              <div className="flex flex-wrap gap-1">
                {([[25, 5], [50, 10], [90, 15]] as const).map(([w, r]) => (
                  <button key={w} type="button" className={cn("rounded-md border px-2 py-0.5 text-2xs tabular-nums", work === w && rest === r ? "border-accent text-fg" : "border-ink/10 text-muted hover:text-fg")} onClick={() => { setWork(w); setRest(r); }}>
                    {w} / {r}
                  </button>
                ))}
              </div>
              <div className="flex items-center gap-2">
                <Input type="number" min={5} max={120} className="h-7 w-16 text-xs" value={work} onChange={(e) => setWork(Number(e.target.value) || 25)} aria-label={t("Minutes de travail")} />
                <span className="text-xs text-faint">/</span>
                <Input type="number" min={1} max={30} className="h-7 w-14 text-xs" value={rest} onChange={(e) => setRest(Number(e.target.value) || 5)} aria-label={t("Minutes de pause")} />
                <span className="text-xs text-faint">{t("min")}</span>
              </div>
              <label className="flex items-center gap-2 text-xs text-muted">
                <input type="checkbox" className="accent-(--color-accent)" checked={dndInFocus} onChange={(e) => setDndInFocus(e.target.checked)} />
                {t("Me mettre en « Ne pas déranger » pendant le travail")}
              </label>
            </section>
            <section className="space-y-1.5">
              <h3 className="flex items-center gap-1.5 text-xs text-faint"><Pin className="size-3.5" /> {t("Ressources de la table")}</h3>
              <ul className="space-y-1">
                {state.pins.map((p, i) => (
                  <li key={i} className="rounded-md bg-ink/4 px-2 py-1.5">
                    <div className="flex items-center gap-2">
                      <span className="min-w-0 flex-1 truncate text-fg">{p.title}</span>
                      <span className="text-2xs text-faint">{space.players[p.by]?.nick ?? ""}</span>
                      {(owner || p.by === meFp) && <IconButton label={t("Retirer")} onClick={() => send({ t: "space.unpin", space: space.id, table: def.id, index: i })}><Trash2 className="size-3" /></IconButton>}
                    </div>
                    {p.text && <p className="selectable mt-0.5 text-xs break-words whitespace-pre-wrap text-muted">{p.text}</p>}
                  </li>
                ))}
              </ul>
              <div className="flex gap-2">
                <Input placeholder={t("Une note, un lien, une astuce…")} className="h-8 text-xs" value={pinText} maxLength={2000} onChange={(e) => setPinText(e.target.value)} />
                <Button size="sm" disabled={!pinText.trim()} disabledReason={t("Écris d'abord la note")} onClick={() => moderated(pinText, () => { send({ t: "space.pin", space: space.id, table: def.id, title: pinText.trim().split("\n")[0].slice(0, 80), text: pinText.includes("\n") ? pinText : "" }); setPinText(""); })}>{t("Épingler")}</Button>
              </div>
            </section>
          </div>
        </details>
      </div>
    </Card>
  );
}

/** The table's whiteboard: one person seated opens it and hosts it; the others seated join it. */
function TableBoardSection({ space, meFp, def, state, compact }: { space: SpaceState; meFp: string; def: TableDef; state: TableState; compact?: boolean }) {
  const toast = useUi((s) => s.toast);
  const [busy, setBusy] = useState(false);
  const b = state.board;
  const seatedHere = (fp: string) => {
    const p = useSpace.getState().space?.players[fp];
    return !!p?.seat && seatById(p.seat)?.table.id === def.id;
  };
  const open = async () => {
    setBusy(true);
    try {
      const board = await api.boardCreate(t("Table « {n} » · {d}", { n: state.topic || t(def.name), d: new Date().toLocaleDateString() }), null);
      useBoardBus.setState({
        autoHost: {
          board: board.id,
          mayJoin: seatedHere,
          started: (session, name) => send({ t: "space.board", space: space.id, table: def.id, board: { session, name } }),
          stopped: () => send({ t: "space.board", space: space.id, table: def.id, board: null }),
        },
      });
      useUi.getState().openBoard(board.id);
    } catch (e) {
      toast({ kind: "error", title: t("Création impossible"), detail: asAppError(e).message });
    } finally {
      setBusy(false);
    }
  };
  if (compact) {
    // One button among the table's main actions: open, join or go back to the board.
    const go = b ? (b.host === meFp ? () => useUi.getState().openBoard(b.session.split("@")[0]) : () => joinBoard({ host: b.host, session: b.session.slice(0, 120), name: b.name.slice(0, 80), hostNick: b.hostNick.slice(0, 24), at: Date.now() })) : () => void open();
    const title = b ? (b.host === meFp ? t("Revenir à mon tableau « {n} »", { n: b.name }) : t("Rejoindre le tableau de {n}", { n: b.hostNick })) : t("Ouvrir un tableau pour la table : les personnes assises peuvent le rejoindre, il reste dans tes tableaux.");
    return (
      <Button size="sm" variant="secondary" className="w-full" busy={busy} icon={<PenTool className="size-3.5" />} title={title} onClick={go}>
        {b && b.host !== meFp ? t("Rejoindre") : t("Tableau")}
      </Button>
    );
  }
  return (
    <section className="space-y-1.5">
      <h3 className="flex items-center gap-1.5 text-xs text-faint">
        <PenTool className="size-3.5" /> {t("Tableau blanc de la table")}
      </h3>
      {b ? (
        b.host === meFp ? (
          <Button size="sm" variant="secondary" onClick={() => useUi.getState().openBoard(b.session.split("@")[0])}>
            {t("Revenir à mon tableau « {n} »", { n: b.name })}
          </Button>
        ) : (
          <Button size="sm" variant="secondary" onClick={() => joinBoard({ host: b.host, session: b.session.slice(0, 120), name: b.name.slice(0, 80), hostNick: b.hostNick.slice(0, 24), at: Date.now() })}>
            {t("Rejoindre le tableau de {n}", { n: b.hostNick })}
          </Button>
        )
      ) : (
        <>
          <Button size="sm" variant="secondary" busy={busy} onClick={() => void open()}>
            {t("Ouvrir un tableau pour la table")}
          </Button>
          <p className="text-2xs text-faint">{t("Les personnes assises à la table peuvent le rejoindre ; il reste dans tes tableaux.")}</p>
        </>
      )}
    </section>
  );
}
