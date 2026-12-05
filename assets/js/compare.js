// Before/after sliders: the range input (also keyboard-driven) sets where the split sits.
{
  for (const frame of document.querySelectorAll('.compare-frame')) {
    const range = frame.querySelector('.compare-range');
    const set = () => frame.style.setProperty('--split', range.value + '%');
    range.addEventListener('input', set);
    set();
  }
}
