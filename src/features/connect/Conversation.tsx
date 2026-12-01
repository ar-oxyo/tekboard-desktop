// TekConnect remote, one conversation: bubbles with their ticks, a share card for a file that
// was offered, and the composer (Enter sends, Shift+Enter makes a new line, 2000 characters).
// When the friend's key changed, a banner replaces the composer's freedom: no sending until
// the code is checked.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, Check, CheckCheck, CircleAlert, Clock, FileText, Hand, Lock, SendHorizontal, ShieldAlert, SmilePlus } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Menu, MenuItem } from "../../components/Menu";
import { Button, cn, ErrorNote, IconButton, Notice, Spinner } from "../../components/ui";
import { api, asAppError, type ChatMessage, type CloudFriend, type CloudLive } from "../../lib/api";
import { mergeMessage, MESSAGE_MAX, sendBlock, shareStatusText, tickOf } from "../../lib/cloud";
import { formatBytes } from "../../lib/format";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { friendLine, FriendAvatar } from "./Friends";
import { CLOUD_KEYS, setViewing } from "./social";

const REACTIONS = ["👍", "❤️", "😂", "🎉"];

function Ticks({ m }: { m: ChatMessage }) {
  const tick = tickOf(m);
  if (!tick) return null;
  const cls = "size-3.5 shrink-0";
  switch (tick) {
    case "clock":
      return <Clock className={cn(cls, "text-faint")} aria-label={t("En attente d'envoi")} />;
    case "sent":
      return <Check className={cn(cls, "text-faint")} aria-label={t("Envoyé")} />;
    case "delivered":
      return <CheckCheck className={cn(cls, "text-faint")} aria-label={t("Reçu")} />;
    case "read":
      return <CheckCheck className={cn(cls, "text-accent")} aria-label={t("Lu")} />;
    default:
      return <CircleAlert className={cn(cls, "text-danger")} aria-label={t("Non envoyé")} />;
  }
}

function time(ms: number): string {
  return new Date(ms).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
}

function ShareCard({ m, name }: { m: ChatMessage; name: string }) {
  const toast = useUi((s) => s.toast);
  const qc = useQueryClient();
  const share = m.share;
  const answer = useMutation({
    mutationFn: (accept: boolean) => api.cloudShareAnswer(share?.transferId ?? "", accept),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["cloud", "messages"] });
      void qc.invalidateQueries({ queryKey: ["tekshare"] });
    },
    onError: (e) => toast({ kind: "error", title: t("Fichier"), detail: asAppError(e).message }),
  });
  if (!share) return null;
  const offered = !m.mine && share.status === "offered";
  return (
    <div className={cn("w-72 max-w-full rounded-(--radius-card) border border-line bg-surface p-3", m.mine && "ml-auto")}>
      <div className="flex items-start gap-2.5">
        <FileText className="mt-0.5 size-4 shrink-0 text-faint" />
        <div className="min-w-0 flex-1">
          <p className="truncate text-sm text-fg" title={share.title}>
            {share.title}
          </p>
          <p className="text-xs text-faint">{formatBytes(share.size)}</p>
          <p className={cn("mt-1 text-xs", share.status === "declined" || share.status === "failed" ? "text-danger" : "text-muted")}>{offered ? t("{n} te propose ce fichier", { n: name }) : shareStatusText(share.status, m.mine)}</p>
        </div>
      </div>
      {offered && (
        <div className="mt-3 flex gap-2">
          <Button size="sm" busy={answer.isPending && answer.variables === true} onClick={() => answer.mutate(true)}>
            {t("Accepter")}
          </Button>
          <Button size="sm" variant="ghost" disabled={answer.isPending} onClick={() => answer.mutate(false)}>
            {t("Refuser")}
          </Button>
        </div>
      )}
    </div>
  );
}

function Bubble({ m, friend, onReact }: { m: ChatMessage; friend: CloudFriend; onReact: (msg: ChatMessage, e: string) => void }) {
  if (m.kind === "nudge") {
    return (
      <p className="flex items-center justify-center gap-1.5 py-1 text-xs text-faint">
        <Hand className="size-3.5" />
        {m.mine ? t("Tu as fait coucou à {n}", { n: friend.displayName }) : t("{n} t'a fait coucou", { n: friend.displayName })}
        <span className="tabular-nums">· {time(m.sentAt)}</span>
      </p>
    );
  }
  if (m.kind === "share") return <ShareCard m={m} name={friend.displayName} />;
  if (m.kind !== "text") return null;
  return (
    <div className={cn("group flex items-end gap-1.5", m.mine && "flex-row-reverse")}>
      <div className={cn("max-w-[75%] min-w-0", m.mine && "text-right")}>
        <div className={cn("selectable inline-block rounded-(--radius-card) px-3 py-2 text-left text-sm break-words whitespace-pre-wrap", m.mine ? "bg-accent-soft text-fg" : "bg-well text-fg", m.state === "failed" && "ring-1 ring-danger/40")}>{m.text}</div>
        {m.reactions && m.reactions.length > 0 && (
          <div className={cn("-mt-1 flex gap-0.5", m.mine && "justify-end")}>
            <span className="rounded-full border border-line bg-surface px-1.5 text-xs">{m.reactions.join(" ")}</span>
          </div>
        )}
        <p className={cn("mt-0.5 flex items-center gap-1 text-2xs text-faint", m.mine && "justify-end")}>
          <span className="tabular-nums">{time(m.sentAt)}</span>
          <Ticks m={m} />
          {m.state === "failed" && <span className="text-danger">{t("Non envoyé")}</span>}
        </p>
      </div>
      <span className="opacity-0 transition-opacity duration-150 group-focus-within:opacity-100 group-hover:opacity-100">
        <Menu label={t("Réagir")} align="start" trigger={<IconButton label={t("Réagir")}><SmilePlus className="size-3.5" /></IconButton>}>
          {REACTIONS.map((e) => (
            <MenuItem key={e} onSelect={() => onReact(m, e)}>
              {e}
            </MenuItem>
          ))}
        </Menu>
      </span>
    </div>
  );
}

export function Conversation({ friend, live, menu, onVerify, onBack }: { friend: CloudFriend; live?: CloudLive; menu: ReactNode; onVerify: () => void; onBack: () => void }) {
  const qc = useQueryClient();
  const id = friend.accountId;
  const [text, setText] = useState("");
  const bottom = useRef<HTMLDivElement>(null);
  const list = useQuery({ queryKey: CLOUD_KEYS.messages(id), queryFn: () => api.cloudMessages(id, null, 100), retry: false, staleTime: 15_000 });
  const send = useMutation({
    mutationFn: (body: string) => api.cloudSend(id, body),
    onSuccess: (m) => {
      qc.setQueryData<ChatMessage[]>(CLOUD_KEYS.messages(id), (old) => mergeMessage(old ?? [], m));
      setText("");
    },
  });
  const react = useMutation({
    mutationFn: (v: { m: ChatMessage; e: string }) => api.cloudReact(id, v.m.id, v.e),
    onSuccess: (_, v) => qc.setQueryData<ChatMessage[]>(CLOUD_KEYS.messages(id), (old) => (old ? mergeMessage(old, { ...v.m, reactions: [...(v.m.reactions ?? []), v.e] }) : old)),
  });

  // Reading it clears the badge; the conversation on screen does not also toast.
  useEffect(() => {
    setViewing(id);
    return () => setViewing(null);
  }, [id]);
  const count = list.data?.length ?? 0;
  useEffect(() => {
    if (friend.unread > 0 && list.data) {
      void api.cloudMarkRead(id).then(() => {
        void qc.invalidateQueries({ queryKey: CLOUD_KEYS.friends });
        void qc.invalidateQueries({ queryKey: CLOUD_KEYS.live });
      });
    }
  }, [id, friend.unread, count, list.data, qc]);
  useEffect(() => bottom.current?.scrollIntoView({ block: "end" }), [count, id]);

  const block = sendBlock(friend, text, live);
  const submit = () => {
    if (!block && !send.isPending) send.mutate(text.trim());
  };
  return (
    <section className="flex h-[min(42rem,calc(100vh-11rem))] min-h-80 flex-col overflow-hidden rounded-(--radius-card) border border-line bg-surface" aria-label={t("Conversation avec {n}", { n: friend.displayName })}>
      <header className="flex items-center gap-3 border-b border-line px-3 py-2.5">
        <span className="@4xl:hidden">
          <IconButton label={t("Retour à la liste")} onClick={onBack}>
            <ArrowLeft className="size-4" />
          </IconButton>
        </span>
        <FriendAvatar name={friend.displayName} avatar={friend.avatar} id={friend.accountId} status={friend.status} />
        <div className="min-w-0 flex-1">
          <p className="truncate text-sm font-medium text-fg">{friend.displayName}</p>
          <p className="truncate text-xs text-faint">{friendLine(friend)}</p>
        </div>
        {menu}
      </header>

      {friend.keyChanged && (
        <Notice tone="warn" icon={<ShieldAlert />} className="rounded-none" action={<Button size="sm" onClick={onVerify}>{t("Vérifier le code")}</Button>}>
          {t("La clé de {n} a changé : vérifier le code. Tu ne peux pas écrire avant.", { n: friend.displayName })}
        </Notice>
      )}

      <div className="min-h-0 flex-1 space-y-2 overflow-y-auto px-4 py-3">
        <p className="mx-auto flex max-w-md items-start justify-center gap-1.5 pb-2 text-center text-xs text-faint">
          <Lock className="mt-0.5 size-3 shrink-0" />
          {t("Chiffré de bout en bout entre vos ordinateurs. Le serveur voit qui écrit à qui et quand.")}
        </p>
        {list.isPending && (
          <div className="flex justify-center py-6">
            <Spinner />
          </div>
        )}
        {list.error && <ErrorNote>{asAppError(list.error).message}</ErrorNote>}
        {(list.data ?? []).map((m) => (
          <Bubble key={m.id} m={m} friend={friend} onReact={(msg, e) => react.mutate({ m: msg, e })} />
        ))}
        {list.data?.length === 0 && <p className="py-6 text-center text-sm text-muted">{t("Aucun message. Dis bonjour à {n}.", { n: friend.displayName })}</p>}
        <div ref={bottom} />
      </div>

      <div className="border-t border-line p-3">
        {live?.state === "offline" && <p className="pb-2 text-xs text-warn">{t("Hors ligne : tes messages partiront dès que la connexion revient.")}</p>}
        {send.error && (
          <div className="pb-2">
            <ErrorNote>{asAppError(send.error).message}</ErrorNote>
          </div>
        )}
        <div className="flex items-end gap-2">
          <textarea
            value={text}
            rows={Math.min(5, Math.max(1, text.split("\n").length))}
            maxLength={MESSAGE_MAX}
            disabled={friend.keyChanged}
            aria-label={t("Message pour {n}", { n: friend.displayName })}
            placeholder={friend.keyChanged ? t("Vérifie d'abord le code de {n}", { n: friend.displayName }) : t("Écrire à {n}…", { n: friend.displayName })}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                submit();
              }
            }}
            className="field min-h-9 flex-1 resize-none border border-ink/8 px-2.5 py-2 text-sm text-fg placeholder:text-faint hover:border-line-strong focus:border-accent focus:outline-none disabled:opacity-60"
          />
          <Button icon={<SendHorizontal className="size-3.5" />} busy={send.isPending} disabled={!!block} disabledReason={block ?? undefined} onClick={submit} aria-label={t("Envoyer")}>
            {t("Envoyer")}
          </Button>
        </div>
        <p className="mt-1.5 flex justify-between text-2xs text-faint">
          <span>{t("Entrée pour envoyer, Maj+Entrée pour une nouvelle ligne")}</span>
          {text.length > MESSAGE_MAX - 300 && <span className="tabular-nums">{text.length}/{MESSAGE_MAX}</span>}
        </p>
      </div>
    </section>
  );
}
