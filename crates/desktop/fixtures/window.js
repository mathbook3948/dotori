ObjC.import("Cocoa");

function run(argv) {
  const app = $.NSApplication.sharedApplication;
  app.setActivationPolicy($.NSApplicationActivationPolicyRegular);
  const window = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer(
    $.NSMakeRect(200, 200, 420, 240),
    $.NSWindowStyleMaskTitled | $.NSWindowStyleMaskClosable,
    $.NSBackingStoreBuffered,
    false,
  );
  window.title = argv[0];
  const heading = $.NSTextField.labelWithString("Sign in to continue");
  heading.frame = $.NSMakeRect(20, 190, 380, 24);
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
  [heading, email, password, next].forEach((view) => window.contentView.addSubview(view));
  window.makeKeyAndOrderFront(null);
  app.activateIgnoringOtherApps(true);
  app.run;
}
