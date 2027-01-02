# Changelog

## 0.1.22

- Update every PC you have linked before you import a backup on one of them. PCs on 0.1.15 to 0.1.21 stay linked until then. After an import, a PC on an older version can no longer connect until you update it.
- Back up what your PCs share to one file, and bring it back: conversations, memory, routines, skills, channels and the shared settings. Export and import are under General in the settings of the window on a PC. An import replaces what is there on every linked PC, and a PC that is off follows once it is on again. You can undo it for a week. The vault goes into a backup only when you give it a password, and an import only adds the items your vault does not have.
- Every four hours, between 8:00 and 22:00, dotori looks for something you would want to hear about, such as an appointment tomorrow or work that stopped halfway, and tells you. When it finds nothing, it says nothing. It waits until you have not talked for half an hour. This uses your model and is on from the start. Turn it off for all your PCs under General in the settings.
- When a PC that runs handed-off work is turned off or loses its connection, the card says so and stops counting time. If the PC stays away for about five minutes, dotori tells you once and offers to move the work. You can also stop the work meanwhile, and that PC ends it when it is back.
- When dotori picks a PC for work, it sees how the last work of each agent there went, and what you told it about which PC to use.
- Messages you sent on Discord, Slack or Telegram while dotori was off get an answer once it is on again: up to three days back on Discord and Slack, in rooms where it heard you before, and up to a day on Telegram. An answer that could not go out to Discord or Telegram is sent again, and if it never gets there, you find it in the app.
- When you correct something dotori remembers, the wrong fact goes away instead of staying beside the right one. A fact you erase also leaves the conversation that is running and its summaries.
- dotori starts the work it says it will start more reliably, instead of only saying so. It also no longer adds a line just to say that it has nothing to add.
- A message that answers another one is as wide as its own words and lies over the end of the quote.
- dotori reads web pages in older encodings, such as Korean pages in EUC-KR. Their text came out as broken characters.
- Small text in tables of scanned PDFs is read more accurately, such as the underscores in `ROAD_CODE`. Documents read before are read again the next time.
- dotori changes several places of one file at once. Every change after the first used to fail and had to be made again.
- dotori no longer writes a skill for a server on your own PC, such as `127.0.0.1`. You can remove the ones it already made under Skills.
- In a phone's browser, going back to a channel shows it at once, and the chat stays at its latest line or where you were reading. The first sheet over a long chat opens without a stall.
- On an iPhone, the page no longer zooms in when you type, the message box stays clear of the home bar and the keyboard, long addresses stay inside their bubble, and coming back from the Home screen no longer flashes in the other theme.
- On the phone and in a browser, a photo that is still loading goes on when you open another channel, and opening a very long message from search no longer fails.

## 0.1.21

- Update every PC you have linked. PCs on 0.1.15 to 0.1.20 stay linked, but commands that run long and pictures made on another PC work in full only once both PCs have this version.
- A command that takes long runs to its end. dotori used to stop it after 110 seconds at most. Now it answers you while the command runs, and hears by itself how it ended, also on another PC. Ask how far it is, or tell dotori to stop it. Quitting or updating dotori on a PC ends the commands that still run there.
- dotori keeps its replies shorter, mostly to one or two sentences. Results, failures, what it could not check and what you have to decide stay in.
- dotori sees the pictures its tools make, such as a screenshot of a page or a picture from a connector, also on another PC. When it or the model cannot see one, it is told so and does not guess what the picture shows.
- When the conversation moves to another PC, for example because you quit or update dotori on one, the next PC answers at once. It used to wait for running commands and other tools, up to about two minutes.
- What you say just as the PC that answers goes off is no longer lost. The next PC answers it.
- A model you picked from a coding agent's own list runs. Some models of Antigravity were refused although the agent has them. If the agent really does not have the model, the card of the work says so, and dotori tells you where to change it.
- The settings show the login and the models of OpenCode 1 again.
- In a phone's browser, a finger that starts on a message scrolls the chat, and holding a message no longer closes its menu as you let go. The bars of the browser follow dotori's theme.
- In a browser, a chat with many pictures no longer freezes as they load or as you scroll, and a long conversation opens sooner. In Safari the chat stays where you are when older messages load.

## 0.1.20

- In a wide browser window, dotori now does nearly everything its window on the PC does. You can set up messengers, sub-sessions and devices there, sign in to connectors, and choose whether a coding agent or an API model carries the conversation. Cards, search and dialogs look as they do on the PC. Paste a picture, drop files anywhere on the chat, type without clicking the message box first, and open the search with Ctrl+F or ⌘F. The microphone, and cards that point at a spot on the PC's screen, stay in the window on the PC.
- A browser or phone linked to dotori can now also invite and unlink devices and change the messengers and their owner, as the window on the PC can. Link only devices you trust with that.
- Several browser windows opened at once all connect. Some of them said the PC was not connected.
- Pictures on a channel's card in the default chat show by themselves. They stayed blank until you pressed them.
- What came of a card you answered stays under it on the phone and in a browser, also after you load the page again.
- A connector that runs as a program and starts slowly now connects once it is ready. dotori ended it after 15 seconds and started it over each time, so on a slow PC it might never connect.
- The recent memories in the left drawer are the ones the memory page lists. A memory whose last day had passed stayed in the drawer, and opening it there showed it above the first day with no heading. A memory that ends while you read it stays under its own day or heading.
- PCs on 0.1.15 to 0.1.19 stay linked.

## 0.1.19

- Update every PC you have linked, and only then add an account's ID to an item in the vault. PCs on 0.1.15 to 0.1.18 stay linked, but a PC on an older version drops the ID when the item is changed there, and tools that work with files, documents or logins of another PC need this version on both. Until all of them are updated, the memory page can fail to load on a PC other than the one that runs dotori. Nothing is lost, and the page loads again once they are.
- On a Mac, the first start of this version asks for the keychain twice. Choose "Always Allow" both times. Later updates ask once.
- Open dotori in a browser, without installing the app: turn on "Allow connections from browsers" under Devices in the settings, then open the address it shows. On that PC, and on your devices signed in to the same Tailscale account, the address alone is enough. Any other browser needs the link or QR code of a new device once. It is off until you turn it on, and only for that PC. The browser has to reach the PC, over Tailscale or the same network. On a shared Wi-Fi someone on it could intercept the connection, so prefer the Tailscale address. It can go on your phone's home screen with dotori's icon. An iPhone keeps that apart from Safari, so connect once more there. In a wide window the chat, routines, memory, skills and settings are laid out like the window on your PC and follow its theme. Messengers, devices and sub-sessions are still set up on the PC. Enter sends, Shift+Enter starts a new line and Escape closes what is open.
- Ask dotori to change the instructions of one channel, in that channel or from another, and it changes them for that channel alone. Without a channel it changes the ones that hold everywhere. If you have a channel's instructions open on your PC or phone meanwhile, saving keeps both changes.
- dotori opens and uses a server on your PC, such as `http://localhost:3000`, in its browser when you ask for it, and also one it started itself. With more than one PC it opens the one on the PC you mean. A web page still cannot send the browser to a server on your PC that dotori did not open.
- Dictate in the PC chat: press the microphone that stands in the send button's place while nothing is written, and your words appear as you speak. Press it again to stop, then send them yourself. Speech is heard on this PC, with a model of about 40 MB downloaded on first use.
- Work handed to Pi or Claude Code starts on Windows when the agent was installed with npm. It ended at once with "batch file arguments are invalid".
- The list of runners you can add for sub-sessions is in alphabetical order.
- dotori keeps more of what is ahead at your work, such as meetings, deadlines and releases. Tidying often took them for passing details and ended them. A changed date or place replaces the old one even when it is only about work. What you change late in a long conversation also replaces what dotori knew.
- dotori remembers a habit or limit of yours also when you say it as a request, such as not reading work messages after 11 at night.
- dotori no longer stops responding in the rare case where it looks something up in its memory just as it saves to it.
- A change you tell dotori in few words, such as "it moved to Friday", replaces what it remembered also when you say it a while after the talk about it. What you did not change, such as the place when only the day moved, stays remembered. What you say in one channel no longer changes what dotori remembers from another.
- dotori keeps track of what a conversation is about when it looks for facts to attach. Once you named a project, "merge it the usual way" brings up the rules of that project and not those of another one.
- When you ask about the weather, a place nearby or the way somewhere without saying where you are, dotori more often remembers on its own where you live.
- Each message to the model carries about 40% less text before your conversation starts, so it costs less. dotori looks up how routines, apps on your screen, connectors, skills, the vault and new channels work only when it needs them.
- When work handed to a sub-session comes back, dotori again knows where you asked for it. From a direct message on Discord, Slack or Telegram it can then pass work on to a channel, which it was refused before, and the channel's answer and any approval card come to that chat.
- dotori uses less memory on Linux: about 40 MB less while only its tray icon is there, and more while memory search works.
- Work handed to a sub-session uses the logins you already have, whichever of your PCs it runs on. When a site asks for a login on one PC and you are logged in on another, dotori goes on there, and a login page no longer counts as the site being open. Two sites under one company domain can be logged in on different PCs. A sub-session can also log in with an account in the vault that you set not to ask for, without seeing the password. Update every PC you have linked.
- When dotori keeps using a site it has notes for, the line that points to them goes to the model once instead of with every page, so long work on a site costs less. It comes back when the notes change or the conversation is summarized. With a coding agent as the main model it still comes with every page.
- Commands on a Mac end when they end. After an update from the settings, dotori did not hear that a command had finished and answered only when its limit of 110 seconds ran out.
- Several pictures sent from another PC all show, in even squares. Most of them used to stay a file name. The PC that shows them needs this version.
- When the connection to a model server is lost, dotori sends the request again by itself, up to three attempts in all, instead of ending with an error at once. This is for models used with an API key.
- dotori works with files on whichever of your PCs has them. It sends and uploads them, hands them to a sub-session, and reads PDF, Word and HWP documents, also when another PC runs the conversation.
- Files a sub-session made can still be found after a long conversation is summarized, from another channel, or after the conversation moves to another PC.
- A connector that runs as a program or at an address of one PC works also while the conversation runs on another PC, as long as the PC that has it is on.
- A token in the vault can keep the account's ID beside it, and one card takes an ID and password for several addresses. dotori no longer asks for sign-in details in the chat.
- Give a secret for commands on its card, and dotori can run commands such as `ssh`, `git` and `sudo` with it without seeing it. It is masked in what the command prints. Secrets can also be for an IP address or a name inside your own network.
- Everything you remove in the settings and routines asks first, on the PC, the phone and in a browser.
- A channel that gets work from another conversation hands it to a sub-session instead of doing all of it itself.
- With automatic approval, dotori stops fewer jobs by mistake, because the check now sees the whole job, with its provider and PC.

## 0.1.18

- Update every PC you have linked. PCs on 0.1.15 to 0.1.17 stay linked, but the browser of each PC and work on a PC you name need this version on every PC. While an older PC has the browser, dotori goes on using it for every site no updated PC knows.
- dotori runs commands and reads, writes and edits files on the PC you mean, not only on the one that runs the conversation. With several PCs it has to name one, and a PC that is off or unknown gets nothing done on it.
- The card of a command, a file change or a desktop action shows which PC it runs on.
- Fewer unrelated facts come along with a message. A word you say all the time, such as "first" or "add", now counts for little when dotori looks for facts by the words they share.
- Facts come to mind for long messages too, also on slow PCs. Finding them took longer the longer the message was, and on some PCs any message over about 200 characters got none. It is now several times faster, the most for long messages.
- Each of your PCs now has a browser of its own, with the logins you made there. dotori opens a site on the PC that is logged in to it, or on the PC you name, so a site that only opens from your work PC works. The PC that had the browser keeps its logins, and older logins that were copied to your other PCs are cleared once after the update. Log in again on a PC where you want to use such a site from there.
- dotori opens a site inside your own network, such as a company wiki or a router at 192.168.0.1, once you gave it the address yourself. An inside address that only a web page or someone else gave still stays closed.
- Login cards and vault logins work on sites that have no https, such as a router or an admin page. The card and the vault show their address with `http://`, and an account goes only into the exact address it was saved on: one saved on https is never filled in over http.
- Login cards also work on pages that use a service worker, that split a login over two forms, or that send it to another address of the same site. When a page is still built so that no card can fill it, dotori hands you the browser to log in there yourself.
- A channel that hands work to a coding agent says so once, instead of saying it again in other words.
- A channel no longer answers something you said earlier in the default chat about another matter when a request is passed on to it.
- When dotori searches its memory and finds a long message or answer, it reads the part that matches, not only the beginning.
- You can tell dotori something about work a coding agent is doing, and the agent hears it while it works, with Claude Code, Codex and Pi. Work that was stopped in a folder can be continued.
- When a job ends because the plan's usage ran out, its card says so, with the time it resets if the agent gives one. This works for Claude Code and Codex.
- Codex can use dotori's tools in the work it is handed, and Gemini CLI as the main conversation uses dotori's tools instead of its own. OpenCode, Gemini CLI and Pi no longer give up on a tool that takes long.
- With automatic approval, Codex judges its own actions instead of showing a card for each. What it declines goes back to Codex with the reason.
- dotori stops ordinary work less often: commands such as `cat *.txt`, coding agents in folders with a dot in their path, and file uploads to sites without https. When something is held back, it tells you what and why.
- Models on OpenAI-compatible servers, such as DeepSeek, get their earlier thinking back, so they no longer start over at every step.
- Conversations with many pictures answer sooner, and a long conversation is summarized by a closer estimate of its length: later in English, a little earlier in Korean.

## 0.1.17

- On Windows, facts come to mind for what you say again. Finding them took too long on most Windows PCs, so they were left out.
- Ask dotori how the work it handed to coding agents goes, and it tells you the latest steps while the work still runs, also on another PC.
- The card of that work shows which PC runs it and which agent does it. A PC on an older version shows no name there until you update it.
- Tell dotori to pass a file on to another channel, and the file goes along with the words, also when it is on another PC.
- A channel that sends its answer in parts no longer goes quiet after the first one.
- A quote is as wide as the message or files under it, instead of stretching far past a short reply.
- PCs on 0.1.15 and 0.1.16 stay linked.

## 0.1.16

- Facts come to mind also for a short message that shares no words with them, and fewer unrelated ones come along. dotori prepares the facts it already keeps for this in the background after you update. This works with the two models that run on the PC, not with an embedding API.
- An answer to a card is no longer lost when two linked PCs lost each other for a moment while the card was shown. A PC that quits right after the conversation moved away passes its open cards on too.
- dotori no longer ends by itself while it looks for facts on PCs whose processor has Intel AMX, such as recent Xeon servers.
- Long text in the instructions fields and the message field no longer runs under the scroll bar.
- On Linux, one message from another program can no longer use up memory or cut dotori off from the desktop (RUSTSEC-2026-0740 and RUSTSEC-2026-0741).
- PCs on 0.1.15 stay linked.

## 0.1.15

- On Windows, letters no longer get lost when you type Korean or switch between Korean and English.
- A coding agent can work past an hour. A job ends early only when its agent says nothing for 30 minutes while none of its tools runs, and it can then be continued.
- Pictures and files a coding agent makes come back with its answer, also from another PC. Every linked PC and the phone show the pictures and open or save the files.
- dotori can take a picture of a web page or an HTML file, on a PC or a phone screen, and show it to you.
- Drag channels into the order you want on PC and phone.
- Give each channel its own instructions from its "..." menu. The default conversation can have its own too.
- Facts that matter to what you say come to mind more often, also after a long conversation was summarized.
- dotori reads every message of yours for facts, names what a fact is about in the fact itself, and splits a fact that says several things. A fact that mattered only to one finished piece of work ends, and you can bring it back.
- Links in messages are blue and open when pressed.
- Long commands and results on cards show their first lines and open whole when you ask. A card's title says what was asked for once you answered.
- Reply to anything said in a conversation, also to lines from Slack, Discord, Telegram and other channels.
- A channel's answer reaches the one who asked, whole and once. Its dot lights only for replies that no other conversation shows, and passing on work no longer stops at a limit after a few rounds.
- A job for another PC starts even when the connection between the PCs drops for a moment.
- When the conversation moves back to a PC, dotori tells how a command cut off there ended.
- Several changes to one skill come on one card, and all of them are saved.
- The acorn in the macOS menu bar is the size of the icons beside it.
- When Windows says a dotori window is not responding, dotori notes where it was in `reports/stalls.txt` in its folder, without anything you wrote.
- PCs on 0.1.14 stay linked. Update every PC to use channel order, channel instructions and files from other PCs everywhere.

## 0.1.14

- Answer every channel's cards from the default conversation, by pressing them or in words. What a channel answers to work you passed on from there shows there too, under the channel's name.
- A card that waits for you and a reply that was cut off go on after dotori restarts or the conversation moves to another PC, instead of being lost.
- Words you say while the conversation moves between PCs are answered, also when a disk is slow, and a PC that quits hands over its whole record first.
- Stop a job you handed to a coding agent with the button on its card on PC or phone, or by telling dotori.
- Turn on auto-login for several accounts of one site. Each account keeps its own switch.
- Tell dotori to let you know when something happens, such as a reply arriving. It keeps looking, tells you once it happened, and stops by itself.
- A one-time routine missed while your PCs were off runs late and says when it was set for, instead of disappearing.
- The memory page sorts facts by topic, such as work, people and money, and replaces the graph. dotori finishes a memory change from one request, can join two names of one thing, and ends an outdated fact learned the same day.
- dotori keeps text from web pages, command output and connectors apart from your own words. Once it has read such text, the background model checks what would send something out, without asking you.
- The automatic approval sees the question your answer belongs to, so a short "yes" is judged by what you agreed to.
- dotori hands longer work to coding agents by default, knows your channels, and passes a job to the channel you keep for it.
- Longer replies and every card take the whole width of the conversation, and a table wider than its reply shows a scroll bar.
- Type a model name for OpenAI and OpenAI-compatible servers, also when the server lists none.
- dotori speaks more warmly and plainly, puts your instructions on tone first, and goes by the name you gave it.
- The acorn in the app icon, the tray and the chat is now one character with the same eyes.
- A PC that joins just as its first run begins no longer stays on the first-run screen.
- On the phone, the last conversation shows at once when the app opens, also with no PC in reach, and channels switch without flicker. Inline code is drawn as even boxes, and a changed setting no longer jumps back to its old value.
- PCs on 0.1.13 stay linked.

## 0.1.13

- Set reasoning effort for OpenAI and OpenAI-compatible models in PC and phone settings, synced across linked PCs.
- Toggle "Skip permission prompts" per sub-session runner in PC settings, auto-approve Antigravity calls to dotori's own MCP tools, and clear the working dots on settled sub-session permission cards.
- Custom script connectors now default to the Automatic approval policy, matching external MCP connectors.
- Tool approval cards hide internal implementation details while keeping hosts, secrets, read/write access, commands, and diffs clear.
- On Windows, dotori brings a covered target window forward before clicking or pressing keys.
- Unanswered cards from an earlier turn no longer hide the thinking indicator when a new turn is running on PC or phone.
- On the phone, browse and edit vault secrets and linked accounts on dedicated vault screens, and add, edit, or remove connectors on dedicated connector screens.
- The side panel on PC and phone left-aligns channel rows with one shared right-edge icon axis; the phone panel drops preview rows and truncates long model names on usage rows onto one line.
- PCs on 0.1.12 stay linked.

## 0.1.12

- Split conversations into separate channels from the left panel on PC and phone, and ask dotori to hand work or summaries between channels.
- Create, edit, test, and remove custom script connectors (including HTTPS and implicit TLS services) or remove MCP connectors right from the chat, with owner approval cards, per-connector confirmation controls in PC and phone settings, and sync across linked PCs.
- Replies now draw italic, bold-italic, strikethrough, nested emphasis (including with Korean particles attached), and headings up to level 6 on both PC and phone using slanted Dotori Sans faces.
- Continue a finished coding-agent sub-session right from the same job card, with dotori's own MCP tools auto-approved and coding agents started in auto mode.
- Set a separate context window for the background model in PC and phone settings, with placeholders showing the active default (100k for Claude Haiku).
- Device-bound browser logins and cookies stay synced reliably across linked PCs.
- The thinking indicator stays in sync across window resizes, linked PCs, and the phone.
- PCs on 0.1.11 stay linked.

## 0.1.11

- On a Mac, dotori stays running when opened from its app bundle (0.1.10 exited on start because the bundle already hid it from the Dock).
- Voice dictation is removed from the chat window and settings; the composer always shows the send button, and settings saved by an earlier version still load.
- Pressing a picture in the chat or composer opens it large inside the window, where you can zoom, drag, step through the other pictures in the message, or open it in another app. Pictures are turned the way their camera held them.
- You can tell dotori to fix what belongs to what in memory, and the memory graph keeps a whole visible alongside its parts.
- A PC or phone that links while dotori is mid-reply now shows that dotori is at work, instead of looking idle until the next turn.
- Settings lists the models offered by Antigravity when picking a coding-agent model.
- Anthropic requests cache the stable prompt separately from changing app context, standalone summaries stay bounded, and Claude Haiku defaults to a 100k context window.
- Stand-alone Korean jamo are drawn smaller in a font made from Kakao Small Sans.
- Focused text fields show their caret without an extra outline, the chat header pill shows only the assistant's name, and the vault unlink note appears only for the first linked account.
- On the phone, you can open chat pictures large, search messages and jump to recent items from the panel, drag sheets down to close them, and see each skill's site icon.
- PCs on 0.1.10 stay linked.

## 0.1.10

- dotori runs on a Linux server without a desktop. Install the server package, run `dotori join` and paste the code from a PC that already runs dotori. The server keeps dotori running and answers your phone and other PCs while your PCs are off. `dotori update` installs a new version there.
- On Ubuntu 23.10 or later without Chrome or Edge, dotori says how to install Chrome when it needs a browser, instead of only failing.
- A message gets only the remembered facts that bear on it, and each fact once in a conversation, instead of the five nearest facts every time.
- What dotori says beside a card that asks you to act, such as handing the browser over, arrives with the card instead of after you answer it.
- Every browser tab is drawn, so a page you take over is no longer blank or frozen once another job has opened a tab, and a window that opens late shows the page as it is.
- A login that a site binds to one PC, as Google does in Chrome on Windows, stays signed in when the browser moves between your PCs.
- A photo or file sent from the phone reaches the PC that runs the conversation, and a message sent again through another PC is taken once.
- Once every PC runs 0.1.10, the phone gets each notification once, from the PC that runs the conversation, whichever PC it opened.
- A routine no longer runs a second time on a PC that wakes from sleep.
- dotori keeps answering when a setting changes just as you speak.
- A job card shows what the coding agent was asked and names each step by what it did.
- The memory graph zooms out until the whole graph shows.
- On a Mac, dotori shows one icon in the Dock instead of two.
- Notes on messenger cards and forget cards are in your language, and long choices and theme names fit in a narrow settings window.
- In the light acorn look, your own messages are in dark words on a brighter orange.
- dotori moves the data of 0.1.9 on its own, and PCs on 0.1.9 stay linked.

## 0.1.9

- dotori runs safe commands and file changes without asking. It lets commands that only read run at once, never runs one that would wreck the PC, and leaves the rest to the background model, which stops what could do harm. A connector can be set to Automatic to be judged the same way. To be asked every time as before, turn off "Auto-run safe commands" in the settings.
- Search the whole conversation from the magnifier beside the menu button, or with Ctrl+F (Cmd+F on a Mac). A line you pick opens in the conversation, however old it is.
- dotori reads the text of scanned PDF pages.
- Answers start sooner: dotori calls the model as soon as you speak instead of waiting 1.5 seconds first, and messages between its windows and linked PCs go out at once.
- The browser signs in through a window a page opens at another site, such as a "sign in with" button.
- A skill dotori made from watching a site no longer waits for you to confirm it.
- The microphone takes the send button's place while there is nothing to send, and your own messages are in white on a slightly deeper color.
- A long text pasted into the chat or into the browser arrives whole, and what you typed in a form card stays when the window connects again.
- A message that came while dotori was stopping is answered at the next start.
- Connectors changed in two windows at once are all kept, and a request from a coding agent on another PC still waits for your answer after the main PC restarts.
- A routine runs once at each time when your PCs were out of touch with each other, instead of once on each PC.
- Discord takes more than ten files at a time, long Slack threads are read to their end, and line breaks stay in messages that mention dotori.
- Unless you picked a model yourself, the chat runs on Claude Sonnet 5.6 when it uses Anthropic, and the reasoning effort starts at medium instead of high. What you set yourself stays.
- The settings and messages say more plainly what each choice does.
- Many smaller faults in memory, routines, connectors, usage counts, desktop control and the browser are fixed.
- The Windows icon fills its place in the taskbar and the Start menu, and a picker in the settings shows a name in full only when it is cut.
- PCs on 0.1.8 stay linked.

## 0.1.8

- The browser opens again when a browser an earlier dotori left behind still ran on dotori's own profile, or a crashed browser left a lock under an old host name. When a start still fails, dotori says why instead of asking you to close your own Chrome or Edge.
- A job dotori hands to a coding agent shows as a card in the chat with its latest step and how long it has run, and opens to every step and what was asked. While jobs run, a mark beside the name at the top says so. PCs on 0.1.7 stay linked and show no card.
- The coding agent that carries the chat is one choice for every linked PC. A PC that doesn't have it leaves the chat to a PC that does, and when none can answer the chat says why. dotori moves the setting from 0.1.7 on its own.
- dotori learns what a page's alert, confirm or prompt box said and can answer it, so a page that asks before it goes ahead no longer stops it.
- The browser window you open from an ask card shows the page as the card showed it, without laying it out again.
- When a site turns away a plain page fetch, dotori opens the page in the browser instead of telling you it is blocked.
- A conversation record line that a newer dotori wrote no longer stops this one from loading the record or taking copies from another PC; it is kept for a dotori that can read it.
- A call asked again while its card still waits shows one card, not a new one each time.
- Command cards no longer show a sandbox row.
- A dictation error goes away on its own, and on a Mac dotori asks for the microphone.
- Every card and result line in the chat has the same width.
- While a new PC links, its code sits beside the QR code.

## 0.1.7

- Linked PCs need to run the same version to work together: a 0.1.6 PC and a 0.1.7 PC don't link until both run 0.1.7, so update every PC. dotori moves the data 0.1.6 kept to 0.1.7's format on its own.
- A PC you remove stays removed, and the link key and browser logins kept on a PC are sealed with a key in the system keychain.
- dotori never reads or hands on files from places that hold keys and logins, such as ssh, cloud tools or password managers.
- dotori can't answer, cut or widen its own cards: a card with a cut value has no Allow until you open the whole value.
- dotori's own processes prove themselves to each other before they talk, the browser is driven without a network port on Windows too, and documents are read in a sandbox with no network and no access to your files.
- Sign-in only opens web pages, and nothing that carries a key follows a redirect.
- From 0.1.7 on, dotori installs an update only when the release key signed it.
- Hold the microphone button in the chat to dictate, or press it once to talk and send. dotori recognizes speech on this PC, or through a transcription API you set.
- The chat can run on Claude Code, Codex or Gemini CLI that you are already signed in to, picked in the model settings.
- When Claude Code, Codex or another coding agent dotori runs asks for permission, the question comes to you on a card. dotori can also run Gemini CLI and Antigravity.
- dotori reads Hangul documents, HWP and HWPX, as it reads PDF and Word files.
- dotori pops up a notification for a reply, a card waiting for you or a routine's result while the chat is not in front. A click on it opens the chat at that card or line.
- Settings > AI > Usage shows how many tokens the models used, by day, model and use, counting every linked PC.
- A model with no context window set gets 256k tokens. dotori fits the conversation to a model that takes less, as the model's server says or as a refused request shows.
- Tidying memory in the background also ends a fact that a newer one changed, ends a plan or trip once its last day passes, and puts people, places and things in groups such as your family or a team, with groups known under two names joined. The memory page can undo each of these, and the group panel can take a member out.
- Memory keeps only facts of your life, not one-off requests or what dotori just did. Companies, schools and teams become their own entries, facts tie to people and places memory already knows instead of new copies, and facts already kept get their links filled in once.
- The memory graph fits itself to the view again when new things lay it out anew.
- When dotori uses another app's window, it stops when you type, move the mouse or say something in the chat, runs one act at a time, and doesn't repeat an act that changed nothing. Sending, running, deleting or paying always asks on a card.
- A card for an app's window can say not to ask again for that app, and dotori can press a key such as Enter in it, so it can send a KakaoTalk message. Where an app shows no control to press, dotori can click a point of the window's picture, and the card shows where.
- On Windows dotori clicks KakaoTalk and other apps that draw their own controls with the real pointer, and says so when an app runs as administrator.
- A "Sign in with Google" button on a site opens its sign-in window in the browser, where pressing it did nothing.
- While you use the browser yourself, a page's alert, confirm and prompt boxes show in the browser window for you to answer.
- The browser can't reach this PC or your home network, and a note dotori writes about a site is used only after you confirm it on the Skills page.
- The browser no longer names itself headless to the sites it opens, so fewer shops turn it away.
- The browser follows a window a page opens, such as a certificate window in an identity check, and goes back to the page when it closes.
- Every row in the drawer shows one title line over one caption line, and a recent fact, routine or skill there opens that fact, routine or skill, not just its page.
- Cards about a skill or a routine are as short as other cards.
- The routines page shows what each routine does under its name.
- The vault and skills pages in Settings have a search field.
- 나중에 on a card asking you to finish something in the browser puts it off, where the card kept coming back.
- A code block in a reply has its own copy button.
- The instructions field is taller.
- The round button down to the latest line fades in and out.
- The Windows taskbar and Linux launchers show the acorn on its tile, and the macOS menu bar shows the acorn tinted like the items beside it.
- Reading a PDF keeps struck-out text, reads Korean lists lettered 가, 나, 다 and numbered Ⅰ, Ⅱ, keeps Korean words that a line break split, drops page numbers in wide margins, reads drop caps, two-level table headers, text set along a curve, superscripts, fractions and letter-spaced headings, and reads tables that a browser printed with a border on every cell.

## 0.1.6

- From 0.1.6 on, Update on the About page also works on Windows with a long chat. To get from 0.1.4 or 0.1.5 to 0.1.6 on Windows, run the 0.1.6 setup by hand once.
- dotori finds Claude Code and other coding agents wherever your shell finds them, also when opened from the Dock, the Start menu or a launcher. A runner that is not installed says so in plain words.
- The settings open in the chat window instead of a window of their own.
- Sending a message always takes the chat down to the latest line, even after reading far up.
- The chat input no longer shows a scroll bar while its text fits, as it did at 150% display scale.
- Password fields take plain keys, as in a browser, so an input method no longer types Hangul or other composed letters into them.
- Closing the browser window counts as being done with it, so dotori gets the browser back right away.
- The card that asks before acting on another app's window says what it will do in one line, without the other text around it. dotori can also double-click, so it can open a chat in KakaoTalk.
- On Windows, a window whose app is slow to answer is no longer taken to be closed.
- On the memory graph, people, places and things linked to each other but not to you stay together. A click on any of them lists its facts beside the graph, and a small shake of the hand while clicking still counts as a click.
- A card to add a connector or a secret opens when you ask for one, even after dotori looked something up first.
- A skill card's long description reads in full lines on macOS, where it showed a letter or two to a line. A card that edits a skill no longer shows its description.
- A keyboard focus ring shows only on the control that has the focus, where opening the drawer ringed every item in it.
- dotori's character no longer draws a shadow under its feet.
- Reading a PDF keeps a symbol font's bullets and signs, joins a paragraph that runs from one column into the next, reads reference lists, numbered lists and spreadsheet columns as such, writes quotations as block quotes, and spans table headers over the columns they head.

## 0.1.5

- Linked PCs need to run the same version to work together, so update every PC to 0.1.5.
- Starting dotori yourself opens the chat. Starting at login keeps it in the tray, and starting it again while it runs opens the chat.
- A right click on a chat line offers Reply and Copy. A reply shows the line it answers, and a click on that goes back to it.
- Every part that scrolls shows a bar you can drag, and a round button takes a chat you scrolled up back to the latest line.
- The mouse wheel scrolls a long chat evenly, without jumps.
- Windows follow the display scale set in the system and no longer zoom in on wide screens.
- dotori tidies memory in the background: facts that say the same thing are kept as one. The memory page shows what each fact took in and can split them apart again.
- A person, place or thing known under two names becomes one.
- The memory graph spreads out from you, so its first lines never cross, and your PCs gather around one node. The wheel zooms the graph the same way as a map.
- Erasing or splitting on the memory page works on every linked PC.
- A connector added on one PC shows on every linked PC.
- dotori no longer takes the PC it is running on to be its own. With more than one PC linked, it says which PC's screen it reads or uses.
- A routine's check can call the tools dotori uses in the chat, including filling a saved login.
- On Windows the Start menu, the taskbar, and the installed apps list show the assistant's name.
- On a maximized Windows window, a press in the screen's top right corner closes it.
- After a restart, an erase card says how many memories and records it took away, and dotori no longer tells you which card button to press.
- The keyboard focus ring is no longer cut off at the edge of a list.
- Reading a PDF keeps tables with merged cells whole, follows columns, captions, and indented paragraphs in a better order, and shows form check boxes.
- A script dotori writes and runs right away no longer fails with "Text file busy".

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
