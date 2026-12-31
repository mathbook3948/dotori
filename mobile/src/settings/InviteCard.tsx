import { Pressable, Text, View } from "react-native";
import Svg, { Path } from "react-native-svg";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import type { DeviceInvite, InviteWay } from "../link/link";
import { CopyValue } from "../page/CopyValue";
import { Press } from "../page/Press";
import { Track } from "../page/Track";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { qrSide, sayDevices } from "./devices";

export function InviteCard({
  invite,
  note,
  away,
}: {
  readonly invite: DeviceInvite;
  readonly note: string | null;
  readonly away: boolean;
}) {
  const styles = useSheet();
  return (
    <View testID="device-invite" style={styles.invite}>
      {invite.qr === null ? null : <Picture qr={invite.qr} />}
      <View style={styles.inviteBeside}>
        {invite.guests.length === 0 ? null : (
          <View style={styles.inviteGuests}>
            <Track
              id="device-guest"
              chosen={invite.guest}
              options={invite.guests}
              disabled={away}
              onChoose={(guest) => sayDevices("guest", guest)}
            />
          </View>
        )}
        <CopyValue
          testID="device-code"
          text={invite.code}
          shown={invite.code}
          coded
        />
        <Text style={styles.inviteSaid}>{keptTogether(invite.said)}</Text>
        <Ways ways={invite.ways} chosen={invite.way} away={away} />
        {note === null ? null : <Text style={styles.formAlarm}>{note}</Text>}
        <Press
          testID="device-revoke"
          disabled={away}
          onPress={() => sayDevices("revoke", "")}
          styles={styles}
          look="inviteRevoke"
          over="overRow"
        >
          <Text style={styles.inviteRevokeText}>{words.deviceRevoke}</Text>
        </Press>
      </View>
    </View>
  );
}

function Picture({ qr }: { readonly qr: NonNullable<DeviceInvite["qr"]> }) {
  const styles = useSheet();
  const scheme = useScheme();
  const ink = scheme === "dark" ? palettes.dark.canvas : palettes.light.text;
  const drawn = qrSide(qr.side);
  const box = `0 0 ${String(qr.side)} ${String(qr.side)}`;
  return (
    <View testID="device-qr" style={styles.inviteTile}>
      <Svg width={drawn} height={drawn} viewBox={box}>
        <Path d={qr.path} fill={ink} />
      </Svg>
    </View>
  );
}

function Ways({
  ways,
  chosen,
  away,
}: {
  readonly ways: readonly InviteWay[];
  readonly chosen: string;
  readonly away: boolean;
}) {
  const styles = useSheet();
  if (ways.length === 0) {
    return null;
  }
  return (
    <View role="radiogroup" style={styles.inviteWays}>
      {ways.map((way) => (
        <Pressable
          key={way.id}
          testID={`device-way-${way.id}`}
          role="radio"
          aria-checked={way.id === chosen}
          disabled={away || ways.length === 1}
          onPress={() => sayDevices("way", way.id)}
          style={
            ways.length > 1 && way.id === chosen
              ? styles.inviteWayOn
              : styles.inviteWay
          }
        >
          {ways.length === 1 ? null : (
            <View
              style={
                way.id === chosen ? styles.inviteRadioOn : styles.inviteRadio
              }
            />
          )}
          <View style={styles.inviteWaySaid}>
            <Text style={styles.inviteWayName}>{way.label}</Text>
            <Text style={styles.inviteWayAddress}>{way.address}</Text>
          </View>
        </Pressable>
      ))}
    </View>
  );
}
