import { getDocumentAsync } from "expo-document-picker";
import {
  launchCameraAsync,
  launchImageLibraryAsync,
  UIImagePickerPreferredAssetRepresentationMode,
} from "expo-image-picker";
import type { Draft } from "../chat/store";
import { isImage, namedAs, pastCarrying, sizeOf } from "./names";
import { base64Of } from "./read";

let picks = 0;

async function drafted(
  name: string,
  { uri, file }: { readonly uri: string; readonly file?: Blob | undefined },
  image: boolean,
  bytes: number | null | undefined,
): Promise<Draft> {
  picks += 1;
  const id = `${String(picks)}:${name}`;
  if (pastCarrying(bytes)) {
    return { id, name, data: "", size: bytes ?? 0, image, uri };
  }
  const data = await base64Of(uri, file);
  return { id, name, data, size: sizeOf(data), image, uri };
}

export async function photos(): Promise<Draft[]> {
  const picked = await launchImageLibraryAsync({
    mediaTypes: ["images"],
    allowsMultipleSelection: true,
    preferredAssetRepresentationMode:
      UIImagePickerPreferredAssetRepresentationMode.Compatible,
  });
  if (picked.canceled) {
    return [];
  }
  return Promise.all(
    picked.assets.map((asset) =>
      drafted(
        namedAs(asset.fileName ?? null, asset.uri),
        asset,
        true,
        asset.fileSize,
      ),
    ),
  );
}

export async function camera(): Promise<Draft[]> {
  const taken = await launchCameraAsync({ mediaTypes: ["images"] });
  if (taken.canceled) {
    return [];
  }
  return Promise.all(
    taken.assets.map((asset) =>
      drafted(
        namedAs(asset.fileName ?? null, asset.uri),
        asset,
        true,
        asset.fileSize,
      ),
    ),
  );
}

export async function files(): Promise<Draft[]> {
  const picked = await getDocumentAsync({
    multiple: true,
    copyToCacheDirectory: true,
  });
  if (picked.canceled) {
    return [];
  }
  return Promise.all(
    picked.assets.map((asset) =>
      drafted(asset.name, asset, isImage(asset.name), asset.size),
    ),
  );
}

export async function given(held: readonly File[]): Promise<Draft[]> {
  const read = await Promise.allSettled(
    held.map((file) =>
      drafted(
        file.name,
        { uri: URL.createObjectURL(file), file },
        isImage(file.name),
        file.size,
      ),
    ),
  );
  return read.flatMap((one) => (one.status === "fulfilled" ? [one.value] : []));
}
