import { Image, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { moving } from "../chat/motion";
import type { SiteIcon } from "../link/link";
import { useSheet } from "../chat/desk";
import { useWide } from "../room";
import { useScheme } from "../theme";
import { initialOf } from "./filter";
import { entrySheets } from "./look";

export type MarkOf = "vault" | "connector";

export function Mark(marked: {
  readonly of: MarkOf;
  readonly label: string;
  readonly icon: SiteIcon | null;
}) {
  const look = useWide() ? "table" : "card";
  return (
    <Tile of={marked.of} label={marked.label} icon={marked.icon} look={look} />
  );
}

function useLooks(look: "table" | "card") {
  const wide = useSheet();
  const styles = entrySheets[useScheme()];
  return look === "table"
    ? {
        tile: wide.tableMark,
        picture: wide.tableMarkPicture,
        letter: wide.tableMarkLetter,
      }
    : {
        tile: styles.mark,
        picture: styles.markPicture,
        letter: styles.markLetter,
      };
}

function Tile({
  of,
  label,
  icon,
  look,
}: {
  readonly of: MarkOf;
  readonly label: string;
  readonly icon: SiteIcon | null;
  readonly look: "table" | "card";
}) {
  const styles = useLooks(look);
  if (icon?.reading === true) {
    return (
      <Animated.View
        testID={`${of}-mark-reading`}
        style={[styles.tile, moving.breathing]}
      />
    );
  }
  const picture = icon?.picture ?? null;
  return (
    <View style={styles.tile}>
      {picture === null ? (
        <Text style={styles.letter}>{initialOf(label)}</Text>
      ) : (
        <Image
          testID={`${of}-mark-picture`}
          source={{ uri: `data:image/png;base64,${picture}` }}
          style={styles.picture}
        />
      )}
    </View>
  );
}
