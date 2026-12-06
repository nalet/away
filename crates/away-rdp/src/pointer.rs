//! The machine's pointer: the shape it gives the pointer as it moves over what it shows,
//! such as the arrows over the edge of a window that resize it, the bar over text, or the
//! hand over a link (MS-RDPBCGR 2.2.9.1.1.4). The client draws the pointer itself; the
//! machine says which shape, or that there is none.
//!
//! A shape comes as a mask of colours and a mask of one bit a pixel. Where the shape has
//! no alpha of its own, the second mask says which pixels are drawn: a pixel of it that
//! is set leaves the screen as it is where the colour is black, and inverts it where the
//! colour is white; an inverted pixel is drawn as a fine pattern of black and white,
//! which shows on every colour. A shape the machine sent once can be named again by its
//! place in a cache.

use crate::Error;

/// The most places of the cache the client keeps shapes in. The client says twenty when
/// it says what it can do; a machine that names a place beyond this is not believed.
pub const KEPT: usize = 32;
/// The largest shape the client takes, in pixels each way.
pub const LARGEST: u16 = 256;

const WRONG: Error = Error::NotRdp("the shape of the pointer is not built as one");

/// A shape of the pointer, as the client draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    /// The point of it that is where the pointer is: from its left edge, and its top.
    pub x: u16,
    /// The point's distance from the top edge.
    pub y: u16,
    /// How wide it is, in pixels.
    pub width: u16,
    /// How high.
    pub height: u16,
    /// Its pixels, row by row from the top: red, green, blue and alpha.
    pub pixels: Vec<u8>,
}

/// What the machine says of its pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pointer {
    /// There is none: the pointer is hidden.
    Hidden,
    /// The system's usual arrow.
    Usual,
    /// This shape.
    Shape(Shape),
}

/// The shapes the machine sent, by their places in the cache.
#[derive(Clone, Debug, Default)]
pub struct Kept {
    shapes: Vec<Option<Shape>>,
}

impl Kept {
    /// Reads an update of the pointer of the short kind, by its kind: what the pointer is
    /// from now on. Nothing for one that changes nothing of its shape, such as where it is,
    /// and for a shape of a kind of colours the client doesn't read: the pointer then stays
    /// as it was.
    pub fn read(&mut self, kind: u8, update: &[u8]) -> Result<Option<Pointer>, Error> {
        let number = |at: usize| update.get(at..at + 2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).ok_or(WRONG);
        Ok(match kind {
            0x5 => Some(Pointer::Hidden),
            0x6 => Some(Pointer::Usual),
            // a shape of 24 bits a pixel, or one that says its bits
            0x9 => self.keep(24, update)?,
            0xb => self.keep(number(0)?, update.get(2..).ok_or(WRONG)?)?,
            // one that was sent before, by its place
            0xa => {
                let place = usize::from(number(0)?);
                self.shapes.get(place).cloned().flatten().map(Pointer::Shape)
            }
            _ => None,
        })
    }

    /// Reads a shape and keeps it at the place it names.
    fn keep(&mut self, bits: u16, attribute: &[u8]) -> Result<Option<Pointer>, Error> {
        let number = |at: usize| attribute.get(at..at + 2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).ok_or(WRONG);
        let place = usize::from(number(0)?);
        if place >= KEPT {
            return Err(Error::NotRdp("the machine keeps a shape of the pointer at a place the client has not"));
        }
        let (x, y, width, height) = (number(2)?, number(4)?, number(6)?, number(8)?);
        let (and_length, xor_length) = (usize::from(number(10)?), usize::from(number(12)?));
        let colours = attribute.get(14..14 + xor_length).ok_or(WRONG)?;
        let mask = attribute.get(14 + xor_length..14 + xor_length + and_length).ok_or(WRONG)?;
        let Some(shape) = shape(bits, x, y, width, height, colours, mask) else { return Ok(None) };
        if self.shapes.len() <= place {
            self.shapes.resize(place + 1, None);
        }
        self.shapes[place] = Some(shape.clone());
        Ok(Some(Pointer::Shape(shape)))
    }
}

/// A shape from its masks. Nothing for one of no size, too large, of a kind of colours the
/// client doesn't read, or whose masks are shorter than its size.
fn shape(bits: u16, x: u16, y: u16, width: u16, height: u16, colours: &[u8], mask: &[u8]) -> Option<Shape> {
    if width == 0 || height == 0 || width > LARGEST || height > LARGEST || !matches!(bits, 1 | 16 | 24 | 32) {
        return None;
    }
    let (w, h) = (usize::from(width), usize::from(height));
    // each row is padded to two bytes; a shape of one bit a pixel is written from its top
    // row down, every other from its bottom row up
    let colour_row = (w * usize::from(bits)).div_ceil(16) * 2;
    let mask_row = w.div_ceil(16) * 2;
    if colours.len() < colour_row * h || (!mask.is_empty() && mask.len() < mask_row * h) {
        return None;
    }
    let row_of = |y: usize| if bits == 1 { y } else { h - 1 - y };
    let mut pixels = Vec::with_capacity(w * h * 4);
    let mut has_alpha = false;
    for y in 0..h {
        let row = &colours[row_of(y) * colour_row..][..colour_row];
        for x in 0..w {
            let rgba = match bits {
                32 => {
                    let p = &row[x * 4..x * 4 + 4];
                    has_alpha |= p[3] != 0;
                    [p[2], p[1], p[0], p[3]]
                }
                24 => {
                    let p = &row[x * 3..x * 3 + 3];
                    [p[2], p[1], p[0], 0xff]
                }
                16 => {
                    // five bits of red, six of green, five of blue
                    let v = u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]);
                    let scale = |value: u16, most: u32| ((u32::from(value) * 255 + most / 2) / most) as u8;
                    [scale(v >> 11, 31), scale((v >> 5) & 0x3f, 63), scale(v & 0x1f, 31), 0xff]
                }
                _ => {
                    let white = row[x / 8] & (0x80 >> (x % 8)) != 0;
                    let v = if white { 0xff } else { 0 };
                    [v, v, v, 0xff]
                }
            };
            pixels.extend(rgba);
        }
    }
    // where the shape says nothing of how much each pixel covers, its mask says which are drawn
    if !has_alpha && !mask.is_empty() {
        for y in 0..h {
            let row = &mask[row_of(y) * mask_row..][..mask_row];
            for x in 0..w {
                if row[x / 8] & (0x80 >> (x % 8)) == 0 {
                    continue;
                }
                let pixel = &mut pixels[(y * w + x) * 4..][..4];
                match [pixel[0], pixel[1], pixel[2]] {
                    // the screen as it is
                    [0, 0, 0] => pixel.copy_from_slice(&[0, 0, 0, 0]),
                    // the screen inverted: a fine pattern that shows on every colour
                    [0xff, 0xff, 0xff] => {
                        let v = if (x + y) % 2 == 0 { 0 } else { 0xff };
                        pixel.copy_from_slice(&[v, v, v, 0xff]);
                    }
                    _ => {}
                }
            }
        }
    }
    Some(Shape { x: x.min(width - 1), y: y.min(height - 1), width, height, pixels })
}

/// The machine's side of these updates, for the tests' stand-in for one.
#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in {
    /// A shape of 32 bits a pixel, with alpha, kept at this place: every pixel of this
    /// colour, its point where it is said. Its colours are written from the bottom row up.
    pub fn shape(place: u16, x: u16, y: u16, width: u16, height: u16, rgba: [u8; 4]) -> Vec<u8> {
        let (w, h) = (usize::from(width), usize::from(height));
        of_pixels(place, x, y, width, height, [rgba[2], rgba[1], rgba[0], rgba[3]].repeat(w * h))
    }

    /// The bar a desktop shows over text, of 32 bits a pixel with alpha, kept at this place:
    /// a stem with a crossbar at each end, seven pixels wide and sixteen high, in a picture
    /// of 16 by 16, its point in the middle of the stem.
    pub fn bar(place: u16, rgba: [u8; 4]) -> Vec<u8> {
        const SIZE: usize = 16;
        let mut colours = vec![0u8; SIZE * SIZE * 4];
        for (row, column) in (0..SIZE).flat_map(|row| (0..SIZE).map(move |column| (row, column))) {
            let drawn = if row == 0 || row == SIZE - 1 { (4..=10).contains(&column) } else { column == 7 };
            if drawn {
                // written from the bottom row up
                let at = ((SIZE - 1 - row) * SIZE + column) * 4;
                colours[at..at + 4].copy_from_slice(&[rgba[2], rgba[1], rgba[0], rgba[3]]);
            }
        }
        of_pixels(place, 7, 8, SIZE as u16, SIZE as u16, colours)
    }

    /// A shape of 32 bits a pixel of these colours, which say how much each pixel covers:
    /// its mask says nothing.
    fn of_pixels(place: u16, x: u16, y: u16, width: u16, height: u16, colours: Vec<u8>) -> Vec<u8> {
        let mask = vec![0u8; usize::from(width).div_ceil(16) * 2 * usize::from(height)];
        let mut update = 32u16.to_le_bytes().to_vec();
        for number in [place, x, y, width, height, mask.len() as u16, colours.len() as u16] {
            update.extend(number.to_le_bytes());
        }
        update.extend(colours);
        update.extend(mask);
        update
    }

    /// The shape kept at this place, named again.
    pub fn kept(place: u16) -> Vec<u8> {
        place.to_le_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_of_its_own_alpha_is_drawn_as_it_is_and_kept_to_be_named_again() {
        let mut kept = Kept::default();
        let update = stand_in::shape(3, 5, 7, 16, 16, [10, 20, 30, 200]);
        let Some(Pointer::Shape(shape)) = kept.read(0xb, &update).unwrap() else { panic!("a shape") };
        assert_eq!((shape.x, shape.y, shape.width, shape.height), (5, 7, 16, 16));
        assert_eq!(&shape.pixels[..4], &[10, 20, 30, 200]);
        assert_eq!(shape.pixels.len(), 16 * 16 * 4);
        // named again by its place, and a place that holds nothing changes nothing
        assert_eq!(kept.read(0xa, &stand_in::kept(3)).unwrap(), Some(Pointer::Shape(shape)));
        assert_eq!(kept.read(0xa, &stand_in::kept(4)).unwrap(), None);
        // hidden, the usual arrow, and where the pointer is, which says nothing of its shape
        assert_eq!(kept.read(0x5, &[]).unwrap(), Some(Pointer::Hidden));
        assert_eq!(kept.read(0x6, &[]).unwrap(), Some(Pointer::Usual));
        assert_eq!(kept.read(0x8, &[1, 0, 2, 0]).unwrap(), None);
        // a place beyond the cache, or a shape that is cut short, is wrong
        assert!(kept.read(0xb, &stand_in::shape(40, 0, 0, 16, 16, [0; 4])).is_err());
        assert!(kept.read(0xb, &update[..update.len() - 10]).is_err());
    }

    #[test]
    fn a_shape_of_one_bit_is_drawn_through_its_mask_from_the_top_row_down() {
        // two by two: black drawn, white drawn; black left out, white inverted
        let colours = [0b0100_0000, 0, 0b0100_0000, 0];
        let mask = [0b0000_0000, 0, 0b1100_0000, 0];
        let mut update = 1u16.to_le_bytes().to_vec();
        for number in [0u16, 1, 1, 2, 2, mask.len() as u16, colours.len() as u16] {
            update.extend(number.to_le_bytes());
        }
        update.extend(colours);
        update.extend(mask);
        let Some(Pointer::Shape(shape)) = Kept::default().read(0xb, &update).unwrap() else { panic!("a shape") };
        assert_eq!(
            shape.pixels,
            [[0, 0, 0, 0xff], [0xff, 0xff, 0xff, 0xff], [0, 0, 0, 0], [0, 0, 0, 0xff]].concat(),
            "the inverted pixel is the dark one of the pattern"
        );
    }

    #[test]
    fn a_shape_of_24_bits_is_written_from_the_bottom_row_up() {
        // one wide, two high: the first row written is the bottom one
        let colours = [1, 2, 3, 0, 4, 5, 6, 0];
        let mut update = Vec::new();
        for number in [0u16, 0, 0, 1, 2, 0, colours.len() as u16] {
            update.extend(number.to_le_bytes());
        }
        update.extend(colours);
        let Some(Pointer::Shape(shape)) = Kept::default().read(0x9, &update).unwrap() else { panic!("a shape") };
        assert_eq!(shape.pixels, [6, 5, 4, 0xff, 3, 2, 1, 0xff]);
        // a shape of colours the client doesn't read leaves the pointer as it was
        let mut eight = 8u16.to_le_bytes().to_vec();
        eight.extend(&update);
        assert_eq!(Kept::default().read(0xb, &eight).unwrap(), None);
    }
}
