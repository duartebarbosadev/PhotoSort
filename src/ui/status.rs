//! Status ownership is independent of the currently visible workflow.
use super::*;
use std::borrow::Cow;

impl PhotoSortApp {
    /// Shared work and filesystem recovery remain visible while changing steps.
    pub(super) fn set_status(&mut self, message: String) {
        self.status = message;
        self.status_scope = None;
    }
    /// Nothing to say: what is running or finished is already on screen.
    pub(super) fn clear_status(&mut self) {
        self.set_status(String::new());
    }
    /// The producer names its owner, including when it completes in the background.
    pub(super) fn set_workflow_status(&mut self, step: Step, message: String) {
        self.status = message;
        self.status_scope = Some((step, (step == Step::Organize).then_some(self.group_mode)));
    }
    pub(super) fn set_organize_status(&mut self, mode: GroupMode, message: String) {
        self.status = message;
        self.status_scope = Some((Step::Organize, Some(mode)));
    }
    pub(super) fn workflow_status(&self) -> Cow<'_, str> {
        // On the step that runs it, its card says all of this; elsewhere
        // the footer's group has what runs, and this what it does besides.
        let here = self.analysis_here();
        if let Some(note) = self.prep_note().filter(|_| !here) {
            return Cow::Owned(match note.step {
                Some(step) => format!("{} · {step}", note.headline),
                None => note.headline,
            });
        }
        let status = if self.status_scope.is_none_or(|(step, mode)| {
            self.step == step && mode.is_none_or(|mode| self.group_mode == mode)
        }) {
            self.status.as_str()
        } else if self.root.is_some() {
            // Another step's message: the count and the step are already on screen.
            ""
        } else {
            "Open a folder to begin"
        };
        // A pass without a count says what it does when nothing else is said.
        Cow::Borrowed(match self.analysis_phase().filter(|_| !here) {
            Some(phase) if status.is_empty() => phase,
            _ => status,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(temp: &tempfile::TempDir) -> PhotoSortApp {
        let mut app =
            PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
        app.root = Some(temp.path().into());
        app
    }
    #[test]
    fn one_unreadable_photo_is_reported_without_stopping_pick_best() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = app(&temp);
        app.media = vec![Media {
            id: MediaId(4),
            path: temp.path().join("broken.jpg"),
            kind: MediaKind::Photo,
            fingerprint: Fingerprint::default(),
        }];
        app.index.insert(MediaId(4), 0);
        app.analysis_run = Some(9);
        app.pick_run = Some(9);
        app.on_analysis_error(9, MediaId(4), "Cannot decode broken.jpg".into());
        assert_eq!((app.analysis_run, app.pick_run), (Some(9), Some(9)));
        assert!(app.error.is_none(), "no dialog per photo");
        assert!(app.status.contains("broken.jpg could not be analyzed"));
        app.finish_pick_analysis();
        assert!(app.status.contains("1 photo could not be analyzed"));
        // Nothing analyzable at all: stop once with the cause, not per photo.
        app.analysis_run = Some(11);
        app.pick_run = Some(11);
        app.analysis_failures.clear();
        app.analysis_successes = 0;
        for n in 0..5 {
            app.on_analysis_error(11, MediaId(4 + n), "Model file missing".into());
        }
        assert_eq!((app.analysis_run, app.pick_run), (None, None));
        assert!(
            app.error
                .as_deref()
                .is_some_and(|e| e.contains("Model file missing"))
        );
        app.error = None;
        // A late error from a superseded run is ignored.
        app.analysis_run = Some(10);
        app.analysis_failures.clear();
        app.on_analysis_error(9, MediaId(4), "stale".into());
        assert!(app.analysis_failures.is_empty());
        app.runtime.shutdown();
    }
    #[test]
    fn model_preparation_is_visible_only_while_the_shared_run_is_active() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = app(&temp);
        app.runtime
            .processing
            .preparing("dinov2", crate::core::processing::Backend::CoreMl);
        app.analysis_run = Some(42);
        assert!(
            app.workflow_status()
                .contains("Preparing the similarity model")
        );
        app.cancel_analysis();
        assert!(!app.workflow_status().contains("Preparing the similarity"));
        app.rotation_run = Some(43);
        app.runtime.processing.step(
            "dinov2",
            crate::core::processing::Backend::CoreMl,
            crate::core::processing::PrepStep::Checking,
        );
        assert!(
            app.workflow_status()
                .contains("Checking model files · 0:00")
        );
        // A 150 s compile is not photo work: the estimate leaves it out.
        app.progress = Some((4, 79));
        app.progress_started = Instant::now().checked_sub(Duration::from_secs(160));
        app.progress_prep = (Duration::from_secs(150), Some(Instant::now()));
        assert!(!app.progress_timing().unwrap().contains("left"));
        app.progress_prep.1 = None;
        assert!(app.progress_timing().unwrap().ends_with("about 4 min left"));
        app.runtime.processing.report(
            "dinov2",
            crate::core::processing::Backend::Cpu,
            "CPU fallback".into(),
        );
        assert!(!app.workflow_status().contains("Preparing the similarity"));
        assert_eq!(app.stats.decodes, 0);
        app.runtime.shutdown();
    }
    #[test]
    fn workflow_status_follows_all_step_transitions_without_changing_reviews_or_workers() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = app(&temp);
        app.decisions.insert(
            MediaId(77),
            Decision {
                rating: Some(4),
                ..Default::default()
            },
        );
        for from in Step::ALL {
            for to in Step::ALL {
                app.set_step(from);
                app.set_workflow_status(from, "Instructions belonging to the previous step".into());
                assert_eq!(
                    app.workflow_status(),
                    "Instructions belonging to the previous step"
                );
                app.set_step(to);
                assert_eq!(
                    app.workflow_status().contains("Instructions belonging"),
                    from == to
                );
                assert_eq!(app.decisions[&MediaId(77)].rating, Some(4));
                assert!(
                    app.requested.is_empty()
                        && app.analysis_run.is_none()
                        && app.rotation_run.is_none()
                );
                assert_eq!(app.stats.decodes, 0);
            }
        }
        app.runtime.shutdown();
    }
    #[test]
    fn asynchronous_review_completions_keep_their_origin_in_the_rendered_footer() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = app(&temp);
        app.step = Step::Cull;
        app.finish_pick_analysis();
        // An empty fixture: no groups and nothing to clean up, which the
        // steps' own empty states say.
        assert_eq!(app.status_scope, Some((Step::PickBest, None)));
        app.finish_delete_analysis();
        assert_eq!(app.status_scope, Some((Step::EasyDelete, None)));
        // A photo that could not be checked is the one thing it reports.
        app.analysis_failures
            .insert(MediaId(1), "Cannot decode".into());
        app.finish_rotation_detection();
        assert_eq!(app.status_scope, Some((Step::Rotation, None)));
        assert!(!app.workflow_status().contains("could not be analyzed"));
        let ctx = egui::Context::default();
        theme_install(&ctx);
        ctx.enable_accesskit();
        let output = ctx.run_test(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                ..Default::default()
            },
            |ui| app.footer(ui),
        );
        let tree = output.platform_output.accesskit_update.unwrap();
        assert_eq!(app.workflow_status(), "");
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| n.value().is_some_and(|v| v.contains("confirm choices")))
        );
        app.set_step(Step::Rotation);
        assert!(
            app.workflow_status()
                .contains("1 photo could not be analyzed")
        );
        app.runtime.shutdown();
    }
    #[test]
    fn shared_activity_recovery_and_organize_mode_status_keep_their_correct_scope() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = app(&temp);
        app.set_organize_status(GroupMode::Faces, "No faces found in these photos".into());
        app.step = Step::Organize;
        app.group_mode = GroupMode::Faces;
        assert_eq!(app.workflow_status(), "No faces found in these photos");
        app.set_group_mode(GroupMode::Current);
        assert!(!app.workflow_status().contains("No faces"));
        app.set_step(Step::Cull);
        app.set_organize_status(GroupMode::Mixed, "1 photo could not be analyzed".into());
        assert!(!app.workflow_status().contains("could not be analyzed"));
        for message in [
            "Discovered 12 items…",
            "Checking files and folders for Trash review…",
            "3 changes applied · unfinished changes kept for Retry",
        ] {
            app.set_status(message.into());
            for step in Step::ALL {
                app.set_step(step);
                assert_eq!(app.workflow_status(), message);
                assert!(app.status_scope.is_none());
            }
        }
        app.runtime.shutdown();
    }
}
