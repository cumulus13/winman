(function () {
  'use strict';
  var $ = function (s, r) { return (r || document).querySelector(s); };
  var $$ = function (s, r) { return Array.prototype.slice.call((r || document).querySelectorAll(s)); };

  /* ---------- theme toggle ---------- */
  var tbtn = $('#theme');
  var ICON = { auto: '◐', light: '☀', dark: '☾' };
  function paintTheme() {
    if (!tbtn) return;
    var p = window.winmanTheme.get();
    tbtn.textContent = ICON[p];
    tbtn.title = 'Theme: ' + p + ' (click to change)';
  }
  if (tbtn) {
    paintTheme();
    tbtn.addEventListener('click', function () {
      var order = ['auto', 'light', 'dark'], p = window.winmanTheme.get();
      window.winmanTheme.set(order[(order.indexOf(p) + 1) % 3]);
      paintTheme();
    });
  }

  /* ---------- mobile menu ---------- */
  var menu = $('#menu');
  if (menu) menu.addEventListener('click', function () { document.body.classList.toggle('nav-open'); });

  /* ---------- search box with live suggestions ---------- */
  var q = $('#q'), box = $('#suggest'), timer = null, sel = -1, seq = 0;
  function closeSuggest() { if (box) { box.hidden = true; box.innerHTML = ''; } sel = -1; }
  function esc(s) { return s.replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; }); }
  function render(items, term) {
    if (!items.length) { box.innerHTML = '<div class="s-empty">No results for “' + esc(term) + '”</div>'; box.hidden = false; return; }
    box.innerHTML = items.map(function (it) {
      return '<a href="' + esc(it.url) + '?q=' + encodeURIComponent(term) + '"><div class="s-title">' + esc(it.label) +
        ' <span class="pill fmt-' + esc(it.fmt) + '">' + esc(it.fmt) + '</span></div><div class="s-sub">' + (it.snippet || esc(it.desc)) + '</div></a>';
    }).join('') + '<a href="/search?q=' + encodeURIComponent(term) + '"><div class="s-title">See all results →</div></a>';
    box.hidden = false; sel = -1;
  }
  if (q && box) {
    q.addEventListener('input', function () {
      clearTimeout(timer);
      var term = q.value.trim();
      if (term.length < 2) { closeSuggest(); return; }
      timer = setTimeout(function () {
        var my = ++seq;
        fetch('/api/search?limit=8&q=' + encodeURIComponent(term)).then(function (r) { return r.json(); }).then(function (items) {
          if (my === seq && q.value.trim() === term) render(items, term);
        }).catch(function () {});
      }, 120);
    });
    q.addEventListener('keydown', function (e) {
      var links = $$('a', box);
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        if (!links.length) return;
        e.preventDefault();
        sel = (sel + (e.key === 'ArrowDown' ? 1 : -1) + links.length) % links.length;
        links.forEach(function (a, i) { a.classList.toggle('sel', i === sel); });
        links[sel].scrollIntoView({ block: 'nearest' });
      } else if (e.key === 'Enter' && sel >= 0 && links[sel]) {
        e.preventDefault(); location.href = links[sel].href;
      } else if (e.key === 'Escape') { closeSuggest(); q.blur(); }
    });
    document.addEventListener('click', function (e) { if (!e.target.closest('.search')) closeSuggest(); });
  }
  document.addEventListener('keydown', function (e) {
    var tag = (e.target.tagName || '').toLowerCase();
    var typing = tag === 'input' || tag === 'textarea' || e.target.isContentEditable;
    if ((e.key === '/' && !typing) || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k')) {
      var target = $('#filter') || q;
      if (target) { e.preventDefault(); target.focus(); target.select && target.select(); }
    }
  });

  /* ---------- home: filter tool cards ---------- */
  var filter = $('#filter');
  if (filter) {
    var cards = $$('.card'), count = $('#shown');
    filter.addEventListener('input', function () {
      var words = filter.value.toLowerCase().split(/\s+/).filter(Boolean), n = 0;
      cards.forEach(function (c) {
        var ok = words.every(function (w) { return c.dataset.text.indexOf(w) >= 0; });
        c.style.display = ok ? '' : 'none'; if (ok) n++;
      });
      if (count) count.textContent = n;
    });
  }

  /* ---------- code: copy buttons ---------- */
  document.addEventListener('click', function (e) {
    var b = e.target.closest('.copy');
    if (!b) return;
    var pre = b.closest('.codeblock').querySelector('pre');
    var text = pre.innerText;
    var done = function () { var o = b.textContent; b.textContent = 'Copied ✓'; setTimeout(function () { b.textContent = o; }, 1200); };
    if (navigator.clipboard && window.isSecureContext !== false) navigator.clipboard.writeText(text).then(done, fallback);
    else fallback();
    function fallback() {
      var t = document.createElement('textarea'); t.value = text; document.body.appendChild(t); t.select();
      try { document.execCommand('copy'); done(); } catch (x) {} document.body.removeChild(t);
    }
  });
  var cp = $('#copypath');
  if (cp) cp.addEventListener('click', function (e) {
    e.preventDefault();
    var t = cp.dataset.path;
    (navigator.clipboard ? navigator.clipboard.writeText(t) : Promise.reject()).then(function () { cp.textContent = 'Copied ✓'; }, function () { prompt('Path', t); });
  });

  /* ---------- TOC scrollspy ---------- */
  var tocLinks = $$('.toc a');
  if (tocLinks.length && 'IntersectionObserver' in window) {
    var map = {};
    tocLinks.forEach(function (a) { map[decodeURIComponent(a.getAttribute('href').slice(1))] = a; });
    var heads = $$('.md h2[id], .md h3[id], .md h4[id]');
    var io = new IntersectionObserver(function (entries) {
      entries.forEach(function (en) {
        if (en.isIntersecting && map[en.target.id]) {
          tocLinks.forEach(function (a) { a.classList.remove('active'); });
          map[en.target.id].classList.add('active');
          map[en.target.id].scrollIntoView({ block: 'nearest' });
        }
      });
    }, { rootMargin: '-60px 0px -75% 0px' });
    heads.forEach(function (h) { io.observe(h); });
  }

  /* ---------- highlight ?q= terms inside the document ---------- */
  var params = new URLSearchParams(location.search), term = (params.get('q') || '').trim();
  var doc = $('.doc');
  if (term && doc) {
    var words = term.toLowerCase().split(/\s+/).filter(function (w) { return w.length > 1; });
    if (words.length) {
      var re = new RegExp('(' + words.map(function (w) { return w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'); }).join('|') + ')', 'gi');
      var walker = document.createTreeWalker(doc, NodeFilter.SHOW_TEXT, {
        acceptNode: function (n) {
          var p = n.parentNode;
          if (!n.nodeValue.trim() || p.closest('script,style,pre.mermaid,mark,button')) return NodeFilter.FILTER_REJECT;
          return NodeFilter.FILTER_ACCEPT;
        }
      });
      var nodes = [], n;
      while ((n = walker.nextNode())) nodes.push(n);
      var first = null;
      nodes.forEach(function (node) {
        if (!re.test(node.nodeValue)) { re.lastIndex = 0; return; }
        re.lastIndex = 0;
        var frag = document.createDocumentFragment(), last = 0, m, s = node.nodeValue;
        while ((m = re.exec(s))) {
          frag.appendChild(document.createTextNode(s.slice(last, m.index)));
          var mk = document.createElement('mark'); mk.className = 'hit'; mk.textContent = m[0]; frag.appendChild(mk);
          if (!first) first = mk; last = m.index + m[0].length;
        }
        frag.appendChild(document.createTextNode(s.slice(last)));
        node.parentNode.replaceChild(frag, node);
      });
      if (first && !location.hash) setTimeout(function () { first.scrollIntoView({ block: 'center' }); }, 50);
    }
  }

  /* ---------- mermaid ---------- */
  var diagrams = $$('pre.mermaid');
  if (diagrams.length) {
    var zoomed = null;
    var run = function () {
      if (!window.mermaid) { diagrams.forEach(function (d) { d.title = 'mermaid failed to load'; }); return; }
      var dark = document.documentElement.dataset.theme === 'dark';
      window.mermaid.initialize({ startOnLoad: false, securityLevel: 'strict', theme: dark ? 'dark' : 'default', fontFamily: 'system-ui, sans-serif' });
      diagrams.forEach(function (d) {
        d.textContent = d.getAttribute('data-src');
        d.removeAttribute('data-processed');
      });
      window.mermaid.run({ nodes: diagrams, suppressErrors: true }).catch(function () {});
    };
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', run); else run();
    document.addEventListener('themechange', run);
    document.addEventListener('click', function (e) {
      if (zoomed) { zoomed.remove(); zoomed = null; return; }
      var d = e.target.closest('pre.mermaid[data-processed]');
      if (!d) return;
      zoomed = document.createElement('div'); zoomed.className = 'zoom'; zoomed.innerHTML = d.innerHTML;
      document.body.appendChild(zoomed);
    });
    document.addEventListener('keydown', function (e) { if (e.key === 'Escape' && zoomed) { zoomed.remove(); zoomed = null; } });
  }
})();
