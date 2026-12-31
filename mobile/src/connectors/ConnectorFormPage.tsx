import { useLocalSearchParams, useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { View } from "react-native";
import { useSheet } from "../chat/desk";
import { FormHead, FormScroll } from "../entries/Form";
import type { ConnectorList, ConnectorPreset } from "../link/link";
import { Arrived } from "../page/Arrived";
import { WideFields } from "../entries/WideForm";
import { PaneTop } from "../page/Pane";
import {
  SettingsBody,
  SettingsHead,
  SettingsPane,
} from "../settings/SettingsPane";
import { useWide } from "../room";
import { Page } from "../page/Page";
import { filled, words } from "../words";
import { McpForm, type Draft } from "./ConnectorForm";
import { ADD_ITEM, CONNECTORS, OWN_PRESET } from "./where";
import { connectors } from ".";

const OWN_DRAFT: Draft = {
  name: "",
  byProgram: false,
  address: "",
  program: "",
  args: "",
  token: "",
  clientId: "",
  clientSecret: "",
  ask: "auto",
};

const OWN_TARGET = { id: OWN_PRESET } as const;

function draftOf(preset: ConnectorPreset | null): Draft {
  return preset === null
    ? OWN_DRAFT
    : {
        ...OWN_DRAFT,
        name: preset.id,
        address: preset.address,
        ask: preset.ask,
      };
}

export function ConnectorFormPage() {
  const { preset: presetParam = OWN_PRESET } = useLocalSearchParams<{
    preset?: string;
  }>();
  const router = useRouter();
  const wide = useWide();
  const styles = useSheet();
  const { list } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const preset =
    presetParam === OWN_PRESET
      ? null
      : (list?.presets.find((entry) => entry.id === presetParam) ?? null);

  const title =
    preset === null
      ? words.connectorOwn
      : filled(words.connectorAddNamed, { name: preset.title });

  if (wide) {
    return (
      <SettingsPane testID="connector-form-page" section="connectors">
        <SettingsHead>
          <PaneTop title={title} closes={false} onBack={() => router.back()} />
        </SettingsHead>
        <SettingsBody>
          <Arrived
            value={list}
            render={(arrived, away) => (
              <View style={styles.formCard}>
                <WideFields>
                  <NewForm list={arrived} preset={preset} away={away} />
                </WideFields>
              </View>
            )}
          />
        </SettingsBody>
      </SettingsPane>
    );
  }
  return (
    <Page testID="connector-form-page" form title={title}>
      <Arrived
        value={list}
        render={(arrived, away) => (
          <FormScroll>
            {preset === null ? null : (
              <FormHead
                of="connector"
                icon={null}
                title={preset.title}
                under={preset.about}
                lines={2}
              />
            )}
            <NewForm list={arrived} preset={preset} away={away} />
          </FormScroll>
        )}
      />
    </Page>
  );
}

function NewForm({
  list,
  preset,
  away,
}: {
  readonly list: ConnectorList;
  readonly preset: ConnectorPreset | null;
  readonly away: boolean;
}) {
  const router = useRouter();
  const { saving } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const target = preset ?? OWN_TARGET;

  function add({ name, byProgram, address, program, args, token, ask }: Draft) {
    connectors.addMcp(
      {
        preset: preset?.id ?? null,
        name,
        byProgram,
        address,
        program,
        args,
        token,
        ask,
      },
      () => router.dismissTo(CONNECTORS),
    );
  }

  return (
    <McpForm
      key={target.id}
      initialDraft={draftOf(preset)}
      picksKind={preset === null}
      hasWhere
      tokenPlaceholder={
        preset?.pcOnly === false ? words.connectorToken : words.optional
      }
      tokenPage={preset?.tokenPage ?? null}
      clientSecretPlaceholder={null}
      options={list.mcpAsks}
      askLabel={null}
      note={list.note?.item === ADD_ITEM ? list.note : null}
      busy={saving === ADD_ITEM}
      away={away}
      saveLabel={words.connectorAddButton}
      onSave={add}
    />
  );
}
