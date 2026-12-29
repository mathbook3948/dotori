import { Image } from "react-native";

export function ratio(uri: string): Promise<number> {
  return new Promise((resolve, reject) => {
    Image.getSize(
      uri,
      (width, height) => resolve(width > 0 && height > 0 ? width / height : 1),
      reject,
    );
  });
}
