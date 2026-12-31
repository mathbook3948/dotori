import type {
  Link,
  LinkEvent,
  SiteIcon,
  SkillList,
  SkillPage,
} from "../link/link";
import type { Back } from "../back/store";
import { store, type Store } from "../store";

export type Leaving = "read" | "list" | "chat";

export type Edit = {
  readonly text: string;
  readonly base: string;
  readonly saving: string | null;
  readonly refused: string | null;
  readonly leaving: Leaving | null;
};

export type Opened = {
  readonly name: string;
  readonly page: SkillPage | null;
  readonly gone: boolean;
  readonly edit: Edit | null;
};

export type Shelf = {
  readonly list: SkillList | null;
  readonly opened: Opened | null;
  readonly icons: ReadonlyMap<string, SiteIcon>;
};

export type SkillsStore = Store<Shelf> & {
  readonly open: (name: string) => void;
  readonly remove: (page: SkillPage) => void;
  readonly edit: () => void;
  readonly write: (text: string) => void;
  readonly save: () => void;
  readonly leave: (to: Leaving) => boolean;
  readonly discard: () => void;
  readonly stay: () => void;
};

type Answer = Extract<LinkEvent, { readonly kind: "skill" }>;

function editAfter(edit: Edit | null, answer: Answer): Edit | null {
  if (edit === null || answer.skill === null) {
    return null;
  }
  if (answer.refused !== null) {
    return { ...edit, saving: null, refused: answer.refused };
  }
  if (!answer.changed) {
    const { text, base } = answer.skill;
    const kept = base !== edit.base && text.trim() === edit.text.trim();
    return kept ? null : edit;
  }
  return edit.text === edit.saving
    ? null
    : { ...edit, base: answer.skill.base, saving: null, refused: null };
}

export function skillsStore(link: Link, back: Back): SkillsStore {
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
          change({
            opened: {
              name,
              page: skill,
              gone: skill === null,
              edit: editAfter(opened.edit, event),
            },
          });
        } else if (event.kind === "again") {
          link.skills();
          if (opened !== null) {
            changeEdit({ saving: null });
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

  function changeEdit(to: Partial<Edit> | null) {
    const { opened } = shelf.snapshot();
    if (opened !== null && opened.edit !== null) {
      const edit = to === null ? null : { ...opened.edit, ...to };
      change({ opened: { ...opened, edit } });
    }
  }

  function leave(to: Leaving): boolean {
    const { opened } = shelf.snapshot();
    const edit = opened?.edit ?? null;
    if (edit !== null && edit.text !== opened?.page?.text) {
      changeEdit({ leaving: to });
      return false;
    }
    changeEdit(null);
    return true;
  }

  back.addEventListener("hardwareBackPress", () => {
    const editing = (shelf.snapshot().opened?.edit ?? null) !== null;
    if (editing) {
      leave("read");
    }
    return editing;
  });

  return {
    subscribe: shelf.subscribe,
    snapshot: shelf.snapshot,
    open(name) {
      change({ opened: { name, page: null, gone: false, edit: null } });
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
    edit() {
      const { opened } = shelf.snapshot();
      const page = opened?.page ?? null;
      if (opened === null || page === null) {
        return;
      }
      const { text, base } = page;
      const edit = { text, base, saving: null, refused: null, leaving: null };
      change({ opened: { ...opened, edit } });
    },
    write(text) {
      changeEdit({ text });
    },
    save() {
      const { opened } = shelf.snapshot();
      const edit = opened?.edit ?? null;
      if (opened === null || edit === null || edit.saving !== null) {
        return;
      }
      if (link.changeSkill(opened.name, edit.base, edit.text)) {
        changeEdit({ saving: edit.text });
      }
    },
    leave,
    discard() {
      changeEdit(null);
    },
    stay() {
      changeEdit({ leaving: null });
    },
  };
}
