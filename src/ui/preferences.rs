//! Application controls shared by every workflow and both navigation layouts.
use super::*;
use crate::core::preferences::Preferences;
#[path = "preferences/pages.rs"]
mod pages;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Section {
    General,
    Appearance,
    Steps,
    Performance,
    Storage,
}

/// Copies into `next` what Settings does not own from `live`: history
/// recorded while the dialog is open, such as a folder that finished loading,
/// the photo size, which the size sliders own, and the preview widths, which
/// the previews' edges own.
fn keep_live(next: &mut Preferences, live: &Preferences) {
    next.recent_folders = live.recent_folders.clone();
    next.updates.last_attempt = live.updates.last_attempt;
    next.updates.repository = live.updates.repository.clone();
    next.intro_muted = live.intro_muted;
    next.photo_size = live.photo_size;
    next.preview_width = live.preview_width;
    next.preview_widths = live.preview_widths.clone();
}

impl PhotoSortApp {
    fn cache_folder_request(&self) -> Option<crate::core::desktop::Request> {
        self.runtime.cache.directory().and_then(|path| {
            crate::core::desktop::Request::for_path(path, crate::core::desktop::Action::OpenFolder)
                .ok()
        })
    }
    fn cache_folder_button(&mut self, ui: &mut egui::Ui) {
        let request = self.cache_folder_request();
        let description = request.as_ref().map_or_else(
            || "The cache location is unavailable.".into(),
            |request| crate::core::text::shown(&request.path),
        );
        if ui
            .add_enabled(
                request.is_some() && self.desktop_available(),
                egui::Button::new("Open cache folder"),
            )
            .on_hover_text(description)
            .clicked()
            && let Some(request) = request
        {
            self.dispatch_desktop(request);
        }
    }
    pub(super) fn open_settings(&mut self, section: Section) {
        if self.preferences_draft.is_none() {
            self.preferences_draft = Some(self.preferences.clone());
            self.runtime.cache.request(false);
        }
        self.preferences_section = Some(section);
        self.forget_confirm = false;
        self.forget_message = None;
    }
    /// Every folder, the open one included, opens next time as if it had never
    /// been opened. The open folder keeps its current views until then.
    pub(super) fn forget_remembered_folders(&mut self) {
        self.forget_confirm = false;
        match self
            .runtime
            .io(IoWork::ForgetViews(crate::core::session::data_dir()))
        {
            Ok(()) => {
                self.views_forgotten = true;
                self.forget_message = Some("Remembered folders forgotten.".into());
            }
            Err(error) => self.error = Some(error),
        }
    }
    /// Looks for each recent folder on its own thread and calls `wake` for
    /// every one found missing; `poll_recent_folders` then hides it. The
    /// thread is never joined: a share that does not answer can take long,
    /// and neither the window nor quitting waits for it.
    pub(super) fn check_recent_folders(&mut self, wake: impl Fn() + Send + 'static) {
        let folders = self.preferences.recent_folders.clone();
        if folders.is_empty() {
            return;
        }
        let (found, check) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new()
            .name("photosort-recents".into())
            .spawn(move || {
                for folder in folders {
                    if !folder.is_dir() {
                        if found.send(folder).is_err() {
                            return;
                        }
                        wake();
                    }
                }
            });
        if started.is_ok() {
            self.recent_check = Some(check);
        }
    }
    /// Hides the recent folders the background check found missing so far.
    pub(super) fn poll_recent_folders(&mut self) {
        use std::sync::mpsc::TryRecvError;
        loop {
            let answer = match &self.recent_check {
                Some(check) => check.try_recv(),
                None => return,
            };
            match answer {
                // A folder opened since the check started is there.
                Ok(folder) if self.root.as_ref() != Some(&folder) => {
                    self.missing_recent.insert(folder);
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.recent_check = None,
            }
        }
    }
    fn clear_recent_folders(&mut self) {
        self.preferences.recent_folders.clear();
        self.missing_recent.clear();
        self.recent_check = None;
        self.save_preferences();
        self.forget_message = Some("Recent folders cleared.".into());
    }

    /// Drops RAW thumbnails and previews so they are requested again in the
    /// new look. Other photos and all analysis results are kept.
    fn reload_raw_previews(&mut self) {
        let raw: HashSet<MediaId> = self
            .media
            .iter()
            .filter(|m| m.kind == MediaKind::Raw)
            .map(|m| m.id)
            .collect();
        self.textures.retain(|(id, _), _| !raw.contains(id));
        self.requested.retain(|(id, _)| !raw.contains(id));
        self.inspection_frames.clear();
    }
    /// Loads the saved preferences. A file that cannot be read keeps the
    /// defaults, says why, and is remembered as unreadable.
    pub(super) fn load_preferences(&mut self, path: PathBuf) {
        match Preferences::load(&path) {
            Ok(preferences) => {
                self.companions = preferences.keep_companions;
                self.intro = super::intro::Intro::at_startup(&preferences, super::intro::AUTOPLAY);
                self.preferences = preferences;
            }
            Err(e) => {
                self.preferences_unreadable = true;
                self.error = Some(format!("Preferences could not be loaded: {e}"));
            }
        }
        self.preferences_path = Some(path);
    }
    /// Never replaces an unreadable file with defaults behind the user's
    /// back: opening a folder, the intro or an update check keep their change
    /// for this session only. Saving Settings writes the file again.
    pub(super) fn save_preferences(&mut self) {
        if self.preferences_unreadable {
            return;
        }
        if let Some(path) = &self.preferences_path
            && let Err(error) = self.runtime.io(IoWork::SavePreferences {
                path: path.clone(),
                preferences: self.preferences.clone(),
            })
        {
            self.error = Some(error);
        }
    }
    /// Settings › Apply and Save: puts the draft into effect and writes it.
    /// Apply keeps the dialog open; Save closes it.
    pub(super) fn save_settings(&mut self, mut next: Preferences) {
        keep_live(&mut next, &self.preferences);
        next.normalize();
        self.runtime.cache.configure(next.cache);
        self.runtime.processing.configure(next.processing);
        self.reduce_motion_pending = Some(next.reduce_motion);
        if next.raw_detail != self.preferences.raw_detail {
            self.runtime.raw_look.set_detail(next.raw_detail);
            // The photo on screen is asked for again in the new quality.
            self.inspection_frames.clear();
        }
        if next.raw_look != self.preferences.raw_look {
            self.runtime.raw_look.set(next.raw_look);
            self.reload_raw_previews();
        }
        let auto_on = next.easy_delete_auto && !self.preferences.easy_delete_auto;
        let pick_auto_on = next.pick_best_auto && !self.preferences.pick_best_auto;
        let rotation_auto_on = next.rotation_auto && !self.preferences.rotation_auto;
        // The Review step says how ratings and rotations are written.
        // It also lists a kept RAW by the answer remembered for it.
        self.review_stale |= self.step == Step::Review
            && (next.metadata_writes != self.preferences.metadata_writes
                || next.limit_prompts.wanted_raw != self.preferences.limit_prompts.wanted_raw);
        self.preferences = next;
        // A new cache limit or RAW look: build what that now needs.
        self.build_previews();
        self.navigation_notice = None;
        self.preferences_unreadable = false;
        self.save_preferences();
        if auto_on && self.step == Step::EasyDelete {
            self.stage_delete_suggestions();
        }
        if pick_auto_on && self.step == Step::PickBest {
            self.stage_pick_suggestions();
        }
        if rotation_auto_on && self.step == Step::Rotation {
            self.stage_rotation_suggestions();
        }
        if !self.preferences.visible(self.step)
            && let Some(next) = self.preferences.neighbor(self.step, true)
        {
            self.switch_step(next);
        }
    }
    pub(super) fn navigation_steps(&self) -> Vec<Step> {
        // A cancelled departure leaves the current step reachable until the user leaves it.
        Step::ALL
            .into_iter()
            .filter(|s| self.preferences.visible(*s) || *s == self.step)
            .collect()
    }
    pub(super) fn workflow_shortcut(&mut self, key: egui::Key, modifiers: egui::Modifiers) -> bool {
        if !(modifiers.command || modifiers.ctrl) || !modifiers.alt || modifiers.shift {
            return false;
        }
        let Some(index) = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
        ]
        .iter()
        .position(|k| *k == key) else {
            return false;
        };
        let step = Step::ALL[index];
        if self.preferences.visible(step) {
            self.switch_step(step);
        } else {
            self.set_status(format!(
                "{} is hidden · enable it in Settings",
                step.title()
            ));
        }
        true
    }
    /// The app menu. `compact` shows only its icon; `open_folder` adds Open
    /// folder, when the bar has no room for its own button.
    pub(super) fn app_menu(&mut self, ui: &mut egui::Ui, compact: bool, open_folder: bool) {
        use egui_phosphor::regular as icon;
        let available = matches!(
            self.runtime.updates.state(),
            crate::core::updates::State::Available(_)
        );
        let name = if available {
            "Menu · Update available"
        } else {
            "Menu"
        };
        let menu = ui.menu_button(
            if compact {
                RichText::new(icon::LIST).size(15.0).color(if available {
                    colors().accent
                } else {
                    colors().ink
                })
            } else {
                RichText::new(name)
            },
            |ui| {
                if open_folder {
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("Open folder…"))
                        .on_hover_text("Ctrl/Cmd+O")
                        .clicked()
                    {
                        self.select_folder(ui.ctx());
                        ui.close();
                    }
                    ui.separator();
                }
                if ui
                    .button(if available {
                        "Update available…"
                    } else {
                        "Check for updates…"
                    })
                    .clicked()
                {
                    self.update_dialog = true;
                    if !available {
                        self.start_update_check();
                    }
                    ui.close();
                }
                ui.separator();
                self.clear_trash_menu_item(ui);
                ui.separator();
                if ui.button("Settings…").clicked() {
                    self.open_settings(Section::General);
                    ui.close();
                }
                if ui.button("AI models…").clicked() {
                    self.open_model_setup();
                    ui.close();
                }
                if ui.button("Keyboard Shortcuts").clicked() {
                    self.help = true;
                    ui.close();
                }
                if ui.button("Watch the intro").clicked() {
                    self.watch_intro();
                    ui.close();
                }
                if ui
                    .button(format!("Watch the {} intro", self.step.title()))
                    .clicked()
                {
                    self.watch_step_intro();
                    ui.close();
                }
                if ui.button("About PhotoSort").clicked() {
                    self.about = true;
                    ui.close();
                }
                let recent: Vec<_> = self
                    .preferences
                    .recent_folders
                    .iter()
                    .filter(|p| !self.missing_recent.contains(*p))
                    .collect();
                if !recent.is_empty() {
                    ui.separator();
                    ui.label("Recent folders");
                    let mut selected = None;
                    let labels = crate::core::preferences::folder_labels(&recent);
                    for (path, label) in recent.into_iter().zip(labels) {
                        if ui
                            .add_enabled(!self.busy, egui::Button::new(label))
                            .on_hover_text(crate::core::text::shown(path))
                            .clicked()
                        {
                            selected = Some(path.clone());
                            ui.close();
                        }
                    }
                    if let Some(path) = selected {
                        self.open(path);
                    }
                }
            },
        );
        let menu = named(menu.response, egui::Role::Button, name);
        if compact {
            menu.on_hover_text(name);
        }
    }
    pub(super) fn preferences_dialog(&mut self, ctx: &egui::Context) {
        if let Some(mut draft) = self.preferences_draft.take() {
            let mut action = 0;
            let requested = self.preferences_section.take();
            let screen = ctx.content_rect();
            let width = (screen.width() - 88.0).clamp(280.0, 840.0);
            let compact = width < pages::COMPACT_WIDTH;
            // With nothing unsaved, closing loses nothing.
            let close = if pages::has_pending(&draft, &self.preferences) {
                "Close without saving"
            } else {
                "Close"
            };
            let response = modal(egui::Id::unique("preferences")).show(ctx, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.heading("Settings");
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, egui_phosphor::regular::X, close).clicked() {
                            action = 1;
                        }
                    });
                });
                let error_height = if let Some(error) = self.error.clone() {
                    ui.vertical(|ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("settings_error")
                            .max_height(80.0)
                            .show(ui, |ui| {
                                ui.colored_label(colors().red, error);
                            });
                        if ui.button("Dismiss error").clicked() {
                            self.error = None;
                        }
                    })
                    .response
                    .rect
                    .height()
                        + ui.spacing().item_spacing.y
                } else {
                    0.0
                };
                ui.add_space(S2);
                // The highlighted page follows the last one chosen this session.
                let page_id = egui::Id::unique("settings_tab");
                let mut current = requested.unwrap_or_else(|| {
                    ctx.data(|d| d.get_temp::<Section>(page_id))
                        .unwrap_or(Section::General)
                });
                let body = (screen.height() - 220.0 - error_height).clamp(120.0, 600.0);
                ui.horizontal_top(|ui| {
                    if let Some(chosen) =
                        pages::sidebar(ui, current, compact, &draft, &self.preferences)
                    {
                        current = chosen;
                    }
                    ui.add_space(if compact { S2 } else { S4 });
                    ui.vertical(|ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(("settings_page", current))
                            .max_height(body)
                            .auto_shrink([false, false])
                            .show(ui, |ui| self.settings_page(ui, current, &mut draft));
                    });
                });
                ctx.data_mut(|d| d.insert_temp(page_id, current));
                ui.add_space(S2);
                ui.separator();
                let pending = pages::has_pending(&draft, &self.preferences);
                pages::fixed_width(ui, |ui| {
                    ui.horizontal(|ui| {
                        if pending {
                            let (dot, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter()
                                .circle_filled(dot.center(), 3.5, colors().accent);
                            ui.label(RichText::new("Unsaved changes").color(colors().accent));
                        }
                        pages::trailing(ui, egui::Id::unique("settings_footer"), |ui| {
                            if ui
                                .add_enabled(pending, egui::Button::new("Apply"))
                                .on_hover_text("Save and keep Settings open")
                                .clicked()
                            {
                                action = 3;
                            }
                            if ui.add_enabled(pending, primary("Save")).clicked() {
                                action = 2;
                            }
                        });
                    })
                });
            });
            if action == 0 && response.should_close() {
                action = 1;
            }
            match action {
                1 => {}
                2 => self.save_settings(draft),
                3 => {
                    self.save_settings(draft.clone());
                    self.preferences_draft = Some(draft);
                }
                _ => self.preferences_draft = Some(draft),
            }
        }
        if self.about {
            let mut open = self.about;
            let mut folder = None;
            egui::Window::new("About PhotoSort")
                .open(&mut open)
                .resizable(false)
                .collapsible(false)
                .default_width(380.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        crate::ui::brand::app_logo(ui, 44.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("PhotoSort").font(semibold(18.0)));
                            ui.label(
                                RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                                    .small()
                                    .color(colors().muted),
                            );
                        });
                    });
                    ui.add_space(S3);
                    ui.label(RichText::new("Built with").font(medium(12.5)));
                    let backend = self
                        .runtime
                        .processing
                        .status()
                        .first()
                        .map_or("CPU".to_owned(), |s| s.backend.label().to_owned());
                    for (label, value) in [
                        ("Interface", "egui and wgpu".to_owned()),
                        ("AI models", format!("ONNX Runtime · {backend}")),
                        ("Images", "libvips".to_owned()),
                        ("Metadata", "Exiv2".to_owned()),
                        ("Typeface", "Inter".to_owned()),
                    ] {
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(96.0, 18.0),
                                egui::Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_width(96.0);
                                    ui.label(RichText::new(label).color(colors().muted));
                                },
                            );
                            ui.label(value);
                        });
                    }
                    ui.add_space(S3);
                    ui.horizontal_wrapped(|ui| {
                        let models = crate::core::models::resource_roots()
                            .into_iter()
                            .map(|root| root.join("models"))
                            .find(|path| path.is_dir());
                        if ui
                            .add_enabled(models.is_some(), egui::Button::new("Models folder"))
                            .clicked()
                        {
                            folder = models;
                        }
                        if ui.button("Crash reports").clicked() {
                            let path = crate::core::crash::directory();
                            let _ = std::fs::create_dir_all(&path);
                            folder = Some(path);
                        }
                        if let Some(repository) = option_env!("PHOTOSORT_RELEASE_REPOSITORY")
                            && ui.button("Project page").clicked()
                        {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                                "https://github.com/{repository}"
                            )));
                        }
                    });
                    ui.add_space(S2);
                    ui.label(
                        RichText::new("Apache-2.0 license. Fonts: SIL Open Font License 1.1.")
                            .small()
                            .color(colors().faint),
                    );
                });
            self.about = open;
            if let Some(path) = folder
                && let Ok(request) = crate::core::desktop::Request::for_path(
                    &path,
                    crate::core::desktop::Action::OpenFolder,
                )
            {
                self.dispatch_desktop(request);
            }
        }
    }
}
#[cfg(test)]
#[path = "preferences/tests.rs"]
mod tests;
