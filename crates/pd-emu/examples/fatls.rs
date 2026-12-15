fn main() {
    let f = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    match pd_emu::circuitpy::find(&f) {
        Some(r) => println!("CIRCUITPY at flash+{:#x}, {} KiB", r.offset, r.len / 1024),
        None => println!("no CIRCUITPY"),
    }
    for p in pd_emu::circuitpy::list(&f).unwrap_or_default() { println!("  {p}"); }
}
