import { Directory, File, FileMode } from "expo-file-system";
import { shareAsync } from "expo-sharing";
import { Platform } from "react-native";
import { done } from "../feel";

const STEP = 1024 * 1024;

export const SAVES = Platform.OS === "android";

export async function share(uri: string): Promise<void> {
  await shareAsync(uri).catch(() => null);
}

export async function open(uri: string): Promise<void> {
  const file = new File(uri);
  try {
    if (await File.canPreview(file)) {
      await File.preview(file);
      return;
    }
  } catch {
    await share(uri);
    return;
  }
  await share(uri);
}

export async function save(uri: string): Promise<void> {
  try {
    const from = new File(uri);
    const folder: Directory = await Directory.pickDirectoryAsync();
    const to = folder.createFile(from.name, from.type || null);
    const reading = from.open(FileMode.ReadOnly);
    const writing = to.open(FileMode.WriteOnly);
    try {
      for (let left = from.size; left > 0; left -= STEP) {
        // react-doctor-disable-next-line react-doctor/async-await-in-loop
        await writing.writeBytes(await reading.readBytes(Math.min(STEP, left)));
      }
    } finally {
      reading.close();
      writing.close();
    }
    done();
  } catch {
    return;
  }
}
