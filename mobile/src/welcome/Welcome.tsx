import { useState } from "react";
import { Greeting } from "./Greeting";
import { Joining } from "./Joining";

export function Welcome({
  initialStep = "greeting",
}: {
  readonly initialStep?: "greeting" | "joining";
}) {
  const [step, setStep] = useState(initialStep);

  function start() {
    setStep("joining");
  }

  function back() {
    setStep("greeting");
  }

  return step === "greeting" ? (
    <Greeting onStart={start} />
  ) : (
    <Joining onBack={back} />
  );
}

export function Connecting() {
  return <Welcome initialStep="joining" />;
}
