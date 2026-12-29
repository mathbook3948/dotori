import { Directory, File, Paths } from "expo-file-system";
import { clearPlace } from "../sent/place";
import type { Drawer } from "./shelf";

const FOLDER = "conversations";

function folder(): Directory {
  return new Directory(Paths.cache, FOLDER);
}

function tried<T>(act: () => T, otherwise: T): T {
  try {
    return act();
  } catch {
    return otherwise;
  }
}

export const fileDrawer: Drawer = {
  names: () =>
    tried(() => {
      const kept = folder();
      return kept.exists ? kept.list().map((file) => file.name) : [];
    }, []),
  read: (name) =>
    tried(() => {
      const file = new File(folder(), name);
      return file.exists ? file.textSync() : null;
    }, null),
  write: (name, words) =>
    tried(() => {
      const file = new File(folder(), name);
      file.create({ intermediates: true, overwrite: true });
      file.writeSync(words);
    }, undefined),
  forget: (name) => tried(() => new File(folder(), name).delete(), undefined),
  clear: clearPlace,
};
