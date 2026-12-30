//! Writes a made-up journal to try the app with: `demo FOLDER DAYS`. With `--time` it also measures.

use brain::{Map, Vault};
use std::time::Instant;
use std::{env, fs};

const PLACES: [&str; 12] = ["Garden", "Book Club", "Kitchen Remodel", "Side Project", "Marathon", "Guitar", "Sourdough", "Lake House", "Budget", "Photography", "Spanish", "Workshop"];
const PEOPLE: [&str; 10] = ["@sam", "@nora", "@theo", "@june", "@alex", "@priya", "@max", "@ellen", "@ravi", "@coach"];
const TAGS: [&str; 8] = ["#idea", "#win", "#worry", "#dream", "#health", "#grateful", "#recipe", "#todo"];
const LINES: [&str; 16] = [
    "Spent the morning on [[{p}]] and finally got the tricky part done.",
    "Long talk with {w} about [[{p}]]. Left feeling lighter.",
    "{t} What if [[{p}]] and [[{q}]] were really the same thing?",
    "Rain all day. Stayed in and read.",
    "{w} called. We are meeting next week to look at [[{p}]].",
    "Slept badly, but coffee and a walk fixed most of it.",
    "{t} small step on [[{p}]] today. It counts.",
    "Dinner with {w} and {v}. Laughed until it hurt.",
    "Gave up on [[{p}]] by noon and worked on [[{q}]] instead.",
    "Note to self: stop buying things for [[{p}]].",
    "{v} had a good idea for [[{q}]]. Writing it down before I forget.",
    "Quiet evening. Lit a candle and did nothing at all.",
    "{t} the light through the window this morning.",
    "Ran into {w} at the market. They asked about [[{p}]].",
    "First cold day. Everything smells like leaves.",
    "Made a list for [[{q}]], then crossed half of it out.",
];

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let (Some(dir), Some(days)) = (args.first(), args.get(1).and_then(|d| d.parse::<u64>().ok())) else {
        eprintln!("usage: demo FOLDER DAYS [--time]");
        std::process::exit(2);
    };
    let mut seed: u64 = 7;
    let mut roll = move |below: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % below
    };
    fs::create_dir_all(format!("{dir}/days")).unwrap();
    fs::create_dir_all(format!("{dir}/pages")).unwrap();
    let today = chrono::Local::now().date_naive();
    for ago in 1..=days {
        if days < 2000 && roll(10) < 3 {
            continue;
        }
        // Interests drift, so the map changes over time.
        let season = ago / 40;
        let mut text = String::new();
        for _ in 0..2 + roll(4) {
            let mut pick = |list: &[&str], spread: u64| list[((season + roll(spread)) % list.len() as u64) as usize].to_string();
            let (p, q, w, v, t) = (pick(&PLACES, 4), pick(&PLACES, 5), pick(&PEOPLE, 4), pick(&PEOPLE, 5), pick(&TAGS, 5));
            let line = LINES[roll(16) as usize];
            text += &line.replace("{p}", &p).replace("{q}", &q).replace("{w}", &w).replace("{v}", &v).replace("{t}", &t);
            // A big test journal also gets a long tail of rare pages.
            if days >= 2000 && roll(4) == 0 {
                text += &format!(" See [[Topic {}]].", roll(2000));
            }
            text += "\n\n";
        }
        let day = today - chrono::Days::new(ago);
        fs::write(format!("{dir}/days/{day}.md"), text).unwrap();
    }
    fs::write(format!("{dir}/pages/Garden.md"), "# Plan\nTomatoes on the south wall this year. Ask @ellen for seeds.\nShares a budget with [[Kitchen Remodel]].\n").unwrap();

    if args.iter().any(|a| a == "--time") {
        let clock = |name: &str, times: u32, f: &mut dyn FnMut()| {
            let t = Instant::now();
            (0..times).for_each(|_| f());
            println!("{name}: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / times as f64);
        };
        let mut vault = Vault::default();
        clock("load every file", 1, &mut || vault = Vault::load(dir.as_ref()).0);
        println!("{} notes, {} topics", vault.notes.len(), vault.topics().len());
        clock("search a common word", 50, &mut || drop(std::hint::black_box(vault.search("coffee", 60))));
        clock("search three words", 50, &mut || drop(std::hint::black_box(vault.search("garden sam laughed", 60))));
        clock("search for nothing there", 50, &mut || drop(std::hint::black_box(vault.search("zebra", 60))));
        clock("update links after a key press", 200, &mut || vault.put("2026-12-28", "Typing about [[Garden]] with @sam and @nora #idea"));
        let mut map = Map::default();
        clock("build the map", 1, &mut || map.rebuild(&vault));
        clock("move the map one step", 100, &mut || map.step(1.0));
        let mut scene = brain::scene::Scene::default();
        clock("draw the map, 1180 by 800", 60, &mut || { scene.draw(&map, 1180, 800, 1.0, 0.016, false); });
        clock("draw the map, 2560 by 1440", 60, &mut || { scene.draw(&map, 2560, 1440, 1.0, 0.016, false); });
    }
}
