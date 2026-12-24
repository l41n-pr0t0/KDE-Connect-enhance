//! The phone's photos and its wallpaper in the window (ADR-066): a tab with all photos, by day, one
//! of them large over everything, and the wallpaper behind the window. The service asks the phone
//! and hands over files; this draws them.

use super::*;
use state::{Album, Photo};
use std::collections::BTreeSet;

/// Small pictures kept in memory; those on screen always are.
const KEEP: usize = 300;
/// New small pictures read for one frame of the window, so that scrolling stays smooth.
const PER_FRAME: usize = 6;
/// Asking again before this would only double the answers.
const PATIENCE: Duration = Duration::from_secs(15);

type Decoded = (u64, Option<egui::ColorImage>);

#[derive(Default)]
pub struct Photos {
    /// By file, with the frame it was last drawn in.
    small: HashMap<String, (Option<egui::TextureHandle>, u64)>,
    read: usize,
    asked: HashMap<String, Instant>,
    /// The photo shown large, its device, and its large picture once it is here.
    open: Option<(String, u64)>,
    large: Option<(u64, egui::TextureHandle)>,
    decoding: Option<Receiver<Decoded>>,
    /// The chosen ones, of one device.
    chosen: (String, BTreeSet<u64>),
    /// To go on the clipboard once its large picture is here: the device and the photo.
    copy: Option<(String, u64)>,
    /// The wallpaper: file, the colour it is mixed with, and the picture.
    wall: Option<(String, Color32, egui::TextureHandle)>,
}

fn decode(file: &str, most: u32) -> Option<image::RgbImage> {
    let i = image::open(file).ok()?;
    Some(if i.width().max(i.height()) > most { i.thumbnail(most, most) } else { i }.to_rgb8())
}

fn texture(ctx: &egui::Context, name: &str, i: &image::RgbImage) -> egui::TextureHandle {
    ctx.load_texture(name, pixels(i), egui::TextureOptions::LINEAR)
}

fn pixels(i: &image::RgbImage) -> egui::ColorImage {
    egui::ColorImage::from_rgb([i.width() as usize, i.height() as usize], i.as_raw())
}

/// The part of a picture that fills `to` without stretching it.
fn cover(size: Vec2, to: Vec2) -> Rect {
    let scale = (to.x / size.x).max(to.y / size.y);
    Rect::from_center_size(pos2(0.5, 0.5), to / (size * scale))
}

fn paint_cover(ui: &Ui, t: &egui::TextureHandle, r: Rect, radius: u8) {
    egui::Image::new((t.id(), r.size())).uv(cover(t.size_vec2(), r.size())).corner_radius(radius).paint_at(ui, r);
}

impl Photos {
    /// Once per frame, before anything is drawn.
    fn begin(&mut self, ctx: &egui::Context) {
        self.read = 0;
        let now = ctx.cumulative_frame_nr();
        if self.small.len() > KEEP {
            self.small.retain(|_, (_, seen)| *seen + 1 >= now);
        }
    }

    fn thumb(&mut self, ctx: &egui::Context, file: &str) -> Option<egui::TextureHandle> {
        let now = ctx.cumulative_frame_nr();
        if let Some((t, seen)) = self.small.get_mut(file) {
            *seen = now;
            return t.clone();
        }
        if self.read >= PER_FRAME {
            ctx.request_repaint();
            return None;
        }
        self.read += 1;
        let t = decode(file, 400).map(|i| texture(ctx, file, &i));
        self.small.insert(file.into(), (t.clone(), now));
        t
    }
}

impl App {
    pub fn photos_begin(&mut self, ctx: &egui::Context) {
        self.photos.begin(ctx);
        let Some((device, id)) = self.photos.copy.clone() else { return };
        let Some((_, _, file)) = self.state.viewed.as_ref().filter(|(d, i, _)| *d == device && *i == id) else { return };
        let picture = file.as_ref().and_then(|f| decode(f, 2048));
        self.photos.copy = None;
        self.state.say(if picture.is_some() { "Copied" } else { "This photo cannot be copied" });
        if let Some(p) = picture {
            ctx.copy_image(pixels(&p));
        }
    }

    /// Whether this device can show photos here at all.
    fn has_photos(&self, id: &str) -> bool {
        self.state.device(id).is_some_and(|d| !d.computer)
    }

    /// Asks for the newest photos, or for those after the last one here.
    fn ask_photos(&mut self, ctx: &egui::Context, id: &str, newest: bool) {
        if !self.state.device(id).is_some_and(|d| d.reachable) || self.waiting(id) {
            return;
        }
        let album = self.state.albums.get(id);
        let only = album.map_or("", |a| a.only.as_str());
        let line = match album.and_then(|a| a.list.last()) {
            Some(p) if !newest => format!("photos {id} {only} {} {}", p.at, p.id),
            _ => format!("photos {id} {only}"),
        };
        let album = self.state.albums.entry(id.into()).or_default();
        (album.waiting, album.error) = (true, None);
        self.photos.asked.insert(id.into(), Instant::now());
        ctx.request_repaint_after(PATIENCE);
        self.send(&line);
    }

    fn waiting(&self, id: &str) -> bool {
        self.state.albums.get(id).is_some_and(|a| a.waiting) && self.photos.asked.get(id).is_some_and(|t| t.elapsed() < PATIENCE)
    }

    /// Why there are no photos to see, or that they are on their way.
    fn photos_status(&mut self, ui: &mut Ui, id: &str) {
        let waiting = self.waiting(id);
        let reachable = self.state.device(id).is_some_and(|d| d.reachable);
        let album = self.state.albums.get(id);
        let empty = album.is_none_or(|a| a.list.is_empty());
        let (text, again) = match album.and_then(|a| a.error.as_deref()) {
            _ if self.state.no_photos.contains(id) => ("Update Knit on the phone, or turn on Photos in its plugins, to see them here", false),
            _ if waiting && empty => ("Loading photos", false),
            _ if waiting => return,
            Some("no-access") => ("On the phone, open Knit and allow All files access to see the photos here", true),
            Some("too-old") => ("This needs Android 11 or later on the phone", false),
            Some(_) => ("The photos did not arrive", true),
            None if !reachable && empty => ("Photos show here while the phone is connected", false),
            None if album.is_some_and(|a| a.waiting) => ("The phone did not answer", true),
            None if empty && album.is_some() => ("There are none on the phone", true),
            None => return,
        };
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(text).font(regular(13.0)).color(pal().soft));
            if again && reachable && link(ui, "Try again") {
                self.ask_photos(ui.ctx(), id, true);
            }
        });
    }

    /// One small picture; a click shows it large, or chooses it once another one is chosen.
    fn photo(&mut self, ui: &mut Ui, r: Rect, id: &str, p: &Photo) {
        let on = self.photos.chosen.1.contains(&p.id);
        let resp = ui.interact(r, egui::Id::unique(("photo", p.id)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &p.name));
        ui.painter().rect_filled(r, 3, look::wash(0.08));
        match p.file.as_ref().and_then(|f| self.photos.thumb(ui.ctx(), f)) {
            Some(t) => paint_cover(ui, &t, r, 3),
            None => paint_icon(ui.painter(), Icon::Media, Rect::from_center_size(r.center(), Vec2::splat(24.0)), pal().soft),
        }
        if p.video {
            let c = r.left_bottom() + vec2(20.0, -20.0);
            ui.painter().rect_filled(Rect::from_center_size(c, Vec2::splat(24.0)), 3, Color32::from_black_alpha(160));
            let at = |x, y| c + vec2(x, y);
            ui.painter().add(Shape::convex_polygon(vec![at(-3.5, -5.5), at(6.0, 0.0), at(-3.5, 5.5)], Color32::WHITE, Stroke::NONE));
        }
        // The box in its corner; larger to hit than to see.
        let corner = Rect::from_center_size(r.right_top() + vec2(-16.0, 16.0), Vec2::splat(32.0));
        let tick = ui.interact(corner, egui::Id::unique(("choose", p.id)), Sense::click());
        tick.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("Choose {}", p.name)));
        let hot = resp.hovered() || resp.has_focus() || tick.hovered() || tick.has_focus();
        if on || hot {
            ui.painter().rect_stroke(r, 3, Stroke::new(2.0, if on { pal().accent } else { Color32::from_white_alpha(120) }), StrokeKind::Inside);
            let b = Rect::from_center_size(corner.center(), Vec2::splat(20.0));
            let fill = if on { pal().accent } else { Color32::from_black_alpha(140) };
            ui.painter().rect(b, 3, fill, Stroke::new(1.0, if on { pal().accent } else { Color32::WHITE }), StrokeKind::Inside);
            if on {
                paint_icon(ui.painter(), Icon::Check, b.shrink(3.0), pal().on_accent);
            }
        }
        let chose = tick.on_hover_text("Choose").on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        let clicked = resp.on_hover_text(&p.name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        if chose || clicked && !self.photos.chosen.1.is_empty() {
            if !self.photos.chosen.1.remove(&p.id) {
                self.photos.chosen.1.insert(p.id);
            }
        } else if clicked {
            self.open_photo(id, p.id);
        }
    }

    /// Which photos to show, and what to do with the chosen ones.
    fn photos_bar(&mut self, ui: &mut Ui, id: &str) {
        let now = self.state.albums.get(id).map_or(String::new(), |a| a.only.clone());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (only, name) in [("", "All"), ("camera", "Camera"), ("screenshots", "Screenshots")] {
                let on = now == only;
                let b = button(name, false).fill(look::wash(if on { 0.2 } else { 0.0 })).selected(false);
                if ui.add(b).clicked() && !on {
                    self.state.albums.insert(id.into(), Album { only: only.into(), ..Default::default() });
                    self.photos.chosen.1.clear();
                    self.ask_photos(ui.ctx(), id, true);
                }
            }
            if icon_button(ui, Icon::Refresh, "Look for new photos").clicked() {
                self.ask_photos(ui.ctx(), id, true);
            }
            let chosen = self.photos.chosen.1.clone();
            if chosen.is_empty() {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(button("Save to this computer", true)).on_hover_text("Copies the originals to Downloads").clicked() {
                    for p in &chosen {
                        self.send(&format!("photo-save {id} {p}"));
                    }
                    self.state.say(format!("Saving {}", chosen.len()));
                    self.photos.chosen.1.clear();
                }
                let video = |p: &u64| self.state.albums.get(id).is_some_and(|a| a.list.iter().any(|i| i.id == *p && i.video));
                if let Some(p) = chosen.first().copied().filter(|p| chosen.len() == 1 && !video(p))
                    && ui.add(button("Copy", false)).on_hover_text("Puts it on this computer's clipboard").clicked()
                {
                    self.state.viewed = None;
                    self.photos.copy = Some((id.into(), p));
                    self.send(&format!("photo-view {id} {p}"));
                    self.photos.chosen.1.clear();
                }
                if link(ui, "Clear") {
                    self.photos.chosen.1.clear();
                }
                ui.label(egui::RichText::new(format!("{} selected", chosen.len())).font(regular(13.0)).color(pal().soft));
            });
        });
    }

    /// All of them, by day. More come as the end of the list comes into view.
    pub fn photos_page(&mut self, ui: &mut Ui) {
        let Some(id) = self.current.clone().filter(|id| self.has_photos(id)) else {
            self.page = Page::Device;
            return;
        };
        if self.photos.chosen.0 != id {
            self.photos.chosen = (id.clone(), BTreeSet::new());
        }
        if !self.state.albums.contains_key(&id) && !self.state.no_photos.contains(&id) {
            self.ask_photos(ui.ctx(), &id, true);
        }
        ui.spacing_mut().item_spacing.y = 12.0;
        self.photos_bar(ui, &id);
        self.photos_status(ui, &id);
        // Taken out while it is drawn, as it can be thousands long.
        let list = self.state.albums.get_mut(&id).map(|a| std::mem::take(&mut a.list)).unwrap_or_default();
        let today = self.state.albums.get(&id).map_or(0, |a| a.today);
        let gap = 6.0;
        let cols = ((ui.available_width() + gap) / (134.0 + gap)).floor().max(1.0);
        let side = (ui.available_width() - gap * (cols - 1.0)) / cols;
        let step = side + gap;
        let (lines, height) = by_day(&list, cols as usize, step);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let seen = ui.clip_rect().intersect(area);
        for (y, line) in &lines {
            let y = area.top() + y;
            if !seen.is_positive() || y > seen.bottom() || y + step < seen.top() {
                continue;
            }
            match line {
                Line::Day(day) => {
                    let ink = pal().text;
                    ui.painter().text(pos2(area.left(), y + DAY - 8.0), Align2::LEFT_BOTTOM, day_name(*day, today), semibold(13.0), ink);
                }
                Line::Photos(some) => {
                    for (col, p) in list[some.clone()].iter().enumerate() {
                        let at = pos2(area.left() + col as f32 * step, y);
                        self.photo(ui, Rect::from_min_size(at, Vec2::splat(side)), &id, p);
                    }
                }
            }
        }
        let mut more = false;
        if let Some(a) = self.state.albums.get_mut(&id) {
            a.list = list;
            more = a.more && a.error.is_none();
        }
        if more && area.bottom() < ui.clip_rect().bottom() + 3.0 * step {
            self.ask_photos(ui.ctx(), &id, false);
        }
        if more && self.waiting(&id) {
            ui.vertical_centered(|ui| ui.add(egui::Spinner::new().color(pal().accent)));
        }
    }

    fn open_photo(&mut self, device: &str, id: u64) {
        self.photos.open = Some((device.into(), id));
        self.photos.large = None;
        self.photos.decoding = None;
        self.state.viewed = None;
        self.send(&format!("photo-view {device} {id}"));
    }

    /// One photo over the whole window: arrows go on to the next, Escape closes it.
    pub fn photo_viewer(&mut self, ctx: &egui::Context) {
        let Some((device, id)) = self.photos.open.clone() else { return };
        let list = self.state.albums.get(&device).map_or(&[][..], |a| &a.list);
        // It may have been deleted on the phone meanwhile.
        let Some(at) = list.iter().position(|p| p.id == id) else {
            self.photos.open = None;
            return;
        };
        let p = list[at].clone();
        let (before, after) = (at.checked_sub(1).map(|i| list[i].id), list.get(at + 1).map(|p| p.id));

        let failed = matches!(&self.state.viewed, Some((d, i, None)) if *d == device && *i == id);
        if let Some((d, i, Some(file))) = &self.state.viewed
            && *d == device
            && *i == id
            && self.photos.large.is_none()
            && self.photos.decoding.is_none()
        {
            let (tx, rx) = channel();
            let (file, ctx) = (file.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send((id, decode(&file, 2048).map(|i| pixels(&i))));
                ctx.request_repaint();
            });
            self.photos.decoding = Some(rx);
        }
        if let Some((i, Some(image))) = self.photos.decoding.as_ref().and_then(|r| r.try_recv().ok())
            && i == id
        {
            self.photos.large = Some((id, ctx.load_texture("photo", image, egui::TextureOptions::LINEAR)));
        }
        let small = p.file.as_ref().and_then(|f| self.photos.thumb(ctx, f));
        let large = self.photos.large.as_ref().filter(|(i, _)| *i == id).map(|(_, t)| t.clone());

        let all = ctx.content_rect();
        let (mut close, mut go, mut save) = (false, None, false);
        let modal = egui::Modal::new(egui::Id::unique("photo-viewer")).backdrop_color(Color32::from_black_alpha(235)).frame(egui::Frame::NONE);
        let shown = modal.show(ctx, |ui| {
            let (r, back) = ui.allocate_exact_size(all.size(), Sense::click());
            let (bar, rest) = r.split_top_bottom_at_y(r.top() + 60.0);
            let room = rest.shrink2(vec2(72.0, 20.0));
            let mut picture = Rect::NOTHING;
            if let Some(t) = large.as_ref().or(small.as_ref()) {
                let size = t.size_vec2();
                let fit = (room.width() / size.x).min(room.height() / size.y);
                // Its own size is enough once the large one is here.
                let scale = if large.is_some() { fit.min(1.0 / ctx.pixels_per_point()) } else { fit };
                picture = Rect::from_center_size(room.center(), size * scale);
                egui::Image::new((t.id(), picture.size())).paint_at(ui, picture);
            }
            if large.is_none() && !failed {
                egui::Spinner::new().color(Color32::WHITE).paint_at(ui, Rect::from_center_size(room.center(), Vec2::splat(28.0)));
            }
            let bar = &mut ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(20.0, 12.0))));
            // White on black here, in every theme.
            let v = bar.visuals_mut();
            v.override_text_color = Some(Color32::WHITE);
            v.widgets.inactive.weak_bg_fill = Color32::from_white_alpha(30);
            v.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(60);
            v.widgets.active.weak_bg_fill = Color32::from_white_alpha(80);
            bar.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.button("Close").clicked();
                save = ui.button(if p.video { "Save video" } else { "Save photo" }).on_hover_text("Copies the original to Downloads").clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&p.name).font(semibold(14.0)).color(Color32::WHITE)).truncate());
                });
            });
            for (target, x, points, name) in
                [(before, r.left() + 36.0, [4.0, -4.0, 4.0], "Newer"), (after, r.right() - 36.0, [-4.0, 4.0, -4.0], "Older")]
            {
                let Some(target) = target else { continue };
                let b = Rect::from_center_size(pos2(x, room.center().y), Vec2::splat(44.0));
                let resp = ui.interact(b, egui::Id::unique(("photo-go", name)), Sense::click()).on_hover_text(name);
                if resp.hovered() {
                    ui.painter().rect_filled(b, 8, Color32::from_white_alpha(30));
                }
                let line = points.iter().zip([-8.0, 0.0, 8.0]).map(|(x, y)| b.center() + vec2(*x, y)).collect();
                ui.painter().add(Shape::line(line, Stroke::new(2.0, Color32::WHITE)));
                if resp.clicked() {
                    go = Some(target);
                }
            }
            // A click beside the picture closes it.
            close |= back.clicked() && back.interact_pointer_pos().is_some_and(|at| !picture.contains(at));
        });
        ctx.input(|i| {
            if i.key_pressed(egui::Key::ArrowLeft) {
                go = before;
            } else if i.key_pressed(egui::Key::ArrowRight) {
                go = after;
            }
        });
        if save {
            self.send(&format!("photo-save {device} {id}"));
            self.state.say(format!("Saving {}", p.name));
        }
        if close || shown.should_close() {
            (self.photos.open, self.photos.large, self.photos.decoding) = (None, None, None);
        } else if let Some(next) = go {
            self.open_photo(&device, next);
        }
    }

    /// The current device's wallpaper behind the whole window, mixed into its own colour.
    pub fn wallpaper(&mut self, ui: &Ui, area: Rect) {
        let wall = self.current.as_ref().filter(|_| self.look.wallpaper).and_then(|id| self.state.wallpapers.get(id));
        let Some(file) = wall.cloned() else { return };
        let bg = pal().bg;
        if self.photos.wall.as_ref().is_none_or(|(f, c, _)| *f != file || *c != bg) {
            let Some(mut mixed) = decode(&file, 1600) else { return };
            for p in mixed.pixels_mut() {
                let [r, g, b, _] = look::behind(bg, Color32::from_rgb(p[0], p[1], p[2])).to_array();
                *p = image::Rgb([r, g, b]);
            }
            self.photos.wall = Some((file, bg, texture(ui.ctx(), "wallpaper", &mixed)));
        }
        if let Some((_, _, t)) = &self.photos.wall {
            paint_cover(ui, t, area, 0);
        }
    }
}

/// Room for a day's name above its photos.
const DAY: f32 = 38.0;

#[derive(Debug, PartialEq)]
enum Line {
    Day(i64),
    /// Which ones of the list are side by side.
    Photos(std::ops::Range<usize>),
}

/// The lines of the page, each with its distance from the top, and how high they are together.
fn by_day(list: &[Photo], cols: usize, step: f32) -> (Vec<(f32, Line)>, f32) {
    let (mut lines, mut y, mut from) = (Vec::new(), 0.0, 0);
    for day in list.chunk_by(|a, b| a.day == b.day) {
        lines.push((y, Line::Day(day[0].day)));
        y += DAY;
        let end = from + day.len();
        while from < end {
            let to = (from + cols).min(end);
            lines.push((y, Line::Photos(from..to)));
            (from, y) = (to, y + step);
        }
    }
    (lines, y)
}

/// "Today", "Yesterday", "21 December" or, in another year, "21 December 2025".
fn day_name(day: i64, today: i64) -> String {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    // Howard Hinnant's civil_from_days: years start in March, so that a leap day ends one.
    let date = |days: i64| {
        let z = days + 719_468;
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 2 } else { mp - 10 });
        (yoe + z.div_euclid(146_097) * 400 + i64::from(m < 2), m as usize, d)
    };
    let ((y, m, d), (this_year, ..)) = (date(day), date(today));
    match today - day {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if y == this_year => format!("{d} {}", MONTHS[m]),
        _ => format!("{d} {} {y}", MONTHS[m]),
    }
}

impl Album {
    /// Takes a page in: the newest ones replace what they cover, older ones go to the end.
    pub fn page(&mut self, first: bool, more: bool, items: Vec<Photo>) {
        let key = |p: &Photo| (p.at, p.id);
        if first {
            let mut old = std::mem::take(&mut self.list);
            match items.last() {
                // The page reaches what is here: no gap between them.
                Some(last) if more && old.first().is_some_and(|p| key(p) >= key(last)) => old.retain(|p| key(p) < key(last)),
                _ => old.clear(),
            }
            if old.is_empty() {
                self.more = more;
            }
            self.list = items;
            self.list.append(&mut old);
        } else {
            let last = self.list.last().map(key);
            self.list.extend(items.into_iter().filter(|p| last.is_none_or(|l| key(p) < l)));
            self.more = more;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_join_without_gaps_or_doubles() {
        let p = |id: u64| Photo { id, at: 100 + id, ..Default::default() };
        let ids = |a: &Album| a.list.iter().map(|p| p.id).collect::<Vec<_>>();
        let mut a = Album::default();
        a.page(true, true, vec![p(9), p(8)]);
        a.page(false, true, vec![p(7), p(6)]);
        a.page(false, true, vec![p(7), p(6)]);
        assert_eq!((ids(&a), a.more), (vec![9, 8, 7, 6], true));
        // A new photo, and 8 was deleted.
        a.page(true, true, vec![p(10), p(9)]);
        assert_eq!(ids(&a), [10, 9, 8, 7, 6], "8 is older than the page: the next look at it finds out");
        a.page(true, true, vec![p(10), p(7)]);
        assert_eq!(ids(&a), [10, 7, 6]);
        a.page(false, false, vec![p(5)]);
        assert!(!a.more);
        a.page(true, true, vec![p(11), p(10)]);
        assert!(!a.more, "the end is still here");
        // More new ones than a page: the rest is asked for again, as there would be a gap.
        a.page(true, true, vec![p(20), p(19)]);
        assert_eq!((ids(&a), a.more), (vec![20, 19], true));
        a.page(true, false, vec![p(20)]);
        assert_eq!((ids(&a), a.more), (vec![20], false));
    }

    #[test]
    fn photos_are_under_their_day() {
        let list: Vec<_> = [5, 5, 5, 4].map(|day| Photo { day, ..Default::default() }).into();
        let (lines, height) = by_day(&list, 2, 100.0);
        let what: Vec<_> = lines.into_iter().map(|(_, l)| l).collect();
        assert_eq!(what, [Line::Day(5), Line::Photos(0..2), Line::Photos(2..3), Line::Day(4), Line::Photos(3..4)]);
        assert_eq!(height, 300.0 + 2.0 * DAY);
        let names = [20_811, 20_810, 20_808, 20_453, 19_782, 0].map(|d| day_name(d, 20_811));
        assert_eq!(names, ["Today", "Yesterday", "21 December", "31 December 2025", "29 February 2024", "1 January 1970"].map(String::from));
    }

    #[test]
    fn a_picture_covers_without_stretching() {
        let uv = cover(vec2(1000.0, 2000.0), vec2(100.0, 100.0));
        assert!((uv.width() - 1.0).abs() < 1e-5 && (uv.height() - 0.5).abs() < 1e-5);
    }
}
