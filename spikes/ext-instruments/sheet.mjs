// 4x2 contact sheet of the eight views a spike run wrote. Usage: node sheet.mjs <prefix> <out.png>
import sharp from '/Users/paulbakaus/code/pristine/node_modules/sharp/dist/index.cjs';
const [prefix, out] = process.argv.slice(2);
const views = ['guides', 'boxes', 'gaps', 'squint', 'gray', 'notan', 'weight', 'mirror'];
const W = 640, H = 450, LABEL = 28;
const tiles = await Promise.all(views.map(async (v, i) => {
  const img = await sharp(`${prefix}-${v}.png`).resize(W, H, { fit: 'cover', position: 'top' }).png().toBuffer();
  const label = Buffer.from(`<svg width="${W}" height="${LABEL}"><rect width="100%" height="100%" fill="#111"/><text x="10" y="19" font-family="Helvetica" font-size="15" fill="#fff">${v}</text></svg>`);
  return [
    { input: label, left: (i % 4) * W, top: Math.floor(i / 4) * (H + LABEL) },
    { input: img, left: (i % 4) * W, top: Math.floor(i / 4) * (H + LABEL) + LABEL },
  ];
}));
await sharp({ create: { width: W * 4, height: (H + LABEL) * 2, channels: 3, background: '#fff' } })
  .composite(tiles.flat()).png().toFile(out);
console.log(out);
