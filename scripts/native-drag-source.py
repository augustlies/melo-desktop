#!/usr/bin/env python3
"""Synthetic GTK URI drag source for the private Xvfb acceptance driver only."""
import sys
from pathlib import Path
import gi

gi.require_version('Gtk', '3.0')
gi.require_version('Gdk', '3.0')
from gi.repository import Gdk, Gtk

window = Gtk.Window(title='Melo synthetic drag source')
window.set_default_size(180, 90)
window.move(5, 850)
window.set_keep_above(True)
button = Gtk.Button(label='Drag synthetic music')
button.drag_source_set(Gdk.ModifierType.BUTTON1_MASK, [], Gdk.DragAction.COPY)
button.drag_source_add_uri_targets()
button.connect('drag-data-get', lambda widget, context, data, info, timestamp: data.set_uris([Path(file).as_uri() for file in sys.argv[1:]]))
window.add(button)
window.connect('destroy', Gtk.main_quit)
window.show_all()
Gtk.main()
