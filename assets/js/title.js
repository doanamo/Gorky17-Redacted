// The title screen's motion. The moving part of the town (assets/img/city-live.svg) is fetched and
// put into the page as inline SVG, so that the page can pause it; where fetching is refused (the
// page opened from disk), it stays an image and keeps running. Every animation of the title screen
// pauses while the title screen is out of view or the tab is hidden, and goes on from where it
// stopped, so nothing jumps when the visitor comes back. (The ash canvas pauses itself.) The clouds
// start from a random point of their drift.
{
  const title = document.querySelector('.title');
  const img = title && title.querySelector('img.backdrop-city[src*="city-live"]');
  if (img) {
    fetch(img.src).then(r => r.ok ? r.text() : Promise.reject(r.status)).then(text => {
      const svg = new DOMParser().parseFromString(text, 'image/svg+xml').documentElement;
      if (svg.nodeName !== 'svg') return;
      svg.setAttribute('class', img.className);
      svg.setAttribute('aria-hidden', 'true');
      img.replaceWith(document.importNode(svg, true));
    }).catch(() => {});
  }
  if (title) {
    // The clouds start from a different place on every visit.
    for (const cloud of title.querySelectorAll('.backdrop-clouds i')) {
      cloud.style.animationDelay = `-${Math.random() * parseFloat(getComputedStyle(cloud).animationDuration)}s`;
    }
    let inView = true;
    const update = () => title.classList.toggle('paused', document.hidden || !inView);
    new IntersectionObserver(([entry]) => { inView = entry.isIntersecting; update(); }).observe(title);
    document.addEventListener('visibilitychange', update);
  }
}
