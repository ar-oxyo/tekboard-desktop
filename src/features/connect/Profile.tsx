// Edit your TekConnect profile: what you are doing, a short line for your friends (with an end
// time if you like), and your avatar (same editor as TekSpace).
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Modal } from "../../components/Modal";
import { Select } from "../../components/Select";
import { Button, ErrorNote, Field, Input } from "../../components/ui";
import { api, asAppError, type CloudActivity, type CloudProfile } from "../../lib/api";
import { ACTIVITIES, ACTIVITY_LABEL, hoursFromUntil, STATUS_DURATIONS, STATUS_TEXT_MAX, statusTextProblem, untilFromHours } from "../../lib/cloud";
import { t } from "../../lib/i18n";
import { useUi } from "../../lib/store";
import { AvatarPicker } from "../space/avatars";
import { FriendAvatar } from "./Friends";
import { CLOUD_KEYS } from "./social";

export function ProfileDialog({ profile, onClose }: { profile: CloudProfile; onClose: () => void }) {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const [activity, setActivity] = useState<CloudActivity>(profile.activity);
  const [text, setText] = useState(profile.statusText);
  const [hours, setHours] = useState(hoursFromUntil(profile.statusUntil));
  const [avatar, setAvatar] = useState(profile.avatar);
  const problem = statusTextProblem(text);
  const save = useMutation({
    mutationFn: () => api.cloudProfileSet({ avatar, activity, statusText: text.trim(), statusUntil: text.trim() ? untilFromHours(hours) : null }),
    onSuccess: (p) => {
      qc.setQueryData(CLOUD_KEYS.profile, p);
      toast({ kind: "ok", title: t("Profil mis à jour") });
      onClose();
    },
  });
  return (
    <Modal open onClose={onClose} title={t("Mon profil")} description={t("Tes amis voient ton avatar, ton activité et ce texte, en clair pour le serveur.")} width="w-[520px]">
      <div className="space-y-4">
        <div className="flex items-center gap-3">
          <FriendAvatar name={profile.displayName} avatar={avatar} id="me" size={44} />
          <div className="min-w-0 flex-1">
            <Select<CloudActivity> label={t("Activité")} size="sm" value={activity} onChange={setActivity} options={ACTIVITIES.map((a) => ({ value: a, label: ACTIVITY_LABEL[a], hint: a === "dnd" ? t("sans notification") : undefined }))} />
          </div>
        </div>
        <Field label={t("Texte de statut")} hint={text.length > 0 ? `${text.length}/${STATUS_TEXT_MAX}` : undefined}>
          <Input value={text} maxLength={STATUS_TEXT_MAX} onChange={(e) => setText(e.target.value)} placeholder={t("Ex. : Corewar jusqu'à minuit")} />
        </Field>
        {text.trim() && (
          <Select label={t("Efface-le")} size="sm" value={String(hours)} onChange={(v) => setHours(Number(v))} options={STATUS_DURATIONS.map((d) => ({ value: String(d.hours), label: d.label }))} />
        )}
        <details>
          <summary className="cursor-pointer text-xs text-muted hover:text-fg">{t("Changer d'avatar")}</summary>
          <div className="mt-2">
            <AvatarPicker value={avatar} seed="me" onPick={setAvatar} />
          </div>
        </details>
        {(problem || save.error) && <ErrorNote>{problem ?? asAppError(save.error).message}</ErrorNote>}
      </div>
      <div className="mt-4 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>
          {t("Annuler")}
        </Button>
        <Button variant="primary" busy={save.isPending} disabled={!!problem} disabledReason={problem ?? undefined} onClick={() => save.mutate()}>
          {t("Enregistrer")}
        </Button>
      </div>
    </Modal>
  );
}
