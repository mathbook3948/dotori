import type { Ionicons } from "@expo/vector-icons";
import {
  ROUTINE,
  TOPIC,
  type Origin,
  type Room,
  type Speaker,
  type TopicInfo,
} from "../link/link";
import { filled, words as kept } from "../words";

type Glyph = keyof typeof Ionicons.glyphMap;

const LOGOS: ReadonlyMap<string, Glyph> = new Map<string, Glyph>([
  ["slack", "logo-slack"],
  ["discord", "logo-discord"],
  ["telegram", "paper-plane-outline"],
  ["routine", "alarm-outline"],
  ["topic", "chatbubble-outline"],
]);

export function logoOf(channel: string): Glyph | null {
  return LOGOS.get(channel) ?? null;
}

type OriginWords = {
  readonly routineChannel: string;
  readonly alsoSent: string;
  readonly sentTo: string;
  readonly sentFrom: string;
  readonly directRoom: string;
  readonly threadRoom: string;
  readonly topics?: string;
};

const APPS: ReadonlyMap<string, string> = new Map([
  ["slack", "Slack"],
  ["telegram", "Telegram"],
  ["discord", "Discord"],
]);

export function appName(channel: string, words: OriginWords = kept): string {
  return channel === ROUTINE
    ? words.routineChannel
    : (APPS.get(channel) ?? channel);
}

export function roomName(
  channel: string,
  room: Room | null,
  words: OriginWords = kept,
): string {
  const app = appName(channel, words);
  if (room === null) {
    return app;
  }
  if (room.kind === "direct") {
    return filled(words.directRoom, { app });
  }
  const named = [app, room.group, room.name]
    .filter((part) => part !== null)
    .join(" ");
  if (room.thread === null) {
    return named;
  }
  return room.thread.kind === "titled"
    ? `${named} › ${room.thread.title}`
    : filled(words.threadRoom, { room: named });
}

export type Head =
  | {
      readonly kind: "routine";
      readonly name: string;
      readonly also: string | null;
    }
  | { readonly kind: "room"; readonly said: string };

function peerKeyOf(place: string): string | null {
  if (place.startsWith("req:")) {
    const parts = place.split(":");
    const from = parts[1];
    return parts.length === 4 && from !== undefined && from !== ""
      ? from
      : null;
  }
  if (place.startsWith("reply:")) {
    const key = place.slice("reply:".length);
    return key !== "" && !key.includes(":") ? key : null;
  }
  return null;
}

function topicPeerName(
  origin: Origin,
  topics: readonly TopicInfo[],
  assistantName: string,
  fallback: string,
): string {
  const key = peerKeyOf(origin.place);
  if (key === "default" && assistantName !== "") {
    return assistantName;
  }
  if (key !== null && key !== "default") {
    const found = topics.find((topic) => topic.id === key);
    if (found !== undefined) {
      return found.name;
    }
  }
  if (
    origin.label !== undefined &&
    origin.label !== null &&
    origin.label !== ""
  ) {
    return origin.label;
  }
  return fallback;
}

export function headOf(
  origin: Origin,
  speaker: Speaker,
  room: Room | null,
  words: OriginWords = kept,
  topics: readonly TopicInfo[] = [],
  assistantName = "",
): Head {
  if (origin.channel === ROUTINE) {
    return {
      kind: "routine",
      name: origin.place,
      also:
        origin.alsoTo === null
          ? null
          : filled(words.alsoSent, { name: appName(origin.alsoTo, words) }),
    };
  }
  if (origin.channel === TOPIC) {
    const name = topicPeerName(
      origin,
      topics,
      assistantName,
      words.topics ?? kept.topics,
    );
    if (origin.place.startsWith("reply:")) {
      return { kind: "routine", name, also: null };
    }
    return {
      kind: "room",
      said: filled(speaker === "owner" ? words.sentFrom : words.sentTo, {
        name,
      }),
    };
  }
  const name = roomName(origin.channel, room, words);
  return {
    kind: "room",
    said: filled(speaker === "owner" ? words.sentFrom : words.sentTo, { name }),
  };
}

export function headSaid(head: Head): string {
  return head.kind === "room"
    ? head.said
    : [head.name, head.also].filter((part) => part !== null).join(", ");
}
