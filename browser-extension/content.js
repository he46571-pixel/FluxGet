(() => {
  if (window.top !== window) return;

  const sniffer = globalThis.__FluxGetSniffer;
  const floatingUI = globalThis.__FluxGetFloatingUI;
  if (!sniffer || !floatingUI) return;

  let enabled = true;
  let muted = false;
  let evalPending = false;
  let lastEvalAt = 0;

  function evaluateVisibility() {
    const result = sniffer.evaluateVideoTarget(enabled, muted);
    if (!result.visible) {
      floatingUI.setVisible(false);
      return;
    }
    floatingUI.setVisible(true, result);
  }

  function loadSettings() {
    chrome.storage.local.get(['floatingBtnEnabled', 'mutedHosts'], (cfg) => {
      enabled = cfg.floatingBtnEnabled !== false;
      const mutedList = Array.isArray(cfg.mutedHosts) ? cfg.mutedHosts : [];
      muted = mutedList.includes(location.hostname);
      evaluateVisibility();
    });
  }

  function scheduleEvaluate() {
    if (evalPending) return;
    evalPending = true;
    const wait = Math.max(0, 400 - (Date.now() - lastEvalAt));
    setTimeout(() => {
      requestAnimationFrame(() => {
        evalPending = false;
        lastEvalAt = Date.now();
        evaluateVisibility();
      });
    }, wait);
  }

  floatingUI.setOnMuteCallback(() => {
    muted = true;
    evaluateVisibility();
  });

  chrome.storage.onChanged.addListener(() => {
    loadSettings();
  });

  document.addEventListener('click', (e) => {
    if (floatingUI.isMenuOpen() && !floatingUI.containsTarget(e.target)) {
      floatingUI.closeMenu();
    }
  });

  window.addEventListener('scroll', scheduleEvaluate, { passive: true });
  window.addEventListener('resize', scheduleEvaluate, { passive: true });
  document.addEventListener('fullscreenchange', scheduleEvaluate);

  const observer = new MutationObserver(() => scheduleEvaluate());
  if (document.body) {
    observer.observe(document.body, { childList: true, subtree: true });
  }
  setInterval(scheduleEvaluate, 1800);
  loadSettings();
})();
