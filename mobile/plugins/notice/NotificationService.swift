import Foundation
import Security
import UserNotifications

final class NotificationService: UNNotificationServiceExtension {
  private var deliver: ((UNNotificationContent) -> Void)?
  private var shown: UNMutableNotificationContent?

  override func didReceive(
    _ request: UNNotificationRequest,
    withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
  ) {
    deliver = contentHandler
    let content =
      (request.content.mutableCopy() as? UNMutableNotificationContent)
      ?? UNMutableNotificationContent()
    shown = content
    if let sealed = Sealed.sealedIn(request.content.userInfo),
      let seal = keptSeal(),
      let preview = Sealed.open(sealed, seal: seal)
    {
      content.title = preview.title
      content.body = preview.body
      content.threadIdentifier = preview.tag
      content.userInfo["tag"] = preview.tag
    }
    contentHandler(content)
  }

  override func serviceExtensionTimeWillExpire() {
    if let deliver, let shown {
      deliver(shown)
    }
  }

  private func keptSeal() -> String? {
    let account = Data("seal".utf8)
    let query: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: "dotori.link:no-auth",
      kSecAttrAccount as String: account,
      kSecMatchLimit as String: kSecMatchLimitOne,
      kSecReturnData as String: true,
    ]
    var item: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess,
      let data = item as? Data
    else {
      return nil
    }
    return String(data: data, encoding: .utf8)
  }
}
