// The title screen's motion. The moving part of the town (assets/img/city-live.svg) is fetched and
// put into the page as inline SVG, so that the page can pause it; where fetching is refused (the
// page opened from disk), it stays an image and keeps running. Every animation of the title screen
// pauses while the title screen is out of view or the tab is hidden, and goes on from where it
// stopped, so nothing jumps when the visitor comes back. (The ash canvas pauses itself.) The clouds
// start from a random point of their drift. It also fixes the title screen's height unit (--vh) and
// marks the header once it sticks.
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
    // --vh (site.css) in pixels, taken when the page opens. A phone's toolbar changes the window's
    // height on every scroll, so there it follows only a change of width; with a mouse, any resize.
    const coarse = matchMedia('(pointer: coarse)');
    let width = 0;
    const measure = () => {
      if (coarse.matches && innerWidth === width) return;
      width = innerWidth;
      title.style.setProperty('--vh', `${innerHeight / 100}px`);
    };
    measure();
    addEventListener('resize', measure);
    // The header sticks once the title screen has scrolled away.
    const header = document.querySelector('.top');
    let inView = true;
    const update = () => title.classList.toggle('paused', document.hidden || !inView);
    new IntersectionObserver(([entry]) => {
      inView = entry.isIntersecting;
      if (header) header.classList.toggle('stuck', !inView);
      update();
    }).observe(title);
    document.addEventListener('visibilitychange', update);
  }
}
