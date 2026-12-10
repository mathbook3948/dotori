import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk

window = Gtk.Window(title=sys.argv[1])
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
heading = Gtk.Label(label="Sign in to continue")
box.add(heading)
email = Gtk.Entry()
email.set_text("owner@example.com")
email.get_accessible().set_name("Email")
box.add(email)
password = Gtk.Entry()
password.set_visibility(False)
password.set_text("hunter2")
password.get_accessible().set_name("Password")
box.add(password)
remember = Gtk.CheckButton(label="Remember me")
remember.set_active(True)
box.add(remember)
next_button = Gtk.Button(label="Next")
next_button.connect("clicked", lambda _: heading.set_text("Next was pressed"))
box.add(next_button)
window.add(box)
window.connect("destroy", Gtk.main_quit)
window.show_all()
GLib.timeout_add_seconds(60, Gtk.main_quit)
Gtk.main()
