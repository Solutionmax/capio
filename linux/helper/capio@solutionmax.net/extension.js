// Capio helper for GNOME Shell (Ubuntu). Wayland lets no app place its own windows or keep them on top,
// so this small extension does it for Capio, over D-Bus on net.solutionmax.CapioHelper:
// the Capio button in the top bar, global shortcuts, panels placed and kept on top, focus for the overlay,
// the window under the mouse, and rings around clicks while recording.
import GObject from 'gi://GObject';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const APP_ID = 'net.solutionmax.capio';
const APP_PATH = '/net/solutionmax/capio';
const BUS_NAME = 'net.solutionmax.CapioHelper';
const BUS_PATH = '/net/solutionmax/CapioHelper';
const RING_COLOR = 'rgba(91, 92, 240, 0.9)';
const RING_SIZE = 44;
const POLL_MS = 15;

const ACTION_ITEMS = [
    ['Select an Area', 'area'], ['Quick Screenshot', 'quick'], ['Window Screenshot', 'window'],
    ['Record Screencast', 'screencast'], ['Record GIF', 'gif'],
];
const ACTION_NAMES = new Set(ACTION_ITEMS.map(([, name]) => name));
Gio._promisify(Shell.Screenshot.prototype, 'screenshot');

/// Exports `impl`'s methods of IFACE so that only Capio can call them: the caller must be the connection that owns
/// Capio's name (`owner()`). Other apps in the session get AccessDenied; without this any of them could grab keys,
/// read other windows' titles or move them.
function exportForCapio(impl, owner) {
    const info = Gio.DBusNodeInfo.new_for_xml(IFACE).interfaces[0];
    const gate = {};
    for (const method of info.methods) {
        const outs = method.out_args.map(a => a.signature);
        gate[`${method.name}Async`] = (params, invocation) => {
            if (!owner() || invocation.get_sender() !== owner()) {
                invocation.return_dbus_error('org.freedesktop.DBus.Error.AccessDenied', 'Only Capio may use the Capio helper.');
                return;
            }
            const fail = e => {
                logError(e, `Capio: ${method.name}`);
                invocation.return_dbus_error('org.freedesktop.DBus.Error.Failed', String(e.message ?? e));
            };
            try {
                // Most answers are immediate; Screenshot answers once the picture is written.
                Promise.resolve(impl[method.name](...params)).then(out => invocation.return_value(
                    outs.length ? new GLib.Variant(`(${outs.join('')})`, outs.length === 1 ? [out] : out) : null), fail);
            } catch (e) {
                fail(e);
            }
        };
    }
    const exported = Gio.DBusExportedObject.wrapJSObject(IFACE, gate);
    exported.export(Gio.DBus.session, BUS_PATH);
    return exported;
}

/// "<Alt><Super>2" -> "Alt Super 2", the way Capio writes keys on Ubuntu.
function keyLabel(accel) {
    const mods = [...accel.matchAll(/<([^>]+)>/g)].map(m => ({Primary: 'Ctrl', Control: 'Ctrl'})[m[1]] ?? m[1]);
    const key = accel.replace(/<[^>]+>/g, '');
    if (!key)
        return '';
    return [...mods, key.length === 1 ? key.toUpperCase() : key].join(' ');
}

const IFACE = `
<node>
  <interface name="net.solutionmax.CapioHelper">
    <method name="Version"><arg type="s" direction="out"/></method>
    <method name="Place">
      <arg type="s" direction="in"/><arg type="i" direction="in"/><arg type="i" direction="in"/>
      <arg type="b" direction="in"/><arg type="b" direction="out"/>
    </method>
    <method name="Above"><arg type="s" direction="in"/><arg type="b" direction="in"/><arg type="b" direction="out"/></method>
    <method name="Focus"><arg type="s" direction="in"/><arg type="b" direction="out"/></method>
    <method name="WindowUnderPointer">
      <arg type="b" direction="out"/><arg type="i" direction="out"/><arg type="i" direction="out"/>
      <arg type="i" direction="out"/><arg type="i" direction="out"/><arg type="s" direction="out"/>
    </method>
    <method name="FrameUnderPointer">
      <arg type="b" direction="out"/><arg type="i" direction="out"/><arg type="i" direction="out"/>
      <arg type="i" direction="out"/><arg type="i" direction="out"/>
    </method>
    <method name="Frame">
      <arg type="s" direction="in"/><arg type="b" direction="out"/><arg type="i" direction="out"/>
      <arg type="i" direction="out"/><arg type="i" direction="out"/><arg type="i" direction="out"/>
    </method>
    <method name="Pointer"><arg type="i" direction="out"/><arg type="i" direction="out"/></method>
    <method name="ClickRings"><arg type="b" direction="in"/></method>
<method name="Screenshot"><arg type="s" direction="in"/></method>
    <method name="SetRecording"><arg type="b" direction="in"/></method>
    <method name="RecordingTime"><arg type="s" direction="in"/></method>
    <method name="PanelAnchor"><arg type="i" direction="out"/><arg type="i" direction="out"/></method>
    <method name="SetShortcuts"><arg type="a(ss)" direction="in"/><arg type="a(sb)" direction="out"/></method>
  </interface>
</node>`;

function isCapio(win) {
    // A window opened without the GtkApplication reports the program name ("capio") as its app id.
    const ids = [win.get_gtk_application_id?.(), win.get_wm_class()];
    return ids.some(id => id === APP_ID || id === 'capio');
}

function capioWindow(title) {
    return global.get_window_actors()
        .map(a => a.meta_window)
        .find(w => w && isCapio(w) && w.get_title() === title) ?? null;
}

/// Runs a Capio action; starts Capio with it when Capio is not running.
function runAction(name) {
    const bus = Gio.DBus.session;
    bus.call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'NameHasOwner',
        new GLib.Variant('(s)', [APP_ID]), null, Gio.DBusCallFlags.NONE, 500, null, (conn, res) => {
            let running = false;
            try {
                running = conn.call_finish(res).deepUnpack()[0];
            } catch (e) {
                logError(e, 'Capio: NameHasOwner');
            }
            if (!running) {
                if (ACTION_NAMES.has(name))
                    GLib.spawn_async(null, ['capio', `--${name}`], null, GLib.SpawnFlags.SEARCH_PATH, null);
                return;
            }
            bus.call(APP_ID, APP_PATH, 'org.gtk.Actions', 'Activate',
                new GLib.Variant('(sava{sv})', [name, [], {}]), null, Gio.DBusCallFlags.NONE, -1, null, null);
        });
}

// Ubuntu's desktop icons live in a window as big as the screen; that is the desktop, not a window.
const DESKTOP_ICONS = 'com.rastersoft.ding';

/// The topmost ordinary window under the mouse on the active workspace, never one of Capio's own.
function windowUnderPointer() {
    const [px, py] = global.get_pointer();
    const workspace = global.workspace_manager.get_active_workspace();
    const stack = global.display.sort_windows_by_stacking(workspace.list_windows()).reverse();
    const kinds = [Meta.WindowType.NORMAL, Meta.WindowType.DIALOG, Meta.WindowType.MODAL_DIALOG];
    return stack.find(w => {
        if (isCapio(w) || w.minimized || !kinds.includes(w.get_window_type()) ||
            [w.get_gtk_application_id?.(), w.get_wm_class()].includes(DESKTOP_ICONS))
            return false;
        const r = w.get_frame_rect();
        return px >= r.x && px < r.x + r.width && py >= r.y && py < r.y + r.height;
    }) ?? null;
}

const CapioButton = GObject.registerClass(
class CapioButton extends PanelMenu.Button {
    _init(path) {
        super._init(0.5, 'Capio', false);
        this.recording = false;
        const box = new St.BoxLayout();
        this._icon = new St.Icon({
            gicon: Gio.icon_new_for_string(`${path}/icons/capio-symbolic.svg`),
            style_class: 'system-status-icon',
        });
        this._time = new St.Label({y_align: Clutter.ActorAlign.CENTER, visible: false});
        box.add_child(this._icon);
        box.add_child(this._time);
        this.add_child(box);
        this._keys = new Map();
        // Same order and words as the Mac menu (ShortcutAction.allCases, then folder, updates, settings, quit).
        for (const [title, name] of ACTION_ITEMS) {
            const item = this.menu.addAction(title, () => runAction(name));
            const key = new St.Label({text: '', x_expand: true, x_align: Clutter.ActorAlign.END,
                style: 'padding-left: 24px; opacity: 0.6;'});
            item.add_child(key);
            this._keys.set(name, key);
        }
        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this.menu.addAction('Open Capio Folder', () => runAction('open-folder'));
        this.menu.addAction('Check for Updates…', () => runAction('check-updates'));
        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this.menu.addAction('Settings…', () => runAction('settings'));
        this.menu.addAction('Quit Capio', () => runAction('quit'));
        // Left click: the overview (or Stop while recording), like the Mac menu bar icon; right click: the menu.
        // GNOME 46 toggles the menu from vfunc_event, GNOME 50 from a click gesture: both end in menu.toggle().
        const toggle = this.menu.toggle.bind(this.menu);
        this.menu.toggle = () => {
            const button = Clutter.get_current_event()?.get_button?.() ?? 0;
            if (button !== Clutter.BUTTON_PRIMARY || this.menu.isOpen) {
                toggle();
                return;
            }
            runAction(this.recording ? 'stop' : 'history');
        };
    }

    showKeys(pairs) {
        for (const [name, label] of this._keys)
            label.text = keyLabel(pairs.find(([n]) => n === name)?.[1] ?? '');
    }

    // While recording: a red dot and the time instead of the icon; a click stops (like the Mac menu bar).
    setRecording(on) {
        this.recording = on;
        this._icon.visible = !on;
        this._time.visible = on;
        this.setTime('0:00');
    }

    setTime(text) {
        this._time.clutter_text.set_markup(`<span foreground="#ff453a">●</span> <b>${GLib.markup_escape_text(text, -1)}</b>`);
    }
});

export default class CapioHelper extends Extension {
    enable() {
        this._button = new CapioButton(this.path);
        Main.panel.addToStatusArea('capio', this._button, 0, 'right');
        this._grabs = new Map();
        this._acceleratorId = global.display.connect('accelerator-activated', (_d, action) => {
            const name = this._grabs.get(action);
            if (name)
                runAction(name);
        });
        this._capioOwner = null;
        this._watchId = Gio.bus_watch_name(Gio.BusType.SESSION, APP_ID, Gio.BusNameWatcherFlags.NONE,
            (_c, _n, owner) => (this._capioOwner = owner), () => (this._capioOwner = null));
        this._dbus = exportForCapio(this, () => this._capioOwner);
        this._quietAttention(true);
        // A new Wayland window has no app id or title yet; it does once it shows.
        global.display.connectObject('window-created', (_d, win) => {
            const id = win.connect('shown', () => {
                win.disconnect(id);
                this._clearBlack(win);
            });
        }, this);
        this._nameId = Gio.bus_own_name(Gio.BusType.SESSION, BUS_NAME, Gio.BusNameOwnerFlags.REPLACE, null, null, null);
    }

    disable() {
        this._quietAttention(false);
        global.display.disconnectObject(this);
        global.get_window_actors().forEach(a => a.disconnectObject(this));
        this.ClickRings(false);
        this._ungrabAll();
        global.display.disconnect(this._acceleratorId);
        Gio.bus_unown_name(this._nameId);
        Gio.bus_unwatch_name(this._watchId);
        this._dbus.unexport();
        this._button.destroy();
        this._button = this._dbus = this._grabs = null;
    }

    // ---- D-Bus methods ----

    Version() {
        return this.metadata['version-name'] ?? '';
    }

    Place(title, x, y, above) {
        const win = capioWindow(title);
        if (!win)
            return false;
        const move = () => {
            win.move_frame(true, x, y);
            if (above)
                win.make_above();
        };
        move();
        // A window that is not on screen yet gets its spot from GNOME when it first shows: move it again then.
        let id = win.connect('shown', () => {
            win.disconnect(id);
            id = 0;
            move();
        });
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 2000, () => {
            if (id)
                win.disconnect(id);
            return GLib.SOURCE_REMOVE;
        });
        return true;
    }

    Above(title, on) {
        const win = capioWindow(title);
        if (!win)
            return false;
        if (on)
            win.make_above();
        else
            win.unmake_above();
        return true;
    }

    // Wayland gives a window that appears without a click no keyboard focus; the overlay needs it for Esc.
    Focus(title) {
        const win = capioWindow(title);
        if (!win)
            return false;
        Main.activateWindow(win);
        return true;
    }

    WindowUnderPointer() {
        const win = windowUnderPointer();
        if (!win)
            return [false, 0, 0, 0, 0, ''];
        Main.activateWindow(win);
        const r = win.get_frame_rect();
        return [true, r.x, r.y, r.width, r.height, win.get_title() ?? ''];
    }

    FrameUnderPointer() {
        const win = windowUnderPointer();
        if (!win)
            return [false, 0, 0, 0, 0];
        const r = win.get_frame_rect();
        return [true, r.x, r.y, r.width, r.height];
    }

    // Where a Capio window is right now (for tests and for checks after Place).
    Frame(title) {
        const r = capioWindow(title)?.get_frame_rect();
        return r ? [true, r.x, r.y, r.width, r.height] : [false, 0, 0, 0, 0];
    }

    Pointer() {
        const [x, y] = global.get_pointer();
        return [x, y];
    }

    PanelAnchor() {
        const [x, y] = this._button.get_transformed_position();
        const [w, h] = this._button.get_transformed_size();
        return [Math.round(x + w / 2), Math.round(y + h)];
    }

    SetRecording(on) {
        this._button.setRecording(on);
    }

    RecordingTime(text) {
        this._button.setTime(text);
    }

    SetShortcuts(pairs) {
        this._ungrabAll();
        this._button.showKeys(pairs);
        return pairs.map(([name, accel]) => {
            if (!ACTION_NAMES.has(name))
                return [name, false];
            if (!accel)
                return [name, true];
            const action = global.display.grab_accelerator(accel, Meta.KeyBindingFlags.NONE);
            if (action === Meta.KeyBindingAction.NONE)
                return [name, false];
            Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), Shell.ActionMode.ALL);
            this._grabs.set(action, name);
            return [name, true];
        });
    }

    // All monitors as a PNG, taken by the shell itself: no portal question, no shutter sound, and quick. Only into
    // Capio's own folder in the runtime directory (only this user can read it).
    async Screenshot(path) {
        const folder = `${GLib.get_user_runtime_dir()}/capio/`;
        if (!path.startsWith(folder) || path.includes('/..') || !path.endsWith('.png'))
            throw new Error('Not a Capio screenshot path');
        const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.PRIVATE, null);
        try {
            await new Shell.Screenshot().screenshot(false, stream);
        } finally {
            stream.close(null);
        }
    }

    // Rings around mouse clicks: drawn by the shell, so they are on screen and in the screencast.
    ClickRings(on) {
        if (this._ringTimer) {
            GLib.source_remove(this._ringTimer);
            this._ringTimer = 0;
        }
        if (!on)
            return;
        let wasDown = false;
        this._ringTimer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, POLL_MS, () => {
            const [x, y, mods] = global.get_pointer();
            const down = (mods & Clutter.ModifierType.BUTTON1_MASK) !== 0;
            if (down && !wasDown)
                this._ring(x, y);
            wasDown = down;
            return GLib.SOURCE_CONTINUE;
        });
    }

    _ring(x, y) {
        const half = RING_SIZE / 2;
        const ring = new St.Widget({
            style: `border: 3px solid ${RING_COLOR}; border-radius: ${half}px;`,
            width: RING_SIZE, height: RING_SIZE, x: x - half, y: y - half, reactive: false,
        });
        Main.layoutManager.uiGroup.add_child(ring);
        ring.set_pivot_point(0.5, 0.5);
        ring.set_scale(0.5, 0.5);
        ring.ease({
            scale_x: 1.25, scale_y: 1.25, opacity: 0, duration: 450,
            mode: Clutter.AnimationMode.EASE_OUT_QUAD,
            onComplete: () => ring.destroy(),
        });
    }

    // GNOME shows "<window> is ready" for a window that appears without focus. Capio's panels (frame, bar,
    // notices) do that on purpose, so skip the notice for them and keep it for every other app.
    _quietAttention(on) {
        const handler = Main.windowAttentionHandler;
        if (!handler?._onWindowDemandsAttention)
            return;
        global.display.disconnectObject(handler);
        const notify = on
            ? (display, win) => isCapio(win) || handler._onWindowDemandsAttention(display, win)
            : handler._onWindowDemandsAttention.bind(handler);
        global.display.connectObject('window-demands-attention', notify, 'window-marked-urgent', notify, handler);
    }

    // GNOME puts a black layer behind every see through fullscreen window and skips drawing what lies under it.
    // Capio's overlay is fullscreen and must show the live screen in the ready step (as on the Mac), so for
    // Capio's own windows that layer goes see through, and the window paints at 254 of 255: mutter only skips
    // the windows below a fully opaque one (meta-window-actor-wayland.c, subtract_background_opaque_region).
    _clearBlack(win) {
        const actor = win.get_compositor_private();
        if (!actor || !isCapio(win))
            return;
        const clear = () => {
            const black = actor.get_children().filter(c => c.constructor.$gtype.name === 'ClutterActor');
            black.forEach(c => (c.opacity = 0));
            if (black.length && actor.opacity === 255)
                actor.opacity = 254;
        };
        clear();
        // GNOME shows a new window by setting it to 255, so set it again when that happens.
        actor.connectObject('child-added', clear, 'notify::opacity', clear, this);
    }

    _ungrabAll() {
        for (const action of this._grabs?.keys() ?? []) {
            global.display.ungrab_accelerator(action);
            Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), Shell.ActionMode.NONE);
        }
        this._grabs?.clear();
    }
}
