import type { ReactNode } from "react";
import {
  Pressable,
  type AccessibilityRole,
  type AccessibilityState,
  type GestureResponderEvent,
} from "react-native";
import type { Sheet } from "../chat/look";
import { useWide } from "../room";
import { useHover } from "./hover";

export function Press({
  testID,
  label,
  role = "button",
  state,
  disabled = false,
  styles,
  look,
  over = "over",
  lit = false,
  onPress,
  children,
}: {
  readonly testID: string;
  readonly label?: string;
  readonly role?: AccessibilityRole;
  readonly state?: AccessibilityState;
  readonly disabled?: boolean;
  readonly styles: Sheet;
  readonly look: Pressed;
  readonly over?: "over" | "overDanger" | "overMain" | "overRow";
  readonly lit?: boolean;
  readonly onPress: (event: GestureResponderEvent) => void;
  readonly children: ReactNode;
}) {
  const { hovered, enter, leave } = useHover();
  const wide = useWide();
  return (
    <Pressable
      testID={testID}
      accessibilityRole={role}
      accessibilityLabel={label}
      accessibilityState={state}
      disabled={disabled}
      onHoverIn={enter}
      onHoverOut={leave}
      onPress={onPress}
      style={[styles[look], wide && (hovered || lit) ? styles[over] : null]}
    >
      {children}
    </Pressable>
  );
}

type Pressed =
  | "allowButton"
  | "declineButton"
  | "foldButton"
  | "laterButton"
  | "quietButton"
  | "retryButton"
  | "iconButton"
  | "inviteRevoke"
  | "lineMetaCopy"
  | "menuItem"
  | "shelfHead"
  | "shelfRow"
  | "shelfSettings"
  | "factAround"
  | "factButton"
  | "factButtonAway"
  | "factHeadingOpens"
  | "navRow"
  | "navRowOn"
  | "deskAdd"
  | "pickRow"
  | "pickRowOn"
  | "pickTold"
  | "pickToldOn"
  | "runnerAdd"
  | "runnerEnter"
  | "runnerText"
  | "stripButton"
  | "tableButton"
  | "tableButtonAway"
  | "topicAddIcon"
  | "topicMoreButton";
