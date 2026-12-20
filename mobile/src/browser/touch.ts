import type { OnPage, Picture } from "./screen";

export type Area = { readonly width: number; readonly height: number };

export type Shown = {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
};

export function shownIn(area: Area, picture: Picture): Shown {
  const scale = Math.min(
    area.width / picture.width,
    area.height / picture.height,
  );
  const width = picture.width * scale;
  const height = picture.height * scale;
  return {
    left: (area.width - width) / 2,
    top: (area.height - height) / 2,
    width,
    height,
  };
}

export function onPage(
  at: OnPage,
  area: Area,
  picture: Picture,
): OnPage | null {
  const shown = shownIn(area, picture);
  if (shown.width <= 0 || shown.height <= 0) {
    return null;
  }
  const x = (at.x - shown.left) / shown.width;
  const y = (at.y - shown.top) / shown.height;
  if (x < 0 || x > 1 || y < 0 || y > 1) {
    return null;
  }
  return { x: x * picture.width, y: y * picture.height };
}

export function pageMoved(moved: OnPage, area: Area, picture: Picture): OnPage {
  const shown = shownIn(area, picture);
  const scale = shown.width > 0 ? picture.width / shown.width : 1;
  return { x: moved.x * scale, y: moved.y * scale };
}
