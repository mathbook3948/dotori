import type { Link, SkillList, SkillPage } from "../link/link";

export type Opened = {
  readonly name: string;
  readonly page: SkillPage | null;
  readonly gone: boolean;
};

export type Shelf = {
  readonly list: SkillList | null;
  readonly opened: Opened | null;
};

export type SkillsStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Shelf;
  readonly open: (name: string) => void;
  readonly remove: (page: SkillPage) => void;
  readonly confirm: (page: SkillPage) => void;
};

export function skillsStore(link: Link): SkillsStore {
  const listeners = new Set<() => void>();
  let shelf: Shelf = { list: null, opened: null };
  let unhear: (() => void) | null = null;

  function change(next: Shelf) {
    shelf = next;
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          if (event.kind === "skills") {
            change({ ...shelf, list: event.list });
          } else if (
            event.kind === "skill" &&
            event.name === shelf.opened?.name
          ) {
            change({
              ...shelf,
              opened: {
                name: event.name,
                page: event.skill,
                gone: event.skill === null,
              },
            });
          } else if (event.kind === "again") {
            link.skills();
            if (shelf.opened !== null) {
              link.skill(shelf.opened.name);
            }
          }
        });
        link.skills();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => shelf,
    open(name) {
      change({ ...shelf, opened: { name, page: null, gone: false } });
      link.skill(name);
    },
    confirm(page) {
      if (link.confirmSkill(page.name, page.base)) {
        link.skill(page.name);
      }
    },
    remove(page) {
      if (!link.removeSkill(page.name, page.base)) {
        return;
      }
      const list = shelf.list;
      change({
        opened: null,
        list:
          list === null
            ? null
            : {
                ...list,
                failed: null,
                skills: list.skills.filter((row) => row.name !== page.name),
              },
      });
    },
  };
}
