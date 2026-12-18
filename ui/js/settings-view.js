(function () {
  const { t } = window.PrimeI18n;
  const motion = window.PrimeMotion;
  const $ = (id) => document.getElementById(id);
  window.PrimeAppIcons = {};
  function readHierarchy(key) {
    try { return JSON.parse(localStorage.getItem(key) || "{}"); } catch { return {}; }
  }
  let appHierarchy = readHierarchy("prime_vpn_app_hierarchy_v1");
  const expandedApps = new Set();
  let siteHierarchy = readHierarchy("prime_vpn_site_hierarchy_v1");
  const expandedSites = new Set();
  let renderedSitesKey = "";
  let renderedAppsKey = "";

  function basename(target) {
    const parts = target.trim().split(/[\\/]/);
    return parts[parts.length - 1] || target.trim();
  }

  function create({ call, refresh, log }) {
    const splitCard = document.querySelector(".pv-split-card");
    const modeBox = $("split-mode");
    let settings = null;
    let pending = false;
    let hierarchyRestoreStarted = false;
    let savesInFlight = 0;
    let saveQueue = Promise.resolve();

    function clone(value) {
      return JSON.parse(JSON.stringify(value));
    }

    function save(next) {
      settings = next;
      pending = true;
      savesInFlight += 1;
      paint();
      const request = saveQueue.catch(() => {}).then(() => call("set_settings", next));
      saveQueue = request.catch(() => {});
      return request.catch((error) => {
        log(`settings save failed: ${error}`);
        refresh();
        return false;
      }).finally(() => {
        savesInFlight -= 1;
        if (savesInFlight === 0) {
          pending = false;
          refresh();
        }
      });
    }

    function update(mutator) {
      if (!settings) return;
      const next = clone(settings);
      mutator(next);
      return save(next);
    }

    document.querySelectorAll(".pv-switch").forEach((toggle) =>
      toggle.addEventListener("click", () => {
        update((next) => {
          if (toggle.dataset.setting === "split_enabled") next.split.enabled = !next.split.enabled;
          else next[toggle.dataset.setting] = !next[toggle.dataset.setting];
        });
      }),
    );

    modeBox.querySelectorAll("[data-mode]").forEach((button) =>
      button.addEventListener("click", () => update((next) => (next.split.mode = button.dataset.mode))),
    );

    function addItems(key, values) {
      return update((next) => {
        const existing = new Set(next.split[key].map((item) => item.toLowerCase()));
        for (const value of values) {
          const trimmed = value.trim();
          if (trimmed && !existing.has(trimmed.toLowerCase())) {
            next.split[key].push(trimmed);
            existing.add(trimmed.toLowerCase());
          }
        }
      });
    }

    async function restoreAppHierarchy() {
      if (hierarchyRestoreStarted || !settings) return;
      hierarchyRestoreStarted = true;
      const selectedApps = new Set(settings.split.apps.map((app) => app.toLowerCase()));
      const appGroups = { ...appHierarchy, ...settings.split.app_groups };
      const siteGroups = { ...siteHierarchy, ...settings.split.site_groups };
      if (selectedApps.size) {
        const processes = await call("list_processes") || [];
        for (const entry of processes) {
          const parent = String(entry.path || "");
          const parentKey = parent.toLowerCase();
          if (!selectedApps.has(parentKey)) continue;
          const children = (entry.children || []).map((child) => child.path).filter((path) => selectedApps.has(path.toLowerCase()));
          if (children.length) appGroups[parentKey] = [...new Set([...(appGroups[parentKey] || []), ...children])];
        }
      }
      if (JSON.stringify(appGroups) !== JSON.stringify(settings.split.app_groups) || JSON.stringify(siteGroups) !== JSON.stringify(settings.split.site_groups)) {
        const next = clone(settings);
        next.split.app_groups = appGroups;
        next.split.site_groups = siteGroups;
        await save(next);
      }
    }

    async function addSite(value) {
      await addItems("sites", [value]);
      const result = await call("resolve_site_domains", { domain: value });
      if (settings?.split.sites.includes(value) && result?.auxiliary_domains?.length) {
        await update((next) => {
          next.split.site_groups = { ...next.split.site_groups, [value]: result.auxiliary_domains };
          const existing = new Set(next.split.sites.map((site) => site.toLowerCase()));
          next.split.sites.push(...result.auxiliary_domains.filter((domain) => !existing.has(domain.toLowerCase())));
        });
      }
    }

    function bindForm(formId, inputId, key) {
      $(formId).addEventListener("submit", (event) => {
        event.preventDefault();
        const input = $(inputId);
        if (!input.value.trim()) {
          motion.replay(input, "is-invalid");
          return;
        }
        addItems(key, [input.value]);
        input.value = "";
      });
    }

    bindForm("app-form", "app-input", "apps");
    $("site-form").addEventListener("submit", (event) => {
      event.preventDefault();
      const input = $("site-input");
      if (!input.value.trim()) {
        motion.replay(input, "is-invalid");
        return;
      }
      addSite(input.value);
      input.value = "";
    });

    const picker = window.PrimeProcessPicker.create({ call, log, onAdd: (paths, groups) => {
      return update((next) => {
        next.split.app_groups = { ...next.split.app_groups };
        for (const group of groups || []) {
          if (!group.parent || !group.children?.length) continue;
          const key = group.parent.toLowerCase();
          next.split.app_groups[key] = [...new Set([...(next.split.app_groups[key] || []), ...group.children])];
        }
        const existing = new Set(next.split.apps.map((app) => app.toLowerCase()));
        next.split.apps.push(...paths.filter((path) => !existing.has(path.toLowerCase())));
      });
    } });
    $("pick-apps").addEventListener("click", () => picker.open());
    window.PrimeBrowserPicker.create({ call, log, onAdd: async (domains) => {
      for (const domain of domains) await addSite(domain);
    } });

    function renderChips(listId, items, emptyKey, key, label) {
      const list = $(listId);
      const count = $(`${key === "apps" ? "app" : "site"}-count`);
      if (count) count.textContent = String(items.length);
      if (key === "apps") {
        renderAppChips(list, items);
        return;
      }
      siteHierarchy = settings?.split.site_groups || {};
      const signature = JSON.stringify([items, siteHierarchy]);
      if (signature === renderedSitesKey && list.childElementCount) return;
      expandedSites.clear();
      renderedSitesKey = signature;
      list.replaceChildren();
      if (items.length === 0) {
        const empty = document.createElement("li");
        empty.className = "pv-empty";
        empty.textContent = t(emptyKey);
        list.append(empty);
        return;
      }
      for (const [parent, children] of Object.entries(siteHierarchy)) {
        if (!items.some((item) => item.toLowerCase() === parent.toLowerCase())) continue;
        const presentChildren = children.filter((child) => items.some((item) => item.toLowerCase() === child.toLowerCase()));
        if (presentChildren.length) siteHierarchy[parent] = presentChildren;
      }
      function siteRow(value, related = []) {
        const chip = document.createElement(related.length ? "div" : "li");
        chip.title = value;
        if (related.length) chip.className = "pv-app-group-head";
        {
          const icon = document.createElement("img");
          const domain = value.replace(/^[a-z][a-z0-9+.-]*:\/\//i, "").split(/[/?#]/, 1)[0].replace(/^\*\./, "");
          icon.src = `https://www.google.com/s2/favicons?domain=${encodeURIComponent(domain)}&sz=32`;
          icon.alt = "";
          icon.loading = "lazy";
          icon.className = "pv-site-icon";
          icon.onerror = () => icon.remove();
          chip.append(icon);
        }
        const text = document.createElement("span");
        text.className = "pv-rule-name";
        text.textContent = value;
        const remove = document.createElement("button");
        remove.type = "button";
        remove.textContent = "×";
        remove.addEventListener("click", () => {
          const removed = new Set([value, ...related]);
          update((next) => (next.split.sites = next.split.sites.filter((item) => !removed.has(item))));
        });
        chip.append(text, remove);
        return chip;
      }

      const present = new Set(items);
      const parents = new Set(items.filter((item) => siteHierarchy[item]?.some((domain) => domain !== item && present.has(domain))));
      const relatedByParent = new Map();
      const assigned = new Set();
      for (const parent of parents) {
        const domains = siteHierarchy[parent].filter((domain) => present.has(domain) && !parents.has(domain) && !assigned.has(domain));
        domains.forEach((domain) => assigned.add(domain));
        relatedByParent.set(parent, domains);
      }
      for (const value of items) {
        if (assigned.has(value)) continue;
        const related = relatedByParent.get(value) || [];
        if (!related.length) { list.append(siteRow(value)); continue; }
        const group = document.createElement("li");
        group.className = "pv-app-group";
        const header = siteRow(value, related);
        const children = document.createElement("ul");
        children.className = "pv-app-children";
        children.append(...related.map((domain) => siteRow(domain)));
        const toggle = document.createElement("button");
        toggle.type = "button";
        toggle.className = "pv-app-expand";
        toggle.textContent = String(related.length);
        toggle.insertAdjacentHTML("beforeend", '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4 6 4 4 4-4"/></svg>');
        const sync = () => {
          group.classList.toggle("is-expanded", expandedSites.has(value));
          toggle.setAttribute("aria-expanded", String(expandedSites.has(value)));
        };
        children.hidden = !expandedSites.has(value);
        toggle.addEventListener("click", () => {
          if (expandedSites.has(value)) expandedSites.delete(value); else expandedSites.add(value);
          sync();
          motion.disclose(children, expandedSites.has(value));
        });
        sync();
        header.insertBefore(toggle, header.lastElementChild);
        group.append(header, children);
        list.append(group);
      }
    }

    function renderAppChips(list, items) {
      appHierarchy = settings?.split.app_groups || {};
      const itemByKey = new Map(items.map((item) => [item.toLowerCase(), item]));
      const childToParent = new Map();
      for (const [parentKey, children] of Object.entries(appHierarchy)) {
        if (!itemByKey.has(parentKey)) continue;
        for (const child of children || []) {
          const childKey = String(child).toLowerCase();
          if (itemByKey.has(childKey)) childToParent.set(childKey, parentKey);
        }
      }
      const groups = [];
      const claimed = new Set();
      for (const item of items) {
        const key = item.toLowerCase();
        if (claimed.has(key) || (childToParent.has(key) && itemByKey.has(childToParent.get(key)))) continue;
        const children = (appHierarchy[key] || []).map((child) => itemByKey.get(String(child).toLowerCase())).filter(Boolean);
        groups.push({ parent: item, children });
        claimed.add(key);
        for (const child of children) claimed.add(child.toLowerCase());
      }
      appHierarchy = settings?.split.app_groups || {};
      appHierarchy = settings?.split.app_groups || {};
      const signature = JSON.stringify([items, appHierarchy]);
      if (signature === renderedAppsKey && list.childElementCount) return;
      expandedApps.clear();
      renderedAppsKey = signature;
      list.replaceChildren();
      if (!items.length) {
        const empty = document.createElement("li");
        empty.className = "pv-empty";
        empty.textContent = t("noApps");
        list.append(empty);
        return;
      }

      const windowsNames = {
        "explorer.exe": ["Проводник Windows", "Windows Explorer"],
        "svchost.exe": ["Хост-процесс служб Windows", "Service Host Process"],
        "dwm.exe": ["Диспетчер окон рабочего стола", "Desktop Window Manager"],
        "applicationframehost.exe": ["Хост рамок приложений", "Application Frame Host"],
        "runtimebroker.exe": ["Брокер системных событий", "Runtime Broker"],
        "searchhost.exe": ["Поиск Windows", "Windows Search"],
        "searchindexer.exe": ["Индексатор поиска Windows", "Windows Search Indexer"],
        "taskhostw.exe": ["Хост задач Windows", "Host Process for Windows Tasks"],
        "sihost.exe": ["Инфраструктура оболочки Shell", "Shell Infrastructure Host"],
        "conhost.exe": ["Хост окна консоли", "Console Window Host"],
        "dllhost.exe": ["Хост суррогата COM (dllhost)", "COM Surrogate Host"],
        "spoolsv.exe": ["Диспетчер очереди печати", "Print Spooler"],
        "taskmgr.exe": ["Диспетчер задач Windows", "Task Manager"],
        "regedit.exe": ["Редактор реестра Windows", "Registry Editor"],
        "cmd.exe": ["Командная строка Windows", "Command Prompt"],
        "powershell.exe": ["Windows PowerShell", "Windows PowerShell"],
        "msedge.exe": ["Microsoft Edge", "Microsoft Edge"],
      };
      const windowsApp = (value) => /\\windows\\/i.test(value) || Boolean(windowsNames[basename(value).toLowerCase()]);
      const makeIcon = (value, fallbackValue) => {
        const iconUrl = window.PrimeAppIcons[value] || (fallbackValue && window.PrimeAppIcons[fallbackValue]);
        if (iconUrl) {
          const image = document.createElement("img");
          image.className = "pv-app-icon";
          image.src = iconUrl;
          image.alt = "";
          image.onerror = () => { image.replaceWith(makeFallbackIcon(value)); };
          return image;
        }
        return makeFallbackIcon(value);
      };
      const makeFallbackIcon = (value) => {
        const icon = document.createElement("span");
        icon.className = `pv-app-icon ${windowsApp(value) ? "pv-system-fallback-icon" : "pv-app-fallback-icon"}`;
        icon.setAttribute("aria-hidden", "true");
        icon.innerHTML = windowsApp(value)
          ? '<svg viewBox="0 0 20 20"><rect x="1.5" y="1.5" width="8" height="8" rx="1.5"/><rect x="10.5" y="1.5" width="8" height="8" rx="1.5"/><rect x="1.5" y="10.5" width="8" height="8" rx="1.5"/><rect x="10.5" y="10.5" width="8" height="8" rx="1.5"/></svg>'
          : '<svg viewBox="0 0 24 24"><rect x="3.5" y="4.5" width="15" height="14" rx="2.5"/><path d="M8 21h8m-4-2v2"/><path d="M4 8h14"/></svg>';
        return icon;
      };
      const appendRule = (container, value, isChild) => {
        const row = document.createElement("li");
        row.dataset.value = value;
        row.className = isChild ? "pv-app-child" : "pv-app-rule";
        row.title = value;
        const parentKey = childToParent.get(value.toLowerCase());
        row.append(makeIcon(value, parentKey && itemByKey.get(parentKey)));
        const text = document.createElement("span");
        const friendly = windowsNames[basename(value).toLowerCase()];
        text.textContent = friendly ? friendly[window.PrimeI18n.language === "ru" ? 0 : 1] : basename(value);
        row.append(text);
        if (friendly) { const path = document.createElement("small"); path.textContent = basename(value); row.append(path); }
        const remove = document.createElement("button");
        remove.type = "button";
        remove.textContent = "×";
        remove.setAttribute("aria-label", `Remove ${basename(value)}`);
        remove.addEventListener("click", () => {
          update((next) => {
            next.split.apps = next.split.apps.filter((item) => item !== value);
          });
        });
        row.append(remove);
        container.append(row);
      };

      for (const group of groups) {
        const parentKey = group.parent.toLowerCase();
        const groupNode = document.createElement("li");
        groupNode.className = `pv-app-group${group.children.length ? " has-children" : ""}`;
        const header = document.createElement("div");
        header.className = "pv-app-group-head";
        header.append(makeIcon(group.parent));
        const text = document.createElement("span");
        const friendly = windowsNames[basename(group.parent).toLowerCase()];
        text.textContent = friendly ? friendly[window.PrimeI18n.language === "ru" ? 0 : 1] : basename(group.parent);
        text.className = "pv-rule-name";
        header.append(text);
        if (group.children.length) {
          const expand = document.createElement("button");
          expand.type = "button";
          expand.className = "pv-app-expand";
          expand.textContent = String(group.children.length);
          expand.insertAdjacentHTML("beforeend", '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4 6 4 4 4-4"/></svg>');
          expand.setAttribute("aria-label", "Show child processes");
          expand.setAttribute("aria-expanded", String(expandedApps.has(parentKey)));
          expand.addEventListener("click", () => {
            if (expandedApps.has(parentKey)) expandedApps.delete(parentKey); else expandedApps.add(parentKey);
            groupNode.classList.toggle("is-expanded", expandedApps.has(parentKey));
            expand.setAttribute("aria-expanded", String(expandedApps.has(parentKey)));
            motion.disclose(groupNode.querySelector(".pv-app-children"), expandedApps.has(parentKey));
          });
          header.append(expand);
          groupNode.classList.toggle("is-expanded", expandedApps.has(parentKey));
        }
        const removeParent = document.createElement("button");
        removeParent.type = "button";
        removeParent.textContent = "×";
        removeParent.setAttribute("aria-label", `Remove ${basename(group.parent)}`);
        removeParent.addEventListener("click", () => update((next) => {
          const remove = new Set([group.parent, ...group.children]);
          next.split.apps = next.split.apps.filter((item) => !remove.has(item));
        }));
        header.append(removeParent);
        groupNode.append(header);
        if (group.children.length) {
          const children = document.createElement("ul");
          children.className = "pv-app-children";
          children.hidden = !expandedApps.has(parentKey);
          for (const child of group.children) appendRule(children, child, true);
          groupNode.append(children);
        }
        list.append(groupNode);
      }
    }

    function paint() {
      if (!settings) return;
      const setSwitch = (name, on) => {
        const node = document.querySelector(`.pv-switch[data-setting="${name}"]`);
        node.setAttribute("aria-checked", String(Boolean(on)));
      };
      setSwitch("ipv6", settings.ipv6);
      setSwitch("tun_mode", settings.tun_mode);
      setSwitch("split_enabled", settings.split.enabled);
      splitCard.classList.toggle("is-open", settings.split.enabled);

      modeBox.dataset.active = settings.split.mode;
      modeBox.querySelectorAll("[data-mode]").forEach((button) =>
        {
          const active = button.dataset.mode === settings.split.mode;
          button.classList.toggle("is-active", active);
          button.setAttribute("aria-pressed", String(active));
        },
      );
      renderChips("app-list", settings.split.apps, "noApps", "apps", basename);
      renderChips("site-list", settings.split.sites, "noSites", "sites", (value) => value);
      loadAppIcons(settings.split.apps);
    }

    let iconRequest = Promise.resolve();
    let iconKeys = "";
    function loadAppIcons(apps) {
      const requested = apps.filter((value) => !window.PrimeAppIcons[value]);
      const key = requested.join("\n");
      if (!requested.length || key === iconKeys) return;
      iconKeys = key;
      iconRequest = iconRequest.catch(() => {}).then(async () => {
        const icons = await call("get_app_icons", { paths: requested });
        if (!icons || typeof icons !== "object") return;
        Object.assign(window.PrimeAppIcons, icons);
        if (settings) paintChipsOnly();
      }).catch((error) => log(`app icons unavailable: ${error}`));
    }

    function paintChipsOnly() {
      renderedAppsKey = "";
      renderChips("app-list", settings.split.apps, "noApps", "apps", basename);
    }

    function render(state) {
      $("app-input").placeholder = t("appPlaceholder");
      $("site-input").placeholder = t("sitePlaceholder");
      if (!pending) settings = clone(state.settings);
      picker.setPlatform(state.platform);
      paint();
      restoreAppHierarchy();
    }

    return { render };
  }

  window.PrimeSettingsView = { create };
})();
