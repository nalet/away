// What the shape of a machine's pointer says of what is under it. A machine tells of no
// field that is written into: it gives its pointer a shape, and over text that can be
// written or selected that shape is a bar. The bar is told by its form: taller than it is
// wide, a stem with a crossbar at each end, and its point in the middle of it.
//
// The arrows that resize a window up and down are as tall and as narrow, and have their
// point in the middle too; their ends are tips, where the bar's are crossbars.

// Whether a picture of the pointer is the bar over text: its pixels row by row from the
// top, red, green, blue and alpha each, its size, and its point.
export function isTheBarOverText(pixels: Uint8ClampedArray, width: number, height: number, x: number, y: number): boolean {
  // how far each row reaches, from its first pixel that is drawn to its last: none is -1
  const rows = Array.from({ length: height }, (_, row) => {
    let [first, last] = [-1, -1];
    for (let column = 0; column < width; column++) {
      if ((pixels[(row * width + column) * 4 + 3] ?? 0) < 128) continue;
      if (first < 0) first = column;
      last = column;
    }
    return { first, last };
  });
  const drawn = rows.flatMap((reach, row) => (reach.first < 0 ? [] : [row]));
  const [top, bottom] = [drawn[0], drawn[drawn.length - 1]];
  if (top === undefined || bottom === undefined) return false;
  const left = Math.min(...drawn.map((row) => rows[row]!.first));
  const right = Math.max(...drawn.map((row) => rows[row]!.last));
  const [wide, high] = [right - left + 1, bottom - top + 1];
  const across = (row: number) => {
    const reach = rows[row];
    return !reach || reach.first < 0 ? 0 : reach.last - reach.first + 1;
  };
  // tall and narrow, its point in the middle of it, a crossbar at each end and a stem between
  return (
    high >= 12 &&
    high >= wide * 1.8 &&
    x >= left - 1 &&
    x <= right + 1 &&
    Math.abs(y - (top + bottom) / 2) <= high / 4 &&
    across(top) >= wide * 0.6 &&
    across(bottom) >= wide * 0.6 &&
    across(Math.round((top + bottom) / 2)) > 0 &&
    across(Math.round((top + bottom) / 2)) <= Math.max(3, wide / 3)
  );
}

// The same of a picture as the browser has it.
export function isThePictureTheBarOverText(picture: ImageBitmap, x: number, y: number): boolean {
  const read = document.createElement('canvas');
  read.width = picture.width;
  read.height = picture.height;
  const drawing = read.getContext('2d', { willReadFrequently: true });
  if (!drawing || picture.width === 0 || picture.height === 0) return false;
  drawing.drawImage(picture, 0, 0);
  return isTheBarOverText(drawing.getImageData(0, 0, picture.width, picture.height).data, picture.width, picture.height, x, y);
}
