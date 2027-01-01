import { Text } from "react-native";
import type { AskRow } from "../link/link";
import type { Scheme } from "../theme";
import { keptTogether } from "./keep";
import { LongText, WholeText } from "./LongText";
import type { Sheet } from "./look";
import { useFirstRows } from "./useFirstRows";

export function AskValue({
  row,
  whole,
  styles,
  scheme,
}: {
  readonly row: AskRow;
  readonly whole: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const firstRows = useFirstRows();
  const look = row.code ? "askCode" : "askValue";
  const shown = firstRows(row.value);
  if (shown === null) {
    return (
      <Text style={styles[look]}>
        {row.code ? row.value : keptTogether(row.value)}
      </Text>
    );
  }
  return whole ? (
    <WholeText text={row.value} look={look} styles={styles} />
  ) : (
    <LongText
      title={row.label}
      text={row.value}
      shown={shown}
      look={look}
      styles={styles}
      scheme={scheme}
    />
  );
}
