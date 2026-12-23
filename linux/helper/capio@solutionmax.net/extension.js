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
import Mtk from 'gi://Mtk';
import Cairo from 'cairo';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {ClickWatch, KeyPill, KeyWatch, stepFrame, windowsAt, writePiece} from './watch.js';

const APP_ID = 'net.solutionmax.capio';
const APP_PATH = '/net/solutionmax/capio';
const CAPIO_PROGRAM = '/usr/bin/capio';
const BUS_NAME = 'net.solutionmax.CapioHelper';
const BUS_PATH = '/net/solutionmax/CapioHelper';
const RING_COLOR = 'rgba(91, 92, 240, 0.9)';
const RING_SIZE = 44;
const POLL_MS = 15;

const ACTION_ITEMS = [
    ['Select an Area', 'area'], ['Quick Screenshot', 'quick'], ['Window Screenshot', 'window'],
    ['Same Area Again', 'again'], ['Full Page', 'full-page'], ['Copy Text', 'text'], ['Make a Step Guide', 'guide'],
    ['Record Screencast', 'screencast'], ['Record GIF', 'gif'],
];
const ACTION_NAMES = new Set(ACTION_ITEMS.map(([, name]) => name));
// The clipboard list has a shortcut and no place in the menu: it only opens with the keys.
// Esc only belongs to Capio while it counts the clicks of a step guide.
const SHORTCUT_NAMES = new Set([...ACTION_NAMES, 'clipboard', 'guide-escape']);
// A picture bigger than this is not kept in the clipboard list; nor is longer text.
const CLIP_MAX_BYTES = 10 * 1024 * 1024;
const CLIP_MAX_TEXT = 1024 * 1024;
const TEXT_MIMES = ['text/plain;charset=utf-8', 'text/plain', 'UTF8_STRING', 'STRING'];
// Copied files (Files, a file dialog) are not kept: a path as text would paste as text, not as the file.
const FILE_MIMES = ['text/uri-list', 'x-special/gnome-copied-files'];
// Password managers mark what they copy with this (KeePassXC, Bitwarden, 1Password).
const SECRET_MIME = 'x-kde-passwordManagerHint';
// Terminals paste with Ctrl Shift V.
const TERMINALS = /terminal|ptyxis|kgx|console|konsole|kitty|alacritty|xterm|tilix|foot|wezterm|ghostty/i;
Gio._promisify(Shell.Screenshot.prototype, 'screenshot');
Gio._promisify(Shell.Screenshot.prototype, 'screenshot_area');
Gio._promisify(Gio.File.prototype, 'load_bytes_async', 'load_bytes_finish');

/// Exports `impl`'s methods of IFACE so that only Capio can call them: the caller must be the connection that owns
/// Capio's name (`owner()`), and that connection must be the installed Capio program (`trusted(owner)`, a promise).
/// Other apps in the session get AccessDenied; without this any of them could grab keys, read the clipboard,
/// read other windows' titles or move them.
function exportForCapio(impl, owner, trusted) {
    const info = Gio.DBusNodeInfo.new_for_xml(IFACE).interfaces[0];
    const gate = {};
    for (const method of info.methods) {
        const outs = method.out_args.map(a => a.signature);
        gate[`${method.name}Async`] = (params, invocation) => {
            const deny = () => invocation.return_dbus_error(
                'org.freedesktop.DBus.Error.AccessDenied', 'Only Capio may use the Capio helper.');
            const sender = invocation.get_sender();
            if (!owner() || sender !== owner()) {
                deny();
                return;
            }
            const fail = e => {
                logError(e, `Capio: ${method.name}`);
                invocation.return_dbus_error('org.freedesktop.DBus.Error.Failed', String(e.message ?? e));
            };
            // Calls wait for the same answer in the order they came, so their order stays.
            trusted(sender).then(ok => {
                if (!ok) {
                    deny();
                    return;
                }
                try {
                    // Most answers are immediate; Screenshot answers once the picture is written.
                    Promise.resolve(impl[method.name](...params)).then(out => invocation.return_value(
                        outs.length ? new GLib.Variant(`(${outs.join('')})`, outs.length === 1 ? [out] : out) : null), fail);
                } catch (e) {
                    fail(e);
                }
            });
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
    <method name="WorkArea">
      <arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="i" direction="out"/>
      <arg type="i" direction="out"/><arg type="i" direction="out"/><arg type="i" direction="out"/>
    </method>
    <method name="ClickRings"><arg type="b" direction="in"/></method>
    <method name="WatchClicks"><arg type="b" direction="in"/><arg type="b" direction="in"/></method>
    <signal name="Clicked"><arg type="u"/><arg type="i"/><arg type="i"/><arg type="u"/><arg type="d"/></signal>
    <signal name="Dragged"><arg type="i"/><arg type="i"/><arg type="d"/></signal>
    <signal name="Pictured">
      <arg type="u"/><arg type="s"/><arg type="i"/><arg type="i"/><arg type="i"/><arg type="i"/><arg type="s"/>
    </signal>
    <method name="Pop"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
    <method name="KeysReach"><arg type="s" direction="out"/></method>
    <method name="ShowKeys">
      <arg type="b" direction="in"/><arg type="i" direction="in"/><arg type="i" direction="in"/>
      <arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="s" direction="out"/>
    </method>
    <method name="Screenshot"><arg type="s" direction="in"/></method>
    <method name="ScreenshotArea">
      <arg type="s" direction="in"/><arg type="i" direction="in"/><arg type="i" direction="in"/>
      <arg type="i" direction="in"/><arg type="i" direction="in"/>
    </method>
    <method name="ScrollAt"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="d" direction="in"/></method>
    <method name="WindowAt">
      <arg type="i" direction="in"/><arg type="i" direction="in"/>
      <arg type="b" direction="out"/><arg type="i" direction="out"/><arg type="i" direction="out"/>
      <arg type="i" direction="out"/><arg type="i" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/>
    </method>
    <method name="Copy"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
    <method name="CopyFile"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
    <method name="WatchClipboard"><arg type="b" direction="in"/></method>
    <method name="Clipboard">
      <arg type="s" direction="in"/><arg type="b" direction="in"/>
      <arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/>
    </method>
    <method name="Paste"/>
    <signal name="ClipboardChanged"/>
    <method name="SetRecording"><arg type="b" direction="in"/></method>
    <method name="Captured"><arg type="s" direction="in"/></method>
    <method name="SetUpdate"><arg type="b" direction="in"/><arg type="s" direction="in"/></method>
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

/// The titles of the windows that open in the middle.
const CENTRED = ['Software Update', 'Capio Settings', 'Step guide'];

function capioWindow(title) {
    return global.get_window_actors()
        .map(a => a.meta_window)
        .find(w => w && isCapio(w) && w.get_title() === title) ?? null;
}

/// Pixels of GNOME for one point of GTK on a monitor. 1 when GNOME draws the scale itself; Ubuntu 24.04 leaves a screen at
/// 200% to the apps, and then GNOME counts in real pixels while Capio, like every GTK app, counts in points.
function pixelsPerPoint(m) {
    const [ok, , , drawn] = global.stage.get_capture_final_size(new Mtk.Rectangle({x: m.x, y: m.y, width: m.width, height: m.height}));
    return ok && drawn > 0 ? global.display.get_monitor_scale(m.index) / drawn : 1;
}

/// How Capio counts: a monitor begins where GNOME says, and what is on it is in points from there. Two monitors never overlap
/// then, whatever their scales are. This is the monitor with such a point on it, or the nearest one.
function monitorAt(x, y, scale = pixelsPerPoint) {
    const off = (v, low, size) => Math.max(low - v, v - (low + size - 1), 0);
    const far = m => off(x, m.x, m.width / scale(m)) + off(y, m.y, m.height / scale(m));
    return Main.layoutManager.monitors.map(m => [far(m), m]).reduce((a, b) => (b[0] < a[0] ? b : a))[1];
}

/// From Capio's points to GNOME's pixels, and back; the last one is the scale. Something with a size is on the monitor
/// its middle is on.
function toPixels(x, y, width = 0, height = 0) {
    const m = monitorAt(x + width / 2, y + height / 2);
    const k = pixelsPerPoint(m);
    return [Math.round(m.x + (x - m.x) * k), Math.round(m.y + (y - m.y) * k), k];
}

function toPoints(x, y) {
    const m = monitorAt(x, y, () => 1);
    const k = pixelsPerPoint(m);
    return [Math.round(m.x + (x - m.x) / k), Math.round(m.y + (y - m.y) / k), k];
}

/// A frame in points. A window counts as on the monitor GNOME says it is on.
function framePoints(r, m) {
    if (!m)
        return [r.x, r.y, r.width, r.height];
    const k = pixelsPerPoint(m);
    return [m.x + (r.x - m.x) / k, m.y + (r.y - m.y) / k, r.width / k, r.height / k].map(Math.round);
}

function windowPoints(win, m = Main.layoutManager.monitors[win.get_monitor()]) {
    return framePoints(win.get_frame_rect(), m);
}

/// The window and its frame as the monitor with that point sees it: a window may stick out over two of them.
function windowAt([px, py]) {
    const win = windowUnderPointer([px, py]);
    return win && [win, windowPoints(win, monitorAt(px, py, () => 1))];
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

/// The topmost ordinary window at a point (the mouse) on the active workspace, never one of Capio's own.
function windowUnderPointer([px, py] = global.get_pointer()) {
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

/// "#A3A4FF" as [r, g, b] from 0 to 1; anything else is Capio's own indigo.
function rgb(text) {
    const n = /^#[0-9a-f]{6}$/i.test(text) ? parseInt(text.slice(1), 16) : 0xa3a4ff;
    return [n >> 16 & 255, n >> 8 & 255, n & 255].map(v => v / 255);
}

// Capio's own glyph: viewfinder corners around a dot. After a capture the corners close for a moment and the dot goes to
// the accent; a small dot of its own says that an update waits.
const CapioIcon = GObject.registerClass(
class CapioIcon extends St.DrawingArea {
    _init() {
        super._init({style: 'width: 18px; height: 18px; margin: 0 4px;', y_align: Clutter.ActorAlign.CENTER});
        this._shut = 0;
        this._accent = rgb('');
        this._update = false;
        this.connect('destroy', () => this._stop());
    }

    captured(accent) {
        this._accent = rgb(accent);
        this._stop();
        if (!St.Settings.get().enable_animations)
            return;
        const start = GLib.get_monotonic_time();
        this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 16, () => {
            const t = (GLib.get_monotonic_time() - start) / 1e6;
            // A spring: shut, a little too far, and after a moment open again the same way.
            const spring = x => x <= 0 ? 0 : 1 - Math.exp(-9.2 * x) * Math.cos(16 * x);
            this._shut = spring(t) - spring(t - 1.6);
            this.queue_repaint();
            if (t < 2.6)
                return GLib.SOURCE_CONTINUE;
            this._timer = this._shut = 0;
            return GLib.SOURCE_REMOVE;
        });
    }

    setUpdate(on, accent) {
        this._accent = rgb(accent);
        this._update = on;
        this.queue_repaint();
    }

    _stop() {
        if (this._timer)
            GLib.source_remove(this._timer);
        this._timer = this._shut = 0;
    }

    vfunc_repaint() {
        const cr = this.get_context();
        const [w, h] = this.get_surface_size();
        const size = Math.min(w, h);
        cr.translate((w - size) / 2, (h - size) / 2);
        cr.scale(size / 18, size / 18);
        const c = this.get_theme_node().get_foreground_color();
        const ink = [c.red, c.green, c.blue].map(v => v / 255);
        const reach = 6.4 * (1 - 0.14 * this._shut);
        cr.setLineWidth(1.6);
        cr.setLineCap(Cairo.LineCap.ROUND);
        cr.setLineJoin(Cairo.LineJoin.ROUND);
        cr.setSourceRGBA(...ink, c.alpha / 255);
        for (const [sx, sy] of [[-1, -1], [1, -1], [1, 1], [-1, 1]]) {
            const [x, y] = [9 + sx * reach, 9 + sy * reach];
            cr.moveTo(x, y - sy * 4);
            cr.lineTo(x, y);
            cr.lineTo(x - sx * 4, y);
        }
        cr.stroke();
        const t = Math.min(Math.max(this._shut, 0), 1);
        cr.setSourceRGBA(...ink.map((v, i) => v + (this._accent[i] - v) * t), 1);
        cr.arc(9, 9, 2.2 + 0.8 * this._shut, 0, 2 * Math.PI);
        cr.fill();
        if (this._update) {
            // Its edge is cut out of the glyph, so it reads on any top bar.
            cr.setOperator(Cairo.Operator.CLEAR);
            cr.arc(14.7, 3.3, 4.6, 0, 2 * Math.PI);
            cr.fill();
            cr.setOperator(Cairo.Operator.OVER);
            cr.setSourceRGBA(...this._accent, 1);
            cr.arc(14.7, 3.3, 3.2, 0, 2 * Math.PI);
            cr.fill();
        }
        cr.$dispose();
    }
});

const CapioButton = GObject.registerClass(
class CapioButton extends PanelMenu.Button {
    _init() {
        super._init(0.5, 'Capio', false);
        this.recording = false;
        const box = new St.BoxLayout();
        this._icon = new CapioIcon();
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

    captured(accent) {
        if (!this.recording)
            this._icon.captured(accent);
    }

    setUpdate(on, accent) {
        this._icon.setUpdate(on, accent);
    }

    setTime(text) {
        this._time.clutter_text.set_markup(`<span foreground="#ff453a">●</span> <b>${GLib.markup_escape_text(text, -1)}</b>`);
    }
});

export default class CapioHelper extends Extension {
    enable() {
        this._button = new CapioButton();
        Main.panel.addToStatusArea('capio', this._button, 0, 'right');
        this._grabs = new Map();
        this._acceleratorId = global.display.connect('accelerator-activated', (_d, action) => {
            const name = this._grabs.get(action);
            if (name)
                runAction(name);
        });
        this._capioOwner = null;
        // Counts enable() runs: a handler left over from an earlier run sees another number and does nothing.
        this._run = (this._run ?? 0) + 1;
        this._watchId = Gio.bus_watch_name(Gio.BusType.SESSION, APP_ID, Gio.BusNameWatcherFlags.NONE,
            (_c, _n, owner) => (this._capioOwner = owner), () => {
                this._capioOwner = null;
                // Capio may have stopped in the middle of a recording, or of a guide: other apps get their Esc back.
                this._stopWatching();
                this._ungrab(name => name === 'guide-escape');
                this._button?.setRecording(false);
            });
        this._dbus = exportForCapio(this, () => this._capioOwner, owner => this._trusted(owner));
        this._quietAttention(true);
        // A new Wayland window has no app id or title yet; it does once it shows.
        global.display.connectObject('window-created', (_d, win) => {
            const id = win.connect('shown', () => {
                win.disconnect(id);
                this._clearBlack(win);
                this._keepComposited(win);
                this._centre(win);
            });
        }, 'notify::focus-window', () => this._keepOffCard(), this);
        this._nameId = Gio.bus_own_name(Gio.BusType.SESSION, BUS_NAME, Gio.BusNameOwnerFlags.REPLACE, null, null, null);
    }

    disable() {
        this._quietAttention(false);
        try {
            while (this._overlays > 0)
                this._composited(false);
        } catch (e) {
            logError(e, 'Capio: direct scanout back on');
        }
        this._overlays = 0;
        global.display.disconnectObject(this);
        global.get_window_actors().forEach(a => {
            a.disconnectObject(this);
            a.meta_window?.disconnectObject(this);
        });
        this._stopWatching();
        this.WatchClipboard(false);
        this._keyboard = this._mouse = null;
        this._ungrab();
        global.display.disconnect(this._acceleratorId);
        Gio.bus_unown_name(this._nameId);
        Gio.bus_unwatch_name(this._watchId);
        this._dbus.unexport();
        this._button.destroy();
        this._button = this._dbus = this._grabs = null;
    }

    // Capio's name on the bus is free for any program in the session to take before Capio starts. The helper
    // reads the clipboard and types keys for whoever holds it, so the holder must be the installed Capio program.
    // Asked once per connection; resolves to true or false.
    _trusted(owner) {
        if (this._trust?.owner === owner)
            return this._trust.answer;
        const answer = new Promise(done => Gio.DBus.session.call('org.freedesktop.DBus', '/org/freedesktop/DBus',
            'org.freedesktop.DBus', 'GetConnectionUnixProcessID', new GLib.Variant('(s)', [owner]), null,
            Gio.DBusCallFlags.NONE, 2000, null, (conn, res) => {
                try {
                    const [pid] = conn.call_finish(res).deepUnpack();
                    // "(deleted)": an update replaced the file while this Capio still runs from it.
                    const exe = GLib.file_read_link(`/proc/${pid}/exe`).replace(/ \(deleted\)$/, '');
                    if (exe !== CAPIO_PROGRAM)
                        throw new Error(`${exe} is not ${CAPIO_PROGRAM}`);
                    done(true);
                } catch (e) {
                    logError(e, 'Capio: the owner of the Capio name is not trusted');
                    done(false);
                }
            }));
        this._trust = {owner, answer};
        return answer;
    }

    // Settings and the update window open in the middle, and stay inside the screen when they grow: the update window is
    // small until it knows what is new. One that was moved by hand stays there, as long as all of it can be seen.
    _centre(win) {
        if (!isCapio(win) || !CENTRED.includes(win.get_title()))
            return;
        let last = null;
        const place = () => {
            const r = win.get_frame_rect();
            const area = win.get_work_area_current_monitor();
            const isMoved = last && (r.x !== last[0] || r.y !== last[1]);
            const spot = (at, size, start, room) =>
                Math.max(start, isMoved ? Math.min(at, start + room - size) : start + Math.round((room - size) / 2));
            last = [spot(r.x, r.width, area.x, area.width), spot(r.y, r.height, area.y, area.height)];
            if (r.x !== last[0] || r.y !== last[1])
                win.move_frame(true, ...last);
        };
        place();
        win.connectObject('size-changed', place, this);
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
            const [, , width, height] = windowPoints(win);
            const [px, py] = toPixels(x, y, width, height);
            win.move_frame(true, px, py);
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
        return [true, ...windowPoints(win), win.get_title() ?? ''];
    }

    FrameUnderPointer() {
        const [, frame] = windowAt(global.get_pointer()) ?? [];
        return frame ? [true, ...frame] : [false, 0, 0, 0, 0];
    }

    // The window at a point, and its app: which window a full page is taken of, and what a capture shows.
    WindowAt(x, y) {
        const [win, frame] = windowAt(toPixels(x, y)) ?? [];
        if (!win)
            return [false, 0, 0, 0, 0, '', ''];
        const app = Shell.WindowTracker.get_default().get_window_app(win);
        const id = (app?.get_id() ?? '').replace(/\.desktop$/, '');
        return [true, ...frame, app?.get_name() ?? win.get_wm_class() ?? '', id];
    }

    // Where a Capio window is right now (for tests and for checks after Place).
    Frame(title) {
        const win = capioWindow(title);
        return win ? [true, ...windowPoints(win)] : [false, 0, 0, 0, 0];
    }

    Pointer() {
        const [x, y] = global.get_pointer();
        return toPoints(x, y).slice(0, 2);
    }

    // The screen with a point on it, without the top bar and the dock.
    WorkArea(x, y) {
        const m = monitorAt(x, y);
        return framePoints(Main.layoutManager.getWorkAreaForMonitor(m.index), m);
    }

    PanelAnchor() {
        const [x, y] = this._button.get_transformed_position();
        const [w, h] = this._button.get_transformed_size();
        return toPoints(x + w / 2, y + h).slice(0, 2);
    }

    SetRecording(on) {
        this._button.setRecording(on);
    }

    Captured(accent) {
        this._button.captured(accent);
    }

    SetUpdate(on, accent) {
        this._button.setUpdate(on, accent);
    }

    RecordingTime(text) {
        this._button.setTime(text);
    }

    SetShortcuts(pairs) {
        this._ungrab();
        this._button.showKeys(pairs);
        return pairs.map(([name, accel]) => {
            if (!SHORTCUT_NAMES.has(name))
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
    // Without Capio's card or a picture on its way to it; a pinned capture is there to be seen.
    async Screenshot(path) {
        await this._write(path, stream => this._without(/^capio:(toast|overlay-flight)/,
            () => new Shell.Screenshot().screenshot(false, stream)));
    }

    // The same of one area, without Capio's own panels: they are see through while the shell paints the picture, which
    // it does before the call returns, so on the screen they never blink.
    async ScreenshotArea(path, x, y, width, height) {
        if (width < 1 || height < 1)
            throw new Error('Nothing to take');
        const [px, py, k] = toPixels(x, y, width, height);
        await this._write(path, stream => this._without(/^capio:/,
            () => new Shell.Screenshot().screenshot_area(px, py, Math.round(width * k), Math.round(height * k), stream)));
    }

    // Capio's own windows with such a title are see through while `take` runs.
    _without(titles, take) {
        const own = global.get_window_actors().filter(a =>
            isCapio(a.meta_window) && titles.test(a.meta_window.get_title() ?? ''));
        // A window that is just fading in ends its fade here: it is then fully there, not as clear as it was at that moment.
        const were = own.map(a => a.get_transition('opacity') ? 255 : a.opacity);
        own.forEach(a => (a.opacity = 0));
        try {
            return take();
        } finally {
            own.forEach((a, i) => (a.opacity = were[i]));
        }
    }

    async _write(path, take) {
        const folder = `${GLib.get_user_runtime_dir()}/capio/`;
        if (!path.startsWith(folder) || path.includes('/..') || !path.endsWith('.png'))
            throw new Error('Not a Capio screenshot path');
        const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.PRIVATE, null);
        try {
            await take(stream);
        } finally {
            stream.close(null);
        }
    }

    // Full page: turns the wheel over (x, y), `points` down or up when negative, and puts the mouse back where the
    // user has it. In small turns: Firefox goes one screen at most for one turn. Not as a finger on a touchpad: then
    // the page goes on by itself and bounces at its end.
    async ScrollAt(x, y, points) {
        this._mouse ??= Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        const time = () => GLib.get_monotonic_time();
        const wait = ms => new Promise(done => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            done();
            return GLib.SOURCE_REMOVE;
        }));
        // The user is about to click Stop or Cancel: that click must not land on the page.
        for (let i = 0; i < 40 && this._overButtons(); i++)
            await wait(50);
        const [wasX, wasY] = global.get_pointer();
        const [px, py] = toPixels(x, y);
        this._mouse?.notify_absolute_motion(time(), px, py);
        for (let left = points; Math.abs(left) >= 0.01;) {
            const turn = Math.max(-8, Math.min(8, left));
            this._mouse?.notify_scroll_continuous(time(), 0, turn,
                Clutter.ScrollSource.CONTINUOUS, Clutter.ScrollFinishFlags.NONE);
            left -= turn;
        }
        // GTK scrolls with its next frame, and only what is under the mouse then.
        await wait(80);
        // Plus what the user moved it meanwhile.
        const [nowX, nowY] = global.get_pointer();
        this._mouse?.notify_absolute_motion(time(), wasX + nowX - px, wasY + nowY - py);
    }

    // The buttons are all of Capio's page window that takes the mouse.
    _overButtons() {
        let actor = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, ...global.get_pointer().slice(0, 2));
        while (actor && !(actor instanceof Meta.WindowActor))
            actor = actor.get_parent();
        const win = actor?.meta_window;
        return !!win && isCapio(win) && win.get_title() === 'capio:page';
    }

    // The clipboard, set by the shell. Mutter ignores a Wayland app that sets it while another app (or none)
    // has the keyboard, and that is the usual case for Capio: the overlay is gone before the picture is saved.
    Copy(mime, text) {
        this._ownCopy = true;
        const clipboard = St.Clipboard.get_default();
        if (mime.startsWith('text/plain'))
            clipboard.set_text(St.ClipboardType.CLIPBOARD, text);
        else
            clipboard.set_content(St.ClipboardType.CLIPBOARD, mime, new GLib.Bytes(new TextEncoder().encode(text)));
    }

    // The bytes of a file as `mime` (a screenshot as image/png).
    async CopyFile(mime, path) {
        const [bytes] = await Gio.File.new_for_path(path).load_bytes_async(null);
        this._ownCopy = true;
        St.Clipboard.get_default().set_content(St.ClipboardType.CLIPBOARD, mime, bytes);
    }

    // The clipboard list. A Wayland app is not told when another app copies something; the shell is. While
    // Capio's "Remember the clipboard" is on, the helper tells Capio (and only Capio) that the clipboard changed,
    // without the content; Capio then asks for it with Clipboard().
    WatchClipboard(on) {
        const selection = global.display.get_selection();
        selection.disconnectObject(this);
        this._ownCopy = false;
        if (!on)
            return;
        selection.connectObject('owner-changed', (_s, type, source) => {
            if (type !== Meta.SelectionType.SELECTION_CLIPBOARD || !source || !this._capioOwner)
                return;
            const own = this._ownCopy;
            this._ownCopy = false;
            // When the app that copied something quits or clears the clipboard, GNOME puts its own kept copy
            // back, as plain text without the password mark. That is nothing new, and must not get into the
            // list: it may be the password that was skipped a moment ago.
            if (!own && source instanceof Meta.SelectionSourceMemory)
                return;
            const win = global.display.focus_window;
            const app = win ? Shell.WindowTracker.get_default().get_window_app(win) : null;
            this._clipApp = own ? 'Capio' : app?.get_name() ?? win?.get_wm_class() ?? '';
            Gio.DBus.session.emit_signal(this._capioOwner, BUS_PATH, BUS_NAME, 'ClipboardChanged', null);
        }, this);
    }

    // What is on the clipboard now: ['text', the text, app], ['image', '', app] with the PNG written to `path`
    // (in Capio's runtime folder), ['secret', '', app] for a password with `skipSecrets`, else ['none', '', ''].
    async Clipboard(path, skipSecrets) {
        const clipboard = St.Clipboard.get_default();
        const type = St.ClipboardType.CLIPBOARD;
        const mimes = clipboard.get_mimetypes(type);
        const app = this._clipApp ?? '';
        if (FILE_MIMES.some(m => mimes.includes(m)))
            return ['none', '', ''];
        if (skipSecrets && mimes.includes(SECRET_MIME))
            return ['secret', '', app];
        // GNOME frees the bytes as soon as a get_content callback returns (using them later crashes the shell),
        // so they are checked and copied inside it.
        const read = (mime, max, take) => new Promise(done => clipboard.get_content(type, mime, (_c, bytes) => {
            const size = bytes?.get_size() ?? 0;
            done(size > 0 && size <= max ? take(bytes.toArray()) : null);
        }));
        const textMime = TEXT_MIMES.find(m => mimes.includes(m));
        if (textMime) {
            const text = await read(textMime, CLIP_MAX_TEXT, data => new TextDecoder().decode(data));
            return text?.trim() ? ['text', text, app] : ['none', '', ''];
        }
        if (!mimes.includes('image/png'))
            return ['none', '', ''];
        const folder = `${GLib.get_user_runtime_dir()}/capio/`;
        if (!path.startsWith(folder) || path.includes('/..') || !path.endsWith('.png'))
            throw new Error('Not a Capio clipboard path');
        const data = await read('image/png', CLIP_MAX_BYTES, bytes => new Uint8Array(bytes));
        if (!data)
            return ['none', '', ''];
        // ponytail: written in one go on the shell's thread, into memory (the runtime folder). Fine up to the
        // 10 MB limit; write in the background if a higher limit is ever wanted.
        Gio.File.new_for_path(path).replace_contents(data, null, false,
            Gio.FileCreateFlags.PRIVATE | Gio.FileCreateFlags.REPLACE_DESTINATION, null);
        return ['image', '', app];
    }

    // Types the paste keys into the window that has the keyboard, once Capio's list has given it back.
    Paste() {
        let tries = 0;
        const run = this._run;
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 40, () => {
            if (run !== this._run || !this._dbus)
                return GLib.SOURCE_REMOVE;
            const win = global.display.focus_window;
            if ((!win || isCapio(win)) && ++tries < 25)
                return GLib.SOURCE_CONTINUE;
            if (win && !isCapio(win))
                this._typePaste(TERMINALS.test(win.get_wm_class() ?? ''));
            return GLib.SOURCE_REMOVE;
        });
    }

    _typePaste(shift) {
        this._keyboard ??= Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const keys = [Clutter.KEY_Control_L, ...shift ? [Clutter.KEY_Shift_L] : [], Clutter.KEY_v];
        const time = () => GLib.get_monotonic_time();
        keys.forEach(k => this._keyboard.notify_keyval(time(), k, Clutter.KeyState.PRESSED));
        keys.reverse().forEach(k => this._keyboard.notify_keyval(time(), k, Clutter.KeyState.RELEASED));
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

    _stopWatching() {
        this.ClickRings(false);
        this.WatchClicks(false);
        this.ShowKeys(false);
    }

    // Tells Capio about every click that is not on Capio itself: `Clicked` at once (number, place, button, time in ms), `Dragged`
    // where a drag ended, and with `pictures` a moment later `Pictured`: the window that was clicked in, as it was right before the click, as PNG in
    // Capio's runtime folder, with its place and its app. No path when that failed.
    WatchClicks(on, pictures) {
        this._clicks?.stop();
        this._clicks = null;
        if (!on)
            return;
        let count = 0;
        const tell = (name, variant) => this._capioOwner &&
            Gio.DBus.session.emit_signal(this._capioOwner, BUS_PATH, BUS_NAME, name, variant);
        this._pops = new Set();
        const unseen = take => {
            this._pops.forEach(b => (b.visible = false));
            try {
                return this._without(/^capio:/, take);
            } finally {
                this._pops.forEach(b => (b.visible = true));
            }
        };
        this._clicks = new ClickWatch(pictures, unseen, click => {
            if (this._isOwnSpot())
                return true;
            const n = ++count;
            tell('Clicked', new GLib.Variant('(uiiud)', [n, ...toPoints(click.x, click.y).slice(0, 2), click.button, click.time]));
            if (pictures)
                this._pictureStep(n, click).catch(e => {
                    logError(e, 'Capio: the window of a step');
                    return ['', 0, 0, 0, 0, ''];
                }).then(step => tell('Pictured', new GLib.Variant('(usiiiis)', [n, ...step])));
            return false;
        }, ({x, y, time}) => tell('Dragged', new GLib.Variant('(iid)', [...toPoints(x, y).slice(0, 2), time])));
    }

    async _pictureStep(n, {x, y, look}) {
        const isDesktop = w => [w.get_gtk_application_id?.(), w.get_wm_class()].includes(DESKTOP_ICONS);
        const [win, popups] = windowsAt([x, y], isCapio, isDesktop);
        const monitor = monitorAt(x, y, () => 1);
        const frame = stepFrame(win, popups, [x, y], monitor, pixelsPerPoint(monitor));
        const app = win && Shell.WindowTracker.get_default().get_window_app(win);
        const about = [...framePoints(frame, monitor), app?.get_name() ?? win?.get_wm_class() ?? ''];
        const path = `${GLib.get_user_runtime_dir()}/capio/step-${n}.png`;
        try {
            if (!look)
                throw new Error('no look at the screen yet');
            await this._write(path, stream => writePiece(look, frame, stream));
            return [path, ...about];
        } catch (e) {
            logError(e, 'Capio: the picture of a step');
            return ['', ...about];
        }
    }

    // Whether the mouse is on one of Capio's own windows, its button in the top bar, or the menu of that.
    _isOwnSpot() {
        let actor = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, ...global.get_pointer().slice(0, 2));
        for (; actor; actor = actor.get_parent()) {
            if (actor === this._button || actor === this._button?.menu?.actor || (actor instanceof Meta.WindowActor && isCapio(actor.meta_window)))
                return true;
        }
        return false;
    }

    // A round number in the accent that jumps up where you clicked: this click is a step.
    Pop(x, y, text, accent) {
        const [px, py, k] = toPixels(x, y);
        const size = Math.round(34 * k);
        const [r, g, b] = rgb(accent).map(v => Math.round(v * 255));
        const badge = new St.Label({
            text, reactive: false, x: px - size / 2, y: py - size / 2, width: size, height: size,
            style: `background-color: rgb(${r}, ${g}, ${b}); color: white; border: ${Math.round(2.5 * k)}px solid white; border-radius: ${size}px;
                font-size: ${Math.round(15 * k)}px; font-weight: 700; text-align: center; padding-top: ${Math.round(4 * k)}px;`,
        });
        Main.layoutManager.uiGroup.add_child(badge);
        // Not in the picture of the next step.
        this._pops?.add(badge);
        badge.connect('destroy', () => this._pops?.delete(badge));
        badge.set_pivot_point(0.5, 0.5);
        badge.set_scale(0.4, 0.4);
        badge.ease({scale_x: 1, scale_y: 1, duration: 260, mode: Clutter.AnimationMode.EASE_OUT_BACK});
        // A timer and not a delay: without animations a delay is skipped, and the number would be gone at once.
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 580, () => {
            badge.ease({opacity: 0, translation_y: -10 * k, duration: 200, mode: Clutter.AnimationMode.EASE_IN_QUAD, onComplete: () => badge.destroy()});
            return GLib.SOURCE_REMOVE;
        });
    }

    // How much of the shortcuts it can see: see `KeyWatch.reach`.
    KeysReach() {
        return KeyWatch.reach();
    }

    // Shows the shortcuts you press at the bottom of an area, for as long as it is recorded. They stay in here: Capio does
    // not hear about them, and nothing else you type is looked at. Answers what `KeysReach` does.
    ShowKeys(on, x, y, width, height) {
        this._keys?.stop();
        this._pill?.stop();
        this._keys = this._pill = null;
        const reach = KeyWatch.reach();
        if (!on || reach === 'no')
            return reach;
        const [px, py, k] = toPixels(x, y, width, height);
        this._pill = new KeyPill({x: px, y: py, width: width * k, height: height * k}, k);
        this._keys = new KeyWatch(caps => this._pill?.show(caps));
        return reach;
    }

    _ring(x, y) {
        const size = RING_SIZE * toPoints(x, y)[2];
        const half = size / 2;
        const ring = new St.Widget({
            style: `border: 3px solid ${RING_COLOR}; border-radius: ${RING_SIZE / 2}px;`,
            width: size, height: size, x: x - half, y: y - half, reactive: false,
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

    // When the trim strip goes, GNOME hands the keyboard to the newest window: the card, which only shows. It goes
    // on to the app under it, unless the card was clicked. The bar of a step guide never needs it: you are busy in another app.
    _keepOffCard() {
        const is = (win, what) => isCapio(win) && what.test(win.get_title() ?? '');
        const quiet = win => is(win, /^capio:(toast|overlay-flight|guide-bar|overlay-guide)/);
        const {BUTTON1_MASK, BUTTON2_MASK, BUTTON3_MASK} = Clutter.ModifierType;
        const buttons = BUTTON1_MASK | BUTTON2_MASK | BUTTON3_MASK;
        const now = global.display.focus_window;
        if (!now || !quiet(now) || (global.get_pointer()[2] & buttons && !is(now, /^capio:guide-bar/)))
            return;
        const here = global.workspace_manager.get_active_workspace();
        const next = global.display.get_tab_list(Meta.TabList.NORMAL_ALL, here).find(win => !quiet(win) && !win.minimized);
        next?.focus(global.get_current_time());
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
            // Not reactive: clicks and scrolling that Capio's window lets through would end up on that layer.
            black.forEach(c => {
                c.opacity = 0;
                c.reactive = false;
            });
            if (black.length && actor.opacity === 255)
                actor.opacity = 254;
        };
        clear();
        // GNOME shows a new window by setting it to 255, so set it again when that happens.
        actor.connectObject('child-added', clear, 'notify::opacity', clear, this);
    }

    // On a real graphics card GNOME hands a fullscreen window straight to the screen, without the desktop under
    // it ("direct scanout"), and does not look whether the window is see through: Capio's overlay over the live
    // screen then shows black until something else appears on top. While an overlay is open, GNOME is told to
    // keep drawing the whole desktop.
    _keepComposited(win) {
        if (!isCapio(win) || !/^capio:(overlay-|page$)/.test(win.get_title() ?? ''))
            return;
        this._composited(true);
        const run = this._run;
        const id = win.connect('unmanaged', () => {
            win.disconnect(id);
            if (run === this._run)
                this._composited(false);
        });
    }

    _composited(on) {
        // Every "off" needs its "on" (GNOME counts them); an overlay closed after the helper stopped has none.
        if (!on && !(this._overlays > 0))
            return;
        const compositor = global.compositor;
        // GNOME 48 moved this from Meta to the compositor.
        if (on && compositor.disable_unredirect)
            compositor.disable_unredirect();
        else if (on)
            Meta.disable_unredirect_for_display(global.display);
        else if (compositor.enable_unredirect)
            compositor.enable_unredirect();
        else
            Meta.enable_unredirect_for_display(global.display);
        // After the call: a GNOME without it throws above and the count stays right.
        this._overlays = (this._overlays ?? 0) + (on ? 1 : -1);
    }

    _ungrab(which = () => true) {
        for (const [action, name] of [...this._grabs ?? []].filter(([, name]) => which(name))) {
            global.display.ungrab_accelerator(action);
            Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), Shell.ActionMode.NONE);
            this._grabs.delete(action);
        }
    }
}
