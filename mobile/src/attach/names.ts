import { CARRIED_MOST } from "../link/link";

const IMAGES = /\.(png|jpe?g|gif|webp|heic|heif|bmp)$/i;

export function isImage(name: string): boolean {
  return IMAGES.test(name);
}

export function sizeOf(data: string): number {
  const padding = data.endsWith("==") ? 2 : data.endsWith("=") ? 1 : 0;
  return (data.length / 4) * 3 - padding;
}

export function pastCarrying(bytes: number | null | undefined): boolean {
  return typeof bytes === "number" && bytes > CARRIED_MOST;
}

function extensionOf(path: string): string {
  const name = path.split(/[\\/?#]/).at(-1) ?? "";
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot) : "";
}

export function namedAs(name: string | null, uri: string): string {
  const real = extensionOf(uri);
  if (name === null || name === "") {
    return `photo${real || ".jpg"}`;
  }
  if (real === "" || extensionOf(name).toLowerCase() === real.toLowerCase()) {
    return name;
  }
  const dot = name.lastIndexOf(".");
  return `${dot > 0 ? name.slice(0, dot) : name}${real}`;
}

export function kindOf(name: string): string {
  return extensionOf(name).slice(1).toUpperCase();
}
