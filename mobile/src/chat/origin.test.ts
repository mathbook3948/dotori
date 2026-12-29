import { expect, test } from "bun:test";
import type { Origin } from "../link/link";
import { wordsFor } from "../words";
import { headOf, headSaid, roomName } from "./origin";

const ko = wordsFor("ko");

function from(channel: string, alsoTo: string | null = null): Origin {
  return { channel, place: "C1", alsoTo };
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
  expect(headOf(from("slack"), "owner", room, ko)).toEqual({
    kind: "room",
    said: "Slack #team에서 보낸 메시지",
  });
  expect(headOf(from("slack"), "assistant", room, ko)).toEqual({
    kind: "room",
    said: "Slack #team에 보낸 메시지",
  });
});

test("a routine's line names the routine and where else it went", () => {
  const head = headOf(from("routine", "telegram"), "assistant", null, ko);
  expect(head).toEqual({
    kind: "routine",
    name: "C1",
    also: "Telegram에도 보냈어요",
  });
  expect(headSaid(head)).toBe("C1, Telegram에도 보냈어요");
  expect(headSaid(headOf(from("routine"), "assistant", null, ko))).toBe("C1");
});

test("a topic line names the peer topic without waiting for room lookup", () => {
  const topics = [
    {
      id: "dev-1",
      name: "개발",
      preview: null,
      lastAt: null,
      unread: false,
      instructions: "",
    },
  ];
  expect(
    headOf(
      {
        channel: "topic",
        place: "req:default:dev-1:1",
        alsoTo: null,
        label: "도토리",
      },
      "owner",
      null,
      ko,
      topics,
      "도토리",
    ),
  ).toEqual({
    kind: "room",
    said: "도토리에서 보낸 메시지",
  });
  expect(
    headOf(
      { channel: "topic", place: "req:default:dev-1:1", alsoTo: null },
      "assistant",
      null,
      ko,
      topics,
      "도토리",
    ),
  ).toEqual({
    kind: "room",
    said: "도토리에 보낸 메시지",
  });
  expect(
    headOf(
      { channel: "topic", place: "reply:dev-1", alsoTo: null },
      "assistant",
      null,
      ko,
      topics,
      "도토리",
    ),
  ).toEqual({
    kind: "routine",
    name: "개발",
    also: null,
  });
});
