// Runs in every page of the browser panel before the page's own scripts, so agents can read and
// use it: what the page logs (console errors and warnings, uncaught errors, failed requests), its
// text and controls, numbered (e1, e2…) for click and type_text. Rtveli calls these through
// `window.__rtveli`; the page itself never sees anything change.
(() => {
  if (window.__rtveli) return;
  const logs = [];
  const keep = (level, text) => {
    logs.push({ level, text: String(text).slice(0, 2000) });
    if (logs.length > 100) logs.shift();
  };
  const said = (args) => args.map((a) => {
    if (a instanceof Error) return a.stack || a.message;
    if (typeof a === "object") { try { return JSON.stringify(a); } catch (_) { return String(a); } }
    return String(a);
  }).join(" ");
  for (const level of ["error", "warn"]) {
    const original = console[level];
    console[level] = function (...args) { keep(level, said(args)); return original.apply(this, args); };
  }
  addEventListener("error", (e) => keep("error", e.error ? (e.error.stack || e.message) : `${e.message} (${e.filename}:${e.lineno})`));
  addEventListener("unhandledrejection", (e) => keep("error", `Unhandled rejection: ${said([e.reason])}`));
  const fetched = window.fetch;
  if (fetched) {
    window.fetch = function (input, init) {
      const url = typeof input === "string" ? input : (input && input.url) || "";
      return fetched.apply(this, arguments).then((r) => {
        if (!r.ok) keep("network", `${r.status} ${r.statusText} ${url}`);
        return r;
      }, (e) => { keep("network", `failed ${url}: ${e}`); throw e; });
    };
  }
  const opened = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (method, url) {
    this.addEventListener("loadend", () => {
      if (this.status === 0 || this.status >= 400) keep("network", `${this.status || "failed"} ${method} ${url}`);
    });
    return opened.apply(this, arguments);
  };

  const CONTROLS = "a[href], button, input, select, textarea, summary, [role=button], [role=link], [role=checkbox], [role=tab], [role=menuitem], [contenteditable=true], [onclick]";
  const shown = (el) => {
    const box = el.getBoundingClientRect();
    if (box.width === 0 && box.height === 0) return false;
    const style = getComputedStyle(el);
    return style.visibility !== "hidden" && style.display !== "none";
  };
  const name = (el) => {
    const labelled = el.getAttribute("aria-label") || el.getAttribute("title") || el.getAttribute("alt");
    if (labelled) return labelled;
    if (el.labels && el.labels.length) return el.labels[0].innerText;
    if (el.placeholder) return el.placeholder;
    return (el.innerText || el.value || "").trim();
  };
  const role = (el) => {
    const r = el.getAttribute("role");
    if (r) return r;
    const tag = el.tagName.toLowerCase();
    if (tag === "a") return "link";
    if (tag === "input") {
      const type = (el.type || "text").toLowerCase();
      return ["checkbox", "radio", "submit", "button", "range", "file"].includes(type) ? type : "textbox";
    }
    if (tag === "textarea") return "textbox";
    if (tag === "select") return "select";
    return tag === "summary" ? "button" : tag;
  };
  let next = 0;
  const snapshot = () => {
    const controls = [];
    for (const el of document.querySelectorAll(CONTROLS)) {
      if (!shown(el) || el.disabled) continue;
      let ref = el.getAttribute("data-rtveli-ref");
      if (!ref) { ref = `e${++next}`; el.setAttribute("data-rtveli-ref", ref); }
      const r = role(el);
      const control = { ref, role: r, name: name(el).replace(/\s+/g, " ").slice(0, 120) };
      if (r === "textbox" || r === "select") control.value = String(el.value || "").slice(0, 200);
      if (r === "checkbox" || r === "radio") control.checked = !!el.checked;
      if (r === "link" && el.getAttribute("href")) control.href = el.getAttribute("href");
      controls.push(control);
      if (controls.length >= 200) break;
    }
    const text = (document.body ? document.body.innerText : "").replace(/\n{3,}/g, "\n\n").trim();
    return { title: document.title, url: location.href, text: text.slice(0, 12000), cut: text.length > 12000, controls };
  };
  const find = (ref) => document.querySelector(`[data-rtveli-ref="${String(ref).replace(/"/g, "")}"]`);
  const click = (ref) => {
    const el = find(ref);
    if (!el) return { error: `There's no ${ref} on the page now. Read it again for the current numbers.` };
    el.scrollIntoView({ block: "center" });
    if (el.focus) el.focus();
    el.click();
    return { ok: true };
  };
  const type = (ref, text, submit) => {
    const el = find(ref);
    if (!el) return { error: `There's no ${ref} on the page now. Read it again for the current numbers.` };
    el.scrollIntoView({ block: "center" });
    el.focus();
    if (el.isContentEditable) {
      el.textContent = text;
    } else {
      // The native setter, so frameworks that watch the value (React) see the change.
      const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : el.tagName === "SELECT" ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
      const setter = Object.getOwnPropertyDescriptor(proto, "value");
      if (setter && setter.set) setter.set.call(el, text); else el.value = text;
    }
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
    if (submit) {
      const keys = { key: "Enter", code: "Enter", keyCode: 13, bubbles: true };
      el.dispatchEvent(new KeyboardEvent("keydown", keys));
      el.dispatchEvent(new KeyboardEvent("keyup", keys));
      if (el.form) { if (el.form.requestSubmit) el.form.requestSubmit(); else el.form.submit(); }
    }
    return { ok: true };
  };
  Object.defineProperty(window, "__rtveli", { value: { logs: () => logs.slice(), snapshot, click, type }, enumerable: false });
})();
