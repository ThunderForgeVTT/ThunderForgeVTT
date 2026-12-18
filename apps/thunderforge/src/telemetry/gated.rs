//! Exporters behind the admin switch's gate (spec 115, ADR-124).
//!
//! Each wraps a real exporter and drops a batch while
//! `thunderforge_server::telemetry::gate` is closed. Dropped, not buffered:
//! switching telemetry back on does not send what happened while it was off.
//! Everything else (shutdown, flush, resource, temporality) passes through.

use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::logs::{LogBatch, LogExporter};
use opentelemetry_sdk::metrics::Temporality;
use opentelemetry_sdk::metrics::data::ResourceMetrics;
use opentelemetry_sdk::metrics::exporter::PushMetricExporter;
use opentelemetry_sdk::trace::{SpanData, SpanExporter};
use std::time::Duration;
use thunderforge_server::telemetry::gate::is_open;

#[derive(Debug)]
pub struct Gated<E> {
    inner: E,
    /// Whether a batch may leave. The process gate, except in a test, where a
    /// global switch would reach every other test running beside it.
    open: fn() -> bool,
}

/// `inner`, behind the process gate.
pub fn gated<E>(inner: E) -> Gated<E> {
    Gated {
        inner,
        open: is_open,
    }
}

impl<E> Gated<E> {
    #[cfg(test)]
    pub fn with(inner: E, open: fn() -> bool) -> Self {
        Self { inner, open }
    }
}

impl<E: SpanExporter> SpanExporter for Gated<E> {
    async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
        if (self.open)() {
            self.inner.export(batch).await
        } else {
            Ok(())
        }
    }
    fn shutdown_with_timeout(&self, timeout: Duration) -> OTelSdkResult {
        self.inner.shutdown_with_timeout(timeout)
    }
    fn force_flush(&self) -> OTelSdkResult {
        self.inner.force_flush()
    }
    fn set_resource(&mut self, resource: &Resource) {
        self.inner.set_resource(resource);
    }
}

impl<E: LogExporter> LogExporter for Gated<E> {
    async fn export(&self, batch: LogBatch<'_>) -> OTelSdkResult {
        if (self.open)() {
            self.inner.export(batch).await
        } else {
            Ok(())
        }
    }
    fn shutdown_with_timeout(&self, timeout: Duration) -> OTelSdkResult {
        self.inner.shutdown_with_timeout(timeout)
    }
    fn set_resource(&mut self, resource: &Resource) {
        self.inner.set_resource(resource);
    }
}

impl<E: PushMetricExporter> PushMetricExporter for Gated<E> {
    async fn export(&self, metrics: &ResourceMetrics) -> OTelSdkResult {
        if (self.open)() {
            self.inner.export(metrics).await
        } else {
            Ok(())
        }
    }
    fn force_flush(&self) -> OTelSdkResult {
        self.inner.force_flush()
    }
    fn shutdown_with_timeout(&self, timeout: Duration) -> OTelSdkResult {
        self.inner.shutdown_with_timeout(timeout)
    }
    fn temporality(&self) -> Temporality {
        self.inner.temporality()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry_sdk::trace::InMemorySpanExporter;

    fn span() -> SpanData {
        use opentelemetry::trace::{
            SpanContext, SpanId, SpanKind, Status, TraceFlags, TraceId, TraceState,
        };
        SpanData {
            span_context: SpanContext::new(
                TraceId::from(1_u128),
                SpanId::from(1_u64),
                TraceFlags::SAMPLED,
                false,
                TraceState::default(),
            ),
            parent_span_id: SpanId::INVALID,
            parent_span_is_remote: false,
            span_kind: SpanKind::Internal,
            name: "t".into(),
            start_time: std::time::SystemTime::now(),
            end_time: std::time::SystemTime::now(),
            attributes: Vec::new(),
            dropped_attributes_count: 0,
            events: Default::default(),
            links: Default::default(),
            status: Status::Unset,
            instrumentation_scope: Default::default(),
        }
    }

    #[tokio::test]
    async fn a_closed_gate_exports_nothing_and_an_open_one_everything() {
        let memory = InMemorySpanExporter::default();
        Gated::with(memory.clone(), || false)
            .export(vec![span()])
            .await
            .unwrap();
        assert!(memory.get_finished_spans().unwrap().is_empty());
        Gated::with(memory.clone(), || true)
            .export(vec![span()])
            .await
            .unwrap();
        assert_eq!(memory.get_finished_spans().unwrap().len(), 1);
    }
}
