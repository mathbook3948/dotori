on run argv
  set secretText to item 1 of argv
  set wanted to item 2 of argv
  tell application "System Events"
    if not (exists process "SecurityAgent") then return "none"
    tell process "SecurityAgent"
      if (count of windows) is 0 then return "none"
      set w to window 1
      set seen to ""
      repeat with s in (static texts of w)
        set seen to seen & (value of s as text) & " / "
      end repeat
      set names to name of buttons of w
      set AppleScript's text item delimiters to ","
      set seen to seen & (names as text)
      try
        set value of text field 1 of w to secretText
      end try
      click button wanted of w
      return seen
    end tell
  end tell
end run
