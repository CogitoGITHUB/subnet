//! A report: the findings collected for one file, their rendered text, and
//! the count and exit code a command answers with.
//!
//! A finding is turned into an error record here, and the error record alone
//! turns it into a line.

use std::fmt;

/// A finding collected from a document, in tree order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub who: String,
    pub kind: String,
    pub what: String,
    pub what_to_do: String,
    pub line: usize,
    pub column: usize,
}

/// The error record a finding is rendered through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Err {
    pub who: String,
    pub place: String,
    pub message: String,
}

impl Err {
    pub fn new(
        who: impl Into<String>,
        place: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            who: who.into(),
            place: place.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Err {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.who, self.place, self.message)
    }
}

/// Render error records, one line each.
pub fn render_err_list(errors: &[Err]) -> String {
    errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// A report document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub file: String,
    pub findings: Vec<Finding>,
    pub count: usize,
    pub exit_code: i32,
}

/// Build a report for `file` from its collected `findings`.
pub fn build_report(file: impl Into<String>, findings: Vec<Finding>) -> Report {
    let count = findings.len();
    let exit_code = if findings.is_empty() { 0 } else { 1 };

    Report {
        file: file.into(),
        findings,
        count,
        exit_code,
    }
}

/// Render the findings, one line each. A report with nothing to say is the
/// empty string.
pub fn report_text(report: &Report) -> String {
    let errors: Vec<Err> = report_findings(report)
        .iter()
        .map(finding_error)
        .collect();

    render_err_list(&errors)
}

/// How many findings the report holds.
pub fn report_count(report: &Report) -> usize {
    report.count
}

/// The status a command leaves behind: 0 when there was nothing to report,
/// 1 when there was.
pub fn report_exit_code(report: &Report) -> i32 {
    report.exit_code
}

/// Turn a finding into the error record that renders it.
pub fn finding_error(finding: &Finding) -> Err {
    Err::new(
        finding.who.clone(),
        finding_place(finding),
        format!(
            "{}: {}; what to do: {}",
            finding.kind, finding.what, finding.what_to_do
        ),
    )
}

/// Where the finding is, in words: the 1-based line, and the column when one
/// could be counted. An uncounted column reads `unknown`.
pub fn finding_place(finding: &Finding) -> String {
    let column = if finding.column == 0 {
        "unknown".to_string()
    } else {
        finding.column.to_string()
    };

    format!("line {}, column {}", finding.line, column)
}

/// The findings held by the report, in tree order.
pub fn report_findings(report: &Report) -> &[Finding] {
    &report.findings
}
