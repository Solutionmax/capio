// Which keys are a shortcut, and how they are written on key caps. No GNOME in here, so it can be checked with
// `gjs -m helper/keys-check.js`.
const SHIFT = 1, CONTROL = 4, ALT = 8, SUPER = 64 | 1 << 26;

const NAMES = new Map([
    [0xff08, '⌫'], [0xff09, 'Tab'], [0xfe20, 'Tab'], [0xff0d, '↵'], [0xff8d, '↵'], [0xff1b, 'Esc'], [0xffff, 'Delete'],
    [0xff50, 'Home'], [0xff57, 'End'], [0xff51, '←'], [0xff52, '↑'], [0xff53, '→'], [0xff54, '↓'],
    [0xff55, 'Page Up'], [0xff56, 'Page Down'], [0xff63, 'Insert'], [0xff61, 'Print'],
    ...Array.from({length: 12}, (_, i) => [0xffbe + i, `F${i + 1}`]),
]);

/// Keys that only do something together with another one: Shift, Ctrl, Caps Lock, Alt, Super, AltGr and so on.
const isModifier = k => (k >= 0xffe1 && k <= 0xffee) || (k >= 0xfe01 && k <= 0xfe13) || k === 0xff7e || k === 0xff7f;

/// The character of a key symbol, or ''.
function character(k) {
    const code = k >= 0x01000100 ? k - 0x01000000 : k;
    const isPrintable = (code >= 0x20 && code <= 0x7e) || (code >= 0xa0 && (k < 0x100 || k >= 0x01000100));
    return isPrintable ? String.fromCodePoint(code) : '';
}

/// Whether this is a shortcut and not typing. Return, Tab, Backspace and the arrows by themselves are part of typing; Esc and the
/// function keys are not.
export function isShortcut(state, k) {
    if (isModifier(k))
        return false;
    if (state & (CONTROL | ALT | SUPER))
        return NAMES.has(k) || character(k) !== '';
    return k === 0xff1b || (k >= 0xffbe && k <= 0xffc9);
}

/// ["Ctrl", "Shift", "P"].
export function keyCaps(state, k) {
    const key = k === 0x20 ? 'Space' : NAMES.get(k) ?? character(k).toUpperCase();
    return [state & CONTROL && 'Ctrl', state & ALT && 'Alt', state & SUPER && 'Super', state & SHIFT && 'Shift', key].filter(Boolean);
}

const MOST = 4;

/// How large the pill is in an area of this size, in points: readable in a video of a whole screen, not in the way in a small one.
export const pillScale = (width, height) => Math.min(Math.max(Math.min(width / 900, height / 560), 0.5), 1.5);

/// What the pill shows after one more shortcut: the same one again counts up, and only the last few stay.
export function joinCaps(shown, caps) {
    const last = shown.at(-1);
    if (last && last.caps.join(' ') === caps.join(' '))
        return [...shown.slice(0, -1), {caps, times: last.times + 1}];
    return [...shown, {caps, times: 1}].slice(-MOST);
}
