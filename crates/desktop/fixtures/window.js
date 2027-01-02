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
  const chat = $.NSButton.alloc.initWithFrame($.NSMakeRect(20, 16, 200, 32));
  chat.title = "Book club";
  const spot = $.NSBox.alloc.initWithFrame($.NSMakeRect(300, 60, 80, 32));
  spot.boxType = $.NSBoxCustom;
  spot.titlePosition = $.NSNoTitle;
  spot.borderWidth = 0;
  spot.fillColor = $.NSColor.magentaColor;
  [heading, email, password, next, chat, spot].forEach((view) => window.contentView.addSubview(view));
  $.NSEvent.addLocalMonitorForEventsMatchingMaskHandler($.NSEventMaskLeftMouseDown, (event) => {
    const clicks = Number(event.clickCount);
    const inSpot = spot.convertPointFromView(event.locationInWindow, $());
    if (inSpot.x >= 0 && inSpot.y >= 0 && inSpot.x <= 80 && inSpot.y <= 32) {
      heading.stringValue = `The spot got ${clicks} click`;
      return event;
    }
    const at = chat.convertPointFromView(event.locationInWindow, $());
    const size = chat.bounds.size;
    const on = at.x >= 0 && at.y >= 0 && at.x <= size.width && at.y <= size.height;
    if (on && clicks === 2) {
      heading.stringValue = "Book club was opened";
    } else if (!heading.stringValue.js.endsWith("opened")) {
      heading.stringValue = `${on ? "Book club" : "The window"} got ${clicks} click at ${Math.round(at.x)},${Math.round(at.y)}`;
    }
    return event;
  });
  $.NSEvent.addLocalMonitorForEventsMatchingMaskHandler($.NSEventMaskKeyDown, (event) => {
    if (Number(event.keyCode) === 36 && window.firstResponder.isKindOfClass($.NSText)) {
      heading.stringValue = `Enter was pressed in ${email.stringValue.js}`;
    }
    return event;
  });
  window.makeKeyAndOrderFront(null);
  app.activateIgnoringOtherApps(true);
  $.NSFileHandle.fileHandleWithStandardOutput.writeData($("shown\n").dataUsingEncoding($.NSUTF8StringEncoding));
  app.run;
}
