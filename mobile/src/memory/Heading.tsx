import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { ICON_SMALL } from "../chat/look";
import type { MemorySection } from "../link/link";
import { Icon } from "../page/Icon";
import { palettes, useScheme } from "../theme";
import { headingIcon } from "./icons";

const DAY = "day";

export function Heading({
  section,
  first,
}: {
  readonly section: MemorySection;
  readonly first: boolean;
}) {
  const styles = useSheet();
  return (
    <View testID={`memory-section-${section.id}`}>
      {first ? null : <View style={styles.factPart} />}
      {section.name === "" ? null : <Named section={section} />}
    </View>
  );
}

function Named({ section }: { readonly section: MemorySection }) {
  const styles = useSheet();
  const { muted } = palettes[useScheme()];
  const icon = headingIcon(section.kind);
  if (icon === null) {
    return (
      <Text
        accessibilityRole="header"
        style={section.kind === DAY ? styles.factDay : styles.factRest}
      >
        {section.name}
      </Text>
    );
  }
  return (
    <View style={styles.factHeading}>
      <Icon name={icon} size={ICON_SMALL} color={muted} />
      <Text
        accessibilityRole="header"
        numberOfLines={1}
        style={styles.factHeadingName}
      >
        {section.name}
      </Text>
      {section.caption === "" ? null : (
        <Text numberOfLines={1} style={styles.factHeadingUnder}>
          {section.caption}
        </Text>
      )}
    </View>
  );
}
