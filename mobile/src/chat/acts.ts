import type { Ionicons } from "@expo/vector-icons";
import { setStringAsync } from "expo-clipboard";
import type { ComponentProps } from "react";
import { Platform, Share } from "react-native";
import type { Line, Quote } from "../link/link";
import { done } from "../feel";
import { words } from "../words";
import { quotable } from "./quote";
import { chat } from ".";

type Icon = ComponentProps<typeof Ionicons>["name"];

export type Act = {
  readonly id: string;
  readonly label: string;
  readonly icon: Icon;
  readonly act: () => void;
};

export const SHARE_ICON: Icon =
  Platform.OS === "android" ? "share-social-outline" : "share-outline";

export function actsOn(line: Line, onQuote: (quote: Quote) => void): Act[] {
  const quote = line.quote;
  return [
    ...(quotable(line)
      ? [
          {
            id: "reply",
            label: words.reply,
            icon: "arrow-undo-outline" as const,
            act: () => chat.reply(line),
          },
        ]
      : []),
    ...(line.text.trim() === "" ? [] : saying(line)),
    ...(quote === null
      ? []
      : [
          {
            id: "quoted",
            label: words.toQuoted,
            icon: "return-up-back-outline" as const,
            act: () => {
              chat.letGo();
              onQuote(quote);
            },
          },
        ]),
  ];
}

function saying(line: Line): Act[] {
  return [
    {
      id: "copy",
      label: words.copy,
      icon: "copy-outline",
      act: () => {
        chat.letGo();
        void setStringAsync(line.text).then(done);
      },
    },
    {
      id: "share",
      label: words.share,
      icon: SHARE_ICON,
      act: () => {
        chat.letGo();
        void Share.share({ message: line.text }).catch(() => null);
      },
    },
  ];
}
