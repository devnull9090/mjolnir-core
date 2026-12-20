/**
 * Live hub telemetry for the launcher: open public lobbies, recent completed
 * matches, newest community mods, and map cover URLs.
 *
 * Kept in one hook at the app root so Home, Multiplayer, Header and Sidebar
 * read the same live state without repeating hub requests. Fails silently when
 * offline so local mod management and game launch are never disturbed.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import type { Lobby, MapListing, MatchSummary, Mod } from "@mjolnir/hub-kit";

import { hubClient } from "./client";

export interface HubPulse {
  lobbies: Lobby[];
  livePlayers: number;
  matches: MatchSummary[];
  latestMods: Mod[];
  maps: MapListing[];
  coversByCode: Map<string, string | null>;
  loading: boolean;
  refreshing: boolean;
  error: string | null;
  lobbiesUnavailable: boolean;
  modsUnavailable: boolean;
  refresh: () => Promise<void>;
}

const POLL_MS = 30_000;

export function useHubPulse(): HubPulse {
  const [lobbies, setLobbies] = useState<Lobby[]>([]);
  const [matches, setMatches] = useState<MatchSummary[]>([]);
  const [latestMods, setLatestMods] = useState<Mod[]>([]);
  const [maps, setMaps] = useState<MapListing[]>([]);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [lobbiesUnavailable, setLobbiesUnavailable] = useState(false);
  const [modsUnavailable, setModsUnavailable] = useState(false);
  const inFlight = useRef(false);
  const retryAll = useRef(false);

  const load = useCallback(async (isInitial: boolean) => {
    if (inFlight.current) return;
    inFlight.current = true;
    if (isInitial) setLoading(true);
    else setRefreshing(true);
    try {
      const [lobbiesRes, matchesRes, modsRes, mapsRes] = await Promise.allSettled([
        hubClient.listLobbies(),
        hubClient.listMatches({ real: true, limit: 4 }),
        hubClient.listMods({ type: "content", sort: "newest", limit: 15 }),
        hubClient.listMaps(),
      ]);

      let anySucceeded = false;
      retryAll.current = [lobbiesRes, matchesRes, modsRes, mapsRes].some((response) => response.status === "rejected");
      setLobbiesUnavailable(lobbiesRes.status === "rejected");
      setModsUnavailable(modsRes.status === "rejected");
      if (lobbiesRes.status === "fulfilled") {
        setLobbies(lobbiesRes.value);
        anySucceeded = true;
      } else {
        // Stale match history and artwork are useful. A stale Join button isn't.
        setLobbies([]);
      }
      if (matchesRes.status === "fulfilled") {
        setMatches(matchesRes.value.matches);
        anySucceeded = true;
      }
      if (modsRes.status === "fulfilled") {
        setLatestMods(modsRes.value.mods);
        anySucceeded = true;
      }
      if (mapsRes.status === "fulfilled") {
        setMaps(mapsRes.value);
        anySucceeded = true;
      }

      if (anySucceeded) {
        setError(null);
      } else {
        const firstErr = [lobbiesRes, matchesRes, modsRes, mapsRes].find(
          (r): r is PromiseRejectedResult => r.status === "rejected",
        );
        setError(firstErr ? String(firstErr.reason) : "Could not reach the hub.");
      }
    } finally {
      inFlight.current = false;
      setLoading(false);
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void load(true);
    // Gentle refresh for live lobbies while the launcher window is visible.
    const reconnect = () => void load(false);
    window.addEventListener("online", reconnect);
    const timer = setInterval(() => {
      if (document.visibilityState !== "visible" || inFlight.current) return;
      if (retryAll.current) return reconnect();
      void hubClient.listLobbies().then((items) => {
        if (!inFlight.current) setLobbies(items);
      }).catch(reconnect);
    }, POLL_MS);
    return () => {
      clearInterval(timer);
      window.removeEventListener("online", reconnect);
    };
  }, [load]);

  const coversByCode = new Map(maps.map((m) => [m.code, m.cover_url]));
  const livePlayers = lobbies.reduce((sum, l) => sum + l.players, 0);

  return {
    lobbies,
    livePlayers,
    matches,
    latestMods,
    maps,
    coversByCode,
    loading,
    refreshing,
    error,
    lobbiesUnavailable,
    modsUnavailable,
    refresh: () => load(false),
  };
}
