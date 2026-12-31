import type { Ionicons } from "@expo/vector-icons";
import type { ComponentProps } from "react";
import type { icons } from "../icons.gen";

export type Glyph = ComponentProps<typeof Ionicons>["name"];

export const ON_THE_PC: Partial<Record<Glyph, keyof typeof icons>> = {
  add: "plus",
  "alarm-outline": "clock",
  "alert-circle-outline": "error",
  "arrow-undo-outline": "reply",
  "book-outline": "skill",
  "chatbubble-outline": "bubble",
  checkmark: "check",
  "chevron-back": "back",
  "chevron-down": "chevron",
  "chevron-forward": "chevron-right",
  "chevron-up": "chevron-up",
  close: "close",
  "copy-outline": "copy",
  "document-outline": "file",
  "document-text-outline": "notebook",
  "ellipsis-horizontal": "dots",
  "lock-closed-outline": "lock",
  menu: "menu",
  "pencil-outline": "pencil",
  search: "search",
  "settings-outline": "settings",
  "stop-circle-outline": "stop",
  "trash-outline": "trash",
};
