(function () {
  const { t } = window.PrimeI18n;
  const $ = (id) => document.getElementById(id);
  const appGlyph = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><rect x="2" y="4" width="20" height="16" rx="2"/><path d="M2 9h20M6 6.5h.01M9 6.5h.01"/></svg>';
  const windowsGlyph = '<svg viewBox="0 0 20 20" fill="currentColor" aria-hidden="true"><rect x="1.5" y="1.5" width="8" height="8" rx="1"/><rect x="10.5" y="1.5" width="8" height="8" rx="1"/><rect x="1.5" y="10.5" width="8" height="8" rx="1"/><rect x="10.5" y="10.5" width="8" height="8" rx="1"/></svg>';
  const windowsNames = {
    "explorer.exe": ["Проводник Windows", "Windows Explorer"],
    "svchost.exe": ["Хост-процесс служб Windows", "Service Host Process"],
    "dwm.exe": ["Диспетчер окон рабочего стола", "Desktop Window Manager"],
    "systemsettings.exe": ["Параметры Windows", "Windows Settings"],
    "runtimebroker.exe": ["Брокер системных событий", "Runtime Broker"],
    "searchhost.exe": ["Поиск Windows", "Windows Search"],
    "searchindexer.exe": ["Индексатор поиска Windows", "Windows Search Indexer"],
    "startmenuexperiencehost.exe": ["Меню «Пуск» Windows", "Start Menu Experience"],
    "shellexperiencehost.exe": ["Оболочка Windows Shell", "Windows Shell Experience"],
    "applicationframehost.exe": ["Хост рамок приложений", "Application Frame Host"],
    "backgroundtaskhost.exe": ["Хост фоновых задач", "Background Task Host"],
    "taskhostw.exe": ["Хост задач Windows", "Host Process for Windows Tasks"],
    "sihost.exe": ["Инфраструктура оболочки Shell", "Shell Infrastructure Host"],
    "ctfmon.exe": ["Загрузчик CTF (служба ввода)", "CTF Loader (Input Service)"],
    "conhost.exe": ["Хост окна консоли", "Console Window Host"],
    "dllhost.exe": ["Хост суррогата COM (dllhost)", "COM Surrogate Host"],
    "smartscreen.exe": ["Фильтр Windows Defender SmartScreen", "Windows Defender SmartScreen"],
    "securityhealthservice.exe": ["Служба «Безопасность Windows»", "Windows Security Service"],
    "securityhealthsystray.exe": ["Значок безопасности Windows", "Windows Security Notification"],
    "spoolsv.exe": ["Диспетчер очереди печати", "Print Spooler"],
    "audiodg.exe": ["Изоляция аудиоустройств Windows", "Windows Audio Device Graph Isolation"],
    "fontdrvhost.exe": ["Хост драйверов шрифтов", "Usermode Font Driver Host"],
    "textinputhost.exe": ["Служба ввода текста и клавиатуры", "Windows Text Input Service"],
    "widgets.exe": ["Виджеты Windows", "Windows Widgets"],
    "phoneexperiencehost.exe": ["Связь с телефоном (Phone Link)", "Phone Link Experience"],
    "taskmgr.exe": ["Диспетчер задач Windows", "Task Manager"],
    "regedit.exe": ["Редактор реестра Windows", "Registry Editor"],
    "cmd.exe": ["Командная строка Windows", "Command Prompt"],
    "powershell.exe": ["Windows PowerShell", "Windows PowerShell"],
    "pwsh.exe": ["PowerShell 7 (Core)", "PowerShell 7"],
    "wsl.exe": ["Подсистема Windows для Linux (WSL)", "Windows Subsystem for Linux"],
    "msedge.exe": ["Microsoft Edge", "Microsoft Edge"],
    "msedgewebview2.exe": ["Среда выполнения Microsoft Edge WebView2", "Microsoft Edge WebView2"],
    "lsass.exe": ["Локальная служба безопасности (LSA)", "Local Security Authority Subsystem"],
    "csrss.exe": ["Процесс исполнения клиент-сервер (CSRSS)", "Client Server Runtime Subsystem"],
    "services.exe": ["Диспетчер управления службами", "Service Control Manager"],
    "wininit.exe": ["Инициализация Windows (wininit)", "Windows Start-Up Application"],
    "winlogon.exe": ["Программа входа в Windows (winlogon)", "Windows Logon Application"],
    "werfault.exe": ["Служба отчетов об ошибках Windows", "Windows Error Reporting"],
    "wudfhost.exe": ["Хост платформ драйверов Windows", "Windows Driver Foundation Host"],
    "lockapp.exe": ["Экран блокировки Windows", "Windows Lock Screen"],
    "gamebar.exe": ["Игровая панель Xbox Game Bar", "Xbox Game Bar"],
    "notepad.exe": ["Блокнот Windows", "Windows Notepad"],
    "calc.exe": ["Калькулятор Windows", "Windows Calculator"],
    "mstsc.exe": ["Удаленный рабочий стол (RDP)", "Remote Desktop Connection"],
    "snippingtool.exe": ["Ножницы (захват экрана)", "Snipping Tool"],
  };

  function processLabel(entry) {
    const friendly = entry.is_system && windowsNames[String(entry.name || "").toLowerCase()];
    return friendly ? friendly[window.PrimeI18n.language === "ru" ? 0 : 1] : (entry.display_name || entry.name);
  }

  function create({ call, onAdd, log }) {
    const modal = $("picker");
    const dialog = window.PrimeMotion.pickerDialog(modal);
    const list = $("picker-list");
    const search = $("picker-search");
    const addButton = $("picker-add");
    let processes = [];
    let selected = new Set();
    let activeFilter = "all";
    let platform = "windows";

    function syncGroup(item, entry) {
      const paths = [entry.path, ...(entry.children || []).map((child) => child.path)];
      item.classList.toggle("is-checked", paths.every((path) => selected.has(path)));
      item.classList.toggle("is-partial", paths.some((path) => selected.has(path)) && !paths.every((path) => selected.has(path)));
    }

    function appIcon(name, dataUrl, isSystem) {
      if (dataUrl && dataUrl.startsWith("data:image/")) {
        const image = document.createElement("img");
        image.className = "pv-proc-icon pv-proc-real-icon";
        image.alt = "";
        image.src = dataUrl;
        return image;
      }
      const icon = document.createElement("span");
      icon.className = `pv-proc-icon ${isSystem ? "pv-system-fallback-icon" : "pv-app-fallback-icon"}`;
      icon.innerHTML = isSystem
        ? "<svg viewBox=\"0 0 20 20\" aria-hidden=\"true\"><rect x=\"1.5\" y=\"1.5\" width=\"8\" height=\"8\" rx=\"1.5\"/><rect x=\"10.5\" y=\"1.5\" width=\"8\" height=\"8\" rx=\"1.5\"/><rect x=\"1.5\" y=\"10.5\" width=\"8\" height=\"8\" rx=\"1.5\"/><rect x=\"10.5\" y=\"10.5\" width=\"8\" height=\"8\" rx=\"1.5\"/></svg>"
        : "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><rect x=\"3.5\" y=\"4.5\" width=\"15\" height=\"14\" rx=\"2.5\"/><path d=\"M8 21h8m-4-2v2\"/><path d=\"M4 8h14\"/></svg>";
      icon.setAttribute("aria-hidden", "true");
      return icon;
    }

    function close(reason) {
      if (modal.hidden) return;
      dialog.close();
      log(`picker closed: ${reason}`);
    }

    function updateButton() {
      addButton.disabled = selected.size === 0;
      addButton.querySelector(".pv-btn-text").textContent = t("addSelected", { count: selected.size });
    }

    function render() {
      const query = search.value.trim().toLowerCase();
      const isSystem = (entry) => typeof entry.is_system === "boolean" ? entry.is_system : /\\windows\\|\\system32\\|\\syswow64\\|\/usr\/(lib|sbin)|\/system\//i.test(entry.path || "");
      const filtered = processes.filter((entry) => activeFilter === "all" || (activeFilter === "system" ? isSystem(entry) : !isSystem(entry)));
      const counts = {
        all: processes.length,
        apps: processes.filter((entry) => !isSystem(entry)).length,
        system: processes.filter(isSystem).length,
      };
      for (const key of Object.keys(counts)) $(`picker-count-${key}`).textContent = String(counts[key]);
      const visible = filtered.filter((entry) =>
        (!query || entry.name.toLowerCase().includes(query) || entry.path.toLowerCase().includes(query) || String(entry.pid || "").includes(query) || (entry.children || []).some((child) => child.name.toLowerCase().includes(query) || child.path.toLowerCase().includes(query) || String(child.pid || "").includes(query))));
      list.replaceChildren();
      const visibleApps = visible.filter((entry) => !isSystem(entry)).length;
      const visibleSystem = visible.filter(isSystem).length;
      const visibleAll = visible.length;
      $("picker-subtitle").textContent = `${visibleAll} ${t("processSummary", { all: "", apps: visibleApps, system: visibleSystem }).trim()}`;
      if (visible.length === 0) {
        const empty = document.createElement("li");
        empty.className = "pv-empty";
        empty.textContent = t("noProcesses");
        list.append(empty);
        return;
      }
      if (activeFilter === "all" && visible.some(isSystem) && visible.some((entry) => !isSystem(entry))) {
        const appsHead = document.createElement("li");
        appsHead.className = "pv-picker-section-title";
        appsHead.textContent = t("apps").toUpperCase();
        list.append(appsHead);
      }
      let systemHeadingAdded = false;
      for (const entry of visible) {
        if (entry.icon) {
          window.PrimeAppIcons[entry.path] = entry.icon;
        }
        for (const child of entry.children || []) if (child.icon) {
          window.PrimeAppIcons[child.path] = child.icon;
        }
        if (isSystem(entry) && !systemHeadingAdded) {
          systemHeadingAdded = true;
          const heading = document.createElement("li");
          heading.className = "pv-picker-system-head";
          heading.innerHTML = `<span class="pv-win-tab-icon">${platform === "linux" ? "🐧" : windowsGlyph}</span><span><b>${t(platform === "linux" ? "systemProcessesLinux" : "systemProcesses")}</b><small>${visibleSystem}</small><span class="pv-system-description">${t("systemProcessesHint")}</span></span>`;
          list.append(heading);
        }
        const group = document.createElement("li");
        group.className = `pv-proc-group${isSystem(entry) ? " pv-system-group" : ""}`;
        const item = document.createElement("div");
        item.className = "pv-proc-row";
        const check = document.createElement("span");
        check.className = "pv-check";
        check.setAttribute("aria-hidden", "true");
        const text = document.createElement("span");
        text.className = "pv-proc";
        const name = document.createElement("b");
        name.textContent = processLabel(entry);
        if (isSystem(entry)) {
          const badge = document.createElement("span");
          badge.className = "pv-system-badge";
          badge.textContent = t("systemProcessBadge");
          name.append(badge);
        }
        const path = document.createElement("small");
        const memory = entry.total_memory_usage || entry.memory_usage;
        const processCount = entry.pids?.length || 1;
        path.textContent = `${entry.path || entry.name}${memory ? ` · ${Math.round(memory / 1048576)} MB` : ""}`;
        text.append(name, path);
        item.append(check, appIcon(entry.name, entry.icon, entry.is_system), text);
        if (processCount > 1) {
          const count = document.createElement("span");
          count.className = "pv-proc-count";
          count.textContent = String(processCount);
          item.append(count);
        }
        if (entry.children?.length) {
          const expand = document.createElement("button");
          expand.type = "button";
          expand.className = "pv-proc-expand";
          expand.setAttribute("aria-expanded", "false");
          expand.setAttribute("aria-label", "Show child processes");
          expand.innerHTML = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"m7 10 5 5 5-5\"/></svg>";
          expand.addEventListener("click", (event) => {
            event.stopPropagation();
            const open = group.classList.toggle("is-expanded");
            expand.setAttribute("aria-expanded", String(open));
            window.PrimeMotion.disclose(children, open);
          });
          item.append(expand);
        }
        const children = document.createElement("ul");
        children.className = "pv-proc-children";
        children.hidden = true;
        if (entry.children?.length) {
          const heading = document.createElement("li");
          heading.className = "pv-proc-children-title";
          heading.textContent = t("childProcesses", { count: entry.children.length });
          children.append(heading);
        }
        for (const child of entry.children || []) {
          const childItem = document.createElement("li");
          childItem.className = "pv-proc-row pv-proc-child";
          const childCheck = document.createElement("span");
          childCheck.className = "pv-check";
          childCheck.setAttribute("aria-hidden", "true");
          const childText = document.createElement("span");
          childText.className = "pv-proc";
          const childName = document.createElement("b");
          childName.textContent = child.name;
          const childPath = document.createElement("small");
          childPath.textContent = `${child.path || child.name}${child.memory_usage ? ` · ${Math.round(child.memory_usage / 1048576)} MB` : ""}`;
          childText.append(childName, childPath);
          childItem.append(childCheck, appIcon(child.name, child.icon, child.is_system), childText);
          if (child.pids?.length > 1) {
            const count = document.createElement("span");
            count.className = "pv-proc-count";
            count.textContent = String(child.pids.length);
            count.title = child.pids.join(", ");
            childItem.append(count);
          }
          childItem.classList.toggle("is-checked", selected.has(child.path));
          childItem.addEventListener("click", () => {
            if (selected.has(child.path)) selected.delete(child.path);
            else selected.add(child.path);
            childItem.classList.toggle("is-checked", selected.has(child.path));
            syncGroup(item, entry);
            updateButton();
          });
          children.append(childItem);
        }
        group.append(item, children);
        syncGroup(item, entry);
        item.addEventListener("click", () => {
          const paths = [entry.path, ...(entry.children || []).map((child) => child.path)];
          if (paths.every((path) => selected.has(path))) paths.forEach((path) => selected.delete(path));
          else paths.forEach((path) => selected.add(path));
          syncGroup(item, entry);
          children.querySelectorAll(".pv-proc-child").forEach((childNode, index) =>
            childNode.classList.toggle("is-checked", selected.has(entry.children[index].path)),
          );
          updateButton();
        });
        list.append(group);
      }
    }

    async function open() {
      activeFilter = "all";
      $("picker-subtitle").textContent = t("processesHint");
      selected = new Set();
      search.value = "";
      search.placeholder = t("search");
      processes = [];
      list.replaceChildren();
      const loading = document.createElement("li");
      loading.className = "pv-empty";
      loading.append(Object.assign(document.createElement("span"), { className: "pv-dots" }));
      loading.firstChild.innerHTML = "<i></i><i></i><i></i>";
      list.append(loading);
      $("picker-tabs").querySelectorAll("[data-filter]").forEach((tab) => tab.classList.toggle("is-active", tab.dataset.filter === "all"));
      updateButton();
      dialog.open();
      log("picker opened");
      const result = await call("list_processes");
      processes = Array.isArray(result) ? result : [];
      log(`picker loaded ${processes.length} processes, visible=${!modal.hidden}`);
      render();
    }

    search.addEventListener("input", render);
    $("picker-tabs").querySelectorAll("[data-filter]").forEach((tab) => tab.addEventListener("click", () => {
      activeFilter = tab.dataset.filter;
      $("picker-tabs").querySelectorAll("[data-filter]").forEach((item) => item.classList.toggle("is-active", item === tab));
      render();
    }));
    $("picker-close").addEventListener("click", () => close("close button"));
    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape") close("escape");
    });
    addButton.addEventListener("click", () => {
      const hierarchy = processes
        .map((entry) => ({
          parent: entry.path,
          children: (entry.children || []).map((child) => child.path).filter((path) => selected.has(path)),
        }))
        .filter((group) => selected.has(group.parent) && group.children.length > 0);
      onAdd([...selected], hierarchy);
      close("added");
    });

    const filters = $("picker-tabs");
    filters.querySelector(".pv-app-tab-icon").innerHTML = appGlyph;
    return {
      open,
      setPlatform(value) {
        platform = value === "linux" ? "linux" : "windows";
        const systemTab = filters.querySelector('[data-filter="system"]');
        systemTab.querySelector(".pv-win-tab-icon").innerHTML = platform === "linux" ? "🐧" : windowsGlyph;
        systemTab.querySelector("span").textContent = t(platform === "linux" ? "systemProcessesLinux" : "systemProcesses");
      },
    };
  }

  window.PrimeProcessPicker = { create };
})();
