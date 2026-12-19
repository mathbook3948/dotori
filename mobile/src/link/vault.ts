import type { Device } from "./rust";
import type { Pc } from "./pairing";

export type Vault = {
  readonly read: (name: string) => Promise<string | null>;
  readonly write: (name: string, value: string) => Promise<void>;
};

export const DEVICE = "device";
export const PC = "pc";

function text(said: object, name: string): string | null {
  const value: unknown = name in said ? Reflect.get(said, name) : null;
  return typeof value === "string" ? value : null;
}

function record(kept: string | null): object | null {
  if (kept === null) {
    return null;
  }
  try {
    const said: unknown = JSON.parse(kept);
    return typeof said === "object" && said !== null ? said : null;
  } catch {
    return null;
  }
}

export function deviceOf(kept: string | null): Device | null {
  const said = record(kept);
  if (said === null) {
    return null;
  }
  const key = text(said, "key");
  const device = text(said, "device");
  const name = text(said, "name");
  return key === null || device === null || name === null
    ? null
    : { key, device, name };
}

export function pcOf(kept: string | null): Pc | null {
  const said = record(kept);
  if (said === null) {
    return null;
  }
  const key = text(said, "key");
  const name = text(said, "name");
  const address = text(said, "address");
  return key === null || name === null || address === null
    ? null
    : { key, name, address };
}

export function memoryVault(): Vault {
  const kept = new Map<string, string>();
  return {
    read: (name) => Promise.resolve(kept.get(name) ?? null),
    write(name, value) {
      kept.set(name, value);
      return Promise.resolve();
    },
  };
}
