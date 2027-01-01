//! A mouse, a touchpad and a keyboard for test.sh: `hand FIFO` does what each line says,
//! as in `keys 1 44 1` with the kernel's type, code and value, or `wait 20`.
//! `hand FIFO DEVICE` has only the keyboard that is there.
#![cfg(target_os = "android")]

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Error, Write};
use std::os::fd::AsRawFd;
use std::time::Duration;

const KINDS: libc::c_int = 0x4004_5564;
const KEYS: libc::c_int = 0x4004_5565;
const MOVES: libc::c_int = 0x4004_5566;
const PROPERTIES: libc::c_int = 0x4004_556e;
const SETUP: libc::c_int = 0x405c_5503;
const AXIS: libc::c_int = 0x401c_5504;
const CREATE: libc::c_int = 0x5501;

const KEY: u16 = 1;
const MOVE: u16 = 2;
const PLACE: u16 = 3;

#[repr(C)]
struct Setup {
    ids: [u16; 4],
    name: [u8; 80],
    effects: u32,
}

#[repr(C)]
struct Axis {
    code: u16,
    value: i32,
    least: i32,
    most: i32,
    fuzz: i32,
    flat: i32,
    per_millimeter: i32,
}

fn done(code: libc::c_int) -> Result<(), Error> {
    if code < 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

fn device(
    name: &str,
    product: u16,
    keys: impl IntoIterator<Item = i32>,
    moves: &[i32],
    places: &[(u16, i32, i32)],
) -> Result<File, Error> {
    let device = File::options().write(true).open("/dev/uinput")?;
    let fd = device.as_raw_fd();
    let set = |what, value: i32| done(unsafe { libc::ioctl(fd, what, value) });
    set(KINDS, KEY.into())?;
    for key in keys {
        set(KEYS, key)?;
    }
    if !moves.is_empty() {
        set(KINDS, MOVE.into())?;
    }
    for code in moves {
        set(MOVES, *code)?;
    }
    if !places.is_empty() {
        set(KINDS, PLACE.into())?;
        set(PROPERTIES, 0)?;
        set(PROPERTIES, 2)?;
    }
    for &(code, most, per_millimeter) in places {
        let axis = Axis {
            code,
            value: 0,
            least: 0,
            most,
            fuzz: 0,
            flat: 0,
            per_millimeter,
        };
        done(unsafe { libc::ioctl(fd, AXIS, &raw const axis) })?;
    }
    let mut setup = Setup {
        ids: [3, 0x1234, product, 1],
        name: [0; 80],
        effects: 0,
    };
    setup.name[..name.len()].copy_from_slice(name.as_bytes());
    done(unsafe { libc::ioctl(fd, SETUP, &raw const setup) })?;
    done(unsafe { libc::ioctl(fd, CREATE) })?;
    Ok(device)
}

fn made() -> Result<HashMap<&'static str, File>, Error> {
    let pad = [
        (0, 2000, 20),
        (1, 1200, 20),
        (24, 255, 0),
        (47, 4, 0),
        (48, 255, 0),
        (53, 2000, 20),
        (54, 1200, 20),
        (57, 65535, 0),
        (58, 255, 0),
    ];
    let pressed = [272, 325, 330, 333, 334];
    Ok(HashMap::from([
        ("keys", device("Sample keys", 1, 1..=127, &[], &[])?),
        (
            "mouse",
            device("Sample mouse", 2, 272..=276, &[0, 1, 6, 8], &[])?,
        ),
        ("pad", device("Sample pad", 3, pressed, &[], &pad)?),
    ]))
}

fn main() -> Result<(), Error> {
    let mut words = std::env::args().skip(1);
    let lines = words.next().unwrap_or_default();
    let mut devices = match words.next() {
        Some(keys) => HashMap::from([("keys", File::options().write(true).open(keys)?)]),
        None => made()?,
    };
    println!("ready");
    // Held open for writing too, so that it never ends.
    let lines = File::options().read(true).write(true).open(lines)?;
    for line in BufReader::new(lines).lines() {
        let line = line?;
        let mut words = line.split_whitespace();
        let name = words.next().unwrap_or_default();
        let numbers: Vec<i32> = words.filter_map(|word| word.parse().ok()).collect();
        if name == "wait" {
            std::thread::sleep(Duration::from_millis(numbers[0] as u64));
        }
        let Some(device) = devices.get_mut(name) else {
            continue;
        };
        for event in numbers.chunks(3).chain([[0; 3].as_slice()]) {
            let mut bytes = [0; 24];
            bytes[16..18].copy_from_slice(&(event[0] as u16).to_ne_bytes());
            bytes[18..20].copy_from_slice(&(event[1] as u16).to_ne_bytes());
            bytes[20..24].copy_from_slice(&event[2].to_ne_bytes());
            device.write_all(&bytes)?;
        }
    }
    Ok(())
}
