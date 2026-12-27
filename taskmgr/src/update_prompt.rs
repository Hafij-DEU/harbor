//! The pop-up that offers a new version of Reefora Tasks.

use super::*;
use update::{Release, Source};

pub fn source() -> Source {
    Source {
        repo: "Hafij-DEU/harbor",
        tag: "taskmgr-v",
        version: VERSION.to_owned(),
        state: config().join("harbor/taskmgr-update.json"),
    }
}

impl View {
    /// At start (once a day), or `asked` for in Settings.
    pub fn check_updates(self: &Rc<Self>, asked: bool) {
        let w = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let answer = gio::spawn_blocking(move || {
                if asked {
                    source().check()
                } else {
                    Ok(source().daily())
                }
            })
            .await;
            let (Some(v), Ok(answer)) = (w.upgrade(), answer) else {
                return;
            };
            match answer {
                Ok(Some(release)) => v.offer(release),
                Ok(None) if asked => v.say("Reefora Tasks is up to date"),
                Err(e) if asked => v.say(&format!("Could not check for a new version: {e}")),
                _ => {}
            }
        });
    }

    fn say(&self, text: &str) {
        self.toast
            .add_toast(adw::Toast::builder().title(text).use_markup(false).build())
    }

    fn offer(self: &Rc<Self>, release: Release) {
        let mut body = format!("You have {VERSION}.");
        for note in &release.notes {
            body += &format!("\n\n•  {note}")
        }
        let d = adw::AlertDialog::new(
            Some(&format!("Reefora Tasks {} is available", release.version)),
            Some(&body),
        );
        let can = release.installable();
        d.add_responses(&[
            ("skip", "Skip this version"),
            ("later", "Later"),
            ("update", if can { "Update" } else { "Open download page" }),
        ]);
        d.set_close_response("later");
        d.set_default_response(Some("update"));
        d.set_response_appearance("update", adw::ResponseAppearance::Suggested);
        let v = self.clone();
        d.connect_response(None, move |_, answer| match answer {
            "skip" => source().skip(&release.version),
            "update" if can => v.install_update(release.clone()),
            "update" => gtk::UriLauncher::new(&release.page).launch(
                Some(&v.win),
                gio::Cancellable::NONE,
                |_| {},
            ),
            _ => {}
        });
        d.present(Some(&self.win))
    }

    fn install_update(self: &Rc<Self>, release: Release) {
        self.say("Downloading the update…");
        let w = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || update::install(&release)).await;
            let Some(v) = w.upgrade() else {
                return;
            };
            match result {
                Ok(Ok(())) => {
                    let t = adw::Toast::builder()
                        .title("The update is installed")
                        .button_label("Restart")
                        .timeout(0)
                        .build();
                    let win = v.win.clone();
                    t.connect_button_clicked(move |_| {
                        update::restart("harbor-taskmgr");
                        if let Some(app) = win.application() {
                            app.quit()
                        }
                    });
                    v.toast.add_toast(t)
                }
                Ok(Err(e)) => v.say(&format!("Update failed: {e}")),
                Err(_) => v.say("Update failed"),
            }
        });
    }
}
