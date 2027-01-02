function isThing(value: unknown): value is object {
  return typeof value === "object" && value !== null;
}

function named(thing: object): readonly string[] {
  return Object.entries(Object.getOwnPropertyDescriptors(thing))
    .filter(([, { enumerable, get }]) => enumerable && get === undefined)
    .map(([name]) => name);
}

function alike(one: unknown, other: unknown): boolean {
  if (Object.is(one, other)) {
    return true;
  }
  if (!isThing(one) || !isThing(other)) {
    return false;
  }
  if (one instanceof Map || other instanceof Map) {
    return (
      one instanceof Map && other instanceof Map && alike([...one], [...other])
    );
  }
  const names = named(one);
  return (
    Array.isArray(one) === Array.isArray(other) &&
    names.length === named(other).length &&
    names.every((name) =>
      alike(Reflect.get(one, name), Reflect.get(other, name)),
    )
  );
}

export function sameOr<T>(was: T | undefined, next: T): T {
  return was !== undefined && alike(was, next) ? was : next;
}

export function shared<T extends { readonly id: string }>(
  was: readonly T[],
  next: readonly T[],
  compared: (one: T) => unknown = (one) => one,
): readonly T[] {
  const known = new Map(was.map((one) => [one.id, one]));
  const list = next.map((one) => {
    const old = known.get(one.id);
    return old !== undefined && alike(compared(old), compared(one)) ? old : one;
  });
  const same =
    list.length === was.length && list.every((one, at) => one === was[at]);
  return same ? was : list;
}
