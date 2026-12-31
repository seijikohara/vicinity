//! The conclusions from the measurements, and the numbers of each server.

use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    px, relative,
};
use vicinity_core::diagnosis::{
    Diagnosis, Evidence, Finding, Health, Measurements, Severity, Stage, Target, milliseconds,
    percent,
};

use super::{DiagnosisPage, route::health_icon};
use crate::{
    assets::IconName,
    format,
    theme::{BODY, CAPTION, health_color, tabular},
    ui::elements::{caption, quiet_icon, section, tab_stop},
};

/// The width of the table with the numbers behind a conclusion.
const EVIDENCE_WIDTH: f32 = 264.;
/// The widest line of a text.
const TEXT_WIDTH: f32 = 560.;
/// The width of a column with numbers.
const NUMBER_WIDTH: f32 = 88.;
const ROW_HEIGHT: f32 = 28.;

const fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Notice => "Notice",
        Severity::Warning => "Warning",
        Severity::Problem => "Problem",
    }
}

/// Returns the state whose color and symbol a conclusion uses.
const fn health(severity: Severity) -> Health {
    match severity {
        Severity::Notice => Health::Unknown,
        Severity::Warning => Health::Impaired,
        Severity::Problem => Health::Failed,
    }
}

/// Shows the conclusions. Only the first one is open at the beginning.
pub(super) fn render(
    page: &DiagnosisPage,
    diagnosis: &Diagnosis,
    cx: &mut Context<DiagnosisPage>,
) -> Div {
    let content = v_flex().gap_2();
    if diagnosis.findings.is_empty() {
        let is_measured = diagnosis
            .stages
            .iter()
            .any(|part| part.stage == Stage::Internet && part.health == Health::Good);
        return content.child(render_no_problem(is_measured, cx));
    }
    let findings = diagnosis
        .findings
        .iter()
        .enumerate()
        .map(|(index, finding)| {
            let is_open = page
                .open_findings
                .get(&finding.title)
                .copied()
                .unwrap_or(index == 0);
            render_finding(finding, is_open, cx)
        });
    let findings: Vec<_> = findings.collect();
    content.child(section("Findings")).children(findings)
}

fn render_no_problem(is_measured: bool, cx: &App) -> Div {
    let (health, title, explanation) = if is_measured {
        (
            Health::Good,
            "No problem found",
            "Vicinity measures each part between this Mac and the Internet: the radio signal, \
             the router, the name servers, your provider, and known servers on the Internet. \
             The conclusions use the results of the latest minutes.",
        )
    } else {
        (
            Health::Unknown,
            "Collecting the first results",
            "Vicinity needs a few seconds before it can judge your connection.",
        )
    };
    h_flex()
        .items_start()
        .gap_3()
        .child(
            Icon::new(health_icon(health))
                .small()
                .mt_0p5()
                .text_color(health_color(health, cx)),
        )
        .child(
            v_flex()
                .gap_1()
                .child(section(title))
                .child(paragraph(explanation).text_color(cx.theme().muted_foreground)),
        )
}

pub(super) fn paragraph(text: impl Into<SharedString>) -> Div {
    div()
        .max_w(px(TEXT_WIDTH))
        .text_size(BODY)
        .line_height(relative(1.5))
        .child(text.into())
}

fn render_finding(
    finding: &Finding,
    is_open: bool,
    cx: &mut Context<DiagnosisPage>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let health = health(finding.severity);
    let color = health_color(health, cx);
    let title: SharedString = finding.title.clone().into();
    let severity = severity_name(finding.severity);
    let chevron = if is_open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    };
    let header = tab_stop(h_flex().id(title.clone()).test_support(), cx)
        .role(Role::Button)
        .aria_label(format!("{severity}: {title}"))
        .aria_expanded(is_open)
        .min_h(px(36.))
        .px_3()
        .gap_2p5()
        .rounded(theme.radius)
        .cursor_default()
        .hover(|this| this.bg(theme.list_hover))
        .active(|this| this.bg(theme.list_active))
        .child(Icon::new(health_icon(health)).small().text_color(color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(BODY)
                .font_medium()
                .child(title.clone()),
        )
        .child(div().text_size(CAPTION).text_color(color).child(severity))
        .child(quiet_icon(chevron, cx))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.open_findings.insert(title.to_string(), !is_open);
            cx.notify();
        }));
    v_flex()
        .border_1()
        .border_color(theme.border)
        .rounded(theme.radius_lg)
        .p_px()
        .child(header)
        .when(is_open, |this| this.child(render_details(finding, cx)))
}

fn render_details(finding: &Finding, cx: &App) -> Div {
    let steps = finding.remedies.iter().zip(1..).map(|(remedy, number)| {
        h_flex()
            .items_start()
            .gap_2()
            .child(
                paragraph(format!("{number}."))
                    .flex_none()
                    .w_4()
                    .font_features(tabular())
                    .text_color(cx.theme().muted_foreground),
            )
            .child(paragraph(remedy.clone()).flex_1().min_w_0())
    });
    h_flex()
        .items_start()
        .gap_6()
        // The text starts below the title.
        .pl(px(39.))
        .pr_3()
        .pt_1()
        .pb_3()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(paragraph(finding.explanation.clone()))
                .when(!finding.remedies.is_empty(), |this| {
                    this.child(
                        v_flex()
                            .gap_1()
                            .child(div().text_size(BODY).font_medium().child("What you can do"))
                            .children(steps),
                    )
                }),
        )
        .when(!finding.evidence.is_empty(), |this| {
            this.child(render_evidence(&finding.evidence, cx))
        })
}

pub(super) fn render_evidence(evidence: &[Evidence], cx: &App) -> Div {
    let theme = cx.theme();
    let rows = evidence.iter().enumerate().map(|(index, evidence)| {
        h_flex()
            .min_h(px(ROW_HEIGHT))
            .justify_between()
            .gap_3()
            .px_3()
            .when(index > 0, |this| {
                this.border_t_1().border_color(theme.border)
            })
            .child(caption(evidence.label.clone(), cx).min_w_0())
            .child(
                div()
                    .flex_none()
                    .text_size(CAPTION)
                    .font_features(tabular())
                    .child(evidence.value.clone()),
            )
    });
    v_flex()
        .flex_none()
        .w(px(EVIDENCE_WIDTH))
        .rounded(theme.radius)
        .bg(theme.group_box)
        .children(rows)
}

/// Shows the numbers of each server that a user can hide.
pub(super) fn render_servers(
    page: &DiagnosisPage,
    measurements: &Measurements,
    cx: &mut Context<DiagnosisPage>,
) -> Option<impl IntoElement + use<>> {
    let groups = [
        ("Name server", &measurements.name_servers),
        ("Internet", &measurements.internet),
        ("Internet, IPv6", &measurements.internet_ipv6),
    ];
    let servers: Vec<(&str, &Target)> = groups
        .into_iter()
        .flat_map(|(kind, targets)| targets.iter().map(move |target| (kind, target)))
        .collect();
    if servers.is_empty() {
        return None;
    }
    let is_open = page.shows_servers;
    let chevron = if is_open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    };
    let theme = cx.theme();
    let header = tab_stop(h_flex().id("servers").test_support(), cx)
        .role(Role::Button)
        .aria_label("Measured servers")
        .aria_expanded(is_open)
        .h(px(ROW_HEIGHT))
        // The arrow is at the left edge of the page, like the text above.
        .ml(px(-5.))
        .px_1()
        .gap_1p5()
        .rounded(theme.radius)
        .cursor_default()
        .hover(|this| this.bg(theme.list_hover))
        .active(|this| this.bg(theme.list_active))
        .child(quiet_icon(chevron, cx))
        .child(section("Measured servers"))
        .child(caption(format::digits(servers.len()), cx).font_features(tabular()))
        .on_click(cx.listener(|this, _, _, cx| {
            this.shows_servers = !this.shows_servers;
            cx.notify();
        }));
    Some(
        v_flex()
            .items_start()
            .gap_1()
            .child(header)
            .when(is_open, |this| {
                this.child(
                    v_flex().w_full().child(render_server_names(cx)).children(
                        servers
                            .iter()
                            .map(|(kind, target)| render_server(kind, target, cx)),
                    ),
                )
            }),
    )
}

fn server_row(cells: [AnyElement; 2], numbers: [SharedString; 4]) -> Div {
    let [kind, address] = cells;
    h_flex()
        .h(px(ROW_HEIGHT))
        .gap_3()
        .text_size(BODY)
        .font_features(tabular())
        .child(div().flex_none().w(px(120.)).truncate().child(kind))
        .child(div().flex_1().min_w_0().truncate().child(address))
        .children(numbers.map(|number| {
            div()
                .flex_none()
                .w(px(NUMBER_WIDTH))
                .text_right()
                .child(number)
        }))
}

fn render_server_names(cx: &App) -> Div {
    server_row(
        ["Kind".into_any_element(), "Address".into_any_element()],
        ["Time", "Highest", "Jitter", "Lost"].map(Into::into),
    )
    .text_size(CAPTION)
    .text_color(cx.theme().muted_foreground)
}

fn render_server(kind: &'static str, target: &Target, cx: &App) -> Div {
    let statistics = &target.statistics;
    let time = |time: Option<_>| -> SharedString {
        time.map_or("–".into(), |time| milliseconds(time).into())
    };
    server_row(
        [
            kind.into_any_element(),
            target.address.to_string().into_any_element(),
        ],
        [
            time(statistics.median),
            time(statistics.highest),
            time(statistics.jitter),
            percent(statistics.loss()).into(),
        ],
    )
    .border_t_1()
    .border_color(cx.theme().border)
}
