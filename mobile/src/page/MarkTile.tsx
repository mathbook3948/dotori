import { View } from "react-native";
import { SvgXml } from "react-native-svg";
import { useSheet } from "../chat/desk";
import { MARK_ICON } from "./formParts";
import { palettes, useScheme } from "../theme";

export function MarkTile({ xml }: { readonly xml: string | undefined }) {
  const styles = useSheet();
  const { text } = palettes[useScheme()];
  return (
    <View style={styles.tableMark}>
      {xml === undefined ? null : (
        <SvgXml xml={xml} width={MARK_ICON} height={MARK_ICON} color={text} />
      )}
    </View>
  );
}
