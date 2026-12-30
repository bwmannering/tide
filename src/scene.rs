//! Draws the map in 3D, pixel by pixel, with no graphics library: a camera, lit balls, lines and names.

use crate::{kind_of, Kind, Map};
use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;


/// What the map is painted with, as red, green and blue from 0 to 255.
#[derive(Clone, Copy, Default)]
pub struct Colors {
    pub back: [f32; 3],
    pub ink: [f32; 3],
    pub lit: [f32; 3],
    pub line: [f32; 3],
    pub page: [f32; 3],
    pub person: [f32; 3],
    pub tag: [f32; 3],
}

/// The view: where the camera is, what the pointer is doing, and the finished picture.
pub struct Scene {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    /// One in 3D, zero when flat, and between the two while it folds.
    depth: f32,
    /// Where a flat map has been dragged to, in points.
    pan: (f32, f32),
    scale: f32,
    /// How far the crowd of dots spreads from the middle, eased so the view does not jump.
    reach: f32,
    pointer: Option<(f32, f32)>,
    drag: Option<(f32, f32)>,
    moved: f32,
    /// The dot being carried.
    grab: Option<usize>,
    /// How far the hand turned the map since the last picture, and the speed that leaves it with:
    /// turns a second in 3D, points a second when flat.
    pull: (f32, f32),
    spin: (f32, f32),
    /// The slow turning, which goes the way it was last thrown.
    idle_spin: f32,
    way: f32,
    /// Where the zoom is heading, and around which point.
    zoom_to: f32,
    aim: (f32, f32),
    /// Rings on the water: where, and how many seconds old.
    ripples: Vec<(f32, f32, f32)>,
    /// Seconds, for the gentle floating.
    clock: f32,
    float: f32,
    /// The camera's sines and cosines, its lens and its middle, to get from the screen back to the map.
    camera: [f32; 7],
    /// Seconds until the slow turning starts again.
    rest: f32,
    /// Seconds since anyone touched the map. It comes to a stop in time, and then costs nothing.
    quiet: f32,
    over: Option<usize>,
    /// The dot last pointed at, and how far the rest have stepped back for it.
    lead: Option<usize>,
    focus: f32,
    /// How visible each name is. They fade in and out instead of blinking.
    shown: Vec<f32>,
    fading: bool,
    /// The empty picture: a soft light in the middle that ends before the edges.
    backdrop: Vec<u8>,
    /// What to paint, in order, each with its top and bottom.
    shapes: Vec<(f32, f32, Shape)>,
    spots: Vec<Spot>,
    font: Font,
    colors: Colors,
    /// Size of names, in points.
    size: f32,
    letters: HashMap<(char, u32), (Metrics, Vec<u8>)>,
    /// Finished names by size, at each place within a pixel they have sat at.
    words: HashMap<(String, u32), HashMap<(i32, i32), Word>>,
    /// Whether names are drawn on the red, green and blue parts of each pixel, as Windows does with ClearType.
    pub stripes: bool,
    last: Option<[u32; 12]>,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    /// The part drawn on now and the part to send: left, top, right, bottom.
    drawn: [usize; 4],
    changed: [usize; 4],
    /// What the screen holds, and how many pictures it was sent.
    sent: Vec<u8>,
    turn: u32,
}

/// A name as a picture, placed from where its text starts: for each pixel, how much letter
/// on its red, green and blue, and how much edge.
struct Word {
    left: i32,
    top: i32,
    width: usize,
    pixels: Vec<[u8; 4]>,
}

/// Places within a pixel, each way, that a name can sit at. Its three colored parts are two of them each.
const FINE: i32 = 6;

/// A dot as the camera sees it.
#[derive(Clone, Copy, Default)]
struct Spot {
    x: f32,
    y: f32,
    /// Distance from the camera; zero or less is behind it.
    deep: f32,
    r: f32,
    glow: f32,
    /// One up close, falling with distance.
    clear: f32,
}

impl Default for Scene {
    fn default() -> Scene {
        Scene {
            yaw: 0.6,
            pitch: 0.35,
            zoom: 1.0,
            depth: -1.0,
            pan: (0.0, 0.0),
            scale: 1.0,
            reach: 0.0,
            pointer: None,
            drag: None,
            moved: 0.0,
            grab: None,
            pull: (0.0, 0.0),
            spin: (0.0, 0.0),
            idle_spin: 0.0,
            way: 1.0,
            zoom_to: 1.0,
            aim: (0.0, 0.0),
            ripples: Vec::new(),
            clock: 0.0,
            float: 0.0,
            camera: [0.0; 7],
            rest: 0.0,
            quiet: 0.0,
            over: None,
            lead: None,
            focus: 0.0,
            shown: Vec::new(),
            fading: false,
            backdrop: Vec::new(),
            shapes: Vec::new(),
            spots: Vec::new(),
            font: Font::from_bytes(include_bytes!("../fonts/Literata.ttf") as &[u8], FontSettings::default()).expect("the built-in font is readable"),
            size: 14.0,
            drawn: [0; 4],
            changed: [0; 4],
            sent: Vec::new(),
            turn: 0,
            colors: Colors::default(),
            letters: HashMap::new(),
            words: HashMap::new(),
            stripes: false,
            last: None,
            width: 0,
            height: 0,
            pixels: Vec::new(),
        }
    }
}

impl Scene {
    /// Starts over, for a screen that holds nothing yet.
    pub fn forget(&mut self) {
        self.quiet = 0.0;
        self.last = None;
        self.pixels.clear();
    }

    /// What the screen needs to show the new picture. First eight numbers: which picture this is, its width and height,
    /// the box that changed as left, top, width and height, and how many runs of pixels follow. Each run is where it
    /// starts, how long it is, and its pixels. Most of a moving map stays as it was, and is left out.
    pub fn patch(&mut self, drew: bool) -> Vec<u8> {
        const STEP: usize = 16;
        let (w, [x0, y0, x1, y1]) = (self.width, if drew { self.changed } else { [0; 4] });
        self.sent.resize(self.pixels.len(), 0);
        let (mut runs, mut spot, mut out) = (0, [usize::MAX, usize::MAX, 0, 0], vec![0; 32]);
        for y in y0..y1 {
            let mut x = x0;
            while x < x1 {
                let start = x;
                while x < x1 {
                    let part = (y * w + x) * 4..(y * w + (x + STEP).min(x1)) * 4;
                    if self.pixels[part.clone()] == self.sent[part] {
                        break;
                    }
                    x = (x + STEP).min(x1);
                }
                if x == start {
                    x = (x + STEP).min(x1);
                    continue;
                }
                let run = (y * w + start) * 4..(y * w + x) * 4;
                out.extend(((y * w + start) as u32).to_le_bytes());
                out.extend(((x - start) as u32).to_le_bytes());
                out.extend(&self.pixels[run.clone()]);
                self.sent[run.clone()].copy_from_slice(&self.pixels[run]);
                spot = [spot[0].min(start), spot[1].min(y), spot[2].max(x), spot[3].max(y + 1)];
                runs += 1;
            }
        }
        if runs == 0 {
            spot = [0; 4];
        }
        let head = [self.turn as usize, w, self.height, spot[0], spot[1], spot[2] - spot[0], spot[3] - spot[1], runs];
        for (to, n) in out.chunks_exact_mut(4).zip(head) {
            to.copy_from_slice(&(n as u32).to_le_bytes());
        }
        self.turn = self.turn.wrapping_add(1);
        out
    }

    fn mark(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        let (w, h) = (self.width, self.height);
        let new = [(x0.max(0.0) as usize).min(w), (y0.max(0.0) as usize).min(h), (x1.max(0.0) as usize + 1).min(w), (y1.max(0.0) as usize + 1).min(h)];
        self.drawn = join(self.drawn, new);
    }

    pub fn set_colors(&mut self, colors: Colors) {
        self.colors = colors;
        self.forget();
    }

    /// Writes names in another typeface. One that cannot be read changes nothing.
    pub fn set_font(&mut self, file: &[u8], size: f32) {
        self.size = size;
        if let Ok(font) = Font::from_bytes(file, FontSettings::default()) {
            self.font = font;
            self.letters.clear();
            self.words.clear();
            self.last = None;
        }
    }

    pub fn press(&mut self, x: f32, y: f32) {
        self.quiet = 0.0;
        self.drag = Some((x, y));
        self.moved = 0.0;
        self.grab = self.over;
        self.spin = (0.0, 0.0);
    }

    /// `held` is whether a button is down, so a release outside the window is noticed.
    pub fn point(&mut self, x: f32, y: f32, held: bool) {
        self.quiet = 0.0;
        if !held {
            self.drag = None;
            self.grab = None;
        }
        if let Some((fx, fy)) = self.drag {
            if self.grab.is_none() {
                self.pull = (self.pull.0 + x - fx, self.pull.1 + y - fy);
            }
            self.moved += (x - fx).abs() + (y - fy).abs();
            self.drag = Some((x, y));
            self.rest = 4.0;
        }
        self.pointer = Some((x, y));
    }

    /// Lets go. A press that did not drag returns the dot under it, and on open water it makes a ripple.
    pub fn release(&mut self) -> Option<usize> {
        let at = self.drag.take();
        self.quiet = 0.0;
        self.rest = 4.0;
        let grabbed = self.grab.take();
        let (x, y) = at.filter(|_| self.moved < 5.0)?;
        if self.over.is_none() && grabbed.is_none() {
            self.ripples.push((x, y, 0.0));
        }
        self.over
    }

    /// What hands do to the dots: carrying one, and ripples shoving them as they pass.
    pub fn play(&mut self, map: &mut Map, seconds: f32) {
        let [ys, yc, ps, pc, lens, cx, cy] = self.camera;
        // A way across the screen, as a way through the map.
        let back = |x: f32, y: f32, z: f32| {
            let level = z * pc - y * ps;
            [x * yc - level * ys, y * pc + z * ps, x * ys + level * yc]
        };
        map.held = match (self.grab, self.pointer) {
            (Some(i), Some((x, y))) if self.moved >= 5.0 && i < map.dots.len() && self.spots.get(i).is_some_and(|s| s.deep > 0.0) => {
                let d = &map.dots[i];
                let deep = (d.y * ps + (d.z * yc - d.x * ys) * pc, self.spots[i].deep);
                let k = deep.1 / lens;
                Some((i, back((x * self.scale - cx) * k, (y * self.scale - cy) * k, deep.0)))
            }
            _ => None,
        };
        for (x, y, age) in &mut self.ripples {
            let (was, now) = (*age * RIPPLE, (*age + seconds) * RIPPLE);
            *age += seconds;
            for i in 0..map.dots.len().min(self.spots.len()) {
                let s = self.spots[i];
                let (dx, dy) = (s.x / self.scale - *x, s.y / self.scale - *y);
                let far = dx.hypot(dy).max(1.0);
                if s.r > 0.0 && far >= was && far < now {
                    let push = 11.0 * (1.0 - far / (RIPPLE * RIPPLE_LIFE)).max(0.0);
                    map.nudge(i, back(dx / far * push, dy / far * push, push * 0.5));
                }
            }
        }
        self.ripples.retain(|r| r.2 < RIPPLE_LIFE);
    }

    /// Momentum: what was thrown keeps going and slows down, as if in water.
    fn drift(&mut self, seconds: f32, still: bool, flat: bool) {
        let turn = if flat { 1.0 } else { -0.007 };
        let pull = std::mem::take(&mut self.pull);
        let moved = (pull.0 * turn, pull.1 * if flat { 1.0 } else { 0.007 });
        let by = if self.drag.is_some() && self.grab.is_none() {
            if seconds > 0.0 {
                let top = if flat { 2500.0 } else { 9.0 };
                let mix = |old: f32, new: f32| (old * 0.6 + new / seconds * 0.4).clamp(-top, top);
                self.spin = (mix(self.spin.0, moved.0), mix(self.spin.1, moved.1));
            }
            moved
        } else {
            let slow = (-1.7 * seconds).exp();
            self.spin = (self.spin.0 * slow, self.spin.1 * slow);
            let least = if flat { 4.0 } else { 0.01 };
            if still || self.spin.0.hypot(self.spin.1) < least {
                self.spin = (0.0, 0.0);
            }
            (moved.0 + self.spin.0 * seconds, moved.1 + self.spin.1 * seconds)
        };
        if flat {
            self.pan = (self.pan.0 + by.0, self.pan.1 + by.1);
            if self.drag.is_none() {
                // Thrown out of sight, it glides back until some of it shows.
                let (w, h, crowd) = (self.width as f32 / self.scale, self.height as f32 / self.scale, self.camera[4] / self.scale / (3.0 * self.zoom));
                let home = |p: f32, side: f32| p + (p.clamp(-side * 0.3 - crowd, side * 0.3 + crowd) - p) * (seconds * 5.0).min(1.0);
                self.pan = (home(self.pan.0, w), home(self.pan.1, h));
            }
        } else {
            self.yaw += by.0;
            self.pitch += by.1;
            if self.pitch.abs() > 1.4 {
                // Over the top it gives a little and comes back.
                self.pitch = self.pitch.clamp(-1.5, 1.5);
                self.spin.1 *= -0.35;
            }
            if self.spin.0.abs() > 0.3 {
                self.way = self.spin.0.signum();
            }
        }
        // Left alone, it turns and floats for a while and then sleeps.
        let awake = if still { 0.0 } else { ((15.0 - self.quiet) / 4.0).clamp(0.0, 1.0) };
        let turning = !flat && self.over.is_none() && self.drag.is_none() && self.rest == 0.0;
        let goal = if turning { 0.055 * self.way * awake } else { 0.0 };
        self.idle_spin += (goal - self.idle_spin) * (seconds * 2.5).min(1.0);
        if awake == 0.0 || self.idle_spin.abs() < 0.0005 && goal == 0.0 {
            self.idle_spin = 0.0;
        }
        self.yaw += self.idle_spin * seconds;
        self.float = awake;
        self.clock = (self.clock + seconds) % 1000.0;

        let old = self.zoom;
        self.zoom += (self.zoom_to - self.zoom) * if still { 1.0 } else { (seconds * 11.0).min(1.0) };
        if (self.zoom_to / self.zoom - 1.0).abs() < 0.001 {
            self.zoom = self.zoom_to;
        }
        if flat && self.zoom != old {
            // Flat maps grow around the pointer.
            let (x, y) = self.aim;
            let (cx, cy) = (self.width as f32 / self.scale / 2.0, self.height as f32 / self.scale / 2.0 - 32.0);
            let k = old / self.zoom;
            self.pan = (x - cx - (x - cx - self.pan.0) * k, y - cy - (y - cy - self.pan.1) * k);
        }
    }

    pub fn leave(&mut self) {
        self.pointer = None;
    }

    pub fn wheel(&mut self, down: bool) {
        self.quiet = 0.0;
        self.zoom_to = (self.zoom_to * if down { 1.12 } else { 1.0 / 1.12 }).clamp(0.12, 3.0);
        self.aim = self.pointer.unwrap_or(self.aim);
        self.rest = 4.0;
    }

    pub fn over(&self) -> Option<usize> {
        self.over
    }

    fn light(&mut self, width: usize, height: usize) {
        let c = self.colors;
        // Blue light turns gray on brown, so there it is lamplight.
        let light = if c.back[0] > c.back[2] { c.lit } else { c.tag };
        let glow = if c.back[0] > 128.0 { mix(c.back, [255.0; 3], 0.5) } else { mix(c.back, light, 0.13) };
        self.backdrop.clear();
        self.backdrop.reserve(width * height * 4);
        let mut noise = 1u32;
        for y in 0..height {
            for x in 0..width {
                let (dx, dy) = (x as f32 / width as f32 * 2.0 - 1.0, y as f32 / height as f32 * 2.0 - 0.92);
                let near = (1.0 - dx * dx - dy * dy).max(0.0);
                // A grain too fine to see keeps the slow change of color from showing steps.
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let grain = if near > 0.0 { (noise & 255) as f32 / 256.0 } else { 0.5 };
                let p = mix(c.back, glow, near * near);
                self.backdrop.extend([(p[0] + grain) as u8, (p[1] + grain) as u8, (p[2] + grain) as u8, 255]);
            }
        }
    }

    /// Paints the map at `width` by `height`, where `scale` is pixels per point on screen.
    /// Returns false, leaving the picture as it was, when nothing has changed.
    pub fn draw(&mut self, map: &Map, width: usize, height: usize, scale: f32, seconds: f32, still: bool) -> bool {
        self.rest = (self.rest - seconds).max(0.0);
        self.quiet += seconds;
        self.scale = scale;
        let goal = if map.flat { 0.0 } else { 1.0 };
        if self.depth < 0.0 || still || (self.depth - goal).abs() < 0.002 {
            self.depth = goal;
        } else {
            self.depth += (goal - self.depth) * (seconds * 5.0).min(1.0);
        }
        if !map.flat {
            self.pan = (0.0, 0.0);
        }
        // Fold up by the short way round.
        self.yaw = (self.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        self.drift(seconds, still, map.flat);
        self.look(map, width, height, scale);
        let state = [
            self.yaw.to_bits(),
            self.pitch.to_bits(),
            self.zoom.to_bits(),
            self.reach.to_bits(),
            self.over.map_or(u32::MAX, |i| i as u32),
            map.now as u32,
            map.version,
            width as u32,
            height as u32,
            self.depth.to_bits(),
            self.pan.0.to_bits(),
            self.pan.1.to_bits(),
        ];
        if self.last == Some(state) && !map.moving() && !self.fading && self.ripples.is_empty() && self.float == 0.0 {
            return false;
        }
        self.last = Some(state);
        let before = if self.pixels.len() != width * height * 4 || (self.width, self.height) != (width, height) {
            self.pixels.clear();
            self.pixels.resize(width * height * 4, 0);
            self.light(width, height);
            self.sent.clear();
            [0, 0, width, height]
        } else {
            self.drawn
        };
        (self.width, self.height) = (width, height);
        for y in before[1]..before[3] {
            let row = (y * width + before[0]) * 4..(y * width + before[2]) * 4;
            self.pixels[row.clone()].copy_from_slice(&self.backdrop[row]);
        }
        self.drawn = [0; 4];

        // Everything eases toward where it should be, or goes there at once for those who want no motion.
        let ease = |from: f32, to: f32, speed: f32| if still || (to - from).abs() < 0.02 { to } else { from + (to - from) * (seconds * speed).min(1.0) };
        if self.over.is_some() {
            self.lead = self.over;
        }
        let lead = self.lead.filter(|i| *i < self.spots.len());
        let goal = if self.over.is_some() { 1.0 } else { 0.0 };
        self.focus = ease(self.focus, goal, 9.0);
        self.fading = self.focus != goal;
        let mut close = vec![false; self.spots.len()];
        if let Some(i) = lead {
            close[i] = true;
            for l in map.lines.iter().filter(|l| l.first <= map.now && (l.a == i || l.b == i)) {
                (close[l.a], close[l.b]) = (true, true);
            }
        }

        let tints: Vec<[f32; 3]> = map.dots.iter().map(|d| match kind_of(&d.title) {
            Kind::Person => self.colors.person,
            Kind::Tag => self.colors.tag,
            _ => self.colors.page,
        }).collect();
        for line in &map.lines {
            let (a, b) = (self.spots[line.a], self.spots[line.b]);
            if line.first > map.now || a.r <= 0.0 || b.r <= 0.0 {
                continue;
            }
            let mine = lead.is_some_and(|o| o == line.a || o == line.b);
            let calm = 0.2 + 0.42 * a.glow.min(b.glow);
            let shade = |s: Spot| if mine { calm * s.clear + (0.85 - calm * s.clear) * self.focus } else { calm * s.clear * (1.0 - 0.7 * self.focus) };
            let paint = |i: usize| mix(self.colors.line, tints[i], 0.6);
            self.add(Shape::Line((a, paint(line.a), shade(a)), (b, paint(line.b), shade(b)), scale * (0.9 + 0.9 * line.weight)));
        }

        for (x, y, age) in self.ripples.clone() {
            for (late, strong) in [(0.0, 0.34), (0.16, 0.2)] {
                self.add(Shape::Ring(x * scale, y * scale, (age - late) * RIPPLE * scale, strong * (1.0 - age / RIPPLE_LIFE).max(0.0)));
            }
        }

        let mut order: Vec<usize> = (0..self.spots.len()).filter(|i| self.spots[*i].r > 0.0).collect();
        order.sort_by(|a, b| self.spots[*b].deep.total_cmp(&self.spots[*a].deep));
        for i in &order {
            let life = if close[*i] { 1.0 } else { 1.0 - 0.7 * self.focus };
            self.add(Shape::Ball(self.spots[*i], tints[*i], life, if Some(*i) == lead { self.focus } else { 0.0 }));
        }
        self.paint();

        // Names, the most mentioned first, and only where there is room.
        let weight: Vec<f32> = map.dots.iter().map(|d| map.look(d).0).collect();
        order.sort_by(|a, b| weight[*b].total_cmp(&weight[*a]).then(a.cmp(b)));
        // Notes without a title of their own come last, and smaller.
        order.sort_by_key(|i| if Some(*i) == self.over { 0 } else { 2 * u8::from(!(self.over.is_some() && close[*i])) + 1 + u8::from(map.dots[*i].quiet) });
        let size_of = |i: usize| (self.size * scale * if map.dots[i].quiet { 0.82 } else if weight[i] > 11.0 { 1.12 } else if weight[i] > 7.0 { 1.0 } else { 0.9 }).round().max(1.0);
        let sizes: Vec<f32> = (0..weight.len()).map(size_of).collect();
        let mut goals = vec![0.0; self.spots.len()];
        let mut taken: Vec<(f32, f32, f32, f32)> = Vec::new();
        let large: Vec<usize> = order.iter().copied().filter(|i| self.spots[*i].r > 4.0 * scale).collect();
        for i in order.iter().copied().take(160) {
            let (s, size, picked) = (self.spots[i], sizes[i], Some(i) == self.over);
            let there = self.shown.get(i).is_some_and(|s| *s > 0.3);
            if (map.dots[i].blank || s.r < if there { 3.1 } else { 3.6 } * scale) && !picked {
                continue;
            }
            let half = self.wide(&map.dots[i].name, size) / 2.0;
            let (x, y) = (s.x, s.y + s.r + size * 1.15);
            // A name that is there may be brushed against, and a new one needs room to spare, or they flicker.
            let room = if there { -3.0 * scale } else { 9.0 * scale };
            let named = taken.iter().any(|t| (t.0 - x).abs() < t.2 + half + room + 3.0 * scale && (t.1 - y).abs() < (t.3 + size) * 0.6 + room * 0.4);
            let behind = |j: &usize| {
                let o = self.spots[*j];
                *j != i && (o.deep < s.deep || map.flat) && (o.x - x).abs() < o.r + half + room && (o.y - (y - size * 0.35)).abs() < o.r + size * 0.4 + room * 0.4
            };
            if picked || !(named || large.iter().any(behind)) {
                taken.push((x, y, half, size));
                goals[i] = 1.0;
            }
        }
        self.shown.resize(self.spots.len(), 0.0);
        // Far names stay readable. They wash out sooner on a light page.
        let floor = if self.colors.back[0] > 128.0 { 0.7 } else { 0.62 };
        for i in order {
            self.shown[i] = ease(self.shown[i], goals[i], 7.0);
            self.fading |= self.shown[i] != goals[i];
            if self.shown[i] < 0.02 {
                continue;
            }
            let (s, size, picked) = (self.spots[i], sizes[i], Some(i) == self.over);
            let quiet = if close[i] { 1.0 } else { 1.0 - 0.75 * self.focus };
            let shade = if picked { 1.0 } else { ((0.5 + 0.5 * s.glow) * s.clear.max(0.3)).max(floor) * quiet * if map.dots[i].quiet { 0.75 } else { 1.0 } };
            let half = self.wide(&map.dots[i].name, size) / 2.0;
            self.write(&map.dots[i].name, s.x - half, s.y + s.r + size * 1.15, size, if picked { self.colors.lit } else { self.colors.ink }, shade * self.shown[i]);
        }
        self.changed = join(before, self.drawn);
        true
    }

    /// Finds where every dot lands on the screen, and which one the pointer is on.
    fn look(&mut self, map: &Map, width: usize, height: usize, scale: f32) {
        // Frame the crowd, not the one dot that drifted far away.
        let total: f32 = map.dots.iter().map(|d| d.x * d.x + d.y * d.y + d.z * d.z).sum();
        let far = ((total / map.dots.len().max(1) as f32).sqrt() * 1.35).max(60.0);
        // Carrying one dot away must not zoom out under the hand.
        let far = if self.grab.is_some() && self.reach > 0.0 { self.reach } else { far };
        self.reach = if self.reach == 0.0 { far } else if (self.reach - far).abs() < 0.05 { far } else { self.reach + (far - self.reach) * 0.12 };
        // Leave room for the time bar below.
        let (w, h) = (width as f32, height as f32 - 64.0 * scale);
        let lens = w.min(h).max(1.0) * 1.15;
        let back = self.reach * (3.0 - 0.25 * self.depth) * self.zoom;
        let ((ys, yc), (ps, pc)) = ((self.yaw * self.depth).sin_cos(), (self.pitch * self.depth).sin_cos());
        self.camera = [ys, yc, ps, pc, lens, w / 2.0 + self.pan.0 * scale, h / 2.0 + self.pan.1 * scale];
        self.spots.clear();
        for (i, d) in map.dots.iter().enumerate() {
            // Each floats a little, in its own time.
            let bob = |speed: f32, more: f32| (self.clock * speed + i as f32 * more).sin() * 2.2 * self.float;
            let (dx, dy) = (d.x + bob(0.7, 1.7), d.y + bob(0.9, 2.4));
            let (x, z) = (dx * yc + d.z * ys, d.z * yc - dx * ys);
            let (y, z) = (dy * pc - z * ps, dy * ps + z * pc);
            let deep = back + z;
            let (size, glow) = map.look(d);
            if deep < self.reach * 0.06 || size <= 0.0 {
                self.spots.push(Spot::default());
                continue;
            }
            let k = lens / deep;
            let clear = 1.0 - 0.6 * self.depth * ((z / self.reach + 1.0) / 2.0).clamp(0.0, 1.0);
            self.spots.push(Spot { x: w / 2.0 + self.pan.0 * scale + x * k, y: h / 2.0 + self.pan.1 * scale + y * k, deep, r: (size * k * 0.85).max(scale), glow, clear });
        }
        if self.drag.is_some() && self.moved >= 5.0 {
            self.over = self.grab;
        } else {
            let at = self.pointer.map(|(x, y)| (x * scale, y * scale));
            self.over = at.and_then(|(x, y)| {
                let near = self.spots.iter().enumerate().filter(|(_, s)| s.r > 0.0 && (s.x - x).hypot(s.y - y) < s.r + 5.0 * scale);
                near.min_by(|a, b| a.1.deep.total_cmp(&b.1.deep)).map(|(i, _)| i)
            });
        }
        // The one pointed at swells.
        if let Some(s) = self.lead.and_then(|i| self.spots.get_mut(i)) {
            s.r *= 1.0 + 0.22 * self.focus;
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: [f32; 3], alpha: f32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let i = (y as usize * self.width + x as usize) * 4;
        blend(&mut self.pixels[i..i + 3], color, alpha);
    }

    /// Notes a shape to paint, and that its place on the screen changes.
    fn add(&mut self, shape: Shape) {
        let [x0, y0, x1, y1] = shape.bounds(self.scale);
        self.mark(x0, y0, x1, y1);
        self.shapes.push((y0, y1, shape));
    }

    /// Paints the shapes in order. Many of them are shared out: the picture is cut into bands, one to a thread.
    fn paint(&mut self) {
        let shapes = std::mem::take(&mut self.shapes);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let bands = if shapes.len() < 250 { 1 } else { cores.clamp(1, 8) };
        let rows = self.height.div_ceil(bands).max(1);
        let (width, depth, scale, colors) = (self.width, self.depth, self.scale, self.colors);
        let paint = |n: usize, pixels: &mut [u8]| {
            let top = n * rows;
            let mut band = Band { bottom: top + pixels.len() / (width * 4), pixels, width, top, depth, scale, colors };
            for (y0, y1, shape) in &shapes {
                if *y1 >= band.top as f32 && *y0 <= band.bottom as f32 {
                    match *shape {
                        Shape::Ring(x, y, r, alpha) => band.ring(x, y, r, alpha),
                        Shape::Line(a, b, wide) => band.line(a, b, wide),
                        Shape::Ball(s, tint, life, picked) => band.ball(s, tint, life, picked),
                    }
                }
            }
        };
        let mut parts = self.pixels.chunks_mut((width * rows * 4).max(1)).enumerate();
        if bands == 1 {
            parts.for_each(|(n, part)| paint(n, part));
        } else {
            std::thread::scope(|s| {
                let paint = &paint;
                let mine = parts.next();
                parts.for_each(|(n, part)| drop(s.spawn(move || paint(n, part))));
                mine.into_iter().for_each(|(n, part)| paint(n, part));
            });
        }
        self.shapes = shapes;
        self.shapes.clear();
    }

    fn letter(&mut self, c: char, size: f32) -> &(Metrics, Vec<u8>) {
        self.letters.entry((c, size as u32)).or_insert_with(|| self.font.rasterize(c, size))
    }

    fn wide(&mut self, text: &str, size: f32) -> f32 {
        text.chars().map(|c| self.letter(c, size).0.advance_width).sum()
    }

    /// Draws a name `right` and `down` sixths of a pixel from a whole one. All of it moves together, so it glides
    /// without its letters shaking.
    fn word(&mut self, text: &str, size: f32, right: i32, down: i32) -> Word {
        let pad = (size / 7.0).round().max(1.0) as i32;
        let (left, top) = (-pad - (size * 0.3) as i32, -pad - (size * 1.2) as i32);
        let width = (self.wide(text, size) + size * 0.6) as i32 + 2 * pad + 2;
        let height = (size * 1.7) as i32 + 2 * pad + 2;
        // Three to a pixel, side by side.
        let mut thirds = vec![0u32; (width * height * 3) as usize];
        let mut at = 0.0;
        for c in text.chars() {
            let (m, shape) = self.letter(c, size * FINE as f32);
            let x0 = at as i32 + m.xmin + right - left * FINE;
            let y0 = down - m.height as i32 - m.ymin - top * FINE;
            for (i, cover) in shape.iter().enumerate().filter(|(_, c)| **c > 0) {
                let (x, y) = ((x0 + (i % m.width) as i32).div_euclid(FINE / 3), (y0 + (i / m.width) as i32).div_euclid(FINE));
                if (0..width * 3).contains(&x) && (0..height).contains(&y) {
                    thirds[(y * width * 3 + x) as usize] += *cover as u32;
                }
            }
            at += m.advance_width;
        }
        let full = (FINE * FINE / 3) as u32;
        thirds.iter_mut().for_each(|c| *c = (*c / full).min(255));
        let ink: Vec<u8> = thirds.chunks(3).map(|c| (c.iter().sum::<u32>() / 3) as u8).collect();
        // Each colored part leans on its neighbors, or letters would have rainbows around them.
        let part = |i: usize| ([1, 2, 3, 2, 1].iter().enumerate().map(|(k, w)| w * (i + k).checked_sub(2).and_then(|j| thirds.get(j)).unwrap_or(&0)).sum::<u32>() / 9) as u8;
        let stripes = self.stripes;
        // The edge is the letters grown outward, softer with distance: along the rows, then down the columns.
        let grow = |from: &[u8], step: i32| -> Vec<u8> {
            (0..width * height).map(|i| {
                let along = if step == 1 { (i % width, width) } else { (i / width, height) };
                (-pad..=pad).filter(|o| (0..along.1).contains(&(along.0 + o))).map(|o| {
                    let far = o as f32 / (pad + 1) as f32;
                    (from[(i + o * step) as usize] as f32 * (1.0 - far * far)) as u8
                }).max().unwrap_or(0)
            }).collect()
        };
        let edge = grow(&grow(&ink, 1), width);
        Word { left, top, width: width as usize, pixels: ink.into_iter().zip(edge).enumerate().map(|(n, (i, e))| if stripes { [part(n * 3), part(n * 3 + 1), part(n * 3 + 2), e] } else { [i, i, i, e] }).collect() }
    }

    fn write(&mut self, text: &str, x: f32, y: f32, size: f32, color: [f32; 3], alpha: f32) {
        // Coming to rest, a name settles on whole pixels, where it is sharpest.
        let settle = |at: f32| at + (at.round() - at) * (1.0 - self.float);
        // Between two rows of pixels letters are blurred, so it stays on one and slips quickly to the next.
        let row = settle(y);
        let slip = ((row - row.floor() - 0.35) / 0.3).clamp(0.0, 1.0);
        let row = row.floor() + slip * slip * (3.0 - 2.0 * slip);
        let fine = |at: f32| (at * FINE as f32).round() as i32;
        let (x, y) = (fine(settle(x)), fine(row));
        let (right, down) = (x.rem_euclid(FINE), y.rem_euclid(FINE));
        if self.words.len() > 600 {
            self.words.clear();
        }
        let (id, place) = ((text.to_string(), size as u32), (right, down));
        let word = match self.words.get_mut(&id).and_then(|w| w.remove(&place)) {
            Some(word) => word,
            None => self.word(text, size, right, down),
        };
        let (left, top) = (x.div_euclid(FINE) + word.left, y.div_euclid(FINE) + word.top);
        let height = word.pixels.len() / word.width;
        self.mark(left as f32, top as f32, (left + word.width as i32) as f32, (top + height as i32) as f32);
        for (i, [red, green, blue, edge]) in word.pixels.iter().enumerate().filter(|(_, p)| p[3] > 0 || p[0] > 0 || p[2] > 0) {
            let (px, py) = (left + (i % word.width) as i32, top + (i / word.width) as i32);
            // A dark edge first keeps names readable over lines and balls.
            self.blend(px, py, self.colors.back, 0.85 * alpha * *edge as f32 / 255.0);
            let empty = *red == 0 && *green == 0 && *blue == 0;
            if empty || px < 0 || py < 0 || px as usize >= self.width || py as usize >= self.height {
                continue;
            }
            let at = (py as usize * self.width + px as usize) * 4;
            for (n, ink) in [red, green, blue].into_iter().enumerate() {
                // Thin strokes come out faint, so half-covered pixels count for a little more.
                let ink = *ink as f32 / 255.0;
                let ink = (ink + 0.35 * ink * (1.0 - ink)) * alpha;
                let pixel = &mut self.pixels[at + n];
                *pixel = (*pixel as f32 + (color[n] - *pixel as f32) * ink) as u8;
            }
        }
        self.words.entry(id).or_default().insert(place, word);
    }
}

/// Something to paint: rings by middle, size and strength; lines by their ends and width; dots.
#[derive(Clone, Copy)]
enum Shape {
    Ring(f32, f32, f32, f32),
    Line((Spot, [f32; 3], f32), (Spot, [f32; 3], f32), f32),
    Ball(Spot, [f32; 3], f32, f32),
}

impl Shape {
    /// The box it stays inside: left, top, right, bottom.
    fn bounds(&self, scale: f32) -> [f32; 4] {
        match self {
            Shape::Ring(x, y, r, _) => {
                let r = r.max(0.0) + 5.0 * scale + 1.0;
                [x - r, y - r, x + r, y + r]
            }
            Shape::Line(a, b, wide) => {
                let ((a, ..), (b, ..)) = (a, b);
                // The bend, at its most along either way, and the thickness on a slant.
                let edge = (a.x - b.x).hypot(a.y - b.y) * 0.1 + wide * 0.75 + 2.0;
                [a.x.min(b.x) - edge, a.y.min(b.y) - edge, a.x.max(b.x) + edge, a.y.max(b.y) + edge]
            }
            Shape::Ball(s, ..) => {
                let r = s.r * 3.2 + 3.0;
                [s.x - r, s.y - r, s.x + r, s.y + r]
            }
        }
    }
}

/// Some rows of the picture, painted on by one thread.
struct Band<'a> {
    pixels: &'a mut [u8],
    width: usize,
    top: usize,
    bottom: usize,
    depth: f32,
    scale: f32,
    colors: Colors,
}

impl Band<'_> {
    fn blend(&mut self, x: i32, y: i32, color: [f32; 3], alpha: f32) {
        if x >= 0 && (x as usize) < self.width && y >= self.top as i32 && y < self.bottom as i32 {
            let i = ((y as usize - self.top) * self.width + x as usize) * 4;
            blend(&mut self.pixels[i..i + 3], color, alpha);
        }
    }

    /// A soft ring on the water.
    fn ring(&mut self, cx: f32, cy: f32, r: f32, alpha: f32) {
        if r <= 0.0 || alpha <= 0.0 {
            return;
        }
        let half = 5.0 * self.scale;
        let (out, hole) = (r + half, (r - half).max(0.0));
        for y in (cy - out).max(self.top as f32) as i32..(cy + out + 1.0).min(self.bottom as f32) as i32 {
            let dy = y as f32 + 0.5 - cy;
            let wide = (out * out - dy * dy).max(0.0).sqrt();
            let gap = (hole * hole - dy * dy).max(0.0).sqrt();
            for (from, to) in [(cx - wide, cx - gap), (cx + gap, cx + wide)] {
                for x in from.max(0.0) as i32..to.clamp(0.0, self.width as f32) as i32 {
                    let off = ((x as f32 + 0.5 - cx).hypot(dy) - r).abs() / half;
                    if off < 1.0 {
                        self.blend(x, y, self.colors.tag, alpha * (1.0 - off * off) * (1.0 - off * off));
                    }
                }
            }
        }
    }

    /// A smooth, slightly bent line between two dots, each end with its own color and strength.
    fn line(&mut self, a: (Spot, [f32; 3], f32), b: (Spot, [f32; 3], f32), wide: f32) {
        let (dx, dy) = (b.0.x - a.0.x, b.0.y - a.0.y);
        let long = dx.hypot(dy);
        if long < 1.0 {
            return;
        }
        let steep = dy.abs() > dx.abs();
        // How far the middle leans to one side, and what that comes to along the short way.
        let lean = 0.07 * long * long / if steep { -dy } else { dx };
        let half = wide / 2.0 * long / if steep { dy.abs() } else { dx.abs() };
        let (a, b) = if if steep { dy < 0.0 } else { dx < 0.0 } { (b, a) } else { (a, b) };
        let turn = |s: Spot| if steep { (s.y, s.x) } else { (s.x, s.y) };
        let ((x0, y0), (x1, y1)) = (turn(a.0), turn(b.0));
        let (start, end) = if steep { (self.top, self.bottom) } else { (0, self.width) };
        for x in x0.max(start as f32) as i32..x1.min(end as f32) as i32 {
            let t = ((x as f32 + 0.5 - x0) / (x1 - x0)).clamp(0.0, 1.0);
            let y = y0 + (y1 - y0) * t + lean * 4.0 * t * (1.0 - t);
            // Quieter in the middle, so the dots stand out.
            let ends = 2.0 * t - 1.0;
            let alpha = (a.2 + (b.2 - a.2) * t) * (0.6 + 0.4 * ends * ends);
            let color = mix(a.1, b.1, t);
            if !steep && (y + half + 1.0 < self.top as f32 || y - half - 1.0 > self.bottom as f32) {
                continue;
            }
            for r in (y - half - 0.5).floor() as i32..=(y + half + 0.5).floor() as i32 {
                let cover = (half + 0.5 - (r as f32 + 0.5 - y).abs()).clamp(0.0, 1.0) * (half * 2.0).min(1.0);
                if cover > 0.0 {
                    let (px, py) = if steep { (r, x) } else { (x, r) };
                    self.blend(px, py, color, alpha * cover);
                }
            }
        }
    }

    /// A dot: a soft glass bead in 3D, a plain disc when flat. It glows when it is on your mind,
    /// and those far off are paler and a little out of focus. `life` fades it and `picked` lights it up.
    fn ball(&mut self, s: Spot, tint: [f32; 3], life: f32, picked: f32) {
        let glow = s.glow.max(picked);
        let clear = (s.clear + (1.0 - s.clear) * picked) * life;
        let blur = 0.5 + self.depth * (1.0 - s.clear) * (1.0 - picked) * 0.2 * s.r;
        // Too faint a glow to see is not worth painting.
        let halo = if glow > 0.06 { (s.r * (1.5 + 1.7 * glow)).max(s.r + blur + 1.0) } else { s.r + blur + 1.0 };
        // Up close a ball can be larger than the screen, so stay inside it.
        let (x0, x1) = ((s.x - halo).max(0.0) as i32, (s.x + halo + 1.0).min(self.width as f32) as i32);
        let (y0, y1) = ((s.y - halo).max(self.top as f32) as i32, (s.y + halo + 1.0).min(self.bottom as f32) as i32);
        let body = (0.64 + 0.36 * glow) * clear.powf(0.8);
        let pale = mix(tint, [255.0; 3], 0.55);
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = ((x as f32 + 0.5 - s.x) / s.r, (y as f32 + 0.5 - s.y) / s.r);
                let square = dx * dx + dy * dy;
                let d = square.sqrt();
                let cover = ((1.0 - d) * s.r / (2.0 * blur) + 0.5).clamp(0.0, 1.0);
                if cover < 1.0 && glow > 0.06 {
                    let fade = (1.0 - square * (s.r / halo) * (s.r / halo)).max(0.0);
                    self.blend(x, y, tint, fade * fade * fade * (0.08 + 0.34 * glow) * clear);
                }
                if cover > 0.0 {
                    let up = (1.0 - square).max(0.0).sqrt();
                    // Light falls softly from above, gathers in the middle and catches the rim.
                    let light = (-0.35 * dx - 0.7 * dy + 0.62 * up).max(0.0);
                    let rim = (1.0 - up) * (1.0 - up) * 0.3;
                    let round = mix(tint.map(|c| c * (0.74 + 0.34 * light)), pale, (rim + 0.5 * light.powi(6) + 0.18 * glow * up).min(1.0));
                    let disc = mix(tint, pale, 0.12 - 0.12 * dy);
                    let color = mix(self.colors.back, mix(disc, round, self.depth), body);
                    self.blend(x, y, color, cover);
                }
            }
        }
    }
}

fn blend(pixel: &mut [u8], color: [f32; 3], alpha: f32) {
    for (p, c) in pixel.iter_mut().zip(color) {
        *p = (*p as f32 + (c - *p as f32) * alpha) as u8;
    }
}

/// How fast rings spread, in points a second, and how long they last.
const RIPPLE: f32 = 620.0;
const RIPPLE_LIFE: f32 = 1.3;

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// The smallest box around two others. An empty one adds nothing.
fn join(a: [usize; 4], b: [usize; 4]) -> [usize; 4] {
    let empty = |r: [usize; 4]| r[0] >= r[2] || r[1] >= r[3];
    match (empty(a), empty(b)) {
        (true, true) => [0; 4],
        (true, _) => b,
        (_, true) => a,
        _ => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vault;
    use std::path::Path;

    fn small() -> Map {
        let mut v = Vault::new(Path::new("x"));
        v.put("2026-01-01", "[[A]] [[B]] @c");
        v.put("2026-03-01", "[[B]] #d é");
        let mut map = Map::default();
        map.rebuild(&v);
        (0..200).for_each(|_| map.step(1.0));
        map
    }

    #[test]
    fn pointing_at_a_dot_finds_it_and_a_drag_does_not_click() {
        for flat in [false, true] {
            pointing(flat);
        }
    }

    fn pointing(flat: bool) {
        let (mut map, mut scene) = (small(), Scene::default());
        map.set_flat(flat);
        (0..200).for_each(|_| map.step(1.0));
        assert!(scene.draw(&map, 600, 500, 1.0, 0.0, true));
        for i in 0..map.dots.len() {
            let s = scene.spots[i];
            scene.point(s.x, s.y, false);
            scene.draw(&map, 600, 500, 1.0, 0.0, true);
            let over = scene.over().unwrap();
            assert!(over == i || scene.spots[over].deep < s.deep);
            scene.press(s.x, s.y);
            assert_eq!(scene.release(), Some(over));
        }
        scene.press(300.0, 200.0);
        scene.point(340.0, 220.0, true);
        assert_eq!(scene.release(), None);
    }

    #[test]
    fn it_can_be_thrown_carried_and_rippled() {
        for flat in [false, true] {
            let (mut map, mut scene) = (small(), Scene::default());
            map.set_flat(flat);
            (0..1500).for_each(|_| map.step(1.0));
            let frame = |scene: &mut Scene, map: &mut Map| {
                scene.play(map, 0.016);
                map.step(1.0);
                scene.draw(map, 600, 500, 1.0, 0.016, false);
            };
            (0..60).for_each(|_| frame(&mut scene, &mut map));
            // Thrown, it keeps going after the hand has let go.
            scene.point(5.0, 5.0, false);
            frame(&mut scene, &mut map);
            scene.press(5.0, 5.0);
            for n in 1..8 {
                scene.point(5.0 + n as f32 * 12.0, 5.0, true);
                frame(&mut scene, &mut map);
            }
            let at = |s: &Scene| if flat { s.pan.0 } else { -s.yaw };
            scene.release();
            let let_go = at(&scene);
            (0..5).for_each(|_| frame(&mut scene, &mut map));
            assert!(at(&scene) > let_go + if flat { 10.0 } else { 0.05 });
            (0..400).for_each(|_| frame(&mut scene, &mut map));
            // A carried dot stays under the hand.
            let s = scene.spots[0];
            scene.point(s.x, s.y, false);
            frame(&mut scene, &mut map);
            let i = scene.over().unwrap();
            scene.press(s.x, s.y);
            for n in 1..60 {
                scene.point(s.x + (n as f32 * 4.0).min(80.0), s.y - 40.0, true);
                frame(&mut scene, &mut map);
            }
            let now = scene.spots[i];
            assert!((now.x - s.x - 80.0).hypot(now.y - s.y + 40.0) < 12.0, "{flat}: {} {}", now.x - s.x, now.y - s.y);
            assert_eq!(scene.release(), None);
            (0..600).for_each(|_| frame(&mut scene, &mut map));
            // A press on open water moves everything a little.
            assert!(!map.moving() && scene.spots.iter().any(|s| s.x > 0.0 && s.x < 600.0), "{flat}");
            scene.point(1.0, 1.0, false);
            frame(&mut scene, &mut map);
            scene.press(1.0, 1.0);
            assert_eq!(scene.release(), None);
            (0..60).for_each(|_| frame(&mut scene, &mut map));
            assert!(map.moving());
        }
    }

    /// Shifting a name by part of a pixel moves all of it by that much and changes nothing else.
    #[test]
    fn names_glide_in_one_piece() {
        for stripes in [false, true] {
            glide(Scene { stripes, ..Scene::default() });
        }
    }

    fn glide(mut scene: Scene) {
        let mut middle = |text: &str, right: i32, down: i32| {
            let w = scene.word(text, 14.0, right, down);
            let (mut sum, mut x, mut y) = (0.0, 0.0, 0.0);
            for (i, p) in w.pixels.iter().enumerate() {
                let ink = p[1] as f64;
                (sum, x, y) = (sum + ink, x + ink * (i % w.width) as f64, y + ink * (i / w.width) as f64);
            }
            (sum, x / sum, y / sum)
        };
        for text in ["Sourdough", "é", "Wfj, (gy) Ñ"] {
            let (ink, x, y) = middle(text, 0, 0);
            assert!(ink > 0.0);
            for (right, down) in [(1, 0), (2, 3), (3, 1)] {
                let (i, a, b) = middle(text, right, down);
                assert!((i / ink - 1.0).abs() < 0.03, "{text} changed weight");
                assert!((a - x - right as f64 / FINE as f64).abs() < 0.04 && (b - y - down as f64 / FINE as f64).abs() < 0.04, "{text} moved wrong");
            }
        }
        assert_eq!(scene.word("", 14.0, 0, 0).pixels.iter().filter(|p| p[0] > 0).count(), 0);
    }

    #[test]
    fn bands_paint_the_same_picture_as_one() {
        let mut scene = Scene::default();
        let (map, w, h) = (small(), 500, 430);
        scene.draw(&map, w, h, 1.0, 0.0, true);
        let spot = |x: f32, y: f32| Spot { x, y, deep: 1.0, r: 14.0, glow: 0.7, clear: 0.8 };
        let c = scene.colors.page;
        let some = [Shape::Line((spot(20.0, 10.0), c, 0.8), (spot(470.0, 400.0), c, 0.5), 2.0), Shape::Line((spot(480.0, 20.0), c, 0.8), (spot(440.0, 420.0), c, 0.5), 1.0), Shape::Ring(250.0, 200.0, 150.0, 0.4), Shape::Ball(spot(240.0, 215.0), [200.0; 3], 1.0, 0.0)];
        let mut paint = |times: usize| {
            scene.pixels.copy_from_slice(&scene.backdrop);
            some.iter().for_each(|s| scene.add(*s));
            // Shapes with no strength change nothing but make it share out the work.
            (0..times).for_each(|_| scene.add(Shape::Ring(0.0, 0.0, 0.0, 0.0)));
            scene.paint();
            scene.pixels.clone()
        };
        assert!(paint(0) == paint(400));
    }

    #[test]
    fn patches_add_up_to_the_whole_picture() {
        let (map, mut scene) = (small(), Scene::default());
        let (w, h) = (700, 500);
        let mut screen = vec![0u8; w * h * 4];
        for n in 0..60 {
            scene.point(n as f32 * 9.0, 200.0, n > 20 && n < 40);
            if n % 7 == 0 {
                scene.wheel(n % 2 == 0);
            }
            let drew = scene.draw(&map, w, h, 1.0, 0.05, false);
            let patch = scene.patch(drew);
            let at = |i: usize| u32::from_le_bytes(patch[i * 4..i * 4 + 4].try_into().unwrap()) as usize;
            assert_eq!((at(0), at(1), at(2)), (n, w, h));
            let mut i = 8;
            for _ in 0..at(7) {
                let (to, long) = (at(i) * 4, at(i + 1) * 4);
                // Each run stays inside the box the screen is told to repaint.
                let (x, y) = (at(i) % w, at(i) / w);
                assert!(x >= at(3) && y >= at(4) && x + at(i + 1) <= at(3) + at(5) && y < at(4) + at(6));
                screen[to..to + long].copy_from_slice(&patch[i * 4 + 8..i * 4 + 8 + long]);
                i += 2 + at(i + 1);
            }
            assert_eq!(i * 4, patch.len());
            assert!(screen == scene.pixels, "picture {n} differs");
        }
    }

    #[test]
    fn any_view_draws_and_an_unchanged_one_is_skipped() {
        let (mut map, mut scene) = (small(), Scene::default());
        while map.moving() {
            map.step(1.0);
        }
        for (w, h, scale) in [(1, 1, 1.0), (300, 40, 1.0), (900, 700, 2.0)] {
            for down in [false; 30].into_iter().chain([true; 40]) {
                scene.wheel(down);
                scene.point(w as f32 / 2.0, 5.0, false);
                scene.draw(&map, w, h, scale, 0.02, false);
                assert_eq!(scene.pixels.len(), w * h * 4);
            }
        }
        (0..200).for_each(|_| { scene.draw(&map, 300, 300, 1.0, 0.0, true); });
        assert!(!scene.draw(&map, 300, 300, 1.0, 0.0, true));
        assert!(scene.draw(&Map::default(), 300, 300, 1.0, 0.0, true));
    }
}
