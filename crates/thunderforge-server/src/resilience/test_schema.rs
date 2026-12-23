//! A small schema for the resilience tests: fields that panic, a JSON
//! argument for deep literals, a self-referencing type for depth, and two
//! subscriptions (one panics, one ticks).

use std::time::Duration;

use async_graphql::{EmptyMutation, Json, Object, Schema, SimpleObject, Subscription};
use futures_util::Stream;

pub struct Query;

#[derive(SimpleObject)]
#[graphql(complex)]
pub struct Node {
    pub id: i32,
}

#[async_graphql::ComplexObject]
impl Node {
    async fn child(&self) -> Node {
        Node { id: self.id + 1 }
    }
    async fn name(&self) -> String {
        format!("node {}", self.id)
    }
}

#[Object]
#[allow(unreachable_code, clippy::diverging_sub_expression)]
impl Query {
    async fn ok(&self) -> i32 {
        1
    }
    async fn boom(&self) -> i32 {
        panic!("resolver blew up")
    }
    async fn echo(&self, value: Json<serde_json::Value>) -> i32 {
        let _ = value;
        1
    }
    async fn node(&self) -> Node {
        Node { id: 0 }
    }
}

pub struct Subscription;

#[Subscription]
#[allow(unreachable_code)]
impl Subscription {
    async fn boom(&self) -> impl Stream<Item = i32> {
        futures_util::stream::poll_fn(|_| -> std::task::Poll<Option<i32>> {
            panic!("subscription blew up")
        })
    }
    async fn ticks(&self) -> impl Stream<Item = i32> {
        futures_util::stream::unfold(0, |n| async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            Some((n, n + 1))
        })
    }
    async fn forever(&self) -> impl Stream<Item = i32> {
        futures_util::stream::pending()
    }
}

pub type TestSchema = Schema<Query, EmptyMutation, Subscription>;

/// The schema with no budgets.
pub fn schema() -> TestSchema {
    Schema::build(Query, EmptyMutation, Subscription).finish()
}

/// The schema with the `Budgets` extension, as the app builds it.
pub fn budgeted() -> TestSchema {
    Schema::build(Query, EmptyMutation, Subscription)
        .extension(super::budgets::Budgets)
        .finish()
}
