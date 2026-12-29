import { Directory, File, Paths } from "expo-file-system";
import { plainName } from "./name";
import { ratio } from "./ratio";
import type { Place } from "./store";

const FOLDER = "sent";
let kept = 0;

export function clearPlace() {
  try {
    const folder = new Directory(Paths.cache, FOLDER);
    if (folder.exists) {
      folder.delete();
    }
  } catch {
    return;
  }
}

clearPlace();

export const place: Place = {
  ratio,
  start(name) {
    kept += 1;
    const file = new File(Paths.cache, FOLDER, String(kept), plainName(name));
    file.create({ intermediates: true, overwrite: true });
    return {
      put(data) {
        file.writeSync(data, { encoding: "base64", append: true });
      },
      done: () => file.uri,
      drop() {
        if (file.exists) {
          file.delete();
        }
      },
    };
  },
};
