use lupa_case::{Demo, Plane};
use lupa_desktop_review::{Appointment, Decision, Record, ReviewUpdate, SavedReview, Side};
use serde::{Deserialize, de::DeserializeOwned};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Event, HtmlElement, HtmlInputElement, HtmlSelectElement, Request, RequestInit, Response,
};

use crate::{CaseEntry, Shared, Workspace, enabled, get, hidden, on, text, window};

#[derive(Clone, Deserialize)]
pub struct PracticeChart {
    pub case_id: String,
    pub date: Option<String>,
    pub series: Option<String>,
}

pub fn desktop_token() -> Option<String> {
    js_sys::Reflect::get(window().as_ref(), &"lupaReviewToken".into())
        .ok()?
        .as_string()
}

pub struct Session {
    token: String,
    revision: String,
    expected: Option<Appointment>,
    matched: bool,
    saved: Option<SavedReview>,
    inspecting: Option<u8>,
    pending: bool,
    refreshing: bool,
    generation: u64,
    message: String,
}

impl Session {
    pub fn new(token: String) -> Self {
        Self {
            token,
            revision: String::new(),
            expected: None,
            matched: false,
            saved: None,
            inspecting: None,
            pending: false,
            refreshing: false,
            generation: 0,
            message: String::new(),
        }
    }

    pub fn select(&mut self, demo: &Demo, entry: &CaseEntry, revision: String) {
        self.clear("");
        self.revision = revision;
        let source = &demo.metadata.provenance;
        let practice = entry.practice_chart.as_ref();
        let appointment = Appointment {
            case_id: practice
                .map_or(&source.clinic_case_id, |chart| &chart.case_id)
                .trim()
                .into(),
            date: practice
                .and_then(|chart| chart.date.as_deref())
                .unwrap_or(&source.mri_date)
                .trim()
                .into(),
            series: practice
                .and_then(|chart| chart.series.as_deref())
                .unwrap_or(&source.series_uid)
                .trim()
                .into(),
        };
        self.expected = appointment.is_complete().then_some(appointment);
    }

    fn clear(&mut self, message: &str) {
        self.generation += 1;
        self.matched = false;
        self.saved = None;
        self.inspecting = None;
        self.pending = false;
        self.refreshing = false;
        self.message = message.into();
    }

    pub fn can_present(&self) -> bool {
        self.matched
            && !self.pending
            && self.inspecting.is_none()
            && self
                .saved
                .as_ref()
                .is_some_and(|review| matches!(review.record.decision, Decision::Approved { .. }))
    }

    pub fn can_show_outline(&self) -> bool {
        self.can_present() || (self.matched && self.inspecting.is_some() && !self.pending)
    }

    fn response_matches(&self, saved: &SavedReview) -> bool {
        Some(&saved.record.appointment) == self.expected.as_ref()
            && saved.case_revision == self.revision
    }

    fn status(&self) -> String {
        if self.pending {
            return "Saving contour decision…".into();
        }
        if self.inspecting.is_some() {
            return "3D held during contour review".into();
        }
        match &self.saved {
            Some(review) => match review.record.decision {
                Decision::Approved { side } => {
                    format!("{} · Approved by {}", side.label(), review.record.reviewer)
                }
                Decision::Rejected => format!("Contour rejected by {}", review.record.reviewer),
            },
            None => "Contour review required".into(),
        }
    }
}

#[derive(Clone)]
struct ReviewSource {
    path: String,
    token: String,
    generation: u64,
}

impl From<&Session> for ReviewSource {
    fn from(session: &Session) -> Self {
        Self {
            path: format!("/api/review/{}", session.revision),
            token: session.token.clone(),
            generation: session.generation,
        }
    }
}

impl ReviewSource {
    async fn request<T: DeserializeOwned>(
        &self,
        update: Option<ReviewUpdate>,
    ) -> Result<T, String> {
        let outcome = async {
            let options = RequestInit::new();
            if let Some(update) = update {
                options.set_method("PUT");
                options.set_body(&JsValue::from_str(&serde_json::to_string(&update).unwrap()));
            }
            let request = Request::new_with_str_and_init(&self.path, &options)?;
            request.headers().set("x-lupaframe-review", &self.token)?;
            request.headers().set("Content-Type", "application/json")?;
            let response = JsFuture::from(window().fetch_with_request(&request))
                .await?
                .dyn_into::<Response>()?;
            let body = JsFuture::from(response.text()?)
                .await?
                .as_string()
                .unwrap_or_default();
            Ok::<_, JsValue>((response.ok(), body))
        }
        .await;
        let (ok, body) = outcome.map_err(|_| "The local review store could not be reached.")?;
        if !ok {
            #[derive(Deserialize)]
            struct Error {
                message: String,
            }
            return Err(serde_json::from_str::<Error>(&body).map_or_else(
                |_| "The local review store could not complete the request.".into(),
                |error| error.message,
            ));
        }
        serde_json::from_str(&body)
            .map_err(|_| "The local review store returned an invalid record.".into())
    }
}

fn field(document: &web_sys::Document, id: &str) -> String {
    get::<HtmlInputElement>(document, id).value().trim().into()
}

fn selected_side(document: &web_sys::Document) -> Option<Side> {
    match get::<HtmlSelectElement>(document, "reviewed-side")
        .value()
        .as_str()
    {
        "Left" => Some(Side::Left),
        "Right" => Some(Side::Right),
        "Midline" => Some(Side::Midline),
        _ => None,
    }
}

impl Workspace {
    pub fn clear_appointment(&mut self, message: &str) {
        let session = &mut self.review;
        session.clear(message);
        self.set_playing(false);
        self.drag = None;
        self.print_section = None;
        for id in ["chart-case-id", "chart-date", "chart-series"] {
            get::<HtmlInputElement>(&self.document, id).set_value("");
        }
        self.sync_review();
    }

    pub fn review_allows_presentation(&self) -> bool {
        self.review.can_present()
    }

    pub fn sync_review(&self) {
        let session = &self.review;
        let document = &self.document;
        let loading = get::<HtmlSelectElement>(document, "case-list").disabled();
        let present = session.can_present();
        hidden(document, "appointment-panel", loading || session.matched);
        hidden(document, "appointment-form", session.expected.is_none());
        hidden(document, "workspace", loading || !session.matched);
        hidden(document, "review-actions", loading || !session.matched);
        hidden(document, "recheck-contour", !present);
        hidden(document, "guide-panel", !present);
        hidden(document, "section-tools", !present);
        hidden(document, "review-hold", present);
        hidden(
            document,
            "start-contour-review",
            session.inspecting.is_some() || session.pending,
        );
        hidden(
            document,
            "contour-review-form",
            session.inspecting.is_none(),
        );
        enabled(document, "match-appointment", !session.pending);
        enabled(document, "open-print", !loading && present);
        enabled(document, "finding-to-scan", session.can_show_outline());
        text(
            document,
            "finding-to-scan",
            if session.inspecting.is_some() {
                "Review bookmark"
            } else {
                "Finding → Scan"
            },
        );
        hidden(
            document,
            "finding-outline-control",
            !session.can_show_outline(),
        );
        get::<HtmlInputElement>(document, "show-finding").set_disabled(!session.can_show_outline());
        text(
            document,
            "appointment-hold",
            if !session.message.is_empty() {
                &session.message
            } else if session.expected.is_some() {
                "Enter the case ID, date and series from the chart to display the MRI."
            } else {
                "This prepared case needs a clinic case ID, MRI date and source series ID to match an appointment."
            },
        );
        let status = if session.matched {
            session.status()
        } else {
            "Appointment match required".into()
        };
        text(document, "contour-status", &status);
        text(
            document,
            "review-status",
            if session.inspecting.is_some() {
                "Compare the outline with the MRI in all three planes."
            } else if session.pending {
                "Saving contour decision…"
            } else {
                "3D is held until this contour is approved."
            },
        );
        self.set_model_controls();
        self.sync_review_planes();
    }

    pub fn inspect_visible_plane(&mut self) {
        let bit = 1 << self.plane.normal();
        if let Some(planes) = &mut self.review.inspecting
            && *planes & bit == 0
        {
            *planes |= bit;
            self.sync_review_planes();
        }
    }

    fn sync_review_planes(&self) {
        let Some(planes) = self.review.inspecting else {
            return;
        };
        let remaining = Plane::ALL
            .into_iter()
            .filter(|plane| planes & (1 << plane.normal()) == 0)
            .map(Plane::name)
            .collect::<Vec<_>>();
        let document = &self.document;
        let progress = if remaining.is_empty() {
            "All three planes displayed with the outline.".into()
        } else {
            format!(
                "Still to inspect with the outline: {}.",
                remaining.join(", ")
            )
        };
        text(document, "review-planes", &progress);
        enabled(
            document,
            "approve-contour",
            remaining.is_empty() && selected_side(document).is_some(),
        );
    }

    pub fn set_review_source(&self) {
        let session = &self.review;
        let document = &self.document;
        let source = &self.demo.metadata.provenance;
        let date = if source.mri_date.is_empty() {
            "MRI date unavailable".into()
        } else {
            format!("MRI {}", source.mri_date)
        };
        let id = session
            .expected
            .as_ref()
            .map_or(source.case_label.as_str(), |appointment| {
                &appointment.case_id
            });
        let contour = if source.finding_label.is_empty() {
            "Prepared finding mask"
        } else {
            &source.finding_label
        };
        text(
            document,
            "source-identity",
            &format!(
                "{id} · {date} · {} · {contour} · Revision {}",
                source.sequence,
                &session.revision[..12]
            ),
        );
        text(
            document,
            "data-contour-revision",
            &format!("{contour} · {}", session.revision),
        );
        hidden(document, "review-source-series", false);
        let series_id = if let Some(chart) = self
            .case
            .practice_chart
            .as_ref()
            .and_then(|chart| chart.series.as_deref())
        {
            format!("{chart} (simulated)")
        } else if source.series_uid.is_empty() {
            "Unavailable".into()
        } else {
            source.series_uid.clone()
        };
        text(document, "data-series-id", &series_id);
        hidden(document, "review-provenance", false);
        hidden(
            document,
            "practice-chart",
            self.case.practice_chart.is_none(),
        );
        get::<HtmlElement>(document, "practice-chart")
            .remove_attribute("open")
            .ok();
        if let Some(appointment) = &session.expected {
            text(document, "practice-case-id", &appointment.case_id);
            text(document, "practice-date", &appointment.date);
            text(document, "practice-series", &appointment.series);
            text(
                document,
                "practice-chart-note",
                if source.mri_date.is_empty() {
                    "This example uses a simulated date and series ID. The published MRI date is unavailable."
                } else {
                    "Use this simulated appointment for the bundled public case."
                },
            );
        }
    }

    fn start_contour_review(&mut self) {
        let session = &mut self.review;
        if !session.matched || session.pending {
            return;
        }
        session.inspecting = Some(0);
        self.set_playing(false);
        self.point = self.demo.metadata.finding;
        get::<HtmlInputElement>(&self.document, "show-finding").set_checked(true);
        get::<HtmlInputElement>(&self.document, "reviewer").set_value("");
        get::<HtmlSelectElement>(&self.document, "reviewed-side").set_value("");
        self.sync_review();
        self.sync_position();
        get::<HtmlInputElement>(&self.document, "reviewer")
            .focus()
            .ok();
    }
}

fn read_review(app: Shared, source: ReviewSource, matching: bool) {
    spawn_local(async move {
        let result = source.request::<Option<SavedReview>>(None).await;
        let mut app = app.borrow_mut();
        let session = &mut app.review;
        if source.generation != session.generation {
            return;
        }
        session.refreshing = false;
        match result {
            Ok(saved)
                if saved
                    .as_ref()
                    .is_none_or(|record| session.response_matches(record)) =>
            {
                if !matching && session.saved == saved {
                    return;
                }
                session.matched = true;
                session.pending = false;
                session.saved = saved;
                session.inspecting = None;
                session.message.clear();
                app.print_section = None;
                get::<web_sys::HtmlDialogElement>(&app.document, "print-dialog").close();
                app.sync_review();
                app.sync_position();
                if matching {
                    get::<HtmlElement>(&app.document, "scan-heading")
                        .focus()
                        .ok();
                }
            }
            Ok(_) => app.clear_appointment(
                "The saved decision belongs to a different appointment or case revision.",
            ),
            Err(message) => app.clear_appointment(&message),
        }
    });
}

fn save_review(app: &Shared, approve: bool) {
    let (source, update) = {
        let mut app = app.borrow_mut();
        let reviewer = field(&app.document, "reviewer");
        let side = selected_side(&app.document);
        let session = &mut app.review;
        let (Some(appointment), Some(planes)) = (&session.expected, session.inspecting) else {
            return;
        };
        if !session.matched || session.pending {
            return;
        }
        let decision = if approve {
            let Some(side) = side.filter(|_| planes == 0b111) else {
                return;
            };
            Decision::Approved { side }
        } else {
            Decision::Rejected
        };
        let record = Record {
            appointment: appointment.clone(),
            reviewer,
            decision,
        };
        if !record.is_valid() {
            text(&app.document, "review-status", "Enter the reviewer’s name.");
            get::<HtmlInputElement>(&app.document, "reviewer")
                .focus()
                .ok();
            return;
        }
        session.pending = true;
        session.inspecting = None;
        session.refreshing = false;
        session.generation += 1;
        let source = ReviewSource::from(&*session);
        let update = ReviewUpdate {
            previous_version: session.saved.as_ref().map(|record| record.version.clone()),
            record,
        };
        app.sync_review();
        app.sync_position();
        (source, update)
    };
    let app = app.clone();
    spawn_local(async move {
        let result = source.request::<SavedReview>(Some(update)).await;
        let mut app = app.borrow_mut();
        let session = &mut app.review;
        if source.generation != session.generation {
            return;
        }
        match result {
            Ok(record) if session.response_matches(&record) => {
                session.pending = false;
                session.saved = Some(record);
                app.sync_review();
                app.sync_position();
                let focus = if app.review_allows_presentation() {
                    "finding-to-scan"
                } else {
                    "start-contour-review"
                };
                get::<HtmlElement>(&app.document, focus).focus().ok();
            }
            Ok(_) => app.clear_appointment(
                "The saved decision belongs to a different appointment or case revision.",
            ),
            Err(message) => app.clear_appointment(&message),
        }
    });
}

pub fn listen(app: &Shared) {
    let document = app.borrow().document.clone();
    let match_app = app.clone();
    on(
        &get::<HtmlElement>(&document, "appointment-form"),
        "submit",
        move |event: Event| {
            event.prevent_default();
            let source = {
                let mut app = match_app.borrow_mut();
                let entered = Appointment {
                    case_id: field(&app.document, "chart-case-id"),
                    date: field(&app.document, "chart-date"),
                    series: field(&app.document, "chart-series"),
                };
                let session = &mut app.review;
                if session.pending {
                    return;
                }
                if session.expected.as_ref() != Some(&entered) {
                    session.message =
                        "Case, date or source series mismatch. Recheck the chart.".into();
                    app.sync_review();
                    return;
                }
                session.pending = true;
                session.message = "Checking the saved contour decision…".into();
                let source = ReviewSource::from(&*session);
                app.sync_review();
                source
            };
            read_review(match_app.clone(), source, true);
        },
    );
    crate::button(app, "recheck-appointment", |app| {
        app.clear_appointment("");
        app.plane = Plane::Axial;
        app.point = app.demo.metadata.finding;
        get::<HtmlInputElement>(&app.document, "chart-case-id")
            .focus()
            .ok();
    });
    for id in ["start-contour-review", "recheck-contour"] {
        crate::button(app, id, Workspace::start_contour_review);
    }
    crate::button(app, "cancel-contour-review", |app| {
        app.review.inspecting = None;
        app.sync_review();
        app.sync_position();
        let focus = if app.review_allows_presentation() {
            "recheck-contour"
        } else {
            "start-contour-review"
        };
        get::<HtmlElement>(&app.document, focus).focus().ok();
    });
    crate::app_event(app, "reviewed-side", "change", |app, _: Event| {
        app.sync_review_planes()
    });
    let approve_app = app.clone();
    on(
        &get::<HtmlElement>(&document, "contour-review-form"),
        "submit",
        move |event: Event| {
            event.prevent_default();
            save_review(&approve_app, true);
        },
    );
    let reject_app = app.clone();
    on(
        &get::<HtmlElement>(&document, "reject-contour"),
        "click",
        move |_: Event| save_review(&reject_app, false),
    );

    let refresh_app = app.clone();
    let refresh = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
        let source = {
            let mut app = refresh_app.borrow_mut();
            let session = &mut app.review;
            if !session.matched || session.pending || session.refreshing {
                return;
            }
            session.refreshing = true;
            ReviewSource::from(&*session)
        };
        read_review(refresh_app.clone(), source, false);
    });
    window()
        .set_interval_with_callback_and_timeout_and_arguments_0(
            refresh.as_ref().unchecked_ref(),
            1500,
        )
        .ok();
    window()
        .add_event_listener_with_callback("focus", refresh.as_ref().unchecked_ref())
        .ok();
    refresh.forget();
}
