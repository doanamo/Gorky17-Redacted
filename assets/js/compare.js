// Before/after sliders: the range input (also keyboard-driven) sets where the split sits, and a
// label is hidden once the split covers it (its side is too narrow to show the whole label).
// The labels' edges are measured only when the frame's size changes, so moving the split reads no
// layout and stays a compositor-only change (see .compare-before in site.css).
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
  }
}
