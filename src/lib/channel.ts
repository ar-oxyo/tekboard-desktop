/** Which copy of TekBoard is running: the release, or TekBoard Dev (same source, built with the
 *  `channel-dev` feature, its own identifier, folders, LAN service and deep-link scheme). The
 *  experiments (`cloud`, `my-write`) are compiled only into Dev; the interface reads this once
 *  instead of guessing from missing commands. See src-tauri/src/channel.rs. */
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";

export type Feature = "cloud" | "my-write";

export interface AppChannel {
  channel: "release" | "dev";
  features: Feature[];
  identifier: string;
  version: string;
  dataDir: string;
  cacheDir: string;
  runtimeDir: string;
  lanService: string;
  linkScheme: string;
  updates: boolean;
}

export function useChannel() {
  return useQuery({ queryKey: ["app-channel"], queryFn: api.appChannel, staleTime: Infinity, gcTime: Infinity, retry: false });
}

/** TekBoard Dev (false while loading, and in the release). */
export function useIsDev(): boolean {
  return useChannel().data?.channel === "dev";
}

/** Whether an optional part is compiled in (false while loading). */
export function useFeature(f: Feature): boolean {
  return useChannel().data?.features.includes(f) ?? false;
}
