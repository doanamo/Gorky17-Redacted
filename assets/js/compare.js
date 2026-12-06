// Before/after sliders: the range input (also keyboard-driven) sets where the split sits, and a
// label is hidden once the split covers it (its side is too narrow to show the whole label).
{
  for (const frame of document.querySelectorAll('.compare-frame')) {
    const range = frame.querySelector('.compare-range');
    const before = frame.querySelector('.tag-before');
    const after = frame.querySelector('.tag-after');
    const set = () => {
      frame.style.setProperty('--split', range.value + '%');
      const split = frame.clientWidth * range.value / 100;
      before.classList.toggle('tag-hidden', split < before.offsetLeft + before.offsetWidth);
      after.classList.toggle('tag-hidden', split > after.offsetLeft);
    };
    range.addEventListener('input', set);
    new ResizeObserver(set).observe(frame);
  }
}
