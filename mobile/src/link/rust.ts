import { screenSaid } from "../browser/screen";
import { once } from "../once";
import { blocksOf } from "./blocks";
import {
  type AskedPage,
  ROUTINE,
  TOPIC,
  type AddConnectorInput,
  type Ask,
  AskPart,
  AskRow,
  Block,
  Came,
  Carried,
  type ChangeConnectorInput,
  type ConnectorField,
  type ConnectorItem,
  type ConnectorList,
  type ConnectorLogin,
  type ConnectorNote,
  type ConnectorPreset,
  type ConnectorStatus,
  type Piece,
  type ConnectorTone,
  type LoginStep,
  type Outcome,
  Failure,
  Finds,
  Glance,
  Glimpse,
  FormAsk,
  FormField,
  Hinted,
  Job,
  JobRan,
  JobEnd,
  JobLimit,
  JobNow,
  JobStep,
  KnownPc,
  Line,
  Link,
  LinkEvent,
  Note,
  Output,
  PastRun,
  Persona,
  Preview,
  Quote,
  Room,
  Seat,
  RoutineList,
  SentFile,
  Counted,
  Dress,
  DressRow,
  FactPage,
  FactRow,
  Figure,
  HeadingName,
  MemoryList,
  MemoryPart,
  type DeviceInvite,
  type DeviceLink,
  type LinkedDevice,
  type Runner,
  type RunnerForm,
  type RunnerLogin,
  type RunnerNote,
  type SettingsOption,
  SettingsPage,
  SettingsPart,
  SettingsValue,
  ThemeSide,
  Toward,
  UsageReport,
  UsageSpan,
  SiteIcon,
  SkillList,
  SkillPage,
  Thread,
  Tone,
  TopicInfo,
  Speaker,
  Undo,
  VaultField,
  VaultItem,
  VaultList,
  VaultNote,
  retold,
} from "./link";
import type { JoinFailure, Pairing } from "./pairing";
import {
  NO_SHELF,
  sealedDrawer,
  shelfOver,
  type Drawer,
  type Shelf,
} from "./shelf";
import {
  DEVICE,
  deviceOf,
  PC,
  pcsOf,
  SEAL,
  sealOf,
  SHELF,
  type Vault,
} from "./vault";

export type WindowLine = {
  readonly say: (line: string) => boolean;
  readonly next: () => Promise<string | undefined>;
  readonly close: () => void;
  readonly address: () => string;
};

const SPEAKERS: ReadonlyMap<unknown, Speaker> = new Map([
  ["owner", "owner"],
  ["reply", "assistant"],
]);

const QUOTED: ReadonlyMap<unknown, Speaker> = new Map([
  ["owner", "owner"],
  ["dotori", "assistant"],
]);

const QUOTING: Readonly<Record<Speaker, string>> = {
  owner: "owner",
  assistant: "dotori",
};

function field(said: object, name: string): unknown {
  return name in said ? Reflect.get(said, name) : null;
}

function time(at: unknown): number {
  return typeof at === "number" && Number.isFinite(at) ? at : 0;
}

function heardQuote(quote: unknown): Quote | null {
  if (typeof quote !== "object" || quote === null) {
    return null;
  }
  const by = QUOTED.get(field(quote, "by"));
  const text = field(quote, "text");
  if (by === undefined || typeof text !== "string") {
    return null;
  }
  return { by, text, at: time(field(quote, "at")) };
}

function nameOf(path: string): string {
  return path.split(/[\\/]/).at(-1) ?? path;
}

function filesOf(files: unknown): SentFile[] {
  return Array.isArray(files)
    ? files
        .filter((file) => typeof file === "string")
        .map((path) => ({ id: path, name: nameOf(path) }))
    : [];
}

function parsed(heard: string): object | null {
  const said: unknown = JSON.parse(heard);
  return typeof said === "object" && said !== null ? said : null;
}

function cardId(said: object): number | null {
  const id = field(said, "id");
  return typeof id === "number" && Number.isSafeInteger(id) ? id : null;
}

const ASK_PARTS: ReadonlyMap<unknown, AskPart> = new Map(
  (
    ["tool", "lead", "name", "code_name", "about", "paths", "records"] as const
  ).map((part) => [part, part]),
);

function rowOf(row: unknown, index: number): AskRow | null {
  if (typeof row !== "object" || row === null) {
    return null;
  }
  const label = field(row, "label");
  const value = field(row, "value");
  const part = ASK_PARTS.get(field(row, "part"));
  return typeof label === "string" && typeof value === "string"
    ? {
        id: `${String(index)}:${label}`,
        label,
        value,
        code: field(row, "code") === true,
        ...(part === undefined ? {} : { part }),
      }
    : null;
}

function askOf(said: object): Ask | null {
  const id = cardId(said);
  const face = field(said, "face");
  if (id === null || typeof face !== "object" || face === null) {
    return null;
  }
  const title = field(face, "title");
  const settled = field(face, "settled");
  const pc = field(face, "pc");
  const rows = field(face, "rows");
  if (typeof title !== "string" || !Array.isArray(rows)) {
    return null;
  }
  const read = rows.map(rowOf);
  if (read.includes(null)) {
    return null;
  }
  return {
    id,
    title,
    settled: typeof settled === "string" ? settled : title,
    rows: read.filter((row) => row !== null),
    cut: field(face, "cut") === true,
    answerable: field(face, "answerable") !== false,
    pc: typeof pc === "string" ? pc : null,
    ...atOf(said),
  };
}

function atOf(said: object): { readonly at?: number } {
  const at = field(said, "at");
  return typeof at === "number" && at > 0 ? { at } : {};
}

const TONES: ReadonlyMap<unknown, Tone> = new Map([
  ["quiet", "quiet"],
  ["warn", "warn"],
  ["danger", "danger"],
]);

function noteOf(note: unknown): Note | null {
  if (typeof note !== "object" || note === null) {
    return null;
  }
  const text = field(note, "text");
  const tone = TONES.get(field(note, "tone"));
  return typeof text === "string" && tone !== undefined ? { text, tone } : null;
}

function outputOf(output: unknown, index: number): Output | null {
  if (typeof output !== "object" || output === null) {
    return null;
  }
  const label = field(output, "label");
  const text = field(output, "text");
  return typeof label === "string" && typeof text === "string"
    ? { id: `${String(index)}:${label}`, label, text }
    : null;
}

function cameOf(face: unknown, read: Read): Came | null {
  if (typeof face !== "object" || face === null) {
    return null;
  }
  const body = field(face, "body");
  const said = typeof body === "string" ? body.trim() : "";
  const outputs = field(face, "outputs");
  const told = Array.isArray(outputs) ? outputs.map(outputOf) : [];
  const drawn = once(() => (said === "" ? [] : read(said)));
  const came: Came = {
    note: noteOf(field(face, "note")),
    said,
    get body() {
      return drawn();
    },
    outputs: told.filter((output) => output !== null),
  };
  const empty = came.note === null && said === "" && came.outputs.length === 0;
  return empty ? null : came;
}

function cardEvent(said: object, read: Read): LinkEvent | null {
  const kind = field(said, "kind");
  if (kind === "ask") {
    const ask = askOf(said);
    return ask === null ? null : { kind: "ask", ask };
  }
  const id = cardId(said);
  if (id === null) {
    return null;
  }
  if (kind === "decided") {
    return { kind: "decided", id, ok: field(said, "ok") === true };
  }
  if (kind === "lapsed") {
    return { kind: "lapsed", id };
  }
  return kind === "ran"
    ? { kind: "ran", id, came: cameOf(field(said, "face"), read) }
    : null;
}

const FAILURES_HEARD: ReadonlyMap<unknown, Failure> = new Map([
  ["key", "key"],
  ["missing", "missing"],
  ["busy", "busy"],
  ["unreachable", "unreachable"],
  ["unfinished", "unfinished"],
  ["other", "other"],
]);

function failedOf(said: object): LinkEvent {
  const detail = field(said, "detail");
  return {
    kind: "failed",
    failure:
      field(said, "cause") === "no_agent"
        ? "no_agent"
        : (FAILURES_HEARD.get(field(said, "failure")) ?? "other"),
    detail: typeof detail === "string" ? detail : "",
    ...atOf(said),
  };
}

function formFieldOf(entry: unknown): FormField | null {
  if (typeof entry !== "object" || entry === null) {
    return null;
  }
  const name = field(entry, "name");
  const label = field(entry, "label");
  return typeof name === "string" && typeof label === "string"
    ? { id: name, label, hidden: field(entry, "hidden") === true }
    : null;
}

function strings(value: unknown): string[] | null {
  return Array.isArray(value) && value.every((one) => typeof one === "string")
    ? value
    : null;
}

function formOf(said: object): FormAsk | null {
  const id = cardId(said);
  const face = field(said, "face");
  if (id === null || typeof face !== "object" || face === null) {
    return null;
  }
  const title = field(face, "title");
  const keep = field(face, "keep");
  const later = field(face, "later");
  const lines = strings(field(face, "lines"));
  const listed = field(face, "fields");
  const fields = Array.isArray(listed) ? listed.map(formFieldOf) : null;
  if (
    typeof title !== "string" ||
    typeof keep !== "string" ||
    typeof later !== "string" ||
    lines === null ||
    fields === null ||
    fields.includes(null)
  ) {
    return null;
  }
  return {
    id,
    title,
    lines,
    fields: fields.filter((one) => one !== null),
    keep,
    later,
    onPc: field(face, "on_pc") === true,
    ...(field(face, "connector") === true ? { connector: true } : {}),
  };
}

function formEvent(said: object): LinkEvent | null {
  if (field(said, "kind") === "form") {
    const form = formOf(said);
    return form === null ? null : { kind: "form", form };
  }
  const id = cardId(said);
  const told = field(said, "said");
  return id === null
    ? null
    : { kind: "formClosed", id, said: typeof told === "string" ? told : "" };
}

const FORMS: ReadonlySet<unknown> = new Set(["form", "form_closed"]);

const CARDS: ReadonlySet<unknown> = new Set([
  "ask",
  "decided",
  "lapsed",
  "ran",
]);

export type Read = (
  text: string,
  speaker?: Line["speaker"],
) => readonly Block[];

const DECISION = "decision";
const DELIVERY = /^<routine_delivery>([a-z]+)<\/routine_delivery>\n?/;

function threadOf(thread: unknown): Thread | null {
  if (typeof thread !== "object" || thread === null) {
    return null;
  }
  const title = field(thread, "title");
  return field(thread, "kind") === "titled" && typeof title === "string"
    ? { kind: "titled", title }
    : { kind: "untitled" };
}

export function roomOf(room: unknown): Room | null {
  if (typeof room !== "object" || room === null) {
    return null;
  }
  if (field(room, "kind") === "direct") {
    return { kind: "direct" };
  }
  const name = field(room, "name");
  const group = field(room, "group");
  return typeof name === "string"
    ? {
        kind: "shared",
        group: typeof group === "string" ? group : null,
        name,
        thread: threadOf(field(room, "thread")),
      }
    : null;
}

function outcomeOf(came: unknown): Outcome | null {
  if (typeof came !== "object" || came === null) {
    return null;
  }
  const card = field(came, "card");
  return {
    said: wordOf(came, "said"),
    under: wordOf(came, "under"),
    card: typeof card === "number" ? card : null,
    connector: field(came, "connector") === true,
  };
}

function isHiddenTurn(said: object): boolean {
  if (field(said, "kind") !== "traffic") {
    return false;
  }
  const channel = field(said, "channel");
  const place = field(said, "place");
  const who = field(said, "who");
  const text = field(said, "text");
  if (
    typeof channel !== "string" ||
    typeof place !== "string" ||
    typeof who !== "string" ||
    typeof text !== "string"
  ) {
    return false;
  }
  return (
    channel === DECISION ||
    (channel === ROUTINE && who !== "dotori") ||
    (channel === TOPIC && place.startsWith("reply:") && who !== "dotori")
  );
}

function elsewhereOf(said: object, id: string, read: Read): Line | null {
  const channel = field(said, "channel");
  const place = field(said, "place");
  const who = field(said, "who");
  const text = field(said, "text");
  if (
    typeof channel !== "string" ||
    typeof place !== "string" ||
    typeof who !== "string" ||
    typeof text !== "string" ||
    isHiddenTurn(said)
  ) {
    return null;
  }
  const tagged = channel === ROUTINE ? DELIVERY.exec(text) : null;
  const told = tagged === null ? text : text.slice(tagged[0].length);
  const deliver = tagged?.[1] ?? null;
  const drawn = once(() =>
    read(told, who === "dotori" ? "assistant" : "owner"),
  );
  const label =
    channel === TOPIC && who !== "dotori" && who.startsWith("topic:")
      ? who.slice("topic:".length)
      : undefined;
  return {
    id,
    speaker: who === "dotori" ? "assistant" : "owner",
    origin: {
      channel,
      place,
      alsoTo: deliver === null || deliver === "chat" ? null : deliver,
      ...(label !== undefined && label !== "" ? { label } : {}),
    },
    text: told,
    files: filesOf(field(said, "files")),
    get blocks() {
      return drawn();
    },
    at: time(field(said, "at")),
    quote: null,
  };
}

export function heardLine(heard: string, id: string, read: Read): Line | null {
  const said = parsed(heard);
  return said === null ? null : lineOf(said, id, read);
}

function lineOf(said: object, id: string, read: Read): Line | null {
  if (field(said, "kind") === "traffic") {
    return elsewhereOf(said, id, read);
  }
  const speaker = SPEAKERS.get(field(said, "kind"));
  const text = field(said, "text");
  if (speaker === undefined || typeof text !== "string") {
    return null;
  }
  const drawn = once(() => read(text, speaker));
  return {
    id,
    speaker,
    origin: null,
    text,
    files: filesOf(field(said, "files")),
    get blocks() {
      return drawn();
    },
    at: time(field(said, "at")),
    quote: heardQuote(field(said, "quote")),
  };
}

const ELSEWHERE: ReadonlySet<LinkEvent["kind"]> = new Set([
  "line",
  "ask",
  "decided",
  "lapsed",
  "ran",
  "form",
  "formClosed",
  "outcome",
  "failed",
  "retried",
]);

function fromEvent(said: object, id: string, read: Read): LinkEvent | null {
  const topic = field(said, "topic");
  const name = field(said, "name");
  const line = field(said, "line");
  if (
    typeof topic !== "string" ||
    typeof name !== "string" ||
    typeof line !== "object" ||
    line === null
  ) {
    return null;
  }
  const event = eventOf(line, id, read);
  return event !== null && ELSEWHERE.has(event.kind)
    ? { kind: "from", from: { topic, name }, event }
    : null;
}

function personaOf(persona: unknown): Persona | null {
  if (typeof persona !== "object" || persona === null) {
    return null;
  }
  const [name, kind, texture, body, top] = [
    "name",
    "kind",
    "texture",
    "body",
    "top",
  ].map((key) => field(persona, key));
  return typeof name === "string" &&
    typeof kind === "string" &&
    typeof texture === "string" &&
    typeof body === "string" &&
    typeof top === "string"
    ? {
        name,
        language: wordOf(persona, "language"),
        kind,
        texture,
        body,
        top,
        theme: wordOf(persona, "theme"),
        look: wordOf(persona, "look"),
      }
    : null;
}

export function previewOf(preview: unknown): Preview | null {
  if (typeof preview !== "object" || preview === null) {
    return null;
  }
  const tag = field(preview, "tag");
  const title = field(preview, "title");
  const body = field(preview, "body");
  return typeof tag === "string" &&
    typeof title === "string" &&
    typeof body === "string"
    ? { tag, title, body }
    : null;
}

function limitOf(limit: unknown): JobLimit | null {
  if (typeof limit !== "object" || limit === null) {
    return null;
  }
  const resets = time(field(limit, "resets"));
  return { resets: resets > 0 ? resets : null };
}

function endOf(ended: unknown): JobEnd | null {
  return typeof ended === "object" && ended !== null
    ? {
        at: time(field(ended, "at")),
        finished: field(ended, "finished") === true,
        stopped: field(ended, "stopped") === true,
        noModel: field(ended, "no_model") === true,
        limit: limitOf(field(ended, "limit")),
      }
    : null;
}

function ranOf(ran: unknown): JobRan | null {
  if (typeof ran !== "object" || ran === null) {
    return null;
  }
  const pc = field(ran, "pc");
  const agent = field(ran, "agent");
  const provider = field(ran, "provider");
  const model = field(ran, "model");
  return typeof pc === "string" &&
    typeof agent === "string" &&
    typeof provider === "string"
    ? { pc, agent, provider, model: typeof model === "string" ? model : null }
    : null;
}

function jobOf(said: object): Job | null {
  const id = field(said, "id");
  const title = field(said, "title");
  const brief = field(said, "brief");
  return typeof id === "string" && id !== "" && typeof title === "string"
    ? {
        id,
        title,
        brief: typeof brief === "string" ? brief.trim() : "",
        at: time(field(said, "at")),
        ended: endOf(field(said, "ended")),
        ran: ranOf(field(said, "ran")),
      }
    : null;
}

function stepOf(step: unknown, index: number): JobStep | null {
  if (typeof step !== "object" || step === null) {
    return null;
  }
  const said = field(step, "said");
  return typeof said === "string"
    ? { id: String(index), at: time(field(step, "at")), said }
    : null;
}

function jobNowOf(now: unknown): JobNow | null {
  if (typeof now !== "object" || now === null) {
    return null;
  }
  const id = field(now, "id");
  const steps = field(now, "steps");
  const count = field(now, "count");
  if (typeof id !== "string" || id === "") {
    return null;
  }
  const read = (Array.isArray(steps) ? steps : [])
    .map(stepOf)
    .filter((step) => step !== null);
  const first =
    typeof count === "number" && Number.isSafeInteger(count)
      ? Math.max(count, read.length) - read.length
      : 0;
  return {
    id,
    started: time(field(now, "started")),
    steps: read.map((step, index) => ({
      ...step,
      id: String(first + index),
    })),
    count: first + read.length,
    ended: endOf(field(now, "ended")),
    ran: ranOf(field(now, "ran")),
    ...(field(now, "away") === true ? { away: true } : {}),
  };
}

function knownPcOf(said: unknown): readonly KnownPc[] {
  if (typeof said !== "object" || said === null) {
    return [];
  }
  const key = wordOf(said, "key");
  const address: unknown = field(said, "address");
  return key === ""
    ? []
    : [
        {
          key,
          name: wordOf(said, "name"),
          address: typeof address === "string" ? address : null,
        },
      ];
}

export function heardEvent(
  heard: string,
  id: string,
  read: Read,
): LinkEvent | null {
  const said = parsed(heard);
  return said === null ? null : eventOf(said, id, read);
}

function eventOf(said: object, id: string, read: Read): LinkEvent | null {
  if (field(said, "kind") === "from") {
    return fromEvent(said, id, read);
  }
  if (field(said, "kind") === "again") {
    return { kind: "again" };
  }
  if (field(said, "kind") === "live") {
    const at = field(said, "at");
    return { kind: "live", at: typeof at === "number" && at > 0 ? at : null };
  }
  if (field(said, "kind") === "working") {
    return { kind: "working", busy: field(said, "busy") === true };
  }
  if (field(said, "kind") === "topics") {
    return {
      kind: "topics",
      list: topicsOf(said),
      defaultUnread: field(said, "default_unread") === true,
      arranges: field(said, "arranges") === true,
      instructs: field(said, "instructs") === true,
      defaultInstructions: wordOrNull(said, "default_instructions") ?? "",
    };
  }
  if (field(said, "kind") === "topic") {
    return { kind: "topic", topic: wordOrNull(said, "topic") };
  }
  if (field(said, "kind") === "model_failed") {
    return failedOf(said);
  }
  if (field(said, "kind") === "retried") {
    return { kind: "retried" };
  }
  if (field(said, "kind") === "screen") {
    const line = field(said, "line");
    const screen = typeof line === "string" ? screenSaid(line) : null;
    return screen === null ? null : { kind: "screen", said: screen };
  }
  if (field(said, "kind") === "skills_listed") {
    return { kind: "skills", list: skillListOf(field(said, "list")) };
  }
  if (field(said, "kind") === "vault_listed") {
    return { kind: "vault", list: vaultListOf(field(said, "list")) };
  }
  if (field(said, "kind") === "connectors_listed") {
    return { kind: "connectors", list: connectorListOf(field(said, "list")) };
  }
  if (field(said, "kind") === "site_icons") {
    return { kind: "siteIcons", icons: siteIconsOf(said) };
  }
  if (field(said, "kind") === "skill_shown") {
    const name = field(said, "name");
    return typeof said === "object" && said !== null && typeof name === "string"
      ? {
          kind: "skill",
          name,
          skill: skillPageOf(field(said, "skill"), read),
          changed: field(said, "changed") === true,
          refused: wordOrNull(said, "refused"),
        }
      : null;
  }
  if (field(said, "kind") === "memory_listed") {
    return { kind: "memory", list: memoryListOf(field(said, "list")) };
  }
  if (field(said, "kind") === "fact_shown") {
    const id = field(said, "id");
    return typeof id === "string"
      ? { kind: "fact", id, fact: factPageOf(field(said, "fact")) }
      : null;
  }
  if (field(said, "kind") === "pcs") {
    const pcs: unknown = field(said, "pcs");
    const gone: unknown = field(said, "gone");
    return {
      kind: "pcs",
      pcs: Array.isArray(pcs) ? pcs.flatMap(knownPcOf) : [],
      gone: Array.isArray(gone)
        ? gone.filter((key): key is string => typeof key === "string")
        : [],
    };
  }
  if (field(said, "kind") === "taken") {
    return { kind: "taken", id: wordOf(said, "id") };
  }
  if (field(said, "kind") === "file_piece") {
    const data = field(said, "data");
    return {
      kind: "piece",
      path: wordOf(said, "path"),
      at: countOf(field(said, "at")),
      size: countOf(field(said, "size")),
      modified: countOf(field(said, "modified_ms")),
      data: typeof data === "string" ? data : null,
    };
  }
  if (field(said, "kind") === "kept") {
    const files: unknown = field(said, "files");
    return Array.isArray(files)
      ? {
          kind: "kept",
          files: files.flatMap((file: unknown) => {
            if (typeof file !== "object" || file === null) {
              return [];
            }
            const [id, path] = [field(file, "id"), field(file, "path")];
            return typeof id === "string" && typeof path === "string"
              ? [{ id, path }]
              : [];
          }),
        }
      : null;
  }
  if (field(said, "kind") === "persona") {
    const persona = personaOf(field(said, "persona"));
    return persona === null ? null : { kind: "persona", persona };
  }
  if (field(said, "kind") === "settings_shown") {
    return { kind: "settings", page: settingsPageOf(field(said, "page")) };
  }
  if (field(said, "kind") === "unanswered") {
    const page = askedPageOf(said);
    return page === null ? null : { kind: "unanswered", page };
  }
  if (field(said, "kind") === "usage_shown") {
    return { kind: "usage", usage: usageOf(field(said, "usage")) };
  }
  if (field(said, "kind") === "glanced") {
    return { kind: "glance", glance: glanceOf(field(said, "glance")) };
  }
  if (field(said, "kind") === "found") {
    const query = field(said, "query");
    return typeof query === "string"
      ? {
          kind: "found",
          query,
          before: wordOrNull(said, "before"),
          found: findsOf(field(said, "found")),
        }
      : null;
  }
  if (field(said, "kind") === "past_shown") {
    const at = field(said, "id");
    const toward = TOWARDS.get(field(said, "toward"));
    return typeof at === "string" && toward !== undefined
      ? { kind: "past", id: at, toward, run: runOf(field(said, "run"), read) }
      : null;
  }
  if (field(said, "kind") === "routines_listed") {
    return { kind: "routines", list: routineListOf(field(said, "list")) };
  }
  if (field(said, "kind") === "screen_down") {
    return { kind: "screenDown" };
  }
  if (field(said, "kind") === "notice") {
    const preview = previewOf(field(said, "preview"));
    return preview === null ? null : { kind: "notice", preview };
  }
  if (field(said, "kind") === "notice_gone") {
    const tag = field(said, "tag");
    return typeof tag === "string" ? { kind: "noticeGone", tag } : null;
  }
  if (field(said, "kind") === "notices_gone") {
    return { kind: "noticesGone" };
  }
  if (field(said, "kind") === "job") {
    const job = jobOf(said);
    return job === null ? null : { kind: "job", job };
  }
  if (field(said, "kind") === "job_now") {
    const now = jobNowOf(field(said, "now"));
    return now === null ? null : { kind: "jobNow", now };
  }
  if (field(said, "kind") === "job_stop_failed") {
    const id = field(said, "id");
    return typeof id === "string" && id !== ""
      ? { kind: "jobStopFailed", id }
      : null;
  }
  if (field(said, "kind") === "named") {
    const channel = field(said, "channel");
    const place = field(said, "place");
    return typeof channel === "string" && typeof place === "string"
      ? { kind: "named", channel, place, room: roomOf(field(said, "room")) }
      : null;
  }
  if (FORMS.has(field(said, "kind"))) {
    return formEvent(said);
  }
  if (CARDS.has(field(said, "kind"))) {
    return cardEvent(said, read);
  }
  if (isHiddenTurn(said)) {
    const outcome = outcomeOf(field(said, "came"));
    return outcome === null ? { kind: "turn" } : { kind: "outcome", outcome };
  }
  const line = lineOf(said, id, read);
  return line === null ? null : { kind: "line", line };
}

export function sayLine(
  text: string,
  quote: Quote | null,
  carried: readonly Carried[] = [],
  id: string | null = null,
  topic: string | null = null,
): string {
  return JSON.stringify({
    kind: "say",
    text,
    ...(id === null ? {} : { id }),
    ...(carried.length === 0 ? {} : { carried }),
    ...(quote === null
      ? {}
      : {
          quote: {
            by: QUOTING[quote.by],
            text: quote.text,
            at: quote.at,
            ...(quote.saidIn === undefined ? {} : { said_in: quote.saidIn }),
          },
        }),
    ...(topic === null ? {} : { topic }),
  });
}

export const RETRY = JSON.stringify({ kind: "retry" });

export function retryLine(topic: string | null = null): string {
  return topic === null ? RETRY : JSON.stringify({ kind: "retry", topic });
}

export function readFileLine(path: string, at: number): string {
  return JSON.stringify({ kind: "read_file", path, at });
}

export function stopJobLine(id: string): string {
  return JSON.stringify({ kind: "stop_job", id });
}

export function openTopicLine(topic: string | null): string {
  return JSON.stringify({
    kind: "open_topic",
    ...(topic === null ? {} : { topic }),
  });
}

export function addTopicLine(name: string): string {
  return JSON.stringify({ kind: "add_topic", name });
}

export function removeTopicLine(id: string): string {
  return JSON.stringify({ kind: "remove_topic", id });
}

export function instructTopicLine(
  id: string | null,
  before: string,
  instructions: string,
): string {
  return JSON.stringify({
    kind: "instruct_topic",
    ...(id === null ? {} : { id }),
    before,
    instructions,
  });
}

export function arrangeTopicsLine(ids: readonly string[]): string {
  return JSON.stringify({ kind: "arrange_topics", ids });
}

function topicsOf(said: object): readonly TopicInfo[] {
  return listed(said, "list").flatMap((row) => {
    const id = wordOrNull(row, "id");
    const name = wordOrNull(row, "name");
    if (id === null || id === "" || name === null || name === "") {
      return [];
    }
    const lastAt = field(row, "last_at");
    return [
      {
        id,
        name,
        preview: wordOrNull(row, "preview"),
        lastAt:
          typeof lastAt === "number" && Number.isFinite(lastAt) ? lastAt : null,
        unread: field(row, "unread") === true,
        instructions: wordOrNull(row, "instructions") ?? "",
      },
    ];
  });
}

export const WATCH_SCREEN = JSON.stringify({ kind: "watch_screen" });

export const NEXT_FRAME = JSON.stringify({ kind: "next_frame" });

export const GLANCE = JSON.stringify({ kind: "glance" });

export function findLine(query: string, before: string | null): string {
  return JSON.stringify({
    kind: "find",
    query,
    ...(before === null ? {} : { before }),
  });
}

export function pastLine(id: string, toward: Toward): string {
  return JSON.stringify({ kind: "past", id, toward });
}

export const ROUTINES = JSON.stringify({ kind: "routines" });

export function turnRoutineLine(id: string, on: boolean): string {
  return JSON.stringify({ kind: "turn_routine", id, on });
}

export function removeRoutineLine(id: string): string {
  return JSON.stringify({ kind: "remove_routine", id });
}

export const SKILLS = JSON.stringify({ kind: "skills" });

export function skillLine(name: string): string {
  return JSON.stringify({ kind: "skill", name });
}

export function removeSkillLine(name: string, base: string): string {
  return JSON.stringify({ kind: "remove_skill", name, base });
}

export function changeSkillLine(
  name: string,
  base: string,
  body: string,
): string {
  return JSON.stringify({ kind: "change_skill", name, base, body });
}

export function memoryLine(query: string): string {
  return JSON.stringify({ kind: "memory", query });
}

export function factLine(id: string): string {
  return JSON.stringify({ kind: "fact", id });
}

export function usageLine(span: UsageSpan): string {
  return JSON.stringify({ kind: "usage", span });
}

export function settingsLine(part: SettingsPart): string {
  return JSON.stringify({ kind: "settings", part });
}

export function setSettingLine(
  part: SettingsPart,
  row: string,
  value: string,
  was: string | null,
): string {
  return JSON.stringify(
    was === null
      ? { kind: "set_setting", part, row, value }
      : { kind: "set_setting", part, row, value, was },
  );
}

export const VAULT = JSON.stringify({ kind: "vault" });

export function changeSecretLine(
  name: string,
  hosts: readonly string[],
  id: string | null,
  value: string,
): string {
  return JSON.stringify(
    id === null
      ? { kind: "change_secret", name, hosts, value }
      : { kind: "change_secret", name, hosts, id, value },
  );
}

export function forgetSecretLine(name: string): string {
  return JSON.stringify({ kind: "forget_secret", name });
}

export function changeSiteLine(
  name: string,
  site: string,
  id: string,
  password: string,
  trusted: boolean,
): string {
  return JSON.stringify({
    kind: "change_site",
    name,
    site,
    id,
    password,
    trusted,
  });
}

export function unlinkSiteLine(name: string): string {
  return JSON.stringify({ kind: "unlink_site", name });
}

export const CONNECTORS = JSON.stringify({ kind: "connectors" });

export function addConnectorLine(input: AddConnectorInput): string {
  return JSON.stringify({
    kind: "add_connector",
    ...(input.preset === null ? {} : { preset: input.preset }),
    name: input.name,
    by_program: input.byProgram,
    address: input.address,
    program: input.program,
    args: input.args,
    token: input.token,
    ask: input.ask,
    ...(input.clientId === ""
      ? {}
      : { client_id: input.clientId, client_secret: input.clientSecret }),
    ...(input.signsIn ? { signs_in: true } : {}),
  });
}

export function changeConnectorLine(input: ChangeConnectorInput): string {
  return JSON.stringify({
    kind: "change_connector",
    was: input.was,
    name: input.name,
    by_program: input.byProgram,
    address: input.address,
    program: input.program,
    args: input.args,
    token: input.token,
    client_id: input.clientId,
    client_secret: input.clientSecret,
    ask: input.ask,
    ...(input.signsIn ? { signs_in: true } : {}),
  });
}

export function connectorLoginLine(step: LoginStep): string {
  return JSON.stringify({
    kind: "connector_login",
    step:
      step.kind === "start"
        ? {
            kind: step.kind,
            name: step.name,
            client_id: step.clientId,
            client_secret: step.clientSecret,
          }
        : step,
  });
}

export function removeConnectorLine(name: string): string {
  return JSON.stringify({ kind: "remove_connector", name });
}

export function setScriptConnectorAskLine(name: string, ask: string): string {
  return JSON.stringify({ kind: "set_script_connector_ask", name, ask });
}

export function removeScriptConnectorLine(name: string): string {
  return JSON.stringify({ kind: "remove_script_connector", name });
}

const PARTS: readonly SettingsPart[] = [
  "index",
  "general",
  "instructions",
  "model",
  "connectors",
  "vault",
  "about",
  "profile",
  "desk",
  "desk_model",
  "messengers",
  "sub_sessions",
  "devices",
];

function partOf(said: unknown): SettingsPart {
  return PARTS.find((part) => part === said) ?? "index";
}

function settingsValueOf(said: object): SettingsValue {
  const kind = field(said, "kind");
  if (kind === "text") {
    const longest = field(said, "longest");
    return {
      kind,
      text: wordOf(said, "text"),
      longest: typeof longest === "number" ? longest : 0,
      lines: field(said, "lines") === true,
      blank: wordOf(said, "blank"),
      digits: field(said, "digits") === true,
    };
  }
  if (kind === "choice") {
    const longest = field(said, "longest");
    return {
      kind,
      chosen: wordOf(said, "chosen"),
      options: listed(said, "options").map(optionOf),
      blank: wordOf(said, "blank"),
      longest: typeof longest === "number" ? longest : null,
    };
  }
  if (kind === "secret") {
    return {
      kind,
      set: field(said, "set") === true,
      blank: wordOf(said, "blank"),
    };
  }
  if (kind === "opens") {
    return { kind, part: partOf(field(said, "part")) };
  }
  if (kind === "steps") {
    const steps = field(said, "steps");
    return { kind, steps: Array.isArray(steps) ? steps.map(piecesOf) : [] };
  }
  if (kind === "copied") {
    return { kind, text: wordOf(said, "text") };
  }
  if (kind === "devices") {
    const invite = field(said, "invite");
    const note = field(said, "note");
    return {
      kind,
      items: listed(said, "items").map(linkedDeviceOf),
      invite:
        typeof invite === "object" && invite !== null ? inviteOf(invite) : null,
      note:
        typeof note === "object" && note !== null
          ? { text: wordOf(note, "text"), good: field(note, "good") === true }
          : null,
    };
  }
  if (kind === "runners") {
    const form = field(said, "form");
    return {
      kind,
      items: listed(said, "items").map(runnerOf),
      kinds: listed(said, "kinds").map((each) => ({
        id: wordOf(each, "id"),
        label: wordOf(each, "name"),
        about: wordOf(each, "about"),
      })),
      form:
        typeof form === "object" && form !== null ? runnerFormOf(form) : null,
    };
  }
  return drawnValueOf(said, kind) ?? wordsValueOf(said, kind);
}

const DEVICE_LINKS: readonly DeviceLink[] = ["linked", "away", "other_version"];

function linkedDeviceOf(said: object): LinkedDevice {
  return {
    id: wordOf(said, "id"),
    name: wordOf(said, "name"),
    address: wordOf(said, "address"),
    browser: field(said, "browser") === true,
    state: wordOf(said, "state"),
    link: DEVICE_LINKS.find((known) => known === field(said, "link")) ?? "away",
  };
}

function inviteOf(said: object): DeviceInvite {
  const qr = field(said, "qr");
  const side =
    typeof qr === "object" && qr !== null ? field(qr, "side") : undefined;
  return {
    code: wordOf(said, "code"),
    qr:
      typeof qr === "object" && qr !== null && typeof side === "number"
        ? { side, path: wordOf(qr, "path") }
        : null,
    said: wordOf(said, "said"),
    guest: wordOf(said, "guest"),
    guests: listed(said, "guests").map(optionOf),
    way: wordOf(said, "way"),
    ways: listed(said, "ways").map((way) => ({
      id: wordOf(way, "id"),
      label: wordOf(way, "label"),
      address: wordOf(way, "address"),
    })),
  };
}

const RUNNER_TONES: readonly RunnerNote["tone"][] = ["quiet", "warn", "danger"];

function runnerNoteOf(said: unknown): RunnerNote | null {
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const tone = RUNNER_TONES.find((named) => named === field(said, "tone"));
  return { text: wordOf(said, "text"), tone: tone ?? "quiet" };
}

function runnerOf(said: object): Runner {
  return {
    id: wordOf(said, "id"),
    kind: wordOf(said, "kind"),
    label: wordOf(said, "label"),
    model: wordOrNull(said, "model"),
    account: wordOf(said, "account"),
    state: runnerNoteOf(field(said, "state")),
  };
}

function runnerLoginOf(said: object): RunnerLogin {
  const url = wordOf(said, "url");
  return {
    said: wordOf(said, "said"),
    url: url.startsWith("https://") ? url : "",
    shown: wordOf(said, "shown"),
    code: wordOf(said, "code"),
    takesCode: field(said, "takes_code") === true,
  };
}

function runnerFormOf(said: object): RunnerForm {
  const skips = field(said, "skips");
  const login = field(said, "login");
  return {
    id: wordOf(said, "id"),
    kind: wordOf(said, "kind"),
    label: wordOf(said, "label"),
    model: wordOf(said, "model"),
    models: listed(said, "models").map(optionOf),
    accounts: Array.isArray(field(said, "accounts"))
      ? listed(said, "accounts").map((account) => ({
          id: wordOf(account, "id"),
          name: wordOf(account, "name"),
          chosen: field(account, "chosen") === true,
          state: runnerNoteOf(field(account, "state")),
        }))
      : null,
    skips: typeof skips === "boolean" ? skips : null,
    login:
      typeof login === "object" && login !== null ? runnerLoginOf(login) : null,
    note: wordOrNull(said, "note"),
  };
}

function piecesOf(said: unknown): readonly Piece[] {
  return Array.isArray(said)
    ? said
        .filter((piece) => typeof piece === "object" && piece !== null)
        .map(pieceOf)
    : [];
}

function pieceOf(piece: object): Piece {
  const url = wordOf(piece, "url");
  return {
    text: wordOf(piece, "text"),
    url: url.startsWith("https://") ? url : "",
  };
}

function optionOf(option: object): SettingsOption {
  return {
    id: wordOf(option, "id"),
    label: wordOf(option, "label"),
    also: wordOf(option, "also"),
    usual: field(option, "usual") === true,
  };
}

function dressOf(said: unknown): Dress {
  const dress = typeof said === "object" && said !== null ? said : {};
  const kind = wordOf(dress, "kind");
  const texture = wordOf(dress, "texture");
  const body = wordOf(dress, "body");
  const top = wordOf(dress, "top");
  return { id: [kind, texture, body, top].join(" "), kind, texture, body, top };
}

function dressRowOf(row: object): DressRow {
  const paints = field(row, "paints");
  const name = wordOf(row, "name");
  return {
    id: name,
    name,
    paints: paints === "body" || paints === "top" ? paints : "",
    choices: listed(row, "choices").map(dressOf),
  };
}

function themeSideOf(said: unknown): ThemeSide {
  const side = typeof said === "object" && said !== null ? said : {};
  return {
    canvas: wordOf(side, "canvas"),
    line: wordOf(side, "line"),
    primary: wordOf(side, "primary"),
  };
}

function drawnValueOf(said: object, kind: unknown): SettingsValue | null {
  if (kind === "switch") {
    return { kind, on: field(said, "on") === true };
  }
  if (kind === "track") {
    return {
      kind,
      chosen: wordOf(said, "chosen"),
      options: listed(said, "options").map(optionOf),
    };
  }
  if (kind === "themes") {
    return {
      kind,
      chosen: wordOf(said, "chosen"),
      options: listed(said, "options").map((option) => ({
        id: wordOf(option, "id"),
        label: wordOf(option, "label"),
        light: themeSideOf(field(option, "light")),
        dark: themeSideOf(field(option, "dark")),
      })),
    };
  }
  return kind === "character"
    ? {
        kind,
        worn: dressOf(field(said, "worn")),
        rows: listed(said, "rows").map(dressRowOf),
      }
    : null;
}

function wordsValueOf(said: object, kind: unknown): SettingsValue {
  const text = wordOf(said, "text");
  const url = wordOf(said, "url");
  return kind === "link" && url.startsWith("https://")
    ? { kind, text, url }
    : { kind: "shown", text, about: wordOf(said, "about") };
}

function askedPageOf(said: object): AskedPage | null {
  const page = field(said, "page");
  if (page === "vault" || page === "connectors") {
    return { page };
  }
  const part = PARTS.find((known) => known === field(said, "part"));
  return page === "settings" && part !== undefined ? { page, part } : null;
}

function settingsPageOf(said: unknown): SettingsPage {
  const page = typeof said === "object" && said !== null ? said : {};
  return {
    part: partOf(field(page, "part")),
    title: wordOf(page, "title"),
    about: wordOf(page, "about"),
    rows: listed(page, "rows").map((row) => {
      const value = field(row, "value");
      return {
        id: wordOf(row, "id"),
        label: wordOf(row, "label"),
        under: wordOrNull(row, "under"),
        group: wordOf(row, "group"),
        groupAbout: wordOf(row, "group_about"),
        hint: piecesOf(field(row, "hint")),
        status: connectorStatusOf(field(row, "status")),
        value: settingsValueOf(
          typeof value === "object" && value !== null ? value : {},
        ),
      };
    }),
    empty: wordOf(page, "empty"),
    note: wordOrNull(page, "note"),
    late: field(page, "late") === true,
  };
}

export function watchedLine(
  watched: boolean,
  topic: string | null = null,
): string {
  return JSON.stringify({
    kind: "watched",
    watched,
    ...(topic === null ? {} : { topic }),
  });
}

export function noticesLine(stays: boolean, push: Seat | null): string {
  return JSON.stringify({ kind: "notices", stays, push });
}

export function forgetFactLine(id: string): string {
  return JSON.stringify({ kind: "forget_fact", id });
}

export function splitFactLine(id: string): string {
  return JSON.stringify({ kind: "split_fact", id });
}

export function splitAliasLine(id: string): string {
  return JSON.stringify({ kind: "split_alias", id });
}

export function splitGroupNameLine(id: string): string {
  return JSON.stringify({ kind: "split_group_name", id });
}

export function leaveGroupLine(entity: string, group: string): string {
  return JSON.stringify({ kind: "leave_group", entity, group });
}

function undoOf(said: unknown): Undo | null {
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const fact = wordOf(said, "fact");
  return fact === "" ? null : { fact, label: wordOf(said, "label") };
}

function listed(said: unknown, name: string): readonly object[] {
  const value =
    typeof said === "object" && said !== null ? field(said, name) : null;
  return Array.isArray(value)
    ? value.filter(
        (one): one is object => typeof one === "object" && one !== null,
      )
    : [];
}

function wordOf(said: object, name: string): string {
  const value = field(said, name);
  return typeof value === "string" ? value : "";
}

function wordOrNull(said: object, name: string): string | null {
  const value = field(said, name);
  return typeof value === "string" ? value : null;
}

function hintedOf(said: object, id: string): Hinted {
  return { id, title: wordOf(said, "title"), hint: wordOf(said, "hint") };
}

function glimpsesOf(said: unknown, name: string): readonly Glimpse[] {
  return listed(said, name).flatMap((row) => {
    const id = wordOrNull(row, "id");
    const title = wordOrNull(row, "title");
    return id === null || title === null
      ? []
      : [{ id, title, under: wordOrNull(row, "under") }];
  });
}

function glanceOf(said: unknown): Glance {
  return {
    coming: glimpsesOf(said, "coming"),
    learned: glimpsesOf(said, "learned"),
    changed: glimpsesOf(said, "changed"),
  };
}

const TOWARDS: ReadonlyMap<unknown, Toward> = new Map([
  ["around", "around"],
  ["before", "before"],
  ["after", "after"],
]);

function findsOf(said: unknown): Finds {
  const found = typeof said === "object" && said !== null ? said : {};
  return {
    hits: listed(found, "hits").flatMap((row) => {
      const record = wordOrNull(row, "id");
      const nth = countOf(field(row, "nth"));
      return record === null
        ? []
        : [
            {
              id: `${record}:${String(nth)}`,
              record,
              nth,
              who: wordOf(row, "who"),
              text: wordOf(row, "text"),
              marks: listed(row, "marks").map((mark) => ({
                from: countOf(field(mark, "from")),
                to: countOf(field(mark, "to")),
              })),
              day: wordOrNull(row, "day"),
              ...(wordOrNull(row, "topic") === null
                ? {}
                : { topic: wordOrNull(row, "topic") }),
              ...(wordOrNull(row, "channel") === null
                ? {}
                : { channel: wordOrNull(row, "channel") }),
            },
          ];
    }),
    next: wordOrNull(found, "next"),
    none: wordOf(found, "none"),
    failed: wordOrNull(found, "failed"),
  };
}

function runOf(said: unknown, read: Read): PastRun {
  const run = typeof said === "object" && said !== null ? said : {};
  return {
    lines: listed(run, "lines").flatMap((row) => {
      const id = wordOrNull(row, "id");
      const nth = countOf(field(row, "nth"));
      const said = field(row, "line");
      const line =
        id !== null && typeof said === "object" && said !== null
          ? lineOf(said, `${id}:${String(nth)}`, read)
          : null;
      return id === null || line === null ? [] : [{ id, nth, line }];
    }),
    older: wordOrNull(run, "older"),
    newer: wordOrNull(run, "newer"),
    failed: wordOrNull(run, "failed"),
  };
}

function routineListOf(said: unknown): RoutineList {
  const list = typeof said === "object" && said !== null ? said : {};
  return {
    about: wordOf(list, "about"),
    routines: listed(list, "routines").flatMap((row) => {
      const id = wordOrNull(row, "id");
      return id === null
        ? []
        : [
            {
              id,
              name: wordOf(row, "name"),
              about: wordOf(row, "about"),
              under: wordOf(row, "under"),
              next: wordOrNull(row, "next"),
              on: field(row, "on") === true,
              failed: wordOrNull(row, "failed"),
              app: wordOrNull(row, "app"),
            },
          ];
    }),
    broken: listed(list, "broken").map((broken, n) =>
      hintedOf(broken, String(n)),
    ),
    empty: emptyOf(list),
    failed: wordOrNull(list, "failed"),
  };
}

function countOf(said: unknown): number {
  return typeof said === "number" && Number.isSafeInteger(said) && said >= 0
    ? said
    : 0;
}

function emptyOf(list: object): Hinted {
  const empty = field(list, "empty");
  return hintedOf(
    typeof empty === "object" && empty !== null ? empty : {},
    "empty",
  );
}

const BASE64 = /^[A-Za-z0-9+/]+={0,2}$/;

function siteIconsOf(said: object): readonly SiteIcon[] {
  return listed(said, "icons").flatMap((icon) => {
    const site = wordOrNull(icon, "site");
    const picture = wordOrNull(icon, "picture");
    return site === null
      ? []
      : [
          {
            site,
            picture: picture !== null && BASE64.test(picture) ? picture : null,
            reading: field(icon, "reading") === true,
          },
        ];
  });
}

function skillListOf(said: unknown): SkillList {
  const list = typeof said === "object" && said !== null ? said : {};
  return {
    about: wordOf(list, "about"),
    skills: listed(list, "skills").flatMap((row) => {
      const name = wordOrNull(row, "name");
      return name === null
        ? []
        : [
            {
              id: name,
              name,
              summary: wordOf(row, "summary"),
              files: countOf(field(row, "files")),
              site: wordOrNull(row, "site"),
            },
          ];
    }),
    broken: listed(list, "broken").map((broken, n) =>
      hintedOf(broken, String(n)),
    ),
    empty: emptyOf(list),
    failed: wordOrNull(list, "failed"),
  };
}

const VAULT_FIELDS: readonly VaultField[] = ["hosts", "value", "label", "id"];

function vaultFieldOf(said: unknown): VaultField | null {
  return VAULT_FIELDS.find((named) => named === said) ?? null;
}

function vaultNoteOf(said: unknown): VaultNote | null {
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const text = wordOrNull(said, "text");
  return text === null
    ? null
    : {
        item: wordOrNull(said, "item"),
        field: vaultFieldOf(field(said, "field")),
        text,
      };
}

function vaultItemOf(row: object): VaultItem | null {
  const kind = field(row, "kind");
  const id = wordOrNull(row, "id");
  if (id === null) {
    return null;
  }
  if (kind === "secret") {
    const name = wordOrNull(row, "name");
    const hostsRaw: unknown = field(row, "hosts");
    const hosts = Array.isArray(hostsRaw)
      ? hostsRaw.filter((host): host is string => typeof host === "string")
      : [];
    return name === null
      ? null
      : {
          kind: "secret",
          id,
          name,
          hosts,
          username: wordOrNull(row, "username"),
          takesId: field(row, "takes_id") === true,
          label: wordOf(row, "label"),
          detail: wordOf(row, "detail"),
        };
  }
  if (kind === "site") {
    const site = wordOrNull(row, "site");
    const host = wordOrNull(row, "host");
    return site === null || host === null
      ? null
      : {
          kind: "site",
          id,
          site,
          host,
          username: wordOrNull(row, "username"),
          account: wordOf(row, "account"),
          detail: wordOf(row, "detail"),
          trusted: field(row, "trusted") === true,
          canTrust: field(row, "can_trust") === true,
        };
  }
  return null;
}

function vaultListOf(said: unknown): VaultList {
  const list = typeof said === "object" && said !== null ? said : {};
  return {
    about: wordOf(list, "about"),
    items: listed(list, "items").flatMap((row) => {
      const parsed = vaultItemOf(row);
      return parsed === null ? [] : [parsed];
    }),
    empty: wordOf(list, "empty"),
    noMatch: wordOf(list, "no_match"),
    note: vaultNoteOf(field(list, "note")),
  };
}

const CONNECTOR_TONES: readonly ConnectorTone[] = ["warn", "danger"];
const CONNECTOR_FIELDS: readonly ConnectorField[] = [
  "name",
  "where",
  "token",
  "client",
];

function httpsUrlOf(said: object, key: string): string | null {
  const url = wordOrNull(said, key);
  return url !== null && url.startsWith("https://") ? url : null;
}

function connectorStatusOf(said: unknown): ConnectorStatus | null {
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const tone = CONNECTOR_TONES.find((named) => named === field(said, "tone"));
  const text = wordOrNull(said, "text");
  return tone === undefined || text === null
    ? null
    : {
        tone,
        text,
        needsLogin: field(said, "needs_login") === true,
      };
}

function connectorNoteOf(said: unknown): ConnectorNote | null {
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const text = wordOrNull(said, "text");
  return text === null
    ? null
    : {
        item: wordOrNull(said, "item"),
        field:
          CONNECTOR_FIELDS.find((named) => named === field(said, "field")) ??
          null,
        text,
      };
}

function connectorPresetOf(row: object): ConnectorPreset | null {
  const id = wordOrNull(row, "id");
  const title = wordOrNull(row, "title");
  if (id === null || title === null) {
    return null;
  }
  return {
    id,
    title,
    about: wordOf(row, "about"),
    address: wordOf(row, "address"),
    ask: wordOf(row, "ask"),
    pcOnly: field(row, "pc_only") === true,
    tokenPage: httpsUrlOf(row, "token_page"),
  };
}

function connectorItemOf(row: object): ConnectorItem | null {
  const kind = field(row, "kind");
  const id = wordOrNull(row, "id");
  const name = wordOrNull(row, "name");
  if (id === null || name === null) {
    return null;
  }
  if (kind === "mcp") {
    return {
      kind: "mcp",
      id,
      name,
      location: wordOf(row, "location"),
      byProgram: field(row, "by_program") === true,
      address: wordOf(row, "address"),
      program: wordOf(row, "program"),
      args: wordOf(row, "args"),
      multiPart: field(row, "multi_part") === true,
      hasToken: field(row, "has_token") === true,
      asksToken: field(row, "asks_token") === true,
      tokenPage: httpsUrlOf(row, "token_page"),
      clientId: wordOf(row, "client_id"),
      hasClientSecret: field(row, "has_client_secret") === true,
      hasLogin: field(row, "has_login") === true,
      ask: wordOf(row, "ask"),
      askLabel: wordOf(row, "ask_label"),
      icon: wordOrNull(row, "icon"),
      status: connectorStatusOf(field(row, "status")),
    };
  }
  if (kind === "script") {
    return {
      kind: "script",
      id,
      name,
      description: wordOf(row, "description"),
      hosts: wordOf(row, "hosts"),
      ask: wordOf(row, "ask"),
      askLabel: wordOf(row, "ask_label"),
      status: connectorStatusOf(field(row, "status")),
    };
  }
  if (kind === "broken") {
    return {
      kind: "broken",
      id,
      name,
      status: wordOf(row, "status"),
    };
  }
  return null;
}

function optionsOf(said: object, key: string): readonly SettingsOption[] {
  return listed(said, key).map((option) => ({
    id: wordOf(option, "id"),
    label: wordOf(option, "label"),
  }));
}

function connectorLoginOf(said: unknown): ConnectorLogin | null {
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const item = wordOrNull(said, "item");
  return item === null
    ? null
    : {
        item,
        fromForm: field(said, "from_form") === true,
        going: field(said, "going") === true,
        said: wordOf(said, "said"),
        alarm: field(said, "alarm") === true,
        url: wordOf(said, "url"),
        shown: wordOf(said, "shown"),
        asksClient: field(said, "asks_client") === true,
      };
}

function connectorListOf(said: unknown): ConnectorList {
  const list = typeof said === "object" && said !== null ? said : {};
  return {
    items: listed(list, "items").flatMap((row) => {
      const parsed = connectorItemOf(row);
      return parsed === null ? [] : [parsed];
    }),
    presets: listed(list, "presets").flatMap((row) => {
      const parsed = connectorPresetOf(row);
      return parsed === null ? [] : [parsed];
    }),
    mcpAsks: optionsOf(list, "mcp_asks"),
    scriptAsks: optionsOf(list, "script_asks"),
    empty: wordOf(list, "empty"),
    noMatch: wordOf(list, "no_match"),
    note: connectorNoteOf(field(list, "note")),
    login: connectorLoginOf(field(list, "login")),
    late: field(list, "late") === true,
  };
}

const SPANS: readonly UsageSpan[] = ["today", "week", "month", "all"];

function spanOf(said: unknown): UsageSpan {
  return SPANS.find((span) => span === said) ?? "today";
}

function figuresOf(said: object, name: string): readonly Figure[] {
  return listed(said, name).map((figure, n) => ({
    id: String(n),
    label: wordOf(figure, "label"),
    value: wordOf(figure, "value"),
  }));
}

function countedOf(said: object): Counted {
  return {
    title: wordOf(said, "title"),
    rows: listed(said, "rows").map((row, n) => ({
      id: `${String(n)}:${wordOf(row, "name")}`,
      first: n === 0,
      name: wordOf(row, "name"),
      figures: figuresOf(row, "figures"),
      total: wordOf(row, "total"),
    })),
  };
}

function usageOf(said: unknown): UsageReport {
  const usage = typeof said === "object" && said !== null ? said : {};
  const part = (name: string): object => {
    const value = field(usage, name);
    return typeof value === "object" && value !== null ? value : {};
  };
  return {
    span: spanOf(field(usage, "span")),
    spans: listed(usage, "spans").map((named) => {
      const span = spanOf(field(named, "span"));
      return { id: span, span, label: wordOf(named, "label") };
    }),
    empty: wordOrNull(usage, "empty"),
    total: wordOf(usage, "total"),
    totals: figuresOf(usage, "totals"),
    bars: listed(usage, "bars").map((bar, n) => {
      const height = field(bar, "height");
      return {
        id: String(n),
        name: wordOf(bar, "name"),
        count: wordOf(bar, "count"),
        height:
          typeof height === "number" ? Math.min(Math.max(height, 0), 1000) : 0,
      };
    }),
    models: countedOf(part("models")),
    works: countedOf(part("works")),
  };
}

function factRowsOf(said: object): readonly FactRow[] {
  return listed(said, "facts").flatMap((row) => {
    const id = wordOrNull(row, "id");
    return id === null
      ? []
      : [
          {
            id,
            text: wordOf(row, "text"),
            learned: wordOf(row, "learned"),
            subject: wordOf(row, "subject"),
          },
        ];
  });
}

function memoryPartOf(part: object): MemoryPart {
  const count = field(part, "count");
  return {
    id: wordOf(part, "id"),
    name: wordOf(part, "name"),
    about: wordOf(part, "about"),
    count: typeof count === "number" ? countOf(count) : null,
    sections: listed(part, "sections").map((section) => ({
      id: wordOf(section, "id"),
      kind: wordOf(section, "kind"),
      name: wordOf(section, "name"),
      caption: wordOf(section, "caption"),
      names: headingNamesOf(section, "names"),
      groups: listed(section, "groups").map((group) => ({
        id: wordOf(group, "name"),
        name: wordOf(group, "name"),
        names: headingNamesOf(group, "names"),
      })),
      members: headingNamesOf(section, "members"),
      facts: factRowsOf(section),
    })),
  };
}

function headingNamesOf(said: object, key: string): HeadingName[] {
  return listed(said, key).map((name) => ({
    id: wordOf(name, "id"),
    name: wordOf(name, "name"),
  }));
}

function memoryListOf(said: unknown): MemoryList {
  const list = typeof said === "object" && said !== null ? said : {};
  return {
    query: wordOf(list, "query"),
    facts: factRowsOf(list),
    parts: listed(list, "parts").map(memoryPartOf),
    empty: emptyOf(list),
    failed: wordOrNull(list, "failed"),
  };
}

function factPageOf(said: unknown): FactPage | null {
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const id = wordOrNull(said, "id");
  if (id === null) {
    return null;
  }
  return {
    id,
    text: wordOf(said, "text"),
    learned: wordOf(said, "learned"),
    heard: listed(said, "heard").map((heard, n) => ({
      id: wordOrNull(heard, "id") ?? String(n),
      text: wordOf(heard, "text"),
      channel: wordOrNull(heard, "channel"),
      at: wordOf(heard, "at"),
    })),
    around: listed(said, "around").map((around, n) => ({
      id: `${String(n)}:${wordOf(around, "id")}`,
      label: wordOf(around, "label"),
      text: wordOf(around, "text"),
      when: wordOf(around, "when"),
      opens: field(around, "opens") === true ? wordOf(around, "id") : null,
      undo: undoOf(field(around, "undo")),
    })),
  };
}

function skillPageOf(said: unknown, read: Read): SkillPage | null {
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const name = wordOrNull(said, "name");
  const base = wordOrNull(said, "base");
  if (name === null || base === null) {
    return null;
  }
  const text = wordOf(said, "body");
  return {
    name,
    description: wordOf(said, "description"),
    site: wordOrNull(said, "site"),
    body: read(text),
    text,
    base,
    files: listed(said, "files").map((file, n, all) => ({
      id: `${String(n)}:${wordOf(file, "path")}`,
      path: wordOf(file, "path"),
      text: wordOf(file, "text"),
      last: n === all.length - 1,
    })),
  };
}

export function screenLine(line: string): string {
  return JSON.stringify({ kind: "to_screen", line });
}

export function fillLine(
  id: number,
  values: Readonly<Record<string, string>> | null,
): string {
  return JSON.stringify({ kind: "fill", id, values });
}

export function decideLine(id: number, ok: boolean): string {
  return JSON.stringify({ kind: "decide", id, ok });
}

type Naming = (event: LinkEvent) => LinkEvent;

function naming(): Naming {
  const times = new Map<string, number>();
  function named(event: LinkEvent): LinkEvent {
    if (event.kind === "from") {
      return { ...event, event: named(event.event) };
    }
    if (event.kind !== "line") {
      return event;
    }
    const said = `${String(event.line.at)}-${event.line.speaker}`;
    const nth = (times.get(said) ?? 0) + 1;
    times.set(said, nth);
    const id = nth === 1 ? said : `${said}-${String(nth)}`;
    return { ...event, line: retold(event.line, { id }) };
  }
  return named;
}

export function recalledFrom(
  lines: readonly string[],
  read: Read,
): readonly LinkEvent[] {
  const named = naming();
  return [
    { kind: "recalling" },
    ...lines.flatMap((line) => {
      const event = heardEvent(line, "", read);
      return event === null ? [] : [named(event)];
    }),
    { kind: "recalled" },
  ];
}

export function rustLink(
  line: WindowLine,
  read: Read,
  shelf: Shelf = NO_SHELF,
): Link {
  const receivers = new Set<(event: LinkEvent) => void>();
  let named = naming();
  let reading = false;

  async function hear() {
    shelf.begin();
    for (
      let heard = await line.next();
      heard !== undefined;
      heard = await line.next()
    ) {
      const event = heardEvent(heard, "", read);
      if (event === null) {
        continue;
      }
      if (event.kind === "again") {
        named = naming();
        shelf.begin();
      }
      shelf.hear(heard, event);
      const told = named(event);
      for (const receive of receivers) {
        receive(told);
      }
    }
    for (const receive of receivers) {
      receive({ kind: "closed" });
    }
  }

  return {
    open(receive) {
      receivers.add(receive);
      if (!reading) {
        reading = true;
        void hear();
      }
      return () => {
        receivers.delete(receive);
      };
    },
    say(text, quote, carried, id, topic = null) {
      return line.say(sayLine(text, quote, carried, id, topic));
    },
    decide(id, ok) {
      return line.say(decideLine(id, ok));
    },
    retry(topic = null) {
      return line.say(retryLine(topic));
    },
    stopJob(id) {
      return line.say(stopJobLine(id));
    },
    readFile(path, at) {
      return line.say(readFileLine(path, at));
    },
    answerForm(id, values) {
      return line.say(fillLine(id, values));
    },
    watchScreen() {
      return line.say(WATCH_SCREEN);
    },
    nextFrame() {
      return line.say(NEXT_FRAME);
    },
    toScreen(said) {
      return line.say(screenLine(said));
    },
    glance() {
      return line.say(GLANCE);
    },
    find(query, before) {
      return line.say(findLine(query, before));
    },
    past(id, toward) {
      return line.say(pastLine(id, toward));
    },
    routines() {
      return line.say(ROUTINES);
    },
    turnRoutine(id, on) {
      return line.say(turnRoutineLine(id, on));
    },
    removeRoutine(id) {
      return line.say(removeRoutineLine(id));
    },
    skills() {
      return line.say(SKILLS);
    },
    skill(name) {
      return line.say(skillLine(name));
    },
    removeSkill(name, base) {
      return line.say(removeSkillLine(name, base));
    },
    changeSkill(name, base, body) {
      return line.say(changeSkillLine(name, base, body));
    },
    memory(query) {
      return line.say(memoryLine(query));
    },
    fact(id) {
      return line.say(factLine(id));
    },
    forgetFact(id) {
      return line.say(forgetFactLine(id));
    },
    splitFact(id) {
      return line.say(splitFactLine(id));
    },
    splitAlias(id) {
      return line.say(splitAliasLine(id));
    },
    splitGroupName(id) {
      return line.say(splitGroupNameLine(id));
    },
    leaveGroup(entity, group) {
      return line.say(leaveGroupLine(entity, group));
    },
    usage(span) {
      return line.say(usageLine(span));
    },
    settings(part) {
      return line.say(settingsLine(part));
    },
    setSetting(part, row, value, was) {
      return line.say(setSettingLine(part, row, value, was));
    },
    vault() {
      return line.say(VAULT);
    },
    changeSecret(name, hosts, id, value) {
      return line.say(changeSecretLine(name, hosts, id, value));
    },
    forgetSecret(name) {
      return line.say(forgetSecretLine(name));
    },
    changeSite(name, site, id, password, trusted) {
      return line.say(changeSiteLine(name, site, id, password, trusted));
    },
    unlinkSite(name) {
      return line.say(unlinkSiteLine(name));
    },
    connectors() {
      return line.say(CONNECTORS);
    },
    addConnector(input) {
      return line.say(addConnectorLine(input));
    },
    changeConnector(input) {
      return line.say(changeConnectorLine(input));
    },
    connectorLogin(step) {
      return line.say(connectorLoginLine(step));
    },
    removeConnector(name) {
      return line.say(removeConnectorLine(name));
    },
    setScriptConnectorAsk(name, ask) {
      return line.say(setScriptConnectorAskLine(name, ask));
    },
    removeScriptConnector(name) {
      return line.say(removeScriptConnectorLine(name));
    },
    watched(watched, topic = null) {
      return line.say(watchedLine(watched, topic));
    },
    notices(stays, push) {
      return line.say(noticesLine(stays, push));
    },
    openTopic(topic) {
      return line.say(openTopicLine(topic));
    },
    recall: () => false,
    addTopic(name) {
      return line.say(addTopicLine(name));
    },
    removeTopic(id) {
      return line.say(removeTopicLine(id));
    },
    instructTopic(id, before, instructions) {
      return line.say(instructTopicLine(id, before, instructions));
    },
    arrangeTopics(ids) {
      return line.say(arrangeTopicsLine(ids));
    },
    close() {
      receivers.clear();
      line.close();
    },
  };
}

export type Device = {
  readonly key: string;
  readonly device: string;
  readonly name: string;
};

export type JoinedPc = {
  readonly publicKey: string;
  readonly name: string;
  readonly address: string;
};

export type RustCalls = {
  readonly newDevice: (name: string) => Device;
  readonly join: (device: Device, code: string) => Promise<JoinedPc>;
  readonly welcomed?: () => Promise<string | null>;
  readonly open: (
    device: Device,
    pcKey: string,
    addresses: string[],
  ) => Promise<WindowLine>;
  readonly blocks: (text: string) => string;
  readonly typed: (text: string) => string;
  readonly newSeal: () => string;
  readonly sealWords: (
    seal: string,
    place: string,
    words: string,
  ) => string | undefined;
  readonly openWords: (
    seal: string,
    place: string,
    sealed: string,
  ) => string | undefined;
};

const FAILURES: ReadonlyMap<unknown, JoinFailure> = new Map([
  ["Unreadable", "unreadable"],
  ["OtherVersion", "other-version"],
  ["Refused", "refused"],
]);

function tagOf(thrown: unknown): unknown {
  return typeof thrown === "object" && thrown !== null
    ? field(thrown, "tag")
    : null;
}

export function failureOf(thrown: unknown): JoinFailure {
  return FAILURES.get(tagOf(thrown)) ?? "failed";
}

function wasRemoved(thrown: unknown): boolean {
  return tagOf(thrown) === "Removed";
}

export function rustPairing(
  calls: RustCalls,
  vault: Vault,
  files: Drawer,
  name: string,
): Pairing {
  let made: Promise<Device> | null = null;
  let shelf = NO_SHELF;
  const read: Read = (text, speaker) =>
    blocksOf(speaker === "owner" ? calls.typed(text) : calls.blocks(text));

  async function sealFor(name: string): Promise<string> {
    const written = sealOf(await vault.read(name));
    if (written !== null) {
      return written;
    }
    const fresh = calls.newSeal();
    await vault.write(name, fresh);
    return fresh;
  }

  async function openShelf() {
    if (shelf !== NO_SHELF) {
      return;
    }
    try {
      const seal = await sealFor(SHELF);
      shelf = shelfOver(
        sealedDrawer(files, {
          seal: (place, words) => calls.sealWords(seal, place, words),
          open: (place, sealed) => calls.openWords(seal, place, sealed),
        }),
      );
    } catch {
      shelf = NO_SHELF;
    }
  }

  async function forgetShelf() {
    shelf.close();
    for (const name of files.names()) {
      files.forget(name);
    }
    files.clear?.();
    shelf = NO_SHELF;
    await vault.forget(SHELF);
  }

  async function startShelfOver() {
    await forgetShelf();
    await openShelf();
  }

  async function startOver() {
    await forgetShelf();
    await vault.forget(PC);
    await vault.forget(DEVICE);
    await vault.forget(SEAL);
  }

  async function device(): Promise<Device> {
    const written = await vault.read(DEVICE);
    const kept = deviceOf(written);
    if (kept !== null) {
      return kept;
    }
    if (written !== null) {
      await startOver();
    }
    const fresh = calls.newDevice(name);
    await vault.write(DEVICE, JSON.stringify(fresh));
    return fresh;
  }

  function me(): Promise<Device> {
    made ??= device().catch((thrown: unknown) => {
      made = null;
      throw thrown;
    });
    return made;
  }

  return {
    async kept() {
      const written = await vault.read(DEVICE);
      if (written !== null && deviceOf(written) === null) {
        await startOver();
        return [];
      }
      const pcs = written === null ? [] : pcsOf(await vault.read(PC));
      if (pcs.length > 0) {
        await openShelf();
      }
      return pcs;
    },
    async keep(pcs) {
      await vault.write(PC, JSON.stringify(pcs));
    },
    async join(code) {
      try {
        const fresh = calls.newDevice(name);
        const joined = await calls.join(fresh, code);
        await vault.write(DEVICE, JSON.stringify(fresh));
        made = Promise.resolve(fresh);
        await startShelfOver();
        return {
          kind: "joined",
          pc: {
            key: joined.publicKey,
            name: joined.name,
            addresses: [joined.address],
          },
        };
      } catch (thrown) {
        return { kind: "failed", why: failureOf(thrown) };
      }
    },
    async welcomed() {
      return (await calls.welcomed?.()) ?? null;
    },
    seal: () => sealFor(SEAL),
    forget: startShelfOver,
    recall(topic) {
      const lines = shelf.recall(topic);
      return lines === null ? null : recalledFrom(lines, read);
    },
    async open(pc) {
      try {
        const line = await calls.open(await me(), pc.key, [...pc.addresses]);
        return {
          kind: "opened",
          link: rustLink(line, read, shelf),
          address: line.address(),
        };
      } catch (thrown) {
        if (wasRemoved(thrown)) {
          return { kind: "removed" };
        }
        return { kind: "failed", why: failureOf(thrown) };
      }
    },
  };
}
