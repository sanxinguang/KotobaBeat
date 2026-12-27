import { useEffect, useLayoutEffect, useMemo, useState } from "react";
import { demoCandidateSnapshot, demoSnapshot } from "./demo";
import { commands, isTauri, onMedia, onSnapshot } from "./tauri";
import type { AppSnapshot, LyricLine } from "./types";
import {
  anchorPlayback,
  extrapolateAnchoredPosition,
  findActiveLine,
  withoutRepeatedStructure,
  type PlaybackAnchor
} from "./utils";
import { connectSnapshots } from "./snapshotConnection";

/** Re-renders only the calling component, so keep callers small. */
export function usePlaybackPosition(anchor: PlaybackAnchor, intervalMs: number): number {
  const [now, setNow] = useState(() => performance.now());
  useEffect(() => {
    setNow(performance.now());
    if (!anchor.playing) return;
    const timer = window.setInterval(() => setNow(performance.now()), intervalMs);
    return () => window.clearInterval(timer);
  }, [anchor, intervalMs]);
  return extrapolateAnchoredPosition(anchor, now);
}

/** The cover is fetched once per image rather than sent with every update. */
function useCover(key: string | null | undefined): string | null {
  const [cover, setCover] = useState<{ key: string; url: string } | null>(null);
  useEffect(() => {
    if (!key || !isTauri()) return;
    let cancelled = false;
    void commands.cover(key)
      .then((url) => { if (!cancelled && url) setCover({ key, url }); })
      .catch(() => { /* The placeholder remains until the next cover. */ });
    return () => { cancelled = true; };
  }, [key]);
  return key && cover?.key === key ? cover.url : null;
}

export function useSnapshot() {
  const [snapshot, setSnapshot] = useState<AppSnapshot>(
    isTauri()
      ? {
          ...demoSnapshot,
          phase: "no_session",
          media: null,
          lyrics: null,
          sessions: [],
          candidates: [],
          analyses: {},
          message: "连接播放器…"
        }
      : new URLSearchParams(window.location.search).has("candidatePreview")
        ? demoCandidateSnapshot
        : demoSnapshot
  );
  const [activeLine, setActiveLine] = useState<LyricLine | null>(null);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const { media, lyrics, analyses: allAnalyses } = snapshot;
  const cover = useCover(media?.coverKey);

  useEffect(() => {
    if (!isTauri()) return;
    const disconnect = connectSnapshots(
      {
        snapshot: commands.snapshot,
        revision: commands.revision,
        subscribe: onSnapshot,
        subscribeMedia: onMedia
      },
      setSnapshot,
      setConnectionError
    );
    return disconnect;
  }, []);

  const playback = useMemo(
    () => anchorPlayback(media, Date.now(), performance.now()),
    [media]
  );

  // Checked at 20 Hz to stay aligned with the music, but state (and therefore
  // the interface) changes only when another line becomes active.
  useLayoutEffect(() => {
    const update = () => setActiveLine(
      lyrics
        ? findActiveLine(lyrics.lines, extrapolateAnchoredPosition(playback, performance.now()), lyrics.offsetMs)
        : null
    );
    update();
    if (!playback.playing || !lyrics) return;
    const timer = window.setInterval(update, 50);
    return () => window.clearInterval(timer);
  }, [playback, lyrics]);

  const analyses = useMemo(
    () => withoutRepeatedStructure(lyrics?.lines ?? [], allAnalyses),
    [lyrics, allAnalyses]
  );
  const displayed = useMemo<AppSnapshot>(
    () => ({
      ...snapshot,
      analyses,
      media: media?.coverKey ? { ...media, thumbnailDataUrl: cover } : media
    }),
    [snapshot, analyses, media, cover]
  );

  return { snapshot: displayed, setSnapshot, playback, activeLine, connectionError };
}
