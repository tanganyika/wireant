//! The main window: tabs for geometry, 3D view, calculation, patterns, sweep and optimizer.

use crate::model::*;
use crate::mom::{self, CalcResult, FullResult, SweepResult};
use crate::optimize::{self, Goals, OptVar, Step, VarKind};
use crate::plots::{self, PolarKind, PolarShow, Series, ViewState};
use eframe::egui::{self, Color32, RichText, Vec2};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Instant;
use crate::progress::{self, Progress, STOPPED};

/// A section of the Geometry tab: a rounded card. Its title row (the title, then `head`'s
/// buttons) folds the card open and closed; `body` is the rest.
macro_rules! card {
    ($ui:ident, $id:expr, $title:expr, closed, |$h:ident| $head:block, |$b:ident| $body:block) => {
        card!(@ $ui, $id, $title, false, |$h| $head, |$b| $body)
    };
    ($ui:ident, $id:expr, $title:expr, |$h:ident| $head:block, |$b:ident| $body:block) => {
        card!(@ $ui, $id, $title, true, |$h| $head, |$b| $body)
    };
    (@ $ui:ident, $id:expr, $title:expr, $open:expr, |$h:ident| $head:block, |$b:ident| $body:block) => {
        egui::Frame::new()
            .fill($ui.visuals().window_fill)
            .stroke($ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .outer_margin(egui::Margin { left: 0, right: 0, top: 0, bottom: 8 })
            .show($ui, |$ui| {
                $ui.set_min_width($ui.available_width());
                let mut state = egui::collapsing_header::CollapsingState::load_with_default_open($ui.ctx(), $ui.make_persistent_id($id), $open);
                if narrow($ui.ctx()) {
                    // a phone: the title row wraps, so its buttons don't run off the screen
                    $ui.horizontal_wrapped(|$h| {
                        let w = $h.spacing().icon_width;
                        let (_, icon) = $h.allocate_exact_size(egui::vec2(w, w), egui::Sense::click());
                        let title = $h.add(egui::Label::new(RichText::new($title).heading()).sense(egui::Sense::click()));
                        if icon.clicked() || title.clicked() {
                            state.toggle($h);
                        }
                        let small = icon.clone().with_new_rect(egui::Rect::from_center_size(icon.rect.center(), egui::vec2(w, w) * 0.55));
                        egui::collapsing_header::paint_default_icon($h, state.openness($h.ctx()), &small);
                        $head
                    });
                    state.show_body_unindented($ui, |$b| $body);
                } else {
                    state
                        .show_header($ui, |$h| {
                            $h.label(RichText::new($title).heading());
                            $head
                        })
                        .body_unindented(|$b| $body);
                }
            });
    };
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Geometry,
    View,
    Calculate,
    FarField,
    Pattern3D,
    Sweep,
    Optimizer,
}

impl Tab {
    const ALL: [Tab; 7] = [Tab::Geometry, Tab::View, Tab::Calculate, Tab::FarField, Tab::Pattern3D, Tab::Sweep, Tab::Optimizer];
    fn label(&self) -> &'static str {
        match self {
            Tab::Geometry => "Geometry",
            Tab::View => "View",
            Tab::Calculate => "Calculate",
            Tab::FarField => "Far field plots",
            Tab::Pattern3D => "3D pattern",
            Tab::Sweep => "Frequency sweep",
            Tab::Optimizer => "Optimizer",
        }
    }
    /// Short name for the phone's bottom bar.
    fn short(&self) -> &'static str {
        match self {
            Tab::Geometry => "Geometry",
            Tab::View => "View",
            Tab::Calculate => "Calculate",
            Tab::FarField => "Patterns",
            Tab::Pattern3D => "3D",
            Tab::Sweep => "Sweep",
            Tab::Optimizer => "Optimize",
        }
    }
    fn icon(&self) -> &'static str {
        match self {
            Tab::Geometry => "📐",
            Tab::View => "👁",
            Tab::Calculate => "▶",
            Tab::FarField => "📡",
            Tab::Pattern3D => "🌐",
            Tab::Sweep => "📈",
            Tab::Optimizer => "🎯",
        }
    }
    /// The help page (docs/help/<page>.md) for this tab.
    fn help_page(&self) -> &'static str {
        match self {
            Tab::Geometry => "geometry",
            Tab::View => "view",
            Tab::Calculate => "calculate",
            Tab::FarField | Tab::Pattern3D => "patterns",
            Tab::Sweep => "sweep",
            Tab::Optimizer => "optimizer",
        }
    }
    pub fn from_name(s: &str) -> Option<Tab> {
        let s = s.to_ascii_lowercase();
        Tab::ALL.into_iter().find(|t| t.label().to_ascii_lowercase().starts_with(&s) || format!("{:?}", t).to_ascii_lowercase() == s)
    }
}

/// A narrow window (a phone held upright): tabs go on their own row, side-by-side panels stack.
fn narrow(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < 720.0
}

enum Job {
    Calc(Receiver<Result<FullResult, String>>, Instant),
    Sweep(Receiver<Result<SweepResult, String>>, Instant),
    Opt(Receiver<optimize::Msg>, Instant),
    Resonance(Receiver<Result<crate::tools::ResonanceReport, String>>, Instant),
    /// the engine comparison report, to be saved to this path
    Compare(Receiver<Result<crate::report::Comparison, String>>, Instant, PathBuf),
}

pub struct Shot {
    pub path: PathBuf,
    pub requested: bool,
    pub done: Arc<AtomicBool>,
}

pub struct App {
    ant: Antenna,
    path: Option<PathBuf>,
    /// The file's name as the user knows it (on Google Drive the path holds only an ID)
    file_name: Option<String>,
    tab: Tab,
    threads: usize,
    max_threads: usize,
    /// File → Preferences → Advanced mode: shows the engine, threads and segmentation controls.
    advanced: bool,
    calc: Option<FullResult>,
    /// The antenna `calc` was calculated for, and the one a running calculation is for:
    /// the View tab only draws a result's mesh and currents while the geometry still matches.
    calc_ant: Option<Antenna>,
    calc_for: Option<Antenna>,
    history: Vec<CalcResult>,
    sweep: Option<SweepResult>,
    sweep_f0: f64,
    sweep_f1: f64,
    sweep_steps: usize,
    sweep_gain: bool,
    opt_vars: Vec<OptVar>,
    goals: Goals,
    opt_log: Vec<Step>,
    opt_result: Option<(Antenna, String)>,
    opt_backup: Option<Antenna>,
    /// the running (or last) job's progress
    prog: Arc<Progress>,
    new_var_wire: usize,
    new_var_kind: VarKind,
    job: Option<Job>,
    status: String,
    error: Option<String>,
    view: ViewState,
    show: PolarShow,
    shot: Option<Shot>,
    frame: u64,
    selected_wire: Option<usize>,
    /// wire open in the wire editor (right-click in the View), and which point stays
    /// put when its length is typed in (0 start, 1 centre, 2 end)
    wire_edit: Option<usize>,
    /// antenna before each drawing change (Ctrl+Z in the View)
    undo: Vec<Antenna>,
    tools: crate::tools::ToolsState,
    exposure: crate::exposure::ExposureState,
    stack: crate::stack::StackState,
    great_circle: crate::greatcircle::GreatCircleState,
    terrain_fetch: crate::dem::FetchState,
    edit_anchor: u8,
    edit_move_joined: bool,
    az_cursor: Option<f64>,
    el_cursor: Option<f64>,
    view3d_pat: ViewState,
    pat_mesh: bool,
    pat_scale: plots::Scale3D,
    pat_min_db: f64,
    last_dir: Option<PathBuf>,
    ins_all_mm: f64,
    ins_all_kind: usize,
    /// File → Preferences, while open
    prefs: Option<Prefs>,
    /// Help → About, while open
    about_open: bool,
    /// File → Preferences → "Calculate antenna files when opened": calculate on the next frame
    calc_pending: bool,
    /// Help → Help topics
    help: crate::help::HelpState,
    /// The ground-plane builder dialog, while open, and what it last added
    radials: Option<RadialsDialog>,
    radials_last: Option<crate::radials::RadialSpec>,
    /// The ground-plane button was pressed with no source: open its dialog once one is placed
    radials_after_source: bool,
}

/// The "Add radials" dialog's working copy: the optional heights are typed as text,
/// empty meaning "same as the source" and "no slope".
struct RadialsDialog {
    spec: crate::radials::RadialSpec,
    height: String,
    slope_to: String,
    problem: Option<String>,
}

/// Where new versions are published.
const RELEASES_URL: &str = "https://github.com/tanganyika/wireant/releases/latest";

/// The Preferences dialog's working copy and its "Save and test" run.
struct Prefs {
    s: crate::settings::Settings,
    test: Option<Arc<std::sync::Mutex<Option<String>>>>,
    test_msg: String,
}

/// What the antenna has that a file of this kind can't hold. `.nec` keeps everything; `.maa`
/// has no transmission lines or plates; `.ez` (as written here) has neither, nor the second or sloping ground.
pub(crate) fn not_saved(ant: &Antenna, is_ez: bool, is_nec: bool) -> Vec<String> {
    let mut v = vec![];
    if is_nec {
        return v;
    }
    let n = |k: usize, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
    let xf = ant.lines.iter().filter(|t| t.transformer.is_some()).count();
    if ant.lines.len() > xf {
        v.push(n(ant.lines.len() - xf, "transmission line", "transmission lines"));
    }
    if xf > 0 {
        v.push(n(xf, "transformer", "transformers"));
    }
    if !ant.plates.is_empty() {
        v.push(n(ant.plates.len(), "plate", "plates"));
    }
    if is_ez && ant.ground.second.enabled && ant.ground.kind != GroundKind::Free {
        v.push("the second ground (sea, marsh or other ground nearby)".into());
    }
    if is_ez && ant.ground.slope().is_some() {
        v.push("the sloping ground".into());
    }
    if is_ez && ant.ground.terrain.active() && ant.ground.kind != GroundKind::Free {
        v.push("the terrain".into());
    }
    // MMANA has voltage sources only (EZNEC files keep current sources)
    let cur = ant.sources.iter().filter(|s| s.current).count();
    if !is_ez && cur > 0 && ant.sources.len() > 1 {
        v.push(format!("{} (saved as voltage sources)", n(cur, "current source", "current sources")));
    }
    v
}

/// A line's lumped parts in a few words ("series 1.8 µH, across a 103 pF"), or "—".
pub(crate) fn parts_text(t: &TLine) -> String {
    let p = crate::matching::part_text;
    let v: Vec<String> = [
        t.series.as_ref().map(|k| format!("series {}", p(k))),
        t.shunt_a.as_ref().map(|k| format!("across from-end {}", p(k))),
        t.shunt_b.as_ref().map(|k| format!("across to-end {}", p(k))),
    ]
    .into_iter()
    .flatten()
    .collect();
    if v.is_empty() { "—".into() } else { v.join(", ") }
}

/// Where the report's save dialog starts: the antenna file's folder and name with
/// .pdf, or "untitled.pdf" in the last folder used for a new antenna.
pub(crate) fn report_target(file: Option<&std::path::Path>, name: Option<&str>, last_dir: Option<&std::path::Path>) -> (Option<PathBuf>, String) {
    match file {
        Some(p) => (
            p.parent().filter(|d| !d.as_os_str().is_empty()).map(|d| d.to_path_buf()).or_else(|| last_dir.map(|d| d.to_path_buf())),
            crate::file_name::suggested(name.or_else(|| p.file_name().and_then(|n| n.to_str())), "", "pdf"),
        ),
        None => (last_dir.map(|d| d.to_path_buf()), "untitled.pdf".to_string()),
    }
}

#[cfg(test)]
mod report_target_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn next_to_the_antenna_file_or_untitled_in_the_last_folder() {
        let (d, n) = report_target(Some(Path::new("/home/x/Antennas/40M Tower.maa")), None, Some(Path::new("/tmp")));
        assert_eq!((d.unwrap(), n.as_str()), (PathBuf::from("/home/x/Antennas"), "40M Tower.pdf"));
        let (d, n) = report_target(None, None, Some(Path::new("/home/x/last")));
        assert_eq!((d.unwrap(), n.as_str()), (PathBuf::from("/home/x/last"), "untitled.pdf"));
        let (d, n) = report_target(None, None, None);
        assert_eq!((d, n.as_str()), (None, "untitled.pdf"));
    }
}

fn pool(n: usize) -> rayon::ThreadPool {
    rayon::ThreadPoolBuilder::new().num_threads(n.max(1)).build().expect("thread pool")
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mut open: Option<PathBuf>, tab: Option<Tab>, shot: Option<PathBuf>) -> App {
        crate::theme::install(&cc.egui_ctx);
        let max_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let mut app = App {
            ant: Antenna::blank(),
            path: None,
            file_name: None,
            tab: tab.unwrap_or(Tab::Geometry),
            threads: max_threads,
            max_threads,
            advanced: crate::settings::get().advanced,
            calc: None,
            calc_ant: None,
            calc_for: None,
            history: Vec::new(),
            sweep: None,
            sweep_f0: 0.0,
            sweep_f1: 0.0,
            sweep_steps: 41,
            sweep_gain: true,
            opt_vars: vec![],
            goals: Goals::default(),
            opt_log: vec![],
            opt_result: None,
            opt_backup: None,
            prog: Arc::new(Progress::default()),
            new_var_wire: 0,
            new_var_kind: VarKind::Length,
            job: None,
            status: format!("Ready. {} processor threads available.", max_threads),
            error: None,
            view: ViewState::default(),
            show: PolarShow { total: true, hor: false, ver: false },
            shot: shot.map(|p| Shot { path: p, requested: false, done: Arc::new(AtomicBool::new(false)) }),
            frame: 0,
            selected_wire: None,
            wire_edit: None,
            undo: Vec::new(),
            tools: crate::tools::ToolsState::default(),
            exposure: crate::exposure::ExposureState::default(),
            stack: crate::stack::StackState::default(),
            great_circle: crate::greatcircle::GreatCircleState::default(),
            terrain_fetch: crate::dem::FetchState::default(),
            edit_anchor: 0,
            edit_move_joined: true,
            az_cursor: None,
            el_cursor: Some(5.0),
            view3d_pat: ViewState::default(),
            pat_mesh: true,
            pat_scale: plots::Scale3D::Arrl,
            pat_min_db: plots::MIN_DB_DEFAULT,
            last_dir: crate::settings::get().last_dir.filter(|d| d.is_dir()),
            ins_all_mm: 0.5,
            ins_all_kind: 0,
            prefs: None,
            about_open: false,
            calc_pending: false,
            help: Default::default(),
            radials: None,
            radials_last: None,
            radials_after_source: false,
        };
        if let Some(e) = crate::settings::get().start_engine().filter(|e| crate::nec::engine_available(*e)) {
            app.ant.engine = e;
        }
        match std::env::var("WIREANT_ENGINE").map(|v| v.to_ascii_lowercase()).as_deref() {
            Ok("nec") if crate::nec::available() => app.ant.engine = Engine::Nec2,
            Ok("galerkin" | "wiremom") => app.ant.engine = Engine::Galerkin,
            Ok("mininec") => app.ant.engine = Engine::Mininec,
            Ok("external") if crate::nec::engine_available(Engine::External) => app.ant.engine = Engine::External,
            _ => {}
        }
        app.apply_mode();
        // test hook: WIREANT_PREFS=1 starts with File → Preferences open
        if std::env::var_os("WIREANT_PREFS").is_some() {
            app.open_prefs();
        }
        // test hook: WIREANT_ABOUT=1 starts with Help → About open
        app.about_open = std::env::var_os("WIREANT_ABOUT").is_some();
        // test hook: WIREANT_STACK=1 starts with Tools → Stack / bay array open
        app.stack.open = std::env::var_os("WIREANT_STACK").is_some();
        // test hook: WIREANT_GREATCIRCLE=1 starts with Tools → Great circle map open
        app.great_circle.open = std::env::var_os("WIREANT_GREATCIRCLE").is_some();
        // test hook: WIREANT_EXPOSURE=3d|level|x|y starts with Tools → RF exposure open,
        // in 3D or on that plane
        if let Ok(p) = std::env::var("WIREANT_EXPOSURE") {
            app.exposure.open = true;
            app.exposure.auto = true;
            app.exposure.show_3d = !matches!(p.as_str(), "level" | "x" | "y");
            app.exposure.setup.plane = match p.as_str() {
                "x" => crate::exposure::Plane::AlongX,
                "y" => crate::exposure::Plane::AlongY,
                _ => crate::exposure::Plane::Horizontal,
            };
        }
        // test hook: WIREANT_HELP=<page> starts with that help page open (docs/help/<page>.md)
        if let Ok(id) = std::env::var("WIREANT_HELP") {
            app.help.show(&id);
        }
        // File → Preferences → Start-up: reopen the last antenna (not for screenshots, which must be repeatable)
        if open.is_none() && app.shot.is_none() {
            let s = crate::settings::get();
            if s.open_last {
                match s.last_file {
                    Some(f) if f.is_file() => open = Some(f),
                    Some(f) => app.status = format!("Last antenna {} wasn't found; started with a blank one.", f.display()),
                    None => {}
                }
            }
        }
        if let Some(p) = open {
            app.open_path(p);
        }
        // test hook: WIREANT_ZOOM_WIRE=<wire number>[,<zoom>] starts the View zoomed onto that wire
        if let Ok(v) = std::env::var("WIREANT_ZOOM_WIRE") {
            let mut it = v.split(',');
            let wi = it.next().and_then(|x| x.trim().parse::<usize>().ok()).unwrap_or(1).max(1) - 1;
            let z = it.next().and_then(|x| x.trim().parse::<f32>().ok()).unwrap_or(10.0);
            if let Some(w) = app.ant.wires.get(wi) {
                let dz = if app.ant.ground.kind != GroundKind::Free { app.ant.ground.add_height } else { 0.0 };
                app.view.focus = Some([(w.p1[0] + w.p2[0]) / 2.0, (w.p1[1] + w.p2[1]) / 2.0, (w.p1[2] + w.p2[2]) / 2.0 + dz]);
                app.view.zoom = z;
            }
        }
        app.reset_sweep_band();
        app.default_opt_vars();
        let ant = app.ant.clone();
        app.tools.for_antenna(&ant);
        if app.shot.is_some() {
            // screenshot mode: compute synchronously so the picture shows real results
            let p = pool(app.threads);
            let a = app.ant.clone();
            if let Ok(r) = p.install(|| mom::calculate(&a)) {
                app.history.push(r.result.clone());
                app.status = status_line(&r.result);
                app.calc = Some(r);
            }
            let (f0, f1, n) = (app.sweep_f0, app.sweep_f1, app.sweep_steps);
            app.sweep = p.install(|| mom::sweep(&a, f0, f1, n, true)).ok();
            if tab.is_none() {
                app.tab = Tab::Calculate;
            }
        }
        app
    }

    /// Outside advanced mode the hidden engine and thread settings keep their defaults: the
    /// Galerkin engine and every processor thread.
    fn apply_mode(&mut self) {
        if self.advanced {
            return;
        }
        self.ant.engine = Engine::Galerkin;
        self.threads = self.max_threads;
    }

    fn reset_sweep_band(&mut self) {
        let f = self.ant.freq_mhz;
        self.sweep_f0 = (f * 0.97 * 1000.0).round() / 1000.0;
        self.sweep_f1 = (f * 1.03 * 1000.0).round() / 1000.0;
    }

    fn default_opt_vars(&mut self) {
        self.opt_vars.clear();
        for i in 0..self.ant.wires.len().min(3) {
            self.opt_vars.push(OptVar { wire: i, kind: VarKind::Length });
        }
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// The Calculate job's progress, while it runs.
    fn calc_progress(&self, ui: &mut egui::Ui) {
        if matches!(self.job, Some(Job::Calc(..))) {
            progress::show(ui, &self.prog);
        }
    }

    /// A fresh progress record for a job about to start.
    fn new_progress(&mut self) -> Arc<Progress> {
        self.prog = Arc::new(Progress::default());
        self.prog.clone()
    }

    fn set_antenna(&mut self, a: Antenna) {
        let mut engine = self.ant.engine;
        if !a.lines.is_empty() && engine == Engine::Mininec {
            // MININEC can't model transmission lines
            engine = Engine::Galerkin;
        }
        if !a.plates.is_empty() {
            // only Galerkin models plates
            engine = Engine::Galerkin;
        }
        self.ant = a;
        self.ant.engine = engine;
        self.apply_mode();
        self.calc = None;
        self.sweep = None;
        self.history.clear();
        self.opt_log.clear();
        self.opt_result = None;
        self.reset_sweep_band();
        self.default_opt_vars();
        self.selected_wire = None;
        // tools and undo belong to the previous antenna
        self.tools.for_antenna(&self.ant);
        self.stack.for_antenna();
        self.undo.clear();
        self.wire_edit = None;
    }

    /// Shows a message in the "Problem" box (used by the Android file picker).
    #[allow(dead_code)]
    pub(crate) fn show_problem(&mut self, msg: String) {
        self.error = Some(msg);
    }

    pub(crate) fn open_path(&mut self, p: PathBuf) {
        match crate::mcp::open(&p) {
            Ok((a, warnings)) => {
                if !warnings.is_empty() {
                    self.error = Some(format!("Opened with notes:\n• {}", warnings.join("\n• ")));
                }
                let shown = crate::file_name::display_name(&p);
                self.set_antenna(a);
                self.status = format!("Opened {shown}");
                self.remember_file(&p);
                self.path = Some(p);
                self.file_name = Some(shown);
                // screenshots calculate on their own and keep the tab they were given
                if crate::settings::get().calc_on_open && self.shot.is_none() {
                    self.tab = Tab::Calculate;
                    self.calc_pending = true;
                }
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Remembers the file for File → Preferences → Start-up, and its folder for the file dialogs.
    fn remember_file(&mut self, file: &std::path::Path) {
        let abs = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        if crate::settings::get().last_file.as_deref() != Some(abs.as_path()) {
            crate::settings::set(|s| s.last_file = Some(abs));
        }
        self.remember_dir(file);
    }

    fn remember_dir(&mut self, file: &std::path::Path) {
        if let Some(dir) = file.parent().filter(|d| d.is_dir()) {
            if self.last_dir.as_deref() != Some(dir) {
                crate::settings::set(|s| s.last_dir = Some(dir.to_path_buf()));
            }
            self.last_dir = Some(dir.to_path_buf());
        }
    }

    fn file_dialog(&self) -> rfd::FileDialog {
        let d = rfd::FileDialog::new()
            .add_filter("Antenna files (.maa, .nec, .ez)", &["maa", "MAA", "nec", "NEC", "ez", "EZ"])
            .add_filter("MMANA files (.maa)", &["maa", "MAA"])
            .add_filter("NEC files (.nec)", &["nec", "NEC"])
            .add_filter("EZNEC files (.ez)", &["ez", "EZ"]);
        match &self.last_dir {
            Some(dir) => d.set_directory(dir),
            None => d,
        }
    }

    fn save_to(&mut self, p: PathBuf) {
        match crate::mcp::save(&self.ant, &p) {
            Ok((p, shown)) => {
                let kind = crate::file_name::kind(&shown);
                let (is_ez, is_nec) = (kind == Some(crate::file_name::Kind::Ez), kind == Some(crate::file_name::Kind::Nec));
                let left_out = not_saved(&self.ant, is_ez, is_nec);
                self.status = format!("Saved {shown}");
                if !left_out.is_empty() {
                    let kind = if is_ez { "EZNEC" } else { "MMANA" };
                    self.error = Some(format!(
                        "Saved with notes: {kind} files can't hold everything in this antenna, so {} left out of {}:\n• {}\n\nSave as NEC (.nec) to keep it all.",
                        if left_out.len() == 1 { "this was" } else { "these were" },
                        shown,
                        left_out.join("\n• ")
                    ));
                    self.status += " (some parts left out)";
                }
                self.remember_file(&p);
                self.path = Some(p);
                self.file_name = Some(shown);
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn start_calc(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let (tx, rx) = channel();
        let a = self.ant.clone();
        self.calc_for = Some(a.clone());
        let n = self.threads;
        let ctx = ctx.clone();
        let p = self.new_progress();
        std::thread::spawn(move || {
            let r = pool(n).install(|| mom::calculate_tracked(&a, &p));
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.job = Some(Job::Calc(rx, Instant::now()));
        self.status = format!("Calculating on {} threads…", self.threads);
    }

    fn start_sweep(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let (tx, rx) = channel();
        let a = self.ant.clone();
        let (f0, f1, st, g, n) = (self.sweep_f0, self.sweep_f1, self.sweep_steps, self.sweep_gain, self.threads);
        let ctx = ctx.clone();
        let p = self.new_progress();
        std::thread::spawn(move || {
            let r = pool(n).install(|| mom::sweep_tracked(&a, f0, f1, st, g, &p));
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.job = Some(Job::Sweep(rx, Instant::now()));
        self.status = format!("Sweeping {} frequencies on {} threads…", self.sweep_steps, self.threads);
    }

    fn start_opt(&mut self, ctx: &egui::Context) {
        if self.busy() || self.opt_vars.is_empty() {
            return;
        }
        let (tx, rx) = channel();
        let a = self.ant.clone();
        let vars = self.opt_vars.clone();
        let goals = self.goals.clone();
        let n = self.threads;
        let stop = self.new_progress();
        let ctx = ctx.clone();
        self.opt_log.clear();
        self.opt_result = None;
        std::thread::spawn(move || {
            let c2 = ctx.clone();
            pool(n).install(|| optimize::run(a, vars, goals, stop, tx, move || c2.request_repaint()));
            ctx.request_repaint();
        });
        self.job = Some(Job::Opt(rx, Instant::now()));
        self.status = format!("Optimizing on {} threads…", self.threads);
    }

    fn poll(&mut self) {
        let Some(job) = self.job.take() else { return };
        match job {
            Job::Calc(rx, t) => match rx.try_recv() {
                Ok(Ok(r)) => {
                    self.status = status_line(&r.result);
                    if !r.warnings.is_empty() {
                        self.status += &format!("  ⚠ {}", r.warnings.join(" "));
                    }
                    self.history.push(r.result.clone());
                    self.calc = Some(r);
                    self.calc_ant = self.calc_for.take();
                }
                Ok(Err(e)) if e == STOPPED => self.status = "Calculation stopped.".into(),
                Ok(Err(e)) => {
                    self.error = Some(e);
                    self.status = "Calculation failed.".into();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.job = Some(Job::Calc(rx, t)),
                Err(_) => self.status = "Calculation stopped.".into(),
            },
            Job::Sweep(rx, t) => match rx.try_recv() {
                Ok(Ok(r)) => {
                    self.status = format!("Sweep of {} frequencies done in {:.0} ms on {} threads.", r.points.len(), r.t_ms, r.threads);
                    self.sweep = Some(r);
                }
                Ok(Err(e)) if e == STOPPED => self.status = "Sweep stopped.".into(),
                Ok(Err(e)) => {
                    self.error = Some(e);
                    self.status = "Sweep failed.".into();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.job = Some(Job::Sweep(rx, t)),
                Err(_) => self.status = "Sweep stopped.".into(),
            },
            Job::Compare(rx, t, p) => match rx.try_recv() {
                Ok(Ok(cmp)) => {
                    let bytes = crate::report::build_comparison(&self.ant, self.path.as_deref(), &cmp);
                    match std::fs::write(&p, bytes) {
                        Ok(()) => {
                            self.remember_dir(&p);
                            let failed: Vec<&str> = cmp.runs.iter().filter(|r| r.calc.is_err() || r.sweep.is_err()).map(|r| r.label.as_str()).collect();
                            let viewer = show_pdf(&p);
                            self.status = format!(
                                "Engine comparison saved to {} in {:.0} s{}{}",
                                saved_where(&p),
                                t.elapsed().as_secs_f64(),
                                if failed.is_empty() { String::new() } else { format!(" ({} failed: see the report)", failed.join(", ")) },
                                viewer
                            );
                        }
                        Err(e) => self.error = Some(format!("Couldn't save the report to {}: {}", p.display(), e)),
                    }
                }
                Ok(Err(e)) if e == STOPPED => self.status = "Engine comparison stopped.".into(),
                Ok(Err(e)) => {
                    self.error = Some(e);
                    self.status = "Engine comparison failed.".into();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.job = Some(Job::Compare(rx, t, p)),
                Err(_) => self.status = "Engine comparison stopped.".into(),
            },
            Job::Resonance(rx, t) => match rx.try_recv() {
                Ok(Ok(r)) => {
                    self.status = format!("Found {} resonance(s) in {:.0} ms.", r.resonances.len(), t.elapsed().as_secs_f64() * 1e3);
                    self.tools.sel = 0;
                    self.tools.report = Some(r);
                }
                Ok(Err(e)) if e == STOPPED => self.status = "Resonance search stopped.".into(),
                Ok(Err(e)) => {
                    self.error = Some(e);
                    self.status = "Resonance search failed.".into();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.job = Some(Job::Resonance(rx, t)),
                Err(_) => self.status = "Resonance search stopped.".into(),
            },
            Job::Opt(rx, t) => {
                let mut finished = false;
                loop {
                    match rx.try_recv() {
                        Ok(optimize::Msg::Progress(s)) => self.opt_log.push(s),
                        Ok(optimize::Msg::Done { ant, steps, evals, ms, failed, error }) => {
                            let mut txt = format!("{} steps, {} antenna calculations in {:.1} s on {} threads.", steps, evals, ms / 1000.0, self.threads);
                            if ant.wires == self.ant.wires {
                                txt += " No better antenna was found.";
                            }
                            if failed > 0 {
                                txt += &format!(" {failed} trial antennas couldn't be calculated, e.g.: {}", error.unwrap_or_default());
                            }
                            self.status = format!("Optimizer finished: {}", txt);
                            self.opt_result = Some((ant, txt));
                            finished = true;
                            break;
                        }
                        Ok(optimize::Msg::Failed(e)) => {
                            self.error = Some(e);
                            finished = true;
                            break;
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(_) => {
                            finished = true;
                            break;
                        }
                    }
                }
                if !finished {
                    self.job = Some(Job::Opt(rx, t));
                }
            }
        }
    }

    // ------------------------------------------------------------------ menus

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New").clicked() {
                    self.set_antenna(Antenna::blank());
                    self.path = None;
                    self.file_name = None;
                }
                if ui.button("Open…").clicked() {
                    if let Some(p) = self.file_dialog().pick_file() {
                        self.open_path(p);
                    }
                }
                if ui.button("Save").clicked() {
                    match self.path.clone() {
                        Some(p) => self.save_to(p),
                        None => self.save_as(),
                    }
                }
                if ui.button("Save as…").clicked() {
                    self.save_as();
                }
                if ui.button("Save as EZNEC (.ez)…").clicked() {
                    let name = crate::file_name::suggested(self.file_name.as_deref(), &self.ant.name, "ez");
                    if let Some(p) = self.file_dialog().set_file_name(name).save_file() {
                        let p = if p.extension().is_none() { p.with_extension("ez") } else { p };
                        self.save_to(p);
                    }
                }
                if ui.button("Save as NEC (.nec)…").clicked() {
                    let name = crate::file_name::suggested(self.file_name.as_deref(), &self.ant.name, "nec");
                    if let Some(p) = self.file_dialog().set_file_name(name).save_file() {
                        let p = if p.extension().is_none() { p.with_extension("nec") } else { p };
                        self.save_to(p);
                    }
                }
                ui.separator();
                ui.menu_button("Examples", |ui| {
                    for (i, n) in Antenna::example_names().iter().enumerate() {
                        if ui.button(*n).clicked() {
                            self.set_antenna(Antenna::example(i));
                            self.path = None;
                            self.file_name = None;
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if ui.button("Preferences…").clicked() {
                    self.open_prefs();
                    ui.close();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Tools", |ui| {
                if ui.button("Resonance finder…").clicked() {
                    self.tools.range_for(self.ant.freq_mhz);
                    self.tools.res_open = true;
                    ui.close();
                }
                if ui.button("Match calculator…").clicked() {
                    self.fill_match_from_last();
                    self.tools.match_open = true;
                    ui.close();
                }
                if ui.button("Stack / bay array…").on_hover_text("Copies of the antenna stacked and/or side by side, fed in phase").clicked() {
                    self.stack.open = true;
                    ui.close();
                }
                if ui.button("Great circle map…").on_hover_text("The horizontal pattern on a world map centred on your locator, from the last calculation").clicked() {
                    self.great_circle.open = true;
                    ui.close();
                }
                if ui.button("RF exposure…").on_hover_text("Field strength around the antenna against exposure limits, from the last calculation").clicked() {
                    self.exposure.open = true;
                    ui.close();
                }
                ui.separator();
                if ui
                    .button("Antenna report (PDF)…")
                    .on_hover_text("The antenna, the Calculate tab's results and patterns, the resonance finder's and match calculator's results, and RF exposure maps")
                    .clicked()
                {
                    ui.close();
                    self.save_report();
                }
                // only in advanced mode, when there is an external NEC program to compare with
                if self.advanced
                    && crate::nec::engine_available(Engine::External)
                    && ui
                        .add_enabled(!self.busy(), egui::Button::new("Engine comparison report (PDF)…"))
                        .on_hover_text("This antenna calculated with Galerkin and with your external NEC program, side by side: impedance, SWR, gain, F/B, patterns and a sweep")
                        .clicked()
                {
                    ui.close();
                    self.start_compare(ui.ctx());
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.add(egui::Button::new("Help for this tab").shortcut_text("F1")).clicked() {
                    self.help.show(self.tab.help_page());
                    ui.close();
                }
                if ui.button("Getting started").clicked() {
                    self.help.show("getting-started");
                    ui.close();
                }
                ui.menu_button("Help topics", |ui| {
                    for t in crate::help::TOPICS {
                        if ui.button(crate::help::title(t)).clicked() {
                            self.help.show(t.id);
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if ui.button("About wireant…").clicked() {
                    self.about_open = true;
                    ui.close();
                }
            });
        });
    }

    /// The tabs: a rail down the left of a wide window, a bar along the bottom of a phone.
    fn nav(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::NONE.fill(ui.visuals().window_fill).inner_margin(egui::Margin::symmetric(4, 6));
        if narrow(ui.ctx()) {
            egui::Panel::bottom("nav").frame(frame).show(ui, |ui| {
                let w = ui.available_width() / Tab::ALL.len() as f32;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for t in Tab::ALL {
                        if nav_item(ui, self.tab == t, t.icon(), t.short(), Vec2::new(w, 50.0)).clicked() {
                            self.tab = t;
                        }
                    }
                });
            });
        } else {
            egui::Panel::left("nav").resizable(false).exact_size(84.0).frame(frame).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for t in Tab::ALL {
                    if nav_item(ui, self.tab == t, t.icon(), t.short(), Vec2::new(76.0, 58.0)).on_hover_text(t.label()).clicked() {
                        self.tab = t;
                    }
                }
            });
        }
    }

    /// Asks where to save the PDF report (next to the antenna file with its name, or
    /// "untitled.pdf" in the last folder used) and writes it.
    fn save_report(&mut self) {
        let (dir, name) = report_target(self.path.as_deref(), self.file_name.as_deref(), self.last_dir.as_deref());
        let mut d = rfd::FileDialog::new().set_title("Save antenna report").add_filter("PDF files (.pdf)", &["pdf", "PDF"]).set_file_name(name);
        if let Some(dir) = dir.filter(|d| d.is_dir()) {
            d = d.set_directory(dir);
        }
        let Some(p) = d.save_file() else { return };
        let p = if p.extension().is_none() { p.with_extension("pdf") } else { p };
        let bytes = crate::report::build(&self.ant, self.path.as_deref(), self.calc.as_ref(), &self.history, &self.tools, &self.view, &self.exposure);
        match std::fs::write(&p, bytes) {
            Ok(()) => {
                self.remember_dir(&p);
                let mut missing = vec![];
                if self.calc.is_none() {
                    missing.push("no calculation");
                }
                if self.tools.report.is_none() {
                    missing.push("resonance finder not run");
                }
                let viewer = show_pdf(&p);
                self.status = format!(
                    "Report saved to {}{}{}",
                    saved_where(&p),
                    if missing.is_empty() { String::new() } else { format!(" ({})", missing.join(", ")) },
                    viewer
                );
            }
            Err(e) => self.error = Some(format!("Couldn't save the report to {}: {}", p.display(), e)),
        }
    }

    /// Asks where to save the engine comparison report, then calculates the antenna
    /// with both engines in the background; [`Self::poll`] writes it.
    fn start_compare(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let (dir, name) = report_target(self.path.as_deref(), self.file_name.as_deref(), self.last_dir.as_deref());
        let name = format!("{} engine comparison.pdf", name.strip_suffix(".pdf").unwrap_or(&name));
        let mut d = rfd::FileDialog::new().set_title("Save engine comparison report").add_filter("PDF files (.pdf)", &["pdf", "PDF"]).set_file_name(name);
        if let Some(dir) = dir.filter(|d| d.is_dir()) {
            d = d.set_directory(dir);
        }
        let Some(p) = d.save_file() else { return };
        let p = if p.extension().is_none() { p.with_extension("pdf") } else { p };
        let (tx, rx) = channel();
        let a = self.ant.clone();
        let n = self.threads;
        let ctx = ctx.clone();
        let prog = self.new_progress();
        std::thread::spawn(move || {
            let r = pool(n).install(|| crate::report::compare(&a, &prog));
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.job = Some(Job::Compare(rx, Instant::now(), p));
        self.status = "Calculating with Galerkin and the external NEC program…".into();
    }

    /// The comparison job's progress, in a window of its own while it runs.
    fn compare_progress(&self, ctx: &egui::Context) {
        if matches!(self.job, Some(Job::Compare(..))) {
            egui::Window::new("Engine comparison report").collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label("Calculating with Galerkin, then with the external NEC program, each at the antenna's frequency and over a sweep.");
                progress::show(ui, &self.prog);
            });
        }
    }

    /// The match calculator's load from the last calculation, if there is one.
    fn fill_match_from_last(&mut self) {
        if let Some(c) = &self.calc {
            self.tools.m_f = c.result.freq_mhz;
            self.tools.m_r = c.result.z.re;
            self.tools.m_x = c.result.z.im;
            self.tools.m_set = true;
        }
        self.tools.m_z0 = self.ant.z0;
        // the gamma match is worked out for the driven element's own diameter
        if let Some(w) = self.ant.sources.first().and_then(|s| self.ant.wires.get(s.wire)) {
            self.tools.g_del = (w.r * 2e3 * 100.0).round() / 100.0;
        }
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = true;
        let mut close = false;
        egui::Window::new("About").collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.vertical_centered(|ui| {
                ui.heading("wireant");
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
            });
            ui.add_space(6.0);
            ui.label("Models wire antennas: impedance, SWR, gain, front-to-back, radiation patterns, frequency sweeps and an optimizer, with the Galerkin, MININEC and NEC-2 engines.");
            ui.add_space(6.0);
            ui.label("The latest version for Windows, macOS and Linux can be downloaded from:");
            ui.hyperlink_to(RELEASES_URL, RELEASES_URL);
            ui.add_space(6.0);
            ui.label(format!("{} processor threads available.", self.max_threads));
            ui.label("Free software under the GNU General Public License, version 3 or later.");
            ui.add_space(6.0);
            ui.vertical_centered(|ui| {
                if ui.button("OK").clicked() {
                    close = true;
                }
            });
        });
        if close || !open {
            self.about_open = false;
        }
    }

    fn open_prefs(&mut self) {
        self.prefs = Some(Prefs { s: crate::settings::get(), test: None, test_msg: String::new() });
    }

    fn prefs_window(&mut self, ctx: &egui::Context) {
        let Some(p) = self.prefs.as_mut() else { return };
        if let Some(t) = &p.test {
            if let Some(m) = t.lock().ok().and_then(|mut m| m.take()) {
                p.test_msg = m;
                p.test = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        let mut open = true;
        let mut close = false;
        let mut save = false;
        let mut test = false;
        egui::Window::new("Preferences").collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.set_max_width(560.0);
            ui.checkbox(&mut p.s.advanced, "Advanced mode")
                .on_hover_text("Shows the engine choices, the external NEC program and the thread counts. Off, wireant uses the Galerkin engine on every processor thread.");
            ui.add_space(8.0);
            ui.heading("Start-up");
            ui.horizontal(|ui| {
                ui.label("Start with:");
                ui.radio_value(&mut p.s.open_last, false, "a blank antenna");
                ui.radio_value(&mut p.s.open_last, true, "the last antenna opened");
            });
            ui.checkbox(&mut p.s.calc_on_open, "Calculate antenna files when opened")
                .on_hover_text("Each time an antenna file is opened, at start-up or with File → Open, go to the Calculate tab and calculate it");
            if p.s.advanced {
                ui.horizontal(|ui| {
                    ui.label("Engine:");
                    let mut e = p.s.default_engine.unwrap_or(Engine::Galerkin);
                    engine_pick(ui, "pref_engine", &mut e);
                    p.s.default_engine = Some(e);
                });
            }
            ui.add_space(8.0);
            ui.heading("Appearance");
            ui.horizontal(|ui| {
                ui.label("Theme:");
                for (v, l) in [("", "follow the system"), ("light", "light"), ("dark", "dark")] {
                    if ui.radio_value(&mut p.s.theme, v.to_string(), l).changed() {
                        crate::theme::apply_preference(ui.ctx(), &p.s.theme);
                    }
                }
            });
            if p.s.advanced {
                ui.add_space(8.0);
                ui.heading("External NEC program");
                ui.label("Your own copy of NEC-4, NEC-5 or another NEC program, used as Engine → External NEC. Each calculation writes the same card deck as for NEC-2 to in.nec in a temporary folder, runs the program there, and reads its report from out.txt, any other file it writes, or what it prints.");
                ui.add_space(4.0);
                egui::Grid::new("prefs_nec").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Program:");
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut p.s.nec_path).desired_width(380.0).hint_text("path to the NEC program"));
                        if ui.button("Browse…").clicked() {
                            if let Some(f) = rfd::FileDialog::new().set_title("NEC program").pick_file() {
                                p.s.nec_path = f.display().to_string();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Arguments:");
                    ui.add(egui::TextEdit::singleline(&mut p.s.nec_args).desired_width(380.0).hint_text(crate::settings::DEFAULT_NEC_ARGS))
                        .on_hover_text("{in} and {out} become the input and output file names (in.nec, out.txt), e.g. \"{in} {out}\" or \"-i{in} -o{out}\". Leave empty for a program that asks for the names.");
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut p.s.nec_stdin, "Type the file names when the program asks for them");
                    ui.end_row();
                    ui.label("Runs at once:");
                    ui.horizontal(|ui| {
                        ui.add(crate::num::Num::new(&mut p.s.nec_jobs).range(0..=256));
                        ui.label("in sweeps and the optimizer (0 = one per processor thread)");
                    });
                    ui.end_row();
                });
                if !p.s.nec_path.trim().is_empty() && !std::path::Path::new(p.s.nec_path.trim()).is_file() {
                    ui.colored_label(Color32::from_rgb(180, 60, 40), "That program wasn't found.");
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let ready = p.s.external_ready() && p.test.is_none();
                    if ui.add_enabled(ready, egui::Button::new("Save and test")).on_hover_text("Saves these settings and calculates the half-wave dipole example with the external program").clicked() {
                        test = true;
                    }
                    if p.test.is_some() {
                        ui.spinner();
                        ui.label("Running…");
                    }
                });
                if !p.test_msg.is_empty() {
                    ui.label(&p.test_msg);
                }
                let last = crate::nec::external_last_dir();
                if last.is_dir() {
                    ui.horizontal(|ui| {
                        ui.label(format!("Last run's input and output: {}", last.display()));
                        if ui.small_button("Open folder").clicked() {
                            open_in_viewer(&last);
                        }
                    });
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    save = true;
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if save || test {
            let s = p.s.clone();
            crate::settings::set(|cur| {
                let (last_dir, last_file) = (cur.last_dir.clone(), cur.last_file.clone());
                *cur = s;
                cur.last_dir = last_dir;
                cur.last_file = last_file;
            });
        }
        if test {
            let slot = Arc::new(std::sync::Mutex::new(None));
            p.test = Some(slot.clone());
            p.test_msg.clear();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut a = Antenna::example(0);
                a.engine = Engine::External;
                let msg = match mom::calculate(&a) {
                    Ok(r) => format!("✔ It works. {}: {}", a.name, status_line(&r.result)),
                    Err(e) => format!("✘ {e}"),
                };
                if let Ok(mut m) = slot.lock() {
                    *m = Some(msg);
                }
                ctx.request_repaint();
            });
        }
        if save || test {
            self.advanced = p.s.advanced;
            self.apply_mode();
        }
        if close || !open {
            self.prefs = None;
        }
    }

    fn tool_windows(&mut self, ctx: &egui::Context) {
        let busy = self.busy();
        let searching = matches!(self.job, Some(Job::Resonance(..))).then(|| self.prog.as_ref());
        let mut acts = crate::tools::resonance_window(ctx, &mut self.tools, self.ant.z0, busy, searching);
        acts.extend(crate::tools::match_window(ctx, &mut self.tools, self.calc.is_some()));
        crate::exposure::window(ctx, &mut self.exposure, &self.ant, self.calc.as_ref());
        crate::greatcircle::window(ctx, &mut self.great_circle, &self.ant, self.calc.as_ref());
        if let Some(f) = crate::dem::window(ctx, &mut self.terrain_fetch, &mut self.great_circle) {
            self.undo.push(self.ant.clone());
            let t = &mut self.ant.ground.terrain;
            t.enabled = true;
            t.profiles = f.profiles;
            let pts: usize = t.profiles.iter().map(|p| p.points.len()).sum();
            self.status = format!(
                "{} terrain profiles from elevation data ({pts} points; the ground at the antenna is {:.0} m above sea level; {} tile{}, {} downloaded). Undo brings back the old terrain.",
                t.profiles.len(),
                f.site_height,
                f.tiles,
                if f.tiles == 1 { "" } else { "s" },
                f.downloaded
            );
        }
        if let Some(a) = crate::stack::window(ctx, &mut self.stack, &self.ant) {
            if !self.busy() {
                self.undo.push(self.ant.clone());
                let n = a.wires.len();
                self.ant = a;
                self.calc = None;
                self.wire_edit = None;
                self.selected_wire = None;
                self.status = format!("Made the array ({n} wires). Press Calculate to see it; Undo brings back the single antenna.");
            }
        }
        for a in acts {
            match a {
                crate::tools::ToolAction::FindResonances => {
                    if self.busy() {
                        continue;
                    }
                    let (tx, rx) = channel();
                    let a = self.ant.clone();
                    let (f0, f1, n, lim, th) = (self.tools.res_f0, self.tools.res_f1, self.tools.res_steps, self.tools.res_limit, self.threads);
                    let c2 = ctx.clone();
                    let p = self.new_progress();
                    std::thread::spawn(move || {
                        let r = pool(th).install(|| crate::tools::find_tracked(&a, f0, f1, n, lim, &p));
                        let _ = tx.send(r);
                        c2.request_repaint();
                    });
                    self.job = Some(Job::Resonance(rx, Instant::now()));
                    self.status = format!("Searching {f0}–{f1} MHz for resonances on {} threads…", self.threads);
                }
                crate::tools::ToolAction::SetFreq(f) => {
                    self.ant.freq_mhz = (f * 1e5).round() / 1e5;
                    self.status = format!("Frequency set to {:.5} MHz.", self.ant.freq_mhz);
                }
                crate::tools::ToolAction::MatchAt(f, z) => {
                    self.tools.m_f = f;
                    self.tools.m_r = z.re;
                    self.tools.m_x = z.im;
                    self.tools.m_z0 = self.ant.z0;
                    self.tools.m_set = true;
                    self.tools.match_open = true;
                }
                crate::tools::ToolAction::UseLast => self.fill_match_from_last(),
                crate::tools::ToolAction::AddMatch(plan, f) => {
                    if self.busy() {
                        continue;
                    }
                    let before = self.ant.clone();
                    match crate::matching::apply(&mut self.ant, &plan, f) {
                        Ok(msg) => {
                            self.undo.push(before);
                            self.calc = None;
                            self.wire_edit = None;
                            let engine_note = if self.ant.engine == Engine::Mininec && !self.ant.lines.is_empty() {
                                " MININEC can't calculate it: choose Galerkin or NEC-2 under Calculate → Engine."
                            } else {
                                " Press Calculate to check it."
                            };
                            self.status = format!("{msg}{engine_note}");
                        }
                        Err(e) => {
                            self.ant = before;
                            self.error = Some(e);
                        }
                    }
                }
            }
        }
    }

    fn save_as(&mut self) {
        let name = crate::file_name::suggested(self.file_name.as_deref(), &self.ant.name, "maa");
        if let Some(p) = self.file_dialog().set_file_name(name).save_file() {
            self.save_to(p);
        }
    }

    // ------------------------------------------------------------------ geometry

    fn geometry(&mut self, ui: &mut egui::Ui) {
        let phone = narrow(ui.ctx());
        let ncols = if phone { 1 } else { 2 };
        // a phone scrolls up and down only: everything below fits the width
        let scroll = if phone { egui::ScrollArea::vertical() } else { egui::ScrollArea::both() };
        scroll.auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Name");
                let w = if phone { ui.available_width() - 8.0 } else { 320.0 };
                ui.add(egui::TextEdit::singleline(&mut self.ant.name).desired_width(w));
                if !phone {
                    ui.separator();
                }
                ui.label("Frequency (MHz)");
                if ui.add(crate::num::Num::new(&mut self.ant.freq_mhz).speed(0.01).range(0.01..=30000.0).max_decimals(4)).changed() {
                    self.reset_sweep_band();
                }
                ui.label(format!("λ = {:.3} m", self.ant.lambda()));
            });
            ui.add_space(6.0);
            card!(ui, "card_wires", "Wires", |ui| {
                ui.label(format!("({})", self.ant.wires.len()));
                if ui.button("➕ Add wire").clicked() {
                    let w = self.ant.wires.last().cloned().unwrap_or(Wire::new([0.0, -1.0, 0.0], [0.0, 1.0, 0.0], 1e-3));
                    let mut w2 = w.clone();
                    w2.p1[0] += 1.0;
                    w2.p2[0] += 1.0;
                    self.ant.wires.push(w2);
                }
                if let Some(s) = self.selected_wire {
                    if ui.button("Copy selected").clicked() && s < self.ant.wires.len() {
                        let w = self.ant.wires[s].clone();
                        self.ant.wires.push(w);
                    }
                }
                self.radials_button(ui);
            }, |ui| {
                let mut delete = None;
                if narrow(ui.ctx()) {
                    // a phone: one line per wire; tap it for the wire editor
                    for (i, w) in self.ant.wires.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.add(egui::Button::new(RichText::new(format!("{}", i + 1)).strong()).min_size(Vec2::new(40.0, 40.0))).clicked() {
                                self.wire_edit = Some(i);
                            }
                            let pt = |p: [f64; 3]| format!("{:.3}, {:.3}, {:.3}", p[0], p[1], p[2]);
                            let resp = ui.vertical(|ui| {
                                ui.set_max_width(ui.available_width() - 56.0); // room for 🗑
                                let seg = if w.seg > 0 { format!(", {} segments", w.seg) } else { String::new() };
                                ui.label(format!("{:.3} m, Ø {} mm{}", w.length(), short(w.r * 2000.0), seg));
                                ui.add(egui::Label::new(RichText::new(format!("{}  →  {}", pt(w.p1), pt(w.p2))).small().weak()).wrap());
                            });
                            if ui.interact(resp.response.rect, ui.id().with(("wire_row", i)), egui::Sense::click()).clicked() {
                                self.wire_edit = Some(i);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("🗑").clicked() {
                                    delete = Some(i);
                                }
                            });
                        });
                        ui.separator();
                    }
                } else {
                    egui::Grid::new("wires").striped(true).spacing([6.0, 3.0]).show(ui, |ui| {
                        for h in ["No.", "X1 (m)", "Y1 (m)", "Z1 (m)", "X2 (m)", "Y2 (m)", "Z2 (m)", "R (mm)", "Seg", "Length (m)", "Insulation (mm)", "εr", "VF", ""] {
                            ui.label(RichText::new(h).strong());
                        }
                        ui.end_row();
                        for (i, w) in self.ant.wires.iter_mut().enumerate() {
                            let sel = self.selected_wire == Some(i);
                            if ui.selectable_label(sel, format!("{}", i + 1)).clicked() {
                                self.selected_wire = if sel { None } else { Some(i) };
                            }
                            for v in w.p1.iter_mut().chain(w.p2.iter_mut()) {
                                ui.add(crate::num::Num::new(v).speed(0.01).max_decimals(4).min_decimals(3));
                            }
                            let mut rmm = w.r * 1000.0;
                            if ui.add(crate::num::Num::new(&mut rmm).speed(0.01).range(0.001..=1000.0).max_decimals(3)).changed() {
                                w.r = rmm / 1000.0;
                            }
                            let mut auto = w.seg <= 0;
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut auto, "auto").changed() {
                                    w.seg = if auto { -1 } else { 10 };
                                }
                                if !auto {
                                    ui.add(crate::num::Num::new(&mut w.seg).range(1..=2000));
                                }
                            });
                            ui.label(format!("{:.4}", w.length()));
                            let mut tmm = w.ins_t * 1000.0;
                            if ui
                                .add(crate::num::Num::new(&mut tmm).speed(0.01).range(0.0..=100.0).max_decimals(3))
                                .on_hover_text("Insulation thickness (0 = bare wire)")
                                .changed()
                            {
                                w.ins_t = tmm / 1000.0;
                                if w.ins_t > 0.0 && w.ins_eps <= 1.0 {
                                    w.ins_eps = 3.5;
                                }
                            }
                            ui.add_enabled(w.ins_t > 0.0, crate::num::Num::new(&mut w.ins_eps).speed(0.05).range(1.0..=20.0).max_decimals(2))
                                .on_hover_text("Relative permittivity: PVC 3.5, polyethylene 2.3, PTFE 2.1");
                            ui.label(if w.insulated() { format!("{:.3}", w.velocity_factor()) } else { "—".into() })
                                .on_hover_text("Estimated velocity factor of this wire from its insulation");
                            if ui.small_button("🗑").on_hover_text("Delete wire").clicked() {
                                delete = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label("Insulation for all wires:");
                    ui.add(crate::num::Num::new(&mut self.ins_all_mm).speed(0.01).range(0.0..=100.0).suffix(" mm"));
                    egui::ComboBox::from_id_salt("ins_mat")
                        .selected_text(format!("{} (εr {})", INSULATIONS[self.ins_all_kind].0, INSULATIONS[self.ins_all_kind].1))
                        .show_ui(ui, |ui| {
                            for (k, (name, e)) in INSULATIONS.iter().enumerate() {
                                ui.selectable_value(&mut self.ins_all_kind, k, format!("{name} (εr {e})"));
                            }
                        });
                    if ui.button("Apply to all").clicked() {
                        for w in self.ant.wires.iter_mut() {
                            w.ins_t = self.ins_all_mm / 1000.0;
                            w.ins_eps = INSULATIONS[self.ins_all_kind].1;
                        }
                    }
                    if ui.button("Remove all").clicked() {
                        for w in self.ant.wires.iter_mut() {
                            w.ins_t = 0.0;
                        }
                    }
                });
                if let Some(i) = delete {
                    self.delete_wire(i);
                }
            });
            let nw = self.ant.wires.len().max(1);
            ui.add_space(8.0);
            ui.columns(ncols, |cols| {
                let ui = &mut cols[0];
                card!(ui, "card_sources", "Sources", |ui| {
                    if ui.button("➕ Add").clicked() {
                        self.ant.sources.push(Source { wire: 0, pos: 0.5, phase_deg: 0.0, volts: 1.0, current: false });
                    }
                }, |ui| {
                    let mut del = None;
                    egui::Grid::new("sources").striped(!phone).show(ui, |ui| {
                        let mut c = Cols::new(ui, &["Wire", "Position", "Phase (°)", "Value", "Type", ""]);
                        for (i, s) in self.ant.sources.iter_mut().enumerate() {
                            c.next(ui);
                            wire_pick(ui, ("sw", i), &mut s.wire, nw);
                            c.next(ui);
                            pos_pick(ui, ("sp", i), &mut s.pos);
                            c.next(ui);
                            ui.add(crate::num::Num::new(&mut s.phase_deg).speed(1.0).range(-360.0..=360.0));
                            c.next(ui);
                            ui.add(crate::num::Num::new(&mut s.volts).speed(0.01).range(0.0..=1e6).suffix(if s.current { " A" } else { " V" }));
                            c.next(ui);
                            egui::ComboBox::from_id_salt(("st", i))
                                .selected_text(if s.current { "current" } else { "voltage" })
                                .width(70.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut s.current, false, "voltage");
                                    ui.selectable_value(&mut s.current, true, "current");
                                })
                                .response
                                .on_hover_text("With several sources: a voltage source keeps its voltage, a current source its current (amps at this phase), as phased arrays are usually fed. With one source it makes no difference.");
                            c.next(ui);
                            if ui.small_button("🗑").clicked() {
                                del = Some(i);
                            }
                            c.end(ui);
                        }
                    });
                    if let Some(i) = del {
                        self.ant.sources.remove(i);
                    }
                });
                let ui = &mut cols[cols.len() - 1];
                card!(ui, "card_loads", "Loads", |ui| {
                    if ui.button("➕ R+jX").clicked() {
                        self.ant.loads.push(Load { wire: 0, pos: 0.5, kind: LoadKind::Rx { r: 0.0, x: 0.0 } });
                    }
                    if ui.button("➕ L/C").clicked() {
                        self.ant.loads.push(Load { wire: 0, pos: 0.5, kind: LoadKind::Lc { l_uh: 1.0, c_pf: 0.0, q: 0.0 } });
                    }
                    if ui
                        .button("➕ Coax choke")
                        .on_hover_text("Coax wound into a coil (an \"ugly balun\"), placed on the wire that stands for the outside of the feed line's shield, to stop common-mode current there")
                        .clicked()
                    {
                        self.ant.loads.push(Load { wire: 0, pos: 0.5, kind: LoadKind::Choke(Choke::default()) });
                    }
                    if ui
                        .button("➕ Ferrite choke")
                        .on_hover_text("Coax wound through ferrite toroids, or ferrite sleeves slipped over it, on the wire that stands for the outside of the shield. Uses the mix's measured permeability, so the choke's impedance changes with frequency as a real one does")
                        .clicked()
                    {
                        self.ant.loads.push(Load { wire: 0, pos: 0.5, kind: LoadKind::Ferrite(crate::ferrite::FerriteChoke::default()) });
                    }
                }, |ui| {
                    let mut del = None;
                    let f_hz = self.ant.freq_mhz * 1e6;
                    egui::Grid::new("loads").striped(!phone).show(ui, |ui| {
                        let mut c = Cols::new(ui, &["Wire", "Position", "Value", ""]);
                        for (i, l) in self.ant.loads.iter_mut().enumerate() {
                            c.next(ui);
                            wire_pick(ui, ("lw", i), &mut l.wire, nw);
                            c.next(ui);
                            pos_pick(ui, ("lp", i), &mut l.pos);
                            c.next(ui);
                            // the choke is a column of its own rows; the others a row that wraps on a phone
                            let choke = l.kind.is_choke();
                            let cell = |ui: &mut egui::Ui, f: &mut dyn FnMut(&mut egui::Ui)| {
                                if choke {
                                    ui.vertical(|ui| f(ui));
                                } else {
                                    hrow(ui, phone, |ui| f(ui));
                                }
                            };
                            cell(ui, &mut |ui| match &mut l.kind {
                                LoadKind::Choke(c) => {
                                    ui.vertical(|ui| {
                                        if phone {
                                            // short rows of their own: a wrapped row in a grid cell overlaps the next
                                            ui.horizontal(|ui| {
                                                choke_turns(ui, c);
                                                ui.label("turns");
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("former Ø");
                                                choke_former(ui, c);
                                                ui.label("mm");
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("coax Ø");
                                                choke_coax(ui, c);
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("length");
                                                choke_length(ui, c);
                                                ui.label("mm");
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("Q");
                                                choke_q(ui, c);
                                            });
                                        } else {
                                            ui.horizontal(|ui| {
                                                choke_turns(ui, c);
                                                ui.label("turns, Ø");
                                                choke_former(ui, c);
                                                ui.label("mm, coax");
                                                choke_coax(ui, c);
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label("length");
                                                choke_length(ui, c);
                                                ui.label("mm, Q");
                                                choke_q(ui, c);
                                            });
                                        }
                                        ui.add(egui::Label::new(RichText::new(format!("= {} µH ∥ {} pF, resonant {:.1} MHz", short(c.l_uh()), short(c.c_pf()), c.resonance_mhz())).weak()).wrap_mode(if phone { egui::TextWrapMode::Wrap } else { egui::TextWrapMode::Extend })).on_hover_text(
                                            "The coil's inductance (Nagaoka) and self-capacitance (Medhurst), modelled as a parallel trap: it blocks best around its resonance",
                                        );
                                    });
                                }
                                LoadKind::Ferrite(c) => ferrite_choke_editor(ui, ("lf", i), c, f_hz, phone),
                                LoadKind::Rx { r, x } => {
                                    ui.label("R");
                                    ui.add(crate::num::Num::new(r).speed(0.1));
                                    ui.label("jX");
                                    ui.add(crate::num::Num::new(x).speed(0.1));
                                }
                                LoadKind::Rlc { r, l_uh, c_pf, parallel } => {
                                    ui.label("R");
                                    ui.add(crate::num::Num::new(r).speed(0.1).range(0.0..=1e9));
                                    ui.label("L µH");
                                    ui.add(crate::num::Num::new(l_uh).speed(0.01).range(0.0..=1e6));
                                    ui.label("C pF");
                                    ui.add(crate::num::Num::new(c_pf).speed(0.5).range(0.0..=1e9));
                                    ui.checkbox(parallel, "parallel");
                                }
                                LoadKind::Lc { l_uh, c_pf, q } => {
                                    ui.label("L µH");
                                    ui.add(crate::num::Num::new(l_uh).speed(0.01).range(0.0..=1e6));
                                    ui.label("C pF");
                                    ui.add(crate::num::Num::new(c_pf).speed(0.5).range(0.0..=1e9));
                                    ui.label("Q");
                                    ui.add(crate::num::Num::new(q).speed(1.0).range(0.0..=1e6))
                                        .on_hover_text("0 = lossless. With both L and C set, they form a parallel trap.");
                                }
                            });
                            c.next(ui);
                            if ui.small_button("🗑").clicked() {
                                del = Some(i);
                            }
                            c.end(ui);
                        }
                    });
                    if let Some(i) = del {
                        self.ant.loads.remove(i);
                    }
                });
            });
            ui.add_space(8.0);
            card!(ui, "card_lines", "Transmission lines", |ui| {
                if ui.button("➕ Add").clicked() {
                    let b = if nw > 1 { 1 } else { 0 };
                    self.ant.lines.push(TLine::new(0, 0.5, b, 0.5));
                }
            }, |ui| {
                ui.label(RichText::new(format!("feed lines, phasing lines and stubs{}", if self.advanced { " — Galerkin and NEC-2 engines" } else { "" })).weak());
                if self.ant.lines.iter().any(|t| t.transformer.is_none()) {
                    let mut del = None;
                    egui::Grid::new("lines").striped(!phone).show(ui, |ui| {
                        let mut c = Cols::new(ui, &["From wire", "Position", "To wire", "Position", "Z0 (Ω)", "Length (m)", "Vel. factor", "Loss (dB/100 m)", "Reversed", "Parts", ""]);
                        for (i, t) in self.ant.lines.iter_mut().enumerate().filter(|(_, t)| t.transformer.is_none()) {
                            c.next(ui);
                            wire_pick(ui, ("taw", i), &mut t.a_wire, nw);
                            c.next(ui);
                            pos_pick(ui, ("tap", i), &mut t.a_pos);
                            c.next(ui);
                            wire_pick(ui, ("tbw", i), &mut t.b_wire, nw);
                            c.next(ui);
                            pos_pick(ui, ("tbp", i), &mut t.b_pos);
                            // a lumped series part replaces the line: its line values are unused
                            let line = t.series.is_none();
                            c.next(ui);
                            ui.add_enabled(line, crate::num::Num::new(&mut t.z0).speed(0.5).range(1.0..=10000.0));
                            c.next(ui);
                            ui.add_enabled(line, crate::num::Num::new(&mut t.length).speed(0.01).range(0.0..=1e6).max_decimals(4))
                                .on_hover_text("0 = the straight distance between the two ends");
                            c.next(ui);
                            ui.add_enabled(line, crate::num::Num::new(&mut t.vf).speed(0.005).range(0.1..=1.0).max_decimals(3))
                                .on_hover_text("Velocity factor: 1 for an air-spaced line, about 0.66 for solid-PE coax, 0.8 for foam");
                            c.next(ui);
                            ui.add_enabled(line, crate::num::Num::new(&mut t.loss_db).speed(0.05).range(0.0..=100.0).max_decimals(2))
                                .on_hover_text("Matched-line loss at the calculation frequency (NEC-2 ignores it)");
                            c.next(ui);
                            ui.add_enabled(line, egui::Checkbox::new(&mut t.reversed, "")).on_hover_text("Conductors swapped at the far end (a half twist)");
                            c.next(ui);
                            ui.label(parts_text(t)).on_hover_text("Lumped parts, from the Match calculator's \"Add to the antenna\". Delete the line to remove them.");
                            c.next(ui);
                            if ui.small_button("🗑").clicked() {
                                del = Some(i);
                            }
                            c.end(ui);
                        }
                    });
                    if let Some(i) = del {
                        self.ant.lines.remove(i);
                    }
                }
            });
            ui.add_space(8.0);
            card!(ui, "card_transformers", "Transformers", |ui| {
                self.transformers_head(ui);
            }, |ui| {
                self.transformers(ui, nw);
            });
            ui.add_space(8.0);
            card!(ui, "card_plates", "Plates", |ui| {
                if ui.button("➕ Add").clicked() {
                    let l = self.ant.lambda() / 2.0;
                    self.ant.plates.push(Plate::new([-l / 2.0, -l / 2.0, 0.0], [l, 0.0, 0.0], [0.0, l, 0.0]));
                }
            }, |ui| {
                ui.label(RichText::new(format!("flat conducting plates (reflectors, ground screens); a wire ending on a plate connects to it{}", if self.advanced { " — Galerkin engine" } else { "" })).weak());
                if !self.ant.plates.is_empty() {
                    let mut del = None;
                    egui::Grid::new("plates").striped(!phone).show(ui, |ui| {
                        let mut c = Cols::new(ui, &["Corner X, Y, Z (m)", "Edge 1 dX, dY, dZ (m)", "Edge 2 dX, dY, dZ (m)", "Divisions", ""]);
                        for (i, p) in self.ant.plates.iter_mut().enumerate() {
                            for v in [&mut p.corner, &mut p.edge1, &mut p.edge2] {
                                c.next(ui);
                                hrow(ui, phone, |ui| {
                                    for c in v.iter_mut() {
                                        ui.add(crate::num::Num::new(c).speed(0.01).max_decimals(4));
                                    }
                                });
                            }
                            c.next(ui);
                            ui.horizontal(|ui| {
                                ui.add(crate::num::Num::new(&mut p.n1).speed(0.2).range(0..=200));
                                ui.label("×");
                                ui.add(crate::num::Num::new(&mut p.n2).speed(0.2).range(0..=200));
                            })
                            .response
                            .on_hover_text("Mesh cells along each edge; 0 = automatic (about λ/10)");
                            c.next(ui);
                            if ui.small_button("🗑").clicked() {
                                del = Some(i);
                            }
                            c.end(ui);
                        }
                    });
                    if let Some(i) = del {
                        self.ant.plates.remove(i);
                    }
                }
            });
            ui.add_space(8.0);
            ui.columns(ncols, |cols| {
                let ui = &mut cols[0];
                card!(ui, "card_ground", "Ground and wire", |_ui| {}, |ui| {
                    if let Some(n) = ground_controls(ui, &mut self.ant) {
                        self.status = n;
                    }
                });
                let ui = &mut cols[cols.len() - 1];
                card!(ui, "card_segm", "Automatic segmentation", |_ui| {}, |ui| {
                    egui::Grid::new("segm").show(ui, |ui| {
                        ui.label("Shortest segment  λ /");
                        ui.add(crate::num::Num::new(&mut self.ant.seg.dm1).speed(1.0).range(10.0..=5000.0));
                        ui.end_row();
                        ui.label("Longest segment  λ /");
                        ui.add(crate::num::Num::new(&mut self.ant.seg.dm2).speed(1.0).range(4.0..=1000.0));
                        ui.end_row();
                        ui.label("Growth factor");
                        ui.add(crate::num::Num::new(&mut self.ant.seg.sc).speed(0.05).range(1.01..=3.0))
                            .on_hover_text("SC: the easing parameter (multiplier), 1 < SC <= 3");
                        ui.end_row();
                        ui.label("Shortest segments at each end");
                        ui.add(crate::num::Num::new(&mut self.ant.seg.ec).range(1..=64));
                        ui.end_row();
                    });
                });
            });
            ui.add_space(8.0);
            if self.ant.ground.kind != GroundKind::Free && self.ant.ground.terrain.enabled {
                let mut note = None;
                card!(ui, "card_terrain", "Terrain (patterns only)", |ui| {
                    if ui.button("🗺 From elevation data…").on_hover_text("Profiles all round from map elevation data (SRTM and others), downloaded for the antenna's latitude and longitude").clicked() {
                        self.terrain_fetch.open = true;
                    }
                    if ui.button("➕ Profile").on_hover_text("Another bearing: the heights are blended between bearings").clicked() {
                        let t = &mut self.ant.ground.terrain;
                        let b = t.profiles.last().map_or(0.0, |p| (p.bearing_deg + 90.0).rem_euclid(360.0));
                        t.profiles.push(TerrainProfile { bearing_deg: b, points: vec![[0.0, 0.0], [1000.0, 0.0]] });
                    }
                }, |ui| {
                    note = terrain_editor(ui, &mut self.ant.ground.terrain);
                });
                if let Some(n) = note {
                    self.status = n;
                }
            }
            card!(ui, "card_comment", "Comment", |_ui| {}, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.ant.comment).desired_rows(3).desired_width(f32::INFINITY));
            });
        });
        self.wire_editor(ui.ctx());
    }

    /// The Transformers card's title row: the "Feed through…" menu.
    fn transformers_head(&mut self, ui: &mut egui::Ui) {
        let at_source = !self.ant.sources.is_empty();
        ui.menu_button("➕ Feed through…", |ui| {
            if !at_source {
                ui.label("Add a source first: the transformer goes in at the source.");
                return;
            }
            use crate::matching::Counterpoise;
            let s = self.ant.sources[0].clone();
            let end_fed = crate::matching::open_end(&self.ant, s.wire, s.pos).is_some();
            // an end-fed wire: what joins the transformer's other terminal
            let id = ui.make_persistent_id("feed_counterpoise");
            let mut cp = ui.data_mut(|d| *d.get_temp_mut_or(id, Counterpoise::default_for(&self.ant)));
            let over_ground = self.ant.ground.kind != GroundKind::Free;
            if end_fed {
                ui.label(RichText::new(format!("The source is at the open end of wire {}: the secondary goes on a short junction wire there, with", s.wire + 1)).weak());
                ui.add_enabled(over_ground, egui::RadioButton::new(cp == Counterpoise::Coax, "the coax's shield down to the ground"))
                    .on_hover_text("A wire from the junction straight down to the ground: the outside of the coax, which is the counterpoise of most end-fed antennas. Add a choke on it to see how much the feed depends on it")
                    .on_disabled_hover_text("Needs ground under the antenna")
                    .clicked()
                    .then(|| cp = Counterpoise::Coax);
                ui.radio_value(&mut cp, Counterpoise::Wire, "a 0.05 λ counterpoise wire").on_hover_text("A short wire from the junction, leading away from the radiator");
                ui.radio_value(&mut cp, Counterpoise::None, "nothing (add your own)");
                if cp == Counterpoise::Coax && !over_ground {
                    cp = Counterpoise::Wire;
                }
                ui.data_mut(|d| d.insert_temp(id, cp));
                ui.separator();
            }
            for r in [49.0, 9.0, 4.0, 1.0, 0.25] {
                let x = Transformer { ratio: r, ..Transformer::default() };
                if ui.button(format!("{} transformer at the source", x.label())).clicked() {
                    let n = self.ant.wires.len();
                    crate::matching::feed_through_transformer_with(&mut self.ant, 0, x, cp);
                    let mut msg = if end_fed {
                        let what = match cp {
                            Counterpoise::Coax => format!(" Wire {} is the coax's shield, down to the ground.", n + 2),
                            Counterpoise::Wire => format!(" Wire {} is a 0.05 λ counterpoise.", n + 2),
                            Counterpoise::None => " Join a counterpoise or the coax's shield to the junction wire's far end.".into(),
                        };
                        format!(
                            "{} transformer: the source moved to feed wire {}, and the secondary is on junction wire {} at the end of wire {}.{what}",
                            x.label(), self.ant.wires.len(), n + 1, s.wire + 1
                        )
                    } else {
                        format!("{} transformer: the source moved to feed wire {}, the primary; the secondary is where the source was.", x.label(), self.ant.wires.len())
                    };
                    if self.ant.engine == Engine::Mininec {
                        self.ant.engine = Engine::Galerkin;
                        msg += " Engine set to Galerkin (MININEC has no transformers).";
                    }
                    self.status = msg;
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("Moves the source onto a small feed wire beside the antenna (wire numbers shown on the View tab), which feeds the transformer's primary; the secondary goes where the source was. A source at an open wire end (an end-fed wire) gets a short junction wire there for the secondary, where a counterpoise or the coax's shield joins");
    }

    /// Transformers (baluns and ununs): lines with a transformer in place of the line.
    fn transformers(&mut self, ui: &mut egui::Ui, nw: usize) {
        ui.label(RichText::new(format!("baluns and ununs: the feed goes into the primary, the antenna is on the secondary{}", if self.advanced { " — Galerkin and NEC-2 engines" } else { "" })).weak());
        if !self.ant.lines.iter().any(|t| t.transformer.is_some()) {
            return;
        }
        let mut del = None;
        let phone = narrow(ui.ctx());
        let f_hz = self.ant.freq_mhz * 1e6;
        egui::Grid::new("transformers").striped(!phone).show(ui, |ui| {
            let mut c = Cols::new(ui, &["Primary wire", "Position", "Secondary wire", "Position", "Ratio N:1", "Primary L (µH)", "Coupling k", "Core Q", "C across primary (pF)", "Reversed", ""]);
            for (i, t) in self.ant.lines.iter_mut().enumerate().filter(|(_, t)| t.transformer.is_some()) {
                let Some(x) = t.transformer.as_mut() else { continue };
                c.next(ui);
                wire_pick(ui, ("xaw", i), &mut t.a_wire, nw);
                c.next(ui);
                pos_pick(ui, ("xap", i), &mut t.a_pos);
                c.next(ui);
                wire_pick(ui, ("xbw", i), &mut t.b_wire, nw);
                c.next(ui);
                pos_pick(ui, ("xbp", i), &mut t.b_pos);
                c.next(ui);
                ui.add(crate::num::Num::new(&mut x.ratio).speed(0.1).range(0.01..=1000.0).max_decimals(3))
                    .on_hover_text("Impedance ratio: the secondary's impedance is N times the primary's (turns ratio √N). 49 for an end-fed half wave, 9 or 4 for random wires, 4 for an off-centre-fed dipole or loop");
                c.next(ui);
                if let Some(mut core) = x.core {
                    // a real core: turns on a mix and size, with the inductance and Q it gives here
                    ui.vertical(|ui| {
                        let mut fixed = false;
                        hrow(ui, phone, |ui| {
                            ui.add(crate::num::Num::new(&mut x.turns).speed(0.1).range(1.0..=100.0).max_decimals(1)).on_hover_text("Primary turns");
                            ui.label("t on");
                            core_picker(ui, ("xc", i), &mut core);
                            fixed = ui.small_button("✕").on_hover_text("Back to a fixed inductance and Q (the values the core gives at this frequency)").clicked();
                        });
                        x.core = Some(core);
                        if fixed {
                            if let Some(z) = x.primary_z(f_hz) {
                                x.l_uh = z.im / (2.0 * std::f64::consts::PI * f_hz) * 1e6;
                                x.q = if z.re > 0.0 { (z.im / z.re).max(0.0) } else { 0.0 };
                            }
                            x.core = None;
                        }
                        if let Some(z) = x.primary_z(f_hz) {
                            let l = z.im / (2.0 * std::f64::consts::PI * f_hz) * 1e6;
                            ui.label(RichText::new(format!("= {} µH, Q {} at {} MHz", short(l), short(z.im / z.re.max(1e-9)), short(f_hz * 1e-6))).weak())
                                .on_hover_text("The primary's inductance and Q from the mix's measured permeability: both change with frequency. The primary's reactance should be several times the feed impedance (50 Ω) across the band; a low Q means core loss, which heats the core");
                        }
                    });
                } else {
                ui.horizontal(|ui| {
                    ui.add(crate::num::Num::new(&mut x.l_uh).speed(0.1).range(0.0..=1e6).max_decimals(2))
                        .on_hover_text("Inductance of the primary winding on its core (AL × turns²); 0 = an ideal transformer. Too little lets current bypass the load at the low end of the band");
                    let id = ui.scope_id().with(("xturns", i));
                    let mut turns: f64 = ui.data_mut(|d| *d.get_temp_mut_or(id, 3.0));
                    ui.menu_button("⭕", |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Primary turns");
                            ui.add(crate::num::Num::new(&mut turns).speed(0.1).range(1.0..=100.0));
                        });
                        for (name, al) in CORES {
                            if ui.button(format!("{name}  (AL {al} nH/t²): {} µH", crate::matching::sig(core_l_uh(al, turns)))).clicked() {
                                x.l_uh = core_l_uh(al, turns);
                                ui.close();
                            }
                        }
                        ui.label(RichText::new("Nominal AL at low frequency; the permeability falls and the loss rises through HF.").weak());
                        ui.separator();
                        if ui
                            .button(format!("Real core: {turns} turns on an FT240-43, its permeability at each frequency"))
                            .on_hover_text("Model the core with its mix's measured complex permeability, so the primary's inductance and loss follow the frequency. Change the mix and size afterwards")
                            .clicked()
                        {
                            x.core = Some(crate::ferrite::Core { mix: crate::ferrite::Mix::M43, ..crate::ferrite::Core::default() });
                            x.turns = turns;
                            ui.close();
                        }
                    })
                    .response
                    .on_hover_text("Primary inductance from a ferrite core and the primary turns");
                    ui.data_mut(|d| d.insert_temp(id, turns));
                });
                }
                c.next(ui);
                ui.add_enabled(x.real(), crate::num::Num::new(&mut x.k).speed(0.001).range(0.5..=1.0).max_decimals(4))
                    .on_hover_text("How tightly the windings are coupled: 1 = no leakage inductance; about 0.98–0.995 for twisted or interleaved windings on a toroid. Leakage limits the high end of the band");
                c.next(ui);
                ui.add_enabled(x.l_uh > 0.0 && x.core.is_none(), crate::num::Num::new(&mut x.q).speed(0.1).range(0.0..=1000.0).max_decimals(1))
                    .on_hover_text("Core loss as the windings' Q (0 = no loss). #43 and #31 mix are lossy at HF (Q around 1–3), #52 and #61 less so");
                // a compensating capacitor across the primary (the from-end shunt part)
                let pure_c = match &t.shunt_a {
                    None => Some(0.0),
                    Some(LoadKind::Lc { l_uh, c_pf, .. }) if *l_uh == 0.0 => Some(*c_pf),
                    _ => None,
                };
                c.next(ui);
                match pure_c {
                    Some(mut cap) => {
                        if ui
                            .add(crate::num::Num::new(&mut cap).speed(1.0).range(0.0..=100000.0).max_decimals(1))
                            .on_hover_text("A compensating capacitor across the primary (often about 100 pF on a 49:1); 0 = none")
                            .changed()
                        {
                            t.shunt_a = (cap > 0.0).then_some(LoadKind::Lc { l_uh: 0.0, c_pf: cap, q: 0.0 });
                        }
                    }
                    None => {
                        ui.label(parts_text(t));
                    }
                }
                c.next(ui);
                ui.checkbox(&mut t.reversed, "").on_hover_text("The secondary's ends swapped (winding polarity)");
                c.next(ui);
                if ui.small_button("🗑").on_hover_text("Delete the transformer, with the wires that Feed through… added for it, and put the source back where it was").clicked() {
                    del = Some(i);
                }
                c.end(ui);
            }
        });
        if let Some(i) = del {
            let (wires, sources) = (self.ant.wires.len(), self.ant.sources.clone());
            crate::matching::remove_transformer(&mut self.ant, i);
            let gone = wires - self.ant.wires.len();
            self.status = "Transformer deleted".into();
            if gone > 0 {
                self.status += &format!(", with the {gone} {} it added", if gone == 1 { "wire" } else { "wires" });
                // the wire numbers have changed
                self.selected_wire = None;
                self.wire_edit = None;
            }
            if let Some(s) = self.ant.sources.iter().zip(&sources).find(|(new, old)| new != old).map(|(new, _)| new) {
                self.status += &format!("; the source is back at {}", pos_label(s.wire, s.pos));
            }
        }
    }

    // ------------------------------------------------------------------ calculate

    fn calc_controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Calculate");
        self.calc_settings(ui);
        ui.add_space(6.0);
        self.calc_button(ui);
        if self.calc.is_some() {
            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new("Last result").strong());
            self.last_result(ui);
        }
    }

    fn calc_settings(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("calcctl").spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Frequency (MHz)");
            ui.add(crate::num::Num::new(&mut self.ant.freq_mhz).speed(0.01).range(0.01..=30000.0).max_decimals(4));
            ui.end_row();
            if self.advanced {
                ui.label("Engine");
                engine_pick(ui, "eng_calc", &mut self.ant.engine);
                ui.end_row();
            }
        });
        if let Some(n) = ground_controls(ui, &mut self.ant) {
            self.status = n;
        }
        if self.advanced {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Threads");
                ui.add(egui::Slider::new(&mut self.threads, 1..=self.max_threads));
            });
        }
    }

    fn calc_button(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        let b = egui::Button::new(RichText::new(if busy { "Working…" } else { "▶  Calculate" }).size(17.0)).min_size(Vec2::new(200.0, 34.0));
        if ui.add_enabled(!busy, b).clicked() {
            self.start_calc(ui.ctx());
        }
        self.calc_progress(ui);
    }

    fn last_result(&mut self, ui: &mut egui::Ui) {
        if let Some(c) = &self.calc {
            let r = &c.result;
            // a grid on a desktop; on a phone rows with a fixed label column, so the values
            // wrap at word breaks rather than run off the screen (a grid can't wrap a column)
            let phone = narrow(ui.ctx());
            let lw = 118.0;
            let body = |ui: &mut egui::Ui| {
                // returns the name's label, for a hover note
                let row = |ui: &mut egui::Ui, a: &str, b: String| -> egui::Response {
                    if phone {
                        ui.horizontal_top(|ui| {
                            let r = ui.allocate_ui_with_layout(egui::vec2(lw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_width(lw);
                                ui.label(a)
                            });
                            ui.add(egui::Label::new(RichText::new(b).monospace()).wrap());
                            r.inner
                        })
                        .inner
                    } else {
                        let r = ui.label(a);
                        ui.label(RichText::new(b).monospace());
                        ui.end_row();
                        r
                    }
                };
                row(ui, "Impedance", format!("{:.2} {} j{:.2} Ω", r.z.re, if r.z.im < 0.0 { "−" } else { "+" }, r.z.im.abs()));
                row(ui, &format!("SWR ({:.0} Ω)", self.ant.z0), format!("{:.2}", r.swr));
                row(ui, "Gain", format!("{:.2} dBi  ({:.2} dBd)", r.ga_dbi, r.ga_dbi - 2.15));
                row(ui, "F/B", format!("{:.2} dB", r.fb_db));
                row(ui, "Beamwidth", format!("az {}  el {}  (−3 dB)", crate::mom::bw_text(c.patterns.az_beamwidth()), crate::mom::bw_text(c.patterns.el_beamwidth())));
                row(ui, "Efficiency", crate::mom::pct(r.eff));
                row(ui, "NEC efficiency", format!("{}  (ground loss not counted)", crate::mom::pct(c.power.nec_efficiency())))
                    .on_hover_text(crate::mom::NEC_EFFICIENCY_NOTE);
                row(ui, "Max at", format!("az {:.1}°  el {:.1}°", r.az_max, r.el_max));
                row(ui, "Polarization", (if r.horizontal_pol { "Horizontal" } else { "Vertical" }).to_string());
                row(ui, "Segments", format!("{} ({} unknowns)", r.n_segs, r.n_unknowns));
                row(ui, "Time", format!("{:.1} ms on {} threads", r.t_total_ms, r.threads));
                row(ui, "  matrix fill", format!("{:.1} ms", r.t_fill_ms));
                row(ui, "  solve", format!("{:.1} ms", r.t_solve_ms));
                row(ui, "  patterns", format!("{:.1} ms", r.t_far_ms));
            };
            if phone {
                body(ui);
            } else {
                egui::Grid::new("lastres").min_row_height(ui.text_style_height(&egui::TextStyle::Body)).show(ui, body);
            }
        }
    }

    fn results_table(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Results");
            if ui.button("Clear").clicked() {
                self.history.clear();
            }
        });
        if narrow(ui.ctx()) {
            self.results_list(ui);
        } else {
            egui::ScrollArea::both().id_salt("hist").max_height(170.0).auto_shrink([false, true]).stick_to_bottom(true).show(ui, |ui| {
                egui::Grid::new("history").striped(true).spacing([14.0, 3.0]).show(ui, |ui| {
                    // column order and names as in the original's results grid (english.mmn Grid1)
                    for h in ["No.", "F (MHz)", "R (Ohm)", "jX (Ohm)", "SWR", "Gh dBd", "Ga dBi", "F/B dB", "Elev.", "Eff. %", "Ground", "Add H.", "Polar.", "ms", "Threads"] {
                        ui.label(RichText::new(h).strong());
                    }
                    ui.end_row();
                    for (i, r) in self.history.iter().enumerate() {
                        ui.label(format!("{}", i + 1));
                        ui.label(format!("{:.3}", r.freq_mhz));
                        ui.label(format!("{:.2}", r.z.re));
                        ui.label(format!("{:.2}", r.z.im));
                        let swr_col = if r.swr < 1.5 { Color32::from_rgb(0, 130, 40) } else if r.swr < 3.0 { Color32::from_rgb(170, 110, 0) } else { Color32::from_rgb(190, 30, 30) };
                        ui.label(RichText::new(format!("{:.2}", r.swr)).color(swr_col));
                        ui.label(format!("{:.2}", r.ga_dbi - 2.15));
                        ui.label(format!("{:.2}", r.ga_dbi));
                        ui.label(format!("{:.2}", r.fb_db));
                        ui.label(format!("{:.1}", r.el_max));
                        ui.label(if r.eff.is_finite() { format!("{:.1}", r.eff * 100.0) } else { "—".into() });
                        ui.label(match r.ground {
                            GroundKind::Free => "Free",
                            GroundKind::Perfect => "Perfect",
                            GroundKind::Real => "Real",
                        });
                        ui.label(if r.ground == GroundKind::Free { "—".into() } else { format!("{:.2}", r.add_height) });
                        ui.label(if r.horizontal_pol { "hori." } else { "vert." });
                        ui.label(format!("{:.0}", r.t_total_ms));
                        ui.label(format!("{}", r.threads));
                        ui.end_row();
                    }
                });
                if self.history.is_empty() {
                    ui.label(RichText::new("Press Calculate to analyse the antenna.").italics().color(Color32::GRAY));
                }
            });
        }
        if let Some(c) = &self.calc {
            let p = &c.power;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Power:").strong());
                let mut hover = format!("Where the input power goes. {} The losses are the engine's own.", crate::mom::RADIATED_NOTE);
                if p.ground.is_some() {
                    hover += " Ground: what the radiated power and the losses leave, including the ground wave.";
                }
                if p.reflection_only {
                    hover += &format!("\n\n{}", crate::mom::REFLECTION_ONLY_NOTE);
                }
                hover += &format!("\n\n{}", crate::mom::NEC_EFFICIENCY_NOTE);
                ui.label(p.line()).on_hover_text(hover);
            });
        }
    }

    /// The results table on a phone: a line per run that wraps, not 15 columns to scroll.
    fn results_list(&mut self, ui: &mut egui::Ui) {
        if self.history.is_empty() {
            ui.label(RichText::new("Press Calculate to analyse the antenna.").italics().color(Color32::GRAY));
            return;
        }
        // in the page itself (a scroll area inside the page's own scrolls badly by touch):
        // the latest few runs, newest first
        const SHOWN: usize = 8;
        let n = self.history.len();
        if n > SHOWN {
            ui.label(RichText::new(format!("The last {SHOWN} of {n} runs:")).small().color(Color32::GRAY));
        }
        ui.scope(|ui| {
            // rows of text, not finger-sized ones (set before horizontal_wrapped, which takes
            // its row height when it starts)
            ui.spacing_mut().item_spacing = egui::vec2(12.0, 2.0);
            ui.spacing_mut().interact_size.y = 0.0;
            for (k, (i, r)) in self.history.iter().enumerate().rev().take(SHOWN).enumerate() {
                if k > 0 {
                    ui.separator();
                }
                ui.horizontal_wrapped(|ui| {
                    // each name and value stays together; the line breaks between them
                    // (one label each: horizontal_wrapped can only wrap widgets it can measure)
                    let pair = |ui: &mut egui::Ui, k: &str, v: RichText| {
                        let mut job = egui::text::LayoutJob::default();
                        let (st, font, al) = (ui.style().clone(), egui::FontSelection::Default, egui::Align::Center);
                        RichText::new(format!("{k} ")).color(Color32::GRAY).small().append_to(&mut job, &st, font.clone(), al);
                        v.monospace().append_to(&mut job, &st, font, al);
                        ui.add(egui::Label::new(job).extend());
                    };
                    ui.label(RichText::new(format!("{}", i + 1)).strong());
                    pair(ui, "F", format!("{:.3} MHz", r.freq_mhz).into());
                    pair(ui, "Z", format!("{:.2} {} j{:.2}", r.z.re, if r.z.im < 0.0 { "−" } else { "+" }, r.z.im.abs()).into());
                    let swr_col = if r.swr < 1.5 { Color32::from_rgb(0, 130, 40) } else if r.swr < 3.0 { Color32::from_rgb(170, 110, 0) } else { Color32::from_rgb(190, 30, 30) };
                    pair(ui, "SWR", RichText::new(format!("{:.2}", r.swr)).color(swr_col));
                    pair(ui, "Ga", format!("{:.2} dBi", r.ga_dbi).into());
                    pair(ui, "Gh", format!("{:.2} dBd", r.ga_dbi - 2.15).into());
                    pair(ui, "F/B", format!("{:.2} dB", r.fb_db).into());
                    pair(ui, "Elev.", format!("{:.1}°", r.el_max).into());
                    if r.eff.is_finite() {
                        pair(ui, "Eff.", format!("{:.1} %", r.eff * 100.0).into());
                    }
                    let ground = match r.ground {
                        GroundKind::Free => "free space".to_string(),
                        GroundKind::Perfect => format!("perfect ground +{:.2} m", r.add_height),
                        GroundKind::Real => format!("real ground +{:.2} m", r.add_height),
                    };
                    ui.add(egui::Label::new(RichText::new(ground).small()).extend());
                    ui.label(RichText::new(if r.horizontal_pol { "hori." } else { "vert." }).small());
                    ui.add(egui::Label::new(RichText::new(format!("{:.0} ms, {} threads", r.t_total_ms, r.threads)).small().color(Color32::GRAY)).extend());
                });
            }
        });
    }

    fn patterns(&mut self, ui: &mut egui::Ui, size: f32) {
        let Some(c) = &self.calc else {
            ui.label(RichText::new("No patterns yet — press Calculate.").italics().color(Color32::GRAY));
            return;
        };
        let r = &c.result;
        let p = &c.patterns;
        let ground = !p.free_space;
        let info_h = vec![
            format!("Elevation {:.1}°   Ga {:.2} dBi   F/B {:.2} dB   −3 dB width {}", p.el_cut_deg, r.ga_dbi, r.fb_db, crate::mom::bw_text(p.az_beamwidth())),
            format!("{:.3} MHz   Z = {:.1} {} j{:.1} Ω   SWR {:.2}", r.freq_mhz, r.z.re, if r.z.im < 0.0 { "−" } else { "+" }, r.z.im.abs(), r.swr),
        ];
        let info_v = vec![
            format!("Azimuth {:.1}°   max at {:.1}° elevation   −3 dB width {}", p.az_cut_deg, r.el_max, crate::mom::bw_text(p.el_beamwidth())),
            format!("{}   {}", r.ground.label(), if r.horizontal_pol { "horizontal pol." } else { "vertical pol." }),
        ];
        let az = p.az_cut.clone();
        let el: Vec<_> = if ground { p.el_cut_above_ground() } else { p.el_cut.clone() };
        let both = |ui: &mut egui::Ui| {
            plots::polar(ui, size, "Horizontal pattern (top view)", &az, PolarKind::Azimuth, &self.show, &info_h, &mut self.az_cursor);
            plots::polar(ui, size, "Vertical pattern (side view)", &el, PolarKind::Elevation { ground, tilt: p.cut_tilt as f32 }, &self.show, &info_v, &mut self.el_cursor);
        };
        if narrow(ui.ctx()) {
            ui.vertical(both);
        } else {
            ui.horizontal(both);
        }
    }

    fn calculate_tab(&mut self, ui: &mut egui::Ui) {
        if narrow(ui.ctx()) {
            // one scrolling column: controls, results, then the two patterns
            // a phone: the button and the answer first, the settings folded away below
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.add_space(4.0);
                self.calc_button(ui);
                ui.add_space(8.0);
                if self.calc.is_some() {
                    card!(ui, "card_last", "Last result", |_ui| {}, |ui| {
                        self.last_result(ui);
                    });
                }
                card!(ui, "card_calcset", "Settings", closed, |_ui| {}, |ui| {
                    self.calc_settings(ui);
                });
                self.results_table(ui);
                ui.add_space(8.0);
                // the visible width: available_width() here can be wider than the screen
                let size = (ui.clip_rect().width() - 12.0).clamp(200.0, 520.0);
                self.patterns(ui, size);
            });
            return;
        }
        egui::Panel::left("calcleft").resizable(false).default_size(300.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.calc_controls(ui));
        });
        egui::CentralPanel::default().show(ui, |ui| {
            self.results_table(ui);
            ui.separator();
            let avail = ui.available_size();
            let size = ((avail.x - 20.0) / 2.0).min(avail.y - 50.0).clamp(200.0, 520.0);
            self.patterns(ui, size);
        });
    }

    fn farfield_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Show:");
            ui.checkbox(&mut self.show.total, RichText::new("Total").color(plots::TOTAL));
            ui.checkbox(&mut self.show.hor, RichText::new("Horizontal").color(plots::HORC));
            ui.checkbox(&mut self.show.ver, RichText::new("Vertical").color(plots::VERC));
            ui.separator();
            if ui.add_enabled(!self.busy(), egui::Button::new("▶ Calculate")).clicked() {
                self.start_calc(ui.ctx());
            }
            ui.label("Rings: 0, −3, −6, −10, −20, −30 dB below the maximum (logarithmic scale).");
        });
        self.calc_progress(ui);
        ui.separator();
        let avail = ui.available_size();
        if narrow(ui.ctx()) {
            let size = (avail.x - 10.0).clamp(200.0, 900.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.patterns(ui, size));
            return;
        }
        let size = ((avail.x - 20.0) / 2.0).min(avail.y - 50.0).clamp(220.0, 900.0);
        self.patterns(ui, size);
    }

    fn pattern3d_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!self.busy(), egui::Button::new("▶ Calculate")).clicked() {
                self.start_calc(ui.ctx());
            }
            ui.checkbox(&mut self.pat_mesh, "Grid lines");
            ui.label("Scale");
            for sc in [plots::Scale3D::Arrl, plots::Scale3D::Db, plots::Scale3D::Linear] {
                ui.selectable_value(&mut self.pat_scale, sc, sc.label());
            }
            if self.pat_scale == plots::Scale3D::Db {
                ui.label("Min of dB scale");
                if ui.small_button("−").clicked() {
                    self.pat_min_db = plots::step_min_db(self.pat_min_db, false);
                }
                ui.label(format!("{:.0} dB", self.pat_min_db));
                if ui.small_button("+").clicked() {
                    self.pat_min_db = plots::step_min_db(self.pat_min_db, true);
                }
            }
            if ui.button("Top").clicked() {
                self.view3d_pat.yaw = 0.0;
                self.view3d_pat.pitch = 1.5;
            }
            if ui.button("Front").clicked() {
                self.view3d_pat.yaw = 0.0;
                self.view3d_pat.pitch = 0.0;
            }
            if ui.button("Side").clicked() {
                self.view3d_pat.yaw = -std::f32::consts::FRAC_PI_2;
                self.view3d_pat.pitch = 0.0;
            }
            if ui.button("Reset").clicked() {
                self.view3d_pat = ViewState::default();
            }
            if let Some(c) = &self.calc {
                let r = &c.result;
                ui.separator();
                ui.label(format!(
                    "{:.3} MHz   Ga {:.2} dBi   F/B {:.2} dB   max at az {:.1}° el {:.1}°   ({})",
                    r.freq_mhz, r.ga_dbi, r.fb_db, r.az_max, r.el_max, r.ground.label()
                ));
            }
        });
        self.calc_progress(ui);
        let avail = ui.available_size();
        match &self.calc {
            Some(c) => plots::pattern3d(ui, avail, &c.patterns, &mut self.view3d_pat, self.pat_mesh, self.pat_scale, self.pat_min_db),
            None => {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.label(RichText::new("No pattern yet — press Calculate.").italics().color(Color32::GRAY)));
            }
        }
    }

    fn sweep_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("From (MHz)");
            ui.add(crate::num::Num::new(&mut self.sweep_f0).speed(0.01).max_decimals(4));
            ui.label("to");
            ui.add(crate::num::Num::new(&mut self.sweep_f1).speed(0.01).max_decimals(4));
            ui.label("points");
            ui.add(crate::num::Num::new(&mut self.sweep_steps).range(2..=2001));
            ui.checkbox(&mut self.sweep_gain, "Gain and F/B (slower)");
            if self.advanced {
                ui.label("Engine");
                engine_pick(ui, "eng_sweep", &mut self.ant.engine);
                ui.label("Threads");
                ui.add(egui::Slider::new(&mut self.threads, 1..=self.max_threads));
            }
            if ui.add_enabled(!self.busy(), egui::Button::new(RichText::new("▶ Run sweep").strong())).clicked() {
                self.start_sweep(ui.ctx());
            }
        });
        if matches!(self.job, Some(Job::Sweep(..))) {
            progress::show(ui, &self.prog);
        }
        if let Some(s) = &self.sweep {
            ui.label(format!("{} frequencies in {:.0} ms using {} threads.", s.points.len(), s.t_ms, s.threads));
        }
        ui.separator();
        let avail = ui.available_size();
        let n = if self.sweep.as_ref().map(|s| s.points.iter().any(|p| p.ga_dbi.is_finite())).unwrap_or(true) { 3.0 } else { 2.0 };
        let h = ((avail.y - 10.0 * n) / n).max(140.0);
        let sz = Vec2::new(avail.x - 4.0, h);
        let pts = self.sweep.as_ref().map(|s| s.points.clone()).unwrap_or_default();
        let fm = Some(self.ant.freq_mhz);
        let swr: Vec<(f64, f64)> = pts.iter().map(|p| (p.freq_mhz, p.swr.min(10.0))).collect();
        let max_swr = swr.iter().map(|p| p.1).fold(1.0, f64::max).clamp(2.0, 10.0);
        plots::xy(ui, sz, &format!("SWR ({:.0} Ω)", self.ant.z0), "MHz", &[Series { name: "SWR", color: plots::TOTAL, pts: swr, right: false }], Some((1.0, max_swr.ceil())), fm);
        plots::xy(ui, sz, "Impedance", "MHz", &[
            Series { name: "R", color: plots::HORC, pts: pts.iter().map(|p| (p.freq_mhz, p.z.re)).collect(), right: false },
            Series { name: "jX", color: plots::VERC, pts: pts.iter().map(|p| (p.freq_mhz, p.z.im)).collect(), right: false },
        ], None, fm);
        if n > 2.0 {
            plots::xy(ui, sz, "Gain and front/back", "MHz", &[
                Series { name: "Ga dBi", color: plots::TOTAL, pts: pts.iter().map(|p| (p.freq_mhz, p.ga_dbi)).collect(), right: false },
                Series { name: "F/B dB", color: plots::HORC, pts: pts.iter().map(|p| (p.freq_mhz, p.fb_db)).collect(), right: true },
            ], None, fm);
        }
    }

    fn view_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.view.show_current, "Colour by current");
            ui.checkbox(&mut self.view.show_segments, "Segment marks");
            ui.checkbox(&mut self.view.show_labels, "Wire numbers");
            if ui.button("Top").clicked() {
                self.view.yaw = 0.0;
                self.view.pitch = 1.5;
            }
            if ui.button("Front").clicked() {
                self.view.yaw = 0.0;
                self.view.pitch = 0.0;
            }
            if ui.button("Side").clicked() {
                self.view.yaw = -std::f32::consts::FRAC_PI_2;
                self.view.pitch = 0.0;
            }
            if ui.button("Zoom out").clicked() {
                self.view.zoom = (self.view.zoom / 3.0).max(1.0);
                if self.view.zoom <= 1.0 {
                    self.view.focus = None;
                }
                self.view.pan = Vec2::ZERO;
            }
            if ui.button("Whole antenna").clicked() {
                self.view.reset();
            }
            if self.view.focus.is_some() {
                ui.label(RichText::new(format!("zoom ×{:.0}", self.view.zoom)).color(Color32::from_rgb(235, 140, 0)));
            }
            if ui.add_enabled(!self.busy(), egui::Button::new("▶ Calculate")).clicked() {
                self.start_calc(ui.ctx());
            }
            self.radials_button(ui);
            ui.label(RichText::new("● source").color(Color32::from_rgb(220, 30, 30)));
            ui.label(RichText::new("■ load").color(Color32::from_rgb(20, 160, 60)));
        });
        self.calc_progress(ui);
        ui.horizontal_wrapped(|ui| {
            let was = self.view.draw;
            ui.toggle_value(&mut self.view.draw, "✏ Draw wires").on_hover_text(
                "New wire: drag to draw one (start on a wire end to join it). Adjust: drag a wire end to change its length \
                 (Shift: move the end freely), drag a wire to move it. Ctrl+drag rotates the view; the wire editor opens \
                 after each new wire so you can type its length.",
            );
            if was != self.view.draw {
                self.view.focus = None;
                if self.view.draw {
                    self.view.place_source = false;
                }
            }
            let placing = self.view.place_source;
            // a red dot like the sources in the view; the words in the normal colour, so they
            // read on the selected button too
            let mut label = egui::text::LayoutJob::default();
            let font = egui::TextStyle::Button.resolve(ui.style());
            label.append("● ", 0.0, egui::TextFormat::simple(font.clone(), Color32::from_rgb(220, 30, 30)));
            label.append("Add source", 0.0, egui::TextFormat::simple(font, ui.visuals().text_color()));
            ui.toggle_value(&mut self.view.place_source, label)
                .on_hover_text("Click a wire to put a source there: its ends and centre snap. Click a source to remove it. Esc when done.");
            if placing != self.view.place_source {
                if self.view.place_source {
                    self.view.draw = false;
                } else {
                    self.radials_after_source = false;
                }
            }
            if self.radials_after_source && self.view.place_source {
                ui.label(RichText::new("The ground plane goes under a source: click a wire to put one where the feed goes.").color(Color32::from_rgb(235, 140, 0)));
            }
            if self.view.draw {
                ui.radio_value(&mut self.view.adding, true, "New wire");
                ui.radio_value(&mut self.view.adding, false, "Adjust");
                ui.separator();
                ui.label("in plane");
                egui::ComboBox::from_id_salt("draw_plane").selected_text(self.view.plane.label()).show_ui(ui, |ui| {
                    for p in [plots::DrawPlane::Auto, plots::DrawPlane::XY, plots::DrawPlane::XZ, plots::DrawPlane::YZ] {
                        ui.selectable_value(&mut self.view.plane, p, p.label());
                    }
                });
                ui.label("grid");
                egui::ComboBox::from_id_salt("draw_snap")
                    .selected_text(if self.view.snap > 0.0 { format!("{} m", self.view.snap) } else { "off".into() })
                    .show_ui(ui, |ui| {
                        for v in [0.0, 0.001, 0.01, 0.05, 0.1, 0.25, 0.5, 1.0] {
                            ui.selectable_value(&mut self.view.snap, v, if v > 0.0 { format!("{v} m") } else { "off".into() });
                        }
                    });
                ui.label(RichText::new("ends snap to other wire ends").small().color(Color32::GRAY));
            }
            let undo = ui.add_enabled(!self.undo.is_empty(), egui::Button::new("↶ Undo")).on_hover_text("Undo the last drawing change (Ctrl+Z)");
            if undo.clicked() || (!self.undo.is_empty() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))) {
                if let Some(a) = self.undo.pop() {
                    self.ant = a;
                    self.wire_edit = None;
                    self.status = "Undone".into();
                }
            }
        });
        // a result calculated before the geometry was changed would show the old wires
        let view_calc = self.calc.as_ref().filter(|_| self.calc_ant.as_ref().is_some_and(|a| same_geometry(a, &self.ant)));
        if self.calc.is_some() && view_calc.is_none() && (self.view.show_current || self.view.show_segments) {
            ui.label(RichText::new("The antenna has changed since the last calculation: press Calculate to see its currents and segments.").small().color(Color32::GRAY));
        }
        // the view with scroll bars to move it left/right and up/down
        let avail = ui.available_size();
        let bar = 16.0;
        let view_size = Vec2::new((avail.x - bar - 6.0).max(100.0), (avail.y - bar - 6.0).max(100.0));
        let mut edits = Vec::new();
        ui.horizontal(|ui| {
            edits = plots::view3d(ui, view_size, &self.ant, view_calc, &mut self.view);
            let r = scroll_range(view_size.y, self.view.zoom, self.view.pan.y);
            ui.spacing_mut().slider_width = view_size.y;
            ui.add(
                egui::Slider::new(&mut self.view.pan.y, -r..=r)
                    .vertical()
                    .show_value(false)
                    .clamping(egui::SliderClamping::Never)
                    .handle_shape(egui::style::HandleShape::Rect { aspect_ratio: 2.5 }),
            )
            .on_hover_text("Move the view up or down");
        });
        let r = scroll_range(view_size.x, self.view.zoom, self.view.pan.x);
        // scrolling right shows what is to the right: the scene moves left
        let mut x = -self.view.pan.x;
        ui.spacing_mut().slider_width = view_size.x;
        if ui
            .add(
                egui::Slider::new(&mut x, -r..=r)
                    .show_value(false)
                    .clamping(egui::SliderClamping::Never)
                    .handle_shape(egui::style::HandleShape::Rect { aspect_ratio: 2.5 }),
            )
            .on_hover_text("Move the view left or right")
            .changed()
        {
            self.view.pan.x = -x;
        }
        self.apply_view_edits(edits);
        self.wire_editor(ui.ctx());
    }

    fn apply_view_edits(&mut self, edits: Vec<plots::ViewEdit>) {
        use plots::ViewEdit;
        for e in edits {
            match e {
                ViewEdit::Edit(w) => self.wire_edit = Some(w),
                ViewEdit::Begin => self.push_undo(),
                ViewEdit::SetEnds(ends, p) => {
                    for (w, second) in ends {
                        if let Some(w) = self.ant.wires.get_mut(w) {
                            if second {
                                w.p2 = p;
                            } else {
                                w.p1 = p;
                            }
                        }
                    }
                }
                ViewEdit::SetWire(i, a, b) => {
                    if let Some(w) = self.ant.wires.get_mut(i) {
                        w.p1 = a;
                        w.p2 = b;
                    }
                }
                ViewEdit::AddWire(a, b) => {
                    // the radius of the wire it starts from, else of the last wire
                    let r = self
                        .ant
                        .wires
                        .iter()
                        .find(|w| w.p1 == a || w.p2 == a)
                        .or(self.ant.wires.last())
                        .map(|w| w.r.abs())
                        .unwrap_or(0.001);
                    self.ant.wires.push(Wire::new(a, b, r));
                    // open it so its length can be typed in
                    self.wire_edit = Some(self.ant.wires.len() - 1);
                    self.status = format!("Added wire {} ({:.3} m)", self.ant.wires.len(), self.ant.wires.last().unwrap().length());
                }
                ViewEdit::AddSource(wire, pos) => {
                    self.push_undo();
                    self.ant.sources.push(Source { wire, pos, phase_deg: 0.0, volts: 1.0, current: false });
                    self.status = format!("Added source {} at {}", self.ant.sources.len(), pos_label(wire, pos));
                    if self.radials_after_source {
                        // placed for the ground plane: on to its dialog
                        self.radials_after_source = false;
                        self.view.place_source = false;
                        self.open_radials();
                        if let Some(d) = self.radials.as_mut() {
                            d.spec.source = self.ant.sources.len() - 1;
                        }
                    }
                }
                ViewEdit::MoveSource(k, pos) => {
                    if let Some(s) = self.ant.sources.get_mut(k) {
                        s.pos = pos;
                        self.status = format!("Source {} at {}", k + 1, pos_label(s.wire, pos));
                    }
                }
                ViewEdit::RemoveSource(k) => {
                    if k < self.ant.sources.len() {
                        self.push_undo();
                        let s = self.ant.sources.remove(k);
                        self.status = format!("Removed the source at {}", pos_label(s.wire, s.pos));
                    }
                }
            }
        }
    }

    /// Keep the antenna as it is for Undo (Ctrl+Z in the View).
    fn push_undo(&mut self) {
        self.undo.push(self.ant.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }

    /// The ground-plane builder's button (View and Geometry tabs).
    fn radials_button(&mut self, ui: &mut egui::Ui) {
        if ui.button("⊕ Ground plane").on_hover_text("Add radials under a source").clicked() {
            if self.ant.sources.is_empty() && self.tab == Tab::View && !self.ant.wires.is_empty() {
                // the View: place the source by clicking a wire, then the dialog opens
                self.view.draw = false;
                self.view.place_source = true;
                self.radials_after_source = true;
                self.status = "Add a source first: click a wire where the feed goes.".into();
            } else {
                self.open_radials();
            }
        }
    }

    fn open_radials(&mut self) {
        if self.ant.sources.is_empty() {
            self.show_problem("Add a source to the antenna first: the ground plane's radials go under a source.".into());
            return;
        }
        let mut spec = self.radials_last.clone().unwrap_or_else(|| crate::radials::RadialSpec { length: self.ant.lambda() / 4.0, ..Default::default() });
        if spec.source >= self.ant.sources.len() {
            spec.source = 0;
        }
        let text = |v: Option<f64>| v.map(short).unwrap_or_default();
        self.radials = Some(RadialsDialog { height: text(spec.height), slope_to: text(spec.slope_to), spec, problem: None });
    }

    /// The ground-plane builder dialog: radials under a source.
    fn radials_window(&mut self, ctx: &egui::Context) {
        let Some(d) = self.radials.as_mut() else { return };
        let mut open = true;
        let mut add = false;
        let mut cancel = false;
        let dz = crate::radials::height_offset(&self.ant);
        let mut win = egui::Window::new("Ground plane").id(egui::Id::new("radials_dialog")).open(&mut open).resizable(false).collapsible(false);
        win = if narrow(ctx) { win.max_width(ctx.content_rect().width() - 24.0).anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 8.0)) } else { win.anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO) };
        win.show(ctx, |ui| {
            egui::Grid::new("radials_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Source");
                let label = |i: usize, s: &Source| format!("{}: {}", i + 1, pos_label(s.wire, s.pos));
                let sources = &self.ant.sources;
                egui::ComboBox::from_id_salt("radials_source").selected_text(sources.get(d.spec.source).map(|s| label(d.spec.source, s)).unwrap_or_default()).show_ui(ui, |ui| {
                    for (i, s) in sources.iter().enumerate() {
                        ui.selectable_value(&mut d.spec.source, i, label(i, s));
                    }
                });
                ui.end_row();
                ui.label("Number");
                ui.add(crate::num::Num::new(&mut d.spec.count).range(1..=360));
                ui.end_row();
                ui.label("Length (m)");
                ui.add(crate::num::Num::new(&mut d.spec.length).speed(0.01).range(0.001..=1e5).max_decimals(4));
                ui.end_row();
                ui.label("Angle (°)");
                ui.add(crate::num::Num::new(&mut d.spec.arc_deg).range(1.0..=360.0).max_decimals(2))
                    .on_hover_text("The radials are spread over this angle: 360 = all the way round; less leaves the rest of the circle empty");
                ui.end_row();
                ui.label("Starting at (°)");
                ui.add(crate::num::Num::new(&mut d.spec.start_deg).range(-360.0..=360.0).max_decimals(2))
                    .on_hover_text("Direction of the first radial: degrees from +X toward +Y");
                ui.end_row();
                ui.label("Height (m)");
                ui.add(egui::TextEdit::singleline(&mut d.height).hint_text("same as source").desired_width(130.0))
                    .on_hover_text("Height above ground where the radials meet: 0 lies on the ground, negative buries them. A wire joins them to the source.");
                ui.end_row();
                ui.label("Sloping to (m)");
                ui.add(egui::TextEdit::singleline(&mut d.slope_to).hint_text("no slope").desired_width(130.0))
                    .on_hover_text("Height above ground of the radials' far ends");
                ui.end_row();
            });
            if let Some((p, at_end)) = crate::radials::source_point(&self.ant, d.spec.source) {
                ui.label(RichText::new(format!("The source is {} m above ground.", short(p[2] + dz))).weak());
                if !at_end {
                    ui.label(RichText::new("It is not at a wire end, so the radials won't be joined to it.").weak().color(Color32::from_rgb(235, 140, 0)));
                }
            }
            if let Some(e) = &d.problem {
                ui.colored_label(Color32::from_rgb(220, 30, 30), e);
            }
            ui.horizontal(|ui| {
                if ui.button("Add radials").clicked() {
                    add = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if add {
            let num = |t: &str, what: &str| -> Result<Option<f64>, String> {
                let t = t.trim();
                if t.is_empty() { Ok(None) } else { t.replace(',', ".").parse::<f64>().map(Some).map_err(|_| format!("{what}: \"{t}\" is not a number.")) }
            };
            let got = num(&d.height, "Height").and_then(|h| Ok((h, num(&d.slope_to, "Sloping to")?)));
            match got {
                Ok((height, slope_to)) => {
                    d.spec.height = height;
                    d.spec.slope_to = slope_to;
                    let before = self.ant.clone();
                    match crate::radials::add_radials(&mut self.ant, &d.spec) {
                        Ok(msg) => {
                            self.radials_last = Some(d.spec.clone());
                            self.radials = None;
                            self.undo.push(before);
                            if self.undo.len() > 100 {
                                self.undo.remove(0);
                            }
                            self.view.place_source = false;
                            self.status = msg;
                        }
                        Err(e) => d.problem = Some(e),
                    }
                }
                Err(e) => d.problem = Some(e),
            }
        } else if cancel || !open {
            self.radials = None;
        }
    }

    /// Remove wire `i` with its sources, loads and transmission lines, renumbering the rest.
    fn delete_wire(&mut self, i: usize) {
        self.ant.delete_wire(i);
        self.selected_wire = None;
    }

    /// The wire editor window (opened by right-clicking a wire in the View).
    fn wire_editor(&mut self, ctx: &egui::Context) {
        let Some(i) = self.wire_edit else { return };
        if i >= self.ant.wires.len() {
            self.wire_edit = None;
            return;
        }
        let mut open = true;
        let mut delete = false;
        let old = (self.ant.wires[i].p1, self.ant.wires[i].p2);
        let mut win = egui::Window::new(format!("Wire {}", i + 1)).id(egui::Id::new("wire_editor")).open(&mut open).resizable(false).collapsible(false);
        if narrow(ctx) {
            // a phone: fit the screen, at the top
            win = win.max_width(ctx.content_rect().width() - 24.0).anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 8.0));
        }
        win.show(ctx, |ui| {
            let w = &mut self.ant.wires[i];
            egui::Grid::new("we_grid").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("");
                for h in ["X (m)", "Y (m)", "Z (m)"] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for (name, p) in [("Start", &mut w.p1), ("End", &mut w.p2)] {
                    ui.label(name);
                    for c in p.iter_mut() {
                        ui.add(crate::num::Num::new(c).speed(0.01).max_decimals(4));
                    }
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
            let changed_len = ui
                .horizontal_wrapped(|ui| {
                    ui.label("Length (m)");
                    let mut len = w.length();
                    let changed = ui.add(crate::num::Num::new(&mut len).speed(0.01).range(1e-4..=1e6).max_decimals(4)).changed();
                    ui.label("  keep");
                    ui.selectable_value(&mut self.edit_anchor, 0, "start");
                    ui.selectable_value(&mut self.edit_anchor, 1, "centre");
                    ui.selectable_value(&mut self.edit_anchor, 2, "end");
                    changed.then_some(len)
                })
                .inner;
            ui.add_space(4.0);
            egui::Grid::new("we_grid2").num_columns(3).spacing([8.0, 6.0]).show(ui, |ui| {
                if let Some(len) = changed_len.filter(|_| w.length() > 0.0) {
                    let d = [0, 1, 2].map(|k| (w.p2[k] - w.p1[k]) / w.length());
                    let (a, b) = match self.edit_anchor {
                        0 => (w.p1, [0, 1, 2].map(|k| w.p1[k] + d[k] * len)),
                        2 => ([0, 1, 2].map(|k| w.p2[k] - d[k] * len), w.p2),
                        _ => {
                            let c = [0, 1, 2].map(|k| (w.p1[k] + w.p2[k]) / 2.0);
                            ([0, 1, 2].map(|k| c[k] - d[k] * len / 2.0), [0, 1, 2].map(|k| c[k] + d[k] * len / 2.0))
                        }
                    };
                    w.p1 = a;
                    w.p2 = b;
                }
                ui.label("Radius (mm)");
                let mut rmm = w.r * 1000.0;
                if ui.add(crate::num::Num::new(&mut rmm).speed(0.01).range(0.001..=1000.0).max_decimals(3)).changed() {
                    w.r = rmm / 1000.0;
                }
                ui.end_row();
                ui.label("Segments");
                ui.horizontal(|ui| {
                    let mut auto = w.seg <= 0;
                    if ui.checkbox(&mut auto, "auto").changed() {
                        w.seg = if auto { -1 } else { 21 };
                    }
                    if !auto {
                        ui.add(crate::num::Num::new(&mut w.seg).speed(0.2).range(1..=2000));
                    }
                });
                ui.end_row();
                ui.label("Insulation (mm)");
                let mut tmm = w.ins_t * 1000.0;
                if ui.add(crate::num::Num::new(&mut tmm).speed(0.01).range(0.0..=100.0).max_decimals(3)).changed() {
                    w.ins_t = tmm / 1000.0;
                }
                ui.horizontal(|ui| {
                    ui.label("εr");
                    ui.add(crate::num::Num::new(&mut w.ins_eps).speed(0.01).range(1.0..=20.0).max_decimals(2));
                });
                ui.end_row();
            });
            ui.checkbox(&mut self.edit_move_joined, "Move the ends of wires joined to this one")
                .on_hover_text("When an end moves, the wires connected there follow it, so junctions stay connected");
            ui.label(RichText::new(format!("{} — changes apply immediately; Calculate again for new results.", pos_label(i, 0.5))).weak());
            ui.horizontal(|ui| {
                if ui.button("🗑 Delete wire").clicked() {
                    delete = true;
                }
                if ui.button("Close").clicked() {
                    self.wire_edit = None;
                }
            });
        });
        let new = (self.ant.wires[i].p1, self.ant.wires[i].p2);
        if self.edit_move_joined && new != old {
            let same = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6);
            for (j, w) in self.ant.wires.iter_mut().enumerate() {
                if j == i {
                    continue;
                }
                for (o, n) in [(old.0, new.0), (old.1, new.1)] {
                    if o != n {
                        if same(w.p1, o) {
                            w.p1 = n;
                        }
                        if same(w.p2, o) {
                            w.p2 = n;
                        }
                    }
                }
            }
        }
        if delete {
            self.delete_wire(i);
            self.wire_edit = None;
        } else if !open {
            self.wire_edit = None;
        }
    }

    fn optimizer_tab(&mut self, ui: &mut egui::Ui) {
        if narrow(ui.ctx()) {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.opt_controls(ui);
                ui.separator();
                self.opt_progress(ui);
            });
            return;
        }
        egui::Panel::left("optleft").resizable(false).default_size(380.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.opt_controls(ui));
        });
        egui::CentralPanel::default().show(ui, |ui| self.opt_progress(ui));
    }

    /// The optimizer's variables, goals and Start button.
    fn opt_controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("What to change");
        let nw = self.ant.wires.len();
        let mut del = None;
        egui::Grid::new("optvars").striped(true).show(ui, |ui| {
            for (i, v) in self.opt_vars.iter().enumerate() {
                ui.label(format!("Wire {}", v.wire + 1));
                ui.label(v.kind.label());
                if ui.small_button("🗑").clicked() {
                    del = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = del {
            self.opt_vars.remove(i);
        }
        ui.horizontal(|ui| {
            wire_pick(ui, "newvarw", &mut self.new_var_wire, nw.max(1));
            egui::ComboBox::from_id_salt("newvark").selected_text(self.new_var_kind.label()).show_ui(ui, |ui| {
                for k in VarKind::ALL {
                    ui.selectable_value(&mut self.new_var_kind, k, k.label());
                }
            });
            if ui.button("➕ Add").clicked() && nw > 0 {
                let v = OptVar { wire: self.new_var_wire.min(nw - 1), kind: self.new_var_kind };
                if !self.opt_vars.contains(&v) {
                    self.opt_vars.push(v);
                }
            }
        });
        ui.add_space(8.0);
        ui.heading("Goals (weight 0 = ignore)");
        egui::Grid::new("goals").show(ui, |ui| {
            ui.label("Low SWR");
            ui.add(egui::Slider::new(&mut self.goals.w_swr, 0.0..=10.0));
            ui.end_row();
            ui.label("jX close to 0");
            ui.add(egui::Slider::new(&mut self.goals.w_jx, 0.0..=10.0));
            ui.end_row();
            ui.label("High gain");
            ui.add(egui::Slider::new(&mut self.goals.w_ga, 0.0..=10.0));
            ui.end_row();
            ui.label("High F/B");
            ui.add(egui::Slider::new(&mut self.goals.w_fb, 0.0..=10.0));
            ui.end_row();
            ui.label("Most steps");
            ui.add(crate::num::Num::new(&mut self.goals.max_iter).range(1..=1000));
            ui.end_row();
            if self.advanced {
                ui.label("Threads");
                ui.add(egui::Slider::new(&mut self.threads, 1..=self.max_threads));
                ui.end_row();
            }
        });
        ui.label(format!("At {:.3} MHz, SWR against {:.0} Ω.", self.ant.freq_mhz, self.ant.z0));
        ui.add_space(6.0);
        let running = matches!(self.job, Some(Job::Opt(..)));
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.busy() && !self.opt_vars.is_empty(), egui::Button::new(RichText::new("▶ Start").size(16.0))).clicked() {
                self.start_opt(ui.ctx());
            }
        });
        if running {
            progress::show(ui, &self.prog);
        }
        if let Some((a, txt)) = self.opt_result.clone() {
            ui.add_space(6.0);
            ui.label(txt);
            ui.horizontal(|ui| {
                if ui.button("✔ Use optimized antenna").clicked() {
                    self.opt_backup = Some(self.ant.clone());
                    self.ant = a;
                    self.calc = None;
                    self.opt_result = None;
                    self.status = "Optimized antenna applied. Press Calculate to see it.".into();
                }
            });
        }
        if let Some(b) = self.opt_backup.clone() {
            if ui.button("↶ Go back to the antenna before optimizing").clicked() {
                self.ant = b;
                self.opt_backup = None;
                self.calc = None;
            }
        }
    }

    /// The optimizer's score plot and step log.
    fn opt_progress(&mut self, ui: &mut egui::Ui) {
        ui.heading("Progress");
        let avail = ui.available_size();
        let cost: Vec<(f64, f64)> = self.opt_log.iter().map(|s| (s.iter as f64, s.cost)).collect();
        plots::xy(ui, Vec2::new(avail.x - 4.0, 200.0), "Score (lower is better)", "step", &[Series { name: "score", color: plots::TOTAL, pts: cost, right: false }], None, None);
        let area = if narrow(ui.ctx()) { egui::ScrollArea::horizontal() } else { egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]) };
        area.show(ui, |ui| {
            egui::Grid::new("optlog").striped(true).spacing([14.0, 2.0]).show(ui, |ui| {
                for h in ["Step", "Score", "R (Ω)", "jX (Ω)", "SWR", "Ga (dBi)", "F/B (dB)", "Calcs"] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for s in &self.opt_log {
                    ui.label(format!("{}", s.iter));
                    ui.label(format!("{:.4}", s.cost));
                    ui.label(format!("{:.2}", s.r));
                    ui.label(format!("{:.2}", s.x));
                    ui.label(format!("{:.2}", s.swr));
                    ui.label(if s.ga.is_finite() { format!("{:.2}", s.ga) } else { "—".into() });
                    ui.label(if s.fb.is_finite() { format!("{:.2}", s.fb) } else { "—".into() });
                    ui.label(format!("{}", s.evals));
                    ui.end_row();
                }
            });
        });
    }
}

fn status_line(r: &CalcResult) -> String {
    format!(
        "{:.3} MHz: Z = {:.2} {} j{:.2} Ω, SWR {:.2}, Ga {:.2} dBi, F/B {:.2} dB — {} segments solved in {:.0} ms on {} threads",
        r.freq_mhz, r.z.re, if r.z.im < 0.0 { "−" } else { "+" }, r.z.im.abs(), r.swr, r.ga_dbi, r.fb_db, r.n_segs, r.t_total_ms, r.threads
    )
}

fn engine_pick(ui: &mut egui::Ui, id: &str, e: &mut Engine) {
    egui::ComboBox::from_id_salt(id).selected_text(e.label()).show_ui(ui, |ui| {
        ui.selectable_value(e, Engine::Galerkin, Engine::Galerkin.label());
        ui.selectable_value(e, Engine::Mininec, Engine::Mininec.label());
        if crate::nec::available() {
            ui.selectable_value(e, Engine::Nec2, Engine::Nec2.label());
        } else {
            ui.label("NEC-2 wasn't built into this copy");
        }
        if crate::nec::engine_available(Engine::External) || *e == Engine::External {
            ui.selectable_value(e, Engine::External, Engine::External.label());
        } else {
            ui.label("External NEC: set its program under File → Preferences");
        }
    })
    .response
    .on_hover_text("Galerkin (default): built-in MPIE solver (triangle currents, Galerkin testing) with Sommerfeld real ground, wires in the ground, transmission lines and plates; multi-threaded in-process.\nMININEC: the original's method, real ground only in the far field.\nNEC-2: public-domain NEC-2 (nec2c) with Sommerfeld-Norton real ground; each calculation runs as its own process, sweeps run many at once.\nExternal NEC: your own copy of NEC-4, NEC-5 or another NEC program (File → Preferences), given the deck EZNEC would write for it.");
}

/// A length held in metres, edited in millimetres.
fn mm_value(ui: &mut egui::Ui, m: &mut f64, range: std::ops::RangeInclusive<f64>) -> egui::Response {
    let mut mm = *m * 1000.0;
    let r = ui.add(crate::num::Num::new(&mut mm).speed(0.5).range(range).max_decimals(2));
    if r.changed() {
        *m = mm / 1000.0;
    }
    r
}

/// A table: a grid of columns on a desktop; on a phone each cell on a line of its own after
/// its column's name, one item after another, so nothing runs off the screen. Call [`Cols::next`]
/// before each cell and [`Cols::end`] instead of `end_row` after each item.
struct Cols {
    narrow: bool,
    heads: &'static [&'static str],
    k: usize,
}

impl Cols {
    fn new(ui: &mut egui::Ui, heads: &'static [&'static str]) -> Self {
        let narrow = narrow(ui.ctx());
        if !narrow {
            for h in heads {
                ui.label(RichText::new(*h).strong());
            }
            ui.end_row();
        }
        Cols { narrow, heads, k: 0 }
    }
    fn next(&mut self, ui: &mut egui::Ui) {
        if self.narrow {
            if self.k > 0 {
                ui.end_row();
            }
            ui.label(RichText::new(self.heads.get(self.k).copied().unwrap_or("")).weak());
        }
        self.k += 1;
    }
    fn end(&mut self, ui: &mut egui::Ui) {
        if self.narrow {
            ui.end_row();
            ui.separator();
            ui.separator();
        }
        ui.end_row();
        self.k = 0;
    }
}

// the coax choke's fields (Geometry ▸ Loads), laid out differently on a desktop and a phone
fn choke_turns(ui: &mut egui::Ui, c: &mut Choke) {
    ui.add(crate::num::Num::new(&mut c.turns).speed(0.1).range(0.5..=200.0).max_decimals(1));
}
fn choke_former(ui: &mut egui::Ui, c: &mut Choke) {
    mm_value(ui, &mut c.form_d, 1.0..=2000.0).on_hover_text("Diameter of the former the coax is wound on (mm)");
}
fn choke_coax(ui: &mut egui::Ui, c: &mut Choke) {
    mm_value(ui, &mut c.coax_d, 0.5..=50.0).on_hover_text("Outer diameter of the coax (mm)");
    ui.menu_button("mm ▾", |ui| {
        for (name, d) in COAX {
            if ui.button(format!("{name}  ({} mm)", d * 1000.0)).clicked() {
                c.coax_d = d;
                ui.close();
            }
        }
    });
}
fn choke_length(ui: &mut egui::Ui, c: &mut Choke) {
    mm_value(ui, &mut c.length, 0.0..=5000.0).on_hover_text("Length of the winding (mm); 0 = turns touching");
}
fn choke_q(ui: &mut egui::Ui, c: &mut Choke) {
    ui.add(crate::num::Num::new(&mut c.q).speed(1.0).range(0.0..=1000.0))
        .on_hover_text("Losses of the coil: 0 = lossless. Measured air-wound coax chokes peak at a few kΩ, about Q 10–30.");
}

/// A ferrite core's mix, size and stack (Geometry ▸ Loads and Transformers).
fn core_picker(ui: &mut egui::Ui, id: (&str, usize), core: &mut crate::ferrite::Core) {
    use crate::ferrite::{Mix, SIZES};
    egui::ComboBox::from_id_salt(("mix", id.0, id.1)).width(52.0).selected_text(format!("#{}", core.mix.number())).show_ui(ui, |ui| {
        for m in Mix::ALL {
            ui.selectable_value(&mut core.mix, m, format!("#{}", m.number())).on_hover_text(m.hint());
        }
    })
    .response
    .on_hover_text(core.mix.hint());
    ui.menu_button(format!("{} ▾", core.size_name()), |ui| {
        for (name, od, id, h) in SIZES {
            if ui.button(format!("{name}  ({} × {} × {} mm)", short(od * 1e3), short(id * 1e3), short(h * 1e3))).clicked() {
                (core.od, core.id, core.h) = (od, id, h);
                ui.close();
            }
        }
        ui.separator();
        ui.label("Custom size (mm)");
        ui.horizontal(|ui| {
            ui.label("OD");
            mm_value(ui, &mut core.od, 1.0..=500.0);
            ui.label("ID");
            mm_value(ui, &mut core.id, 0.5..=499.0);
            ui.label("height");
            mm_value(ui, &mut core.h, 0.5..=500.0);
        });
    })
    .response
    .on_hover_text(format!("Core size: outside and inside diameters and height (a sleeve's length). AL {} nH/turn² at low frequency", short(core.al_nh())));
    ui.label("×");
    ui.add(crate::num::Num::new(&mut core.stack).speed(0.05).range(1.0..=20.0).max_decimals(0))
        .on_hover_text("Cores stacked on the same winding (or sleeves side by side): their impedances add");
}

/// The ferrite choke's fields and its impedance at `f_hz`, with a chart against frequency.
fn ferrite_choke_editor(ui: &mut egui::Ui, id: (&str, usize), c: &mut crate::ferrite::FerriteChoke, f_hz: f64, phone: bool) {
    ui.vertical(|ui| {
        hrow(ui, phone, |ui| {
            ui.add(crate::num::Num::new(&mut c.turns).speed(0.1).range(1.0..=50.0).max_decimals(1))
                .on_hover_text("Turns: times the cable passes through the core's hole (1 for sleeves slipped over the coax)");
            ui.label("turns on");
            core_picker(ui, id, &mut c.core);
        });
        hrow(ui, phone, |ui| {
            ui.label("C");
            ui.add(crate::num::Num::new(&mut c.c_pf).speed(0.1).range(0.0..=100.0).max_decimals(2))
                .on_hover_text("Self-capacitance of the winding, across it (pF): about 2–5 pF for coax on a toroid, a few tenths for sleeves. More turns and the ends close together raise it; it sets where the choke peaks");
            ui.label("pF");
            ui.menu_button("📈", |ui| ferrite_chart(ui, c, f_hz)).response.on_hover_text("Impedance against frequency");
        });
        let z = c.impedance(f_hz);
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "= {:.0} {} j{:.0} Ω at {} MHz\n|Z| {}, peak near {:.1} MHz",
                    z.re,
                    if z.im < 0.0 { "−" } else { "+" },
                    z.im.abs(),
                    short(f_hz * 1e-6),
                    if z.norm() >= 1000.0 { format!("{:.1} kΩ", z.norm() / 1000.0) } else { format!("{:.0} Ω", z.norm()) },
                    c.peak_mhz()
                ))
                .weak(),
            )
            .wrap_mode(if phone { egui::TextWrapMode::Wrap } else { egui::TextWrapMode::Extend }),
        )
        .on_hover_text("The winding's impedance from the mix's measured permeability, with its self-capacitance across it. A good choke has a resistive part of a few kΩ at the operating frequency: resistance absorbs common-mode current, reactance alone can resonate with the feed line");
    });
}

/// |Z|, R and X of a ferrite choke from 1 to 100 MHz, with `f_hz` marked.
fn ferrite_chart(ui: &mut egui::Ui, c: &crate::ferrite::FerriteChoke, f_hz: f64) {
    use egui::{Color32, Pos2, Stroke, Vec2};
    ui.label(RichText::new(c.describe()).strong());
    let (resp, painter) = ui.allocate_painter(Vec2::new(380.0, 200.0), egui::Sense::hover());
    let r = resp.rect.shrink2(Vec2::new(30.0, 14.0));
    let (f0, f1) = (1e6f64, 100e6f64);
    let pts: Vec<(f64, num_complex::Complex64)> = (0..=200).map(|i| f0 * (f1 / f0).powf(i as f64 / 200.0)).map(|f| (f, c.impedance(f))).collect();
    let top = pts.iter().map(|p| p.1.norm()).fold(1.0, f64::max);
    let bottom = pts.iter().map(|p| p.1.im).fold(0.0, f64::min);
    // a round scale: steps of 1, 2 or 5 × 10^n ohms
    let step = {
        let raw = (top - bottom) / 5.0;
        let e = 10f64.powf(raw.log10().floor());
        [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * e).find(|s| *s >= raw).unwrap_or(10.0 * e)
    };
    let (lo, hi) = ((bottom / step).floor() * step, (top / step).ceil() * step);
    let x = |f: f64| r.left() + ((f / f0).ln() / (f1 / f0).ln()) as f32 * r.width();
    let y = |v: f64| r.bottom() - ((v - lo) / (hi - lo)) as f32 * r.height();
    let text = ui.visuals().text_color();
    let grid = ui.visuals().weak_text_color().gamma_multiply(0.4);
    let font = egui::FontId::proportional(10.0);
    for d in [1.0, 2.0, 3.5, 5.0, 7.0, 10.0, 14.0, 21.0, 28.0, 50.0, 100.0] {
        let px = x(d * 1e6);
        painter.line_segment([Pos2::new(px, r.top()), Pos2::new(px, r.bottom())], Stroke::new(0.5, grid));
        painter.text(Pos2::new(px, r.bottom() + 2.0), egui::Align2::CENTER_TOP, short(d), font.clone(), text);
    }
    let mut v = lo;
    while v <= hi + step * 0.01 {
        painter.line_segment([Pos2::new(r.left(), y(v)), Pos2::new(r.right(), y(v))], Stroke::new(if v == 0.0 { 1.0 } else { 0.5 }, grid));
        let label = if v.abs() >= 1000.0 { format!("{}k", short(v / 1000.0)) } else { short(v) };
        painter.text(Pos2::new(r.left() - 3.0, y(v)), egui::Align2::RIGHT_CENTER, label, font.clone(), text);
        v += step;
    }
    let series: [(&str, Color32, fn(num_complex::Complex64) -> f64); 3] =
        [("|Z|", Color32::from_rgb(40, 110, 200), |z| z.norm()), ("R", Color32::from_rgb(200, 90, 30), |z| z.re), ("X", Color32::from_rgb(40, 150, 80), |z| z.im)];
    for (k, (name, col, val)) in series.iter().enumerate() {
        let line: Vec<Pos2> = pts.iter().map(|(f, z)| Pos2::new(x(*f), y(val(*z)))).collect();
        painter.add(egui::Shape::line(line, Stroke::new(1.6, *col)));
        painter.text(Pos2::new(r.right() - 4.0, r.top() + 2.0 + 12.0 * k as f32), egui::Align2::RIGHT_TOP, *name, font.clone(), *col);
    }
    if (f0..=f1).contains(&f_hz) {
        let px = x(f_hz);
        painter.line_segment([Pos2::new(px, r.top()), Pos2::new(px, r.bottom())], Stroke::new(1.0, text));
    }
    painter.text(Pos2::new(r.left(), r.top() - 12.0), egui::Align2::LEFT_TOP, "Ω", font.clone(), text);
    painter.text(Pos2::new(r.right() - 3.0, r.bottom() - 2.0), egui::Align2::RIGHT_BOTTOM, "MHz", font, text);
    ui.label(RichText::new("Small-signal permeability: at high power a hot core's impedance changes.").weak());
}

/// A row of widgets, wrapping onto more lines when `wrap` (a phone).
fn hrow(ui: &mut egui::Ui, wrap: bool, f: impl FnOnce(&mut egui::Ui)) {
    if wrap {
        ui.horizontal_wrapped(f);
    } else {
        ui.horizontal(f);
    }
}

fn wire_pick(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, wire: &mut usize, n: usize) {
    egui::ComboBox::from_id_salt(id).width(60.0).selected_text(format!("{}", *wire + 1)).show_ui(ui, |ui| {
        for i in 0..n {
            ui.selectable_value(wire, i, format!("{}", i + 1));
        }
    });
}

fn pos_pick(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, pos: &mut f64) {
    ui.horizontal(|ui| {
        let label = if *pos <= 1e-9 { "begin" } else if (*pos - 0.5).abs() < 1e-9 { "centre" } else if *pos >= 1.0 - 1e-9 { "end" } else { "custom" };
        egui::ComboBox::from_id_salt(id).width(70.0).selected_text(label).show_ui(ui, |ui| {
            ui.selectable_value(pos, 0.0, "begin");
            ui.selectable_value(pos, 0.5, "centre");
            ui.selectable_value(pos, 1.0, "end");
            if ui.selectable_label(label == "custom", "custom").clicked() && label != "custom" {
                *pos = 0.25;
            }
        });
        // (not when an end was just picked: the box would pull it back to 0.1 % or 99.9 %)
        if label == "custom" && *pos > 1e-9 && *pos < 1.0 - 1e-9 {
            let mut pct = *pos * 100.0;
            if ui.add(crate::num::Num::new(&mut pct).speed(0.5).range(0.1..=99.9).suffix(" %")).changed() {
                *pos = pct / 100.0;
            }
        }
    });
}

/// A menu of typical ground constants.
fn ground_preset(ui: &mut egui::Ui, eps_r: &mut f64, sigma_ms: &mut f64) {
    ui.menu_button("Presets", |ui| {
        for (name, e, sg) in crate::model::GROUND_PRESETS {
            if ui.button(format!("{name}  (εr {e}, σ {sg} mS/m)")).clicked() {
                *eps_r = e;
                *sigma_ms = sg;
                ui.close();
            }
        }
        ui.label(egui::RichText::new("Salt marsh varies widely: roughly between very good ground and sea water.").small());
    });
}

/// The Terrain card's body: one block per bearing with its points.  Returns a
/// message for the status line after an import.
fn terrain_editor(ui: &mut egui::Ui, t: &mut TerrainSpec) -> Option<String> {
    let mut note = None;
    ui.label(
        RichText::new(
            "The ground's height along bearings from the origin, in metres, relative to the ground there; beyond the last point it \
             stays level. Heights are blended between bearings, and one profile applies all round. It shapes the patterns (reflections \
             off each slope, ridges cutting low rays), not the impedance. Galerkin engine only.",
        )
        .weak(),
    );
    let mut del_profile = None;
    for (i, p) in t.profiles.iter_mut().enumerate() {
        ui.add_space(4.0);
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Bearing").strong());
                ui.add(crate::num::Num::new(&mut p.bearing_deg).speed(1.0).range(0.0..=360.0).suffix("°"))
                    .on_hover_text("Azimuth of this profile, as in the patterns: 0° = +X, 90° = +Y");
                // how high the terrain stands above the origin's ground, seen from there
                let horizon = p.points.iter().filter(|q| q[0] > 0.0).map(|q| q[1].atan2(q[0]).to_degrees()).fold(f64::NEG_INFINITY, f64::max);
                if horizon.is_finite() {
                    ui.label(RichText::new(format!("horizon {horizon:+.1}° from the ground at the origin")).weak());
                }
                ui.menu_button("Import…", |ui| {
                    for (label, feet) in [("Distances and heights in metres…", false), ("Distances and heights in feet…", true)] {
                        if ui.button(label).clicked() {
                            ui.close();
                            let pick = rfd::FileDialog::new().set_title("Import terrain profile").add_filter("Text files", &["txt", "csv", "pro", "dat", "TXT", "CSV", "PRO", "DAT"]).pick_file();
                            if let Some(path) = pick {
                                match std::fs::read_to_string(&path) {
                                    Ok(text) => {
                                        let pts = TerrainProfile::parse_points(&text, feet);
                                        note = Some(if pts.len() >= 2 {
                                            let n = pts.len();
                                            p.points = pts;
                                            format!("Imported {n} terrain points for bearing {:.0}°", p.bearing_deg)
                                        } else {
                                            format!("No terrain points found in {}: each line needs a distance and a height", path.display())
                                        });
                                    }
                                    Err(e) => note = Some(format!("Could not read {}: {e}", path.display())),
                                }
                            }
                        }
                    }
                })
                .response
                .on_hover_text("A text file with a distance and a height on each line (as terrain-profile tools export). Heights above sea level are made relative to the first point.");
                if ui.button("🗑").on_hover_text("Remove this profile").clicked() {
                    del_profile = Some(i);
                }
            });
            let (n_pts, far) = (p.points.len(), p.points.last().map_or(0.0, |q| q[0]));
            let mut points = |ui: &mut egui::Ui| {
                let mut del = None;
                egui::Grid::new(("terrain_pts", i)).striped(true).show(ui, |ui| {
                    ui.label(RichText::new("Distance (m)").strong());
                    ui.label(RichText::new("Height (m)").strong());
                    ui.end_row();
                    for (j, q) in p.points.iter_mut().enumerate() {
                        ui.add(crate::num::Num::new(&mut q[0]).speed(10.0).range(0.0..=1.0e6));
                        ui.add(crate::num::Num::new(&mut q[1]).speed(1.0).range(-10000.0..=10000.0));
                        if ui.small_button("🗑").clicked() {
                            del = Some(j);
                        }
                        ui.end_row();
                    }
                });
                if let Some(j) = del {
                    p.points.remove(j);
                }
                if ui.button("➕ Point").clicked() {
                    let last = p.points.iter().copied().fold([0.0, 0.0], |a, q| if q[0] >= a[0] { q } else { a });
                    p.points.push([last[0] + 100.0, last[1]]);
                }
            };
            if n_pts > 12 {
                egui::CollapsingHeader::new(format!("{n_pts} points out to {:.1} km", far / 1000.0)).id_salt(("terrain_pts_fold", i)).show(ui, |ui| points(ui));
            } else {
                points(ui);
            }
        });
    }
    if let Some(i) = del_profile {
        t.profiles.remove(i);
    }
    note
}

/// The ground settings; returns a note for the status line.
fn ground_controls(ui: &mut egui::Ui, ant: &mut Antenna) -> Option<String> {
    let mut note = None;
    egui::Grid::new(ui.next_auto_id()).spacing([8.0, 6.0]).show(ui, |ui| {
        ui.label("Ground");
        egui::ComboBox::from_id_salt(ui.next_auto_id()).selected_text(ant.ground.kind.label()).show_ui(ui, |ui| {
            for k in [GroundKind::Free, GroundKind::Perfect, GroundKind::Real] {
                ui.selectable_value(&mut ant.ground.kind, k, k.label());
            }
        });
        ui.end_row();
        if ant.ground.kind != GroundKind::Free {
            ui.label("Add height (m)");
            ui.add(crate::num::Num::new(&mut ant.ground.add_height).speed(0.1).range(0.0..=10000.0));
            ui.end_row();
        }
        if ant.ground.kind == GroundKind::Real {
            ui.label("Ground εr");
            ui.horizontal(|ui| {
                ui.add(crate::num::Num::new(&mut ant.ground.eps_r).speed(0.1).range(1.0..=100.0));
                ground_preset(ui, &mut ant.ground.eps_r, &mut ant.ground.sigma_ms);
            });
            ui.end_row();
            ui.label("Ground σ (mS/m)");
            ui.add(crate::num::Num::new(&mut ant.ground.sigma_ms).speed(0.1).range(0.0..=10000.0));
            ui.end_row();
            ui.label("Wires at height 0");
            egui::ComboBox::from_id_salt(ui.next_auto_id())
                .selected_text(ant.ground.surface_wires.label())
                .show_ui(ui, |ui| {
                    for s in [SurfaceWires::InSoil, SurfaceWires::OnTop] {
                        ui.selectable_value(&mut ant.ground.surface_wires, s, s.label());
                    }
                })
                .response
                .on_hover_text(
                    "Wires lying on the ground (both ends at height 0), such as radials. In the soil: just under the \
                     surface, for wire that grass, roots or leaves have grown round, or that is pressed into the soil. \
                     On top of the soil: in the air, just touching it, for wire newly laid on the ground (a portable \
                     set-up). A real ground system lies between the two, and the results show both. Galerkin engine only.",
                );
            ui.end_row();
        }
        if ant.ground.kind != GroundKind::Free {
            ui.label("Slope");
            ui.horizontal(|ui| {
                ui.add(crate::num::Num::new(&mut ant.ground.slope_deg).speed(0.5).range(0.0..=45.0).suffix("°")).on_hover_text(
                    "Sloping ground: the surface is tilted this much from level, through the origin. Wires keep their \
                     coordinates (masts stay vertical) and must stay above the sloping surface. Galerkin engine only. \
                     The slope runs on for ever, so low-angle gain toward the valley is optimistic.",
                );
                ui.label("falling toward");
                ui.add(crate::num::Num::new(&mut ant.ground.downhill_deg).speed(1.0).range(0.0..=360.0).suffix("°"))
                    .on_hover_text("Azimuth (as in the patterns: 0° = +X, 90° = +Y) of the downhill direction.");
            });
            ui.end_row();
            ui.label("Terrain");
            ui.horizontal_wrapped(|ui| {
                let t = &mut ant.ground.terrain;
                if ui
                    .checkbox(&mut t.enabled, "hills, ridges and valleys around")
                    .on_hover_text(
                        "The ground's height along bearings from the antenna (as HFTA): it shapes the patterns, especially at low \
                         angles, but not the impedance. Edit it in the Terrain card on the Geometry tab. Galerkin engine only.",
                    )
                    .changed()
                    && t.enabled
                    && t.profiles.is_empty()
                {
                    // the saved site's terrain, if its tiles are cached; else a flat start
                    match crate::dem::from_cache() {
                        Some(Ok((f, req))) => {
                            t.profiles = f.profiles;
                            note = Some(format!(
                                "Terrain from elevation data for your site ({:.5}, {:.5}; +X toward {:.0}°): {} profiles out to {:.1} km. From elevation data… on the Terrain card changes them.",
                                req.site.0, req.site.1, req.x_bearing, t.profiles.len(), req.radius_m / 1000.0
                            ));
                        }
                        Some(Err(_)) => {
                            t.profiles.push(TerrainProfile { bearing_deg: 0.0, points: vec![[0.0, 0.0], [1000.0, 0.0]] });
                            note = Some("Your site's elevation data isn't downloaded yet: use From elevation data… on the Terrain card.".into());
                        }
                        None => t.profiles.push(TerrainProfile { bearing_deg: 0.0, points: vec![[0.0, 0.0], [1000.0, 0.0]] }),
                    }
                }
                if t.enabled {
                    let n = t.profiles.len();
                    ui.label(RichText::new(format!("{n} profile{}", if n == 1 { "" } else { "s" })).weak());
                }
            });
            ui.end_row();
            let sm = &mut ant.ground.second;
            ui.label("Second ground");
            ui.checkbox(&mut sm.enabled, "sea, marsh or other ground nearby").on_hover_text(
                "A different ground beyond a boundary, as NEC-2's GD card. It changes the ground reflection in the \
                 pattern (the currents and impedance still see only the ground under the antenna).",
            );
            ui.end_row();
            if sm.enabled {
                ui.label("   εr");
                ui.horizontal(|ui| {
                    ui.add(crate::num::Num::new(&mut sm.eps_r).speed(0.1).range(1.0..=100.0));
                    ground_preset(ui, &mut sm.eps_r, &mut sm.sigma_ms);
                });
                ui.end_row();
                ui.label("   σ (mS/m)");
                ui.add(crate::num::Num::new(&mut sm.sigma_ms).speed(1.0).range(0.0..=10000.0));
                ui.end_row();
                ui.label("   Boundary");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut sm.circle, false, "straight line");
                    ui.radio_value(&mut sm.circle, true, "circle round the origin");
                });
                ui.end_row();
                if sm.circle {
                    ui.label("   Radius (m)");
                    ui.add(crate::num::Num::new(&mut sm.distance).speed(0.5).range(0.0..=100000.0)).on_hover_text("The second ground lies outside this circle. 0 = everywhere.");
                } else {
                    ui.label("   Distance (m)");
                    ui.horizontal(|ui| {
                        ui.add(crate::num::Num::new(&mut sm.distance).speed(0.5).range(-100000.0..=100000.0))
                            .on_hover_text("From the origin to the boundary, measured toward the bearing.");
                        ui.label("toward bearing");
                        ui.add(crate::num::Num::new(&mut sm.bearing_deg).speed(1.0).range(0.0..=360.0).suffix("°"))
                            .on_hover_text("Azimuth (as in the patterns: 0° = +X, 90° = +Y) of the direction in which the second ground lies.");
                    });
                }
                ui.end_row();
                ui.label("   Drop (m)");
                ui.add(crate::num::Num::new(&mut sm.drop).speed(0.1).range(0.0..=1000.0)).on_hover_text("How far the second ground's surface lies below the main ground (a cliff or bank).");
                ui.end_row();
                ui.label("   Transition");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut sm.fresnel, true, "Fresnel zone").on_hover_text(
                        "Each ray's reflection is shared between the grounds over its first Fresnel zone, so a shore close to \
                         the antenna blends in smoothly (Galerkin and MININEC engines).",
                    );
                    ui.radio_value(&mut sm.fresnel, false, "reflection point (NEC-2)")
                        .on_hover_text("Each ray uses the ground at its reflection point, as NEC-2 does: the pattern can jump where that point crosses the boundary.");
                });
                ui.end_row();
            }
        }
        ui.label("Wire material");
        egui::ComboBox::from_id_salt(ui.next_auto_id()).selected_text(ant.material.label()).show_ui(ui, |ui| {
            for m in Material::ALL {
                // a pipe is a tube with open ends, a wire a solid rod with flat ones
                if ui.selectable_value(&mut ant.material, m, m.label()).changed() {
                    ant.open_ends = m.is_pipe();
                }
            }
        });
        ui.end_row();
        if ant.material.is_user() {
            ui.label("Resistivity (Ω·m)");
            ui.add(crate::num::Num::new(&mut ant.user_rho).speed(1e-9).range(1e-9..=1.0).max_decimals(12));
            ui.end_row();
            ui.label("Permeability");
            ui.add(crate::num::Num::new(&mut ant.user_mu).speed(0.1).range(1.0..=100000.0));
            ui.end_row();
        }
        ui.label("Wire ends");
        ui.horizontal(|ui| {
            ui.radio_value(&mut ant.open_ends, false, "flat (solid rod)")
                .on_hover_text("Each free wire end is a flat cap that carries charge, as on a solid rod: a thick element then acts a little longer (about a radius at each end). Set by a wire material; Galerkin only.");
            ui.radio_value(&mut ant.open_ends, true, "open (tube, as NEC)")
                .on_hover_text("Free wire ends carry no charge, as on an open tube and as NEC and MININEC model every end. Set by a pipe material; choose it to compare with NEC results. Galerkin only.");
        });
        ui.end_row();
        ui.label("Rear range for F/B");
        ui.horizontal(|ui| {
            ui.label("azimuth");
            ui.add(crate::num::Num::new(&mut ant.fb_az).speed(1.0).range(0.0..=360.0).suffix("°"));
            ui.label("vertical");
            ui.add(crate::num::Num::new(&mut ant.fb_el).speed(1.0).range(0.0..=180.0).suffix("°"));
        });
        ui.end_row();
        ui.label("SWR reference (Ω)");
        ui.add(crate::num::Num::new(&mut ant.z0).speed(1.0).range(1.0..=10000.0));
        ui.end_row();
    });
    note
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        crate::theme::frame(&ctx);
        self.frame += 1;
        self.poll();
        if self.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.compare_progress(&ctx);
        // an antenna opened with "Calculate antenna files when opened" on; waits for a running job
        if self.calc_pending && !self.busy() {
            self.calc_pending = false;
            self.start_calc(&ctx);
        }
        if let Some(shot) = &mut self.shot {
            ctx.request_repaint();
            if shot.done.load(Ordering::Relaxed) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.frame >= 120 && !shot.requested {
                shot.requested = true;
                let path = shot.path.clone();
                let done = shot.done.clone();
                let c2 = ctx.clone();
                ctx.request_screenshot(move |img| {
                    let [w, h] = img.size;
                    let mut buf = Vec::with_capacity(w * h * 4);
                    for p in &img.pixels {
                        buf.extend_from_slice(&p.to_srgba_unmultiplied());
                    }
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    match image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                        Some(im) => {
                            if let Err(e) = im.save(&path) {
                                eprintln!("could not save screenshot: {e}");
                            }
                        }
                        None => eprintln!("bad screenshot buffer"),
                    }
                    done.store(true, Ordering::Relaxed);
                    c2.request_repaint();
                });
            }
        }
        self.apply_mode();
        let title = format!(
            "{}{} — wireant",
            self.ant.name,
            self.file_name.as_ref().map(|n| format!(" [{n}]")).unwrap_or_default()
        );
        if self.frame % 30 == 1 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        if narrow(&ctx) {
            self.nav(ui); // the bottom bar goes below the status line
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.advanced {
                    ui.label(RichText::new(format!("⚙ {} / {} threads", self.threads, self.max_threads)).color(Color32::from_rgb(60, 90, 160)));
                    ui.separator();
                }
                ui.add(egui::Label::new(&self.status).truncate());
            });
        });
        self.tool_windows(&ctx);
        self.prefs_window(&ctx);
        self.about_window(&ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.help.show(self.tab.help_page());
        }
        crate::help::window(&ctx, &mut self.help);
        if !narrow(&ctx) {
            self.nav(ui);
        }
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Geometry => self.geometry(ui),
            Tab::View => self.view_tab(ui),
            Tab::Calculate => self.calculate_tab(ui),
            Tab::FarField => self.farfield_tab(ui),
            Tab::Sweep => self.sweep_tab(ui),
            Tab::Pattern3D => self.pattern3d_tab(ui),
            Tab::Optimizer => self.optimizer_tab(ui),
        });
        self.radials_window(&ctx);
        if let Some(e) = self.error.clone() {
            let mut open = true;
            egui::Window::new(if e.starts_with("Opened with notes") || e.starts_with("Saved with notes") { "Notes" } else { "Problem" }).collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(&ctx, |ui| {
                ui.label(e);
                if ui.button("OK").clicked() {
                    self.error = None;
                }
            });
            if !open {
                self.error = None;
            }
        }
    }
}

/// One entry of the tab rail or bottom bar: an icon over its name, on a tinted pill when selected.
fn nav_item(ui: &mut egui::Ui, selected: bool, icon: &str, label: &str, size: Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let accent = v.selection.stroke.color;
        let pill = rect.shrink2(Vec2::new(4.0, 2.0));
        if selected {
            ui.painter().rect_filled(pill, 10.0, v.selection.bg_fill);
        } else if resp.hovered() {
            ui.painter().rect_filled(pill, 10.0, v.widgets.hovered.weak_bg_fill);
        }
        let fg = if selected { accent } else { v.widgets.inactive.fg_stroke.color };
        let c = rect.center();
        ui.painter().text(c - Vec2::new(0.0, 8.0), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(20.0), fg);
        // shrink the name to fit a narrow cell
        let mut font = egui::FontId::proportional(11.0);
        let w = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), fg).size().x;
        if w > size.x - 4.0 {
            font.size *= (size.x - 4.0) / w;
        }
        ui.painter().text(c + Vec2::new(0.0, 13.0), egui::Align2::CENTER_CENTER, label, font, fg);
    }
    resp
}

/// Range for a view scroll bar: a few view widths at the current zoom, always
/// including where the view is now.
fn scroll_range(extent: f32, zoom: f32, pan: f32) -> f32 {
    (extent * zoom.max(1.0) * 1.5).max(pan.abs() * 1.2).max(50.0)
}

/// Open a file in the desktop's default application, without waiting for it.
/// Where a report went, for the status line. On Android the file is a copy in the app's
/// own storage that the file picker then saves where the user chooses: give just its name.
fn saved_where(p: &std::path::Path) -> String {
    if cfg!(target_os = "android") {
        p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    } else {
        p.display().to_string()
    }
}

/// Opens a saved PDF in the desktop's viewer; the note to add to the status line if it can't.
fn show_pdf(p: &std::path::Path) -> &'static str {
    if cfg!(target_os = "android") || open_in_viewer(p) { "" } else { "; couldn't open a PDF viewer" }
}

fn open_in_viewer(p: &std::path::Path) -> bool {
    use std::process::{Command, Stdio};
    let mut c = if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    c.arg(p).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match c.spawn() {
        Ok(mut child) => {
            // reap the launcher when it exits so it doesn't linger as a zombie
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_saved_lists_what_each_format_drops() {
        let mut a = Antenna::example(0);
        assert!(not_saved(&a, true, false).is_empty());
        a.ground.kind = GroundKind::Real;
        a.ground.second.enabled = true;
        assert_eq!(not_saved(&a, true, false), vec!["the second ground (sea, marsh or other ground nearby)".to_string()]);
        assert!(not_saved(&a, false, false).is_empty(), ".maa keeps the second ground");
        assert!(not_saved(&a, false, true).is_empty());
        a.sources.push(Source { wire: 0, pos: 0.25, phase_deg: 90.0, volts: 1.0, current: true });
        assert_eq!(not_saved(&a, false, false), vec!["1 current source (saved as voltage sources)".to_string()]);
        assert!(not_saved(&a, true, false).iter().all(|s| !s.contains("current")), ".ez keeps current sources");
        a.ground.kind = GroundKind::Free;
        assert!(not_saved(&a, true, false).is_empty(), "no second ground in free space");
    }
}

/// Whether a result calculated for `a` still fits `b`'s wires and segments.
fn same_geometry(a: &Antenna, b: &Antenna) -> bool {
    a.wires == b.wires && a.seg == b.seg && a.ground.kind == b.ground.kind && a.ground.add_height == b.ground.add_height
}
