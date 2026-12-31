import type { Runner, RunnerForm, SettingsOption, SettingsRow } from "./link";

export type SampleRunners = {
  readonly items: readonly Runner[];
  readonly form: RunnerForm | null;
};

const KINDS: readonly SettingsOption[] = [
  { id: "claude-code", label: "Claude Code", about: "Anthropic" },
  { id: "codex", label: "Codex", about: "OpenAI" },
  { id: "opencode", label: "OpenCode", about: "OpenCode" },
];

const MODELS: readonly SettingsOption[] = [
  { id: "", label: "기본 모델" },
  { id: "sonnet", label: "Sonnet" },
  { id: "opus", label: "Opus" },
];

export const SAMPLE_RUNNERS: SampleRunners = {
  items: [
    {
      id: "one",
      kind: "claude-code",
      label: "Claude",
      model: "Sonnet",
      account: "reader@example.com",
      state: { text: "로그인됨 · 2.1.0", tone: "quiet" },
    },
    {
      id: "two",
      kind: "codex",
      label: "Codex",
      model: null,
      account: "",
      state: null,
    },
  ],
  form: null,
};

export const SAMPLE_NO_RUNNERS: SampleRunners = { items: [], form: null };

function opened({ items }: SampleRunners, value: string): RunnerForm {
  const known = items.find((item) => item.id === value);
  const kind = known?.kind ?? value.replace("new:", "");
  const agent = KINDS.find((each) => each.id === kind);
  return {
    id: known?.id ?? "",
    kind,
    label: known?.label ?? agent?.label ?? "",
    model: "",
    models: MODELS,
    accounts:
      kind === "opencode"
        ? null
        : [
            {
              id: "",
              name: "reader@example.com",
              chosen: true,
              state: { text: "사용 중", tone: "quiet" },
            },
            {
              id: "work",
              name: "writer@example.com",
              chosen: false,
              state: { text: "로그인이 필요해요", tone: "warn" },
            },
          ],
    skips: kind === "opencode" ? null : false,
    login: null,
    note: null,
  };
}

function kept(items: readonly Runner[], form: RunnerForm): readonly Runner[] {
  const known = items.find((item) => item.id === form.id);
  const item: Runner = {
    id: known?.id ?? `runner-${String(items.length)}`,
    kind: form.kind,
    label: form.label,
    model: MODELS.find((model) => model.id === form.model)?.label ?? form.model,
    account: form.accounts?.find((account) => account.chosen)?.name ?? "",
    state: { text: "로그인됨", tone: "quiet" },
  };
  return known === undefined
    ? [...items, item]
    : items.map((each) => (each === known ? item : each));
}

function filledIn(form: RunnerForm, row: string, value: string): RunnerForm {
  switch (row) {
    case "name":
      return { ...form, label: value };
    case "model":
      return { ...form, model: value };
    case "skip":
      return { ...form, skips: value === "on" };
    case "account":
      return {
        ...form,
        login: null,
        accounts:
          form.accounts?.map((account) => ({
            ...account,
            chosen: account.id === value,
          })) ?? null,
      };
    case "forget":
      return {
        ...form,
        accounts: form.accounts?.filter(({ id }) => id !== value) ?? null,
      };
    case "login":
      return {
        ...form,
        login: {
          said: "브라우저에서 로그인해 주세요",
          url: "https://login.example/device",
          shown: "login.example/device",
          code: form.kind === "codex" ? "ABCD-1234" : "",
          takesCode: form.kind === "claude-code",
        },
      };
    case "code":
    case "cancel":
      return { ...form, login: null };
    default:
      return form;
  }
}

export function runnersAfter(
  now: SampleRunners,
  row: string,
  value: string,
): SampleRunners {
  if (row === "open") {
    return { ...now, form: opened(now, value) };
  }
  if (row === "remove") {
    return { ...now, items: now.items.filter(({ id }) => id !== value) };
  }
  if (now.form === null) {
    return now;
  }
  if (row === "save") {
    return { items: kept(now.items, now.form), form: null };
  }
  return row === "close"
    ? { ...now, form: null }
    : { ...now, form: filledIn(now.form, row, value) };
}

export function runnersRow({ items, form }: SampleRunners): SettingsRow {
  return {
    id: "runners",
    label: "",
    under: null,
    group: "",
    value: { kind: "runners", items, kinds: KINDS, form },
  };
}
