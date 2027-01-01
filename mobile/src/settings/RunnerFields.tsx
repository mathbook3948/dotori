import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { Toggle } from "../chat/Toggle";
import {
  WideButtons,
  WideFields,
  WideInput,
  WideNote,
} from "../entries/WideForm";
import type { RunnerAccount, RunnerForm, SettingsOption } from "../link/link";
import { FormRow } from "../page/Form";
import { PaneButton } from "../page/Pane";
import { Press } from "../page/Press";
import { Remove } from "../page/Table";
import { TypedPicker } from "../picking/Picker";
import { words } from "../words";
import { RunnerLoginBox } from "./RunnerLoginBox";
import { RunnerNoted } from "./RunnerNoted";
import { OFF, ON } from "./store";

const LABEL_LONGEST = 100;

const MODEL_LONGEST = 200;

export type Say = (row: string, value: string) => void;

export function RunnerFields({
  form,
  away,
  say,
}: {
  readonly form: RunnerForm;
  readonly away: boolean;
  readonly say: Say;
}) {
  const styles = useSheet();
  const { accounts, skips } = form;
  return (
    <WideFields>
      <Name label={form.label} away={away} say={say} />
      <Model form={form} away={away} say={say} />
      {accounts === null ? null : (
        <FormRow label={words.runnerAccount} holds="field">
          <Accounts form={form} accounts={accounts} away={away} say={say} />
        </FormRow>
      )}
      {skips === null ? null : (
        <FormRow
          label={words.runnerSkips}
          under={words.runnerSkipsAbout}
          holds="control"
        >
          <Toggle
            id="runner-skips"
            label={words.runnerSkips}
            on={skips}
            onTurn={(on) => {
              if (!away) {
                say("skip", on ? ON : OFF);
              }
            }}
            styles={styles}
          />
        </FormRow>
      )}
      {form.note === null ? null : (
        <WideNote testID="runner-note" text={form.note} />
      )}
      <WideButtons
        testID="runner-save"
        near
        label={form.id === "" ? words.runnerAdd : words.runnerSave}
        disabled={away || form.login !== null}
        onPress={() => say("save", "")}
        onCancel={() => say("close", "")}
      />
    </WideFields>
  );
}

function labelOf(options: readonly SettingsOption[], id: string): string {
  return options.find((option) => option.id === id)?.label ?? id;
}

function Name({
  label,
  away,
  say,
}: {
  readonly label: string;
  readonly away: boolean;
  readonly say: Say;
}) {
  const [typed, setTyped] = useState<string | null>(null);

  function keep() {
    if (typed !== null) {
      say("name", typed);
      setTyped(null);
    }
  }

  return (
    <WideInput
      testID="runner-name"
      label={words.runnerName}
      value={typed ?? label}
      onChangeText={setTyped}
      onBlur={keep}
      onSubmit={keep}
      disabled={away}
      maxLength={LABEL_LONGEST}
    />
  );
}

function Model({
  form,
  away,
  say,
}: {
  readonly form: RunnerForm;
  readonly away: boolean;
  readonly say: Say;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  const { model, models } = form;
  const blank = labelOf(models, "");
  const shown = model === "" ? "" : labelOf(models, model);

  function keep() {
    if (typed !== null && typed.trim() !== model) {
      say("model", typed);
    }
    setTyped(null);
  }

  return (
    <FormRow label={words.runnerModel} holds="field">
      <TypedPicker
        id="runner-model"
        label={words.runnerModel}
        options={models}
        chosen={model}
        blank={blank}
        longest={MODEL_LONGEST}
        disabled={away}
        value={typed ?? shown}
        onEnter={() => setTyped(model)}
        onChange={setTyped}
        onLeave={keep}
        onPick={(picked) => {
          setTyped(null);
          say("model", picked);
        }}
      />
    </FormRow>
  );
}

function Accounts({
  form,
  accounts,
  away,
  say,
}: {
  readonly form: RunnerForm;
  readonly accounts: readonly RunnerAccount[];
  readonly away: boolean;
  readonly say: Say;
}) {
  const styles = useSheet();
  return (
    <View style={styles.runnerAccounts}>
      {form.login === null ? null : (
        <RunnerLoginBox
          login={form.login}
          onCode={(code) => say("code", code)}
          onCancel={() => say("cancel", "")}
        />
      )}
      {accounts.map((account) => (
        <Account key={account.id} account={account} away={away} say={say} />
      ))}
      <Press
        testID="runner-account-add"
        disabled={away}
        onPress={() => say("login", "new")}
        styles={styles}
        look="runnerText"
      >
        <Text style={styles.formNote}>{words.runnerAccountAdd}</Text>
      </Press>
    </View>
  );
}

function Account({
  account,
  away,
  say,
}: {
  readonly account: RunnerAccount;
  readonly away: boolean;
  readonly say: Say;
}) {
  const styles = useSheet();
  const named = `runner-account-${account.id === "" ? "default" : account.id}`;
  return (
    <Pressable
      testID={named}
      role="radio"
      aria-checked={account.chosen}
      accessibilityLabel={account.name}
      disabled={away}
      onPress={() => say("account", account.id)}
      style={account.chosen ? styles.runnerAccountOn : styles.runnerAccount}
    >
      <View style={styles.runnerAccountLines}>
        <Text numberOfLines={1} style={styles.runnerAccountName}>
          {account.name}
        </Text>
        <RunnerNoted testID={`${named}-state`} state={account.state} />
      </View>
      <PaneButton
        testID={`${named}-again`}
        label={words.runnerAgain}
        icon="refresh-outline"
        onPress={() => say("login", account.id)}
      />
      {account.id === "" ? null : (
        <Remove
          hovered
          removes={{
            testID: `${named}-remove`,
            label: words.runnerAccountRemove,
            name: account.name,
            asked: "removeAccount",
            run: () => say("forget", account.id),
          }}
        />
      )}
    </Pressable>
  );
}
