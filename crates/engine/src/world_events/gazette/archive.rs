//! Gazette persistence, archive reads, current preview and firm report hook.

use super::super::calendar::world_week_number;
use super::super::news::{ArticleDraft, format_usd, sanitize_plain};
use super::super::state::{GazetteIssue, MAX_GAZETTE_ISSUES};
use crate::progression::time::week_index;
use crate::world::World;

impl World {
    /// Generates and persists the Gazette issue for `reported_week` if not
    /// already archived; applies Featured provenance hooks. Returns the issue
    /// when newly persisted, `None` when an issue already exists.
    pub fn generate_gazette_for_week(
        &mut self,
        reported_week: u64,
        now_ms: i64,
    ) -> Option<GazetteIssue> {
        let issue_number = world_week_number(&self.world_events, reported_week);
        if self.world_events.gazette_issues.iter().any(|issue| {
            issue.issue_number == issue_number && issue.reported_week_index == reported_week
        }) {
            return None;
        }
        let mut issue = self.build_gazette_issue(reported_week, now_ms);
        let note = format!(
            "Featured in The Vault Gazette issue #{} (week {}).",
            issue.issue_number, issue.issue_number
        );
        let mut featured = Vec::new();
        for instance_id in issue.featured_items.clone() {
            if self
                .mark_instance_featured(&instance_id, &note)
                .unwrap_or(false)
            {
                featured.push(instance_id);
            }
        }
        issue.featured_items = featured;
        self.world_events.gazette_issues.push(issue.clone());
        self.world_events
            .gazette_issues
            .sort_by_key(|stored| stored.issue_number);
        if self.world_events.gazette_issues.len() > MAX_GAZETTE_ISSUES {
            let overflow = self.world_events.gazette_issues.len() - MAX_GAZETTE_ISSUES;
            self.world_events.gazette_issues.drain(0..overflow);
        }
        let headline = format!(
            "The Vault Gazette issue #{}: {}",
            issue.issue_number, issue.cover_headline
        );
        let draft = ArticleDraft {
            category: "updates".to_string(),
            channel: "gazette".to_string(),
            section: Some("cover".to_string()),
            headline,
            lead: issue.cover_lead.clone(),
            body: issue.cover_body.clone(),
            author_desk: "desk_vault".to_string(),
            related_skus: issue.cover_sku.iter().cloned().collect(),
            featured_items: issue.featured_items.clone(),
            ..ArticleDraft::default()
        };
        let mut article = self.insert_news_article(draft, now_ms);
        article.gazette_issue = Some(issue.issue_number);
        if let Some(stored_article) = self
            .world_events
            .articles
            .iter_mut()
            .find(|entry| entry.id == article.id)
        {
            stored_article.gazette_issue = Some(issue.issue_number);
        }
        if let Some(stored_issue) = self
            .world_events
            .gazette_issues
            .iter_mut()
            .find(|stored| stored.issue_number == issue.issue_number)
        {
            stored_issue.articles.push(article);
        }
        self.revision = self.revision.saturating_add(1);
        Some(issue)
    }

    /// Returns a persisted issue or computes the current week's issue purely
    /// when it has not been archived yet.
    #[must_use]
    pub fn gazette_issue_for_read(&self, issue_number: u64, now_ms: i64) -> Option<GazetteIssue> {
        if let Some(issue) = self
            .world_events
            .gazette_issues
            .iter()
            .find(|issue| issue.issue_number == issue_number)
        {
            return Some(issue.clone());
        }
        let current_week = week_index(now_ms);
        let current_number = world_week_number(&self.world_events, current_week);
        if issue_number == current_number {
            return Some(self.build_gazette_issue(current_week, now_ms));
        }
        None
    }

    /// Archived Gazette issues newest first.
    #[must_use]
    pub fn gazette_archive(&self) -> Vec<GazetteIssue> {
        let mut issues = self.world_events.gazette_issues.clone();
        issues.sort_by_key(|issue| std::cmp::Reverse(issue.issue_number));
        issues
    }

    /// Current week's on-demand Gazette preview (pure).
    #[must_use]
    pub fn current_gazette_preview(&self, now_ms: i64) -> GazetteIssue {
        let current_week = week_index(now_ms);
        self.build_gazette_issue(current_week, now_ms)
    }

    /// Article / wire helper used by tests and bot hooks: submits a firm report
    /// for the current week so it appears in the next Gazette's Firm Reports.
    pub fn submit_firm_report(
        &mut self,
        input: super::super::state::FirmReportInput,
        now_ms: i64,
    ) -> bool {
        let Some(firm) = self.leagues.content.firm(&input.firm_id).cloned() else {
            return false;
        };
        let serial = self.world_events.next_report_serial;
        self.world_events.next_report_serial = serial.saturating_add(1);
        let week = week_index(now_ms);
        let title = if input.title.trim().is_empty() {
            format!("{} weekly report", firm.name)
        } else {
            sanitize_plain(&input.title)
        };
        let body = if input.body.trim().is_empty() {
            format!(
                "{} reported net worth change of {} this week. Strategy: {}. Outlook: {}.",
                firm.name,
                format_usd(input.net_worth_change_cents),
                input.strategy,
                input.outlook
            )
        } else {
            sanitize_plain(&input.body)
        };
        self.world_events
            .firm_reports
            .push(super::super::state::FirmReportRecord {
                id: serial,
                firm_id: input.firm_id,
                firm_name: firm.name,
                week_index: week,
                title,
                body,
                net_worth_change_cents: input.net_worth_change_cents,
                realized_pnl_cents: input.realized_pnl_cents,
                unrealized_pnl_cents: input.unrealized_pnl_cents,
                top_positions: input.top_positions,
                largest_trades: input.largest_trades,
                strategy: input.strategy,
                outlook: input.outlook,
                submitted_at_ms: now_ms,
            });
        if self.world_events.firm_reports.len() > super::super::state::MAX_FIRM_REPORTS {
            let overflow =
                self.world_events.firm_reports.len() - super::super::state::MAX_FIRM_REPORTS;
            self.world_events.firm_reports.drain(0..overflow);
        }
        self.revision = self.revision.saturating_add(1);
        true
    }
}
