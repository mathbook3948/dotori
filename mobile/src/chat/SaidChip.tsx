import { Text, View } from "react-native";
import { Icon } from "../page/Icon";
import { useWide } from "../room";
import { palettes, type Scheme } from "../theme";
import { keptTogether } from "./keep";
import { ICON, ICON_SMALL, type Sheet } from "./look";

export function CardMark({
  connector,
  scheme,
}: {
  readonly connector: boolean;
  readonly scheme: Scheme;
}) {
  const plugs = useWide() && connector;
  return (
    <Icon
      name={plugs ? "extension-puzzle-outline" : "lock-closed-outline"}
      size={ICON}
      wideSize={ICON_SMALL}
      color={palettes[scheme].muted}
    />
  );
}

export function SaidChip({
  said,
  under = "",
  connector,
  styles,
  scheme,
}: {
  readonly said: string;
  readonly under?: string;
  readonly connector: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <>
      <View testID="form-came" style={styles.outcome}>
        <CardMark connector={connector} scheme={scheme} />
        <Text style={styles.outcomeText}>{keptTogether(said)}</Text>
      </View>
      {under === "" ? null : (
        <Text style={styles.outcomeUnder}>{keptTogether(under)}</Text>
      )}
    </>
  );
}
