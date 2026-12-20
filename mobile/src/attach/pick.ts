import { getDocumentAsync } from "expo-document-picker";
import {
  launchCameraAsync,
  launchImageLibraryAsync,
  UIImagePickerPreferredAssetRepresentationMode,
} from "expo-image-picker";
import type { Draft } from "../chat/store";
import { isImage, namedAs, sizeOf } from "./names";
import { base64Of } from "./read";

let picks = 0;

async function drafted(
  name: string,
  { uri, file }: { readonly uri: string; readonly file?: Blob | undefined },
  image: boolean,
): Promise<Draft> {
  const data = await base64Of(uri, file);
  picks += 1;
  return {
    id: `${String(picks)}:${name}`,
    name,
    data,
    size: sizeOf(data),
    image,
    uri,
  };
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
      drafted(namedAs(asset.fileName ?? null, asset.uri), asset, true),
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
      drafted(namedAs(asset.fileName ?? null, asset.uri), asset, true),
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
      drafted(asset.name, asset, isImage(asset.name)),
    ),
  );
}
