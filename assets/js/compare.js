// Before/after sliders: the range input (also keyboard-driven) sets where the split sits, and a
// label is hidden once the split covers it (its side is too narrow to show the whole label).
// The labels' edges are measured only when the frame's size changes, so moving the split reads no
// layout and stays a compositor-only change (see .compare-before in site.css).
// A slider with several .compare-pair blocks gets a row of numbered buttons under its frame to
// choose the pair shown; the split stays where it is, and the figcaption shows the pair's <span>.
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
    const show = (index) => {
      pairs.forEach((pair, i) => pair.setAttribute('aria-hidden', i !== index));
      buttons.forEach((button, i) => button.setAttribute('aria-pressed', i === index));
      captions.forEach((caption, i) => caption.hidden = i !== index);
    };
    frame.after(pick);
    show(0);
  }
}
