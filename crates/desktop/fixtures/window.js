ObjC.import("Cocoa");

function run(argv) {
  const app = $.NSApplication.sharedApplication;
  app.setActivationPolicy($.NSApplicationActivationPolicyRegular);
  const window = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer(
    $.NSMakeRect(200, 200, 420, 300),
    $.NSWindowStyleMaskTitled | $.NSWindowStyleMaskClosable,
    $.NSBackingStoreBuffered,
    false,
  );
  window.title = argv[0];
  const heading = $.NSTextField.labelWithString("Sign in to continue");
  heading.frame = $.NSMakeRect(20, 250, 380, 24);
  const email = $.NSTextField.alloc.initWithFrame($.NSMakeRect(20, 150, 300, 24));
  email.setAccessibilityLabel("Email");
  const password = $.NSSecureTextField.alloc.initWithFrame($.NSMakeRect(20, 110, 300, 24));
  password.setAccessibilityLabel("Password");
  password.stringValue = "hunter2";
  ObjC.registerSubclass({
    name: "DotoriPress",
    methods: {
      "pressed:": {
        types: ["void", ["id"]],
        implementation: function () {
          heading.stringValue = "Next was pressed";
        },
      },
    },
  });
  const pressed = $.DotoriPress.alloc.init;
  const next = $.NSButton.buttonWithTitleTargetAction("Next", pressed, "pressed:");
  next.frame = $.NSMakeRect(20, 60, 100, 32);
  ObjC.registerSubclass({
    name: "DotoriChat",
    superclass: "NSButton",
    methods: {
      "mouseDown:": {
        types: ["void", ["id"]],
        implementation: function (event) {
          const clicks = Number(event.clickCount);
          heading.stringValue = clicks === 2 ? "Book club was opened" : `Book club got ${clicks} click`;
        },
      },
      "acceptsFirstMouse:": {
        types: ["bool", ["id"]],
        implementation: function () {
          return true;
        },
      },
    },
  });
  const chat = $.DotoriChat.alloc.initWithFrame($.NSMakeRect(20, 16, 200, 32));
  chat.title = "Book club";
  [heading, email, password, next, chat].forEach((view) => window.contentView.addSubview(view));
  $.NSEvent.addLocalMonitorForEventsMatchingMaskHandler($.NSEventMaskLeftMouseDown, (event) => {
    if (!heading.stringValue.js.startsWith("Book club")) {
      heading.stringValue = `The window got ${Number(event.clickCount)} click`;
    }
    return event;
  });
  window.makeKeyAndOrderFront(null);
  app.activateIgnoringOtherApps(true);
  app.run;
}
