import { use } from "react";
import { Text } from "react-native";
import type { Sheet } from "../chat/look";
import type { Mark } from "../link/link";
import { marked } from "./marked";
import { placesOf } from "./places";
import { Seeking } from "./seeking";

export function FoundText({
  text,
  marks,
  owner = false,
  styles,
}: {
  readonly text: string;
  readonly marks: readonly Mark[];
  readonly owner?: boolean;
  readonly styles: Sheet;
}) {
  return marked(text, marks).map((part) =>
    part.marked ? (
      <Text
        key={part.id}
        testID="find-mark"
        style={owner ? styles.findMarkOwner : styles.findMark}
      >
        {part.text}
      </Text>
    ) : (
      part.text
    ),
  );
}

export function Sought({
  text,
  owner = false,
  styles,
}: {
  readonly text: string;
  readonly owner?: boolean;
  readonly styles: Sheet;
}) {
  const query = use(Seeking);
  return query === "" ? (
    text
  ) : (
    <FoundText
      text={text}
      marks={placesOf(text, query)}
      owner={owner}
      styles={styles}
    />
  );
}
