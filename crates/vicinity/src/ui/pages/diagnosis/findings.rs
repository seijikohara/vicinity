//! The conclusions from the measurements, and the numbers of each server.

use gpui_kit::{
    App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Rems, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _,
    component::{
        ActiveTheme as _, Icon, Sizable as _, StyledExt as _,
        alert::Alert,
        description_list::{DescriptionItem, DescriptionList},
        h_flex,
        table::{Table, TableBody, TableCell, TableHead, TableHeader, TableRow},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, relative, rems, text,
};
use vicinity_core::diagnosis::{
    Diagnosis, Evidence, Finding, Health, Measurements, Severity, Stage, Target, milliseconds,
    percent,
};

use super::{DiagnosisPage, route::health_icon};
use crate::{
    format,
    theme::{BODY, CAPTION, health_color, tabular},
    ui::elements::{button_caption, disclosure, readable, section},
};

/// The name of the table with the numbers of each server.
const SERVERS: &str = "Measured servers";
/// The width of the table with the numbers behind a conclusion.
const EVIDENCE_WIDTH: Rems = rems(18.);
/// The widest line of a text.
const TEXT_WIDTH: f32 = 560.;
/// The share of the names in the table.
const EVIDENCE_LABEL_SHARE: f32 = 0.5;
/// The width of the column with the kinds of the servers.
const KIND_WIDTH: f32 = 128.;
/// The width of a column with numbers.
const NUMBER_WIDTH: f32 = 88.;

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

fn render_no_problem(is_measured: bool, cx: &App) -> Alert {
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
    Alert::new("no-problem", explanation)
        .icon(Icon::new(health_icon(health)).text_color(health_color(health, cx)))
        .title(title)
        .text_size(BODY)
}

/// Shows a text. The place of the call identifies the text, as in [`readable`].
#[track_caller]
pub(super) fn paragraph(text: impl Into<SharedString>) -> Div {
    paragraph_style().child(readable(text))
}

fn paragraph_style() -> Div {
    div()
        .max_w(px(TEXT_WIDTH))
        .text_size(BODY)
        .line_height(relative(1.5))
}

fn render_finding(
    finding: &Finding,
    is_open: bool,
    cx: &mut Context<DiagnosisPage>,
) -> impl IntoElement + use<> {
    let health = health(finding.severity);
    let color = health_color(health, cx);
    let title: SharedString = finding.title.clone().into();
    let severity = severity_name(finding.severity);
    let header = h_flex()
        .w_full()
        .gap_2()
        .child(Icon::new(health_icon(health)).small().text_color(color))
        .child(div().flex_1().min_w_0().child(title.clone()))
        .child(
            div()
                .flex_none()
                .text_size(CAPTION)
                .text_color(color)
                .child(severity),
        );
    let page = cx.entity();
    disclosure(
        title.clone(),
        format!("{severity}: {title}"),
        header,
        render_details(finding, cx),
        is_open,
        move |is_open, _, cx| {
            page.update(cx, |page, cx| {
                page.open_findings.insert(title.to_string(), is_open);
                cx.notify();
            });
        },
    )
}

fn render_details(finding: &Finding, cx: &App) -> Div {
    let steps = finding.remedies.iter().zip(1_usize..);
    let steps = steps.map(|(remedy, number)| {
        let position = format!("{number}.");
        h_flex()
            .id(("step", number))
            .role(Role::ListItem)
            .aria_label(format!("{position} {remedy}"))
            .items_start()
            .gap_2()
            .child(
                paragraph_style()
                    .child(position)
                    .flex_none()
                    .w_4()
                    .font_features(tabular())
                    .text_color(cx.theme().muted_foreground),
            )
            .child(paragraph_style().child(remedy.clone()).flex_1().min_w_0())
    });
    h_flex()
        .items_start()
        .gap_6()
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
                            .child(
                                div()
                                    .text_size(BODY)
                                    .font_medium()
                                    .child(text!("What you can do")),
                            )
                            .children(steps),
                    )
                }),
        )
        .when(!finding.evidence.is_empty(), |this| {
            this.child(render_evidence(&finding.evidence))
        })
}

pub(super) fn render_evidence(evidence: &[Evidence]) -> Div {
    let rows = evidence.iter().enumerate().map(|(index, evidence)| {
        let text = |text| div().text_size(CAPTION).child(text);
        let name = text!(id = ("evidence-name", index), evidence.label.clone());
        let value = text!(id = ("evidence", index), evidence.value.clone());
        DescriptionItem::new(text(name).into_any_element())
            .value(text(value).font_features(tabular()).into_any_element())
    });
    div().flex_none().w(EVIDENCE_WIDTH).child(
        DescriptionList::new()
            .columns(1)
            .label_width(relative(EVIDENCE_LABEL_SHARE))
            .children(rows),
    )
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
    let servers: Vec<(&'static str, &Target)> = groups
        .into_iter()
        .flat_map(|(kind, targets)| targets.iter().map(move |target| (kind, target)))
        .collect();
    if servers.is_empty() {
        return None;
    }
    let count = format::digits(servers.len());
    let label = format!("{SERVERS}, {count}");
    let header = h_flex()
        .gap_2()
        .child(SERVERS)
        .child(button_caption(count, cx).font_features(tabular()));
    let page_entity = cx.entity();
    Some(disclosure(
        "servers",
        label,
        header,
        render_server_table(&servers),
        page.shows_servers,
        move |is_open, _, cx| {
            page_entity.update(cx, |page, cx| {
                page.shows_servers = is_open;
                cx.notify();
            });
        },
    ))
}

fn render_server_table(servers: &[(&'static str, &Target)]) -> Table {
    let head = |name: &'static str| TableHead::new().text_size(CAPTION).child(text!(name));
    let number_head = |name| head(name).w(px(NUMBER_WIDTH)).text_right();
    let names = TableRow::new()
        .child(head("Kind").w(px(KIND_WIDTH)))
        .child(head("Address"))
        .children(["Time", "Highest", "Jitter", "Lost"].map(number_head));
    let rows = servers.iter().map(|(kind, target)| {
        let statistics = &target.statistics;
        let time = |time: Option<_>| time.map_or_else(|| "–".to_owned(), milliseconds);
        let numbers = [
            time(statistics.median),
            time(statistics.highest),
            time(statistics.jitter),
            percent(statistics.loss()),
        ];
        TableRow::new()
            .child(TableCell::new().w(px(KIND_WIDTH)).child(text!(*kind)))
            .child(TableCell::new().child(text!(target.address.to_string())))
            .children(numbers.map(|number| {
                TableCell::new()
                    .w(px(NUMBER_WIDTH))
                    .text_right()
                    .child(text!(number))
            }))
    });
    Table::new()
        .small()
        .accessibility_label(SERVERS)
        .text_size(BODY)
        .font_features(tabular())
        .child(TableHeader::new().child(names))
        .child(TableBody::new().children(rows))
}
