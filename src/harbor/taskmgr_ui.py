"""Legacy module name for Harbor Files toolbar and confirmation helpers."""

from gi.repository import Adw, Gtk


def tool_button(icon, text, callback=None, tooltip=None):
    box = Gtk.Box(spacing=8)
    img = Gtk.Image.new_from_icon_name(icon)
    img.set_pixel_size(16)
    box.append(img)
    lab = Gtk.Label(label=text)
    box.append(lab)
    btn = Gtk.Button(child=box, css_classes=["hb-tool"])
    btn.text_label = lab
    btn.icon_image = img
    if tooltip:
        btn.set_tooltip_text(tooltip)
    if callback:
        btn.connect("clicked", lambda *_: callback())
    return btn


def menu_tool_button(icon, text, menu):
    box = Gtk.Box(spacing=8)
    img = Gtk.Image.new_from_icon_name(icon)
    img.set_pixel_size(16)
    box.append(img)
    box.append(Gtk.Label(label=text))
    btn = Gtk.MenuButton(child=box, css_classes=["hb-tool"], menu_model=menu)
    btn.set_has_frame(False)
    btn.set_always_show_arrow(False)
    return btn


def confirm(parent, heading, body, action_label, callback, destructive=True):
    dlg = Adw.AlertDialog(heading=heading, body=body)
    dlg.add_response("cancel", "Cancel")
    dlg.add_response("ok", action_label)
    dlg.set_default_response("cancel")
    dlg.set_close_response("cancel")
    if destructive:
        dlg.set_response_appearance("ok", Adw.ResponseAppearance.DESTRUCTIVE)
    else:
        dlg.set_response_appearance("ok", Adw.ResponseAppearance.SUGGESTED)
    dlg.connect("response", lambda _d, r: callback() if r == "ok" else None)
    dlg.present(parent)
    return dlg
