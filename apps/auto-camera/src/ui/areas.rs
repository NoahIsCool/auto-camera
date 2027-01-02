//! The form that marks the areas of a camera's picture to ignore (spec
//! M6): rectangles dragged on the picture itself.
//!
//! # Theory
//!
//! What a camera sees beside the show (the audience, a screen that
//! repeats the speaker, a photo on the wall) cannot be told to a prompt,
//! so the operator points at it: they drag a rectangle over it on the
//! source's own picture, and what a detector finds inside makes no
//! subject from then on ([`ac_core::IgnoredAreas`]). The form draws a
//! rectangle of the shape of the camera's picture, and a place on it, as
//! a fraction of its width and height, is the engine's own coordinate.
//! What it shows there is the source's wide shot, the one picture of a
//! source the engine renders for the window. A wide shot is as much of
//! the camera's picture as the program's shape takes
//! ([`ac_engine::ShotView::crop`]): all of it for a camera of the
//! program's shape, the middle of it for any other (a 4 by 3 camera under
//! a 16 by 9 program loses an eighth at the top and at the bottom). So
//! the thumbnail is painted where its crop lies on the picture and the
//! rest stays dark, and says so: the detector looks there too, and an
//! area can be dragged there.
//!
//! Marking gives subjects up, so the form shows what it would do before
//! it does anything. Every subject of the source is outlined on the
//! picture, in amber when the rectangles as drawn would take it, by the
//! engine's own rule (four fifths of its box inside them, or of the box
//! the detector last gave it: [`lines::taken`]), and the line under the
//! picture counts them. Nothing is sent while the operator
//! draws: a rectangle drawn by mistake is removed again at no cost.
//! Apply hands over the lists that changed ([`Action::Apply`]); the shell
//! sends them to the engine and writes them into the studio file
//! ([`crate::ui::shell`]), and where that file is not the window's to
//! change the form says beforehand that the areas will not be saved.
//!
//! A subject's own menu opens the form with a rectangle already drawn
//! around that subject ([`Ask::around`], [`around`]): "whatever this is,
//! leave it out" is then two clicks. The rectangle reaches a little past
//! the box, since the tracker's box moves and four fifths of it must
//! stay inside.
//!
//! The numbers are rounded to a thousandth of the picture, a pixel or two
//! of a 1080p one, before the form holds them. So the engine is sent, and
//! the studio file is written, exactly what the form shows, and the file
//! holds short numbers.
//!
//! The form must fit the window it is drawn over, down to the smallest
//! the window can be, or its Apply and Cancel are out of reach (with an
//! area drawn, neither Escape nor a click beside the form closes it).
//! Its picture and its list are the two parts that can give: the picture
//! is drawn smaller in a low window, and the list scrolls beyond the room
//! left for it ([`geometry::tallest`], [`geometry::list_room`]). What the
//! rest of the form needs depends on what it says (a choice of camera, a
//! note that wraps), so the form measures it as it draws and sizes the
//! next frame by it.
//!
//! # Invariants
//!
//! * Every list the form holds is one the engine takes: at most
//!   [`IgnoredAreas::MAX`] rectangles, each with a part inside the
//!   picture and a width and height above zero; a dragged one lies
//!   wholly inside and is at least [`geometry::SMALLEST`] a side.
//! * [`Action::Apply`] names exactly the sources whose list differs from
//!   the one the form opened on, and Apply is off while there is none,
//!   unless it has areas of an earlier Apply to save ([`Saving::Owed`]).
//! * The form sends nothing and reads or writes no file.
//! * The form is no taller than the window allows, down to a window as
//!   low as the app's smallest ([`geometry::tallest`] and
//!   [`geometry::list_room`]): its first frame by the most a form needs
//!   around its picture and list ([`geometry::AROUND_AT_MOST`]), every
//!   later one by what the frame before measured.

use ac_core::{IgnoredAreas, Rect, SourceId};
use ac_director::CandidateKind;
use ac_engine::{EngineSnapshot, ShotView, SubjectView};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, RichText, ScrollArea, Sense, Stroke, StrokeKind,
    Ui, pos2, vec2,
};

use self::geometry::{
    AROUND_AT_MOST, around, at, dragged, list_room, on, picture_size, placed, tallest, whole,
};
use self::lines::{
    area_line, full_line, marked_line, outcome, picture_name, remove_name, taken, unsaved_line,
};
use super::textures::Textures;
use super::theme;

pub mod geometry;
pub mod lines;

/// The form's width, which is the widest its picture is drawn, in points.
pub const WIDTH: f32 = 640.0;
/// The form's name above its heading.
pub const TITLE: &str = "Areas to ignore";
/// The button that puts the areas to use.
pub const APPLY: &str = "Apply";
/// The button that leaves everything as it was.
pub const CANCEL: &str = "Cancel";
/// What the form is for, under its heading.
const HELP: &str = "Drag on the picture to mark what is not the show: a screen, a photo on the \
                    wall, the audience. What a prompt finds inside a marked area makes no subject.";
/// The button that opens the form, at the end of the Subjects panel's
/// heading, and the same entry in a wide shot's menu.
pub const OPEN: &str = "Areas to ignore…";
/// What that button is for, as its hover text says.
const OPEN_HOVER: &str = "Mark parts of a camera's picture where nothing is to be found: a \
                          screen, a photo on the wall, the audience.";
/// The entry of a subject shot's menu that opens the form with an area
/// drawn around that subject.
pub const IGNORE_ITS_AREA: &str = "Ignore the area it is in…";
/// What Apply does where the areas are saved.
pub const SAVED: &str = "Apply puts the areas to use at once and saves them with the studio.";
/// What Apply does where it also has areas to save that an earlier Apply
/// could not.
pub const OWED: &str = "Areas marked earlier are in use but could not be saved then. Apply saves \
                        them too.";
/// What the form says under a picture whose wide shot does not show all
/// of it.
pub const BANDS: &str = "The dark bands are parts of this camera's picture that its wide shot \
                         leaves out. Subjects are found there too.";
/// What the picture's place says before the source has delivered one.
const NO_PICTURE: &str = "No picture from this camera yet";

/// What opens the form.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// The source whose picture the form opens on.
    pub source: SourceId,
    /// A subject's box to draw an area around as the form opens, when it
    /// was opened for that subject.
    pub around: Option<Rect>,
}

/// What Apply does about keeping the areas, as the shell that opens the
/// form will have it.
#[derive(Debug, Clone, PartialEq)]
pub enum Saving {
    /// It writes them into the studio file.
    Saved,
    /// It writes them, and with them areas that are in use since an
    /// earlier Apply that could not write them; so there is something to
    /// apply although nothing is drawn.
    Owed,
    /// It does not write them, for this reason (a sentence).
    Unsaved(String),
}

/// What the operator answered in the form.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Put these lists to use: each source whose list changed, with its
    /// new list whole.
    Apply(Vec<(SourceId, Vec<Rect>)>),
    /// Leave the areas as they were.
    Cancel,
}

/// One source in the form.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    /// Its id.
    id: SourceId,
    /// Its name, as the operator knows it.
    name: String,
    /// The list the form opened on: the engine's then.
    opened: Vec<Rect>,
    /// The list as drawn.
    rects: Vec<Rect>,
}

/// A drag that draws a rectangle: where it began and where the pointer
/// was last, as fractions of the picture.
type Drag = ((f64, f64), (f64, f64));

/// The form; see the module docs.
#[derive(Debug)]
pub struct AreasForm {
    /// The studio's sources, in its order.
    entries: Vec<Entry>,
    /// Which of them is shown.
    shown: usize,
    /// The rectangle being dragged, if any.
    drag: Option<Drag>,
    /// What Apply does about keeping the areas.
    saving: Saving,
    /// The height the form needed beside its picture and its list when
    /// it was last drawn, in points; its most before that.
    around: f32,
    /// The picture's texture.
    textures: Textures,
}

impl AreasForm {
    /// A form on the sources of `snap` and the areas each ignores now,
    /// opened as `ask` says, whose Apply keeps the areas as `saving` says.
    pub fn new(snap: &EngineSnapshot, ask: &Ask, saving: Saving) -> Self {
        let mut entries: Vec<Entry> = snap
            .sources
            .iter()
            .map(|s| Entry {
                id: s.id.clone(),
                name: s.name.clone(),
                opened: s.ignore.clone(),
                rects: s.ignore.clone(),
            })
            .collect();
        let shown = entries
            .iter()
            .position(|e| e.id == ask.source)
            .unwrap_or_default();
        if let Some(entry) = entries.get_mut(shown)
            && entry.id == ask.source
            && entry.rects.len() < IgnoredAreas::MAX
            && let Some(area) = ask.around.as_ref().and_then(around)
        {
            entry.rects.push(area);
        }
        Self {
            entries,
            shown,
            drag: None,
            saving,
            around: AROUND_AT_MOST,
            textures: Textures::default(),
        }
    }

    /// Whether any list differs from the one the form opened on: what the
    /// operator would lose by leaving the form, so the shell does not
    /// take a click beside it or Escape as Cancel while it is so.
    pub fn edited(&self) -> bool {
        self.entries.iter().any(|e| e.rects != e.opened)
    }

    /// The lists that changed, as [`Action::Apply`] gives them (none
    /// when Apply only saves what an earlier one could not).
    pub fn changes(&self) -> Vec<(SourceId, Vec<Rect>)> {
        self.entries
            .iter()
            .filter(|e| e.rects != e.opened)
            .map(|e| (e.id.clone(), e.rects.clone()))
            .collect()
    }

    /// Draws the form into `ui` over the studio that `snap` shows, and
    /// returns the operator's answer, if they gave one this frame.
    pub fn show(&mut self, ui: &mut Ui, snap: &EngineSnapshot) -> Option<Action> {
        ui.set_width(WIDTH);
        let top = ui.cursor().top();
        let window = ui.ctx().content_rect().height();
        ui.label(theme::caps(ui, TITLE));
        ui.add_space(2.0);
        ui.label(
            theme::semibold(ui, "What should a camera leave out?", theme::LARGE)
                .color(theme::TEXT_STRONG),
        );
        ui.label(
            RichText::new(HELP)
                .color(theme::TEXT_WEAK)
                .size(theme::SMALL),
        );
        ui.add_space(8.0);
        if self.entries.len() > 1 {
            ui.horizontal(|ui| {
                for (i, entry) in self.entries.iter().enumerate() {
                    if ui
                        .selectable_value(&mut self.shown, i, &entry.name)
                        .changed()
                    {
                        self.drag = None;
                    }
                }
            });
            ui.add_space(6.0);
        }
        // The two parts that give way to a low window, and their height.
        let mut given = 0.0;
        if self.shown < self.entries.len() {
            let picture = self.picture(ui, snap, tallest(window, self.around));
            ui.add_space(6.0);
            let list = self.list(ui, snap, list_room(window, self.around, picture));
            given = picture + list;
        } else {
            ui.label(RichText::new("This studio has no camera.").color(theme::TEXT_WEAK));
        }
        ui.add_space(10.0);
        let action = self.footer(ui);
        self.around = ui.cursor().top() - top - given;
        action
    }

    /// The picture of the source shown, no taller than `tallest` points,
    /// with its areas, its subjects and the rectangle being dragged; a
    /// drag that ends adds its rectangle. Returns the picture's height.
    fn picture(&mut self, ui: &mut Ui, snap: &EngineSnapshot, tallest: f32) -> f32 {
        let Self {
            entries,
            shown,
            drag,
            textures,
            ..
        } = self;
        let entry = &mut entries[*shown];
        let source = snap.sources.iter().find(|s| s.id == entry.id);
        let size = picture_size(source.map_or((0, 0), |s| (s.width, s.height)), tallest);
        let (rect, response) = ui.allocate_exact_size(size, Sense::drag());
        let name = picture_name(&entry.name);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, &name));
        let painter = ui.painter_at(rect);
        let wide = wide_shot(snap, &entry.id);
        let crop = wide.map_or(Rect::FULL, |shot| shot.crop);
        let key = format!("areas/{}", entry.id.0);
        let mut bands = false;
        match textures.show(
            ui.ctx(),
            &key,
            wide.and_then(|shot| shot.thumbnail.as_ref()),
        ) {
            Some((id, _)) => {
                // The thumbnail is the wide shot's crop and lies where
                // that crop lies on the picture; the rest is not shown.
                painter.rect_filled(rect, CornerRadius::ZERO, theme::WELL);
                let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.image(id, placed(&crop, rect).intersect(rect), uv, Color32::WHITE);
                bands = !whole(&crop);
            }
            None => {
                painter.rect_filled(rect, CornerRadius::ZERO, theme::WELL);
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    NO_PICTURE,
                    FontId::proportional(theme::SMALL),
                    theme::TEXT_WEAK,
                );
            }
        }
        let full = entry.rects.len() >= IgnoredAreas::MAX;
        if let Some(pos) = response.interact_pointer_pos() {
            let here = at(pos, rect);
            if response.drag_started() {
                *drag = Some((here, here));
            } else if let Some((_, end)) = drag {
                *end = here;
            }
        }
        if response.drag_stopped()
            && let Some((from, to)) = drag.take()
            && !full
            && let Some(area) = dragged(from, to)
        {
            entry.rects.push(area);
        }
        let areas = IgnoredAreas::new(entry.rects.clone()).unwrap_or_default();
        for subject in snap.subjects.iter().filter(|s| s.source == entry.id) {
            draw_subject(ui, &painter, rect, subject, taken(subject, &areas));
        }
        for (i, area) in entry.rects.iter().enumerate() {
            draw_area(ui, &painter, rect, i, area);
        }
        if let Some((from, to)) = drag
            && !full
        {
            let shape = egui::Rect::from_two_pos(on(*from, rect), on(*to, rect));
            let color = match dragged(*from, *to) {
                Some(_) => theme::TEXT_STRONG,
                None => theme::TEXT_WEAK,
            };
            painter.rect_stroke(
                shape,
                CornerRadius::ZERO,
                Stroke::new(1.0, color),
                StrokeKind::Inside,
            );
        }
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, theme::BORDER),
            StrokeKind::Inside,
        );
        if bands {
            ui.label(
                RichText::new(BANDS)
                    .color(theme::TEXT_WEAK)
                    .size(theme::SMALL),
            );
        }
        size.y
    }

    /// Under the picture: what Apply would give up, and the areas of the
    /// source shown, each with its Remove, in at most `room` points of
    /// height, beyond which they scroll. Returns the height the rows
    /// take.
    fn list(&mut self, ui: &mut Ui, snap: &EngineSnapshot, room: f32) -> f32 {
        let entry = &mut self.entries[self.shown];
        let areas = IgnoredAreas::new(entry.rects.clone()).unwrap_or_default();
        let here: Vec<&SubjectView> = snap
            .subjects
            .iter()
            .filter(|s| s.source == entry.id)
            .collect();
        if let Some(line) = outcome(&here, &areas) {
            ui.label(RichText::new(line).color(theme::AMBER).size(theme::SMALL));
        }
        if entry.rects.is_empty() {
            ui.label(
                RichText::new("No area is marked on this camera.")
                    .color(theme::TEXT_WEAK)
                    .size(theme::SMALL),
            );
        }
        let mut removed = None;
        let mut rows = 0.0;
        if !entry.rects.is_empty() {
            let scroll = ScrollArea::vertical()
                .id_salt("areas")
                .max_height(room)
                .auto_shrink([false, true]);
            let before = ui.cursor().top();
            scroll.show(ui, |ui| {
                for (i, area) in entry.rects.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let remove = ui.small_button("Remove");
                        let name = remove_name(i);
                        remove.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name)
                        });
                        if remove.clicked() {
                            removed = Some(i);
                        }
                        ui.label(RichText::new(area_line(i, area)).size(theme::SMALL));
                    });
                }
            });
            // What the rows took of the form's height, which is less
            // than `room` while there are few of them.
            rows = (ui.cursor().top() - before - ui.spacing().item_spacing.y).max(0.0);
        }
        if let Some(i) = removed {
            entry.rects.remove(i);
        }
        if entry.rects.len() >= IgnoredAreas::MAX {
            ui.label(
                RichText::new(full_line())
                    .color(theme::TEXT_WEAK)
                    .size(theme::SMALL),
            );
        }
        rows
    }

    /// The form's last row: whether Apply saves, and Apply and Cancel.
    fn footer(&mut self, ui: &mut Ui) -> Option<Action> {
        let note = match &self.saving {
            Saving::Saved => RichText::new(SAVED).color(theme::TEXT_WEAK),
            Saving::Owed => RichText::new(OWED).color(theme::AMBER),
            Saving::Unsaved(why) => RichText::new(unsaved_line(why)).color(theme::AMBER),
        };
        ui.label(note.size(theme::SMALL));
        ui.add_space(6.0);
        let mut action = None;
        let footer = vec2(ui.available_width(), 28.0);
        let right = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(footer, right, |ui| {
            // Something to put to use, or something to save at last.
            let ready = self.edited() || self.saving == Saving::Owed;
            let apply = ui
                .add_enabled(ready, theme::primary(ui, APPLY))
                .on_disabled_hover_text("Nothing was changed.");
            if apply.clicked() && ready {
                action = Some(Action::Apply(self.changes()));
            }
            if ui.button(CANCEL).clicked() {
                action = Some(Action::Cancel);
            }
        });
        action
    }
}

/// The shot whose thumbnail the form draws for the source `id`: its wide
/// shot, the most of the source's picture that the engine renders for the
/// window. Its crop says which part of the picture that is.
fn wide_shot<'a>(snap: &'a EngineSnapshot, id: &SourceId) -> Option<&'a ShotView> {
    snap.shots
        .iter()
        .find(|s| s.kind == CandidateKind::Wide && s.source == *id)
}

/// Draws the button that opens the form and, before it, how many areas
/// the studio's cameras have, into a `ui` that is laid out from the
/// right: the rest of the Subjects panel's heading row
/// ([`theme::section_with`]). The button is as high as that row's text,
/// so that it costs the side panel no height, where the Output card's
/// Start must stay in sight; the count is left out where the row has no
/// room for it. A press is noted in `asked`, for the form to open on the
/// first camera. Nothing for a studio without a camera.
pub fn open_button(ui: &mut Ui, snap: &EngineSnapshot, asked: &mut Option<Ask>) {
    let Some(first) = snap.sources.first() else {
        return;
    };
    let open = egui::Button::new(RichText::new(OPEN).size(theme::SMALL)).small();
    if ui.add(open).on_hover_text(OPEN_HOVER).clicked() {
        *asked = Some(Ask {
            source: first.id.clone(),
            around: None,
        });
    }
    let marked: usize = snap.sources.iter().map(|s| s.ignore.len()).sum();
    if marked > 0 {
        let count = RichText::new(marked_line(marked))
            .color(theme::TEXT_WEAK)
            .size(theme::SMALL);
        let count = egui::WidgetText::from(count).into_galley(
            ui,
            None,
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        if count.size().x <= ui.available_width() {
            ui.label(count);
        }
    }
}

/// Paints area `index` (from zero) on `picture`: dimmed, outlined, with
/// its number.
fn draw_area(ui: &Ui, painter: &egui::Painter, picture: egui::Rect, index: usize, area: &Rect) {
    let shape = placed(area, picture).intersect(picture);
    painter.rect_filled(shape, CornerRadius::ZERO, Color32::from_black_alpha(150));
    painter.rect_stroke(
        shape,
        CornerRadius::ZERO,
        Stroke::new(1.5, theme::AMBER),
        StrokeKind::Inside,
    );
    painter.text(
        shape.left_top() + vec2(5.0, 3.0),
        Align2::LEFT_TOP,
        (index + 1).to_string(),
        theme::semibold_font(ui, theme::BODY),
        theme::AMBER,
    );
}

/// Outlines `subject` on `picture` with its number: in amber when the
/// areas as drawn take it (`inside`), else faintly.
fn draw_subject(
    ui: &Ui,
    painter: &egui::Painter,
    picture: egui::Rect,
    subject: &SubjectView,
    inside: bool,
) {
    let shape = placed(&subject.bbox, picture).intersect(picture);
    let color = if inside {
        theme::AMBER
    } else {
        theme::TEXT_STRONG
    };
    painter.rect_stroke(
        shape,
        CornerRadius::ZERO,
        Stroke::new(1.0, color),
        StrokeKind::Inside,
    );
    painter.text(
        shape.left_bottom() + vec2(3.0, -2.0),
        Align2::LEFT_BOTTOM,
        format!("#{}", subject.id.0),
        theme::semibold_font(ui, theme::SMALL),
        color,
    );
}

#[cfg(test)]
mod tests;
