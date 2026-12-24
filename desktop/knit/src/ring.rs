//! The ringing screen, as on the phone (Find.kt): who is looking, a pulsing bell, Found it.
//! An open window turns into it; otherwise the tray opens it as a window of its own
//! (`knit --ring`), which goes when the ringing ends.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, vec2};

use crate::state::State;
use crate::look::{Look, pal};
use crate::{Writer, bold, keep_connected, semibold, send};

/// Fills what is left of `ui`; true when Found it was pressed.
pub fn screen(ui: &mut Ui, state: &State) -> bool {
    let name = state.ringing_for.as_ref().and_then(|id| state.device(id)).map_or("Your phone", |d| &d.name);
    let all = ui.available_rect_before_wrap();
    ui.painter().rect_filled(all, 0, pal().bg);
    let inner = all.shrink2(vec2(24.0, 32.0));
    let p = ui.painter().clone();

    let mut title = egui::text::LayoutJob::simple(
        format!("{name} is looking for this computer"),
        bold(34.0),
        pal().text,
        inner.width().min(560.0),
    );
    title.halign = egui::Align::Center;
    let title = p.layout_job(title);
    let top = inner.top() + (all.height() * 0.05).min(40.0);
    let bottom = top + title.size().y;
    p.galley(Pos2::new(inner.center().x, top), title, pal().text);

    let button = Rect::from_min_max(Pos2::new(inner.left(), inner.bottom() - 64.0), inner.max);
    let button = Rect::from_center_size(button.center(), vec2(button.width().min(400.0), 64.0));

    // The phone's sizes, smaller in a low window.
    let middle = Rect::from_min_max(Pos2::new(inner.left(), bottom), Pos2::new(inner.right(), button.top()));
    let k = (middle.height() / 340.0).min(1.0);
    let c = middle.center();
    let t = (ui.input(|i| i.time) / 2.0).fract() as f32;
    p.circle_stroke(c, 130.0 * k, Stroke::new(1.0, pal().accent.gamma_multiply(0.2)));
    p.circle_stroke(c, 100.0 * (0.6 + t) * k, Stroke::new(2.0, pal().accent.gamma_multiply(0.9 * (1.0 - t))));
    p.circle(c, 60.0 * k, pal().accent.gamma_multiply(0.14), Stroke::new(1.5, pal().accent));
    bell(&p, c, 44.0 * k);
    ui.ctx().request_repaint();

    let found = ui.interact(button, ui.scope_id().with("found"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if found.hovered() { pal().accent.lerp_to_gamma(Color32::WHITE, 0.12) } else { pal().accent };
    p.rect_filled(button, 32, fill);
    p.text(button.center(), Align2::CENTER_CENTER, "Found it", semibold(17.0), pal().on_accent);
    found.clicked()
}

/// The phone's bell (Icons.BELL, drawn on 24 × 24).
fn bell(p: &egui::Painter, center: Pos2, size: f32) {
    let at = |x: f32, y: f32| center + vec2(x - 12.0, y - 12.0) * (size / 24.0);
    let arc = |cx: f32, cy: f32, r: f32, from: f32, to: f32| {
        (0..=24).map(move |i| (from + (to - from) * i as f32 / 24.0).to_radians()).map(move |a| (cx + r * a.cos(), cy + r * a.sin()))
    };
    // The left side, from the shoulder down to the rim; the right side mirrors it.
    let side: Vec<(f32, f32)> = (0..=16)
        .map(|i| {
            let (t, u) = (i as f32 / 16.0, 1.0 - i as f32 / 16.0);
            let q = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
            (q(6.0, 6.0, 3.0, 3.0), q(8.0, 15.0, 17.0, 17.0))
        })
        .collect();
    let body = side.iter().rev().copied().chain(arc(12.0, 8.0, 6.0, 180.0, 360.0)).chain(side.iter().map(|(x, y)| (24.0 - x, *y)));
    let s = Stroke::new(size / 24.0 * 2.0, pal().accent);
    p.add(Shape::closed_line(body.map(|(x, y)| at(x, y)).collect(), s));
    p.add(Shape::line(arc(12.0, 20.0, 2.0, 30.0, 150.0).map(|(x, y)| at(x, y)).collect(), s));
}

struct Ring {
    state: State,
    lines: Receiver<Option<String>>,
    writer: Writer,
    opened: Instant,
    rang: bool,
}

impl eframe::App for Ring {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        while let Ok(line) = self.lines.try_recv() {
            match line {
                None => ["devices", "ringing"].into_iter().for_each(|w| send(&self.writer, w)),
                Some(line) => {
                    // Its answers ask for lists only the main window shows.
                    self.state.apply(&line);
                }
            }
        }
        self.rang |= self.state.ringing;
        let over = if self.rang { !self.state.ringing } else { self.opened.elapsed() > Duration::from_secs(5) };
        let found = screen(ui, &self.state);
        // Closing the window stops the ringing too.
        if found || ui.input(|i| i.viewport().close_requested()) {
            send(&self.writer, "found");
        }
        if found || over {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// `knit --ring`: only this screen, above other windows.
pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Knit")
            .with_app_id("io.github.l41n_pr0t0.klink")
            .with_inner_size([400.0, 700.0])
            .with_min_inner_size([320.0, 420.0])
            .with_always_on_top(),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Knit",
        options,
        Box::new(|cc| {
            crate::load_fonts(&cc.egui_ctx);
            Look::load().apply(&cc.egui_ctx);
            let (tx, lines) = channel();
            let writer = Arc::new(Mutex::new(None));
            let ctx = cc.egui_ctx.clone();
            keep_connected(move || ctx.request_repaint(), tx, writer.clone());
            Ok(Box::new(Ring { state: State::default(), lines, writer, opened: Instant::now(), rang: false }))
        }),
    )
}
