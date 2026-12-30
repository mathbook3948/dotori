export type Tab = {
  readonly turn: () => Promise<void>;
  readonly held: (give: () => void) => () => void;
};

export function oneTab(
  others: (told: () => void) => () => void,
  focused: (then: () => void) => void,
  hasFocus: () => boolean,
): Tab {
  let given = false;
  let give: (() => void) | null = null;
  let waiting: readonly (() => void)[] = [];

  function take() {
    given = false;
    const ready = waiting;
    waiting = [];
    for (const go of ready) {
      go();
    }
  }

  const tellOthers = others(() => {
    given = true;
    give?.();
  });
  focused(take);

  return {
    turn: () =>
      given && !hasFocus()
        ? new Promise((go) => {
            waiting = [...waiting, go];
          })
        : Promise.resolve(),
    held(letGo) {
      given = false;
      give = letGo;
      tellOthers();
      return () => {
        if (give === letGo) {
          give = null;
        }
      };
    },
  };
}
