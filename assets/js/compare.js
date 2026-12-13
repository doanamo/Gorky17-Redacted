// Before/after sliders: the range input (also keyboard-driven) sets where the split sits, and a
// label is hidden once the split covers it (its side is too narrow to show the whole label).
// The labels' edges are measured only when the frame's size changes, so moving the split reads no
// layout and stays a compositor-only change (see .compare-before in site.css).
// A slider with several .compare-pair blocks gets a row of numbered buttons under its frame to
// choose the pair shown; the split stays where it is, and the figcaption shows the pair's <span>.
// With data-cycle on its figure it also gets a "Cycle automatically" box (on unless the visitor
// asks for reduced motion): the next pair fades in every 4 seconds, from when the whole frame is in
// view below the sticky header (or fills the view, if it is taller) until it is off screen again,
// and until the visitor touches the slider or a button, which turns the box off.
{
  for (const frame of document.querySelectorAll('.compare-frame')) {
    const range = frame.querySelector('.compare-range');
    const before = frame.querySelector('.tag-before');
    const after = frame.querySelector('.tag-after');
    let beforeEnd = 0, afterStart = 100;
    const set = () => {
      const value = Number(range.value);
      frame.style.setProperty('--split', value + '%');
      before.classList.toggle('tag-hidden', value < beforeEnd);
      after.classList.toggle('tag-hidden', value > afterStart);
    };
    const measure = () => {
      const width = frame.clientWidth || 1;
      beforeEnd = (before.offsetLeft + before.offsetWidth) / width * 100;
      afterStart = after.offsetLeft / width * 100;
      set();
    };
    range.addEventListener('input', set);
    new ResizeObserver(measure).observe(frame);

    const pairs = [...frame.querySelectorAll(':scope > .compare-pair')];
    if (pairs.length < 2) continue;
    const captions = [...(frame.parentElement.querySelector('figcaption')?.children ?? [])];
    const pick = document.createElement('div');
    pick.className = 'compare-pick';
    pick.setAttribute('role', 'group');
    pick.setAttribute('aria-label', 'Choose the comparison');
    const buttons = pairs.map((_, i) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = i + 1;
      button.setAttribute('aria-label', `Comparison ${i + 1} of ${pairs.length}`);
      button.addEventListener('click', () => show(i));
      pick.append(button);
      return button;
    });
    let current = 0;
    const show = (index) => {
      current = index;
      pairs.forEach((pair, i) => pair.setAttribute('aria-hidden', i !== index));
      buttons.forEach((button, i) => button.setAttribute('aria-pressed', i === index));
      captions.forEach((caption, i) => caption.hidden = i !== index);
    };
    frame.after(pick);
    show(0);

    if (!frame.closest('[data-cycle]')) continue;
    const label = document.createElement('label');
    label.className = 'compare-cycle';
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.checked = !matchMedia('(prefers-reduced-motion: reduce)').matches;
    label.append(box, 'Cycle automatically');
    pick.append(label);
    let timer = 0, onScreen = false;
    // The 4 seconds start again whenever the slider comes back on screen or the tab is shown again.
    const schedule = () => {
      clearInterval(timer);
      if (box.checked && onScreen && !document.hidden)
        timer = setInterval(() => show((current + 1) % pairs.length), 4000);
    };
    const stop = () => {
      box.checked = false;
      schedule();
    };
    box.addEventListener('change', schedule);
    frame.addEventListener('pointerdown', stop);
    range.addEventListener('keydown', stop);
    range.addEventListener('input', stop);
    for (const button of buttons) button.addEventListener('click', stop);
    document.addEventListener('visibilitychange', schedule);
    // Many thresholds, so that a frame taller than the view also reports when it fills the view.
    const header = document.querySelector('.top')?.offsetHeight ?? 0;
    new IntersectionObserver(([entry]) => {
      const seen = entry.intersectionRect.height, was = onScreen;
      if (!entry.isIntersecting) onScreen = false;
      else if (seen >= entry.boundingClientRect.height - 1 || seen >= entry.rootBounds.height - 1) onScreen = true;
      if (onScreen !== was) schedule();
    }, {
      rootMargin: `-${header}px 0px 0px 0px`,
      threshold: Array.from({ length: 21 }, (_, i) => i / 20),
    }).observe(frame);
  }
}
