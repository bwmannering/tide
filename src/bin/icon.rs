//! Writes Tide's icon as a file for Windows: cargo run --bin icon -- tide.ico [BOX MOON BEHIND FRONT]

fn main() {
    let mut all = std::env::args().skip(1);
    let to = all.next().expect("where to write it");
    let colors: Vec<u32> = all.map(|c| u32::from_str_radix(&c, 16).expect("a color like 101d24")).collect();
    let dress = colors.try_into().unwrap_or(brain::badge::DEEP);
    std::fs::write(&to, brain::badge::file(dress, true)).expect("could not write it");
}
