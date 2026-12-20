import CryptoKit
import Foundation

struct Preview: Decodable, Equatable {
  let tag: String
  let title: String
  let body: String
}

enum Sealed {
  static let nonceLength = 12

  static func open(_ sealed: String, seal: String) -> Preview? {
    guard
      let key = Data(base64Encoded: seal), key.count == 32,
      let whole = Data(base64Encoded: sealed), whole.count > nonceLength,
      let box = try? ChaChaPoly.SealedBox(combined: whole),
      let words = try? ChaChaPoly.open(box, using: SymmetricKey(data: key))
    else {
      return nil
    }
    return try? JSONDecoder().decode(Preview.self, from: words)
  }

  static func sealedIn(_ userInfo: [AnyHashable: Any]) -> String? {
    if let sealed = userInfo["sealed"] as? String {
      return sealed
    }
    if let data = userInfo["body"] as? [String: Any], let sealed = data["sealed"] as? String {
      return sealed
    }
    if let text = userInfo["body"] as? String,
      let json = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
      let sealed = json["sealed"] as? String
    {
      return sealed
    }
    return nil
  }
}
