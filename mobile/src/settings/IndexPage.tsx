import { useRouter } from "expo-router";
import { FlatList, View } from "react-native";
import type { SettingsPart } from "../link/link";
import { pageSheets } from "../page/look";
import { Page } from "../page/Page";
import { Group, OpensRow, type Icon } from "../page/Rows";
import { useScheme } from "../theme";
import { USAGE } from "../usage/where";
import { words } from "../words";
import { settingFor } from "./where";

type Said = {
  [Key in keyof typeof words]: string extends (typeof words)[Key] ? Key : never;
}[keyof typeof words];

type Entry = {
  readonly id: SettingsPart | "usage";
  readonly icon: Icon;
  readonly label: Said;
};

type Shelf = { readonly id: string; readonly entries: readonly Entry[] };

const SHELVES: readonly Shelf[] = [
  {
    id: "assistant",
    entries: [
      { id: "general", icon: "options-outline", label: "partGeneral" },
      {
        id: "instructions",
        icon: "document-text-outline",
        label: "partInstructions",
      },
      { id: "model", icon: "sparkles-outline", label: "partModel" },
    ],
  },
  {
    id: "outside",
    entries: [
      {
        id: "connectors",
        icon: "git-network-outline",
        label: "partConnectors",
      },
      { id: "vault", icon: "lock-closed-outline", label: "partVault" },
    ],
  },
  {
    id: "self",
    entries: [
      { id: "usage", icon: "stats-chart-outline", label: "usage" },
      { id: "about", icon: "information-circle-outline", label: "partAbout" },
    ],
  },
];

export function IndexPage() {
  const styles = pageSheets[useScheme()];
  const router = useRouter();

  function opened(entry: Entry) {
    router.navigate(entry.id === "usage" ? USAGE : settingFor(entry.id));
  }

  return (
    <Page testID="settings" title={words.settings}>
      <FlatList
        data={SHELVES}
        keyExtractor={(shelf) => shelf.id}
        renderItem={({ item }) => (
          <Group>
            {item.entries.map((entry) => (
              <OpensRow
                key={entry.id}
                testID={`settings-${entry.id}`}
                icon={entry.icon}
                label={words[entry.label]}
                onOpen={() => opened(entry)}
              />
            ))}
          </Group>
        )}
        ItemSeparatorComponent={() => <View style={styles.gap} />}
        contentContainerStyle={styles.list}
      />
    </Page>
  );
}
