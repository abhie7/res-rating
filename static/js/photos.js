// Picking, ordering and cropping photos on the edit page. Nothing leaves this device until Save.
// Pictures are drawn on canvases and never as blob: images, which the page's CSP forbids.
const KINDS = {
  // Same shape as the panel in panel.html.
  photos: { shapes: [['Card', 340 / 410], ['Square', 1], ['Free', 0]], size: 1200, quality: 0.8 },
  bills: { shapes: [['Free', 0]], size: 2000, quality: 0.75 },
};
const LIMIT = 10;
const WORKING_SIZE = 2800; // phones refuse canvases much above 16 megapixels

function draw(source, { x, y, w, h }, size) {
  const scale = Math.min(1, size / Math.max(w, h));
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(w * scale));
  canvas.height = Math.max(1, Math.round(h * scale));
  const pen = canvas.getContext('2d');
  pen.fillStyle = '#fff'; // JPEG has no transparency
  pen.fillRect(0, 0, canvas.width, canvas.height);
  pen.imageSmoothingQuality = 'high';
  pen.drawImage(source, x, y, w, h, 0, 0, canvas.width, canvas.height);
  return canvas;
}

async function open(blob) {
  let picture;
  try {
    picture = await createImageBitmap(blob);
  } catch {
    throw new Error("This browser can't read that photo. Try a JPEG or PNG.");
  }
  const canvas = draw(picture, { x: 0, y: 0, w: picture.width, h: picture.height }, WORKING_SIZE);
  picture.close();
  return canvas;
}

function rotated(canvas) {
  const out = document.createElement('canvas');
  out.width = canvas.height;
  out.height = canvas.width;
  const pen = out.getContext('2d');
  pen.translate(out.width, 0);
  pen.rotate(Math.PI / 2);
  pen.drawImage(canvas, 0, 0);
  return out;
}

/** Redrawing also drops the photo's metadata, such as where it was taken. */
async function encode(canvas, area, { size, quality }) {
  const blob = await new Promise((resolve) => draw(canvas, area, size).toBlob(resolve, 'image/jpeg', quality));
  if (!blob) throw new Error('The photo could not be prepared. Try a smaller one.');
  return new Uint8Array(await blob.arrayBuffer());
}

/** The largest centred area of a shape. 0 is any shape. */
function largest({ width, height }, shape) {
  const w = shape ? Math.min(width, height * shape) : width;
  const h = shape ? w / shape : height;
  return { x: (width - w) / 2, y: (height - h) / 2, w, h };
}

const clamp = (value, low, high) => Math.max(low, Math.min(high, value));

/** Shows the cropper. Resolves to `{ canvas, area }`, with `rest` set to skip the others, or null. */
function crop(canvas, kind, title, more) {
  const dialog = document.getElementById('cropper');
  const part = (name) => dialog.querySelector(`[data-${name}]`);
  const [stage, frame, shapes, use] = ['stage', 'frame', 'ratios', 'use'].map(part);
  let shape = kind.shapes[0][1];
  let area = largest(canvas, shape);
  let scale = 1;
  let left = 0;
  let top = 0;

  document.getElementById('crop-title').textContent = title;
  part('rest').hidden = !more;
  use.disabled = false;
  use.textContent = 'Use photo';

  function place() {
    frame.style.left = `${left + area.x * scale}px`;
    frame.style.top = `${top + area.y * scale}px`;
    frame.style.width = `${area.w * scale}px`;
    frame.style.height = `${area.h * scale}px`;
  }
  function fit() {
    scale = Math.min(stage.clientWidth / canvas.width, stage.clientHeight / canvas.height);
    left = (stage.clientWidth - canvas.width * scale) / 2;
    top = (stage.clientHeight - canvas.height * scale) / 2;
    canvas.style.cssText = `position:absolute;left:${left}px;top:${top}px;width:${canvas.width * scale}px;height:${canvas.height * scale}px`;
    place();
  }
  function show() {
    stage.querySelector('canvas')?.remove();
    stage.prepend(canvas);
    fit();
  }
  const move = (x, y) => {
    area.x = clamp(x, 0, canvas.width - area.w);
    area.y = clamp(y, 0, canvas.height - area.h);
    place();
  };
  /** Resizes towards a point, keeping the opposite corner where it is. */
  function resize(corner, x, y) {
    const west = corner.includes('w');
    const north = corner.includes('n');
    const fixedX = west ? area.x + area.w : area.x;
    const fixedY = north ? area.y + area.h : area.y;
    const roomX = west ? fixedX : canvas.width - fixedX;
    const roomY = north ? fixedY : canvas.height - fixedY;
    const least = Math.min(64 / scale, roomX, roomY);
    let w = clamp(west ? fixedX - x : x - fixedX, least, roomX);
    let h = clamp(north ? fixedY - y : y - fixedY, least, roomY);
    if (shape) {
      w = Math.min(Math.max(w, h * shape), roomX, roomY * shape);
      h = w / shape;
    }
    area = { x: west ? fixedX - w : fixedX, y: north ? fixedY - h : fixedY, w, h };
    place();
  }

  shapes.hidden = kind.shapes.length < 2;
  shapes.replaceChildren(
    ...kind.shapes.map(([name, value]) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'min-h-10 rounded-full px-4 font-medium text-dim aria-pressed:bg-white aria-pressed:text-black';
      button.textContent = name;
      button.ariaPressed = String(value === shape);
      button.onclick = () => {
        shape = value;
        for (const b of shapes.children) b.ariaPressed = String(b === button);
        if (shape) area = largest(canvas, shape);
        place();
      };
      return button;
    }),
  );
  part('rotate').onclick = () => {
    canvas = rotated(canvas);
    area = largest(canvas, shape);
    show();
  };

  let grip = null;
  frame.onpointerdown = (event) => {
    if (grip || event.button) return;
    frame.setPointerCapture(event.pointerId);
    const corner = event.target.closest('[data-corner]')?.dataset.corner;
    grip = { id: event.pointerId, corner, x: event.clientX, y: event.clientY, from: { ...area } };
  };
  frame.onpointermove = (event) => {
    if (event.pointerId !== grip?.id) return;
    const dx = (event.clientX - grip.x) / scale;
    const dy = (event.clientY - grip.y) / scale;
    const { corner, from } = grip;
    if (!corner) return move(from.x + dx, from.y + dy);
    area = { ...from };
    resize(corner, from.x + (corner.includes('w') ? 0 : from.w) + dx, from.y + (corner.includes('n') ? 0 : from.h) + dy);
  };
  frame.onpointerup = frame.onpointercancel = () => (grip = null);
  frame.onkeydown = (event) => {
    const step = 16 / scale;
    const [dx, dy] = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[event.key] ?? [0, 0];
    if (dx || dy) move(area.x + dx, area.y + dy);
    else if ('+='.includes(event.key)) resize('se', area.x + area.w + step, area.y + area.h + step);
    else if (event.key === '-') resize('se', area.x + area.w - step, area.y + area.h - step);
    else return;
    event.preventDefault();
  };

  if (!dialog.open) dialog.showModal();
  show();
  addEventListener('resize', fit);
  return new Promise((resolve) => {
    const done = (rest) => {
      use.disabled = true;
      use.textContent = 'Preparing…';
      resolve({ canvas, area, rest });
    };
    use.onclick = () => done(false);
    part('rest').onclick = () => done(true);
    part('skip').onclick = () => resolve(null);
    dialog.oncancel = (event) => {
      event.preventDefault(); // the caller closes it after the last photo
      resolve(null);
    };
    // Browsers may close it on a second Escape or back gesture whatever we say.
    dialog.onclose = () => resolve(null);
  }).finally(() => removeEventListener('resize', fit));
}

export function setUpPhotos({ form, base, store, say, uploaded }) {
  /** New photos by name. IndexedDB has a copy, in case the phone closes the page. */
  const fresh = new Map();
  const names = (kind) => form.elements[kind].value.split(',').filter(Boolean);

  async function set(kind, list) {
    form.elements[kind].value = list.join(',');
    form.elements[kind].dispatchEvent(new Event('input', { bubbles: true })); // keeps the draft
    await drawKind(kind);
  }

  async function keep(bytes) {
    const name = `${crypto.randomUUID()}.jpg`;
    fresh.set(name, bytes);
    await store('readwrite', (s) => s.put({ name, bytes }), 'photos').catch((error) => console.warn(error));
    return name;
  }

  async function add(kind, files) {
    const room = LIMIT - names(kind).length;
    say(files.length > room ? `Only ${LIMIT} fit here, so the last ${files.length - room} were left out.` : '');
    files = files.slice(0, Math.max(0, room));
    let rest = false;
    for (const [i, file] of files.entries()) {
      try {
        const canvas = await open(file);
        const count = files.length > 1 ? `Photo ${i + 1} of ${files.length}` : 'Crop photo';
        const picked = rest
          ? { canvas, area: largest(canvas, KINDS[kind].shapes[0][1]) }
          : await crop(canvas, KINDS[kind], count, i < files.length - 1);
        if (!picked) continue;
        rest ||= picked.rest;
        await set(kind, [...names(kind), await keep(await encode(picked.canvas, picked.area, KINDS[kind]))]);
      } catch (error) {
        console.warn(error);
        say(error.message);
      }
    }
  }

  async function again(kind, name) {
    try {
      const blob = fresh.has(name) ? new Blob([fresh.get(name)]) : await (await fetch(`${base}/assets/${name}`)).blob();
      const picked = await crop(await open(blob), KINDS[kind], 'Crop photo', false);
      if (!picked) return;
      const next = await keep(await encode(picked.canvas, picked.area, KINDS[kind]));
      await set(kind, names(kind).map((n) => (n === name ? next : n)));
    } catch (error) {
      console.warn(error);
      say(error.message);
    } finally {
      document.getElementById('cropper').close();
    }
  }

  async function thumbnail(name) {
    const look = 'aspect-[340/410] w-full rounded-lg object-cover';
    if (!fresh.has(name)) {
      const image = new Image();
      image.src = `${base}/assets/${name}`;
      image.alt = '';
      image.className = look;
      return image;
    }
    const picture = await createImageBitmap(new Blob([fresh.get(name)]));
    const canvas = draw(picture, { x: 0, y: 0, w: picture.width, h: picture.height }, 400);
    picture.close();
    canvas.className = look;
    return canvas;
  }

  function button(label, content, className, onclick) {
    const element = document.createElement('button');
    element.type = 'button';
    element.ariaLabel = label;
    element.className = `focus-visible:outline-2 focus-visible:outline-lemon ${className}`;
    element.append(content);
    element.onclick = onclick;
    return element;
  }

  async function drawKind(kind) {
    const list = names(kind);
    const small = 'min-h-11 flex-1 text-xl text-dim hover:text-white disabled:opacity-30';
    const swap = (i, j) => {
      const next = names(kind);
      [next[i], next[j]] = [next[j], next[i]];
      set(kind, next);
    };
    const rows = await Promise.all(
      list.map(async (name, i) => {
        const row = document.createElement('li');
        const controls = document.createElement('div');
        controls.className = 'flex';
        const earlier = button(`Move photo ${i + 1} earlier`, '←', small, () => swap(i, i - 1));
        const later = button(`Move photo ${i + 1} later`, '→', small, () => swap(i, i + 1));
        earlier.disabled = i === 0;
        later.disabled = i === list.length - 1;
        const remove = button(`Remove photo ${i + 1}`, '×', small, () => set(kind, names(kind).filter((n) => n !== name)));
        controls.append(...(list.length > 1 ? [earlier, remove, later] : [remove]));
        row.append(button(`Crop photo ${i + 1} again`, await thumbnail(name), 'block w-full rounded-lg', () => again(kind, name)), controls);
        return row;
      }),
    );
    form.querySelector(`[data-picker="${kind}"] ul`).replaceChildren(...rows);
  }

  for (const kind of Object.keys(KINDS)) {
    const input = form.querySelector(`[data-picker="${kind}"] [type="file"]`);
    input.addEventListener('change', async () => {
      const files = [...input.files];
      input.value = ''; // so the same photo can be picked again
      await add(kind, files);
      document.getElementById('cropper').close();
    });
  }

  return {
    /** Shows what the form's fields say, after they were filled in. */
    async draw() {
      for (const kind of Object.keys(KINDS)) {
        const found = [];
        for (const name of names(kind)) {
          if (!uploaded.has(name) && !fresh.has(name)) {
            const kept = await store('readonly', (s) => s.get(name), 'photos').catch(() => null);
            if (!kept) continue; // its pixels are gone, so there is nothing to save
            fresh.set(name, kept.bytes);
          }
          found.push(name);
        }
        form.elements[kind].value = found.join(',');
        await drawKind(kind);
      }
    },
    /** The new photos the form refers to. */
    files: () => Object.keys(KINDS).flatMap(names).filter((n) => fresh.has(n)).map((name) => ({ name, bytes: fresh.get(name) })),
  };
}
