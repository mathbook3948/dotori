import { ROUTINE, type Room, type Traffic } from "../link/link";
import { filled, words as kept } from "../words";

type TrafficWords = {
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

export function appName(channel: string, words: TrafficWords = kept): string {
  return channel === ROUTINE
    ? words.routineChannel
    : (APPS.get(channel) ?? channel);
}

export function roomName(
  channel: string,
  room: Room | null,
  words: TrafficWords = kept,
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
  traffic: Traffic,
  room: Room | null,
  words: TrafficWords = kept,
): Head {
  if (traffic.channel === ROUTINE) {
    return {
      kind: "routine",
      name: traffic.place,
      also:
        traffic.alsoTo === null
          ? null
          : filled(words.alsoSent, { name: appName(traffic.alsoTo, words) }),
    };
  }
  const name = roomName(traffic.channel, room, words);
  return {
    kind: "room",
    said: filled(traffic.mine ? words.sentFrom : words.sentTo, { name }),
  };
}
