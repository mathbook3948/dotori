import { getLinkingURL } from "expo-linking";
import { FAKE_PC, fakePairing } from "./fake";

const FIRST_RUN = "first";
const TALK = "say";
const QUIET = "quiet";
const BARE = "bare";
const AWAY = "away";
const REMOVED = "removed";
const LATER = "later";
const BACKLOG = "backlog";
const MORE = "more";
const SILENT = "silent";
const DROPS = "drops";
const GROWS = "grows";
const CHANNELS = "channels";
const KEEPS = "keeps";
const HOPS = "hops";
const PLACES = "places";
const FACT = "fact";

function asked(): URLSearchParams {
  const url = getLinkingURL();
  return url === null ? new URLSearchParams() : new URL(url).searchParams;
}

const params = asked();

export const sampling = true;

export const sampledRoute: string | null = null;

export const sampledPlaces = params.has(PLACES);

export const sampledFact = params.get(FACT);

export const pairing = fakePairing(
  params.has(FIRST_RUN) ? null : FAKE_PC,
  params.getAll(TALK),
  {
    quiet: params.has(QUIET),
    bare: params.has(BARE),
    away: params.has(AWAY),
    removed: params.has(REMOVED) ? Number(params.get(REMOVED)) : null,
    later: params.get(LATER),
    backlog: Number(params.get(BACKLOG) ?? 0),
    more: Number(params.get(MORE) ?? 0),
    silent: params.has(SILENT),
    drops: params.has(DROPS) ? Number(params.get(DROPS)) : null,
    grows: Number(params.get(GROWS) ?? 0),
    channels: Number(params.get(CHANNELS) ?? 0),
    keeps: Number(params.get(KEEPS) ?? 0),
    hops: params.has(HOPS) ? Number(params.get(HOPS)) : null,
  },
);
