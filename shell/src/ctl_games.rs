//! Games on the screen: 2048 and Tower turned into the models of the Games
//! global, the animation steps (slide, pop, grow; drop, cut, fall), best
//! scores kept in prefs
use std::cell::RefCell;

use slint::{Color, ComponentHandle, ModelRc, VecModel};

use crate::controller::{self, Shared};
use crate::games::{hsv, Block, Tower, Twenty, TILE_SLOTS};
use crate::{AppWindow, Games, TileCell, TowerBlock};

thread_local! {
    static TW: RefCell<Option<Twenty>> = const { RefCell::new(None) };
    static TOWER: RefCell<Option<Tower>> = const { RefCell::new(None) };
    static TIMERS: RefCell<Vec<slint::Timer>> = const { RefCell::new(Vec::new()) };
    static TICK: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

fn pref(key: &str) -> Option<String> {
    controller::shared().and_then(|st| st.borrow().store.data.prefs.get(key).cloned())
}

fn save(key: &str, v: String) {
    if let Some(st) = controller::shared() {
        if let Ok(mut s) = st.try_borrow_mut() {
            s.store.data.prefs.insert(key.into(), v);
            s.store.save();
        }
    }
}

/// Run `f` on the UI after `ms` (animation steps)
fn later(ms: u64, f: impl FnOnce(&AppWindow) + 'static) {
    let t = slint::Timer::default();
    let mut f = Some(f);
    t.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(ms), move || {
        if let (Some(ui), Some(f)) = (controller::ui_handle(), f.take()) {
            f(&ui);
        }
    });
    TIMERS.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|t| t.running());
        v.push(t);
    });
}

// ---------------------------------------------------------------- 2048

/// The board as slots. `settle`: the second step of a move (pops shrink back,
/// new tiles grow, merged-away tiles fade)
fn push_tw(ui: &AppWindow, settle: bool) {
    let g = ui.global::<Games>();
    TW.with(|t| {
        let t = t.borrow();
        let Some(t) = t.as_ref() else { return };
        let mut slots: Vec<TileCell> = (0..TILE_SLOTS).map(|i| TileCell { slot: i as i32, v: 0, r: 0, c: 0, show: false, pop: false, fresh: false }).collect();
        for x in &t.tiles {
            slots[x.slot] = TileCell {
                slot: x.slot as i32,
                v: x.v as i32,
                r: x.r as i32,
                c: x.c as i32,
                show: x.alive || !settle,
                pop: x.merged && !settle,
                fresh: x.fresh && !settle,
            };
        }
        // keep the same model: a slot that moves animates, a new model would jump
        let model = g.get_tw();
        if model.row_count() == TILE_SLOTS {
            for (i, c) in slots.into_iter().enumerate() {
                if model.row_data(i) != Some(c.clone()) {
                    model.set_row_data(i, c);
                }
            }
        } else {
            g.set_tw(ModelRc::new(VecModel::from(slots)));
        }
        g.set_tw_score(t.score as i32);
        g.set_tw_best(t.best as i32);
        g.set_tw_over(t.over());
        g.set_tw_won(t.won);
    });
}

use slint::Model;

/// 2048: best score back to zero
pub fn reset_best(ui: &AppWindow) {
    save("2048_best", "0".into());
    TW.with(|t| {
        if let Some(t) = t.borrow_mut().as_mut() {
            t.best = 0;
        }
    });
    push_tw(ui, true);
}

/// Tower: best height back to zero
pub fn reset_tower_best(ui: &AppWindow) {
    save("tower_best", "0".into());
    TOWER.with(|t| {
        if let Some(t) = t.borrow_mut().as_mut() {
            t.best = 0;
        }
    });
    push_tower(ui);
}

fn new_twenty(ui: &AppWindow) {
    let best = TW.with(|t| t.borrow().as_ref().map(|t| t.best)).unwrap_or_else(|| pref("2048_best").and_then(|v| v.parse().ok()).unwrap_or(0));
    TW.with(|x| *x.borrow_mut() = Some(Twenty::new(best)));
    push_tw(ui, false);
    later(30, |ui| push_tw(ui, true));
}

// ---------------------------------------------------------------- Tower

fn colors(hue: f32) -> (Color, Color) {
    let (r, g, b) = hsv(hue, 0.52, 0.92);
    let (dr, dg, db) = hsv(hue, 0.6, 0.62);
    (Color::from_rgb_u8(r, g, b), Color::from_rgb_u8(dr, dg, db))
}

fn block(b: &Block, level: usize) -> TowerBlock {
    let (color, dark) = colors(b.hue);
    TowerBlock { x: b.x, w: b.w, level: level as i32, color, dark }
}

fn push_tower(ui: &AppWindow) {
    let g = ui.global::<Games>();
    TOWER.with(|t| {
        let t = t.borrow();
        let Some(t) = t.as_ref() else { return };
        // only what is on screen: the last 18 blocks
        let from = t.blocks.len().saturating_sub(18);
        let v: Vec<TowerBlock> = t.blocks.iter().enumerate().skip(from).map(|(i, b)| block(b, i)).collect();
        g.set_tower(ModelRc::new(VecModel::from(v)));
        g.set_tower_cur(block(&t.cur, t.blocks.len()));
        g.set_tower_score(t.score as i32);
        g.set_tower_best(t.best as i32);
        g.set_tower_started(t.started);
        g.set_tower_over(t.over);
        g.set_tower_combo(t.combo as i32);
        // the sky changes color as the tower grows
        let h = t.cur.hue;
        let (r1, g1, b1) = hsv(h + 30.0, 0.45, 0.42);
        let (r2, g2, b2) = hsv(h + 70.0, 0.55, 0.16);
        g.set_tower_bg1(Color::from_rgb_u8(r1, g1, b1));
        g.set_tower_bg2(Color::from_rgb_u8(r2, g2, b2));
    });
}

/// Only the sliding block moves: one small property per frame
fn tower_frame(ui: &AppWindow, dt: f32) {
    let cur = TOWER.with(|t| {
        let mut t = t.borrow_mut();
        let t = t.as_mut()?;
        if !t.started || t.over {
            return None;
        }
        t.tick(dt);
        Some(block(&t.cur, t.blocks.len()))
    });
    if let Some(c) = cur {
        ui.global::<Games>().set_tower_cur(c);
    }
}

fn start_tick() {
    TICK.with(|t| {
        if t.borrow().is_some() {
            return;
        }
        let timer = slint::Timer::default();
        let mut last = web_time::Instant::now();
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(16), move || {
            let now = web_time::Instant::now();
            let dt = (now - last).as_secs_f32().min(0.05);
            last = now;
            let Some(ui) = controller::ui_handle() else { return };
            let shell = ui.global::<crate::Shell>();
            let on = shell.get_app_open() && shell.get_app_id().as_str() == "tower" && !shell.get_screen_off();
            if on {
                tower_frame(&ui, dt);
            }
            // 60 frames a second only while Tower is on screen; otherwise one
            // look a second (no battery spent on a game in the background)
            let want = std::time::Duration::from_millis(if on { 16 } else { 1000 });
            TICK.with(|t| {
                if let Some(t) = t.borrow().as_ref() {
                    if t.interval() != want {
                        t.set_interval(want);
                    }
                }
            });
        });
        *t.borrow_mut() = Some(timer);
    });
}

fn tower_tap(ui: &AppWindow) {
    let res = TOWER.with(|t| {
        let mut t = t.borrow_mut();
        let t = t.as_mut()?;
        let level = t.blocks.len();
        let was_started = t.started;
        let alive = t.drop_block();
        Some((was_started, alive, t.cut.map(|c| block(&c, level)), t.perfect, t.best, t.over))
    });
    let Some((was_started, alive, cut, perfect, best, over)) = res else { return };
    push_tower(ui);
    if !was_started {
        start_tick();
        return;
    }
    let g = ui.global::<Games>();
    if let Some(c) = cut {
        g.set_tower_cut(c);
        g.set_tower_cut_fall(false);
        g.set_tower_cut_show(true);
        later(20, |ui| ui.global::<Games>().set_tower_cut_fall(true));
        later(760, |ui| ui.global::<Games>().set_tower_cut_show(false));
    }
    if perfect {
        g.set_tower_perfect_gen(1);
        later(260, |ui| ui.global::<Games>().set_tower_perfect_gen(0));
        crate::feedback::vibrate(28);
    } else if alive {
        crate::feedback::vibrate(10);
    }
    if over {
        crate::feedback::vibrate(90);
        save("tower_best", best.to_string());
    }
}

pub fn wire(ui: &AppWindow, _st: &Shared) {
    let g = ui.global::<Games>();
    // 2048
    new_twenty(ui);
    g.on_tw_swipe(|dir| {
        let Some(ui) = controller::ui_handle() else { return };
        let r = TW.with(|t| {
            let mut t = t.borrow_mut();
            let t = t.as_mut()?;
            let old = t.best;
            let moved = t.slide(dir as u8);
            Some((moved, t.gain, (t.best != old).then_some(t.best)))
        });
        let Some((moved, gain, best)) = r else { return };
        if !moved {
            return;
        }
        if let Some(b) = best {
            save("2048_best", b.to_string());
        }
        // step 1: slide (merged pop, new tiles still tiny); step 2: settle
        push_tw(&ui, false);
        later(120, |ui| push_tw(ui, true));
        if gain > 0 {
            let g = ui.global::<Games>();
            g.set_tw_gain(gain as i32);
            g.set_tw_gain_gen(1);
            later(420, |ui| ui.global::<Games>().set_tw_gain_gen(0));
            crate::feedback::vibrate(8);
        }
    });
    g.on_tw_new(|| {
        if let Some(ui) = controller::ui_handle() {
            new_twenty(&ui);
        }
    });
    // Tower
    let best: u32 = pref("tower_best").and_then(|v| v.parse().ok()).unwrap_or(0);
    TOWER.with(|x| *x.borrow_mut() = Some(Tower::new(best)));
    push_tower(ui);
    g.on_tower_tap(|| {
        if let Some(ui) = controller::ui_handle() {
            tower_tap(&ui);
        }
    });
    g.on_tower_new(|| {
        let Some(ui) = controller::ui_handle() else { return };
        let best = TOWER.with(|t| t.borrow().as_ref().map(|t| t.best).unwrap_or(0));
        let mut t = Tower::new(best);
        t.started = true;
        TOWER.with(|x| *x.borrow_mut() = Some(t));
        ui.global::<Games>().set_tower_cut_show(false);
        push_tower(&ui);
        start_tick();
    });
}

/// Tower for the previews: a tower in progress
pub fn preview_tower(ui: &AppWindow, height: usize) {
    TOWER.with(|t| {
        let mut x = Tower::new(23);
        x.drop_block();
        for i in 0..height {
            let top = *x.blocks.last().unwrap();
            x.cur.x = top.x + if i % 4 == 0 { 0.5 } else { 3.0 };
            x.drop_block();
        }
        x.cur.x = 30.0;
        *t.borrow_mut() = Some(x);
    });
    push_tower(ui);
}
