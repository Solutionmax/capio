// Checks of keys.js: `gjs -m helper/keys-check.js` or `node --experimental-default-type=module helper/keys-check.js`.
import {isShortcut, keyCaps, joinCaps, pillScale} from './capio@solutionmax.net/keys.js';

const same = (a, b, what) => {
    if (JSON.stringify(a) !== JSON.stringify(b))
        throw new Error(`${what}: ${JSON.stringify(a)} is not ${JSON.stringify(b)}`);
};
const key = c => c.codePointAt(0);
for (const c of 'aZ1!é ')
    same(isShortcut(c === 'Z' ? 1 : 0, key(c)), false, `typing ${c}`);
for (const [k, what] of [[0xff08, 'Backspace'], [0xffff, 'Delete'], [0xff0d, 'Return'], [0xff09, 'Tab'], [0xff51, 'Left'], [0xffe1, 'Shift'], [0xffe3, 'Ctrl'], [0xffe9, 'Alt'], [0xffeb, 'Super'], [0xffe5, 'Caps Lock'], [0xfe03, 'AltGr']])
    same(isShortcut(0, k), false, what);
same(isShortcut(4, 0xffe1), false, 'Ctrl and Shift, nothing else yet');
for (const [state, k, caps] of [
    [4, key('s'), ['Ctrl', 'S']], [5, key('P'), ['Ctrl', 'Shift', 'P']], [8, 0xffc1, ['Alt', 'F4']], [64, key('e'), ['Super', 'E']],
    [8, 0xff51, ['Alt', '←']], [4, 0xff0d, ['Ctrl', '↵']], [0, 0xff1b, ['Esc']], [0, 0xffc2, ['F5']], [4, 0x20, ['Ctrl', 'Space']], [4, 0x010020ac, ['Ctrl', '€']],
    [4 | 16, key('c'), ['Ctrl', 'C']], [12, 0xff54, ['Ctrl', 'Alt', '↓']],
]) {
    same(isShortcut(state, k), true, caps.join(' '));
    same(keyCaps(state, k), caps, 'caps');
}
const save = ['Ctrl', 'S'], copy = ['Ctrl', 'C'];
let shown = joinCaps([], save);
shown = joinCaps(shown, save);
same(shown, [{caps: save, times: 2}], 'again');
shown = [copy, ['Esc'], ['F5'], ['F6']].reduce(joinCaps, shown);
same(shown.map(s => s.caps.join(' ')), ['Ctrl C', 'Esc', 'F5', 'F6'], 'only the last four');
same([pillScale(900, 700), pillScale(200, 100), pillScale(5000, 3000)], [1, 0.5, 1.5], 'size');
console.log('keys: all checks passed');
