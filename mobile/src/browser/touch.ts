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

export type View = {
  readonly zoom: number;
  readonly x: number;
  readonly y: number;
};

export const WHOLE: View = { zoom: 1, x: 0, y: 0 };

export const DEEPEST = 5;

export function kept(view: View, area: Area): View {
  const zoom = Math.min(DEEPEST, Math.max(1, view.zoom));
  const clamp = (at: number, side: number) =>
    Math.min(0, Math.max(side - side * zoom, at));
  return { zoom, x: clamp(view.x, area.width), y: clamp(view.y, area.height) };
}

export function zoomed(
  view: View,
  focal: OnPage,
  change: number,
  area: Area,
): View {
  const zoom = Math.min(DEEPEST, Math.max(1, view.zoom * change));
  const grown = zoom / view.zoom;
  return kept(
    {
      zoom,
      x: focal.x - (focal.x - view.x) * grown,
      y: focal.y - (focal.y - view.y) * grown,
    },
    area,
  );
}

export function panned(view: View, moved: OnPage, area: Area): View {
  return kept({ ...view, x: view.x + moved.x, y: view.y + moved.y }, area);
}

export function unzoomed(at: OnPage, view: View): OnPage {
  return { x: (at.x - view.x) / view.zoom, y: (at.y - view.y) / view.zoom };
}

export function pointed(at: OnPage, area: Area, picture: Picture): OnPage {
  const shown = shownIn(area, picture);
  return {
    x: shown.left + (at.x / picture.width) * shown.width,
    y: shown.top + (at.y / picture.height) * shown.height,
  };
}

export function nudged(
  pointer: OnPage,
  moved: OnPage,
  picture: Picture,
): OnPage {
  return {
    x: Math.min(picture.width, Math.max(0, pointer.x + moved.x)),
    y: Math.min(picture.height, Math.max(0, pointer.y + moved.y)),
  };
}
