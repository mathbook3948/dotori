import { useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { welcoming } from "../pc";
import { HOME } from "../pc/code";
import { Greeting } from "./Greeting";
import { Joining } from "./Joining";

export function Welcome() {
  const step = useSyncExternalStore(welcoming.subscribe, welcoming.snapshot);

  function start() {
    welcoming.go("joining");
  }

  function back() {
    welcoming.go("greeting");
  }

  return step === "greeting" ? (
    <Greeting onStart={start} />
  ) : (
    <Joining onBack={back} />
  );
}

export function Connecting() {
  const router = useRouter();

  function back() {
    if (router.canGoBack()) {
      router.back();
    } else {
      router.dismissTo(HOME);
    }
  }

  return <Joining onBack={back} />;
}
