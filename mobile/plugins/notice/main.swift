import Foundation

let seal = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="
let sealed =
  "ZGVmZ2hpamtsbW5vTzPPq/+HTHCJu2UTi6v0sQSv5lj6ctGPLbByX3ySJ1Vmm57CzVUuCr3V6AZqFwRVePu28ZT32n7OnwYMiFrMafj8tURzK+iEffKAIUD9bnc9bhxqhgqHHqv3vilWDq8="
let expected = Preview(tag: "reply", title: "도토리", body: "내일 9시에 회의가 있어요")

var failures: [String] = []
if Sealed.open(sealed, seal: seal) != expected {
  failures.append("the preview Rust's test vector holds did not open")
}
if Sealed.open(sealed, seal: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh4=") != nil {
  failures.append("another seal opened the preview")
}
if Sealed.sealedIn(["body": ["sealed": sealed]]) != sealed {
  failures.append("the sealed words under body were not found")
}
if Sealed.sealedIn(["body": "{\"sealed\":\"x\"}"]) != "x" {
  failures.append("the sealed words in a body string were not found")
}
if Sealed.sealedIn(["aps": ["alert": "hi"]]) != nil {
  failures.append("a push without sealed words read as sealed")
}
if failures.isEmpty {
  print("sealed previews open as Rust seals them")
} else {
  for failure in failures {
    print(failure)
  }
  exit(1)
}
