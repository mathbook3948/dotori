import type { KnownPc } from "../link/link";
import type { Pc } from "../link/pairing";

function movedTo(pc: Pc, now: KnownPc): Pc {
  const works = pc.addresses[0];
  return {
    key: pc.key,
    name: now.name,
    addresses:
      now.address === null || pc.addresses.includes(now.address)
        ? pc.addresses
        : [...(works === undefined ? [] : [works]), now.address],
  };
}

export function told(
  known: readonly Pc[],
  pcs: readonly KnownPc[],
  gone: readonly string[],
): readonly Pc[] {
  const dropped = new Set(gone);
  const stay = known
    .filter((pc) => !dropped.has(pc.key))
    .map((pc) => {
      const now = pcs.find((one) => one.key === pc.key);
      return now === undefined ? pc : movedTo(pc, now);
    });
  const fresh = pcs.flatMap(({ key, name, address }) =>
    address === null || dropped.has(key) || known.some((pc) => pc.key === key)
      ? []
      : [{ key, name, addresses: [address] }],
  );
  const next = [...stay, ...fresh];
  return next.length === 0 ? known : next;
}

export function reached(
  known: readonly Pc[],
  key: string,
  address: string,
): readonly Pc[] {
  const pc = known.find((one) => one.key === key);
  return pc === undefined
    ? known
    : [
        {
          ...pc,
          addresses: [
            address,
            ...pc.addresses.filter((one) => one !== address),
          ],
        },
        ...known.filter((one) => one.key !== key),
      ];
}
