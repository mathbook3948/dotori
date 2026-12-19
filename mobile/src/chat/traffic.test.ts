import { expect, test } from "bun:test";
import { plainBlocks } from "../link/blocks";
import type { Traffic } from "../link/link";
import { wordsFor } from "../words";
import { headOf, roomName } from "./traffic";

const ko = wordsFor("ko-KR");

function traffic(
  channel: string,
  mine: boolean,
  alsoTo: string | null = null,
): Traffic {
  return {
    channel,
    place: "C1",
    mine,
    text: "hi",
    blocks: plainBlocks("hi"),
    at: 0,
    alsoTo,
  };
}

test("rooms are named as the PC window names them", () => {
  expect(roomName("slack", null, ko)).toBe("Slack");
  expect(roomName("slack", { kind: "direct" }, ko)).toBe("Slack DM");
  expect(
    roomName(
      "discord",
      {
        kind: "shared",
        group: "Friends",
        name: "#general",
        thread: { kind: "titled", title: "Trip" },
      },
      ko,
    ),
  ).toBe("Discord Friends #general › Trip");
  expect(
    roomName(
      "slack",
      {
        kind: "shared",
        group: null,
        name: "#team",
        thread: { kind: "untitled" },
      },
      ko,
    ),
  ).toBe("Slack #team 스레드");
});

test("a line says where it was sent from or to", () => {
  const room = {
    kind: "shared",
    group: null,
    name: "#team",
    thread: null,
  } as const;
  expect(headOf(traffic("slack", true), room, ko)).toEqual({
    kind: "room",
    said: "Slack #team에서 보낸 메시지",
  });
  expect(headOf(traffic("slack", false), room, ko)).toEqual({
    kind: "room",
    said: "Slack #team에 보낸 메시지",
  });
});

test("a routine's line names the routine and where else it went", () => {
  expect(headOf(traffic("routine", false, "telegram"), null, ko)).toEqual({
    kind: "routine",
    name: "C1",
    also: "Telegram에도 보냈어요",
  });
});
