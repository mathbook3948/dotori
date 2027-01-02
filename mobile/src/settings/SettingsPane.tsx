import { useSyncExternalStore } from "react";
import { useRouter, type Href } from "expo-router";
import type { ReactNode } from "react";
import { ScrollView, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { SIDES } from "../room";
import { useSheet } from "../chat/desk";
import { CONNECTORS } from "../connectors/where";
import type { Glyph } from "../page/glyphs";
import { NavItem } from "../page/NavItem";
import { PaneHead, useToChat } from "../page/Pane";
import { PickMenu } from "../picking/PickMenu";
import { SETTINGS, USAGE } from "../usage/where";
import { VAULT } from "../vault/where";
import { persona } from "../persona";
import { words } from "../words";
import { ABOUT, settingFor } from "./where";

export type Section =
  | "profile"
  | "desk"
  | "model"
  | "sub-sessions"
  | "usage"
  | "messengers"
  | "connectors"
  | "vault"
  | "devices"
  | "about";

type Place = {
  readonly id: Section;
  readonly icon: Glyph;
  readonly label: string;
  readonly to: Href;
};

type Shelf = {
  readonly id: string;
  readonly name: string;
  readonly places: readonly Place[];
};

function shelves(assistant: string): readonly Shelf[] {
  return [
    {
      id: "assistant",
      name: assistant,
      places: [
        {
          id: "profile",
          icon: "person-outline",
          label: words.partProfile,
          to: SETTINGS,
        },
        {
          id: "desk",
          icon: "options-outline",
          label: words.partGeneral,
          to: settingFor("general"),
        },
      ],
    },
    {
      id: "ai",
      name: words.shelfAi,
      places: [
        {
          id: "model",
          icon: "hardware-chip-outline",
          label: words.partModel,
          to: settingFor("model"),
        },
        {
          id: "sub-sessions",
          icon: "git-network-outline",
          label: words.partSubSessions,
          to: settingFor("sub_sessions"),
        },
        {
          id: "usage",
          icon: "bar-chart-outline",
          label: words.usage,
          to: USAGE,
        },
      ],
    },
    {
      id: "connections",
      name: words.shelfConnections,
      places: [
        {
          id: "messengers",
          icon: "chatbubble-outline",
          label: words.partMessengers,
          to: settingFor("messengers"),
        },
        {
          id: "connectors",
          icon: "extension-puzzle-outline",
          label: words.partConnectors,
          to: CONNECTORS,
        },
        {
          id: "vault",
          icon: "lock-closed-outline",
          label: words.partVault,
          to: VAULT,
        },
        {
          id: "devices",
          icon: "desktop-outline",
          label: words.partDevices,
          to: settingFor("devices"),
        },
      ],
    },
    {
      id: "about",
      name: "",
      places: [
        {
          id: "about",
          icon: "information-circle-outline",
          label: words.partAbout,
          to: ABOUT,
        },
      ],
    },
  ];
}

export function SettingsPane({
  testID,
  section,
  children,
}: {
  readonly testID: string;
  readonly section: Section;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  return (
    <SafeAreaView testID={testID} edges={SIDES} style={styles.deskRoom}>
      <View style={styles.deskInside}>
        <ScrollView
          style={styles.deskNav}
          contentContainerStyle={styles.deskNavInside}
        >
          <Sections section={section} />
        </ScrollView>
        <View style={styles.deskPanel}>{children}</View>
      </View>
      <PickMenu />
    </SafeAreaView>
  );
}

export function SettingsHead({ children }: { readonly children: ReactNode }) {
  const styles = useSheet();
  return (
    <View style={styles.deskHead}>
      <PaneHead>{children}</PaneHead>
    </View>
  );
}

export function SettingsBody({ children }: { readonly children: ReactNode }) {
  const styles = useSheet();
  return (
    <ScrollView
      style={styles.paneBody}
      contentContainerStyle={styles.deskBody}
      keyboardShouldPersistTaps="handled"
    >
      {children}
    </ScrollView>
  );
}

function Sections({ section }: { readonly section: Section }) {
  const styles = useSheet();
  const toChat = useToChat();
  const { name } = useSyncExternalStore(persona.subscribe, persona.snapshot);
  return (
    <>
      <View style={styles.deskBack}>
        <NavItem
          testID="back-to-chat"
          icon="chevron-back"
          label={words.toChat}
          onPress={toChat}
        />
      </View>
      {shelves(name).map((shelf) => (
        <Shown key={shelf.id} shelf={shelf} section={section} />
      ))}
    </>
  );
}

function Shown({
  shelf,
  section,
}: {
  readonly shelf: Shelf;
  readonly section: Section;
}) {
  const styles = useSheet();
  const router = useRouter();
  return (
    <>
      {shelf.name === "" ? (
        <View style={styles.deskSeam} />
      ) : (
        <Text style={styles.deskShelf}>{shelf.name}</Text>
      )}
      {shelf.places.map((place) => (
        <NavItem
          key={place.id}
          testID={`section-${place.id}`}
          icon={place.icon}
          label={place.label}
          on={place.id === section}
          onPress={() => router.replace(place.to)}
        />
      ))}
    </>
  );
}
