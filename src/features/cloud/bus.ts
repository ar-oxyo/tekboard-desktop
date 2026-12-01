// What opens the cloud dialogs from elsewhere: a `tekboard://invite/…` link (backend event
// `cloud-invite`), a pasted invitation, or the dev mock (`?open=invite`, `?open=pair`).
import { create } from "zustand";

interface CloudBus {
  /** The invitation link being looked at. */
  invite: string | null;
  /** A pairing dialog to open. */
  pair: "mobile" | "desktop" | null;
  openInvite: (link: string) => void;
  closeInvite: () => void;
  openPair: (kind: "mobile" | "desktop") => void;
  closePair: () => void;
}

export const useCloudBus = create<CloudBus>((set) => ({
  invite: null,
  pair: null,
  openInvite: (link) => set({ invite: link }),
  closeInvite: () => set({ invite: null }),
  openPair: (kind) => set({ pair: kind }),
  closePair: () => set({ pair: null }),
}));
