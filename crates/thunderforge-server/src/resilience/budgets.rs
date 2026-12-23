//! Spec 127 US3 (research R1, contracts/budgets.md): GraphQL budgets per
//! endpoint, checked before anything executes.
//!
//! async-graphql bounds selection nesting in its parser but not argument
//! literals: `[[[[...]]]]` thousands deep recurses in the parser before any
//! check runs. And it has no alias or field count at all. The [`Budgets`]
//! extension, in `parse_query`:
//!
//! 1. scans the raw text for bracket nesting (`{`, `[`, `(` outside
//!    strings, block strings and comments) **before** the parser sees it, in
//!    one linear pass that never recurses;
//! 2. after parsing, walks the document once (fragments expanded, each
//!    fragment measured once and reused) for depth, complexity (one per
//!    field), fields and aliases;
//!
//! and, in `subscribe`, counts a socket's live subscriptions.
//!
//! The budget comes from the request's data: `/graphql` inserts
//! [`Budget::signed_in`], `/graphql/public` [`Budget::anonymous`], the MCP
//! executor `signed_in`, a socket's connection data `signed_in`. A request
//! with none gets the anonymous budget (fail closed). The numbers live in
//! `config/graphql-budgets.json`, which `scripts/check-graphql-contract.mjs`
//! also reads to hold every shipped operation to them.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use async_graphql::extensions::{
    Extension, ExtensionContext, ExtensionFactory, NextParseQuery, NextSubscribe,
};
use async_graphql::parser::types::{ExecutableDocument, Selection, SelectionSet};
use async_graphql::{Name, Response, ServerResult, Variables};
use futures_util::stream::BoxStream;
use serde::Deserialize;

use super::refusal::{Refusal, RefusalReason};

/// One endpoint's budgets.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct Budget {
    pub literal_nesting: u32,
    pub depth: u32,
    pub complexity: u64,
    pub fields: u64,
    pub aliases: u64,
    pub subscriptions: u32,
}

#[derive(Deserialize)]
struct BudgetsFile {
    signed_in: Budget,
    anonymous: Budget,
}

static FILE: LazyLock<BudgetsFile> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../config/graphql-budgets.json"))
        .unwrap_or_else(|e| panic!("config/graphql-budgets.json is malformed: {e}"))
});

impl Budget {
    /// `/graphql`, MCP tool calls and sockets.
    pub fn signed_in() -> Self {
        FILE.signed_in
    }

    /// `/graphql/public`, and any request that names no budget.
    pub fn anonymous() -> Self {
        FILE.anonymous
    }
}

/// What one document costs: the worst of its operations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measure {
    pub depth: u32,
    pub fields: u64,
    pub aliases: u64,
}

impl Measure {
    fn and(self, other: Measure) -> Measure {
        Measure {
            depth: self.depth.max(other.depth),
            fields: self.fields.saturating_add(other.fields),
            aliases: self.aliases.saturating_add(other.aliases),
        }
    }

    /// Complexity: one per field, as async-graphql's default.
    pub fn complexity(&self) -> u64 {
        self.fields
    }
}

struct Walk<'a> {
    doc: &'a ExecutableDocument,
    memo: HashMap<&'a Name, Measure>,
    visiting: HashSet<&'a Name>,
}

impl<'a> Walk<'a> {
    fn fragment(&mut self, name: &'a Name) -> Measure {
        if let Some(m) = self.memo.get(name) {
            return *m;
        }
        let Some(def) = self.doc.fragments.get(name) else {
            return Measure::default();
        };
        // A cycle is invalid and validation will say so; here it counts nothing.
        if !self.visiting.insert(name) {
            return Measure::default();
        }
        let m = self.set(&def.node.selection_set.node);
        self.visiting.remove(name);
        self.memo.insert(name, m);
        m
    }

    fn set(&mut self, set: &'a SelectionSet) -> Measure {
        let mut out = Measure::default();
        for item in &set.items {
            let m = match &item.node {
                Selection::Field(field) => {
                    let child = self.set(&field.node.selection_set.node);
                    Measure {
                        depth: child.depth.saturating_add(1),
                        fields: child.fields.saturating_add(1),
                        aliases: child
                            .aliases
                            .saturating_add(u64::from(field.node.alias.is_some())),
                    }
                }
                Selection::InlineFragment(inline) => self.set(&inline.node.selection_set.node),
                Selection::FragmentSpread(spread) => self.fragment(&spread.node.fragment_name.node),
            };
            out = out.and(m);
        }
        out
    }
}

/// Depth, fields and aliases of `doc`, fragments expanded, the worst of its
/// operations. Linear in the document's size however large the count.
///
/// Recursion follows the selection nesting, which the parser has already
/// capped (64) and the literal scan before it capped harder.
pub fn measure(doc: &ExecutableDocument) -> Measure {
    let mut walk = Walk {
        doc,
        memo: HashMap::new(),
        visiting: HashSet::new(),
    };
    let mut worst = Measure::default();
    for (_, op) in doc.operations.iter() {
        let m = walk.set(&op.node.selection_set.node);
        worst = Measure {
            depth: worst.depth.max(m.depth),
            fields: worst.fields.max(m.fields),
            aliases: worst.aliases.max(m.aliases),
        };
    }
    worst
}

/// The deepest `{`, `[` or `(` in `text`, outside strings, block strings
/// and comments. One pass, no recursion, so a 5 000-deep literal costs 5 000
/// steps and no stack.
pub fn literal_nesting(text: &str) -> u32 {
    let bytes = text.as_bytes();
    let (mut depth, mut max, mut i) = (0u32, 0u32, 0usize);
    let n = bytes.len();
    while i < n {
        match bytes[i] {
            b'#' => {
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'"' if bytes[i..].starts_with(b"\"\"\"") => {
                i += 3;
                while i < n && !bytes[i..].starts_with(b"\"\"\"") {
                    i += if bytes[i..].starts_with(b"\\\"\"\"") {
                        4
                    } else {
                        1
                    };
                }
                i += 3;
                continue;
            }
            b'"' => {
                i += 1;
                while i < n && bytes[i] != b'"' && bytes[i] != b'\n' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
                continue;
            }
            b'{' | b'[' | b'(' => {
                depth += 1;
                max = max.max(depth);
            }
            b'}' | b']' | b')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    max
}

/// The first budget `m` (with `nesting`) exceeds, in the contract's order.
fn first_over(budget: &Budget, m: &Measure) -> Option<Refusal> {
    if m.depth > budget.depth {
        return Some(Refusal::new(RefusalReason::Depth, budget.depth.into()));
    }
    if m.complexity() > budget.complexity {
        return Some(Refusal::new(RefusalReason::Complexity, budget.complexity));
    }
    if m.fields > budget.fields {
        return Some(Refusal::new(RefusalReason::Fields, budget.fields));
    }
    if m.aliases > budget.aliases {
        return Some(Refusal::new(RefusalReason::Aliases, budget.aliases));
    }
    None
}

/// A socket's live subscriptions, put in its connection data by
/// `graphql::websocket::serve`.
#[derive(Clone, Default, Debug)]
pub struct SubscriptionCount(Arc<AtomicUsize>);

impl SubscriptionCount {
    pub fn get(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The extension; add it to every schema that serves callers.
pub struct Budgets;

impl ExtensionFactory for Budgets {
    fn create(&self) -> Arc<dyn Extension> {
        Arc::new(BudgetsExtension)
    }
}

struct BudgetsExtension;

fn budget_of(ctx: &ExtensionContext<'_>) -> Budget {
    ctx.data_opt::<Budget>()
        .copied()
        .unwrap_or_else(Budget::anonymous)
}

#[async_trait::async_trait]
impl Extension for BudgetsExtension {
    async fn parse_query(
        &self,
        ctx: &ExtensionContext<'_>,
        query: &str,
        variables: &Variables,
        next: NextParseQuery<'_>,
    ) -> ServerResult<ExecutableDocument> {
        let budget = budget_of(ctx);
        if literal_nesting(query) > budget.literal_nesting {
            return Err(
                Refusal::new(RefusalReason::LiteralNesting, budget.literal_nesting.into())
                    .graphql_error(),
            );
        }
        // Measured on a parse of our own, before `next`: async-graphql's
        // recursion-depth check runs inside `next` and walks every fragment
        // spread without memo, so fragments each spreading the next twice,
        // 30 deep, cost it 2^30 steps (seconds of CPU for a 1 KiB query).
        // A document that does not parse is left to `next` for its error.
        if let Ok(doc) = async_graphql::parser::parse_query(query)
            && let Some(refusal) = first_over(&budget, &measure(&doc))
        {
            return Err(refusal.graphql_error());
        }
        next.run(ctx, query, variables).await
    }

    fn subscribe<'s>(
        &self,
        ctx: &ExtensionContext<'_>,
        stream: BoxStream<'s, Response>,
        next: NextSubscribe<'_>,
    ) -> BoxStream<'s, Response> {
        use futures_util::StreamExt as _;
        let Some(count) = ctx.data_opt::<SubscriptionCount>() else {
            return next.run(ctx, stream);
        };
        let budget = budget_of(ctx);
        let held = count.0.fetch_add(1, Ordering::Relaxed);
        let slot = Slot(count.0.clone());
        if held >= budget.subscriptions as usize {
            drop(slot);
            let error = Refusal::new(RefusalReason::Subscriptions, budget.subscriptions.into())
                .graphql_error();
            return futures_util::stream::once(async move { Response::from_errors(vec![error]) })
                .boxed();
        }
        let inner = next.run(ctx, stream);
        // The slot lives as long as the stream: a client `complete`, the
        // socket closing or the stream ending all drop it.
        inner
            .map(move |response| {
                let _ = &slot;
                response
            })
            .boxed()
    }
}
