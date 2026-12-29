import type { Device } from "./rust";
import type { Pc } from "./pairing";

export type Vault = {
  readonly read: (name: string) => Promise<string | null>;
  readonly write: (name: string, value: string) => Promise<void>;
  readonly forget: (name: string) => Promise<void>;
};

const PUBLIC_KEY = /^[0-9a-f]{64}$/;
const KEY_PAIR = /^[0-9a-f]{64}:[0-9a-f]{64}$/;

export const DEVICE = "device";
export const PC = "pc";
export const SEAL = "seal";
export const SHELF = "shelf";

const SEAL_FORM = /^[A-Za-z0-9+/]{43}=$/;

export function sealOf(kept: string | null): string | null {
  return kept !== null && SEAL_FORM.test(kept) ? kept : null;
}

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
  return key === null || !KEY_PAIR.test(key) || device === null || name === null
    ? null
    : { key, device, name };
}

function pcOf(said: unknown): Pc | null {
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const key = text(said, "key");
  const name = text(said, "name");
  const several: unknown = Reflect.get(said, "addresses");
  const addresses = (
    Array.isArray(several) ? several : [text(said, "address")]
  ).filter((address): address is string => typeof address === "string");
  return key === null ||
    !PUBLIC_KEY.test(key) ||
    name === null ||
    addresses.length === 0
    ? null
    : { key, name, addresses };
}

export function pcsOf(kept: string | null): readonly Pc[] {
  const said = record(kept);
  return (Array.isArray(said) ? said : [said]).flatMap((one: unknown) => {
    const pc = pcOf(one);
    return pc === null ? [] : [pc];
  });
}

export function memoryVault(): Vault {
  const kept = new Map<string, string>();
  return {
    read: (name) => Promise.resolve(kept.get(name) ?? null),
    write(name, value) {
      kept.set(name, value);
      return Promise.resolve();
    },
    forget(name) {
      kept.delete(name);
      return Promise.resolve();
    },
  };
}
