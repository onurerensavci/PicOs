//! The PicOs window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{
    self, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui,
};

use crate::config::{config_path, data_dir, default_target, Config};
use crate::github::Release;
use crate::launcher::{self, Channel};
use crate::scores::{self, Preview};
use crate::update;
use crate::{cheats, themes, trim};
use crate::saves::{self, BackupInfo};
use crate::sd::{self, cover_path, CardInfo, Rom};
use crate::select::{self, Plan};
use crate::util::{clean_rom_name, human};

// ---------- palette ----------
const BG: Color32 = Color32::from_rgb(0x0f, 0x11, 0x16);
const SIDEBAR: Color32 = Color32::from_rgb(0x13, 0x16, 0x1d);
const CARD: Color32 = Color32::from_rgb(0x1a, 0x1e, 0x27);
const CARD_HI: Color32 = Color32::from_rgb(0x22, 0x27, 0x32);
const STROKE: Color32 = Color32::from_rgb(0x29, 0x2f, 0x3b);
const TEXT: Color32 = Color32::from_rgb(0xe9, 0xeb, 0xf1);
const MUTED: Color32 = Color32::from_rgb(0x8b, 0x94, 0xa8);
const ACCENT: Color32 = Color32::from_rgb(0xff, 0x5c, 0x7a);
const TEAL: Color32 = Color32::from_rgb(0x3d, 0xd9, 0xb3);
const BLUE: Color32 = Color32::from_rgb(0x6a, 0xa8, 0xff);
const AMBER: Color32 = Color32::from_rgb(0xff, 0xb5, 0x47);
const RED: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Overview,
    Covers,
    Saves,
    Selection,
    Scores,
    Settings,
}

impl Page {
    fn label(self) -> (&'static str, &'static str) {
        match self {
            Page::Overview => ("🏠", "Overview"),
            Page::Covers => ("🖼", "Covers"),
            Page::Saves => ("💾", "Saves"),
            Page::Selection => ("★", "Game selection"),
            Page::Scores => ("🏷", "Scores & publishers"),
            Page::Settings => ("⚙", "Settings"),
        }
    }
}

enum JobOutput {
    Info(Box<CardInfo>),
    Plan(Box<Plan>, Box<select::Options>),
    Done(String),
    Latest(Channel, Box<Release>),
    Scores(Box<Preview>),
    Restart(PathBuf),
    Ejected(PathBuf),
}

/// Something that waits for a yes in a dialog.
#[derive(Clone)]
enum Pending {
    Trim,
    Restore(PathBuf, String),
}

#[derive(PartialEq, Clone, Copy)]
enum JobKind {
    Scan,
    Covers,
    Backup,
    Plan,
    Apply,
    Launcher,
    Scores,
    SelfUpdate,
    Eject,
}

struct JobState {
    kind: JobKind,
    title: String,
    done: usize,
    total: usize,
    finished: bool,
    output: Option<anyhow::Result<JobOutput>>,
}

type Shared<T> = Arc<Mutex<T>>;

pub struct App {
    page: Page,
    cfg: Config,
    cards: Vec<PathBuf>,
    card: Option<PathBuf>,
    info: Option<CardInfo>,
    job: Option<Shared<JobState>>,
    log: Shared<Vec<String>>,
    textures: HashMap<String, Option<TextureHandle>>,
    cover_search: String,
    only_missing: bool,
    plan: Option<(Plan, select::Options)>,
    confirm_apply: bool,
    backups: Vec<BackupInfo>,
    keep_text: String,
    show_log: bool,
    toast: Option<(String, Color32, f64)>,
    auto_plan: bool,
    launcher_status: Option<launcher::Status>,
    latest: Option<(Channel, Release)>,
    /// The look for the newest launcher made with the update check at start.
    launcher_check: Option<(Channel, Shared<Option<Release>>)>,
    /// Small pictures of the themes on the card, made when the themes card first opens.
    theme_previews: std::collections::HashMap<PathBuf, Option<TextureHandle>>,
    launcher_backups: Vec<launcher::Backup>,
    confirm_launcher: bool,
    confirm_action: Option<Pending>,
    scores_preview: Option<Preview>,
    /// Result of the background look for a new PicOs: None while it runs.
    update_check: Option<Shared<Option<Result<Option<Release>, String>>>>,
    app_update: Option<Release>,
    update_note: String,
    logo: Option<TextureHandle>,
    /// When the drives were last looked at for a card coming or going.
    last_poll: f64,
    /// Back up saves once the scan of a newly inserted card is done.
    pending_auto_backup: bool,
    /// The card's topScreenColorFix, read when its page opens.
    color_fix: Option<u64>,
}

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PicOs")
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([860.0, 560.0])
            .with_icon(Arc::new(app_icon())),
        ..Default::default()
    };
    eframe::run_native("PicOs", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

/// Window icon: the pixel SD card from assets/picos.png (the exe's icon comes from the .ico).
fn app_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/picos.png")).map(|i| i.to_rgba8());
    match img {
        Ok(rgba) => egui::IconData { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() },
        Err(_) => egui::IconData::default(),
    }
}

/// The same icon as a texture for the sidebar, drawn at 256 px and shown smaller.
fn logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let rgba = image::load_from_memory(include_bytes!("../assets/picos-256.png")).ok()?.to_rgba8();
    let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
    Some(ctx.load_texture("picos-logo", ci, egui::TextureOptions::LINEAR))
}

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(0x0b, 0x0d, 0x11);
    v.faint_bg_color = CARD_HI;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.linear_multiply(0.6);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = BLUE;
    v.window_corner_radius = CornerRadius::same(14);
    v.window_stroke = Stroke::new(1.0_f32, STROKE);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(8);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, STROKE);
    v.widgets.inactive.weak_bg_fill = CARD_HI;
    v.widgets.inactive.bg_fill = CARD_HI;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x2c, 0x32, 0x40);
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x2c, 0x32, 0x40);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x3a, 0x42, 0x52));
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x34, 0x3b, 0x4a);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(10.0, 8.0);
        s.spacing.button_padding = vec2(14.0, 7.0);
        s.spacing.interact_size.y = 30.0;
        use egui::TextStyle::*;
        s.text_styles.insert(Heading, FontId::proportional(26.0));
        s.text_styles.insert(Body, FontId::proportional(15.0));
        s.text_styles.insert(Button, FontId::proportional(15.0));
        s.text_styles.insert(Small, FontId::proportional(12.5));
        s.text_styles.insert(Monospace, FontId::monospace(13.0));
    });
}

// ---------- small widgets ----------

fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, STROKE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn section_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.0).strong().color(TEXT));
    ui.add_space(2.0);
}

fn accent_button(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong().size(15.0))
            .fill(if enabled { ACCENT } else { ACCENT.linear_multiply(0.35) })
            .corner_radius(CornerRadius::same(10))
            .min_size(vec2(0.0, 38.0)),
    )
}

fn soft_button(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).size(14.5)).corner_radius(CornerRadius::same(10)).min_size(vec2(0.0, 34.0)))
}

fn chip(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.linear_multiply(0.16))
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.5).color(color).strong());
        });
}

fn stat_tile(ui: &mut Ui, width: f32, icon: &str, value: String, label: &str, color: Color32) {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, STROKE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(width - 34.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(12), color.linear_multiply(0.15));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(19.0), color);
                ui.vertical(|ui| {
                    ui.label(RichText::new(value).size(24.0).strong().color(TEXT));
                    ui.label(RichText::new(label).size(13.0).color(MUTED));
                });
            });
        });
}

fn path_row(ui: &mut Ui, label: &str, value: &mut Option<PathBuf>, folder: bool, hint: &str) -> bool {
    let mut changed = false;
    ui.label(RichText::new(label).color(MUTED).size(13.0));
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), Layout::right_to_left(Align::Center), |ui| {
        let browse = soft_button(ui, "Browse…", true);
        let mut text = value.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        // TextEdit margins (2 x 10) come on top of desired_width
        let w = (ui.available_width() - 22.0).max(80.0);
        let resp = ui.add(egui::TextEdit::singleline(&mut text).hint_text(hint).desired_width(w).margin(Margin::symmetric(10, 7)));
        if resp.changed() {
            *value = if text.trim().is_empty() { None } else { Some(PathBuf::from(text.trim().trim_matches('"'))) };
            changed = true;
        }
        if browse.clicked() {
            let picked = if folder {
                rfd::FileDialog::new().pick_folder()
            } else {
                rfd::FileDialog::new().add_filter("List", &["txt", "csv"]).pick_file()
            };
            if let Some(p) = picked {
                *value = Some(p);
                changed = true;
            }
        }
    });
    ui.add_space(6.0);
    changed
}

fn open_path(p: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(p).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(p).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}

fn display_name(r: &Rom) -> String {
    clean_rom_name(&r.file_name()).trim_end_matches(".nds").to_string()
}

fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end())
    }
}

fn game_row(ui: &mut Ui, r: &Rom, color: Color32, note: Option<&str>) {
    let name = display_name(r);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(human(r.size)).size(12.5).color(MUTED));
            ui.label(RichText::new(r.code.as_deref().unwrap_or("----")).monospace().size(12.0).color(MUTED));
            if let Some(n) = note {
                chip(ui, n, AMBER);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.5, color);
                ui.add(egui::Label::new(RichText::new(&name).size(14.0)).truncate()).on_hover_text(&name);
            });
        });
    });
}

// ---------- app ----------

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        style(&cc.egui_ctx);
        let cfg = Config::load();
        let mut app = App {
            page: Page::Overview,
            keep_text: cfg.keep.join(", "),
            cfg,
            cards: Vec::new(),
            card: None,
            info: None,
            job: None,
            log: Arc::new(Mutex::new(Vec::new())),
            textures: HashMap::new(),
            cover_search: String::new(),
            only_missing: false,
            plan: None,
            confirm_apply: false,
            backups: Vec::new(),
            show_log: false,
            toast: None,
            auto_plan: false,
            launcher_status: None,
            latest: None,
            launcher_check: None,
            theme_previews: Default::default(),
            launcher_backups: launcher::list_backups(&data_dir()),
            confirm_launcher: false,
            confirm_action: None,
            scores_preview: None,
            update_check: None,
            app_update: None,
            update_note: String::new(),
            logo: logo_texture(&cc.egui_ctx),
            last_poll: 0.0,
            pending_auto_backup: false,
            color_fix: None,
        };
        // Start page for screenshots / shortcuts: PICOS_PAGE=covers|saves|selection|settings
        app.page = match std::env::var("PICOS_PAGE").unwrap_or_default().as_str() {
            "covers" => Page::Covers,
            "saves" => Page::Saves,
            "selection" => Page::Selection,
            "settings" => Page::Settings,
            "scores" => Page::Scores,
            "launcher" => Page::Overview,
            _ => Page::Overview,
        };
        if app.cfg.check_updates && std::env::var_os("PICOS_NO_UPDATE_CHECK").is_none() {
            app.start_update_check();
        }
        // for screenshots of the update badge: pretend this release is out
        if let Ok(tag) = std::env::var("PICOS_DEMO_UPDATE") {
            app.app_update = Some(Release { tag_name: tag, name: None, body: None, published_at: None, html_url: String::new(), assets: Vec::new() });
        }
        app.auto_plan = app.page == Page::Selection;
        app.detect();
        app
    }

    fn log_line(&self, s: impl Into<String>) {
        self.log.lock().unwrap().push(s.into());
    }

    fn detect(&mut self) {
        self.cards = sd::detect_cards();
        if let Some(p) = &self.cfg.sd {
            if p.is_dir() && !self.cards.contains(p) {
                self.cards.insert(0, p.clone());
            }
        }
        if self.card.as_ref().map(|c| !c.is_dir()).unwrap_or(true) {
            self.card = self.cards.first().cloned();
        }
        self.backups = saves::backup_infos(&self.cfg.backup_dir());
        self.rescan();
    }

    fn busy(&self) -> bool {
        self.job.as_ref().map(|j| !j.lock().unwrap().finished).unwrap_or(false)
    }

    fn spawn(&mut self, kind: JobKind, title: &str, f: impl FnOnce(&(dyn Fn(String) + Sync), &(dyn Fn(usize, usize) + Sync)) -> anyhow::Result<JobOutput> + Send + 'static) {
        let state = Arc::new(Mutex::new(JobState { kind, title: title.into(), done: 0, total: 0, finished: false, output: None }));
        let (s2, log) = (state.clone(), self.log.clone());
        self.log_line(format!("— {title}"));
        std::thread::spawn(move || {
            let logf = |m: String| log.lock().unwrap().push(m);
            let s3 = s2.clone();
            let prog = move |d: usize, t: usize| {
                let mut s = s3.lock().unwrap();
                s.done = d;
                s.total = t;
            };
            let out = f(&logf, &prog);
            let mut s = s2.lock().unwrap();
            s.output = Some(out);
            s.finished = true;
        });
        self.job = Some(state);
    }

    fn rescan(&mut self) {
        let Some(card) = self.card.clone() else {
            self.info = None;
            return;
        };
        if self.busy() {
            return;
        }
        self.spawn(JobKind::Scan, "Reading card", move |_, _| Ok(JobOutput::Info(Box::new(sd::card_info(&card)))));
    }

    fn build_plan(&mut self) {
        let (Some(i), Some(archive), rank) = (self.info.as_ref(), self.cfg.archive.clone(), self.cfg.rank.clone()) else { return };
        if self.busy() {
            return;
        }
        let o = select::Options {
            card: i.root.clone(),
            target: self.cfg.target.clone().unwrap_or_else(|| default_target(&i.root)),
            archive,
            rank_file: rank,
            keep: self.cfg.keep.clone(),
            margin: self.cfg.margin_mb.unwrap_or(200) * 1024 * 1024,
            backup_dir: self.cfg.removed_dir(),
            allow_removing_saved: false,
        };
        self.spawn(JobKind::Plan, "Comparing card and archive", move |log, _| {
            let p = select::plan(&o, log)?;
            Ok(JobOutput::Plan(Box::new(p), Box::new(o)))
        });
    }

    fn poll_job(&mut self, ctx: &egui::Context) {
        let Some(job) = self.job.clone() else { return };
        let mut s = job.lock().unwrap();
        if !s.finished {
            ctx.request_repaint_after(Duration::from_millis(120));
            return;
        }
        let kind = s.kind;
        let out = s.output.take();
        drop(s);
        self.job = None;
        let now = ctx.input(|i| i.time);
        match out {
            Some(Ok(JobOutput::Info(info))) => {
                self.launcher_status = Some(launcher::status(&info.root));
                self.color_fix = None;
                let auto_backup = std::mem::take(&mut self.pending_auto_backup) && self.cfg.auto_backup && !info.saves.is_empty();
                let backup_card = info.root.clone();
                self.scores_preview = None;
                self.info = Some(*info);
                self.textures.clear();
                if std::mem::take(&mut self.auto_plan) {
                    self.build_plan();
                }
                if auto_backup {
                    let (dest, keep) = (self.cfg.backup_dir(), self.cfg.keep_backups.unwrap_or(30));
                    self.spawn(JobKind::Backup, "Backing up saves (automatic)", move |log, _| {
                        Ok(JobOutput::Done(match saves::backup(&backup_card, &dest, keep, log)? {
                            Some(p) => format!("Saves backed up automatically to {}", p.file_name().unwrap().to_string_lossy()),
                            None => "Saves unchanged since the last backup".into(),
                        }))
                    });
                }
            }
            Some(Ok(JobOutput::Plan(p, o))) => self.plan = Some((*p, *o)),
            Some(Ok(JobOutput::Latest(ch, r))) => self.latest = Some((ch, *r)),
            Some(Ok(JobOutput::Scores(p))) => self.scores_preview = Some(*p),
            Some(Ok(JobOutput::Ejected(p))) => {
                self.cards.retain(|c| c != &p);
                if self.card.as_ref() == Some(&p) {
                    self.card = None;
                    self.info = None;
                    self.launcher_status = None;
                    self.scores_preview = None;
                    self.plan = None;
                }
                self.toast = Some((format!("{} can be removed safely", p.display()), TEAL, now));
            }
            Some(Ok(JobOutput::Restart(exe))) => {
                if update::restart(&exe).is_ok() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    self.toast = Some(("Updated. Start PicOs again to use the new version.".into(), TEAL, now));
                }
            }
            Some(Ok(JobOutput::Done(msg))) => {
                self.toast = Some((msg, TEAL, now));
                self.backups = saves::backup_infos(&self.cfg.backup_dir());
                if kind == JobKind::Launcher {
                    self.launcher_backups = launcher::list_backups(&data_dir());
                    if let Some(c) = &self.card {
                        self.launcher_status = Some(launcher::status(c));
                    }
                }
                if kind == JobKind::Scores {
                    self.scores_preview = None;
                }
                if matches!(kind, JobKind::Covers | JobKind::Apply | JobKind::Backup) {
                    if kind == JobKind::Apply {
                        self.plan = None;
                    }
                    self.rescan();
                }
            }
            Some(Err(e)) => {
                self.log_line(format!("Error: {e:#}"));
                self.toast = Some((format!("{e:#}"), RED, now));
            }
            None => {}
        }
    }

    fn texture(&mut self, ctx: &egui::Context, card: &Path, code: &str) -> Option<TextureHandle> {
        if let Some(t) = self.textures.get(code) {
            return t.clone();
        }
        let t = image::open(cover_path(card, code)).ok().map(|img| {
            let rgba = img.to_rgba8();
            let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
            ctx.load_texture(format!("cover-{code}"), ci, egui::TextureOptions::LINEAR)
        });
        self.textures.insert(code.to_string(), t.clone());
        t
    }

    // ---------- sidebar ----------
    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("nav")
            .exact_width(228.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(SIDEBAR).inner_margin(Margin::symmetric(14, 18)).stroke(Stroke::new(1.0_f32, STROKE)))
            .show(ctx, |ui| {
                // logo
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                    if let Some(t) = &self.logo {
                        ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.vertical(|ui| {
                        ui.add_space(1.0);
                        ui.label(RichText::new("PicOs").size(20.0).strong());
                        ui.label(RichText::new(format!("v{}  ·  for Pico Launcher", env!("CARGO_PKG_VERSION"))).size(11.5).color(MUTED));
                    });
                });
                ui.add_space(22.0);
                for page in [Page::Overview, Page::Covers, Page::Saves, Page::Selection, Page::Scores, Page::Settings] {
                    let (icon, label) = page.label();
                    let selected = self.page == page;
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                    let p = ui.painter();
                    if selected {
                        p.rect_filled(r, CornerRadius::same(10), ACCENT.linear_multiply(0.13));
                        p.rect_filled(egui::Rect::from_min_size(r.min + vec2(0.0, 9.0), vec2(3.0, 22.0)), CornerRadius::same(2), ACCENT);
                    } else if resp.hovered() {
                        p.rect_filled(r, CornerRadius::same(10), CARD_HI);
                    }
                    let col = if selected { TEXT } else { MUTED };
                    p.text(r.left_center() + vec2(18.0, 0.0), Align2::LEFT_CENTER, icon, FontId::proportional(16.0), if selected { ACCENT } else { MUTED });
                    p.text(r.left_center() + vec2(46.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(15.0), col);
                    if page == Page::Covers {
                        if let Some(i) = &self.info {
                            if !i.missing_covers.is_empty() {
                                let t = i.missing_covers.len().to_string();
                                let c = r.right_center() - vec2(22.0, 0.0);
                                p.rect_filled(egui::Rect::from_center_size(c, vec2(14.0 + 7.0 * t.len() as f32, 20.0)), CornerRadius::same(10), AMBER.linear_multiply(0.2));
                                p.text(c, Align2::CENTER_CENTER, t, FontId::proportional(12.0), AMBER);
                            }
                        }
                    }
                    if page == Page::Settings && self.app_update.is_some() {
                        let c = r.right_center() - vec2(22.0, 0.0);
                        p.circle_filled(c, 4.5, ACCENT);
                    }
                    if resp.clicked() {
                        self.page = page;
                    }
                    ui.add_space(2.0);
                }

                // bottom: card picker
                ui.add_space((ui.available_height() - 222.0).max(12.0));
                {
                    egui::Frame::new().fill(CARD).corner_radius(CornerRadius::same(12)).stroke(Stroke::new(1.0_f32, STROKE)).inner_margin(Margin::same(12)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.label(RichText::new("SD CARD").size(11.0).color(MUTED).strong());
                        let current = self.card.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "No card".into());
                        let mut pick: Option<PathBuf> = None;
                        egui::ComboBox::from_id_salt("card")
                            .selected_text(RichText::new(ellipsize(&current, 22)).strong())
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for c in &self.cards {
                                    if ui.selectable_label(Some(c) == self.card.as_ref(), c.display().to_string()).clicked() {
                                        pick = Some(c.clone());
                                    }
                                }
                                if ui.selectable_label(false, "Choose folder…").clicked() {
                                    pick = rfd::FileDialog::new().pick_folder();
                                }
                            });
                        if let Some(i) = &self.info {
                            let used = i.total.saturating_sub(i.free);
                            let frac = if i.total > 0 { used as f32 / i.total as f32 } else { 0.0 };
                            ui.add_space(4.0);
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                            ui.painter().rect_filled(r, CornerRadius::same(3), STROKE);
                            let mut fr = r;
                            fr.set_width(r.width() * frac);
                            ui.painter().rect_filled(fr, CornerRadius::same(3), if frac > 0.95 { AMBER } else { TEAL });
                            ui.label(RichText::new(format!("{} free", human(i.free))).size(12.5).color(MUTED));
                        }
                        ui.horizontal(|ui| {
                            if soft_button(ui, "⟳  Rescan", !self.busy()).clicked() {
                                self.detect();
                            }
                            let can_eject = self.card.is_some() && !self.busy();
                            if soft_button(ui, "⏏  Eject", can_eject).on_hover_text("Safely remove the SD card").clicked() {
                                if let Some(c) = self.card.clone() {
                                    self.textures.clear();
                                    self.spawn(JobKind::Eject, "Ejecting the card", move |_, _| {
                                        crate::eject::eject(&c)?;
                                        Ok(JobOutput::Ejected(c))
                                    });
                                }
                            }
                        });
                        if let Some(p) = pick {
                            if !self.cards.contains(&p) {
                                self.cards.push(p.clone());
                            }
                            self.card = Some(p.clone());
                            self.cfg.sd = Some(p);
                            self.cfg.save();
                            self.plan = None;
                            self.rescan();
                        }
                        });
                    });
                    ui.add_space(8.0);
                    if ui.add(egui::Button::new(RichText::new(if self.show_log { "📋  Hide log" } else { "📋  Show log" }).size(13.0).color(MUTED)).frame(false)).clicked() {
                        self.show_log = !self.show_log;
                    }
                }
            });
    }

    fn header(&mut self, ui: &mut Ui, title: &str, sub: &str) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(28.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.update_badges(ui));
        });
        ui.label(RichText::new(sub).size(14.5).color(MUTED));
        ui.add_space(14.0);
    }

    fn job_bar(&self, ui: &mut Ui) {
        if let Some(j) = &self.job {
            let s = j.lock().unwrap();
            if !s.finished {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(18.0).color(ACCENT));
                        ui.label(RichText::new(&s.title).strong());
                        if s.total > 0 {
                            ui.label(RichText::new(format!("{} / {}", s.done, s.total)).color(MUTED));
                        }
                    });
                    if s.total > 0 {
                        ui.add(egui::ProgressBar::new(s.done as f32 / s.total as f32).fill(ACCENT).desired_height(8.0).corner_radius(CornerRadius::same(4)));
                    }
                });
                ui.add_space(10.0);
            }
        }
    }

    fn no_card(&mut self, ui: &mut Ui) {
        ui.add_space(60.0);
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(90.0, 90.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(24), CARD_HI);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "💾", FontId::proportional(40.0), ACCENT);
            ui.add_space(14.0);
            ui.label(RichText::new("Insert your SD card").size(22.0).strong());
            ui.label(RichText::new("PicOs looks for a drive with a _pico folder. You can also pick the card folder yourself.").color(MUTED));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let w = 330.0;
                ui.add_space((ui.available_width() - w) / 2.0);
                if accent_button(ui, "  Choose card folder…  ", true).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.cards.push(p.clone());
                        self.card = Some(p.clone());
                        self.cfg.sd = Some(p);
                        self.cfg.save();
                        self.rescan();
                    }
                }
                if soft_button(ui, "⟳  Rescan", true).clicked() {
                    self.detect();
                }
            });
        });
    }

    // ---------- pages ----------
    fn page_overview(&mut self, ui: &mut Ui) {
        self.header(ui, "Overview", "Everything on your card at a glance.");
        let Some(i) = self.info.clone() else {
            if !self.busy() {
                self.no_card(ui);
            }
            return;
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.overview_body(ui, &i);
            ui.add_space(18.0);
            ui.label(RichText::new("Launcher").size(22.0).strong());
            ui.label(RichText::new("Keep Pico Launcher on your card up to date. Settings, saves, covers and play data are never touched.").size(13.5).color(MUTED));
            ui.add_space(10.0);
            self.launcher_section(ui, &i);
        });
    }

    fn overview_body(&mut self, ui: &mut Ui, i: &CardInfo) {
        // storage
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(i.root.display().to_string()).size(18.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(format!("{} free of {}", human(i.free), human(i.total))).color(MUTED));
                });
            });
            ui.add_space(8.0);
            let games = i.rom_size();
            let used = i.total.saturating_sub(i.free);
            let other = used.saturating_sub(games);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(8), Color32::from_rgb(0x12, 0x15, 0x1b));
            let tot = i.total.max(1) as f32;
            let gw = r.width() * games as f32 / tot;
            let ow = r.width() * other as f32 / tot;
            p.rect_filled(egui::Rect::from_min_size(r.min, vec2(gw + ow, r.height())), CornerRadius::same(8), Color32::from_rgb(0x4a, 0x52, 0x63));
            p.rect_filled(egui::Rect::from_min_size(r.min, vec2(gw.max(8.0), r.height())), CornerRadius::same(8), ACCENT);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (c, t) in [(ACCENT, format!("DS games  {}", human(games))), (Color32::from_rgb(0x4a, 0x52, 0x63), format!("Other  {}", human(other))), (Color32::from_rgb(0x2a, 0x30, 0x3c), format!("Free  {}", human(i.free)))] {
                    let (d, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                    ui.painter().rect_filled(d, CornerRadius::same(3), c);
                    ui.label(RichText::new(t).size(13.0).color(MUTED));
                    ui.add_space(10.0);
                }
            });
        });
        ui.add_space(12.0);
        // tiles
        let w = (ui.available_width() - 30.0) / 4.0;
        ui.horizontal_top(|ui| {
            stat_tile(ui, w, "🎮", i.roms.len().to_string(), "DS games", ACCENT);
            stat_tile(ui, w, "💾", i.saves.len().to_string(), "Save files", TEAL);
            stat_tile(ui, w, "🖼", i.missing_covers.len().to_string(), "Missing covers", AMBER);
            stat_tile(ui, w, "🔁", i.dups.len().to_string(), "Duplicate games", BLUE);
        });
        ui.add_space(12.0);
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                section_title(ui, "Pico Launcher");
                for f in &i.pico_files {
                    ui.horizontal(|ui| {
                        match f.size {
                            Some(_) => ui.label(RichText::new("✔").color(TEAL)),
                            None => ui.label(RichText::new("✖").color(RED)),
                        };
                        ui.label(RichText::new(&f.label).monospace());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| match f.size {
                            Some(s) => ui.label(RichText::new(format!("{}   {}", human(s), f.date)).size(12.5).color(MUTED)),
                            None => ui.label(RichText::new("missing").size(12.5).color(RED)),
                        });
                    });
                }
            });
            card(&mut cols[1], |ui| {
                section_title(ui, "Folders");
                for (d, n, s) in &i.per_dir {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("🗀").color(AMBER));
                        ui.label(d);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format!("{n} games  ·  {}", human(*s))).size(12.5).color(MUTED));
                        });
                    });
                }
                ui.add_space(10.0);
                section_title(ui, "Same game more than once");
                if i.dups.is_empty() {
                    ui.label(RichText::new("No duplicates. 👍").color(MUTED));
                }
                for (b, v) in &i.dups {
                    ui.horizontal_wrapped(|ui| {
                        chip(ui, b, BLUE);
                        ui.label(RichText::new(v.iter().map(|r| format!("{} ({})", display_name(r), r.region().unwrap_or('?'))).collect::<Vec<_>>().join("  ·  ")).size(13.5));
                    });
                }
            });
        });
        ui.add_space(12.0);
        self.themes_card(ui, i);
        ui.add_space(12.0);
        card(ui, |ui| {
            section_title(ui, "Card tools");
            ui.horizontal(|ui| {
                if soft_button(ui, "✂  Trim games", !self.busy() && !i.roms.is_empty()).on_hover_text("Cut the unused padding off the end of the game files to free space").clicked() {
                    self.confirm_action = Some(Pending::Trim);
                }
                ui.label(RichText::new("Frees the space that padding at the end of game files takes.").size(12.5).color(MUTED));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let has = cheats::target(&i.root).is_file();
                if soft_button(ui, if has { "★  Replace cheat database…" } else { "★  Install cheat database…" }, !self.busy()).clicked() {
                    if let Some(file) = rfd::FileDialog::new().set_title("Choose usrcheat.dat").add_filter("Cheat database", &["dat"]).pick_file() {
                        let now = ui.ctx().input(|x| x.time);
                        self.toast = Some(match cheats::install(&i.root, &file) {
                            Ok(size) => (format!("Cheat database installed ({})", human(size)), TEAL, now),
                            Err(e) => (format!("{e:#}"), RED, now),
                        });
                    }
                }
                ui.hyperlink_to("Get usrcheat.dat (DeadSkullzJr's database)", cheats::SOURCE_URL);
                ui.label(RichText::new(if has { "Installed: press Y on a game in the launcher." } else { "Not on the card yet." }).size(12.5).color(MUTED));
            });
        });
    }

    fn page_covers(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.header(ui, "Covers", "Box art shown by Pico Launcher. Missing ones are downloaded from GameTDB.");
        let Some(i) = self.info.clone() else {
            if !self.busy() {
                self.no_card(ui);
            }
            return;
        };
        ui.horizontal(|ui| {
            let missing = i.missing_covers.len();
            let label = if missing > 0 { format!("⬇  Download {missing} missing covers") } else { "✔  All covers present".to_string() };
            if accent_button(ui, &label, missing > 0 && !self.busy()).clicked() {
                let card = i.root.clone();
                self.spawn(JobKind::Covers, "Downloading covers", move |log, prog| {
                    let st = crate::covers::run(&card, false, 4, log, prog)?;
                    Ok(JobOutput::Done(format!("{} covers saved, {} not found", st.saved.len(), st.not_found.len())))
                });
            }
            ui.add_space(8.0);
            ui.checkbox(&mut self.only_missing, "Only missing");
            ui.add_space(8.0);
            ui.hyperlink_to(RichText::new("PicoCover website ↗").size(13.0).color(BLUE), "https://scaletta.github.io/PicoCover/")
                .on_hover_text("The covers here use PicoCover's lookup and conversion. The website does the same in a browser.");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.cover_search).hint_text("🔍  Search games").desired_width(240.0).margin(Margin::symmetric(10, 7)));
            });
        });
        ui.add_space(10.0);
        self.job_bar(ui);

        let mut seen = std::collections::HashSet::new();
        let mut games: Vec<Rom> = i.roms.iter().filter(|r| r.code.is_some() && seen.insert(r.code.clone())).cloned().collect();
        games.sort_by_key(|a| display_name(a).to_lowercase());
        let q = self.cover_search.to_lowercase();
        let card_root = i.root.clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                for r in &games {
                    let name = display_name(r);
                    if !q.is_empty() && !name.to_lowercase().contains(&q) {
                        continue;
                    }
                    let code = r.code.clone().unwrap();
                    let tex = self.texture(ctx, &card_root, &code);
                    if self.only_missing && tex.is_some() {
                        continue;
                    }
                    let (rect, resp) = ui.allocate_exact_size(vec2(152.0, 150.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, CornerRadius::same(12), if resp.hovered() { CARD_HI } else { CARD });
                    p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0_f32, STROKE), StrokeKind::Inside);
                    let img = egui::Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(128.0, 96.0));
                    match &tex {
                        Some(t) => {
                            // Pico covers are 106x96 art on a 128x96 canvas
                            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(106.0 / 128.0, 1.0));
                            let art = egui::Rect::from_center_size(img.center(), vec2(106.0, 96.0));
                            p.image(t.id(), art, uv, Color32::WHITE);
                        }
                        None => {
                            p.rect_filled(img, CornerRadius::same(8), Color32::from_rgb(0x15, 0x18, 0x1f));
                            let pts = [img.left_top(), img.right_top(), img.right_bottom(), img.left_bottom(), img.left_top()];
                            p.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.0_f32, AMBER.linear_multiply(0.6)), 5.0, 4.0));
                            p.text(img.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, "no cover", FontId::proportional(12.0), AMBER);
                            p.text(img.center() + vec2(0.0, 10.0), Align2::CENTER_CENTER, &code, FontId::monospace(12.0), MUTED);
                        }
                    }
                    p.text(rect.left_bottom() + vec2(12.0, -20.0), Align2::LEFT_CENTER, ellipsize(&name, 19), FontId::proportional(12.5), TEXT);
                    resp.on_hover_text(format!("{name}\n{code}  ·  {}", human(r.size)));
                }
            });
            ui.add_space(20.0);
        });
    }

    fn page_saves(&mut self, ui: &mut Ui) {
        self.header(ui, "Saves", "Dated copies of every save file on the card. Unchanged saves are not copied twice.");
        let Some(i) = self.info.clone() else {
            if !self.busy() {
                self.no_card(ui);
            }
            return;
        };
        self.job_bar(ui);
        card(ui, |ui| {
            let mut dir = Some(self.cfg.backup_dir());
            if path_row(ui, "Backup folder (tip: a OneDrive or Google Drive folder keeps a copy in the cloud)", &mut dir, true, "") {
                self.cfg.backup_dir = dir;
                self.cfg.save();
                self.backups = saves::backup_infos(&self.cfg.backup_dir());
            }
            ui.horizontal(|ui| {
                let keep = self.cfg.keep_backups.unwrap_or(30);
                let label = format!("💾  Back up {} save files now", i.saves.len());
                if accent_button(ui, &label, !i.saves.is_empty() && !self.busy()).clicked() {
                    let (card, dest) = (i.root.clone(), self.cfg.backup_dir());
                    self.spawn(JobKind::Backup, "Backing up saves", move |log, _| {
                        Ok(JobOutput::Done(match saves::backup(&card, &dest, keep, log)? {
                            Some(p) => format!("Saves backed up to {}", p.file_name().unwrap().to_string_lossy()),
                            None => "Saves unchanged, nothing to back up".into(),
                        }))
                    });
                }
                if soft_button(ui, "🗁  Open folder", true).clicked() {
                    let d = self.cfg.backup_dir();
                    let _ = std::fs::create_dir_all(&d);
                    open_path(&d);
                }
                ui.add_space(10.0);
                ui.label(RichText::new("Keep last").color(MUTED));
                let mut k = keep;
                if ui.add(egui::DragValue::new(&mut k).range(1..=500)).changed() {
                    self.cfg.keep_backups = Some(k);
                    self.cfg.save();
                }
                ui.label(RichText::new("backups").color(MUTED));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut self.cfg.auto_backup, "Back up automatically whenever the card is inserted").changed() {
                    self.cfg.save();
                }
                ui.label(RichText::new("(only saves that changed are copied)").color(MUTED).size(12.5));
            });
        });
        ui.add_space(12.0);
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                section_title(ui, &format!("On the card  ({})", i.saves.len()));
                egui::ScrollArea::vertical().id_salt("savelist").max_height(360.0).show(ui, |ui| {
                    if i.saves.is_empty() {
                        ui.label(RichText::new("No save files yet.").color(MUTED));
                    }
                    for s in &i.saves {
                        ui.horizontal(|ui| {
                            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
                            ui.painter().circle_filled(dot.center(), 3.5, TEAL);
                            ui.label(RichText::new(s.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()).size(14.0));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let sz = std::fs::metadata(s).map(|m| m.len()).unwrap_or(0);
                                ui.label(RichText::new(human(sz)).size(12.5).color(MUTED));
                            });
                        });
                    }
                });
            });
            card(&mut cols[1], |ui| {
                section_title(ui, &format!("Backups  ({})", self.backups.len()));
                let can_restore = !self.busy();
                let mut restore = None;
                egui::ScrollArea::vertical().id_salt("backuplist").max_height(360.0).show(ui, |ui| {
                    if self.backups.is_empty() {
                        ui.label(RichText::new("No backups yet.").color(MUTED));
                    }
                    for (n, b) in self.backups.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let pretty: String = chrono::NaiveDateTime::parse_from_str(&b.name, "%Y-%m-%d_%H%M%S").map(|d| d.format("%d %b %Y, %H:%M").to_string()).unwrap_or(b.name.clone());
                            ui.label(RichText::new(&pretty).size(14.0));
                            if n == 0 {
                                chip(ui, "latest", TEAL);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add(egui::Button::new(RichText::new("🗁").size(13.0)).frame(false)).on_hover_text("Open this backup").clicked() {
                                    open_path(&b.path);
                                }
                                if ui.add_enabled(can_restore, egui::Button::new(RichText::new("↩ Restore").size(12.5))).on_hover_text("Put these saves back on the card").clicked() {
                                    restore = Some(Pending::Restore(b.path.clone(), pretty.clone()));
                                }
                                ui.label(RichText::new(format!("{} file{}  ·  {}", b.files, if b.files == 1 { "" } else { "s" }, human(b.size))).size(12.5).color(MUTED));
                            });
                        });
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new("Restore puts a backup's saves back on the card. The saves on the card are backed up first.").size(12.5).color(MUTED));
                if restore.is_some() {
                    self.confirm_action = restore;
                }
            });
        });
    }

    fn page_selection(&mut self, ui: &mut Ui) {
        self.header(ui, "Game selection", "Fill the card with your best games. Nothing changes until you press Apply.");
        let Some(i) = self.info.clone() else {
            if !self.busy() {
                self.no_card(ui);
            }
            return;
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, |ui| {
                let mut changed = false;
                ui.columns(2, |c| {
                    changed |= path_row(&mut c[0], "Your ROM archive (searched with all sub-folders)", &mut self.cfg.archive, true, "e.g. C:\\Users\\me\\Downloads\\ROMS");
                    changed |= path_row(&mut c[1], "Ranked list (optional: empty = built-in Metacritic ranking)", &mut self.cfg.rank, false, "built-in Metacritic ranking");
                    let mut tgt = self.cfg.target.clone().or_else(|| Some(default_target(&i.root)));
                    if path_row(&mut c[0], "Games folder on the card", &mut tgt, true, "") {
                        self.cfg.target = tgt;
                        changed = true;
                    }
                    c[1].label(RichText::new("Always keep (game codes, comma separated)").color(MUTED).size(13.0));
                    let kw = c[1].available_width() - 22.0;
                    if c[1].add(egui::TextEdit::singleline(&mut self.keep_text).hint_text("e.g. IPK, AZE").desired_width(kw).margin(Margin::symmetric(10, 7))).changed() {
                        self.cfg.keep = self.keep_text.split(',').map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty()).collect();
                        changed = true;
                    }
                    c[1].add_space(6.0);
                    let mut m = self.cfg.margin_mb.unwrap_or(200);
                    c[1].horizontal(|ui| {
                        ui.label(RichText::new("Leave free").color(MUTED).size(13.0));
                        if ui.add(egui::Slider::new(&mut m, 0..=2000).suffix(" MB")).changed() {
                            self.cfg.margin_mb = Some(m);
                            changed = true;
                        }
                    });
                });
                if changed {
                    self.cfg.save();
                    self.plan = None;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let ready = self.cfg.archive.is_some() && !self.busy();
                    if accent_button(ui, "  Build plan  ", ready).clicked() {
                        self.build_plan();
                    }
                    ui.label(RichText::new("Games with a save file are always kept. Regional versions count as one game.").size(12.5).color(MUTED));
                });
            });
            ui.add_space(12.0);
            self.job_bar(ui);

            let Some((p, o)) = self.plan.clone() else { return };
            let w = (ui.available_width() - 30.0) / 4.0;
            ui.horizontal_top(|ui| {
                stat_tile(ui, w, "✔", p.kept.len().to_string(), "Kept on card", BLUE);
                stat_tile(ui, w, "⬇", format!("{}", p.copies.len()), &format!("Add · {}", human(p.copy_size())), TEAL);
                stat_tile(ui, w, "🗑", format!("{}", p.remove.len()), &format!("Remove · {}", human(p.remove_size())), RED);
                stat_tile(ui, w, "◔", human(p.free_after()), "Free space after", AMBER);
            });
            ui.add_space(10.0);
            if !p.protected.is_empty() {
                egui::Frame::new().fill(TEAL.linear_multiply(0.1)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("♥  Protected because you have a save: {}", p.protected.iter().map(|s| s.trim_end_matches(".nds")).collect::<Vec<_>>().join(", "))).color(TEAL));
                });
                ui.add_space(8.0);
            }
            if !p.forced_missing.is_empty() {
                ui.label(RichText::new(format!("⚠  Forced games that do not fit: {}", p.forced_missing.join(", "))).color(AMBER));
            }
            let backup_names: std::collections::HashSet<_> = p.need_backup.iter().map(|r| r.path.clone()).collect();
            ui.columns(3, |c| {
                card(&mut c[0], |ui| {
                    section_title(ui, &format!("Add  ({})", p.copies.len()));
                    egui::ScrollArea::vertical().id_salt("add").max_height(320.0).show(ui, |ui| {
                        for r in &p.copies {
                            game_row(ui, r, TEAL, None);
                        }
                    });
                });
                card(&mut c[1], |ui| {
                    section_title(ui, &format!("Remove  ({})", p.remove.len()));
                    egui::ScrollArea::vertical().id_salt("rem").max_height(320.0).show(ui, |ui| {
                        for r in &p.remove {
                            game_row(ui, r, RED, if backup_names.contains(&r.path) { Some("backup") } else { None });
                        }
                    });
                });
                card(&mut c[2], |ui| {
                    section_title(ui, &format!("Keep  ({})", p.kept.len()));
                    egui::ScrollArea::vertical().id_salt("keep").max_height(320.0).show(ui, |ui| {
                        for r in &p.kept {
                            game_row(ui, r, BLUE, None);
                        }
                    });
                });
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let any = !p.copies.is_empty() || !p.remove.is_empty();
                if accent_button(ui, "  Apply to card  ", any && !self.busy()).clicked() {
                    self.confirm_apply = true;
                }
                if !any {
                    ui.label(RichText::new("The card already matches the plan.").color(MUTED));
                }
                let _ = &o;
            });
            ui.add_space(24.0);
        });
    }

    fn page_settings(&mut self, ui: &mut Ui) {
        self.header(ui, "Settings", "Where PicOs keeps its settings, and who made the parts it uses.");
        card(ui, |ui| {
            section_title(ui, "Files");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Settings file").color(MUTED));
                ui.label(RichText::new(config_path().display().to_string()).monospace());
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Removed games without an archive copy go to").color(MUTED));
                ui.label(RichText::new(self.cfg.removed_dir().display().to_string()).monospace());
            });
            if soft_button(ui, "🗁  Open PicOs folder", true).clicked() {
                let d = crate::config::data_dir();
                let _ = std::fs::create_dir_all(&d);
                open_path(&d);
            }
        });
        ui.add_space(12.0);
        self.updates_card(ui);
        ui.add_space(12.0);
        card(ui, |ui| {
            section_title(ui, "Credits");
            ui.horizontal_wrapped(|ui| {
                ui.label("Cover lookup and conversion from");
                ui.hyperlink_to("PicoCover", "https://github.com/Scaletta/PicoCover");
                ui.label("by Scaletta (CC BY-NC 4.0).");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Cover art from");
                ui.hyperlink_to("GameTDB", "https://www.gametdb.com/");
                ui.label("· Pico Launcher and Pico Loader by the");
                ui.hyperlink_to("LNH team", "https://github.com/LNH-team");
            });
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to("Pico Launcher Enhanced", "https://github.com/rasalopa/pico-launcher-enhanced");
                ui.label("by rasalopa (Zlib) · review scores from Metacritic, publishers from the ROM headers.");
            });
            ui.add_space(6.0);
            ui.label(RichText::new("PicOs is free and for non-commercial use. It never downloads games; it only organises files you already have.").color(MUTED).size(13.0));
        });
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_apply {
            return;
        }
        let Some((p, o)) = self.plan.clone() else {
            self.confirm_apply = false;
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("confirm-apply")).frame(egui::Frame::new().fill(CARD).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(24)).stroke(Stroke::new(1.0_f32, STROKE))).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new("Apply to card?").size(22.0).strong());
            ui.add_space(8.0);
            ui.label(format!("{} games will be copied ({}).", p.copies.len(), human(p.copy_size())));
            ui.label(format!("{} games will be removed from {}.", p.remove.len(), o.target.display()));
            if !p.need_backup.is_empty() {
                ui.label(RichText::new(format!("{} of them are not in your archive and will be backed up first.", p.need_backup.len())).color(AMBER));
            }
            ui.label(RichText::new("Save files and everything outside the games folder stay untouched.").color(MUTED));
            ui.add_space(14.0);
            let mut close = false;
            ui.horizontal(|ui| {
                if accent_button(ui, "  Apply  ", true).clicked() {
                    let (p2, o2) = (p.clone(), o.clone());
                    self.spawn(JobKind::Apply, "Updating card", move |log, prog| {
                        let r = select::apply(&o2, &p2, log, prog)?;
                        Ok(JobOutput::Done(format!("Done: {} added, {} removed{}", r.added, r.removed, if r.failed.is_empty() { String::new() } else { format!(", {} failed", r.failed.len()) })))
                    });
                    close = true;
                }
                if soft_button(ui, "Cancel", true).clicked() {
                    close = true;
                }
            });
            close
        });
        if modal.inner || modal.should_close() {
            self.confirm_apply = false;
        }
    }

    fn log_panel(&mut self, ctx: &egui::Context) {
        if !self.show_log {
            return;
        }
        egui::TopBottomPanel::bottom("log")
            .resizable(true)
            .default_height(150.0)
            .frame(egui::Frame::new().fill(Color32::from_rgb(0x0b, 0x0d, 0x11)).inner_margin(Margin::same(10)).stroke(Stroke::new(1.0_f32, STROKE)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    for l in self.log.lock().unwrap().iter() {
                        ui.label(RichText::new(l).monospace().color(MUTED));
                    }
                });
            });
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some((msg, color, t)) = self.toast.clone() else { return };
        let now = ctx.input(|i| i.time);
        if now - t > 5.0 {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        egui::Area::new(egui::Id::new("toast")).anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -24.0)).show(ctx, |ui| {
            egui::Frame::new().fill(CARD_HI).corner_radius(CornerRadius::same(12)).stroke(Stroke::new(1.0_f32, color.linear_multiply(0.6))).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if color == RED { "✖" } else { "✔" }).color(color));
                    ui.label(RichText::new(msg).color(TEXT));
                });
            });
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_job(ctx);
        self.sidebar(ctx);
        self.log_panel(ctx);
        self.poll_update_check(ctx);
        self.poll_cards(ctx);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::symmetric(28, 22))).show(ctx, |ui| match self.page {
            Page::Overview => {
                self.job_bar(ui);
                self.page_overview(ui)
            }
            Page::Covers => self.page_covers(ui, ctx),
            Page::Saves => self.page_saves(ui),
            Page::Selection => self.page_selection(ui),
            Page::Scores => self.page_scores(ui),
            Page::Settings => self.page_settings(ui),
        });
        self.confirm_dialog(ctx);
        self.confirm_launcher_dialog(ctx);
        self.confirm_action_dialog(ctx);
        self.toast_ui(ctx);
    }
}

// ---------- launcher, scores and updates ----------

impl App {
    /// Every few seconds: notices a card being inserted (selects it, reads it and, if
    /// asked, backs up its saves) or pulled out.
    fn poll_cards(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        ctx.request_repaint_after(Duration::from_secs(3));
        if now - self.last_poll < 3.0 || self.busy() {
            return;
        }
        self.last_poll = now;
        let found = sd::detect_cards();
        let new: Vec<PathBuf> = found.iter().filter(|c| !self.cards.contains(c)).cloned().collect();
        // a detected card that is gone (picked folders that aren't cards stay)
        let gone: Vec<PathBuf> = self.cards.iter().filter(|c| sd::is_pico_root(c) == false && !c.is_dir()).cloned().collect();
        for g in &gone {
            self.cards.retain(|c| c != g);
            if self.card.as_ref() == Some(g) {
                self.card = None;
                self.info = None;
                self.launcher_status = None;
                self.scores_preview = None;
                self.plan = None;
            }
        }
        if let Some(c) = new.first() {
            self.cards.extend(new.iter().cloned());
            if self.card.is_none() {
                self.card = Some(c.clone());
                self.pending_auto_backup = self.cfg.auto_backup;
                self.rescan();
            }
        }
    }

    fn start_update_check(&mut self) {
        let slot: Shared<Option<Result<Option<Release>, String>>> = Arc::new(Mutex::new(None));
        let s2 = slot.clone();
        std::thread::spawn(move || {
            let r = update::check().map_err(|e| format!("{e:#}"));
            *s2.lock().unwrap() = Some(r);
        });
        self.update_check = Some(slot);
        self.update_note = "Looking for a new version…".into();
        // and the newest launcher of the chosen channel, for the badge
        let ch = self.cfg.launcher_channel;
        let lslot: Shared<Option<Release>> = Arc::new(Mutex::new(None));
        let l2 = lslot.clone();
        std::thread::spawn(move || {
            if let Ok(r) = crate::github::latest_release(ch.repo()) {
                *l2.lock().unwrap() = Some(r);
            }
        });
        self.launcher_check = Some((ch, lslot));
    }

    fn poll_update_check(&mut self, ctx: &egui::Context) {
        if let Some((ch, slot)) = self.launcher_check.clone() {
            if let Some(r) = slot.lock().unwrap().take() {
                self.launcher_check = None;
                if self.latest.is_none() {
                    self.latest = Some((ch, r));
                }
            }
        }
        let Some(slot) = self.update_check.clone() else { return };
        let Some(r) = slot.lock().unwrap().take() else {
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        };
        self.update_check = None;
        match r {
            Ok(Some(rel)) => {
                self.update_note = format!("{} is available.", rel.title());
                self.app_update = Some(rel);
            }
            Ok(None) => self.update_note = format!("You have the latest version (v{}).", update::VERSION),
            Err(e) => self.update_note = format!("Could not check: {e}"),
        }
    }

    fn start_self_update(&mut self) {
        let Some(rel) = self.app_update.clone() else { return };
        if self.busy() {
            return;
        }
        self.spawn(JobKind::SelfUpdate, "Updating PicOs", move |log, prog| Ok(JobOutput::Restart(update::apply(&rel, log, prog)?)));
    }

    /// The themes on the card, folded away until opened: a tile each with a small picture
    /// of its top screen, the one in use marked, a click to switch, and where to get more.
    fn themes_card(&mut self, ui: &mut Ui, i: &CardInfo) {
        let current = themes::current(&i.root);
        let in_use = current.as_deref().and_then(|c| i.themes.iter().find(|t| t.folder.eq_ignore_ascii_case(c)));
        card(ui, |ui| {
            let id = ui.make_persistent_id("themes-card");
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
            let open = state.is_open();
            // the whole header row opens and closes it
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
            if resp.clicked() {
                state.toggle(ui);
            }
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(r.expand(4.0), CornerRadius::same(8), CARD_HI);
            }
            // the arrow, drawn: the font has no triangles
            let c = r.left_center() + vec2(6.0, 0.0);
            let pts = if open {
                vec![c + vec2(-5.0, -3.0), c + vec2(5.0, -3.0), c + vec2(0.0, 4.0)]
            } else {
                vec![c + vec2(-3.0, -5.0), c + vec2(4.0, 0.0), c + vec2(-3.0, 5.0)]
            };
            p.add(egui::Shape::convex_polygon(pts, MUTED, Stroke::NONE));
            let title = p.layout_no_wrap("Themes".into(), FontId::proportional(17.0), TEXT);
            let tw = title.size().x;
            p.galley(r.left_center() + vec2(22.0, -title.size().y / 2.0), title, TEXT);
            let count = p.layout_no_wrap(format!("{} on the card", i.themes.len()), FontId::proportional(13.0), MUTED);
            let cw = count.size().x;
            p.galley(r.left_center() + vec2(32.0 + tw, -count.size().y / 2.0), count, MUTED);
            if let Some(t) = in_use {
                let text = p.layout_no_wrap(format!("In use: {}", t.name), FontId::proportional(13.0), TEAL);
                let pill = egui::Rect::from_min_size(r.left_center() + vec2(48.0 + tw + cw, -11.0), vec2(text.size().x + 18.0, 22.0));
                p.rect_filled(pill, CornerRadius::same(11), TEAL.linear_multiply(0.15));
                p.galley(pill.left_center() + vec2(9.0, -text.size().y / 2.0), text, TEAL);
            }
            let hint = if open { "Hide" } else { "Show" };
            p.text(r.right_center(), Align2::RIGHT_CENTER, hint, FontId::proportional(13.0), BLUE);
            state.store(ui.ctx());

            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false).show_body_unindented(ui, |ui| {
                ui.add_space(10.0);
                if i.themes.is_empty() {
                    ui.label(RichText::new("No themes in _pico/themes yet. Get some from the links below.").color(MUTED));
                }
                // as many tiles a row as fit, each as wide as the row allows
                let avail = ui.available_width();
                const GAP: f32 = 10.0;
                const PAD: f32 = 16.0;
                let cols = (((avail + GAP) / (150.0 + PAD + GAP)).floor() as usize).max(1);
                let tile = ((avail - GAP * (cols - 1) as f32) / cols as f32 - PAD).floor();
                let mut pick: Option<String> = None;
                for row in i.themes.chunks(cols) {
                  ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                    for t in row {
                        let is_current = in_use.map(|c| c.folder == t.folder).unwrap_or(false);
                        let tex = self.theme_previews.entry(t.dir.clone()).or_insert_with(|| {
                            themes::preview(t).map(|(w, h, px)| ui.ctx().load_texture(format!("theme-{}", t.folder), egui::ColorImage::from_rgba_unmultiplied([w, h], &px), egui::TextureOptions::LINEAR))
                        }).clone();
                        egui::Frame::new()
                            .fill(CARD_HI)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(8))
                            .stroke(Stroke::new(if is_current { 2.0_f32 } else { 1.0_f32 }, if is_current { TEAL } else { STROKE }))
                            .show(ui, |ui| {
                                ui.set_width(tile);
                                ui.vertical(|ui| {
                                    let (pr, _) = ui.allocate_exact_size(vec2(tile, tile * 0.75), Sense::hover());
                                    let p = ui.painter();
                                    let [cr, cg, cb] = t.color;
                                    let accent = Color32::from_rgb(cr, cg, cb);
                                    match &tex {
                                        Some(tex) => {
                                            p.image(tex.id(), pr, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                                        }
                                        None => {
                                            // a Material theme: its colour on its surface
                                            let surface = if t.dark { Color32::from_rgb(0x1c, 0x1b, 0x22) } else { Color32::from_rgb(0xf4, 0xf1, 0xf8) };
                                            p.rect_filled(pr, CornerRadius::same(6), surface);
                                            let bar = egui::Rect::from_min_size(pr.min + vec2(10.0, 12.0), vec2(tile - 20.0, 18.0));
                                            p.rect_filled(bar, CornerRadius::same(9), accent);
                                            for k in 0..3 {
                                                let c = egui::Rect::from_min_size(pr.min + vec2(10.0 + k as f32 * 46.0, 42.0), vec2(40.0, 56.0));
                                                p.rect_filled(c, CornerRadius::same(6), accent.linear_multiply(if k == 0 { 0.9 } else { 0.35 }));
                                            }
                                        }
                                    }
                                    p.rect_stroke(pr, CornerRadius::same(6), Stroke::new(1.0_f32, Color32::from_black_alpha(90)), egui::StrokeKind::Inside);
                                    if is_current {
                                        let badge = egui::Rect::from_min_size(pr.right_top() + vec2(-62.0, 6.0), vec2(56.0, 20.0));
                                        p.rect_filled(badge, CornerRadius::same(10), TEAL);
                                        p.text(badge.center(), Align2::CENTER_CENTER, "In use", FontId::proportional(12.0), BG);
                                    }
                                    ui.add_space(6.0);
                                    ui.add(egui::Label::new(RichText::new(&t.name).size(14.0).strong()).truncate());
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(if t.custom { "Custom" } else { "Material" }).size(12.0).color(MUTED));
                                        if t.music {
                                            ui.label(RichText::new("♪ music").size(12.0).color(MUTED));
                                        }
                                    });
                                    if let Some(a) = &t.author {
                                        ui.add(egui::Label::new(RichText::new(format!("by {a}")).size(12.0).color(MUTED)).truncate());
                                    }
                                    ui.add_space(4.0);
                                    if is_current {
                                        ui.add_enabled(false, egui::Button::new(RichText::new("In use").size(13.0)).min_size(vec2(tile, 28.0)));
                                    } else if ui.add(egui::Button::new(RichText::new("Use this theme").size(13.0)).min_size(vec2(tile, 28.0)).fill(CARD)).on_hover_text("Writes it to _pico/settings.json; the launcher shows it next time it starts").clicked() {
                                        pick = Some(t.folder.clone());
                                    }
                                });
                            });
                    }
                  });
                  ui.add_space(GAP);
                }
                if let Some(folder) = pick {
                    let now = ui.ctx().input(|x| x.time);
                    self.toast = Some(match themes::set_current(&i.root, &folder) {
                        Ok(()) => (format!("Theme set to {folder}. It shows the next time the launcher starts."), TEAL, now),
                        Err(e) => (format!("{e:#}"), RED, now),
                    });
                }

                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Get more themes").size(15.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if soft_button(ui, "🗀  Open themes folder", true).on_hover_text("Unzip a theme into its own folder here").clicked() {
                            let dir = i.root.join("_pico").join("themes");
                            let _ = std::fs::create_dir_all(&dir);
                            open_path(&dir);
                        }
                    });
                });
                ui.label(RichText::new("Unzip a theme into its own folder in _pico/themes, then pick it here or in the launcher's display settings.").size(12.5).color(MUTED));
                ui.add_space(8.0);
                let w = ((avail - GAP) / 2.0).floor();
                for row in themes::LINKS.chunks(2) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                        for (title, url, about) in row {
                            egui::Frame::new().fill(BG).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(12, 10)).stroke(Stroke::new(1.0_f32, STROKE)).show(ui, |ui| {
                                ui.set_width(w - 26.0);
                                ui.set_max_width(w - 26.0);
                                ui.vertical(|ui| {
                                    ui.hyperlink_to(RichText::new(format!("{title}  ↗")).size(14.0).strong().color(BLUE), *url);
                                    ui.label(RichText::new(*about).size(12.5).color(MUTED));
                                });
                            });
                        }
                    });
                    ui.add_space(6.0);
                }
            });
        });
    }

    /// The launcher on the card is behind the newest release of its channel, as far as
    /// the last look at GitHub knows.
    fn launcher_update(&self) -> Option<Release> {
        let (ch, rel) = self.latest.clone()?;
        if ch != self.cfg.launcher_channel || self.card.is_none() {
            return None;
        }
        let st = self.launcher_status.as_ref()?;
        let current = st.marker.as_ref().map(|m| m.repo.eq_ignore_ascii_case(ch.repo()) && m.tag == rel.tag_name).unwrap_or(false);
        (!current && launcher::pick_asset(&rel).is_some()).then_some(rel)
    }

    /// Top right of every page: a pill for each update there is, PicOs itself and the
    /// launcher on the card, with a dot on it. A click starts that update.
    fn update_badges(&mut self, ui: &mut Ui) {
        let pill = |ui: &mut Ui, text: String, hover: &str| -> bool {
            let galley = ui.painter().layout_no_wrap(text, egui::FontId::proportional(13.5), TEXT);
            let size = vec2(galley.size().x + 34.0, 30.0);
            let (r, resp) = ui.allocate_exact_size(size, Sense::click());
            let p = ui.painter();
            let fill = if resp.hovered() { ACCENT.linear_multiply(0.32) } else { ACCENT.linear_multiply(0.2) };
            p.rect(r, CornerRadius::same(15), fill, Stroke::new(1.0_f32, ACCENT.linear_multiply(0.7)), egui::StrokeKind::Inside);
            p.text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, "⬆", egui::FontId::proportional(13.5), ACCENT);
            p.galley(r.left_center() + vec2(28.0, -galley.size().y / 2.0), galley, TEXT);
            // the dot that says something is waiting
            p.circle_filled(r.right_top() + vec2(-4.0, 4.0), 5.0, ACCENT);
            p.circle_stroke(r.right_top() + vec2(-4.0, 4.0), 5.0, Stroke::new(2.0_f32, BG));
            resp.on_hover_text(hover).clicked()
        };
        if let Some(rel) = self.launcher_update() {
            // "picos-v1.12.0.11" is the fork's edition 11
            let parts: Vec<&str> = rel.tag_name.split('.').collect();
            let label = if parts.len() >= 4 { format!("PicOs {} Update Available", parts[parts.len() - 1]) } else { format!("Launcher {} Update Available", rel.tag_name) };
            if pill(ui, label, "A new launcher for your card. Click to install it (the current one is backed up first).") && !self.busy() {
                self.page = Page::Overview;
                self.confirm_launcher = true;
            }
            ui.add_space(6.0);
        }
        if let Some(rel) = self.app_update.clone() {
            if pill(ui, format!("PicOs app {} Update Available", rel.tag_name), "A new PicOs. Click to update now; it restarts by itself.") && !self.busy() {
                self.start_self_update();
            }
        }
    }

    fn updates_card(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            section_title(ui, "Updates");
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("PicOs v{}", update::VERSION)).strong());
                ui.label(RichText::new(format!("· releases from github.com/{}", update::REPO)).color(MUTED));
            });
            if !self.update_note.is_empty() {
                ui.label(RichText::new(&self.update_note).color(if self.app_update.is_some() { ACCENT } else { MUTED }));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if soft_button(ui, "⟳  Check now", self.update_check.is_none()).clicked() {
                    self.start_update_check();
                }
                if self.app_update.is_some() && accent_button(ui, "  Update now  ", !self.busy()).clicked() {
                    self.start_self_update();
                }
                if let Some(url) = self.app_update.as_ref().map(|r| r.html_url.clone()).filter(|u| !u.is_empty()) {
                    ui.hyperlink_to(RichText::new("What's new").color(BLUE), url);
                }
                if ui.checkbox(&mut self.cfg.check_updates, "Check when PicOs starts").changed() {
                    self.cfg.save();
                }
            });
        });
    }

    /// The launcher on the card: which one it is, updates from GitHub, the top screen
    /// colour fix and the copies kept on this PC. Part of the overview.
    fn launcher_section(&mut self, ui: &mut Ui, i: &CardInfo) {
        let i = i.clone();
        let st = self.launcher_status.clone().unwrap_or_else(|| launcher::status(&i.root));
        card(ui, |ui| {
            section_title(ui, "On your card");
            ui.horizontal(|ui| {
                if !st.exists {
                    chip(ui, "missing", RED);
                    ui.label("There is no _picoboot.nds at the root of this card.");
                } else if let Some(m) = &st.marker {
                    chip(ui, "installed by PicOs", TEAL);
                    ui.label(RichText::new(&m.title).strong());
                    ui.label(RichText::new(format!("· {} · {}", m.repo, m.installed)).color(MUTED));
                } else {
                    chip(ui, "installed by hand", AMBER);
                    ui.label(RichText::new(format!("{} · sha256 {}…", human(st.size), &st.sha256[..12])).color(MUTED));
                }
            });
            ui.label(RichText::new(st.path.display().to_string()).monospace().color(MUTED).size(12.5));
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section_title(ui, "Get the launcher from");
            let mut changed = false;
            for ch in Channel::ALL {
                ui.horizontal(|ui| {
                    changed |= ui.radio_value(&mut self.cfg.launcher_channel, ch, RichText::new(ch.label()).size(14.0)).changed();
                    ui.hyperlink_to(RichText::new(ch.repo()).size(12.5).color(MUTED), format!("https://github.com/{}/releases", ch.repo()));
                });
            }
            if changed {
                self.cfg.save();
                self.latest = None;
            }
            ui.add_space(6.0);
            let ch = self.cfg.launcher_channel;
            ui.horizontal(|ui| {
                if soft_button(ui, "⟳  Check for updates", !self.busy()).clicked() {
                    self.spawn(JobKind::Launcher, "Asking GitHub for the latest launcher", move |_, _| {
                        Ok(JobOutput::Latest(ch, Box::new(crate::github::latest_release(ch.repo())?)))
                    });
                }
                let latest = self.latest.clone().filter(|(c, _)| *c == ch);
                if let Some((_, r)) = &latest {
                    let current = st.marker.as_ref().map(|m| m.repo.eq_ignore_ascii_case(ch.repo()) && m.tag == r.tag_name).unwrap_or(false);
                    if current {
                        chip(ui, "up to date", TEAL);
                    } else {
                        let label = if st.exists { "  Install update on card  " } else { "  Install on card  " };
                        if accent_button(ui, label, !self.busy()).clicked() {
                            self.confirm_launcher = true;
                        }
                    }
                }
            });
            if let Some((_, r)) = self.latest.clone().filter(|(c, _)| *c == ch) {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(r.title()).strong());
                    ui.label(RichText::new(r.date()).color(MUTED));
                    if launcher::pick_asset(&r).is_none() {
                        chip(ui, "no launcher download", RED);
                    }
                });
                if let Some(body) = r.body.as_deref().filter(|b| !b.trim().is_empty()) {
                    egui::Frame::new().fill(BG).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical().id_salt("notes").max_height(180.0).show(ui, |ui| {
                            ui.label(RichText::new(body.replace('\r', "")).size(13.0).color(MUTED));
                        });
                    });
                }
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section_title(ui, "Top screen colour fix");
            ui.label(RichText::new("For a top screen that has turned yellow with age: the launcher shifts the top screen's colours towards blue. Needs the PicOs edition 6 or later; games are not affected.").color(MUTED).size(13.0));
            let current = *self.color_fix.get_or_insert_with(|| crate::cardsettings::get_u64(&i.root, "topScreenColorFix").unwrap_or(0).min(3));
            let mut pick = current;
            ui.horizontal(|ui| {
                for (v, name) in [(0u64, "Off"), (1, "Light"), (2, "Medium"), (3, "Strong")] {
                    ui.selectable_value(&mut pick, v, RichText::new(name).size(14.0));
                }
            });
            if pick != current {
                let value = (pick > 0).then(|| serde_json::Value::from(pick));
                match crate::cardsettings::set(&i.root, "topScreenColorFix", value) {
                    Ok(()) => {
                        self.color_fix = Some(pick);
                        let now = ui.ctx().input(|x| x.time);
                        self.toast = Some((format!("Top screen colour fix: {}. It applies the next time the launcher starts.", ["off", "light", "medium", "strong"][pick as usize]), TEAL, now));
                    }
                    Err(e) => {
                        let now = ui.ctx().input(|x| x.time);
                        self.toast = Some((format!("{e:#}"), RED, now));
                    }
                }
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section_title(ui, "Backups on this PC");
            ui.label(RichText::new("Each install first copies the old launcher here, so you can always go back.").color(MUTED).size(13.0));
            if self.launcher_backups.is_empty() {
                ui.label(RichText::new("No backups yet.").color(MUTED));
            }
            let mut restore = None;
            for b in self.launcher_backups.iter().take(6) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&b.label).monospace().size(13.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if soft_button(ui, "Put back on card", !self.busy()).clicked() {
                            restore = Some(b.clone());
                        }
                    });
                });
            }
            if let Some(b) = restore {
                let card_root = i.root.clone();
                self.spawn(JobKind::Launcher, "Restoring launcher", move |log, _| {
                    launcher::restore(&card_root, &b, &data_dir(), log)?;
                    Ok(JobOutput::Done(format!("Restored {}", b.label)))
                });
            }
            if soft_button(ui, "🗁  Open backups folder", true).clicked() {
                let d = launcher::backups_dir(&data_dir());
                let _ = std::fs::create_dir_all(&d);
                open_path(&d);
            }
        });
        ui.add_space(24.0);
    }

    fn confirm_action_dialog(&mut self, ctx: &egui::Context) {
        let (Some(action), Some(card_root)) = (self.confirm_action.clone(), self.card.clone()) else {
            self.confirm_action = None;
            return;
        };
        let (title, body, note, button) = match &action {
            Pending::Trim => (
                "Trim the games?".to_string(),
                format!("The unused padding at the end of each game file on {} is cut off, which frees space.", card_root.display()),
                "Only files whose end is nothing but filler are touched, and only the filler goes. Saves are not changed. This cannot be undone on the card, but nothing a game uses is removed.",
                "  Trim  ",
            ),
            Pending::Restore(_, pretty) => (
                "Restore this backup?".to_string(),
                format!("The saves from {pretty} will replace the ones on {}.", card_root.display()),
                "The saves on the card now are backed up first, so this can be undone by restoring that backup.",
                "  Restore  ",
            ),
        };
        let modal = egui::Modal::new(egui::Id::new("confirm-action")).frame(egui::Frame::new().fill(CARD).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(24)).stroke(Stroke::new(1.0_f32, STROKE))).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new(title).size(22.0).strong());
            ui.add_space(8.0);
            ui.label(body);
            ui.label(RichText::new(note).color(MUTED));
            ui.add_space(14.0);
            let mut close = false;
            ui.horizontal(|ui| {
                if accent_button(ui, button, true).clicked() {
                    match action.clone() {
                        Pending::Trim => self.spawn(JobKind::Backup, "Trimming games", move |log, prog| {
                            let (n, freed) = trim::run(&card_root, true, log, prog)?;
                            Ok(JobOutput::Done(if n == 0 { "Nothing to trim".into() } else { format!("Freed {} in {n} games", human(freed)) }))
                        }),
                        Pending::Restore(path, _) => {
                            let dest = self.cfg.backup_dir();
                            self.spawn(JobKind::Backup, "Restoring saves", move |log, _| {
                                let n = saves::restore(&card_root, &path, &dest, log)?;
                                Ok(JobOutput::Done(format!("Restored {n} save files")))
                            })
                        }
                    }
                    close = true;
                }
                if soft_button(ui, "Cancel", true).clicked() {
                    close = true;
                }
            });
            close
        });
        if modal.inner || modal.should_close() {
            self.confirm_action = None;
        }
    }

    fn confirm_launcher_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_launcher {
            return;
        }
        let (Some((ch, rel)), Some(card_root)) = (self.latest.clone(), self.card.clone()) else {
            self.confirm_launcher = false;
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("confirm-launcher")).frame(egui::Frame::new().fill(CARD).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(24)).stroke(Stroke::new(1.0_f32, STROKE))).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new("Install launcher?").size(22.0).strong());
            ui.add_space(8.0);
            ui.label(format!("{} will replace _picoboot.nds on {}.", rel.title(), card_root.display()));
            ui.label(RichText::new("The current launcher is copied to this PC first. Its themes are updated; settings, saves, covers and play data stay as they are.").color(MUTED));
            ui.add_space(14.0);
            let mut close = false;
            ui.horizontal(|ui| {
                if accent_button(ui, "  Install  ", true).clicked() {
                    self.spawn(JobKind::Launcher, "Installing launcher", move |log, prog| {
                        let r = launcher::install(&card_root, ch.repo(), &rel, &data_dir(), log, prog)?;
                        Ok(JobOutput::Done(format!("Launcher {} installed{}", r.tag, if r.themes > 0 { format!(" ({} theme files)", r.themes) } else { String::new() })))
                    });
                    close = true;
                }
                if soft_button(ui, "Cancel", true).clicked() {
                    close = true;
                }
            });
            close
        });
        if modal.inner || modal.should_close() {
            self.confirm_launcher = false;
        }
    }

    fn page_scores(&mut self, ui: &mut Ui) {
        self.header(ui, "Scores & publishers", "Writes _pico/scores.txt so the launcher shows Metascores, sorts by them and filters by publisher.");
        let Some(i) = self.info.clone() else {
            if !self.busy() {
                self.no_card(ui);
            }
            return;
        };
        if self.scores_preview.is_none() && !self.busy() {
            let card_root = i.root.clone();
            self.spawn(JobKind::Scores, "Reading games", move |_, _| Ok(JobOutput::Scores(Box::new(scores::preview(&card_root)))));
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.job_bar(ui);
            let edition = self.launcher_status.as_ref().and_then(|s| s.marker.as_ref()).map(|m| m.repo.eq_ignore_ascii_case(Channel::PicOs.repo())).unwrap_or(false);
            if !edition {
                egui::Frame::new().fill(AMBER.linear_multiply(0.1)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Scores and the publisher filter need the PicOs edition of the launcher. Install it from").color(AMBER));
                        if ui.link(RichText::new("Overview").color(AMBER).strong()).clicked() {
                            self.page = Page::Overview;
                        }
                        ui.label(RichText::new("(other launchers just ignore the file).").color(AMBER));
                    });
                });
                ui.add_space(10.0);
            }
            let Some(p) = self.scores_preview.clone() else { return };
            let w = (ui.available_width() - 20.0) / 3.0;
            ui.horizontal_top(|ui| {
                stat_tile(ui, w, "🎮", p.games.to_string(), "Games on the card", BLUE);
                stat_tile(ui, w, "★", p.with_score.to_string(), "With a Metascore", AMBER);
                stat_tile(ui, w, "🏷", p.publishers.len().to_string(), "Publishers", TEAL);
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let exists = scores::scores_path(&i.root).is_file();
                if accent_button(ui, if exists { "  Update scores.txt  " } else { "  Write scores.txt  " }, !self.busy() && p.games > 0).clicked() {
                    let (card_root, p2) = (i.root.clone(), p.clone());
                    self.spawn(JobKind::Scores, "Writing scores.txt", move |log, _| {
                        scores::write(&card_root, &p2, &data_dir().join("ScoresBackups"), log)?;
                        Ok(JobOutput::Done(format!("scores.txt written: {} games, {} publishers", p2.games, p2.publishers.len())))
                    });
                }
                ui.label(RichText::new("Run it again after adding or renaming games. Scores you typed in yourself are kept.").color(MUTED).size(12.5));
            });
            ui.add_space(12.0);
            ui.columns(2, |c| {
                card(&mut c[0], |ui| {
                    section_title(ui, "Publishers");
                    egui::ScrollArea::vertical().id_salt("pubs").max_height(360.0).show(ui, |ui| {
                        for (name, n) in &p.publishers {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(name).size(14.0));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(if *n == 1 { "1 game".to_string() } else { format!("{n} games") }).color(MUTED).size(12.5));
                                });
                            });
                        }
                    });
                });
                card(&mut c[1], |ui| {
                    section_title(ui, "Games");
                    egui::ScrollArea::vertical().id_salt("scored").max_height(360.0).show(ui, |ui| {
                        for l in &p.lines {
                            ui.horizontal(|ui| {
                                let (txt, col) = match l.score {
                                    Some(s) if s >= 75 => (s.to_string(), TEAL),
                                    Some(s) if s >= 50 => (s.to_string(), AMBER),
                                    Some(s) => (s.to_string(), RED),
                                    None => ("–".to_string(), MUTED),
                                };
                                let (r, _) = ui.allocate_exact_size(vec2(30.0, 20.0), Sense::hover());
                                ui.painter().rect_filled(r, CornerRadius::same(5), col.linear_multiply(0.18));
                                ui.painter().text(r.center(), Align2::CENTER_CENTER, txt, FontId::proportional(12.5), col);
                                let name = clean_rom_name(&l.file);
                                let name = name.trim_end_matches(".nds").trim_end_matches(".NDS");
                                ui.add(egui::Label::new(RichText::new(name).size(13.5)).truncate()).on_hover_text(format!("{}\n{}", l.file, l.publisher.as_deref().unwrap_or("publisher unknown")));
                            });
                        }
                    });
                });
            });
            ui.add_space(24.0);
        });
    }
}
