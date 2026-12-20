import type { Preview } from "../link/link";

function textIn(said: unknown, name: string): string | null {
  if (typeof said !== "object" || said === null || !(name in said)) {
    return null;
  }
  const value: unknown = Reflect.get(said, name);
  return typeof value === "string" ? value : null;
}

function parsedObject(text: string | null): unknown {
  if (text === null) {
    return null;
  }
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

export function sealedOf(payload: unknown): string | null {
  const data: unknown =
    typeof payload === "object" && payload !== null && "data" in payload
      ? Reflect.get(payload, "data")
      : null;
  return (
    textIn(data, "sealed") ??
    textIn(parsedObject(textIn(data, "dataString")), "sealed") ??
    textIn(parsedObject(textIn(data, "body")), "sealed")
  );
}

export function openedPreview(opened: string | undefined): Preview | null {
  const said = parsedObject(opened ?? null);
  const tag = textIn(said, "tag");
  const title = textIn(said, "title");
  const body = textIn(said, "body");
  return tag === null || title === null || body === null
    ? null
    : { tag, title, body };
}
