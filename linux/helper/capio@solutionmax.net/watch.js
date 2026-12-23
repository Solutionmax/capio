// What the helper watches while you record or make a step guide: where you click, how the screen looked just before that,
// and which shortcuts you press. All of it only from start to stop, and nothing is kept.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import Clutter from 'gi://Clutter';
import IBus from 'gi://IBus';
import Meta from 'gi://Meta';
import Mtk from 'gi://Mtk';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {PACKAGE_VERSION} from 'resource:///org/gnome/shell/misc/config.js';
import {isShortcut, keyCaps, joinCaps, pillScale} from './keys.js';

const POLL_MS = 15;
/// How often the screen is looked at while something moves on it, and how old a picture has to be to be from before a click:
/// the button may have gone down a turn of the poll earlier than it was seen.
const LOOK_MS = 120;
const BEFORE_MS = POLL_MS + 10;
/// Let go this many pixels further on is a drag.
const DRAG = 24;

/// A key that is held comes again within this time.
const HELD_MS = 700;

const now = () => GLib.get_monotonic_time() / 1000;

/// Clicks, and with `pictures` the screen as it was right before each of them.
/// Wayland tells a helper nothing about clicks that go to an app, so it asks where the mouse is and whether a button is down.
export class ClickWatch {
    /// `onClick({x, y, button, time, look})`, in GNOME's pixels; `look` is the picture to hand to `writePiece`, or null.
    /// It answers whether that was on Capio itself: then a drag from there is none.
    /// `onDragged({x, y, time})`: where a drag ended.
    /// `unseen(take)` runs `take` while Capio's own windows can not be seen.
    constructor(pictures, unseen, onClick, onDragged) {
        this._looks = [];
        this._unseen = unseen;
        // On Wayland GNOME reports the right button with the mask of the second one.
        const masks = [[Clutter.BUTTON_PRIMARY, Clutter.ModifierType.BUTTON1_MASK], [Clutter.BUTTON_SECONDARY, Clutter.ModifierType.BUTTON2_MASK]];
        let was = global.get_pointer()[2], from = null;
        this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, POLL_MS, () => {
            const [x, y, mods] = global.get_pointer();
            const time = now();
            for (const [button, mask] of masks) {
                if ((mods & mask) && !(was & mask)) {
                    const isOurs = onClick({x, y, button, time, look: pictures ? this._before(time) : null});
                    from = isOurs ? null : [x, y];
                } else if (!(mods & mask) && (was & mask) && from && Math.hypot(x - from[0], y - from[1]) >= DRAG) {
                    onDragged({x, y, time});
                }
            }
            was = mods;
            return GLib.SOURCE_CONTINUE;
        });
        if (!pictures)
            return;
        this._shot = new Shell.Screenshot();
        // A screen on which nothing moves is not drawn, and then the last picture of it is still right.
        this._isNew = true;
        global.stage.connectObject('after-paint', () => (this._isNew = true), this);
        this._look();
        this._looker = GLib.timeout_add(GLib.PRIORITY_DEFAULT, LOOK_MS, () => {
            this._look();
            return GLib.SOURCE_CONTINUE;
        });
    }

    stop() {
        for (const id of [this._timer, this._looker]) {
            if (id)
                GLib.source_remove(id);
        }
        this._timer = this._looker = 0;
        global.stage.disconnectObject(this);
        this._looks = [];
        this._shot = null;
    }

    _look() {
        if (!this._isNew || this._isLooking)
            return;
        this._isNew = false;
        this._isLooking = true;
        const time = now(), shot = this._shot;
        // Painted before the call returns, so Capio's windows never blink.
        this._unseen(() => shot.screenshot_stage_to_content((_s, res) => {
            this._isLooking = false;
            try {
                const [content, scale] = shot.screenshot_stage_to_content_finish(res);
                if (this._timer)
                    this._looks = [...this._looks.slice(-2), {time, scale, texture: content.get_texture()}];
            } catch (e) {
                logError(e, 'Capio: a look at the screen');
            }
        }));
    }

    _before(time) {
        return this._looks.findLast(l => l.time <= time - BEFORE_MS) ?? this._looks[0] ?? null;
    }
}

/// Writes a piece of a look as PNG; `r` in GNOME's pixels.
export function writePiece(look, r, stream) {
    return new Promise((done, failed) => Shell.Screenshot.composite_to_stream(look.texture,
        Math.round(r.x * look.scale), Math.round(r.y * look.scale), Math.round(r.width * look.scale), Math.round(r.height * look.scale),
        look.scale, null, 0, 0, 1, stream, (_s, res) => {
            try {
                done(Shell.Screenshot.composite_to_stream_finish(res));
            } catch (e) {
                failed(e);
            }
        }));
}

const MONITOR = ['org.freedesktop.a11y.Manager', '/org/freedesktop/a11y/Manager', 'org.freedesktop.a11y.KeyboardMonitor'];
/// GNOME lets one program hear the keyboard: the one with this name, the screen reader.
const READER_NAME = 'org.gnome.Orca.KeyboardMonitor';

/// The shortcuts you press, for as long as it runs. What you type goes no further than `isShortcut`: it is dropped at once.
export class KeyWatch {
    constructor(onShortcut) {
        this._onShortcut = onShortcut;
        this._down = new Map();
        this._echoes = new Set();
        this._reader = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.applications'});
        const isReader = KeyWatch.reach() === 'all';
        this._listenToInput(isReader);
        if (isReader)
            this._listenAsReader();
    }

    /// 'all': every shortcut (GNOME 48 and newer). 'fields': only while a text field has the keyboard. 'no': the screen reader needs it.
    static reach() {
        if (parseInt(PACKAGE_VERSION, 10) < 48)
            return 'fields';
        return new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.applications'}).get_boolean('screen-reader-enabled') ? 'no' : 'all';
    }

    stop() {
        this._reader?.disconnectObject(this);
        this._reader = null;
        if (this._signal)
            Gio.DBus.session.signal_unsubscribe(this._signal);
        if (this._name) {
            // GNOME counts who listens: without this every key comes once more after the next start.
            Gio.DBus.session.call(...MONITOR, 'UnwatchKeyboard', null, null, Gio.DBusCallFlags.NONE, -1, null, null);
            Gio.bus_unown_name(this._name);
        }
        if (this._plain)
            IBus.InputContext.prototype.process_key_event_async = this._plain;
        this._signal = this._name = 0;
        this._plain = null;
    }

    _listenAsReader() {
        const bus = Gio.DBus.session;
        this._signal = bus.signal_subscribe(MONITOR[0], MONITOR[2], 'KeyEvent', MONITOR[1], null, Gio.DBusSignalFlags.NONE,
            (_c, _s, _p, _i, _n, args) => {
                const [released, state, keysym] = args.deepUnpack();
                // In a text field GNOME tells about every key twice: on its way to the input method, and back.
                if (!this._echoes.delete(keysym) || released)
                    this._key(released, state, keysym);
            });
        // Whoever needs the screen reader comes first: it can take the name, and it gets it when it starts.
        this._name = Gio.bus_own_name(Gio.BusType.SESSION, READER_NAME,
            Gio.BusNameOwnerFlags.ALLOW_REPLACEMENT | Gio.BusNameOwnerFlags.DO_NOT_QUEUE, null,
            () => bus.call(...MONITOR, 'WatchKeyboard', null, null, Gio.DBusCallFlags.NONE, -1, null, (c, res) => {
                try {
                    c.call_finish(res);
                } catch (e) {
                    logError(e, 'Capio: shortcuts can not be shown');
                }
            }), null);
        this._reader.connectObject('changed::screen-reader-enabled', () => this.stop(), this);
    }

    // The keys that pass through the input method. Before GNOME 48 that is all the helper can see; after that it tells
    // which keys are about to come twice.
    _listenToInput(isReader) {
        const context = IBus.InputContext.prototype;
        const plain = this._plain = context.process_key_event_async;
        const key = (released, state, keysym) => {
            if (!isReader)
                this._key(released, state, keysym);
            else if (!released && isShortcut(state, keysym) && !this._isSecret())
                this._echoes.add(keysym);
        };
        context.process_key_event_async = function (keysym, code, state, ...rest) {
            key((state & IBus.ModifierType.RELEASE_MASK) !== 0, state, keysym);
            return plain.call(this, keysym, code, state, ...rest);
        };
    }

    _key(released, state, keysym) {
        // The same press can come twice, and a key held down comes again and again: it counts once.
        // Shift can be let go first, then P comes up as p.
        const key = keysym >= 0x41 && keysym <= 0x5a ? keysym + 0x20 : keysym;
        if (released) {
            this._down.delete(key);
            return;
        }
        if (!isShortcut(state, keysym) || this._isSecret())
            return;
        // Not every key is seen to come up: Ctrl W takes its text field along.
        const isHeld = now() - (this._down.get(key) ?? -Infinity) < HELD_MS;
        this._down.set(key, now());
        if (!isHeld)
            this._onShortcut(keyCaps(state, keysym));
    }

    _isSecret() {
        const purpose = Main.inputMethod?._purpose;
        return purpose === Clutter.InputContentPurpose.PASSWORD || purpose === Clutter.InputContentPurpose.PIN;
    }
}

const PILL_MS = 1500;

/// The shortcuts as key caps at the bottom of the area that is recorded: drawn by the shell, so they are in the video.
export class KeyPill {
    /// `area` in GNOME's pixels, `scale` how many of them make a point.
    constructor(area, scale) {
        this._area = area;
        this._scale = scale * pillScale(area.width / scale, area.height / scale);
        this._shown = [];
        this._pill = new St.BoxLayout({
            opacity: 0, reactive: false,
            style: `background-color: rgba(24, 31, 39, 0.94); border: 1px solid rgba(255, 255, 255, 0.22); border-radius: ${this._px(20)}px;
                padding: ${this._px(9)}px ${this._px(11)}px; spacing: ${this._px(7)}px; box-shadow: 0 ${this._px(6)}px ${this._px(18)}px rgba(0, 0, 0, 0.35);`,
        });
        this._pill.set_pivot_point(0.5, 1);
        Main.layoutManager.uiGroup.add_child(this._pill);
    }

    _px(points) {
        return Math.round(points * this._scale);
    }

    show(caps) {
        this._shown = joinCaps(this._shown, caps);
        this._fill();
        if (this._timer)
            GLib.source_remove(this._timer);
        this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, PILL_MS, () => {
            this._timer = 0;
            this._shown = [];
            this._pill.ease({opacity: 0, translation_y: this._px(8), duration: 220, mode: Clutter.AnimationMode.EASE_OUT_QUAD});
            return GLib.SOURCE_REMOVE;
        });
    }

    _fill() {
        const isThere = this._pill.opacity > 0;
        this._pill.destroy_all_children();
        this._shown.forEach(({caps, times}, i) => {
            if (i)
                this._pill.add_child(new St.Widget({width: this._px(8)}));
            caps.forEach(c => this._pill.add_child(this._cap(c)));
            if (times > 1)
                this._pill.add_child(this._label(`×${times}`, 'color: rgba(180, 190, 199, 1);'));
        });
        const [, width] = this._pill.get_preferred_width(-1);
        const [, height] = this._pill.get_preferred_height(-1);
        const a = this._area;
        this._pill.set_position(Math.round(a.x + (a.width - width) / 2), Math.round(a.y + a.height - height - Math.min(this._px(28), a.height * 0.06)));
        this._pill.remove_all_transitions();
        if (!isThere) {
            this._pill.translation_y = this._px(14);
            this._pill.set_scale(0.94, 0.94);
        }
        this._pill.ease({opacity: 255, translation_y: 0, scale_x: 1, scale_y: 1, duration: 240, mode: Clutter.AnimationMode.EASE_OUT_BACK});
    }

    _label(text, extra) {
        return new St.Label({text, y_align: Clutter.ActorAlign.CENTER, style: `font-size: ${this._px(17)}px; font-weight: 600; ${extra}`});
    }

    _cap(text) {
        const label = this._label(text, 'color: #F5F8FA; text-align: center;');
        label.x_expand = true;
        label.x_align = Clutter.ActorAlign.CENTER;
        return new St.Bin({
            child: label,
            style: `background-color: rgba(255, 255, 255, 0.14); border-radius: ${this._px(10)}px; min-width: ${this._px(20)}px; padding: ${this._px(5)}px ${this._px(9)}px;`,
        });
    }

    stop() {
        if (this._timer)
            GLib.source_remove(this._timer);
        this._timer = 0;
        this._pill.destroy();
    }
}

/// The window that was clicked in, and the menus and small windows of it that are open now. `isOwn` tells which are Capio's.
export function windowsAt([px, py], isOwn, isDesktop) {
    const ordinary = [Meta.WindowType.NORMAL, Meta.WindowType.DIALOG, Meta.WindowType.MODAL_DIALOG];
    const all = global.get_window_actors().filter(a => a.visible).map(a => a.meta_window)
        .filter(w => w && !isOwn(w) && !isDesktop(w) && !w.minimized && w.showing_on_its_workspace());
    const root = w => {
        while (!ordinary.includes(w.get_window_type()) && w.get_transient_for())
            w = w.get_transient_for();
        return w;
    };
    const hit = all.findLast(w => {
        const r = w.get_frame_rect();
        return px >= r.x && px < r.x + r.width && py >= r.y && py < r.y + r.height;
    });
    const win = hit && root(hit);
    if (!win || !ordinary.includes(win.get_window_type()))
        return [null, []];
    const isOver = w => w !== win && (root(w) === win || w.get_transient_for() === win);
    return [win, all.filter(isOver)];
}

/// What a step shows: the window with the menus and small windows that hang over it, or a piece of the screen round the click.
export function stepFrame(win, popups, [px, py], monitor, scale) {
    const inside = new Mtk.Rectangle({x: monitor.x, y: monitor.y, width: monitor.width, height: monitor.height});
    const cut = r => {
        const [ok, both] = inside.intersect(new Mtk.Rectangle(r));
        return ok ? both : inside;
    };
    if (win) {
        const box = w => w.get_frame_rect();
        return cut(popups.reduce((all, p) => all.union(box(p)), box(win)));
    }
    const width = Math.min(900 * scale, monitor.width), height = Math.min(560 * scale, monitor.height);
    const at = (p, size, start, room) => Math.round(Math.max(start, Math.min(p - size / 2, start + room - size)));
    return cut({x: at(px, width, monitor.x, monitor.width), y: at(py, height, monitor.y, monitor.height), width: Math.round(width), height: Math.round(height)});
}
