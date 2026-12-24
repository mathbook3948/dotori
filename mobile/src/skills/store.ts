import type { Link, SiteIcon, SkillList, SkillPage } from "../link/link";

export type Opened = {
  readonly name: string;
  readonly page: SkillPage | null;
  readonly gone: boolean;
};

export type Shelf = {
  readonly list: SkillList | null;
  readonly opened: Opened | null;
  readonly icons: ReadonlyMap<string, SiteIcon>;
};

export type SkillsStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Shelf;
  readonly open: (name: string) => void;
  readonly remove: (page: SkillPage) => void;
};

export function iconOf(
  icons: ReadonlyMap<string, SiteIcon>,
  site: string | null,
): SiteIcon | null {
  return site === null ? null : (icons.get(site) ?? null);
}

export function skillsStore(link: Link): SkillsStore {
  const listeners = new Set<() => void>();
  let shelf: Shelf = { list: null, opened: null, icons: new Map() };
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
          } else if (event.kind === "siteIcons") {
            change({
              ...shelf,
              icons: new Map(event.icons.map((icon) => [icon.site, icon])),
            });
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
        if (shelf.opened?.page === null && !shelf.opened.gone) {
          link.skill(shelf.opened.name);
        }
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
      if (unhear !== null) {
        link.skill(name);
      }
    },
    remove(page) {
      if (!link.removeSkill(page.name, page.base)) {
        return;
      }
      const list = shelf.list;
      change({
        ...shelf,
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
