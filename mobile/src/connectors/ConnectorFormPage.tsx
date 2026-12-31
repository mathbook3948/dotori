import { useLocalSearchParams, useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { FormHead, FormScroll } from "../entries/Form";
import type { ConnectorPreset } from "../link/link";
import { Arrived } from "../page/Arrived";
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
  const { list, saving } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const preset =
    presetParam === OWN_PRESET
      ? null
      : (list?.presets.find((entry) => entry.id === presetParam) ?? null);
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
    <Page
      testID="connector-form-page"
      form
      title={
        preset === null
          ? words.connectorOwn
          : filled(words.connectorAddNamed, { name: preset.title })
      }
    >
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
            <McpForm
              key={target.id}
              initialDraft={draftOf(preset)}
              picksKind={preset === null}
              hasWhere
              tokenPlaceholder={
                preset?.pcOnly === false
                  ? words.connectorToken
                  : words.connectorOptional
              }
              tokenPage={preset?.tokenPage ?? null}
              clientSecretPlaceholder={null}
              options={arrived.mcpAsks}
              askLabel={null}
              note={arrived.note?.item === ADD_ITEM ? arrived.note : null}
              busy={saving === ADD_ITEM}
              away={away}
              saveLabel={words.connectorAddButton}
              onSave={add}
            />
          </FormScroll>
        )}
      />
    </Page>
  );
}
