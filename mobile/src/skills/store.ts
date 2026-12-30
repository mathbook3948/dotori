import type { Link, SiteIcon, SkillList, SkillPage } from "../link/link";
import { store, type Store } from "../store";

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

export type SkillsStore = Store<Shelf> & {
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
  const shelf = store<Shelf>(
    { list: null, opened: null, icons: new Map() },
    () => {
      const unhear = link.open((event) => {
        const { opened } = shelf.snapshot();
        if (event.kind === "skills") {
          change({ list: event.list });
        } else if (event.kind === "siteIcons") {
          change({
            icons: new Map(event.icons.map((icon) => [icon.site, icon])),
          });
        } else if (event.kind === "skill" && event.name === opened?.name) {
          const { name, skill } = event;
          change({ opened: { name, page: skill, gone: skill === null } });
        } else if (event.kind === "again") {
          link.skills();
          if (opened !== null) {
            link.skill(opened.name);
          }
        }
      });
      link.skills();
      const { opened } = shelf.snapshot();
      if (opened?.page === null && !opened.gone) {
        link.skill(opened.name);
      }
      return unhear;
    },
  );

  function change(to: Partial<Shelf>) {
    shelf.change({ ...shelf.snapshot(), ...to });
  }

  return {
    subscribe: shelf.subscribe,
    snapshot: shelf.snapshot,
    open(name) {
      change({ opened: { name, page: null, gone: false } });
      if (shelf.watched()) {
        link.skill(name);
      }
    },
    remove(page) {
      if (!link.removeSkill(page.name, page.base)) {
        return;
      }
      const { list } = shelf.snapshot();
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
