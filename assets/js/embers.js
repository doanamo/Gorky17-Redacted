// Ash and a few embers in the air over the title screen (the .backdrop-embers canvas, as big as the
// window). Most of it is ash: pale flakes that sink slowly and drift with the wind, each fading in
// and out. A few embers still rise from the town. Each has a depth: near ones are bigger, brighter
// and faster, far ones small and dim. They are drawn from small pre-rendered sprites (no
// per-particle gradients or shadows), capped in number, at most 1.5 canvas pixels per CSS pixel.
// Size, speed and number follow the window's height, not CSS pixels, so zooming the page leaves
// them as they are. They are drawn at most 30 times a second, and run only while the tab is
// visible and the title screen is in view, and
// not at all for visitors who ask for reduced motion.
{
  const canvas = document.querySelector('.backdrop-embers');
  const reduce = matchMedia('(prefers-reduced-motion: reduce)');
  if (canvas && !reduce.matches) {
    const context = canvas.getContext('2d');
    const sprite = (core, mid, edge) => {
      const s = document.createElement('canvas');
      s.width = s.height = 32;
      const c = s.getContext('2d');
      const g = c.createRadialGradient(16, 16, 0, 16, 16, 16);
      g.addColorStop(0, core); g.addColorStop(0.18, mid); g.addColorStop(0.45, edge); g.addColorStop(1, edge.replace(/[\d.]+\)$/, '0)'));
      c.fillStyle = g; c.fillRect(0, 0, 32, 32);
      return s;
    };
    const sprites = {
      hot: sprite('rgba(255,250,220,1)', 'rgba(255,200,110,.9)', 'rgba(255,110,30,.25)'),
      warm: sprite('rgba(255,210,130,1)', 'rgba(255,140,50,.8)', 'rgba(230,80,20,.2)'),
      dim: sprite('rgba(255,150,70,.9)', 'rgba(220,80,30,.55)', 'rgba(180,50,20,.12)'),
      ash: sprite('rgba(200,206,190,.9)', 'rgba(170,178,162,.5)', 'rgba(150,158,145,.1)'),
    };
    const embers = [];
    let width = 0, height = 0, unit = 1, frame = 0, last = 0, time = 0;

    const resize = () => {
      const scale = Math.min(devicePixelRatio || 1, 1.5);
      width = canvas.clientWidth;
      height = canvas.clientHeight;
      unit = height / 900;                      // one "pixel" of a 900-pixel-high window
      canvas.width = Math.round(width * scale);
      canvas.height = Math.round(height * scale);
      context.setTransform(scale, 0, 0, scale, 0, 0);
    };
    const count = () => Math.round(Math.min(84, 49 * width / height));   // thin, not a snowfall
    const spawn = (anywhere) => {
      const depth = 0.3 + Math.random() * 0.7;
      if (Math.random() < 0.72) {   // the rest are embers
        return {
          ash: true, depth, image: sprites.ash,
          x: Math.random() * width, y: height * (0.1 + Math.random() * 0.85),
          size: 3.2 * depth * (0.6 + Math.random() * 0.8),
          speed: -9 * depth * (0.5 + Math.random()),             // sinking
          drift: (Math.random() - 0.5) * 8,
          phase: Math.random() * Math.PI * 2,
          wobble: 0.3 + Math.random() * 0.7,
          life: 9 + Math.random() * 12,
          age: anywhere ? Math.random() * 9 : 0,
        };
      }
      const hot = Math.random() < 0.03;
      return {
        ash: false,
        x: Math.random() * width,
        y: anywhere ? height * (0.25 + Math.random() * 0.75) : height + 20 * unit,
        depth, hot,
        image: hot ? sprites.hot : depth > 0.65 ? sprites.warm : sprites.dim,
        size: (hot ? 10 : 7.5) * depth * (0.7 + Math.random() * 0.6),
        speed: (hot ? 60 : 22) * depth * (0.7 + Math.random() * 0.6),
        drift: (Math.random() - 0.5) * 20,
        phase: Math.random() * Math.PI * 2,
        wobble: 0.8 + Math.random() * 1.6,
        reach: 0.25 + Math.random() * 0.4,      // fades out by this share of the window's height
        trail: [],
      };
    };

    const step = (now) => {
      // At most 30 frames a second, whatever the display's rate: plenty for slow ash, half the work.
      if (last && now - last < 1000 / 30 - 2) { frame = requestAnimationFrame(step); return; }
      const dt = Math.min((now - (last || now)) / 1000, 0.05);
      last = now;
      time += dt;
      const wind = Math.sin(time * 0.13) * 14 + Math.sin(time * 0.31) * 6;   // a slow gusting breeze
      while (embers.length < count()) embers.push(spawn(true));
      context.clearRect(0, 0, width, height);
      context.globalCompositeOperation = 'lighter';
      for (const e of embers) {
        if (e.ash) {
          e.age += dt;
          e.y -= e.speed * unit * dt;
          e.x += (e.drift + wind * 1.6 * e.depth + Math.sin(time * e.wobble + e.phase) * 7) * unit * dt;
          if (e.age > e.life || e.x < -30 || e.x > width + 30) { Object.assign(e, { hot: false, trail: null }, spawn(false)); continue; }
          const size = e.size * unit * 2;
          context.globalAlpha = Math.sin(Math.PI * e.age / e.life) * (0.2 + 0.45 * e.depth);
          context.drawImage(e.image, e.x - size / 2, e.y - size / 2, size, size);
          continue;
        }
        if (e.hot) { e.trail.push(e.x, e.y); if (e.trail.length > 8) e.trail.splice(0, 2); }
        e.y -= e.speed * unit * dt;
        e.x += (e.drift + wind * e.depth + Math.sin(time * e.wobble + e.phase) * 18) * unit * dt;
        const risen = 1 - e.y / height;
        if (risen > e.reach || e.x < -30 || e.x > width + 30) { Object.assign(e, { ash: false }, spawn(false)); continue; }
        // fade in near the bottom, out towards its reach, and twinkle
        const fade = Math.min(1, risen * 8, (1 - risen / e.reach) * 1.8) * (0.75 + 0.25 * Math.sin(time * 9 + e.phase));
        const size = e.size * unit * 2;
        context.globalAlpha = Math.max(0, fade) * (0.5 + 0.5 * e.depth);
        context.drawImage(e.image, e.x - size / 2, e.y - size / 2, size, size);
        for (let i = 0; i < e.trail.length; i += 2) {
          const k = (i + 2) / (e.trail.length + 2);
          const s = size * k * 0.8;
          context.globalAlpha = Math.max(0, fade) * k * 0.5;
          context.drawImage(e.image, e.trail[i] - s / 2, e.trail[i + 1] - s / 2, s, s);
        }
      }
      context.globalAlpha = 1;
      frame = requestAnimationFrame(step);
    };
    let inView = true;
    const run = () => {
      const on = !document.hidden && inView;
      if (on && !frame) { last = 0; frame = requestAnimationFrame(step); }
      if (!on && frame) { cancelAnimationFrame(frame); frame = 0; }
    };

    new ResizeObserver(() => { resize(); run(); }).observe(canvas);
    new IntersectionObserver(([entry]) => { inView = entry.isIntersecting; run(); }).observe(canvas);
    document.addEventListener('visibilitychange', run);
  }
}
