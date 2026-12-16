# Changelog

## 0.1.4

- From 0.1.4 on, Update on the About page downloads the new version, quits dotori, puts the new version in place and starts it again, so nothing has to be replaced by hand. The button fills up as the download goes.
- The memory page can show what dotori remembers as a graph beside the list, with you in the middle and an icon in each person, place or thing.
- dotori's words show their Markdown everywhere in the chat window, including what it said on Slack, Discord, or Telegram and a routine's results, and each of those apps gets them in its own formatting. Code stands out from the bubble around it.
- Joining a PC opens the chat right away, and PCs that joined the same PC link to each other. A chat typed on one PC shows on every linked PC, even when they only reach each other through a third.
- Linked PCs need to run the same version to work together, so update every PC to 0.1.4.
- dotori knows which PC you typed on and which PC it is running on.
- Several tasks can use the browser at once, each in a tab of its own.
- When you ask dotori to remember something it found on the web, it asks on a card first, and says it kept it only once it did.
- Connectors that ask before each tool no longer ask before tools that only read, and their cards show the call without raw JSON.
- Settings > Vault can rename a linked site. A routine now opens a site's login by its address, such as `vault('www.coupang.com')`, rather than by its name.
- dotori no longer calls you by name in nearly every reply.
- Closing the memory, routines, or skills card goes back to the conversation instead of the drawer.
- A long reply no longer runs under the next message, every chat line keeps the same space below it, and hovering your own message shows its time again.
- Onboarding on a wide window keeps each step centered.

## 0.1.3

- When a linked PC wakes from sleep, every PC's chat window keeps the conversation that went on meanwhile, such as replies on Discord.
- Linked PCs need to run the same version to work together, so update every PC to 0.1.3.

## 0.1.2

- Clicking the tray icon opens the chat. The menu comes up on a right click.
- Start at login moved from the tray menu to Settings > General.
- Settings has an About page with the version, the license, the open source notices, the data folder, and a link to report a problem.
- The About page says when a new version is out, links to what's new, and downloads and opens the installer for your PC.
- The chat window keeps its other pages in a drawer on the left.
- On a wide screen the windows zoom in, and the chat shows a panel beside the conversation.
- dotori's character moves on every screen.
- Path fields open their picker at the current path, and long paths are cut in the middle.
- A PC that links later shows the conversation from its start, and the browser's screen and cards show on every linked PC.
- Remembered facts and kept instructions are written in the language dotori speaks.
- dotori's windows close as soon as it quits.
- The setup window turns into the chat in place, without flashing.
- List search fields stay on top while the list scrolls, and the mouse wheel scrolls smoothly.
- At a fractional display scale such as 125%, a bubble's last word no longer drops to its own line.
- Reading another app's window says the app is busy, instead of saying the window closed, when the app does not answer in time.

## 0.1.1

- Windows gets an installer. It needs no admin rights, adds dotori to the Start menu, and can be removed like any other app.
- macOS gets a disk image to drag dotori into Applications.
- Debian and Ubuntu get a `.deb` package.

## 0.1.0

The first release of dotori: a personal assistant that lives in the tray, with a chat window and a settings window, for Linux, macOS, and Windows.

- Talk to it from its chat window or from Slack, Discord, and Telegram, with files both ways.
- It remembers what you tell it, and finds it again when it matters.
- It browses the web, reads PDF and Word documents, runs commands in a sandbox, and uses MCP servers.
- It runs routines on a schedule.
- Several PCs can join into one assistant with one memory.
- It starts at login, and you can turn that off from the tray.
