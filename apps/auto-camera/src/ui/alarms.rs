//! The status bar's alarms: the persistent list of what is wrong on air
//! (spec M14), each with an acknowledge control.
//!
//! The list is the console's [`Alarms`] model, which reads every frame's
//! snapshot ([`ac_engine::alarms`] has the raise and clear rules of each
//! alarm). Unlike the notice beside it ([`super::notices`]), which says
//! once what just happened and goes after a few seconds, an alarm stays
//! listed for as long as its cause lasts: a black or frozen program, the
//! program on a lost subject, encoder drops, a failed output, a stream
//! reconnecting, stalled or down, a recording without audio, program audio
//! not heard for its rate. Those conditions raise no notice; everything
//! else keeps the notice's path.
//!
//! Each alarm is a row above the status line, oldest first: the time it
//! was raised (master-clock media time, as `m:ss`) and what is wrong, in
//! red on a dark red band with an Acknowledge button while nobody has
//! acknowledged it, dimmed on a neutral band once someone has. Acknowledging marks it as seen without hiding it: it
//! stays listed until its cause clears, and a cause that comes back raises
//! a new alarm. The alarms are the window's own: acknowledging tells the
//! engine nothing.
//!
//! A warning ([`AlarmSeverity::Warning`]: something is degraded, nothing is
//! lost yet, such as a slow detector) is a row of the same list that reads
//! "NOTE" in amber on a dark amber band, so red keeps meaning that the
//! program or the output needs the operator now.
//!
//! Every Acknowledge button carries the alarm's message in its accessible
//! name ([`acknowledge_label`]), so a screen reader, and the window tests,
//! can tell them apart.

use ac_engine::{Alarm, AlarmCause, AlarmSeverity, Alarms};
use eframe::egui::{self, Color32, RichText, Ui};

use super::text::clock;

/// Red, for an alarm nobody has acknowledged yet.
const ALARM_RED: Color32 = super::theme::RED_TEXT;

/// The background of an alarm not yet acknowledged: a dark red band, so
/// an alarm stands out from the status line under it.
const ALARM_FILL: Color32 = Color32::from_rgb(64, 20, 22);

/// Amber, for a warning nobody has acknowledged yet.
const WARNING_AMBER: Color32 = super::theme::AMBER;

/// The background of a warning not yet acknowledged: a dark amber band.
const WARNING_FILL: Color32 = Color32::from_rgb(58, 40, 8);

/// Hover text of the Acknowledge button.
const ACKNOWLEDGE_HOVER: &str = "Mark as seen: it stays listed, dimmed, until its cause clears";

/// An alarm's row: "ALARM 0:12 · program has been black for over 2 s",
/// with "(acknowledged)" once it is. A warning's row starts with "NOTE".
pub fn alarm_line(alarm: &Alarm) -> String {
    let word = match alarm.cause.severity() {
        AlarmSeverity::Alarm => "ALARM",
        AlarmSeverity::Warning => "NOTE",
    };
    let mut line = format!("{word} {} · {}", clock(alarm.raised_at), alarm.message);
    if alarm.acknowledged {
        line.push_str(" (acknowledged)");
    }
    line
}

/// The accessible name of an alarm's Acknowledge button.
pub fn acknowledge_label(alarm: &Alarm) -> String {
    format!("Acknowledge: {}", alarm.message)
}

/// Draws the active alarms of `alarms`, one row each, and returns the
/// causes whose Acknowledge button was clicked on this frame.
pub fn show(ui: &mut Ui, alarms: &Alarms) -> Vec<AlarmCause> {
    let mut acknowledged = Vec::new();
    for alarm in alarms.active() {
        let (text, band) = match alarm.cause.severity() {
            AlarmSeverity::Alarm => (ALARM_RED, ALARM_FILL),
            AlarmSeverity::Warning => (WARNING_AMBER, WARNING_FILL),
        };
        let fill = if alarm.acknowledged {
            super::theme::SURFACE
        } else {
            band
        };
        let frame = egui::Frame::new()
            .fill(fill)
            .corner_radius(egui::CornerRadius::same(super::theme::RADIUS))
            .inner_margin(egui::Margin::symmetric(8, 3));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let line = alarm_line(alarm);
                if alarm.acknowledged {
                    ui.label(RichText::new(line).weak());
                    return;
                }
                ui.label(RichText::new(line).strong().color(text));
                let button = ui
                    .small_button("Acknowledge")
                    .on_hover_text(ACKNOWLEDGE_HOVER);
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        acknowledge_label(alarm),
                    )
                });
                if button.clicked() {
                    acknowledged.push(alarm.cause.clone());
                }
            });
        });
    }
    acknowledged
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// An alarm about the output, raised at `secs`.
    fn failed(secs: u64, acknowledged: bool) -> Alarm {
        Alarm {
            cause: AlarmCause::OutputFailed,
            raised_at: Duration::from_secs(secs),
            message: "output failed: ffmpeg exited".into(),
            acknowledged,
        }
    }

    #[test]
    fn a_row_says_when_and_what_and_whether_it_was_acknowledged() {
        assert_eq!(
            alarm_line(&failed(72, false)),
            "ALARM 1:12 · output failed: ffmpeg exited"
        );
        assert_eq!(
            alarm_line(&failed(3725, true)),
            "ALARM 1:02:05 · output failed: ffmpeg exited (acknowledged)"
        );
        assert_eq!(
            acknowledge_label(&failed(0, false)),
            "Acknowledge: output failed: ffmpeg exited"
        );
    }

    #[test]
    fn a_warning_reads_as_a_note_not_an_alarm() {
        let slow = Alarm {
            cause: AlarmCause::DetectorSlow(ac_core::SourceId("cam-1".into())),
            raised_at: Duration::from_secs(9),
            message: "The detector is slow".into(),
            acknowledged: false,
        };
        assert_eq!(alarm_line(&slow), "NOTE 0:09 · The detector is slow");
    }

    #[test]
    fn no_alarms_draw_nothing_and_acknowledge_nothing() {
        let ctx = egui::Context::default();
        let alarms = Alarms::new();
        let mut clicked = Vec::new();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            clicked = show(ui, &alarms);
        });
        assert!(clicked.is_empty());
    }
}
