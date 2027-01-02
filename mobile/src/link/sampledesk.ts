import { FIRST, shapes, textures } from "../character.gen";
import { tokens } from "../theme.gen";
import type {
  Dress,
  DressRow,
  SettingsOption,
  SettingsRow,
  SettingsValue,
  ThemeSide,
} from "./link";

type Say = (ko: string, en: string) => string;
type Kept = Readonly<Record<string, string>>;
type Worn = Omit<Dress, "id">;

const BODIES = ["acorn", "chestnut", "peanut", "honey", "maple", "sprout"];
const TOPS = ["bark", "soot", "moss", "navy", "plum", "brick"];
const ZONES = [
  "America/New_York",
  "America/Toronto",
  "Asia/Bangkok",
  "Asia/Singapore",
  "Asia/Tokyo",
  "Europe/Berlin",
  "Europe/London",
  "Europe/Paris",
  "Pacific/Auckland",
];
const PATH_LONGEST = 4096;
const NAME_LONGEST = 20;
const INSTRUCTIONS_LONGEST = 2000;

function row(
  id: string,
  label: string,
  value: SettingsValue,
  under: string | null = null,
): SettingsRow {
  return { id, label, under, group: "", value };
}

function text(typed: string, longest: number, blank: string, lines = false) {
  return {
    kind: "text",
    text: typed,
    longest,
    lines,
    blank,
    digits: false,
  } as const;
}

function dress({ kind, texture, body, top }: Worn): Dress {
  return { id: [kind, texture, body, top].join(" "), kind, texture, body, top };
}

function wornOf(kept: Kept): Worn {
  const [kind, texture, body, top] = (kept["character"] ?? "").split(" ");
  return {
    kind: kind === undefined || kind === "" ? FIRST.kind : kind,
    texture: texture ?? FIRST.texture,
    body: body ?? FIRST.body,
    top: top ?? FIRST.top,
  };
}

function wardrobe(worn: Worn, say: Say): readonly DressRow[] {
  const named = (
    name: string,
    paints: DressRow["paints"],
    choices: readonly Worn[],
  ) => ({ id: name, name, paints, choices: choices.map(dress) });
  return [
    named(say("프리셋", "Presets"), "", [
      FIRST,
      { kind: "peanut", texture: "plain", body: "peanut", top: "moss" },
      { kind: "bean", texture: "plain", body: "sprout", top: "moss" },
    ]),
    named(
      say("종류", "Kind"),
      "",
      Object.keys(shapes).map((kind) => ({ ...worn, kind })),
    ),
    named(
      say("모자 색", "Top color"),
      "top",
      TOPS.map((top) => ({ ...worn, top })),
    ),
    named(
      say("몸 색", "Body color"),
      "body",
      BODIES.map((body) => ({ ...worn, body })),
    ),
    named(
      say("무늬", "Pattern"),
      "",
      Object.keys(textures).map((texture) => ({ ...worn, texture })),
    ),
  ];
}

export function profileRows(kept: Kept, say: Say): readonly SettingsRow[] {
  const worn = wornOf(kept);
  return [
    row(
      "assistant",
      say("이름", "Name"),
      text(kept["assistant"] ?? "", NAME_LONGEST, "도토리"),
      say(
        "대화창과 답변에 이 이름과 캐릭터가 표시돼요",
        "The chat and replies show this name and character",
      ),
    ),
    row("character", say("캐릭터", "Character"), {
      kind: "character",
      worn: dress(worn),
      rows: wardrobe(worn, say),
    }),
    row(
      "instructions",
      say("지침", "Instructions"),
      text(
        kept["instructions"] ?? "",
        INSTRUCTIONS_LONGEST,
        say("예: 답변은 짧게 해 줘", "e.g. Keep answers short"),
        true,
      ),
    ),
  ];
}

function side(colors: ThemeSide): ThemeSide {
  const { canvas, line, primary } = colors;
  return { canvas, line, primary };
}

function themes(say: Say) {
  const { acorn, graphite, paper, forest, indigo } = tokens.colors;
  const named = [
    { id: "acorn", label: say("도토리", "Acorn"), colors: acorn },
    { id: "graphite", label: say("그래파이트", "Graphite"), colors: graphite },
    { id: "paper", label: say("페이퍼", "Paper"), colors: paper },
    { id: "forest", label: say("포레스트", "Forest"), colors: forest },
    { id: "indigo", label: say("인디고", "Indigo"), colors: indigo },
  ];
  return named.map(({ id, label, colors }) => ({
    id,
    label,
    light: side(colors.light),
    dark: side(colors.dark),
  }));
}

function zoneOptions(say: Say): readonly SettingsOption[] {
  return [
    {
      id: "",
      label: say("시스템 설정 (Asia/Seoul)", "System (Asia/Seoul)"),
      usual: true,
    },
    ...ZONES.map((id) => ({
      id,
      label: id,
      also: id === "Asia/Tokyo" ? "도쿄 일본" : "",
    })),
  ];
}

export function deskRows(kept: Kept, say: Say): readonly SettingsRow[] {
  const on = (id: string): SettingsValue => ({
    kind: "switch",
    on: kept[id] !== "off",
  });
  return [
    row("theme", say("테마", "Theme"), {
      kind: "themes",
      chosen: kept["theme"] ?? "acorn",
      options: themes(say),
    }),
    row("look", say("화면 모드", "Appearance"), {
      kind: "track",
      chosen: kept["look"] ?? "system",
      options: [
        { id: "system", label: say("시스템 설정", "System") },
        { id: "light", label: say("라이트", "Light") },
        { id: "dark", label: say("다크", "Dark") },
      ],
    }),
    row("language", say("언어", "Language"), {
      kind: "choice",
      chosen: kept["language"] ?? "ko",
      options: [
        { id: "ko", label: "한국어" },
        { id: "en", label: "English" },
      ],
      blank: "",
      longest: null,
    }),
    row(
      "zone",
      say("시간대", "Time zone"),
      {
        kind: "choice",
        chosen: kept["zone"] ?? "",
        options: zoneOptions(say),
        blank: "",
        longest: null,
      },
      say("루틴이 이 시간대에 맞춰 실행돼요", "Routines run in this time zone"),
    ),
    row(
      "checks-in",
      say("챙길 일 먼저 알려주기", "Bring up what needs attention"),
      on("checks-in"),
    ),
    row(
      "browser",
      say("브라우저", "Browser"),
      text(kept["browser"] ?? "", PATH_LONGEST, "/usr/bin/chromium"),
    ),
    row("login", say("로그인 시 자동 실행", "Start at login"), on("login")),
    row(
      "commands",
      say("안전한 명령 자동 실행", "Run safe commands by itself"),
      on("commands"),
    ),
  ];
}
