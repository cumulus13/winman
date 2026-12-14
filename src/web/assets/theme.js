(function () {
  var d = document.documentElement, K = 'winman-theme', pref = 'auto';
  try { pref = localStorage.getItem(K) || 'auto'; } catch (e) {}
  var mq = window.matchMedia ? matchMedia('(prefers-color-scheme: dark)') : { matches: false };
  function apply() {
    d.dataset.theme = pref === 'auto' ? (mq.matches ? 'dark' : 'light') : pref;
    d.dataset.pref = pref;
  }
  function fire() { document.dispatchEvent(new CustomEvent('themechange', { detail: d.dataset.theme })); }
  apply();
  if (mq.addEventListener) mq.addEventListener('change', function () { if (pref === 'auto') { apply(); fire(); } });
  window.winmanTheme = {
    get: function () { return pref; },
    set: function (p) {
      pref = p;
      try { p === 'auto' ? localStorage.removeItem(K) : localStorage.setItem(K, p); } catch (e) {}
      apply(); fire();
    }
  };
})();
