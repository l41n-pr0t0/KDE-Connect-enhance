(() => {
  // Mobile nav drawer
  const toggle = document.querySelector('.nav-toggle');
  const menu = document.querySelector('.mobile-menu');
  if (toggle && menu) {
    toggle.addEventListener('click', () => {
      const open = menu.classList.toggle('open');
      toggle.setAttribute('aria-expanded', String(open));
      document.body.style.overflow = open ? 'hidden' : '';
    });
    menu.querySelectorAll('a').forEach((a) =>
      a.addEventListener('click', () => {
        menu.classList.remove('open');
        toggle.setAttribute('aria-expanded', 'false');
        document.body.style.overflow = '';
      })
    );
  }

  // Copy buttons on command/checksum blocks with inline fallback error state
  document.querySelectorAll('.copy-btn').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const block = btn.closest('.cmd-block');
      const codeEl = block?.querySelector('pre');
      const statusEl = block?.querySelector('.cmd-status');
      const target = codeEl?.textContent?.trim() || btn.dataset.copy || '';
      if (!target) return;
      try {
        await navigator.clipboard.writeText(target);
        if (statusEl) statusEl.hidden = true;
        const old = btn.textContent;
        btn.textContent = 'Copied';
        setTimeout(() => (btn.textContent = old), 1600);
      } catch {
        if (codeEl && window.getSelection) {
          const range = document.createRange();
          range.selectNodeContents(codeEl);
          const sel = window.getSelection();
          sel?.removeAllRanges();
          sel?.addRange(range);
        }
        if (statusEl) {
          statusEl.textContent = 'Clipboard blocked — command selected. Press Ctrl+C (or Cmd+C) to copy.';
          statusEl.hidden = false;
        }
        btn.textContent = 'Copy';
      }
    });
  });

  // Generic tab groups (Download OS switcher)
  document.querySelectorAll('[data-tabs]').forEach((group) => {
    const buttons = group.querySelectorAll('[role="tab"]');
    const panels = group.querySelectorAll('[role="tabpanel"]');
    const select = (id) => {
      buttons.forEach((b) => b.setAttribute('aria-selected', String(b.dataset.tab === id)));
      panels.forEach((p) => (p.hidden = p.dataset.panel !== id));
    };
    buttons.forEach((b) => b.addEventListener('click', () => select(b.dataset.tab)));
    const syncHash = () => {
      const hash = location.hash.replace('#', '');
      if (hash && [...buttons].some((b) => b.dataset.tab === hash)) select(hash);
    };
    syncHash();
    window.addEventListener('hashchange', syncHash);
  });

  // Homepage 10-feature dual-device demo switcher
  const demoRoot = document.getElementById('demo-stage');
  if (demoRoot) {
    const demos = [
      {
        id: 'android-ui',
        title: 'Android device view',
        summary: 'Every tool for the selected computer lives on one page: Send files, Remote input, Drawing tablet, Presentation, Run command, Clipboard, Mirror, and Camera.',
        phoneLabel: 'Phone · Knit',
        deskLabel: 'Computer · Status',
        phoneImg: 'assets/screenshots/device.jpg',
        phoneAlt: 'Knit Android device page showing Send files, Remote input, Drawing tablet, Presentation, Run command, Clipboard, Mirror, and Camera',
        sim: {
          title: 'Paired computer · live plugins',
          rows: [
            ['Connection', 'LAN · TLS encrypted', 'sim-ok'],
            ['Battery report', '100% · Not charging', ''],
            ['Plugins active', '19 enabled', ''],
            ['Custom group', 'Desk', ''],
          ],
        },
      },
      {
        id: 'desktop-ui',
        title: 'Desktop application',
        summary: 'The Rust desktop window organizes paired and nearby devices on the left with Overview, Photos, Clipboard, and Folders tabs — themed in Dark, AMOLED black, Light, or System.',
        phoneLabel: 'Phone · Settings',
        deskLabel: 'Desktop · Knit window',
        phoneImg: 'assets/screenshots/settings.jpg',
        phoneAlt: 'Knit Android Settings screen showing theme, app icon, accent colour, and name',
        sim: {
          title: 'knit · desktop window (v0.3.0)',
          rows: [
            ['Sidebar', 'Paired & Nearby devices', ''],
            ['Tabs', 'Overview · Photos · Clipboard · Folders', 'sim-accent'],
            ['Default theme', 'Dark (main) · Black (0.3.0)', ''],
            ['Background', 'Phone wallpaper, softened', ''],
          ],
        },
      },
      {
        id: 'pairing',
        title: 'Pairing verification',
        summary: 'Both screens show the same six-digit key before any data moves. Opening Knit on desktop after tapping Pair on the phone replays the pending request automatically.',
        phoneLabel: 'Phone · Request',
        deskLabel: 'Computer · Match key',
        customPair: true,
        sim: {
          title: 'Key verification · TLS',
          rows: [
            ['Protocol', 'KDE Connect v8 + TLS', 'sim-ok'],
            ['Phone shows', '663 386', 'sim-accent'],
            ['Desktop shows', '663 386', 'sim-accent'],
            ['After pairing', 'Never prompts again', 'sim-ok'],
          ],
        },
      },
      {
        id: 'files',
        title: 'File & folder transfer',
        summary: 'Send individual files, whole folders, photos, or text both ways. On Linux and Windows, received files go straight to your chosen Downloads/Knit folder.',
        phoneLabel: 'Phone · Send sheet',
        deskLabel: 'Computer · Incoming queue',
        phoneImg: 'assets/screenshots/send.jpg',
        phoneAlt: 'Knit Android Send sheet with File, Folder, Media, and Clipboard options',
        sim: {
          title: 'kdeconnect.share.request',
          rows: [
            ['Batch', 'Photos (3 files)', ''],
            ['Transfer', 'LAN · TLS stream', 'sim-ok'],
            ['Destination', 'Downloads/Knit', ''],
            ['Offline', 'Queued until reconnected', ''],
          ],
        },
      },
      {
        id: 'clipboard',
        title: 'Clipboard sync',
        summary: 'Shared 50-item history with plain text, rich HTML, lazy images (> 256 KB), copied file offers (Linux), Auto sync vs Manual mode, and per-device direction using real device names.',
        phoneLabel: 'Phone · Clipboard',
        deskLabel: 'Computer · Wayland / X11 / Windows',
        phoneImg: 'assets/screenshots/type-and-send.jpg',
        phoneAlt: 'Knit Android Type and send screen',
        sim: {
          title: 'Clipboard · main branch features',
          rows: [
            ['Sync mode', 'Auto sync · Manual', 'sim-accent'],
            ['Direction', 'Both · A → B · B → A', ''],
            ['Rich text', 'text/plain + text/html', 'sim-ok'],
            ['Large images', 'Offer first · Load on tap', 'sim-ok'],
          ],
        },
      },
      {
        id: 'mirror',
        title: 'Screen mirroring',
        summary: 'Mirror and control the Android screen on your computer over USB or wirelessly over Wi-Fi via scrcpy and adb — plus open the phone camera in its own window.',
        phoneLabel: 'Phone · Commands',
        deskLabel: 'Computer · scrcpy window',
        phoneImg: 'assets/screenshots/run-command.jpg',
        phoneAlt: 'Knit Android Run command screen with Lock, Unlock, and Ping',
        sim: {
          title: 'Mirror & camera session',
          rows: [
            ['Transport', 'USB cable or Wireless adb', 'sim-ok'],
            ['Control', 'Mouse, keyboard, clipboard', ''],
            ['Camera mode', 'Back/front camera window', ''],
            ['Tray toggle', 'One click from system tray', ''],
          ],
        },
      },
      {
        id: 'remote',
        title: 'Remote input & TV',
        summary: 'Use your phone as a touchpad with configurable pointer speed and scroll direction, live keyboard, Type and send box, or TV remote.',
        phoneLabel: 'Phone · Touchpad',
        deskLabel: 'Computer · Input backend',
        phoneImg: 'assets/screenshots/remote-input.jpg',
        phoneAlt: 'Knit Android Remote input touchpad screen',
        sim: {
          title: 'Remote input · kdeconnect.mousepad',
          rows: [
            ['Gestures', 'Tap, drag, two-finger scroll', ''],
            ['Linux Wayland', 'uinput / wtype', 'sim-ok'],
            ['Linux X11', 'XTest extension', 'sim-ok'],
            ['Windows', 'SendInput API', 'sim-ok'],
          ],
        },
      },
      {
        id: 'drawing',
        title: 'Drawing board',
        summary: 'Draw live onto your computer screen with finger or stylus: colours, shapes, text, eraser, undo/redo, pages, white or black board with optional grid, and PNG export.',
        wideImg: 'assets/demo.gif',
        wideAlt: 'Live demo: drawing on the Knit phone board appears immediately on the computer screen',
        caption: 'Drawn on the phone (left), rendered live on the computer (right).',
      },
      {
        id: 'gamepad',
        title: 'Game controller',
        summary: 'Turn the phone into a full multi-touch controller for Steam and PC games: dual sticks, triggers, D-pad, ABXY swap, scaling, and haptic feedback.',
        phoneLabel: 'Phone · Presentation / control',
        deskLabel: 'Computer · Virtual controller',
        phoneImg: 'assets/screenshots/presentation.jpg',
        phoneAlt: 'Knit Android Presentation remote with timer, Next, Previous, and tilt pointer',
        sim: {
          title: 'Gamepad · kdeconnect.klink.gamepad',
          rows: [
            ['Linux', 'Virtual evdev gamepad (/dev/uinput)', 'sim-ok'],
            ['Windows', 'Requires ViGEmBus driver', ''],
            ['Layout', 'Xbox / Nintendo ABXY swap', ''],
            ['Feedback', 'Haptic rumble support', ''],
          ],
        },
      },
      {
        id: 'audio',
        title: 'Audio streaming',
        summary: 'Send computer sound to the phone, phone sound to the computer, or play both in sync with an adjustable delay — alongside cover art, controls, and LRCLIB lyrics.',
        phoneLabel: 'Phone · Media & sound',
        deskLabel: 'Computer · Audio pipeline',
        phoneImg: 'assets/screenshots/device.jpg',
        phoneAlt: 'Knit Android device controls',
        sim: {
          title: 'Sound both ways · PipeWire / Pulse / WASAPI',
          rows: [
            ['Computer → Phone', 'Stream desktop audio', 'sim-ok'],
            ['Phone → Computer', 'Android 10+ playback capture', 'sim-ok'],
            ['Both in sync', 'Adjustable delay slider', 'sim-accent'],
            ['Lyrics', 'Optional LRCLIB lookup', ''],
          ],
        },
      },
    ];

    const tabsEl = demoRoot.querySelector('.demo-tabs');
    const panelEl = demoRoot.querySelector('.demo-panel');
    if (tabsEl && panelEl) {
      const render = (index) => {
        const d = demos[index];
        tabsEl.querySelectorAll('.demo-tab').forEach((btn, i) => {
          btn.setAttribute('aria-selected', String(i === index));
        });
        if (d.wideImg) {
          panelEl.innerHTML = `
            <div>
              <h3>${d.title}</h3>
              <p style="margin-top:0.35rem;color:var(--ink-2);font-size:0.95rem;">${d.summary}</p>
            </div>
            <div class="device-frame">
              <div class="device-frame-label"><span>Phone &amp; Computer</span><span>live capture</span></div>
              <img class="desk-shot" width="718" height="480" src="${d.wideImg}" alt="${d.wideAlt}" loading="lazy">
            </div>
            <p class="mono" style="font-size:0.78rem;color:var(--muted);">${d.caption}</p>`;
          return;
        }
        const left = d.customPair
          ? `<div class="device-frame">
               <div class="device-frame-label"><span>${d.phoneLabel}</span><span>v8</span></div>
               <div class="pair-key">663<br><span>386</span></div>
             </div>`
          : `<div class="device-frame">
               <div class="device-frame-label"><span>${d.phoneLabel}</span><span>Android</span></div>
               <img class="phone-shot" src="${d.phoneImg}" alt="${d.phoneAlt}" loading="lazy">
             </div>`;
        const rows = d.sim.rows
          .map(([k, v, cls]) => `<div class="sim-row"><span>${k}</span><span class="${cls}">${v}</span></div>`)
          .join('');
        panelEl.innerHTML = `
          <div>
            <h3>${d.title}</h3>
            <p style="margin-top:0.35rem;color:var(--ink-2);font-size:0.95rem;">${d.summary}</p>
          </div>
          <div class="demo-dual">
            ${left}
            <div class="pair-connector" aria-hidden="true"><span class="pair-node"></span></div>
            <div class="demo-sim">
              <div class="sim-title">${d.sim.title}</div>
              ${rows}
            </div>
          </div>`;
      };

      tabsEl.innerHTML = demos
        .map(
          (d, i) =>
            `<button type="button" class="demo-tab" role="tab" aria-selected="${i === 0}" data-idx="${i}">
               <span class="idx">${String(i + 1).padStart(2, '0')}</span>
               <span>${d.title}</span>
             </button>`
        )
        .join('');
      tabsEl.querySelectorAll('.demo-tab').forEach((btn) => {
        btn.addEventListener('click', () => render(Number(btn.dataset.idx)));
      });
      render(0);
    }
  }

  // Docs live search
  const docSearch = document.getElementById('doc-search');
  if (docSearch) {
    const sections = [...document.querySelectorAll('.doc-section')];
    const links = [...document.querySelectorAll('.docs-nav a')];
    const empty = document.getElementById('doc-empty');
    const reset = document.getElementById('doc-reset');
    const apply = () => {
      const q = docSearch.value.trim().toLowerCase();
      let shown = 0;
      sections.forEach((sec) => {
        const hit = !q || sec.textContent.toLowerCase().includes(q);
        sec.hidden = !hit;
        if (hit) shown++;
        const link = links.find((a) => a.getAttribute('href') === `#${sec.id}`);
        if (link) link.hidden = !hit;
      });
      if (empty) empty.hidden = shown > 0;
    };
    docSearch.addEventListener('input', apply);
    reset?.addEventListener('click', () => {
      docSearch.value = '';
      apply();
      docSearch.focus();
    });

    // Active rail highlight on scroll
    if ('IntersectionObserver' in window) {
      const io = new IntersectionObserver(
        (entries) => {
          entries.forEach((e) => {
            if (e.isIntersecting) {
              links.forEach((a) => a.classList.toggle('active', a.getAttribute('href') === `#${e.target.id}`));
            }
          });
        },
        { rootMargin: '-20% 0px -65% 0px' }
      );
      sections.forEach((s) => io.observe(s));
      window.addEventListener('pagehide', () => io.disconnect(), { once: true });
    }
  }

  // Subtle opt-in scroll reveal (content visible by default without JS)
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches && 'IntersectionObserver' in window) {
    const targets = document.querySelectorAll('.reveal');
    const observer = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.remove('is-waiting');
            observer.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.08 }
    );
    targets.forEach((el) => {
      if (el.getBoundingClientRect().top > innerHeight) {
        el.classList.add('is-waiting');
        observer.observe(el);
      }
    });
    window.addEventListener('pagehide', () => observer.disconnect(), { once: true });
  }
})();
