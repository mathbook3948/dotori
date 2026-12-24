import type { Ionicons } from "@expo/vector-icons";
import { ROUTINE, type Origin, type Room, type Speaker } from "../link/link";
import { filled, words as kept } from "../words";

type Glyph = keyof typeof Ionicons.glyphMap;

const LOGOS: ReadonlyMap<string, Glyph> = new Map<string, Glyph>([
  ["slack", "logo-slack"],
  ["discord", "logo-discord"],
  ["telegram", "paper-plane-outline"],
  ["routine", "alarm-outline"],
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

export function headOf(
  origin: Origin,
  speaker: Speaker,
  room: Room | null,
  words: OriginWords = kept,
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
