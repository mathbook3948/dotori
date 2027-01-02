import { once } from "./once";
import type { Scheme } from "./theme";

const unmade: Readonly<Record<Scheme, Set<() => unknown>>> = {
  light: new Set(),
  dark: new Set(),
};

function makeAll(scheme: Scheme) {
  const makers = unmade[scheme];
  for (const make of makers) {
    makers.delete(make);
    make();
  }
}

export function perScheme<T>(
  make: (scheme: Scheme) => T,
): Readonly<Record<Scheme, T>> {
  const light = once(() => make("light"));
  const dark = once(() => make("dark"));
  unmade.light.add(light);
  unmade.dark.add(dark);
  return {
    get light() {
      makeAll("light");
      return light();
    },
    get dark() {
      makeAll("dark");
      return dark();
    },
  };
}
