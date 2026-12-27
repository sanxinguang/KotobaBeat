import type { AppSnapshot, MediaTick } from "./types";

export interface SnapshotTransport {
  snapshot: () => Promise<AppSnapshot>;
  subscribe: (callback: (snapshot: AppSnapshot) => void) => Promise<() => void>;
  subscribeMedia?: (callback: (tick: MediaTick) => void) => Promise<() => void>;
  /** Cheap check that lets the watchdog skip an unchanged snapshot. */
  revision?: () => Promise<number>;
}

/** Subscribe before fetching, and never let an older response replace a newer event. */
export function connectSnapshots(
  transport: SnapshotTransport,
  onSnapshot: (snapshot: AppSnapshot) => void,
  onError: (message: string | null) => void
): () => void {
  let active = true;
  const stops: (() => void)[] = [];
  let retry: ReturnType<typeof setTimeout> | undefined;
  let eventCount = 0;
  let generation = -1;
  let revision = -1;
  let subscribed = false;
  let latest: AppSnapshot | undefined;

  const accept = (next: AppSnapshot) => {
    if (!active || next.generation < generation) return;
    if (next.revision != null && next.revision < revision) return;
    generation = next.generation;
    revision = next.revision ?? revision;
    latest = next;
    onSnapshot(next);
    onError(null);
  };

  const acceptMedia = (tick: MediaTick) => {
    if (!active || !latest || tick.generation !== generation || tick.revision !== revision) return;
    latest = { ...latest, media: tick.media };
    onSnapshot(latest);
  };

  const refresh = async () => {
    const eventsBeforeRequest = eventCount;
    let failed = false;
    try {
      if (subscribed && latest && transport.revision && await transport.revision() === revision) {
        if (active) {
          onError(null);
          retry = setTimeout(refresh, 5_000);
        }
        return;
      }
      const next = await transport.snapshot();
      if (eventCount === eventsBeforeRequest) accept(next);
    } catch {
      failed = eventCount === eventsBeforeRequest;
      if (active && failed) onError("连接中断，正在重连…");
    }
    // A cheap local IPC watchdog also recovers if an established event stream stalls.
    if (active) retry = setTimeout(refresh, failed || !subscribed ? 2_000 : 5_000);
  };

  void (async () => {
    try {
      const listen = async (setup: Promise<() => void>) => {
        const unlisten = await setup;
        if (active) stops.push(unlisten);
        else unlisten();
      };
      await listen(transport.subscribe((next) => {
        eventCount += 1;
        accept(next);
      }));
      if (active && transport.subscribeMedia) await listen(transport.subscribeMedia(acceptMedia));
      if (!active) return;
      subscribed = true;
    } catch {
      if (active) onError("正在重新连接…");
    }
    if (active) await refresh();
  })();

  return () => {
    active = false;
    if (retry) clearTimeout(retry);
    stops.forEach((stop) => stop());
  };
}
