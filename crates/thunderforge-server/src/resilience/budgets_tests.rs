//! Spec 127 T029: the GraphQL budgets, per endpoint, refused before
//! execution with `BUDGET_EXCEEDED`, the literal check never recursing.

use std::time::{Duration, Instant};

use async_graphql::{EmptyMutation, Request, Response, Schema};

use super::budgets::{Budget, Budgets, literal_nesting, measure};
use super::test_schema::{Query, Subscription, TestSchema};

fn schema() -> TestSchema {
    Schema::build(Query, EmptyMutation, Subscription)
        .extension(Budgets)
        .finish()
}

async fn run(query: &str, budget: Option<Budget>) -> Response {
    let mut request = Request::new(query);
    if let Some(budget) = budget {
        request = request.data(budget);
    }
    schema().execute(request).await
}

fn refused_by(response: &Response) -> Option<(String, u64)> {
    let error = response.errors.first()?;
    let ext = serde_json::to_value(error.extensions.as_ref()?).ok()?;
    if ext["code"] != "BUDGET_EXCEEDED" {
        return None;
    }
    Some((ext["budget"].as_str()?.to_string(), ext["limit"].as_u64()?))
}

/// `{ node { child { ... { id } } } }` with the deepest field at `depth`.
fn deep(depth: usize) -> String {
    let mut q = "id".to_string();
    for _ in 0..depth.saturating_sub(2) {
        q = format!("child {{ {q} }}");
    }
    format!("{{ node {{ {q} }} }}")
}

#[test]
fn a_literal_nested_5000_deep_is_refused_quickly_without_recursing() {
    // A 256 KiB stack: anything that recursed per level would overflow it.
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let rt = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("runtime");
            let literal = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
            let query = format!("{{ echo(value: {literal}) }}");
            let started = Instant::now();
            let response = rt.block_on(run(&query, Some(Budget::signed_in())));
            (refused_by(&response), started.elapsed())
        })
        .expect("thread");
    let (refused, took) = handle.join().expect("never overflowed");
    assert_eq!(refused, Some(("literal_nesting".into(), 32)));
    assert!(took < Duration::from_millis(100), "{took:?}");
}

#[tokio::test]
async fn depth_over_budget_is_refused_per_endpoint() {
    assert_eq!(
        refused_by(&run(&deep(16), Some(Budget::signed_in())).await),
        None
    );
    assert_eq!(
        refused_by(&run(&deep(17), Some(Budget::signed_in())).await),
        Some(("depth".into(), 16))
    );
    assert_eq!(
        refused_by(&run(&deep(8), Some(Budget::anonymous())).await),
        None
    );
    assert_eq!(
        refused_by(&run(&deep(9), Some(Budget::anonymous())).await),
        Some(("depth".into(), 8))
    );
}

fn aliases(n: usize) -> String {
    let fields: Vec<String> = (0..n).map(|i| format!("a{i}: ok")).collect();
    format!("{{ {} }}", fields.join(" "))
}

#[tokio::test]
async fn aliases_over_budget_are_refused_per_endpoint() {
    assert_eq!(
        refused_by(&run(&aliases(50), Some(Budget::signed_in())).await),
        None
    );
    assert_eq!(
        refused_by(&run(&aliases(51), Some(Budget::signed_in())).await),
        Some(("aliases".into(), 50))
    );
    assert_eq!(
        refused_by(&run(&aliases(10), Some(Budget::anonymous())).await),
        None
    );
    assert_eq!(
        refused_by(&run(&aliases(11), Some(Budget::anonymous())).await),
        Some(("aliases".into(), 10))
    );
}

/// One fragment spread 200 times: counted 200 times, not once.
fn spread_200() -> String {
    let spreads: Vec<String> = (0..200).map(|i| format!("n{i}: node {{ ...F }}")).collect();
    format!(
        "{{ {} }} fragment F on Node {{ id name }}",
        spreads.join(" ")
    )
}

#[tokio::test]
async fn complexity_and_fields_count_fragments_at_every_spread() {
    let loose = Budget {
        literal_nesting: 32,
        depth: 16,
        complexity: 100_000,
        fields: 100_000,
        aliases: 1_000,
        subscriptions: 64,
    };
    assert_eq!(refused_by(&run(&spread_200(), Some(loose)).await), None);
    assert_eq!(
        refused_by(
            &run(
                &spread_200(),
                Some(Budget {
                    complexity: 599,
                    ..loose
                })
            )
            .await
        ),
        Some(("complexity".into(), 599))
    );
    assert_eq!(
        refused_by(
            &run(
                &spread_200(),
                Some(Budget {
                    fields: 599,
                    ..loose
                })
            )
            .await
        ),
        Some(("fields".into(), 599))
    );
    assert_eq!(
        refused_by(
            &run(
                &spread_200(),
                Some(Budget {
                    fields: 600,
                    ..loose
                })
            )
            .await
        ),
        None
    );
}

#[tokio::test]
async fn fragments_spreading_fragments_are_counted_in_linear_time() {
    // 30 deep: async-graphql's parser refuses a fragment chain deeper
    // than 32 on its own; 2^30 spreads of `id` still dwarf any budget.
    let mut doc = "{ node { ...F0 } }\n".to_string();
    for i in 0..30 {
        doc.push_str(&format!(
            "fragment F{i} on Node {{ ...F{} ...F{} }}\n",
            i + 1,
            i + 1
        ));
    }
    doc.push_str("fragment F30 on Node { id }\n");
    let started = Instant::now();
    let response = run(&doc, Some(Budget::signed_in())).await;
    assert!(started.elapsed() < Duration::from_millis(500));
    assert_eq!(
        refused_by(&response),
        Some(("complexity".into(), 1000)),
        "{:?}",
        response.errors
    );
}

const INTROSPECTION: &str = r#"
query IntrospectionQuery {
  __schema {
    queryType { name }
    mutationType { name }
    subscriptionType { name }
    types { ...FullType }
    directives { name description locations args { ...InputValue } }
  }
}
fragment FullType on __Type {
  kind name description
  fields(includeDeprecated: true) {
    name description args { ...InputValue } type { ...TypeRef } isDeprecated deprecationReason
  }
  inputFields { ...InputValue }
  interfaces { ...TypeRef }
  enumValues(includeDeprecated: true) { name description isDeprecated deprecationReason }
  possibleTypes { ...TypeRef }
}
fragment InputValue on __InputValue { name description type { ...TypeRef } defaultValue }
fragment TypeRef on __Type {
  kind name
  ofType { kind name ofType { kind name ofType { kind name ofType { kind name
    ofType { kind name ofType { kind name ofType { kind name ofType { kind name } } } } } } } }
}
"#;

#[tokio::test]
async fn the_standard_introspection_query_passes_signed_in() {
    let response = run(INTROSPECTION, Some(Budget::signed_in())).await;
    assert_eq!(refused_by(&response), None, "{:?}", response.errors);
    assert!(response.errors.is_empty(), "{:?}", response.errors);
}

#[tokio::test]
async fn a_request_without_a_budget_gets_the_anonymous_one() {
    assert_eq!(
        refused_by(&run(&deep(9), None).await),
        Some(("depth".into(), 8))
    );
    assert_eq!(refused_by(&run(&deep(8), None).await), None);
}

#[test]
fn the_budgets_are_the_config_files() {
    let s = Budget::signed_in();
    assert_eq!(
        (
            s.literal_nesting,
            s.depth,
            s.complexity,
            s.fields,
            s.aliases,
            s.subscriptions
        ),
        (32, 16, 1000, 1500, 50, 64)
    );
    let a = Budget::anonymous();
    assert_eq!(
        (
            a.literal_nesting,
            a.depth,
            a.complexity,
            a.fields,
            a.aliases
        ),
        (16, 8, 200, 300, 10)
    );
}

#[test]
fn the_shared_fixtures_count_the_same_here_as_in_the_js_check() {
    let file: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../config/graphql-budgets.fixtures.json"
    ))
    .expect("fixtures");
    for f in file["fixtures"].as_array().expect("list") {
        let name = f["name"].as_str().unwrap();
        let text = f["document"].as_str().unwrap();
        let doc = async_graphql::parser::parse_query(text).expect(name);
        let m = measure(&doc);
        assert_eq!(
            u64::from(m.depth),
            f["depth"].as_u64().unwrap(),
            "{name} depth"
        );
        assert_eq!(m.fields, f["fields"].as_u64().unwrap(), "{name} fields");
        assert_eq!(m.aliases, f["aliases"].as_u64().unwrap(), "{name} aliases");
        assert_eq!(
            u64::from(literal_nesting(text)),
            f["literal_nesting"].as_u64().unwrap(),
            "{name} literal_nesting"
        );
    }
}
