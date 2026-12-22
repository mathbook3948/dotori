import type {
  SettingsOption,
  SettingsPage,
  SettingsPart,
  SettingsRow,
  SettingsValue,
} from "./link";

export type KeptSettings = Readonly<Record<string, string>>;

export const SAMPLE_VERSION = "0.1.6";

export const SAMPLE_NEWER = "0.1.7";

export const SAMPLE_COMPUTER = "studio-mac";

export const SAMPLE_BARE_SETTINGS: KeptSettings = {
  language: "ko",
  commands_alone: "on",
};

export const SAMPLE_SETTINGS: KeptSettings = {
  assistant: "도토리",
  language: "ko",
  pc: "서재 PC",
  instructions: "",
  commands_alone: "on",
  api_key: "kept",
  "ask:notion": "every",
  runners: "r1 r2",
  "kind:r1": "claude-code",
  "name:r1": "Claude Code",
  "account:r1": "a1",
  "kind:r2": "codex",
  "name:r2": "Codex",
};

const NAME_LONGEST = 20;
const INSTRUCTIONS_LONGEST = 2000;
const TYPED_LONGEST = 2000;

type Said = { readonly ko: string; readonly en: string };

type Say = (ko: string, en: string) => string;

const TITLES: Readonly<Record<SettingsPart, Said>> = {
  index: { ko: "설정", en: "Settings" },
  general: { ko: "일반", en: "General" },
  instructions: { ko: "지침", en: "Instructions" },
  model: { ko: "모델", en: "Models" },
  sub_sessions: { ko: "서브 세션", en: "Sub-sessions" },
  connectors: { ko: "연결", en: "Connections" },
  vault: { ko: "금고", en: "Vault" },
  about: { ko: "정보", en: "About" },
};

const OPENED: readonly SettingsPart[] = [
  "general",
  "instructions",
  "model",
  "sub_sessions",
  "connectors",
  "vault",
  "about",
];

const KINDS: readonly SettingsOption[] = [
  { id: "claude-code", label: "Claude Code" },
  { id: "codex", label: "Codex" },
  { id: "opencode", label: "OpenCode" },
  { id: "pi", label: "Pi" },
  { id: "gemini", label: "Gemini CLI" },
  { id: "antigravity", label: "Antigravity" },
];

const CLAUDE_MODELS: readonly SettingsOption[] = [
  { id: "claude-fable-5-2", label: "Claude Fable 5.2" },
  { id: "claude-opus-5-5", label: "Claude Opus 5.5" },
  { id: "claude-sonnet-5-5", label: "Claude Sonnet 5.5" },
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
): SettingsValue {
  return { kind: "choice", chosen, options, blank };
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
    row(
      "commands_alone",
      say("안전한 명령 바로 실행", "Auto-run safe commands"),
      {
        kind: "toggle",
        on: kept["commands_alone"] === "on",
      },
    ),
  ];
}

function runnersOf(kept: KeptSettings): readonly string[] {
  return (kept["runners"] ?? "").split(" ").filter((id) => id !== "");
}

function apiRows(
  ids: string,
  local: string,
  kept: KeptSettings,
  say: Say,
): readonly SettingsRow[] {
  const by = kept[`${ids}:by`] ?? "local";
  const first = row(
    `${ids}:by`,
    say("실행 위치", "Runs on"),
    choice(by, [
      { id: "local", label: say("이 PC에서", "On this PC") },
      { id: "api", label: say("OpenAI 호환", "OpenAI compatible") },
    ]),
  );
  const model = say("모델", "Model");
  if (by === "local") {
    return [first, row(`${ids}:model`, model, shown(local))];
  }
  return [
    first,
    row(
      `${ids}:base_url`,
      say("API 주소", "API address"),
      text(kept[`${ids}:base_url`] ?? "", TYPED_LONGEST, "https://"),
    ),
    row(`${ids}:model`, model, text(kept[`${ids}:model`] ?? "", TYPED_LONGEST)),
    row(`${ids}:api_key`, say("API 키", "API key"), {
      kind: "secret",
      set: (kept[`${ids}:api_key`] ?? "") !== "",
    }),
  ];
}

function chatRows(kept: KeptSettings, say: Say): readonly SettingsRow[] {
  const kinds = runnersOf(kept).map((id) => kept[`kind:${id}`]);
  const agents = KINDS.filter((kind) => kinds.includes(kind.id));
  const by = kept["chat_by"] ?? "";
  const first =
    agents.length === 0
      ? []
      : [
          row(
            "chat_by",
            say("대화 담당", "Conversation by"),
            choice(by, [
              { id: "", label: say("API 모델", "API model") },
              ...agents,
            ]),
          ),
        ];
  if (by !== "") {
    return first;
  }
  const provider = kept["provider"] ?? "anthropic";
  const claude = provider === "anthropic";
  const models = claude ? CLAUDE_MODELS : SERVED;
  const choose = say("모델을 골라 주세요", "Choose a model");
  const usual = say("기본", "Default");
  return [
    ...first,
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
      say("API 주소", "API address"),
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
        kept["chat_model"] ?? (claude ? "claude-sonnet-5-5" : ""),
        models,
        choose,
      ),
    ),
    row(
      "summary_model",
      say("요약 모델", "Summary model"),
      choice(
        kept["summary_model"] ?? (claude ? "claude-haiku-5-5" : ""),
        claude
          ? models
          : [
              { id: "", label: say("대화 모델과 같게", "Same as chat model") },
              ...models,
            ],
        choose,
      ),
    ),
    row("api_key", say("API 키", "API key"), {
      kind: "secret",
      set: (kept["api_key"] ?? "") !== "",
    }),
    ...(claude
      ? [
          row(
            "effort",
            say("생각하는 정도", "Thinking effort"),
            choice(kept["effort"] ?? "", [
              { id: "low", label: say("낮음", "Low") },
              { id: "medium", label: say("보통", "Medium") },
              { id: "", label: say("높음", "High") },
              { id: "xhigh", label: say("아주 높음", "Extra high") },
              { id: "max", label: say("최대", "Max") },
            ]),
          ),
        ]
      : []),
    row(
      "context_window",
      say("문맥 크기", "Context window"),
      digits(kept["context_window"] ?? "", usual),
    ),
    row(
      "max_tokens",
      say("답 길이 한도", "Reply limit"),
      digits(kept["max_tokens"] ?? "", usual),
    ),
  ];
}

function runnerRows(
  id: string,
  kept: KeptSettings,
  say: Say,
): readonly SettingsRow[] {
  const kind = kept[`kind:${id}`] ?? "";
  const accounts = kind === "claude-code" || kind === "codex";
  const signing = kept["signing"] === id;
  const name = kept[`name:${id}`] ?? "";
  const act = { kind: "action", removes: false } as const;
  return grouped(name, [
    {
      ...row(`name:${id}`, say("이름", "Name"), text(name, NAME_LONGEST)),
      under: accounts
        ? say("로그인했어요 (2.1.0)", "Signed in (2.1.0)")
        : say("설치돼 있어요 (1.4.2)", "Installed (1.4.2)"),
    },
    row(
      `model:${id}`,
      say("모델", "Model"),
      choice(kept[`model:${id}`] ?? "", [
        { id: "", label: say("기본 모델", "Default model") },
        { id: "opus", label: "Opus 5.5" },
        { id: "sonnet", label: "Sonnet 5.5" },
      ]),
    ),
    ...(accounts
      ? [
          row(
            `account:${id}`,
            say("계정", "Account"),
            choice(kept[`account:${id}`] ?? "", [
              { id: "", label: say("기본 로그인", "Default login") },
              { id: "a1", label: "mina@example.com" },
            ]),
          ),
        ]
      : []),
    ...(accounts && !signing
      ? [row(`add_account:${id}`, say("계정 추가", "Add account"), act)]
      : []),
    ...(accounts && signing
      ? [
          row(
            `page:${id}`,
            say(
              "브라우저에서 로그인을 마쳐 주세요",
              "Finish signing in in your browser",
            ),
            {
              kind: "link",
              text: "",
              url: "https://claude.example.com/login",
            },
          ),
          row(
            `code:${id}`,
            say("브라우저에 나온 코드", "the code the browser shows"),
            text("", TYPED_LONGEST),
          ),
          row(`cancel:${id}`, say("취소", "Cancel"), act),
        ]
      : []),
    row(`remove:${id}`, say("실행기 지우기", "Remove runner"), {
      kind: "action",
      removes: true,
    }),
  ]);
}

function connectorRows(kept: KeptSettings, say: Say): readonly SettingsRow[] {
  return [
    row("telegram", "Telegram", shown(say("연결돼 있어요", "Connected"))),
    {
      ...row(
        "ask:notion",
        "notion",
        choice(kept["ask:notion"] ?? "", [
          { id: "never", label: say("안 물어요", "Never ask") },
          { id: "changes", label: say("바꿀 때만", "Only for changes") },
          { id: "every", label: say("매번", "Every time") },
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
            text: say("변경점", "What's new"),
            url: `https://example.com/releases/${SAMPLE_NEWER}`,
          }),
        ]),
    row("license", say("라이선스", "License"), shown("MIT OR Apache-2.0")),
    row("source", say("소스 코드", "Source code"), {
      kind: "link",
      text: "example.com/dotori",
      url: "https://example.com/dotori",
    }),
    row("issues", say("문제 알리기", "Report a problem"), {
      kind: "link",
      text: "GitHub",
      url: "https://example.com/dotori/issues",
    }),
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
          apiRows("search", "KURE v1", kept, say),
        ),
        ...grouped(
          say("받아쓰기", "Dictation"),
          apiRows("dictation", "SenseVoice Small", kept, say),
        ),
      ];
    case "sub_sessions":
      return [
        ...runnersOf(kept).flatMap((id) => runnerRows(id, kept, say)),
        ...grouped(say("새 실행기", "New runner"), [
          row("add", say("실행기 추가", "Add runner"), choice("", KINDS)),
        ]),
      ];
    case "connectors":
      return bare ? [] : connectorRows(kept, say);
    case "vault":
      return bare ? [] : [row("bank", "bank", shown("bank.example.com"))];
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
    ko: "아직 금고에 맡긴 것이 없어요",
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

const NAMES: readonly string[] = ["assistant", "pc", "name"];

export function settingsRefusal(id: string, value: string): string | null {
  const instructions = id === "instructions";
  const longest = instructions ? INSTRUCTIONS_LONGEST : NAME_LONGEST;
  const limited = instructions || NAMES.includes(id.split(":")[0] ?? "");
  if (!limited || value.trim().length <= longest) {
    return null;
  }
  return instructions
    ? `지침은 ${String(longest)}자까지 적을 수 있어요`
    : `이름은 ${String(longest)}자까지 쓸 수 있어요`;
}

export function settingChanged(
  kept: KeptSettings,
  id: string,
  value: string,
): KeptSettings {
  const [field = "", runner = ""] = id.split(":");
  const runners = runnersOf(kept);
  if (id === "add") {
    const added = `r${String(runners.length + 1)}`;
    const kind = KINDS.find((each) => each.id === value);
    return {
      ...kept,
      runners: [...runners, added].join(" "),
      [`kind:${added}`]: value,
      [`name:${added}`]: kind?.label ?? value,
    };
  }
  if (field === "remove") {
    return {
      ...kept,
      runners: runners.filter((each) => each !== runner).join(" "),
    };
  }
  if (field === "add_account") {
    return { ...kept, signing: runner };
  }
  if (field === "cancel") {
    return { ...kept, signing: "" };
  }
  if (field === "code") {
    return { ...kept, signing: "", [`account:${runner}`]: "a1" };
  }
  return { ...kept, [id]: value.trim() };
}
