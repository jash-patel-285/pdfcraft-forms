//! The field format bar: while a form is filled in, a small bar under the field being filled sets
//! its font, size, text colour, alignment and line mode, moves it and resizes it in small steps,
//! and copies its text format to the other text fields. Every change is one undoable
//! `SetFieldProps` edit (several fields: one batch), as Field Properties makes them, so the page
//! appearance is written again and every viewer shows the change.
//!
//! The bar follows the field the focus is on. It stays after the field's editor closes, so the
//! field can be formatted after it is filled, and goes when its close button is pressed, when the
//! page is pressed away from the field and the bar, or when the field is gone.

use craft::behavior::IconId;
use craft::behavior::kurbo::Point;
use craft::pages::ui::view::PageBody;
use craft::ui::buttons::{Button, IconButton};
use craft::ui::canvas_controls::TaskBar;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _};
use craft::ui::pickers::Select;
use craft::ui::text::NumberField;
use egui::{Rect, Vec2, vec2};
use pdfcraft_cos::ObjRef;
use pdfcraft_engine::{Edit, FieldFont, FieldLookPatch, FieldProps, FormField, FormFieldKind, field_flags};
use pdfcraft_render::DocInfo;

use super::{draft_edit, field_text_size, widget_rect};
use crate::canvas::{PageGeometry, PageSession, PageXform};

/// The smallest and largest font size the bar sets, in points.
const SIZES: std::ops::RangeInclusive<f64> = 2.0..=100.0;
/// The smallest side the bar shrinks a field to, in points (the engine refuses less).
const MIN_SIDE: f64 = 4.0;

/// The steps, in points, a move or resize takes.
const STEPS: [f64; 5] = [0.25, 0.5, 1.0, 2.0, 5.0];

/// The text colours the bar offers: (name, RGB).
const COLOURS: [(&str, [f64; 3]); 6] = [
    ("Black", [0.0, 0.0, 0.0]),
    ("Dark grey", [0.3, 0.3, 0.3]),
    ("Dark blue", [0.0, 0.13, 0.4]),
    ("Blue", [0.0, 0.3, 0.85]),
    ("Red", [0.8, 0.0, 0.0]),
    ("Green", [0.0, 0.45, 0.15]),
];

/// The field the bar formats.
#[derive(Clone, Debug, PartialEq)]
pub struct FormatTarget {
    pub name: String,
    pub obj: Option<ObjRef>,
    pub widget: usize,
}

/// The bar's state, kept in the form view.
#[derive(Clone, Debug)]
pub struct FormatBar {
    /// The field shown, `None` while there is none.
    pub target: Option<FormatTarget>,
    /// The field the user closed the bar on: it stays closed for that field until another one is focused.
    pub closed_on: Option<FormatTarget>,
    /// Points one move or resize press takes.
    pub step: f64,
    /// The bar's rect on screen in the last pass, so a press on it is not a press away from the field.
    pub rect: Option<Rect>,
    /// Field Properties was asked for this field and widget (the app opens it after the pass).
    pub open_properties: Option<(String, usize)>,
    /// Arrange with the mouse was asked for: the app opens Prepare a form with the field selected.
    pub arrange: Option<(String, usize)>,
}

impl Default for FormatBar {
    fn default() -> Self {
        FormatBar { target: None, closed_on: None, step: 1.0, rect: None, open_properties: None, arrange: None }
    }
}

/// What a press on the bar asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Size(f64),
    Auto,
    Font(FieldFont),
    Colour([f64; 3]),
    Align(i64),
    Multiline(bool),
    /// A move by one step in a screen direction.
    Move(Vec2),
    /// Wider (+1) or narrower (-1) on screen.
    Width(f64),
    /// Taller (+1) or shorter (-1) on screen, keeping the top edge.
    Height(f64),
    Step(f64),
    /// Copy the font, size and colour to the other text fields: on this page only, or everywhere.
    CopyFormat { page_only: bool },
    Properties,
    Arrange,
    Close,
}

/// The field's font size from its `/DA`: 0 is auto.
fn da_size(da: &str) -> f64 {
    crate::prepare::da_size(da)
}

/// The field's font, when it is one of the three the bar offers.
fn da_font(da: &str) -> Option<FieldFont> {
    match crate::prepare::da_font(da) {
        "Helv" | "Helvetica" | "Arial" | "ArialMT" => Some(FieldFont::Helvetica),
        "TiRo" | "Times-Roman" | "TimesNewRoman" | "TimesNewRomanPSMT" => Some(FieldFont::Times),
        "Cour" | "Courier" | "CourierNew" => Some(FieldFont::Courier),
        _ => None,
    }
}

/// The field's text colour from its `/DA` (`g` or `rg`), black when it has none.
fn da_colour(da: &str) -> [f64; 3] {
    let tokens: Vec<&str> = da.split_whitespace().collect();
    let mut colour = [0.0; 3];
    for (i, t) in tokens.iter().enumerate() {
        let num = |back: usize| i.checked_sub(back).and_then(|j| tokens.get(j)).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
        match *t {
            "g" => colour = [num(1); 3],
            "rg" => colour = [num(3), num(2), num(1)],
            _ => {}
        }
    }
    colour
}

/// Whether `f` holds text the bar can format.
fn has_text(f: &FormField) -> bool {
    matches!(f.kind, FormFieldKind::Text | FormFieldKind::Combo | FormFieldKind::List)
}

fn find<'a>(form: &'a [FormField], t: &FormatTarget) -> Option<&'a FormField> {
    form.iter().find(|f| f.name == t.name && t.obj.is_none_or(|o| o == f.obj)).or_else(|| form.iter().find(|f| f.name == t.name))
}

/// Where the centre of `r` (user space) goes on screen when `r` moves by `d` (user space).
fn screen_shift(xf: &PageXform, info: &DocInfo, page: usize, r: [f64; 4], d: [f64; 2]) -> Vec2 {
    let at = |r: [f64; 4]| widget_rect(xf, info, page, r).center();
    at([r[0] + d[0], r[1] + d[1], r[2] + d[0], r[3] + d[1]]) - at(r)
}

/// The user-space move of `step` points that goes most nearly `dir` on screen.
fn user_move(xf: &PageXform, info: &DocInfo, page: usize, r: [f64; 4], dir: Vec2, step: f64) -> [f64; 2] {
    [[step, 0.0], [-step, 0.0], [0.0, step], [0.0, -step]]
        .into_iter()
        .max_by(|a, b| {
            let score = |d: [f64; 2]| screen_shift(xf, info, page, r, d).normalized().dot(dir);
            score(*a).total_cmp(&score(*b))
        })
        .unwrap_or([0.0, 0.0])
}

/// `r` grown by `by` points (shrunk when negative) on screen: along the user axis that runs across the screen
/// (`across`) or down it, moving the right or the bottom edge so the left and top edges stay.
fn user_resize(xf: &PageXform, info: &DocInfo, page: usize, r: [f64; 4], across: bool, by: f64) -> Option<[f64; 4]> {
    let x = screen_shift(xf, info, page, r, [1.0, 0.0]);
    let y = screen_shift(xf, info, page, r, [0.0, 1.0]);
    // The user axis whose move shows most along the wanted screen axis.
    let pick = |v: Vec2| if across { v.x.abs() } else { v.y.abs() };
    let (axis, shift) = if pick(x) >= pick(y) { (0, x) } else { (1, y) };
    // Whether growing the axis's upper bound moves the right (or bottom) edge.
    let upper = if across { shift.x > 0.0 } else { shift.y > 0.0 };
    let mut out = r;
    if upper {
        out[axis + 2] += by;
    } else {
        out[axis] -= by;
    }
    let side = out[axis + 2] - out[axis];
    (side >= MIN_SIDE && side.is_finite()).then_some(out)
}

/// One field's edit.
fn props_edit(name: &str, props: FieldProps) -> Edit {
    Edit::SetFieldProps { name: name.to_owned(), props: Box::new(props) }
}

/// The edit `action` makes on `f`'s widget `wi`.
fn action_edit(action: Action, f: &FormField, wi: usize, form: &[FormField], xf: Option<&PageXform>, info: &DocInfo, step: f64) -> Option<Edit> {
    let w = f.widgets.get(wi)?;
    let one = |props: FieldProps| Some(props_edit(&f.name, props));
    match action {
        Action::Size(size) => one(FieldProps { font_size: Some(size.clamp(*SIZES.start(), *SIZES.end())), ..FieldProps::default() }),
        Action::Auto => one(FieldProps { font_size: Some(0.0), ..FieldProps::default() }),
        Action::Font(font) => one(FieldProps { appearance: Some(FieldLookPatch { font: Some(font), ..FieldLookPatch::default() }), ..FieldProps::default() }),
        Action::Colour(text) => one(FieldProps { appearance: Some(FieldLookPatch { text: Some(text), ..FieldLookPatch::default() }), ..FieldProps::default() }),
        Action::Align(q) => one(FieldProps { quadding: Some(q), ..FieldProps::default() }),
        Action::Multiline(on) => one(FieldProps { multiline: Some(on), ..FieldProps::default() }),
        Action::Move(dir) => {
            let (xf, page) = (xf?, w.page?);
            let d = user_move(xf, info, page, w.rect, dir, step);
            let r = [w.rect[0] + d[0], w.rect[1] + d[1], w.rect[2] + d[0], w.rect[3] + d[1]];
            one(FieldProps { rect: Some((wi, r)), ..FieldProps::default() })
        }
        Action::Width(sign) | Action::Height(sign) => {
            let (xf, page) = (xf?, w.page?);
            let r = user_resize(xf, info, page, w.rect, matches!(action, Action::Width(_)), sign * step)?;
            one(FieldProps { rect: Some((wi, r)), ..FieldProps::default() })
        }
        Action::CopyFormat { page_only } => {
            let size = da_size(&f.da);
            let patch = FieldLookPatch { font: da_font(&f.da), text: Some(da_colour(&f.da)), ..FieldLookPatch::default() };
            let page = w.page;
            let edits: Vec<Edit> = form
                .iter()
                .filter(|o| o.name != f.name && o.kind == FormFieldKind::Text && !o.locked())
                .filter(|o| !page_only || o.widgets.iter().any(|ow| ow.page == page))
                .map(|o| props_edit(&o.name, FieldProps { font_size: Some(size), appearance: Some(patch), ..FieldProps::default() }))
                .collect();
            (!edits.is_empty()).then(|| Edit::Batch { label: "Format fields".into(), edits })
        }
        Action::Step(_) | Action::Properties | Action::Arrange | Action::Close => None,
    }
}

/// Follows the focus: the focused field becomes the bar's, unless the user closed the bar on it.
fn follow_focus(session: &mut PageSession) {
    let Some(focus) = session.forms.focus.as_ref() else { return };
    let now = FormatTarget { name: focus.name.clone(), obj: focus.obj, widget: focus.widget };
    let bar = &mut session.forms.format;
    if bar.closed_on.as_ref() == Some(&now) {
        return;
    }
    bar.closed_on = None;
    if bar.target.as_ref() != Some(&now) {
        bar.target = Some(now);
    }
}

/// Shows the bar under the field it formats, and returns the edit a press on it makes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ui: &mut egui::Ui,
    body: &PageBody<'_>,
    session: &mut PageSession,
    form: &[FormField],
    info: &DocInfo,
    pages: PageGeometry<'_>,
) -> Option<Edit> {
    follow_focus(session);
    let target = session.forms.format.target.clone()?;
    let Some(f) = find(form, &target) else {
        session.forms.format.target = None;
        return None;
    };
    let wi = target.widget.min(f.widgets.len().saturating_sub(1));
    let w = f.widgets.get(wi)?;
    if w.hidden || f.kind == FormFieldKind::Signature {
        return None;
    }
    let page = w.page?;
    // A field whose page is not drawn this pass keeps the bar for when it comes back.
    let xf = session.page_xform(page, pages)?;
    let field = widget_rect(&xf, info, page, w.rect);
    if !body.rect.intersects(field) {
        return None;
    }
    // A press on the page away from the field and the bar closes it (a popup's own press is the popup's).
    let pressed_away = ui.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten()).is_some_and(|at| {
        body.rect.contains(at) && !field.contains(at) && !session.forms.format.rect.is_some_and(|r| r.expand(4.0).contains(at))
    }) && !egui::Popup::is_any_open(ui.ctx());
    if pressed_away && body.pass.is_some() {
        session.forms.format.target = None;
        session.forms.format.rect = None;
        return None;
    }

    let text = has_text(f);
    let locked = f.locked();
    let size = da_size(&f.da);
    let auto = size == 0.0;
    // An auto size shows what the field draws at now, so A− and A+ start from it.
    let shown_size = if auto {
        let value = f.value.first().cloned().unwrap_or_default();
        (f64::from(field_text_size(ui.painter(), f, w, &value)) * 2.0).round() / 2.0
    } else {
        size
    };
    let font = da_font(&f.da);
    let colour = da_colour(&f.da);
    let step = session.forms.format.step;
    let multiline = f.has(field_flags::MULTILINE);
    let corners = [field.left_top(), field.right_top(), field.right_bottom(), field.left_bottom()];
    let anchor: Vec<Point> = corners.iter().map(|p| body.view.to_doc(*p)).collect();

    let mut chosen: Option<Action> = None;
    let bar = TaskBar::fixed(tl!("Field format"), &anchor).compact(true).show(ui, body.rect, |ui, _| {
        let mut pick = |a: Action| chosen = Some(a);
        if text {
            let enabled = !locked;
            // Font.
            let mut fonts: Vec<Entry<Option<FieldFont>>> = FieldFont::ALL.iter().map(|f| Entry::new(Some(*f), tl!(f.label()).to_string())).collect();
            if font.is_none() {
                fonts.insert(0, Entry::new(None, tl!("Document font").to_string()));
            }
            if let Some(Some(picked)) = Select::new(tl!("Font"), Bind::given(font), &fonts).enabled(enabled).show(ui).events.landed().copied() {
                pick(Action::Font(picked));
            }
            // Size: smaller, the number (empty is auto), bigger, and auto.
            if Button::new("A−").enabled(enabled && shown_size > *SIZES.start()).show(ui).clicked() {
                pick(Action::Size((shown_size - 1.0).max(*SIZES.start())));
            }
            let typed = NumberField::new(tl!("Font size"), Bind::given(Some(shown_size)))
                .range(SIZES)
                .step(0.5)
                .unit("pt")
                .enabled(enabled)
                .show(ui)
                .edit;
            if let Some(Some(v)) = typed.as_ref().and_then(|e| e.events.committed()).copied()
                && v.is_finite()
                && (v - shown_size).abs() > f64::EPSILON
            {
                pick(Action::Size(v));
            }
            if Button::new("A+").enabled(enabled && shown_size < *SIZES.end()).show(ui).clicked() {
                pick(Action::Size((shown_size + 1.0).min(*SIZES.end())));
            }
            if let Some(on) = Checkbox::new(Bind::given(auto)).label(tl!("Auto")).enabled(enabled).show(ui).events.landed().copied() {
                pick(if on { Action::Auto } else { Action::Size(shown_size.max(*SIZES.start())) });
            }
            // Colour.
            let mut colours: Vec<Entry<usize>> = COLOURS.iter().enumerate().map(|(i, (name, _))| Entry::new(i, tl!(name).to_string())).collect();
            let near = |c: [f64; 3]| c.iter().zip(colour.iter()).all(|(a, b)| (a - b).abs() < 0.02);
            let current = COLOURS.iter().position(|(_, c)| near(*c)).unwrap_or(COLOURS.len());
            if current == COLOURS.len() {
                colours.push(Entry::new(COLOURS.len(), tl!("Custom").to_string()));
            }
            if let Some(i) = Select::new(tl!("Text colour"), Bind::given(current), &colours).enabled(enabled).show(ui).events.landed().copied()
                && let Some((_, c)) = COLOURS.get(i)
            {
                pick(Action::Colour(*c));
            }
            // Alignment.
            for (q, icon, label) in [(0_i64, "align_left", tl!("Align left")), (1, "align_center", tl!("Centre")), (2, "align_right", tl!("Align right"))] {
                if IconButton::new(IconId::new(icon)).label(label).tooltip(label).selected(f.quadding == q).enabled(enabled).show(ui).clicked() {
                    pick(Action::Align(q));
                }
            }
            if f.kind == FormFieldKind::Text
                && let Some(on) = Checkbox::new(Bind::given(multiline)).label(tl!("Multi-line")).enabled(enabled).show(ui).events.landed().copied()
            {
                pick(Action::Multiline(on));
            }
        }
        // Move and resize, by the step.
        let enabled = !locked;
        for (icon, label, dir) in [
            ("chevron_left", tl!("Move left"), vec2(-1.0, 0.0)),
            ("chevron_up", tl!("Move up"), vec2(0.0, -1.0)),
            ("chevron_down", tl!("Move down"), vec2(0.0, 1.0)),
            ("chevron_right", tl!("Move right"), vec2(1.0, 0.0)),
        ] {
            if IconButton::new(IconId::new(icon)).label(label).tooltip(label).enabled(enabled).show(ui).clicked() {
                pick(Action::Move(dir));
            }
        }
        for (text, label, action) in [
            ("W−", tl!("Narrower"), Action::Width(-1.0)),
            ("W+", tl!("Wider"), Action::Width(1.0)),
            ("H−", tl!("Shorter"), Action::Height(-1.0)),
            ("H+", tl!("Taller"), Action::Height(1.0)),
        ] {
            if Button::new(text).tooltip(label).enabled(enabled).show(ui).clicked() {
                pick(action);
            }
        }
        let steps: Vec<Entry<usize>> = STEPS.iter().enumerate().map(|(i, s)| Entry::new(i, format!("{s} pt"))).collect();
        let at = STEPS.iter().position(|s| (s - step).abs() < 1e-9).unwrap_or(2);
        if let Some(i) = Select::new(tl!("Step"), Bind::given(at), &steps).show(ui).events.landed().copied()
            && let Some(s) = STEPS.get(i)
        {
            pick(Action::Step(*s));
        }
        if text && f.kind == FormFieldKind::Text {
            if Button::new(tl!("Same on page")).tooltip(tl!("Give the other text fields on this page this font, size and colour")).show(ui).clicked() {
                pick(Action::CopyFormat { page_only: true });
            }
            if Button::new(tl!("Same everywhere")).tooltip(tl!("Give every other text field this font, size and colour")).show(ui).clicked() {
                pick(Action::CopyFormat { page_only: false });
            }
        }
        if Button::new(tl!("Drag…")).tooltip(tl!("Move and resize this field with the mouse")).show(ui).clicked() {
            pick(Action::Arrange);
        }
        if Button::new(tl!("More…")).tooltip(tl!("Field properties")).show(ui).clicked() {
            pick(Action::Properties);
        }
        if IconButton::new(IconId::new("close")).label(tl!("Close")).tooltip(tl!("Close")).show(ui).clicked() {
            pick(Action::Close);
        }
    });
    session.forms.format.rect = Some(bar.output.rect);

    // Changes are made in the real run of the pass only: the body also runs to measure.
    let action = chosen?;
    if body.pass.is_none() {
        return None;
    }
    match action {
        Action::Close => {
            session.forms.format.closed_on = session.forms.format.target.take();
            session.forms.format.rect = None;
            return None;
        }
        Action::Step(s) => {
            session.forms.format.step = s;
            return None;
        }
        Action::Properties => {
            session.forms.format.open_properties = Some((f.name.clone(), wi));
            return None;
        }
        Action::Arrange => {
            session.forms.format.arrange = Some((f.name.clone(), wi));
            return None;
        }
        _ => {}
    }
    let edit = action_edit(action, f, wi, form, Some(&xf), info, step)?;
    // Typing not yet committed goes in first, so the format change does not lose it.
    let typed = session.forms.focus.as_ref().filter(|focus| focus.name == f.name).and_then(|focus| draft_edit(focus, form));
    let earlier = session.pending_edit.take();
    let mut edits: Vec<Edit> = earlier.into_iter().chain(typed).collect();
    Some(if edits.is_empty() {
        edit
    } else {
        edits.push(edit);
        Edit::Batch { label: "Format field".into(), edits }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_colour_is_read_from_gray_and_rgb() {
        assert_eq!(da_colour("/Helv 12 Tf 0 g"), [0.0; 3]);
        assert_eq!(da_colour("0.5 g /Helv 0 Tf"), [0.5; 3]);
        assert_eq!(da_colour("/TiRo 10 Tf 1 0 0 rg"), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn the_three_fonts_are_known_by_their_resource_names() {
        assert_eq!(da_font("/Helv 0 Tf 0 g"), Some(FieldFont::Helvetica));
        assert_eq!(da_font("/TiRo 9 Tf 0 g"), Some(FieldFont::Times));
        assert_eq!(da_font("/F3 9 Tf 0 g"), None);
    }
}
