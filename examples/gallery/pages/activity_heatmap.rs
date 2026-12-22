use egpui::chart::{ChartCard, SegmentedControl};
use egpui::{ActivityHeatmap, HeatmapMode};
use gpui::{AnyView, App, Context, Window, div, prelude::*, px};

use super::chart_demo_data::{chart_days, chart_matrix};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| ActivityHeatmapPage {
        mode: HeatmapMode::Calendar,
    })
    .into()
}

struct ActivityHeatmapPage {
    mode: HeatmapMode,
}

impl Render for ActivityHeatmapPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hours = self.mode == HeatmapMode::Hours;
        // The modes are heatmaps of their own, as the demo's `key="cal"` and `key="hrs"`: each pops in when shown.
        let heatmap = match self.mode {
            HeatmapMode::Hours => ActivityHeatmap::new("activity-hrs")
                .mode(HeatmapMode::Hours)
                .matrix(chart_matrix())
                .unit("events")
                .color(gpui::rgb(0x6d7cff)),
            HeatmapMode::Month => ActivityHeatmap::new("activity-month")
                .mode(HeatmapMode::Month)
                .data(chart_days()),
            _ => ActivityHeatmap::new("activity-cal")
                .data(chart_days())
                .unit("contributions"),
        };
        div().w_full().max_w(px(896.)).child(
            ChartCard::new("Activity")
                .description(if hours {
                    "When your team is most active"
                } else {
                    "Daily contributions"
                })
                .actions(
                    SegmentedControl::new("heatmap-type", self.mode)
                        .option(HeatmapMode::Calendar, "Calendar")
                        .option(HeatmapMode::Month, "Month")
                        .option(HeatmapMode::Hours, "By hour")
                        .on_change(cx.listener(|this, mode: &HeatmapMode, _, cx| {
                            this.mode = *mode;
                            cx.notify();
                        })),
                )
                .child(heatmap),
        )
    }
}
