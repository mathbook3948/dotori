import {
  useLongPressGesture,
  usePanGesture,
  usePinchGesture,
  useTapGesture,
} from "react-native-gesture-handler";

type LeftToBrowser = { readonly touchAction: "pan-y" | "none" };

type Leaving<Hook extends (config: never) => unknown> = (
  config: Parameters<Hook>[0] & LeftToBrowser,
) => ReturnType<Hook>;

const longPress: Leaving<typeof useLongPressGesture> = useLongPressGesture;
const pan: Leaving<typeof usePanGesture> = usePanGesture;
const pinch: Leaving<typeof usePinchGesture> = usePinchGesture;
const tap: Leaving<typeof useTapGesture> = useTapGesture;

export {
  longPress as useLongPressGesture,
  pan as usePanGesture,
  pinch as usePinchGesture,
  tap as useTapGesture,
};
