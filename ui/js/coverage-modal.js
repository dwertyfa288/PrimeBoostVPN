(function () {
  const $ = (id) => document.getElementById(id);

  function create({ onSettings, call }) {
    const modal = $("coverage-modal");
    let shown = false;

    async function acknowledge() {
      shown = true;
      await call("acknowledge_coverage");
      window.PrimeOverlay.close(modal);
    }

    $("coverage-close").addEventListener("click", acknowledge);
    $("coverage-settings").addEventListener("click", () => {
      acknowledge();
      onSettings();
    });

    function render(signedIn, blocked, acknowledged) {
      if (!signedIn) {
        shown = false;
        modal.hidden = true;
        return;
      }
      if (acknowledged) {
        shown = true;
        modal.hidden = true;
        return;
      }
      if (shown || blocked) return;
      shown = true;
      window.PrimeOverlay.open(modal);
    }

    return { render };
  }

  window.PrimeCoverageModal = { create };
})();
