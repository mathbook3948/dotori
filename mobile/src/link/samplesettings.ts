import type {
  Piece,
  SettingsOption,
  SettingsPage,
  SettingsPart,
  SettingsRow,
  SettingsValue,
} from "./link";
import { deskRows, profileRows } from "./sampledesk";

export type KeptSettings = Readonly<Record<string, string>>;

export const SAMPLE_VERSION = "0.1.6";

export const SAMPLE_NEWER = "0.1.7";

export const SAMPLE_COMPUTER = "studio-mac";

export const SAMPLE_BARE_SETTINGS: KeptSettings = {
  language: "ko",
};

export const SAMPLE_SETTINGS: KeptSettings = {
  assistant: "도토리",
  language: "ko",
  pc: "서재 PC",
  instructions: "",
  api_key: "kept",
  "ask:notion": "every",
};

const NAME_LONGEST = 20;
const INSTRUCTIONS_LONGEST = 2000;
const TYPED_LONGEST = 2000;
const MODEL_LONGEST = 200;

type Said = { readonly ko: string; readonly en: string };

type Say = (ko: string, en: string) => string;

const TITLES: Readonly<Record<SettingsPart, Said>> = {
  index: { ko: "설정", en: "Settings" },
  general: { ko: "일반", en: "General" },
  instructions: { ko: "지침", en: "Instructions" },
  model: { ko: "모델", en: "Models" },
  connectors: { ko: "연결", en: "Connections" },
  vault: { ko: "금고", en: "Vault" },
  about: { ko: "정보", en: "About" },
  profile: { ko: "프로필", en: "Profile" },
  desk: { ko: "일반", en: "General" },
  desk_model: { ko: "모델", en: "Models" },
  messengers: { ko: "메신저", en: "Messengers" },
  sub_sessions: { ko: "서브 세션", en: "Sub-sessions" },
  devices: { ko: "기기", en: "Devices" },
};

const OPENED: readonly SettingsPart[] = [
  "general",
  "instructions",
  "model",
  "connectors",
  "vault",
  "about",
];

const CLAUDE_MODELS: readonly SettingsOption[] = [
  { id: "claude-fable-5-2", label: "Claude Fable 5.2" },
  { id: "claude-opus-5-5", label: "Claude Opus 5.5" },
  { id: "claude-sonnet-5-6", label: "Claude Sonnet 5.6" },
  { id: "claude-haiku-5-5", label: "Claude Haiku 5.5" },
];

const SERVED: readonly SettingsOption[] = [
  "gpt-6.2",
  "gpt-6.2-mini",
  "gpt-6.2-nano",
].map((id) => ({ id, label: id }));

function inKept(kept: KeptSettings, said: Said): string {
  return kept["language"] === "en" ? said.en : said.ko;
}

function row(id: string, label: string, value: SettingsValue): SettingsRow {
  return { id, label, under: null, group: "", value };
}

function grouped(
  group: string,
  rows: readonly SettingsRow[],
): readonly SettingsRow[] {
  return rows.map((each) => ({ ...each, group }));
}

function shown(text: string): SettingsValue {
  return { kind: "shown", text };
}

function text(typed: string, longest: number, blank = ""): SettingsValue {
  return {
    kind: "text",
    text: typed,
    longest,
    lines: false,
    blank,
    digits: false,
  };
}

function digits(typed: string, blank: string): SettingsValue {
  return {
    kind: "text",
    text: typed,
    longest: 10,
    lines: false,
    blank,
    digits: true,
  };
}

function choice(
  chosen: string,
  options: readonly SettingsOption[],
  blank = "",
  longest: number | null = null,
): SettingsValue {
  return { kind: "choice", chosen, options, blank, longest };
}

function generalRows(kept: KeptSettings, say: Say): readonly SettingsRow[] {
  return [
    row(
      "assistant",
      say("이름", "Name"),
      text(kept["assistant"] ?? "", NAME_LONGEST, "도토리"),
    ),
    row(
      "language",
      say("언어", "Language"),
      choice(kept["language"] ?? "ko", [
        { id: "ko", label: "한국어" },
        { id: "en", label: "English" },
      ]),
    ),
    row(
      "pc",
      say("이 PC", "This PC"),
      text(kept["pc"] ?? "", NAME_LONGEST, SAMPLE_COMPUTER),
    ),
  ];
}

function searchRows(kept: KeptSettings, say: Say): readonly SettingsRow[] {
  const by = kept["search:by"] ?? "local";
  const first = row(
    "search:by",
    say("실행 위치", "Runs on"),
    choice(by, [
      { id: "local", label: say("PC에서", "On the PC") },
      { id: "api", label: say("OpenAI 호환", "OpenAI compatible") },
    ]),
  );
  const model = say("모델", "Model");
  if (by === "local") {
    return [
      first,
      row("search:model", model, {
        kind: "shown",
        text: "KURE v1",
        about: say("한국어에 맞춘 모델", "Made for Korean"),
      }),
    ];
  }
  return [
    first,
    row(
      "search:base_url",
      say("API 주소", "API URL"),
      text(kept["search:base_url"] ?? "", TYPED_LONGEST, "https://"),
    ),
    row("search:model", model, text(kept["search:model"] ?? "", TYPED_LONGEST)),
    row("search:api_key", say("API 키", "API key"), {
      kind: "secret",
      set: (kept["search:api_key"] ?? "") !== "",
      blank: say("선택 사항", "Optional"),
    }),
  ];
}

function effortOptions(
  provider: string,
  chosen: string,
  say: Say,
): readonly SettingsOption[] {
  const options: readonly SettingsOption[] =
    provider === "anthropic"
      ? [
          { id: "low", label: say("낮음", "Low") },
          { id: "", label: say("보통", "Medium") },
          { id: "high", label: say("높음", "High") },
          { id: "xhigh", label: say("매우 높음", "Extra high") },
          { id: "max", label: say("최대", "Max") },
        ]
      : [
          { id: "", label: say("서버 기본값", "Server default") },
          { id: "none", label: say("없음", "None") },
          { id: "minimal", label: say("최소", "Minimal") },
          { id: "low", label: say("낮음", "Low") },
          { id: "medium", label: say("보통", "Medium") },
          { id: "high", label: say("높음", "High") },
          { id: "xhigh", label: say("매우 높음", "Extra high") },
          ...(provider === "openai"
            ? []
            : [{ id: "max", label: say("최대", "Max") }]),
        ];
  if (chosen === "" || options.some((option) => option.id === chosen)) {
    return options;
  }
  const at = provider === "anthropic" ? 0 : 1;
  return [
    ...options.slice(0, at),
    { id: chosen, label: chosen },
    ...options.slice(at),
  ];
}

function chatByRow(kept: KeptSettings, say: Say): SettingsRow {
  return row(
    "chat_by",
    say("대화에 사용할 AI", "Chat powered by"),
    choice(kept["chat_by"] ?? "", [
      { id: "", label: say("API 모델", "API model") },
      { id: "codex", label: "Codex" },
    ]),
  );
}

function chatRows(kept: KeptSettings, say: Say): readonly SettingsRow[] {
  const provider = kept["provider"] ?? "anthropic";
  const claude = provider === "anthropic";
  const models = claude ? CLAUDE_MODELS : SERVED;
  const choose = say(
    "모델을 선택하거나 입력해 주세요",
    "Choose or type a model",
  );
  const same = say("대화 모델과 동일", "Same as chat model");
  const longest = claude ? null : MODEL_LONGEST;
  const usual = say("서버 기본값", "Server default");
  const effort = kept["effort"] ?? "";
  return [
    row(
      "provider",
      say("공급자", "Provider"),
      choice(provider, [
        { id: "anthropic", label: "Anthropic" },
        { id: "openai", label: "OpenAI" },
        {
          id: "openai_compatible",
          label: say("OpenAI 호환", "OpenAI compatible"),
        },
      ]),
    ),
    row(
      "base_url",
      say("API 주소", "API URL"),
      text(
        kept["base_url"] ?? "",
        TYPED_LONGEST,
        claude ? "https://api.anthropic.com" : "https://api.openai.com/v1",
      ),
    ),
    row(
      "chat_model",
      say("대화 모델", "Chat model"),
      choice(
        kept["chat_model"] ?? (claude ? "claude-sonnet-5-6" : ""),
        models,
        choose,
        longest,
      ),
    ),
    row(
      "summary_model",
      say("보조 모델", "Background model"),
      choice(
        kept["summary_model"] ?? (claude ? "claude-haiku-5-5" : ""),
        claude ? models : [{ id: "", label: same }, ...models],
        same,
        longest,
      ),
    ),
    row("api_key", say("API 키", "API key"), {
      kind: "secret",
      set: (kept["api_key"] ?? "") !== "",
      blank: "sk-…",
    }),
    row(
      "effort",
      say("추론 강도", "Reasoning effort"),
      choice(effort, effortOptions(provider, effort, say)),
    ),
    row(
      "context_window",
      say("컨텍스트 크기", "Context window"),
      digits(kept["context_window"] ?? "", usual),
    ),
    row(
      "summary_context_window",
      say("보조 컨텍스트 크기", "Background context"),
      digits(kept["summary_context_window"] ?? "", usual),
    ),
    row(
      "max_tokens",
      say("최대 답변 길이", "Longest reply"),
      digits(kept["max_tokens"] ?? "", usual),
    ),
  ];
}

function connectorRows(kept: KeptSettings, say: Say): readonly SettingsRow[] {
  return [
    row("telegram", "Telegram", shown(say("연결돼 있어요", "Connected"))),
    {
      ...row(
        "ask:notion",
        "notion",
        choice(kept["ask:notion"] ?? "", [
          { id: "auto", label: say("자동 판단", "Automatic") },
          { id: "never", label: say("없음", "Nothing") },
          { id: "changes", label: say("데이터 변경", "Data changes") },
          { id: "every", label: say("모든 작업", "Everything") },
        ]),
      ),
      under: say("다시 로그인해 주세요", "Sign in again"),
    },
  ];
}

function aboutRows(say: Say, bare: boolean): readonly SettingsRow[] {
  const newer = say(
    `새 버전이 나왔어요 (${SAMPLE_NEWER})`,
    `A new version is out (${SAMPLE_NEWER})`,
  );
  return [
    row("version", "dotori", shown(SAMPLE_VERSION)),
    ...(bare
      ? []
      : [
          row("update", newer, {
            kind: "link",
            text: say("변경 사항", "What's new"),
            url: `https://example.com/releases/${SAMPLE_NEWER}`,
          }),
        ]),
    row("license", say("라이선스", "License"), shown("MIT OR Apache-2.0")),
    row("source", say("소스 코드", "Source code"), {
      kind: "link",
      text: "example.com/dotori",
      url: "https://example.com/dotori",
    }),
    row("issues", say("문제 신고", "Report a problem"), {
      kind: "link",
      text: "GitHub",
      url: "https://example.com/dotori/issues",
    }),
  ];
}

function said(...texts: readonly string[]): readonly Piece[] {
  return texts.map((each) => ({
    text: each,
    url: each.includes(".example") ? `https://${each}` : "",
  }));
}

function messengerRows(
  id: string,
  name: string,
  tokens: readonly string[],
  kept: KeptSettings,
  say: Say,
): readonly SettingsRow[] {
  const on = kept[id] === "on";
  const about = say(
    `DM과 ${name}의 채널에서 불러 보세요`,
    `Message it, or mention it in a ${name} channel.`,
  );
  const needs: readonly SettingsRow[] = [
    row(`${id}:steps`, "", {
      kind: "steps",
      steps: [
        said(`${id}.example`, say("에서 앱을 만들어 주세요", " has the app.")),
        said(say("토큰을 아래에 붙여 넣어 주세요", "Paste the token below.")),
      ],
    }),
    {
      ...row(
        `${id}:owner`,
        say("내 사용자 ID", "Your user ID"),
        text(kept[`${id}:owner`] ?? "", NAME_LONGEST, "123456789"),
      ),
      hint: said(
        say("내 메시지에만 답해요", "Only your messages get an answer."),
      ),
    },
    ...tokens.map((token) =>
      row(`${id}:${token}`, say("토큰", "Token"), {
        kind: "secret",
        set: (kept[`${id}:${token}`] ?? "") !== "",
      }),
    ),
  ];
  return [
    { ...row(id, name, { kind: "switch", on }), under: about },
    ...(on ? needs : []),
  ];
}

function settingsRows(
  part: SettingsPart,
  kept: KeptSettings,
  bare: boolean,
): readonly SettingsRow[] {
  const say: Say = (ko, en) => inKept(kept, { ko, en });
  switch (part) {
    case "index":
      return OPENED.map((opened) =>
        row(opened, inKept(kept, TITLES[opened]), {
          kind: "opens",
          part: opened,
        }),
      );
    case "general":
      return generalRows(kept, say);
    case "profile":
      return profileRows(kept, say);
    case "desk":
      return deskRows(kept, say);
    case "messengers":
      return [
        ...messengerRows("slack", "Slack", ["app", "bot"], kept, say),
        ...messengerRows("telegram", "Telegram", ["bot"], kept, say),
        ...messengerRows("discord", "Discord", ["bot"], kept, say),
      ];
    case "instructions":
      return [
        row("instructions", inKept(kept, TITLES.instructions), {
          kind: "text",
          text: kept["instructions"] ?? "",
          longest: INSTRUCTIONS_LONGEST,
          lines: true,
          blank: "",
          digits: false,
        }),
      ];
    case "model":
      return [
        ...grouped(say("언어 모델", "Language model"), chatRows(kept, say)),
        ...grouped(
          say("임베딩 모델", "Embedding model"),
          searchRows(kept, say),
        ),
      ];
    case "desk_model":
      return [
        ...grouped(say("언어 모델", "Language model"), [
          chatByRow(kept, say),
          ...((kept["chat_by"] ?? "") === "" ? chatRows(kept, say) : []),
        ]),
        ...grouped(
          say("임베딩 모델", "Embedding model"),
          searchRows(kept, say),
        ),
      ];
    case "connectors":
      return bare ? [] : connectorRows(kept, say);
    case "vault":
      return bare
        ? []
        : [
            row("bank", "bank", shown("bank.example.com")),
            row("site", "책방", shown("reader@example.com")),
          ];
    case "sub_sessions":
    case "devices":
      return [];
    case "about":
      return aboutRows(say, bare);
  }
}

const EMPTY: Readonly<Partial<Record<SettingsPart, Said>>> = {
  connectors: {
    ko: "아직 연결한 메신저나 커넥터가 없어요",
    en: "No messenger or connector is set up yet.",
  },
  vault: {
    ko: "아직 금고에 저장한 항목이 없어요",
    en: "Nothing is kept in the vault yet.",
  },
};

export function settingsPage(
  part: SettingsPart,
  kept: KeptSettings,
  note: string | null,
  bare = false,
): SettingsPage {
  return {
    part,
    title: inKept(kept, TITLES[part]),
    rows: settingsRows(part, kept, bare),
    empty: inKept(kept, EMPTY[part] ?? { ko: "", en: "" }),
    note,
    late: false,
  };
}

const NAMES: readonly string[] = ["assistant", "pc"];

export function settingsRefusal(id: string, value: string): string | null {
  const instructions = id === "instructions";
  const longest = instructions ? INSTRUCTIONS_LONGEST : NAME_LONGEST;
  const limited = instructions || NAMES.includes(id);
  if (!limited || value.trim().length <= longest) {
    return null;
  }
  return instructions
    ? `지침은 ${String(longest)}자까지 적을 수 있어요`
    : `이름은 ${String(longest)}자까지 쓸 수 있어요`;
}
