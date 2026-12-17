//! Translate one closed tool action to a balanced set of events. No key or
//! pointer button is intentionally left down between calls.
use away_part::json::Json;
use away_wire::{Button, Did};

fn text(a: &Json) -> Option<&str> {
    a.text_of("text").filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
}
fn modifiers(a: &Json) -> Option<Vec<&str>> {
    let Some(m) = a.get("modifiers") else { return Some(vec![]) };
    let mut list = vec![];
    for item in m.list()? {
        let key = item.text()?;
        if !matches!(key, "Control" | "Shift" | "Alt" | "Meta") || list.contains(&key) {
            return None;
        }
        list.push(key);
    }
    Some(list)
}

pub(super) fn serial(args: &Json) -> Option<Vec<u8>> {
    let a = args.get("action")?;
    match a.text_of("type")? {
        "text" => Some(text(a)?.as_bytes().to_vec()),
        "key" => {
            let k = a.text_of("key")?;
            let mods = modifiers(a)?;
            if mods == ["Control"] && k.len() == 1 && k.as_bytes()[0].is_ascii_alphabetic() {
                return Some(vec![k.as_bytes()[0] & 31]);
            }
            if !mods.is_empty() {
                return None;
            }
            let bytes = match k {
                "Enter" | "Return" => "\r",
                "Tab" => "\t",
                "Escape" => "\x1b",
                "Backspace" => "\x7f",
                "Delete" => "\x1b[3~",
                "ArrowUp" => "\x1b[A",
                "ArrowDown" => "\x1b[B",
                "ArrowRight" => "\x1b[C",
                "ArrowLeft" => "\x1b[D",
                "Home" => "\x1b[H",
                "End" => "\x1b[F",
                "PageUp" => "\x1b[5~",
                "PageDown" => "\x1b[6~",
                "Space" => " ",
                _ if k.len() == 1 && k.as_bytes()[0].is_ascii_graphic() => k,
                _ => return None,
            };
            Some(bytes.as_bytes().to_vec())
        }
        _ => None,
    }
}

// Scan set 1 and the corresponding X keysym.
fn key(k: &str, down: bool, written: bool) -> Option<Did> {
    let (code, extended, sym) = match k {
        "Control" => (0x1d, false, 0xffe3),
        "Alt" => (0x38, false, 0xffe9),
        "Shift" => (0x2a, false, 0xffe1),
        "Meta" => (0x5b, true, 0xffeb),
        "Enter" | "Return" => (28, false, 0xff0d),
        "Tab" => (15, false, 0xff09),
        "Escape" => (1, false, 0xff1b),
        "Backspace" => (14, false, 0xff08),
        "Delete" => (83, true, 0xffff),
        "Space" | " " => (57, false, 32),
        "ArrowUp" => (72, true, 0xff52),
        "ArrowDown" => (80, true, 0xff54),
        "ArrowLeft" => (75, true, 0xff51),
        "ArrowRight" => (77, true, 0xff53),
        "Home" => (71, true, 0xff50),
        "End" => (79, true, 0xff57),
        "PageUp" => (73, true, 0xff55),
        "PageDown" => (81, true, 0xff56),
        "Insert" => (82, true, 0xff63),
        _ if k.starts_with('F') && k.len() > 1 => {
            let n = k[1..].parse::<u8>().ok().filter(|n| (1..=12).contains(n))?;
            (if n <= 10 { 58 + n } else { 76 + n }, false, 0xffbd + u32::from(n))
        }
        _ if k.len() == 1 => {
            let c = k.as_bytes()[0].to_ascii_lowercase();
            let (offset, index) =
                [(2, b"1234567890-=".as_slice()), (16, b"qwertyuiop[]"), (30, b"asdfghjkl;'"), (41, b"`"), (43, b"\\zxcvbnm,./")]
                    .iter()
                    .find_map(|(offset, row)| row.iter().position(|b| *b == c).map(|i| (*offset, i as u8)))?;
            (offset + index, false, u32::from(c))
        }
        _ => return None,
    };
    Some(if written { Did::Written { sym, down } } else { Did::Key { code, extended, down } })
}

pub(super) fn graphical(args: &Json, width: usize, height: usize, written: bool) -> Option<Vec<Did>> {
    let a = args.get("action")?;
    let mut result = vec![];
    match a.text_of("type")? {
        "text" => {
            let input = text(a)?;
            if written {
                for ch in input.chars() {
                    let sym = if ch as u32 <= 255 { ch as u32 } else { 0x01000000 | ch as u32 };
                    for down in [true, false] {
                        result.push(Did::Written { sym, down });
                    }
                }
            } else {
                for unit in input.encode_utf16() {
                    for down in [true, false] {
                        result.push(Did::Character { unit, down });
                    }
                }
            }
        }
        "key" => {
            let mut keys = modifiers(a)?;
            let k = a.text_of("key")?;
            if keys.contains(&k) {
                return None;
            }
            keys.push(k);
            for k in &keys {
                result.push(key(k, true, written)?);
            }
            for k in keys.iter().rev() {
                result.push(key(k, false, written)?);
            }
        }
        kind @ ("move" | "click" | "drag" | "scroll") => {
            let point = |x, y| {
                let coord = |k, bound| u16::try_from(a.get(k)?.count()?).ok().filter(|v| usize::from(*v) < bound);
                Some((coord(x, width)?, coord(y, height)?))
            };
            let (x, y) = point("x", "y")?;
            result.push(Did::Moved { x, y });
            if kind == "scroll" {
                let Json::Number(n) = a.get("delta")? else {
                    return None;
                };
                if n.fract() != 0.0 || *n == 0. || n.abs() > 1200. {
                    return None;
                }
                result.push(Did::Wheel { x, y, sideways: false, by: *n as i16 });
            } else if kind != "move" {
                let button = match a.text_of("button").unwrap_or("left") {
                    "left" => Button::Main,
                    "middle" => Button::Middle,
                    "right" => Button::Second,
                    _ => return None,
                };
                result.push(Did::Button { button, down: true, x, y });
                let (x, y) = if kind == "drag" {
                    let (x, y) = point("to_x", "to_y")?;
                    result.push(Did::Moved { x, y });
                    (x, y)
                } else {
                    (x, y)
                };
                result.push(Did::Button { button, down: false, x, y });
            }
        }
        _ => return None,
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(t: &str) -> Json {
        Json::object([("action", Json::read(t).unwrap())])
    }
    #[test]
    fn serial_text_never_implicitly_submits_or_sends_controls() {
        assert_eq!(serial(&args(r#"{"type":"text","text":"pwd"}"#)).unwrap(), b"pwd");
        assert_eq!(serial(&args(r#"{"type":"text","text":"pwd\r"}"#)), None);
        assert_eq!(serial(&args(r#"{"type":"key","key":"Enter"}"#)).unwrap(), b"\r");
        assert_eq!(serial(&args(r#"{"type":"key","key":"c","modifiers":["Control"]}"#)).unwrap(), [3]);
        assert_eq!(serial(&args(r#"{"type":"click","x":0,"y":0}"#)), None);
    }
    #[test]
    fn check_both_ends_before_pressing_a_button() {
        let drag = args(r#"{"type":"drag","x":1,"y":1,"to_x":4,"to_y":8}"#);
        assert!(graphical(&drag, 4, 10, false).is_none());
        assert!(matches!(
            graphical(&drag, 5, 10, false).unwrap().as_slice(),
            [_, Did::Button { down: true, .. }, _, Did::Button { down: false, x: 4, y: 8, .. }]
        ));
        let chord = args(r#"{"type":"key","key":"F12","modifiers":["Alt"]}"#);
        assert!(matches!(
            graphical(&chord, 4, 5, false).unwrap().as_slice(),
            [Did::Key { code: 56, down: true, .. }, Did::Key { code: 88, down: true, .. }, _, Did::Key { code: 56, down: false, .. }]
        ));
    }
}
