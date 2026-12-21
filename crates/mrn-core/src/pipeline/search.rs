//! Finding a match: provider search, `--id`, and uncertain matches.

use anyhow::{Result, bail};

use super::{Choice, ChoiceRequest, Chooser, Engine, Match, Options};
use crate::MediaKind;
use crate::config::ProviderOrder;
use crate::matcher::{self, Scored};
use crate::providers::ForcedId;

pub(super) enum GroupState {
    Matched(Match),
    /// Name from the parsed filename (offline, or no provider for comics).
    Local,
    Failed(String),
}

pub(super) struct Group {
    pub(super) kind: MediaKind,
    pub(super) query: String,
    pub(super) year: Option<u16>,
    pub(super) members: Vec<usize>,
    /// An entry picked for one of the files ([`super::Override::Id`]).
    pub(super) forced: Option<ForcedId>,
    /// Ask the chooser even for a confident match ([`super::Override::Ask`]).
    pub(super) ask: bool,
}

pub(super) struct SearchResult {
    pub(super) accepted: Option<Scored>,
    pub(super) candidates: Vec<Scored>,
}

impl Engine {
    /// Search one group. `Err` means the result needs a decision.
    pub(super) async fn search_group(&self, g: &Group, opts: &Options) -> Result<GroupState, SearchNeedsChoice> {
        if opts.offline {
            return Ok(GroupState::Local);
        }
        if let Some(forced) = &opts.forced_id {
            return Ok(match self.lookup(forced, g.kind).await {
                Ok(c) => GroupState::Matched(Match::new(c, 1.0)),
                Err(e) => GroupState::Failed(format!("{e:#}")),
            });
        }
        if let Some(forced) = &g.forced {
            return Ok(match self.lookup(forced, g.kind).await {
                Ok(c) => GroupState::Matched(Match::new(c, 1.0)),
                Err(e) => GroupState::Failed(format!("{e:#}")),
            });
        }
        if self.providers.for_kind(g.kind, &opts.providers).is_empty() {
            let reason = self
                .providers
                .missing_reason(g.kind)
                .unwrap_or("none of the configured metadata providers is available (see [providers] in the config)")
                .to_string();
            // Comics still get a tidy name from the parsed filename.
            return if g.kind == MediaKind::Comic {
                Err(SearchNeedsChoice::Warn(reason, GroupState::Local))
            } else {
                Ok(GroupState::Failed(reason))
            };
        }
        match self.search(g.kind, &g.query, g.year, opts.threshold, &opts.providers).await {
            Ok(SearchResult {
                accepted: Some(_),
                candidates,
            }) if g.ask => Err(SearchNeedsChoice::Ask(candidates)),
            Ok(SearchResult {
                accepted: Some(best),
                ..
            }) => Ok(GroupState::Matched(Match::new(best.candidate, best.score))),
            Ok(SearchResult { candidates, .. }) => Err(SearchNeedsChoice::Ask(candidates)),
            Err(e) => Ok(GroupState::Failed(format!("lookup failed: {e:#}"))),
        }
    }

    /// Settle an uncertain match: fail when not interactive, else ask the
    /// chooser until it picks, skips, or a new search is accepted.
    pub(super) async fn resolve(
        &self,
        mut request: ChoiceRequest,
        opts: &Options,
        chooser: &mut dyn Chooser,
    ) -> GroupState {
        loop {
            if !opts.interactive {
                return GroupState::Failed(match request.candidates.first() {
                    None => format!("no match found for '{}'", request.query),
                    Some(best) => format!(
                        "uncertain match for '{}' (best: {}, score {:.2}); use --query or --id, or run interactively",
                        request.query,
                        best.candidate.label(),
                        best.score
                    ),
                });
            }
            match chooser.choose(&request).await {
                Choice::Pick(i) if i < request.candidates.len() => {
                    let s = request.candidates.swap_remove(i);
                    return GroupState::Matched(Match::new(s.candidate, s.score));
                }
                Choice::Pick(_) | Choice::Skip => return GroupState::Failed("skipped".into()),
                // Keep the file's year so ranking still prefers the right release.
                Choice::Search(q) => {
                    request.candidates = match self
                        .search(request.kind, &q, request.year, f64::INFINITY, &opts.providers)
                        .await
                    {
                        Ok(r) => r.candidates,
                        Err(e) => {
                            tracing::warn!("search failed: {e:#}");
                            Vec::new()
                        }
                    };
                    // The next question is about what was typed, not the file's title.
                    request.query = q;
                }
            }
        }
    }

    /// Search the providers for `kind` in priority order. A candidate scoring
    /// at least `accept` ends the search early.
    pub(super) async fn search(
        &self,
        kind: MediaKind,
        query: &str,
        year: Option<u16>,
        accept: f64,
        order: &ProviderOrder,
    ) -> Result<SearchResult> {
        let mut all: Vec<Scored> = Vec::new();
        let mut errors = Vec::new();
        for p in self.providers.for_kind(kind, order) {
            match p.search(query, year, kind).await {
                Ok(found) => {
                    let ranked = matcher::rank(query, year, found);
                    if let Some(best) = ranked.first()
                        && best.score >= accept
                    {
                        return Ok(SearchResult {
                            accepted: Some(best.clone()),
                            candidates: ranked,
                        });
                    }
                    all.extend(ranked);
                }
                Err(e) => errors.push(format!("{}: {e:#}", p.source())),
            }
        }
        if all.is_empty() && !errors.is_empty() {
            bail!("{}", errors.join("; "));
        }
        all.sort_by(|a, b| b.score.total_cmp(&a.score));
        all.truncate(10);
        Ok(SearchResult {
            accepted: None,
            candidates: all,
        })
    }

}

pub(super) enum SearchNeedsChoice {
    /// Show this warning and continue with the state.
    Warn(String, GroupState),
    /// Uncertain: ask the chooser.
    Ask(Vec<Scored>),
}
