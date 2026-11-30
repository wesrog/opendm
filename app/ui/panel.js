const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const list = $("monitors");
const errorBox = $("error");

const DELL_USB_SWITCH = 0xe7;
const isMac = navigator.platform.startsWith("Mac");

let monitors = [];
let writesInFlight = 0;
let refreshing = false;
/** Cancels the shortcut capture in progress, if any. */
let stopRecording = null;

function el(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

// ------------------------------------------------------------------- icons

const SVG = "http://www.w3.org/2000/svg";
/** 16×16 line icons: each entry is a list of [tag, attributes]. */
const ICONS = {
  display: [["rect", { x: 1.5, y: 2.5, width: 13, height: 8.5, rx: 1.5 }], ["path", { d: "M8 11v2.5M5.5 13.5h5" }]],
  sun: [
    ["circle", { cx: 8, cy: 8, r: 2.6 }],
    ["path", { d: "M8 1.5v1.6M8 12.9v1.6M1.5 8h1.6M12.9 8h1.6M3.4 3.4l1.1 1.1M11.5 11.5l1.1 1.1M3.4 12.6l1.1-1.1M11.5 4.5l1.1-1.1" }],
  ],
  contrast: [["circle", { cx: 8, cy: 8, r: 5.8 }], ["path", { d: "M8 2.2a5.8 5.8 0 0 1 0 11.6z", class: "solid" }]],
  volume: [
    ["path", { d: "M2 6.2h2.4L7.8 3.4v9.2L4.4 9.8H2z" }],
    ["path", { d: "M10.4 5.8a3.2 3.2 0 0 1 0 4.4M12.3 3.9a5.9 5.9 0 0 1 0 8.2" }],
  ],
  input: [
    ["path", { d: "M9.5 2.5h3A1.5 1.5 0 0 1 14 4v8a1.5 1.5 0 0 1-1.5 1.5h-3" }],
    ["path", { d: "M2 8h8M7.2 5.2L10 8l-2.8 2.8" }],
  ],
  color: [["path", { d: "M8 1.8c2.6 3 4.2 5.2 4.2 7.4a4.2 4.2 0 0 1-8.4 0c0-2.2 1.6-4.4 4.2-7.4z" }]],
  power: [["path", { d: "M8 1.8v5.6M4.6 4.2a5.2 5.2 0 1 0 6.8 0" }]],
  pip: [
    ["rect", { x: 1.5, y: 2.5, width: 13, height: 11, rx: 1.5 }],
    ["rect", { x: 8.2, y: 7.8, width: 4.6, height: 3.8, rx: 0.6, class: "solid" }],
  ],
  "pip-input": [
    ["rect", { x: 1.5, y: 2.5, width: 13, height: 11, rx: 1.5 }],
    ["rect", { x: 8.2, y: 7.8, width: 4.6, height: 3.8, rx: 0.6 }],
    ["path", { d: "M3.6 5h3.2M5.4 3.6L6.8 5 5.4 6.4" }],
  ],
  swap: [["path", { d: "M2.5 5.2h10.5M10.6 2.8L13 5.2l-2.4 2.4M13.5 10.8H3M5.4 8.4L3 10.8l2.4 2.4" }]],
  corner: [
    ["rect", { x: 1.5, y: 2.5, width: 13, height: 11, rx: 1.5 }],
    ["rect", { x: 8.6, y: 4.4, width: 4, height: 3, rx: 0.5, class: "solid" }],
    ["path", { d: "M6.6 5.9H4v5.2h6.6V9.6M9.2 8.6l1.4-1.2" }],
  ],
  keyboard: [
    ["rect", { x: 1.5, y: 4, width: 13, height: 8, rx: 1.5 }],
    ["path", { d: "M4.2 6.8h.01M6.7 6.8h.01M9.3 6.8h.01M11.8 6.8h.01M5 9.4h6" }],
  ],
  sliders: [
    ["path", { d: "M2 4.5h6.6M12.4 4.5H14M2 11.5h1.6M7.4 11.5H14" }],
    ["circle", { cx: 10.5, cy: 4.5, r: 1.9 }],
    ["circle", { cx: 5.5, cy: 11.5, r: 1.9 }],
  ],
  check: [["path", { d: "M3 8.4l3.2 3.2L13 4.6" }]],
};

/** PiP corners in the order the display steps through them, with where to draw each. */
const CORNERS = [
  { name: "Top right", x: 8.4, y: 4.4 },
  { name: "Top left", x: 3.4, y: 4.4 },
  { name: "Bottom right", x: 8.4, y: 8.4 },
  { name: "Bottom left", x: 3.4, y: 8.4 },
];
CORNERS.forEach((c, i) => {
  ICONS[`corner-${i}`] = [
    ["rect", { x: 1.5, y: 2.5, width: 13, height: 11, rx: 1.5 }],
    ["rect", { x: c.x, y: c.y, width: 4.2, height: 3.2, rx: 0.5, class: "solid" }],
  ];
});
/** Index into CORNERS for each button, laid out the way the screen is. */
const CORNER_GRID = [1, 0, 3, 2];

/** Icon for a VCP code, or for one value written to it (`code:value`). */
const FEATURE_ICONS = {
  0x10: "sun", 0x12: "contrast", 0x62: "volume", 0x60: "input", 0x14: "color", 0xd6: "power",
  0xe9: "pip", 0xe8: "pip-input", 0xe7: "keyboard", 0xe5: "swap", "233:2": "corner",
};
const CATEGORY_ICONS = {
  "Inputs & KVM": "input", "Brightness & sound": "sun", Color: "color", "PiP / PbP": "pip",
};

/** A decorative icon; the text beside it carries the meaning. */
function icon(name) {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("class", "icon");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("aria-hidden", "true");
  for (const [tag, attrs] of ICONS[name] ?? []) {
    const shape = document.createElementNS(SVG, tag);
    for (const [key, value] of Object.entries(attrs)) shape.setAttribute(key, value);
    svg.append(shape);
  }
  return svg;
}

const featureIcon = (code, value) => icon(FEATURE_ICONS[`${code}:${value}`] ?? FEATURE_ICONS[code]);

for (const node of document.querySelectorAll("[data-icon]")) node.prepend(icon(node.dataset.icon));

function fit() {
  // scrollHeight, not the rendered height: the panel is capped at the
  // window's height, so its rendered height can never ask for more room.
  const panel = $("panel");
  invoke("resize", { height: panel.scrollHeight + (panel.offsetHeight - panel.clientHeight) });
}

function showError(message) {
  errorBox.textContent = message ? String(message) : "";
  fit();
}

// ---------------------------------------------------------------- controls

/**
 * DDC/CI handles roughly ten commands a second, far fewer than a dragged
 * slider produces. Send one at a time and, while one is in flight, keep only
 * the newest value so the display always ends where the slider does.
 */
function writer(id, code) {
  let pending = null;
  let busy = false;
  return async (value) => {
    pending = value;
    if (busy) return;
    busy = true;
    writesInFlight++;
    while (pending !== null) {
      const next = pending;
      pending = null;
      try {
        await invoke("set_feature", { id, code, value: next });
        showError("");
      } catch (e) {
        showError(e);
      }
    }
    busy = false;
    writesInFlight--;
  };
}

function slider(monitor, s) {
  const write = writer(monitor.id, s.code);
  const input = el("input", { type: "range", min: 0, max: s.max, value: s.current, id: `${monitor.id}-${s.code}` });
  const output = el("output", { htmlFor: input.id });
  const paint = () => {
    output.textContent = input.value;
    input.style.setProperty("--fill", `${(input.value / s.max) * 100}%`);
  };
  input.addEventListener("input", () => {
    paint();
    write(Number(input.value));
  });
  paint();
  return el(
    "div",
    { className: "row" },
    featureIcon(s.code),
    el("label", { htmlFor: input.id, textContent: s.label }),
    input,
    output,
  );
}

function selector(monitor, s, onChange) {
  const write = writer(monitor.id, s.code);
  const group = el("div", { className: "options", role: "group" });
  group.setAttribute("aria-label", s.label);
  for (const option of s.options) {
    const button = el("button", { type: "button", textContent: option.label });
    button.setAttribute("aria-pressed", String(option.value === s.current));
    button.addEventListener("click", () => {
      for (const b of group.children) b.setAttribute("aria-pressed", String(b === button));
      write(option.value);
      onChange?.(option.value);
    });
    group.append(button);
  }
  return el("div", { className: "field" }, el("span", { className: "name" }, featureIcon(s.code), s.label), group);
}

/** Which selector a command's button sits under (the last one present). */
const COMMAND_HOME = { 0xe7: [0x60], 0xe5: [0xe9, 0xe8], 0xe9: [0xe9, 0xe8] };

function commandRow(monitor, list) {
  const box = el("div", { className: "commands" });
  for (const c of list) {
    const write = writer(monitor.id, c.code);
    const button = el("button", { type: "button", className: "plain" }, featureIcon(c.code, c.value), c.label);
    button.addEventListener("click", () => write(c.value));
    box.append(button);
  }
  return box;
}

const DELL_PXP_MODE = 0xe9;
const DELL_PXP_SUB_INPUT = 0xe8;
const DELL_PXP_SWAP = 0xe5;
const PIP_WINDOW_MODES = [0x21, 0x22];

/** Four buttons, one per corner, showing where the PiP window is. */
function cornerPicker(monitor) {
  let calibrating = false;
  const grid = el("div", { className: "corners", role: "group" });
  grid.setAttribute("aria-label", "PiP position");
  const hint = el("button", { type: "button", className: "link small", textContent: "Wrong corner?" });
  const mark = (corner) => {
    for (const b of grid.children) b.setAttribute("aria-pressed", String(Number(b.dataset.corner) === corner));
  };
  const setCalibrating = (on) => {
    calibrating = on;
    hint.textContent = on ? "Click the corner the PiP is in now" : "Wrong corner?";
    grid.classList.toggle("calibrating", on);
  };
  for (const corner of CORNER_GRID) {
    const button = el("button", { type: "button", title: CORNERS[corner].name }, icon(`corner-${corner}`));
    button.dataset.corner = corner;
    button.setAttribute("aria-label", CORNERS[corner].name);
    button.addEventListener("click", async () => {
      const before = monitor.pip_corner;
      const moved = !calibrating;
      setCalibrating(false);
      mark(corner);
      monitor.pip_corner = corner;
      writesInFlight++;
      try {
        await invoke("set_pip_corner", { id: monitor.id, corner, moved });
        showError("");
      } catch (e) {
        monitor.pip_corner = before;
        mark(before);
        showError(e);
      } finally {
        writesInFlight--;
      }
    });
    grid.append(button);
  }
  mark(monitor.pip_corner);
  hint.addEventListener("click", () => setCalibrating(!calibrating));
  return { grid, hint };
}

/** Everything about PiP/PbP in one box: mode, sub-picture input, position, swap. */
function pipGroup(monitor) {
  const mode = monitor.selectors.find((s) => s.code === DELL_PXP_MODE);
  const input = monitor.selectors.find((s) => s.code === DELL_PXP_SUB_INPUT);
  const swap = monitor.commands.find((c) => c.code === DELL_PXP_SWAP);
  const box = el("div", { className: "group" });
  const line = (name, ...content) => {
    const row = el("div", { className: "line" }, el("span", { className: "name", textContent: name }), ...content);
    box.append(row);
    return row;
  };

  // Rows that only make sense in some modes, each with the test for when.
  const dependent = [];
  const update = (value) => {
    for (const [row, applies] of dependent) {
      const on = applies(value);
      row.classList.toggle("off", !on);
      for (const b of row.querySelectorAll("button")) b.disabled = !on;
    }
  };

  const modeField = selector(monitor, mode, update);
  box.append(modeField.querySelector(".options"));
  if (input) {
    const row = line("Input", selector(monitor, input).querySelector(".options"));
    dependent.push([row, (value) => value !== 0]);
  }
  if (monitor.pip_corner !== null && monitor.pip_corner !== undefined) {
    const { grid, hint } = cornerPicker(monitor);
    dependent.push([line("Position", grid, hint), (value) => PIP_WINDOW_MODES.includes(value)]);
  }
  if (swap) {
    const row = el("div", { className: "commands" });
    row.append(...commandRow(monitor, [swap]).children);
    box.append(row);
    dependent.push([row, (value) => value !== 0]);
  }
  update(mode.current);
  return el("div", { className: "field" }, el("span", { className: "name" }, featureIcon(mode.code), mode.label), box);
}

/** Selectors, each followed by the commands that belong with it. */
function selectorsAndCommands(monitor) {
  if (monitor.selectors.some((s) => s.code === DELL_PXP_MODE)) {
    // PiP gets its own box; lay out everything else, then slot the box in
    // where the PiP mode selector would have been.
    const isPip = (code) => [DELL_PXP_MODE, DELL_PXP_SUB_INPUT, DELL_PXP_SWAP].includes(code);
    const rest = {
      ...monitor,
      selectors: monitor.selectors.filter((s) => !isPip(s.code)),
      commands: monitor.commands.filter((c) => !isPip(c.code)),
    };
    return [...selectorsAndCommands(rest), pipGroup(monitor)];
  }
  const shown = monitor.selectors.map((s) => s.code);
  const homeOf = (c) => (COMMAND_HOME[c.code] ?? []).filter((code) => shown.includes(code)).pop();
  const nodes = [];
  for (const s of monitor.selectors) {
    nodes.push(selector(monitor, s));
    const here = monitor.commands.filter((c) => homeOf(c) === s.code);
    if (here.length) nodes.push(commandRow(monitor, here));
  }
  const rest = monitor.commands.filter((c) => homeOf(c) === undefined);
  if (rest.length) nodes.push(commandRow(monitor, rest));
  return nodes;
}

function renderMonitors() {
  if (monitors.length === 0) {
    list.replaceChildren(el("p", { className: "note", textContent: "No external displays found." }));
    return;
  }
  list.replaceChildren(
    ...monitors.map((m) => {
      const section = el("section", { className: "monitor" }, el("h2", {}, icon("display"), m.name));
      if (m.error) section.append(el("p", { className: "note", textContent: m.error }));
      section.append(...m.sliders.map((s) => slider(m, s)), ...selectorsAndCommands(m));
      return section;
    }),
  );
}

async function refresh() {
  // Re-rendering mid-drag would yank the slider out from under the pointer.
  if (refreshing || writesInFlight > 0) return;
  refreshing = true;
  try {
    const result = await invoke("monitors");
    if (writesInFlight === 0) {
      monitors = result;
      renderMonitors();
      if (!$("settings").hidden) renderSettings(await invoke("settings"));
    }
    showError("");
  } catch (e) {
    showError(e);
  } finally {
    refreshing = false;
    fit();
  }
}

// --------------------------------------------------------------- shortcuts

const MODIFIER_CODES = /^(Control|Alt|Shift|Meta|OS)(Left|Right)$/;
const SYMBOLS = isMac ? { Ctrl: "⌃", Alt: "⌥", Shift: "⇧", Super: "⌘" } : { Super: "Win" };
const KEY_NAMES = {
  ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→",
  Backquote: "`", Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]",
  Backslash: "\\", Semicolon: ";", Quote: "'", Comma: ",", Period: ".", Slash: "/",
  Space: "Space", Enter: "↩", Tab: "⇥", Backspace: "⌫", Delete: "⌦",
};

function heldModifiers(event) {
  const parts = [];
  if (event.ctrlKey) parts.push("Ctrl");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  if (event.metaKey) parts.push("Super");
  return parts;
}

/** Accelerator string the backend understands, or null if not bindable. */
function accelerator(event) {
  if (MODIFIER_CODES.test(event.code) || !event.code) return null;
  const parts = heldModifiers(event);
  // A bare letter as a global shortcut would make that key unusable.
  const functionKey = /^F\d+$/.test(event.code);
  const strong = event.ctrlKey || event.altKey || event.metaKey;
  if (!strong && !functionKey) return null;
  return [...parts, event.code].join("+");
}

function pretty(keys) {
  const parts = keys.split("+");
  const code = parts.pop();
  const key = KEY_NAMES[code] ?? code.replace(/^(Key|Digit)/, "").replace(/^Numpad/, "Num ");
  const mods = parts.map((m) => SYMBOLS[m] ?? m);
  return isMac ? mods.join("") + key : [...mods, key].join("+");
}

const sameAction = (a, b) =>
  ["type", "display", "code", "value", "delta", "a", "b"].every((key) => a[key] === b[key]);

function bindingRow(bindable, config) {
  const bound = config.shortcuts.find((b) => sameAction(b.action, bindable.action));
  const keys = el("button", {
    type: "button",
    className: bound ? "keys set" : "keys",
    textContent: bound ? pretty(bound.keys) : "Add",
  });
  keys.setAttribute("aria-label", `Shortcut for ${bindable.label}: ${bound ? pretty(bound.keys) : "none"}`);

  const save = async (value) => {
    try {
      renderSettings(await invoke("bind", { action: bindable.action, keys: value }));
      showError("");
    } catch (e) {
      showError(e);
    }
  };

  keys.addEventListener("click", () => {
    stopRecording?.();
    const before = keys.textContent;
    keys.textContent = "Type keys…";
    keys.classList.add("recording");
    invoke("set_recording", { on: true });

    // Echo the modifiers as they go down, so it's visible that key presses
    // are arriving. If they show but the final key never lands, another
    // app has claimed that combination system-wide.
    const echo = (event) => {
      const held = heldModifiers(event);
      keys.textContent = held.length ? pretty([...held, ""].join("+")) + "…" : "Type keys…";
    };
    const onKey = (event) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.code === "Escape") return stopRecording();
      const combo = accelerator(event);
      if (!combo) {
        echo(event);
        if (!MODIFIER_CODES.test(event.code)) showError(`Add ${isMac ? "⌃, ⌥ or ⌘" : "Ctrl, Alt or Win"} to the shortcut.`);
        return;
      }
      stopRecording();
      save(combo);
    };
    stopRecording = () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("keyup", echo, true);
      keys.textContent = before;
      keys.classList.remove("recording");
      invoke("set_recording", { on: false });
      stopRecording = null;
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("keyup", echo, true);
  });

  const clear = el("button", { type: "button", className: "clear", textContent: "×", hidden: !bound });
  clear.setAttribute("aria-label", `Remove shortcut for ${bindable.label}`);
  clear.addEventListener("click", () => save(null));

  return el("div", { className: "binding" }, el("span", { textContent: bindable.label }), keys, clear);
}

/** Which categories the user has opened or closed, by `display:category`. */
const openState = new Map();

/** One collapsible group of shortcuts per category, in first-seen order. */
function categories(monitor, config) {
  const groups = new Map();
  for (const b of monitor.bindable) {
    if (!groups.has(b.category)) groups.set(b.category, []);
    groups.get(b.category).push(b);
  }
  const isBound = (b) => config.shortcuts.some((s) => sameAction(s.action, b.action));
  const anyBound = monitor.bindable.some(isBound);

  return [...groups].map(([name, items], index) => {
    const key = `${monitor.id}:${name}`;
    const count = items.filter(isBound).length;
    // Until the user says otherwise: show the groups that have shortcuts,
    // or just the first group when nothing is set up yet.
    const open = openState.get(key) ?? (anyBound ? count > 0 : index === 0);
    const summary = el(
      "summary",
      {},
      icon(CATEGORY_ICONS[name] ?? "sliders"),
      el("span", { textContent: name }),
      el("span", { className: "count", textContent: count ? `${count} set` : "" }),
    );
    const details = el("details", { open }, summary, ...items.map((b) => bindingRow(b, config)));
    details.addEventListener("toggle", () => {
      openState.set(key, details.open);
      if (!details.open) stopRecording?.();
      fit();
    });
    return details;
  });
}

function toggle(title, hint, checked, onChange) {
  const input = el("input", { type: "checkbox", checked });
  input.addEventListener("change", async () => {
    try {
      await onChange(input.checked);
      showError("");
    } catch (e) {
      input.checked = !input.checked;
      showError(e);
    }
  });
  return el("label", { className: "toggle" }, input, el("span", {}, title, el("small", { textContent: hint })));
}

/** "Follow the built-in display" switch, with its offset slider when on. */
function brightnessSync(config) {
  const box = el("div", {});
  const save = (on, offset) => invoke("set_brightness_sync", { on, offset });
  const input = el("input", { type: "range", min: -50, max: 50, step: 5, value: config.brightness_offset, id: "sync-offset" });
  const output = el("output", { htmlFor: input.id });
  const paint = () => {
    const value = Number(input.value);
    output.textContent = value > 0 ? `+${value}` : String(value);
    input.style.setProperty("--fill", `${value + 50}%`);
  };
  const row = el(
    "div",
    { className: "row indent", hidden: !config.brightness_sync },
    icon("sun"),
    el("label", { htmlFor: input.id, textContent: "Offset" }),
    input,
    output,
  );
  const check = toggle(
    "Follow the built-in display's brightness",
    "Monitors get brighter and dimmer with this computer's own screen.",
    config.brightness_sync,
    async (on) => {
      await save(on, Number(input.value));
      row.hidden = !on;
      fit();
    },
  );
  input.addEventListener("input", paint);
  input.addEventListener("change", () => save(true, Number(input.value)).catch(showError));
  paint();
  box.append(check, row);
  return box;
}

function renderSettings({ config, launch_at_login, has_builtin_display }) {
  stopRecording?.();
  const withBindings = monitors.filter((m) => m.bindable.length > 0);
  $("bindings").replaceChildren(
    ...(withBindings.length === 0
      ? [el("p", { className: "note", textContent: "Connect a display to set up shortcuts for it." })]
      : withBindings.map((m) =>
          el("section", { className: "monitor" }, el("h2", {}, icon("display"), m.name), ...categories(m, config)),
        )),
  );

  const toggles = [];
  if (monitors.some((m) => m.commands.some((c) => c.code === DELL_USB_SWITCH))) {
    toggles.push(
      toggle(
        "Move USB with the input (KVM)",
        "Turn on only if your keyboard and mouse stay behind when you switch input.",
        config.usb_follows_input,
        (on) => invoke("set_usb_follows_input", { on }),
      ),
    );
  }
  const canSync = monitors.some((m) => m.sliders.some((s) => s.code === 0x10));
  if ((has_builtin_display && canSync) || config.brightness_sync) toggles.push(brightnessSync(config));
  toggles.push(
    toggle("Open at login", "Start OpenDM in the menu bar when you log in.", launch_at_login, (on) =>
      invoke("set_launch_at_login", { on }),
    ),
  );
  $("toggles").replaceChildren(...toggles);
  fit();
}

async function showSettings(open) {
  stopRecording?.();
  if (open) {
    try {
      renderSettings(await invoke("settings"));
    } catch (e) {
      return showError(e);
    }
  }
  $("settings").hidden = !open;
  $("main").hidden = open;
  showError("");
}

// ------------------------------------------------------------------ wiring

const report = (message) => invoke("report_error", { message: String(message) });
window.addEventListener("error", (e) => report(`${e.message} (${e.filename}:${e.lineno})`));
window.addEventListener("unhandledrejection", (e) => report(e.reason));

$("open-settings").addEventListener("click", () => showSettings(true));
$("close-settings").addEventListener("click", () => showSettings(false));
$("quit").addEventListener("click", () => invoke("quit"));

window.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  if (!$("settings").hidden) showSettings(false);
  else invoke("hide_panel");
});
window.addEventListener("contextmenu", (e) => e.preventDefault());
// The panel hides when it loses focus. Go back to the controls then, so it
// never reopens on the settings screen (and never flashes it on the way in).
window.addEventListener("blur", () => showSettings(false));

listen("panel-shown", () => {
  showSettings(false);
  refresh();
});
refresh();
