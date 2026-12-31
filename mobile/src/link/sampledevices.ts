import type { DeviceInvite, LinkedDevice, SettingsRow } from "./link";

export type SampleDevices = {
  readonly name: string;
  readonly reach: boolean;
  readonly web: boolean;
  readonly items: readonly LinkedDevice[];
  readonly invite: DeviceInvite | null;
};

const ADDRESS = "100.64.0.7:47820";

export const SAMPLE_DEVICES: SampleDevices = {
  name: "서재 PC",
  reach: true,
  web: true,
  items: [
    {
      id: "laptop",
      name: "거실 노트북",
      address: "100.64.0.8:47820",
      browser: false,
      state: "연결됨",
      link: "linked",
    },
    {
      id: "browser",
      name: "Chrome",
      address: "",
      browser: true,
      state: "3분 전에 끊겼어요",
      link: "away",
    },
  ],
  invite: null,
};

export const SAMPLE_NO_DEVICES: SampleDevices = {
  ...SAMPLE_DEVICES,
  web: false,
  items: [],
};

function invited(guest: string, way: string): DeviceInvite {
  return {
    code:
      guest === "app" ? `dotori://${ADDRESS}#example` : `http://${ADDRESS}/#x`,
    qr: { side: 9, path: "M4 4h1v1h-1z" },
    said: "10분 동안 쓸 수 있어요",
    guest,
    guests: [
      { id: "app", label: "앱" },
      { id: "browser", label: "브라우저" },
    ],
    way,
    ways: [
      { id: "tailscale", label: "Tailscale", address: ADDRESS },
      { id: "local", label: "같은 네트워크", address: "192.0.2.7:47820" },
    ],
  };
}

export function devicesAfter(
  now: SampleDevices,
  row: string,
  value: string,
): SampleDevices {
  const { invite } = now;
  switch (row) {
    case "pc":
      return { ...now, name: value };
    case "reach":
      return { ...now, reach: value === "on" };
    case "web":
      return { ...now, web: value === "on" };
    case "invite":
      return { ...now, invite: invited("app", "tailscale") };
    case "revoke":
      return { ...now, invite: null };
    case "guest":
      return { ...now, invite: invited(value, invite?.way ?? "tailscale") };
    case "way":
      return { ...now, invite: invited(invite?.guest ?? "app", value) };
    case "remove":
      return { ...now, items: now.items.filter(({ id }) => id !== value) };
    default:
      return now;
  }
}

function row(
  id: string,
  label: string,
  value: SettingsRow["value"],
): SettingsRow {
  return { id, label, under: null, group: "", value };
}

export function deviceRows(now: SampleDevices): readonly SettingsRow[] {
  return [
    row("pc", "이름", {
      kind: "text",
      text: now.name,
      longest: 20,
      lines: false,
      blank: "studio",
      digits: false,
    }),
    row("reach", "다른 PC의 연결 허용", { kind: "switch", on: now.reach }),
    row("web", "브라우저의 연결 허용", { kind: "switch", on: now.web }),
    ...(now.web
      ? [
          row("web_address", "주소", {
            kind: "copied",
            text: `http://${ADDRESS}`,
          }),
        ]
      : []),
    row("devices", "", {
      kind: "devices",
      items: now.items,
      invite: now.invite,
      note: null,
    }),
  ];
}
