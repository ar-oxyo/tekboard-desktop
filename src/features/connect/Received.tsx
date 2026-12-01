// The "Reçu" card: what arrived, from whom, what it contains (checked, nothing run), and
// where to put it. The destinations are the ones the backend allows for this kind
// (`inbox::destinations`); one is chosen in the list, then one button puts it there.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Inbox, ShieldCheck } from "lucide-react";
import { api, asAppError, type ImportTarget, type Imported } from "../../lib/api";
import { useUi } from "../../lib/store";
import { formatBytes, timeAgo } from "../../lib/format";
import { DEST_HINT, DEST_LABEL, KIND_LABEL, typesOf } from "../../lib/share";
import { useArena } from "../arena/store";
import { usePlayground } from "../playground/store";
import { Modal } from "../../components/Modal";
import { CodeView, DiffView } from "../../components/DiffView";
import { ProjectPicker } from "../../components/ProjectPicker";
import { Button, cn, ErrorNote, Input, Spinner } from "../../components/ui";
import { useConnect } from "./ConnectPage";
import { Avatar } from "./Avatar";
import { plural, t } from "../../lib/i18n";

const needsRepo = (d: string) => d === "project" || d === "patch";
const needsName = (d: string) => d === "library" || d === "template" || d === "prompt";

export function ReceivedDialog({ id }: { id: string }) {
  const qc = useQueryClient();
  const ui = useUi();
  const toast = useUi((s) => s.toast);
  const onClose = () => ui.openReceived(null);
  const opened = useQuery({ queryKey: ["tekshare-open", id], queryFn: () => api.shareOpen(id), retry: false });
  const connect = useConnect();
  const [dest, setDest] = useState<string | null>(null);
  const [repo, setRepo] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [checked, setChecked] = useState<string | null>(null);
  const o = opened.data;
  const chosen = dest ?? o?.destinations[0] ?? null;
  const sender = connect.data?.peers.find((p) => p.fp === o?.transfer.peer);
  const imported = o?.transfer.status === "imported";

  const follow = (r: Imported) => {
    const to = r.open;
    if (!to?.page) return;
    if (to.page === "playground" && to.id) {
      usePlayground.getState().setActive(to.id);
      void qc.invalidateQueries({ queryKey: ["playground"] });
      ui.setPage("playground");
    } else if (to.page === "arena" && to.runId) {
      useArena.getState().set({ viewRun: to.runId });
      ui.setPage("arena");
    } else if (to.page === "boards" && to.board) ui.openBoard(to.board);
    else if (to.page === "sheet" && to.path) ui.openSheet(to.path);
    else if (to.page === "inbox") ui.openInbox({ focus: to.id ?? null });
    else if (to.page === "git" && to.path) ui.openGit(to.path);
    else if (["library", "templates", "prompts", "settings"].includes(to.page)) ui.setPage(to.page as "library");
  };
  const artix = () => {
    const text = o?.files[0]?.[2] ?? "";
    ui.openAssistant({ text: t("{who} m'a envoyé ceci ({k}). Analyse-le et explique-moi ce qu'il faut en retenir :\n```\n{t}\n```", { who: o?.transfer.peerNick ?? "", k: KIND_LABEL[o?.manifest.kind ?? ""] ?? "", t: text.slice(0, 12000) }) });
    onClose();
  };
  const targetOf = (d: string): ImportTarget => {
    if (d === "playground") return { to: "playground" };
    if (d === "library") return { to: "library", name };
    if (d === "template") return { to: "template", name };
    if (d === "prompt") return { to: "prompt", preset: name };
    if (d === "project") return { to: "project", repo: repo!, subdir: o?.manifest.kind === "tests" ? "tests" : "." };
    if (d === "patch") return { to: "patch", repo: repo!, apply: checked !== null };
    if (d === "arena") return { to: "arena" };
    if (d === "config") return { to: "config" };
    if (d === "board") return { to: "board" };
    if (d === "inbox") return { to: "inbox" };
    return { to: "downloads" };
  };
  const go = async () => {
    if (!chosen) return;
    if (chosen === "artix") return artix();
    setBusy(true);
    try {
      const target = targetOf(chosen);
      const r = await api.shareImport(id, target);
      if (target.to === "patch" && !target.apply) {
        setChecked(r.detail);
        return;
      }
      toast({ kind: "ok", title: t("Rangé"), detail: r.detail });
      void qc.invalidateQueries({ queryKey: ["tekshare"] });
      follow(r);
      onClose();
    } catch (e) {
      toast({ kind: "error", title: t("Impossible de ranger"), detail: asAppError(e).message });
    } finally {
      setBusy(false);
    }
  };
  const reason = !chosen ? t("Choisis où le ranger") : needsRepo(chosen) && !repo ? t("Choisis le projet") : null;
  const action = !chosen ? t("Ranger") : chosen === "patch" ? (checked ? t("Appliquer le patch") : t("Tester le patch")) : (DEST_LABEL[chosen] ?? chosen);

  return (
    <Modal
      open
      onClose={onClose}
      title={o ? (imported ? t("Reçu, déjà rangé") : t("Reçu")) : t("Ressource reçue")}
      description={o ? `${KIND_LABEL[o.manifest.kind] ?? o.manifest.kind} · ${o.manifest.title}` : undefined}
      width="w-[820px]"
      footer={
        o && (
          <>
            <Button variant="ghost" onClick={onClose}>
              {t("Plus tard")}
            </Button>
            <Button variant="primary" icon={<Inbox className="size-3.5" />} busy={busy} disabled={!!reason} disabledReason={reason} onClick={() => void go()}>
              {action}
            </Button>
          </>
        )
      }
    >
      {opened.isLoading && <Spinner />}
      {opened.error && <ErrorNote>{asAppError(opened.error).message}</ErrorNote>}
      {o && (
        <div className="@container">
          <div className="grid grid-cols-1 gap-x-6 gap-y-5 @2xl:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
            <section aria-label={t("Contenu")} className="flex min-w-0 flex-col gap-3">
              <div className="flex items-center gap-3">
                {sender ? <Avatar profile={sender.profile} fp={sender.fp} size={36} online={sender.online} /> : <span className="size-9 shrink-0 rounded-full bg-ink/8" aria-hidden />}
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm text-fg">{t("De {n}", { n: o.transfer.peerNick })}</p>
                  <p className="text-xs text-muted">
                    {timeAgo(o.transfer.createdAt)} · {plural(o.files.length, "{n} fichier", "{n} fichiers")} · {formatBytes(o.transfer.size)}
                    {o.files.length > 0 && ` · ${typesOf(o.files.map(([p]) => p)).join(", ")}`}
                  </p>
                </div>
              </div>
              <p className="flex items-center gap-1.5 text-xs text-ok">
                <ShieldCheck className="size-3.5" aria-hidden />
                {t("Empreinte SHA-256 vérifiée. Rien n'est exécuté, rien n'est rangé sans ton choix.")}
              </p>
              <div className="max-h-72 space-y-2 overflow-y-auto">
                {o.files.slice(0, 8).map(([path, size, text]) => (
                  <div key={path}>
                    <p className="mb-1 font-mono text-2xs text-faint">
                      {path} · {formatBytes(size)}
                    </p>
                    {text !== null && (o.manifest.kind === "patch" ? <DiffView text={text} className="max-h-48 rounded-md" /> : <CodeView text={text} className="max-h-48 rounded-md" />)}
                  </div>
                ))}
                {o.files.length > 8 && <p className="text-xs text-faint">{t("… et {n} autre(s) fichier(s)", { n: o.files.length - 8 })}</p>}
              </div>
            </section>
            <section aria-labelledby="received-where" className="flex min-w-0 flex-col gap-2">
              <h3 id="received-where" className="text-sm font-medium text-fg">
                {t("Où le ranger")}
              </h3>
              <ul role="radiogroup" aria-labelledby="received-where" className="flex flex-col gap-1">
                {o.destinations.map((d) => (
                  <li key={d}>
                    <button
                      type="button"
                      role="radio"
                      aria-checked={chosen === d}
                      onClick={() => { setDest(d); setChecked(null); }}
                      className={cn("flex w-full items-start gap-2.5 rounded-(--btn-radius) border px-3 py-2 text-left transition-colors", chosen === d ? "border-accent/60 bg-accent-soft/40" : "border-transparent hover:bg-hover")}
                    >
                      <span className={cn("mt-1 size-3 shrink-0 rounded-full border", chosen === d ? "border-accent bg-accent" : "border-line-strong")} aria-hidden />
                      <span className="min-w-0">
                        <span className="block text-sm text-fg">{DEST_LABEL[d] ?? d}</span>
                        {DEST_HINT[d] && <span className="block text-xs text-faint">{DEST_HINT[d]}</span>}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
              {chosen && needsRepo(chosen) && <ProjectPicker value={repo} onChange={(r) => { setRepo(r); setChecked(null); }} label={t("Projet de destination")} />}
              {chosen && needsName(chosen) && <Input placeholder={t("Nom (facultatif)")} value={name} onChange={(e) => setName(e.target.value)} aria-label={t("Nom")} />}
              {checked && <p className="text-sm text-ok">{checked}</p>}
            </section>
          </div>
        </div>
      )}
    </Modal>
  );
}
