// The TekShare sheet. Left, what leaves: picked among TekBoard's own items (notes, boards,
// templates, prompts, libraries, drafts, HUB files) or written as a note, then previewed
// (files, size, types, extract, secrets that block it, the school-rules reminder). Right, to
// whom: paired people online, with the ones nearby and away shown but not choosable.
// The system file chooser opens only for "a file or folder of my computer", the one case
// where the path is arbitrary and only the person can pick it.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, ArrowLeft, Check, FileText, FileUp, FolderUp, LayoutDashboard, Library, NotebookPen, Paperclip, PenLine, Search, Send, Settings2, ShieldAlert, Sparkles, SquareCode, Wand2 } from "lucide-react";
import { api, asAppError, type CloudFriend, type ConnectState, type PeerView, type ShareCheck, type ShareResource } from "../../lib/api";
import { useUi } from "../../lib/store";
import { formatBytes } from "../../lib/format";
import { audience, boardChoice, captureChoice, draftChoice, filterChoices, hubFileChoices, KIND_LABEL, libraryChoice, noteResource, offerOutcome, promptChoice, SOURCES, templateChoice, typesOf, type ShareChoice, type ShareSource } from "../../lib/share";
import { Modal } from "../../components/Modal";
import { CodeView } from "../../components/DiffView";
import { Hint } from "../../components/lite";
import { Button, cn, ErrorNote, Input, Notice, Spinner } from "../../components/ui";
import { useFeature } from "../../lib/channel";
import { useConnect } from "./ConnectPage";
import { FriendAvatar, friendLine } from "./Friends";
import { CLOUD_KEYS } from "./social";
import { Avatar } from "./Avatar";
import { StatusLabel } from "./StatusLabel";
import { plural, t } from "../../lib/i18n";

/** What the server accepts for a friend at a distance (same as `seal::SHARE_MAX`). */
const REMOTE_MAX = 25 * 1024 * 1024;
/** A friend's key in the recipient set (the nearby ones are keyed by their fingerprint). */
const friendKey = (id: string) => `cloud:${id}`;

export function ShareDialog({ resource: initial, start }: { resource: ShareResource | null; start?: "pick" | "note" | null }) {
  const close = () => useUi.getState().openShare(null);
  const toast = useUi((s) => s.toast);
  const connect = useConnect();
  const preset = useUi((s) => s.shareTo);
  const [resource, setResource] = useState<ShareResource | null>(initial);
  const [writing, setWriting] = useState(start === "note");
  const [to, setTo] = useState<Set<string>>(() => new Set(preset));
  const [school, setSchool] = useState(false);
  const [busy, setBusy] = useState(false);
  const check = useQuery({ queryKey: ["share-check", resource], queryFn: () => api.shareCheck(resource!), enabled: resource !== null, retry: false, staleTime: 0 });
  const c = resource ? check.data : undefined;
  const people = audience(connect.data?.peers ?? []);
  // Friends of the TekConnect account are reached through the server, whatever the local network does.
  const cloudFeature = useFeature("cloud");
  const account = useQuery({ queryKey: ["cloud", "status"], queryFn: api.cloudStatus, retry: false, staleTime: 10_000, enabled: cloudFeature });
  const signedIn = cloudFeature && account.data?.signedIn === true;
  const friendsQuery = useQuery({ queryKey: CLOUD_KEYS.friends, queryFn: api.cloudFriends, enabled: signedIn, staleTime: 30_000 });
  const friends = signedIn ? (friendsQuery.data ?? []) : [];
  const chosenFriends = friends.filter((f) => !f.keyChanged && to.has(friendKey(f.accountId)));
  const chosenNearby = people.online.filter((p) => to.has(p.fp));
  const total = chosenNearby.length + chosenFriends.length;
  const reason = !connect.data?.running && !signedIn
    ? t("TekBoard Connect est désactivé")
    : !resource
      ? t("Choisis d'abord quoi partager")
      : check.isLoading
        ? t("Lecture du contenu…")
        : check.error
          ? t("Ce contenu ne peut pas partir : voir l'aperçu")
          : c && c.blocked.length > 0
            ? t("Envoi bloqué : voir l'aperçu")
            : total === 0
              ? t("Choisis à qui l'envoyer")
              : chosenFriends.length > 0 && c && c.bytes > REMOTE_MAX
                ? t("Trop gros pour un ami à distance (25 Mio au plus)")
              : c?.school && !school
                ? t("Confirme le respect des règles de l'école")
                : null;
  const send = async () => {
    if (!resource || total === 0) return;
    setBusy(true);
    const sent: string[] = [];
    const failed: Array<[string, string]> = [];
    for (const p of chosenNearby) {
      try {
        await api.shareOffer(p.fp, resource, school);
        sent.push(p.profile.nick);
      } catch (e) {
        failed.push([p.profile.nick, asAppError(e).message]);
      }
    }
    for (const f of chosenFriends) {
      try {
        await api.cloudShareSend(f.accountId, resource, school);
        sent.push(f.displayName);
      } catch (e) {
        failed.push([f.displayName, asAppError(e).message]);
      }
    }
    setBusy(false);
    toast(offerOutcome(sent, failed));
    if (sent.length > 0) close();
  };
  const fromComputer = async (directory: boolean) => {
    const p = await openDialog({ directory, multiple: false, title: directory ? t("Dossier à partager") : t("Fichier à partager") });
    if (typeof p === "string") setResource(directory ? { kind: "folder", path: p } : { kind: "file", path: p });
  };
  const toggle = (fp: string) =>
    setTo((cur) => {
      const n = new Set(cur);
      if (n.has(fp)) n.delete(fp);
      else n.add(fp);
      return n;
    });
  return (
    <Modal
      open
      onClose={close}
      title={resource ? t("Partager avec TekShare") : writing ? t("Écrire une note à partager") : t("Que veux-tu partager ?")}
      description={t("Rien ne part avant que la personne accepte.")}
      width="w-[880px]"
      footer={
        <>
          {total > 0 && <span className="mr-auto text-xs text-muted">{t("Pour {list}", { list: [...chosenNearby.map((p) => p.profile.nick), ...chosenFriends.map((f) => f.displayName)].join(", ") })}</span>}
          <Button variant="ghost" onClick={close}>
            {t("Annuler")}
          </Button>
          <Button variant="primary" icon={<Send className="size-3.5" />} busy={busy} disabled={!!reason} disabledReason={reason} onClick={() => void send()}>
            {total > 1 ? t("Proposer à {n} personnes", { n: total }) : t("Proposer")}
          </Button>
        </>
      }
    >
      <div className="@container">
        <div className="grid grid-cols-1 gap-x-6 gap-y-5 @2xl:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
          <div className="min-w-0">
            {resource ? (
              <Preview check={check.data} loading={check.isLoading} error={check.error} school={school} setSchool={setSchool} onChange={() => { setResource(null); setSchool(false); }} />
            ) : writing ? (
              <NoteEditor onBack={() => setWriting(false)} onDone={setResource} />
            ) : (
              <Picker onPick={setResource} onNote={() => setWriting(true)} onConfig={() => setResource({ kind: "config" })} onComputer={(d) => void fromComputer(d)} />
            )}
          </div>
          <Recipients state={connect.data} people={people} friends={friends} to={to} toggle={toggle} />
        </div>
      </div>
    </Modal>
  );
}

const SOURCE_ICON: Record<ShareSource, typeof FileText> = { notes: NotebookPen, boards: LayoutDashboard, templates: Wand2, prompts: Sparkles, libraries: Library, drafts: SquareCode, hub: Paperclip };

/** Everything a source can send, read when its tab is opened. */
function useChoices(source: ShareSource) {
  return useQuery({
    queryKey: ["share-choices", source],
    staleTime: 30_000,
    queryFn: async (): Promise<ShareChoice[]> => {
      switch (source) {
        case "notes":
          return (await api.brainList({ view: "all", limit: 200 })).filter((c) => c.archivedAt === null).map(captureChoice);
        case "boards":
          return (await api.boardList(null, null)).map(boardChoice);
        case "templates":
          return (await api.templatesList()).map(templateChoice);
        case "prompts":
          return (await api.promptsList()).map(promptChoice);
        case "libraries":
          return (await api.libraryList()).map(libraryChoice);
        case "drafts":
          return (await api.playgroundList()).map(draftChoice);
        case "hub": {
          const list = await api.hubList();
          const full = await Promise.all(list.map((x) => api.hubGet(x.project.id)));
          return full.flatMap((x) => hubFileChoices(x.project, x.items));
        }
      }
    },
  });
}

function Picker({ onPick, onNote, onConfig, onComputer }: { onPick: (r: ShareResource) => void; onNote: () => void; onConfig: () => void; onComputer: (directory: boolean) => void }) {
  const [source, setSource] = useState<ShareSource>("notes");
  const [q, setQ] = useState("");
  const choices = useChoices(source);
  const list = filterChoices(choices.data ?? [], q);
  const Icon = SOURCE_ICON[source];
  return (
    <section aria-label={t("Quoi")} className="flex flex-col gap-3">
      <div className="flex flex-wrap gap-2">
        <Button size="sm" icon={<PenLine className="size-3.5" />} onClick={onNote}>
          {t("Écrire une note")}
        </Button>
        <Button size="sm" variant="ghost" icon={<Settings2 className="size-3.5" />} onClick={onConfig}>
          {t("Mes réglages d'apparence")}
        </Button>
      </div>
      <div className="grid grid-cols-[10rem_minmax(0,1fr)] overflow-hidden rounded-(--btn-radius) border border-line">
        <div role="tablist" aria-orientation="vertical" aria-label={t("Éléments TekBoard")} className="flex flex-col gap-0.5 border-r border-line bg-well p-1.5">
          {SOURCES.map((s) => {
            const SIcon = SOURCE_ICON[s.id];
            return (
              <button key={s.id} role="tab" type="button" aria-selected={source === s.id} onClick={() => { setSource(s.id); setQ(""); }} className={cn("flex h-8 items-center gap-2 rounded-(--btn-radius) px-2 text-left text-xs transition-colors", source === s.id ? "bg-accent-soft/50 text-fg" : "text-muted hover:bg-hover hover:text-fg")}>
                <SIcon className="size-3.5 shrink-0" aria-hidden />
                <span className="min-w-0 truncate">{s.label}</span>
              </button>
            );
          })}
        </div>
        <div role="tabpanel" className="flex min-w-0 flex-col">
          <label className="flex items-center gap-2 border-b border-ink/6 px-3">
            <Search className="size-3.5 shrink-0 text-faint" aria-hidden />
            <input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("Chercher…")} aria-label={t("Chercher dans la liste")} spellCheck={false} className="h-8 min-w-0 flex-1 bg-transparent text-sm text-fg placeholder:text-faint focus:outline-none" />
          </label>
          <div className="h-64 overflow-y-auto py-1">
            {choices.isLoading ? (
              <p className="flex items-center gap-2 px-3 py-3 text-sm text-muted">
                <Spinner /> {t("Lecture…")}
              </p>
            ) : choices.error ? (
              <p className="px-3 py-3 text-sm text-danger">{asAppError(choices.error).message}</p>
            ) : list.length === 0 ? (
              <p className="px-3 py-3 text-sm text-muted">{q.trim() ? t("Rien ne correspond.") : t("Rien ici pour l'instant.")}</p>
            ) : (
              <ul>
                {list.map((c) => (
                  <li key={c.key}>
                    <button type="button" onClick={() => onPick(c.resource)} className="row-hover flex w-full items-center gap-2.5 px-3 py-1.5 text-left">
                      <Icon className="size-4 shrink-0 text-faint" aria-hidden />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-sm text-fg">{c.title}</span>
                        {c.meta && <span className="block truncate text-xs text-faint">{c.meta}</span>}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      </div>
      <div>
        <p className="mb-1.5 text-xs text-faint">{t("De ton ordinateur")}</p>
        <div className="flex flex-wrap gap-2">
          <Button size="sm" variant="ghost" icon={<FileUp className="size-3.5" />} onClick={() => onComputer(false)}>
            {t("Un fichier…")}
          </Button>
          <Button size="sm" variant="ghost" icon={<FolderUp className="size-3.5" />} onClick={() => onComputer(true)}>
            {t("Un dossier…")}
          </Button>
        </div>
        <Hint className="mt-1.5">{t("Ouvre le sélecteur de fichiers du système. Seuls les fichiers de ton dossier personnel peuvent partir.")}</Hint>
      </div>
    </section>
  );
}

function NoteEditor({ onBack, onDone }: { onBack: () => void; onDone: (r: ShareResource) => void }) {
  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  const note = noteResource(text, title);
  return (
    <section aria-label={t("Note")} className="flex flex-col gap-3">
      <Input placeholder={t("Titre (facultatif : sinon la première ligne)")} value={title} onChange={(e) => setTitle(e.target.value)} aria-label={t("Titre de la note")} />
      <textarea
        autoFocus
        rows={9}
        spellCheck
        value={text}
        onChange={(e) => setText(e.target.value)}
        placeholder={t("Ce que tu veux envoyer : une explication, des étapes, un lien…")}
        aria-label={t("Texte de la note")}
        className="selectable w-full resize-y rounded-(--btn-radius) border border-ink/8 bg-well px-3 py-2.5 text-sm leading-relaxed text-fg placeholder:text-faint focus:border-accent/50 focus:outline-none"
      />
      <div className="flex items-center gap-2">
        <Button size="sm" variant="ghost" icon={<ArrowLeft className="size-3.5" />} onClick={onBack}>
          {t("Autre chose")}
        </Button>
        <Button size="sm" className="ml-auto" disabled={!note} disabledReason={t("Écris d'abord la note")} onClick={() => note && onDone(note)}>
          {t("Voir l'aperçu")}
        </Button>
      </div>
    </section>
  );
}

function Preview({ check: c, loading, error, school, setSchool, onChange }: { check: ShareCheck | undefined; loading: boolean; error: unknown; school: boolean; setSchool: (v: boolean) => void; onChange: () => void }) {
  return (
    <section aria-label={t("Aperçu")} className="flex flex-col gap-3">
      {loading && (
        <p className="flex items-center gap-2 text-sm text-muted">
          <Spinner /> {t("Lecture du contenu…")}
        </p>
      )}
      {!!error && <ErrorNote>{asAppError(error).message}</ErrorNote>}
      {c && (
        <>
          <div className="flex items-start gap-3">
            <span className="flex size-10 shrink-0 items-center justify-center rounded-(--btn-radius) bg-well text-muted">
              <FileText className="size-5" aria-hidden />
            </span>
            <div className="min-w-0 flex-1">
              <p className="truncate text-sm font-medium text-fg">{c.title}</p>
              <p className="text-xs text-muted">
                {KIND_LABEL[c.kind] ?? c.kind} · {plural(c.files.length, "{n} fichier", "{n} fichiers")} · {formatBytes(c.bytes)}
                {c.files.length > 0 && ` · ${typesOf(c.files).join(", ")}`}
              </p>
            </div>
            <Button size="sm" variant="ghost" onClick={onChange}>
              {t("Changer")}
            </Button>
          </div>
          {c.files.length > 1 && (
            <p className="truncate font-mono text-2xs text-faint" title={c.files.join("\n")}>
              {c.files.slice(0, 6).join(", ")}
              {c.files.length > 6 ? "…" : ""}
            </p>
          )}
          {c.preview && <CodeView text={c.preview} className="max-h-56 rounded-md" />}
          {c.blocked.map((b, i) => (
            <Notice key={i} tone="danger" icon={<ShieldAlert />}>
              {b}
            </Notice>
          ))}
          {c.school && (
            <label className="flex gap-2 rounded-(--btn-radius) border border-warn/30 bg-warn/10 px-3 py-2 text-sm text-warn">
              <input type="checkbox" className="mt-0.5 accent-(--color-accent)" checked={school} onChange={(e) => setSchool(e.target.checked)} />
              <span>
                <AlertTriangle className="mr-1 inline size-3.5" />
                {t("Ce contenu vient du projet de l'école « {p} ». Partager du code d'un projet noté peut être considéré comme de la triche. Je confirme que ce partage respecte les règles pédagogiques (aide, explication, code autorisé).", { p: c.school })}
              </span>
            </label>
          )}
          <Hint>{t("Les secrets détectés bloquent l'envoi. De l'autre côté, rien n'est exécuté.")}</Hint>
        </>
      )}
    </section>
  );
}

function Recipients({ state, people, friends, to, toggle }: { state: ConnectState | undefined; people: ReturnType<typeof audience>; friends: CloudFriend[]; to: Set<string>; toggle: (fp: string) => void }) {
  const close = () => useUi.getState().openShare(null);
  const setPage = useUi((s) => s.setPage);
  const count = people.online.filter((p) => to.has(p.fp)).length + friends.filter((f) => !f.keyChanged && to.has(friendKey(f.accountId))).length;
  const lan = !!state?.running;
  return (
    <section aria-labelledby="share-to" className="flex min-w-0 flex-col gap-2">
      <h3 id="share-to" className="flex items-baseline gap-2 text-sm font-medium text-fg">
        {t("À qui")}
        {count > 0 && <span className="text-xs font-normal text-muted">{plural(count, "{n} choisie", "{n} choisies")}</span>}
      </h3>
      {!lan && friends.length === 0 ? (
        <p className="text-sm text-muted">
          {t("TekBoard Connect est désactivé.")}{" "}
          <button type="button" className="text-accent hover:underline" onClick={() => { close(); setPage("connect"); }}>
            {t("L'activer")}
          </button>
        </p>
      ) : (
        <div className="flex max-h-[22rem] flex-col gap-3 overflow-y-auto">
          {friends.length > 0 && (
            <Group label={t("Amis TekConnect")}>
              {friends.map((f) =>
                f.keyChanged ? <FriendRow key={f.accountId} f={f} why={t("Sa clé a changé : vérifie son code dans Connect")} /> : <FriendRow key={f.accountId} f={f} selected={to.has(friendKey(f.accountId))} onClick={() => toggle(friendKey(f.accountId))} />,
              )}
            </Group>
          )}
          {!lan && <p className="px-1 text-xs text-muted">{t("Active TekBoard Connect pour proposer aussi aux personnes du réseau local.")}</p>}
          {lan && (<Group label={friends.length > 0 ? t("À proximité, appairés en ligne") : t("En ligne")}>
            {people.online.length === 0 ? (
              <p className="px-1 text-sm text-muted">{t("Personne de connecté pour l'instant. Seules les personnes appairées et en ligne peuvent recevoir.")}</p>
            ) : (
              people.online.map((p) => <Person key={p.fp} p={p} selected={to.has(p.fp)} onClick={() => toggle(p.fp)} />)
            )}
          </Group>)}
          {lan && people.nearby.length > 0 && (
            <Group label={t("À proximité, pas appairés")}>
              {people.nearby.map((p) => (
                <Person key={p.fp} p={p} why={t("Appaire-toi d'abord depuis Connect")} />
              ))}
            </Group>
          )}
          {lan && people.offline.length > 0 && (
            <Group label={t("Hors ligne")}>
              {people.offline.map((p) => (
                <Person key={p.fp} p={p} why={t("Hors ligne : l'offre ne peut pas lui parvenir")} />
              ))}
            </Group>
          )}
        </div>
      )}
    </section>
  );
}

/** A friend reached through the server: choosable (even away: the offer waits for them) or shown with why not. */
function FriendRow({ f, selected, onClick, why }: { f: CloudFriend; selected?: boolean; onClick?: () => void; why?: string }) {
  const body = (
    <>
      <FriendAvatar name={f.displayName} avatar={f.avatar} id={f.accountId} status={f.status} size={28} />
      <span className="min-w-0 flex-1">
        <span className={cn("block truncate text-sm", onClick ? "text-fg" : "text-muted")}>{f.displayName}</span>
        <span className="block text-2xs text-faint">{why ?? friendLine(f)}</span>
      </span>
      {selected && <Check className="size-4 shrink-0 text-accent" aria-hidden />}
    </>
  );
  return (
    <li>
      {onClick ? (
        <button type="button" aria-pressed={selected} onClick={onClick} className={cn("flex w-full items-center gap-2.5 rounded-(--btn-radius) border px-2.5 py-1.5 text-left transition-colors", selected ? "border-accent/60 bg-accent-soft/40" : "border-transparent hover:bg-hover")}>
          {body}
        </button>
      ) : (
        <div className="flex items-center gap-2.5 px-2.5 py-1.5" title={why}>
          {body}
        </div>
      )}
    </li>
  );
}
function Group({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div role="group" aria-label={label}>
      <p className="mb-1 px-1 text-xs text-faint">{label}</p>
      <ul className="flex flex-col gap-1">{children}</ul>
    </div>
  );
}

/** A person: choosable when `onClick` is given, otherwise shown with why not. */
function Person({ p, selected, onClick, why }: { p: PeerView; selected?: boolean; onClick?: () => void; why?: string }) {
  const body = (
    <>
      <Avatar profile={p.profile} fp={p.fp} size={28} online={!!onClick} />
      <span className="min-w-0 flex-1">
        <span className={cn("block truncate text-sm", onClick ? "text-fg" : "text-muted")}>{p.profile.nick}</span>
        <span className="block text-2xs text-faint">{onClick ? <StatusLabel status={p.profile.status} /> : why}</span>
      </span>
      {selected && <Check className="size-4 shrink-0 text-accent" aria-hidden />}
    </>
  );
  return (
    <li>
      {onClick ? (
        <button type="button" aria-pressed={selected} onClick={onClick} className={cn("flex w-full items-center gap-2.5 rounded-(--btn-radius) border px-2.5 py-1.5 text-left transition-colors", selected ? "border-accent/60 bg-accent-soft/40" : "border-transparent hover:bg-hover")}>
          {body}
        </button>
      ) : (
        <div className="flex items-center gap-2.5 px-2.5 py-1.5" title={why}>
          {body}
        </div>
      )}
    </li>
  );
}
