(function () {
  const { t } = window.PrimeI18n;
  const $ = (id) => document.getElementById(id);

  function create({ call, onAdd, log }) {
    const modal = $("browser-picker");
    const dialog = window.PrimeMotion.pickerDialog(modal);
    const list = $("browser-picker-list");
    const search = $("browser-picker-search");
    const add = $("browser-picker-add");
    let tabs = [];
    let selected = new Set();
    let expanded = new Set();

    function domainOf(tab) {
      return String(tab.domain || "").toLowerCase().replace(/^www\./, "");
    }
    function groups() {
      const query = search.value.trim().toLowerCase();
      const result = new Map();
      for (const tab of tabs) {
        const key = tab.browser_name || "Browser";
        if (query && ![key, tab.window_title, tab.domain, tab.url].some((x) => String(x || "").toLowerCase().includes(query))) continue;
        if (!domainOf(tab)) continue;
        if (!result.has(key)) result.set(key, []);
        result.get(key).push(tab);
      }
      return [...result.entries()];
    }
    function updateButton() {
      add.disabled = selected.size === 0;
      add.querySelector(".pv-btn-text").textContent = t("addSelected", { count: selected.size });
    }
    function favicon(domain) {
      const img = document.createElement("img");
      img.className = "pv-browser-favicon";
      img.alt = "";
      img.loading = "lazy";
      img.src = `https://www.google.com/s2/favicons?domain=${encodeURIComponent(domain)}&sz=32`;
      img.onerror = () => { img.remove(); };
      return img;
    }
    function render() {
      const grouped = groups();
      const updateRows = [];
      function syncSelection() {
        updateButton();
        updateRows.forEach((update) => update());
      }
      const visibleCount = grouped.reduce((sum, [, items]) => sum + items.length, 0);
      $("browser-picker-subtitle").textContent = t("browserTabsHint");
      list.replaceChildren();
      if (!visibleCount) {
        const empty = document.createElement("li");
        empty.className = "pv-empty";
        empty.textContent = t("noBrowserTabs");
        list.append(empty);
        return;
      }
      for (const [browser, items] of grouped) {
        const group = document.createElement("li");
        group.className = "pv-browser-group";
        const head = document.createElement("div");
        head.className = "pv-browser-group-head";
        const domains = [...new Set(items.map(domainOf))];
        const checkButton = document.createElement("button");
        checkButton.type = "button";
        checkButton.className = "pv-browser-check-button";
        checkButton.setAttribute("aria-label", browser);
        const check = document.createElement("i");
        check.className = "pv-check";
        const syncGroup = () => {
          const all = domains.every((domain) => selected.has(domain));
          check.classList.toggle("is-on", all);
          check.classList.toggle("is-partial", !all && domains.some((domain) => selected.has(domain)));
        };
        updateRows.push(syncGroup);
        syncGroup();
        checkButton.append(check);
        const browserIcon = document.createElement("span");
        browserIcon.className = "pv-browser-favicon pv-browser-brand";
        const iconUrl = items.find((tab) => tab.icon?.startsWith("data:image/"))?.icon;
        if (iconUrl) {
          const icon = document.createElement("img");
          icon.className = "pv-browser-favicon";
          icon.alt = "";
          icon.src = iconUrl;
          browserIcon.append(icon);
        } else {
          browserIcon.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4" ry="9"/><path d="M3 12h18"/></svg>';
        }
        const title = document.createElement("b");
        title.textContent = browser;
        const count = document.createElement("span");
        count.className = "pv-proc-count";
        count.textContent = String(items.length);
        const exp = document.createElement("button");
        exp.type = "button";
        exp.className = "pv-proc-expand";
        exp.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m7 10 5 5 5-5"/></svg>';
        exp.setAttribute("aria-expanded", String(expanded.has(browser)));
        exp.setAttribute("aria-label", browser);
        head.append(checkButton, browserIcon, title, count, exp);
        checkButton.addEventListener("click", () => {
          if (domains.every((domain) => selected.has(domain))) domains.forEach((domain) => selected.delete(domain));
          else domains.forEach((domain) => selected.add(domain));
          syncSelection();
        });
        exp.addEventListener("click", () => {
          const open = !expanded.has(browser);
          if (open) expanded.add(browser); else expanded.delete(browser);
          exp.setAttribute("aria-expanded", String(open));
          window.PrimeMotion.disclose(rows, open);
        });
        const rows = document.createElement("div");
        rows.className = "pv-browser-group-rows";
        if (!expanded.has(browser)) rows.hidden = true;
        for (const tab of items) {
          const domain = domainOf(tab);
          const row = document.createElement("button");
          row.type = "button";
          row.className = `pv-browser-tab${selected.has(domain) ? " is-checked" : ""}`;
          updateRows.push(() => row.classList.toggle("is-checked", selected.has(domain)));
          const box = document.createElement("i");
          box.className = "pv-check";
          const name = document.createElement("span");
          name.className = "pv-browser-tab-text";
          const label = document.createElement("b");
          label.textContent = tab.window_title || domain;
          const site = document.createElement("small");
          site.textContent = domain;
          name.append(label, site);
          row.append(box, favicon(domain), name);
          row.title = tab.url || domain;
          row.addEventListener("click", () => {
            if (selected.has(domain)) selected.delete(domain); else selected.add(domain);
            syncSelection();
          });
          rows.append(row);
        }
        group.append(head, rows);
        list.append(group);
      }
    }
    async function open() {
      dialog.open();
      search.value = "";
      tabs = [];
      selected = new Set();
      expanded = new Set();
      updateButton();
      list.innerHTML = `<li class="pv-empty"><span class="pv-dots"><i></i><i></i><i></i></span></li>`;
      $("browser-picker-subtitle").textContent = t("browserTabsHint");
      search.placeholder = t("browserSearch");
      log("browser picker opened");
      try {
        const result = await call("get_browser_tabs");
        tabs = Array.isArray(result) ? result : [];
        expanded = new Set(tabs.map((tab) => tab.browser_name || "Browser"));
      } catch (error) {
        log(`browser tabs failed: ${error}`);
        tabs = [];
      }
      render();
    }
    function close() { dialog.close(); }
    search.addEventListener("input", render);
    $("pick-browser-tabs").addEventListener("click", open);
    $("browser-picker-close").addEventListener("click", close);
    document.addEventListener("keydown", (event) => { if (event.key === "Escape") close(); });
    add.addEventListener("click", () => { onAdd([...selected]); close(); });
    return { open };
  }
  window.PrimeBrowserPicker = { create };
})();
