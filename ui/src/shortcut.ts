// 快捷键：kVK 键码表 + 修饰位图 + 录制与展示。
//
// 位图与后端 `remote::inject::mods` 同源（ctrl 1 / shift 2 / alt 4 / cmd 8）。
// kVK 是 Carbon 的虚拟键码，US 布局固定值；录制走 `event.code`（与布局无关的键位码），
// 表里没有的键（如某些欧洲布局专用键）如实报「未知键」而不是猜一个码。

/** 修饰位图（顺序即展示序：⌃⌥⇧⌘）。 */
export const MODS: { bit: number; sym: string; label: string }[] = [
  { bit: 1, sym: "⌃", label: "Control" },
  { bit: 4, sym: "⌥", label: "Option" },
  { bit: 2, sym: "⇧", label: "Shift" },
  { bit: 8, sym: "⌘", label: "Command" },
];

// [KeyboardEvent.code, kVK, 展示名]
const TABLE: [string, number, string][] = [
  ["KeyA", 0, "A"], ["KeyS", 1, "S"], ["KeyD", 2, "D"], ["KeyF", 3, "F"],
  ["KeyH", 4, "H"], ["KeyG", 5, "G"], ["KeyZ", 6, "Z"], ["KeyX", 7, "X"],
  ["KeyC", 8, "C"], ["KeyV", 9, "V"], ["KeyB", 11, "B"], ["KeyQ", 12, "Q"],
  ["KeyW", 13, "W"], ["KeyE", 14, "E"], ["KeyR", 15, "R"], ["KeyY", 16, "Y"],
  ["KeyT", 17, "T"], ["Key1", 18, "1"], ["Key2", 19, "2"], ["Key3", 20, "3"],
  ["Key4", 21, "4"], ["Key6", 22, "6"], ["Key5", 23, "5"], ["Equal", 24, "="],
  ["Key9", 25, "9"], ["Key7", 26, "7"], ["Minus", 27, "-"], ["Key8", 28, "8"],
  ["Key0", 29, "0"], ["BracketRight", 30, "]"], ["KeyO", 31, "O"], ["KeyU", 32, "U"],
  ["BracketLeft", 33, "["], ["KeyI", 34, "I"], ["KeyP", 35, "P"], ["KeyL", 36, "L"],
  ["Enter", 36, "Return"], ["KeyJ", 38, "J"], ["Quote", 39, "'"], ["KeyK", 40, "K"],
  ["Semicolon", 41, ";"], ["Backslash", 42, "\\"], ["Comma", 43, ","], ["Slash", 44, "/"],
  ["KeyN", 45, "N"], ["KeyM", 46, "M"], ["Period", 47, "."], ["Tab", 48, "Tab"],
  ["Space", 49, "Space"], ["Backquote", 50, "`"], ["Backspace", 51, "Delete"],
  ["Escape", 53, "Esc"], ["CapsLock", 57, "Caps"], ["F10", 109, "F10"],
  ["F11", 103, "F11"], ["F12", 111, "F12"], ["F13", 105, "F13"], ["F14", 107, "F14"],
  ["F15", 113, "F15"], ["F5", 96, "F5"], ["F6", 97, "F6"], ["F7", 98, "F7"],
  ["F8", 100, "F8"], ["F4", 118, "F4"], ["F2", 120, "F2"], ["F3", 99, "F3"],
  ["F1", 122, "F1"], ["F16", 106, "F16"], ["F17", 64, "F17"], ["F18", 79, "F18"],
  ["F19", 80, "F19"], ["F20", 90, "F20"], ["ArrowLeft", 123, "←"],
  ["ArrowRight", 124, "→"], ["ArrowDown", 125, "↓"], ["ArrowUp", 126, "↑"],
  ["Delete", 117, "Fn⌦"], ["Home", 115, "Home"], ["PageUp", 116, "PageUp"],
  ["End", 119, "End"], ["PageDown", 121, "PageDown"], ["Numpad0", 82, "0⌦"],
  ["Numpad1", 83, "1⌦"], ["Numpad2", 84, "2⌦"], ["Numpad3", 85, "3⌦"],
  ["NumpadEnter", 76, "⌤"],
  // 媒体键（Fn 预设的音量±/静音芯片）：物理键盘的同名 code 也能录到。
  ["VolumeUp", 72, "音量加"], ["VolumeDown", 73, "音量减"], ["Mute", 74, "静音"],
];

const BY_CODE = new Map(TABLE.map(([code, kvk, name]) => [code, { kvk, name }]));
const BY_KVK = new Map(TABLE.map(([code, kvk, name]) => [kvk, { code, name }]));

/** 从键盘事件取出 (kVK, 名字)；表里没有回 null。 */
export function capture(e: KeyboardEvent): { key: number; name: string } | null {
  const hit = BY_CODE.get(e.code);
  return hit ? { key: hit.kvk, name: hit.name } : null;
}

export function keyName(key: number): string {
  return BY_KVK.get(key)?.name ?? `kVK ${key}`;
}

/** 展示：⌃⌥⇧⌘ + 键名（顺序固定，可扫读）。 */
export function fmtShortcut(key: number, mods: number): string {
  const syms = MODS.filter((m) => mods & m.bit).map((m) => m.sym).join("");
  return `${syms}${keyName(key)}`;
}
